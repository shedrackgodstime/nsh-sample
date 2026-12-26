//! Capability ports: core owns the contract, the host implements
//! it. Connectivity is pushed in by the host (`set_connectivity`);
//! push registration is delegated to an injected registrar.

use sample_core::{AppCore, Availability, Connectivity, Problem, PushRegistrar};
use sample_domain::{Lesson, Profile, Session};
use sample_storage::MemoryStore;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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

fn loaded() -> AppCore<Arc<MemoryStore>> {
    let store = Arc::new(MemoryStore::seeded(
        Some(Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
        Some(amy()),
        vec![lesson("a")],
        vec![],
    ));
    let core = AppCore::new(store);
    core.load_initial();
    core
}

#[test]
fn offline_gate_skips_fetch_then_reconnect_retries() {
    let core = loaded();
    core.set_connectivity(Connectivity::offline());

    let fetched = Arc::new(AtomicBool::new(false));
    let flag = fetched.clone();
    core.refresh_lessons(move || {
        flag.store(true, Ordering::SeqCst);
        Ok(vec![lesson("remote")])
    })
    .unwrap();

    assert!(
        !fetched.load(Ordering::SeqCst),
        "fetch must not run offline"
    );
    let state = core.observe_lessons().snapshot();
    assert_eq!(
        state.availability,
        Availability::Full,
        "data retained: {state:?}"
    );
    assert_eq!(state.problem, Problem::RefreshDeferred, "{state:?}");
    assert_eq!(state.data.unwrap()[0].lesson.id, "a");

    // Reconnect: the deferred fetch runs and lands.
    core.set_connectivity(Connectivity {
        online: true,
        expensive: false,
        constrained: false,
    });
    assert!(fetched.load(Ordering::SeqCst), "pending fetch retried");
    let state = core.observe_lessons().snapshot();
    assert_eq!(state.data.unwrap()[0].lesson.id, "remote");
    assert_eq!(state.problem, Problem::None);
}

#[test]
fn unknown_connectivity_does_not_gate() {
    // No report yet (host hasn't spoken): refresh proceeds — the
    // request itself is the probe, as with NSH's Unknown kind.
    let core = loaded();
    let fetched = Arc::new(AtomicBool::new(false));
    let flag = fetched.clone();
    core.refresh_lessons(move || {
        flag.store(true, Ordering::SeqCst);
        Ok(vec![lesson("remote")])
    })
    .unwrap();
    assert!(fetched.load(Ordering::SeqCst));
    assert_eq!(
        core.observe_lessons().snapshot().data.unwrap()[0].lesson.id,
        "remote"
    );
}

#[test]
fn failure_while_going_offline_is_retried_on_reconnect() {
    let core = Arc::new(loaded());
    let calls = Arc::new(AtomicUsize::new(0));
    let (calls2, core2) = (calls.clone(), core.clone());
    core.refresh_lessons(move || {
        if calls2.fetch_add(1, Ordering::SeqCst) == 0 {
            // Connection drops mid-request.
            core2.set_connectivity(Connectivity::offline());
            Err("net fail".to_string())
        } else {
            Ok(vec![lesson("remote")])
        }
    })
    .unwrap();

    let state = core.observe_lessons().snapshot();
    assert_ne!(
        state.problem,
        Problem::None,
        "first failure recorded: {state:?}"
    );

    core.set_connectivity(Connectivity {
        online: true,
        expensive: true,
        constrained: false,
    });
    assert_eq!(calls.load(Ordering::SeqCst), 2, "retried exactly once");
    let state = core.observe_lessons().snapshot();
    assert_eq!(state.data.unwrap()[0].lesson.id, "remote");
    assert_eq!(state.problem, Problem::None);
}

#[test]
fn connectivity_query_observes_reported_facts() {
    let core = loaded();
    let conn = core.connectivity();
    assert_eq!(conn.snapshot().availability, Availability::None);

    let seen: Arc<std::sync::Mutex<Vec<Option<bool>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _sub = conn.subscribe(move |s| {
        sink.lock().unwrap().push(s.data.as_ref().map(|c| c.online));
    });

    core.set_connectivity(Connectivity::offline());
    assert_eq!(conn.snapshot().data.unwrap().label(), "Offline");
    core.set_connectivity(Connectivity {
        online: true,
        expensive: false,
        constrained: false,
    });
    assert_eq!(*seen.lock().unwrap(), vec![None, Some(false), Some(true)]);
    // Wording is core's, from semantics only: presentation renders
    // the label verbatim and never sees link kinds.
    assert_eq!(conn.snapshot().data.unwrap().label(), "Online");
}

struct FakeRegistrar {
    calls: Arc<AtomicUsize>,
}

impl PushRegistrar for FakeRegistrar {
    fn register_push(&self) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn connectivity_label_is_semantic_only_and_push_events_recorded() {
    assert_eq!(Connectivity::offline().label(), "Offline");
    assert_eq!(Connectivity::new(true, false, false).label(), "Online");
    assert_eq!(
        Connectivity::new(true, true, true).label(),
        "Online · metered · constrained"
    );
    assert_eq!(
        Connectivity::new(true, true, false).label(),
        "Online · metered"
    );

    let core = loaded();
    core.on_push_registration_failed("service unavailable".to_string());
    assert_eq!(
        core.push_registration_error().as_deref(),
        Some("service unavailable")
    );

    let press = sample_core::PushNotification {
        id: "n1".to_string(),
        thread_id: "chat-7".to_string(),
        payload: "{\"msg\":\"hi\"}".to_string(),
    };
    core.on_push_press(press.clone());
    assert_eq!(core.last_push_press(), Some(press.clone()));

    let note = sample_core::PushNotification {
        id: "n2".to_string(),
        thread_id: String::new(),
        payload: "{}".to_string(),
    };
    core.on_push_notification(note.clone());
    assert_eq!(core.last_push_notification(), Some(note.clone()));

    // The same facts are one observable snapshot, not invisible slots.
    let push = core.observe_push().snapshot();
    let data = push.data.expect("push state seeded");
    assert_eq!(
        data.registration_error.as_deref(),
        Some("service unavailable")
    );
    assert_eq!(data.last_press, Some(press));
    assert_eq!(data.last_notification, Some(note));
}

#[test]
fn push_registrar_delegates_and_absent_is_honest() {
    let core = loaded();
    let err = core.register_push().unwrap_err();
    assert!(err.contains("not configured"), "{err}");

    let calls = Arc::new(AtomicUsize::new(0));
    core.set_push_registrar(Arc::new(FakeRegistrar {
        calls: calls.clone(),
    }));
    core.register_push().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Inbound token delivery from the host adapter.
    assert_eq!(core.push_token(), None);
    core.on_push_token("tok-123".to_string());
    assert_eq!(core.push_token().as_deref(), Some("tok-123"));
}
