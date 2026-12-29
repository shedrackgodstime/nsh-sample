use std::sync::Arc;
use std::sync::OnceLock;

use sample_core::app::ComposedApp;

pub(crate) type Application = ComposedApp;

/// The one application instance for this engine, installed once by
/// `Registry::setup` (see `lib.rs`) and shared by the generic Rust
/// components. Generic components read it here; they never receive
/// domain data through TSX.
static SHARED_APP: OnceLock<Arc<Application>> = OnceLock::new();

pub(crate) fn shared_app() -> Arc<Application> {
    SHARED_APP.get_or_init(crate::host::install).clone()
}
