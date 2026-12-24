use super::contract::{
    CommandCategory, CommandDiagnostic, CommandDiagnosticOutcome, CommandDiagnostics,
    CommandFailure, CommandFailureKind, CommandId, CommandOutcome, CommandPhase, DeliveryState,
    LocalCommit, MutationError, NoopDiagnostics, OutboxRecord, Rejection,
};

pub struct Mutation<'a, Tx> {
    tx: &'a mut Tx,
    operation_id: &'a str,
    command: CommandId,
    now_ms: i64,
    delivery: Option<OutboxRecord>,
}

impl<'a, Tx> Mutation<'a, Tx> {
    // pub(crate) for the composition spine (module 5), which runs
    // the rev. 3.1 sealed sequence over this same Mutation type.
    // Visibility only — no lifecycle semantics change. Deviation
    // documented in docs/composition-contract.md §11.
    pub(crate) fn new(tx: &'a mut Tx, operation_id: &'a str, command: CommandId, now_ms: i64) -> Self {
        Self {
            tx,
            operation_id,
            command,
            now_ms,
            delivery: None,
        }
    }

    /// Transactional resource provided by the app runtime/adapter.
    pub fn tx(&mut self) -> &mut Tx {
        self.tx
    }

    pub fn operation_id(&self) -> &str {
        self.operation_id
    }

    pub fn enqueue_delivery(&mut self, payload: impl Into<String>) -> Result<(), CommandFailure> {
        if self.delivery.is_some() {
            return Err(CommandFailure::internal(
                self.command,
                "delivery_already_enqueued",
            ));
        }
        self.delivery = Some(OutboxRecord {
            operation_id: self.operation_id.to_string(),
            command: self.command.0.to_string(),
            payload: payload.into(),
            created_at_ms: self.now_ms,
        });
        Ok(())
    }

    // pub(crate) for the composition spine (module 5) only.
    // Visibility only — see `new` above.
    pub(crate) fn take_delivery(&mut self) -> Option<OutboxRecord> {
        self.delivery.take()
    }
}

pub trait Command {
    type Input;
    type Tx;
    type Key: Copy + Ord;

    fn id(&self) -> CommandId;
    fn category(&self) -> CommandCategory {
        CommandCategory::LocalFirstMutation
    }
    fn operation_id(&self, input: &Self::Input) -> String;
    fn validate(&self, input: &Self::Input) -> Result<(), Rejection>;
    fn keys(&self, input: &Self::Input) -> Vec<Self::Key>;
    fn mutate(
        &self,
        input: &Self::Input,
        m: &mut Mutation<'_, Self::Tx>,
    ) -> Result<(), MutationError>;
}

