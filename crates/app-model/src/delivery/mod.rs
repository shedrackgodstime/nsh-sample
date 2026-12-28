//! Durable delivery lifecycle for already-committed command intents.
//!
//! This module owns post-commit delivery only: atomic claims, attempt
//! fencing, crash recovery, acknowledgement closure, retry eligibility,
//! exhaustion, and scope disposition. It does not perform synchronization,
//! conflict resolution, transport selection, or the original command.
//!
//! Host adapters own storage atomicity/durability, transport outcome
//! classification (including what counts as completion evidence), worker
//! scheduling/wakeups, retry policy values, and receiver deduplication.

use crate::command::ScopeAuthority;
use crate::diagnostics::{
    ClaimEntity, Consistency, DeliveryEvidence, DeliveryPhase, DiagnosticsHandle, EntityRef,
    EvidenceDetail, EvidenceKind, EvidenceRecord, InspectionError, InspectionResult, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, ScopeEntity,
};

/// Structured scope captured immutably at enqueue. Never parsed from an
/// operation-id string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordScope {
    Namespace { namespace: String, generation: u64 },
    Background { lane: String },
}

impl RecordScope {
    pub fn namespace(namespace: impl Into<String>, generation: u64) -> Self {
        Self::Namespace {
            namespace: namespace.into(),
            generation,
        }
    }

    pub fn background(lane: impl Into<String>) -> Self {
        Self::Background { lane: lane.into() }
    }

    fn is_valid(&self) -> bool {
        match self {
            Self::Namespace { namespace, .. } => !namespace.trim().is_empty(),
            Self::Background { lane } => !lane.trim().is_empty(),
        }
    }
}

/// Immutable intent created by Command and preserved across attempts.
/// What is actually known about the external effect, independent
/// of local attempt disposition and scheduling (review 2F §1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExternalCertainty {
    /// Never started (or no evidence of execution).
    #[default]
    NotStarted,
    /// Started; external result unknown.
    Uncertain,
    /// Authoritatively applied.
    CertainApplied,
    /// Authoritatively not applied.
    CertainNotApplied,
}

impl ExternalCertainty {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(self) -> &'static str {
        match self {
            ExternalCertainty::NotStarted => "not_started",
            ExternalCertainty::Uncertain => "uncertain",
            ExternalCertainty::CertainApplied => "certain_applied",
            ExternalCertainty::CertainNotApplied => "certain_not_applied",
        }
    }
}

