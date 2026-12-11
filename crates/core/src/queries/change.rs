//! Change notification between a repository and the manager.
//!
//! Synchronous by design: delivery happens on the writer's call stack
//! (the NSH/engine thread in an embedded app), so when a write call
//! returns, every dependent query already holds the new value.
//! No task, runtime or thread is involved.

use std::sync::{Arc, Mutex};

/// One successful commit's worth of change notification. Carries keys
/// only — never payloads a consumer should trust instead of
/// re-reading through the repository.
#[derive(Clone, Debug)]
pub struct ChangeSet<K> {
    pub revision: u64,
    pub keys: Vec<K>,
}

type Listener<K> = Arc<dyn Fn(&ChangeSet<K>) + Send + Sync>;

struct BusInner<K> {
    next_id: u64,
    revision: u64,
    listeners: Vec<(u64, Listener<K>)>,
}

impl<K> Default for BusInner<K> {
    fn default() -> Self {
        BusInner {
            next_id: 0,
            revision: 0,
            listeners: Vec::new(),
        }
    }
}

pub struct ChangeBus<K> {
    inner: Arc<Mutex<BusInner<K>>>,
}

// Manual impls: deriving would add K: Clone / K: Default bounds the
// bus does not need (it only ever clones an Arc).
impl<K> Clone for ChangeBus<K> {
    fn clone(&self) -> Self {
        ChangeBus {
            inner: self.inner.clone(),
        }
    }
}

impl<K> Default for ChangeBus<K> {
    fn default() -> Self {
        ChangeBus {
            inner: Arc::new(Mutex::new(BusInner::default())),
        }
    }
}

pub struct Subscription<K> {
    bus: ChangeBus<K>,
    id: u64,
}

impl<K> Drop for Subscription<K> {
    fn drop(&mut self) {
        // Recover from a poisoned lock like the rest of the layer: a
        // panicked publisher must not leak this listener forever.
        let mut inner = self
            .bus
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        inner.listeners.retain(|(id, _)| *id != self.id);
    }
}

/// A project's existing commit-notification source, adapted to the
/// manager. Use this when the host project already publishes
/// committed-change notifications from its repository (e.g. a
/// runtime whose `commit()` emits changed keys): translate its key
/// type and revision counter into `ChangeSet<K>` — typically ~15
/// lines — and the manager subscribes without the project adopting
/// `ChangeBus` at all. The returned guard must keep the source
/// alive and unsubscribe on drop.
pub trait ChangeSource<K> {
    type Subscription: Send + 'static;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> Self::Subscription;
}

impl<K: 'static> ChangeSource<K> for ChangeBus<K> {
    type Subscription = Subscription<K>;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> Self::Subscription {
        self.subscribe(listener)
    }
}

impl<K> ChangeBus<K> {
    pub fn new() -> Self {
        ChangeBus::default()
    }

    pub fn subscribe(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> Subscription<K> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let id = inner.next_id;
        inner.next_id += 1;
        inner.listeners.push((id, Arc::new(listener)));
        Subscription {
            bus: self.clone(),
            id,
        }
    }

    pub fn publish(&self, keys: Vec<K>) {
        let (change, listeners) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.revision += 1;
            let change = ChangeSet {
                revision: inner.revision,
                keys,
            };
            let listeners: Vec<Listener<K>> =
                inner.listeners.iter().map(|(_, l)| l.clone()).collect();
            (change, listeners)
        };
        for listener in listeners {
            // Isolate listeners from each other exactly like query
            // dispatch: one panicking listener must not stop the
            // others or unwind the writer that already committed.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&change);
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_panicking_listener_does_not_stop_others_or_the_publisher() {
        let bus = ChangeBus::<String>::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let _bad = bus.subscribe(|_| panic!("listener failure"));
        let _good = bus.subscribe({
            let calls = calls.clone();
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
            }
        });

        bus.publish(vec!["key".to_string()]);

        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropping_a_subscription_recovers_a_poisoned_bus_lock() {
        let bus = ChangeBus::<String>::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sub = bus.subscribe({
            let calls = calls.clone();
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
            }
        });

        // A panic while the bus lock is held poisons it, as a panicking
        // subscriber once could. Dropping must still remove the listener.
        let inner = bus.inner.clone();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = inner.lock().unwrap();
            panic!("poison the bus");
        }));
        assert!(poisoned.is_err());

        drop(sub);
        bus.publish(vec!["key".to_string()]);

        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
