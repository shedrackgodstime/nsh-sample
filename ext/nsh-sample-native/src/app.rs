use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

use nsh_core::prelude::*;
use sample_core::app::ComposedApp;

pub(crate) type Application = ComposedApp;

/// The one application instance for this engine, installed once by
/// `Registry::setup` (see `lib.rs`) and shared by the TSX-facing
/// class and the generic Rust components. Generic components read
/// it here; they never receive domain data through TSX.
static SHARED_APP: OnceLock<Arc<Application>> = OnceLock::new();

pub(crate) fn shared_app() -> Arc<Application> {
    SHARED_APP.get_or_init(crate::host::install).clone()
}

/// The application facade exposed to TSX.
/// Methods/bindings live in `bindings/`; construction is wired via `host/`.
#[class]
pub struct NativeApp {
    pub(crate) app: Arc<Application>,
    pub(crate) connectivity_started: Arc<AtomicBool>,
}