/// App-provided atomic runtime port. Owns transaction/idempotency/outbox persistence.
pub trait CommandRuntime {
    type Tx;
    type Key: Copy + Ord;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()>;
    fn transact<T, F>(&self, keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>;

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()>;
    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()>;
    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandScope {
    Namespace { namespace: String, generation: u64 },
    Background { lane: String },
}

impl CommandScope {
    pub fn namespace(namespace: impl Into<String>, generation: u64) -> Self {
        Self::Namespace {
            namespace: namespace.into(),
            generation,
        }
    }
    pub fn background(lane: impl Into<String>) -> Self {
        Self::Background { lane: lane.into() }
    }
    fn scoped_operation_id(&self, operation_id: &str) -> String {
        match self {
            Self::Namespace {
                namespace,
                generation,
            } => format!("ns:{namespace}:gen:{generation}:{operation_id}"),
            Self::Background { lane } => format!("bg:{lane}:{operation_id}"),
        }
    }
}

pub trait ScopeAuthority: Send + Sync {
    fn is_active_generation(&self, namespace: &str, generation: u64) -> bool;
}

pub struct AllowAllScopeAuthority;
impl ScopeAuthority for AllowAllScopeAuthority {
    fn is_active_generation(&self, _namespace: &str, _generation: u64) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct CommandContext {
    pub now_ms: i64,
    pub scope: CommandScope,
}

impl CommandContext {
    pub fn new(now_ms: i64, scope: CommandScope) -> Self {
        Self { now_ms, scope }
    }
}

enum TxCommandResult {
    Applied { delivery_enqueued: bool },
    AlreadyApplied,
}

pub struct CommandExecutor<'a, R: CommandRuntime> {
    runtime: &'a R,
    scope_authority: &'a dyn ScopeAuthority,
    diagnostics: &'a dyn CommandDiagnostics,
}

impl<'a, R: CommandRuntime> CommandExecutor<'a, R> {
    pub fn new(runtime: &'a R) -> Self {
        Self {
            runtime,
            scope_authority: &AllowAllScopeAuthority,
            diagnostics: &NoopDiagnostics,
        }
    }

    pub fn with_scope_authority(mut self, scope_authority: &'a dyn ScopeAuthority) -> Self {
        self.scope_authority = scope_authority;
        self
    }

    pub fn with_diagnostics(mut self, diagnostics: &'a dyn CommandDiagnostics) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    pub fn execute<C>(&self, command: &C, input: &C::Input, ctx: &CommandContext) -> CommandOutcome
    where
        C: Command<Tx = R::Tx, Key = R::Key>,
    {
        let id = command.id();
        self.diagnostics.record(CommandDiagnostic {
            command: id,
            phase: CommandPhase::Started,
            outcome: None,
        });

        let outcome = (|| {
            if command.category() != CommandCategory::LocalFirstMutation {
                return CommandOutcome::Failed(CommandFailure::internal(
                    id,
                    "unsupported_command_category",
                ));
            }
            if let Err(rejection) = command.validate(input) {
                return CommandOutcome::Rejected(rejection);
            }

            let operation_id = command.operation_id(input);
            if operation_id.is_empty() {
                return CommandOutcome::Failed(CommandFailure::internal(
                    id,
                    "missing_operation_id",
                ));
            }

            match &ctx.scope {
                CommandScope::Namespace {
                    namespace,
                    generation,
                } => {
                    if namespace.trim().is_empty() {
                        return CommandOutcome::Rejected(Rejection::precondition(
                            id,
                            "scope_namespace_required",
                        ));
                    }
                    if !self
                        .scope_authority
                        .is_active_generation(namespace, *generation)
                    {
                        return CommandOutcome::Rejected(Rejection::precondition(
                            id,
                            "stale_scope",
                        ));
                    }
                }
                CommandScope::Background { lane } => {
                    if lane.trim().is_empty() {
                        return CommandOutcome::Rejected(Rejection::precondition(
                            id,
                            "scope_lane_required",
                        ));
                    }
                }
            }
            let scoped_operation_id = ctx.scope.scoped_operation_id(&operation_id);

            if let Ok(true) = self.runtime.has_applied_operation(&scoped_operation_id) {
                return CommandOutcome::Committed {
                    command: id,
                    commit: LocalCommit::Committed,
                    delivery: DeliveryState::AlreadyApplied,
                };
            }

            let keys = command.keys(input);
            let mut rejection: Option<Rejection> = None;
            let tx_result = self.runtime.transact(&keys, |tx| {
                if R::tx_has_applied_operation(tx, &scoped_operation_id)? {
                    return Ok(TxCommandResult::AlreadyApplied);
                }
                let mut m = Mutation::new(tx, &scoped_operation_id, id, ctx.now_ms);
                match command.mutate(input, &mut m) {
                    Ok(()) => {}
                    Err(MutationError::Rejected(r)) => {
                        rejection = Some(r);
                        return Err(());
                    }
                    Err(MutationError::Failed(_)) => return Err(()),
                }

                let delivery = m.take_delivery();
                let delivery_enqueued = delivery.is_some();
                if let Some(record) = delivery {
                    R::tx_put_outbox(tx, record)?;
                }
                if !delivery_enqueued {
                    R::tx_put_applied_operation(tx, &scoped_operation_id)?;
                }
                Ok(TxCommandResult::Applied { delivery_enqueued })
            });

            match tx_result {
                Ok(TxCommandResult::Applied { delivery_enqueued }) => CommandOutcome::Committed {
                    command: id,
                    commit: LocalCommit::Committed,
                    delivery: if delivery_enqueued {
                        DeliveryState::Enqueued
                    } else {
                        DeliveryState::NotNeeded
                    },
                },
                Ok(TxCommandResult::AlreadyApplied) => CommandOutcome::Committed {
                    command: id,
                    commit: LocalCommit::Committed,
                    delivery: DeliveryState::AlreadyApplied,
                },
                Err(()) => {
                    if let Some(r) = rejection {
                        CommandOutcome::Rejected(r)
                    } else {
                        CommandOutcome::Failed(CommandFailure::local_commit(
                            id,
                            "local_commit_failed",
                        ))
                    }
                }
            }
        })();

        let outcome_kind = match &outcome {
            CommandOutcome::Committed { .. } => CommandDiagnosticOutcome::Succeeded,
            CommandOutcome::Rejected(_) => CommandDiagnosticOutcome::Rejected,
            CommandOutcome::Failed(_) => CommandDiagnosticOutcome::Failed,
        };
        self.diagnostics.record(CommandDiagnostic {
            command: id,
            phase: CommandPhase::Finished,
            outcome: Some(outcome_kind),
        });
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct FakeRuntime {
        applied: RefCell<BTreeSet<String>>,
        outbox: RefCell<Vec<OutboxRecord>>,
        committed: RefCell<BTreeMap<String, String>>,
        fail_commit: bool,
    }

    impl CommandRuntime for FakeRuntime {
        type Tx = BTreeMap<String, String>;
        type Key = &'static str;

        fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
            let c = self.committed.borrow();
            Ok(c.contains_key(&format!("applied:{operation_id}"))
                || c.contains_key(&format!("outbox:{operation_id}")))
        }
        fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
        where
            F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
        {
            let mut tx = self.committed.borrow().clone();
            let out = f(&mut tx)?;
            if self.fail_commit {
                return Err(());
            }
            *self.committed.borrow_mut() = tx;
            Ok(out)
        }
        fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
            Ok(tx.contains_key(&format!("applied:{operation_id}"))
                || tx.contains_key(&format!("outbox:{operation_id}")))
        }
        fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
            tx.insert(format!("applied:{operation_id}"), "1".into());
            Ok(())
        }
        fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
            tx.insert(
                format!("outbox:{}", record.operation_id),
                record.payload.clone(),
            );
            Ok(())
        }
    }

