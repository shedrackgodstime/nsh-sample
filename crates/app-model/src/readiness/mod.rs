//! Aggregate scope lifecycle contract.
//!
//! Readiness *describes* what completed application data is available
//! for the current scope. It does not grant or deny offline operation:
//! phases such as `Degraded`/`Blocked` are descriptive, and being the
//! current scope (the `ScopeAuthority` question used by commands) is
//! intentionally separate from availability/reconciliation phase.
//!
//! This module deliberately does not own per-section read state:
//! `Query`/`QueryState` remain the one owner of data,
//! loading/empty/error, refreshing, message and retry for each section
//! (see sample-core `queries/state.rs`).
//!
//! The application bootstrap/query coordinator feeds this coordinator
//! with lifecycle events (local-baseline loaded, reconcile started /
//! succeeded / failed). This coordinator is the single owner that:
//! - issues monotonically fresh scope tokens,
//! - invalidates the previous token on scope switch/clear,
//! - ignores stale-token events after a switch/clear,
//! - records only aggregate phase + data availability.
//!
//! It knows nothing about accounts, stores, repositories, queries, or
//! domain types. The host app decides what a namespace means and what
//! work counts as local baseline / reconciliation.
//!
//! # Concurrency / ordering
//!
//! The coordinator is `&mut`-owned; the host must serialize event
//! application, scope begin/clear, and authority checks relative to
//! command execution. `ScopeAuthority` answers only whether a token
//! is current *at check time*. This module alone cannot prevent a
//! scope switch that races an already-started command transaction:
//! the host/runtime must serialize switch-vs-commit or re-verify the
//! token atomically inside the command transaction.

use crate::command::ScopeAuthority;
use crate::diagnostics::{Consistency, InspectionResult};

/// Opaque identity of one issued scope generation.
///
/// A token is bound to the coordinator that issued it (`issuer`):
/// an equal `(namespace, generation)` minted by a *different*
/// coordinator is a different token and is never current here
/// (repair R2-M5). Fields are private — construction is only via
/// `ReadinessCoordinator::begin_scope` (standalone) or the
/// crate-internal `rehydrate_scope` (composition spine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeToken {
    namespace: String,
    generation: u64,
    issuer: u64,
}

static NEXT_ISSUER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl ScopeToken {
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn matches(&self, namespace: &str, generation: u64) -> bool {
        self.namespace == namespace && self.generation == generation
    }
}

/// What completed application data is available for the current scope.
///
/// This is descriptive availability only. `KnownEmpty` is a completed
/// load that found nothing; it is available data truth and is distinct
/// from `Unknown` (no completed load / no available snapshot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataAvailability {
    /// No completed local/authoritative load is being described.
    Unknown,
    /// A load completed and authoritatively found nothing.
    KnownEmpty,
    /// A load completed and data is present.
    KnownPresent,
}

impl DataAvailability {
    pub fn has_available_data(self) -> bool {
        matches!(self, Self::KnownEmpty | Self::KnownPresent)
    }

    pub fn is_unknown(self) -> bool {
        self == Self::Unknown
    }
}

/// Aggregate lifecycle phase for the current scope (if any).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadinessPhase {
    /// No scope is current (never began, or cleared).
    Unscoped,
    /// A scope was issued; local baseline has not been reported yet.
    Starting,
    /// Remote reconciliation is pending/running. Availability may be
    /// `Unknown`, `KnownEmpty`, or `KnownPresent`.
    Reconciling,
    /// Reconciliation succeeded; authoritative availability is known
    /// (`KnownEmpty` or `KnownPresent`).
    Ready,
    /// Latest reconciliation failed/is offline, but completed data
    /// availability exists (`KnownEmpty` or `KnownPresent`).
    Degraded,
    /// Latest reconciliation failed/is offline and availability is
    /// `Unknown`. This is explicitly *not* known-empty data; per-query
    /// state still distinguishes unresolved/loading/error/empty.
    Blocked,
}

/// Complete aggregate snapshot. Deliberately carries no data, error
/// text, refreshing flag, or retry affordance — those belong to Query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessSnapshot {
    pub phase: ReadinessPhase,
    pub scope: Option<ScopeToken>,
    pub availability: DataAvailability,
}

impl ReadinessSnapshot {
    pub fn unscoped() -> Self {
        Self {
            phase: ReadinessPhase::Unscoped,
            scope: None,
            availability: DataAvailability::Unknown,
        }
    }

    pub fn phase(&self) -> ReadinessPhase {
        self.phase
    }

