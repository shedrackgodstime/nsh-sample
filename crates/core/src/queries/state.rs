//! The one snapshot type consumers observe.

/// Lifecycle of one section's display state. `refreshing` is a
/// separate flag on the snapshot, not a status: a section with a
/// prior outcome keeps that status while a refresh runs or fails.
///
/// Frozen semantics (v1) — a caller can rely on every combination:
///
/// | status      | data       | refreshing | error      | meaning                              |
/// |-------------|------------|------------|------------|--------------------------------------|
/// | `Unresolved`| none       | false      | none       | load never ran                       |
/// | `Loading`   | none       | true       | none       | load/refresh running, no outcome yet |
/// | `Ready`     | some       | either     | opt. msg   | usable value (empty list counts)     |
/// | `Empty`     | none       | either     | opt. msg   | load ran, authoritatively nothing    |
/// | `Error`     | none       | false      | some       | load failed, nothing usable exists   |
///
/// `can_retry` is true only for `Error` outcomes that a manual
/// user retry could plausibly fix (online load failure with no
/// usable data). Offline-gated and auto-recovered failures are
/// `false`: reconnection retries automatically, so presentation
/// must not offer a retry for them. Retry is never default —
/// most sections never show one.
///
/// Transitions: loads complete `Unresolved → Ready|Empty|Error`
/// directly (synchronous loaders never publish an intermediate
/// `Loading`; it is observable only as refreshing-with-no-data).
/// `begin_refresh` preserves `Ready`/`Empty`, otherwise enters
/// `Loading`, always with `refreshing=true` and error cleared.
/// A failed refresh keeps data + prior status (`Ready`/`Empty`) or
/// lands in `Error`, with the exact message in `error`. Commit-driven
/// reloads never publish a refreshing intermediate. Identical
/// reloads publish nothing. See `tests/lifecycle.rs`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Load never ran.
    Unresolved,
    /// Load/refresh running, no outcome yet.
    Loading,
    /// A usable value exists (for lists, an empty list counts).
    Ready,
    /// A load ran and authoritatively found nothing.
    Empty,
    /// The latest load failed and no usable value exists.
    Error,
}

/// Complete, internally-consistent snapshot of one query. `data`,
/// `status`, `refreshing` and `error` always change together, so a
/// consumer never reconstructs loading/error from separate booleans.
#[derive(
    Clone,
    Debug,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct QueryState<T> {
    pub data: Option<T>,
    pub status: Status,
    pub refreshing: bool,
    /// Failure message when the latest load/refresh failed.
    pub error: Option<String>,
    /// Rust-owned explanation for an `Empty` outcome (from the
    /// query definition), so presentation never invents copy.
    /// Preserved across refreshes of an empty section. Core also
    /// sets this for transient states (`Loading`, `Refreshing`)
    /// so presentation renders state text verbatim or not at all.
    pub message: Option<String>,
    /// A manual user retry is meaningful for this outcome.
    pub can_retry: bool,
}

impl<T> QueryState<T> {
    pub fn initial() -> Self {
        QueryState {
            data: None,
            status: Status::Unresolved,
            refreshing: false,
            error: None,
            message: None,
            can_retry: false,
        }
    }
}
