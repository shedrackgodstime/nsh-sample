//! Error classification boundary.
//!
//! Core decides what may reach UI. Internal/retryable failures go to diagnostics.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    UserActionRequired,
    InternalRetryable,
    InternalBug,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorDecision {
    pub kind: ErrorKind,
    pub show_to_user: bool,
    pub log_diagnostic: bool,
    pub retryable: bool,
}

pub fn classify(code: &str, network_required_now: bool) -> ErrorDecision {
    match code {
        "INVALID_REQUEST" | "VALIDATION" | "UNAUTHENTICATED" | "SIGN_IN_REQUIRED" => ErrorDecision {
            kind: ErrorKind::UserActionRequired,
            show_to_user: true,
            log_diagnostic: false,
            retryable: false,
        },
        "PAYMENT_REQUIRED" | "SUBSCRIPTION_REQUIRED" | "CONTENT_NOT_AVAILABLE" => ErrorDecision {
            kind: ErrorKind::UserActionRequired,
            show_to_user: network_required_now,
            log_diagnostic: true,
            retryable: false,
        },
        "NETWORK" | "TIMEOUT" | "SERVER_UNAVAILABLE" | "SYNC_FAILED" | "SESSION_RESOLVE_FAILED" => {
            ErrorDecision {
                kind: ErrorKind::InternalRetryable,
                show_to_user: false,
                log_diagnostic: true,
                retryable: true,
            }
        }
        _ => ErrorDecision {
            kind: ErrorKind::InternalBug,
            show_to_user: false,
            log_diagnostic: true,
            retryable: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_errors_are_silent_and_retryable() {
        let d = classify("SYNC_FAILED", false);
        assert!(!d.show_to_user);
        assert!(d.log_diagnostic);
        assert!(d.retryable);
    }

    #[test]
    fn session_resolve_failure_is_not_user_error() {
        let d = classify("SESSION_RESOLVE_FAILED", false);
        assert_eq!(d.kind, ErrorKind::InternalRetryable);
        assert!(!d.show_to_user);
    }

    #[test]
    fn validation_is_user_actionable() {
        let d = classify("VALIDATION", false);
        assert!(d.show_to_user);
        assert!(!d.retryable);
    }

    #[test]
    fn payment_only_user_facing_when_action_needs_network_now() {
        let d = classify("PAYMENT_REQUIRED", true);
        assert!(d.show_to_user);
        let d = classify("PAYMENT_REQUIRED", false);
        assert!(!d.show_to_user);
    }
}