/// Per-operation policy for reclaiming an expired *started* claim
/// (contract rev. 5 / review 2F §5): persisted on the intent at
/// enqueue, never a claim-time caller assertion.
impl StartedReclaimPolicy {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(&self) -> &'static str {
        match self {
            StartedReclaimPolicy::RetainUncertain => "retain_uncertain",
            StartedReclaimPolicy::IdempotentDeclared { .. } => "idempotent_declared",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StartedReclaimPolicy {
    /// Default: started claims are retained as uncertain; no
    /// automatic re-execution after lease expiry.
    #[default]
    RetainUncertain,
    /// Downstream declares idempotency (stable identity,
    /// concurrent suppression, durable dedupe, retention,
    /// reproducible outcome) under this versioned declaration.
    IdempotentDeclared {
        authority_id: String,
        declaration_version: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryIntent {
    pub operation_id: String,
    pub command: String,
    pub payload: String,
    pub created_at_ms: i64,
    pub scope: RecordScope,
    pub ordering_lane: Option<String>,
    pub started_reclaim: StartedReclaimPolicy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimInfo {
    pub claim_token: String,
    pub worker_id: String,
    pub expires_at_ms: i64,
    /// Set transactionally before transport runs (mark_started);
    /// distinguishes claimed-never-executed from started-uncertain.
    pub started: bool,
}

/// Durable provenance of a terminal state (review 2F final §3):
/// distinguishes why scheduling stopped, independent of the
/// certainty axis. `exhausted` alone cannot distinguish
/// transport-terminal from definitive non-application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    /// Local budget exhausted (scheduling decision only).
    BudgetExhausted,
    /// Transport asserted stop (no external certainty implied).
    TransportTerminal,
    /// Transport proved definitive non-application.
    DefinitivelyNotApplied,
}

impl TerminalKind {
    pub fn code(self) -> &'static str {
        match self {
            TerminalKind::BudgetExhausted => "budget_exhausted",
            TerminalKind::TransportTerminal => "transport_terminal",
            TerminalKind::DefinitivelyNotApplied => "definitively_not_applied",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInfo {
    pub code: &'static str,
    pub exhausted: bool,
    pub kind: TerminalKind,
}

/// Durable record as stored by an adapter. Mutated only by the
/// coordinator inside a store transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRecord {
    pub intent: DeliveryIntent,
    pub sequence: u64,
    pub claim: Option<ClaimInfo>,
    pub attempt_count: u64,
    pub next_attempt_at_ms: i64,
    pub completed: bool,
    pub terminal: Option<TerminalInfo>,
    pub user_actionable_code: Option<&'static str>,
    pub last_outcome_code: Option<&'static str>,
    /// External-effect certainty (review 2F §1): independent of
    /// attempt disposition and scheduling. Set to `Uncertain` at
    /// mark_started; only authoritative outcomes move it.
    pub certainty: ExternalCertainty,
    /// When uncertainty was set (evidence staleness bound).
    pub uncertain_since_ms: Option<i64>,
    /// Last applied reconciliation evidence_ref (replay identity).
    pub last_reconcile_evidence_ref: Option<String>,
    /// Worker of the most recent claim stamp. Provenance/
    /// diagnostics only — never evidence authority: ExecutorReport
    /// binding requires the live claim itself (2F agreed rule;
    /// audit-5 review). Persisted so inspect/recovery can name
    /// the last claimant after the claim ends.
    pub last_claim_worker: Option<String>,
}

/// Claim metadata exposed by redacted inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryClaimInspection {
    pub claim_token: String,
    pub worker_id: String,
    pub expires_at_ms: i64,
    pub started: bool,
}

/// Terminal metadata exposed by redacted inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryTerminalInspection {
    pub code: &'static str,
    pub exhausted: bool,
    pub kind: TerminalKind,
}

/// Redacted inspection projection of a `StoredRecord`
/// (Module 9 §7.2.2): operational metadata only. Never carries
/// `intent.payload`, `last_reconcile_evidence_ref`, or
/// `intent.ordering_lane`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryInspection {
    pub operation_id: String,
    pub scope: RecordScope,
    pub command: String,
    pub created_at_ms: i64,
    pub sequence: u64,
    pub attempt_count: u64,
    pub next_attempt_at_ms: i64,
    pub completed: bool,
    pub certainty: ExternalCertainty,
    pub uncertain_since_ms: Option<i64>,
    pub claim: Option<DeliveryClaimInspection>,
    pub terminal: Option<DeliveryTerminalInspection>,
    pub user_actionable_code: Option<&'static str>,
    pub last_outcome_code: Option<&'static str>,
    pub last_claim_worker: Option<String>,
    pub reclaim_policy_code: &'static str,
}

impl DeliveryInspection {
    pub(crate) fn project(record: StoredRecord) -> Self {
        DeliveryInspection {
            operation_id: record.intent.operation_id.clone(),
            scope: record.intent.scope.clone(),
            command: record.intent.command.clone(),
            created_at_ms: record.intent.created_at_ms,
            sequence: record.sequence,
            attempt_count: record.attempt_count,
            next_attempt_at_ms: record.next_attempt_at_ms,
            completed: record.completed,
            certainty: record.certainty,
            uncertain_since_ms: record.uncertain_since_ms,
            claim: record.claim.as_ref().map(|claim| DeliveryClaimInspection {
                claim_token: claim.claim_token.clone(),
                worker_id: claim.worker_id.clone(),
                expires_at_ms: claim.expires_at_ms,
                started: claim.started,
            }),
            terminal: record
                .terminal
                .as_ref()
                .map(|terminal| DeliveryTerminalInspection {
                    code: terminal.code,
                    exhausted: terminal.exhausted,
                    kind: terminal.kind,
                }),
            user_actionable_code: record.user_actionable_code,
            last_outcome_code: record.last_outcome_code,
            last_claim_worker: record.last_claim_worker.clone(),
            reclaim_policy_code: record.intent.started_reclaim.code(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub operation_id: String,
    pub scope: RecordScope,
    pub claim_token: String,
    pub attempt_number: u64,
    pub expires_at_ms: i64,
}

/// Outcome of a transactional scope guard (audit B-3): stale scope
/// is a distinct, typed result — never conflated with storage failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardOutcome {
    /// Head still equals the captured scope at write time.
    Current,
    /// A scope switch committed first; guard matched nothing.
    Stale,
}

/// Transaction view supplied by a host storage adapter. Records are
/// snapshots inside one adapter transaction; the coordinator performs
/// conditional logic against this snapshot and the adapter must commit
/// it atomically (or reject on conflict).
pub trait DeliveryTx {
    fn records(&self) -> Vec<StoredRecord>;
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()>;
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()>;
    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()>;

    /// Composition scope guard (composition contract §5.6.1): an
    /// atomic conditional write on the durable scope head, executed
    /// inside the claim transaction. Returns `true` iff the head
    /// still equals `scope`'s captured generation at write time.
    ///
    /// The default returns `true` (no protection) solely to keep
    /// pre-composition standalone adapters compiling. Any adapter
    /// used under the composition spine MUST override this with a
    /// real conditional write (contract §5.3 mechanism family);
    /// the spine's reference adapter does. Default-true adapters
    /// prove Delivery lifecycle logic only.
    fn guard_scope(&mut self, _scope: &RecordScope) -> Result<bool, ()> {
        Ok(true)
    }

    /// Typed guard variant (audits B-3, R2-B2): the claim path uses
    /// THIS channel so a stale claim is never reported as
    /// `DeliveryError::Store` — `Stale` means the conditional write
    /// matched nothing (scope switched, or the claiming instance
    /// was fenced by a newer owner epoch); `Err(())` is a genuine
    /// storage failure. `owner_epoch: Some(e)` (composition spine)
    /// additionally requires the head's owner epoch to equal `e`;
    /// `None` (standalone) matches on scope only.
    ///
    /// Capability distinction (final precision repair, M3): the
    /// default implementation **fails closed** when an epoch is
    /// presented — `Err(())`, which the claim path surfaces as
    /// `DeliveryError::Store` without claiming — instead of
    /// silently ignoring the epoch. Spine adapters MUST override
    /// this method with a real epoch-aware conditional guard;
    /// `guard_scope`-only adapters remain valid for standalone
    /// (epoch `None`) use, where the epoch distinction does not
    /// exist, and can never silently claim under the spine.
    fn guard_scope_typed(
        &mut self,
        scope: &RecordScope,
        owner_epoch: Option<u64>,
    ) -> Result<GuardOutcome, ()> {
        if owner_epoch.is_some() {
            return Err(());
        }
        Ok(if self.guard_scope(scope)? {
            GuardOutcome::Current
        } else {
            GuardOutcome::Stale
        })
    }
}

/// Host storage port. `transact` must be atomic: either every staged
/// write commits or none does. Multi-worker stores must also make
/// conditional claim transitions atomic within their concurrency domain.
pub trait DeliveryStore {
    type Tx: DeliveryTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportOutcome {
    /// Remote effect applied. Completion evidence.
    Applied,
    /// Receiver accepted durable responsibility-transfer. Completion
    /// evidence only when the adapter asserts that guarantee.
    AcceptedResponsibilityTransferred,
    /// Acceptance/progress only; ownership is retained.
    Progress {
        next_attempt_at_ms: i64,
    },
    Retryable {
        code: &'static str,
        next_attempt_at_ms: i64,
    },
    /// Possible send, unknown remote outcome. Retryable only because
    /// redelivery uses the same stable identity.
    Unknown {
        code: &'static str,
        next_attempt_at_ms: i64,
    },
    Terminal {
        code: &'static str,
    },
    /// Transport definitively proves non-application: not applied,
    /// no partial effect, nothing async remains capable of applying
    /// it (review 2F §2). Distinct from `Terminal`, which only
    /// stops automatic retries.
    DefinitivelyNotApplied {
        code: &'static str,
    },
    UserActionable {
        code: &'static str,
    },
}

impl TransportOutcome {
    fn is_completion(self) -> bool {
        matches!(
            self,
            Self::Applied | Self::AcceptedResponsibilityTransferred
        )
    }

    fn code(self) -> Option<&'static str> {
        match self {
            Self::Applied => Some("applied"),
            Self::AcceptedResponsibilityTransferred => Some("accepted_responsibility_transferred"),
            Self::Progress { .. } => Some("progress"),
            Self::Retryable { code, .. } | Self::Unknown { code, .. } => Some(code),
            Self::Terminal { code } | Self::DefinitivelyNotApplied { code } => Some(code),
            Self::UserActionable { code } => Some(code),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionEvidence {
    Applied,
    ResponsibilityTransferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// Claim was already started by a previous attempt; transport
    /// was NOT invoked. Enter inspection/reconciliation.
    StartedUncertain,
    Completed,
    AlreadyCompleted,
    ProgressRecorded,
    RetryScheduled,
    Terminal,
    UserActionablePaused,
    StaleAttemptIgnored,
    ClaimLost,
    ScopeStale,
    UnknownOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionOutcome {
    ContradictoryCertainty,
    Recorded,
    AlreadyCompleted,
    UnknownOperation,
    ScopeMismatch,
}

/// Recovered claim state (review 2F §2): knowledge, not execution
/// authority. `started == true` claims must enter
/// inspection/reconciliation; `attempt` on them refuses transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredClaim {
    pub claim: Claim,
    pub started: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseOutcome {
    /// Never started: claim cleared, budget refunded.
    ReleasedRefunded,
    /// Started: claim cleared, NO refund, uncertainty sticky.
    ReleasedUncertain,
    /// Token no longer current (or outcome already recorded).
    ClaimLost,
}

/// Provenance-carrying reconciliation evidence (review 2F §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvidenceSource {
    DownstreamStatus { authority_id: String },
    ExecutorReport { worker_id: String },
    OperatorAssertion { operator_id: String, basis: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalOutcome {
    Applied,
    NotApplied,
    ResponsibilityTransferred,
    StillUncertain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedEvidence {
    pub operation_id: String,
    pub scope: RecordScope,
    pub attempted_generation: u64,
    pub outcome: ExternalOutcome,
    pub source: EvidenceSource,
    pub observed_at_ms: i64,
    pub evidence_ref: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconcileOutcome {
    NotUncertain,
    SourceMismatch,
    ContradictoryEvidence,
    ReconciledCompleted,
    ReconciledNotApplied,
    StillUncertain,
    AlreadyReconciled,
    StaleEvidence,
    ScopeMismatch,
    UnknownOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryError {
    InvalidEvidence,
    Store,
    DuplicateOperation,
    InvalidScope,
    ScopeStale,
}

impl DeliveryError {
    pub fn code(self) -> &'static str {
        match self {
            DeliveryError::InvalidEvidence => "invalid_evidence",
            DeliveryError::Store => "store",
            DeliveryError::DuplicateOperation => "duplicate_operation",
            DeliveryError::InvalidScope => "invalid_scope",
            DeliveryError::ScopeStale => "scope_stale",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryPolicy {
    pub max_attempts: u64,
}

impl Default for DeliveryPolicy {
    fn default() -> Self {
        Self { max_attempts: 5 }
    }
}

fn find_record_mut<'a>(
    records: &'a mut [StoredRecord],
    operation_id: &str,
    scope: &RecordScope,
) -> Option<&'a mut StoredRecord> {
    records
        .iter_mut()
        .find(|r| &r.intent.operation_id == operation_id && &r.intent.scope == scope)
}

fn sync_records<Tx: DeliveryTx>(
    tx: &mut Tx,
    before: &[StoredRecord],
    after: &[StoredRecord],
) -> Result<(), ()> {
    for old in before {
        if let Some(new) = after.iter().find(|r| {
            r.intent.operation_id == old.intent.operation_id && r.intent.scope == old.intent.scope
        }) {
            if new != old {
                tx.replace(new.clone())?;
            }
        }
    }
    Ok(())
}

pub struct DeliveryCoordinator<'a, S: DeliveryStore> {
    store: &'a S,
    policy: DeliveryPolicy,
    scope_authority: &'a dyn ScopeAuthority,
    owner_epoch: Option<u64>,
    /// Immutable snapshot of declared idempotency policies
    /// (review 2F §3): (authority_id, declaration_version) pairs
    /// the host has verified out-of-band. Empty = fail-closed:
    /// only RetainUncertain records may enqueue/reclaim.
    /// Revocation is per-coordinator: this coordinator fails
    /// closed for declarations absent from ITS snapshot, but an
    /// older coordinator retains its snapshot until quiesced or
    /// replaced — global revocation requires stopping/rebuilding
    /// every coordinator using the old snapshot (skew is a
    /// deployment boundary, not a store guarantee). Qualification:
    /// a never-started live claim (certainty NotStarted) is still
    /// returned to its holding worker after revocation — lease
    /// possession may complete its first attempt (nothing sent
    /// yet, no certainty at risk); the gate applies once the
    /// record is Uncertain (audit-5 §2.m1).
    reclaim_declarations: std::sync::Arc<std::collections::HashSet<(String, u32)>>,
    diagnostic_handle: Option<DiagnosticsHandle>,
}

impl<'a, S: DeliveryStore> DeliveryCoordinator<'a, S> {
    pub fn new(store: &'a S, policy: DeliveryPolicy) -> Self {
        Self {
            reclaim_declarations: std::sync::Arc::new(std::collections::HashSet::new()),
            store,
            policy,
            scope_authority: &crate::command::AllowAllScopeAuthority,
            owner_epoch: None,
            diagnostic_handle: None,
        }
    }

    /// Attach the Module 9 diagnostic handle (additive builder,
    /// following `with_scope_authority`). Emission is post-
    /// transaction at every instrumented boundary; sink failures
    /// are isolated by the handle.
    pub fn with_diagnostic_handle(mut self, handle: DiagnosticsHandle) -> Self {
        self.diagnostic_handle = Some(handle);
        self
    }

    fn diagnostic_enabled(&self) -> bool {
        self.diagnostic_handle
            .as_ref()
            .is_some_and(|handle| handle.enabled_for(Level::Light))
    }

    fn emit_delivery(
        &self,
        kind: EvidenceKind,
        reason_code: &'static str,
        outcome: Option<DiagnosticOutcome>,
        phase: DeliveryPhase,
        scope: RecordScope,
        certainty: Option<ExternalCertainty>,
        terminal_kind: Option<TerminalKind>,
        entity: EntityRef,
    ) {
        if let Some(handle) = &self.diagnostic_handle {
            let mut record = EvidenceRecord::new(
                DiagnosticModule::Delivery,
                kind,
                reason_code,
                EvidenceDetail::Delivery(DeliveryEvidence {
                    phase,
                    scope,
                    certainty,
                    terminal_kind,
                }),
            )
            .with_entity(entity);
            if let Some(outcome) = outcome {
                record = record.with_outcome(outcome);
            }
            handle.record(record);
        }
    }

    fn scope_entity(scope: &RecordScope) -> Option<ScopeEntity> {
        match scope {
            RecordScope::Namespace {
                namespace,
                generation,
            } => Some(ScopeEntity {
                namespace: namespace.clone(),
                generation: *generation,
            }),
            RecordScope::Background { .. } => None,
        }
    }

    fn emit_error(
        &self,
        phase: DeliveryPhase,
        operation_id: Option<&str>,
        scope: &RecordScope,
        error: DeliveryError,
    ) {
        if !self.diagnostic_enabled() {
            return;
        }
        let (kind, outcome) = match error {
            DeliveryError::Store => (EvidenceKind::Outcome, DiagnosticOutcome::Failed),
            _ => (EvidenceKind::GateRejected, DiagnosticOutcome::Rejected),
        };
        self.emit_delivery(
            kind,
            error.code(),
            Some(outcome),
            phase,
            scope.clone(),
            None,
            None,
            EntityRef {
                operation_id: operation_id.map(|op| op.to_string()),
                scope: Self::scope_entity(scope),
                ..Default::default()
            },
        );
    }

    fn claim_entity(
        operation_id: &str,
        scope: &RecordScope,
        claim_token: &str,
        attempt_number: u64,
        worker_id: Option<String>,
    ) -> EntityRef {
        EntityRef {
            operation_id: Some(operation_id.to_string()),
            claim: Some(ClaimEntity {
                token: claim_token.to_string(),
                generation: attempt_number,
            }),
            scope: Self::scope_entity(scope),
            worker_id,
            ..Default::default()
        }
    }

    pub fn with_scope_authority(mut self, scope_authority: &'a dyn ScopeAuthority) -> Self {
        self.scope_authority = scope_authority;
        self
    }

    /// Fence claims by composition owner epoch (repair R2-B2): the
    /// in-transaction claim guard additionally requires the durable
    /// head's owner epoch to equal `epoch`. Set by the spine from
    /// the claiming handle; standalone coordinators leave it `None`.
    pub fn with_owner_epoch(mut self, epoch: u64) -> Self {
        self.owner_epoch = Some(epoch);
        self
    }

    /// Register verified idempotency declarations (immutable
    /// snapshot for this coordinator; revocation = rebuild
    /// coordinators with a new snapshot — review 2F §4).
    pub fn with_started_reclaim_declarations(
        mut self,
        declarations: impl IntoIterator<Item = (String, u32)>,
    ) -> Self {
        self.reclaim_declarations = std::sync::Arc::new(declarations.into_iter().collect());
        self
    }

    fn valid_idempotency_declaration(&self, intent: &DeliveryIntent) -> bool {
        match &intent.started_reclaim {
            StartedReclaimPolicy::RetainUncertain => false,
            StartedReclaimPolicy::IdempotentDeclared {
                authority_id,
                declaration_version,
            } => self
                .reclaim_declarations
                .contains(&(authority_id.clone(), *declaration_version)),
        }
    }

    fn scope_is_current(&self, scope: &RecordScope) -> bool {
        match scope {
            RecordScope::Namespace {
                namespace,
                generation,
            } => self
                .scope_authority
                .is_active_generation(namespace, *generation),
            RecordScope::Background { .. } => true,
        }
    }

    /// Persist a committed intent. Does not require the scope to still
    /// be current: a record committed just before a switch is retained
    /// paused rather than lost.
    pub fn enqueue(&self, intent: DeliveryIntent) -> Result<(), DeliveryError> {
        let enabled = self.diagnostic_enabled();
        let evidence_op = if enabled {
            Some(intent.operation_id.clone())
        } else {
            None
        };
        let evidence_scope = if enabled {
            Some(intent.scope.clone())
        } else {
            None
        };
        if intent.operation_id.trim().is_empty() || !intent.scope.is_valid() {
            if let Some(scope) = &evidence_scope {
                self.emit_error(
                    DeliveryPhase::Enqueued,
                    evidence_op.as_deref(),
                    scope,
                    DeliveryError::InvalidScope,
                );
            }
            return Err(DeliveryError::InvalidScope);
        }
        if matches!(
            intent.started_reclaim,
            StartedReclaimPolicy::IdempotentDeclared { .. }
        ) && !self.valid_idempotency_declaration(&intent)
        {
            // Unregistered declaration: caller assertion alone can
            // never elevate a record to reclaimable (review 2F §3).
            if let Some(scope) = &evidence_scope {
                self.emit_error(
                    DeliveryPhase::Enqueued,
                    evidence_op.as_deref(),
                    scope,
                    DeliveryError::InvalidEvidence,
                );
            }
            return Err(DeliveryError::InvalidEvidence);
        }
        enum EnqueueTx {
            Inserted,
            Duplicate,
        }
        let mapped = self.store.transact(|tx| -> Result<EnqueueTx, ()> {
            let records = tx.records();
            if records.iter().any(|r| {
                r.intent.operation_id == intent.operation_id && r.intent.scope == intent.scope
            }) {
                return Ok(EnqueueTx::Duplicate);
            }
            let sequence = records.iter().map(|r| r.sequence).max().unwrap_or(0) + 1;
            tx.insert(StoredRecord {
                intent,
                sequence,
                claim: None,
                attempt_count: 0,
                next_attempt_at_ms: i64::MIN,
                completed: false,
                terminal: None,
                user_actionable_code: None,
                last_outcome_code: None,
                last_claim_worker: None,
                certainty: ExternalCertainty::NotStarted,
                uncertain_since_ms: None,
                last_reconcile_evidence_ref: None,
            })?;
            Ok(EnqueueTx::Inserted)
        });
        let result = match mapped {
            Ok(EnqueueTx::Inserted) => Ok(()),
            Ok(EnqueueTx::Duplicate) => Err(DeliveryError::DuplicateOperation),
            Err(()) => Err(DeliveryError::Store),
        };
        if enabled {
            if let (Some(op), Some(scope)) = (&evidence_op, &evidence_scope) {
                match &result {
                    Ok(()) => self.emit_delivery(
                        EvidenceKind::Transition,
                        "enqueued",
                        Some(DiagnosticOutcome::Succeeded),
                        DeliveryPhase::Enqueued,
                        scope.clone(),
                        Some(ExternalCertainty::NotStarted),
                        None,
                        EntityRef {
                            operation_id: Some(op.clone()),
                            scope: Self::scope_entity(scope),
                            ..Default::default()
                        },
                    ),
                    Err(error) => self.emit_error(DeliveryPhase::Enqueued, Some(op), scope, *error),
                }
            }
        }
        result
    }

    /// Redacted inspection (Module 9 §7, Phase 12b Option 3):
    /// returns the operational projection only — never the
    /// stored payload. One store transaction read (`WithinTx`),
    /// watermark captured before the read, pull-only, emits no
    /// evidence. Missing record is a successful `Ok(None)`;
    /// store failure is a typed `InspectionError`, never an
    /// empty/default success. Single-record by identity, so the
    /// result is inherently bounded (`limit: None`).
    pub fn inspect(
        &self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<InspectionResult<Option<DeliveryInspection>>, InspectionError> {
        let watermark = self
            .diagnostic_handle
            .as_ref()
            .map(|handle| handle.watermark());
        match self.inspect_full(operation_id, scope) {
            Ok(Some(record)) => Ok(InspectionResult::new(
                Some(DeliveryInspection::project(record)),
                Consistency::WithinTx,
                watermark,
            )),
            Ok(None) => Ok(InspectionResult::new(
                None,
                Consistency::WithinTx,
                watermark,
            )),
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Delivery,
                error.code(),
            )),
        }
    }

    /// Trusted full-record read for Delivery/Lifecycle internal
    /// paths only (claim fencing, reclaim policy, delegation
    /// state). Not a diagnostic surface: exposes payloads and
    /// must never feed presentation.
    pub(crate) fn inspect_full(
        &self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<Option<StoredRecord>, DeliveryError> {
        self.store
            .transact(|tx| {
                Ok(tx
                    .records()
                    .into_iter()
                    .find(|r| &r.intent.operation_id == operation_id && &r.intent.scope == scope))
            })
            .map_err(|_| DeliveryError::Store)
    }

    /// Atomically claim the earliest eligible record for `scope`.
    /// The scope guard and the claim stamp commit in ONE transaction
    /// (§5.6.1); attempt budget counts claims, bounding crash-loops.
    pub fn claim_next(
        &self,
        scope: &RecordScope,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        if matches!(scope, RecordScope::Namespace { .. }) && !self.scope_is_current(scope) {
            self.emit_error(
                DeliveryPhase::Claimed,
                None,
                scope,
                DeliveryError::ScopeStale,
            );
            return Err(DeliveryError::ScopeStale);
        }

        // §5.6.1 single-transaction claim (repair R2-M1 doc fix): the
        // typed guard conditional write executes INSIDE this claim
        // transaction as its first step — there is no separate
        // pre-guard transaction. Stale scope (or a fenced owner
        // epoch) surfaces as ScopeStale, never as Store.
        enum ClaimTx {
            Claimed(Option<Claim>),
            StaleScope,
        }
        let result: Result<ClaimTx, DeliveryError> = (|| {
            self.store
                .transact(|tx| -> Result<ClaimTx, ()> {
                    match tx.guard_scope_typed(scope, self.owner_epoch) {
                        Ok(GuardOutcome::Current) => {}
                        Ok(GuardOutcome::Stale) => return Ok(ClaimTx::StaleScope),
                        Err(()) => return Err(()),
                    }
                    let before = tx.records();
                    let mut records = before.clone();

                    loop {
                        let mut changed = false;
                        // Terminalize expired exhausted claims.
                        for record in records.iter_mut() {
                            if record.completed
                                || record.terminal.is_some()
                                || record.user_actionable_code.is_some()
                            {
                                continue;
                            }
                            let claim_expired = record
                                .claim
                                .as_ref()
                                .is_some_and(|c| c.expires_at_ms <= now_ms);
                            if claim_expired && record.attempt_count >= self.policy.max_attempts {
                                record.claim = None;
                                record.terminal = Some(TerminalInfo {
                                    code: record
                                        .last_outcome_code
                                        .unwrap_or("attempt_budget_exhausted"),
                                    exhausted: true,
                                    kind: TerminalKind::BudgetExhausted,
                                });
                                changed = true;
                            }
                        }

                        let mut candidate_indices: Vec<usize> = records
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| &r.intent.scope == scope)
                            .filter(|(_, r)| !r.completed && r.terminal.is_none())
                            .filter(|(_, r)| r.user_actionable_code.is_none())
                            .filter(|(_, r)| r.next_attempt_at_ms <= now_ms)
                            .filter(|(_, r)| {
                                r.claim.as_ref().is_none_or(|c| c.expires_at_ms <= now_ms)
                            })
                            .filter(|(_, r)| !lane_blocked(r, &records))
                            .filter(|(_, r)| {
                                !(r.certainty == ExternalCertainty::Uncertain
                                    && !self.valid_idempotency_declaration(&r.intent))
                            })
                            .map(|(idx, _)| idx)
                            .collect();
                        candidate_indices.sort_by_key(|&idx| records[idx].sequence);

                        if let Some(idx) = candidate_indices.into_iter().next() {
                            if records[idx].attempt_count >= self.policy.max_attempts {
                                // Unclaimed exhausted record (e.g. max_attempts == 0,
                                // or a crash after claim-count with no live claim).
                                records[idx].claim = None;
                                records[idx].terminal = Some(TerminalInfo {
                                    code: "attempt_budget_exhausted",
                                    exhausted: true,
                                    kind: TerminalKind::BudgetExhausted,
                                });
                                sync_records(tx, &before, &records)?;
                                continue;
                            }
                            records[idx].attempt_count += 1;
                            let claim_token = format!(
                                "{}#{}",
                                records[idx].intent.operation_id, records[idx].attempt_count
                            );
                            records[idx].claim = Some(ClaimInfo {
                                claim_token: claim_token.clone(),
                                worker_id: worker_id.to_string(),
                                expires_at_ms: lease_expires_at_ms,
                                started: false,
                            });
                            records[idx].last_claim_worker = Some(worker_id.to_string());
                            let claim = Claim {
                                operation_id: records[idx].intent.operation_id.clone(),
                                scope: records[idx].intent.scope.clone(),
                                claim_token,
                                attempt_number: records[idx].attempt_count,
                                expires_at_ms: lease_expires_at_ms,
                            };
                            sync_records(tx, &before, &records)?;
                            return Ok(ClaimTx::Claimed(Some(claim)));
                        }

                        if changed {
                            sync_records(tx, &before, &records)?;
                        }
                        return Ok(ClaimTx::Claimed(None));
                    }
                })
                .map_err(|_| DeliveryError::Store)
        })();
        let output = match result {
            Ok(ClaimTx::Claimed(c)) => Ok(c),
            Ok(ClaimTx::StaleScope) => Err(DeliveryError::ScopeStale),
            Err(e) => Err(e),
        };
        if enabled {
            match &output {
                Ok(Some(claim)) => self.emit_delivery(
                    EvidenceKind::Transition,
                    "claimed",
                    None,
                    DeliveryPhase::Claimed,
                    claim.scope.clone(),
                    None,
                    None,
                    Self::claim_entity(
                        &claim.operation_id,
                        &claim.scope,
                        &claim.claim_token,
                        claim.attempt_number,
                        Some(worker_id.to_string()),
                    ),
                ),
                Err(error) => self.emit_error(DeliveryPhase::Claimed, None, scope, *error),
                Ok(None) => {}
            }
        }
        output
    }

    /// Identity-bound claim (review 2C/2F): claim a *specified*
    /// operation only. The reclaim policy for started claims is
    /// read from the record's persisted `started_reclaim` field —
    /// never from the caller. Same-worker re-claim of a live claim
    /// returns it unchanged (idempotent, no budget increment).
    /// Ineligible target (leased by another, not due, lane-blocked,
    /// terminal, completed, user-actionable, budget exhausted, or
    /// retained-uncertain started) returns `Ok(None)` and stamps
    /// NOTHING — wrong-record claiming is structurally impossible.
    pub fn claim_specific(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        if matches!(scope, RecordScope::Namespace { .. }) && !self.scope_is_current(scope) {
            self.emit_error(
                DeliveryPhase::Claimed,
                Some(operation_id),
                scope,
                DeliveryError::ScopeStale,
            );
            return Err(DeliveryError::ScopeStale);
        }
        // Idempotent same-worker re-claims return the existing
        // claim without a transition: remember its token so the
        // post-claim emission below fires only on a new claim.
        let pre_claim_token = if enabled {
            self.inspect_full(operation_id, scope)
                .ok()
                .flatten()
                .and_then(|r| r.claim.map(|c| c.claim_token))
        } else {
            None
        };
        enum ClaimTx {
            Claimed(Option<Claim>),
            StaleScope,
        }
        let result: Result<ClaimTx, DeliveryError> = (|| {
            self.store
                .transact(|tx| -> Result<ClaimTx, ()> {
                    match tx.guard_scope_typed(scope, self.owner_epoch) {
                        Ok(GuardOutcome::Current) => {}
                        Ok(GuardOutcome::Stale) => return Ok(ClaimTx::StaleScope),
                        Err(()) => return Err(()),
                    }
                    let before = tx.records();
                    let mut records = before.clone();
                    let Some(idx) = records.iter().position(|r| {
                        r.intent.operation_id == operation_id && &r.intent.scope == scope
                    }) else {
                        return Ok(ClaimTx::Claimed(None));
                    };
                    // Same-worker live claim: idempotent return —
                    // UNLESS the record is retained-uncertain under
                    // THIS coordinator's declaration snapshot (m1):
                    // revocation gates even the live-claim return
                    // (no new stamp, no budget burn either way).
                    if let Some(current) = &records[idx].claim {
                        if current.expires_at_ms > now_ms {
                            if current.worker_id == worker_id
                                && records[idx].certainty == ExternalCertainty::Uncertain
                                && !self.valid_idempotency_declaration(&records[idx].intent.clone())
                            {
                                return Ok(ClaimTx::Claimed(None));
                            }
                            if current.worker_id == worker_id {
                                let claim = Claim {
                                    operation_id: records[idx].intent.operation_id.clone(),
                                    scope: records[idx].intent.scope.clone(),
                                    claim_token: current.claim_token.clone(),
                                    attempt_number: records[idx].attempt_count,
                                    expires_at_ms: current.expires_at_ms,
                                };
                                return Ok(ClaimTx::Claimed(Some(claim)));
                            }
                            return Ok(ClaimTx::Claimed(None));
                        }
                    }
                    // Started-claim retention (default policy):
                    // an expired started claim, or any record with
                    // sticky uncertainty, is not reclaimable unless
                    // the record's persisted policy declares
                    // idempotency (review 2F §5).
                    let retained = records[idx].certainty == ExternalCertainty::Uncertain
                        && !self.valid_idempotency_declaration(&records[idx].intent.clone());
                    if retained {
                        return Ok(ClaimTx::Claimed(None));
                    }
                    let eligible = !records[idx].completed
                        && records[idx].terminal.is_none()
                        && records[idx].user_actionable_code.is_none()
                        && records[idx].next_attempt_at_ms <= now_ms
                        && !lane_blocked(&records[idx].clone(), &records);
                    if !eligible {
                        return Ok(ClaimTx::Claimed(None));
                    }
                    if records[idx].attempt_count >= self.policy.max_attempts {
                        records[idx].claim = None;
                        records[idx].terminal = Some(TerminalInfo {
                            code: records[idx]
                                .last_outcome_code
                                .unwrap_or("attempt_budget_exhausted"),
                            exhausted: true,
                            kind: TerminalKind::BudgetExhausted,
                        });
                        sync_records(tx, &before, &records)?;
                        return Ok(ClaimTx::Claimed(None));
                    }
                    records[idx].attempt_count += 1;
                    let claim_token = format!(
                        "{}#{}",
                        records[idx].intent.operation_id, records[idx].attempt_count
                    );
                    records[idx].claim = Some(ClaimInfo {
                        claim_token: claim_token.clone(),
                        worker_id: worker_id.to_string(),
                        expires_at_ms: lease_expires_at_ms,
                        started: false,
                    });
                    records[idx].last_claim_worker = Some(worker_id.to_string());
                    let claim = Claim {
                        operation_id: records[idx].intent.operation_id.clone(),
                        scope: records[idx].intent.scope.clone(),
                        claim_token,
                        attempt_number: records[idx].attempt_count,
                        expires_at_ms: lease_expires_at_ms,
                    };
                    sync_records(tx, &before, &records)?;
                    Ok(ClaimTx::Claimed(Some(claim)))
                })
                .map_err(|_| DeliveryError::Store)
        })();
        let output = match result {
            Ok(ClaimTx::Claimed(c)) => Ok(c),
            Ok(ClaimTx::StaleScope) => Err(DeliveryError::ScopeStale),
            Err(e) => Err(e),
        };
        if enabled {
            match &output {
                Ok(Some(claim))
                    if pre_claim_token.as_deref() != Some(claim.claim_token.as_str()) =>
                {
                    self.emit_delivery(
                        EvidenceKind::Transition,
                        "claimed",
                        None,
                        DeliveryPhase::Claimed,
                        claim.scope.clone(),
                        None,
                        None,
                        Self::claim_entity(
                            &claim.operation_id,
                            &claim.scope,
                            &claim.claim_token,
                            claim.attempt_number,
                            Some(worker_id.to_string()),
                        ),
                    )
                }
                Err(error) => {
                    self.emit_error(DeliveryPhase::Claimed, Some(operation_id), scope, *error)
                }
                _ => {}
            }
        }
        output
    }

    /// Recover a live claim for this worker (review 2F §2):
    /// knowledge only — a recovered *started* claim carries no
    /// execution permission (`attempt` will refuse transport with
    /// `StartedUncertain`). Read-only.
    pub fn recover_claim(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        worker_id: &str,
        now_ms: i64,
    ) -> Result<Option<RecoveredClaim>, DeliveryError> {
        let record = self.inspect_full(operation_id, scope)?;
        Ok(match record {
            Some(rec) => match &rec.claim {
                Some(c) if c.worker_id == worker_id && c.expires_at_ms > now_ms => {
                    Some(RecoveredClaim {
                        started: c.started,
                        claim: Claim {
                            operation_id: rec.intent.operation_id.clone(),
                            scope: rec.intent.scope.clone(),
                            claim_token: c.claim_token.clone(),
                            attempt_number: rec.attempt_count,
                            expires_at_ms: c.expires_at_ms,
                        },
                    })
                }
                _ => None,
            },
            None => None,
        })
    }

    /// Release a claim without recording an execution outcome
    /// (review 2C §2/2F §5): never-started claims refund their
    /// budget unit; started claims do NOT refund and become
    /// `abandoned_after_start` with uncertainty retained.
    /// Stale tokens are a typed no-op (`ClaimLost`).
    pub fn release_claim(
        &self,
        claim: &Claim,
        _now_ms: i64,
    ) -> Result<ReleaseOutcome, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let Some(record) = find_record_mut(&mut records, &claim.operation_id, &claim.scope)
                else {
                    return Ok(ReleaseOutcome::ClaimLost);
                };
                if record.completed
                    || record.terminal.is_some()
                    || record.user_actionable_code.is_some()
                {
                    return Ok(ReleaseOutcome::ClaimLost);
                }
                let Some(current) = &record.claim else {
                    return Ok(ReleaseOutcome::ClaimLost);
                };
                if current.claim_token != claim.claim_token {
                    return Ok(ReleaseOutcome::ClaimLost);
                }
                let started = current.started;
                record.claim = None;
                let outcome = if started {
                    record.last_outcome_code = Some("abandoned_after_start");
                    ReleaseOutcome::ReleasedUncertain
                } else {
                    record.attempt_count = record.attempt_count.saturating_sub(1);
                    ReleaseOutcome::ReleasedRefunded
                };
                sync_records(tx, &before, &records)?;
                Ok(outcome)
            })
            .map_err(|_| DeliveryError::Store);
        if enabled {
            let (reason_code, outcome, certainty) = match &result {
                Ok(ReleaseOutcome::ReleasedRefunded) => {
                    ("released_refunded", DiagnosticOutcome::Succeeded, None)
                }
                Ok(ReleaseOutcome::ReleasedUncertain) => (
                    "released_uncertain",
                    DiagnosticOutcome::Deferred,
                    Some(ExternalCertainty::Uncertain),
                ),
                Ok(ReleaseOutcome::ClaimLost) => ("claim_lost", DiagnosticOutcome::Rejected, None),
                Err(error) => (error.code(), DiagnosticOutcome::Failed, None),
            };
            self.emit_delivery(
                EvidenceKind::Outcome,
                reason_code,
                Some(outcome),
                DeliveryPhase::Released,
                claim.scope.clone(),
                certainty,
                None,
                Self::claim_entity(
                    &claim.operation_id,
                    &claim.scope,
                    &claim.claim_token,
                    claim.attempt_number,
                    None,
                ),
            );
        }
        result
    }

    /// Reconcile an uncertain started execution from bound external
    /// evidence (review 2F §4). Authority matrix: `NotApplied`
    /// requires `DownstreamStatus`; `Applied`/
    /// `ResponsibilityTransferred` accept any source;
    /// `StillUncertain` never mutates. Stale generation or
    /// pre-uncertainty observations are rejected; replay of the
    /// same `evidence_ref` is idempotent.
    pub fn reconcile_started(
        &self,
        evidence: &StartedEvidence,
    ) -> Result<ReconcileOutcome, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        if evidence.outcome == ExternalOutcome::NotApplied
            && !matches!(evidence.source, EvidenceSource::DownstreamStatus { .. })
        {
            self.emit_error(
                DeliveryPhase::Reconciled,
                Some(&evidence.operation_id),
                &evidence.scope,
                DeliveryError::InvalidEvidence,
            );
            return Err(DeliveryError::InvalidEvidence);
        }
        let result = self
            .store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let op_matches = records
                    .iter()
                    .any(|r| r.intent.operation_id == evidence.operation_id);
                let Some(record) =
                    find_record_mut(&mut records, &evidence.operation_id, &evidence.scope)
                else {
                    return Ok(if op_matches {
                        ReconcileOutcome::ScopeMismatch
                    } else {
                        ReconcileOutcome::UnknownOperation
                    });
                };
                if record.last_reconcile_evidence_ref.as_deref()
                    == Some(evidence.evidence_ref.as_str())
                {
                    return Ok(ReconcileOutcome::AlreadyReconciled);
                }
                if record.certainty == ExternalCertainty::CertainNotApplied
                    && matches!(
                        evidence.outcome,
                        ExternalOutcome::Applied | ExternalOutcome::ResponsibilityTransferred
                    )
                {
                    return Ok(ReconcileOutcome::ContradictoryEvidence);
                }
                if record.certainty != ExternalCertainty::Uncertain {
                    return Ok(ReconcileOutcome::NotUncertain);
                }
                if let EvidenceSource::ExecutorReport { worker_id } = &evidence.source {
                    // Agreed rule (2F): an ExecutorReport binds only
                    // while the reporting worker holds the LIVE
                    // claim. After release/expiry-and-reclaim the
                    // executor's say-so alone cannot resolve
                    // uncertainty (DownstreamStatus is the
                    // authoritative path then); last_claim_worker is
                    // provenance, never authority — a delayed report
                    // from a former claimant must not land.
                    // "Live" means the claim is PRESENT on the
                    // record for that worker: lease expiry alone
                    // does not clear it (a reclaim replaces it, and
                    // generation binding then rejects the old
                    // holder's report as stale/source-mismatched).
                    let bound = record
                        .claim
                        .as_ref()
                        .is_some_and(|c| &c.worker_id == worker_id);
                    if !bound {
                        return Ok(ReconcileOutcome::SourceMismatch);
                    }
                }
                if evidence.attempted_generation != record.attempt_count {
                    return Ok(ReconcileOutcome::StaleEvidence);
                }
                if let Some(since) = record.uncertain_since_ms {
                    if evidence.observed_at_ms < since {
                        return Ok(ReconcileOutcome::StaleEvidence);
                    }
                }
                match evidence.outcome {
                    ExternalOutcome::StillUncertain => {
                        record.last_reconcile_evidence_ref = Some(evidence.evidence_ref.clone());
                        sync_records(tx, &before, &records)?;
                        return Ok(ReconcileOutcome::StillUncertain);
                    }
                    ExternalOutcome::Applied | ExternalOutcome::ResponsibilityTransferred => {
                        record.completed = true;
                        record.terminal = None;
                        record.user_actionable_code = None;
                        record.claim = None;
                        record.certainty = ExternalCertainty::CertainApplied;
                        record.uncertain_since_ms = None;
                        record.last_outcome_code = Some(match evidence.outcome {
                            ExternalOutcome::Applied => "applied",
                            _ => "accepted_responsibility_transferred",
                        });
                        record.last_reconcile_evidence_ref = Some(evidence.evidence_ref.clone());
                        sync_records(tx, &before, &records)?;
                        return Ok(ReconcileOutcome::ReconciledCompleted);
                    }
                    ExternalOutcome::NotApplied => {
                        record.claim = None;
                        record.terminal = None;
                        record.user_actionable_code = None;
                        record.certainty = ExternalCertainty::CertainNotApplied;
                        record.uncertain_since_ms = None;
                        record.last_outcome_code = Some("reconciled_not_applied");
                        record.last_reconcile_evidence_ref = Some(evidence.evidence_ref.clone());
                        sync_records(tx, &before, &records)?;
                        return Ok(ReconcileOutcome::ReconciledNotApplied);
                    }
                }
            })
            .map_err(|_| DeliveryError::Store);
        if enabled {
            let worker_id = match &evidence.source {
                EvidenceSource::ExecutorReport { worker_id } => Some(worker_id.clone()),
                _ => None,
            };
            let (reason_code, outcome, certainty) = match &result {
                Ok(ReconcileOutcome::ReconciledCompleted) => (
                    "reconciled_completed",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainApplied),
                ),
                Ok(ReconcileOutcome::ReconciledNotApplied) => (
                    "reconciled_not_applied",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainNotApplied),
                ),
                Ok(ReconcileOutcome::StillUncertain) => (
                    "still_uncertain",
                    DiagnosticOutcome::Deferred,
                    Some(ExternalCertainty::Uncertain),
                ),
                Ok(ReconcileOutcome::AlreadyReconciled) => {
                    ("already_reconciled", DiagnosticOutcome::Succeeded, None)
                }
                Ok(ReconcileOutcome::SourceMismatch) => {
                    ("source_mismatch", DiagnosticOutcome::Rejected, None)
                }
                Ok(ReconcileOutcome::ContradictoryEvidence) => (
                    "contradictory_evidence",
                    DiagnosticOutcome::Rejected,
                    Some(ExternalCertainty::CertainNotApplied),
                ),
                Ok(ReconcileOutcome::StaleEvidence) => (
                    "stale_evidence",
                    DiagnosticOutcome::StaleIgnored,
                    Some(ExternalCertainty::Uncertain),
                ),
                Ok(ReconcileOutcome::NotUncertain) => {
                    ("not_uncertain", DiagnosticOutcome::Rejected, None)
                }
                Ok(ReconcileOutcome::ScopeMismatch) => {
                    ("scope_mismatch", DiagnosticOutcome::Rejected, None)
                }
                Ok(ReconcileOutcome::UnknownOperation) => {
                    ("unknown_operation", DiagnosticOutcome::Rejected, None)
                }
                Err(error) => (error.code(), DiagnosticOutcome::Failed, None),
            };
            self.emit_delivery(
                EvidenceKind::Outcome,
                reason_code,
                Some(outcome),
                DeliveryPhase::Reconciled,
                evidence.scope.clone(),
                certainty,
                None,
                EntityRef {
                    operation_id: Some(evidence.operation_id.clone()),
                    scope: Self::scope_entity(&evidence.scope),
                    worker_id,
                    ..Default::default()
                },
            );
        }
        result
    }

    /// Run one claimed attempt. The transport callback is invoked
    /// outside any storage transaction; host-supplied now_ms is used
    /// for all expiry/due decisions in this prototype.
    /// Standalone semantics: scope is checked at entry (the only
    /// ordering available without the composition spine). Spine
    /// hosts must use `attempt_after_initiation` after their
    /// initiation guard instead (contract §5.6.2).
    pub fn attempt<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        self.attempt_inner(claim, now_ms, transport, true)
    }

    /// Initiation-guarded attempt (composition contract §5.6.2):
    /// identical fencing to `attempt`, except there is **no**
    /// point-in-time scope recheck after the caller's initiation
    /// guard has committed. The guard commit is the linearization
    /// point; once it succeeds, the send is in-flight by definition
    /// and a later scope switch cannot retroactively abort it.
    ///
    /// `attempt` (above) keeps its standalone semantics for hosts
    /// without the composition spine: there, the pre-send scope
    /// check is the only ordering available. Composition hosts must
    /// use this entry point (via the spine's `attempt_guarded`)
    /// so the two orderings never mix silently.
    pub fn attempt_after_initiation<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        self.attempt_inner(claim, now_ms, transport, false)
    }

