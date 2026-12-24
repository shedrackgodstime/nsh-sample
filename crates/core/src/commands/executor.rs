use super::contract::{
    CommandCategory, CommandFailure, CommandFailureKind, CommandId, CommandOutcome, DeliveryState,
    LocalCommit, MutationError, Rejection,
};
use super::outbox::DeliveryIntent;
use crate::repository::{DataKey, Repository};
use crate::{DiagnosticCategory, DiagnosticFeed, DiagnosticOutcome as DiagOutcome};
use sample_storage::{CoreStore, Store};
use std::collections::BTreeSet;
use std::time::Instant;

/// Mutation handle exposed to command handlers.
/// Backed by a repository transaction; cannot commit or publish.
pub struct Mutation<'a> {
    tx: &'a dyn CoreStore,
    allowed: BTreeSet<DataKey>,
    operation_id: &'a str,
    command: CommandId,
    now_ms: i64,
    delivery: Option<DeliveryIntent>,
}

impl<'a> Mutation<'a> {
    fn new(tx: &'a dyn CoreStore, keys: &[DataKey], operation_id: &'a str, command: CommandId, now_ms: i64) -> Self {
        Self {
            tx,
            allowed: keys.iter().copied().collect(),
            operation_id,
            command,
            now_ms,
            delivery: None,
        }
    }

    /// Read/write domain state inside the open transaction.
    /// Writes are key-checked against the command's declared keys.
    pub fn store(&self) -> ScopedStore<'_> {
        ScopedStore { tx: self.tx, allowed: &self.allowed }
    }

    pub fn operation_id(&self) -> &str {
        self.operation_id
    }

    /// Enqueue delivery intent atomically with this command's local commit.
    /// May be called at most once.
    pub fn enqueue_delivery(&mut self, payload: impl Into<String>) -> Result<(), CommandFailure> {
        if self.delivery.is_some() {
            return Err(CommandFailure::internal(
                self.command,
                "delivery_already_enqueued",
            ));
        }
        self.delivery = Some(DeliveryIntent::new(
            self.operation_id.to_string(),
            self.command.0.to_string(),
            payload,
        ));
        Ok(())
    }

    fn take_delivery_record(&mut self) -> Option<sample_storage::OutboxRecord> {
        self.delivery.take().map(|d| d.into_record(self.now_ms))
    }
}

/// Key-checked store view. Prevents handlers from mutating undeclared keys.
///
/// The method surface mirrors the store's domain API so enforcement is explicit
/// at the command boundary (this sample's command module is app-core scoped).
pub struct ScopedStore<'a> {
    tx: &'a dyn CoreStore,
    allowed: &'a BTreeSet<DataKey>,
}

impl<'a> ScopedStore<'a> {
    fn require_key(&self, key: DataKey) -> Result<(), sample_storage::StoreError> {
        if self.allowed.contains(&key) {
            Ok(())
        } else {
            Err(sample_storage::StoreError(format!("undeclared_key_write:{:?}", key)))
        }
    }

