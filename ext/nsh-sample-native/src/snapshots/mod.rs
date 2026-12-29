//! Snapshot types crossing to TSX + conversion from core states.
//! Mechanical mapping only: every field comes from the core
//! snapshot verbatim, so TS can never see a state core didn't publish.
//!
//! The snapshot shape is `app-model`'s query-state contract: typed
//! availability/freshness/activity/problem/recovery/origin plus a
//! core-owned `message_key` text. No raw error strings cross —
//! failures are typed problems; detail lives in diagnostics.

use nsh_core::prelude::*;
use sample_core::app::{
    Activity, AppError, Availability, Bookmark, Connectivity, DataOrigin, DiagnosticOutcome,
    EvidenceDetail, EvidenceKind, EvidenceRecord, Freshness, LessonView, Problem, Profile,
    PushNotification, PushState, QueryState, Recovery, Session,
};

/// Data availability as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum AvailabilityValue {
    #[default]
    None,
    Empty,
    Partial,
    Full,
}

fn availability_value(v: Availability) -> AvailabilityValue {
    match v {
        Availability::None => AvailabilityValue::None,
        Availability::Empty => AvailabilityValue::Empty,
        Availability::Partial => AvailabilityValue::Partial,
        Availability::Full => AvailabilityValue::Full,
    }
}

/// Freshness as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum FreshnessValue {
    #[default]
    Fresh,
    Stale,
    Unknown,
}

fn freshness_value(v: Freshness) -> FreshnessValue {
    match v {
        Freshness::Fresh => FreshnessValue::Fresh,
        Freshness::Stale => FreshnessValue::Stale,
        Freshness::Unknown => FreshnessValue::Unknown,
    }
}

/// Activity as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ActivityValue {
    #[default]
    Idle,
    LoadingInitial,
    Refreshing,
    Warming,
    SyncingLocal,
}

fn activity_value(v: Activity) -> ActivityValue {
    match v {
        Activity::Idle => ActivityValue::Idle,
        Activity::LoadingInitial => ActivityValue::LoadingInitial,
        Activity::Refreshing => ActivityValue::Refreshing,
        Activity::Warming => ActivityValue::Warming,
        Activity::SyncingLocal => ActivityValue::SyncingLocal,
    }
}

/// Problem as TS sees it (typed, user-safe; never raw error text).
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ProblemValue {
    #[default]
    None,
    OfflineNoLocalData,
    RefreshDeferred,
    LoadDeferred,
    ContentUnavailable,
    ActionNeedsConnectivity,
    SyncNeedsAttention,
    UnknownRecoverable,
}

fn problem_value(v: Problem) -> ProblemValue {
    match v {
        Problem::None => ProblemValue::None,
        Problem::OfflineNoLocalData => ProblemValue::OfflineNoLocalData,
        Problem::RefreshDeferred => ProblemValue::RefreshDeferred,
        Problem::LoadDeferred => ProblemValue::LoadDeferred,
        Problem::ContentUnavailable => ProblemValue::ContentUnavailable,
        Problem::ActionNeedsConnectivity => ProblemValue::ActionNeedsConnectivity,
        Problem::SyncNeedsAttention => ProblemValue::SyncNeedsAttention,
        Problem::UnknownRecoverable => ProblemValue::UnknownRecoverable,
    }
}

/// Recovery as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum RecoveryValue {
    #[default]
    None,
    AutoWhenOnline,
    ConnectivityRequired,
    UserActionSafe,
}

fn recovery_value(v: Recovery) -> RecoveryValue {
    match v {
        Recovery::None => RecoveryValue::None,
        Recovery::AutoWhenOnline => RecoveryValue::AutoWhenOnline,
        Recovery::ConnectivityRequired => RecoveryValue::ConnectivityRequired,
        Recovery::UserActionSafe => RecoveryValue::UserActionSafe,
    }
}

/// Data origin as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum OriginValue {
    #[default]
    Unknown,
    Seed,
    LocalCache,
    RemoteApplied,
}

