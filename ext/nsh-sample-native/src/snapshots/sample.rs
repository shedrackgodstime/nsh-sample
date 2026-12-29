//! SAMPLE APP snapshot/binding mappings (APP-SPECIFIC).
//!
//! Replace this module for a real app. It contains sample domain DTOs,
//! converters, and app-error-to-outcome mapping. Generic envelope/outcome
//! transport lives in `contract.rs`.

use nsh_core::prelude::*;
use sample_core::app::{
    Activity, AppError, Availability, Bookmark, Connectivity, DataOrigin, DiagnosticOutcome,
    EvidenceDetail, EvidenceKind, EvidenceRecord, Freshness, LessonView, Problem, Profile,
    PushNotification, PushState, QueryState, Recovery, Session,
};

use super::contract::{
    ActionOutcome, ActionOutcomeKind, AvailabilityValue, ActivityValue, FreshnessValue, OriginValue,
    ProblemValue, RecoveryValue, activity_value, availability_value, failed_outcome, freshness_value,
    has_data, ok_outcome, ok_outcome_bool, origin_value, problem_value, recovery_value, refreshing,
};

/// The one outcome mapping every sample intent follows. TS never sees a raw
/// error string: core-owned copy crosses verbatim only where core states a
/// user-safe rule/message; anything else is a calm typed failure.
pub(crate) fn outcome<T>(r: Result<T, AppError>) -> ActionOutcome {
    match r {
        Ok(_) => ok_outcome(),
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
        | AppError::Repo(_)) => failed_outcome(),
    }
}

pub(crate) fn outcome_bool(r: Result<bool, AppError>) -> ActionOutcome {
    match r {
        Ok(v) => ok_outcome_bool(v),
        Err(e) => outcome::<bool>(Err(e)),
    }
}

/// A profile as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ProfileData {
    pub id: String,
    pub name: String,
}

/// Complete profile-section snapshot.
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

/// A connectivity fact as shown on screen.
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

/// Diagnostics category as TS sees it.
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum CategoryValue {
    Query,
    Repository,
    Runtime,
}

/// Diagnostics outcome as TS sees it.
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

/// Changed-key as TS sees it (SAMPLE APP keys).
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

/// Push facts as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PushData {
    pub token: Option<String>,
    pub registration_error: Option<String>,
    pub last_press: Option<PushNotificationData>,
    pub last_notification: Option<PushNotificationData>,
}

/// Complete push-section snapshot.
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

/// Complete session-section snapshot.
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
