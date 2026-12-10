//! Scenario/stress proofs for the observation layer: concurrency,
//! reentrancy, panicking/slow listeners, storms, churn. Run with:
//!   cargo test -p sample-core --test stress

use sample_core::{AppCore, ObservableQuery, QueryState, QuerySubscription, Status};
use sample_domain::{Bookmark, Lesson, Profile, Session};
use sample_storage::MemoryStore;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: format!("Lesson {id}"),
    }
}

fn amy() -> Profile {
    Profile {
        id: "u1".to_string(),
        name: "Amina".to_string(),
    }
}

type Core = Arc<AppCore<Arc<MemoryStore>>>;

fn make_core(lessons: Vec<Lesson>, bookmarks: Vec<Bookmark>) -> Core {
    let store = Arc::new(MemoryStore::seeded(Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }), Some(amy()), lessons, bookmarks));
    let core = Arc::new(AppCore::new(store));
    core.load_initial();
    core
}

type Log<T> = Arc<Mutex<Vec<QueryState<T>>>>;

fn recorder<T: Clone + PartialEq + Send + Sync + 'static>(
    query: &ObservableQuery<T>,
) -> (Log<T>, QuerySubscription<T>) {
    let log: Log<T> = Arc::new(Mutex::new(Vec::new()));
    let sink = log.clone();
    let sub = query.subscribe(move |s| sink.lock().unwrap().push(s.clone()));
    (log, sub)
}

fn bookmark_ids(state: &QueryState<Vec<Bookmark>>) -> Vec<String> {
    let mut ids: Vec<String> = state
        .data
        .as_ref()
        .map(|bs| bs.iter().map(|b| b.lesson_id.clone()).collect())
        .unwrap_or_default();
    ids.sort();
    ids
}

