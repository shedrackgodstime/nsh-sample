use sample_core::app::{
    Lesson, Profile, RemoteData, RemoteFuture, Status, compose_app, compose_with,
};
use sample_core::{DataKey, DiagnosticCategory, DiagnosticOutcome};
use sample_storage::MemoryStore;
use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

struct UpdatedRemote;

impl RemoteData for UpdatedRemote {
    fn fetch_profile(&self) -> RemoteFuture<Profile> {
        Box::pin(async {
            Ok(Profile {
                id: "u1".to_string(),
                name: "Updated".to_string(),
            })
        })
    }

    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn block_on_ready<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(NoopWake));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("test remote should complete immediately"),
    }
}

#[test]
fn explicit_demo_bootstrap_loads_sample_data() {
    let app = compose_app();
    // Demo bootstrap starts signed out: data sections stay gated
    // until sign-in (placeholder auth), then store-first data shows.
    assert_eq!(app.observe_profile().snapshot().status, Status::Empty);
    app.sign_in("Amina").unwrap();
    let profile = app.observe_profile().snapshot();
    assert_eq!(profile.status, Status::Ready);
    assert_eq!(profile.data.unwrap().name, "Amina");

    let lessons = app.observe_lessons().snapshot();
    assert_eq!(lessons.data.as_ref().unwrap().len(), 2);
    assert!(lessons.data.unwrap()[1].bookmarked);
}

#[test]
fn composition_loads_the_app_and_refresh_is_an_application_operation() {
    let store = Arc::new(MemoryStore::seeded(
        Some(sample_core::app::Session {
            user_id: "u1".to_string(),
            display_name: "Stored".to_string(),
        }),
        Some(Profile {
            id: "u1".to_string(),
            name: "Stored".to_string(),
        }),
        Vec::new(),
        Vec::new(),
    ));
    let app = compose_with(store, Arc::new(UpdatedRemote));

    let initial = app.observe_profile().snapshot();
    assert_eq!(initial.status, Status::Ready);
    assert_eq!(initial.data.as_ref().unwrap().name, "Stored");
    assert!(
        app.observe_diagnostics()
            .snapshot()
            .data
            .unwrap()
            .iter()
            .any(|event| {
                event.category == DiagnosticCategory::Query
                    && event.operation == "profile"
                    && event.outcome == DiagnosticOutcome::Succeeded
            })
    );

    block_on_ready(app.refresh_profile()).unwrap();
    let refreshed = app.observe_profile().snapshot();
    assert_eq!(refreshed.data.unwrap().name, "Updated");
    assert!(!refreshed.refreshing);

    let events = app.observe_diagnostics().snapshot().data.unwrap();
    assert!(events.iter().any(|event| {
        event.category == DiagnosticCategory::Repository
            && event.operation == "save_profile"
            && event.outcome == DiagnosticOutcome::Succeeded
            && event.changed_keys == vec![DataKey::Profile]
    }));
    assert!(events.iter().any(|event| {
        event.category == DiagnosticCategory::Runtime
            && event.operation == "refresh_profile"
            && event.outcome == DiagnosticOutcome::Started
    }));
    assert!(events.iter().any(|event| {
        event.category == DiagnosticCategory::Runtime
            && event.operation == "refresh_profile"
            && event.outcome == DiagnosticOutcome::Succeeded
    }));
}
