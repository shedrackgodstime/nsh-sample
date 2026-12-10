use super::{ApplicationWith, RemoteData};
use crate::AppCore;
use sample_storage::{MemoryStore, Store};
use std::sync::Arc;

/// Build the application from the chosen store and remote data
/// implementation. Sample defaults live in the separate `demo` module.
pub fn compose_with<S: Store>(store: S, remote: Arc<dyn RemoteData>) -> ApplicationWith<S> {
    let core = AppCore::new(store);
    core.load_initial();
    ApplicationWith::new(core, remote)
}

/// The sample-composed application type (store choice included).
/// Host adapters hold this alias and never name a concrete store.
pub type ComposedApp = ApplicationWith<Arc<MemoryStore>>;

/// Build the sample application: seeded store (from the demo
/// fixtures) + demo remote, via the one `compose_with` entry.
/// Hosts call this neutral factory — demo details stay inside.
pub fn compose_app() -> ComposedApp {
    compose_with(
        super::demo::seeded_store(),
        Arc::new(super::demo::DemoRemote),
    )
}
