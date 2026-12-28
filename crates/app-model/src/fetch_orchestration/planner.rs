//! Planner engine (design §5 planner core ordinary path, §6
//! admission execution, §7.1 arms, §7.5 finisher, §9 stamp
//! writes, §13 episodes, §14 cancellation). Work packages:
//! WP3 lands engage steps 1/1a/2/3–5/6/6b/6c/7, turn duties
//! 1–6/12–13, sessionless + session arms, `register()` wiring,
//! admission (strict class order, slot/byte metering, denial
//! taxonomy); WP4 lands the §9 clocks remainder, §13 episode
//! reconciliation, and §14 cancellation incl. (0b) and the
//! C15 `close_scope`/`rotate_scope` wiring; WP5 bulk sessions;
//! WP6 bridge/bootstrap/entitlement wiring; WP8 duties 7–11,
//! delegated shape (§7.3) and the tokio-watch async driver.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::composition::{BootstrapOutcome, ScopeHandle, TransitionError};
use crate::diagnostics::{
    Consistency, DiagnosticsHandle, EntityRef, EvidenceDetail, EvidenceKind, EvidenceRecord,
    FetchEvidence, FetchPhase, InspectionError, InspectionResult, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome,
};
use crate::lifecycle::{
    AttemptOutcome, AttemptRecord, ClosurePolicy, LifecycleCoordinator, LifecycleError,
    LifecycleStore, LifecycleTx, RuntimeState, ScopeLifecycle, WaitingReason, WorkRecord,
    WorkState,
};
use crate::query::ActivationRecord;

use super::admission::{
    AdmissionDenial, RegistrationContext, accrue_buckets, bucket_available, class_has_floor,
    denial_for_claim_error, effective_class, reserved_byte_share, slot_available, spend_bucket,
    validate_budget, validate_registration,
};
use super::blob::BlobTx as _;
use super::clocks::{
    REFILL_RESTART_SHARED_TOKENS, compute_reanchor, mint_epoch_id, refill_remaining_ms,
};
use super::plan_store::{EpochFencedStore, PlanError, PlanStore, PlanTx};
use super::types::{
    ArmContext, ArmRef, AttemptLedgerEntry, BudgetCounters, CancelOutcome, CancelReason,
    ChunkCommit, ClaimSample, EndpointDeclaration, EpisodeKey, EpisodePolicy, EvictOutcome,
    ExecutionShape, ExecutorOutcome, FetchClass, FetchIdentity, FinishSample, FinisherKind,
    LatchStamp, PinnedSet, ProbeOutcome, RegistrationId, RegistrationRecord, RestartElection,
    ScopeIdentity, SessionFinishView, SessionRecord, SessionState, StampClass, StampExpectation,
    TargetId, Tombstone, TombstoneKey, TriggerKind, TriggerSpec, TriggerState, TurnReport,
    ViolationKind, ViolationRecord, WaiterId, WaiterRecord, WorksLedgerEntry,
    deterministic_source_event, deterministic_work_id,
};

use super::{EngagementReport, Planner, PlannerConfig};

// ---------------------------------------------------------------------
// Finisher (§7.5/C1)
// ---------------------------------------------------------------------

/// Finish-time evidence context (§7.5): the durable claim sample,
/// the token-bound activation (if any), the atomic finish sample,
/// the expected stamp (from durable latch / handle currency —
/// never derived from the finish sample itself), and the bulk
/// session alternative view.
pub struct FinishCtx {
    pub claim_sample: ClaimSample,
    pub activation: Option<ActivationRecord>,
    pub finish_sample: FinishSample,
    pub expected_stamp: StampExpectation,
    pub session: Option<SessionFinishView>,
}

pub trait Finisher: Send + Sync {
    /// The named finisher asserts the bool (planner or host, per
    /// registration). M7 records only the asserted bool.
    fn evidence_met(&self, ctx: &FinishCtx) -> bool;
}

/// Default planner finisher (§7.5/C1): pure predicate over
/// conjuncts (1)–(7), plus the bulk alternative — a `Complete`
/// session (set planner-side only when the manifest is fulfilled)
/// is evaluated instead of conjuncts (1),(4)–(7) for bulk arms.
pub struct TokenBoundFinisher;

impl Finisher for TokenBoundFinisher {
    fn evidence_met(&self, ctx: &FinishCtx) -> bool {
        if let Some(session) = &ctx.session {
            return session.state == SessionState::Complete;
        }
        let fs = &ctx.finish_sample;
        let cs = &ctx.claim_sample;
        // (1) there is a token-bound activation record.
        let Some(act) = ctx.activation else {
            return false;
        };
        // (2) Ready|Empty and not refreshing.
        if !fs.status_ready_or_empty || fs.refreshing {
            return false;
        }
        // (3) stamp equality against the durable expectation.
        let stamp_ok = match ctx.expected_stamp {
            StampExpectation::HandleGeneration(g) => fs.scope_generation == g,
            StampExpectation::DeclaredStamp(s) => fs.declared_stamp == Some(s),
        };
        if !stamp_ok {
            return false;
        }
        // (4) activation seq is the sampled seq.
        if act.seq != fs.seq {
            return false;
        }
        // (5) activation not older than the claim sample.
        if act.seq < cs.seq_at_claim {
            return false;
        }
        // (6) activation token still current at the re-check.
        if act.token != fs.current_token {
            return false;
        }
        // (7) activation token differs from the token at claim:
        // excludes predecessor publication (token ≤ claim token,
        // equal when nothing bumped since). This attempt's own
        // load bumps the generation at least once before
        // activation, so its token is strictly greater.
        if act.token == cs.token_at_claim {
            return false;
        }
        true
    }
}

/// Episode exhaustion query result (§13 `can_retry` coupling).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpisodeState {
    RetriesRemain,
    Exhausted,
}

// ---------------------------------------------------------------------
// Planner inner state
// ---------------------------------------------------------------------

/// Bridge typed refusals (§10). `Transition` carries the spine
/// begin/clear failure (design enum omission; begin never runs
/// after a refused advance).
#[derive(Debug)]
pub enum BridgeError {
    CrossKindCollision { string: String },
    FamilyCollision { string: String },
    UnregisteredScope { namespace: String },
    DerivationMismatch { namespace: String },
    AdvanceFailed(LifecycleError),
    Transition(TransitionError),
    Store(PlanError),
}

impl BridgeError {
    pub fn code(&self) -> &'static str {
        match self {
            BridgeError::CrossKindCollision { .. } => "CrossKindCollision",
            BridgeError::FamilyCollision { .. } => "FamilyCollision",
            BridgeError::UnregisteredScope { .. } => "UnregisteredScope",
            BridgeError::DerivationMismatch { .. } => "DerivationMismatch",
            BridgeError::AdvanceFailed(_) => "AdvanceFailed",
            BridgeError::Transition(_) => "Transition",
            BridgeError::Store(_) => "Store",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootstrapRecordOutcome {
    RecordedCompleted,
    RecordedFailed,
    AlreadyRecorded,
}

#[derive(Default)]
pub(crate) struct PlannerState {
    engaged: bool,
    owner_epoch: Option<u64>,
    virtual_now: Option<i64>,
    last_mono: Option<i64>,
    handle: Option<ScopeHandle>,
    bootstrap_window_open: bool,
    /// Bytes committed through the callback this turn (arm bound).
    bytes_this_turn: u64,
    /// Last orphan-scan virtual time (duty 8 cadence).
    last_orphan_scan_virtual_ms: Option<i64>,
    /// WP8 duty cadences (I1.1′). Evidence refusals, (b)
    /// releases, and sessionless metering are durable in
    /// `BudgetCounters`, never in-memory only.
    last_token_poll_virtual_ms: Option<i64>,
    last_anchor_scan_virtual_ms: Option<i64>,
    last_scope_transition_virtual_ms: Option<i64>,
    /// Virtual time of the last local-baseline re-basing epoch
    /// (engage step 6b / scope transitions): `declared_local_
    /// baseline` exemption applies only to polling intervals
    /// containing this epoch (interval-scoped, I1.1′).
    last_local_baseline_epoch_virtual_ms: Option<i64>,
}

/// Redacted planner-state projection (Module 9 §7): engagement,
/// epoch, virtual clock, and turn byte counters from
/// `PlannerState`. No handles, probes, or executor references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchPlannerStateInspection {
    pub engaged: bool,
    pub owner_epoch: Option<u64>,
    pub virtual_now: Option<i64>,
    pub bootstrap_window_open: bool,
    pub bytes_this_turn: u64,
    pub scope_namespace: Option<String>,
    pub scope_generation: Option<u64>,
}

/// Redacted counter projection: slot/byte usage and bucket
/// tokens. Internal mint counters and evidence-refusal markers
/// never project.
#[derive(Clone, Debug, PartialEq)]
pub struct FetchCountersInspection {
    pub slots_in_use: [u32; 4],
    pub byte_spent: [u64; 4],
    pub bucket_tokens: [f64; 4],
    pub reserved_tokens: [u64; 4],
    pub small_fetch_spent_bytes: u64,
    pub small_fetch_window_start_virtual_ms: i64,
}

impl FetchCountersInspection {
    fn project(counters: &BudgetCounters) -> Self {
        FetchCountersInspection {
            slots_in_use: counters.slots_in_use,
            byte_spent: counters.byte_spent,
            bucket_tokens: counters.bucket_tokens,
            reserved_tokens: counters.reserved_tokens,
            small_fetch_spent_bytes: counters.small_fetch_spent_bytes,
            small_fetch_window_start_virtual_ms: counters.small_fetch_window_start_virtual_ms,
        }
    }
}

/// Redacted registration projection: identity, graph, triggers,
/// episode policy, and counters lookup. Entitlement bindings
/// are authority material and never project; the full
/// `WorkDefinition` is represented by id+version only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRegistrationInspection {
    pub registration_id: String,
    pub identity: FetchIdentity,
    pub definition_id: String,
    pub definition_version: u32,
    pub shape: ExecutionShape,
    pub triggers: Vec<TriggerSpec>,
    pub depends_on: Vec<FetchIdentity>,
    pub episode_nonce: u64,
    pub seq: u64,
    pub declared_class: FetchClass,
    pub stamp_family: Option<String>,
    pub executor_id: Option<String>,
    pub restamp_on_rotate: bool,
    pub finisher: FinisherKind,
    pub episode_policy: EpisodePolicy,
    pub critical_deadline_ms: Option<i64>,
    pub episode_terminal: bool,
    pub episode_plan_count: u64,
}

impl FetchRegistrationInspection {
    fn project(record: RegistrationRecord, counters: &BudgetCounters) -> Self {
        let episode_plan_count = counters
            .episode_plan_count
            .iter()
            .find(|(key, _)| key.identity == record.identity && key.nonce == record.episode_nonce)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        FetchRegistrationInspection {
            registration_id: record.identity.registration_id(record.episode_nonce).0,
            identity: record.identity.clone(),
            definition_id: record.definition.definition_id.clone(),
            definition_version: record.definition.version,
            shape: record.shape,
            triggers: record.triggers.clone(),
            depends_on: record.depends_on.clone(),
            episode_nonce: record.episode_nonce,
            seq: record.seq,
            declared_class: record.declared_class,
            stamp_family: record.stamp_family.clone(),
            executor_id: record.executor_id.clone(),
            restamp_on_rotate: record.restamp_on_rotate,
            finisher: record.finisher,
            episode_policy: record.episode_policy.clone(),
            critical_deadline_ms: record.critical_deadline_ms,
            episode_terminal: record.episode_terminal,
            episode_plan_count,
        }
    }
}

/// Bounded registration+counter snapshot value: the retained
/// window plus the pre-limit total so truncation is measurable.
#[derive(Clone, Debug, PartialEq)]
pub struct FetchPlanInspection {
    pub registrations: Vec<FetchRegistrationInspection>,
    pub total_count: usize,
    pub counters: FetchCountersInspection,
}

pub(crate) struct PlannerInner<S: PlanStore, L: LifecycleStore> {
    pub coordinator: Arc<LifecycleCoordinator<L>>,
    pub plan_store: Arc<S>,
    /// Owner-epoch-fenced view of `plan_store` (I10.3′): every
    /// transaction through this handle checks the engaged
    /// epoch inside the same tx before writing.
    pub fenced_store: Arc<EpochFencedStore<S>>,
    /// Engaged owner epoch (0 = not engaged).
    pub expected_epoch: Arc<AtomicU64>,
    /// Serializes `turn()` (and recording/cancel entries)
    /// against concurrent mutating entries on this instance.
    pub turn_gate: Mutex<()>,
    pub lifecycle_store: Arc<L>,
    pub config: PlannerConfig,
    pub state: Mutex<PlannerState>,
    pub diagnostics: Mutex<Option<DiagnosticsHandle>>,
}