fn origin_value(v: DataOrigin) -> OriginValue {
    match v {
        DataOrigin::Unknown => OriginValue::Unknown,
        DataOrigin::Seed => OriginValue::Seed,
        DataOrigin::LocalCache => OriginValue::LocalCache,
        DataOrigin::RemoteApplied => OriginValue::RemoteApplied,
    }
}

/// Rust-owned derivation: usable content exists iff the core snapshot
/// carries data with full/partial availability. TS never recomputes this.
pub(crate) fn has_data<T>(state: &QueryState<T>) -> bool {
    matches!(
        state.availability,
        Availability::Full | Availability::Partial
    ) && state.data.is_some()
}

/// Rust-owned derivation: a load/refresh is running.
pub(crate) fn refreshing(state_activity: Activity) -> bool {
    matches!(
        state_activity,
        Activity::Refreshing | Activity::LoadingInitial
    )
}

/// The one snapshot envelope Rust UI components accept. Every core
/// section snapshot carries these fields (populated in Rust converters);
/// TS passes the snapshot object through untouched — it cannot fabricate
/// or recompute any field.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SectionEnvelope {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
}

/// Typed action outcome kind (never a raw error string).
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ActionOutcomeKind {
    #[default]
    Success,
    InlineFix,
    StaleIgnored,
    Failed,
}

/// Typed result of a TSX intent call. `message_key` is core-owned copy
/// verbatim when present; `None` lets the Rust ActionNotice fallback speak.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ActionOutcome {
    pub kind: ActionOutcomeKind,
    pub message_key: Option<String>,
    pub value: Option<bool>,
}

/// The one outcome mapping every intent follows. TS never sees a raw
/// error string: core-owned copy crosses verbatim only where core
/// states a user-safe rule/message; anything else is a calm typed
/// failure and the Rust ActionNotice fallback speaks.
pub(crate) fn outcome<T>(r: Result<T, AppError>) -> ActionOutcome {
    match r {
        Ok(_) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: None,
        },
        Err(AppError::Validation(msg)) => ActionOutcome {
            kind: ActionOutcomeKind::InlineFix,
            message_key: Some(msg),
            value: None,
        },
        Err(AppError::NotSignedIn) => ActionOutcome {
            kind: ActionOutcomeKind::InlineFix,
            message_key: Some(AppError::NotSignedIn.to_string()),
            value: None,
        },
        Err(AppError::LessonNotFound(_)) => ActionOutcome {
            kind: ActionOutcomeKind::StaleIgnored,
            message_key: None,
            value: None,
        },
        Err(AppError::CommitFailed(_)
        | AppError::QueryFailed(_)
        | AppError::Repo(_)) => ActionOutcome {
            kind: ActionOutcomeKind::Failed,
            message_key: None,
            value: None,
        },
    }
}

/// Async facade paths still report `Result<(), String>` inside core
/// (disposable sample core); the boundary drops the string — detail
/// lives in diagnostics, TS receives only the typed outcome.
pub(crate) fn outcome_str(r: Result<(), String>) -> ActionOutcome {
    match r {
        Ok(()) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: None,
        },
        Err(_) => ActionOutcome {
            kind: ActionOutcomeKind::Failed,
            message_key: None,
            value: None,
        },
    }
}

pub(crate) fn outcome_bool(r: Result<bool, AppError>) -> ActionOutcome {
    match r {
        Ok(v) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: Some(v),
        },
        Err(e) => outcome::<bool>(Err(e)),
    }
}

/// A profile as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ProfileData {
    pub id: String,
    pub name: String,
}

/// Complete profile-section snapshot. `data` is present whenever a
/// usable profile exists — including while refreshing or after a
/// deferred refresh (`problem` then carries the typed outcome).
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ProfileSnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub data: Option<ProfileData>,
}

