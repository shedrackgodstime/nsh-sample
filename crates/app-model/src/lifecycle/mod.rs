//! Module 7 core-tier lifecycle coordinator (contract rev. 5).
//!
//! Owns, for *declared* obligations: work registration/identity,
//! work-state transitions, eligibility evaluation, attempt
//! creation/claiming/fencing, completion-evidence application
//! via supervision, and recovery classification. Handlers perform
//! the work itself (invoked by the caller between claim and
//! finish); hosts provide execution opportunities. Domain
//! execution lifecycles (e.g. Delivery) remain authoritative for
//! delegated work — this coordinator never creates competing
//! attempts for delegated obligations (contract §4 delegation).
//!
//! Persistence is a host-supplied port (`LifecycleStore`), mirroring
//! the Delivery/Composition snapshot-transaction pattern. No
//! scheduler, timer, or transport lives here.

use crate::diagnostics::{
    Consistency, DiagnosticsHandle, EntityRef, EvidenceDetail, EvidenceKind, EvidenceRecord,
    InspectionError, InspectionResult, Level, LifecycleEvidence, LifecyclePhase,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, SourceEventEntity,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Scoped identity of an external source event. Deduplication is
/// scoped by `source`: identical event ids from different sources
/// are distinct events and must never collide (contract §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceEventKey {
    pub source: String,
    pub event_id: String,
}

impl SourceEventKey {
    pub fn new(source: impl Into<String>, event_id: impl Into<String>) -> Self {
        SourceEventKey {
            source: source.into(),
            event_id: event_id.into(),
        }
    }
}

/// Durability guarantee a definition declares (contract §8).
/// DurableWorkflow is advanced-tier and intentionally absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability {
    Ephemeral,
    Recoverable,
    Persisted,
    DurableObligation,
}

/// What supervision does when an attempt fails (contract §7.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureAction {
    /// Work stays unresolved (Waiting); another attempt may run.
    StayWaiting,
    /// The obligation terminally fails.
    FailWork,
    /// Automated execution cannot safely continue.
    RequireIntervention,
}

impl FailureAction {
    pub fn code(self) -> &'static str {
        match self {
            FailureAction::StayWaiting => "stay_waiting",
            FailureAction::FailWork => "fail_work",
            FailureAction::RequireIntervention => "require_intervention",
        }
    }
}

/// Dependency-failure policy (contract §9.3): what happens when a
/// prerequisite terminally fails.
/// Data-dependency validity mode (contract §9.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataMode {
    /// Use captured revision; newer revisions don't change input.
    Snapshot,
    /// Resolve latest valid revision per attempt (or pinned).
    Latest,
    /// Validity condition must still hold at result commit.
    Continuous,
}

/// What recovery does with an uncertain external outcome
/// (contract §12.4): declared per definition, never assumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UncertainOutcomePolicy {
    /// Safe to retry (idempotent by declaration) -> Resume.
    SafeRetry,
    /// Wait for evidence before any new attempt.
    WaitForEvidence,
    /// Automated execution cannot safely continue.
    RequireIntervention,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyFailure {
    /// Stay Waiting(Dependency) — default.
    Block,
    /// Propagate: work terminally fails.
    FailWork,
    /// Proceed anyway (degraded).
    ContinueDegraded,
    /// Use fallback path (proceed degraded; definition declares fallback).
    Fallback,
    /// Dependent requires intervention.
    RequireIntervention,
    /// Ignore failed dependencies entirely.
    Ignore,
}

/// Dependency cardinality (contract §9.3 core+optional tiers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyMode {
    All,
    Any,
    /// At least N dependencies satisfied.
    Threshold(u32),
}

/// Missed-occurrence policy for periodic work (contract §10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissedOccurrencePolicy {
    /// Only the latest due occurrence materializes.
    Skip,
    /// Only the earliest outstanding due occurrence materializes.
    RunOnce,
    /// Every missed occurrence materializes (bounded per call).
    CatchUpAll,
    /// One occurrence for the latest due, payload counts the rest.
    Coalesce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodicSpec {
    pub interval_ms: i64,
    pub missed: MissedOccurrencePolicy,
}

/// Per-definition concurrency cap on simultaneously active attempts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConcurrencyLimit(pub u32);

/// Persisted-work version compatibility policy (contract §7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionMismatchPolicy {
    RequireIntervention,
    MigrateToCurrent,
    SupersedeSelf,
}