fn lock_state<S: PlanStore, L: LifecycleStore>(
    inner: &PlannerInner<S, L>,
) -> std::sync::MutexGuard<'_, PlannerState> {
    inner.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Build one unstamped fetch evidence draft (the shared handle
/// stamps it at emission, after the turn gate is released).
fn fetch_record(
    registration_id: Option<&str>,
    reason_code: &'static str,
    kind: EvidenceKind,
    outcome: Option<DiagnosticOutcome>,
    evidence: FetchEvidence,
) -> EvidenceRecord {
    let mut record = EvidenceRecord::new(
        DiagnosticModule::Fetch,
        kind,
        reason_code,
        EvidenceDetail::Fetch(evidence),
    )
    .with_entity(EntityRef {
        operation_id: registration_id.map(|id| id.to_string()),
        ..Default::default()
    });
    if let Some(outcome) = outcome {
        record = record.with_outcome(outcome);
    }
    record
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    fn diagnostic_handle(&self) -> Option<DiagnosticsHandle> {
        self.diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn diagnostic_enabled(&self) -> bool {
        self.diagnostic_handle()
            .is_some_and(|handle| handle.enabled_for(Level::Light))
    }

    fn emit_record(&self, record: EvidenceRecord) {
        if let Some(handle) = self.diagnostic_handle() {
            if handle.enabled_for(Level::Light) {
                handle.record(record);
            }
        }
    }

    fn emit_fetch_error(&self, phase: FetchPhase, registration_id: Option<&str>, error: PlanError) {
        if !self.diagnostic_enabled() {
            return;
        }
        let (kind, outcome) = match error {
            PlanError::Store => (EvidenceKind::Outcome, DiagnosticOutcome::Failed),
            _ => (EvidenceKind::GateRejected, DiagnosticOutcome::Rejected),
        };
        self.emit_record(fetch_record(
            registration_id,
            error.code(),
            kind,
            Some(outcome),
            FetchEvidence::new(phase),
        ));
    }
}

/// Backoff growth (§2): `min(initial × 2^(consumed−1),
/// backoff_max_ms)` using the durable episode count; the first
/// failure uses `backoff_initial_ms`.
pub(crate) fn grown_backoff(policy: &EpisodePolicy, consumed: u64) -> i64 {
    if consumed == 0 || policy.backoff_initial_ms <= 0 {
        return policy.backoff_initial_ms.max(0);
    }
    let shift = (consumed - 1).min(30) as u32;
    let scaled = (policy.backoff_initial_ms as i128)
        .saturating_mul(1i128 << shift)
        .min(policy.backoff_max_ms.max(0) as i128);
    scaled.max(0) as i64
}

fn is_terminal_work(state: WorkState) -> bool {
    matches!(
        state,
        WorkState::ResolvedCompleted
            | WorkState::ResolvedFailed
            | WorkState::ResolvedCancelled
            | WorkState::ResolvedSuperseded
    )
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    // -- store read helpers (never nested inside a plan tx) --

    pub(crate) fn attempts(&self) -> Vec<AttemptRecord> {
        self.lifecycle_store
            .transact(|tx| Ok(tx.attempts()))
            .unwrap_or_default()
    }

    pub(crate) fn works(&self) -> Vec<WorkRecord> {
        self.lifecycle_store
            .transact(|tx| Ok(tx.works()))
            .unwrap_or_default()
    }

    pub(crate) fn registrations(&self) -> Vec<RegistrationRecord> {
        self.fenced_store
            .transact(|tx| Ok(tx.registrations()))
            .unwrap_or_default()
    }

    pub(crate) fn sessions(&self) -> Vec<SessionRecord> {
        self.fenced_store
            .transact(|tx| Ok(tx.sessions()))
            .unwrap_or_default()
    }

    pub(crate) fn is_engaged(&self) -> bool {
        lock_state(self).engaged
    }

    fn work_of(&self, work_id: &str) -> Option<WorkRecord> {
        self.coordinator.work_full(work_id).ok().flatten()
    }

    // -- virtual clock (§9 subset in WP3; re-anchor in WP4) --

    /// Advance the virtual clock 1:1 with the monotonic source
    /// from the current virtual value (in-memory only:
    /// `last_virtual_ms` persistence is folded into the
    /// re-anchor transaction at engage and the turn-end write,
    /// §9/I5.2′′ — never a standalone pre-persist here, and a
    /// backward monotonic step never lowers `last_mono`, so a
    /// later forward step cannot double-count). Must not be
    /// called inside a plan-store transaction.
    pub(crate) fn advance_virtual(&self) -> i64 {
        let mono = self.config.clock.monotonic_ms();
        let (prev_now, prev_mono) = {
            let st = lock_state(self);
            (st.virtual_now, st.last_mono)
        };
        let now = match (prev_now, prev_mono) {
            (Some(n), Some(m)) => n.saturating_add((mono - m).max(0)),
            (Some(n), None) => n,
            _ => {
                // No in-memory value: continue the durable scale
                // when an epoch exists, else the declared origin.
                let (epoch, last) = self
                    .plan_store
                    .transact(|tx| Ok((tx.clock_epoch_id(), tx.last_virtual_ms())))
                    .unwrap_or((None, 0));
                if epoch.is_some() {
                    // Re-anchoring sets the in-memory value at
                    // engage; a bare advance before engage falls
                    // back to the durable floor.
                    last
                } else {
                    self.config.clock_decl.initial_virtual_origin_ms
                }
            }
        };
        {
            let mut st = lock_state(self);
            st.virtual_now = Some(now);
            st.last_mono = Some(prev_mono.map(|m| m.max(mono)).unwrap_or(mono));
        }
        now
    }

    /// Election in force for a stamp class: persisted election
    /// wins; else the engagement declaration; else Restart
    /// (conservative default, §9(ii)).
    pub(crate) fn election_for(&self, class: StampClass) -> RestartElection {
        let persisted = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .restart_elections()
                    .into_iter()
                    .find(|(c, _)| *c == class)
                    .map(|(_, e)| e))
            })
            .unwrap_or_default();
        if let Some(e) = persisted {
            return e;
        }
        self.config
            .clock_decl
            .election(class)
            .unwrap_or(RestartElection::Restart)
    }

    /// Write a stamp record inside the caller's transaction,
    /// atomically with the stamp it describes (§9/I5.2′′).
    /// `election` is resolved by the caller before the tx opens.
    fn put_stamp(
        tx: &mut dyn PlanTx,
        class: StampClass,
        id: String,
        virtual_ms: i64,
        wall_ms: i64,
        remaining_ms: i64,
        election: RestartElection,
        bucket_snapshot: Option<super::types::BucketParams>,
    ) -> Result<(), PlanError> {
        tx.put_stamp_record(&super::types::StampRecord {
            class,
            id,
            virtual_ms,
            wall_ms,
            remaining_ms,
            election,
            bucket_snapshot,
        })
        .map_err(|_| PlanError::Store)
    }

    // -- registration / episode lookups --

    pub(crate) fn resolve_registration(
        regs: &[RegistrationRecord],
        reg_id: &RegistrationId,
    ) -> Option<RegistrationRecord> {
        regs.iter()
            .find(|r| r.identity.registration_id(r.episode_nonce).0 == reg_id.0)
            .cloned()
    }

    fn find_registration_for_episode(
        regs: &[RegistrationRecord],
        episode: &EpisodeKey,
    ) -> Option<RegistrationRecord> {
        regs.iter()
            .find(|r| r.identity == episode.identity && r.episode_nonce == episode.nonce)
            .cloned()
    }

    /// Effective class of a registration from durable waiters.
    fn effective_class_of(tx: &dyn PlanTx, reg: &RegistrationRecord) -> FetchClass {
        let waiter_classes: Vec<FetchClass> = tx
            .waiters()
            .iter()
            .filter(|w| w.identity == reg.identity)
            .map(|w| w.class)
            .collect();
        effective_class(reg.declared_class, &waiter_classes)
    }

    fn effective_class_for_identity(
        tx: &dyn PlanTx,
        identity: &FetchIdentity,
        declared: FetchClass,
    ) -> FetchClass {
        let waiter_classes: Vec<FetchClass> = tx
            .waiters()
            .iter()
            .filter(|w| w.identity == *identity)
            .map(|w| w.class)
            .collect();
        effective_class(declared, &waiter_classes)
    }

    fn episode_counts(counters: &super::types::BudgetCounters, episode: &EpisodeKey) -> (u64, u64) {
        let plan = counters
            .episode_plan_count
            .iter()
            .find(|(k, _)| k == episode)
            .map(|(_, v)| *v)
            .unwrap_or(0);
        let b = counters
            .episode_b_count
            .iter()
            .find(|(k, _)| k == episode)
            .map(|(_, v)| *v)
            .unwrap_or(0);
        (plan, b)
    }

    fn set_episode_count(
        counters: &mut super::types::BudgetCounters,
        episode: &EpisodeKey,
        plan: u64,
    ) {
        if let Some(slot) = counters
            .episode_plan_count
            .iter_mut()
            .find(|(k, _)| k == episode)
        {
            slot.1 = plan;
        } else {
            counters.episode_plan_count.push((episode.clone(), plan));
        }
    }

    fn episode_exhausted(
        counters: &super::types::BudgetCounters,
        reg: &RegistrationRecord,
    ) -> bool {
        let ceiling = reg.episode_policy.max_attempts;
        if ceiling == 0 {
            return false; // 0 encodes "no ceiling recorded"
        }
        let episode = EpisodeKey {
            identity: reg.identity.clone(),
            nonce: reg.episode_nonce,
        };
        let (plan, b) = Self::episode_counts(counters, &episode);
        plan.saturating_add(b) >= u64::from(ceiling)
    }

    // -- exactly-once outcome recording (§13 limbs) --

    /// Record one attempt's outcome exactly once via the attempt
    /// ledger `consumed` flag: slot release always; episode
    /// count +1 only for failure limbs (b)/(c). Returns true iff
    /// this call performed the recording.
    pub(crate) fn record_attempt_outcome(
        &self,
        attempt_id: &str,
        work_id: &str,
        count_failure: bool,
    ) -> bool {
        let recorded = self
            .fenced_store
            .transact(|tx| {
                let ledger = tx.attempt_ledger();
                if ledger
                    .iter()
                    .any(|e| e.attempt_id == attempt_id && e.consumed)
                {
                    return Ok(false);
                }
                let mut counters = tx.counters();
                let episode = tx
                    .works_ledger()
                    .iter()
                    .find(|e| e.work_id == work_id)
                    .map(|e| e.episode.clone());
                if let Some(episode) = &episode {
                    if count_failure {
                        let (plan, _) = Self::episode_counts(&counters, episode);
                        Self::set_episode_count(&mut counters, &episode, plan + 1);
                    }
                    let regs = tx.registrations();
                    if let Some(reg) = Self::find_registration_for_episode(&regs, episode) {
                        // Release into the class charged at
                        // claim (durable ClaimSample), never the
                        // possibly-reclassified effective class.
                        let charged = tx
                            .claim_samples()
                            .iter()
                            .find(|s| s.attempt_id == attempt_id)
                            .map(|s| s.charged_class);
                        let class = charged.unwrap_or_else(|| Self::effective_class_of(tx, &reg));
                        let idx = class.index();
                        counters.slots_in_use[idx] = counters.slots_in_use[idx].saturating_sub(1);
                    }
                }
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                tx.put_attempt_ledger(&AttemptLedgerEntry {
                    attempt_id: attempt_id.to_string(),
                    work_id: work_id.to_string(),
                    consumed: true,
                })
                .map_err(|_| PlanError::Store)?;
                Ok(true)
            })
            .unwrap_or(false);
        if recorded {
            self.maybe_terminalize_episode_for_work(work_id);
        }
        recorded
    }

    /// Roll back interim session progress for an expired arm
    /// (expiry window, §7.1/§6): charges already made stay
    /// charged; committed bytes of a non-Complete session are
    /// rolled back for re-purge. A Complete session keeps its
    /// progress (lost-finish re-drive, §5.1 step 7).
    pub(crate) fn rollback_session_progress_for_work(&self, work_id: &str) {
        let episode = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .works_ledger()
                    .iter()
                    .find(|e| e.work_id == work_id)
                    .map(|e| e.episode.clone()))
            })
            .ok()
            .flatten();
        let Some(episode) = episode else { return };
        let _ = self.fenced_store.transact(|tx| {
            let sessions = tx.sessions();
            for session in sessions.iter().filter(|s| s.identity == episode.identity) {
                if session.state != SessionState::Complete {
                    let mut next = session.clone();
                    next.committed_chunks.clear();
                    next.committed_bytes = 0;
                    tx.put_session(&next).map_err(|_| PlanError::Store)?;
                }
            }
            Ok::<(), PlanError>(())
        });
    }

    /// Exhaustion terminalizes the planner episode (§13): mark
    /// `episode_terminal` and cancel the M7 work when no live
    /// attempt remains. Never resurrects an exhausted episode.
    pub(crate) fn maybe_terminalize_episode_for_work(&self, work_id: &str) {
        let episode = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .works_ledger()
                    .iter()
                    .find(|e| e.work_id == work_id)
                    .map(|e| e.episode.clone()))
            })
            .ok()
            .flatten();
        let Some(episode) = episode else { return };
        let (reg, exhausted) = {
            let regs = self.registrations();
            let Some(reg) = Self::find_registration_for_episode(&regs, &episode) else {
                return;
            };
            let counters = self
                .fenced_store
                .transact(|tx| Ok(tx.counters()))
                .unwrap_or_default();
            let exhausted = Self::episode_exhausted(&counters, &reg);
            (reg, exhausted)
        };
        if !exhausted || reg.episode_terminal {
            return;
        }
        let _ = self.fenced_store.transact(|tx| {
            let mut next = reg.clone();
            next.episode_terminal = true;
            tx.put_registration(&next).map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        });
        let has_live = self
            .attempts()
            .iter()
            .any(|a| a.work_id == work_id && a.outcome.is_none());
        if !has_live {
            let _ = self.coordinator.cancel_work(work_id);
        }
    }

    /// Diff helper (§5.3): attempts transitioning `None →
    /// Interrupted` between snapshots.
    fn newly_interrupted(before: &[AttemptRecord], after: &[AttemptRecord]) -> Vec<AttemptRecord> {
        let before_map: HashMap<&str, Option<AttemptOutcome>> = before
            .iter()
            .map(|a| (a.attempt_id.as_str(), a.outcome))
            .collect();
        after
            .iter()
            .filter(|a| {
                a.outcome == Some(AttemptOutcome::Interrupted)
                    && before_map
                        .get(a.attempt_id.as_str())
                        .copied()
                        .flatten()
                        .is_none()
                    && before_map.contains_key(a.attempt_id.as_str())
            })
            .cloned()
            .collect()
    }

    /// Record every newly-interrupted attempt in a diff exactly
    /// once (consumption + slot release + expiry-window
    /// rollback). Returns the number recorded.
    fn record_interrupted_diff(&self, before: &[AttemptRecord], after: &[AttemptRecord]) -> usize {
        let mut n = 0;
        for attempt in Self::newly_interrupted(before, after) {
            if self.record_attempt_outcome(&attempt.attempt_id, &attempt.work_id, true) {
                self.rollback_session_progress_for_work(&attempt.work_id);
                n += 1;
            }
        }
        n
    }

    fn record_violation(&self, kind: ViolationKind, identity: Option<FetchIdentity>, detail: &str) {
        let now = lock_state(self).virtual_now.unwrap_or(0);
        let _ = self.fenced_store.transact(|tx| {
            tx.put_violation(&ViolationRecord {
                kind,
                identity,
                detail: detail.to_string(),
                recorded_at_virtual_ms: now,
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        });
    }
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    /// Entry epoch check (I10.3′): a zombie planner whose
    /// engaged epoch is no longer the store epoch is refused
    /// typed before any write. The fenced store re-checks the
    /// same condition inside every transaction.
    pub(crate) fn ensure_epoch_current(&self) -> Result<(), PlanError> {
        let expected = self.expected_epoch.load(Ordering::SeqCst);
        if expected == 0 {
            return Ok(());
        }
        let current = self
            .fenced_store
            .transact(|tx| Ok(tx.owner_epoch()))
            .unwrap_or(0);
        if current != expected {
            return Err(PlanError::OwnerEpochFenced);
        }
        Ok(())
    }

    fn turn_gate_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.turn_gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Bootstrap window state: in-memory mirror or durable
    /// counters (either source open ⇒ open).
    pub(crate) fn bootstrap_window_is_open(&self) -> bool {
        if lock_state(self).bootstrap_window_open {
            return true;
        }
        self.fenced_store
            .transact(|tx| Ok(tx.counters().bootstrap_window_open))
            .unwrap_or(false)
    }

    fn evidence_key(identity: &FetchIdentity) -> String {
        format!(
            "{}|{}|{}",
            identity.validity_scope(),
            identity.data_key,
            identity.freshness.0
        )
    }

    fn evidence_is_refused(&self, key: &str) -> bool {
        self.fenced_store
            .transact(|tx| Ok(tx.counters().evidence_refused.iter().any(|k| k == key)))
            .unwrap_or(false)
    }

    fn evidence_refuse(&self, key: &str) {
        let _ = self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            if !counters.evidence_refused.iter().any(|k| k == key) {
                counters.evidence_refused.push(key.to_string());
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        });
    }

    /// Clear a durable evidence refusal: called only at an
    /// evidence-success finish (a planner activation superseded
    /// the foreign bump), never at claim (I1.1′).
    fn evidence_clear(&self, key: &str) {
        let _ = self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            let before = counters.evidence_refused.len();
            counters.evidence_refused.retain(|k| k != key);
            if counters.evidence_refused.len() != before {
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        });
    }

    /// Blob-store transaction through the dyn surface (§4);
    /// no blob store wired ⇒ no-op (sessionless wiring).
    fn blob_apply(
        &self,
        f: &dyn Fn(&mut dyn super::blob::BlobTx) -> Result<(), PlanError>,
    ) -> Result<(), PlanError> {
        match &self.config.blob_store {
            Some(blob) => blob.transact_dyn(f),
            None => Ok(()),
        }
    }

    fn mark_episode_terminal(&self, reg: &RegistrationRecord) {
        if reg.episode_terminal {
            return;
        }
        let _ = self.fenced_store.transact(|tx| {
            let mut next = reg.clone();
            next.episode_terminal = true;
            tx.put_registration(&next).map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        });
    }

    /// Persist `last_virtual_ms` (I5.2′′ floor): folded into
    /// the re-anchor tx at engage and at turn end — never a
    /// standalone pre-persist, errors propagated typed.
    fn persist_virtual_now(&self, now: i64) -> Result<(), PlanError> {
        self.fenced_store
            .transact(|tx| tx.put_last_virtual_ms(now).map_err(|_| PlanError::Store))
    }
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    // -- §5.1 engage --

    /// Steps 1a (open_scope), 1 (verbatim re-registration),
    /// 2 (recover + consumption diff, RuntimeSuspended refusal),
    /// 3 (0b tombstone discharge), 4 (0a clock re-anchoring),
    /// 5 (expiry pass), 6 (slot recompute + episode
    /// reconciliation), 6b (token re-baseline), 6c (waiter
    /// recovery disposition). Claims never occur here (§5.1).
    pub(crate) fn engage_inner(
        &self,
        handle: Option<&ScopeHandle>,
    ) -> Result<EngagementReport, PlanError> {
        // Owner epoch claimed in engage's first transaction (§3).
        let owner_epoch = self
            .plan_store
            .transact(|tx| tx.claim_owner_epoch().map_err(|_| PlanError::Store))?;
        self.expected_epoch.store(owner_epoch, Ordering::SeqCst);
        {
            let mut st = lock_state(self);
            st.owner_epoch = Some(owner_epoch);
            st.handle = handle.cloned();
            // Restore durable bootstrap-window state (I7.1′′).
            let window_open = self
                .fenced_store
                .transact(|tx| Ok(tx.counters().bootstrap_window_open))
                .unwrap_or(false);
            st.bootstrap_window_open = window_open;
        }

        let regs_before = self.registrations();

        // 1a. open_scope pass (§1/C4): Active ⇒ no-op; Closing ⇒
        // open_scope; Closed ⇒ typed ScopeClosing, never reopen
        // (reopen would bump validity generation and orphan
        // deduped works).
        let mut scopes: Vec<String> = Vec::new();
        for reg in &regs_before {
            let scope = reg.identity.validity_scope().to_string();
            if !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
        for scope in &scopes {
            let lifecycle = self
                .lifecycle_store
                .transact(|tx| Ok(tx.scope_lifecycle(scope)))
                .map_err(PlanError::from)?;
            match lifecycle {
                ScopeLifecycle::Active => {}
                ScopeLifecycle::Closing => {
                    self.coordinator
                        .open_scope(scope)
                        .map_err(PlanError::from)?;
                }
                ScopeLifecycle::Closed => return Err(PlanError::ScopeClosing),
            }
        }

        // 1. Reload + verbatim re-registration (ordinary only;
        // (b) registrations are not M7 works, §11/WP6).
        let mut reregistered = 0usize;
        for reg in &regs_before {
            if reg.shape == super::types::ExecutionShape::Delegated {
                continue;
            }
            let mut def = reg.definition.clone();
            // Backoff snapshot growth (§2) from the durable count.
            let counters = self
                .fenced_store
                .transact(|tx| Ok(tx.counters()))
                .unwrap_or_default();
            let episode = EpisodeKey {
                identity: reg.identity.clone(),
                nonce: reg.episode_nonce,
            };
            let (plan, b) = Self::episode_counts(&counters, &episode);
            def.retry_delay_ms = grown_backoff(&reg.episode_policy, plan.saturating_add(b));
            self.coordinator.register_definition(def);
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            let registration = self
                .coordinator
                .register_work(
                    &reg.definition.definition_id,
                    &work_id,
                    Some(deterministic_source_event(&reg.identity, reg.episode_nonce)),
                    &work_id,
                    None,
                    reg.identity.validity_scope(),
                    Some(reg.identity.validity_scope().to_string()),
                )
                .map_err(PlanError::from)?;
            reregistered += 1;
            if !registration.created {
                if let Some(work) = self.work_of(&work_id) {
                    if is_terminal_work(work.state) && !reg.episode_terminal {
                        // Same plan transaction that observes
                        // created=false for a terminal work (§2/C4).
                        let _ = self.fenced_store.transact(|tx| {
                            let mut next = reg.clone();
                            next.episode_terminal = true;
                            tx.put_registration(&next).map_err(|_| PlanError::Store)?;
                            Ok::<(), PlanError>(())
                        });
                    }
                }
            }
        }

        // 2. recover() with before/after attempts diff; refused
        // while Suspended|Terminated ⇒ RuntimeSuspended before
        // steps 3–7 (no partial discharge across a suspended boot).
        let before = self.attempts();
        match self.coordinator.recover() {
            Ok(_) => {}
            Err(LifecycleError::InvalidTransition)
                if matches!(
                    self.coordinator.runtime_state(),
                    RuntimeState::Suspended | RuntimeState::Terminated
                ) =>
            {
                return Err(PlanError::RuntimeSuspended);
            }
            Err(e) => return Err(PlanError::from(e)),
        }
        let after = self.attempts();
        let interrupted_consumed = self.record_interrupted_diff(&before, &after);

        // 3. (0b) tombstone discharge — immediately after
        // recover(), before clock work, before bootstrap().
        let now_pre = self.advance_virtual();
        let tombstones_discharged = self.reconcile_tombstones(now_pre)?;

        // 4. (0a) clock re-anchoring (§9, WP4): one plan tx.
        let now0 = self.reanchor_clocks()?;

        // 5. (1) expiry pass at the re-anchored virtual now.
        let before = self.attempts();
        self.coordinator
            .expire_claims(now0)
            .map_err(PlanError::from)?;
        let after = self.attempts();
        self.record_interrupted_diff(&before, &after);

        // 6. Slot recompute (C3) then (§13) episode reconciliation.
        let slots_recomputed = self.recompute_slots_and_reconcile_episodes(now0)?;

        // 6b. Token re-baseline: every registered query's
        // TokenSample is reset to its current token at boot
        // (scoped resets / local-baseline epochs inside
        // host-called begin_scope/bootstrap are expected bumps).
        self.rebaseline_tokens(now0)?;

        // 6c. Waiter-set recovery disposition (§2/C4).
        self.waiter_recovery_disposition(now0)?;

        {
            let mut st = lock_state(self);
            st.engaged = true;
        }
        Ok(EngagementReport {
            reregistered,
            tombstones_discharged,
            interrupted_consumed,
            slots_recomputed,
        })
    }

    /// §9 re-anchoring transaction (step 0a): per-stamp
    /// re-anchor/restart + new epoch id, atomically. Returns
    /// `virtual_now₀` and installs it as the in-memory now.
    fn reanchor_clocks(&self) -> Result<i64, PlanError> {
        let wall_now = self.config.clock.wall_ms();
        let mono_now = self.config.clock.monotonic_ms();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        // One plan transaction: read stamps/elections/floor/
        // epoch, compute the re-anchor, mint the next epoch id
        // from the in-tx epoch, and persist everything —
        // concurrent engages cannot mint colliding counters.
        let now0 = self.fenced_store.transact(|tx| {
            let stamps = tx.stamp_records();
            let persisted_elections = tx.restart_elections();
            let floor = tx.last_virtual_ms();
            let existing_epoch = tx.clock_epoch_id();
            let mut elections: Vec<(StampClass, RestartElection)> = Vec::new();
            for class in [StampClass::TriggerTtl, StampClass::Refill] {
                let e = persisted_elections
                    .iter()
                    .find(|(c, _)| *c == class)
                    .map(|(_, e)| *e)
                    .or_else(|| self.config.clock_decl.election(class))
                    .unwrap_or(RestartElection::Restart);
                elections.push((class, e));
            }
            let floor_arg = if existing_epoch.is_none() {
                None
            } else {
                Some(floor)
            };
            let outcome = compute_reanchor(
                &stamps,
                &elections,
                floor_arg,
                wall_now,
                self.config.clock_decl.initial_virtual_origin_ms,
            );
            let now0 = outcome.now0;
            // Persist declared elections at first engagement
            // (immutable thereafter for outstanding stamps).
            for (class, election) in &self.config.clock_decl.elections {
                if !tx.restart_elections().iter().any(|(c, _)| c == class) {
                    tx.put_restart_election(*class, *election)
                        .map_err(|_| PlanError::Store)?;
                }
            }
            // Restart (ii) TriggerTtl: TTLs expire at engagement
            // (fail-closed, no fresh TTL; latch not consumed).
            if outcome.restarted_classes.contains(&StampClass::TriggerTtl) {
                let states = tx.trigger_states();
                for state in &states {
                    if state.ttl_expires_virtual_ms.is_some() && !state.consumed {
                        let mut next = state.clone();
                        next.consumed = true;
                        next.ttl_expires_virtual_ms = None;
                        tx.put_trigger_state(&next).map_err(|_| PlanError::Store)?;
                    }
                }
            }
            // Restart (ii) Refill: timestamps reset to engagement
            // time with the bucket at its declared restart state
            // (the §9 conservative default, explicit in
            // `clocks::REFILL_RESTART_SHARED_TOKENS`: shared
            // buckets empty; reserved byte-share sub-buckets
            // restored to their declared full share).
            if outcome.restarted_classes.contains(&StampClass::Refill) {
                let mut counters = tx.counters();
                counters.bucket_tokens = [REFILL_RESTART_SHARED_TOKENS; 4];
                counters.bucket_last_credit_virtual_ms = [now0; 4];
                for class in [
                    FetchClass::Critical,
                    FetchClass::Foreground,
                    FetchClass::Background,
                    FetchClass::Bulk,
                ] {
                    counters.reserved_tokens[class.index()] =
                        reserved_byte_share(class, &self.config.budget).unwrap_or(0);
                }
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            }
            let epoch_id = mint_epoch_id(existing_epoch.as_deref(), pid, nanos);
            tx.put_clock_epoch_id(&epoch_id)
                .map_err(|_| PlanError::Store)?;
            tx.put_last_virtual_ms(now0).map_err(|_| PlanError::Store)?;
            Ok::<i64, PlanError>(now0)
        })?;
        {
            let mut st = lock_state(self);
            st.virtual_now = Some(now0);
            st.last_mono = Some(mono_now);
        }
        Ok(now0)
    }

    /// §5.1 step 6 (C3) + §13 step (2): recompute live slot
    /// occupancy from handed-store `attempts()` (outcome `None`,
    /// over ledger works) and rewrite slot fields; then episode
    /// reconciliation `consumed = max(plan, history)` per episode
    /// over ledger works ((b) episodes use the partitioned
    /// formula; ordinary-only b_count is zero by construction).
    fn recompute_slots_and_reconcile_episodes(&self, _now: i64) -> Result<u32, PlanError> {
        let attempts = self.attempts();
        let works = self.works();
        self.fenced_store.transact(|tx| {
            let regs = tx.registrations();
            let ledger = tx.works_ledger();
            let samples = tx.claim_samples();
            let mut slots = [0u32; 4];
            for attempt in &attempts {
                if attempt.outcome.is_some() {
                    continue;
                }
                let Some(entry) = ledger.iter().find(|e| e.work_id == attempt.work_id) else {
                    continue;
                };
                if let Some(reg) = Self::find_registration_for_episode(&regs, &entry.episode) {
                    // Charged class durable at claim; effective
                    // class only as fallback for seeded arms.
                    let class = samples
                        .iter()
                        .find(|s| s.attempt_id == attempt.attempt_id)
                        .map(|s| s.charged_class)
                        .unwrap_or_else(|| Self::effective_class_of(tx, &reg));
                    slots[class.index()] = slots[class.index()].saturating_add(1);
                }
            }
            // Delegated in-progress works hold a slot (§7.3).
            for work in &works {
                if work.state != WorkState::InProgress {
                    continue;
                }
                let Some(entry) = ledger.iter().find(|e| e.work_id == work.work_id) else {
                    continue;
                };
                let Some(reg) = Self::find_registration_for_episode(&regs, &entry.episode) else {
                    continue;
                };
                if reg.shape != super::types::ExecutionShape::Delegated {
                    continue;
                }
                let charged = samples
                    .iter()
                    .find(|s| s.work_id == work.work_id)
                    .map(|s| s.charged_class);
                let class = charged.unwrap_or_else(|| Self::effective_class_of(tx, &reg));
                slots[class.index()] = slots[class.index()].saturating_add(1);
            }
            // (b) engagement charges still held: no recording
            // and no durable duty-3b release marker yet.
            let counters_now = tx.counters();
            let recordings = tx.bootstrap_recordings();
            for breg in tx.bootstrap_registrations() {
                if breg.episode_terminal {
                    continue;
                }
                let id = breg.identity.registration_id(breg.episode_nonce);
                if recordings.iter().any(|r| r.registration_id == id.0) {
                    continue;
                }
                if counters_now.bootstrap_released.iter().any(|x| x == &id.0) {
                    continue;
                }
                let waiter_classes: Vec<FetchClass> = tx
                    .waiters()
                    .iter()
                    .filter(|w| w.identity == breg.identity)
                    .map(|w| w.class)
                    .collect();
                let class = effective_class(breg.declared_class, &waiter_classes);
                slots[class.index()] = slots[class.index()].saturating_add(breg.charges);
            }
            let mut counters = tx.counters();
            counters.slots_in_use = slots;
            // Episode reconciliation over exactly the ledger works.
            let mut episodes: Vec<EpisodeKey> = Vec::new();
            for entry in &ledger {
                if !episodes.contains(&entry.episode) {
                    episodes.push(entry.episode.clone());
                }
            }
            for episode in &episodes {
                let works: HashSet<&str> = ledger
                    .iter()
                    .filter(|e| &e.episode == episode)
                    .map(|e| e.work_id.as_str())
                    .collect();
                let history = attempts
                    .iter()
                    .filter(|a| {
                        works.contains(a.work_id.as_str())
                            && matches!(
                                a.outcome,
                                Some(AttemptOutcome::Failed) | Some(AttemptOutcome::Interrupted)
                            )
                    })
                    .count() as u64;
                let (plan, _) = Self::episode_counts(&counters, episode);
                // Partitioned formula: b_count is disjoint and
                // never combined by a single max (§13).
                let effective_plan = plan.max(history);
                Self::set_episode_count(&mut counters, episode, effective_plan);
            }
            // History attempts are reconciled: mark their ledger
            // entries consumed so duties never re-count them.
            let mut entries = tx.attempt_ledger();
            for entry in entries.iter_mut() {
                if entry.consumed {
                    continue;
                }
                if let Some(att) = attempts.iter().find(|a| a.attempt_id == entry.attempt_id) {
                    if att.outcome.is_some() {
                        entry.consumed = true;
                        tx.put_attempt_ledger(entry).map_err(|_| PlanError::Store)?;
                    }
                }
            }
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            Ok::<u32, PlanError>(slots.iter().sum())
        })
    }

    /// Step 6b: re-baseline every registered query's TokenSample.
    fn rebaseline_tokens(&self, now: i64) -> Result<(), PlanError> {
        let samples: Vec<(FetchIdentity, u64)> = self
            .config
            .query_probes
            .iter()
            .map(|(identity, probe)| (identity.clone(), probe.current_token()))
            .collect();
        // Local-baseline re-basing epoch for duty-10
        // interval-scoped exemption (I1.1′).
        lock_state(self).last_local_baseline_epoch_virtual_ms = Some(now);
        if samples.is_empty() {
            // Still re-baseline identities named only in
            // `declared_local_baseline` (no probe wired here).
            return Ok(());
        }
        self.fenced_store.transact(|tx| {
            for (identity, token) in &samples {
                tx.put_token_sample(&super::types::TokenSample {
                    identity: identity.clone(),
                    token: *token,
                    sampled_at_virtual_ms: now,
                })
                .map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        })
    }

    /// Step 6c (§2/C4): non-terminal ordinary executions with
    /// an empty durable waiter set are paused/cancelled via
    /// the §14 tombstone path without episode consumption and
    /// without recording abandonment. An *execution* here is a
    /// registration with attempt history or a session (a
    /// never-armed registration is not an execution and simply
    /// awaits its trigger): post-`recover()` its works sit in
    /// Waiting/Eligible with no live attempt, which is exactly
    /// the restart case this disposition exists for. A session
    /// becomes `Paused`; other executions are tombstoned
    /// (duty 5 lands the cancel). Executions with durable
    /// waiters resume normally.
    fn waiter_recovery_disposition(&self, now: i64) -> Result<(), PlanError> {
        let attempts = self.attempts();
        let regs = self.registrations();
        let (ledger, waiters, sessions) = self
            .fenced_store
            .transact(|tx| Ok((tx.works_ledger(), tx.waiters(), tx.sessions())))?;
        for reg in &regs {
            if reg.episode_terminal || reg.shape == super::types::ExecutionShape::Delegated {
                continue;
            }
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            let has_history = attempts.iter().any(|a| a.work_id == work_id)
                || ledger.iter().any(|e| e.work_id == work_id)
                    && attempts.iter().any(|a| a.work_id == work_id);
            let session = sessions.iter().find(|s| s.identity == reg.identity);
            if !has_history && session.is_none() {
                continue;
            }
            if waiters.iter().any(|w| w.identity == reg.identity) {
                continue;
            }
            if session.is_some() {
                self.fenced_store.transact(|tx| {
                    tx.put_tombstone(&Tombstone {
                        key: TombstoneKey::RegistrationId(
                            reg.identity.registration_id(reg.episode_nonce),
                        ),
                        reason: CancelReason::WaiterClose,
                        recorded_at_virtual_ms: now,
                    })
                    .map_err(|_| PlanError::Store)?;
                    let sessions_now = tx.sessions();
                    for s in sessions_now.iter().filter(|s| s.identity == reg.identity) {
                        if !matches!(
                            s.state,
                            SessionState::Complete
                                | SessionState::Failed
                                | SessionState::Revoked
                                | SessionState::Abandoned
                        ) {
                            let mut next = s.clone();
                            next.state = SessionState::Paused;
                            tx.put_session(&next).map_err(|_| PlanError::Store)?;
                        }
                    }
                    Ok::<(), PlanError>(())
                })?;
            } else {
                self.tombstone_and_request(reg, CancelReason::WaiterClose, now);
            }
        }
        Ok(())
    }
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    // -- §2 register() wiring --

    /// Registration (§2): pure validation + budget revalidation,
    /// nonce minting from the persisted counter in the same plan
    /// transaction that writes the pointer, works-ledger
    /// reservation before `register_work` (ledger-first, §13/C3),
    /// deterministic work_id/source-event (§2/C4).
    pub(crate) fn register_inner(
        &self,
        record: RegistrationRecord,
    ) -> Result<RegistrationId, PlanError> {
        self.ensure_epoch_current()?;
        validate_budget(&self.config.budget)?;
        let mut rec = record;
        // Nonce minting occurs BEFORE duplicate validation
        // (I6.1′): a zero nonce is minted from the persisted
        // counter first, so duplicate validation always sees
        // the fresh episode pointer. An explicit nonzero nonce
        // reusing an existing episode for the same identity is
        // refused typed (caller nonce refused — mint instead).
        if rec.episode_nonce == 0 {
            rec.episode_nonce = self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                counters.episode_nonce_counter = counters.episode_nonce_counter.saturating_add(1);
                let minted = counters.episode_nonce_counter;
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                Ok::<u64, PlanError>(minted)
            })?;
        } else if self
            .registrations()
            .iter()
            .any(|r| r.identity == rec.identity && r.episode_nonce == rec.episode_nonce)
        {
            return Err(PlanError::DuplicateRegistration);
        }
        let existing = self.registrations();
        let endpoint = self
            .fenced_store
            .transact(|tx| Ok(tx.endpoint_declaration()))
            .unwrap_or_default();
        let sections: Vec<String> = endpoint
            .as_ref()
            .map(|d| d.bootstrap_sections.clone())
            .unwrap_or_default();
        // SpineFilter election (§11): refused typed for
        // Critical registrations, never silent fallback —
        // honoured here and at declaration write time.
        if matches!(
            endpoint.as_ref().map(|d| d.bootstrap_election),
            Some(super::types::BootstrapElection::SpineFilter)
        ) && rec.declared_class == FetchClass::Critical
        {
            return Err(PlanError::BootstrapSpineFilterUnavailable);
        }
        let bootstrap_started = self.bootstrap_window_is_open()
            || self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .counters()
                        .bootstrap_window_opened_at_virtual_ms
                        .is_some())
                })
                .unwrap_or(false);
        let ctx = RegistrationContext {
            existing: &existing,
            entitlement_probe_wired: self.config.entitlement_probe.is_some(),
            bootstrap_started,
            bootstrap_sections: &sections,
        };
        validate_registration(&rec, &ctx)?;

        // Snapshot per-class ceiling/backoff at registration (§6):
        // exhaustion is judged against the snapshot, never a
        // later redeclaration.
        // Canonicalize stamp_family from the handle-less identity
        // (durable registration contents, I10.3′).
        if rec.stamp_family.is_none() {
            if let ScopeIdentity::HandleLess { family, .. } = &rec.identity.scope {
                rec.stamp_family = Some(family.clone());
            }
        }
        let class_idx = rec.declared_class.index();
        if let Some(ceiling) = self.config.budget.max_attempts_by_class[class_idx] {
            rec.episode_policy.max_attempts = ceiling;
        }
        rec.episode_policy.backoff_initial_ms = self.config.budget.backoff_ms_by_class[class_idx];
        rec.episode_policy.backoff_max_ms = self.config.budget.backoff_max_ms_by_class[class_idx];
        rec.definition.retry_delay_ms = grown_backoff(&rec.episode_policy, 0);

        let reg_id = self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            if rec.episode_nonce == 0 {
                counters.episode_nonce_counter = counters.episode_nonce_counter.saturating_add(1);
                rec.episode_nonce = counters.episode_nonce_counter;
            } else {
                counters.episode_nonce_counter =
                    counters.episode_nonce_counter.max(rec.episode_nonce);
            }
            if rec.seq == 0 {
                rec.seq = tx.registrations().iter().map(|r| r.seq).max().unwrap_or(0) + 1;
            }
            tx.put_registration(&rec).map_err(|_| PlanError::Store)?;
            for (i, _) in rec.triggers.iter().enumerate() {
                let state = TriggerState {
                    identity: rec.identity.clone(),
                    spec_index: i,
                    fired_at_virtual_ms: None,
                    ttl_expires_virtual_ms: None,
                    latch: None,
                    consumed: false,
                };
                tx.put_trigger_state(&state).map_err(|_| PlanError::Store)?;
            }
            // Ledger reservation before the M7 work exists (§13).
            let work_id = deterministic_work_id(&rec.identity, rec.episode_nonce);
            tx.put_works_ledger(&WorksLedgerEntry {
                work_id,
                episode: EpisodeKey {
                    identity: rec.identity.clone(),
                    nonce: rec.episode_nonce,
                },
            })
            .map_err(|_| PlanError::Store)?;
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            Ok(rec.identity.registration_id(rec.episode_nonce))
        })?;

        if rec.shape != super::types::ExecutionShape::Delegated {
            self.coordinator.register_definition(rec.definition.clone());
            let work_id = deterministic_work_id(&rec.identity, rec.episode_nonce);
            let registration = self
                .coordinator
                .register_work(
                    &rec.definition.definition_id,
                    &work_id,
                    Some(deterministic_source_event(&rec.identity, rec.episode_nonce)),
                    &work_id,
                    None,
                    rec.identity.validity_scope(),
                    Some(rec.identity.validity_scope().to_string()),
                )
                .map_err(PlanError::from)?;
            if !registration.created {
                if let Some(work) = self.work_of(&work_id) {
                    if is_terminal_work(work.state) {
                        // Never resurrect a terminal work onto a
                        // fresh pointer (I6.1′): mark terminal in
                        // the same observation (cf. engage step 1).
                        self.mark_episode_terminal(&rec);
                    }
                }
            }
        }
        Ok(reg_id)
    }

    /// Waiter attach (§2/§6): the durable waiter write, the
    /// effective-class reclassification, and the `slots_in_use`
    /// move for any in-flight slot are one plan transaction
    /// (I2.5′). Durability normalized per the I6.2′ table:
    /// Critical/Foreground durable, others not. Applies to
    /// ordinary and (b) registrations (I6.2′/I7.1′(b)(iii));
    /// terminal registrations never attach (I6.3′).
    pub(crate) fn attach_waiter_inner(
        &self,
        reg_id: &RegistrationId,
        waiter: WaiterRecord,
    ) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        let attempts = self.attempts();
        self.fenced_store.transact(|tx| {
            let regs = tx.registrations();
            let bootstraps = tx.bootstrap_registrations();
            let recordings = tx.bootstrap_recordings();
            let mut w = waiter;
            w.durability_durable = matches!(w.class, FetchClass::Critical | FetchClass::Foreground);
            if let Some(reg) = Self::resolve_registration(&regs, reg_id) {
                if reg.episode_terminal || w.identity != reg.identity {
                    return Err(PlanError::NotFound);
                }
                let before = Self::effective_class_of(tx, &reg);
                tx.put_waiter(&w).map_err(|_| PlanError::Store)?;
                let after = Self::effective_class_of(tx, &reg);
                if before != after {
                    let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
                    let held = attempts
                        .iter()
                        .filter(|a| a.work_id == work_id && a.outcome.is_none())
                        .count() as u32;
                    if held > 0 {
                        let mut counters = tx.counters();
                        counters.slots_in_use[before.index()] =
                            counters.slots_in_use[before.index()].saturating_sub(held);
                        counters.slots_in_use[after.index()] =
                            counters.slots_in_use[after.index()].saturating_add(held);
                        tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                    }
                }
                return Ok::<(), PlanError>(());
            }
            if let Some(breg) = bootstraps
                .iter()
                .find(|r| r.identity.registration_id(r.episode_nonce) == *reg_id)
            {
                if breg.episode_terminal || w.identity != breg.identity {
                    return Err(PlanError::NotFound);
                }
                let before =
                    Self::effective_class_for_identity(tx, &breg.identity, breg.declared_class);
                tx.put_waiter(&w).map_err(|_| PlanError::Store)?;
                let after =
                    Self::effective_class_for_identity(tx, &breg.identity, breg.declared_class);
                let recorded = recordings.iter().any(|r| r.registration_id == reg_id.0);
                let released = tx
                    .counters()
                    .bootstrap_released
                    .iter()
                    .any(|x| x == &reg_id.0);
                if before != after && !recorded && !released {
                    let mut counters = tx.counters();
                    counters.slots_in_use[before.index()] =
                        counters.slots_in_use[before.index()].saturating_sub(breg.charges);
                    counters.slots_in_use[after.index()] =
                        counters.slots_in_use[after.index()].saturating_add(breg.charges);
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                }
                return Ok::<(), PlanError>(());
            }
            Err(PlanError::NotFound)
        })
    }

    pub(crate) fn leave_waiter_inner(
        &self,
        reg_id: &RegistrationId,
        waiter_id: &WaiterId,
    ) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        let attempts = self.attempts();
        self.fenced_store.transact(|tx| {
            let regs = tx.registrations();
            let bootstraps = tx.bootstrap_registrations();
            let recordings = tx.bootstrap_recordings();
            if let Some(reg) = Self::resolve_registration(&regs, reg_id) {
                let exists = tx
                    .waiters()
                    .iter()
                    .any(|w| w.waiter_id == *waiter_id && w.identity == reg.identity);
                if !exists {
                    return Err(PlanError::NotFound);
                }
                let before = Self::effective_class_of(tx, &reg);
                tx.remove_waiter(waiter_id).map_err(|_| PlanError::Store)?;
                let after = Self::effective_class_of(tx, &reg);
                if before != after {
                    let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
                    let held = attempts
                        .iter()
                        .filter(|a| a.work_id == work_id && a.outcome.is_none())
                        .count() as u32;
                    if held > 0 {
                        let mut counters = tx.counters();
                        counters.slots_in_use[before.index()] =
                            counters.slots_in_use[before.index()].saturating_sub(held);
                        counters.slots_in_use[after.index()] =
                            counters.slots_in_use[after.index()].saturating_add(held);
                        tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                    }
                }
                return Ok::<(), PlanError>(());
            }
            if let Some(breg) = bootstraps
                .iter()
                .find(|r| r.identity.registration_id(r.episode_nonce) == *reg_id)
            {
                let exists = tx
                    .waiters()
                    .iter()
                    .any(|w| w.waiter_id == *waiter_id && w.identity == breg.identity);
                if !exists {
                    return Err(PlanError::NotFound);
                }
                let before =
                    Self::effective_class_for_identity(tx, &breg.identity, breg.declared_class);
                tx.remove_waiter(waiter_id).map_err(|_| PlanError::Store)?;
                let after =
                    Self::effective_class_for_identity(tx, &breg.identity, breg.declared_class);
                let recorded = recordings.iter().any(|r| r.registration_id == reg_id.0);
                let released = tx
                    .counters()
                    .bootstrap_released
                    .iter()
                    .any(|x| x == &reg_id.0);
                if before != after && !recorded && !released {
                    let mut counters = tx.counters();
                    counters.slots_in_use[before.index()] =
                        counters.slots_in_use[before.index()].saturating_sub(breg.charges);
                    counters.slots_in_use[after.index()] =
                        counters.slots_in_use[after.index()].saturating_add(breg.charges);
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                }
                return Ok::<(), PlanError>(());
            }
            Err(PlanError::NotFound)
        })
    }

    /// Effective class for a registration (I2.5′), derived from
    /// the durable waiter set.
    pub(crate) fn effective_class_for(
        &self,
        reg_id: &RegistrationId,
    ) -> Result<FetchClass, PlanError> {
        self.fenced_store.transact(|tx| {
            let regs = tx.registrations();
            if let Some(reg) = Self::resolve_registration(&regs, reg_id) {
                return Ok(Self::effective_class_of(tx, &reg));
            }
            if let Some(breg) = tx
                .bootstrap_registrations()
                .iter()
                .find(|r| r.identity.registration_id(r.episode_nonce) == *reg_id)
                .cloned()
            {
                return Ok(Self::effective_class_for_identity(
                    tx,
                    &breg.identity,
                    breg.declared_class,
                ));
            }
            Err(PlanError::NotFound)
        })
    }

    // -- sessions: create + first-use (§7.2 subset for WP3 arms) --

    /// Create a bulk session (§7.2): fetch the manifest from the
    /// transfer endpoint declared for the registration's payload
    /// class, validate its binding against the identity's scope
    /// string (typed refusal on mismatch), and record the
    /// session Queued with the recorded generation at the
    /// sentinel. Idempotent per (work, target).
    pub(crate) fn create_session_inner(
        &self,
        reg_id: &RegistrationId,
        target: &TargetId,
    ) -> Result<String, PlanError> {
        let regs = self.registrations();
        let reg = Self::resolve_registration(&regs, reg_id).ok_or(PlanError::NotFound)?;
        let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
        let session_id = format!("{}:{}", work_id, target.0);
        if let Some(existing) = self.sessions().iter().find(|s| s.session_id == session_id) {
            return Ok(existing.session_id.clone());
        }
        let executor = self
            .config
            .transfer_executor
            .clone()
            .ok_or(PlanError::ExecutorUnconfigured)?;
        // Endpoint lookup: host-declared payload class names;
        // try the class debug/lowercase spellings, refuse typed
        // when a declaration exists but names no endpoint.
        let endpoint = self
            .fenced_store
            .transact(|tx| Ok(tx.endpoint_declaration()))?;
        let endpoint_id = match &endpoint {
            Some(decl) => {
                let debug = format!("{:?}", reg.declared_class);
                let lower = debug.to_lowercase();
                decl.transfer_endpoints
                    .iter()
                    .find(|(class, _)| class == &debug || class == &lower)
                    .map(|(_, id)| id.clone())
                    .ok_or(PlanError::ExecutorUnconfigured)?
            }
            None => format!("{:?}", reg.declared_class),
        };
        if !self.entitlement_ok(&reg) {
            return Err(PlanError::EntitlementRevoked);
        }
        let manifest = executor.fetch_manifest(&endpoint_id, target)?;
        if manifest.binding.scope_string != reg.identity.validity_scope()
            || manifest.target_id != *target
        {
            return Err(PlanError::ScopeStringCollision);
        }
        // Manifest self-consistency (I4.2′): unique non-empty
        // digests, unique indexes, total size is the chunk sum.
        {
            let mut digests: HashSet<&str> = HashSet::new();
            let mut indexes: HashSet<u64> = HashSet::new();
            let mut sum: u64 = 0;
            for chunk in &manifest.chunks {
                if chunk.digest.is_empty()
                    || !digests.insert(chunk.digest.as_str())
                    || !indexes.insert(chunk.index)
                {
                    return Err(PlanError::ScopeStringCollision);
                }
                sum = sum.saturating_add(chunk.len);
            }
            if sum != manifest.total_size {
                return Err(PlanError::ScopeStringCollision);
            }
        }
        let session = SessionRecord {
            session_id: session_id.clone(),
            identity: reg.identity.clone(),
            target_id: target.clone(),
            binding: manifest.binding.clone(),
            // Entitlement binding snapshot at create (I4.2′
            // prospectivity — later mapping amendments never
            // retroactively fence this session).
            entitlement: reg.entitlement.clone(),
            state: SessionState::Queued,
            session_generation: 1,
            recorded_attempt_generation: u64::MAX,
            manifest: Some(manifest),
            committed_chunks: Vec::new(),
            committed_bytes: 0,
            charged_bytes: 0,
        };
        let now = self.advance_virtual();
        self.fenced_store.transact(|tx| {
            tx.put_session(&session).map_err(|_| PlanError::Store)?;
            if matches!(
                reg.entitlement,
                super::types::EntitlementBinding::NoMappingDeclared
            ) {
                // No-mapping declaration is durable (I4.2′).
                tx.put_no_mapping(&super::types::NoMappingDecl {
                    scope_string: reg.identity.validity_scope().to_string(),
                    subset: String::new(),
                    recorded_at_virtual_ms: now,
                })
                .map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        })?;
        Ok(session_id)
    }

    /// First-use revalidation (§7.2): host-called before first
    /// delivery/use of a session; revalidates the binding and
    /// refuses typed on mismatch/loss.
    pub(crate) fn validate_first_use_inner(&self, session_id: &str) -> Result<(), PlanError> {
        let session = self
            .sessions()
            .into_iter()
            .find(|s| s.session_id == session_id)
            .ok_or(PlanError::NotFound)?;
        if session.binding.scope_string != session.identity.validity_scope() {
            return Err(PlanError::ScopeStringCollision);
        }
        // Entitlement revalidated at first use against the
        // session's snapshot binding (I4.2′): Unknown/stale is
        // not-granted.
        if !self.entitlement_ok_binding(&session.entitlement) {
            return Err(PlanError::EntitlementRevoked);
        }
        if matches!(
            session.state,
            SessionState::Revoked | SessionState::Failed | SessionState::Abandoned
        ) {
            return Err(PlanError::RuntimeSuspended);
        }
        Ok(())
    }

    // -- §14 cancellation plumbing --

    /// Tombstone step (1) is already durable when this runs:
    /// request executor cancellation (best-effort) and the
    /// coordinator cancellation on any live attempt.
    fn request_arm_cancellation(&self, reg: &RegistrationRecord, work_id: &str) {
        let attempt = self
            .attempts()
            .into_iter()
            .find(|a| a.work_id == work_id && a.outcome.is_none());
        let Some(attempt) = attempt else { return };
        let arm = ArmRef {
            work_id: work_id.to_string(),
            attempt_id: attempt.attempt_id.clone(),
            ownership_generation: attempt.ownership_generation,
            identity: reg.identity.clone(),
        };
        let is_bulk = self.sessions().iter().any(|s| s.identity == reg.identity);
        if is_bulk {
            if let Some(executor) = &self.config.transfer_executor {
                executor.request_cancel(&arm);
            }
        } else if let Some(executor) = &self.config.load_executor {
            executor.request_cancel(&arm);
        }
        let _ = self.coordinator.request_cancellation(
            &attempt.attempt_id,
            &attempt.executor_id,
            attempt.ownership_generation,
        );
    }

    /// §14 steps (1)–(2): durable tombstone first, then the
    /// cancellation request. Returns true iff the tombstone was
    /// newly written by this call.
    pub(crate) fn evict_inner(
        &self,
        session_id: &str,
        pinned: &dyn Fn() -> PinnedSet,
    ) -> Result<EvictOutcome, PlanError> {
        // I4.4′: eviction only via this entry; host pinned-set
        // snapshot PLUS delete-time veto invoked here, at delete
        // time, fenced by session_generation. Raw BlobTx handles
        // are never exposed to executors.
        let session = self
            .sessions()
            .into_iter()
            .find(|s| s.session_id == session_id);
        let Some(session) = session else {
            return Ok(EvictOutcome::NotFound);
        };
        let generation = session.session_generation;
        // Delete-time veto invoked inside the deleting blob
        // transaction (I4.4′): a veto aborts the deletions in
        // that same tx, leaving bytes and record untouched.
        let vetoed = std::sync::atomic::AtomicBool::new(false);
        let sid_owned = session_id.to_string();
        self.blob_apply(&|tx| {
            if pinned().contains(&sid_owned) {
                vetoed.store(true, Ordering::SeqCst);
                return Ok::<(), PlanError>(());
            }
            for (sid, digest) in tx.chunk_keys() {
                if sid == sid_owned {
                    tx.delete_chunk(&sid, &digest)
                        .map_err(|_| PlanError::Store)?;
                }
            }
            Ok::<(), PlanError>(())
        })?;
        if vetoed.load(Ordering::SeqCst) {
            return Ok(EvictOutcome::VetoedPinned);
        }
        // Session record update: fenced by generation; evicted
        // bytes are re-fetchable (progress cleared, manifest kept).
        self.fenced_store.transact(|tx| {
            let mut sessions = tx.sessions();
            if let Some(rec) = sessions.iter_mut().find(|r| r.session_id == session_id) {
                if rec.session_generation == generation {
                    rec.committed_chunks.clear();
                    rec.committed_bytes = 0;
                    if rec.state != SessionState::Revoked {
                        rec.state = SessionState::Paused;
                    }
                    tx.put_session(rec).map_err(|_| PlanError::Store)?;
                }
            }
            Ok::<(), PlanError>(())
        })?;
        Ok(EvictOutcome::Evicted)
    }

    // ---- §10 scope bridge ----

    fn work_is_live(w: &WorkRecord) -> bool {
        !matches!(
            w.state,
            WorkState::ResolvedCompleted
                | WorkState::ResolvedFailed
                | WorkState::ResolvedCancelled
                | WorkState::ResolvedSuperseded
        )
    }

    /// Derived advance set (§10): validity scopes of live
    /// registered works (incl. handle-less strings), terminal
    /// works never contribute.
    fn live_registered_scopes(&self) -> Vec<String> {
        let works = self.works();
        let attempts = self.attempts();
        let mut scopes: Vec<String> = Vec::new();
        let mut push = |scope: &str| {
            if !scopes.iter().any(|x| x == scope) {
                scopes.push(scope.to_string());
            }
        };
        for reg in self.registrations() {
            if reg.episode_terminal {
                continue;
            }
            let wid = deterministic_work_id(&reg.identity, reg.episode_nonce);
            let live = works
                .iter()
                .find(|w| w.work_id == wid)
                .is_some_and(Self::work_is_live)
                || attempts
                    .iter()
                    .any(|a| a.work_id == wid && a.outcome.is_none());
            if live {
                push(reg.identity.validity_scope());
            }
        }
        let bootstraps = self
            .fenced_store
            .transact(|tx| Ok(tx.bootstrap_registrations()))
            .unwrap_or_default();
        for reg in &bootstraps {
            if !reg.episode_terminal {
                push(reg.identity.validity_scope());
            }
        }
        scopes
    }

    fn advance_scope(&self, scope: &str) -> Result<(), BridgeError> {
        self.coordinator
            .advance_validity_generation(scope)
            .map(|_| ())
            .map_err(BridgeError::AdvanceFailed)
    }

    pub(crate) fn switch_scope_inner(
        &self,
        outgoing: Option<&ScopeHandle>,
        begin: impl FnOnce() -> Result<ScopeHandle, TransitionError>,
    ) -> Result<ScopeHandle, BridgeError> {
        if let Some(handle) = outgoing {
            let ns = handle.namespace().to_string();
            // Cross-kind guard (§10): never fence a live
            // handle-less stream whose string equals the
            // outgoing namespace.
            let collision = self.registrations().iter().any(|r| {
                matches!(r.identity.scope, ScopeIdentity::HandleLess { .. })
                    && r.identity.validity_scope() == ns
                    && !r.episode_terminal
            });
            if collision {
                return Err(BridgeError::CrossKindCollision { string: ns });
            }
            // Derivation refusal (§10): never advance an
            // unregistered string — the outgoing namespace must
            // be derived from live registered works. Refusal
            // preserves the predecessor: `begin` never runs and
            // nothing is advanced.
            if !self.live_registered_scopes().iter().any(|s| s == &ns) {
                return Err(BridgeError::DerivationMismatch { namespace: ns });
            }
            self.advance_scope(&ns)?;
            let t = self.advance_virtual();
            {
                let mut st = lock_state(self);
                st.last_scope_transition_virtual_ms = Some(t);
                st.last_local_baseline_epoch_virtual_ms = Some(t);
            }
        }
        let new_handle = begin().map_err(BridgeError::Transition)?;
        lock_state(self).handle = Some(new_handle.clone());
        Ok(new_handle)
    }

    pub(crate) fn clear_scope_inner(
        &self,
        clear: impl FnOnce() -> Result<(), TransitionError>,
    ) -> Result<(), BridgeError> {
        for scope in self.live_registered_scopes() {
            self.advance_scope(&scope)?;
        }
        let t = self.advance_virtual();
        {
            let mut st = lock_state(self);
            st.last_scope_transition_virtual_ms = Some(t);
            st.last_local_baseline_epoch_virtual_ms = Some(t);
            st.handle = None;
        }
        clear().map_err(BridgeError::Transition)
    }

    pub(crate) fn present_activation_inner(
        &self,
        family: &str,
        identity: &str,
        stamp: u64,
    ) -> Result<super::types::ActivationDecision, BridgeError> {
        // Refusal semantics (§10/I10.3′): the presented identity
        // must be a registered handle-less scope string in this
        // family. Unknown identity ⇒ typed refusal BEFORE any
        // advance: predecessor preserved, no latch write.
        let regs = self.registrations();
        let in_family = |reg: &RegistrationRecord| {
            reg.stamp_family.as_deref() == Some(family)
                || matches!(
                    &reg.identity.scope,
                    ScopeIdentity::HandleLess { family: f, .. } if f == family
                )
        };
        let known = regs.iter().any(|r| {
            in_family(r)
                && matches!(r.identity.scope, ScopeIdentity::HandleLess { .. })
                && r.identity.validity_scope() == identity
        });
        if !known {
            return Err(BridgeError::UnregisteredScope {
                namespace: identity.to_string(),
            });
        }
        // Single-active streams: presenting a new identity in a
        // family advances the predecessor's validity first.
        let mut predecessors: Vec<String> = Vec::new();
        for reg in &regs {
            if in_family(reg)
                && reg.identity.validity_scope() != identity
                && !predecessors
                    .iter()
                    .any(|x| x == reg.identity.validity_scope())
            {
                predecessors.push(reg.identity.validity_scope().to_string());
            }
        }
        for pred in predecessors {
            self.advance_scope(&pred)?;
        }
        // Latch persisted durably for the presented identity's
        // OnScopeActivation specs (no latch write on refusal).
        let latch = LatchStamp {
            scope_string: identity.to_string(),
            generation: stamp,
            owner_epoch: 0,
            stamp,
        };
        let now = self.advance_virtual();
        let affected: Vec<FetchIdentity> = regs
            .iter()
            .filter(|r| {
                r.identity.validity_scope() == identity
                    && matches!(r.identity.scope, ScopeIdentity::HandleLess { .. })
            })
            .map(|r| r.identity.clone())
            .collect();
        self.fenced_store
            .transact(|tx| {
                let mut states = tx.trigger_states();
                for ident in &affected {
                    let Some(reg) = Self::resolve_registration(
                        &tx.registrations(),
                        &ident.registration_id(
                            regs.iter()
                                .find(|r| &r.identity == ident)
                                .map(|r| r.episode_nonce)
                                .unwrap_or(0),
                        ),
                    ) else {
                        continue;
                    };
                    for (i, spec) in reg.triggers.iter().enumerate() {
                        if spec.kind != TriggerKind::OnScopeActivation {
                            continue;
                        }
                        if let Some(state) = states
                            .iter_mut()
                            .find(|s| s.identity == *ident && s.spec_index == i)
                        {
                            state.latch = Some(latch.clone());
                            state.fired_at_virtual_ms = Some(now);
                            state.ttl_expires_virtual_ms =
                                spec.ttl_ms.map(|t| now.saturating_add(t));
                            state.consumed = false;
                            tx.put_trigger_state(state).map_err(|_| PlanError::Store)?;
                        }
                    }
                }
                Ok::<(), PlanError>(())
            })
            .map_err(BridgeError::Store)?;
        {
            let mut st = lock_state(self);
            st.last_scope_transition_virtual_ms = Some(now);
            st.last_local_baseline_epoch_virtual_ms = Some(now);
        }
        Ok(super::types::ActivationDecision {
            accepted: true,
            latch_stamp: Some(latch),
        })
    }

    // ---- §11 bootstrap elections (b) ----

    /// Endpoint-declaration write API (§11): the durable
    /// declaration home for transfer endpoints, bootstrap
    /// election, claim-window rule, residue, and covered
    /// sections. The `SpineFilter` election is refused typed
    /// (`BootstrapSpineFilterUnavailable`, nothing written)
    /// until a spine filter surface exists.
    pub(crate) fn put_endpoint_declaration_inner(
        &self,
        decl: EndpointDeclaration,
    ) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        if decl.bootstrap_election == super::types::BootstrapElection::SpineFilter {
            return Err(PlanError::BootstrapSpineFilterUnavailable);
        }
        self.fenced_store.transact(|tx| {
            tx.put_endpoint_declaration(&decl)
                .map_err(|_| PlanError::Store)
        })
    }

    pub(crate) fn register_bootstrap_inner(
        &self,
        reg: super::types::BootstrapRegistration,
    ) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        if reg.charges == 0 {
            return Err(PlanError::BudgetInvalid);
        }
        let mut reg = reg;
        // Mint before duplicate/budget validation, as ordinary.
        if reg.episode_nonce == 0 {
            reg.episode_nonce = self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                counters.episode_nonce_counter = counters.episode_nonce_counter.saturating_add(1);
                let minted = counters.episode_nonce_counter;
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                Ok::<u64, PlanError>(minted)
            })?;
        }
        let reg_id = reg.identity.registration_id(reg.episode_nonce);
        // Budget validation (§6/I3.1′): the declared charge for
        // this id (when BudgetDecl names one) must match, and
        // Σ(existing (b) charges) + this charge + reserved +
        // probe must fit G — validate_budget is the single pure
        // arithmetic home.
        if let Some((_, declared)) = self
            .config
            .budget
            .bootstrap_b_charges
            .iter()
            .find(|(id, _)| *id == reg_id)
        {
            if *declared != reg.charges {
                return Err(PlanError::BudgetInvalid);
            }
        }
        let existing_b: Vec<(RegistrationId, u32)> = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .bootstrap_registrations()
                    .into_iter()
                    .filter(|r| r.identity.registration_id(r.episode_nonce) != reg_id)
                    .map(|r| (r.identity.registration_id(r.episode_nonce), r.charges))
                    .collect())
            })
            .unwrap_or_default();
        let mut decl2 = self.config.budget.clone();
        decl2.bootstrap_b_charges = existing_b;
        decl2
            .bootstrap_b_charges
            .push((reg_id.clone(), reg.charges));
        validate_budget(&decl2)?;
        let class = reg.declared_class;
        self.fenced_store.transact(|tx| {
            if tx
                .bootstrap_registrations()
                .iter()
                .any(|r| r.identity.registration_id(r.episode_nonce) == reg_id)
            {
                return Err(PlanError::DuplicateRegistration);
            }
            tx.put_bootstrap_registration(&reg)
                .map_err(|_| PlanError::Store)?;
            let mut counters = tx.counters();
            counters.slots_in_use[class.index()] =
                counters.slots_in_use[class.index()].saturating_add(reg.charges);
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })
    }

    pub(crate) fn begin_bootstrap_window_inner(&self) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        if !self.is_engaged() {
            return Err(PlanError::NotEngaged);
        }
        let now = self.advance_virtual();
        let began = self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            if counters.bootstrap_window_open {
                // Idempotent begin: deadlines are not re-shifted.
                return Ok::<bool, PlanError>(false);
            }
            let mut regs = tx.registrations();
            for reg in regs.iter_mut() {
                if let Some(dur) = reg.critical_deadline_ms {
                    reg.critical_deadline_ms = Some(now.saturating_add(dur));
                }
                tx.put_registration(reg).map_err(|_| PlanError::Store)?;
            }
            let mut bootstraps = tx.bootstrap_registrations();
            for reg in bootstraps.iter_mut() {
                if let Some(dur) = reg.deadline_ms {
                    reg.deadline_ms = Some(now.saturating_add(dur));
                }
                if let Some(dur) = reg.critical_deadline_ms {
                    reg.critical_deadline_ms = Some(now.saturating_add(dur));
                }
                tx.put_bootstrap_registration(reg)
                    .map_err(|_| PlanError::Store)?;
            }
            counters.bootstrap_window_open = true;
            if counters.bootstrap_window_opened_at_virtual_ms.is_none() {
                counters.bootstrap_window_opened_at_virtual_ms = Some(now);
            }
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            Ok::<bool, PlanError>(true)
        })?;
        if began {
            lock_state(self).bootstrap_window_open = true;
        }
        Ok(())
    }

    /// (b) Ready evidence checks (I7.1′(b)): Ready|Empty, not
    /// refreshing, and the stamp matches the expectation for
    /// the registration's identity.
    fn bootstrap_evidence_ok(
        &self,
        reg: &super::types::BootstrapRegistration,
        evidence: &FinishSample,
    ) -> bool {
        if !evidence.status_ready_or_empty || evidence.refreshing {
            return false;
        }
        match self.expected_stamp_for(&reg.identity) {
            Some(StampExpectation::HandleGeneration(g)) => evidence.scope_generation == g,
            Some(StampExpectation::DeclaredStamp(s)) => evidence.declared_stamp == Some(s),
            None => match &reg.identity.scope {
                ScopeIdentity::Handle { .. } => false,
                ScopeIdentity::HandleLess { .. } => evidence.declared_stamp.is_some(),
            },
        }
    }

    pub(crate) fn record_bootstrap_outcome_inner(
        &self,
        reg_id: &RegistrationId,
        outcome: BootstrapOutcome,
        evidence: Option<FinishSample>,
    ) -> Result<BootstrapRecordOutcome, PlanError> {
        self.ensure_epoch_current()?;
        let _gate = self.turn_gate_lock();
        if outcome == BootstrapOutcome::Ready && evidence.is_none() {
            return Err(PlanError::BootstrapEvidenceRequired);
        }
        let now = self.advance_virtual();
        // Locate the (b) registration for the Ready evidence
        // check before opening the recording tx.
        if outcome == BootstrapOutcome::Ready {
            let ev = evidence.as_ref().expect("checked above");
            let breg = self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .bootstrap_registrations()
                        .into_iter()
                        .find(|r| r.identity.registration_id(r.episode_nonce) == *reg_id))
                })?
                .ok_or(PlanError::NotFound)?;
            if !self.bootstrap_evidence_ok(&breg, ev) {
                return Err(PlanError::BootstrapEvidenceRequired);
            }
        }
        let mut result = BootstrapRecordOutcome::AlreadyRecorded;
        let mut redrive: Option<RegistrationRecord> = None;
        self.fenced_store.transact(|tx| {
            if tx
                .bootstrap_recordings()
                .iter()
                .any(|r| r.registration_id == reg_id.0)
            {
                // Already recorded: window still closes (the
                // recording tx is the window-close point).
                let mut counters = tx.counters();
                if counters.bootstrap_window_open {
                    counters.bootstrap_window_open = false;
                    counters.bootstrap_window_closed_at_virtual_ms = Some(now);
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                }
                return Ok::<(), PlanError>(());
            }
            let regs = tx.bootstrap_registrations();
            let Some(reg) = regs
                .iter()
                .find(|r| r.identity.registration_id(r.episode_nonce) == *reg_id)
                .cloned()
            else {
                return Err(PlanError::NotFound);
            };
            let tombstoned = tx
                .tombstones()
                .iter()
                .any(|t| t.key == TombstoneKey::RegistrationId(reg_id.clone()));
            let cancelled = tombstoned;
            let completed = !cancelled && outcome == BootstrapOutcome::Ready;
            tx.put_bootstrap_recording(&super::types::BootstrapRecording {
                registration_id: reg_id.0.clone(),
                outcome,
                evidence_seq: evidence.as_ref().map(|e| e.seq),
                recorded_cancelled: cancelled,
            })
            .map_err(|_| PlanError::Store)?;
            let mut counters = tx.counters();
            let class = reg.declared_class;
            counters.slots_in_use[class.index()] =
                counters.slots_in_use[class.index()].saturating_sub(reg.charges);
            let episode = EpisodeKey {
                identity: reg.identity.clone(),
                nonce: reg.episode_nonce,
            };
            if !completed && !cancelled {
                let slot = counters
                    .episode_b_count
                    .iter_mut()
                    .find(|(k, _)| *k == episode);
                match slot {
                    Some((_, n)) => *n += 1,
                    None => counters.episode_b_count.push((episode.clone(), 1)),
                }
            }
            // The window closes in the recording tx (any
            // outcome, incl. recorded failure/cancelled).
            counters.bootstrap_window_open = false;
            counters.bootstrap_window_closed_at_virtual_ms = Some(now);
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            // Bootstrap-epoch token attribution (duty 10):
            // re-baseline the identity's TokenSample in the
            // recording tx when evidence rode along.
            if let Some(ev) = &evidence {
                tx.put_token_sample(&super::types::TokenSample {
                    identity: reg.identity.clone(),
                    token: ev.current_token,
                    sampled_at_virtual_ms: now,
                })
                .map_err(|_| PlanError::Store)?;
            }
            // (b) lifecycle disposition in the same tx.
            let mut breg_next = reg.clone();
            breg_next.episode_terminal = true;
            tx.put_bootstrap_registration(&breg_next)
                .map_err(|_| PlanError::Store)?;
            if !completed && !cancelled && reg.episode_policy.redrive_b_on_failure {
                let (_, b_count) = Self::episode_counts(&counters, &episode);
                let (plan_count, _) = Self::episode_counts(&counters, &episode);
                let total = plan_count.saturating_add(b_count);
                let ceiling = u64::from(reg.episode_policy.max_attempts);
                let exhausted = ceiling > 0 && total >= ceiling;
                if !exhausted {
                    if let Some(def) = &reg.definition {
                        let new_reg = RegistrationRecord {
                            identity: reg.identity.clone(),
                            shape: reg.shape,
                            definition: def.clone(),
                            triggers: reg.triggers.clone(),
                            depends_on: reg.depends_on.clone(),
                            episode_nonce: reg.episode_nonce,
                            seq: reg.seq,
                            declared_class: reg.declared_class,
                            entitlement: reg.entitlement.clone(),
                            stamp_family: reg.stamp_family.clone(),
                            executor_id: reg.executor_id.clone(),
                            restamp_on_rotate: reg.restamp_on_rotate,
                            finisher: reg.finisher,
                            episode_policy: reg.episode_policy.clone(),
                            critical_deadline_ms: reg.critical_deadline_ms,
                            episode_terminal: false,
                        };
                        tx.put_registration(&new_reg)
                            .map_err(|_| PlanError::Store)?;
                        for (i, _) in new_reg.triggers.iter().enumerate() {
                            tx.put_trigger_state(&TriggerState {
                                identity: new_reg.identity.clone(),
                                spec_index: i,
                                fired_at_virtual_ms: None,
                                ttl_expires_virtual_ms: None,
                                latch: None,
                                consumed: false,
                            })
                            .map_err(|_| PlanError::Store)?;
                        }
                        // Ledger-first (§13/C3): the works-ledger
                        // entry is reserved in this tx, before
                        // `register_work` below.
                        tx.put_works_ledger(&WorksLedgerEntry {
                            work_id: deterministic_work_id(
                                &new_reg.identity,
                                new_reg.episode_nonce,
                            ),
                            episode: episode.clone(),
                        })
                        .map_err(|_| PlanError::Store)?;
                        redrive = Some(new_reg);
                    }
                }
            }
            result = if completed {
                BootstrapRecordOutcome::RecordedCompleted
            } else {
                BootstrapRecordOutcome::RecordedFailed
            };
            Ok::<(), PlanError>(())
        })?;
        lock_state(self).bootstrap_window_open = false;
        if let Some(new_reg) = &redrive {
            self.coordinator
                .register_definition(new_reg.definition.clone());
            let work_id = deterministic_work_id(&new_reg.identity, new_reg.episode_nonce);
            self.coordinator
                .register_work(
                    &new_reg.definition.definition_id,
                    &work_id,
                    Some(deterministic_source_event(
                        &new_reg.identity,
                        new_reg.episode_nonce,
                    )),
                    &work_id,
                    None,
                    new_reg.identity.validity_scope(),
                    Some(new_reg.identity.validity_scope().to_string()),
                )
                .map_err(PlanError::from)?;
        }
        Ok(result)
    }

    pub(crate) fn cancel_bootstrap_registration_inner(
        &self,
        reg_id: &str,
        reason: CancelReason,
    ) -> Result<CancelOutcome, PlanError> {
        let recorded = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .bootstrap_recordings()
                    .iter()
                    .any(|r| r.registration_id == reg_id))
            })
            .unwrap_or(false);
        if recorded {
            return Ok(CancelOutcome::AlreadyRecorded);
        }
        if self.bootstrap_window_is_open() {
            return Ok(CancelOutcome::BootstrapInFlight);
        }
        let now = self.advance_virtual();
        self.fenced_store.transact(|tx| {
            tx.put_tombstone(&Tombstone {
                key: TombstoneKey::RegistrationId(RegistrationId(reg_id.to_string())),
                reason,
                recorded_at_virtual_ms: now,
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })?;
        Ok(CancelOutcome::Tombstoned)
    }

    /// Duty 3b: (b) charge reconciliation — gated on the
    /// bootstrap window being CLOSED (a hung bootstrap holds
    /// its charge while open); recorded ⇒ already released by
    /// the recording tx; absent ⇒ release exactly once,
    /// durable marker in the same tx.
    pub(crate) fn reconcile_bootstrap_charges(&self) {
        if self.bootstrap_window_is_open() {
            return;
        }
        let regs = self
            .fenced_store
            .transact(|tx| Ok(tx.bootstrap_registrations()))
            .unwrap_or_default();
        let recordings = self
            .fenced_store
            .transact(|tx| Ok(tx.bootstrap_recordings()))
            .unwrap_or_default();
        for reg in &regs {
            let id = reg.identity.registration_id(reg.episode_nonce);
            if recordings.iter().any(|r| r.registration_id == id.0) {
                continue;
            }
            let class = reg.declared_class;
            let charges = reg.charges;
            let _ = self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                if counters.bootstrap_released.iter().any(|x| x == &id.0) {
                    return Ok::<(), PlanError>(());
                }
                counters.slots_in_use[class.index()] =
                    counters.slots_in_use[class.index()].saturating_sub(charges);
                counters.bootstrap_released.push(id.0.clone());
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                Ok::<(), PlanError>(())
            });
        }
    }

    /// §7.2 shell-interactive predicate (I7.2′): every Critical
    /// fetch (ordinary and (b)) Ready|Empty current-stamp,
    /// deadline elapsed, or recorded (b) outcome. Empty
    /// critical set ⇒ true vacuously. `now` is freshly
    /// advanced, never the stale in-memory value.
    pub(crate) fn shell_interactive_inner(&self) -> bool {
        let now = self.advance_virtual();
        let ready_for = |identity: &FetchIdentity| -> bool {
            let Some(probe) = self.probe_for(identity) else {
                return false;
            };
            let expect = self
                .expected_stamp_for(identity)
                .unwrap_or(StampExpectation::DeclaredStamp(0));
            let sample = probe.sample_at_finish(&expect);
            if !sample.status_ready_or_empty || sample.refreshing {
                return false;
            }
            match self.expected_stamp_for(identity) {
                Some(StampExpectation::HandleGeneration(g)) => sample.scope_generation == g,
                Some(StampExpectation::DeclaredStamp(s)) => sample.declared_stamp == Some(s),
                None => true,
            }
        };
        for reg in self.registrations() {
            if reg.declared_class != FetchClass::Critical || reg.episode_terminal {
                continue;
            }
            if let Some(deadline) = reg.critical_deadline_ms {
                if now >= deadline {
                    continue;
                }
            }
            if !ready_for(&reg.identity) {
                return false;
            }
        }
        let bootstraps = self
            .fenced_store
            .transact(|tx| Ok(tx.bootstrap_registrations()))
            .unwrap_or_default();
        let recordings = self
            .fenced_store
            .transact(|tx| Ok(tx.bootstrap_recordings()))
            .unwrap_or_default();
        for reg in &bootstraps {
            if reg.declared_class != FetchClass::Critical || reg.episode_terminal {
                continue;
            }
            let deadline = reg.deadline_ms.or(reg.critical_deadline_ms);
            if let Some(d) = deadline {
                if now >= d {
                    continue;
                }
            }
            let id = reg.identity.registration_id(reg.episode_nonce);
            if recordings.iter().any(|r| r.registration_id == id.0) {
                continue;
            }
            if !ready_for(&reg.identity) {
                return false;
            }
        }
        true
    }

    /// Entitlement predicate for one binding (§12): mapped
    /// bindings probe; no-mapping is vacuous-true (I4.2′).
    /// `Unknown` (stale or fresh) is NOT granted at arm
    /// boundaries — conservative degrade (§12) — only an
    /// explicit `Granted` passes.
    pub(crate) fn entitlement_ok_binding(
        &self,
        binding: &super::types::EntitlementBinding,
    ) -> bool {
        use super::types::{EntitlementBinding, ProbeOutcome};
        match binding {
            EntitlementBinding::NoMappingDeclared => true,
            EntitlementBinding::Mapped { subset, .. } => {
                let Some(probe) = &self.config.entitlement_probe else {
                    return false;
                };
                matches!(probe.probe(subset), ProbeOutcome::Granted)
            }
        }
    }

    pub(crate) fn entitlement_ok(&self, reg: &RegistrationRecord) -> bool {
        self.entitlement_ok_binding(&reg.entitlement)
    }

    /// Expected stamp for the finisher (C1 conjunct (3)),
    /// sourced from the engaged handle / handle-currency probe
    /// (handle-presented) or the durable latch (handle-less) —
    /// never from the M7 validity generation, never from the
    /// finish sample itself. `None` ⇒ fail closed typed.
    pub(crate) fn expected_stamp_for(&self, identity: &FetchIdentity) -> Option<StampExpectation> {
        match &identity.scope {
            ScopeIdentity::Handle { namespace } => {
                let handle = lock_state(self).handle.clone();
                if let Some(h) = handle {
                    if h.namespace() == namespace.as_str() {
                        let g = self
                            .config
                            .handle_currency
                            .as_ref()
                            .map(|p| p.durable_generation(&h))
                            .unwrap_or_else(|| h.durable_generation());
                        return Some(StampExpectation::HandleGeneration(g));
                    }
                }
                self.config
                    .handle_currency
                    .as_ref()
                    .and_then(|p| p.durable_generation_for(namespace))
                    .map(StampExpectation::HandleGeneration)
            }
            ScopeIdentity::HandleLess { .. } => self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .trigger_states()
                        .into_iter()
                        .filter(|s| s.identity == *identity)
                        .filter_map(|s| s.latch)
                        .next()
                        .map(|l| StampExpectation::DeclaredStamp(l.stamp)))
                })
                .ok()
                .flatten(),
        }
    }

    /// Fire every spec of `kind` for one registration (duty-12
    /// host events and duty-7 entitlement transitions share
    /// this path): fired_atNow, TTL stamp record atomically in
    /// the same tx. Returns true iff any spec matched.
    fn fire_trigger_specs(
        &self,
        reg: &RegistrationRecord,
        kind: &TriggerKind,
        now: i64,
    ) -> Result<bool, PlanError> {
        let wall = self.config.clock.wall_ms();
        let election = self.election_for(StampClass::TriggerTtl);
        let mut matched = false;
        self.fenced_store.transact(|tx| {
            let mut states = tx.trigger_states();
            for (i, spec) in reg.triggers.iter().enumerate() {
                if &spec.kind != kind {
                    continue;
                }
                if matches!(spec.kind, TriggerKind::PeriodicRefire { .. }) {
                    continue;
                }
                matched = true;
                let ttl_expires = spec.ttl_ms.map(|ttl| now.saturating_add(ttl));
                if let Some(ttl) = spec.ttl_ms {
                    Self::put_stamp(
                        tx,
                        StampClass::TriggerTtl,
                        format!(
                            "{}:{}",
                            reg.identity.registration_id(reg.episode_nonce).0,
                            i
                        ),
                        now,
                        wall,
                        ttl,
                        election,
                        None,
                    )?;
                }
                let state = states
                    .iter_mut()
                    .find(|s| s.identity == reg.identity && s.spec_index == i);
                match state {
                    Some(s) => {
                        s.fired_at_virtual_ms = Some(now);
                        s.ttl_expires_virtual_ms = ttl_expires;
                        s.consumed = false;
                    }
                    None => {
                        states.push(TriggerState {
                            identity: reg.identity.clone(),
                            spec_index: i,
                            fired_at_virtual_ms: Some(now),
                            ttl_expires_virtual_ms: ttl_expires,
                            latch: None,
                            consumed: false,
                        });
                    }
                }
            }
            for state in states.iter().filter(|s| s.identity == reg.identity) {
                tx.put_trigger_state(state).map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        })?;
        Ok(matched)
    }

    /// Duty 7 entitlement revalidation (§12): probe each mapped
    /// subset once per turn (cadence = the turn, bounded by the
    /// declared probe-cost bound and charged per call);
    /// Granted→not-granted fires `OnEntitlementLoss`,
    /// not-granted→Granted fires `OnEntitlementGain`, per-subset
    /// previous outcome durable (rotation of the record
    /// namespace under the same subset+Granted is not a loss).
    /// Sessions whose snapshot binding is not granted are
    /// revoked this turn.
    fn duty_entitlement_revalidation(&self, now: i64) {
        let regs = self.registrations();
        let sessions = self.sessions();
        use super::types::EntitlementBinding;
        let mut subsets: Vec<String> = Vec::new();
        let mut collect = |binding: &EntitlementBinding| {
            if let EntitlementBinding::Mapped { subset, .. } = binding {
                if !subsets.contains(subset) {
                    subsets.push(subset.clone());
                }
            }
        };
        for reg in &regs {
            collect(&reg.entitlement);
        }
        for session in &sessions {
            collect(&session.entitlement);
        }
        if let Some(probe) = self.config.entitlement_probe.clone() {
            let max_calls = self.config.budget.probe_cost_bound.max_probe_calls_per_turn;
            let cost = self.config.budget.probe_cost_bound.cost_units_per_call;
            let mut calls: u32 = 0;
            for subset in &subsets {
                if max_calls > 0 && calls >= max_calls {
                    break;
                }
                calls += 1;
                let granted = matches!(probe.probe(subset), ProbeOutcome::Granted);
                let transition: Option<TriggerKind> = self
                    .fenced_store
                    .transact(|tx| {
                        let mut counters = tx.counters();
                        counters.probe_cost_units_spent =
                            counters.probe_cost_units_spent.saturating_add(cost);
                        let prev = counters
                            .entitlement_prev_outcome
                            .iter()
                            .find(|(s, _)| s == subset)
                            .map(|(_, g)| *g);
                        if let Some(slot) = counters
                            .entitlement_prev_outcome
                            .iter_mut()
                            .find(|(s, _)| s == subset)
                        {
                            slot.1 = granted;
                        } else {
                            counters
                                .entitlement_prev_outcome
                                .push((subset.clone(), granted));
                        }
                        tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                        Ok::<Option<TriggerKind>, PlanError>(match (prev, granted) {
                            (Some(true), false) => Some(TriggerKind::OnEntitlementLoss),
                            (Some(false), true) => Some(TriggerKind::OnEntitlementGain),
                            _ => None,
                        })
                    })
                    .unwrap_or(None);
                if let Some(kind) = transition {
                    for reg in &regs {
                        if matches!(
                            &reg.entitlement,
                            EntitlementBinding::Mapped { subset: s, .. } if s == subset
                        ) && !reg.episode_terminal
                        {
                            let _ = self.fire_trigger_specs(reg, &kind, now);
                        }
                    }
                }
            }
        }
        // Session revocation pass (snapshot bindings).
        let mut revoked_identities: Vec<FetchIdentity> = Vec::new();
        for session in &sessions {
            if matches!(
                session.state,
                SessionState::Revoked | SessionState::Complete | SessionState::Failed
            ) {
                continue;
            }
            if !self.entitlement_ok_binding(&session.entitlement)
                && !revoked_identities.contains(&session.identity)
            {
                revoked_identities.push(session.identity.clone());
            }
        }
        for identity in revoked_identities {
            if let Some(reg) = regs
                .iter()
                .find(|r| r.identity == identity && !r.episode_terminal)
            {
                self.revoke_sessions_for(reg);
            }
        }
    }

    fn record_violation_once(
        &self,
        kind: super::types::ViolationKind,
        identity: Option<FetchIdentity>,
        detail: &str,
        now: i64,
    ) {
        let _ = self.fenced_store.transact(|tx| {
            if tx
                .violations()
                .iter()
                .any(|v| v.kind == kind && v.detail == detail)
            {
                return Ok::<(), PlanError>(());
            }
            tx.put_violation(&ViolationRecord {
                kind,
                identity,
                detail: detail.to_string(),
                recorded_at_virtual_ms: now,
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        });
    }

    /// Duty 9 foreign-claim detection (I1.1′): attempt executor
    /// attribution vs bound/configured sets, over ALL attempts
    /// (finished foreign claims remain visible). Delegated:
    /// worker id vs the registration's bound/configured worker.
    fn duty_foreign_claim_detection(&self, now: i64) {
        use super::types::ViolationKind;
        let load_id = self
            .config
            .load_executor
            .as_ref()
            .map(|e| e.executor_id().to_string());
        let transfer_id = self
            .config
            .transfer_executor
            .as_ref()
            .map(|e| e.executor_id().to_string());
        let regs = self.registrations();
        let sessions = self.sessions();
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.works_ledger()))
            .unwrap_or_default();
        for attempt in self.attempts() {
            let Some(entry) = ledger.iter().find(|e| e.work_id == attempt.work_id) else {
                continue;
            };
            let Some(reg) = Self::find_registration_for_episode(&regs, &entry.episode) else {
                continue;
            };
            let is_bulk = sessions.iter().any(|s| s.identity == reg.identity);
            let expected: Option<String> = reg.executor_id.clone().or_else(|| {
                if reg.shape == super::types::ExecutionShape::Delegated || is_bulk {
                    transfer_id.clone()
                } else {
                    load_id.clone()
                }
            });
            let foreign = match &expected {
                Some(exp) => exp != &attempt.executor_id,
                None => true,
            };
            if foreign {
                self.record_violation_once(
                    ViolationKind::ForeignClaim,
                    Some(reg.identity.clone()),
                    &attempt.attempt_id,
                    now,
                );
            }
        }
        for work in self.works() {
            if let Some(worker) = &work.delegated_worker_id {
                let reg = ledger
                    .iter()
                    .find(|e| e.work_id == work.work_id)
                    .and_then(|e| Self::find_registration_for_episode(&regs, &e.episode));
                let expected = reg
                    .as_ref()
                    .and_then(|r| r.executor_id.clone())
                    .or_else(|| transfer_id.clone());
                let foreign = match &expected {
                    Some(exp) => exp != worker,
                    None => true,
                };
                if foreign {
                    self.record_violation_once(
                        ViolationKind::ForeignClaim,
                        reg.as_ref().map(|r| r.identity.clone()),
                        &work.work_id,
                        now,
                    );
                }
            }
        }
    }

    /// Duty 10 token polling (I1.1′): a delta in the sampled
    /// interval `(sample, now]` is attributable iff it contains
    /// a planner arm CLAIMED in the interval (finished or
    /// live — claim samples are durable), a bootstrap-epoch
    /// window overlap, a planner scope transition, or a
    /// local-baseline re-basing epoch (interval-scoped
    /// `declared_local_baseline`). Anything else is a foreign
    /// bump: violation + durable evidence refusal, cleared
    /// only at an evidence-success finish.
    fn duty_token_polling(&self, now: i64) {
        use super::types::ViolationKind;
        let interval = self.config.engagement.token_poll_interval_ms;
        {
            let mut st = lock_state(self);
            if let Some(last) = st.last_token_poll_virtual_ms {
                if interval > 0 && now.saturating_sub(last) < interval {
                    return;
                }
            }
            st.last_token_poll_virtual_ms = Some(now);
        }
        let regs = self.registrations();
        let attempts = self.attempts();
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.works_ledger()))
            .unwrap_or_default();
        let claim_samples = self
            .fenced_store
            .transact(|tx| Ok(tx.claim_samples()))
            .unwrap_or_default();
        let counters = self
            .fenced_store
            .transact(|tx| Ok(tx.counters()))
            .unwrap_or_default();
        let work_identity = |work_id: &str| -> Option<FetchIdentity> {
            ledger
                .iter()
                .find(|e| e.work_id == work_id)
                .map(|e| e.episode.identity.clone())
        };
        let (transition_at, local_epoch) = {
            let st = lock_state(self);
            (
                st.last_scope_transition_virtual_ms,
                st.last_local_baseline_epoch_virtual_ms,
            )
        };
        for reg in &regs {
            if reg.episode_terminal {
                continue;
            }
            let Some(probe) = self.probe_for(&reg.identity) else {
                continue;
            };
            let current = probe.current_token();
            let stored = self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .token_samples()
                        .into_iter()
                        .find(|s| s.identity == reg.identity))
                })
                .unwrap_or_default();
            let Some(sample) = stored else {
                let _ = self.fenced_store.transact(|tx| {
                    tx.put_token_sample(&super::types::TokenSample {
                        identity: reg.identity.clone(),
                        token: current,
                        sampled_at_virtual_ms: now,
                    })
                    .map_err(|_| PlanError::Store)?;
                    Ok::<(), PlanError>(())
                });
                continue;
            };
            if current == sample.token {
                continue;
            }
            let since = sample.sampled_at_virtual_ms;
            let in_interval = |t: i64| t > since && t <= now;
            // Claimed-in-interval arms (durable claim samples;
            // outcome irrelevant — a finished own arm counts).
            let claimed_attributable = claim_samples.iter().any(|s| {
                in_interval(s.claimed_at_virtual_ms)
                    && work_identity(&s.work_id).as_ref() == Some(&reg.identity)
            });
            // Live-attempt fallback: an arm claimed before the
            // interval but still live (its activation may land
            // in this interval; finish re-baselines on success).
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            let live_attributable = attempts
                .iter()
                .any(|a| a.work_id == work_id && a.outcome.is_none());
            // Bootstrap-epoch term: interval overlaps the
            // durable [opened, closed) window.
            let bootstrap_attributable = match counters.bootstrap_window_opened_at_virtual_ms {
                Some(opened) => {
                    opened <= now
                        && counters
                            .bootstrap_window_closed_at_virtual_ms
                            .map(|c| c > since)
                            .unwrap_or(true)
                        && (counters.bootstrap_window_open
                            || opened > since
                            || counters
                                .bootstrap_window_closed_at_virtual_ms
                                .map(|c| c > since)
                                .unwrap_or(false))
                }
                None => false,
            };
            let transition_expected = transition_at.is_some_and(in_interval);
            let local_expected = self.config.declared_local_baseline.contains(&reg.identity)
                && local_epoch.is_some_and(in_interval);
            if !(claimed_attributable
                || live_attributable
                || bootstrap_attributable
                || transition_expected
                || local_expected)
            {
                self.record_violation_once(
                    ViolationKind::ForeignTokenBump,
                    Some(reg.identity.clone()),
                    &format!(
                        "{}:{}",
                        reg.identity.registration_id(reg.episode_nonce).0,
                        since
                    ),
                    now,
                );
                self.evidence_refuse(&Self::evidence_key(&reg.identity));
            }
            let _ = self.fenced_store.transact(|tx| {
                tx.put_token_sample(&super::types::TokenSample {
                    identity: reg.identity.clone(),
                    token: current,
                    sampled_at_virtual_ms: now,
                })
                .map_err(|_| PlanError::Store)?;
                Ok::<(), PlanError>(())
            });
        }
    }

    /// Duty 11 anchor/occurrence enumeration (I1.1′): unplanned
    /// fetch-shaped anchors stand (frozen cancel refuses them);
    /// unplanned fetch occurrences are cancelled where
    /// performable. Non-fetch works in the same store are never
    /// flagged.
    fn duty_anchor_enumeration(&self, now: i64) {
        use super::types::ViolationKind;
        let interval = self.config.engagement.anchor_enumeration_interval_ms;
        {
            let mut st = lock_state(self);
            if let Some(last) = st.last_anchor_scan_virtual_ms {
                if interval > 0 && now.saturating_sub(last) < interval {
                    return;
                }
            }
            st.last_anchor_scan_virtual_ms = Some(now);
        }
        let expected: HashSet<String> = self
            .fenced_store
            .transact(|tx| Ok(tx.works_ledger()))
            .unwrap_or_default()
            .iter()
            .map(|e| e.work_id.clone())
            .collect();
        let fetch_shaped = |work: &WorkRecord| {
            work.source_event
                .as_ref()
                .is_some_and(|k| k.source == "fetch_orchestration")
        };
        for work in self.works() {
            if !fetch_shaped(&work) {
                continue;
            }
            if work.is_periodic_anchor {
                self.record_violation_once(
                    ViolationKind::UnplannedAnchor,
                    None,
                    &work.work_id,
                    now,
                );
                continue;
            }
            if expected.contains(&work.work_id) {
                continue;
            }
            let detail = work.work_id.clone();
            let _ = self.coordinator.cancel_work(&work.work_id);
            self.record_violation_once(ViolationKind::UnplannedAnchor, None, &detail, now);
        }
    }

    /// Duty 8 blob orphan scan (I4.3′): blobs no live session
    /// record references are re-purged (crash between purge-bytes
    /// and Revoked-record leftovers). Declared cadence.
    pub(crate) fn orphan_scan_inner(&self, now: i64) {
        let interval = self.config.engagement.orphan_scan_interval_ms;
        {
            let mut st = lock_state(self);
            if let Some(last) = st.last_orphan_scan_virtual_ms {
                if interval > 0 && now.saturating_sub(last) < interval {
                    return;
                }
            }
            st.last_orphan_scan_virtual_ms = Some(now);
        }
        if self.config.blob_store.is_none() {
            return;
        }
        let referenced: HashSet<(String, String)> = self
            .sessions()
            .iter()
            .flat_map(|s| {
                s.committed_chunks
                    .iter()
                    .map(move |c| (s.session_id.clone(), c.digest.clone()))
            })
            .collect();
        let _ = self.blob_apply(&|tx| {
            for (sid, digest) in tx.chunk_keys() {
                if !referenced.contains(&(sid.clone(), digest.clone())) {
                    tx.delete_chunk(&sid, &digest)
                        .map_err(|_| PlanError::Store)?;
                }
            }
            Ok::<(), PlanError>(())
        });
    }

    pub(crate) fn tombstone_and_request(
        &self,
        reg: &RegistrationRecord,
        reason: CancelReason,
        now: i64,
    ) -> bool {
        let key = TombstoneKey::RegistrationId(reg.identity.registration_id(reg.episode_nonce));
        let written = self
            .fenced_store
            .transact(|tx| {
                if tx.tombstones().iter().any(|t| t.key == key) {
                    return Ok(false);
                }
                tx.put_tombstone(&Tombstone {
                    key: key.clone(),
                    reason,
                    recorded_at_virtual_ms: now,
                })
                .map_err(|_| PlanError::Store)?;
                Ok(true)
            })
            .unwrap_or(false);
        let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
        self.request_arm_cancellation(reg, &work_id);
        written
    }

    /// Revocation purge (§7.2/I4.3′): bump the session
    /// generation, purge bytes then record `Revoked`, and
    /// retract via the scope invalidater when wired (never
    /// per-session blanking of other scopes).
    fn revoke_sessions_for(&self, reg: &RegistrationRecord) {
        let sessions: Vec<SessionRecord> = self
            .sessions()
            .into_iter()
            .filter(|s| s.identity == reg.identity)
            .collect();
        for session in &sessions {
            let digests: Vec<String> = session
                .committed_chunks
                .iter()
                .map(|c| c.digest.clone())
                .collect();
            let session_id = session.session_id.clone();
            let _ = self.blob_apply(&|tx| {
                for digest in &digests {
                    tx.delete_chunk(&session_id, digest)
                        .map_err(|_| PlanError::Store)?;
                }
                Ok::<(), PlanError>(())
            });
        }
        let _ = self.fenced_store.transact(|tx| {
            let current = tx.sessions();
            for s in current.iter().filter(|s| s.identity == reg.identity) {
                let mut next = s.clone();
                next.session_generation = next.session_generation.saturating_add(1);
                next.recorded_attempt_generation = u64::MAX;
                next.state = SessionState::Revoked;
                next.committed_chunks.clear();
                next.committed_bytes = 0;
                tx.put_session(&next).map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        });
        if let Some(invalidator) = &self.config.scope_invalidater {
            let _ = invalidator.invalidate_scope(reg.identity.validity_scope());
        }
    }
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    /// R3 (fetch-timing contract): yield one lower-class slot occupant to
    /// higher-priority admission pressure. General rule: only preempt
    /// Bulk/Background occupants for Critical/Foreground candidates.
    /// Uses existing cancellation+finish paths (no ad-hoc slot counter
    /// mutation). Returns true if a preemption was completed.
    fn preempt_lower_slot_occupant(&self, candidate_effective: FetchClass, now: i64) -> bool {
        if !matches!(
            candidate_effective,
            FetchClass::Critical | FetchClass::Foreground
        ) {
            return false;
        }
        let regs = self.registrations();
        let attempts = self.attempts();
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.attempt_ledger()))
            .unwrap_or_default();
        let mut best: Option<(
            FetchClass,
            u64,
            RegistrationRecord,
            String,
            crate::lifecycle::AttemptRecord,
        )> = None;
        for att in attempts.iter().filter(|a| a.outcome.is_none()) {
            let Some(entry) = ledger.iter().find(|e| e.attempt_id == att.attempt_id) else {
                continue;
            };
            let Some(reg) = regs
                .iter()
                .find(|r| deterministic_work_id(&r.identity, r.episode_nonce) == entry.work_id)
            else {
                continue;
            };
            let charged = self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .claim_samples()
                        .into_iter()
                        .find(|s| s.attempt_id == att.attempt_id)
                        .map(|s| s.charged_class))
                })
                .ok()
                .flatten()
                .unwrap_or(reg.declared_class);
            if !matches!(charged, FetchClass::Bulk | FetchClass::Background) {
                continue;
            }
            if charged.index() <= candidate_effective.index() {
                continue;
            }
            let dominated = match &best {
                None => true,
                Some((bc, bseq, _, _, _)) => {
                    charged.index() > bc.index() || (charged == *bc && reg.seq < *bseq)
                }
            };
            if dominated {
                best = Some((
                    charged,
                    reg.seq,
                    reg.clone(),
                    entry.work_id.clone(),
                    att.clone(),
                ));
            }
        }
        let Some((_class, _seq, reg, work_id, attempt)) = best else {
            return false;
        };

        // Durable tombstone + cancellation request (existing path).
        self.tombstone_and_request(&reg, CancelReason::Preempted, now);
        self.request_arm_cancellation(&reg, &work_id);

        // Finish lifecycle attempt as Interrupted so normal M8
        // record_attempt_outcome can release slot/counters.
        let finished = self.coordinator.finish_attempt_at(
            &attempt.attempt_id,
            &attempt.executor_id,
            attempt.ownership_generation,
            crate::lifecycle::AttemptOutcome::Interrupted,
            false,
            now,
        );
        match finished {
            Ok(_) => {
                let recorded = self.record_attempt_outcome(&attempt.attempt_id, &work_id, true);
                self.mark_episode_terminal(&reg);
                self.consume_triggers(&reg.identity);
                eprintln!("PREEMPT ok recorded={recorded}");
                true
            }
            Err(crate::lifecycle::LifecycleError::OutcomeAlreadyRecorded) => {
                let _ = self.record_attempt_outcome(&attempt.attempt_id, &work_id, false);
                true
            }
            Err(e) => {
                self.record_violation(
                    ViolationKind::FenceRejected,
                    Some(reg.identity.clone()),
                    &format!("preempt finish failed: {e:?}"),
                );
                false
            }
        }
    }

    /// §14 step (0)/(0b) reconciliation: every tombstoned
    /// non-terminal work is `cancel_work`ed or confirmed
    /// terminal. Fallbacks: live-claimed in the window
    /// (`cancel_work` refuses) → re-apply (1)–(3) and record the
    /// foreign claim as an I1.1′ violation; already-completed in
    /// the window → cancellation impossible, record a violation.
    /// Returns the number of tombstones discharged/confirmed.
    pub(crate) fn reconcile_tombstones(&self, now: i64) -> Result<usize, PlanError> {
        let tombstones = self
            .fenced_store
            .transact(|tx| Ok(tx.tombstones()))
            .unwrap_or_default();
        if tombstones.is_empty() {
            return Ok(0);
        }
        let regs = self.registrations();
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.works_ledger()))
            .unwrap_or_default();
        let attempts = self.attempts();
        let mut discharged = 0usize;
        for tombstone in &tombstones {
            let (work_id, reg) = match &tombstone.key {
                TombstoneKey::RegistrationId(reg_id) => {
                    let Some(reg) = Self::resolve_registration(&regs, reg_id) else {
                        continue;
                    };
                    (
                        deterministic_work_id(&reg.identity, reg.episode_nonce),
                        Some(reg),
                    )
                }
                TombstoneKey::WorkId(wid) => {
                    let episode = ledger
                        .iter()
                        .find(|e| &e.work_id == wid)
                        .map(|e| e.episode.clone());
                    let reg =
                        episode.and_then(|ep| Self::find_registration_for_episode(&regs, &ep));
                    (wid.clone(), reg)
                }
            };
            let Some(work) = self.work_of(&work_id) else {
                continue;
            };
            if is_terminal_work(work.state) {
                if work.state == WorkState::ResolvedCompleted {
                    // Completed in the window: cancellation is
                    // impossible; record the violation exactly
                    // once per work (deduped, then discharged).
                    self.record_violation_once(
                        ViolationKind::ForeignClaim,
                        reg.as_ref().map(|r| r.identity.clone()),
                        &format!("completed-in-window:{work_id}"),
                        now,
                    );
                }
                if let Some(r) = &reg {
                    self.mark_episode_terminal(r);
                }
                let key = tombstone.key.clone();
                let _ = self
                    .fenced_store
                    .transact(|tx| tx.remove_tombstone(&key).map_err(|_| PlanError::Store));
                discharged += 1;
                continue;
            }
            let live = attempts
                .iter()
                .find(|a| a.work_id == work_id && a.outcome.is_none());
            if let Some(live_attempt) = live {
                // Live-claimed fallback: re-apply (1)–(3).
                if let Some(reg) = &reg {
                    self.request_arm_cancellation(reg, &work_id);
                }
                // Duty-9 attribution (§5.2): foreign iff the
                // claim instance differs, or the attempt's
                // executor is not the bound/configured executor
                // for this registration's shape.
                let expected_executor = reg.as_ref().and_then(|r| {
                    r.executor_id.clone().or_else(|| {
                        let is_bulk = self.sessions().iter().any(|s| s.identity == r.identity);
                        if is_bulk {
                            self.config
                                .transfer_executor
                                .as_ref()
                                .map(|e| e.executor_id().to_string())
                        } else {
                            self.config
                                .load_executor
                                .as_ref()
                                .map(|e| e.executor_id().to_string())
                        }
                    })
                });
                let foreign = live_attempt.claim_instance != self.coordinator.instance_id()
                    || expected_executor
                        .is_some_and(|expected| expected != live_attempt.executor_id);
                if foreign {
                    self.record_violation_once(
                        ViolationKind::ForeignClaim,
                        reg.as_ref().map(|r| r.identity.clone()),
                        &format!(
                            "foreign-claim-in-window:{}:{}",
                            work_id, live_attempt.attempt_id
                        ),
                        now,
                    );
                }
                continue;
            }
            // Delegated InProgress works: `cancel_work` refuses
            // (frozen) and the loop never calls it there (§14).
            if work.delegated_module.is_some() && work.state == WorkState::InProgress {
                continue;
            }
            match self.coordinator.cancel_work(&work_id) {
                Ok(_) => {
                    // Terminalization + tombstone discharge:
                    // mark the episode terminal and REMOVE the
                    // tombstone so reconciliation never re-fires.
                    if let Some(r) = &reg {
                        self.mark_episode_terminal(r);
                    }
                    let key = tombstone.key.clone();
                    let _ = self
                        .fenced_store
                        .transact(|tx| tx.remove_tombstone(&key).map_err(|_| PlanError::Store));
                    discharged += 1;
                }
                Err(LifecycleError::NotFound) => {
                    let key = tombstone.key.clone();
                    let _ = self
                        .fenced_store
                        .transact(|tx| tx.remove_tombstone(&key).map_err(|_| PlanError::Store));
                    discharged += 1;
                }
                Err(_) => {}
            }
        }
        Ok(discharged)
    }

    /// §14 normative cancellation: (1) durable tombstone BEFORE
    /// requesting arm cancel, (2) executor/coordinator cancel
    /// request, (3) immediate discharge attempt (the loop's
    /// duty 5 re-checks at the declared cadence).
    pub(crate) fn cancel_inner(
        &self,
        reg_id: &RegistrationId,
        reason: CancelReason,
    ) -> Result<CancelOutcome, PlanError> {
        self.ensure_epoch_current()?;
        let _gate = self.turn_gate_lock();
        let regs = self.registrations();
        let reg = Self::resolve_registration(&regs, reg_id).ok_or(PlanError::NotFound)?;
        let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
        let already = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .tombstones()
                    .iter()
                    .any(|t| t.key == TombstoneKey::RegistrationId(reg_id.clone())))
            })
            .unwrap_or(false);
        if already {
            return Ok(CancelOutcome::AlreadyRecorded);
        }
        if let Some(work) = self.work_of(&work_id) {
            if is_terminal_work(work.state) {
                self.mark_episode_terminal(&reg);
                return Ok(CancelOutcome::AlreadyTerminal);
            }
        }
        let now = self.advance_virtual();
        // (1) tombstone, then (2) request (inside tombstone_and_request).
        self.tombstone_and_request(&reg, reason, now);
        // Session disposition: revocation purges (§7.2); other
        // reasons pause (resumability preserved, I4.5).
        if reason == CancelReason::Revocation {
            self.revoke_sessions_for(&reg);
        } else {
            let _ = self.fenced_store.transact(|tx| {
                let current = tx.sessions();
                for s in current.iter().filter(|s| s.identity == reg.identity) {
                    if !matches!(
                        s.state,
                        SessionState::Complete
                            | SessionState::Failed
                            | SessionState::Revoked
                            | SessionState::Abandoned
                    ) {
                        let mut next = s.clone();
                        next.state = SessionState::Paused;
                        tx.put_session(&next).map_err(|_| PlanError::Store)?;
                    }
                }
                Ok::<(), PlanError>(())
            });
            if reason == CancelReason::HostAbandonment {
                let _ = self.fenced_store.transact(|tx| {
                    let current = tx.sessions();
                    for s in current.iter().filter(|s| s.identity == reg.identity) {
                        if s.state == SessionState::Paused {
                            let mut next = s.clone();
                            next.state = SessionState::Abandoned;
                            tx.put_session(&next).map_err(|_| PlanError::Store)?;
                        }
                    }
                    Ok::<(), PlanError>(())
                });
            }
        }
        // (3) discharge now where no live attempt remains; the
        // loop re-checks every turn.
        let _ = self.reconcile_tombstones(now);
        Ok(CancelOutcome::Tombstoned)
    }

    /// I6.3′ supersede sequence: tombstone the predecessor
    /// (reason `Supersede`), request arm cancellation, await
    /// its finish (lease expiry through the frozen surface
    /// bounds the wait for a zombie arm), discharge, mark the
    /// predecessor episode terminal, THEN register the fresh
    /// fetch. A freshness-unsatisfied waiter never attaches
    /// (identity equality at attach includes freshness).
    pub(crate) fn supersede_inner(
        &self,
        old_id: &RegistrationId,
        fresh: RegistrationRecord,
    ) -> Result<RegistrationId, PlanError> {
        self.ensure_epoch_current()?;
        let _gate = self.turn_gate_lock();
        let regs = self.registrations();
        let old = Self::resolve_registration(&regs, old_id).ok_or(PlanError::NotFound)?;
        let work_id = deterministic_work_id(&old.identity, old.episode_nonce);
        let now = self.advance_virtual();
        self.tombstone_and_request(&old, CancelReason::Supersede, now);
        // Await finish: expire any zombie arm past its lease
        // (lease expiry + expire_claims required before
        // supersede unblocks, I8.1′), recording consumption
        // exactly once via the diff.
        for _ in 0..3 {
            let live = self
                .attempts()
                .iter()
                .any(|a| a.work_id == work_id && a.outcome.is_none());
            if !live {
                break;
            }
            let expiry_now = now.saturating_add(
                self.config.engagement.arm_lease_ms[old.declared_class.index()]
                    .max(0)
                    .saturating_add(1),
            );
            let before = self.attempts();
            let _ = self.coordinator.expire_claims(expiry_now);
            let after = self.attempts();
            self.record_interrupted_diff(&before, &after);
        }
        if self
            .attempts()
            .iter()
            .any(|a| a.work_id == work_id && a.outcome.is_none())
        {
            return Err(PlanError::SupersedePending);
        }
        let _ = self.reconcile_tombstones(now);
        if let Some(work) = self.work_of(&work_id) {
            if is_terminal_work(work.state) {
                self.mark_episode_terminal(&old);
            }
        }
        self.register_inner(fresh)
    }

    /// §14/C15 scope close: records the elected policy durably
    /// per scope; `Cancel` additionally tombstones affected
    /// registrations; `Transfer` for fetch works is refused
    /// typed (no `serialization_authority` declared, §14).
    /// `Drain` uses the frozen close marking (the
    /// `begin_drain` deadline/fallback arguments have no home in
    /// this signature — deviation flagged at §14 wiring).
    pub(crate) fn close_scope_inner(
        &self,
        scope: &str,
        policy: ClosurePolicy,
    ) -> Result<(), PlanError> {
        if policy == ClosurePolicy::Transfer {
            return Err(PlanError::ScopeTransferUnsupported);
        }
        self.coordinator
            .begin_close(scope, policy)
            .map_err(PlanError::from)?;
        self.fenced_store.transact(|tx| {
            tx.put_scope_close_policy(scope, policy)
                .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })?;
        if policy == ClosurePolicy::Cancel {
            let now = self.advance_virtual();
            let regs = self.registrations();
            for reg in regs
                .iter()
                .filter(|r| r.identity.validity_scope() == scope && !r.episode_terminal)
            {
                self.tombstone_and_request(reg, CancelReason::ScopeClose, now);
            }
            let _ = self.reconcile_tombstones(now);
        }
        Ok(())
    }

    /// §14/C15 rotation-by-Invalidate+restamp: advance the
    /// scope's validity first, then `restamp_validity` per live
    /// work — only where `restamp_on_rotate` is declared.
    /// Adoption never restamps. Returns works restamped.
    pub(crate) fn rotate_scope_inner(&self, scope: &str) -> Result<usize, PlanError> {
        self.coordinator
            .advance_validity_generation(scope)
            .map_err(PlanError::from)?;
        let regs = self.registrations();
        let mut count = 0usize;
        for reg in regs
            .iter()
            .filter(|r| r.identity.validity_scope() == scope && r.restamp_on_rotate)
        {
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            if let Some(work) = self.work_of(&work_id) {
                if is_terminal_work(work.state) {
                    continue;
                }
            } else {
                continue;
            }
            if self.coordinator.restamp_validity(&work_id).is_ok() {
                count += 1;
            } else {
                self.record_violation_once(
                    ViolationKind::FenceRejected,
                    Some(reg.identity.clone()),
                    &format!("restamp-failed:{work_id}"),
                    self.advance_virtual(),
                );
            }
        }
        Ok(count)
    }

    /// §13 `can_retry` coupling query: `None` (no episode) means
    /// the caller must NOT suppress retry.
    pub(crate) fn episode_state_inner(&self, identity: &FetchIdentity) -> Option<EpisodeState> {
        let regs = self.registrations();
        // Prefer a non-terminal registration, latest nonce.
        let reg = regs
            .iter()
            .filter(|r| &r.identity == identity)
            .max_by_key(|r| (r.episode_nonce, !r.episode_terminal))?;
        let counters = self.fenced_store.transact(|tx| Ok(tx.counters())).ok()?;
        if Self::episode_exhausted(&counters, reg) {
            Some(EpisodeState::Exhausted)
        } else {
            Some(EpisodeState::RetriesRemain)
        }
    }
}

