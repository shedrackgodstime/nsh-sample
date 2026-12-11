//! Snapshot types crossing to TSX + conversion from core states.
//! Mechanical mapping only: every field comes from the core
//! snapshot verbatim, so TS can never see a state core didn't publish.

use nsh_core::prelude::*;
use sample_core::app::{
    Bookmark, Connectivity, DataKey, DiagnosticCategory, DiagnosticEvent, DiagnosticOutcome,
    LessonView, Profile, PushNotification, PushState, QueryState, Session, Status as CoreStatus,
};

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
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<ProfileData>,
}

/// A lesson as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonData {
    pub id: String,
    pub title: String,
    pub bookmarked: bool,
}

/// Complete lessons-section snapshot.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LessonsSnapshot {
    pub status: StatusValue,
    pub refreshing: bool,
    pub can_retry: bool,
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
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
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
    pub status: StatusValue,
    pub refreshing: bool,
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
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
    pub status: StatusValue,
    pub refreshing: bool,
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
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
    pub status: StatusValue,
    pub refreshing: bool,
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<PushData>,
}

fn diagnostic_event(event: &DiagnosticEvent) -> DiagnosticEventData {
    DiagnosticEventData {
        sequence: event.sequence,
        elapsed_ms: event.elapsed_ms,
        category: match event.category {
            DiagnosticCategory::Query => CategoryValue::Query,
            DiagnosticCategory::Repository => CategoryValue::Repository,
            DiagnosticCategory::Runtime => CategoryValue::Runtime,
        },
        operation: event.operation.clone(),
        outcome: match event.outcome {
            DiagnosticOutcome::Started => OutcomeValue::Started,
            DiagnosticOutcome::Succeeded => OutcomeValue::Succeeded,
            DiagnosticOutcome::Failed => OutcomeValue::Failed,
        },
        duration_ms: event.duration_ms,
        changed_keys: event
            .changed_keys
            .iter()
            .map(|key| match key {
                DataKey::Session => KeyValue::Session,
                DataKey::Profile => KeyValue::Profile,
                DataKey::Lessons => KeyValue::Lessons,
                DataKey::Bookmarks => KeyValue::Bookmarks,
            })
            .collect(),
    }
}

pub(crate) fn diagnostics_snapshot(
    state: &QueryState<Vec<DiagnosticEvent>>,
) -> DiagnosticsSnapshot {
    DiagnosticsSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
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
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|push| PushData {
            token: push.token.clone(),
            registration_error: push.registration_error.clone(),
            last_press: push.last_press.as_ref().map(push_notification_data),
            last_notification: push
                .last_notification
                .as_ref()
                .map(push_notification_data),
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
    pub status: StatusValue,
    pub refreshing: bool,
    pub can_retry: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub data: Option<SessionData>,
}

pub(crate) fn session_snapshot(state: &QueryState<Session>) -> SessionSnapshot {
    SessionSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|s| SessionData {
            user_id: s.user_id.clone(),
            display_name: s.display_name.clone(),
        }),
    }
}

pub(crate) fn profile_snapshot(state: &QueryState<Profile>) -> ProfileSnapshot {
    ProfileSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|p| ProfileData {
            id: p.id.clone(),
            name: p.name.clone(),
        }),
    }
}

pub(crate) fn lessons_snapshot(state: &QueryState<Vec<LessonView>>) -> LessonsSnapshot {
    LessonsSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|lessons| {
            lessons
                .iter()
                .map(|l| LessonData {
                    id: l.lesson.id.clone(),
                    title: l.lesson.title.clone(),
                    bookmarked: l.bookmarked,
                })
                .collect()
        }),
    }
}

pub(crate) fn bookmarks_snapshot(state: &QueryState<Vec<Bookmark>>) -> BookmarksSnapshot {
    BookmarksSnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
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

pub(crate) fn connectivity_snapshot(state: &QueryState<Connectivity>) -> ConnectivitySnapshot {
    ConnectivitySnapshot {
        status: status_value(state.status),
        refreshing: state.refreshing,
        can_retry: state.can_retry,
        error: state.error.clone(),
        message: state.message.clone(),
        data: state.data.as_ref().map(|c| ConnectivityData {
            online: c.online,
            label: c.label(),
            expensive: c.expensive,
            constrained: c.constrained,
        }),
    }
}
