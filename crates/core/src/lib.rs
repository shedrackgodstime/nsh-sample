//! Sample application: the worked example of building an app on
//! `app-model` (the reusable application-state crate).
//!
//! What this crate still owns — the app-specific parts a host
//! supplies to `app-model`:
//! - `repository`: the sole store reader/writer; commits to the
//!   store, THEN publishes changed `DataKey`s on the change bus.
//! - the query definitions below (`SessionQuery`, `ProfileQuery`,
//!   `LessonsQuery`, `BookmarksQuery`, `LessonQuery`): `execute`
//!   reads through the repository, `dependencies` name the keys
//!   that invalidate them. Data queries gate on an existing
//!   session, exactly like the writes in `services`.
//! - `services` (user intent) and `runtime` (background refresh):
//!   validate/decide here, write via the repository; the
//!   `app-model` query manager republishes dependents.
//! - `ports`: host capability types/traits (connectivity, push)
//!   implemented by the host adapter.
//! - `diagnostics`: the bounded, redacted event feed.
//! - `app`: the public facade hosts depend on (`compose_with`).
//!
//! Everything generic — observable queries, the change bus, the
//! query manager, snapshot lifecycles — is `app-model`'s. Adding a
//! section here is one `observe()` registration in `AppCore::new`
//! plus its repository methods and query definition; no new
//! reload/observe plumbing.

pub mod app;
pub mod diagnostics;
pub mod error;
pub mod ports;
pub mod repository;
mod runtime;
mod services;

pub use app_model::query::{
    Activity, Availability, ChangeBus, ChangeSet, DataOrigin, Freshness, ObservableQuery, Problem,
    Query, QueryManager, QueryState, Recovery,
};
pub use app_model::query::{LocalSubscription, Subscription as QuerySubscription};
pub use diagnostics::{
    DIAGNOSTIC_EVENT_LIMIT, DiagnosticCategory, DiagnosticEvent, DiagnosticFeed, DiagnosticOutcome,
};
pub use error::{AppError, AppResult, RepoError};
pub use ports::{Connectivity, PushNotification, PushRegistrar};
pub use repository::{DataKey, Repository};

use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
use sample_storage::Store;
use std::sync::{Arc, Mutex};
use std::time::Instant;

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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushState {
    pub token: Option<String>,
    pub registration_error: Option<String>,
    pub last_press: Option<PushNotification>,
    pub last_notification: Option<PushNotification>,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Human-readable payload of a caught panic, for error reporting.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Publish one value on a standalone observable (host-reported
/// facts not owned by the query manager).
pub(crate) fn publish_value<T: Clone + PartialEq + Send + Sync + 'static>(
    query: &ObservableQuery<T>,
    value: T,
) {
    query.publish(Ok(Some(value)), None);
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
        publish_value(&push, PushState::default());
        let session = obs.observe(SessionQuery);
        let profile = obs.observe(ProfileQuery);
        let lessons = obs.observe(LessonsQuery);
        let bookmarks = obs.observe(BookmarksQuery);

        AppCore {
            diagnostics,
            repo,
            obs,
            session,
            profile,
            lessons,
            bookmarks,
            connectivity: ObservableQuery::new(),
            conn: Arc::new(Mutex::new(ConnState {
                pending_lessons: None,
                pending_profile: None,
            })),
            push_registrar: Mutex::new(None),
            push,
        }
    }

    // --- Host capability ports (implemented in ext, owned here) ---

    /// The connectivity query: no data until the host first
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
        publish_value(&self.connectivity, next.clone());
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
    /// reported, as one observable snapshot (seeded with data).
    pub fn observe_push(&self) -> ObservableQuery<PushState> {
        self.push.clone()
    }

    fn publish_push(&self, update: impl FnOnce(&mut PushState)) {
        let mut next = self.push.snapshot().data.unwrap_or_default();
        update(&mut next);
        publish_value(&self.push, next);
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
