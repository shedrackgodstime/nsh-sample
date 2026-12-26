//! Second independent query adapter: Vec-backed source plus a custom
//! `ChangeSource` hub (not `ChangeBus`), proving the manager works
//! with a host's own commit notifications. No sample types are used.

use app_model::query::{
    Availability, ChangeSet, ChangeSource, ObservableQuery, Query, QueryManager,
};
use std::sync::{Arc, Mutex};

type Listener = Arc<dyn Fn(&ChangeSet<String>) + Send + Sync>;

// --- Custom change hub (host-owned commit notifications) ---

struct HubInner {
    next_id: u64,
    listeners: Vec<(u64, Listener)>,
}

#[derive(Clone)]
struct Hub {
    inner: Arc<Mutex<HubInner>>,
}

struct HubGuard {
    hub: Hub,
    id: u64,
}

impl Drop for HubGuard {
    fn drop(&mut self) {
        self.hub
            .inner
            .lock()
            .unwrap()
            .listeners
            .retain(|(id, _)| *id != self.id);
    }
}

impl Hub {
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HubInner {
                next_id: 0,
                listeners: Vec::new(),
            })),
        }
    }

    fn emit(&self, keys: Vec<String>) {
        let listeners: Vec<Listener> = self
            .inner
            .lock()
            .unwrap()
            .listeners
            .iter()
            .map(|(_, l)| l.clone())
            .collect();
        let change = ChangeSet { revision: 1, keys };
        for listener in listeners {
            listener(&change);
        }
    }
}

impl ChangeSource<String> for Hub {
    type Subscription = HubGuard;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<String>) + Send + Sync + 'static,
    ) -> Self::Subscription {
        let mut inner = self.inner.lock().unwrap();
        let id = inner.next_id;
        inner.next_id += 1;
        inner.listeners.push((id, Arc::new(listener)));
        HubGuard {
            hub: self.clone(),
            id,
        }
    }
}

// --- Vec-backed source ---

struct VecSource {
    rows: Mutex<Vec<String>>,
    hub: Hub,
}

impl VecSource {
    fn push_and_emit(&self, value: &str) {
        self.rows.lock().unwrap().push(value.to_string());
        self.hub.emit(vec!["rows".to_string()]);
    }
    fn count(&self) -> usize {
        self.rows.lock().unwrap().len()
    }
    fn last(&self) -> Option<String> {
        self.rows.lock().unwrap().last().cloned()
    }
}

struct CountQuery;
impl Query<VecSource, String> for CountQuery {
    type Output = usize;
    fn dependencies(&self) -> Vec<String> {
        vec!["rows".to_string()]
    }
    fn execute(&self, source: &VecSource) -> Result<Option<usize>, String> {
        let n = source.count();
        Ok((n > 0).then_some(n))
    }
}

struct LastQuery;
impl Query<VecSource, String> for LastQuery {
    type Output = String;
    fn dependencies(&self) -> Vec<String> {
        vec!["rows".to_string()]
    }
    fn empty_message(&self) -> Option<String> {
        Some("no rows yet".to_string())
    }
    fn execute(&self, source: &VecSource) -> Result<Option<String>, String> {
        Ok(source.last())
    }
}

#[test]
fn custom_source_and_hub_drive_observed_queries() {
    let hub = Hub::new();
    let source = Arc::new(VecSource {
        rows: Mutex::new(Vec::new()),
        hub: hub.clone(),
    });
    let manager = QueryManager::new_with_source(source.clone(), &hub);

    let count: ObservableQuery<usize> = manager.observe(CountQuery);
    let last: ObservableQuery<String> = manager.observe(LastQuery);
    manager.load_initial();

    assert_eq!(count.snapshot().availability, Availability::Empty);
    assert_eq!(last.snapshot().availability, Availability::Empty);
    assert_eq!(last.snapshot().message_key.as_deref(), Some("no rows yet"));

    source.push_and_emit("first");
    assert_eq!(count.snapshot().data, Some(1));
    assert_eq!(last.snapshot().data.as_deref(), Some("first"));

    source.push_and_emit("second");
    assert_eq!(count.snapshot().availability, Availability::Full);
    assert_eq!(count.snapshot().data, Some(2));
    assert_eq!(last.snapshot().data.as_deref(), Some("second"));
}

#[test]
fn one_off_execute_uses_same_definition_without_observing() {
    let hub = Hub::new();
    let source = Arc::new(VecSource {
        rows: Mutex::new(vec!["x".to_string(), "y".to_string()]),
        hub: hub.clone(),
    });
    let manager = QueryManager::new_with_source(source.clone(), &hub);
    assert_eq!(manager.execute(CountQuery).unwrap(), Some(2));
    assert_eq!(manager.execute(LastQuery).unwrap().as_deref(), Some("y"));
}
