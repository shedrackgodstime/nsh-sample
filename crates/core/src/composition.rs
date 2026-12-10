//! Composition: the one entry point that assembles the app.
//!
//! Everything concrete is chosen here and nowhere else: which
//! store backs the repository, how the core is constructed, and
//! the store-first initial load. Host adapters (ext) call
//! `compose()` and receive a ready `ComposedApp` — they never
//! name a store implementation. A real app selects its store
//! here by platform/target (e.g. a file-backed store under a
//! data directory passed in by the host) behind this same entry.

use crate::AppCore;
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::Arc;

/// The composed sample app type.
pub type ComposedApp = AppCore<Arc<MemoryStore>>;

/// Build the app over its store and run the store-first initial
/// load of every section.
pub fn compose() -> ComposedApp {
    let store = Arc::new(MemoryStore::seeded(
        Some(Profile {
            id: "u1".to_string(),
            name: "Amina".to_string(),
        }),
        vec![
            Lesson {
                id: "a".to_string(),
                title: "Lesson a".to_string(),
            },
            Lesson {
                id: "b".to_string(),
                title: "Lesson b".to_string(),
            },
        ],
        vec![Bookmark {
            lesson_id: "b".to_string(),
        }],
    ));
    let core = AppCore::new(store);
    core.load_initial();
    core
}
