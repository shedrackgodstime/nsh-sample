//! Plan/session store port (design §3). Mirrors
//! `LifecycleStore`/`LifecycleTx` exactly: snapshot transaction,
//! closure error rolls back and propagates typed, `Err(())`
//! conflict channel on puts mapped to `PlanError::Store` by the
//! planner, no defaults for core semantics.
//!
//! `PlanTx` puts are unchecked upserts (unlike the frozen
//! generation-CAS `replace_work`): they are safe only under the
//! single-writer owner-epoch discipline (§5.1) — exactly one
//! engaged planner writes; adapters need not CAS session/counter
//! puts, and would two writers run, fencing (owner epoch +
//! I4.3′ generations) is the stated guard, not the store port.

use std::sync::Arc;

use crate::lifecycle::{ClosurePolicy, LifecycleError};

use super::types::{
    AttemptLedgerEntry, BootstrapRecording, BootstrapRegistration, BudgetCounters, ClaimSample,
    EndpointDeclaration, FetchIdentity, NoMappingDecl, RegistrationRecord, RestartElection,
    SessionRecord, StampClass, StampRecord, TokenSample, Tombstone, TriggerState, ViolationRecord,
    WaiterId, WaiterRecord, WorksLedgerEntry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    Store,
    NotEngaged,
    PeriodicForbidden,
    EphemeralForbidden,
    ValidityScopeRequired,
    RecoverableForbidden,
    DependenciesForbidden,
    UncertainOutcomeForbidden,
    EvidenceNotRequired,
    ShapeDefinitionMismatch,
    ScopeStringCollision,
    StampSourceNotSampleable,
    EntitlementSurfaceUnavailable,
    BootstrapSpineFilterUnavailable,
    ScopeTransferUnsupported,
    RuntimeSuspended,
    GraphCycle,
    BudgetInvalid,
    DuplicateRegistration,
    NotFound,
    BootstrapAlreadyStarted,
    BootstrapInFlight,
    AlreadyRecorded,
    ScopeClosing,
    ExecutorUnconfigured,
    /// Deviation from the §3 list: §5.1 step 1 requires the frozen
    /// `UnknownDefinition` failure to surface typed via
    /// `PlanError::from`, which needs a home variant; added here
    /// rather than lossily mapping it onto `NotFound`/`Store`.
    UnknownDefinition,
    BootstrapEvidenceRequired,
    EntitlementRevoked,
    /// Owner-epoch fence (I10.3′): this planner's engaged epoch
    /// is no longer the store epoch (a second planner engaged);
    /// every plan write is refused typed, never silently applied.
    OwnerEpochFenced,
    /// Supersede could not await the predecessor's finish
    /// within the lease bound (I6.3′).
    SupersedePending,
}

impl PlanError {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(self) -> &'static str {
        match self {
            PlanError::Store => "store",
            PlanError::NotEngaged => "not_engaged",
            PlanError::PeriodicForbidden => "periodic_forbidden",
            PlanError::EphemeralForbidden => "ephemeral_forbidden",
            PlanError::ValidityScopeRequired => "validity_scope_required",
            PlanError::RecoverableForbidden => "recoverable_forbidden",
            PlanError::DependenciesForbidden => "dependencies_forbidden",
            PlanError::UncertainOutcomeForbidden => "uncertain_outcome_forbidden",
            PlanError::EvidenceNotRequired => "evidence_not_required",
            PlanError::ShapeDefinitionMismatch => "shape_definition_mismatch",
            PlanError::ScopeStringCollision => "scope_string_collision",
            PlanError::StampSourceNotSampleable => "stamp_source_not_sampleable",
            PlanError::EntitlementSurfaceUnavailable => "entitlement_surface_unavailable",
            PlanError::BootstrapSpineFilterUnavailable => "bootstrap_spine_filter_unavailable",
            PlanError::ScopeTransferUnsupported => "scope_transfer_unsupported",
            PlanError::RuntimeSuspended => "runtime_suspended",
            PlanError::GraphCycle => "graph_cycle",
            PlanError::BudgetInvalid => "budget_invalid",
            PlanError::DuplicateRegistration => "duplicate_registration",
            PlanError::NotFound => "not_found",
            PlanError::BootstrapAlreadyStarted => "bootstrap_already_started",
            PlanError::BootstrapInFlight => "bootstrap_in_flight",
            PlanError::AlreadyRecorded => "already_recorded",
            PlanError::ScopeClosing => "scope_closing",
            PlanError::ExecutorUnconfigured => "executor_unconfigured",
            PlanError::UnknownDefinition => "unknown_definition",
            PlanError::BootstrapEvidenceRequired => "bootstrap_evidence_required",
            PlanError::EntitlementRevoked => "entitlement_revoked",
            PlanError::OwnerEpochFenced => "owner_epoch_fenced",
            PlanError::SupersedePending => "supersede_pending",
        }
    }
}

