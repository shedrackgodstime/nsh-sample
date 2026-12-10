use super::{ApplicationWith, RemoteData};
use crate::AppCore;
use sample_storage::Store;
use std::sync::Arc;

/// Build the application from the chosen store and remote data
/// implementation. Sample defaults live in the separate `demo` module.
pub fn compose_with<S: Store>(store: S, remote: Arc<dyn RemoteData>) -> ApplicationWith<S> {
    let core = AppCore::new(store);
    core.load_initial();
    ApplicationWith::new(core, remote)
}
