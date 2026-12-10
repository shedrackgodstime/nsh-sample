//! Snapshot types crossing to TSX + conversion from core states.
//! Mechanical mapping only: every field comes from the core
//! snapshot verbatim, so TS can never see a state core didn't publish.

use nsh_core::prelude::*;
use sample_core::{Connectivity, LinkKind, QueryState, Status as CoreStatus};
use sample_domain::{Bookmark, LessonView, Profile};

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

/// Link kind as TS sees it (string union).
#[derive(Clone, Copy, Debug, PartialEq, PropEnum)]
pub enum KindValue {
    Wifi,
    Cellular,
    Wired,
    Other,
    None,
    Unknown,
}

/// A connectivity fact as shown on screen.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ConnectivityData {
    pub online: bool,
    pub kind: KindValue,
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
            kind: match c.kind {
                LinkKind::Wifi => KindValue::Wifi,
                LinkKind::Cellular => KindValue::Cellular,
                LinkKind::Wired => KindValue::Wired,
                LinkKind::Other => KindValue::Other,
                LinkKind::None => KindValue::None,
                LinkKind::Unknown => KindValue::Unknown,
            },
            label: c.label(),
            expensive: c.expensive,
            constrained: c.constrained,
        }),
    }
}