/// Orthogonal scheduling status (contract §10): never determines
/// obligation existence, resolution, or eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedulingStatus {
    NotRequested,
    Requested,
    Accepted,
    Rejected,
    Unknown,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyOutcome {
    Satisfied,
    Pending,
    Unsatisfied,
    Failed,
    Invalidated,
    NotApplicable,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkDefinition {
    pub definition_id: String,
    pub version: u32,
    pub durability: Durability,
    /// Execution dependencies (work ids), ALL semantics (core tier).
    pub dependencies: Vec<String>,
    pub on_attempt_failed: FailureAction,
    /// Attempt success resolves work only when the finisher
    /// reports the definition's completion evidence is met.
    pub require_completion_evidence: bool,
    /// Delegation (contract §4/§15): when set, the named module
    /// owns this work's domain execution lifecycle (attempts,
    /// claims, terminal outcomes). The coordinator coordinates
    /// the obligation and must never override the module's
    /// authoritative decisions.
    pub delegated_module: Option<String>,
    /// Recovery authority: true = owning module recovers its
    /// internal state; coordinator recovery skips this work.
    pub recovery_by_module: bool,
    /// Declared started-reclaim policy ref (authority, version):
    /// cross-checked against the M4 intent's persisted policy
    /// before any delegated claim (review 2F §5/§3). None = expect
    /// RetainUncertain on the M4 record.
    pub started_reclaim: Option<(String, u32)>,
    pub on_dependency_failed: DependencyFailure,
    pub version_mismatch: VersionMismatchPolicy,
    pub dependency_mode: DependencyMode,
    pub max_concurrent_attempts: Option<u32>,
    pub periodic: Option<PeriodicSpec>,
    pub data_mode: DataMode,
    pub uncertain_outcome: UncertainOutcomePolicy,
    /// Named serialization authority for Transfer (§6.1); required
    /// before any transfer of this definition's work may linearize.
    pub serialization_authority: Option<String>,
    pub retry_delay_ms: i64,
}

/// Tri-state dependency evaluation incl. failure policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepEval {
    Proceed,
    Blocked,
    FailWork,
    Intervene,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingReason {
    Dependency,
    UncertainOutcome,
    RetryDelay,
    Intervention,
}

impl WaitingReason {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(self) -> &'static str {
        match self {
            WaitingReason::Dependency => "dependency",
            WaitingReason::UncertainOutcome => "uncertain_outcome",
            WaitingReason::RetryDelay => "retry_delay",
            WaitingReason::Intervention => "intervention",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkState {
    Registered,
    Waiting,
    Eligible,
    InProgress,
    ResolvedCompleted,
    ResolvedFailed,
    ResolvedCancelled,
    ResolvedSuperseded,
    RequiresIntervention,
}

impl WorkState {
    pub fn code(self) -> &'static str {
        match self {
            WorkState::Registered => "registered",
            WorkState::Waiting => "waiting",
            WorkState::Eligible => "eligible",
            WorkState::InProgress => "in_progress",
            WorkState::ResolvedCompleted => "resolved_completed",
            WorkState::ResolvedFailed => "resolved_failed",
            WorkState::ResolvedCancelled => "resolved_cancelled",
            WorkState::ResolvedSuperseded => "resolved_superseded",
            WorkState::RequiresIntervention => "requires_intervention",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRecord {
    pub successor_owner: String,
    pub stage: TransferStage,
    /// Handoff generation; increments at linearization.
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStage {
    Prepared,
    Accepted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeLifecycle {
    Active,
    Closing,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRecord {
    pub work_id: String,
    pub definition_id: String,
    pub definition_version: u32,
    pub durability: Durability,
    pub state: WorkState,
    pub waiting_reason: Option<WaitingReason>,
    pub dependencies: Vec<String>,
    pub source_event: Option<SourceEventKey>,
    pub payload_ref: String,
    /// Supersession ordering (contract §12.2); distinct from scope
    /// and ownership generations.
    pub declaration_generation: u64,
    /// Current claim authority epoch for attempts of this work.
    pub ownership_generation: u64,
    pub execution_scope: Option<String>,
    pub obligation_owner: String,
    pub validity_scope: Option<String>,
    pub validity_generation: u64,
    pub delegated_module: Option<String>,
    pub transfer: Option<TransferRecord>,
    /// Pre-linearization owner retained as forwarding pointer
    /// until successor confirms (contract §6.1); routing hint
    /// only, confers no ownership.
    pub forwarded_from: Option<String>,
    /// Detached by scope closure (§6.1): execution-scope link
    /// removed; does not block closure completion.
    pub detached: bool,
    /// Durable delegation intent (review 2F §6): recorded before
    /// any module claim so crash windows are reconstructible.
    pub delegated_operation_id: Option<String>,
    pub delegated_claim_token: Option<String>,
    pub delegated_worker_id: Option<String>,
    pub delegation_declaration_generation: Option<u64>,
    pub scheduling_status: SchedulingStatus,
    pub scheduling_request_id: Option<String>,
    pub scheduling_generation: u64,
    /// Periodic series anchor fields (occurrences are ordinary works).
    pub is_periodic_anchor: bool,
    pub next_due_ms: i64,
    pub retry_not_before_ms: Option<i64>,
    pub data_revision: u64,
}

/// Transfer metadata exposed by redacted inspection (successor
/// owner identity is an internal reference and never projects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifecycleTransferInspection {
    pub stage: TransferStage,
    pub generation: u64,
}

/// Redacted inspection projection of a `WorkRecord` (Module 9
/// §7.2.2): operational state and gate inputs only. Never
/// carries `payload_ref`, `forwarded_from`,
/// `delegated_operation_id`, `delegated_claim_token`, or
/// `scheduling_request_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleWorkInspection {
    pub work_id: String,
    pub definition_id: String,
    pub definition_version: u32,
    pub durability: Durability,
    pub state: WorkState,
    pub waiting_reason: Option<WaitingReason>,
    pub dependencies: Vec<String>,
    pub source_event: Option<SourceEventKey>,
    pub declaration_generation: u64,
    pub ownership_generation: u64,
    pub execution_scope: Option<String>,
    pub obligation_owner: String,
    pub validity_scope: Option<String>,
    pub validity_generation: u64,
    pub delegated_module: Option<String>,
    pub delegated_worker_id: Option<String>,
    pub delegation_declaration_generation: Option<u64>,
    pub detached: bool,
    pub transfer: Option<LifecycleTransferInspection>,
    pub scheduling_status: SchedulingStatus,
    pub scheduling_generation: u64,
    pub is_periodic_anchor: bool,
    pub next_due_ms: i64,
    pub retry_not_before_ms: Option<i64>,
    pub data_revision: u64,
}

impl LifecycleWorkInspection {
    pub(crate) fn project(record: WorkRecord) -> Self {
        LifecycleWorkInspection {
            work_id: record.work_id.clone(),
            definition_id: record.definition_id.clone(),
            definition_version: record.definition_version,
            durability: record.durability,
            state: record.state,
            waiting_reason: record.waiting_reason,
            dependencies: record.dependencies.clone(),
            source_event: record.source_event.clone(),
            declaration_generation: record.declaration_generation,
            ownership_generation: record.ownership_generation,
            execution_scope: record.execution_scope.clone(),
            obligation_owner: record.obligation_owner.clone(),
            validity_scope: record.validity_scope.clone(),
            validity_generation: record.validity_generation,
            delegated_module: record.delegated_module.clone(),
            delegated_worker_id: record.delegated_worker_id.clone(),
            delegation_declaration_generation: record.delegation_declaration_generation,
            detached: record.detached,
            transfer: record
                .transfer
                .as_ref()
                .map(|transfer| LifecycleTransferInspection {
                    stage: transfer.stage,
                    generation: transfer.generation,
                }),
            scheduling_status: record.scheduling_status,
            scheduling_generation: record.scheduling_generation,
            is_periodic_anchor: record.is_periodic_anchor,
            next_due_ms: record.next_due_ms,
            retry_not_before_ms: record.retry_not_before_ms,
            data_revision: record.data_revision,
        }
    }
}

/// Redacted inspection projection of an `AttemptRecord`:
/// identity, fencing generation, state/outcome, lease expiry,
/// and claiming instance — no other record fields exist to leak.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleAttemptInspection {
    pub attempt_id: String,
    pub work_id: String,
    pub executor_id: String,
    pub ownership_generation: u64,
    pub state: AttemptState,
    pub outcome: Option<AttemptOutcome>,
    pub claim_expires_at_ms: i64,
    pub claim_instance: String,
}

impl LifecycleAttemptInspection {
    pub(crate) fn project(record: AttemptRecord) -> Self {
        LifecycleAttemptInspection {
            attempt_id: record.attempt_id.clone(),
            work_id: record.work_id.clone(),
            executor_id: record.executor_id.clone(),
            ownership_generation: record.ownership_generation,
            state: record.state,
            outcome: record.outcome,
            claim_expires_at_ms: record.claim_expires_at_ms,
            claim_instance: record.claim_instance.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptState {
    Claimed,
    Running,
    CancellationRequested,
    CancellationAcknowledged,
    Terminated,
}

/// Terminal attempt outcome. Recorded exactly once, immutable
/// (contract §7.2 axes: lifecycle state vs outcome).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptOutcome {
    Succeeded,
    Failed,
    Interrupted,
    Abandoned,
}

impl AttemptOutcome {
    pub fn code(self) -> &'static str {
        match self {
            AttemptOutcome::Succeeded => "succeeded",
            AttemptOutcome::Failed => "failed",
            AttemptOutcome::Interrupted => "interrupted",
            AttemptOutcome::Abandoned => "abandoned",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptRecord {
    pub attempt_id: String,
    pub work_id: String,
    pub executor_id: String,
    pub ownership_generation: u64,
    pub state: AttemptState,
    /// Set exactly once at termination; never rewritten.
    pub outcome: Option<AttemptOutcome>,
    pub claim_expires_at_ms: i64,
    /// Coordinator instance that claimed this attempt (recovery
    /// discrimination: live instance's own attempts are never
    /// orphan-interrupted by its own recover()).
    pub claim_instance: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleError {
    Store,
    DuplicateWorkId,
    NotFound,
    NotEligible(Option<WaitingReason>),
    ClaimConflict,
    StaleExecutor,
    StaleGeneration,
    StaleValidity,
    OutcomeAlreadyRecorded,
    InvalidTransition,
    UnknownDefinition,
    Delegated,
    DelegatedOutcomeConflict,
    ScopeClosing,
    StaleData,
}

impl LifecycleError {
    pub fn code(self) -> &'static str {
        match self {
            LifecycleError::Store => "store",
            LifecycleError::DuplicateWorkId => "duplicate_work_id",
            LifecycleError::NotFound => "not_found",
            LifecycleError::NotEligible(_) => "not_eligible",
            LifecycleError::ClaimConflict => "claim_conflict",
            LifecycleError::StaleExecutor => "stale_executor",
            LifecycleError::StaleGeneration => "stale_generation",
            LifecycleError::StaleValidity => "stale_validity",
            LifecycleError::OutcomeAlreadyRecorded => "outcome_already_recorded",
            LifecycleError::InvalidTransition => "invalid_transition",
            LifecycleError::UnknownDefinition => "unknown_definition",
            LifecycleError::Delegated => "delegated",
            LifecycleError::DelegatedOutcomeConflict => "delegated_outcome_conflict",
            LifecycleError::ScopeClosing => "scope_closing",
            LifecycleError::StaleData => "stale_data",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    pub work_id: String,
    pub created: bool,
}

/// Recovery classification for one work item (contract §12.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryDecision {
    /// Dependencies met, no active attempt: may be claimed.
    Resume,
    /// Must wait (reason recorded on the work).
    Wait(Option<WaitingReason>),
    RequireIntervention,
    /// Ephemeral work does not survive coordinator restart.
    Invalidate,
    /// Dependency failure policy resolved the work as failed.
    ResolveFailed,
    /// Superseded by definition-version policy during recovery.
    Supersede,
    /// Resolved completed on recovery evidence.
    ResolveCompleted,
}

impl RecoveryDecision {
    pub fn code(&self) -> &'static str {
        match self {
            RecoveryDecision::Resume => "resume",
            RecoveryDecision::Wait(_) => "wait",
            RecoveryDecision::RequireIntervention => "require_intervention",
            RecoveryDecision::Invalidate => "invalidate",
            RecoveryDecision::ResolveFailed => "resolve_failed",
            RecoveryDecision::Supersede => "supersede",
            RecoveryDecision::ResolveCompleted => "resolve_completed",
        }
    }
}

/// Authoritative execution state reported by a delegated owning
/// module (contract §4 delegation). The module owns the meaning;
/// the coordinator consumes it as evidence and must not override
/// terminal states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelegationState {
    Pending,
    InProgress,
    Completed,
    TerminalFailed,
    UserActionable,
}

/// Domain execution owner for delegated work (e.g. Delivery).
pub trait DelegatedExecutor: Send + Sync {
    fn claim(&self, work: &WorkRecord) -> Result<(), LifecycleError>;
    fn state(&self, work: &WorkRecord) -> Result<DelegationState, LifecycleError>;
    /// Stable executor identity used for claim recovery binding.
    fn worker_id(&self) -> &str;
    /// Release any claim this executor holds for the work.
    /// Returns `true` iff, after this call, the executor holds no
    /// module claim for the work AND the module record shows no
    /// live claim held by another executor for this operation
    /// (audit M4). `false` means a module claim demonstrably
    /// remains held elsewhere; callers must NOT treat the
    /// delegation as retired. `ClaimLost` counts as released.
    fn abandon(&self, work: &WorkRecord) -> Result<bool, LifecycleError>;
    /// Reattach a live module claim for this executor after
    /// restart. Returns true when a claim was reattached.
    fn recover_claim(&self, work: &WorkRecord) -> Result<bool, LifecycleError>;
    /// Module claim token currently held for this work, if any.
    fn claimed_token(&self, work: &WorkRecord) -> Option<String>;
    /// The owning module's persisted started-reclaim policy for
    /// this work's operation (read from the module record, not
    /// from caller assertion).
    fn intent_policy(
        &self,
        work: &WorkRecord,
    ) -> Result<crate::delivery::StartedReclaimPolicy, LifecycleError>;
}

/// Production-shaped delegation adapter over M4's
/// `DeliveryCoordinator` (contract §4/§15): the module owns
/// claim, fencing, retry budget, and terminal outcomes; this
/// adapter only translates M4 record state into
/// `DelegationState` evidence for the coordinator. Work's
/// `payload_ref` is the delivery operation id by convention.
///
/// Limitation: a record purged before this (in-memory) executor
/// instance claimed it is indistinguishable from never-existed
/// and maps to `Pending` — safe-side (parks as uncertain), never
/// falsely completed; locally-claimed-then-purged maps to
/// `Completed`. A tombstone distinction would require M4 support.
///
/// Claims are identity-bound: `claim` uses M4's `claim_specific`
/// on `payload_ref`, so claiming the wrong operation is
/// structurally impossible (no earliest-eligible leak).
pub struct DeliveryDelegatedExecutor<'a, S: crate::delivery::DeliveryStore> {
    coordinator: crate::delivery::DeliveryCoordinator<'a, S>,
    scope: crate::delivery::RecordScope,
    worker_id: String,
    now_ms: i64,
    lease_expires_at_ms: i64,
    claims: Mutex<HashMap<String, crate::delivery::Claim>>,
}

impl<'a, S: crate::delivery::DeliveryStore> DeliveryDelegatedExecutor<'a, S> {
    pub fn new(
        coordinator: crate::delivery::DeliveryCoordinator<'a, S>,
        scope: crate::delivery::RecordScope,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Self {
        DeliveryDelegatedExecutor {
            coordinator,
            scope,
            worker_id: worker_id.to_string(),
            now_ms,
            lease_expires_at_ms,
            claims: Mutex::new(HashMap::new()),
        }
    }

    /// Run the stored claim through M4's attempt lifecycle.
    pub fn attempt<F>(
        &self,
        work_id: &str,
        now_ms: i64,
        transport: F,
    ) -> Result<crate::delivery::AttemptOutcome, crate::delivery::DeliveryError>
    where
        F: FnOnce(&crate::delivery::DeliveryIntent) -> crate::delivery::TransportOutcome,
    {
        let claim = lock(&self.claims)
            .get(work_id)
            .cloned()
            .ok_or(crate::delivery::DeliveryError::Store)?;
        self.coordinator.attempt(&claim, now_ms, transport)
    }
}

impl<S: crate::delivery::DeliveryStore + Sync> DelegatedExecutor
    for DeliveryDelegatedExecutor<'_, S>
{
    fn claim(&self, work: &WorkRecord) -> Result<(), LifecycleError> {
        let claim = self
            .coordinator
            .claim_specific(
                &work.payload_ref,
                &self.scope,
                &self.worker_id,
                self.now_ms,
                self.lease_expires_at_ms,
            )
            .map_err(|_| LifecycleError::Store)?;
        match claim {
            Some(claim) if claim.operation_id == work.payload_ref => {
                lock(&self.claims).insert(work.work_id.clone(), claim);
                Ok(())
            }
            Some(_) => Err(LifecycleError::ClaimConflict),
            None => Err(LifecycleError::ClaimConflict),
        }
    }

    fn state(&self, work: &WorkRecord) -> Result<DelegationState, LifecycleError> {
        let record = self
            .coordinator
            .inspect_full(&work.payload_ref, &self.scope)
            .map_err(|_| LifecycleError::Store)?;
        Ok(match record {
            // Absent record we previously claimed: purged after
            // finishing (M4 purge only removes finished records),
            // so it completed — never map purged work to Pending.
            None if lock(&self.claims).contains_key(&work.work_id) => DelegationState::Completed,
            None => DelegationState::Pending,
            Some(rec) if rec.completed => DelegationState::Completed,
            Some(rec) if rec.terminal.is_some() => DelegationState::TerminalFailed,
            Some(rec) if rec.user_actionable_code.is_some() => DelegationState::UserActionable,
            Some(rec) if rec.claim.is_some() => DelegationState::InProgress,
            Some(_) => DelegationState::Pending,
        })
    }

    fn worker_id(&self) -> &str {
        &self.worker_id
    }

    fn abandon(&self, work: &WorkRecord) -> Result<bool, LifecycleError> {
        // Release our mapped claim if any (outcome ignored:
        // ReleasedRefunded/ReleasedUncertain/ClaimLost are all
        // "our claim is gone"), then report honestly whether the
        // module record still holds ANY claim for this operation.
        // A stale map entry (reclaimed by another worker after
        // lease expiry) yields ClaimLost from release_claim and
        // must report false while the foreign claim stands —
        // never unconditional true (audit-5 N1). Map-miss is the
        // same rule: never claimed here / rebuilt instance —
        // released iff the record itself holds no claim (M4).
        let claim = lock(&self.claims).remove(&work.work_id);
        if let Some(claim) = claim {
            self.coordinator
                .release_claim(&claim, self.now_ms)
                .map_err(|_| LifecycleError::Store)?;
        }
        match self
            .coordinator
            .inspect_full(&work.payload_ref, &self.scope)
        {
            Ok(Some(rec)) => Ok(rec.claim.is_none()),
            Ok(None) => Ok(true),
            Err(_) => Err(LifecycleError::Store),
        }
    }

    fn recover_claim(&self, work: &WorkRecord) -> Result<bool, LifecycleError> {
        let recovered = self
            .coordinator
            .recover_claim(&work.payload_ref, &self.scope, &self.worker_id, self.now_ms)
            .map_err(|_| LifecycleError::Store)?;
        match recovered {
            Some(rec) => {
                lock(&self.claims).insert(work.work_id.clone(), rec.claim);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn claimed_token(&self, work: &WorkRecord) -> Option<String> {
        lock(&self.claims)
            .get(&work.work_id)
            .map(|c| c.claim_token.clone())
    }

    fn intent_policy(
        &self,
        work: &WorkRecord,
    ) -> Result<crate::delivery::StartedReclaimPolicy, LifecycleError> {
        let record = self
            .coordinator
            .inspect_full(&work.payload_ref, &self.scope)
            .map_err(|_| LifecycleError::Store)?;
        match record {
            Some(rec) => Ok(rec.intent.started_reclaim.clone()),
            None => Err(LifecycleError::NotFound),
        }
    }
}

/// Scope closure policy (contract §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosurePolicy {
    Cancel,
    Drain,
    Detach,
    Transfer,
    Invalidate,
}

// ---------------------------------------------------------------------
// Store port (snapshot transaction, mirroring DeliveryTx)
// ---------------------------------------------------------------------

pub trait LifecycleTx {
    fn works(&self) -> Vec<WorkRecord>;
    fn attempts(&self) -> Vec<AttemptRecord>;
    /// Insert; Err(()) iff work_id exists OR (source present and the
    /// same scoped source-event key is already registered).
    fn insert_work(&mut self, record: &WorkRecord) -> Result<(), ()>;
    /// Generation-checked replace: Err(()) iff the stored
    /// declaration_generation != expected.
    fn replace_work(
        &mut self,
        record: &WorkRecord,
        expected_declaration_generation: u64,
    ) -> Result<(), ()>;
    fn insert_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()>;
    /// Replace attempt; Err(()) iff the stored attempt already has
    /// a recorded outcome (immutability enforced here, in the tx).
    fn replace_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()>;
    fn validity_generation(&self, scope: &str) -> u64;
    fn set_validity_generation(&mut self, scope: &str, generation: u64);
    // No defaults for core semantics (persistence remediation):
    // an adapter omitting any of these fails to compile rather
    // than silently degrading scope lifecycle, deadlines,
    // fallback, or data-revision behaviour.
    fn scope_lifecycle(&self, scope: &str) -> ScopeLifecycle;
    fn set_scope_lifecycle(&mut self, scope: &str, state: ScopeLifecycle);
    fn scope_deadline(&self, scope: &str) -> Option<i64>;
    fn set_scope_deadline(&mut self, scope: &str, deadline: Option<i64>);
    fn data_revision(&self) -> u64;
    fn set_data_revision(&mut self, revision: u64);
    fn scope_fallback(&self, scope: &str) -> Option<ClosurePolicy>;
    fn set_scope_fallback(&mut self, scope: &str, fallback: Option<ClosurePolicy>);
}

pub trait LifecycleStore {
    type Tx: LifecycleTx;
    /// Run `f` in one atomic transaction. Closure errors roll back
    /// and propagate typed (unlike Delivery's `()` channel, the
    /// lifecycle coordinator's error taxonomy is its public API).
    fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>;
}

// ---------------------------------------------------------------------
// Coordinator
// ---------------------------------------------------------------------

pub struct LifecycleCoordinator<S: LifecycleStore> {
    store: Arc<S>,
    definitions: Mutex<HashMap<String, WorkDefinition>>,
    instance_id: String,
    runtime: Mutex<RuntimeState>,
    diagnostic_handle: Option<DiagnosticsHandle>,
}

/// Runtime subject state (contract §5). In-memory process state;
/// durable obligations outlive it by design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeState {
    Created,
    Running,
    Suspended,
    Stopping,
    Terminated,
}

static NEXT_INSTANCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl<S: LifecycleStore> LifecycleCoordinator<S> {
    pub fn new(store: Arc<S>) -> Self {
        let seq = NEXT_INSTANCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        LifecycleCoordinator {
            store,
            definitions: Mutex::new(HashMap::new()),
            instance_id: format!("{}:{}:{}", std::process::id(), seq, nanos),
            runtime: Mutex::new(RuntimeState::Created),
            diagnostic_handle: None,
        }
    }

    /// Supply an explicit coordinator instance ID (additive
    /// builder; default minting in `new()` unchanged). The ID
    /// is used only as an equality discriminator — stamped on
    /// claims as `claim_instance` and compared in
    /// own-vs-foreign recovery/suspension checks — never
    /// parsed or ordered. Uniqueness requirement: supplied IDs
    /// must be unique among simultaneously active coordinators
    /// sharing an identity domain (e.g. one store); reusing an
    /// ID across co-active coordinators merges their
    /// own/foreign discrimination exactly as a mint collision
    /// would. Intended for deterministic hosts (simulation,
    /// tests); production hosts should keep the default.
    pub fn with_instance_id(mut self, instance_id: impl Into<String>) -> Self {
        self.instance_id = instance_id.into();
        self
    }

    /// Attach the Module 9 diagnostic handle (additive builder).
    /// Emission is post-transaction at every instrumented
    /// boundary; sink failures are isolated by the handle.
    pub fn with_diagnostic_handle(mut self, handle: DiagnosticsHandle) -> Self {
        self.diagnostic_handle = Some(handle);
        self
    }

    fn diagnostic_enabled(&self) -> bool {
        self.diagnostic_handle
            .as_ref()
            .is_some_and(|handle| handle.enabled_for(Level::Light))
    }

    fn emit_lifecycle(
        &self,
        kind: EvidenceKind,
        reason_code: &'static str,
        outcome: Option<DiagnosticOutcome>,
        detail: LifecycleEvidence,
        entity: EntityRef,
    ) {
        if let Some(handle) = &self.diagnostic_handle {
            let mut record = EvidenceRecord::new(
                DiagnosticModule::Lifecycle,
                kind,
                reason_code,
                EvidenceDetail::Lifecycle(detail),
            )
            .with_entity(entity);
            if let Some(outcome) = outcome {
                record = record.with_outcome(outcome);
            }
            handle.record(record);
        }
    }

    fn emit_error(
        &self,
        phase: LifecyclePhase,
        work_id: Option<&str>,
        attempt_id: Option<&str>,
        error: LifecycleError,
    ) {
        if !self.diagnostic_enabled() {
            return;
        }
        let (kind, outcome) = match error {
            LifecycleError::Store => (EvidenceKind::Outcome, DiagnosticOutcome::Failed),
            _ => (EvidenceKind::GateRejected, DiagnosticOutcome::Rejected),
        };
        self.emit_lifecycle(
            kind,
            error.code(),
            Some(outcome),
            LifecycleEvidence {
                phase,
                work_state: None,
                waiting_reason: None,
                supervision: None,
                attempt_outcome: None,
                recovery: None,
            },
            EntityRef {
                operation_id: work_id.map(|w| w.to_string()),
                attempt_id: attempt_id.map(|a| a.to_string()),
                ..Default::default()
            },
        );
    }

    fn lifecycle_entity(
        work_id: Option<&str>,
        attempt_id: Option<&str>,
        worker_id: Option<String>,
        source_event: Option<&SourceEventKey>,
    ) -> EntityRef {
        EntityRef {
            operation_id: work_id.map(|w| w.to_string()),
            attempt_id: attempt_id.map(|a| a.to_string()),
            worker_id,
            source_event: source_event.map(|key| SourceEventEntity {
                source: key.source.clone(),
                event_id: key.event_id.clone(),
            }),
            ..Default::default()
        }
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    pub fn runtime_state(&self) -> RuntimeState {
        *lock(&self.runtime)
    }

    pub fn runtime_started(&self) {
        *lock(&self.runtime) = RuntimeState::Running;
    }

    pub fn runtime_suspended(&self) {
        *lock(&self.runtime) = RuntimeState::Suspended;
        // In-flight attempts of this instance become Interrupted
        // (outcome recorded once); their work stays unresolved
        // in UncertainOutcome wait (§5) — never assumed failed
        // or succeeded. Best-effort: store errors are swallowed
        // because suspension is host-driven and must not panic.
        let _ = self.store.transact(|tx| -> Result<(), LifecycleError> {
            let attempts = tx.attempts();
            for attempt in &attempts {
                if attempt.outcome.is_none() && attempt.claim_instance == self.instance_id {
                    let mut done = attempt.clone();
                    done.state = AttemptState::Terminated;
                    done.outcome = Some(AttemptOutcome::Interrupted);
                    tx.replace_attempt(&done)
                        .map_err(|_| LifecycleError::Store)?;
                    let works = tx.works();
                    if let Some(record) =
                        works.iter().find(|w| w.work_id == attempt.work_id).cloned()
                    {
                        if matches!(
                            record.state,
                            WorkState::ResolvedCompleted
                                | WorkState::ResolvedFailed
                                | WorkState::ResolvedCancelled
                                | WorkState::ResolvedSuperseded
                                | WorkState::RequiresIntervention
                        ) {
                            continue;
                        }
                        let mut next = record.clone();
                        next.ownership_generation += 1;
                        next.state = WorkState::Waiting;
                        next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                    }
                }
            }
            Ok(())
        });
    }

    pub fn runtime_resumed(&self) {
        *lock(&self.runtime) = RuntimeState::Running;
    }

    pub fn runtime_stopping(&self) {
        *lock(&self.runtime) = RuntimeState::Stopping;
    }

    pub fn runtime_terminated(&self) {
        *lock(&self.runtime) = RuntimeState::Terminated;
    }

    pub fn register_definition(&self, definition: WorkDefinition) {
        lock(&self.definitions).insert(definition.definition_id.clone(), definition);
    }

    fn definition_of(&self, record: &WorkRecord) -> Option<WorkDefinition> {
        lock(&self.definitions)
            .get(&record.definition_id)
            .filter(|d| d.version == record.definition_version)
            .cloned()
    }

    /// Fail-closed definition currency (B2/M1): hot paths must use
    /// the definition version the work was registered under; a
    /// missing/mismatched definition is never defaulted.
    fn current_definition(&self, record: &WorkRecord) -> Result<WorkDefinition, LifecycleError> {
        self.definition_of(record)
            .ok_or(LifecycleError::UnknownDefinition)
    }

    /// Register an obligation. Source-event redelivery returns the
    /// existing registration (created=false) — registration and
    /// dedupe are one atomic store transaction (contract §3).
    pub fn register_work(
        &self,
        definition_id: &str,
        work_id: &str,
        source_event: Option<SourceEventKey>,
        payload_ref: &str,
        execution_scope: Option<String>,
        obligation_owner: &str,
        validity_scope: Option<String>,
    ) -> Result<Registration, LifecycleError> {
        let enabled = self.diagnostic_enabled();
        let definition = match lock(&self.definitions).get(definition_id).cloned() {
            Some(definition) => definition,
            None => {
                self.emit_error(
                    LifecyclePhase::Registered,
                    Some(work_id),
                    None,
                    LifecycleError::UnknownDefinition,
                );
                return Err(LifecycleError::UnknownDefinition);
            }
        };
        let validity_generation = 0; // stamped inside the registration tx below
        let record = WorkRecord {
            work_id: work_id.to_string(),
            definition_id: definition_id.to_string(),
            definition_version: definition.version,
            durability: definition.durability,
            state: WorkState::Registered,
            waiting_reason: None,
            dependencies: definition.dependencies.clone(),
            source_event: source_event.clone(),
            payload_ref: payload_ref.to_string(),
            declaration_generation: 0,
            ownership_generation: 0,
            execution_scope,
            obligation_owner: obligation_owner.to_string(),
            validity_scope,
            validity_generation,
            delegated_module: definition.delegated_module.clone(),
            transfer: None,
            forwarded_from: None,
            delegated_operation_id: None,
            delegated_claim_token: None,
            delegated_worker_id: None,
            delegation_declaration_generation: None,
            detached: false,
            scheduling_status: SchedulingStatus::NotRequested,
            scheduling_request_id: None,
            scheduling_generation: 0,
            is_periodic_anchor: false,
            next_due_ms: 0,
            retry_not_before_ms: None,
            data_revision: 0,
        };
        let result = self.store.transact(|tx| {
            let mut record = record;
            record.data_revision = tx.data_revision();
            if let Some(scope) = &record.validity_scope {
                record.validity_generation = tx.validity_generation(scope);
            }
            if let Some(key) = &source_event {
                if let Some(existing) = tx
                    .works()
                    .iter()
                    .find(|w| w.source_event.as_ref() == Some(key))
                {
                    return Ok(Registration {
                        work_id: existing.work_id.clone(),
                        created: false,
                    });
                }
            }
            // Cycle check (contract §9.4): following declared
            // dependencies through existing records must not reach
            // this work itself.
            {
                let existing = tx.works();
                let mut stack: Vec<String> = record.dependencies.clone();
                let mut seen = std::collections::HashSet::new();
                let mut cyclic = false;
                while let Some(dep) = stack.pop() {
                    if dep == record.work_id {
                        cyclic = true;
                        break;
                    }
                    if !seen.insert(dep.clone()) {
                        continue;
                    }
                    if let Some(w) = existing.iter().find(|w| w.work_id == dep) {
                        stack.extend(w.dependencies.clone());
                    }
                }
                if cyclic {
                    return Err(LifecycleError::InvalidTransition);
                }
            }
            match tx.insert_work(&record) {
                Ok(()) => Ok(Registration {
                    work_id: record.work_id.clone(),
                    created: true,
                }),
                Err(()) => {
                    // Lost a registration race: source-event dedupe
                    // resolves to the winner's obligation.
                    if let Some(key) = &source_event {
                        if let Some(existing) = tx
                            .works()
                            .iter()
                            .find(|w| w.source_event.as_ref() == Some(key))
                        {
                            return Ok(Registration {
                                work_id: existing.work_id.clone(),
                                created: false,
                            });
                        }
                    }
                    Err(LifecycleError::Store)
                }
            }
        });
        let output = match result {
            Ok(r) => Ok(r),
            Err(e @ LifecycleError::Store) => {
                let _ = e;
                // Distinguish duplicate work id from store failure.
                let exists = self
                    .store
                    .transact(|tx| Ok(tx.works().iter().any(|w| w.work_id == work_id)))
                    .unwrap_or(false);
                if exists {
                    Err(LifecycleError::DuplicateWorkId)
                } else {
                    Err(LifecycleError::Store)
                }
            }
            Err(e) => Err(e),
        };
        if enabled {
            match &output {
                Ok(registration) if registration.created => {
                    self.emit_lifecycle(
                        EvidenceKind::Transition,
                        "registered",
                        Some(DiagnosticOutcome::Succeeded),
                        LifecycleEvidence {
                            phase: LifecyclePhase::Registered,
                            work_state: Some(WorkState::Registered),
                            waiting_reason: None,
                            supervision: None,
                            attempt_outcome: None,
                            recovery: None,
                        },
                        Self::lifecycle_entity(
                            Some(&registration.work_id),
                            None,
                            None,
                            source_event.as_ref(),
                        ),
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    self.emit_error(LifecyclePhase::Registered, Some(work_id), None, *error)
                }
            }
        }
        output
    }

    /// Trusted full-record read for Lifecycle/Fetch internal
    /// paths only (Phase 12c Option-3 pattern, as in delivery).
    /// Not a diagnostic surface: exposes `payload_ref` and other
    /// internal references; never feed presentation from it.
    pub(crate) fn work_full(&self, work_id: &str) -> Result<Option<WorkRecord>, LifecycleError> {
        self.store
            .transact(|tx| Ok(tx.works().into_iter().find(|w| w.work_id == work_id)))
            .map_err(|_| LifecycleError::Store)
    }

    /// Trusted full-record attempt read (see `work_full`).
    pub(crate) fn attempt_full(
        &self,
        attempt_id: &str,
    ) -> Result<Option<AttemptRecord>, LifecycleError> {
        self.store
            .transact(|tx| {
                Ok(tx
                    .attempts()
                    .into_iter()
                    .find(|a| a.attempt_id == attempt_id))
            })
            .map_err(|_| LifecycleError::Store)
    }

    /// Redacted work inspection (Module 9 §7): one store
    /// transaction read (`WithinTx`), watermark captured before
    /// the read, missing work is a successful `Ok(None)`, store
    /// failure is a typed `InspectionError`. Pull-only; emits
    /// no evidence. Single-record by identity, so inherently
    /// bounded (`limit: None`).
    pub fn inspect_work(
        &self,
        work_id: &str,
    ) -> Result<InspectionResult<Option<LifecycleWorkInspection>>, InspectionError> {
        let watermark = self.diagnostic_handle.as_ref().map(|h| h.watermark());
        match self.work_full(work_id) {
            Ok(Some(record)) => Ok(InspectionResult::new(
                Some(LifecycleWorkInspection::project(record)),
                Consistency::WithinTx,
                watermark,
            )),
            Ok(None) => Ok(InspectionResult::new(
                None,
                Consistency::WithinTx,
                watermark,
            )),
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Lifecycle,
                error.code(),
            )),
        }
    }

    /// Redacted attempt inspection (see `inspect_work`).
    pub fn inspect_attempt(
        &self,
        attempt_id: &str,
    ) -> Result<InspectionResult<Option<LifecycleAttemptInspection>>, InspectionError> {
        let watermark = self.diagnostic_handle.as_ref().map(|h| h.watermark());
        match self.attempt_full(attempt_id) {
            Ok(Some(record)) => Ok(InspectionResult::new(
                Some(LifecycleAttemptInspection::project(record)),
                Consistency::WithinTx,
                watermark,
            )),
            Ok(None) => Ok(InspectionResult::new(
                None,
                Consistency::WithinTx,
                watermark,
            )),
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Lifecycle,
                error.code(),
            )),
        }
    }

    /// Labelled dependency-status inspection: the existing
    /// redacted-by-design `(work_id, DependencyOutcome)` pairs,
    /// bounded by the work’s declared dependency count.
    pub fn inspect_dependency_status(
        &self,
        work_id: &str,
    ) -> Result<InspectionResult<Vec<(String, DependencyOutcome)>>, InspectionError> {
        let watermark = self.diagnostic_handle.as_ref().map(|h| h.watermark());
        match self.dependency_status(work_id) {
            Ok(status) => Ok(InspectionResult::new(
                status,
                Consistency::WithinTx,
                watermark,
            )),
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Lifecycle,
                error.code(),
            )),
        }
    }

    /// Labelled scope-state inspection.
    pub fn inspect_scope_state(
        &self,
        scope: &str,
    ) -> Result<InspectionResult<ScopeLifecycle>, InspectionError> {
        let watermark = self.diagnostic_handle.as_ref().map(|h| h.watermark());
        match self.scope_state(scope) {
            Ok(state) => Ok(InspectionResult::new(
                state,
                Consistency::WithinTx,
                watermark,
            )),
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Lifecycle,
                error.code(),
            )),
        }
    }

    /// Advance a validity scope's generation (scope switch):
    /// results stamped with older generations can no longer commit.
    pub fn advance_validity_generation(&self, scope: &str) -> Result<u64, LifecycleError> {
        self.store
            .transact(|tx| {
                let next = tx.validity_generation(scope) + 1;
                tx.set_validity_generation(scope, next);
                Ok(next)
            })
            .map_err(|_| LifecycleError::Store)
    }

    fn deps_satisfied(works: &[WorkRecord], record: &WorkRecord) -> bool {
        record.dependencies.iter().all(|dep| {
            works
                .iter()
                .find(|w| &w.work_id == dep)
                .is_some_and(|w| w.state == WorkState::ResolvedCompleted)
        })
    }

    fn mode_of(
        defs: &Mutex<HashMap<String, WorkDefinition>>,
        record: &WorkRecord,
    ) -> DependencyMode {
        lock(defs)
            .get(&record.definition_id)
            .map(|d| d.dependency_mode)
            .unwrap_or(DependencyMode::All)
    }

    /// Dependency outcome per declared dependency (contract §9.2).
    pub fn dependency_status(
        &self,
        work_id: &str,
    ) -> Result<Vec<(String, DependencyOutcome)>, LifecycleError> {
        let record = self.work_full(work_id)?.ok_or(LifecycleError::NotFound)?;
        let works = self.store.transact(|tx| Ok(tx.works())).map_err(|e| e)?;
        Ok(record
            .dependencies
            .iter()
            .map(|dep| {
                let outcome = match works.iter().find(|w| &w.work_id == dep) {
                    None => DependencyOutcome::Unsatisfied,
                    Some(w) if w.state == WorkState::RequiresIntervention => {
                        DependencyOutcome::Invalidated
                    }
                    Some(w) if w.state == WorkState::ResolvedCompleted => {
                        DependencyOutcome::Satisfied
                    }
                    Some(w)
                        if matches!(
                            w.state,
                            WorkState::ResolvedFailed
                                | WorkState::ResolvedCancelled
                                | WorkState::ResolvedSuperseded
                        ) =>
                    {
                        DependencyOutcome::Failed
                    }
                    _ => DependencyOutcome::Pending,
                };
                (dep.clone(), outcome)
            })
            .collect())
    }

    /// Tri-state dependency evaluation incl. failure policy.
    /// Returns Ok(true) when work may proceed (satisfied or degraded).
    fn dep_eval(
        works: &[WorkRecord],
        record: &WorkRecord,
        on_failed: DependencyFailure,
        mode: DependencyMode,
    ) -> DepEval {
        let mut satisfied = 0usize;
        let mut failed = 0usize;
        let mut pending = 0usize;
        for dep in &record.dependencies {
            match works.iter().find(|w| &w.work_id == dep) {
                Some(w) if w.state == WorkState::ResolvedCompleted => satisfied += 1,
                Some(w)
                    if matches!(
                        w.state,
                        WorkState::ResolvedFailed
                            | WorkState::ResolvedCancelled
                            | WorkState::ResolvedSuperseded
                    ) =>
                {
                    failed += 1;
                }
                _ => pending += 1,
            }
        }
        if mode == DependencyMode::Any && satisfied > 0 {
            return DepEval::Proceed;
        }
        let required = match mode {
            DependencyMode::All => record.dependencies.len(),
            DependencyMode::Any => 1,
            DependencyMode::Threshold(n) => {
                // Threshold(0) is clamped to 1 when dependencies exist
                // (vacuous eligibility is never correct, audit P11).
                let n = (n as usize).max(1);
                n.min(record.dependencies.len().max(1))
            }
        };
        if record.dependencies.is_empty() || satisfied >= required {
            return DepEval::Proceed;
        }
        // Shortfall inevitable when even all pending deps completing
        // cannot reach the requirement — engage failure policy now
        // rather than waiting forever (audit M7).
        if satisfied + pending < required {
            return match on_failed {
                DependencyFailure::Block => DepEval::Blocked,
                DependencyFailure::FailWork => DepEval::FailWork,
                DependencyFailure::ContinueDegraded
                | DependencyFailure::Fallback
                | DependencyFailure::Ignore => DepEval::Proceed,
                DependencyFailure::RequireIntervention => DepEval::Intervene,
            };
        }
        let _ = failed;
        DepEval::Blocked
    }

    /// Evaluate and persist eligibility (ALL dependencies, core tier).
    pub fn evaluate(&self, work_id: &str) -> Result<bool, LifecycleError> {
        let enabled = self.diagnostic_enabled();
        if matches!(
            *lock(&self.runtime),
            RuntimeState::Suspended | RuntimeState::Terminated
        ) {
            self.emit_error(
                LifecyclePhase::Evaluated,
                Some(work_id),
                None,
                LifecycleError::InvalidTransition,
            );
            return Err(LifecycleError::InvalidTransition);
        }
        let mut transition: Option<(WorkState, Option<WaitingReason>)> = None;
        let result = self
            .store
            .transact(|tx| {
                let works = tx.works();
                let Some(record) = works.iter().find(|w| w.work_id == work_id).cloned() else {
                    return Err(LifecycleError::NotFound);
                };
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) {
                    return Ok(false);
                }
                if record.state == WorkState::InProgress {
                    // Never rewrite in-flight work (audit M1/P2).
                    return Ok(false);
                }
                if record.state == WorkState::Waiting
                    && matches!(
                        record.waiting_reason,
                        Some(WaitingReason::RetryDelay) | Some(WaitingReason::UncertainOutcome)
                    )
                {
                    // Waits are cleared only by promote_retry_due /
                    // recovery disposition, never by evaluate (N2).
                    return Ok(false);
                }
                let definition = self.current_definition(&record)?;
                if record.validity_scope.is_some()
                    && tx.validity_generation(record.validity_scope.as_deref().unwrap())
                        != record.validity_generation
                {
                    return Err(LifecycleError::StaleValidity);
                }
                let mut next = record.clone();
                match Self::dep_eval(
                    &works,
                    &record,
                    definition.on_dependency_failed,
                    definition.dependency_mode,
                ) {
                    DepEval::Proceed => {
                        next.state = WorkState::Eligible;
                        next.waiting_reason = None;
                    }
                    DepEval::Blocked => {
                        next.state = WorkState::Waiting;
                        next.waiting_reason = Some(WaitingReason::Dependency);
                    }
                    DepEval::FailWork => {
                        next.state = WorkState::ResolvedFailed;
                        next.waiting_reason = None;
                    }
                    DepEval::Intervene => {
                        next.state = WorkState::RequiresIntervention;
                        next.waiting_reason = Some(WaitingReason::Intervention);
                    }
                }
                if next.state != record.state || next.waiting_reason != record.waiting_reason {
                    transition = Some((next.state, next.waiting_reason));
                    tx.replace_work(&next, record.declaration_generation)
                        .map_err(|_| LifecycleError::StaleGeneration)?;
                }
                Ok(next.state == WorkState::Eligible)
            })
            .map_err(|e| e);
        if enabled {
            match &result {
                Ok(_) => {
                    if let Some((state, waiting_reason)) = transition {
                        let outcome = match state {
                            WorkState::ResolvedFailed => DiagnosticOutcome::Failed,
                            WorkState::Waiting | WorkState::RequiresIntervention => {
                                DiagnosticOutcome::Deferred
                            }
                            _ => DiagnosticOutcome::Succeeded,
                        };
                        self.emit_lifecycle(
                            EvidenceKind::Transition,
                            state.code(),
                            Some(outcome),
                            LifecycleEvidence {
                                phase: LifecyclePhase::Evaluated,
                                work_state: Some(state),
                                waiting_reason,
                                supervision: None,
                                attempt_outcome: None,
                                recovery: None,
                            },
                            Self::lifecycle_entity(Some(work_id), None, None, None),
                        );
                    }
                }
                Err(error) => {
                    self.emit_error(LifecyclePhase::Evaluated, Some(work_id), None, *error)
                }
            }
        }
        result
    }

    /// Claim the next attempt for eligible work. Exactly one
    /// concurrent claim wins (ownership generation fences losers).
    pub fn claim_attempt(
        &self,
        work_id: &str,
        executor_id: &str,
        attempt_id: &str,
        lease_expires_at_ms: i64,
    ) -> Result<AttemptRecord, LifecycleError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let works = tx.works();
                let Some(record) = works.iter().find(|w| w.work_id == work_id).cloned() else {
                    return Err(LifecycleError::NotFound);
                };
                if record.delegated_module.is_some() {
                    return Err(LifecycleError::Delegated);
                }
                if record.is_periodic_anchor {
                    return Err(LifecycleError::InvalidTransition);
                }
                match record.state {
                    WorkState::Registered
                    | WorkState::Waiting
                    | WorkState::Eligible
                    | WorkState::InProgress => {}
                    _ => return Err(LifecycleError::InvalidTransition),
                }
                if matches!(
                    *lock(&self.runtime),
                    RuntimeState::Suspended | RuntimeState::Terminated
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                if record.state == WorkState::Waiting
                    && record.waiting_reason == Some(WaitingReason::RetryDelay)
                {
                    return Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)));
                }
                if record.state == WorkState::Waiting
                    && record.waiting_reason == Some(WaitingReason::UncertainOutcome)
                {
                    return Err(LifecycleError::NotEligible(Some(
                        WaitingReason::UncertainOutcome,
                    )));
                }
                let definition = self.current_definition(&record)?;
                let owner_scope = if record.detached {
                    None
                } else {
                    Some(record.obligation_owner.clone())
                };
                for scope in [
                    &record.execution_scope,
                    &owner_scope,
                    &record.validity_scope,
                ] {
                    if let Some(scope) = scope {
                        if tx.scope_lifecycle(scope) != ScopeLifecycle::Active {
                            return Err(LifecycleError::ScopeClosing);
                        }
                    }
                }
                if record.delegated_operation_id.is_some() {
                    // Intent may have an outstanding module claim
                    // (even unrecorded): retire_delegation first.
                    return Err(LifecycleError::ClaimConflict);
                }
                if tx
                    .attempts()
                    .iter()
                    .any(|a| a.work_id == work_id && a.outcome.is_none())
                {
                    return Err(LifecycleError::ClaimConflict);
                }
                match Self::dep_eval(
                    &works,
                    &record,
                    definition.on_dependency_failed,
                    definition.dependency_mode,
                ) {
                    DepEval::Proceed => {}
                    DepEval::Blocked => {
                        return Err(LifecycleError::NotEligible(Some(WaitingReason::Dependency)));
                    }
                    DepEval::FailWork | DepEval::Intervene => {
                        return Err(LifecycleError::InvalidTransition);
                    }
                }
                if record.validity_scope.is_some()
                    && tx.validity_generation(record.validity_scope.as_deref().unwrap())
                        != record.validity_generation
                {
                    return Err(LifecycleError::StaleValidity);
                }
                if let Some(limit) = lock(&self.definitions)
                    .get(&record.definition_id)
                    .and_then(|d| d.max_concurrent_attempts)
                {
                    let active = tx
                        .attempts()
                        .iter()
                        .filter(|a| a.outcome.is_none())
                        .filter(|a| {
                            works
                                .iter()
                                .find(|w| w.work_id == a.work_id)
                                .is_some_and(|w| w.definition_id == record.definition_id)
                        })
                        .count() as u32;
                    if active >= limit {
                        return Err(LifecycleError::ClaimConflict);
                    }
                }
                let generation = record.ownership_generation + 1;
                let attempt = AttemptRecord {
                    attempt_id: attempt_id.to_string(),
                    work_id: work_id.to_string(),
                    executor_id: executor_id.to_string(),
                    ownership_generation: generation,
                    state: AttemptState::Claimed,
                    outcome: None,
                    claim_expires_at_ms: lease_expires_at_ms,
                    claim_instance: self.instance_id.clone(),
                };
                tx.insert_attempt(&attempt)
                    .map_err(|_| LifecycleError::Store)?;
                let mut next = record.clone();
                next.state = WorkState::InProgress;
                next.ownership_generation = generation;
                next.retry_not_before_ms = None;
                if definition.data_mode == DataMode::Latest {
                    next.data_revision = tx.data_revision();
                }
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(attempt)
            })
            .map_err(|e| e);
        if enabled {
            match &result {
                Ok(attempt) => self.emit_lifecycle(
                    EvidenceKind::Transition,
                    "claimed",
                    None,
                    LifecycleEvidence {
                        phase: LifecyclePhase::Claimed,
                        work_state: Some(WorkState::InProgress),
                        waiting_reason: None,
                        supervision: None,
                        attempt_outcome: None,
                        recovery: None,
                    },
                    Self::lifecycle_entity(
                        Some(work_id),
                        Some(&attempt.attempt_id),
                        Some(executor_id.to_string()),
                        None,
                    ),
                ),
                Err(error) => self.emit_error(
                    LifecyclePhase::Claimed,
                    Some(work_id),
                    Some(attempt_id),
                    *error,
                ),
            }
        }
        result
    }

    fn transition_attempt(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
        from: &[AttemptState],
        to: AttemptState,
    ) -> Result<AttemptRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let Some(mut attempt) = tx
                    .attempts()
                    .into_iter()
                    .find(|a| a.attempt_id == attempt_id)
                else {
                    return Err(LifecycleError::NotFound);
                };
                if attempt.outcome.is_some() || !from.contains(&attempt.state) {
                    return Err(LifecycleError::InvalidTransition);
                }
                // Fenced drives (audit minor): only the claiming
                // executor under the current ownership generation.
                let work_gen = tx
                    .works()
                    .iter()
                    .find(|w| w.work_id == attempt.work_id)
                    .map(|w| w.ownership_generation);
                if attempt.executor_id != executor_id
                    || attempt.ownership_generation != ownership_generation
                    || work_gen != Some(ownership_generation)
                {
                    return Err(LifecycleError::StaleExecutor);
                }
                attempt.state = to;
                tx.replace_attempt(&attempt)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(attempt)
            })
            .map_err(|e| e)
    }

    pub fn mark_running(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
    ) -> Result<AttemptRecord, LifecycleError> {
        let result = self.transition_attempt(
            attempt_id,
            executor_id,
            ownership_generation,
            &[AttemptState::Claimed],
            AttemptState::Running,
        );
        if self.diagnostic_enabled() {
            match &result {
                Ok(attempt) => self.emit_lifecycle(
                    EvidenceKind::Transition,
                    "running",
                    None,
                    LifecycleEvidence {
                        phase: LifecyclePhase::Running,
                        work_state: Some(WorkState::InProgress),
                        waiting_reason: None,
                        supervision: None,
                        attempt_outcome: None,
                        recovery: None,
                    },
                    Self::lifecycle_entity(
                        Some(&attempt.work_id),
                        Some(attempt_id),
                        Some(executor_id.to_string()),
                        None,
                    ),
                ),
                Err(error) => {
                    self.emit_error(LifecyclePhase::Running, None, Some(attempt_id), *error)
                }
            }
        }
        result
    }

    pub fn request_cancellation(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
    ) -> Result<AttemptRecord, LifecycleError> {
        self.transition_attempt(
            attempt_id,
            executor_id,
            ownership_generation,
            &[AttemptState::Claimed, AttemptState::Running],
            AttemptState::CancellationRequested,
        )
    }

    pub fn acknowledge_cancellation(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
    ) -> Result<AttemptRecord, LifecycleError> {
        self.transition_attempt(
            attempt_id,
            executor_id,
            ownership_generation,
            &[AttemptState::CancellationRequested],
            AttemptState::CancellationAcknowledged,
        )
    }

    /// Record the attempt's single immutable outcome and apply
    /// supervision to the work. Stale ownership generation or a
    /// changed validity generation rejects without recording.
    pub fn finish_attempt(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
        outcome: AttemptOutcome,
        completion_evidence_met: bool,
    ) -> Result<WorkRecord, LifecycleError> {
        self.finish_attempt_at(
            attempt_id,
            executor_id,
            ownership_generation,
            outcome,
            completion_evidence_met,
            0,
        )
    }

    pub fn finish_attempt_at(
        &self,
        attempt_id: &str,
        executor_id: &str,
        ownership_generation: u64,
        outcome: AttemptOutcome,
        completion_evidence_met: bool,
        now_ms: i64,
    ) -> Result<WorkRecord, LifecycleError> {
        let enabled = self.diagnostic_enabled();
        let result = self
            .store
            .transact(|tx| {
                let works = tx.works();
                let Some(mut attempt) = tx
                    .attempts()
                    .into_iter()
                    .find(|a| a.attempt_id == attempt_id)
                else {
                    return Err(LifecycleError::NotFound);
                };
                if attempt.outcome.is_some() {
                    return Err(LifecycleError::OutcomeAlreadyRecorded);
                }
                let Some(record) = works.iter().find(|w| w.work_id == attempt.work_id).cloned()
                else {
                    return Err(LifecycleError::NotFound);
                };
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                if attempt.executor_id != executor_id
                    || attempt.ownership_generation != ownership_generation
                    || record.ownership_generation != ownership_generation
                {
                    return Err(LifecycleError::StaleExecutor);
                }
                if record.validity_scope.is_some()
                    && tx.validity_generation(record.validity_scope.as_deref().unwrap())
                        != record.validity_generation
                {
                    return Err(LifecycleError::StaleValidity);
                }
                // Fail-closed definition currency (B2): never
                // fabricate supervision for unregistered/mismatched
                // definitions, never resolve without evidence.
                let definition = self.current_definition(&record)?;
                if definition.data_mode == DataMode::Continuous
                    && tx.data_revision() != record.data_revision
                {
                    return Err(LifecycleError::StaleData);
                }
                attempt.state = AttemptState::Terminated;
                attempt.outcome = Some(outcome);
                tx.replace_attempt(&attempt)
                    .map_err(|_| LifecycleError::Store)?;
                let mut next = record.clone();
                match outcome {
                    AttemptOutcome::Succeeded => {
                        if !definition.require_completion_evidence || completion_evidence_met {
                            next.state = WorkState::ResolvedCompleted;
                            next.waiting_reason = None;
                        } else {
                            next.state = WorkState::Waiting;
                            next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                        }
                    }
                    AttemptOutcome::Failed => match definition.on_attempt_failed {
                        FailureAction::StayWaiting => {
                            next.state = WorkState::Waiting;
                            next.waiting_reason = Some(WaitingReason::RetryDelay);
                            next.retry_not_before_ms =
                                Some(now_ms.saturating_add(definition.retry_delay_ms));
                        }
                        FailureAction::FailWork => {
                            next.state = WorkState::ResolvedFailed;
                            next.waiting_reason = None;
                        }
                        FailureAction::RequireIntervention => {
                            next.state = WorkState::RequiresIntervention;
                            next.waiting_reason = Some(WaitingReason::Intervention);
                        }
                    },
                    AttemptOutcome::Interrupted | AttemptOutcome::Abandoned => {
                        next.state = WorkState::Waiting;
                        next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                    }
                }
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e);
        if enabled {
            match &result {
                Ok(record) => {
                    let (reason_code, diag_outcome, supervision) = match outcome {
                        AttemptOutcome::Succeeded
                            if record.state == WorkState::ResolvedCompleted =>
                        {
                            ("completed", DiagnosticOutcome::Succeeded, None)
                        }
                        AttemptOutcome::Succeeded => {
                            ("evidence_required", DiagnosticOutcome::Deferred, None)
                        }
                        AttemptOutcome::Failed => match record.state {
                            WorkState::Waiting => (
                                "retry_scheduled",
                                DiagnosticOutcome::Deferred,
                                Some(FailureAction::StayWaiting),
                            ),
                            WorkState::ResolvedFailed => (
                                "failed",
                                DiagnosticOutcome::Failed,
                                Some(FailureAction::FailWork),
                            ),
                            WorkState::RequiresIntervention => (
                                "requires_intervention",
                                DiagnosticOutcome::Deferred,
                                Some(FailureAction::RequireIntervention),
                            ),
                            _ => ("failed", DiagnosticOutcome::Failed, None),
                        },
                        AttemptOutcome::Interrupted | AttemptOutcome::Abandoned => {
                            ("uncertain_outcome", DiagnosticOutcome::Deferred, None)
                        }
                    };
                    self.emit_lifecycle(
                        EvidenceKind::Outcome,
                        reason_code,
                        Some(diag_outcome),
                        LifecycleEvidence {
                            phase: LifecyclePhase::Finished,
                            work_state: Some(record.state),
                            waiting_reason: record.waiting_reason,
                            supervision,
                            attempt_outcome: Some(outcome),
                            recovery: None,
                        },
                        Self::lifecycle_entity(
                            Some(&record.work_id),
                            Some(attempt_id),
                            Some(executor_id.to_string()),
                            None,
                        ),
                    );
                }
                Err(error) => {
                    self.emit_error(LifecyclePhase::Finished, None, Some(attempt_id), *error)
                }
            }
        }
        result
    }

    /// Expire leases: each expired live attempt is Interrupted
    /// (outcome recorded once), ownership generation advances
    /// (fencing the old executor), work returns to Waiting.
    /// Returns the number of attempts expired.
    pub fn expire_claims(&self, now_ms: i64) -> Result<usize, LifecycleError> {
        self.store
            .transact(|tx| {
                let mut expired = 0usize;
                let attempts = tx.attempts();
                for attempt in &attempts {
                    if attempt.outcome.is_none() && attempt.claim_expires_at_ms <= now_ms {
                        let mut done = attempt.clone();
                        done.state = AttemptState::Terminated;
                        done.outcome = Some(AttemptOutcome::Interrupted);
                        tx.replace_attempt(&done)
                            .map_err(|_| LifecycleError::Store)?;
                        let works = tx.works();
                        if let Some(record) =
                            works.iter().find(|w| w.work_id == attempt.work_id).cloned()
                        {
                            if matches!(
                                record.state,
                                WorkState::ResolvedCompleted
                                    | WorkState::ResolvedFailed
                                    | WorkState::ResolvedCancelled
                                    | WorkState::ResolvedSuperseded
                                    | WorkState::RequiresIntervention
                            ) {
                                continue;
                            }
                            let mut next = record.clone();
                            next.ownership_generation += 1;
                            next.state = WorkState::Waiting;
                            next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                            tx.replace_work(&next, record.declaration_generation)
                                .map_err(|_| LifecycleError::Store)?;
                        }
                        expired += 1;
                    }
                }
                Ok(expired)
            })
            .map_err(|e| e)
    }

    /// Supersede a work item's declaration (generation CAS).
    /// A superseded generation cannot be reinstated.
    /// Retire an outstanding delegation intent (review 2F §6):
    /// recover-or-release the module claim through the executor,
    /// then clear intent fields so supersede may proceed.
    /// Refuses (`ClaimConflict`, intent preserved) when the
    /// executor reports a module claim still held — e.g. retire
    /// attempted with a rebuilt executor under a different
    /// worker_id than the claiming worker (audit M4): retire
    /// with the claiming worker's executor, or after the module
    /// claim has been released/resolved. After lease expiry a
    /// rebuilt executor cannot recover the claim (recovery is
    /// lease-bound), so retire refuses until the claim is
    /// released by its holder or resolved by reclaim/completion;
    /// a still-alive original holder can release its expired
    /// claim (release is token-bound, not lease-bound).
    /// Idempotent: re-running after a crash between release and
    /// clear simply re-clears (release reports ClaimLost = done).
    pub fn retire_delegation(
        &self,
        work_id: &str,
        executor: &dyn DelegatedExecutor,
    ) -> Result<WorkRecord, LifecycleError> {
        let record = self.work_full(work_id)?.ok_or(LifecycleError::NotFound)?;
        if record.delegated_operation_id.is_none() {
            return Ok(record);
        }
        let _ = executor.recover_claim(&record);
        if !executor.abandon(&record)? {
            // The module claim demonstrably remains held (e.g.
            // retire attempted with a rebuilt executor under a
            // different worker_id than the claiming worker):
            // refuse to clear the intent or unblock supersede
            // while the old holder may still execute (audit M4).
            // Retire with the claiming worker's executor (same
            // worker_id reattaches via recover_claim above), or
            // after the module claim has been released/resolved.
            return Err(LifecycleError::ClaimConflict);
        }
        self.store
            .transact(|tx| {
                let current = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                let mut next = current.clone();
                next.delegated_operation_id = None;
                next.delegated_claim_token = None;
                next.delegated_worker_id = None;
                next.delegation_declaration_generation = None;
                tx.replace_work(&next, current.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    pub fn supersede(
        &self,
        work_id: &str,
        expected_declaration_generation: u64,
        new_payload_ref: &str,
    ) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let Some(record) = tx.works().into_iter().find(|w| w.work_id == work_id) else {
                    return Err(LifecycleError::NotFound);
                };
                if record.declaration_generation != expected_declaration_generation {
                    return Err(LifecycleError::StaleGeneration);
                }
                if record.delegated_operation_id.is_some() {
                    // Intent may have an outstanding module claim
                    // (even unrecorded): retire_delegation first.
                    return Err(LifecycleError::ClaimConflict);
                }
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                if tx
                    .attempts()
                    .iter()
                    .any(|a| a.work_id == work_id && a.outcome.is_none())
                {
                    return Err(LifecycleError::ClaimConflict);
                }
                let mut next = record.clone();
                next.declaration_generation += 1;
                next.payload_ref = new_payload_ref.to_string();
                // Supersession replaces the declaration, never the
                // wait: retry/uncertain waits survive (audit R9).
                if record.waiting_reason.is_some() {
                    next.state = WorkState::Waiting;
                } else {
                    next.state = WorkState::Registered;
                }
                tx.replace_work(&next, expected_declaration_generation)
                    .map_err(|_| LifecycleError::StaleGeneration)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Delegated claim: the owning module claims internally; the
    /// coordinator records obligation-level InProgress only after
    /// the module accepted the claim. No lifecycle attempt is
    /// created for delegated work (no competing attempt, §4).
    pub fn claim_delegated(
        &self,
        work_id: &str,
        executor: &dyn DelegatedExecutor,
    ) -> Result<WorkRecord, LifecycleError> {
        let record = self.work_full(work_id)?.ok_or(LifecycleError::NotFound)?;
        if record.delegated_module.is_none() {
            return Err(LifecycleError::InvalidTransition);
        }
        if matches!(
            record.state,
            WorkState::ResolvedCompleted
                | WorkState::ResolvedFailed
                | WorkState::ResolvedCancelled
                | WorkState::ResolvedSuperseded
                | WorkState::RequiresIntervention
        ) {
            return Err(LifecycleError::InvalidTransition);
        }
        let definition = self.current_definition(&record)?;
        {
            // Policy cross-check (review 2F §5): M4's persisted
            // intent policy must match this definition's declared
            // ref — read from the M4 record, never from the caller.
            let expected = match &definition.started_reclaim {
                Some((authority_id, declaration_version)) => {
                    crate::delivery::StartedReclaimPolicy::IdempotentDeclared {
                        authority_id: authority_id.clone(),
                        declaration_version: *declaration_version,
                    }
                }
                None => crate::delivery::StartedReclaimPolicy::RetainUncertain,
            };
            let actual = executor.intent_policy(&record)?;
            if actual != expected {
                return Err(LifecycleError::InvalidTransition);
            }
        }
        let works = self.store.transact(|tx| Ok(tx.works())).map_err(|e| e)?;
        if record.is_periodic_anchor {
            return Err(LifecycleError::InvalidTransition);
        }
        if record.state == WorkState::InProgress
            && !(record.delegated_operation_id.is_some()
                && record.delegated_worker_id.as_deref() == Some(executor.worker_id()))
        {
            // Double-claim guard; intent-matching calls fall
            // through to the recover-or-claim probe below.
            return Err(LifecycleError::ClaimConflict);
        }
        if record.waiting_reason == Some(WaitingReason::RetryDelay) {
            return Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)));
        }
        if record.waiting_reason == Some(WaitingReason::UncertainOutcome) {
            return Err(LifecycleError::NotEligible(Some(
                WaitingReason::UncertainOutcome,
            )));
        }
        match Self::dep_eval(
            &works,
            &record,
            definition.on_dependency_failed,
            definition.dependency_mode,
        ) {
            DepEval::Proceed => {}
            _ => return Err(LifecycleError::NotEligible(Some(WaitingReason::Dependency))),
        }
        if let Some(scope) = &record.validity_scope {
            let current = self
                .validity_generation_of(scope)
                .unwrap_or(record.validity_generation);
            if current != record.validity_generation {
                return Err(LifecycleError::StaleValidity);
            }
        }
        for scope in [
            &record.execution_scope,
            &Some(record.obligation_owner.clone()),
            &record.validity_scope,
        ] {
            if let Some(scope) = scope {
                if record.detached && scope == &record.obligation_owner {
                    continue;
                }
                let lifecycle = self
                    .store
                    .transact(|tx| Ok(tx.scope_lifecycle(scope)))
                    .map_err(|e| e)?;
                if lifecycle != ScopeLifecycle::Active {
                    return Err(LifecycleError::ScopeClosing);
                }
            }
        }
        if matches!(
            *lock(&self.runtime),
            RuntimeState::Suspended | RuntimeState::Terminated
        ) {
            return Err(LifecycleError::InvalidTransition);
        }
        // Durable delegation intent BEFORE any module claim
        // (review 2F §6): operation identity, worker identity, and
        // declaration generation recorded in one tx so every later
        // crash window is reconstructible.
        let intent_generation = record.declaration_generation;
        self.store
            .transact(|tx| {
                let current = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                // Revalidate in the intent tx (audit m5): state may
                // have changed since the prechecks. Reattach (same
                // operation + same worker intent already recorded)
                // is idempotent and allowed.
                if matches!(
                    current.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) || current.is_periodic_anchor
                    || current.declaration_generation != intent_generation
                    || current.waiting_reason == Some(WaitingReason::UncertainOutcome)
                    || current.waiting_reason == Some(WaitingReason::RetryDelay)
                {
                    return Err(LifecycleError::ClaimConflict);
                }
                if let Some(existing_op) = &current.delegated_operation_id {
                    let same_intent = existing_op == &current.payload_ref
                        && current.delegated_worker_id.as_deref() == Some(executor.worker_id());
                    if !same_intent {
                        return Err(LifecycleError::ClaimConflict);
                    }
                }
                let mut next = current.clone();
                next.delegated_operation_id = Some(current.payload_ref.clone());
                next.delegated_worker_id = Some(executor.worker_id().to_string());
                next.delegation_declaration_generation = Some(current.declaration_generation);
                tx.replace_work(&next, current.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(())
            })
            .map_err(|e| e)?;
        // Recover-or-claim: a live claim by this worker from a
        // previous (crashed) attempt reattaches without spending
        // budget again; otherwise claim fresh.
        let reattached = executor.recover_claim(&record)?;
        if !reattached {
            executor.claim(&record)?;
        }
        let claimed_token = executor.claimed_token(&record);
        let final_result = self
            .store
            .transact(|tx| {
                if matches!(
                    *lock(&self.runtime),
                    RuntimeState::Suspended | RuntimeState::Terminated
                ) {
                    return Err(LifecycleError::ClaimConflict);
                }
                let current = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                // Recheck in the committing transaction: state may
                // have changed between checks and the module claim.
                if current.state == WorkState::InProgress
                    && reattached
                    && current.delegated_claim_token.is_some()
                    && current.delegated_claim_token == claimed_token
                {
                    // Idempotent reattach after restart: obligation
                    // already InProgress under this very claim.
                    return Ok(current);
                }
                if matches!(
                    current.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                        | WorkState::InProgress
                ) {
                    return Err(LifecycleError::ClaimConflict);
                }
                if current.is_periodic_anchor {
                    return Err(LifecycleError::ClaimConflict);
                }
                if current.waiting_reason == Some(WaitingReason::RetryDelay)
                    || current.waiting_reason == Some(WaitingReason::UncertainOutcome)
                {
                    return Err(LifecycleError::ClaimConflict);
                }
                {
                    let works_now = tx.works();
                    let def = self
                        .current_definition(&current)
                        .map_err(|_| LifecycleError::ClaimConflict)?;
                    if Self::dep_eval(
                        &works_now,
                        &current,
                        def.on_dependency_failed,
                        def.dependency_mode,
                    ) != DepEval::Proceed
                    {
                        return Err(LifecycleError::ClaimConflict);
                    }
                }
                if current.validity_scope.is_some()
                    && tx.validity_generation(current.validity_scope.as_deref().unwrap())
                        != current.validity_generation
                {
                    return Err(LifecycleError::ClaimConflict);
                }
                for scope in [
                    &current.execution_scope,
                    &Some(current.obligation_owner.clone()),
                    &current.validity_scope,
                ] {
                    if let Some(scope) = scope {
                        if current.detached && scope == &current.obligation_owner {
                            continue;
                        }
                        if tx.scope_lifecycle(scope) != ScopeLifecycle::Active {
                            return Err(LifecycleError::ClaimConflict);
                        }
                    }
                }
                if current.delegation_declaration_generation != Some(intent_generation) {
                    return Err(LifecycleError::ClaimConflict);
                }
                let mut next = current.clone();
                next.state = WorkState::InProgress;
                next.delegated_claim_token = claimed_token.clone();
                tx.replace_work(&next, current.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e);
        if final_result.is_err() {
            // Best-effort abandonment of the module claim we just
            // took (review 2F §6): release (refund if never
            // started) so the failed delegation burns no budget.
            // Pass the freshest record (intent persisted by now),
            // not the stale pre-intent snapshot (audit m5).
            let fresh = self
                .work_full(work_id)
                .ok()
                .flatten()
                .unwrap_or_else(|| record.clone());
            let _ = executor.abandon(&fresh);
        }
        final_result
    }

    /// Sync obligation state from the owning module's authoritative
    /// report. Terminal module states bind: once resolved via
    /// delegation, a conflicting later report is rejected
    /// (`DelegatedOutcomeConflict`) — the coordinator cannot
    /// override the module, and the module's terminal outcome is
    /// recorded exactly once at obligation level.
    pub fn sync_delegated(
        &self,
        work_id: &str,
        executor: &dyn DelegatedExecutor,
    ) -> Result<WorkRecord, LifecycleError> {
        let record = self.work_full(work_id)?.ok_or(LifecycleError::NotFound)?;
        if record.delegated_module.is_none() {
            return Err(LifecycleError::InvalidTransition);
        }
        let state = executor.state(&record)?;
        self.store
            .transact(|tx| {
                let current = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                let terminal = match current.state {
                    WorkState::ResolvedCompleted => Some(DelegationState::Completed),
                    WorkState::ResolvedFailed
                    | WorkState::ResolvedCancelled
                    | WorkState::ResolvedSuperseded => Some(DelegationState::TerminalFailed),
                    _ => None,
                };
                let mut next = current.clone();
                match state {
                    DelegationState::Completed => {
                        if terminal == Some(DelegationState::TerminalFailed) {
                            return Err(LifecycleError::DelegatedOutcomeConflict);
                        }
                        next.state = WorkState::ResolvedCompleted;
                        next.waiting_reason = None;
                    }
                    DelegationState::TerminalFailed => {
                        if terminal == Some(DelegationState::Completed) {
                            return Err(LifecycleError::DelegatedOutcomeConflict);
                        }
                        next.state = WorkState::ResolvedFailed;
                        next.waiting_reason = None;
                    }
                    DelegationState::UserActionable => {
                        if terminal.is_some() {
                            return Err(LifecycleError::DelegatedOutcomeConflict);
                        }
                        next.state = WorkState::RequiresIntervention;
                        next.waiting_reason = Some(WaitingReason::Intervention);
                    }
                    DelegationState::InProgress => {
                        if terminal.is_some() {
                            return Err(LifecycleError::DelegatedOutcomeConflict);
                        }
                        next.state = WorkState::InProgress;
                    }
                    DelegationState::Pending => {
                        if terminal.is_some() {
                            return Err(LifecycleError::DelegatedOutcomeConflict);
                        }
                        if next.state == WorkState::InProgress {
                            next.state = WorkState::Waiting;
                            next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                        }
                    }
                }
                if next != current {
                    tx.replace_work(&next, current.declaration_generation)
                        .map_err(|_| LifecycleError::Store)?;
                }
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Re-stamp a work's validity generation to its validity
    /// scope's current generation (host re-establishment path
    /// after a scope switch; audit minor). Non-terminal only.
    pub fn restamp_validity(&self, work_id: &str) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                let Some(scope) = &record.validity_scope else {
                    return Ok(record);
                };
                let mut next = record.clone();
                next.validity_generation = tx.validity_generation(scope);
                if next.validity_generation != record.validity_generation {
                    tx.replace_work(&next, record.declaration_generation)
                        .map_err(|_| LifecycleError::Store)?;
                }
                Ok(next)
            })
            .map_err(|e| e)
    }

    pub fn scope_state(&self, scope: &str) -> Result<ScopeLifecycle, LifecycleError> {
        self.store
            .transact(|tx| Ok(tx.scope_lifecycle(scope)))
            .map_err(|e| e)
    }

    /// Open a scope (Active). Idempotent for an already-active scope.
    pub fn open_scope(&self, scope: &str) -> Result<(), LifecycleError> {
        self.store
            .transact(|tx| {
                if tx.scope_lifecycle(scope) == ScopeLifecycle::Closed {
                    // Reopen: advance validity generation so stale
                    // results from the previous activation stay stale.
                    let g = tx.validity_generation(scope) + 1;
                    tx.set_validity_generation(scope, g);
                }
                tx.set_scope_lifecycle(scope, ScopeLifecycle::Active);
                Ok(())
            })
            .map_err(|e| e)
    }

    /// Begin scope closure under a declared policy (§6.1).
    /// Cancel: request cancellation on live attempts.
    /// Invalidate: advance validity generation (stale results and
    /// new claims under the old generation are rejected).
    /// Drain: mark Closing (new claims rejected via claim guard);
    /// work finishes naturally. Detach: execution-scope link
    /// removed from attached works. Transfer: per-work protocol
    /// via prepare/accept/linearize below.
    pub fn begin_close(&self, scope: &str, policy: ClosurePolicy) -> Result<(), LifecycleError> {
        self.store
            .transact(|tx| {
                if tx.scope_lifecycle(scope) == ScopeLifecycle::Closed {
                    return Err(LifecycleError::InvalidTransition);
                }
                tx.set_scope_lifecycle(scope, ScopeLifecycle::Closing);
                match policy {
                    ClosurePolicy::Cancel => {
                        let attempts = tx.attempts();
                        for attempt in &attempts {
                            let work = tx
                                .works()
                                .into_iter()
                                .find(|w| w.work_id == attempt.work_id);
                            let scoped = work.is_some_and(|w| {
                                w.execution_scope.as_deref() == Some(scope)
                                    || w.obligation_owner == scope
                            });
                            if scoped
                                && attempt.outcome.is_none()
                                && matches!(
                                    attempt.state,
                                    AttemptState::Running | AttemptState::Claimed
                                )
                            {
                                let mut next = attempt.clone();
                                next.state = AttemptState::CancellationRequested;
                                tx.replace_attempt(&next)
                                    .map_err(|_| LifecycleError::Store)?;
                            }
                        }
                    }
                    ClosurePolicy::Invalidate => {
                        let g = tx.validity_generation(scope) + 1;
                        tx.set_validity_generation(scope, g);
                    }
                    ClosurePolicy::Detach => {
                        let works = tx.works();
                        for record in &works {
                            if record.execution_scope.as_deref() == Some(scope)
                                || record.obligation_owner == scope
                            {
                                let mut next = record.clone();
                                next.execution_scope = None;
                                next.detached = true;
                                tx.replace_work(&next, record.declaration_generation)
                                    .map_err(|_| LifecycleError::Store)?;
                            }
                        }
                    }
                    ClosurePolicy::Drain | ClosurePolicy::Transfer => {}
                }
                Ok(())
            })
            .map_err(|e| e)
    }

    /// Complete closure: succeeds only when no unresolved work
    /// remains attached to this scope as obligation owner (its
    /// declared policy no longer requires attachment).
    pub fn complete_close(&self, scope: &str) -> Result<(), LifecycleError> {
        self.store
            .transact(|tx| {
                if tx.scope_lifecycle(scope) != ScopeLifecycle::Closing {
                    return Err(LifecycleError::InvalidTransition);
                }
                let attached = tx.works().iter().any(|w| {
                    (w.obligation_owner == scope || w.execution_scope.as_deref() == Some(scope))
                        && !w.detached
                        && !matches!(
                            w.state,
                            WorkState::ResolvedCompleted
                                | WorkState::ResolvedFailed
                                | WorkState::ResolvedCancelled
                                | WorkState::ResolvedSuperseded
                        )
                });
                if attached {
                    return Err(LifecycleError::InvalidTransition);
                }
                tx.set_scope_lifecycle(scope, ScopeLifecycle::Closed);
                Ok(())
            })
            .map_err(|e| e)
    }

    /// Transfer step 1 (Prepare): successor records pending
    /// acceptance; transferor remains authoritative owner.
    pub fn prepare_transfer(
        &self,
        work_id: &str,
        successor_owner: &str,
    ) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.transfer.is_some() || record.is_periodic_anchor {
                    return Err(LifecycleError::InvalidTransition);
                }
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                let definition = self.current_definition(&record)?;
                if definition.serialization_authority.is_none() {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.transfer = Some(TransferRecord {
                    successor_owner: successor_owner.to_string(),
                    stage: TransferStage::Prepared,
                    generation: record.declaration_generation + 1,
                });
                next.declaration_generation += 1;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Transfer step 2 (Accept): successor durably acknowledges.
    /// Still not authoritative — linearization is step 3.
    pub fn accept_transfer(
        &self,
        work_id: &str,
        successor_owner: &str,
    ) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                let transfer = record
                    .transfer
                    .clone()
                    .ok_or(LifecycleError::InvalidTransition)?;
                if transfer.stage != TransferStage::Prepared
                    || transfer.successor_owner != successor_owner
                {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.transfer = Some(TransferRecord {
                    stage: TransferStage::Accepted,
                    ..transfer
                });
                next.declaration_generation += 1;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Transfer step 3 (Linearize): the single durable handoff
    /// point. Obligation owner switches and ownership generation
    /// advances (fencing executors of the old owner) atomically
    /// in this transaction.
    pub fn linearize_transfer(&self, work_id: &str) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                let transfer = record
                    .transfer
                    .clone()
                    .ok_or(LifecycleError::InvalidTransition)?;
                if transfer.stage != TransferStage::Accepted {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.forwarded_from = Some(record.obligation_owner.clone());
                next.obligation_owner = transfer.successor_owner;
                next.ownership_generation += 1;
                next.declaration_generation += 1;
                next.transfer = None;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Successor confirms post-linearization ownership; the
    /// forwarding pointer is released. Routing hint only until
    /// then (§6.1).
    pub fn confirm_transfer(&self, work_id: &str) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.forwarded_from.is_none() {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.forwarded_from = None;
                next.declaration_generation += 1;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Recover an interrupted transfer from the durable record:
    /// Prepared (never accepted) aborts back to the transferor;
    /// Accepted linearizes. Returns the authoritative owner.
    pub fn recover_transfer(&self, work_id: &str) -> Result<String, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                let Some(transfer) = &record.transfer else {
                    return Ok(record.obligation_owner.clone());
                };
                let mut next = record.clone();
                next.declaration_generation += 1;
                if transfer.stage == TransferStage::Accepted {
                    next.forwarded_from = Some(record.obligation_owner.clone());
                    next.obligation_owner = transfer.successor_owner.clone();
                    next.ownership_generation += 1;
                }
                next.transfer = None;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next.obligation_owner)
            })
            .map_err(|e| e)
    }

    /// Request a scheduling opportunity (orthogonal scheduling
    /// status, contract §10). Returns the request identity to
    /// correlate scheduler callbacks against. Eligibility is
    /// evaluated first — scheduling never manufactures it, and a
    /// scheduler failure never changes work state.
    pub fn request_scheduling(&self, work_id: &str) -> Result<String, LifecycleError> {
        self.evaluate(work_id)?;
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.state != WorkState::Eligible && record.state != WorkState::Waiting {
                    return Err(LifecycleError::InvalidTransition);
                }
                if record.waiting_reason == Some(WaitingReason::RetryDelay) {
                    return Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)));
                }
                if record.waiting_reason == Some(WaitingReason::UncertainOutcome) {
                    return Err(LifecycleError::NotEligible(Some(
                        WaitingReason::UncertainOutcome,
                    )));
                }
                let mut next = record.clone();
                next.scheduling_generation += 1;
                let request_id = format!("{}#{}", work_id, next.scheduling_generation);
                next.scheduling_request_id = Some(request_id.clone());
                next.scheduling_status = SchedulingStatus::Requested;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(request_id)
            })
            .map_err(|e| e)
    }

    /// Record a scheduler callback correlated by request identity.
    /// Stale/superseded request ids are ignored (typed error);
    /// work state and eligibility are never touched.
    pub fn record_scheduler_response(
        &self,
        work_id: &str,
        request_id: &str,
        accepted: bool,
    ) -> Result<SchedulingStatus, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.scheduling_request_id.as_deref() != Some(request_id) {
                    return Err(LifecycleError::StaleGeneration);
                }
                let target = if accepted {
                    SchedulingStatus::Accepted
                } else {
                    SchedulingStatus::Rejected
                };
                if record.scheduling_status == target {
                    return Ok(record.scheduling_status);
                }
                if record.scheduling_status != SchedulingStatus::Requested {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.scheduling_status = target;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next.scheduling_status)
            })
            .map_err(|e| e)
    }

    /// Expire a scheduling request (opportunity never arrived or
    /// scheduler lost it): scheduling status only — work state
    /// and eligibility are untouched (contract §10).
    pub fn expire_scheduling(
        &self,
        work_id: &str,
        request_id: &str,
    ) -> Result<SchedulingStatus, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.scheduling_request_id.as_deref() != Some(request_id) {
                    return Err(LifecycleError::StaleGeneration);
                }
                if record.scheduling_status == SchedulingStatus::Expired {
                    return Ok(record.scheduling_status);
                }
                if record.scheduling_status != SchedulingStatus::Requested {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.scheduling_status = SchedulingStatus::Expired;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next.scheduling_status)
            })
            .map_err(|e| e)
    }

    /// Scheduler could not determine the request outcome.
    pub fn mark_scheduling_unknown(
        &self,
        work_id: &str,
        request_id: &str,
    ) -> Result<SchedulingStatus, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.scheduling_request_id.as_deref() != Some(request_id) {
                    return Err(LifecycleError::StaleGeneration);
                }
                if record.scheduling_status != SchedulingStatus::Requested {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.scheduling_status = SchedulingStatus::Unknown;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next.scheduling_status)
            })
            .map_err(|e| e)
    }

    /// Begin Drain closure with a deadline and declared fallback
    /// policy (contract §6.1). `enforce_drain_deadline` applies
    /// the fallback once the deadline passes.
    pub fn begin_drain(
        &self,
        scope: &str,
        deadline_ms: i64,
        fallback: ClosurePolicy,
    ) -> Result<(), LifecycleError> {
        self.store
            .transact(|tx| {
                if tx.scope_lifecycle(scope) == ScopeLifecycle::Closed {
                    return Err(LifecycleError::InvalidTransition);
                }
                tx.set_scope_lifecycle(scope, ScopeLifecycle::Closing);
                tx.set_scope_deadline(scope, Some(deadline_ms));
                tx.set_scope_fallback(scope, Some(fallback));
                Ok(())
            })
            .map_err(|e| e)
    }

    /// Apply the drain fallback if the deadline has passed.
    /// Returns true when the fallback was applied.
    pub fn enforce_drain_deadline(&self, scope: &str, now_ms: i64) -> Result<bool, LifecycleError> {
        let (deadline, fallback) = self
            .store
            .transact(|tx| Ok((tx.scope_deadline(scope), tx.scope_fallback(scope))))
            .map_err(|e| e)?;
        let Some(deadline) = deadline.filter(|d| *d <= now_ms) else {
            return Ok(false);
        };
        let _ = deadline;
        match fallback {
            Some(ClosurePolicy::Drain) | None => Ok(false),
            Some(policy) => {
                self.begin_close(scope, policy)?;
                Ok(true)
            }
        }
    }

    /// Register a periodic series anchor work item. Occurrences
    /// are materialized by `materialize_periodic`; the anchor
    /// itself is never claimed.
    pub fn register_periodic(
        &self,
        definition_id: &str,
        series_id: &str,
        first_due_ms: i64,
    ) -> Result<Registration, LifecycleError> {
        self.register_periodic_scoped(definition_id, series_id, first_due_ms, None, "local", None)
    }

    /// Scoped periodic registration: anchor carries the given
    /// execution/obligation/validity scopes, inherited by
    /// occurrences (audit M9).
    pub fn register_periodic_scoped(
        &self,
        definition_id: &str,
        series_id: &str,
        first_due_ms: i64,
        execution_scope: Option<String>,
        obligation_owner: &str,
        validity_scope: Option<String>,
    ) -> Result<Registration, LifecycleError> {
        let definition = lock(&self.definitions)
            .get(definition_id)
            .cloned()
            .ok_or(LifecycleError::UnknownDefinition)?;
        if definition.periodic.is_none() {
            return Err(LifecycleError::InvalidTransition);
        }
        self.store
            .transact(|tx| {
                if let Some(existing) = tx.works().into_iter().find(|w| w.work_id == series_id) {
                    if matches!(
                        existing.state,
                        WorkState::ResolvedCompleted
                            | WorkState::ResolvedFailed
                            | WorkState::ResolvedCancelled
                            | WorkState::ResolvedSuperseded
                            | WorkState::RequiresIntervention
                    ) {
                        return Err(LifecycleError::InvalidTransition);
                    }
                    if !existing.is_periodic_anchor {
                        // Repair: mark anchor + first due + scoped
                        // params in one tx (audit S2).
                        let mut next = existing.clone();
                        next.is_periodic_anchor = true;
                        next.next_due_ms = first_due_ms;
                        next.execution_scope = execution_scope.clone();
                        next.obligation_owner = obligation_owner.to_string();
                        next.validity_scope = validity_scope.clone();
                        if let Some(scope) = &next.validity_scope {
                            next.validity_generation = tx.validity_generation(scope);
                        }
                        tx.replace_work(&next, existing.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                    }
                    return Ok(Registration {
                        work_id: series_id.to_string(),
                        created: false,
                    });
                }
                let mut record = WorkRecord {
                    work_id: series_id.to_string(),
                    definition_id: definition_id.to_string(),
                    definition_version: definition.version,
                    durability: definition.durability,
                    state: WorkState::Registered,
                    waiting_reason: None,
                    dependencies: definition.dependencies.clone(),
                    source_event: None,
                    payload_ref: series_id.to_string(),
                    declaration_generation: 0,
                    ownership_generation: 0,
                    execution_scope: execution_scope.clone(),
                    obligation_owner: obligation_owner.to_string(),
                    validity_scope: validity_scope.clone(),
                    validity_generation: 0,
                    delegated_module: definition.delegated_module.clone(),
                    transfer: None,
                    forwarded_from: None,
                    delegated_operation_id: None,
                    delegated_claim_token: None,
                    delegated_worker_id: None,
                    delegation_declaration_generation: None,
                    detached: false,
                    scheduling_status: SchedulingStatus::NotRequested,
                    scheduling_request_id: None,
                    scheduling_generation: 0,
                    is_periodic_anchor: true,
                    next_due_ms: first_due_ms,
                    retry_not_before_ms: None,
                    data_revision: tx.data_revision(),
                };
                if let Some(scope) = &record.validity_scope {
                    record.validity_generation = tx.validity_generation(scope);
                }
                tx.insert_work(&record).map_err(|_| LifecycleError::Store)?;
                Ok(Registration {
                    work_id: series_id.to_string(),
                    created: true,
                })
            })
            .map_err(|e| e)
    }

    /// Materialize due occurrences of a periodic series anchor
    /// (contract §10 periodic missed-occurrence policies).
    /// Idempotent: occurrence ids are deterministic
    /// (`{series}@{due}`), so re-materializing at the same `now`
    /// creates nothing twice. CatchUpAll is bounded per call.
    pub fn materialize_periodic(
        &self,
        series_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, LifecycleError> {
        const MAX_PER_CALL: usize = 10_000;
        self.store
            .transact(|tx| {
                let works = tx.works();
                let anchor = works
                    .iter()
                    .find(|w| w.work_id == series_id)
                    .cloned()
                    .ok_or(LifecycleError::NotFound)?;
                if !anchor.is_periodic_anchor {
                    return Err(LifecycleError::InvalidTransition);
                }
                if matches!(
                    anchor.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                        | WorkState::RequiresIntervention
                ) {
                    return Err(LifecycleError::InvalidTransition);
                }
                let definition = self.current_definition(&anchor)?;
                let spec = definition
                    .periodic
                    .ok_or(LifecycleError::InvalidTransition)?;
                if spec.interval_ms <= 0 {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut dues = Vec::new();
                let mut due = anchor.next_due_ms;
                while due <= now_ms && dues.len() < MAX_PER_CALL {
                    dues.push(due);
                    due += spec.interval_ms;
                }
                if dues.is_empty() {
                    return Ok(vec![]);
                }
                let (selected, advance_to): (Vec<i64>, i64) = match spec.missed {
                    MissedOccurrencePolicy::Skip | MissedOccurrencePolicy::Coalesce => {
                        let latest = *dues.last().unwrap();
                        (vec![latest], latest + spec.interval_ms)
                    }
                    MissedOccurrencePolicy::RunOnce => (vec![dues[0]], dues[0] + spec.interval_ms),
                    MissedOccurrencePolicy::CatchUpAll => {
                        let next = dues.last().unwrap() + spec.interval_ms;
                        (dues.clone(), next)
                    }
                };
                let mut created = Vec::new();
                for due in &selected {
                    let occ_id = format!("{series_id}@{due}");
                    if tx.works().iter().any(|w| w.work_id == occ_id) {
                        continue;
                    }
                    let payload = if spec.missed == MissedOccurrencePolicy::Coalesce {
                        format!("{}@{}#coalesced{}", series_id, due, dues.len())
                    } else {
                        format!("{}@{}", series_id, due)
                    };
                    let occurrence = WorkRecord {
                        work_id: occ_id.clone(),
                        definition_id: anchor.definition_id.clone(),
                        definition_version: anchor.definition_version,
                        durability: anchor.durability,
                        state: WorkState::Registered,
                        waiting_reason: None,
                        dependencies: anchor.dependencies.clone(),
                        source_event: None,
                        payload_ref: payload,
                        declaration_generation: 0,
                        ownership_generation: 0,
                        execution_scope: anchor.execution_scope.clone(),
                        obligation_owner: anchor.obligation_owner.clone(),
                        validity_scope: anchor.validity_scope.clone(),
                        validity_generation: match &anchor.validity_scope {
                            Some(scope) => tx.validity_generation(scope),
                            None => 0,
                        },
                        delegated_module: anchor.delegated_module.clone(),
                        transfer: None,
                        forwarded_from: None,
                        delegated_operation_id: None,
                        delegated_claim_token: None,
                        delegated_worker_id: None,
                        delegation_declaration_generation: None,
                        detached: false,
                        scheduling_status: SchedulingStatus::NotRequested,
                        scheduling_request_id: None,
                        scheduling_generation: 0,
                        is_periodic_anchor: false,
                        next_due_ms: 0,
                        retry_not_before_ms: None,
                        data_revision: tx.data_revision(),
                    };
                    tx.insert_work(&occurrence)
                        .map_err(|_| LifecycleError::Store)?;
                    created.push(occ_id);
                }
                let mut next_anchor = anchor.clone();
                next_anchor.next_due_ms = advance_to;
                tx.replace_work(&next_anchor, anchor.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(created)
            })
            .map_err(|e| e)
    }

    fn validity_generation_of(&self, scope: &str) -> Result<u64, LifecycleError> {
        self.store
            .transact(|tx| Ok(tx.validity_generation(scope)))
            .map_err(|e| e)
    }

    /// Promote retry-delayed work whose backoff has elapsed and
    /// whose dependencies proceed. Returns count promoted.
    pub fn promote_retry_due(&self, now_ms: i64) -> Result<usize, LifecycleError> {
        self.store
            .transact(|tx| {
                let mut promoted = 0usize;
                let works = tx.works();
                for record in &works {
                    if record.state == WorkState::Waiting
                        && record.waiting_reason == Some(WaitingReason::RetryDelay)
                        && record.retry_not_before_ms.is_some_and(|t| t <= now_ms)
                    {
                        let def = self.current_definition(record)?;
                        if Self::dep_eval(
                            &works,
                            record,
                            def.on_dependency_failed,
                            def.dependency_mode,
                        ) == DepEval::Proceed
                        {
                            let mut next = record.clone();
                            next.state = WorkState::Eligible;
                            next.waiting_reason = None;
                            next.retry_not_before_ms = None;
                            tx.replace_work(&next, record.declaration_generation)
                                .map_err(|_| LifecycleError::Store)?;
                            promoted += 1;
                        }
                    }
                }
                Ok(promoted)
            })
            .map_err(|e| e)
    }

    /// Cancel non-in-flight work to a terminal cancelled state.
    /// In-flight work must be cancelled via attempt cancellation
    /// + finish (committed effects are never rewritten here).
    pub fn cancel_work(&self, work_id: &str) -> Result<WorkRecord, LifecycleError> {
        self.store
            .transact(|tx| {
                let record = tx
                    .works()
                    .into_iter()
                    .find(|w| w.work_id == work_id)
                    .ok_or(LifecycleError::NotFound)?;
                if record.state == WorkState::RequiresIntervention {
                    return Err(LifecycleError::InvalidTransition);
                }
                if matches!(
                    record.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                ) {
                    return Ok(record);
                }
                if record.is_periodic_anchor {
                    return Err(LifecycleError::InvalidTransition);
                }
                if record.delegated_module.is_some() && record.state == WorkState::InProgress {
                    return Err(LifecycleError::InvalidTransition);
                }
                if tx
                    .attempts()
                    .iter()
                    .any(|a| a.work_id == work_id && a.outcome.is_none())
                {
                    return Err(LifecycleError::InvalidTransition);
                }
                let mut next = record.clone();
                next.state = WorkState::ResolvedCancelled;
                next.waiting_reason = None;
                tx.replace_work(&next, record.declaration_generation)
                    .map_err(|_| LifecycleError::Store)?;
                Ok(next)
            })
            .map_err(|e| e)
    }

    /// Recovery pass (contract §12): classify every non-terminal
    /// work item and disposition interrupted attempts left by a
    /// previous coordinator. Idempotent; safe to re-run.
    pub fn recover(&self) -> Result<Vec<(String, RecoveryDecision)>, LifecycleError> {
        let enabled = self.diagnostic_enabled();
        if matches!(
            *lock(&self.runtime),
            RuntimeState::Suspended | RuntimeState::Terminated
        ) {
            self.emit_error(
                LifecyclePhase::Recovered,
                None,
                None,
                LifecycleError::InvalidTransition,
            );
            return Err(LifecycleError::InvalidTransition);
        }
        let result = self
            .store
            .transact(|tx| {
                let mut decisions = Vec::new();
                let works = tx.works();
                for record in &works {
                    if matches!(
                        record.state,
                        WorkState::ResolvedCompleted
                            | WorkState::ResolvedFailed
                            | WorkState::ResolvedCancelled
                            | WorkState::ResolvedSuperseded
                            | WorkState::RequiresIntervention
                    ) {
                        continue;
                    }
                    if record.delegated_module.is_some() {
                        // Delegated work is never dispositioned by
                        // coordinator recovery (§4): the owning
                        // module recovers its internal state and
                        // sync_delegated is the only bridge.
                        continue;
                    }
                    if record.is_periodic_anchor {
                        continue;
                    }
                    if tx.attempts().iter().any(|a| {
                        a.work_id == record.work_id
                            && a.outcome.is_none()
                            && a.claim_instance == self.instance_id
                    }) {
                        // Our own live attempt: recovery must not
                        // interrupt it (audit B3a/N7).
                        continue;
                    }
                    let mut next = record.clone();
                    if record.durability == Durability::Ephemeral {
                        // Terminate foreign live attempts with the
                        // work (R4): no live attempt may outlive its
                        // cancelled ephemeral obligation.
                        for attempt in tx.attempts().into_iter().filter(|a| {
                            a.work_id == record.work_id
                                && a.outcome.is_none()
                                && a.claim_instance != self.instance_id
                        }) {
                            let mut done = attempt.clone();
                            done.state = AttemptState::Terminated;
                            done.outcome = Some(AttemptOutcome::Interrupted);
                            tx.replace_attempt(&done)
                                .map_err(|_| LifecycleError::Store)?;
                        }
                        next.state = WorkState::ResolvedCancelled;
                        next.waiting_reason = None;
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                        decisions.push((record.work_id.clone(), RecoveryDecision::Invalidate));
                        continue;
                    }
                    if self.definition_of(record).is_none() {
                        // Definition id unknown entirely, or version
                        // mismatch: apply the *current* definition's
                        // declared compatibility policy (§7.3).
                        let current_def =
                            lock(&self.definitions).get(&record.definition_id).cloned();
                        match current_def {
                            Some(def) if def.version != record.definition_version => {
                                match def.version_mismatch {
                                    VersionMismatchPolicy::MigrateToCurrent => {
                                        next.definition_version = def.version;
                                        next.declaration_generation += 1;
                                        next.dependencies = def.dependencies.clone();
                                        next.durability = def.durability;
                                        next.delegated_module = def.delegated_module.clone();
                                        // fall through to normal disposition below
                                        // (next already carries new version)
                                        let migrated = next.clone();
                                        // persist migration first, then continue
                                        // with migrated record as `next` base
                                        tx.replace_work(&migrated, record.declaration_generation)
                                            .map_err(|_| LifecycleError::Store)?;
                                        // re-read: declaration_generation changed;
                                        // subsequent replace must expect new gen.
                                        // Encode by updating `next` gen basis:
                                        // (handled below via record clone refresh)
                                        // NOTE: simplest correct path — classify
                                        // from migrated record in this same pass:
                                        // Orphan attempts are dispositioned in the
                                        // same pass (audit M6: no Claimed attempt
                                        // may survive a Resume decision).
                                        let mut interrupted_any = false;
                                        for attempt in tx.attempts().into_iter().filter(|a| {
                                            a.work_id == record.work_id
                                                && a.outcome.is_none()
                                                && a.claim_instance != self.instance_id
                                        }) {
                                            let mut done = attempt.clone();
                                            done.state = AttemptState::Terminated;
                                            done.outcome = Some(AttemptOutcome::Interrupted);
                                            tx.replace_attempt(&done)
                                                .map_err(|_| LifecycleError::Store)?;
                                            interrupted_any = true;
                                        }
                                        // Pre-existing waits survive migration (R2).
                                        if !interrupted_any
                                            && record.waiting_reason
                                                == Some(WaitingReason::RetryDelay)
                                        {
                                            let mut d = next.clone();
                                            d.state = WorkState::Waiting;
                                            d.waiting_reason = Some(WaitingReason::RetryDelay);
                                            tx.replace_work(&d, next.declaration_generation)
                                                .map_err(|_| LifecycleError::Store)?;
                                            decisions.push((
                                                record.work_id.clone(),
                                                RecoveryDecision::Wait(Some(
                                                    WaitingReason::RetryDelay,
                                                )),
                                            ));
                                            continue;
                                        }
                                        if !interrupted_any
                                            && record.waiting_reason
                                                == Some(WaitingReason::UncertainOutcome)
                                        {
                                            match def.uncertain_outcome {
                                                UncertainOutcomePolicy::WaitForEvidence => {
                                                    let mut d = next.clone();
                                                    d.state = WorkState::Waiting;
                                                    d.waiting_reason =
                                                        Some(WaitingReason::UncertainOutcome);
                                                    tx.replace_work(
                                                        &d,
                                                        next.declaration_generation,
                                                    )
                                                    .map_err(|_| LifecycleError::Store)?;
                                                    decisions.push((
                                                        record.work_id.clone(),
                                                        RecoveryDecision::Wait(Some(
                                                            WaitingReason::UncertainOutcome,
                                                        )),
                                                    ));
                                                    continue;
                                                }
                                                UncertainOutcomePolicy::RequireIntervention => {
                                                    let mut d = next.clone();
                                                    d.state = WorkState::RequiresIntervention;
                                                    d.waiting_reason =
                                                        Some(WaitingReason::Intervention);
                                                    tx.replace_work(
                                                        &d,
                                                        next.declaration_generation,
                                                    )
                                                    .map_err(|_| LifecycleError::Store)?;
                                                    decisions.push((
                                                        record.work_id.clone(),
                                                        RecoveryDecision::RequireIntervention,
                                                    ));
                                                    continue;
                                                }
                                                UncertainOutcomePolicy::SafeRetry => {}
                                            }
                                        }
                                        if record.validity_scope.is_some()
                                            && tx.validity_generation(
                                                record.validity_scope.as_deref().unwrap(),
                                            ) != record.validity_generation
                                        {
                                            let mut d = next.clone();
                                            d.state = WorkState::Waiting;
                                            d.waiting_reason =
                                                Some(WaitingReason::UncertainOutcome);
                                            tx.replace_work(&d, next.declaration_generation)
                                                .map_err(|_| LifecycleError::Store)?;
                                            decisions.push((
                                                record.work_id.clone(),
                                                RecoveryDecision::Wait(Some(
                                                    WaitingReason::UncertainOutcome,
                                                )),
                                            ));
                                            continue;
                                        }
                                        let works_now = tx.works();
                                        let cur = works_now
                                            .iter()
                                            .find(|w| w.work_id == record.work_id)
                                            .cloned()
                                            .unwrap_or(next.clone());
                                        let mut disposition = cur.clone();
                                        if interrupted_any {
                                            disposition.ownership_generation += 1;
                                            // Same uncertain-outcome policy as main path (N3).
                                            match def.uncertain_outcome {
                                                UncertainOutcomePolicy::RequireIntervention => {
                                                    disposition.state =
                                                        WorkState::RequiresIntervention;
                                                    disposition.waiting_reason =
                                                        Some(WaitingReason::Intervention);
                                                    tx.replace_work(
                                                        &disposition,
                                                        cur.declaration_generation,
                                                    )
                                                    .map_err(|_| LifecycleError::Store)?;
                                                    decisions.push((
                                                        record.work_id.clone(),
                                                        RecoveryDecision::RequireIntervention,
                                                    ));
                                                    continue;
                                                }
                                                UncertainOutcomePolicy::WaitForEvidence => {
                                                    disposition.state = WorkState::Waiting;
                                                    disposition.waiting_reason =
                                                        Some(WaitingReason::UncertainOutcome);
                                                    tx.replace_work(
                                                        &disposition,
                                                        cur.declaration_generation,
                                                    )
                                                    .map_err(|_| LifecycleError::Store)?;
                                                    decisions.push((
                                                        record.work_id.clone(),
                                                        RecoveryDecision::Wait(Some(
                                                            WaitingReason::UncertainOutcome,
                                                        )),
                                                    ));
                                                    continue;
                                                }
                                                UncertainOutcomePolicy::SafeRetry => {}
                                            }
                                        }
                                        match Self::dep_eval(
                                            &works_now,
                                            &cur,
                                            def.on_dependency_failed,
                                            def.dependency_mode,
                                        ) {
                                            DepEval::Proceed => {
                                                disposition.state = WorkState::Eligible;
                                                disposition.waiting_reason = None;
                                                tx.replace_work(
                                                    &disposition,
                                                    cur.declaration_generation,
                                                )
                                                .map_err(|_| LifecycleError::Store)?;
                                                decisions.push((
                                                    record.work_id.clone(),
                                                    RecoveryDecision::Resume,
                                                ));
                                            }
                                            DepEval::FailWork => {
                                                disposition.state = WorkState::ResolvedFailed;
                                                disposition.waiting_reason = None;
                                                tx.replace_work(
                                                    &disposition,
                                                    cur.declaration_generation,
                                                )
                                                .map_err(|_| LifecycleError::Store)?;
                                                decisions.push((
                                                    record.work_id.clone(),
                                                    RecoveryDecision::ResolveFailed,
                                                ));
                                            }
                                            DepEval::Intervene => {
                                                disposition.state = WorkState::RequiresIntervention;
                                                disposition.waiting_reason =
                                                    Some(WaitingReason::Intervention);
                                                tx.replace_work(
                                                    &disposition,
                                                    cur.declaration_generation,
                                                )
                                                .map_err(|_| LifecycleError::Store)?;
                                                decisions.push((
                                                    record.work_id.clone(),
                                                    RecoveryDecision::RequireIntervention,
                                                ));
                                            }
                                            DepEval::Blocked => {
                                                disposition.state = WorkState::Waiting;
                                                disposition.waiting_reason = Some(
                                                    if record.waiting_reason
                                                        == Some(WaitingReason::UncertainOutcome)
                                                    {
                                                        WaitingReason::UncertainOutcome
                                                    } else {
                                                        WaitingReason::Dependency
                                                    },
                                                );
                                                tx.replace_work(
                                                    &disposition,
                                                    cur.declaration_generation,
                                                )
                                                .map_err(|_| LifecycleError::Store)?;
                                                decisions.push((
                                                    record.work_id.clone(),
                                                    RecoveryDecision::Wait(
                                                        disposition.waiting_reason,
                                                    ),
                                                ));
                                            }
                                        }
                                        continue;
                                    }
                                    VersionMismatchPolicy::SupersedeSelf => {
                                        for attempt in tx.attempts().into_iter().filter(|a| {
                                            a.work_id == record.work_id
                                                && a.outcome.is_none()
                                                && a.claim_instance != self.instance_id
                                        }) {
                                            let mut done = attempt.clone();
                                            done.state = AttemptState::Terminated;
                                            done.outcome = Some(AttemptOutcome::Interrupted);
                                            tx.replace_attempt(&done)
                                                .map_err(|_| LifecycleError::Store)?;
                                        }
                                        next.ownership_generation += 1;
                                        next.state = WorkState::ResolvedSuperseded;
                                        next.waiting_reason = None;
                                        tx.replace_work(&next, record.declaration_generation)
                                            .map_err(|_| LifecycleError::Store)?;
                                        decisions.push((
                                            record.work_id.clone(),
                                            RecoveryDecision::Supersede,
                                        ));
                                        continue;
                                    }
                                    VersionMismatchPolicy::RequireIntervention => {
                                        next.state = WorkState::RequiresIntervention;
                                        next.waiting_reason = Some(WaitingReason::Intervention);
                                        tx.replace_work(&next, record.declaration_generation)
                                            .map_err(|_| LifecycleError::Store)?;
                                        decisions.push((
                                            record.work_id.clone(),
                                            RecoveryDecision::RequireIntervention,
                                        ));
                                        continue;
                                    }
                                }
                            }
                            _ => {
                                next.state = WorkState::RequiresIntervention;
                                next.waiting_reason = Some(WaitingReason::Intervention);
                                tx.replace_work(&next, record.declaration_generation)
                                    .map_err(|_| LifecycleError::Store)?;
                                decisions.push((
                                    record.work_id.clone(),
                                    RecoveryDecision::RequireIntervention,
                                ));
                                continue;
                            }
                        }
                    }
                    let attempts = tx.attempts();
                    // Own live attempts are never orphan-interrupted
                    // by our own recovery pass (audit B3a).
                    if attempts.iter().any(|a| {
                        a.work_id == record.work_id
                            && a.outcome.is_none()
                            && a.claim_instance == self.instance_id
                    }) {
                        continue;
                    }
                    let mut interrupted_any = false;
                    for attempt in attempts.iter().filter(|a| {
                        a.work_id == record.work_id
                            && a.outcome.is_none()
                            && a.claim_instance != self.instance_id
                    }) {
                        let mut done = attempt.clone();
                        done.state = AttemptState::Terminated;
                        done.outcome = Some(AttemptOutcome::Interrupted);
                        tx.replace_attempt(&done)
                            .map_err(|_| LifecycleError::Store)?;
                        interrupted_any = true;
                    }
                    if interrupted_any {
                        next.ownership_generation += 1;
                        // Uncertain external outcome: declared policy
                        // decides, never blind-resume (audit B3b).
                        let def = self.definition_of(record).expect("checked above");
                        match def.uncertain_outcome {
                            UncertainOutcomePolicy::RequireIntervention => {
                                next.state = WorkState::RequiresIntervention;
                                next.waiting_reason = Some(WaitingReason::Intervention);
                                tx.replace_work(&next, record.declaration_generation)
                                    .map_err(|_| LifecycleError::Store)?;
                                decisions.push((
                                    record.work_id.clone(),
                                    RecoveryDecision::RequireIntervention,
                                ));
                                continue;
                            }
                            UncertainOutcomePolicy::WaitForEvidence => {
                                next.state = WorkState::Waiting;
                                next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                                tx.replace_work(&next, record.declaration_generation)
                                    .map_err(|_| LifecycleError::Store)?;
                                decisions.push((
                                    record.work_id.clone(),
                                    RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome)),
                                ));
                                continue;
                            }
                            UncertainOutcomePolicy::SafeRetry => {}
                        }
                    }
                    if !interrupted_any && record.waiting_reason == Some(WaitingReason::RetryDelay)
                    {
                        decisions.push((
                            record.work_id.clone(),
                            RecoveryDecision::Wait(Some(WaitingReason::RetryDelay)),
                        ));
                        continue;
                    }
                    let works_now = tx.works();
                    let on_failed = lock(&self.definitions)
                        .get(&record.definition_id)
                        .map(|d| d.on_dependency_failed)
                        .unwrap_or(DependencyFailure::Block);
                    let proceed = Self::dep_eval(
                        &works_now,
                        record,
                        on_failed,
                        Self::mode_of(&self.definitions, record),
                    );
                    if proceed == DepEval::FailWork {
                        next.state = WorkState::ResolvedFailed;
                        next.waiting_reason = None;
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                        decisions.push((record.work_id.clone(), RecoveryDecision::ResolveFailed));
                        continue;
                    }
                    if proceed == DepEval::Intervene {
                        next.state = WorkState::RequiresIntervention;
                        next.waiting_reason = Some(WaitingReason::Intervention);
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                        decisions.push((
                            record.work_id.clone(),
                            RecoveryDecision::RequireIntervention,
                        ));
                        continue;
                    }
                    if proceed == DepEval::Proceed
                        && record.waiting_reason == Some(WaitingReason::UncertainOutcome)
                        && !interrupted_any
                    {
                        // Pre-existing uncertain-outcome wait (from
                        // lease expiry or a prior WaitForEvidence
                        // pass): apply the declared policy now —
                        // SafeRetry proceeds, WaitForEvidence holds
                        // indefinitely, RequireIntervention escalates.
                        let def = self.definition_of(record).expect("checked above");
                        match def.uncertain_outcome {
                            UncertainOutcomePolicy::SafeRetry => {}
                            UncertainOutcomePolicy::WaitForEvidence => {
                                decisions.push((
                                    record.work_id.clone(),
                                    RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome)),
                                ));
                                continue;
                            }
                            UncertainOutcomePolicy::RequireIntervention => {
                                next.state = WorkState::RequiresIntervention;
                                next.waiting_reason = Some(WaitingReason::Intervention);
                                tx.replace_work(&next, record.declaration_generation)
                                    .map_err(|_| LifecycleError::Store)?;
                                decisions.push((
                                    record.work_id.clone(),
                                    RecoveryDecision::RequireIntervention,
                                ));
                                continue;
                            }
                        }
                    }
                    if proceed == DepEval::Proceed {
                        let stale_validity = record.validity_scope.is_some()
                            && tx.validity_generation(record.validity_scope.as_deref().unwrap())
                                != record.validity_generation;
                        if stale_validity {
                            next.state = WorkState::Waiting;
                            next.waiting_reason = Some(WaitingReason::UncertainOutcome);
                            tx.replace_work(&next, record.declaration_generation)
                                .map_err(|_| LifecycleError::Store)?;
                            decisions.push((
                                record.work_id.clone(),
                                RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome)),
                            ));
                            continue;
                        }
                        next.state = WorkState::Eligible;
                        next.waiting_reason = None;
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                        decisions.push((record.work_id.clone(), RecoveryDecision::Resume));
                    } else {
                        next.state = WorkState::Waiting;
                        next.waiting_reason = Some(if interrupted_any {
                            WaitingReason::UncertainOutcome
                        } else {
                            WaitingReason::Dependency
                        });
                        tx.replace_work(&next, record.declaration_generation)
                            .map_err(|_| LifecycleError::Store)?;
                        decisions.push((
                            record.work_id.clone(),
                            RecoveryDecision::Wait(next.waiting_reason),
                        ));
                    }
                }
                Ok(decisions)
            })
            .map_err(|e| e);
        if enabled {
            match &result {
                Ok(decisions) => {
                    for (work_id, decision) in decisions {
                        let (outcome, waiting_reason) = match decision {
                            RecoveryDecision::Resume => (DiagnosticOutcome::Succeeded, None),
                            RecoveryDecision::Wait(reason) => {
                                (DiagnosticOutcome::Deferred, *reason)
                            }
                            RecoveryDecision::RequireIntervention => (
                                DiagnosticOutcome::Deferred,
                                Some(WaitingReason::Intervention),
                            ),
                            RecoveryDecision::Invalidate => (DiagnosticOutcome::Failed, None),
                            RecoveryDecision::ResolveFailed => (DiagnosticOutcome::Failed, None),
                            RecoveryDecision::Supersede => (DiagnosticOutcome::StaleIgnored, None),
                            RecoveryDecision::ResolveCompleted => {
                                (DiagnosticOutcome::Succeeded, None)
                            }
                        };
                        self.emit_lifecycle(
                            EvidenceKind::Decision,
                            decision.code(),
                            Some(outcome),
                            LifecycleEvidence {
                                phase: LifecyclePhase::Recovered,
                                work_state: None,
                                waiting_reason,
                                supervision: None,
                                attempt_outcome: None,
                                recovery: Some(decision.clone()),
                            },
                            Self::lifecycle_entity(Some(work_id), None, None, None),
                        );
                    }
                }
                Err(error) => self.emit_error(LifecyclePhase::Recovered, None, None, *error),
            }
        }
        result
    }
}

#[cfg(test)]
mod tests;