    fn attempt_inner<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
        check_scope_now: bool,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        let result = self.attempt_inner_impl(claim, now_ms, transport, check_scope_now);
        if self.diagnostic_enabled() {
            let (reason_code, outcome, certainty, terminal_kind) = match &result {
                Ok(AttemptOutcome::Completed) => (
                    "completed",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainApplied),
                    None,
                ),
                Ok(AttemptOutcome::AlreadyCompleted) => (
                    "already_completed",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainApplied),
                    None,
                ),
                Ok(AttemptOutcome::ProgressRecorded) => (
                    "progress",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::Uncertain),
                    None,
                ),
                Ok(AttemptOutcome::RetryScheduled) => (
                    "retry_scheduled",
                    DiagnosticOutcome::Deferred,
                    Some(ExternalCertainty::Uncertain),
                    None,
                ),
                Ok(AttemptOutcome::Terminal) => {
                    match self.inspect_full(&claim.operation_id, &claim.scope) {
                        Ok(Some(record)) => match record.terminal {
                            Some(info) => (
                                info.code,
                                DiagnosticOutcome::Failed,
                                Some(record.certainty),
                                Some(info.kind),
                            ),
                            None => (
                                "terminal",
                                DiagnosticOutcome::Failed,
                                Some(record.certainty),
                                None,
                            ),
                        },
                        _ => ("terminal", DiagnosticOutcome::Failed, None, None),
                    }
                }
                Ok(AttemptOutcome::UserActionablePaused) => (
                    "user_actionable",
                    DiagnosticOutcome::Deferred,
                    Some(ExternalCertainty::Uncertain),
                    None,
                ),
                Ok(AttemptOutcome::StartedUncertain) => (
                    "started_uncertain",
                    DiagnosticOutcome::Rejected,
                    Some(ExternalCertainty::Uncertain),
                    None,
                ),
                Ok(AttemptOutcome::StaleAttemptIgnored) => (
                    "stale_attempt_ignored",
                    DiagnosticOutcome::StaleIgnored,
                    None,
                    None,
                ),
                Ok(AttemptOutcome::ClaimLost) => {
                    ("claim_lost", DiagnosticOutcome::Rejected, None, None)
                }
                Ok(AttemptOutcome::ScopeStale) => {
                    ("scope_stale", DiagnosticOutcome::Rejected, None, None)
                }
                Ok(AttemptOutcome::UnknownOperation) => {
                    ("unknown_operation", DiagnosticOutcome::Rejected, None, None)
                }
                Err(error) => (error.code(), DiagnosticOutcome::Failed, None, None),
            };
            self.emit_delivery(
                EvidenceKind::Outcome,
                reason_code,
                Some(outcome),
                DeliveryPhase::Finished,
                claim.scope.clone(),
                certainty,
                terminal_kind,
                Self::claim_entity(
                    &claim.operation_id,
                    &claim.scope,
                    &claim.claim_token,
                    claim.attempt_number,
                    None,
                ),
            );
        }
        result
    }

    fn attempt_inner_impl<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
        check_scope_now: bool,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        let enabled = self.diagnostic_enabled();
        if check_scope_now
            && matches!(claim.scope, RecordScope::Namespace { .. })
            && !self.scope_is_current(&claim.scope)
        {
            return Ok(AttemptOutcome::ScopeStale);
        }

        // Pre-send fencing check (claim token + lease only — scope
        // currency is the caller's guard, per §5.6.2).
        let precheck = self.inspect_full(&claim.operation_id, &claim.scope)?;
        let Some(record) = precheck else {
            return Ok(AttemptOutcome::UnknownOperation);
        };
        if record.completed {
            return Ok(AttemptOutcome::AlreadyCompleted);
        }
        match &record.claim {
            Some(current)
                if current.claim_token == claim.claim_token && current.expires_at_ms > now_ms => {}
            _ => return Ok(AttemptOutcome::ClaimLost),
        }
        let started_worker = if enabled {
            record.claim.as_ref().map(|c| c.worker_id.clone())
        } else {
            None
        };

        // Persisted started marker (review 2F §5): a separate tx
        // between fence precheck and transport. Already-started
        // claims (recovered or retried) refuse transport here.
        enum MarkOutcome {
            StartedNow,
            AlreadyStarted,
            ClaimLost,
        }
        let mark = self.store.transact(|tx| -> Result<MarkOutcome, ()> {
            let before = tx.records();
            let mut records = before.clone();
            let Some(rec) = find_record_mut(&mut records, &claim.operation_id, &claim.scope) else {
                return Ok(MarkOutcome::ClaimLost);
            };
            let Some(current) = &rec.claim else {
                return Ok(MarkOutcome::ClaimLost);
            };
            if current.claim_token != claim.claim_token || current.expires_at_ms <= now_ms {
                return Ok(MarkOutcome::ClaimLost);
            }
            if current.started {
                return Ok(MarkOutcome::AlreadyStarted);
            }
            if let Some(c) = &mut rec.claim {
                c.started = true;
            }
            rec.certainty = ExternalCertainty::Uncertain;
            rec.uncertain_since_ms = Some(now_ms);
            sync_records(tx, &before, &records)?;
            Ok(MarkOutcome::StartedNow)
        });
        match mark {
            Ok(MarkOutcome::StartedNow) => {
                // Mark transaction committed: transport has not run
                // yet and no locks are held by this coordinator.
                if enabled {
                    self.emit_delivery(
                        EvidenceKind::Transition,
                        "started",
                        None,
                        DeliveryPhase::Started,
                        claim.scope.clone(),
                        Some(ExternalCertainty::Uncertain),
                        None,
                        Self::claim_entity(
                            &claim.operation_id,
                            &claim.scope,
                            &claim.claim_token,
                            claim.attempt_number,
                            started_worker,
                        ),
                    );
                }
            }
            Ok(MarkOutcome::AlreadyStarted) => return Ok(AttemptOutcome::StartedUncertain),
            Ok(MarkOutcome::ClaimLost) => return Ok(AttemptOutcome::ClaimLost),
            Err(()) => return Err(DeliveryError::Store),
        }

        let outcome = transport(&record.intent);

        let applied = self.store.transact(|tx| {
            let before = tx.records();
            let mut records = before.clone();
            let Some(record) = find_record_mut(&mut records, &claim.operation_id, &claim.scope)
            else {
                return Ok(AttemptOutcome::UnknownOperation);
            };

            let fenced = record
                .claim
                .as_ref()
                .is_some_and(|c| c.claim_token == claim.claim_token);
            if outcome.is_completion() {
                // Completion evidence is UNFENCED by claim token
                // (2F agreed rule): authoritative evidence of
                // application outranks local execution ownership —
                // it may complete the record and clear a newer
                // claim, exactly like record_completion. What
                // fences completions is the certainty contradiction
                // below, never token currency. Non-completion
                // outcomes remain token-fenced (next branch).
                if record.completed {
                    // Idempotent duplicate: no mutation of the
                    // completed record.
                    return Ok(AttemptOutcome::AlreadyCompleted);
                }
                if record.certainty == ExternalCertainty::CertainNotApplied {
                    // Contradiction: Applied evidence after
                    // authoritative definitive non-application is
                    // rejected on every evidence path (attempt,
                    // record_completion, reconcile) — never
                    // last-writer-wins (audit B2's surviving half).
                    return Ok(AttemptOutcome::StaleAttemptIgnored);
                }
                record.completed = true;
                record.terminal = None;
                record.user_actionable_code = None;
                record.claim = None;
                record.certainty = ExternalCertainty::CertainApplied;
                record.uncertain_since_ms = None;
                record.last_outcome_code = outcome.code();
                sync_records(tx, &before, &records)?;
                return Ok(AttemptOutcome::Completed);
            }

            if !fenced {
                // Non-completion outcomes (Progress/Retryable/
                // Unknown/Terminal/UserActionable and
                // DefinitivelyNotApplied) are LOCAL scheduling
                // dispositions and remain claim-token fenced: a
                // stale executor must not disposition a newer
                // claim, nor mutate a completed record (its claim
                // was cleared by completion, so fenced is false).
                return Ok(AttemptOutcome::StaleAttemptIgnored);
            }
            record.last_outcome_code = outcome.code();
            if matches!(outcome, TransportOutcome::DefinitivelyNotApplied { .. }) {
                record.certainty = ExternalCertainty::CertainNotApplied;
                record.uncertain_since_ms = None;
            }
            // Progress/Retryable/Unknown/UserActionable/Terminal:
            // attempt dispositioned locally, certainty UNCHANGED
            // (still Uncertain if started) — never let a local
            // scheduling decision become external evidence (2F §1).
            let result = match outcome {
                TransportOutcome::Progress { next_attempt_at_ms } => {
                    record.claim = None;
                    record.next_attempt_at_ms = next_attempt_at_ms;
                    AttemptOutcome::ProgressRecorded
                }
                TransportOutcome::Retryable {
                    next_attempt_at_ms, ..
                }
                | TransportOutcome::Unknown {
                    next_attempt_at_ms, ..
                } => {
                    record.claim = None;
                    if record.attempt_count >= self.policy.max_attempts {
                        record.terminal = Some(TerminalInfo {
                            code: outcome.code().unwrap_or("attempt_budget_exhausted"),
                            exhausted: true,
                            kind: TerminalKind::BudgetExhausted,
                        });
                        AttemptOutcome::Terminal
                    } else {
                        record.next_attempt_at_ms = next_attempt_at_ms;
                        AttemptOutcome::RetryScheduled
                    }
                }
                TransportOutcome::Terminal { code } => {
                    record.claim = None;
                    record.terminal = Some(TerminalInfo {
                        code,
                        exhausted: false,
                        kind: TerminalKind::TransportTerminal,
                    });
                    AttemptOutcome::Terminal
                }
                TransportOutcome::DefinitivelyNotApplied { code } => {
                    record.claim = None;
                    record.terminal = Some(TerminalInfo {
                        code,
                        exhausted: false,
                        kind: TerminalKind::DefinitivelyNotApplied,
                    });
                    AttemptOutcome::Terminal
                }
                TransportOutcome::UserActionable { code } => {
                    record.claim = None;
                    record.user_actionable_code = Some(code);
                    AttemptOutcome::UserActionablePaused
                }
                TransportOutcome::Applied | TransportOutcome::AcceptedResponsibilityTransferred => {
                    unreachable!("completion handled above")
                }
            };
            sync_records(tx, &before, &records)?;
            Ok(result)
        });
        applied.map_err(|_| DeliveryError::Store)
    }

    /// Record asynchronous completion evidence (e.g. an applied ack
    /// arriving after acceptance/progress). Idempotent for retained
    /// records; ignored for purged/unknown records.
    ///
    /// Freshness non-claim (audit m3): `CompletionEvidence` carries
    /// no generation/worker/evidence-ref binding, so a stale ack
    /// arriving after reclaim is accepted and resolves the record.
    /// Binding evidence to the current attempt generation is the
    /// host/M6 obligation (generation-aware ack channels); this
    /// entry point must only be fed attempt-current evidence.
    pub fn record_completion(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        evidence: CompletionEvidence,
    ) -> Result<CompletionOutcome, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let op_matches = records
                    .iter()
                    .any(|r| r.intent.operation_id == operation_id);
                let Some(record) = find_record_mut(&mut records, operation_id, scope) else {
                    return Ok(if op_matches {
                        CompletionOutcome::ScopeMismatch
                    } else {
                        CompletionOutcome::UnknownOperation
                    });
                };
                if record.completed {
                    return Ok(CompletionOutcome::AlreadyCompleted);
                }
                if record.certainty == ExternalCertainty::CertainNotApplied {
                    // Definitive non-application contradicts applied
                    // evidence (review 2F final §2). Keyed on
                    // CERTAINTY, not terminal kind: a later attempt
                    // that legitimately started has already returned
                    // certainty to Uncertain (mark_started), so its
                    // completion evidence is accepted; a merely
                    // transport-terminal record (certainty Uncertain)
                    // likewise accepts evidence — evidence outranks
                    // the local scheduling stop, never a certainty.
                    return Ok(CompletionOutcome::ContradictoryCertainty);
                }
                record.completed = true;
                record.terminal = None;
                record.user_actionable_code = None;
                record.claim = None;
                record.certainty = ExternalCertainty::CertainApplied;
                record.uncertain_since_ms = None;
                record.last_outcome_code = Some(match evidence {
                    CompletionEvidence::Applied => "applied",
                    CompletionEvidence::ResponsibilityTransferred => {
                        "accepted_responsibility_transferred"
                    }
                });
                sync_records(tx, &before, &records)?;
                Ok(CompletionOutcome::Recorded)
            })
            .map_err(|_| DeliveryError::Store);
        if enabled {
            let (reason_code, outcome, certainty) = match &result {
                Ok(CompletionOutcome::Recorded) => (
                    "recorded",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainApplied),
                ),
                Ok(CompletionOutcome::AlreadyCompleted) => (
                    "already_completed",
                    DiagnosticOutcome::Succeeded,
                    Some(ExternalCertainty::CertainApplied),
                ),
                Ok(CompletionOutcome::ContradictoryCertainty) => (
                    "contradictory_certainty",
                    DiagnosticOutcome::Rejected,
                    Some(ExternalCertainty::CertainNotApplied),
                ),
                Ok(CompletionOutcome::UnknownOperation) => {
                    ("unknown_operation", DiagnosticOutcome::Rejected, None)
                }
                Ok(CompletionOutcome::ScopeMismatch) => {
                    ("scope_mismatch", DiagnosticOutcome::Rejected, None)
                }
                Err(error) => (error.code(), DiagnosticOutcome::Failed, None),
            };
            self.emit_delivery(
                EvidenceKind::Outcome,
                reason_code,
                Some(outcome),
                DeliveryPhase::Finished,
                scope.clone(),
                certainty,
                None,
                EntityRef {
                    operation_id: Some(operation_id.to_string()),
                    scope: Self::scope_entity(scope),
                    ..Default::default()
                },
            );
        }
        result
    }

    /// Resume a user-actionable-paused record after the host remedy.
    pub fn resume_after_user_action(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        next_attempt_at_ms: i64,
    ) -> Result<bool, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let Some(record) = find_record_mut(&mut records, operation_id, scope) else {
                    return Ok(false);
                };
                if record.user_actionable_code.is_none() {
                    return Ok(false);
                }
                record.user_actionable_code = None;
                record.next_attempt_at_ms = next_attempt_at_ms;
                sync_records(tx, &before, &records)?;
                Ok(true)
            })
            .map_err(|_| DeliveryError::Store);
        if enabled {
            match &result {
                Ok(true) => self.emit_delivery(
                    EvidenceKind::Transition,
                    "resumed",
                    Some(DiagnosticOutcome::Succeeded),
                    DeliveryPhase::Resumed,
                    scope.clone(),
                    None,
                    None,
                    EntityRef {
                        operation_id: Some(operation_id.to_string()),
                        scope: Self::scope_entity(scope),
                        ..Default::default()
                    },
                ),
                Err(error) => {
                    self.emit_error(DeliveryPhase::Resumed, Some(operation_id), scope, *error)
                }
                Ok(false) => {}
            }
        }
        result
    }

    /// Remove a completed record at the host's retention horizon.
    /// Completion evidence after purge is ignored (see SCOPE-5).
    pub fn purge_finished(
        &self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<bool, DeliveryError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let exists_completed = tx.records().iter().any(|r| {
                    r.intent.operation_id == operation_id && &r.intent.scope == scope && r.completed
                });
                if !exists_completed {
                    return Ok(false);
                }
                tx.remove(operation_id, scope)?;
                Ok(true)
            })
            .map_err(|_| DeliveryError::Store);
        if enabled {
            match &result {
                Ok(true) => self.emit_delivery(
                    EvidenceKind::Transition,
                    "purged",
                    Some(DiagnosticOutcome::Succeeded),
                    DeliveryPhase::Purged,
                    scope.clone(),
                    None,
                    None,
                    EntityRef {
                        operation_id: Some(operation_id.to_string()),
                        scope: Self::scope_entity(scope),
                        ..Default::default()
                    },
                ),
                Err(error) => {
                    self.emit_error(DeliveryPhase::Purged, Some(operation_id), scope, *error)
                }
                Ok(false) => {}
            }
        }
        result
    }
}

fn lane_blocked(record: &StoredRecord, records: &[StoredRecord]) -> bool {
    let Some(lane) = &record.intent.ordering_lane else {
        return false;
    };
    records.iter().any(|other| {
        other.intent.scope == record.intent.scope
            && other.intent.ordering_lane.as_ref() == Some(lane)
            && other.sequence < record.sequence
            && !other.completed
    })
}

#[cfg(test)]
mod tests;