/// A lesson as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonData {
    pub id: String,
    pub title: String,
    pub bookmarked: bool,
    /// Rust-owned label for the bookmark toggle (data-dependent copy).
    pub action_label: String,
}

/// Complete lessons-section snapshot.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonsSnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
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
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub data: Option<Vec<BookmarkData>>,
}

/// A connectivity fact as shown on screen. Intentionally has no
/// link-kind field: core's `Connectivity` carries only the
/// semantics core acts on (online/expensive/constrained), and
/// ext does not invent presentation detail beyond core's label.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ConnectivityData {
    pub online: bool,
    pub label: String,
    pub expensive: bool,
    pub constrained: bool,
}

/// Complete connectivity-section snapshot.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ConnectivitySnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub data: Option<ConnectivityData>,
}

/// Diagnostics category as TS sees it (string union, generated
/// from the core enum — the single declaration of this vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum CategoryValue {
    Query,
    Repository,
    Runtime,
}

/// Diagnostics outcome as TS sees it (string union).
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum OutcomeValue {
    Started,
    Succeeded,
    Failed,
    Deferred,
    Rejected,
    Suppressed,
    StaleIgnored,
}

/// Changed-key as TS sees it (string union).
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum KeyValue {
    Session,
    Profile,
    Lessons,
    Bookmarks,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct DiagnosticEventData {
    pub sequence: u64,
    pub elapsed_ms: u64,
    pub category: CategoryValue,
    pub operation: String,
    pub outcome: OutcomeValue,
    pub duration_ms: Option<u64>,
    pub changed_keys: Vec<KeyValue>,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct DiagnosticsSnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub events: Option<Vec<DiagnosticEventData>>,
}

/// A push notification as shown on a debug surface.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PushNotificationData {
    pub id: String,
    pub thread_id: String,
    pub payload: String,
}

/// Push facts as shown on screen: everything the host reported.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PushData {
    pub token: Option<String>,
    pub registration_error: Option<String>,
    pub last_press: Option<PushNotificationData>,
    pub last_notification: Option<PushNotificationData>,
}

/// Complete push-section snapshot (standard section shape).
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PushSnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub data: Option<PushData>,
}

fn key_value(code: &str) -> Option<KeyValue> {
    match code {
        "session" => Some(KeyValue::Session),
        "profile" => Some(KeyValue::Profile),
        "lessons" => Some(KeyValue::Lessons),
        "bookmarks" => Some(KeyValue::Bookmarks),
        _ => None,
    }
}

fn diagnostic_event(event: &EvidenceRecord) -> DiagnosticEventData {
    let (category, operation, changed_keys) = match &event.detail {
        EvidenceDetail::Query(_) => (
            CategoryValue::Query,
            match event.entity.query_label {
                Some(label) => label.to_string(),
                None => "query".to_string(),
            },
            Vec::new(),
        ),
        EvidenceDetail::Host(host) => (
            match host.category_code {
                "query" => CategoryValue::Query,
                "repository" => CategoryValue::Repository,
                _ => CategoryValue::Runtime,
            },
            host.operation.to_string(),
            host.changed_key_codes
                .iter()
                .filter_map(|code| key_value(code))
                .collect(),
        ),
        EvidenceDetail::Command(command) => {
            (CategoryValue::Runtime, command.command.to_string(), Vec::new())
        }
        _ => (
            CategoryValue::Runtime,
            event.module.code().to_string(),
            Vec::new(),
        ),
    };
    DiagnosticEventData {
        sequence: event.stamp.seq,
        elapsed_ms: event.stamp.elapsed_ms,
        category,
        operation,
        outcome: match (event.outcome, event.kind) {
            (Some(DiagnosticOutcome::Succeeded), _) => OutcomeValue::Succeeded,
            (Some(DiagnosticOutcome::Failed), _) => OutcomeValue::Failed,
            (Some(DiagnosticOutcome::Deferred), _) => OutcomeValue::Deferred,
            (Some(DiagnosticOutcome::Rejected), _) => OutcomeValue::Rejected,
            (Some(DiagnosticOutcome::Suppressed), _) => OutcomeValue::Suppressed,
            (Some(DiagnosticOutcome::StaleIgnored), _) => OutcomeValue::StaleIgnored,
            (None, EvidenceKind::Transition) => OutcomeValue::Started,
            (None, _) => OutcomeValue::Succeeded,
        },
        duration_ms: event.duration_ms,
        changed_keys,
    }
}

