//! The offline-first problem from chat-with-gpt.txt, proven against
//! the pure core with an in-memory store. No NSH, no network, no UI:
//! a "consumer" here is anything that subscribes to a query — on the
//! other device the NSH adapter will do exactly this subscription and
//! forward each snapshot to TSX.
//!
//! Problem restated: (1) UI shows store data first at open,
//! (2) background arrivals update dependents immediately (no restart),
//! (3) UI-intent writes do the same, (4) each section alone shows
//! loading/error — one section failing never blanks the others,
//! (5) errors are honest: a failed write publishes nothing and is
//! reported to its caller, a failed refresh keeps usable data.

use sample_core::{
    Activity, AppCore, Availability, ObservableQuery, Problem, QueryState, QuerySubscription,
    Recovery,
};
use sample_domain::{Bookmark, Lesson, Profile, Session};
use sample_storage::MemoryStore;
use std::sync::{Arc, Mutex};

fn lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: format!("Lesson {id}"),
    }
}

fn seeded_store() -> MemoryStore {
    MemoryStore::seeded(
        Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
        Some(Profile {
            id: "u1".to_string(),
            name: "Amina".to_string(),
        }),
        vec![lesson("a"), lesson("b")],
        vec![Bookmark {
            lesson_id: "b".to_string(),
        }],
    )
}

type Log<T> = Arc<Mutex<Vec<QueryState<T>>>>;

fn recorder<T: Clone + PartialEq + Send + Sync + 'static>(
    query: &ObservableQuery<T>,
) -> (Log<T>, QuerySubscription<T>) {
    let log: Log<T> = Arc::new(Mutex::new(Vec::new()));
    let sink = log.clone();
    let sub = query.subscribe(move |state| sink.lock().unwrap().push(state.clone()));
    (log, sub)
}

fn len<T>(log: &Log<T>) -> usize {
    log.lock().unwrap().len()
}

#[test]
fn store_first_then_background_arrival_updates_only_dependents() {
    let core = AppCore::new(seeded_store());

    // Before the initial load every section honestly says Unresolved.
    assert_eq!(
        core.observe_lessons().snapshot().availability,
        Availability::None
    );

    // Store-first: cached data is the first thing a consumer sees.
    core.load_initial();
    let (lessons_log, _s1) = recorder(&core.observe_lessons());
    let (profile_log, _s2) = recorder(&core.observe_profile());
    let (bookmarks_log, _s3) = recorder(&core.observe_bookmarks());
    assert_eq!(
        core.observe_lessons().snapshot().availability,
        Availability::Full
    );
    assert_eq!(core.observe_lessons().snapshot().data.unwrap().len(), 2);
    assert_eq!(
        profile_log.lock().unwrap()[0].data.as_ref().unwrap().name,
        "Amina"
    );

    // Background runtime brings new lessons: dependents update at
    // once, in the same call — no restart, no manual refetch.
    core.refresh_lessons(|| Ok(vec![lesson("c")])).unwrap();

    let events = lessons_log.lock().unwrap();
    assert_eq!(events.len(), 3, "replay + refreshing + ready: {events:?}");
    assert_eq!(
        events[1].activity,
        Activity::Refreshing,
        "refresh keeps prior data visible"
    );
    assert_eq!(events[1].data.as_ref().unwrap()[0].lesson.id, "a");
    assert_eq!(events[2].data.as_ref().unwrap()[0].lesson.id, "c");
    assert_eq!(events[2].activity, Activity::Idle);
    assert_eq!(events[2].problem, Problem::None);
    drop(events);

    // Untouched sections received nothing.
    assert_eq!(len(&profile_log), 1);
    assert_eq!(len(&bookmarks_log), 1);
}

#[test]
fn user_intent_write_updates_dependents_immediately() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let (bookmarks_log, _s1) = recorder(&core.observe_bookmarks());
    let (lessons_log, _s2) = recorder(&core.observe_lessons());

    core.bookmark_lesson("a").unwrap();

    // Already updated when the intent returns — not on next app open.
    let state = core.observe_bookmarks().snapshot();
    assert_eq!(state.data.unwrap().len(), 2);
    let events = bookmarks_log.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!(
        events[1]
            .data
            .as_ref()
            .unwrap()
            .iter()
            .any(|b| b.lesson_id == "a")
    );
    drop(events);
    // Lessons legitimately reloads too: its joined `bookmarked`
    // flag flipped. One event, flagged view, no other fields move.
    let lessons_events = lessons_log.lock().unwrap();
    assert_eq!(lessons_events.len(), 2);
    assert!(
        lessons_events[1]
            .data
            .as_ref()
            .unwrap()
            .iter()
            .any(|l| l.lesson.id == "a" && l.bookmarked)
    );
}

