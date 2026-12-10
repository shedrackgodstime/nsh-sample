//! Thin NSH adapter over the pure `sample-core` — composition and
//! registry only. Everything else lives in focused modules:
//!
//! - `snapshots` — JsObject snapshot types + core→TS conversion
//! - `operations` — the TSX-facing surface (subscriptions + calls)
//! - `platform/` — NSH capability implementations behind core-owned
//!   ports (connectivity, push, …), one file per capability;
//!   generic plumbing only, no app-section knowledge
//! - `demo` — sample-only payload fixtures (deleted with real
//!   transports in a real app)
//!
//! This crate owns no application state and no policy: it holds the
//! composed `ComposedApp` (built by core's `compose()`), forwards
//! its snapshots, and implements the ports core defines. It never
//! names a concrete store — composition lives in core. Replacing
//! NSH means replacing this crate; `crates/` does not change.

mod composition;
mod demo;
mod operations;
pub mod platform;
mod snapshots;

use nsh_core::prelude::*;
use sample_core::ComposedApp;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// The composed application core, as TSX sees it. Methods live in
/// `operations.rs`; capability wiring lives in `platform/`.
#[class]
pub struct NativeApp {
    pub(crate) core: Arc<ComposedApp>,
    pub(crate) connectivity_started: Arc<AtomicBool>,
}

/// What TSX imports from `nsh-sample-native`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    registry.class::<NativeApp>();
}