pub(crate) fn diagnostics_snapshot(
    state: &QueryState<Vec<EvidenceRecord>>,
) -> DiagnosticsSnapshot {
    DiagnosticsSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        events: state
            .data
            .as_ref()
            .map(|events| events.iter().map(diagnostic_event).collect()),
    }
}

fn push_notification_data(notification: &PushNotification) -> PushNotificationData {
    PushNotificationData {
        id: notification.id.clone(),
        thread_id: notification.thread_id.clone(),
        payload: notification.payload.clone(),
    }
}

pub(crate) fn push_snapshot(state: &QueryState<PushState>) -> PushSnapshot {
    PushSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        data: state.data.as_ref().map(|push| PushData {
            token: push.token.clone(),
            registration_error: push.registration_error.clone(),
            last_press: push.last_press.as_ref().map(push_notification_data),
            last_notification: push.last_notification.as_ref().map(push_notification_data),
        }),
    }
}

/// A signed-in session as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SessionData {
    pub user_id: String,
    pub display_name: String,
}

/// Complete session-section snapshot. `data` present iff signed in.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SessionSnapshot {
    pub availability: AvailabilityValue,
    pub freshness: FreshnessValue,
    pub activity: ActivityValue,
    pub problem: ProblemValue,
    pub recovery: RecoveryValue,
    pub origin: OriginValue,
    pub message_key: Option<String>,
    pub has_data: bool,
    pub refreshing: bool,
    pub data: Option<SessionData>,
}

pub(crate) fn session_snapshot(state: &QueryState<Session>) -> SessionSnapshot {
    SessionSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        data: state.data.as_ref().map(|s| SessionData {
            user_id: s.user_id.clone(),
            display_name: s.display_name.clone(),
        }),
    }
}

pub(crate) fn profile_snapshot(state: &QueryState<Profile>) -> ProfileSnapshot {
    ProfileSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        data: state.data.as_ref().map(|p| ProfileData {
            id: p.id.clone(),
            name: p.name.clone(),
        }),
    }
}

pub(crate) fn lessons_snapshot(state: &QueryState<Vec<LessonView>>) -> LessonsSnapshot {
    LessonsSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        data: state.data.as_ref().map(|lessons| {
            lessons
                .iter()
                .map(|l| LessonData {
                    id: l.lesson.id.clone(),
                    title: l.lesson.title.clone(),
                    bookmarked: l.bookmarked,
                    action_label: if l.bookmarked {
                        "Remove".to_string()
                    } else {
                        "Bookmark".to_string()
                    },
                })
                .collect()
        }),
    }
}

pub(crate) fn bookmarks_snapshot(state: &QueryState<Vec<Bookmark>>) -> BookmarksSnapshot {
    BookmarksSnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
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

pub(crate) fn connectivity_snapshot(state: &QueryState<Connectivity>) -> ConnectivitySnapshot {
    ConnectivitySnapshot {
        availability: availability_value(state.availability),
        freshness: freshness_value(state.freshness),
        activity: activity_value(state.activity),
        problem: problem_value(state.problem),
        recovery: recovery_value(state.recovery),
        origin: origin_value(state.origin),
        message_key: state.message_key.clone(),
        has_data: has_data(state),
        refreshing: refreshing(state.activity),
        data: state.data.as_ref().map(|c| ConnectivityData {
            online: c.online,
            label: c.label(),
            expensive: c.expensive,
            constrained: c.constrained,
        }),
    }
}