/// The `Err(())` conflict channel on puts maps to
/// `PlanError::Store` (§3), so planner code can propagate put
/// failures with `?` inside a plan transaction.
impl From<()> for PlanError {
    fn from(_: ()) -> Self {
        PlanError::Store
    }
}

/// Typed map from the frozen lifecycle error (§6 table).
/// Claim/finish-time classification goes through `AdmissionDenial`
/// in the planner (WP3); this conversion serves the
/// engage/register paths, where the remaining variants do not
/// arise — they map to `Store` there rather than inventing a
/// second taxonomy.
impl From<LifecycleError> for PlanError {
    fn from(err: LifecycleError) -> Self {
        match err {
            LifecycleError::Store => PlanError::Store,
            LifecycleError::DuplicateWorkId => PlanError::DuplicateRegistration,
            LifecycleError::NotFound => PlanError::NotFound,
            LifecycleError::ScopeClosing => PlanError::ScopeClosing,
            LifecycleError::UnknownDefinition => PlanError::UnknownDefinition,
            LifecycleError::InvalidTransition => PlanError::RuntimeSuspended,
            LifecycleError::NotEligible(_)
            | LifecycleError::ClaimConflict
            | LifecycleError::StaleExecutor
            | LifecycleError::StaleGeneration
            | LifecycleError::StaleValidity
            | LifecycleError::OutcomeAlreadyRecorded
            | LifecycleError::Delegated
            | LifecycleError::DelegatedOutcomeConflict
            | LifecycleError::StaleData => PlanError::Store,
        }
    }
}