#[test]
fn refresh_failure_keeps_data_and_stays_inside_its_section() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let (lessons_log, _s1) = recorder(&core.observe_lessons());
    let (bookmarks_log, _s2) = recorder(&core.observe_bookmarks());

    core.refresh_lessons(|| Err("network unavailable: timeout".to_string()))
        .unwrap();

    let events = lessons_log.lock().unwrap();
    assert_eq!(events.len(), 3);
    let last = &events[2];
    assert_eq!(
        last.availability,
        Availability::Full,
        "usable data must not blank"
    );
    assert_eq!(last.data.as_ref().unwrap().len(), 2, "old data retained");
    assert_eq!(last.problem, Problem::RefreshDeferred);
    assert_eq!(last.recovery, Recovery::AutoWhenOnline);
    assert_eq!(last.activity, Activity::Idle);
    drop(events);
    assert_eq!(len(&bookmarks_log), 1, "other sections unaffected");
}

#[test]
fn failed_write_publishes_nothing_and_reports_to_caller() {
    let store = Arc::new(seeded_store());
    let core = AppCore::new(store.clone());
    core.load_initial();
    let (bookmarks_log, _s1) = recorder(&core.observe_bookmarks());

    store.set_fail_writes(true);
    let err = core.bookmark_lesson("a").unwrap_err();
    assert!(
        err.to_string().contains("store operation failed"),
        "honest operation error, got: {err}"
    );

    assert_eq!(len(&bookmarks_log), 1, "no publication on failed commit");
    let state = core.observe_bookmarks().snapshot();
    assert_eq!(state.data.unwrap().len(), 1, "store data unchanged");
    assert_eq!(
        state.problem,
        Problem::None,
        "query problem is not the operation error"
    );
}

#[test]
fn not_found_is_honest_and_empty_is_not_loading() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let (bookmarks_log, _s1) = recorder(&core.observe_bookmarks());
    let err = core.bookmark_lesson("missing").unwrap_err();
    assert!(err.to_string().contains("'missing'"), "got: {err}");
    assert!(err.to_string().contains("not in the local store"));
    assert_eq!(len(&bookmarks_log), 1, "rejected intent publishes nothing");

    // Empty store, signed out: every section is authoritatively
    // Empty (gated) — none claims Unresolved/Loading or Error.
    // Sign-in ungates: lists become Ready(empty).
    let empty = AppCore::new(MemoryStore::new());
    empty.load_initial();
    let profile = empty.observe_profile().snapshot();
    assert_eq!(profile.availability, Availability::Empty);
    assert_eq!(profile.data, None);
    assert_eq!(profile.problem, Problem::None);
    assert_eq!(
        empty.observe_lessons().snapshot().availability,
        Availability::Empty
    );
    empty.sign_in("Amina").unwrap();
    assert_eq!(
        empty.observe_lessons().snapshot().availability,
        Availability::Full
    );
    assert_eq!(empty.observe_lessons().snapshot().data.unwrap().len(), 0);
}

#[test]
fn late_subscriber_replays_current_and_dropped_one_stops() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let (live_log, _live) = recorder(&core.observe_bookmarks());
    let (dying_log, dying) = recorder(&core.observe_bookmarks());

    core.bookmark_lesson("a").unwrap();
    assert_eq!(len(&live_log), 2);
    assert_eq!(len(&dying_log), 2);

    // Late subscriber immediately sees current truth, not history.
    let (late_log, _late) = recorder(&core.observe_bookmarks());
    assert_eq!(late_log.lock().unwrap()[0].data.as_ref().unwrap().len(), 2);

    drop(dying);
    core.remove_bookmark("a").unwrap();
    assert_eq!(len(&dying_log), 2, "dropped subscription gets nothing");
    assert_eq!(len(&live_log), 3);
    assert_eq!(len(&late_log), 2);
}