impl<S: PlanStore, L: LifecycleStore> PlannerInner<S, L> {
    fn probe_for(&self, identity: &FetchIdentity) -> Option<Arc<dyn super::types::QueryProbe>> {
        self.config
            .query_probes
            .iter()
            .find(|(id, _)| id == identity)
            .map(|(_, p)| p.clone())
    }

    /// Current latch stamp for a registration (§5.2 duty 12):
    /// handle-presented from the engaged handle / currency
    /// probe only (`None` when neither can source it — the M7
    /// validity generation is never substituted), handle-less
    /// from the atomic declared stamp in the finisher sample.
    fn current_latch(&self, reg: &RegistrationRecord) -> Option<LatchStamp> {
        match &reg.identity.scope {
            ScopeIdentity::Handle { namespace } => {
                let handle = lock_state(self).handle.clone();
                let (generation, owner_epoch) = match handle {
                    Some(h) if h.namespace() == namespace.as_str() => {
                        let generation_val = self
                            .config
                            .handle_currency
                            .as_ref()
                            .map(|p| p.durable_generation(&h))
                            .unwrap_or_else(|| h.durable_generation());
                        let epoch = self
                            .config
                            .handle_currency
                            .as_ref()
                            .map(|p| p.owner_epoch(&h))
                            .unwrap_or_else(|| h.owner_epoch());
                        (generation_val, epoch)
                    }
                    _ => {
                        let generation_val = self
                            .config
                            .handle_currency
                            .as_ref()
                            .and_then(|p| p.durable_generation_for(namespace))?;
                        let epoch = self
                            .config
                            .handle_currency
                            .as_ref()
                            .and_then(|p| p.owner_epoch_for(namespace))
                            .unwrap_or(0);
                        (generation_val, epoch)
                    }
                };
                Some(LatchStamp {
                    scope_string: namespace.clone(),
                    generation,
                    owner_epoch,
                    stamp: generation,
                })
            }
            ScopeIdentity::HandleLess { identity, .. } => {
                let probe = self.probe_for(&reg.identity)?;
                let sample = probe.sample_at_finish(&StampExpectation::DeclaredStamp(0));
                let stamp = sample.declared_stamp?;
                Some(LatchStamp {
                    scope_string: identity.clone(),
                    generation: stamp,
                    owner_epoch: 0,
                    stamp,
                })
            }
        }
    }

