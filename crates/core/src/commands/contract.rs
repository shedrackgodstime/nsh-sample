/// Stable command identity. Use a stable constant per command type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommandId(pub &'static str);

/// Command category. Only LocalFirstMutation is implemented in this prototype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandCategory {
    /// Local commit is the success boundary. Delivery is separate.
    LocalFirstMutation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalCommit {
    Committed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryState {
    NotNeeded,
    /// Delivery intent was atomically enqueued with the local commit.
    Enqueued,
    /// Same command identity was already committed/enqueued before.
    AlreadyEnqueued,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectionKind {
    /// Caller can fix input/state.
    Actionable,
    /// Command is not allowed in current state (e.g. auth/scope). Still explicit.
    Preconditions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejection {
    pub command: CommandId,
    pub kind: RejectionKind,
    /// Stable machine code; not UI copy.
    pub code: &'static str,
}

impl Rejection {
    pub fn actionable(command: CommandId, code: &'static str) -> Self {
        Self {
            command,
            kind: RejectionKind::Actionable,
            code,
        }
    }

    pub fn precondition(command: CommandId, code: &'static str) -> Self {
        Self {
            command,
            kind: RejectionKind::Preconditions,
            code,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandFailureKind {
    /// Local commit/transaction failed. No success was returned.
    LocalCommitFailed,
    /// Executor/internal invariant failed before/around commit.
    Internal,
}

/// Internal/local failure. Not a delivery failure after commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandFailure {
    pub command: CommandId,
    pub kind: CommandFailureKind,
    /// Stable machine code; not UI copy.
    pub code: &'static str,
}

impl CommandFailure {
    pub fn local_commit(command: CommandId, code: &'static str) -> Self {
        Self {
            command,
            kind: CommandFailureKind::LocalCommitFailed,
            code,
        }
    }

    pub fn internal(command: CommandId, code: &'static str) -> Self {
        Self {
            command,
            kind: CommandFailureKind::Internal,
            code,
        }
    }
}

/// Typed error from the mutation phase (inside transaction).
/// Distinguishes actionable domain rejection from internal failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MutationError {
    Rejected(Rejection),
    Failed(CommandFailure),
}

impl MutationError {
    pub fn rejection(command: CommandId, code: &'static str) -> Self {
        Self::Rejected(Rejection::actionable(command, code))
    }

    pub fn precondition(command: CommandId, code: &'static str) -> Self {
        Self::Rejected(Rejection::precondition(command, code))
    }

    pub fn internal(command: CommandId, code: &'static str) -> Self {
        Self::Failed(CommandFailure::internal(command, code))
    }
}

impl From<CommandFailure> for MutationError {
    fn from(value: CommandFailure) -> Self {
        Self::Failed(value)
    }
}

impl From<Rejection> for MutationError {
    fn from(value: Rejection) -> Self {
        Self::Rejected(value)
    }
}

/// Frozen command outcome.
///
/// Invariant: `Committed` means the promised local mutation committed.
/// Delivery failures after commit are not representable here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Local mutation committed successfully. This is command success.
    Committed {
        command: CommandId,
        commit: LocalCommit,
        delivery: DeliveryState,
    },
    /// Rejected before local mutation.
    Rejected(Rejection),
    /// Failed before success boundary (e.g. local commit failed).
    Failed(CommandFailure),
}

impl CommandOutcome {
    pub fn is_committed(&self) -> bool {
        matches!(self, CommandOutcome::Committed { .. })
    }

    pub fn is_rejected(&self) -> bool {
        matches!(self, CommandOutcome::Rejected(_))
    }
}
