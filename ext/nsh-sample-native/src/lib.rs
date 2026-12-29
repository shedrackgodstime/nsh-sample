//! NSH host adapter over the Rust app API (`sample-core`).
//!
//! Contract: this crate translates between NSH and the application API.
//! It owns no use-case orchestration, no domain policy, no store/transport,
//! and no UI state-machine policy.
//!
//! - `bindings/`   — TSX-facing facade methods (thin delegation only)
//! - `snapshots/`  — boundary DTOs (JsObject/PropEnum) + pure conversions
//! - `host/`       — app composition / NSH capability installation
//! - `platform/`   — NSH implementations of app capability ports
//! - `components/` — reusable Rust UI contract components exported to TSX

mod app;
mod bindings;
mod components;
mod host;
mod platform;
mod snapshots;

use nsh_core::prelude::*;

pub(crate) use app::{Application, NativeApp};

/// TSX import surface: `import { ... } from "nsh-sample-native"`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    // Install the one shared application once per engine, before
    // any component runs. Generic components read it via
    // `app::shared_app()`; TSX skin never creates or holds it.
    registry.setup(|| {
        let _ = crate::app::shared_app();
    });
    registry.class::<NativeApp>();
    components::register(registry);
}
