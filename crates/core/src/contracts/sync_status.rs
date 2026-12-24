//! Internal sync status model.
//!
//! Visible to diagnostics / status indicators, not as user error spam.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPhase {
    Idle,
    Pending,
    Syncing,
    Retrying,
    Degraded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncStatus {
    pub phase: SyncPhase,
    pub last_attempt_ms: Option<i64>,
    pub next_retry_ms: Option<i64>,
    pub last_error_code: Option<&'static str>,
}

impl SyncStatus {
    pub fn idle() -> Self {
        Self { phase: SyncPhase::Idle, last_attempt_ms: None, next_retry_ms: None, last_error_code: None }
    }

    pub fn pending() -> Self {
        Self { phase: SyncPhase::Pending, last_attempt_ms: None, next_retry_ms: None, last_error_code: None }
    }

    pub fn syncing(now_ms: i64) -> Self {
        Self { phase: SyncPhase::Syncing, last_attempt_ms: Some(now_ms), next_retry_ms: None, last_error_code: None }
    }

    pub fn retry_scheduled(now_ms: i64, next_retry_ms: i64, code: &'static str) -> Self {
        Self {
            phase: SyncPhase::Retrying,
            last_attempt_ms: Some(now_ms),
            next_retry_ms: Some(next_retry_ms),
            last_error_code: Some(code),
        }
    }

    pub fn degraded(now_ms: i64, next_retry_ms: i64, code: &'static str) -> Self {
        Self {
            phase: SyncPhase::Degraded,
            last_attempt_ms: Some(now_ms),
            next_retry_ms: Some(next_retry_ms),
            last_error_code: Some(code),
        }
    }

    pub fn delivered() -> Self {
        Self::idle()
    }

    pub fn is_user_visible_error(self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_is_internal_not_user_error() {
        let s = SyncStatus::retry_scheduled(100, 5000, "NETWORK");
        assert_eq!(s.phase, SyncPhase::Retrying);
        assert!(!s.is_user_visible_error());
    }

    #[test]
    fn delivered_clears_error() {
        let s = SyncStatus::delivered();
        assert_eq!(s.phase, SyncPhase::Idle);
        assert_eq!(s.last_error_code, None);
    }
}
