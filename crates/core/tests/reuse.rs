//! Consumer-side reuse proof: a complete other-app wiring in ~20
//! lines against a dummy repository. This is all an app writes; the
//! manager/bus/query machinery above it is library code.

use sample_core::queries::{ChangeBus, Query, QueryManager, Status};
use std::sync::{Arc, Mutex};

struct Counter {
    value: Mutex<u32>,
    bus: ChangeBus<String>,
}

/// The query defined once: observe() maintains it for consumers,
/// execute() runs it once for internal reads.
struct CountQuery;

impl Query<Counter, String> for CountQuery {
    type Output = u32;

    fn dependencies(&self) -> Vec<String> {
        vec!["count".to_string()]
    }

    fn execute(&self, repo: &Counter) -> Result<Option<u32>, String> {
        repo.load()
    }
}

impl Counter {
    fn load(&self) -> Result<Option<u32>, String> {
        Ok(Some(*self.value.lock().unwrap()))
    }

    fn bump(&self) {
        *self.value.lock().unwrap() += 1;
        self.bus.publish(vec!["count".to_string()]);
    }
}

#[test]
fn generic_manager_serves_a_foreign_repository() {
    let bus = ChangeBus::new();
    let repo = Arc::new(Counter {
        value: Mutex::new(0),
        bus: bus.clone(),
    });
    let manager = QueryManager::new(repo.clone(), bus);
    let count = manager.observe(CountQuery);
    manager.load_initial();

    let seen: Arc<Mutex<Vec<Option<u32>>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _sub = count.subscribe(move |s| sink.lock().unwrap().push(s.data));
    assert_eq!(count.snapshot().status, Status::Ready);

    repo.bump();
    repo.bump();
    assert_eq!(*seen.lock().unwrap(), vec![Some(0), Some(1), Some(2)]);

    // Deregistered queries freeze; the repository still advanced.
    manager.unregister(&count);
    repo.bump();
    assert_eq!(count.snapshot().data, Some(2));
    assert_eq!(seen.lock().unwrap().len(), 3);

    // execute(): same definition, one-off result — sees the true
    // current value (3) even though the observed snapshot froze (2),
    // and creates no subscription or publication.
    assert_eq!(manager.execute(CountQuery).unwrap(), Some(3));
    assert_eq!(seen.lock().unwrap().len(), 3);
}

#[test]
fn loader_panic_becomes_query_error_not_caller_panic() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct PanicQuery {
        enabled: Arc<AtomicBool>,
    }
    impl Query<Counter, String> for PanicQuery {
        type Output = u32;

        fn dependencies(&self) -> Vec<String> {
            vec!["count".to_string()]
        }

        fn execute(&self, repo: &Counter) -> Result<Option<u32>, String> {
            if self.enabled.load(Ordering::SeqCst) {
                panic!("loader boom");
            }
            repo.load()
        }
    }

    let bus = ChangeBus::new();
    let repo = Arc::new(Counter {
        value: Mutex::new(7),
        bus: bus.clone(),
    });
    let manager = QueryManager::new(repo.clone(), bus);
    let enabled = Arc::new(AtomicBool::new(true));
    let query = manager.observe(PanicQuery {
        enabled: enabled.clone(),
    });

    // Initial load: panic becomes this query's Error snapshot.
    manager.load_initial();
    let state = query.snapshot();
    assert_eq!(state.status, Status::Error);
    let err = state.error.clone().unwrap();
    assert!(err.contains("panicked"), "{err}");

    // execute(): same isolation, returned as Err.
    let err = manager
        .execute(PanicQuery {
            enabled: enabled.clone(),
        })
        .unwrap_err();
    assert!(err.contains("panicked"), "{err}");

    // Loader fixed: next commit reloads it to Ready.
    enabled.store(false, Ordering::SeqCst);
    repo.bump();
    let state = query.snapshot();
    assert_eq!(state.status, Status::Ready);
    assert_eq!(state.data, Some(8));
}

#[cfg(feature = "tokio-watch")]
#[test]
fn tokio_watch_mirror_tracks_every_publish() {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc as StdArc;
    use std::task::{Context, Poll, Wake};

    fn poll_once<F: Future>(f: &mut Pin<Box<F>>) -> Poll<F::Output> {
        struct Nop;
        impl Wake for Nop {
            fn wake(self: StdArc<Self>) {}
        }
        let waker = std::task::Waker::from(StdArc::new(Nop));
        f.as_mut().poll(&mut Context::from_waker(&waker))
    }

    let bus = ChangeBus::new();
    let repo = Arc::new(Counter {
        value: Mutex::new(0),
        bus: bus.clone(),
    });
    let manager = QueryManager::new(repo.clone(), bus);
    let count = manager.observe(CountQuery);
    manager.load_initial();

    let mut rx = count.watch_receiver();
    assert_eq!(rx.borrow().data, Some(0));

    let mut changed = Box::pin(rx.changed());
    assert!(matches!(poll_once(&mut changed), Poll::Pending));

    repo.bump();
    assert!(matches!(poll_once(&mut changed), Poll::Ready(Ok(()))));
    drop(changed);
    assert_eq!(rx.borrow().data, Some(1));
}