    pub fn get_session(&self) -> sample_storage::StoreResult<Option<sample_domain::Session>> { self.tx.get_session() }
    pub fn put_session(&self, session: &sample_domain::Session) -> sample_storage::StoreResult<()> {
        self.require_key(DataKey::Session)?; self.tx.put_session(session)
    }
    pub fn clear_session(&self) -> sample_storage::StoreResult<bool> {
        self.require_key(DataKey::Session)?; self.tx.clear_session()
    }
    pub fn get_profile(&self) -> sample_storage::StoreResult<Option<sample_domain::Profile>> { self.tx.get_profile() }
    pub fn put_profile(&self, profile: &sample_domain::Profile) -> sample_storage::StoreResult<()> {
        self.require_key(DataKey::Profile)?; self.tx.put_profile(profile)
    }
    pub fn get_lessons(&self) -> sample_storage::StoreResult<Vec<sample_domain::Lesson>> { self.tx.get_lessons() }
    pub fn put_lessons(&self, lessons: &[sample_domain::Lesson]) -> sample_storage::StoreResult<()> {
        self.require_key(DataKey::Lessons)?; self.tx.put_lessons(lessons)
    }
    pub fn get_bookmarks(&self) -> sample_storage::StoreResult<Vec<sample_domain::Bookmark>> { self.tx.get_bookmarks() }
    pub fn put_bookmarks(&self, bookmarks: &[sample_domain::Bookmark]) -> sample_storage::StoreResult<()> {
        self.require_key(DataKey::Bookmarks)?; self.tx.put_bookmarks(bookmarks)
    }
    pub fn put_bookmark(&self, bookmark: &sample_domain::Bookmark) -> sample_storage::StoreResult<()> {
        self.require_key(DataKey::Bookmarks)?; self.tx.put_bookmark(bookmark)
    }
    pub fn remove_bookmark(&self, lesson_id: &str) -> sample_storage::StoreResult<bool> {
        self.require_key(DataKey::Bookmarks)?; self.tx.remove_bookmark(lesson_id)
    }
    pub fn get_outbox(&self) -> sample_storage::StoreResult<Vec<sample_storage::OutboxRecord>> { self.tx.get_outbox() }
    pub fn put_outbox_record(&self, _record: &sample_storage::OutboxRecord) -> sample_storage::StoreResult<()> {
        Err(sample_storage::StoreError("outbox_write_reserved_for_executor".to_string()))
    }
    pub fn has_outbox_operation(&self, operation_id: &str) -> sample_storage::StoreResult<bool> { self.tx.has_outbox_operation(operation_id) }
    pub fn has_applied_operation(&self, operation_id: &str) -> sample_storage::StoreResult<bool> { self.tx.has_applied_operation(operation_id) }
    pub fn put_applied_operation(&self, _operation_id: &str) -> sample_storage::StoreResult<()> {
        Err(sample_storage::StoreError("applied_operation_write_reserved_for_executor".to_string()))
    }
}

/// Result of a successful local mutation phase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEffect {
    pub delivery_requested: bool,
}

impl CommandEffect {
    pub fn none() -> Self {
        Self {
            delivery_requested: false,
        }
    }

    pub fn enqueued() -> Self {
        Self {
            delivery_requested: true,
        }
    }
}

/// Typed local-first command definition.
pub trait Command {
    type Input;

    fn id(&self) -> CommandId;
    fn category(&self) -> CommandCategory {
        CommandCategory::LocalFirstMutation
    }

    /// Stable idempotency identity for this invocation.
    fn operation_id(&self, input: &Self::Input) -> String;

    /// Validate before any mutation.
    fn validate(&self, input: &Self::Input) -> Result<(), Rejection>;

    /// Query keys affected by the local mutation. Used for publication.
    fn keys(&self, input: &Self::Input) -> Vec<DataKey>;

    /// Apply local mutation inside a repository-owned transaction.
    /// Must not perform network/delivery.
    /// Return `MutationError::Rejected` for data-dependent actionable/precondition
    /// rejections discovered atomically inside the transaction.
    fn mutate(
        &self,
        input: &Self::Input,
        m: &mut Mutation<'_>,
    ) -> Result<CommandEffect, MutationError>;
}

/// Execution scope for command isolation/idempotency namespacing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandScope {
    /// Scoped to a namespace + generation issued/owned by the host runtime.
    /// The executor treats this as an opaque scope identity; host/app defines meaning.
    Namespace { namespace: String, generation: u64 },
    /// Scope-independent/background command (no namespace ownership).
    Background { lane: String },
}

impl CommandScope {
    pub fn namespace(namespace: impl Into<String>, generation: u64) -> Self {
        Self::Namespace { namespace: namespace.into(), generation }
    }

    pub fn background(lane: impl Into<String>) -> Self {
        Self::Background { lane: lane.into() }
    }

