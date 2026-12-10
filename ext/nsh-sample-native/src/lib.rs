//! NSH host adapter over the Rust-owned `sample-core` application API.
//! Everything here translates between NSH and the application API:
//!
//! - `snapshots` — JsObject snapshot types + app→TS conversion
//! - `operations` — the TSX-facing binding surface
//! - `platform/` — NSH implementations of application capabilities
//! - `host` — application creation plus NSH capability installation
//!
//! It owns no use-case orchestration or application policy. Replacing
//! NSH means replacing this adapter; the Rust application remains.

mod components;
mod host;
mod operations;
pub mod platform;
mod snapshots;

use nsh_core::prelude::*;
use sample_core::app::demo::DemoApplication;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub(crate) type Application = DemoApplication;

/// The application facade, as TSX sees it. Methods live in
/// `operations.rs`; capability wiring lives in `platform/`.
#[class]
pub struct NativeApp {
    pub(crate) app: Arc<Application>,
    pub(crate) connectivity_started: Arc<AtomicBool>,
}

/// What TSX imports from `nsh-sample-native`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    registry.class::<NativeApp>();
    components::register(registry);
}