#[test]
fn identical_reload_is_deduped() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let (profile_log, _s) = recorder(&core.observe_profile());

    // Re-saving the identical profile commits and publishes, but the
    // resulting snapshot is unchanged — subscribers hear nothing.
    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "Amina".to_string(),
    })
    .unwrap();
    assert_eq!(len(&profile_log), 1);

    core.save_profile(&Profile {
        id: "u1".to_string(),
        name: "Bello".to_string(),
    })
    .unwrap();
    assert_eq!(len(&profile_log), 2);
    assert_eq!(
        profile_log.lock().unwrap()[1].data.as_ref().unwrap().name,
        "Bello"
    );
}

#[test]
fn superseded_refresh_failure_cannot_clobber_newer_state() {
    let core = AppCore::new(seeded_store());
    core.load_initial();
    let lessons = core.observe_lessons();
    let (lessons_log, _s) = recorder(&lessons);

    // A slow refresh begins, then a newer import commits and reloads.
    let stale_token = lessons.begin_refresh();
    core.refresh_lessons(|| Ok(vec![lesson("c")])).unwrap();

    // The slow refresh finally fails — its token is superseded, so
    // the failure must not overwrite the newer Ready state.
    lessons.defer_refresh(stale_token, Problem::LoadDeferred, Recovery::AutoWhenOnline);

    let state = lessons.snapshot();
    assert_eq!(state.availability, Availability::Full);
    assert_eq!(state.data.unwrap()[0].lesson.id, "c");
    assert_eq!(state.problem, Problem::None);
    // events: replay, refreshing(token), ready. The refresh's own
    // begin_refresh is deduped (already refreshing), and the stale
    // fail_refresh adds nothing.
    assert_eq!(len(&lessons_log), 3);
    assert_eq!(lessons_log.lock().unwrap()[2].problem, Problem::None);
    assert_eq!(
        lessons_log.lock().unwrap()[2].data.as_ref().unwrap()[0]
            .lesson
            .id,
        "c"
    );
}

#[test]
fn multi_key_commit_never_shows_torn_sections() {
    let store = MemoryStore::seeded(
        Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
        None,
        vec![lesson("a"), lesson("b")],
        vec![
            Bookmark {
                lesson_id: "a".to_string(),
            },
            Bookmark {
                lesson_id: "b".to_string(),
            },
        ],
    );
    let core = AppCore::new(store);
    core.load_initial();

    // When the lessons listener fires, it reads the bookmarks
    // snapshot at that instant: it must already be the pruned one.
    let bookmarks_handle = core.observe_bookmarks();
    let seen: Arc<Mutex<Vec<(Vec<String>, Vec<String>)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _sub = core.observe_lessons().subscribe(move |s| {
        let lessons_now: Vec<String> = s
            .data
            .as_ref()
            .map(|ls| ls.iter().map(|l| l.lesson.id.clone()).collect())
            .unwrap_or_default();
        let bookmarks_now: Vec<String> = bookmarks_handle
            .snapshot()
            .data
            .as_ref()
            .map(|bs| bs.iter().map(|b| b.lesson_id.clone()).collect())
            .unwrap_or_default();
        sink.lock().unwrap().push((lessons_now, bookmarks_now));
    });

    core.replace_lessons_and_prune_bookmarks(vec![lesson("a")])
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "replay + one atomic update: {seen:?}");
    assert_eq!(seen[1].0, vec!["a".to_string()]);
    assert_eq!(
        seen[1].1,
        vec!["a".to_string()],
        "bookmarks already pruned when lessons notified"
    );
}

#[test]
fn parameterized_query_observes_one_lesson() {
    let core = AppCore::new(seeded_store());
    core.load_initial();

    // Same LessonQuery definition services execute() for validation.
    let one = core.observe_lesson("a");
    let (log, _s) = recorder(&one);
    assert_eq!(
        one.snapshot().data.as_ref().unwrap().lesson.title,
        "Lesson a"
    );

    // Unrelated section writes do not touch it.
    core.bookmark_lesson("b").unwrap();
    assert_eq!(len(&log), 1);

    // Lessons replacement reloads it — first to the new value…
    core.refresh_lessons(|| Ok(vec![lesson("a2"), lesson("b")]))
        .unwrap();
    let state = one.snapshot();
    assert_eq!(state.availability, Availability::Empty, "lesson a is gone");
    assert_eq!(state.data, None);

    // …and dedupe: refreshing again with the same set adds no event
    // beyond the refreshing pair.
    let before = len(&log);
    core.refresh_lessons(|| Ok(vec![lesson("a2"), lesson("b")]))
        .unwrap();
    assert!(len(&log) - before <= 2);
}