    fn scoped_operation_id(&self, operation_id: &str) -> String {
        match self {
            Self::Namespace { namespace, generation } => format!("ns:{namespace}:gen:{generation}:{operation_id}"),
            Self::Background { lane } => format!("bg:{lane}:{operation_id}"),
        }
    }
}

/// Minimal authority consulted by executor. App/runtime owns implementation.
pub trait ScopeAuthority: Send + Sync {
    fn is_active_generation(&self, namespace: &str, generation: u64) -> bool;
}

/// Default authority: accepts all scopes (tests/prototypes only).
pub struct AllowAllScopeAuthority;
impl ScopeAuthority for AllowAllScopeAuthority {
    fn is_active_generation(&self, _namespace: &str, _generation: u64) -> bool { true }
}

/// Execution context. Kept explicit so tests can control time and scope.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TxCommandResult {
    Applied { delivery_enqueued: bool },
    AlreadyEnqueued,
}

/// The single command execution boundary.
pub struct CommandExecutor<'a, S: Store> {
    repo: &'a Repository<S>,
    diagnostics: &'a DiagnosticFeed,
    scope_authority: &'a dyn ScopeAuthority,
}

impl<'a, S: Store> CommandExecutor<'a, S> {
    pub fn new(repo: &'a Repository<S>, diagnostics: &'a DiagnosticFeed) -> Self {
        Self { repo, diagnostics, scope_authority: &AllowAllScopeAuthority }
    }

    pub fn with_scope_authority(mut self, scope_authority: &'a dyn ScopeAuthority) -> Self {
        self.scope_authority = scope_authority;
        self
    }

