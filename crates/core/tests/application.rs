use sample_core::app::demo::compose_demo;
use sample_core::app::{Lesson, Profile, RemoteData, RemoteFuture, Status, compose_with};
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
    let app = compose_demo();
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

    block_on_ready(app.refresh_profile()).unwrap();
    let refreshed = app.observe_profile().snapshot();
    assert_eq!(refreshed.data.unwrap().name, "Updated");
    assert!(!refreshed.refreshing);
}
