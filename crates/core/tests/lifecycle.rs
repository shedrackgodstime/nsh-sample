//! Frozen lifecycle semantics: every (status, refreshing, data,
//! error) combination a caller can observe, and every transition
//! between them. If a case here surprises you, the semantics — not
//! the caller — are wrong. See `queries/state.rs` for the matrix.

use sample_core::{AppCore, ObservableQuery, QueryState, QuerySubscription, Status};
use sample_domain::{Lesson, Profile, Session};
use sample_storage::MemoryStore;
use std::sync::{Arc, Mutex};

fn lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: id.to_string(),
    }
}

fn amy() -> Profile {
    Profile {
        id: "u1".to_string(),
        name: "Amina".to_string(),
    }
}

fn seeded() -> Arc<MemoryStore> {
    Arc::new(MemoryStore::seeded(
        Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
        Some(amy()),
        vec![lesson("a")],
        vec![],
    ))
}

type Core = AppCore<Arc<MemoryStore>>;

fn loaded() -> (Core, Arc<MemoryStore>) {
    let store = seeded();
    let core = AppCore::new(store.clone());
    core.load_initial();
    (core, store)
}

fn check<T: std::fmt::Debug>(
    s: &QueryState<T>,
    status: Status,
    refreshing: bool,
    can_retry: bool,
    has_data: bool,
    error: Option<&str>,
    message: Option<&str>,
) {
    assert_eq!(s.status, status, "{s:?}");
    assert_eq!(s.refreshing, refreshing, "{s:?}");
    assert_eq!(s.can_retry, can_retry, "{s:?}");
    assert_eq!(s.data.is_some(), has_data, "{s:?}");
    match error {
        None => assert_eq!(s.error, None, "{s:?}"),
        Some(substr) => {
            let e = s.error.as_deref().unwrap_or_else(|| panic!("expected error in {s:?}"));
            assert!(e.contains(substr), "error {e:?} lacks {substr:?}");
        }
    }
    match message {
        None => assert_eq!(s.message, None, "{s:?}"),
        Some(substr) => {
            let m = s.message.as_deref().unwrap_or_else(|| panic!("expected message in {s:?}"));
            assert!(m.contains(substr), "message {m:?} lacks {substr:?}");
        }
    }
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

#[test]
fn fresh_query_is_unresolved_and_replays() {
    let core = AppCore::new(seeded());
    let profile = core.observe_profile();
    check(&profile.snapshot(), Status::Unresolved, false, false, false, None, None);

    let (log, _s) = recorder(&profile);
    assert_eq!(log.lock().unwrap().len(), 1);
    check(&log.lock().unwrap()[0], Status::Unresolved, false, false, false, None, None);
    assert_eq!(log.lock().unwrap()[0], profile.snapshot());
}

#[test]
fn initial_load_data_empty_and_list_semantics() {
    let (core, _store) = loaded();
    check(&core.observe_profile().snapshot(), Status::Ready, false, false, true, None, None);
    check(&core.observe_lessons().snapshot(), Status::Ready, false, false, true, None, None);

    // Empty store (and signed out): every data section is gated
    // to authoritatively Empty — never Loading, never Ready-empty.
    let empty = AppCore::new(Arc::new(MemoryStore::new()));
    empty.load_initial();
    check(&empty.observe_profile().snapshot(), Status::Empty, false, false, false, None, Some("No profile saved yet"));
    check(&empty.observe_lessons().snapshot(), Status::Empty, false, false, false, None, None);
    check(&empty.observe_bookmarks().snapshot(), Status::Empty, false, false, false, None, None);

    // Sign-in ungates: lists (Vec) become Ready with empty lists.
    empty.sign_in("Amina").unwrap();
    let lessons = empty.observe_lessons().snapshot();
    check(&lessons, Status::Ready, false, false, true, None, None);
    assert!(lessons.data.unwrap().is_empty());
    check(&empty.observe_bookmarks().snapshot(), Status::Ready, false, false, true, None, Some("0 bookmark(s)"));
}

#[test]
fn initial_load_failure_is_error_not_empty_then_recovers() {
    let store = seeded();
    store.set_fail_reads(true);
    let core = AppCore::new(store.clone());
    core.load_initial();

    // Empty/absent-looking result caused by a failing read is an
    // honest Error — indistinguishable from "confirmed empty"
    // would be a lie.
    check(&core.observe_profile().snapshot(), Status::Error, false, true, false, Some("reading"), None);
    check(&core.observe_lessons().snapshot(), Status::Error, false, true, false, Some("reading"), None);

    store.set_fail_reads(false);
    core.load_initial();
    check(&core.observe_profile().snapshot(), Status::Ready, false, false, true, None, None);
}

#[test]
fn begin_and_fail_refresh_from_each_state() {
    // Unresolved → Loading → Error
    let fresh = AppCore::new(seeded());
    let p = fresh.observe_profile();
    let token = p.begin_refresh();
    check(&p.snapshot(), Status::Loading, true, false, false, None, Some("Loading"));
    p.fail_refresh(token, "net down".to_string());
    check(&p.snapshot(), Status::Error, false, true, false, Some("net down"), None);

    // Ready → Ready+refreshing → Ready+error (data kept)
    let (core, _s) = loaded();
    let p = core.observe_profile();
    let token = p.begin_refresh();
    check(&p.snapshot(), Status::Ready, true, false, true, None, Some("Refreshing"));
    p.fail_refresh(token, "net down".to_string());
    check(&p.snapshot(), Status::Ready, false, false, true, Some("net down"), None);

    // Empty → Empty+refreshing → Empty+error
    let empty = AppCore::new(Arc::new(MemoryStore::new()));
    empty.load_initial();
    let p = empty.observe_profile();
    let token = p.begin_refresh();
    check(&p.snapshot(), Status::Empty, true, false, false, None, Some("No profile saved yet"));
    p.fail_refresh(token, "net down".to_string());
    check(&p.snapshot(), Status::Empty, false, false, false, Some("net down"), Some("No profile saved yet"));

    // Error → Loading+refreshing (error cleared) → Error
    let store = seeded();
    store.set_fail_reads(true);
    let core = AppCore::new(store);
    core.load_initial();
    let p = core.observe_profile();
    check(&p.snapshot(), Status::Error, false, true, false, Some("reading"), None);
    let token = p.begin_refresh();
    check(&p.snapshot(), Status::Loading, true, false, false, None, Some("Loading"));
    p.fail_refresh(token, "still down".to_string());
    check(&p.snapshot(), Status::Error, false, true, false, Some("still down"), None);
}

#[test]
fn commit_reload_has_no_refreshing_intermediate_and_surfaces_read_failure() {
    let (core, store) = loaded();
    let (log, _s) = recorder(&core.observe_profile());

    core.save_profile(&Profile { id: "u1".into(), name: "Bello".into() }).unwrap();
    let events = log.lock().unwrap();
    assert_eq!(events.len(), 2, "replay + exactly one reload event");
    assert!(events.iter().all(|e| !e.refreshing), "no refreshing intermediate: {events:?}");
    assert_eq!(events[1].data.as_ref().unwrap().name, "Bello");
    drop(events);

    // Write succeeds, reload read fails: operation Ok, query keeps
    // prior data and reports the read error.
    store.set_fail_reads(true);
    core.save_profile(&Profile { id: "u1".into(), name: "Cara".into() }).unwrap();
    check(&core.observe_profile().snapshot(), Status::Ready, false, false, true, Some("reading"), None);
    assert_eq!(core.observe_profile().snapshot().data.unwrap().name, "Bello");

    store.set_fail_reads(false);
    core.save_profile(&Profile { id: "u1".into(), name: "Dara".into() }).unwrap();
    check(&core.observe_profile().snapshot(), Status::Ready, false, false, true, None, None);
    assert_eq!(core.observe_profile().snapshot().data.unwrap().name, "Dara");
}

#[test]
fn explicit_refresh_final_states() {
    let (core, store) = loaded();
    let p = core.observe_profile();

    core.refresh_profile(|| Ok(Profile { id: "u1".into(), name: "Eli".into() })).unwrap();
    check(&p.snapshot(), Status::Ready, false, false, true, None, None);
    assert_eq!(p.snapshot().data.unwrap().name, "Eli");

    core.refresh_profile(|| Err("net down".to_string())).unwrap();
    check(&p.snapshot(), Status::Ready, false, false, true, Some("net down"), None);
    assert_eq!(p.snapshot().data.unwrap().name, "Eli");

    // Commit failure after successful fetch: caller Err AND query
    // error, data retained.
    store.set_fail_writes(true);
    let err = core
        .refresh_profile(|| Ok(Profile { id: "u1".into(), name: "Fay".into() }))
        .unwrap_err();
    assert!(err.to_string().contains("store"), "{err}");
    check(&p.snapshot(), Status::Ready, false, false, true, Some("store"), None);
    assert_eq!(p.snapshot().data.unwrap().name, "Eli");
}

#[test]
fn mutation_failure_leaves_query_state_untouched() {
    let (core, store) = loaded();
    let bookmarks = core.observe_bookmarks();
    let (log, _s) = recorder(&bookmarks);
    let before = bookmarks.snapshot();

    store.set_fail_writes(true);
    assert!(core.bookmark_lesson("a").is_err());
    assert_eq!(bookmarks.snapshot(), before, "whole snapshot identical");
    assert_eq!(log.lock().unwrap().len(), 1, "replay only, no event");
}

#[test]
fn unregister_freezes_snapshot_even_mid_refresh() {
    let (core, _store) = loaded();
    let bookmarks = core.observe_bookmarks();
    let (log, _s) = recorder(&bookmarks);

    let _token = bookmarks.begin_refresh();
    let frozen = bookmarks.snapshot();
    assert!(frozen.refreshing);
    let events_at_freeze = log.lock().unwrap().len();

    core.unregister_bookmarks();
    // Writes still commit to the store; the disposed query is frozen.
    core.bookmark_lesson("a").unwrap();
    assert_eq!(bookmarks.snapshot(), frozen);
    assert_eq!(log.lock().unwrap().len(), events_at_freeze);
}

#[test]
fn subscribe_replays_current_state_in_every_status() {
    // Unresolved
    let fresh = AppCore::new(seeded());
    let (log, _s) = recorder(&fresh.observe_profile());
    check(&log.lock().unwrap()[0], Status::Unresolved, false, false, false, None, None);

    // Loading (begin_refresh on a fresh query)
    let fresh = AppCore::new(seeded());
    let p = fresh.observe_profile();
    let _token = p.begin_refresh();
    let (log, _s) = recorder(&p);
    check(&log.lock().unwrap()[0], Status::Loading, true, false, false, None, Some("Loading"));

    // Ready
    let (core, _s2) = loaded();
    let (log, _s) = recorder(&core.observe_profile());
    check(&log.lock().unwrap()[0], Status::Ready, false, false, true, None, None);

    // Empty
    let empty = AppCore::new(Arc::new(MemoryStore::new()));
    empty.load_initial();
    let (log, _s) = recorder(&empty.observe_profile());
    check(&log.lock().unwrap()[0], Status::Empty, false, false, false, None, Some("No profile saved yet"));

    // Error
    let store = seeded();
    store.set_fail_reads(true);
    let core = AppCore::new(store);
    core.load_initial();
    let (log, _s) = recorder(&core.observe_profile());
    check(&log.lock().unwrap()[0], Status::Error, false, true, false, Some("reading"), None);
}

#[test]
fn local_subscription_replays_updates_and_unsubscribes() {
    // Engine-local path (non-Sync callbacks, e.g. NSH JS callbacks):
    // same replay/update/drop semantics as subscribe().
    let (core, _store) = loaded();
    let profile = core.observe_profile();
    let seen: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let sub = profile.subscribe_local(move |s| {
        sink.lock()
            .unwrap()
            .push(s.data.as_ref().map(|p| p.name.clone()));
    });
    assert_eq!(*seen.lock().unwrap(), vec![Some("Amina".to_string())]);

    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "Bello".to_string(),
    })
    .unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("Amina".to_string()), Some("Bello".to_string())]
    );

    drop(sub);
    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "Cara".to_string(),
    })
    .unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2, "dropped local subscription is gone");
}