pub trait PlanTx {
    // registrations + graph (I10.1′)
    fn registrations(&self) -> Vec<RegistrationRecord>;
    fn bootstrap_registrations(&self) -> Vec<BootstrapRegistration>;
    /// Planner graph edges derived from durable registrations
    /// (the port carries no edge putter; adapters derive).
    fn graph_edges(&self) -> Vec<(FetchIdentity, FetchIdentity)>;
    fn put_registration(&mut self, r: &RegistrationRecord) -> Result<(), ()>;
    fn put_bootstrap_registration(&mut self, r: &BootstrapRegistration) -> Result<(), ()>;
    // triggers + TTLs + latch (I5.3′)
    fn trigger_states(&self) -> Vec<TriggerState>;
    fn put_trigger_state(&mut self, s: &TriggerState) -> Result<(), ()>;
    // budgets / counters (I3.1′, I9.1′, I10.2′ step 4)
    fn counters(&self) -> BudgetCounters;
    fn put_counters(&mut self, c: &BudgetCounters) -> Result<(), ()>;
    fn endpoint_declaration(&self) -> Option<EndpointDeclaration>;
    fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()>;
    /// §9/C11, durable per class.
    fn restart_elections(&self) -> Vec<(StampClass, RestartElection)>;
    fn put_restart_election(&mut self, class: StampClass, e: RestartElection) -> Result<(), ()>;
    /// §14/C15.
    fn scope_close_policies(&self) -> Vec<(String, ClosurePolicy)>;
    fn put_scope_close_policy(&mut self, scope: &str, p: ClosurePolicy) -> Result<(), ()>;
    // sessions + manifests + progress (I4.1′/I4.2′)
    fn sessions(&self) -> Vec<SessionRecord>;
    fn put_session(&mut self, s: &SessionRecord) -> Result<(), ()>;
    // tombstones (I8.2′)
    fn tombstones(&self) -> Vec<Tombstone>;
    fn put_tombstone(&mut self, t: &Tombstone) -> Result<(), ()>;
    // waiters, per durability table (I6.2′)
    fn waiters(&self) -> Vec<WaiterRecord>;
    fn put_waiter(&mut self, w: &WaiterRecord) -> Result<(), ()>;
    fn remove_waiter(&mut self, id: &WaiterId) -> Result<(), ()>;
    // works-per-episode + attempt-id ledgers (I9.1′)
    fn works_ledger(&self) -> Vec<WorksLedgerEntry>;
    fn put_works_ledger(&mut self, e: &WorksLedgerEntry) -> Result<(), ()>;
    // clocks (I5.2′′): epoch id, last virtual, per-stamp records
    fn clock_epoch_id(&self) -> Option<String>;
    fn put_clock_epoch_id(&mut self, id: &str) -> Result<(), ()>;
    fn last_virtual_ms(&self) -> i64;
    fn put_last_virtual_ms(&mut self, v: i64) -> Result<(), ()>;
    fn stamp_records(&self) -> Vec<StampRecord>;
    fn put_stamp_record(&mut self, s: &StampRecord) -> Result<(), ()>;
    // claim samples (I1.2′′), recorded generations (I4.3′),
    // no-mapping declarations (I4.2′), violations (I1.1′),
    // (b) recordings (I7.1′), planner-token samples (I1.1′)
    fn claim_samples(&self) -> Vec<ClaimSample>;
    fn put_claim_sample(&mut self, s: &ClaimSample) -> Result<(), ()>;
    fn no_mapping_declarations(&self) -> Vec<NoMappingDecl>;
    fn put_no_mapping(&mut self, d: &NoMappingDecl) -> Result<(), ()>;
    fn violations(&self) -> Vec<ViolationRecord>;
    fn put_violation(&mut self, v: &ViolationRecord) -> Result<(), ()>;
    fn bootstrap_recordings(&self) -> Vec<BootstrapRecording>;
    fn put_bootstrap_recording(&mut self, r: &BootstrapRecording) -> Result<(), ()>;
    fn token_samples(&self) -> Vec<TokenSample>;
    fn put_token_sample(&mut self, s: &TokenSample) -> Result<(), ()>;
    fn attempt_ledger(&self) -> Vec<AttemptLedgerEntry>;
    fn put_attempt_ledger(&mut self, e: &AttemptLedgerEntry) -> Result<(), ()>;
    /// §5.1: claimed in engage's first tx; mints and returns the
    /// next owner epoch.
    fn claim_owner_epoch(&mut self) -> Result<u64, ()>;
    /// Durable owner epoch currently in force (0 = never
    /// claimed). Adapters with a durable epoch override; the
    /// epoch-fence wrapper reads it inside the writing tx.
    fn owner_epoch(&self) -> u64 {
        0
    }
    /// Tombstone discharge removal (I8.2′ step (0)): a
    /// discharged tombstone is removed so reconciliation does
    /// not re-fire per turn.
    fn remove_tombstone(&mut self, _key: &super::types::TombstoneKey) -> Result<(), ()> {
        Err(())
    }
}

/// Owner-epoch fence wrapper (I10.3′): every transaction checks
/// the engaged epoch against the durable store epoch inside the
/// same transaction before the caller's closure runs; a zombie
/// planner (a second planner engaged over the same store) is
/// refused typed `PlanError::OwnerEpochFenced` on every write
/// and read. Epoch 0 (not yet engaged) is unfenced.
pub struct EpochFencedStore<S: PlanStore> {
    inner: Arc<S>,
    expected: Arc<std::sync::atomic::AtomicU64>,
}

impl<S: PlanStore> EpochFencedStore<S> {
    pub fn new(inner: Arc<S>, expected: Arc<std::sync::atomic::AtomicU64>) -> Self {
        EpochFencedStore { inner, expected }
    }
}

impl<S: PlanStore> PlanStore for EpochFencedStore<S> {
    type Tx = S::Tx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>,
    {
        let expected = self.expected.load(std::sync::atomic::Ordering::SeqCst);
        self.inner.transact(|tx| {
            if expected != 0 && tx.owner_epoch() != expected {
                return Err(PlanError::OwnerEpochFenced);
            }
            f(tx)
        })
    }
}

pub trait PlanStore {
    type Tx: PlanTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>;
}
