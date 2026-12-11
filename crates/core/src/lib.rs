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

pub mod app;
mod copy;
pub mod diagnostics;
pub mod error;
pub mod ports;
pub mod queries;
pub mod repository;
mod runtime;
mod services;
pub mod truth;

pub use copy::UiCopy;

pub use diagnostics::{
    DIAGNOSTIC_EVENT_LIMIT, DiagnosticCategory, DiagnosticEvent, DiagnosticFeed, DiagnosticOutcome,
};
pub use error::{AppError, AppResult, RepoError};
pub use ports::{Connectivity, PushNotification, PushRegistrar};
pub use repository::{DataKey, Repository};

pub use queries::query::{ObservableQuery, Subscription as QuerySubscription};
pub use queries::{ChangeBus, ChangeSet, Query, QueryManager, QueryState, Status};

use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
use sample_storage::Store;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::copy::CopyQuery;

/// Refresh fetchers deferred while offline (retried on
/// reconnect). The connectivity fact itself lives only in the
/// connectivity query — there is no second copy to drift.
pub(crate) struct ConnState {
    pub(crate) pending_lessons: Option<Arc<dyn Fn() -> Result<Vec<Lesson>, String> + Send + Sync>>,
    pub(crate) pending_profile: Option<Arc<dyn Fn() -> Result<Profile, String> + Send + Sync>>,
}

/// Everything the host has ever reported about push, as one
/// observable snapshot: the token, the last registration error,
/// and the last press/notification. Inbound setters publish it;
/// nobody needs a side channel to learn what the slots hold.
#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct PushState {
    pub token: Option<String>,
    pub registration_error: Option<String>,
    pub last_press: Option<PushNotification>,
    pub last_notification: Option<PushNotification>,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Application core. Construct with any `Store` impl; the store and
/// repository are never exposed — only operations and query handles.
pub struct AppCore<S: Store> {
    diagnostics: DiagnosticFeed,
    repo: Arc<Repository<S>>,
    obs: QueryManager<Repository<S>, DataKey>,
    session: ObservableQuery<Session>,
    profile: ObservableQuery<Profile>,
    lessons: ObservableQuery<Vec<LessonView>>,
    bookmarks: ObservableQuery<Vec<Bookmark>>,
    connectivity: ObservableQuery<Connectivity>,
    copy: ObservableQuery<UiCopy>,
    conn: Arc<Mutex<ConnState>>,
    push_registrar: Mutex<Option<Arc<dyn PushRegistrar>>>,
    push: ObservableQuery<PushState>,
}

impl<S: Store> AppCore<S> {
    pub fn new(store: S) -> Self {
        let bus = ChangeBus::new();
        let diagnostics = DiagnosticFeed::new();
        let repo = Arc::new(Repository::with_diagnostics(
            store,
            bus.clone(),
            diagnostics.clone(),
        ));
        let obs = QueryManager::new(repo.clone(), bus);

        let push = ObservableQuery::new();
        push.compute_next(Ok(Some(PushState::default())), None);
        if let Some(notification) = push.activate_pending() {
            push.dispatch(notification);
        }
        let session = obs.observe(SessionQuery);
        let profile = obs.observe(ProfileQuery);
        let lessons = obs.observe(LessonsQuery);
        let bookmarks = obs.observe(BookmarksQuery);
        let copy = obs.observe(CopyQuery);

        AppCore {
            diagnostics,
            repo,
            obs,
            session,
            profile,
            lessons,
            bookmarks,
            connectivity: ObservableQuery::new(),
            copy,
            conn: Arc::new(Mutex::new(ConnState {
                pending_lessons: None,
                pending_profile: None,
            })),
            push_registrar: Mutex::new(None),
            push,
        }
    }

    // --- Host capability ports (implemented in ext, owned here) ---

    /// The connectivity query: `Unresolved` until the host first
    /// reports a fact via `set_connectivity`.
    pub fn connectivity(&self) -> ObservableQuery<Connectivity> {
        self.connectivity.clone()
    }

    /// Inbound port: the host adapter reports a connectivity fact
    /// (from the platform route monitor). Core records it, publishes
    /// it to connectivity observers, and — on an offline→online
    /// transition — retries refreshes deferred while offline.
    pub fn set_connectivity(&self, next: Connectivity) {
        let was_offline = self.known_offline();
        self.connectivity.compute_next(Ok(Some(next.clone())), None);
        if let Some(notification) = self.connectivity.activate_pending() {
            self.connectivity.dispatch(notification);
        }
        if was_offline && next.online {
            let (lessons, profile) = {
                let mut state = lock(&self.conn);
                (state.pending_lessons.take(), state.pending_profile.take())
            };
            if let Some(fetch) = profile {
                let _ = self.refresh_profile_arc(fetch);
            }
            if let Some(fetch) = lessons {
                let _ = self.refresh_lessons_arc(fetch);
            }
        }
    }

    /// Whether the host has reported no network route. Unknown
    /// (not yet reported) counts as online: the request probes.
    pub fn known_offline(&self) -> bool {
        self.connectivity
            .snapshot()
            .data
            .map(|c| !c.online)
            .unwrap_or(false)
    }