    /// Host trigger event entry (the design's duty-12 kinds are
    /// host events; no event surface existed in WP1 types, so
    /// WP3 adds this entry): records the fire durably (fired_at,
    /// TTL expiry, TriggerTtl stamp record) in one plan tx for
    /// every spec of the given kind. Returns true iff any spec
    /// matched.
    pub(crate) fn notify_trigger_inner(
        &self,
        identity: &FetchIdentity,
        kind: &TriggerKind,
    ) -> Result<bool, PlanError> {
        self.ensure_epoch_current()?;
        let regs = self.registrations();
        let Some(reg) = regs
            .iter()
            .filter(|r| &r.identity == identity)
            .max_by_key(|r| r.episode_nonce)
            .cloned()
        else {
            return Err(PlanError::NotFound);
        };
        let now = self.advance_virtual();
        self.fire_trigger_specs(&reg, kind, now)
    }

    /// Signal gates (duty 12, gates-fresh): a stale snapshot
    /// degrades conservative — treated as metered / below
    /// minimum, never unbounded. No probe wired ⇒ conservative
    /// fail for gated specs. Freshness bound: the snapshot's
    /// monotonic stamp must be within `token_poll_interval_ms`
    /// of the host monotonic now (no dedicated bound field
    /// exists in WP1 types — deviation).
    fn gates_pass(&self, spec: &super::types::TriggerSpec) -> bool {
        if spec.gates.is_empty() {
            return true;
        }
        let Some(probe) = &self.config.signal_probe else {
            return false;
        };
        let snap = probe.snapshot();
        let mono_now = self.config.clock.monotonic_ms();
        let fresh = snap.monotonic_stamp_ms <= mono_now
            && mono_now - snap.monotonic_stamp_ms
                <= self.config.engagement.token_poll_interval_ms.max(0);
        if !fresh {
            return false;
        }
        for gate in &spec.gates {
            let ok = match gate {
                super::types::TriggerGate::UnmeteredOnly => {
                    snap.value == super::types::SignalValue::Unmetered
                }
                super::types::TriggerGate::StorageMinBytes(min) => {
                    matches!(snap.value, super::types::SignalValue::StorageFreeBytes(m) if m >= *min)
                }
            };
            if !ok {
                return false;
            }
        }
        true
    }

