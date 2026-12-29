//! NSH host adapter over the Rust app API (`sample-core`).
//!
//! Frozen generic boundary: this crate exports generic components
//! and platform adapters only. It contains no app/domain nouns, no
//! per-domain snapshots/bindings, and no screen logic. New app
//! sections are registered in core; TSX skin places generic
//! components by opaque id.
//!
//! - `snapshots/`  — generic contract transport (envelope/outcome types)
//! - `host/`       — app composition / NSH capability installation
//! - `platform/`   — NSH implementations of app capability ports
//! - `components/` — reusable Rust UI contract components exported to TSX

mod app;
mod components;
mod host;
mod platform;
mod snapshots;

use nsh_core::prelude::*;

pub(crate) use app::Application;

/// TSX import surface: `import { ... } from "nsh-sample-native"`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    // Install the one shared application once per engine, before
    // any component runs. Generic components read it via
    // `app::shared_app()`; TSX skin never creates or holds it.
    registry.setup(|| {
        let _ = crate::app::shared_app();
    });
    components::register(registry);
}
