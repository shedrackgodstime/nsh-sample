//! Local-first write contract.
//!
//! Core rule: local durable commit defines user-visible success for normal actions.
//! Remote delivery is separate and silent.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommit {
    Committed,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    NotNeeded,
    Enqueued,
    Syncing,
    Delivered,
    RetryScheduled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserFacing {
    Success,
    ActionRequired,
    Silent, // internal/diagnostic only
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteResult {
    pub local: LocalCommit,
    pub delivery: Delivery,
    pub user_facing: UserFacing,
    pub diagnostic: Option<&'static str>,
}

impl WriteResult {
    pub fn saved_locally_enqueued() -> Self {
        Self {
            local: LocalCommit::Committed,
            delivery: Delivery::Enqueued,
            user_facing: UserFacing::Success,
            diagnostic: None,
        }
    }

    pub fn saved_locally_no_remote() -> Self {
        Self {
            local: LocalCommit::Committed,
            delivery: Delivery::NotNeeded,
            user_facing: UserFacing::Success,
            diagnostic: None,
        }
    }

    pub fn rejected_action_required(diag: &'static str) -> Self {
        Self {
            local: LocalCommit::Rejected,
            delivery: Delivery::NotNeeded,
            user_facing: UserFacing::ActionRequired,
            diagnostic: Some(diag),
        }
    }

    pub fn local_commit_then_sync_failure(diag: &'static str) -> Self {
        // IMPORTANT: user already got local success. Sync failure is internal.
        Self {
            local: LocalCommit::Committed,
            delivery: Delivery::RetryScheduled,
            user_facing: UserFacing::Silent,
            diagnostic: Some(diag),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_save_is_success_even_if_sync_later() {
        let r = WriteResult::saved_locally_enqueued();
        assert_eq!(r.local, LocalCommit::Committed);
        assert_eq!(r.user_facing, UserFacing::Success);
    }

    #[test]
    fn sync_failure_does_not_invalidate_local_commit() {
        let r = WriteResult::local_commit_then_sync_failure("push timeout");
        assert_eq!(r.local, LocalCommit::Committed);
        assert_eq!(r.delivery, Delivery::RetryScheduled);
        assert_eq!(r.user_facing, UserFacing::Silent);
    }

    #[test]
    fn validation_failure_is_actionable() {
        let r = WriteResult::rejected_action_required("workspace not found");
        assert_eq!(r.local, LocalCommit::Rejected);
        assert_eq!(r.user_facing, UserFacing::ActionRequired);
    }
}
