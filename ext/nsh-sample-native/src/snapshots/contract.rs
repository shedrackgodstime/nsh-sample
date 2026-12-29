//! Generic snapshot/contract transport (REUSABLE, frozen).
//!
//! No app/domain nouns. This module owns only the UI-contract
//! envelope vocabulary and typed action outcome transport used by
//! the generic components. App-specific DTOs/conversions belong
//! in the application core, never here.

use nsh_core::prelude::*;

/// Data availability as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum AvailabilityValue {
    #[default]
    None,
    Empty,
    Partial,
    Full,
}

/// Freshness as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum FreshnessValue {
    #[default]
    Fresh,
    Stale,
    Unknown,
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

/// Recovery as TS sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum RecoveryValue {
    #[default]
    None,
    AutoWhenOnline,
    ConnectivityRequired,
    UserActionSafe,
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

/// The one snapshot envelope Rust UI components accept. Every core
/// section snapshot carries these fields (populated in Rust
/// converters); TS passes the snapshot object through untouched —
/// it cannot fabricate or recompute any field.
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

/// Typed result of a TSX intent call. `message_key` is core-owned
/// copy verbatim when present; `None` lets the Rust ActionNotice
/// fallback speak.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ActionOutcome {
    pub kind: ActionOutcomeKind,
    pub message_key: Option<String>,
    pub value: Option<bool>,
}