    /// Inject the host's push registrar at composition.
    pub fn set_push_registrar(&self, registrar: Arc<dyn PushRegistrar>) {
        *lock(&self.push_registrar) = Some(registrar);
    }

    /// Ask the host to register for push notifications. Honest
    /// error when no registrar was injected.
    pub fn register_push(&self) -> Result<(), String> {
        match lock(&self.push_registrar).clone() {
            Some(registrar) => registrar.register_push(),
            None => Err("push notifications are not configured in this host".to_string()),
        }
    }

    /// The push-state query: every push fact the host has ever
    /// reported, as one observable snapshot (seeded Ready-empty).
    pub fn observe_push(&self) -> ObservableQuery<PushState> {
        self.push.clone()
    }

    fn publish_push(&self, update: impl FnOnce(&mut PushState)) {
        let mut next = self.push.snapshot().data.unwrap_or_default();
        update(&mut next);
        self.push.compute_next(Ok(Some(next)), None);
        if let Some(notification) = self.push.activate_pending() {
            self.push.dispatch(notification);
        }
    }

    /// Inbound port: the host adapter delivers the push token.
    pub fn on_push_token(&self, token: String) {
        self.publish_push(|state| state.token = Some(token));
        self.record_diagnostic(
            DiagnosticCategory::Runtime,
            "push_token",
            DiagnosticOutcome::Succeeded,
            Vec::new(),
            None,
        );
    }

    pub fn push_token(&self) -> Option<String> {
        self.push.snapshot().data.and_then(|state| state.token)
    }

    /// Inbound port: the host reports a registration failure
    /// (message verbatim from the platform service).
    pub fn on_push_registration_failed(&self, message: String) {
        self.publish_push(|state| state.registration_error = Some(message));
        self.record_diagnostic(
            DiagnosticCategory::Runtime,
            "push_registration_failed",
            DiagnosticOutcome::Failed,
            Vec::new(),
            None,
        );
    }

    pub fn push_registration_error(&self) -> Option<String> {
        self.push
            .snapshot()
            .data
            .and_then(|state| state.registration_error)
    }

    /// Inbound port: the user pressed a notification.
    pub fn on_push_press(&self, notification: PushNotification) {
        self.publish_push(|state| state.last_press = Some(notification));
        self.record_diagnostic(
            DiagnosticCategory::Runtime,
            "push_press",
            DiagnosticOutcome::Succeeded,
            Vec::new(),
            None,
        );
    }

    pub fn last_push_press(&self) -> Option<PushNotification> {
        self.push.snapshot().data.and_then(|state| state.last_press)
    }

    /// Inbound port: a notification arrived in front (or woke the
    /// app in the background — recorded identically; handling
    /// policy is a feature decision in core services).
    pub fn on_push_notification(&self, notification: PushNotification) {
        self.publish_push(|state| state.last_notification = Some(notification));
        self.record_diagnostic(
            DiagnosticCategory::Runtime,
            "push_notification",
            DiagnosticOutcome::Succeeded,
            Vec::new(),
            None,
        );
    }

    pub fn last_push_notification(&self) -> Option<PushNotification> {
        self.push
            .snapshot()
            .data
            .and_then(|state| state.last_notification)
    }

    /// Reload the session query now (the retry intent behind the
    /// session section's Retry affordance).
    pub fn reload_session(&self) {
        self.obs.load(&self.session);
    }

    /// Store-first initial load of every section.
    pub fn load_initial(&self) {
        self.obs.load_initial();
    }

    // --- Query handles (what a UI/consumer subscribes to) ---

    pub fn observe_session(&self) -> ObservableQuery<Session> {
        self.session.clone()
    }

    pub fn observe_profile(&self) -> ObservableQuery<Profile> {
        self.profile.clone()
    }

    pub fn observe_lessons(&self) -> ObservableQuery<Vec<LessonView>> {
        self.lessons.clone()
    }

    pub fn observe_bookmarks(&self) -> ObservableQuery<Vec<Bookmark>> {
        self.bookmarks.clone()
    }

    /// The core-owned UI copy section (labels, placeholders, tab captions).
    pub fn observe_copy(&self) -> ObservableQuery<UiCopy> {
        self.copy.clone()
    }

    pub fn observe_diagnostics(&self) -> ObservableQuery<Vec<DiagnosticEvent>> {
        self.diagnostics.observe()
    }

    pub(crate) fn record_diagnostic(
        &self,
        category: DiagnosticCategory,
        operation: &str,
        outcome: DiagnosticOutcome,
        changed_keys: Vec<DataKey>,
        duration: Option<std::time::Duration>,
    ) {
        self.diagnostics
            .record(category, operation, outcome, changed_keys, duration);
    }

