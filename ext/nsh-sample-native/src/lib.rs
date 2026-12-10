//! Thin NSH adapter over the pure `sample-core`.
//!
//! Owns no application state and no policy: it holds the composed
//! `AppCore`, forwards each query's complete snapshots to TSX
//! subscribers, and exposes core operations as typed methods.
//! All reads go through `queries/` in core; all writes go through
//! core services/runtime into the repository, whose publications
//! reload the queries — this crate only converts and forwards.

use nsh_core::prelude::*;
use sample_core::{AppCore, QueryState, Status as CoreStatus};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::Arc;

/// Lifecycle status as TS sees it (string union).
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum StatusValue {
    Unresolved,
    Loading,
    Ready,
    Empty,
    Error,
}

fn status_value(status: CoreStatus) -> StatusValue {
    match status {
        CoreStatus::Unresolved => StatusValue::Unresolved,
        CoreStatus::Loading => StatusValue::Loading,
        CoreStatus::Ready => StatusValue::Ready,
        CoreStatus::Empty => StatusValue::Empty,
        CoreStatus::Error => StatusValue::Error,
    }
}

/// A profile as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ProfileData {
    pub id: String,
    pub name: String,
}

/// Complete profile-section snapshot. `data` is present whenever a
/// usable profile exists — including while `refreshing` or after a
/// failed refresh (`error` then carries the honest message).
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ProfileSnapshot {
    pub status: StatusValue,
    pub refreshing: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<ProfileData>,
}

/// A lesson as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonData {
    pub id: String,
    pub title: String,
}

/// Complete lessons-section snapshot.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonsSnapshot {
    pub status: StatusValue,
    pub refreshing: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<Vec<LessonData>>,
}

/// A bookmark as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct BookmarkData {
    pub lesson_id: String,
}

/// Complete bookmarks-section snapshot.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct BookmarksSnapshot {
    pub status: StatusValue,
    pub refreshing: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<Vec<BookmarkData>>,
}

fn profile_snapshot(state: &QueryState<Profile>) -> ProfileSnapshot {
    ProfileSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|p| ProfileData {
            id: p.id.clone(),
            name: p.name.clone(),
        }),
    }
}

fn lessons_snapshot(state: &QueryState<Vec<Lesson>>) -> LessonsSnapshot {
    LessonsSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|lessons| {
            lessons
                .iter()
                .map(|l| LessonData {
                    id: l.id.clone(),
                    title: l.title.clone(),
                })
                .collect()
        }),
    }
}

fn bookmarks_snapshot(state: &QueryState<Vec<Bookmark>>) -> BookmarksSnapshot {
    BookmarksSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|bookmarks| {
            bookmarks
                .iter()
                .map(|b| BookmarkData {
                    lesson_id: b.lesson_id.clone(),
                })
                .collect()
        }),
    }
}

fn app_error(e: sample_core::AppError) -> String {
    e.to_string()
}

/// The composed application core, as TSX sees it.
#[class]
pub struct NativeApp {
    core: Arc<AppCore<Arc<MemoryStore>>>,
}

#[class]
impl NativeApp {
    /// Creates the app core over a seeded in-memory store and runs
    /// the store-first initial load of every section.
    pub fn new() -> Self {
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
        let core = Arc::new(AppCore::new(store));
        core.load_initial();
        NativeApp { core }
    }

    /// Subscribes to profile snapshots. The listener is replayed the
    /// current snapshot, then receives every change. The returned
    /// stop function unsubscribes.
    pub fn on_profile(
        &mut self,
        listener: Callback<ProfileSnapshot>,
    ) -> Stop {
        let sub = self
            .core
            .observe_profile()
            .subscribe_local(move |state| listener.post(profile_snapshot(state)));
        Stop::new(move || drop(sub))
    }

    /// Subscribes to lessons snapshots; see `on_profile`.
    pub fn on_lessons(
        &mut self,
        listener: Callback<LessonsSnapshot>,
    ) -> Stop {
        let sub = self
            .core
            .observe_lessons()
            .subscribe_local(move |state| listener.post(lessons_snapshot(state)));
        Stop::new(move || drop(sub))
    }

    /// Subscribes to bookmarks snapshots; see `on_profile`.
    pub fn on_bookmarks(
        &mut self,
        listener: Callback<BookmarksSnapshot>,
    ) -> Stop {
        let sub = self
            .core
            .observe_bookmarks()
            .subscribe_local(move |state| listener.post(bookmarks_snapshot(state)));
        Stop::new(move || drop(sub))
    }

    /// Saves the profile name; resolves when committed locally.
    /// On failure the error message is the core's, unchanged.
    pub fn save_profile(&mut self, name: String) -> Result<(), String> {
        self.core
            .save_profile(&Profile {
                id: "u1".to_string(),
                name,
            })
            .map_err(app_error)
    }

    /// Bookmarks a lesson by id, after validating it exists locally.
    pub fn bookmark_lesson(&mut self, lesson_id: String) -> Result<(), String> {
        self.core.bookmark_lesson(&lesson_id).map_err(app_error)
    }

    /// Removes a bookmark; true when one was removed.
    pub fn remove_bookmark(&mut self, lesson_id: String) -> Result<bool, String> {
        self.core.remove_bookmark(&lesson_id).map_err(app_error)
    }

    /// Refreshes the profile from the remote (demo fetch: returns
    /// the canonical profile). Data stays visible while refreshing;
    /// a failure lands in the profile snapshot's `error`.
    pub fn refresh_profile(&mut self) -> Result<(), String> {
        self.core
            .refresh_profile(|| {
                Ok(Profile {
                    id: "u1".to_string(),
                    name: "Amina".to_string(),
                })
            })
            .map_err(app_error)
    }

    /// Refreshes lessons from the remote (demo fetch returning the
    /// current remote set, including a newly published lesson).
    pub fn refresh_lessons(&mut self) -> Result<(), String> {
        self.core
            .refresh_lessons(|| {
                Ok(vec![
                    Lesson {
                        id: "a".to_string(),
                        title: "Lesson a".to_string(),
                    },
                    Lesson {
                        id: "b".to_string(),
                        title: "Lesson b".to_string(),
                    },
                    Lesson {
                        id: "c".to_string(),
                        title: "Lesson c".to_string(),
                    },
                ])
            })
            .map_err(app_error)
    }
}

/// What TSX imports from `nsh-sample-native`.
#[native_module("nsh-sample-native")]
fn native(registry: &mut Registry) {
    registry.class::<NativeApp>();
}
