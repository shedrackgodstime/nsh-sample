//! Thin NSH adapter over the pure `sample-core` — composition and
//! registry only. Everything else lives in focused modules:
//!
//! - `snapshots` — JsObject snapshot types + core→TS conversion
//! - `operations` — the TSX-facing surface (subscriptions + calls)
//! - `platform/` — NSH capability implementations behind core-owned
//!   ports (connectivity, push, …), one file per capability
//!
//! This crate owns no application state and no policy: it holds the
//! composed `AppCore`, forwards its snapshots, and implements the
//! ports core defines. Replacing NSH means replacing this crate —
//! `crates/` does not change.

mod operations;
pub mod platform;
mod snapshots;

use nsh_core::prelude::*;
use sample_core::AppCore;
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// The composed application core, as TSX sees it. Methods live in
/// `operations.rs`; capability wiring lives in `platform/`.
#[class]
pub struct NativeApp {
    pub(crate) core: Arc<AppCore<Arc<MemoryStore>>>,
    pub(crate) connectivity_started: Arc<AtomicBool>,
}

// --- Sample composition only -------------------------------------
// Demo seed/remote payloads live here and nowhere else in ext.
// A real app replaces this section: construct AppCore over its
// real store (e.g. SQLite under the platform data dir) and fetch
// real payloads in the refresh methods. The adapter shape —
// subscribe, convert, forward — stays identical.

pub(crate) fn demo_profile(name: &str) -> Profile {
    Profile {
        id: "u1".to_string(),
        name: name.to_string(),
    }
}

pub(crate) fn demo_lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: format!("Lesson {id}"),
    }
}

pub(crate) fn demo_lessons() -> Vec<Lesson> {
    vec![demo_lesson("a"), demo_lesson("b")]
}

pub(crate) fn demo_remote_lessons() -> Vec<Lesson> {
    vec![demo_lesson("a"), demo_lesson("b"), demo_lesson("c")]
}

/// The composition root: the ONLY place in ext that names a
/// concrete store or wires platform capabilities into core.
/// (A real app constructs the same `AppCore` over its real store
/// here; nothing else in ext changes.)
pub(crate) fn compose_app() -> Arc<AppCore<Arc<MemoryStore>>> {
    let store = Arc::new(MemoryStore::seeded(
        Some(demo_profile("Amina")),
        demo_lessons(),
        vec![Bookmark {
            lesson_id: "b".to_string(),
        }],
    ));
    let core = Arc::new(AppCore::new(store));
    core.load_initial();
    core.set_push_registrar(platform::push::registrar(core.clone()));
    platform::push::start_events(core.clone());
    core
}

/// What TSX imports from `nsh-sample-native`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    registry.class::<NativeApp>();
}
