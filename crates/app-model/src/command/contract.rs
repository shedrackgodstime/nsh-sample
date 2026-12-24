#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommandId(pub &'static str);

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
    Enqueued,
    AlreadyApplied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectionKind {
    Actionable,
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
    LocalCommitFailed,
    Internal,
}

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

/// Durable delivery intent record. Generic; app storage decides persistence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxRecord {
    pub operation_id: String,
    pub command: String,
    pub payload: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    Committed {
        command: CommandId,
        commit: LocalCommit,
        delivery: DeliveryState,
    },
    Rejected(Rejection),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandPhase {
    Started,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandDiagnosticOutcome {
    Succeeded,
    Rejected,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDiagnostic {
    pub command: CommandId,
    pub phase: CommandPhase,
    pub outcome: Option<CommandDiagnosticOutcome>,
}

pub trait CommandDiagnostics {
    fn record(&self, event: CommandDiagnostic);
}

pub struct NoopDiagnostics;
impl CommandDiagnostics for NoopDiagnostics {
    fn record(&self, _event: CommandDiagnostic) {}
}
