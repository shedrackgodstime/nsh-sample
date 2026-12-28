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
//! - `diagnostics` wiring below: one shared `app-model`
//!   diagnostic session (handle + bounded feed) for all producers.
//! - `app`: the public facade hosts depend on (`compose_with`).
//!
//! Everything generic — observable queries, the change bus, the
//! query manager, snapshot lifecycles — is `app-model`'s. Adding a
//! section here is one `observe()` registration in `AppCore::new`
//! plus its repository methods and query definition; no new
//! reload/observe plumbing.

pub mod app;
pub mod error;
pub mod ports;
pub mod repository;
mod runtime;
mod services;

pub use app_model::diagnostics::Module as DiagnosticModule;
pub use app_model::diagnostics::Outcome as DiagnosticOutcome;
pub use app_model::diagnostics::{
    BoundedFeedSink, DiagnosticsHandle, EvidenceDetail, EvidenceKind, EvidenceRecord, HostEvidence,
    Level,
};
pub use app_model::query::{
    Activity, Availability, ChangeBus, ChangeSet, DataOrigin, Freshness, ObservableQuery, Problem,
    Query, QueryManager, QueryState, Recovery,
};
pub use app_model::query::{LocalSubscription, Subscription as QuerySubscription};
pub use error::{AppError, AppResult, RepoError};
pub use ports::{Connectivity, PushNotification, PushRegistrar};
pub use repository::{DataKey, Repository};

use app_model::diagnostics::{
    BuildIdentity, ClockKind, FixedSessionIdSource, LiveSessionIdSource, RealStampSource,
    SessionConfig, SessionHeader, SessionIdSource, SessionKind,
};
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

/// Bounded retained-evidence window for the sample session.
pub(crate) const DIAGNOSTIC_EVENT_LIMIT: usize = 200;

fn data_key_code(key: &DataKey) -> &'static str {
    match key {
        DataKey::Session => "session",
        DataKey::Profile => "profile",
        DataKey::Lessons => "lessons",
        DataKey::Bookmarks => "bookmarks",
    }
}

/// One typed host diagnostic fact (repository/runtime producers).
pub(crate) fn host_evidence(
    category_code: &'static str,
    operation: &'static str,
    kind: EvidenceKind,
    outcome: Option<DiagnosticOutcome>,
    changed_keys: &[DataKey],
    duration_ms: Option<u64>,
) -> EvidenceRecord {
    let mut record = EvidenceRecord::new(
        DiagnosticModule::Host,
        kind,
        match outcome {
            Some(outcome) => outcome.code(),
            None => "started",
        },
        EvidenceDetail::Host(HostEvidence {
            operation,
            category_code,
            changed_key_codes: changed_keys.iter().map(data_key_code).collect(),
        }),
    );
    if let Some(outcome) = outcome {
        record = record.with_outcome(outcome);
    }
    if let Some(duration_ms) = duration_ms {
        record = record.with_duration_ms(duration_ms);
    }
    record
}