    /// Duty 12 trigger evaluation: TTL expiry (no silent late
    /// fire; latch preserved), latch evaluation vs currency
    /// (`latch_once` fires exactly once per episode),
    /// PeriodicRefire re-emission per the registration's
    /// stated episode rule (`NewEpisodePerRefire` mints a
    /// fresh episode after completion; `SameEpisodeUntil-
    /// Exhausted` refires within the episode until its
    /// budget is exhausted).
    fn evaluate_triggers(&self, now: i64) -> Result<(), PlanError> {
        let regs = self.registrations();
        let attempts = self.attempts();
        let wall = self.config.clock.wall_ms();
        let ttl_election = self.election_for(StampClass::TriggerTtl);
        let mut new_episode_redrives: Vec<RegistrationRecord> = Vec::new();
        for reg in &regs {
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            let has_live = attempts
                .iter()
                .any(|a| a.work_id == work_id && a.outcome.is_none());
            let current_latch = self.current_latch(reg);
            let is_latest_for_identity = !regs
                .iter()
                .any(|r| r.identity == reg.identity && r.episode_nonce > reg.episode_nonce);
            let mut queue_redrive = false;
            self.fenced_store.transact(|tx| {
                let mut states = tx.trigger_states();
                let mut dirty = false;
                for (i, spec) in reg.triggers.iter().enumerate() {
                    let state = states
                        .iter_mut()
                        .find(|s| s.identity == reg.identity && s.spec_index == i);
                    let Some(state) = state else { continue };
                    if reg.episode_terminal {
                        // SameEpisodeUntilExhausted: an exhausted
                        // terminal episode consumes its periodic
                        // instance (never refires).
                        if matches!(spec.kind, TriggerKind::PeriodicRefire { .. })
                            && reg.episode_policy.periodic_refire_episode
                                == super::types::PeriodicEpisodeRule::SameEpisodeUntilExhausted
                            && Self::episode_exhausted(&tx.counters(), reg)
                            && !state.consumed
                        {
                            state.consumed = true;
                            dirty = true;
                            continue;
                        }
                        // Terminal episodes only queue a
                        // NewEpisodePerRefire redrive (latest
                        // nonce for the identity, due).
                        if is_latest_for_identity
                            && matches!(spec.kind, TriggerKind::PeriodicRefire { .. })
                            && reg.episode_policy.periodic_refire_episode
                                == super::types::PeriodicEpisodeRule::NewEpisodePerRefire
                        {
                            if let TriggerKind::PeriodicRefire { interval_ms } = &spec.kind {
                                let due = match state.fired_at_virtual_ms {
                                    None => true,
                                    Some(fired) => {
                                        now >= fired.saturating_add((*interval_ms).max(0))
                                    }
                                };
                                if due {
                                    queue_redrive = true;
                                }
                            }
                        }
                        continue;
                    }
                    // TTL expiry: never fires late; never
                    // consumes the latch (I5.3′). In-progress
                    // episodes (live attempt) are not expired.
                    if let Some(exp) = state.ttl_expires_virtual_ms {
                        if now > exp && !state.consumed && !has_live {
                            state.consumed = true;
                            state.ttl_expires_virtual_ms = None;
                            dirty = true;
                            continue;
                        }
                    }
                    match &spec.kind {
                        TriggerKind::OnScopeActivation => {
                            if let Some(latch) = &current_latch {
                                if spec.latch_once && state.latch.is_some() {
                                    // latch-once: fired exactly
                                    // once per episode; the first
                                    // latch stands, new stamps do
                                    // not refire.
                                    continue;
                                }
                                if state.latch.as_ref() != Some(latch) {
                                    state.latch = Some(latch.clone());
                                    state.fired_at_virtual_ms = Some(now);
                                    state.ttl_expires_virtual_ms =
                                        spec.ttl_ms.map(|t| now.saturating_add(t));
                                    state.consumed = false;
                                    dirty = true;
                                    if let Some(ttl) = spec.ttl_ms {
                                        Self::put_stamp(
                                            tx,
                                            StampClass::TriggerTtl,
                                            format!(
                                                "{}:{}",
                                                reg.identity.registration_id(reg.episode_nonce).0,
                                                i
                                            ),
                                            now,
                                            wall,
                                            ttl,
                                            ttl_election,
                                            None,
                                        )?;
                                    }
                                }
                            }
                        }
                        TriggerKind::PeriodicRefire { interval_ms } => {
                            let due = match state.fired_at_virtual_ms {
                                None => true,
                                Some(fired) => now >= fired.saturating_add((*interval_ms).max(0)),
                            };
                            if !due {
                                continue;
                            }
                            match reg.episode_policy.periodic_refire_episode {
                                super::types::PeriodicEpisodeRule::NewEpisodePerRefire => {
                                    // Active episode: refire as a
                                    // fresh instance of this episode
                                    // (completion mints a new one,
                                    // terminal branch above).
                                    state.fired_at_virtual_ms = Some(now);
                                    state.ttl_expires_virtual_ms =
                                        spec.ttl_ms.map(|t| now.saturating_add(t));
                                    state.consumed = false;
                                    dirty = true;
                                }
                                super::types::PeriodicEpisodeRule::SameEpisodeUntilExhausted => {
                                    if Self::episode_exhausted(&tx.counters(), reg) {
                                        if !state.consumed {
                                            state.consumed = true;
                                            dirty = true;
                                        }
                                        continue;
                                    }
                                    state.fired_at_virtual_ms = Some(now);
                                    state.ttl_expires_virtual_ms =
                                        spec.ttl_ms.map(|t| now.saturating_add(t));
                                    state.consumed = false;
                                    dirty = true;
                                }
                            }
                            if let Some(ttl) = spec.ttl_ms {
                                Self::put_stamp(
                                    tx,
                                    StampClass::TriggerTtl,
                                    format!(
                                        "{}:{}",
                                        reg.identity.registration_id(reg.episode_nonce).0,
                                        i
                                    ),
                                    now,
                                    wall,
                                    ttl,
                                    ttl_election,
                                    None,
                                )?;
                            }
                        }
                        _ => {}
                    }
                }
                if dirty {
                    for state in states.iter().filter(|s| s.identity == reg.identity) {
                        tx.put_trigger_state(state).map_err(|_| PlanError::Store)?;
                    }
                }
                Ok::<(), PlanError>(())
            })?;
            if queue_redrive {
                new_episode_redrives.push(reg.clone());
            }
        }
        for old in &new_episode_redrives {
            self.redrive_periodic_new_episode(old, now)?;
        }
        Ok(())
    }