#[test]
fn toggle_decides_in_core_and_lessons_carry_bookmarked() {
    let (core, _store) = loaded();
    let lessons = core.observe_lessons();

    // Loader joins bookmark state: seeded with no bookmarks.
    assert!(!lessons.snapshot().data.unwrap()[0].bookmarked);

    assert!(core.toggle_bookmark("a").unwrap(), "now bookmarked");
    assert!(lessons.snapshot().data.unwrap()[0].bookmarked);
    assert_eq!(
        core.observe_bookmarks().snapshot().data.unwrap().len(),
        1
    );

    assert!(!core.toggle_bookmark("a").unwrap(), "now removed");
    assert!(!lessons.snapshot().data.unwrap()[0].bookmarked);

    // Validation still core-side: unknown lesson is an honest error.
    let err = core.toggle_bookmark("missing").unwrap_err();
    assert!(err.to_string().contains("'missing'"), "{err}");
}

#[test]
fn offline_failure_offers_no_manual_retry() {
    // can_retry=false: reconnect auto-retries, so presentation must
    // not offer a retry button for offline-gated failures.
    let (core, _store) = {
        let store = Arc::new(MemoryStore::seeded(
            Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
            None,
            vec![lesson("a")],
            vec![],
        ));
        let core = AppCore::new(store.clone());
        core.load_initial();
        (core, store)
    };
    core.set_connectivity(sample_core::Connectivity::offline());
    core.refresh_lessons(|| Ok(vec![lesson("b")])).unwrap();
    let state = core.observe_lessons().snapshot();
    assert!(!state.can_retry, "{state:?}");
    assert!(state.error.as_ref().unwrap().contains("offline"));
}

#[test]
fn save_profile_validation_lives_in_core() {
    let (core, _store) = loaded();
    let before = core.observe_profile().snapshot();

    let err = core
        .save_profile(&Profile {
            id: "u1".to_string(),
            name: "   ".to_string(),
        })
        .unwrap_err();
    assert!(err.to_string().contains("must not be empty"), "{err}");
    assert_eq!(core.observe_profile().snapshot(), before, "nothing written");

    // Core normalizes: stored value is trimmed.
    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "  Bello  ".to_string(),
    })
    .unwrap();
    assert_eq!(core.observe_profile().snapshot().data.unwrap().name, "Bello");
}

#[test]
fn identical_refresh_settles_with_refreshing_events_but_no_data_change() {
    let (core, _store) = loaded();
    let p = core.observe_profile();
    let (log, _s) = recorder(&p);

    core.refresh_profile(|| Ok(amy())).unwrap();
    let events = log.lock().unwrap();
    // replay, refreshing (data kept), settled (same data)
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(events[1].refreshing);
    assert!(!events[2].refreshing);
    assert_eq!(events[2].data, events[0].data);
    assert_eq!(events[2].error, None);
}