/// Honest build identity for the sample session header:
/// version and target are known at compile time; source
/// revision is not reliably available to library code and
/// stays unknown, never guessed.
fn honest_build_identity() -> BuildIdentity {
    BuildIdentity {
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        source_revision: None,
        target: Some(format!(
            "{}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
    }
}

/// The one shared sample diagnostic session: handle + bounded
/// feed, header built from the same values the handle stamps.
pub(crate) fn sample_diagnostic_session() -> (DiagnosticsHandle, Arc<BoundedFeedSink>) {
    sample_diagnostic_session_with(Level::Light, DIAGNOSTIC_EVENT_LIMIT)
}

pub(crate) fn sample_diagnostic_session_with(
    level: Level,
    capacity: usize,
) -> (DiagnosticsHandle, Arc<BoundedFeedSink>) {
    let build = honest_build_identity();
    let id_source = LiveSessionIdSource::default();
    let session_id = id_source.next_id();
    let header = SessionHeader {
        session_id: session_id.clone(),
        kind: SessionKind::Live,
        clock_kind: ClockKind::RealMonotonic,
        level,
        build: build.clone(),
    };
    let feed = Arc::new(BoundedFeedSink::new(header, capacity));
    let config = SessionConfig {
        kind: SessionKind::Live,
        level,
        stamp_source: Arc::new(RealStampSource::new()),
        id_source: Arc::new(FixedSessionIdSource::new(session_id)),
        build,
    };
    let handle = DiagnosticsHandle::new(config, feed.clone());
    (handle, feed)
}

/// Application core. Construct with any `Store` impl; the store and
/// repository are never exposed — only operations and query handles.
pub struct AppCore<S: Store> {
    diagnostic_handle: DiagnosticsHandle,
    diagnostic_feed: Arc<BoundedFeedSink>,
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
        let (handle, feed) = sample_diagnostic_session();
        Self::new_with_diagnostics(store, handle, feed)
    }

    pub(crate) fn new_with_diagnostics(
        store: S,
        diagnostic_handle: DiagnosticsHandle,
        diagnostic_feed: Arc<BoundedFeedSink>,
    ) -> Self {
        let bus = ChangeBus::new();
        let repo = Arc::new(Repository::with_diagnostics(
            store,
            bus.clone(),
            diagnostic_handle.clone(),
        ));
        let obs = QueryManager::new(repo.clone(), bus);
        // One shared diagnostic session for every producer:
        // repository/runtime host records and query-manager
        // publication evidence land in the same bounded feed.
        obs.set_diagnostics(diagnostic_handle.clone());

        let push = ObservableQuery::new();
        publish_value(&push, PushState::default());
        let session = obs.observe(SessionQuery);
        let profile = obs.observe(ProfileQuery);
        let lessons = obs.observe(LessonsQuery);
        let bookmarks = obs.observe(BookmarksQuery);

        AppCore {
            diagnostic_handle,
            diagnostic_feed,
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
            "runtime",
            "push_token",
            EvidenceKind::Outcome,
            Some(DiagnosticOutcome::Succeeded),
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
            "runtime",
            "push_registration_failed",
            EvidenceKind::Outcome,
            Some(DiagnosticOutcome::Failed),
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
            "runtime",
            "push_press",
            EvidenceKind::Outcome,
            Some(DiagnosticOutcome::Succeeded),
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
            "runtime",
            "push_notification",
            EvidenceKind::Outcome,
            Some(DiagnosticOutcome::Succeeded),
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

    pub fn observe_diagnostics(&self) -> ObservableQuery<Vec<EvidenceRecord>> {
        self.diagnostic_feed.observe()
    }

    pub(crate) fn record_diagnostic(
        &self,
        category_code: &'static str,
        operation: &'static str,
        kind: EvidenceKind,
        outcome: Option<DiagnosticOutcome>,
        changed_keys: Vec<DataKey>,
        duration: Option<std::time::Duration>,
    ) {
        self.diagnostic_handle.record(host_evidence(
            category_code,
            operation,
            kind,
            outcome,
            &changed_keys,
            duration.map(|d| d.as_millis() as u64),
        ));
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

    fn identity(&self) -> Option<&'static str> {
        Some("session")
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

    fn identity(&self) -> Option<&'static str> {
        Some("profile")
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

    fn identity(&self) -> Option<&'static str> {
        Some("lessons")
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

    fn identity(&self) -> Option<&'static str> {
        Some("bookmarks")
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

    fn identity(&self) -> Option<&'static str> {
        Some("lesson")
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

#[cfg(test)]
mod tests {
    use super::*;
    use app_model::diagnostics::{EvidenceDetail, Outcome};
    use sample_domain::{Lesson, Profile, Session};
    use sample_storage::MemoryStore;

    #[test]
    fn session_feed_ordering_and_loss_at_capacity() {
        let (handle, feed) = sample_diagnostic_session_with(Level::Light, 3);
        for _ in 0..5 {
            handle.record(host_evidence(
                "runtime",
                "op",
                EvidenceKind::Outcome,
                Some(Outcome::Succeeded),
                &[],
                None,
            ));
        }
        let published = feed.observe().snapshot().data.expect("feed publishes");
        let seqs: Vec<u64> = published.iter().map(|r| r.stamp.seq).collect();
        assert_eq!(seqs, vec![2, 3, 4]);

        let snap = feed.snapshot();
        assert_eq!(snap.counters.received, 5);
        assert_eq!(snap.counters.evicted, 2);
        assert_eq!(snap.counters.rejected, 0);
        assert_eq!(snap.header.session_id, handle.session_id());
        assert_eq!(
            snap.header.build.app_version.as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        assert!(snap.header.build.target.is_some());
        assert_eq!(snap.header.build.source_revision, None);
    }

    #[test]
    fn off_level_session_never_publishes_and_never_stamps() {
        let (handle, feed) = sample_diagnostic_session_with(Level::Off, 3);
        handle.record(host_evidence(
            "repository",
            "save_profile",
            EvidenceKind::Outcome,
            Some(Outcome::Succeeded),
            &[DataKey::Profile],
            None,
        ));
        assert!(feed.observe().snapshot().data.is_none());
        assert_eq!(handle.current_seq(), 0);
        assert!(feed.snapshot().records.is_empty());
    }

    #[test]
    fn app_flow_parity_off_light_full() {
        let seeded = || {
            MemoryStore::seeded(
                Some(Session {
                    user_id: "u1".to_string(),
                    display_name: "Ada".to_string(),
                }),
                Some(Profile {
                    id: "u1".to_string(),
                    name: "Ada".to_string(),
                }),
                vec![Lesson {
                    id: "l1".to_string(),
                    title: "T1".to_string(),
                }],
                Vec::new(),
            )
        };
        let run = |level: Level| {
            let (handle, feed) = sample_diagnostic_session_with(level, DIAGNOSTIC_EVENT_LIMIT);
            let core = AppCore::new_with_diagnostics(seeded(), handle, feed.clone());
            core.load_initial();
            core.refresh_lessons(|| {
                Ok(vec![Lesson {
                    id: "l1".to_string(),
                    title: "T2".to_string(),
                }])
            })
            .unwrap();
            let bookmarked = core.toggle_bookmark("l1").unwrap();
            let snapshots = (
                core.observe_session().snapshot().data,
                core.observe_profile().snapshot().data,
                core.observe_lessons().snapshot().data,
                core.observe_bookmarks().snapshot().data,
            );
            let shape: Vec<_> = feed
                .snapshot()
                .records
                .iter()
                .map(|r| {
                    let name = match &r.detail {
                        EvidenceDetail::Host(host) => host.operation,
                        EvidenceDetail::Query(_) => "query",
                        _ => "?",
                    };
                    (r.module, name, r.outcome)
                })
                .collect();
            (snapshots, bookmarked, shape, feed.snapshot().records)
        };

        let (off_snap, off_bookmarked, off_shape, _) = run(Level::Off);
        let (light_snap, light_bookmarked, light_shape, light_records) = run(Level::Light);
        let (full_snap, full_bookmarked, full_shape, _) = run(Level::Full);

        assert_eq!(off_snap, light_snap);
        assert_eq!(light_snap, full_snap);
        assert_eq!(off_bookmarked, light_bookmarked);
        assert_eq!(light_bookmarked, full_bookmarked);
        assert!(off_shape.is_empty());
        assert_eq!(light_shape, full_shape);
        assert!(light_records.iter().any(|r| {
            matches!(&r.detail, EvidenceDetail::Host(host)
                if host.category_code == "repository"
                    && host.operation == "replace_lessons"
                    && host.changed_key_codes == vec!["lessons"])
        }));
        assert!(light_records.iter().any(|r| {
            r.module == DiagnosticModule::Query
                && r.entity.query_label == Some("lessons")
                && r.outcome == Some(Outcome::Succeeded)
        }));
    }
}
