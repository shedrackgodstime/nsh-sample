//! Snapshot types crossing to TSX + conversion from core states.
//!
//! Split by ownership:
//! - `contract`: generic, reusable envelope/outcome transport (no app nouns).
//! - `sample`:   sample-app-specific DTOs/converters/mappings (REPLACE for a real app).

mod contract;
mod sample;

pub use contract::{
    ActionOutcome, ActionOutcomeKind, ActivityValue, AvailabilityValue, FreshnessValue,
    OriginValue, ProblemValue, RecoveryValue, SectionEnvelope,
};

pub(crate) use contract::{
    activity_value, availability_value, freshness_value, has_data, origin_value, problem_value,
    recovery_value, refreshing,
};
pub(crate) use contract::outcome_str;

pub use sample::{
    BookmarkData, BookmarksSnapshot, CategoryValue, ConnectivityData, ConnectivitySnapshot,
    DiagnosticEventData, DiagnosticsSnapshot, KeyValue, LessonData, LessonsSnapshot, OutcomeValue,
    ProfileData, ProfileSnapshot, PushData, PushNotificationData, PushSnapshot, SessionData,
    SessionSnapshot,
};

pub(crate) use sample::{
    bookmarks_snapshot, connectivity_snapshot, diagnostics_snapshot, lessons_snapshot, outcome,
    outcome_bool, profile_snapshot, push_snapshot, session_snapshot,
};
