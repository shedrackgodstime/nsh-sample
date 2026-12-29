//! Generic snapshot/contract transport (REUSABLE).
//!
//! No app/domain nouns. This module owns only the UI-contract envelope
//! vocab and typed action outcome transport. App-specific DTOs and
//! converters belong in `sample.rs`.

use nsh_core::prelude::*;
use sample_core::app::{Activity, Availability, DataOrigin, Freshness, Problem, QueryState, Recovery};

/// Data availability as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum AvailabilityValue {
    #[default]
    None,
    Empty,
    Partial,
    Full,
}

pub(crate) fn availability_value(v: Availability) -> AvailabilityValue {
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

pub(crate) fn freshness_value(v: Freshness) -> FreshnessValue {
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

pub(crate) fn activity_value(v: Activity) -> ActivityValue {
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

pub(crate) fn problem_value(v: Problem) -> ProblemValue {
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

pub(crate) fn recovery_value(v: Recovery) -> RecoveryValue {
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

pub(crate) fn origin_value(v: DataOrigin) -> OriginValue {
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

/// Generic string-error mapping (detail stays in diagnostics; TS gets typed failure).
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

pub(crate) fn ok_outcome() -> ActionOutcome {
    ActionOutcome {
        kind: ActionOutcomeKind::Success,
        message_key: None,
        value: None,
    }
}

pub(crate) fn ok_outcome_bool(v: bool) -> ActionOutcome {
    ActionOutcome {
        kind: ActionOutcomeKind::Success,
        message_key: None,
        value: Some(v),
    }
}

pub(crate) fn failed_outcome() -> ActionOutcome {
    ActionOutcome {
        kind: ActionOutcomeKind::Failed,
        message_key: None,
        value: None,
    }
}
