//! Bootstrap/reconciliation contract.
//!
//! One coherent snapshot, atomic apply, stale-session protection.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot<T> {
    pub generation: Generation,
    pub account_id: String,
    pub payload: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyDecision {
    Apply,
    DropStale,
    DropAccountMismatch,
}

pub fn decide_apply<T>(current: Generation, current_account: &str, snap: &Snapshot<T>) -> ApplyDecision {
    if snap.account_id != current_account {
        return ApplyDecision::DropAccountMismatch;
    }
    if snap.generation != current {
        return ApplyDecision::DropStale;
    }
    ApplyDecision::Apply
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootstrapPlan {
    pub load_local_baseline: bool,
    pub reconcile_from_server: bool,
    pub apply_atomically: bool,
    pub publish_once_after_apply: bool,
}

pub fn default_bootstrap_plan(is_online: bool) -> BootstrapPlan {
    BootstrapPlan {
        load_local_baseline: true,
        reconcile_from_server: is_online,
        apply_atomically: true,
        publish_once_after_apply: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_stale_generation() {
        let snap = Snapshot { generation: Generation(1), account_id: "a".into(), payload: () };
        assert_eq!(decide_apply(Generation(2), "a", &snap), ApplyDecision::DropStale);
    }

    #[test]
    fn drops_account_mismatch() {
        let snap = Snapshot { generation: Generation(2), account_id: "a".into(), payload: () };
        assert_eq!(decide_apply(Generation(2), "b", &snap), ApplyDecision::DropAccountMismatch);
    }

    #[test]
    fn applies_current_account_generation() {
        let snap = Snapshot { generation: Generation(2), account_id: "a".into(), payload: 42 };
        assert_eq!(decide_apply(Generation(2), "a", &snap), ApplyDecision::Apply);
    }

    #[test]
    fn offline_plan_uses_local_baseline_without_server_reconcile() {
        let p = default_bootstrap_plan(false);
        assert!(p.load_local_baseline);
        assert!(!p.reconcile_from_server);
        assert!(p.apply_atomically);
    }
}