#[test]
fn concurrent_writers_final_state_matches_last_delivery() {
    let lessons: Vec<Lesson> = (0..8).map(|i| lesson(&format!("l{i}"))).collect();
    let core = make_core(lessons, vec![]);
    let (log, _s) = recorder(&core.observe_bookmarks());

    let mut handles = Vec::new();
    for i in 0..8 {
        let core = core.clone();
        handles.push(thread::spawn(move || {
            let id = format!("l{i}");
            for _ in 0..50 {
                core.bookmark_lesson(&id).unwrap();
                core.remove_bookmark(&id).unwrap();
            }
            core.bookmark_lesson(&id).unwrap();
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let snapshot = core.observe_bookmarks().snapshot();
    let expected: Vec<String> = (0..8).map(|i| format!("l{i}")).collect();
    assert_eq!(bookmark_ids(&snapshot), expected);

    // The last delivered state is the final state — never a stale
    // notification landing after a newer one.
    let events = log.lock().unwrap();
    assert!(!events.is_empty());
    assert_eq!(bookmark_ids(events.last().unwrap()), expected);
    for event in events.iter() {
        for id in bookmark_ids(event) {
            assert!(expected.contains(&id), "phantom bookmark {id}");
        }
    }
}

#[test]
fn concurrent_readers_see_consistent_snapshots() {
    let core = make_core(vec![lesson("x")], vec![]);
    let mut handles = Vec::new();

    for _ in 0..2 {
        let core = core.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..300 {
                let _ = core.bookmark_lesson("x");
                let _ = core.remove_bookmark("x");
            }
        }));
    }
    for _ in 0..4 {
        let core = core.clone();
        handles.push(thread::spawn(move || {
            fn check<T>(state: &QueryState<T>) {
                match state.status {
                    Status::Ready => assert!(state.data.is_some()),
                    Status::Unresolved => {
                        assert!(state.data.is_none() && !state.refreshing && state.error.is_none())
                    }
                    Status::Loading => assert!(state.data.is_none()),
                    Status::Empty => assert!(state.data.is_none()),
                    Status::Error => {
                        assert!(state.data.is_none());
                        assert!(state.error.is_some());
                    }
                }
            }
            for i in 0..400 {
                check(&core.observe_bookmarks().snapshot());
                check(&core.observe_lessons().snapshot());
                check(&core.observe_profile().snapshot());
                if i % 100 == 0 {
                    let _sub = core.observe_bookmarks().subscribe(|_| {});
                }
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    core.bookmark_lesson("x").unwrap();
    assert!(bookmark_ids(&core.observe_bookmarks().snapshot()).contains(&"x".to_string()));
}

#[test]
fn listener_observes_already_swapped_state() {
    let core = make_core(vec![lesson("a"), lesson("b")], vec![]);
    let bookmarks = core.observe_bookmarks();
    let seen: Arc<Mutex<Vec<(Vec<String>, Vec<String>)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let watched = bookmarks.clone();
    let _sub = bookmarks.subscribe(move |s| {
        let notified = bookmark_ids(s);
        let current = bookmark_ids(&watched.snapshot());
        sink.lock().unwrap().push((notified, current));
    });

    core.bookmark_lesson("a").unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "replay + change");
    assert_eq!(seen[1].0, seen[1].1, "snapshot inside listener is the new state");
}

#[test]
fn listener_may_write_other_queries() {
    let core = make_core(vec![lesson("a")], vec![]);
    let (profile_log, _sp) = recorder(&core.observe_profile());

    let fired = Arc::new(AtomicBool::new(false));
    let writer = core.clone();
    let flag = fired.clone();
    let _sub = core.observe_bookmarks().subscribe(move |s| {
        let touched = s.data.as_ref().map(|bs| !bs.is_empty()).unwrap_or(false);
        if touched && !flag.swap(true, Ordering::SeqCst) {
            writer
                .save_profile(&Profile {
                    id: "u1".to_string(),
                    name: "ViaListener".to_string(),
                })
                .unwrap();
        }
    });

    core.bookmark_lesson("a").unwrap();
    assert_eq!(
        core.observe_profile().snapshot().data.unwrap().name,
        "ViaListener"
    );
    assert_eq!(profile_log.lock().unwrap().len(), 2, "replay + nested write");
}

#[test]
fn panicking_listener_is_isolated() {
    let core = make_core(vec![lesson("a")], vec![]);
    let _panic_sub = core.observe_bookmarks().subscribe(|_| panic!("listener boom"));
    let (log, _s) = recorder(&core.observe_bookmarks());

    // Writer succeeds, good listener still notified, state committed.
    core.bookmark_lesson("a").unwrap();
    assert_eq!(log.lock().unwrap().len(), 2);
    assert!(bookmark_ids(&core.observe_bookmarks().snapshot()).contains(&"a".to_string()));
}

#[test]
fn slow_listener_delays_writer_but_state_is_already_swapped() {
    let core = make_core(vec![lesson("a")], vec![]);
    let order: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let saw_new: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    let (order_tx, saw_tx) = (order.clone(), saw_new.clone());
    let _sub = core.observe_bookmarks().subscribe(move |s| {
        if bookmark_ids(s).contains(&"a".to_string()) {
            *saw_tx.lock().unwrap() = true;
            order_tx.lock().unwrap().push("listener-enter");
            thread::sleep(std::time::Duration::from_millis(30));
            order_tx.lock().unwrap().push("listener-exit");
        }
    });

    core.bookmark_lesson("a").unwrap();
    order.lock().unwrap().push("writer-returned");

    assert!(*saw_new.lock().unwrap(), "state visible before writer returned");
    assert_eq!(
        *order.lock().unwrap(),
        vec!["listener-enter", "listener-exit", "writer-returned"],
        "delivery is synchronous on the writer thread"
    );
}

#[test]
fn rapid_identical_writes_are_deduped() {
    let core = make_core(vec![], vec![]);
    let (log, _s) = recorder(&core.observe_profile());
    for _ in 0..500 {
        core.save_profile(&amy()).unwrap();
    }
    assert_eq!(log.lock().unwrap().len(), 1, "replay only");
    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "Bello".to_string(),
    })
    .unwrap();
    assert_eq!(log.lock().unwrap().len(), 2);
}

#[test]
fn refresh_storm_settles_on_a_consistent_state() {
    let core = make_core(vec![lesson("orig")], vec![]);
    let (log, _s) = recorder(&core.observe_lessons());

    let mut handles = Vec::new();
    for i in 0..6 {
        let core = core.clone();
        handles.push(thread::spawn(move || {
            if i % 2 == 0 {
                let id = format!("t{i}");
                core.refresh_lessons(move || Ok(vec![lesson(&id)]))
                    .unwrap();
            } else {
                core.refresh_lessons(|| Err("net fail".to_string())).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let snapshot = core.observe_lessons().snapshot();
    assert_eq!(snapshot.status, Status::Ready);
    assert!(!snapshot.refreshing);
    let ids: Vec<String> = snapshot
        .data
        .as_ref()
        .unwrap()
        .iter()
        .map(|l| l.lesson.id.clone())
        .collect();
    assert!(
        ids == vec!["orig".to_string()]
            || ids == vec!["t0".to_string()]
            || ids == vec!["t2".to_string()]
            || ids == vec!["t4".to_string()],
        "torn lesson set: {ids:?}"
    );
    let events = log.lock().unwrap();
    assert_eq!(
        events.last().unwrap().data,
        snapshot.data,
        "last delivered state is the settled state"
    );
}

#[test]
fn subscribe_inside_callback_replays_current() {
    let core = make_core(vec![lesson("a"), lesson("b")], vec![]);
    let bookmarks = core.observe_bookmarks();
    let inner_log: Log<Vec<Bookmark>> = Arc::new(Mutex::new(Vec::new()));
    let inner_slot: Arc<Mutex<Option<QuerySubscription<Vec<Bookmark>>>>> =
        Arc::new(Mutex::new(None));
    let done = Arc::new(AtomicBool::new(false));

    let (sink, slot, flag, watched) = (
        inner_log.clone(),
        inner_slot.clone(),
        done.clone(),
        bookmarks.clone(),
    );
    let _outer = bookmarks.subscribe(move |s| {
        if bookmark_ids(s).contains(&"a".to_string()) && !flag.swap(true, Ordering::SeqCst) {
            let sink2 = sink.clone();
            let sub = watched.subscribe(move |st| sink2.lock().unwrap().push(st.clone()));
            *slot.lock().unwrap() = Some(sub);
        }
    });

    core.bookmark_lesson("a").unwrap();
    assert_eq!(inner_log.lock().unwrap().len(), 1, "replay only so far");
    assert!(bookmark_ids(&inner_log.lock().unwrap()[0]).contains(&"a".to_string()));

    core.bookmark_lesson("b").unwrap();
    assert_eq!(inner_log.lock().unwrap().len(), 2);
}

#[test]
fn fetch_panic_is_isolated_to_query_error() {
    let core = make_core(vec![lesson("a")], vec![]);
    // Panicking fetch: caller gets Ok (failure lives in snapshot),
    // data retained, refreshing cleared, message honest.
    core.refresh_lessons(|| panic!("fetch boom")).unwrap();
    let state = core.observe_lessons().snapshot();
    assert_eq!(state.status, Status::Ready);
    assert!(!state.refreshing);
    assert_eq!(state.data.unwrap()[0].lesson.id, "a");
    let err = state.error.clone().unwrap();
    assert!(err.contains("fetch panicked"), "{err}");
}

#[test]
fn slow_refresh_failure_dropped_after_newer_commit() {
    let core = make_core(vec![lesson("a")], vec![]);
    let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();

    let worker = {
        let core = core.clone();
        thread::spawn(move || {
            core.refresh_lessons(move || {
                started_tx.send(()).unwrap();
                thread::sleep(std::time::Duration::from_millis(50));
                Err("late net fail".to_string())
            })
        })
    };

    // Slow refresh is in flight; a newer import commits first.
    started_rx.recv().unwrap();
    core.refresh_lessons(|| Ok(vec![lesson("new")])).unwrap();
    worker.join().unwrap().unwrap();

    // The slow failure was superseded (token invalidated by the
    // newer commit's reload): no error clobbers the new data.
    let state = core.observe_lessons().snapshot();
    assert_eq!(state.status, Status::Ready);
    assert_eq!(state.data.unwrap()[0].lesson.id, "new");
    assert_eq!(state.error, None);
    assert!(!state.refreshing);
}

#[test]
fn unsubscribe_self_inside_callback() {
    let core = make_core(vec![lesson("a"), lesson("b")], vec![]);
    let calls = Arc::new(AtomicUsize::new(0));
    let slot: Arc<Mutex<Option<QuerySubscription<Vec<Bookmark>>>>> =
        Arc::new(Mutex::new(None));

    let (calls2, slot2) = (calls.clone(), slot.clone());
    let sub = core.observe_bookmarks().subscribe(move |_s| {
        let n = calls2.fetch_add(1, Ordering::SeqCst);
        if n == 1 {
            // First post-replay event: drop our own subscription.
            let taken = slot2.lock().unwrap().take();
            drop(taken);
        }
    });
    *slot.lock().unwrap() = Some(sub);

    core.bookmark_lesson("a").unwrap();
    core.bookmark_lesson("b").unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2, "replay + one event, then gone");
}