    /// `NewEpisodePerRefire` redrive: mint a fresh episode
    /// nonce (persisted counter), register the new episode
    /// (ledger-first in the mint tx), fire its periodic
    /// instance now. The predecessor stays terminal.
    fn redrive_periodic_new_episode(
        &self,
        old: &RegistrationRecord,
        now: i64,
    ) -> Result<(), PlanError> {
        let wall = self.config.clock.wall_ms();
        let election = self.election_for(StampClass::TriggerTtl);
        let mut new_reg: Option<RegistrationRecord> = None;
        self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            counters.episode_nonce_counter = counters.episode_nonce_counter.saturating_add(1);
            let nonce = counters.episode_nonce_counter;
            let seq = tx.registrations().iter().map(|r| r.seq).max().unwrap_or(0) + 1;
            let mut reg = old.clone();
            reg.episode_nonce = nonce;
            reg.seq = seq;
            reg.episode_terminal = false;
            reg.definition.retry_delay_ms = grown_backoff(&reg.episode_policy, 0);
            tx.put_registration(&reg).map_err(|_| PlanError::Store)?;
            tx.put_works_ledger(&WorksLedgerEntry {
                work_id: deterministic_work_id(&reg.identity, nonce),
                episode: EpisodeKey {
                    identity: reg.identity.clone(),
                    nonce,
                },
            })
            .map_err(|_| PlanError::Store)?;
            for (i, spec) in reg.triggers.iter().enumerate() {
                let (fired, ttl_exp) = if matches!(spec.kind, TriggerKind::PeriodicRefire { .. }) {
                    (Some(now), spec.ttl_ms.map(|t| now.saturating_add(t)))
                } else {
                    (None, None)
                };
                if let (Some(ttl), Some(_)) = (spec.ttl_ms, fired) {
                    if matches!(spec.kind, TriggerKind::PeriodicRefire { .. }) {
                        Self::put_stamp(
                            tx,
                            StampClass::TriggerTtl,
                            format!("{}:{}", reg.identity.registration_id(nonce).0, i),
                            now,
                            wall,
                            ttl,
                            election,
                            None,
                        )?;
                    }
                }
                tx.put_trigger_state(&TriggerState {
                    identity: reg.identity.clone(),
                    spec_index: i,
                    fired_at_virtual_ms: fired,
                    ttl_expires_virtual_ms: ttl_exp,
                    latch: None,
                    consumed: false,
                })
                .map_err(|_| PlanError::Store)?;
            }
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            new_reg = Some(reg);
            Ok::<(), PlanError>(())
        })?;
        if let Some(reg) = &new_reg {
            self.coordinator.register_definition(reg.definition.clone());
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            self.coordinator
                .register_work(
                    &reg.definition.definition_id,
                    &work_id,
                    Some(deterministic_source_event(&reg.identity, reg.episode_nonce)),
                    &work_id,
                    None,
                    reg.identity.validity_scope(),
                    Some(reg.identity.validity_scope().to_string()),
                )
                .map_err(PlanError::from)?;
        }
        Ok(())
    }

    /// Mark trigger instances of an episode consumed (episode
    /// terminal: success / exhaustion / cancel).
    fn consume_triggers(&self, identity: &FetchIdentity) {
        let _ = self.fenced_store.transact(|tx| {
            let states = tx.trigger_states();
            for state in states.iter().filter(|s| &s.identity == identity) {
                let mut next = state.clone();
                if !next.consumed {
                    next.consumed = true;
                    tx.put_trigger_state(&next).map_err(|_| PlanError::Store)?;
                }
            }
            Ok::<(), PlanError>(())
        });
    }

    // -- §4/§6/§7.4 chunk commit (sole callback surface) --

    /// Planner-side chunk commit: ownership-generation fence,
    /// then §4 ordering (blob tx first, plan tx advancing
    /// progress/charging second), then §6 meter disposition
    /// (charge only at the durable-and-counted transition;
    /// duplicate seq/digest ignored exactly-once).
    pub(crate) fn commit_chunk_inner(&self, c: ChunkCommit) -> Result<(), PlanError> {
        self.ensure_epoch_current()?;
        let now = self.advance_virtual();
        let sessions = self.sessions();
        let session = sessions.iter().find(|s| s.session_id == c.session_id);
        match session {
            Some(session) => {
                // Fence: recorded generation is the authority;
                // commit against the sentinel is rejected.
                if c.session_gen != session.session_generation
                    || c.attempt_gen != session.recorded_attempt_generation
                    || session.recorded_attempt_generation == u64::MAX
                {
                    return Err(PlanError::Store);
                }
                if session
                    .committed_chunks
                    .iter()
                    .any(|chunk| chunk.digest == c.digest)
                {
                    return Ok(()); // duplicate delivery: exactly-once
                }
                // Manifest cross-checks before anything is
                // counted (I4.2′): digest named by the manifest,
                // length matches, seq is the manifest index,
                // cumulative bytes are monotone-consistent.
                let bytes_len = c.bytes.len() as u64;
                if let Some(manifest) = &session.manifest {
                    let Some(meta) = manifest.chunks.iter().find(|m| m.digest == c.digest) else {
                        return Err(PlanError::Store);
                    };
                    if meta.len != bytes_len || meta.index != c.seq {
                        return Err(PlanError::Store);
                    }
                    if c.cumulative_bytes > 0
                        && c.cumulative_bytes != session.committed_bytes.saturating_add(bytes_len)
                    {
                        return Err(PlanError::Store);
                    }
                }
                // Bytes durable before the progress record (§4).
                let (sid, digest, bytes) =
                    (c.session_id.clone(), c.digest.clone(), c.bytes.clone());
                self.blob_apply(&|tx| {
                    tx.put_chunk(&sid, &digest, &bytes)
                        .map_err(|_| PlanError::Store)?;
                    Ok::<(), PlanError>(())
                })?;
                self.fenced_store.transact(|tx| {
                    let current = tx.sessions();
                    let Some(mut session) =
                        current.into_iter().find(|s| s.session_id == c.session_id)
                    else {
                        return Err(PlanError::Store);
                    };
                    if c.session_gen != session.session_generation
                        || c.attempt_gen != session.recorded_attempt_generation
                    {
                        return Err(PlanError::Store);
                    }
                    if session
                        .committed_chunks
                        .iter()
                        .any(|chunk| chunk.digest == c.digest)
                    {
                        return Ok::<(), PlanError>(());
                    }
                    session.committed_chunks.push(super::types::ChunkMeta {
                        index: c.seq,
                        digest: c.digest.clone(),
                        len: bytes_len,
                    });
                    session.committed_bytes = session.committed_bytes.saturating_add(bytes_len);
                    session.charged_bytes = session.charged_bytes.saturating_add(bytes_len);
                    // Manifest fulfilled ⇒ Verifying (planner-
                    // owned state machine, I4.1′); the finisher
                    // promotes Verifying→Complete at finish when
                    // the manifest is fulfilled.
                    if let Some(manifest) = &session.manifest {
                        let have: HashSet<&str> = session
                            .committed_chunks
                            .iter()
                            .map(|chunk| chunk.digest.as_str())
                            .collect();
                        if !manifest.chunks.is_empty()
                            && manifest
                                .chunks
                                .iter()
                                .all(|chunk| have.contains(chunk.digest.as_str()))
                        {
                            session.state = SessionState::Verifying;
                        }
                    }
                    tx.put_session(&session).map_err(|_| PlanError::Store)?;
                    // §6 metering: charge at this transition.
                    let regs = tx.registrations();
                    let mut counters = tx.counters();
                    let stamps = tx.stamp_records();
                    accrue_buckets(&mut counters, now, &self.config.budget, &stamps);
                    if let Some(reg) = regs.iter().find(|r| r.identity == session.identity) {
                        let class = Self::effective_class_of(tx, reg);
                        counters.byte_spent[class.index()] =
                            counters.byte_spent[class.index()].saturating_add(bytes_len);
                        spend_bucket(&mut counters, class, &self.config.budget, bytes_len);
                    }
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                    Ok::<(), PlanError>(())
                })?;
                {
                    let mut st = lock_state(self);
                    st.bytes_this_turn = st.bytes_this_turn.saturating_add(bytes_len);
                }
            }
            None => {
                // Sessionless metering: `session_id` carries the
                // work_id by convention (no session record). The
                // plan-store counting transition is the metering
                // authority; the (work, seq) dedupe is DURABLE in
                // the same tx as the charge (I3.3′): a failed tx
                // rolls back both, a restart never re-charges,
                // and a stale (non-monotone) seq is ignored.
                let work_id = c.session_id.clone();
                let seq = c.seq;
                let bytes_len = c.bytes.len() as u64;
                let charged = self.fenced_store.transact(|tx| {
                    let ledger = tx.works_ledger();
                    let Some(entry) = ledger.iter().find(|e| e.work_id == work_id) else {
                        return Err(PlanError::Store);
                    };
                    let regs = tx.registrations();
                    let reg = Self::find_registration_for_episode(&regs, &entry.episode)
                        .ok_or(PlanError::Store)?;
                    let mut counters = tx.counters();
                    if counters
                        .sessionless_seen
                        .iter()
                        .any(|(w, s)| w == &work_id && *s >= seq)
                    {
                        return Ok::<bool, PlanError>(false);
                    }
                    let class = Self::effective_class_of(tx, &reg);
                    let stamps = tx.stamp_records();
                    accrue_buckets(&mut counters, now, &self.config.budget, &stamps);
                    counters.byte_spent[class.index()] =
                        counters.byte_spent[class.index()].saturating_add(bytes_len);
                    spend_bucket(&mut counters, class, &self.config.budget, bytes_len);
                    counters.sessionless_seen.push((work_id.clone(), seq));
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                    Ok::<bool, PlanError>(true)
                })?;
                if charged {
                    let mut st = lock_state(self);
                    st.bytes_this_turn = st.bytes_this_turn.saturating_add(bytes_len);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DriveOutcome {
    Armed,
    Denied(AdmissionDenial),
    Skipped,
}

impl<S: PlanStore + Send + Sync + 'static, L: LifecycleStore + Send + Sync + 'static>
    PlannerInner<S, L>
{
    fn ensure_work(&self, reg: &RegistrationRecord) -> Result<String, PlanError> {
        let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
        if self.work_of(&work_id).is_some() {
            return Ok(work_id);
        }
        // Ledger reservation precedes register_work (§13/C3).
        self.fenced_store.transact(|tx| {
            tx.put_works_ledger(&WorksLedgerEntry {
                work_id: work_id.clone(),
                episode: EpisodeKey {
                    identity: reg.identity.clone(),
                    nonce: reg.episode_nonce,
                },
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })?;
        self.coordinator.register_definition(reg.definition.clone());
        self.coordinator
            .register_work(
                &reg.definition.definition_id,
                &work_id,
                Some(deterministic_source_event(&reg.identity, reg.episode_nonce)),
                &work_id,
                None,
                reg.identity.validity_scope(),
                Some(reg.identity.validity_scope().to_string()),
            )
            .map_err(PlanError::from)?;
        Ok(work_id)
    }

    fn tombstone_reason_for(&self, reg: &RegistrationRecord) -> Option<CancelReason> {
        let key = TombstoneKey::RegistrationId(reg.identity.registration_id(reg.episode_nonce));
        self.fenced_store
            .transact(|tx| {
                Ok(tx
                    .tombstones()
                    .into_iter()
                    .find(|t| t.key == key)
                    .map(|t| t.reason))
            })
            .ok()
            .flatten()
    }

    /// Promote a Verifying session whose manifest is
    /// fulfilled planner-side to Complete (I4.1′ state
    /// machine); returns the current session view.
    fn promote_verifying_session(&self, session: &SessionRecord) -> SessionRecord {
        if session.state != SessionState::Verifying {
            return session.clone();
        }
        let mut out = session.clone();
        let _ = self.fenced_store.transact(|tx| {
            let current = tx.sessions();
            if let Some(mut cur) = current
                .into_iter()
                .find(|s| s.session_id == session.session_id)
            {
                if cur.state == SessionState::Verifying {
                    let fulfilled = cur.manifest.as_ref().is_some_and(|m| {
                        !m.chunks.is_empty()
                            && m.chunks
                                .iter()
                                .all(|c| cur.committed_chunks.iter().any(|k| k.digest == c.digest))
                    });
                    if fulfilled {
                        cur.state = SessionState::Complete;
                        tx.put_session(&cur).map_err(|_| PlanError::Store)?;
                        out = cur;
                    }
                }
            }
            Ok::<(), PlanError>(())
        });
        out
    }

    fn set_session_state(&self, session_id: &str, state: SessionState, skip_terminal: bool) {
        let _ = self.fenced_store.transact(|tx| {
            let sessions = tx.sessions();
            if let Some(mut cur) = sessions.into_iter().find(|s| s.session_id == session_id) {
                if skip_terminal
                    && matches!(
                        cur.state,
                        SessionState::Complete
                            | SessionState::Revoked
                            | SessionState::Abandoned
                            | SessionState::Failed
                    )
                {
                    return Ok::<(), PlanError>(());
                }
                cur.state = state;
                tx.put_session(&cur).map_err(|_| PlanError::Store)?;
            }
            Ok::<(), PlanError>(())
        });
    }

    /// Finish an arm (§7.1 step 6 + §7.5 C1 + §13 limbs).
    /// `executor_outcome` comes from the executor; `Loaded` is
    /// still gated by the finisher. Synchronous-arm lease
    /// enforcement (I1.2′): the lease stamped at claim is
    /// checked against the freshly advanced virtual now at
    /// finish; an overrun arm is expired through the same
    /// diff recording as duty 2 (never finished as evidence).
    #[allow(clippy::too_many_arguments)]
    fn finish_arm(
        &self,
        reg: &RegistrationRecord,
        work_id: &str,
        attempt_id: &str,
        executor_id: &str,
        generation: u64,
        outcome: ExecutorOutcome,
        now: i64,
        session: Option<SessionRecord>,
    ) -> Result<(), PlanError> {
        let finish_now = self.advance_virtual().max(now);
        let lease_expired = self
            .coordinator
            .attempt_full(attempt_id)
            .ok()
            .flatten()
            .is_some_and(|a| a.outcome.is_none() && a.claim_expires_at_ms <= finish_now);
        if lease_expired {
            let before = self.attempts();
            let _ = self.coordinator.expire_claims(finish_now);
            let after = self.attempts();
            if self.record_interrupted_diff(&before, &after) > 0 {
                return Ok(());
            }
        }
        let session_view: Option<SessionRecord> = match &outcome {
            ExecutorOutcome::Loaded => session.as_ref().map(|s| self.promote_verifying_session(s)),
            _ => session.clone(),
        };
        let (m7_outcome, evidence) = match &outcome {
            ExecutorOutcome::Abandoned => {
                if let Some(s) = &session_view {
                    self.set_session_state(&s.session_id, SessionState::Paused, true);
                }
                (AttemptOutcome::Abandoned, false)
            }
            ExecutorOutcome::Failed { .. } => {
                // Grow the definition backoff for the next retry
                // (§2) before the frozen finish stamps
                // `retry_not_before_ms` from it.
                let counters = self
                    .fenced_store
                    .transact(|tx| Ok(tx.counters()))
                    .unwrap_or_default();
                let episode = EpisodeKey {
                    identity: reg.identity.clone(),
                    nonce: reg.episode_nonce,
                };
                let (plan, b) = Self::episode_counts(&counters, &episode);
                let mut def = reg.definition.clone();
                def.retry_delay_ms = grown_backoff(
                    &reg.episode_policy,
                    plan.saturating_add(b).saturating_add(1),
                );
                self.coordinator.register_definition(def);
                if let Some(s) = &session_view {
                    self.set_session_state(&s.session_id, SessionState::Failed, true);
                }
                (AttemptOutcome::Failed, false)
            }
            ExecutorOutcome::Loaded => {
                let evidence =
                    self.evaluate_evidence(reg, work_id, attempt_id, session_view.as_ref());
                // finisher still gates: evidence-failed "Loaded"
                // is a load failure (limb (b)).
                if evidence {
                    (AttemptOutcome::Succeeded, true)
                } else {
                    (AttemptOutcome::Failed, false)
                }
            }
        };
        let result = self.coordinator.finish_attempt_at(
            attempt_id,
            executor_id,
            generation,
            m7_outcome,
            evidence,
            finish_now,
        );
        match result {
            Ok(work) => {
                let count_failure = m7_outcome == AttemptOutcome::Failed;
                self.record_attempt_outcome(attempt_id, work_id, count_failure);
                if evidence {
                    // A planner activation superseded any
                    // foreign bump: clear the durable refusal
                    // NOW (evidence-success finish, never at
                    // claim) and re-baseline the token sample
                    // so the finished-in-interval delta is
                    // attributable next poll (I1.1′).
                    self.evidence_clear(&Self::evidence_key(&reg.identity));
                    if let Some(probe) = self.probe_for(&reg.identity) {
                        let token = probe.current_token();
                        let _ = self.fenced_store.transact(|tx| {
                            tx.put_token_sample(&super::types::TokenSample {
                                identity: reg.identity.clone(),
                                token,
                                sampled_at_virtual_ms: finish_now,
                            })
                            .map_err(|_| PlanError::Store)?;
                            Ok::<(), PlanError>(())
                        });
                    }
                }
                let is_terminal = matches!(
                    work.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                );
                if work.state == WorkState::ResolvedCompleted {
                    self.consume_triggers(&reg.identity);
                    self.mark_episode_terminal(reg);
                } else if is_terminal && self.tombstone_reason_for(reg).is_some() {
                    // Cancellation terminalization at finish.
                    self.consume_triggers(&reg.identity);
                    self.mark_episode_terminal(reg);
                }
                // Step (3): a tombstone observed at finish
                // discharges immediately now (no live attempt).
                if self.tombstone_reason_for(reg).is_some() {
                    let _ = self.reconcile_tombstones(finish_now);
                }
                Ok(())
            }
            Err(LifecycleError::StaleValidity)
            | Err(LifecycleError::StaleData)
            | Err(LifecycleError::StaleExecutor) => {
                // §13 limb (c): finish-time fence rejection —
                // no M7 outcome recorded; the finisher's caller
                // records consumption here, exactly once; bytes
                // already charged stay charged. Expiry-window
                // session progress is disposed exactly as on
                // expiry (rollback; charges kept).
                self.record_violation(
                    ViolationKind::FenceRejected,
                    Some(reg.identity.clone()),
                    "finish-time fence rejection recorded by finisher caller",
                );
                self.rollback_session_progress_for_work(work_id);
                if let Some(s) = &session_view {
                    self.set_session_state(&s.session_id, SessionState::Failed, true);
                }
                self.record_attempt_outcome(attempt_id, work_id, true);
                Ok(())
            }
            Err(LifecycleError::OutcomeAlreadyRecorded) => {
                // Exactly-once guard: release only, no second count.
                self.record_attempt_outcome(attempt_id, work_id, false);
                Ok(())
            }
            Err(LifecycleError::InvalidTransition) => {
                self.record_violation(
                    ViolationKind::FenceRejected,
                    Some(reg.identity.clone()),
                    "finish InvalidTransition",
                );
                self.record_attempt_outcome(attempt_id, work_id, false);
                Ok(())
            }
            Err(e) => Err(PlanError::from(e)),
        }
    }

    fn evaluate_evidence(
        &self,
        reg: &RegistrationRecord,
        work_id: &str,
        attempt_id: &str,
        session: Option<&SessionRecord>,
    ) -> bool {
        let fallback_sample = ClaimSample {
            attempt_id: attempt_id.to_string(),
            work_id: work_id.to_string(),
            token_at_claim: u64::MAX,
            seq_at_claim: u64::MAX,
            claimed_at_virtual_ms: 0,
            charged_class: reg.declared_class,
        };
        let claim_sample = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .claim_samples()
                    .into_iter()
                    .find(|s| s.attempt_id == attempt_id && s.work_id == work_id)
                    .unwrap_or_else(|| fallback_sample.clone()))
            })
            .unwrap_or_else(|_| fallback_sample.clone());
        // Host finisher never silently degrades to the planner
        // finisher (fail-closed inversion removed, §2.1).
        let finisher: &dyn Finisher = match reg.finisher {
            FinisherKind::Planner => &TokenBoundFinisher,
            FinisherKind::HostExecutor => match &self.config.host_finisher {
                Some(f) => f.as_ref(),
                None => return false,
            },
        };
        if let Some(session) = session {
            // Bulk alternative (C1): planner-synthesized sample;
            // the session view decides.
            let expected = self
                .expected_stamp_for(&reg.identity)
                .unwrap_or(StampExpectation::HandleGeneration(0));
            let fs = FinishSample {
                status_ready_or_empty: true,
                refreshing: false,
                scope_generation: match expected {
                    StampExpectation::HandleGeneration(g) => g,
                    StampExpectation::DeclaredStamp(s) => s,
                },
                declared_stamp: match expected {
                    StampExpectation::DeclaredStamp(s) => Some(s),
                    _ => None,
                },
                seq: 0,
                current_token: claim_sample.token_at_claim,
                activation: None,
            };
            let ctx = FinishCtx {
                claim_sample,
                activation: None,
                finish_sample: fs,
                expected_stamp: expected,
                session: Some(SessionFinishView {
                    session_id: session.session_id.clone(),
                    state: session.state,
                }),
            };
            return finisher.evidence_met(&ctx);
        }
        // ResampleAfterReturn window rule (I7.1′′): an arm
        // claimed inside the bootstrap window must not be
        // satisfied by the bootstrap epoch's own activation —
        // fail closed until the window has closed and the arm
        // is re-driven (WaitForReturn defers at admission).
        if self.bootstrap_window_is_open() {
            let endpoint = self
                .fenced_store
                .transact(|tx| Ok(tx.endpoint_declaration()))
                .unwrap_or_default();
            if let Some(decl) = &endpoint {
                if decl.bootstrap_window_claims
                    == super::types::ClaimWindowRule::ResampleAfterReturn
                    && decl
                        .bootstrap_sections
                        .iter()
                        .any(|s| s == &reg.identity.data_key)
                {
                    return false;
                }
            }
        }
        let Some(probe) = self.probe_for(&reg.identity) else {
            return false;
        };
        // Expectation from handle/currency or durable latch;
        // no source ⇒ fail closed (never validity generation).
        let Some(expected) = self.expected_stamp_for(&reg.identity) else {
            return false;
        };
        // Sampled by the finisher's caller immediately before
        // the finish call, no intervening planner operation.
        // A durable duty-10 refusal does not veto a superseding
        // planner activation here: the finisher's token-current
        // conjuncts decide, and finish_arm clears the refusal
        // iff this evidence succeeds.
        let fs = probe.sample_at_finish(&expected);
        let ctx = FinishCtx {
            claim_sample,
            activation: fs.activation,
            finish_sample: fs,
            expected_stamp: expected,
            session: None,
        };
        finisher.evidence_met(&ctx)
    }

    /// Drive one admitted ordinary arm (§7.1): (bulk only) step
    /// (1) fence tx, step (2) reservation tx (works ledger +
    /// attempt ledger + ClaimSample keyed (attempt_id, work_id),
    /// sampled by the planner pre-claim), step (3) claim with
    /// duty-9 attribution (§5.2), step (4) record generation
    /// (bulk), step (5) executor hand-off, step (6) finisher +
    /// finish. Claimed-but-unrecorded adoption re-samples under
    /// the same key and hands off without a new claim.
    /// Delegated shape (§7.3/WP8): durable delegation intent +
    /// `sync_delegated` is the fence (no two-write protocol).
    /// Slot held from claim until terminal sync (I3.1′).
    fn drive_delegated_arm(
        &self,
        self_arc: &Arc<Self>,
        reg: &RegistrationRecord,
        effective: FetchClass,
        now: i64,
        force_admit: bool,
    ) -> Result<DriveOutcome, PlanError> {
        if matches!(
            self.coordinator.runtime_state(),
            RuntimeState::Suspended | RuntimeState::Terminated
        ) {
            return Ok(DriveOutcome::Denied(
                AdmissionDenial::RuntimeSuspendedDenied,
            ));
        }
        let work_id = self.ensure_work(reg)?;
        let sessions = self.sessions();
        let Some(session) = sessions
            .iter()
            .filter(|s| s.identity == reg.identity)
            .find(|s| {
                !matches!(
                    s.state,
                    SessionState::Revoked | SessionState::Failed | SessionState::Abandoned
                )
            })
            .cloned()
        else {
            return Ok(DriveOutcome::Skipped);
        };
        if self.tombstone_reason_for(reg).is_some() {
            return Ok(DriveOutcome::Skipped);
        }
        if !self.entitlement_ok_binding(&session.entitlement) {
            self.revoke_sessions_for(reg);
            return Ok(DriveOutcome::Skipped);
        }
        if !force_admit {
            let counters = self
                .fenced_store
                .transact(|tx| Ok(tx.counters()))
                .unwrap_or_default();
            let already = self
                .coordinator
                .work_full(&work_id)
                .ok()
                .flatten()
                .is_some_and(|w| w.state == WorkState::InProgress);
            if !already && !slot_available(&counters, effective, &self.config.budget) {
                return Ok(DriveOutcome::Denied(AdmissionDenial::BudgetDenied));
            }
        }
        let Some(transfer) = self.config.transfer_executor.clone() else {
            return Err(PlanError::ExecutorUnconfigured);
        };
        let worker_id = reg
            .executor_id
            .clone()
            .unwrap_or_else(|| transfer.executor_id().to_string());
        // Works-ledger reservation (no attempt ledger: delegated
        // claims create no M7 attempt, §13/C3 carve-out).
        self.fenced_store.transact(|tx| {
            tx.put_works_ledger(&WorksLedgerEntry {
                work_id: work_id.clone(),
                episode: EpisodeKey {
                    identity: reg.identity.clone(),
                    nonce: reg.episode_nonce,
                },
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })?;
        let already_claimed = self
            .coordinator
            .work_full(&work_id)
            .ok()
            .flatten()
            .is_some_and(|w| w.state == WorkState::InProgress);
        let adapter =
            super::executor::SessionDelegatedAdapter::new(self.fenced_store.clone(), worker_id);
        if let Err(e) = self.coordinator.claim_delegated(&work_id, &adapter) {
            let suspended = matches!(
                self.coordinator.runtime_state(),
                RuntimeState::Suspended | RuntimeState::Terminated
            );
            return match denial_for_claim_error(&e, suspended) {
                Ok(denial) => Ok(DriveOutcome::Denied(denial)),
                Err(pe) => Err(pe),
            };
        }
        if !already_claimed {
            self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                counters.slots_in_use[effective.index()] =
                    counters.slots_in_use[effective.index()].saturating_add(1);
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                // Durable charged-class record for the
                // delegated slot (release into charged class).
                tx.put_claim_sample(&ClaimSample {
                    attempt_id: format!("delegated:{work_id}"),
                    work_id: work_id.clone(),
                    token_at_claim: 0,
                    seq_at_claim: 0,
                    claimed_at_virtual_ms: now,
                    charged_class: effective,
                })
                .map_err(|_| PlanError::Store)?;
                Ok::<(), PlanError>(())
            })?;
        }
        let inner = self_arc.clone();
        let commit: Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync> =
            Arc::new(move |c: ChunkCommit| inner.commit_chunk_inner(c));
        let ctx = ArmContext {
            arm: ArmRef {
                work_id: work_id.clone(),
                attempt_id: String::new(),
                ownership_generation: session.session_generation,
                identity: reg.identity.clone(),
            },
            session_id: Some(session.session_id.clone()),
            session_generation: session.session_generation,
            virtual_now_ms: now,
            cancellation_message: "cancelled".to_string(),
            commit,
        };
        let outcome = transfer.run_arm(&ctx);
        match outcome {
            ExecutorOutcome::Failed { .. } => {
                self.set_session_state(&session.session_id, SessionState::Failed, true);
            }
            ExecutorOutcome::Abandoned => {
                // Delegated module still holds the arm: session
                // state is left to the module (Active), never
                // planner-paused mid-delegation.
            }
            ExecutorOutcome::Loaded => {
                let current = self
                    .sessions()
                    .into_iter()
                    .find(|s| s.session_id == session.session_id)
                    .unwrap_or_else(|| session.clone());
                let _ = self.promote_verifying_session(&current);
            }
        }
        match self.coordinator.sync_delegated(&work_id, &adapter) {
            Ok(rec) => {
                if matches!(
                    rec.state,
                    WorkState::ResolvedCompleted
                        | WorkState::ResolvedFailed
                        | WorkState::ResolvedCancelled
                        | WorkState::ResolvedSuperseded
                ) {
                    self.fenced_store.transact(|tx| {
                        let mut counters = tx.counters();
                        let charged = tx
                            .claim_samples()
                            .iter()
                            .find(|s| s.work_id == work_id)
                            .map(|s| s.charged_class)
                            .unwrap_or(effective);
                        counters.slots_in_use[charged.index()] =
                            counters.slots_in_use[charged.index()].saturating_sub(1);
                        // Consumption only on genuine module
                        // failure (no tombstone reason) — §7.3.
                        // Tombstone keys are RegistrationId
                        // (written by every tombstone write);
                        // WorkId accepted for seeded records.
                        if rec.state == WorkState::ResolvedFailed {
                            let reg_key = TombstoneKey::RegistrationId(
                                reg.identity.registration_id(reg.episode_nonce),
                            );
                            let tombstoned = tx.tombstones().iter().any(|t| {
                                t.key == reg_key || t.key == TombstoneKey::WorkId(work_id.clone())
                            });
                            if !tombstoned {
                                let episode = EpisodeKey {
                                    identity: reg.identity.clone(),
                                    nonce: reg.episode_nonce,
                                };
                                let plan = counters
                                    .episode_plan_count
                                    .iter()
                                    .find(|(k, _)| *k == episode)
                                    .map(|(_, n)| *n)
                                    .unwrap_or(0);
                                Self::set_episode_count(&mut counters, &episode, plan + 1);
                            }
                        }
                        tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                        Ok::<(), PlanError>(())
                    })?;
                }
                Ok(DriveOutcome::Armed)
            }
            Err(e) => {
                let suspended = matches!(
                    self.coordinator.runtime_state(),
                    RuntimeState::Suspended | RuntimeState::Terminated
                );
                match denial_for_claim_error(&e, suspended) {
                    Ok(denial) => Ok(DriveOutcome::Denied(denial)),
                    Err(pe) => Err(pe),
                }
            }
        }
    }

    fn drive_arm(
        &self,
        self_arc: &Arc<Self>,
        reg: &RegistrationRecord,
        effective: FetchClass,
        now: i64,
        force_admit: bool,
    ) -> Result<DriveOutcome, PlanError> {
        if reg.shape == super::types::ExecutionShape::Delegated {
            return self.drive_delegated_arm(self_arc, reg, effective, now, force_admit);
        }
        // Tombstoned registrations are never (re-)driven (I8.2′):
        // admission already skips them; this is the belt at the
        // hand-off boundary.
        if self.tombstone_reason_for(reg).is_some() {
            return Ok(DriveOutcome::Skipped);
        }
        // Runtime pre-check before claiming (flag F4, §6).
        if matches!(
            self.coordinator.runtime_state(),
            RuntimeState::Suspended | RuntimeState::Terminated
        ) {
            return Ok(DriveOutcome::Denied(
                AdmissionDenial::RuntimeSuspendedDenied,
            ));
        }
        let work_id = self.ensure_work(reg)?;
        let sessions = self.sessions();
        let session = sessions
            .iter()
            .filter(|s| s.identity == reg.identity)
            .find(|s| {
                !matches!(
                    s.state,
                    SessionState::Revoked | SessionState::Failed | SessionState::Abandoned
                )
            })
            .cloned();
        let is_bulk = session.is_some();
        if reg.declared_class == super::types::FetchClass::Bulk
            && !is_bulk
            && sessions
                .iter()
                .any(|s| s.identity == reg.identity && s.state == SessionState::Revoked)
        {
            // Revoked session: nothing armable (purge already
            // recorded); a never-created session drives the
            // sessionless ordinary path instead.
            return Ok(DriveOutcome::Skipped);
        }
        if is_bulk {
            // Arm-boundary entitlement checks use the session's
            // snapshot binding (prospectivity, I4.2′); Unknown
            // is not granted.
            let binding_ok = session
                .as_ref()
                .map(|s| self.entitlement_ok_binding(&s.entitlement))
                .unwrap_or_else(|| self.entitlement_ok(reg));
            if !binding_ok {
                self.revoke_sessions_for(reg);
                return Ok(DriveOutcome::Skipped);
            }
        } else if matches!(reg.identity.scope, ScopeIdentity::Handle { .. })
            && self.expected_stamp_for(&reg.identity).is_none()
        {
            // Fail closed typed at claim: a handle-presented
            // ordinary arm with no handle/currency expectation
            // source can never produce evidence — do not claim.
            return Ok(DriveOutcome::Skipped);
        }

        // Duty-9 attribution / executor resolution (§5.2 duty 9).
        let (executor_id_str, load_executor, transfer_executor) = {
            let configured_load = self.config.load_executor.clone();
            let configured_transfer = self.config.transfer_executor.clone();
            let configured = if is_bulk {
                configured_transfer
                    .as_ref()
                    .map(|e| e.executor_id().to_string())
            } else {
                configured_load
                    .as_ref()
                    .map(|e| e.executor_id().to_string())
            };
            let executor_id_str = match (&reg.executor_id, &configured) {
                (Some(bound), Some(cfg)) => {
                    if bound != cfg {
                        return Err(PlanError::ExecutorUnconfigured);
                    }
                    bound.clone()
                }
                (Some(bound), None) => {
                    let _ = bound;
                    return Err(PlanError::ExecutorUnconfigured);
                }
                (None, Some(cfg)) => cfg.clone(),
                (None, None) => return Err(PlanError::ExecutorUnconfigured),
            };
            (executor_id_str, configured_load, configured_transfer)
        };
        if reg.finisher == FinisherKind::HostExecutor && self.config.host_finisher.is_none() {
            return Err(PlanError::ExecutorUnconfigured);
        }

        // Claimed-but-unrecorded adoption (§7.1): a live attempt
        // of this coordinator instance with no hand-off yet.
        let attempts = self.attempts();
        let live_own = attempts.iter().find(|a| {
            a.work_id == work_id
                && a.outcome.is_none()
                && a.claim_instance == self.coordinator.instance_id()
        });
        enum Plan {
            Adopt(AttemptRecord),
            Claim(String),
        }
        let plan = if let Some(live) = live_own {
            // Adoption re-samples ClaimSample (still pre-handoff)
            // overwriting the same (attempt_id, work_id) key.
            let probe_sample = self
                .probe_for(&reg.identity)
                .map(|p| p.sample_at_claim())
                .unwrap_or((0, 0));
            let attempt_id = live.attempt_id.clone();
            let already_reserved = self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .attempt_ledger()
                        .iter()
                        .any(|e| e.attempt_id == attempt_id))
                })
                .unwrap_or(false);
            self.fenced_store.transact(|tx| {
                tx.put_works_ledger(&WorksLedgerEntry {
                    work_id: work_id.clone(),
                    episode: EpisodeKey {
                        identity: reg.identity.clone(),
                        nonce: reg.episode_nonce,
                    },
                })
                .map_err(|_| PlanError::Store)?;
                tx.put_attempt_ledger(&AttemptLedgerEntry {
                    attempt_id: attempt_id.clone(),
                    work_id: work_id.clone(),
                    consumed: false,
                })
                .map_err(|_| PlanError::Store)?;
                // Adoption re-samples token/seq but preserves
                // the original claimed-at/charged-class when a
                // sample already exists for this attempt.
                let prior = tx
                    .claim_samples()
                    .into_iter()
                    .find(|s| s.attempt_id == attempt_id);
                tx.put_claim_sample(&ClaimSample {
                    attempt_id: attempt_id.clone(),
                    work_id: work_id.clone(),
                    token_at_claim: probe_sample.0,
                    seq_at_claim: probe_sample.1,
                    claimed_at_virtual_ms: prior
                        .as_ref()
                        .map(|p| p.claimed_at_virtual_ms)
                        .unwrap_or(now),
                    charged_class: prior.as_ref().map(|p| p.charged_class).unwrap_or(effective),
                })
                .map_err(|_| PlanError::Store)?;
                if !already_reserved {
                    let mut counters = tx.counters();
                    counters.slots_in_use[effective.index()] =
                        counters.slots_in_use[effective.index()].saturating_add(1);
                    tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                }
                Ok::<(), PlanError>(())
            })?;
            Plan::Adopt(live.clone())
        } else {
            // Step (1) bulk fence: sentinel + generation bump, one tx.
            if let Some(session) = &session {
                self.fenced_store.transact(|tx| {
                    let mut current = tx
                        .sessions()
                        .into_iter()
                        .find(|s| s.session_id == session.session_id)
                        .ok_or(PlanError::Store)?;
                    current.session_generation = current.session_generation.saturating_add(1);
                    current.recorded_attempt_generation = u64::MAX;
                    if current.state == SessionState::Queued
                        || current.state == SessionState::Paused
                    {
                        current.state = SessionState::Active;
                    }
                    tx.put_session(&current).map_err(|_| PlanError::Store)?;
                    Ok::<(), PlanError>(())
                })?;
            }
            // Step (2) reservation tx: slot check + ledgers + sample.
            let probe_sample = self
                .probe_for(&reg.identity)
                .map(|p| p.sample_at_claim())
                .unwrap_or((0, 0));
            let attempts_now = self.attempts();
            let reuse_id = self
                .fenced_store
                .transact(|tx| {
                    Ok(tx
                        .attempt_ledger()
                        .iter()
                        .find(|e| {
                            e.work_id == work_id
                                && !e.consumed
                                && !attempts_now.iter().any(|a| a.attempt_id == e.attempt_id)
                        })
                        .map(|e| e.attempt_id.clone()))
                })
                .unwrap_or(None);
            let reservation = self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                let stamps = tx.stamp_records();
                accrue_buckets(&mut counters, now, &self.config.budget, &stamps);
                if !force_admit && !slot_available(&counters, effective, &self.config.budget) {
                    return Ok(None);
                }
                let attempt_id = match reuse_id.clone() {
                    Some(id) => id,
                    None => {
                        counters.attempt_id_counter = counters.attempt_id_counter.saturating_add(1);
                        format!("attempt:{}", counters.attempt_id_counter)
                    }
                };
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                tx.put_works_ledger(&WorksLedgerEntry {
                    work_id: work_id.clone(),
                    episode: EpisodeKey {
                        identity: reg.identity.clone(),
                        nonce: reg.episode_nonce,
                    },
                })
                .map_err(|_| PlanError::Store)?;
                tx.put_attempt_ledger(&AttemptLedgerEntry {
                    attempt_id: attempt_id.clone(),
                    work_id: work_id.clone(),
                    consumed: false,
                })
                .map_err(|_| PlanError::Store)?;
                tx.put_claim_sample(&ClaimSample {
                    attempt_id: attempt_id.clone(),
                    work_id: work_id.clone(),
                    token_at_claim: probe_sample.0,
                    seq_at_claim: probe_sample.1,
                    claimed_at_virtual_ms: now,
                    charged_class: effective,
                })
                .map_err(|_| PlanError::Store)?;
                Ok(Some(attempt_id))
            })?;
            let Some(attempt_id) = reservation else {
                return Ok(DriveOutcome::Denied(AdmissionDenial::BudgetDenied));
            };
            // Step (3) claim.
            let lease =
                now.saturating_add(self.config.engagement.arm_lease_ms[reg.declared_class.index()]);
            match self
                .coordinator
                .claim_attempt(&work_id, &executor_id_str, &attempt_id, lease)
            {
                Ok(_) => {
                    // Evidence refusal is NOT cleared at claim
                    // (I1.1′): only an evidence-success finish
                    // (planner activation superseding) clears it.
                }
                Err(e) => {
                    let suspended = matches!(
                        self.coordinator.runtime_state(),
                        RuntimeState::Suspended | RuntimeState::Terminated
                    );
                    return match denial_for_claim_error(&e, suspended) {
                        Ok(denial) => Ok(DriveOutcome::Denied(denial)),
                        Err(pe) => Err(pe),
                    };
                }
            }
            // Slot acquires at the successful claim (§6).
            self.fenced_store.transact(|tx| {
                let mut counters = tx.counters();
                counters.slots_in_use[effective.index()] =
                    counters.slots_in_use[effective.index()].saturating_add(1);
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                Ok::<(), PlanError>(())
            })?;
            let claimed = self
                .attempts()
                .into_iter()
                .find(|a| a.attempt_id == attempt_id)
                .ok_or(PlanError::Store)?;
            Plan::Adopt(claimed)
        };
        let attempt = match plan {
            Plan::Adopt(a) => a,
            Plan::Claim(_) => unreachable!("claim branch normalizes to Adopt"),
        };

        // Step (4) bulk: record the ownership generation before
        // hand-off (fail-closed fence authority).
        let session_after = if let Some(session) = &session {
            let generation = attempt.ownership_generation;
            self.fenced_store.transact(|tx| {
                let mut current = tx
                    .sessions()
                    .into_iter()
                    .find(|s| s.session_id == session.session_id)
                    .ok_or(PlanError::Store)?;
                current.recorded_attempt_generation = generation;
                if current.state != SessionState::Complete {
                    current.state = SessionState::Active;
                }
                tx.put_session(&current).map_err(|_| PlanError::Store)?;
                Ok(current)
            })?
        } else {
            return self.finish_adopted_no_session(
                self_arc,
                reg,
                effective,
                now,
                attempt,
                executor_id_str,
                load_executor,
                transfer_executor,
            );
        };
        let _ = effective;
        self.handoff_and_finish(
            self_arc,
            reg,
            &work_id,
            &attempt,
            &executor_id_str,
            Some(&session_after),
            load_executor,
            transfer_executor,
            now,
        )?;
        Ok(DriveOutcome::Armed)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_adopted_no_session(
        &self,
        self_arc: &Arc<Self>,
        reg: &RegistrationRecord,
        _effective: FetchClass,
        now: i64,
        attempt: AttemptRecord,
        executor_id_str: String,
        load_executor: Option<Arc<dyn super::types::LoadExecutor>>,
        _transfer_executor: Option<Arc<dyn super::types::TransferExecutor>>,
    ) -> Result<DriveOutcome, PlanError> {
        self.handoff_and_finish(
            self_arc,
            reg,
            &attempt.work_id.clone(),
            &attempt,
            &executor_id_str,
            None,
            load_executor,
            _transfer_executor,
            now,
        )?;
        Ok(DriveOutcome::Armed)
    }

    #[allow(clippy::too_many_arguments)]
    fn handoff_and_finish(
        &self,
        self_arc: &Arc<Self>,
        reg: &RegistrationRecord,
        work_id: &str,
        attempt: &AttemptRecord,
        executor_id_str: &str,
        session: Option<&SessionRecord>,
        load_executor: Option<Arc<dyn super::types::LoadExecutor>>,
        transfer_executor: Option<Arc<dyn super::types::TransferExecutor>>,
        now: i64,
    ) -> Result<(), PlanError> {
        let inner = self_arc.clone();
        let commit: Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync> =
            Arc::new(move |c: ChunkCommit| inner.commit_chunk_inner(c));
        let cancellation_message = self
            .tombstone_reason_for(reg)
            .map(|r| format!("cancelled: {:?}", r))
            .unwrap_or_else(|| "cancelled".to_string());
        let ctx = ArmContext {
            arm: ArmRef {
                work_id: work_id.to_string(),
                attempt_id: attempt.attempt_id.clone(),
                ownership_generation: attempt.ownership_generation,
                identity: reg.identity.clone(),
            },
            session_id: session.map(|s| s.session_id.clone()),
            session_generation: session.map(|s| s.session_generation).unwrap_or(0),
            virtual_now_ms: now,
            cancellation_message,
            commit,
        };
        let outcome = if session.is_some() {
            match transfer_executor {
                Some(executor) => executor.run_arm(&ctx),
                None => ExecutorOutcome::Failed {
                    message: "transfer executor unconfigured".to_string(),
                },
            }
        } else {
            match load_executor {
                Some(executor) => executor.run_load(&ctx),
                None => ExecutorOutcome::Failed {
                    message: "load executor unconfigured".to_string(),
                },
            }
        };
        let session_now = session.map(|s| {
            self.sessions()
                .into_iter()
                .find(|x| x.session_id == s.session_id)
                .or_else(|| Some(s.clone()))
                .unwrap()
        });
        self.finish_arm(
            reg,
            work_id,
            &attempt.attempt_id,
            executor_id_str,
            attempt.ownership_generation,
            outcome,
            now,
            session_now,
        )
    }
}