    struct SaveNote;
    impl Command for SaveNote {
        type Input = String;
        type Tx = BTreeMap<String, String>;
        type Key = &'static str;
        fn id(&self) -> CommandId {
            CommandId("save_note")
        }
        fn operation_id(&self, input: &String) -> String {
            format!("note:{input}")
        }
        fn validate(&self, input: &String) -> Result<(), Rejection> {
            if input.is_empty() {
                return Err(Rejection::actionable(self.id(), "empty"));
            }
            Ok(())
        }
        fn keys(&self, _input: &String) -> Vec<Self::Key> {
            vec!["notes"]
        }
        fn mutate(
            &self,
            input: &String,
            m: &mut Mutation<'_, Self::Tx>,
        ) -> Result<(), MutationError> {
            m.tx().insert("note".into(), input.clone());
            m.enqueue_delivery("{}").map_err(MutationError::Failed)?;
            Ok(())
        }
    }

    #[test]
    fn local_commit_succeeds_and_is_idempotent() {
        let rt = FakeRuntime::default();
        let exec = CommandExecutor::new(&rt);
        let ctx = CommandContext::new(1, CommandScope::namespace("u1", 1));
        let a = exec.execute(&SaveNote, &"hi".to_string(), &ctx);
        let b = exec.execute(&SaveNote, &"hi".to_string(), &ctx);
        assert!(matches!(
            a,
            CommandOutcome::Committed {
                delivery: DeliveryState::Enqueued,
                ..
            }
        ));
        assert!(matches!(
            b,
            CommandOutcome::Committed {
                delivery: DeliveryState::AlreadyApplied,
                ..
            }
        ));
        assert_eq!(
            rt.committed.borrow().get("note").map(String::as_str),
            Some("hi")
        );
    }

    #[test]
    fn validation_rejects_before_commit() {
        let rt = FakeRuntime::default();
        let exec = CommandExecutor::new(&rt);
        let ctx = CommandContext::new(1, CommandScope::namespace("u1", 1));
        let out = exec.execute(&SaveNote, &"".to_string(), &ctx);
        assert!(out.is_rejected());
        assert!(rt.committed.borrow().is_empty());
    }
}