    pub fn current_scope(&self) -> Option<&ScopeToken> {
        self.scope.as_ref()
    }

    pub fn availability(&self) -> DataAvailability {
        self.availability
    }

    /// Completed application data is described as available. Both
    /// `KnownPresent` and `KnownEmpty` count: an empty completed
    /// dataset is available truth, unlike `Unknown`.
    pub fn has_available_data(&self) -> bool {
        self.availability.has_available_data()
            && matches!(
                self.phase,
                ReadinessPhase::Reconciling | ReadinessPhase::Ready | ReadinessPhase::Degraded
            )
    }

    pub fn is_current_scope(&self, namespace: &str, generation: u64) -> bool {
        self.scope
            .as_ref()
            .is_some_and(|token| token.matches(namespace, generation))
            && self.phase != ReadinessPhase::Unscoped
    }
}

/// Single owner of aggregate readiness/scope validity.
#[derive(Clone, Debug)]
pub struct ReadinessCoordinator {
    snapshot: ReadinessSnapshot,
    next_generation: u64,
    issuer: u64,
}

impl Default for ReadinessCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ReadinessCoordinator {
    pub fn new() -> Self {
        Self {
            snapshot: ReadinessSnapshot::unscoped(),
            next_generation: 1,
            issuer: NEXT_ISSUER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn snapshot(&self) -> &ReadinessSnapshot {
        &self.snapshot
    }

    /// Labelled inspection view (Module 9 §7): the whole snapshot
    /// cloned in one read under this coordinator’s exclusive
    /// ownership discipline. A standalone coordinator has no
    /// diagnostic session, so the watermark is honestly `None`;
    /// the composition spine supplies its handle’s watermark via
    /// its own `inspect_readiness`.
    pub fn inspect(&self) -> InspectionResult<ReadinessSnapshot> {
        InspectionResult::new(self.snapshot().clone(), Consistency::PerModuleAtomic, None)
    }

    pub fn current_scope(&self) -> Option<&ScopeToken> {
        self.snapshot.current_scope()
    }

    /// Issue a fresh scope. Any previous token is immediately stale.
    /// Returns `None` for an empty namespace (state unchanged).
    pub fn begin_scope(&mut self, namespace: impl Into<String>) -> Option<ScopeToken> {
        let namespace = namespace.into();
        if namespace.trim().is_empty() {
            return None;
        }
        let generation = self.next_generation;
        self.next_generation += 1;
        let token = ScopeToken {
            namespace,
            generation,
            issuer: self.issuer,
        };
        self.snapshot = ReadinessSnapshot {
            phase: ReadinessPhase::Starting,
            scope: Some(token.clone()),
            availability: DataAvailability::Unknown,
        };
        Some(token)
    }

    /// Rehydrate under a **durable** generation (composition §4.2/§7):
    /// adopt `(namespace, durable_generation)` as current without
    /// issuing a volatile generation, and advance the volatile
    /// counter past it so no future volatile token can collide with
    /// durable records. Additive capability for module 5 — the
    /// frozen volatile sequencer above is unchanged for standalone
    /// hosts. Returns `None` for an empty namespace.
    ///
    /// Visibility: `pub(crate)` (repair R2-M5). Public reachability
    /// let any host-derived coordinator mint tokens equal to spine
    /// handles, forging readiness authority outside the spine.
    /// Composition (same crate) is the only caller; standalone
    /// hosts use `begin_scope` above.
    pub(crate) fn rehydrate_scope(
        &mut self,
        namespace: impl Into<String>,
        durable_generation: u64,
    ) -> Option<ScopeToken> {
        let namespace = namespace.into();
        if namespace.trim().is_empty() || durable_generation == 0 {
            return None;
        }
        self.next_generation = self.next_generation.max(durable_generation + 1);
        let token = ScopeToken {
            namespace,
            generation: durable_generation,
            issuer: self.issuer,
        };
        self.snapshot = ReadinessSnapshot {
            phase: ReadinessPhase::Starting,
            scope: Some(token.clone()),
            availability: DataAvailability::Unknown,
        };
        Some(token)
    }

    /// Invalidate the current scope. Stale-token events are ignored afterwards.
    pub fn clear_scope(&mut self) {
        self.snapshot = ReadinessSnapshot::unscoped();
    }

    /// Report the durable local baseline availability for `token`.
    /// Returns whether the event was accepted for the current scope.
    ///
    /// A report while reconciliation is already running updates
    /// availability in place; it must not by itself claim failure.
    /// A report in `Ready` is a late/out-of-order historical event and
    /// is ignored.
    pub fn baseline_loaded(&mut self, token: &ScopeToken, availability: DataAvailability) -> bool {
        if !self.is_current(token) {
            return false;
        }
        match self.snapshot.phase {
            ReadinessPhase::Starting => {
                self.snapshot.availability = availability;
                self.snapshot.phase = ReadinessPhase::Reconciling;
                true
            }
            ReadinessPhase::Reconciling => {
                self.snapshot.availability = availability;
                true
            }
            ReadinessPhase::Degraded => {
                self.snapshot.availability = availability;
                if !availability.has_available_data() {
                    self.snapshot.phase = ReadinessPhase::Blocked;
                }
                true
            }
            ReadinessPhase::Blocked => {
                self.snapshot.availability = availability;
                if availability.has_available_data() {
                    self.snapshot.phase = ReadinessPhase::Degraded;
                }
                true
            }
            ReadinessPhase::Ready | ReadinessPhase::Unscoped => false,
        }
    }

    /// Mark reconciliation pending/running for `token`.
    pub fn reconcile_started(&mut self, token: &ScopeToken) -> bool {
        if !self.is_current(token) {
            return false;
        }
        match self.snapshot.phase {
            ReadinessPhase::Starting
            | ReadinessPhase::Reconciling
            | ReadinessPhase::Ready
            | ReadinessPhase::Degraded
            | ReadinessPhase::Blocked => {
                self.snapshot.phase = ReadinessPhase::Reconciling;
                true
            }
            ReadinessPhase::Unscoped => false,
        }
    }

    /// Reconciliation succeeded for `token`, yielding the reported
    /// authoritative availability. `Unknown` is contradictory for a
    /// success event and is ignored.
    pub fn reconcile_succeeded(
        &mut self,
        token: &ScopeToken,
        availability: DataAvailability,
    ) -> bool {
        if !self.is_current(token) || availability.is_unknown() {
            return false;
        }
        self.snapshot.availability = availability;
        self.snapshot.phase = ReadinessPhase::Ready;
        true
    }

    /// Reconciliation failed (offline or retryable) for `token`.
    /// Completed availability => `Degraded`; `Unknown` => `Blocked`.
    ///
    /// A failure reported in `Ready` is a late/out-of-order event from
    /// an earlier attempt and is ignored; a current attempt must first
    /// go through `reconcile_started`.
    pub fn reconcile_failed(&mut self, token: &ScopeToken) -> bool {
        if !self.is_current(token) || self.snapshot.phase == ReadinessPhase::Ready {
            return false;
        }
        self.snapshot.phase = if self.snapshot.availability.has_available_data() {
            ReadinessPhase::Degraded
        } else {
            ReadinessPhase::Blocked
        };
        true
    }

    pub fn is_current_scope(&self, namespace: &str, generation: u64) -> bool {
        self.snapshot.is_current_scope(namespace, generation)
    }

    fn is_current(&self, token: &ScopeToken) -> bool {
        self.snapshot
            .current_scope()
            .is_some_and(|current| current == token)
            && self.snapshot.phase != ReadinessPhase::Unscoped
    }
}

/// Intentional composition point: readiness owns which scope token is
/// current, so it answers command scope validity. Phase/availability
/// do not gate commands here; a current token in any scoped phase is
/// active for identity purposes.
impl ScopeAuthority for ReadinessCoordinator {
    fn is_active_generation(&self, namespace: &str, generation: u64) -> bool {
        self.is_current_scope(namespace, generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_starting_reconciling_ready() {
        let mut c = ReadinessCoordinator::new();
        assert_eq!(c.snapshot().phase, ReadinessPhase::Unscoped);

        let token = c.begin_scope("tenant-a").unwrap();
        assert_eq!(c.snapshot().phase, ReadinessPhase::Starting);
        assert_eq!(c.snapshot().availability, DataAvailability::Unknown);
        assert!(!c.snapshot().has_available_data());

        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Reconciling);
        assert!(c.snapshot().has_available_data());

        assert!(c.reconcile_started(&token));
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
        assert!(c.snapshot().has_available_data());
        assert!(c.is_current_scope("tenant-a", token.generation()));
    }

    #[test]
    fn offline_with_usable_baseline_degrades_but_stays_usable() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Degraded);
        assert!(c.snapshot().has_available_data());
        // A later reconcile attempt can recover.
        assert!(c.reconcile_started(&token));
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
    }

    #[test]
    fn offline_without_baseline_is_blocked_not_empty() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::Unknown));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Reconciling);
        assert!(!c.snapshot().has_available_data());
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Blocked);
        assert_eq!(c.snapshot().availability, DataAvailability::Unknown);
    }

    #[test]
    fn failure_before_baseline_report_is_blocked() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Blocked);
    }

    #[test]
    fn begin_scope_invalidates_previous_token() {
        let mut c = ReadinessCoordinator::new();
        let old = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&old, DataAvailability::KnownPresent));

        let current = c.begin_scope("tenant-b").unwrap();
        assert_ne!(old, current);
        assert!(!c.is_current_scope(old.namespace(), old.generation()));
        assert!(c.is_current_scope(current.namespace(), current.generation()));

        // Stale-token events are ignored; new scope state is untouched.
        assert!(!c.reconcile_started(&old));
        assert!(!c.reconcile_succeeded(&old, DataAvailability::KnownPresent));
        assert!(!c.reconcile_failed(&old));
        assert!(!c.baseline_loaded(&old, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Starting);
        assert_eq!(c.snapshot().current_scope(), Some(&current));
    }

    #[test]
    fn same_namespace_rebegin_increments_generation() {
        let mut c = ReadinessCoordinator::new();
        let first = c.begin_scope("tenant-a").unwrap();
        let second = c.begin_scope("tenant-a").unwrap();
        assert_eq!(second.generation(), first.generation() + 1);
        assert!(!c.reconcile_succeeded(&first, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Starting);
    }

    #[test]
    fn clear_scope_wins_and_ignores_stale_events() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        c.clear_scope();
        assert_eq!(c.snapshot().phase, ReadinessPhase::Unscoped);
        assert!(!c.is_current_scope(token.namespace(), token.generation()));
        assert!(!c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Unscoped);

        // Re-beginning never reissues the cleared generation.
        let next = c.begin_scope("tenant-a").unwrap();
        assert_ne!(next.generation(), token.generation());
    }

    #[test]
    fn duplicate_completion_is_idempotent() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
    }

    #[test]
    fn empty_namespace_is_rejected_without_state_change() {
        let mut c = ReadinessCoordinator::new();
        assert!(c.begin_scope("  ").is_none());
        assert_eq!(c.snapshot().phase, ReadinessPhase::Unscoped);
    }

    #[test]
    fn usable_baseline_arriving_after_blocked_degrades() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::Unknown));
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Blocked);
        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Degraded);
        assert!(c.snapshot().has_available_data());
    }

    #[test]
    fn known_empty_baseline_is_available_not_blocked_after_failure() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::KnownEmpty));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Reconciling);
        assert!(c.snapshot().has_available_data());
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Degraded);
        assert_eq!(c.snapshot().availability, DataAvailability::KnownEmpty);
    }

    #[test]
    fn baseline_report_during_reconciling_stays_reconciling() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        assert!(c.reconcile_started(&token));
        // A second/late baseline report updates availability only; it
        // is not evidence that reconciliation failed.
        assert!(c.baseline_loaded(&token, DataAvailability::KnownEmpty));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Reconciling);
        assert_eq!(c.snapshot().availability, DataAvailability::KnownEmpty);
    }

    #[test]
    fn late_failure_after_success_is_ignored() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownPresent));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
        assert!(!c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
        // A fresh attempt must be started before its failure counts.
        assert!(c.reconcile_started(&token));
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Degraded);
    }

    #[test]
    fn success_with_unknown_availability_is_ignored() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(!c.reconcile_succeeded(&token, DataAvailability::Unknown));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Starting);
        assert_eq!(c.snapshot().availability, DataAvailability::Unknown);
    }

    #[test]
    fn reconcile_success_known_empty_is_ready() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.reconcile_succeeded(&token, DataAvailability::KnownEmpty));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Ready);
        assert_eq!(c.snapshot().availability, DataAvailability::KnownEmpty);
        assert!(c.snapshot().has_available_data());
    }

    #[test]
    fn duplicate_failure_is_idempotent() {
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.baseline_loaded(&token, DataAvailability::KnownPresent));
        assert!(c.reconcile_failed(&token));
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Degraded);
    }

    #[test]
    fn current_token_stays_authoritative_in_blocked_phase() {
        // Readiness phase describes availability; scope currency is a
        // separate identity question for command authority.
        let mut c = ReadinessCoordinator::new();
        let token = c.begin_scope("tenant-a").unwrap();
        assert!(c.reconcile_failed(&token));
        assert_eq!(c.snapshot().phase, ReadinessPhase::Blocked);
        assert!(ScopeAuthority::is_active_generation(
            &c,
            token.namespace(),
            token.generation()
        ));
    }
}