    /// Observe one lesson by id (parameterized query). Call once and
    /// clone the handle to share it between consumers.
    pub fn observe_lesson(&self, lesson_id: &str) -> ObservableQuery<LessonView> {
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

/// Whether a session exists in the store. Data queries gate on
/// this: signed-out means authoritatively no user data to show,
/// regardless of what an earlier session left on disk.
fn signed_in<S: Store>(repo: &Repository<S>) -> Result<bool, String> {
    Ok(repo.get_session().map_err(|e| e.to_string())?.is_some())
}

pub struct SessionQuery;

impl<S: Store> Query<Repository<S>, DataKey> for SessionQuery {
    type Output = Session;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Session]
    }

    fn empty_message(&self) -> Option<String> {
        Some("Not signed in".to_string())
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Session>, String> {
        let started = Instant::now();
        let result = repo.get_session().map_err(|e| e.to_string());
        repo.record_query("session", result.is_ok(), started.elapsed());
        result
    }
}

pub struct ProfileQuery;

impl<S: Store> Query<Repository<S>, DataKey> for ProfileQuery {
    type Output = Profile;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Profile, DataKey::Session]
    }

    fn empty_message(&self) -> Option<String> {
        // True whether signed out (gated) or simply no row stored:
        // the message must never assert which.
        Some("No profile available".to_string())
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Profile>, String> {
        let started = Instant::now();
        match signed_in(repo) {
            Ok(false) => {
                repo.record_query("profile", true, started.elapsed());
                return Ok(None);
            }
            Ok(true) => {}
            Err(e) => {
                repo.record_query("profile", false, started.elapsed());
                return Err(e);
            }
        }
        let result = repo.get_profile().map_err(|e| e.to_string());
        repo.record_query("profile", result.is_ok(), started.elapsed());
        result
    }
}

pub struct LessonsQuery;

impl<S: Store> Query<Repository<S>, DataKey> for LessonsQuery {
    type Output = Vec<LessonView>;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Lessons, DataKey::Bookmarks, DataKey::Session]
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Vec<LessonView>>, String> {
        let started = Instant::now();
        match signed_in(repo) {
            Ok(false) => {
                repo.record_query("lessons", true, started.elapsed());
                return Ok(None);
            }
            Ok(true) => {}
            Err(e) => {
                repo.record_query("lessons", false, started.elapsed());
                return Err(e);
            }
        }
        let result = (|| {
            let lessons = repo.get_lessons().map_err(|e| e.to_string())?;
            let bookmarks = repo.get_bookmarks().map_err(|e| e.to_string())?;
            Ok(Some(
                lessons
                    .into_iter()
                    .map(|lesson| LessonView {
                        bookmarked: bookmarks.iter().any(|b| b.lesson_id == lesson.id),
                        lesson,
                    })
                    .collect(),
            ))
        })();
        repo.record_query("lessons", result.is_ok(), started.elapsed());
        result
    }
}

pub struct BookmarksQuery;

impl<S: Store> Query<Repository<S>, DataKey> for BookmarksQuery {
    type Output = Vec<Bookmark>;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Bookmarks, DataKey::Session]
    }

    fn ready_message(&self, data: &Vec<Bookmark>) -> Option<String> {
        Some(format!("{} bookmark(s)", data.len()))
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<Vec<Bookmark>>, String> {
        let started = Instant::now();
        match signed_in(repo) {
            Ok(false) => {
                repo.record_query("bookmarks", true, started.elapsed());
                return Ok(None);
            }
            Ok(true) => {}
            Err(e) => {
                repo.record_query("bookmarks", false, started.elapsed());
                return Err(e);
            }
        }
        let result = repo.get_bookmarks().map(Some).map_err(|e| e.to_string());
        repo.record_query("bookmarks", result.is_ok(), started.elapsed());
        result
    }
}

/// One lesson by id. Depends on `Lessons`, so importing/replacing
/// lessons reloads it (to the new value, or authoritatively empty).
pub struct LessonQuery {
    pub id: String,
}

impl<S: Store> Query<Repository<S>, DataKey> for LessonQuery {
    type Output = LessonView;

    fn dependencies(&self) -> Vec<DataKey> {
        vec![DataKey::Lessons, DataKey::Bookmarks, DataKey::Session]
    }

    fn empty_message(&self) -> Option<String> {
        Some(format!("Lesson {} is not available", self.id))
    }

    fn execute(&self, repo: &Repository<S>) -> Result<Option<LessonView>, String> {
        let started = Instant::now();
        match signed_in(repo) {
            Ok(false) => {
                repo.record_query("lesson", true, started.elapsed());
                return Ok(None);
            }
            Ok(true) => {}
            Err(e) => {
                repo.record_query("lesson", false, started.elapsed());
                return Err(e);
            }
        }
        let result = (|| {
            let lesson = repo.get_lesson(&self.id).map_err(|e| e.to_string())?;
            Ok(match lesson {
                Some(lesson) => {
                    let bookmarks = repo.get_bookmarks().map_err(|e| e.to_string())?;
                    Some(LessonView {
                        bookmarked: bookmarks.iter().any(|b| b.lesson_id == lesson.id),
                        lesson,
                    })
                }
                None => None,
            })
        })();
        repo.record_query("lesson", result.is_ok(), started.elapsed());
        result
    }
}