impl<S: PlanStore + Send + Sync + 'static, L: LifecycleStore + Send + Sync + 'static>
    PlannerInner<S, L>
{
    /// Slot/byte accrual at an admission/metering decision (§6):
    /// accrue buckets and refresh per-class Refill stamps (with
    /// the params in force now as the snapshot) in one plan tx.
    fn accrue_and_stamp(&self, now: i64) -> Result<(), PlanError> {
        let wall = self.config.clock.wall_ms();
        let election = self.election_for(StampClass::Refill);
        self.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            let stamps = tx.stamp_records();
            accrue_buckets(&mut counters, now, &self.config.budget, &stamps);
            for class in [
                FetchClass::Critical,
                FetchClass::Foreground,
                FetchClass::Background,
                FetchClass::Bulk,
            ] {
                let idx = class.index();
                let params = self.config.budget.buckets[idx];
                Self::put_stamp(
                    tx,
                    StampClass::Refill,
                    format!("bucket:{}", idx),
                    now,
                    wall,
                    refill_remaining_ms(
                        counters.bucket_tokens[idx],
                        params.capacity,
                        params.refill_per_ms,
                    ),
                    election,
                    Some(params),
                )?;
            }
            tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })
    }

    /// Duty 4 (I1.2′(iii)): Waiting(UncertainOutcome)
    /// disposition in-process. SafeRetry ⇒ one global
    /// `recover()` this turn (diff-recorded) then duty 5;
    /// PlannerTerminalize ⇒ tombstone then `cancel_work` in
    /// duty 5. Deferred while suspended.
    fn disposition_uncertain(&self, now: i64) -> Result<(), PlanError> {
        let works = self.works();
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.works_ledger()))
            .unwrap_or_default();
        let regs = self.registrations();
        let mut any_safe = false;
        for work in &works {
            if work.state != WorkState::Waiting
                || work.waiting_reason != Some(WaitingReason::UncertainOutcome)
            {
                continue;
            }
            let Some(entry) = ledger.iter().find(|e| e.work_id == work.work_id) else {
                continue;
            };
            let Some(reg) = Self::find_registration_for_episode(&regs, &entry.episode) else {
                continue;
            };
            if reg.episode_policy.uncertain_disposition
                == super::types::UncertainDisposition::PlannerTerminalize
            {
                self.tombstone_and_request(&reg, CancelReason::PlannerTerminalize, now);
            } else {
                any_safe = true;
            }
        }
        if any_safe
            && !matches!(
                self.coordinator.runtime_state(),
                RuntimeState::Suspended | RuntimeState::Terminated
            )
        {
            let before = self.attempts();
            self.coordinator.recover().map_err(PlanError::from)?;
            let after = self.attempts();
            // Global recover: the diff covers every attempt it
            // flips, exactly-once via the attempt ledger.
            self.record_interrupted_diff(&before, &after);
        }
        Ok(())
    }

    /// §5.2 `turn()` — duties 1–6/12–13 in normative order
    /// (duties 1–14 as landed WP3–WP8). Refuses
    /// `NotEngaged` until `engage()` completes.
    pub(crate) fn turn_inner(
        &self,
        self_arc: &Arc<Self>,
    ) -> Result<(TurnReport, Vec<EvidenceRecord>), PlanError> {
        // Turn serialization (§5.2): concurrent turn() calls on
        // this instance serialize on the gate; the owner-epoch
        // fence refuses a zombie planner before any duty runs.
        let _gate = self.turn_gate_lock();
        self.ensure_epoch_current()?;
        if !self.is_engaged() {
            return Err(PlanError::NotEngaged);
        }
        let mut report = TurnReport::default();
        let preempted_before = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .tombstones()
                    .iter()
                    .filter(|t| matches!(t.reason, CancelReason::Preempted))
                    .count())
            })
            .unwrap_or(0);
        {
            lock_state(self).bytes_this_turn = 0;
        }
        let now = self.advance_virtual();
        let violations_before = self
            .fenced_store
            .transact(|tx| Ok(tx.violations().len()))
            .unwrap_or(0);

        // Duty 1: promote retry-due.
        self.coordinator
            .promote_retry_due(now)
            .map_err(PlanError::from)?;

        // Duty 2: expire claims; record consumption + slot
        // release for every expiry observed (diff, §5.3).
        let before = self.attempts();
        self.coordinator
            .expire_claims(now)
            .map_err(PlanError::from)?;
        let after = self.attempts();
        self.record_interrupted_diff(&before, &after);

        // Duty 3: finish observation over known attempt ids.
        self.observe_finishes();
        // Duty 3b: (b) first-turn charge reconciliation.
        self.reconcile_bootstrap_charges();

        // Duty 4: Waiting(UncertainOutcome) disposition.
        // (Deferred under suspension; expiry recording above
        // already continued.)
        let _ = self.disposition_uncertain(now);

        // Duty 5: tombstone reconciliation (0) re-check.
        let _ = self.reconcile_tombstones(now);

        // Duty 6: critical-deadline timers — presentation
        // expiry only for bootstrap epochs; for a hung arm the
        // Q8′ path is a cancellation request (never a claim /
        // finish / reconcile call).
        self.critical_deadline_pass(now);

        // Duty 7: entitlement revalidation cadence (§12).
        self.duty_entitlement_revalidation(now);

        // Duty 8: blob orphan scan (declared cadence, I4.3′).
        self.orphan_scan_inner(now);

        // Duties 9-11 (I1.1′): foreign-claim detection, token
        // polling, anchor/occurrence enumeration.
        self.duty_foreign_claim_detection(now);
        self.duty_token_polling(now);
        self.duty_anchor_enumeration(now);

        // Duty 12: trigger evaluation.
        self.evaluate_triggers(now)?;

        // Duty 13+14: admission (strict class order, FIFO by
        // (trigger-fire time, seq)) + arm driving, bounded by
        // the declared arm policy.
        self.accrue_and_stamp(now)?;
        let diagnostics_enabled = self.diagnostic_enabled();
        let mut drafts = Vec::new();
        report.terminalized_wait_expired =
            self.admission_pass(self_arc, now, diagnostics_enabled, &mut drafts)?;
        report.violations_recorded = self
            .fenced_store
            .transact(|tx| Ok(tx.violations().len()))
            .unwrap_or(violations_before)
            .saturating_sub(violations_before);
        report.preemptions_issued = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .tombstones()
                    .iter()
                    .filter(|t| matches!(t.reason, CancelReason::Preempted))
                    .count())
            })
            .unwrap_or(preempted_before)
            .saturating_sub(preempted_before);
        // Turn-end virtual-clock persistence (folded here and
        // into the engage re-anchor tx; errors propagate).
        self.persist_virtual_now(now)?;
        Ok((report, drafts))
    }

    /// Duty 3: poll ledger attempt ids; apply slot release and
    /// episode recording exactly once per attempt whose outcome
    /// was recorded outside the drive path.
    fn observe_finishes(&self) {
        let ledger = self
            .fenced_store
            .transact(|tx| Ok(tx.attempt_ledger()))
            .unwrap_or_default();
        let attempts = self.attempts();
        for entry in ledger.iter().filter(|e| !e.consumed) {
            let Some(attempt) = attempts.iter().find(|a| a.attempt_id == entry.attempt_id) else {
                continue;
            };
            let Some(outcome) = attempt.outcome else {
                continue;
            };
            let count_failure = matches!(
                outcome,
                AttemptOutcome::Failed | AttemptOutcome::Interrupted
            );
            if self.record_attempt_outcome(&entry.attempt_id, &entry.work_id, count_failure) {
                if outcome == AttemptOutcome::Interrupted {
                    self.rollback_session_progress_for_work(&entry.work_id);
                }
            }
        }
    }

    /// Duty 6: critical deadlines over the virtual domain.
    fn critical_deadline_pass(&self, now: i64) {
        let regs = self.registrations();
        let attempts = self.attempts();
        for reg in regs
            .iter()
            .filter(|r| r.declared_class == FetchClass::Critical && !r.episode_terminal)
        {
            let Some(deadline) = reg.critical_deadline_ms else {
                continue;
            };
            if now <= deadline {
                continue;
            }
            let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
            if let Some(live) = attempts
                .iter()
                .find(|a| a.work_id == work_id && a.outcome.is_none())
            {
                // Hung arm: Q8′ cancellation request only.
                self.request_arm_cancellation(reg, &work_id);
                let _ = live;
            }
        }
    }

    /// Duty 13 admission: candidates in strict class order;
    /// max-wait terminalization (§6/I2.4′); arm bounds (§7.2).
    fn admission_pass(
        &self,
        self_arc: &Arc<Self>,
        now: i64,
        diagnostics_enabled: bool,
        drafts: &mut Vec<EvidenceRecord>,
    ) -> Result<Vec<RegistrationId>, PlanError> {
        let mut terminalized = Vec::new();
        let regs = self.registrations();
        let states = self
            .fenced_store
            .transact(|tx| Ok(tx.trigger_states()))
            .unwrap_or_default();
        let waiters = self
            .fenced_store
            .transact(|tx| Ok(tx.waiters()))
            .unwrap_or_default();
        let sessions = self.sessions();
        let works = self.works();
        let counters = self
            .fenced_store
            .transact(|tx| Ok(tx.counters()))
            .unwrap_or_default();
        let endpoint = self
            .fenced_store
            .transact(|tx| Ok(tx.endpoint_declaration()))
            .unwrap_or_default();
        let window_open = self.bootstrap_window_is_open();
        let tombstoned_regs: HashSet<String> = self
            .fenced_store
            .transact(|tx| {
                Ok(tx
                    .tombstones()
                    .iter()
                    .filter_map(|t| match &t.key {
                        TombstoneKey::RegistrationId(id) => Some(id.0.clone()),
                        TombstoneKey::WorkId(_) => None,
                    })
                    .collect())
            })
            .unwrap_or_default();

        struct Candidate {
            reg: RegistrationRecord,
            effective: FetchClass,
            fired_at: i64,
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        for reg in &regs {
            if reg.episode_terminal {
                continue;
            }
            // Tombstoned registrations are skipped by admission
            // (I8.2′): a cancelled execution is never re-driven.
            if tombstoned_regs.contains(&reg.identity.registration_id(reg.episode_nonce).0) {
                continue;
            }
            // Claim-window gating (§5.2 duty 13): WaitForReturn
            // defers covered keys while the §11 window is open.
            if window_open {
                if let Some(decl) = &endpoint {
                    if decl.bootstrap_window_claims == super::types::ClaimWindowRule::WaitForReturn
                        && decl
                            .bootstrap_sections
                            .iter()
                            .any(|s| s == &reg.identity.data_key)
                    {
                        continue;
                    }
                }
            }
            // Planner graph gate (I1.3′): predecessors satisfied
            // only planner-side; `evaluate` never consulted.
            let deps_ok = reg.depends_on.iter().all(|dep| {
                let dep_work_id = regs
                    .iter()
                    .filter(|r| &r.identity == dep)
                    .max_by_key(|r| r.episode_nonce)
                    .map(|r| deterministic_work_id(&r.identity, r.episode_nonce));
                dep_work_id.is_some_and(|wid| {
                    works
                        .iter()
                        .find(|w| w.work_id == wid)
                        .is_some_and(|w| w.state == WorkState::ResolvedCompleted)
                })
            });
            if !deps_ok {
                continue;
            }
            let episode = EpisodeKey {
                identity: reg.identity.clone(),
                nonce: reg.episode_nonce,
            };
            if Self::episode_exhausted(&counters, reg) {
                continue;
            }
            let _ = episode;
            // Trigger fired (any spec, gates-fresh)? Or a live
            // session continuation (later arms / lost-finish
            // re-drive of a Complete session, §5.1 step 7)?
            let mut fired_at: Option<i64> = None;
            for (i, spec) in reg.triggers.iter().enumerate() {
                let s = states
                    .iter()
                    .find(|s| s.identity == reg.identity && s.spec_index == i);
                let Some(s) = s else { continue };
                if s.consumed || s.fired_at_virtual_ms.is_none() {
                    continue;
                }
                if let Some(exp) = s.ttl_expires_virtual_ms {
                    if now > exp {
                        continue;
                    }
                }
                if !self.gates_pass(spec) {
                    continue;
                }
                fired_at = Some(s.fired_at_virtual_ms.unwrap_or(i64::MIN));
                break;
            }
            let session = sessions.iter().find(|s| s.identity == reg.identity);
            let session_candidate = session.is_some_and(|s| {
                // Continuation arms and Complete-session
                // lost-finish re-drive (§5.1 step 7). Re-drive
                // choice lives in drive_arm: a live attempt is
                // reused (adoption), else a new claim is made
                // under the same episode (ledger reserved first).
                matches!(
                    s.state,
                    SessionState::Queued
                        | SessionState::Active
                        | SessionState::Paused
                        | SessionState::Verifying
                        | SessionState::Complete
                )
            });
            let fired_at = match (fired_at, session_candidate) {
                (Some(f), _) => f,
                (None, true) => i64::MIN,
                _ => continue,
            };
            let waiter_classes: Vec<FetchClass> = waiters
                .iter()
                .filter(|w| w.identity == reg.identity)
                .map(|w| w.class)
                .collect();
            let effective = effective_class(reg.declared_class, &waiter_classes);
            candidates.push(Candidate {
                reg: reg.clone(),
                effective,
                fired_at,
            });
        }
        candidates.sort_by(|a, b| {
            a.effective
                .index()
                .cmp(&b.effective.index())
                .then_with(|| a.fired_at.cmp(&b.fired_at))
                .then_with(|| a.reg.seq.cmp(&b.reg.seq))
        });

        let policy = self.config.engagement.arm_policy;
        let mut arms = 0usize;
        let mut push_draft = |record: EvidenceRecord| {
            if diagnostics_enabled {
                drafts.push(record);
            }
        };
        for idx in 0..candidates.len() {
            let candidate = &candidates[idx];
            if arms >= policy.max_arms_per_turn.max(1) {
                if diagnostics_enabled {
                    for rest in &candidates[idx..] {
                        let mut evidence = FetchEvidence::new(FetchPhase::Deferred);
                        evidence.effective_class = Some(rest.effective);
                        push_draft(fetch_record(
                            Some(&rest.reg.identity.registration_id(rest.reg.episode_nonce).0),
                            "arm_bound",
                            EvidenceKind::Decision,
                            Some(DiagnosticOutcome::Deferred),
                            evidence,
                        ));
                    }
                }
                break;
            }
            if lock_state(self).bytes_this_turn >= policy.max_bytes_per_turn
                && policy.max_bytes_per_turn > 0
            {
                if diagnostics_enabled {
                    for rest in &candidates[idx..] {
                        let mut evidence = FetchEvidence::new(FetchPhase::Deferred);
                        evidence.effective_class = Some(rest.effective);
                        push_draft(fetch_record(
                            Some(&rest.reg.identity.registration_id(rest.reg.episode_nonce).0),
                            "byte_bound",
                            EvidenceKind::Decision,
                            Some(DiagnosticOutcome::Deferred),
                            evidence,
                        ));
                    }
                }
                break;
            }
            // Refresh the registration in case an earlier drive
            // in this pass terminalized/consumed it.
            let fresh = self.registrations().into_iter().find(|r| {
                r.identity == candidate.reg.identity
                    && r.episode_nonce == candidate.reg.episode_nonce
            });
            let Some(reg) = fresh else { continue };
            if reg.episode_terminal {
                continue;
            }
            // Fresh tombstone check: an earlier drive in this
            // pass may have cancelled this registration.
            let tombstoned_now = self.tombstone_reason_for(&reg).is_some();
            if tombstoned_now {
                continue;
            }
            // Floors & max-wait (I2.4′): Slot floors gate via
            // `slot_available` partitions; ByteShare floors gate
            // via the reserved sub-bucket + shared bucket
            // (`bucket_available`). On max-wait expiry a floored
            // class is force-admitted (consuming its floor slot
            // ahead of lower classes); a floorless class is
            // terminalized typed. Waiting never promotes class.
            // W4/W5 host-policy gate (general): speculative classes defer.
            if matches!(
                candidate.effective,
                FetchClass::Bulk | FetchClass::Background
            ) {
                if let Some(policy) = &self.config.fetch_policy {
                    if !policy.allows_class(candidate.effective) {
                        if diagnostics_enabled {
                            let mut evidence = FetchEvidence::new(FetchPhase::Deferred);
                            evidence.effective_class = Some(candidate.effective);
                            push_draft(fetch_record(
                                Some(&reg.identity.registration_id(reg.episode_nonce).0),
                                "host_policy",
                                EvidenceKind::Decision,
                                Some(DiagnosticOutcome::Deferred),
                                evidence,
                            ));
                        }
                        continue;
                    }
                }
            }
            let counters_now = self
                .fenced_store
                .transact(|tx| Ok(tx.counters()))
                .unwrap_or_default();
            let mut slot_ok =
                slot_available(&counters_now, candidate.effective, &self.config.budget);
            let byte_ok = match reserved_byte_share(candidate.effective, &self.config.budget) {
                Some(b) => bucket_available(
                    &counters_now,
                    candidate.effective,
                    &self.config.budget,
                    b.min(1).max(1),
                ),
                None => true,
            };
            let max_wait_expired = self.config.budget.max_wait_ms[candidate.effective.index()]
                .is_some_and(|mw| {
                    candidate.fired_at != i64::MIN && now.saturating_sub(candidate.fired_at) > mw
                });
            let force_admit =
                max_wait_expired && class_has_floor(candidate.effective, &self.config.budget);
            if !force_admit && !slot_ok {
                // R3: yield one lower-class speculative occupant to W1/W2 pressure.
                if self.preempt_lower_slot_occupant(candidate.effective, now) {
                    let counters2 = self
                        .fenced_store
                        .transact(|tx| Ok(tx.counters()))
                        .unwrap_or_default();
                    slot_ok = slot_available(&counters2, candidate.effective, &self.config.budget);
                }
            }
            if !force_admit && (!slot_ok || !byte_ok) {
                if max_wait_expired {
                    {
                        self.tombstone_and_request(&reg, CancelReason::WaitExpired, now);
                        let work_id = deterministic_work_id(&reg.identity, reg.episode_nonce);
                        let _ = self.coordinator.cancel_work(&work_id);
                        let _ = self.fenced_store.transact(|tx| {
                            let mut next = reg.clone();
                            next.episode_terminal = true;
                            tx.put_registration(&next).map_err(|_| PlanError::Store)?;
                            Ok::<(), PlanError>(())
                        });
                        self.consume_triggers(&reg.identity);
                        terminalized.push(reg.identity.registration_id(reg.episode_nonce));
                    }
                    if diagnostics_enabled {
                        let mut evidence = FetchEvidence::new(FetchPhase::Terminalized);
                        evidence.effective_class = Some(candidate.effective);
                        push_draft(fetch_record(
                            Some(&reg.identity.registration_id(reg.episode_nonce).0),
                            "wait_expired",
                            EvidenceKind::Outcome,
                            Some(DiagnosticOutcome::Failed),
                            evidence,
                        ));
                    }
                } else if diagnostics_enabled {
                    let reason_code = match (slot_ok, byte_ok) {
                        (false, false) => "budget_slot_and_byte_share",
                        (false, _) => "budget_slot",
                        _ => "byte_share",
                    };
                    let mut evidence = FetchEvidence::new(FetchPhase::Deferred);
                    evidence.effective_class = Some(candidate.effective);
                    push_draft(fetch_record(
                        Some(&reg.identity.registration_id(reg.episode_nonce).0),
                        reason_code,
                        EvidenceKind::Decision,
                        Some(DiagnosticOutcome::Deferred),
                        evidence,
                    ));
                }
                continue;
            }
            let drive_outcome =
                self.drive_arm(self_arc, &reg, candidate.effective, now, force_admit)?;
            if diagnostics_enabled {
                let registration_id = reg.identity.registration_id(reg.episode_nonce).0;
                match &drive_outcome {
                    DriveOutcome::Armed => {
                        let mut evidence = FetchEvidence::new(FetchPhase::Admitted);
                        evidence.effective_class = Some(candidate.effective);
                        push_draft(fetch_record(
                            Some(&registration_id),
                            "admitted",
                            EvidenceKind::Transition,
                            Some(DiagnosticOutcome::Succeeded),
                            evidence,
                        ));
                    }
                    DriveOutcome::Denied(denial) => {
                        let mut evidence = FetchEvidence::new(FetchPhase::Denied);
                        evidence.effective_class = Some(candidate.effective);
                        evidence.denial = Some(*denial);
                        push_draft(fetch_record(
                            Some(&registration_id),
                            denial.code(),
                            EvidenceKind::GateRejected,
                            Some(DiagnosticOutcome::Rejected),
                            evidence,
                        ));
                    }
                    DriveOutcome::Skipped => {
                        let mut evidence = FetchEvidence::new(FetchPhase::Deferred);
                        evidence.effective_class = Some(candidate.effective);
                        push_draft(fetch_record(
                            Some(&registration_id),
                            "skipped",
                            EvidenceKind::Decision,
                            Some(DiagnosticOutcome::Deferred),
                            evidence,
                        ));
                    }
                }
            }
            match drive_outcome {
                DriveOutcome::Armed => arms += 1,
                DriveOutcome::Denied(_) | DriveOutcome::Skipped => {}
            }
        }
        Ok(terminalized)
    }
}

