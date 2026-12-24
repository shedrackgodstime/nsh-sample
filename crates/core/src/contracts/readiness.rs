//! Account/app readiness lifecycle.
//!
//! Distinguishes "not ready yet" from "empty/broken" and gives
//! UI/core one explicit phase machine. No I/O.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    SignedOut,
    SignedIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    /// No authenticated account. Guest/local-only behavior depends on app policy.
    SignedOut,
    /// Signed in; durable local baseline is being loaded.
    LoadingLocalBaseline,
    /// Local baseline is usable; server reconciliation is running.
    Reconciling,
    /// Account data is coherent and usable.
    Ready,
    /// Local baseline is usable, but server reconciliation failed or is offline.
    /// Background retry is allowed; user is not blocked from local work.
    DegradedOffline,
    /// Signed in but no usable local baseline and reconciliation not completed.
    /// This is a blocking state for account-dependent screens, but it is NOT "empty data".
    BlockedNeedsReconcile,
}

impl Readiness {
    pub fn is_usable_locally(self) -> bool {
        matches!(
            self,
            Readiness::Reconciling | Readiness::Ready | Readiness::DegradedOffline
        )
    }

    pub fn is_blocking(self) -> bool {
        matches!(
            self,
            Readiness::LoadingLocalBaseline | Readiness::BlockedNeedsReconcile
        )
    }

    pub fn can_retry_silently(self) -> bool {
        matches!(self, Readiness::DegradedOffline | Readiness::BlockedNeedsReconcile)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessEvent {
    SignedOut,
    SignedIn,
    LocalBaselineLoaded { has_usable_data: bool },
    ReconcileStarted,
    ReconcileSucceeded,
    ReconcileFailedOffline,
    ReconcileFailedRetryable,
}

pub fn transition(current: Readiness, event: ReadinessEvent) -> Readiness {
    match (current, event) {
        (_, ReadinessEvent::SignedOut) => Readiness::SignedOut,
        (Readiness::SignedOut, ReadinessEvent::SignedIn) => Readiness::LoadingLocalBaseline,
        (Readiness::LoadingLocalBaseline, ReadinessEvent::LocalBaselineLoaded { has_usable_data: true }) => {
            Readiness::Reconciling
        }
        (Readiness::LoadingLocalBaseline, ReadinessEvent::LocalBaselineLoaded { has_usable_data: false }) => {
            Readiness::Reconciling
        }
        (Readiness::Reconciling, ReadinessEvent::ReconcileSucceeded) => Readiness::Ready,
        (Readiness::Reconciling, ReadinessEvent::ReconcileFailedOffline) => Readiness::DegradedOffline,
        (Readiness::Reconciling, ReadinessEvent::ReconcileFailedRetryable) => Readiness::DegradedOffline,
        (Readiness::Ready, ReadinessEvent::ReconcileStarted) => Readiness::Reconciling,
        (Readiness::DegradedOffline, ReadinessEvent::ReconcileStarted) => Readiness::Reconciling,
        (Readiness::DegradedOffline, ReadinessEvent::ReconcileSucceeded) => Readiness::Ready,
        (Readiness::BlockedNeedsReconcile, ReadinessEvent::ReconcileStarted) => Readiness::Reconciling,
        (Readiness::BlockedNeedsReconcile, ReadinessEvent::ReconcileSucceeded) => Readiness::Ready,
        (Readiness::BlockedNeedsReconcile, ReadinessEvent::ReconcileFailedOffline) => Readiness::BlockedNeedsReconcile,
        // stale/duplicate events do not invent states
        (state, _) => state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_loads_then_reconciles_then_ready() {
        let s = transition(Readiness::SignedOut, ReadinessEvent::SignedIn);
        assert_eq!(s, Readiness::LoadingLocalBaseline);
        let s = transition(s, ReadinessEvent::LocalBaselineLoaded { has_usable_data: false });
        assert_eq!(s, Readiness::Reconciling);
        let s = transition(s, ReadinessEvent::ReconcileSucceeded);
        assert_eq!(s, Readiness::Ready);
        assert!(s.is_usable_locally());
        assert!(!s.is_blocking());
    }

    #[test]
    fn offline_reconcile_degrades_but_local_can_be_usable() {
        let s = Readiness::Reconciling;
        let s = transition(s, ReadinessEvent::ReconcileFailedOffline);
        assert_eq!(s, Readiness::DegradedOffline);
        assert!(s.is_usable_locally());
        assert!(s.can_retry_silently());
    }

    #[test]
    fn sign_out_wins_from_any_state() {
        assert_eq!(
            transition(Readiness::Reconciling, ReadinessEvent::SignedOut),
            Readiness::SignedOut
        );
    }

    #[test]
    fn degraded_can_recover_after_retry() {
        let s = transition(Readiness::DegradedOffline, ReadinessEvent::ReconcileStarted);
        assert_eq!(s, Readiness::Reconciling);
        let s = transition(s, ReadinessEvent::ReconcileSucceeded);
        assert_eq!(s, Readiness::Ready);
    }
}