    pub fn execute<C: Command>(
        &self,
        command: &C,
        input: &C::Input,
        ctx: &CommandContext,
    ) -> CommandOutcome {
        let id = command.id();
        let started = Instant::now();
        self.diagnostics.record(
            DiagnosticCategory::Runtime,
            id.0,
            DiagOutcome::Started,
            Vec::new(),
            None,
        );

        if command.category() != CommandCategory::LocalFirstMutation {
            return self.finish(
                id,
                started,
                Vec::new(),
                CommandOutcome::Failed(CommandFailure::internal(id, "unsupported_command_category")),
            );
        }

        if let Err(rejection) = command.validate(input) {
            return self.finish(id, started, Vec::new(), CommandOutcome::Rejected(rejection));
        }

        let operation_id = command.operation_id(input);
        if operation_id.is_empty() {
            return self.finish(
                id,
                started,
                Vec::new(),
                CommandOutcome::Failed(CommandFailure::internal(id, "missing_operation_id")),
            );
        }
        match &ctx.scope {
            CommandScope::Namespace { namespace, generation } => {
                if namespace.trim().is_empty() {
                    return self.finish(id, started, Vec::new(), CommandOutcome::Rejected(Rejection::precondition(id, "scope_namespace_required")));
                }
                if !self.scope_authority.is_active_generation(namespace, *generation) {
                    return self.finish(id, started, Vec::new(), CommandOutcome::Rejected(Rejection::precondition(id, "stale_scope")));
                }
            }
            CommandScope::Background { lane } => {
                if lane.trim().is_empty() {
                    return self.finish(id, started, Vec::new(), CommandOutcome::Rejected(Rejection::precondition(id, "scope_lane_required")));
                }
            }
        }
        let scoped_operation_id = ctx.scope.scoped_operation_id(&operation_id);

        // Fast path idempotency check (authoritative check also inside tx).
        match self.repo.has_applied_operation(&scoped_operation_id) {
            Ok(true) => {
                return self.finish(
                    id,
                    started,
                    Vec::new(),
                    CommandOutcome::Committed {
                        command: id,
                        commit: LocalCommit::Committed,
                        delivery: DeliveryState::AlreadyEnqueued,
                    },
                );
            }
            Ok(false) => {}
            Err(_) => {
                return self.finish(
                    id,
                    started,
                    Vec::new(),
                    CommandOutcome::Failed(CommandFailure::internal(
                        id,
                        "idempotency_lookup_failed",
                    )),
                );
            }
        }

        let keys = command.keys(input);
        let rejection_slot: std::cell::RefCell<Option<Rejection>> = std::cell::RefCell::new(None);
        let tx_result = self.repo.transact(keys.clone(), |tx| {
            // Atomic idempotency guard.
            if tx.has_applied_operation(&scoped_operation_id)? {
                return Ok(TxCommandResult::AlreadyEnqueued);
            }

            let mut m = Mutation::new(tx, &keys, &scoped_operation_id, id, ctx.now_ms);
            let effect = match command.mutate(input, &mut m) {
                Ok(effect) => effect,
                Err(MutationError::Rejected(r)) => {
                    *rejection_slot.borrow_mut() = Some(r);
                    return Err(sample_storage::StoreError("command:rejected".to_string()));
                }
                Err(MutationError::Failed(f)) => {
                    return Err(sample_storage::StoreError(format!(
                        "command:{}:{}",
                        f.code,
                        kind_code(f.kind)
                    )));
                }
            };

            let delivery_record = m.take_delivery_record();
            let delivery_enqueued = delivery_record.is_some();
            if let Some(record) = delivery_record {
                tx.put_outbox_record(&record)?;
            } else if effect.delivery_requested {
                return Err(sample_storage::StoreError(
                    "command:delivery_requested_missing:internal".to_string(),
                ));
            }

            // Durable execution receipt for local-only commands. Delivery-enqueued
            // commands are already keyed by outbox operation_id.
            if !delivery_enqueued {
                tx.put_applied_operation(&scoped_operation_id)?;
            }

            Ok(TxCommandResult::Applied { delivery_enqueued })
        });

        match tx_result {
            Ok(TxCommandResult::Applied { delivery_enqueued }) => {
                let outcome = CommandOutcome::Committed {
                    command: id,
                    commit: LocalCommit::Committed,
                    delivery: if delivery_enqueued {
                        DeliveryState::Enqueued
                    } else {
                        DeliveryState::NotNeeded
                    },
                };
                self.finish(id, started, keys, outcome)
            }
            Ok(TxCommandResult::AlreadyEnqueued) => self.finish(
                id,
                started,
                Vec::new(),
                CommandOutcome::Committed {
                    command: id,
                    commit: LocalCommit::Committed,
                    delivery: DeliveryState::AlreadyEnqueued,
                },
            ),
            Err(_) => {
                if let Some(rejection) = rejection_slot.into_inner() {
                    // Rejection rolled back the tx; no mutation/outbox/publish committed.
                    return self.finish(id, started, Vec::new(), CommandOutcome::Rejected(rejection));
                }
                self.finish(
                    id,
                    started,
                    keys,
                    CommandOutcome::Failed(CommandFailure::local_commit(id, "local_commit_failed")),
                )
            }
        }
    }

    fn finish(
        &self,
        id: CommandId,
        started: Instant,
        keys: Vec<DataKey>,
        outcome: CommandOutcome,
    ) -> CommandOutcome {
        let diag_outcome = match &outcome {
            CommandOutcome::Committed { .. } => DiagOutcome::Succeeded,
            CommandOutcome::Rejected(_) => DiagOutcome::Failed,
            CommandOutcome::Failed(_) => DiagOutcome::Failed,
        };
        self.diagnostics.record(
            DiagnosticCategory::Runtime,
            id.0,
            diag_outcome,
            keys,
            Some(started.elapsed()),
        );
        outcome
    }
}

fn kind_code(kind: CommandFailureKind) -> &'static str {
    match kind {
        CommandFailureKind::LocalCommitFailed => "local_commit_failed",
        CommandFailureKind::Internal => "internal",
    }
}
