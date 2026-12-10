//! Pure Rust app core. App-specific part: the repository (sole store
//! reader/writer, publishes after commit) and three registered
//! queries. Generic part: the `queries` modules (change bus, query
//! snapshots, manager) — app-agnostic, no store/UI knowledge.
//! Writes live in `services` (user intent) and `runtime` (background).
//!
//! Adding a section is one registration line in `AppCore::new` plus
//! its repository methods — no new reload/observe plumbing.
//!
//! Reuse note: the `queries` modules are the reusable solution and
//! assume the host project already has its storage + repository.
//! This crate's `Repository`/`Store` pair is only this app's
//! fixture implementation of that contract; a project with its own
//! pair (e.g. a gateway + runtime publishing committed keys) keeps
//! both and adopts `queries` via `QueryManager::new_with_source` —
//! see `queries` module docs and `tests/foreign.rs`.

pub mod error;
pub mod queries;
pub mod repository;
mod runtime;
mod services;

pub use error::{AppError, AppResult, RepoError};
pub use repository::{DataKey, Repository};

pub use queries::query::{ObservableQuery, Subscription as QuerySubscription};
pub use queries::{ChangeBus, ChangeSet, Query, QueryManager, QueryState, Status};

use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::Store;
use std::sync::Arc;

/// Application core. Construct with any `Store` impl; the store and
/// repository are never exposed — only operations and query handles.
pub struct AppCore<S: Store> {
    repo: Arc<Repository<S>>,
    obs: QueryManager<Repository<S>, DataKey>,
    profile: ObservableQuery<Profile>,
    lessons: ObservableQuery<Vec<Lesson>>,
    bookmarks: ObservableQuery<Vec<Bookmark>>,
}

impl<S: Store> AppCore<S> {
    pub fn new(store: S) -> Self {
        let bus = ChangeBus::new();
        let repo = Arc::new(Repository::new(store, bus.clone()));
        let obs = QueryManager::new(repo.clone(), bus);

        let profile = obs.observe(ProfileQuery);
        let lessons = obs.observe(LessonsQuery);
        let bookmarks = obs.observe(BookmarksQuery);

        AppCore {
            repo,
            obs,
            profile,
            lessons,
            bookmarks,
        }
    }

    /// Store-first initial load of every section.
    pub fn load_initial(&self) {
        self.obs.load_initial();
    }

    // --- Query handles (what a UI/consumer subscribes to) ---

    pub fn observe_profile(&self) -> ObservableQuery<Profile> {
        self.profile.clone()
    }

    pub fn observe_lessons(&self) -> ObservableQuery<Vec<Lesson>> {
        self.lessons.clone()
    }

    pub fn observe_bookmarks(&self) -> ObservableQuery<Vec<Bookmark>> {
        self.bookmarks.clone()
    }

    /// Observe one lesson by id (parameterized query). Call once and
    /// clone the handle to share it between consumers.
    pub fn observe_lesson(&self, lesson_id: &str) -> ObservableQuery<Lesson> {
        let handle = self.obs.observe(LessonQuery {
            id: lesson_id.to_string(),
        });
        self.obs.load(&handle);
        handle
    }

    /// Stop reloading one query (its snapshot freezes). Consumers
    /// normally just drop their subscriptions instead.
    pub fn unregister_bookmarks(&self) {
        self.obs.unregister(&self.bookmarks);
    }
}

// --- Query definitions: defined once, executed two ways ---
// `observe()` maintains these for UI reads; `execute()` runs the
// same definitions once for internal one-off reads (e.g. validating
// a lesson before bookmarking it lives in `services.rs`).

pub struct ProfileQuery;

impl<S: Store> Query<Repository<S>, DataKey> for ProfileQuery {
    type Output = Profile;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Profile]
    }

    fn empty_message(&self) -> Option<String> {
        Some("No profile saved yet".to_string())
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Profile>, String> {
        repo.get_profile().map_err(|e| e.to_string())
    }
}

pub struct LessonsQuery;

impl<S: Store> Query<Repository<S>, DataKey> for LessonsQuery {
    type Output = Vec<Lesson>;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Lessons]
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Vec<Lesson>>, String> {
        repo.get_lessons().map(Some).map_err(|e| e.to_string())
    }
}

pub struct BookmarksQuery;

impl<S: Store> Query<Repository<S>, DataKey> for BookmarksQuery {
    type Output = Vec<Bookmark>;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Bookmarks]
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Vec<Bookmark>>, String> {
        repo.get_bookmarks().map(Some).map_err(|e| e.to_string())
    }
}

/// One lesson by id. Depends on `Lessons`, so importing/replacing
/// lessons reloads it (to the new value, or authoritatively empty).
pub struct LessonQuery {
    pub id: String,
}

impl<S: Store> Query<Repository<S>, DataKey> for LessonQuery {
    type Output = Lesson;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Lessons]
    }

    fn empty_message(&self) -> Option<String> {
        Some(format!("Lesson {} is not available", self.id))
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Lesson>, String> {
        repo.get_lesson(&self.id).map_err(|e| e.to_string())
    }
}
