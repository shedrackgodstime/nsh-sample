use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use nsh_core::prelude::*;
use sample_core::app::ComposedApp;

pub(crate) type Application = ComposedApp;

/// The application facade exposed to TSX.
/// Methods/bindings live in `bindings/`; construction is wired via `host/`.
#[class]
pub struct NativeApp {
    pub(crate) app: Arc<Application>,
    pub(crate) connectivity_started: Arc<AtomicBool>,
}