// ---------------------------------------------------------------------
// Public Planner surface (§§1,2,5,7,13,14)
// ---------------------------------------------------------------------

impl<S: PlanStore + Send + Sync + 'static, L: LifecycleStore + Send + Sync + 'static>
    Planner<S, L>
{
    /// Attach the shared Module 9 diagnostic handle. Stored in
    /// the shared inner state; clones of this planner (if any)
    /// share it. Emission is post-turn/post-transaction only.
    pub fn set_diagnostics(&self, handle: DiagnosticsHandle) {
        *self
            .inner
            .diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(handle);
    }

    /// §5.1 engagement sequence.
    pub fn engage(&self, handle: Option<&ScopeHandle>) -> Result<EngagementReport, PlanError> {
        let result = self.inner.engage_inner(handle);
        if self.inner.diagnostic_enabled() {
            match &result {
                Ok(_) => self.inner.emit_record(fetch_record(
                    None,
                    "engaged",
                    EvidenceKind::Transition,
                    Some(DiagnosticOutcome::Succeeded),
                    FetchEvidence::new(FetchPhase::Engaged),
                )),
                Err(error) => self
                    .inner
                    .emit_fetch_error(FetchPhase::Engaged, None, *error),
            }
        }
        result
    }

    /// §5.2 turn loop (duties 1–6/12–13; §5.2 order).
    pub fn turn(&self) -> Result<TurnReport, PlanError> {
        let result = self.inner.turn_inner(&self.inner);
        match result {
            Ok((report, drafts)) => {
                if self.inner.diagnostic_enabled() {
                    for draft in drafts {
                        self.inner.emit_record(draft);
                    }
                    let mut evidence = FetchEvidence::new(FetchPhase::TurnFinished);
                    evidence.terminalized_count = report.terminalized_wait_expired.len();
                    evidence.violations_count = report.violations_recorded;
                    evidence.preemptions_count = report.preemptions_issued;
                    self.inner.emit_record(fetch_record(
                        None,
                        "turn_completed",
                        EvidenceKind::Outcome,
                        Some(DiagnosticOutcome::Succeeded),
                        evidence,
                    ));
                }
                Ok(report)
            }
            Err(error) => {
                self.inner
                    .emit_fetch_error(FetchPhase::TurnFinished, None, error);
                Err(error)
            }
        }
    }

    /// §2 register (validation + ledger reservation +
    /// deterministic identity).
    pub fn register(&self, record: RegistrationRecord) -> Result<RegistrationId, PlanError> {
        let enabled = self.inner.diagnostic_enabled();
        let registration_id = if enabled {
            Some(record.identity.registration_id(record.episode_nonce).0)
        } else {
            None
        };
        let result = self.inner.register_inner(record);
        if enabled {
            match &result {
                Ok(id) => self.inner.emit_record(fetch_record(
                    Some(&id.0),
                    "registered",
                    EvidenceKind::Transition,
                    Some(DiagnosticOutcome::Succeeded),
                    FetchEvidence::new(FetchPhase::Registered),
                )),
                Err(error) => self.inner.emit_fetch_error(
                    FetchPhase::Registered,
                    registration_id.as_deref(),
                    *error,
                ),
            }
        }
        result
    }

    /// §5.2 duty-12 host trigger event entry.
    pub fn notify_trigger(
        &self,
        identity: &FetchIdentity,
        kind: &TriggerKind,
    ) -> Result<bool, PlanError> {
        self.inner.notify_trigger_inner(identity, kind)
    }

    /// 1A/W0 convenience: schedule remote fetch as M8-admitted work.
    /// Local seed must already be done by composition `begin_bootstrap`;
    /// this only schedules/admission-gates the remote fetch.
    pub fn schedule_bootstrap_remote_fetch(
        &self,
        identity: &FetchIdentity,
        class: FetchClass,
    ) -> Result<bool, PlanError> {
        self.promote_navigation(identity, class)?;
        self.notify_trigger(identity, &TriggerKind::Manual)
    }

    /// §2 waiter API.
    pub fn attach_waiter(
        &self,
        reg: &RegistrationId,
        waiter: WaiterRecord,
    ) -> Result<(), PlanError> {
        self.inner.attach_waiter_inner(reg, waiter)
    }

    pub fn leave_waiter(&self, reg: &RegistrationId, waiter: &WaiterId) -> Result<(), PlanError> {
        self.inner.leave_waiter_inner(reg, waiter)
    }

    /// Effective class (I2.5′) for a registration.
    pub fn effective_class(&self, reg: &RegistrationId) -> Result<FetchClass, PlanError> {
        self.inner.effective_class_for(reg)
    }

    /// §7.2 session create (manifest fetch + binding validation).
    pub fn create_session(
        &self,
        reg: &RegistrationId,
        target: &TargetId,
    ) -> Result<String, PlanError> {
        self.inner.create_session_inner(reg, target)
    }

    /// §7.2 first-use revalidation.
    pub fn validate_first_use(&self, session_id: &str) -> Result<(), PlanError> {
        self.inner.validate_first_use_inner(session_id)
    }

    /// §7.4 commit callback surface (also reachable via
    /// `ArmContext::commit` during hand-off).
    pub fn commit_chunk(&self, c: ChunkCommit) -> Result<(), PlanError> {
        self.inner.commit_chunk_inner(c)
    }

    /// §7.2/I4.4′ eviction (delete-time veto inside the entry).
    pub fn evict(
        &self,
        session_id: &str,
        pinned: &dyn Fn() -> PinnedSet,
    ) -> Result<EvictOutcome, PlanError> {
        self.inner.evict_inner(session_id, pinned)
    }

    /// §10 bridge: advance outgoing validity, then run begin.
    pub fn switch_scope(
        &self,
        outgoing: Option<&ScopeHandle>,
        begin: impl FnOnce() -> Result<ScopeHandle, TransitionError>,
    ) -> Result<ScopeHandle, BridgeError> {
        self.inner.switch_scope_inner(outgoing, begin)
    }

    /// §10 bridge: advance every live registered scope, then clear.
    pub fn clear_scope(
        &self,
        clear: impl FnOnce() -> Result<(), TransitionError>,
    ) -> Result<(), BridgeError> {
        self.inner.clear_scope_inner(clear)
    }

    /// §10 handle-less presentation (advance predecessor first).
    pub fn present_activation(
        &self,
        family: &str,
        identity: &str,
        stamp: u64,
    ) -> Result<super::types::ActivationDecision, BridgeError> {
        self.inner.present_activation_inner(family, identity, stamp)
    }

    /// §11(b) plan registration (charges engagement slots).
    pub fn register_bootstrap(
        &self,
        reg: super::types::BootstrapRegistration,
    ) -> Result<(), PlanError> {
        self.inner.register_bootstrap_inner(reg)
    }

    /// §11 REQUIRED before host bootstrap(): deadline stamps +
    /// window opens (default-deny guard).
    pub fn begin_bootstrap_window(&self) -> Result<(), PlanError> {
        self.inner.begin_bootstrap_window_inner()
    }

    /// §11(b) host finisher recording (one tx, idempotent).
    pub fn record_bootstrap_outcome(
        &self,
        reg_id: &RegistrationId,
        outcome: BootstrapOutcome,
        evidence: Option<FinishSample>,
    ) -> Result<BootstrapRecordOutcome, PlanError> {
        self.inner
            .record_bootstrap_outcome_inner(reg_id, outcome, evidence)
    }

    /// §11(b) cancellation entry (window-aware).
    pub fn cancel_bootstrap_registration(
        &self,
        reg_id: &str,
        reason: CancelReason,
    ) -> Result<CancelOutcome, PlanError> {
        self.inner
            .cancel_bootstrap_registration_inner(reg_id, reason)
    }

    /// §7.2/I7.2′ shell-interactive presentation predicate.
    pub fn shell_interactive(&self) -> bool {
        self.inner.shell_interactive_inner()
    }

    /// I6.3′ supersede: cancel → await finish → register fresh.
    pub fn supersede_registration(
        &self,
        old: &RegistrationId,
        fresh: RegistrationRecord,
    ) -> Result<RegistrationId, PlanError> {
        self.inner.supersede_inner(old, fresh)
    }

    /// §11 endpoint declaration write (SpineFilter refused typed).
    pub fn put_endpoint_declaration(&self, decl: EndpointDeclaration) -> Result<(), PlanError> {
        self.inner.put_endpoint_declaration_inner(decl)
    }

    /// §14 cancellation steps (1)–(3).
    pub fn cancel(
        &self,
        reg: &RegistrationId,
        reason: CancelReason,
    ) -> Result<CancelOutcome, PlanError> {
        let result = self.inner.cancel_inner(reg, reason);
        if self.inner.diagnostic_enabled() {
            match &result {
                Ok(outcome) => {
                    let diag_outcome = match outcome {
                        CancelOutcome::Tombstoned | CancelOutcome::AlreadyRecorded => {
                            DiagnosticOutcome::Succeeded
                        }
                        CancelOutcome::AlreadyTerminal | CancelOutcome::BootstrapInFlight => {
                            DiagnosticOutcome::Deferred
                        }
                    };
                    let mut evidence = FetchEvidence::new(FetchPhase::Cancelled);
                    evidence.cancel_reason = Some(reason);
                    self.inner.emit_record(fetch_record(
                        Some(&reg.0),
                        reason.code(),
                        EvidenceKind::Outcome,
                        Some(diag_outcome),
                        evidence,
                    ));
                }
                Err(error) => {
                    self.inner
                        .emit_fetch_error(FetchPhase::Cancelled, Some(&reg.0), *error)
                }
            }
        }
        result
    }

    /// §14/C15 scope close wiring.
    pub fn close_scope(&self, scope: &str, policy: ClosurePolicy) -> Result<(), PlanError> {
        self.inner.close_scope_inner(scope, policy)
    }

    /// §14/C15 rotation-by-Invalidate+restamp.
    pub fn rotate_scope(&self, scope: &str) -> Result<usize, PlanError> {
        self.inner.rotate_scope_inner(scope)
    }

    /// §13 `can_retry` coupling query.
    pub fn episode_state(&self, id: &FetchIdentity) -> Option<EpisodeState> {
        self.inner.episode_state_inner(id)
    }

    /// Labelled planner-state inspection (Module 9 §7): one
    /// `PlannerState` lock read (`PerModuleAtomic`), watermark
    /// captured before the read. Infallible by construction —
    /// there is no empty/error distinction for a state snapshot.
    pub fn inspect_state(&self) -> InspectionResult<FetchPlannerStateInspection> {
        let watermark = self.inner.diagnostic_handle().map(|h| h.watermark());
        let value = {
            let state = lock_state(&self.inner);
            FetchPlannerStateInspection {
                engaged: state.engaged,
                owner_epoch: state.owner_epoch,
                virtual_now: state.virtual_now,
                bootstrap_window_open: state.bootstrap_window_open,
                bytes_this_turn: state.bytes_this_turn,
                scope_namespace: state
                    .handle
                    .as_ref()
                    .map(|handle| handle.namespace().to_string()),
                scope_generation: state
                    .handle
                    .as_ref()
                    .map(|handle| handle.durable_generation()),
            }
        };
        InspectionResult::new(value, Consistency::PerModuleAtomic, watermark)
    }

    /// Bounded registration+counter inspection: registrations
    /// and counters read in **one** fenced plan transaction
    /// (`WithinTx`, exactly as strong as the adapter provides),
    /// sorted by registration sequence, truncated to `limit`
    /// with the pre-limit total reported in the value. Fenced
    /// (superseded-epoch) reads are typed errors, never empty
    /// successes. Pull-only; emits nothing.
    pub fn inspect_registrations(
        &self,
        limit: usize,
    ) -> Result<InspectionResult<FetchPlanInspection>, InspectionError> {
        let watermark = self.inner.diagnostic_handle().map(|h| h.watermark());
        let result = self
            .inner
            .fenced_store
            .transact(|tx| Ok((tx.registrations(), tx.counters())));
        match result {
            Ok((mut registrations, counters)) => {
                registrations.sort_by(|a, b| {
                    a.seq.cmp(&b.seq).then_with(|| {
                        a.identity
                            .registration_id(a.episode_nonce)
                            .0
                            .cmp(&b.identity.registration_id(b.episode_nonce).0)
                    })
                });
                let total_count = registrations.len();
                let truncated = total_count > limit;
                let projected = registrations
                    .into_iter()
                    .take(limit)
                    .map(|record| FetchRegistrationInspection::project(record, &counters))
                    .collect();
                Ok(InspectionResult::bounded(
                    FetchPlanInspection {
                        registrations: projected,
                        total_count,
                        counters: FetchCountersInspection::project(&counters),
                    },
                    Consistency::WithinTx,
                    watermark,
                    limit,
                    truncated,
                ))
            }
            Err(error) => Err(InspectionError::new(
                DiagnosticModule::Fetch,
                match error {
                    PlanError::OwnerEpochFenced => "owner_epoch_fenced",
                    _ => "store",
                },
            )),
        }
    }

    /// Current virtual now (§9), advancing 1:1 with the
    /// monotonic source and persisting `last_virtual_ms`.
    pub fn virtual_now(&self) -> i64 {
        self.inner.advance_virtual()
    }

    /// Test/host seam for the §11 claim window (production
    /// close is `record_bootstrap_outcome`): writes both the
    /// in-memory mirror and the durable counters flag.
    pub fn set_bootstrap_window_open(&self, open: bool) {
        lock_state(&self.inner).bootstrap_window_open = open;
        let now = self.inner.advance_virtual();
        let _ = self.inner.fenced_store.transact(|tx| {
            let mut counters = tx.counters();
            counters.bootstrap_window_open = open;
            if open && counters.bootstrap_window_opened_at_virtual_ms.is_none() {
                counters.bootstrap_window_opened_at_virtual_ms = Some(now);
            }
            if !open {
                counters.bootstrap_window_closed_at_virtual_ms = Some(now);
            }
            tx.put_counters(&counters).map_err(|_| PlanError::Store)
        });
    }

    /// Navigation-intent promotion (fetch-timing contract R1/R2):
    /// durable waiter raising `identity` effective class to `class`
    /// (max(declared, waiters)), so admission orders it as visible.
    /// Replaces any existing nav promotion for the same identity.
    pub fn promote_navigation(
        &self,
        identity: &FetchIdentity,
        class: FetchClass,
    ) -> Result<String, PlanError> {
        let waiter_id = format!(
            "nav:{}:{}:{}",
            identity.validity_scope(),
            identity.data_key,
            identity.freshness.0
        );
        self.inner.fenced_store.transact(|tx| {
            for w in tx.waiters() {
                if w.waiter_id.0.starts_with("nav:")
                    && &w.identity == identity
                    && w.waiter_id.0 != waiter_id
                {
                    let _ = tx.remove_waiter(&w.waiter_id);
                }
            }
            tx.put_waiter(&WaiterRecord {
                waiter_id: WaiterId(waiter_id.clone()),
                identity: identity.clone(),
                class,
                durability_durable: true,
            })
            .map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })?;
        Ok(waiter_id)
    }

    /// Clears a navigation-intent promotion waiter (R1/R4).
    pub fn clear_navigation_promotion(&self, waiter_id: &str) -> Result<(), PlanError> {
        self.inner.fenced_store.transact(|tx| {
            tx.remove_waiter(&WaiterId(waiter_id.to_string()))
                .map_err(|_| PlanError::Store)
        })
    }
}
