//! Core types and port declarations for Module 8 fetch
//! orchestration (design §§1–2, with the §3/§4/§6/§7/§8/§9/§10/§11/
//! §12 fields those sections name). Engine logic consuming these
//! types lands in later work packages; this file carries the
//! durable records and the host-facing port traits only.

use std::sync::Arc;

use crate::composition::ScopeHandle;
use crate::lifecycle::WorkDefinition;
use crate::query::{ActivationRecord, Activity, Availability, ObservableQuery};

use super::plan_store::PlanError;

/// Planner fetch identity (I6.1′): at most one *active* M7 work
/// per identity. `scope` includes presentation kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FetchIdentity {
    pub scope: ScopeIdentity,
    pub data_key: String,
    pub freshness: FreshnessClass,
}

/// Host-declared freshness vocabulary (U6 seed). Equality is the
/// only semantics the planner needs: a freshness-unsatisfied waiter
/// never attaches (I6.3′).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FreshnessClass(pub String);

/// How a scope was presented (I5.3′ / I10.3′). Determines the
/// validity binding and the currency check at every point.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ScopeIdentity {
    Handle {
        namespace: String,
    },
    /// Host-declared scope without an M5 handle. The string is
    /// written verbatim into the frozen M7 `validity_scope` key;
    /// `family` is the single-active presentation stream (I10.3′).
    HandleLess {
        identity: String,
        family: String,
        stamp_source: StampSourceDecl,
    },
}

impl ScopeIdentity {
    /// The frozen-M7 validity_scope string for this identity:
    /// the handle namespace, or the handle-less identity verbatim.
    pub fn validity_scope(&self) -> &str {
        match self {
            ScopeIdentity::Handle { namespace } => namespace,
            ScopeIdentity::HandleLess { identity, .. } => identity,
        }
    }

    pub fn is_handle(&self) -> bool {
        matches!(self, Self::Handle { .. })
    }
}

impl FetchIdentity {
    pub fn validity_scope(&self) -> &str {
        self.scope.validity_scope()
    }

    /// Episode-scoped registration key (design §2): the length-
    /// prefixed rendering of (scope key, data key, freshness,
    /// episode nonce).
    pub fn registration_id(&self, episode_nonce: u64) -> RegistrationId {
        RegistrationId(render_components(&[
            self.validity_scope().to_string(),
            self.data_key.clone(),
            self.freshness.0.clone(),
            episode_nonce.to_string(),
        ]))
    }
}

/// Declared stamp source for handle-less registrations (I5.3′).
/// Admissible only if the finisher sampling surface can sample it
/// atomically with the snapshot (§8) — else registration refused.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StampSourceDecl {
    pub source_id: String,
    pub sampleable_atomically: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FetchClass {
    Critical,
    Foreground,
    Background,
    Bulk,
}

impl FetchClass {
    /// Index into per-class arrays (`[T; 4]`), in declaration
    /// order Critical, Foreground, Background, Bulk.
    pub const fn index(self) -> usize {
        match self {
            FetchClass::Critical => 0,
            FetchClass::Foreground => 1,
            FetchClass::Background => 2,
            FetchClass::Bulk => 3,
        }
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(FetchClass::Critical),
            1 => Some(FetchClass::Foreground),
            2 => Some(FetchClass::Background),
            3 => Some(FetchClass::Bulk),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            FetchClass::Critical => "critical",
            FetchClass::Foreground => "foreground",
            FetchClass::Background => "background",
            FetchClass::Bulk => "bulk",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExecutionShape {
    Ordinary,
    Delegated,
}

/// Planner-side trigger kinds (I5.1′, I1.1′). `PeriodicRefire` is
/// re-emitted by the planner loop as a fresh trigger instance —
/// never an M7 anchor. Multiple kinds on one registration are OR
/// (design §2/§5.2); AND is expressible only within one instance,
/// via its gates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    OnScopeActivation,
    OnOpen,
    OnIdle,
    OnReconnect,
    Manual,
    OnEntitlementGain,
    OnEntitlementLoss,
    PeriodicRefire { interval_ms: i64 },
}

/// Combinable gates (I5.1′: multiple kinds = OR unless AND-gated).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerGate {
    UnmeteredOnly,
    StorageMinBytes(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerSpec {
    pub kind: TriggerKind,
    pub gates: Vec<TriggerGate>,
    pub ttl_ms: Option<i64>,
    pub latch_once: bool,
}

/// Fire-time latch state, durable (I5.3′, I10.1′). Equality is
/// full-tuple equality (I5.3′): new handle = new generation **or**
/// new owner_epoch at the same generation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LatchStamp {
    pub scope_string: String,
    /// Handle-presented: (durable_generation, owner_epoch) of the
    /// firing handle. Handle-less: (declared stamp value, 0) —
    /// see `generation`/`owner_epoch` fields.
    pub generation: u64,
    pub owner_epoch: u64,
    /// Atomic declared-source value for handle-less;
    /// == generation for handles.
    pub stamp: u64,
}

/// Durable registration record — the plan. One per FetchIdentity
/// per episode pointer; re-registration at boot is verbatim (§5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationRecord {
    pub identity: FetchIdentity,
    pub shape: ExecutionShape,
    /// Exact WorkDefinition contents (id+version+all policy
    /// fields). The design's `validity_scope = Some(...)`
    /// requirement lives at `register_work` time (frozen
    /// `WorkDefinition` has no validity_scope field); the planner
    /// always passes `Some(identity.validity_scope())` there.
    pub definition: WorkDefinition,
    pub triggers: Vec<TriggerSpec>,
    /// Planner graph edges (I1.3′): predecessor identities. Stored
    /// planner-side only; never copied into the M7 definition.
    pub depends_on: Vec<FetchIdentity>,
    /// Episode pointer (I9.1′): (identity, nonce).
    pub episode_nonce: u64,
    /// Registration sequence (FIFO within class, I2.2′).
    pub seq: u64,
    /// Effective class is derived (I2.5′): max(declared, waiters).
    pub declared_class: FetchClass,
    /// Entitlement binding or explicit no-mapping declaration (§12).
    pub entitlement: EntitlementBinding,
    /// Stamp-source family (handle-less; I10.3′), durable.
    pub stamp_family: Option<String>,
    /// Executor binding for duty-9 attribution (I1.1′); `None` = any
    /// planner-configured executor of the matching shape.
    pub executor_id: Option<String>,
    /// Rotation-by-Invalidate+restamp declared at registration (§14/C15).
    pub restamp_on_rotate: bool,
    /// Finisher election per registration (I1.2′′): planner or host.
    pub finisher: FinisherKind,
    /// Episode policy stated at registration.
    pub episode_policy: EpisodePolicy,
    /// Critical deadline (I7.3′), virtual domain.
    pub critical_deadline_ms: Option<i64>,
    /// Set at engage step 1 in the same plan transaction that
    /// observes `created=false` for a terminal work (§2).
    pub episode_terminal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EntitlementBinding {
    /// Vacuous-true, durable, immutable for sessions created under
    /// it (I4.2′). Host assertion at engagement (§12).
    NoMappingDeclared,
    Mapped {
        subset: String,
        record_namespace: String,
    },
}

/// Per-registration episode policy, recorded durable (§2/§13).
/// The design sketches this as an enum literal; the fields it
/// lists make it a struct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodePolicy {
    pub max_attempts: u32,
    pub uncertain_disposition: UncertainDisposition,
    pub redrive_b_on_failure: bool,
    pub periodic_refire_episode: PeriodicEpisodeRule,
    /// Per-class backoff snapshotted from `BudgetDecl` (§6).
    pub backoff_initial_ms: i64,
    pub backoff_max_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UncertainDisposition {
    RecoverSafeRetry,
    PlannerTerminalize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeriodicEpisodeRule {
    NewEpisodePerRefire,
    SameEpisodeUntilExhausted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRecord {
    pub session_id: String,
    pub identity: FetchIdentity,
    pub target_id: TargetId,
    /// Entitlement binding snapshot at create (I4.2′).
    pub binding: ManifestBinding,
    /// Registration entitlement binding snapshot at create
    /// (I4.2′ prospectivity): arm-boundary and first-use checks
    /// probe this binding, never a later mapping amendment.
    pub entitlement: EntitlementBinding,
    pub state: SessionState,
    /// Bumped by step (1) and by revocation (I4.3′).
    pub session_generation: u64,
    /// Sentinel = u64::MAX between steps (1) and (2) (§7.1).
    pub recorded_attempt_generation: u64,
    pub manifest: Option<Manifest>,
    pub committed_chunks: Vec<ChunkMeta>,
    pub committed_bytes: u64,
    pub charged_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionState {
    Queued,
    Active,
    Paused,
    Verifying,
    Complete,
    Failed,
    Abandoned,
    Revoked,
}

/// Erased view handed to the finisher for the bulk alternative (§7.5/C1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFinishView {
    pub session_id: String,
    pub state: SessionState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub chunks: Vec<ChunkMeta>,
    pub total_size: u64,
    pub target_id: TargetId,
    pub binding: ManifestBinding,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChunkMeta {
    pub index: u64,
    pub digest: String,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TriggerState {
    pub identity: FetchIdentity,
    pub spec_index: usize,
    pub fired_at_virtual_ms: Option<i64>,
    pub ttl_expires_virtual_ms: Option<i64>,
    pub latch: Option<LatchStamp>,
    pub consumed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WaiterId(pub String);

/// Episode-scoped registration key `(FetchIdentity, nonce)`
/// rendered canonically (design §2/C4); every API taking a
/// `RegistrationId` resolves through it, never a bare work_id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegistrationId(pub String);

/// Episode key `{ identity, nonce }` (design §2/§13).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EpisodeKey {
    pub identity: FetchIdentity,
    pub nonce: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WaiterRecord {
    pub waiter_id: WaiterId,
    pub identity: FetchIdentity,
    pub class: FetchClass,
    /// Per the I6.2′ durability table by class.
    pub durability_durable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BudgetCounters {
    pub slots_in_use: [u32; 4],
    pub byte_spent: [u64; 4],
    pub byte_refill_credit_ms: [i64; 4],
    pub episode_plan_count: Vec<(EpisodeKey, u64)>,
    pub episode_b_count: Vec<(EpisodeKey, u64)>,
    pub small_fetch_spent_bytes: u64,
    pub small_fetch_window_start_virtual_ms: i64,
    pub bucket_tokens: [f64; 4],
    pub bucket_last_credit_virtual_ms: [i64; 4],
    /// Reserved byte-token sub-buckets per class (§6 floors).
    pub reserved_tokens: [u64; 4],
    pub episode_nonce_counter: u64,
    /// Persisted attempt-id mint counter (§13).
    pub attempt_id_counter: u64,
    /// Durable duty-10 evidence refusals (I1.1′), keyed
    /// `scope|data_key|freshness`; cleared only when a planner
    /// activation supersedes at an evidence-success finish.
    pub evidence_refused: Vec<String>,
    /// Durable duty-3b release markers ((b) registration ids
    /// whose engagement charge duty 3b already released).
    pub bootstrap_released: Vec<String>,
    /// Durable bootstrap-window state (I7.1′′): opened by
    /// `begin_bootstrap_window`, closed by the first
    /// `record_bootstrap_outcome` recording.
    pub bootstrap_window_open: bool,
    pub bootstrap_window_opened_at_virtual_ms: Option<i64>,
    pub bootstrap_window_closed_at_virtual_ms: Option<i64>,
    /// Per-subset previous granted outcome (duty 7 transitions).
    pub entitlement_prev_outcome: Vec<(String, bool)>,
    /// Cumulative entitlement probe-cost units charged (§12).
    pub probe_cost_units_spent: u64,
    /// Durable sessionless-meter dedupe: (work_id, seq) already
    /// charged (I3.3′ exactly-once across restarts).
    pub sessionless_seen: Vec<(String, u64)>,
}

impl Default for BudgetCounters {
    fn default() -> Self {
        BudgetCounters {
            slots_in_use: [0; 4],
            byte_spent: [0; 4],
            byte_refill_credit_ms: [0; 4],
            episode_plan_count: Vec::new(),
            episode_b_count: Vec::new(),
            small_fetch_spent_bytes: 0,
            small_fetch_window_start_virtual_ms: 0,
            bucket_tokens: [0.0; 4],
            bucket_last_credit_virtual_ms: [0; 4],
            reserved_tokens: [0; 4],
            episode_nonce_counter: 0,
            attempt_id_counter: 0,
            evidence_refused: Vec::new(),
            bootstrap_released: Vec::new(),
            bootstrap_window_open: false,
            bootstrap_window_opened_at_virtual_ms: None,
            bootstrap_window_closed_at_virtual_ms: None,
            entitlement_prev_outcome: Vec::new(),
            probe_cost_units_spent: 0,
            sessionless_seen: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TombstoneKey {
    RegistrationId(RegistrationId),
    WorkId(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tombstone {
    pub key: TombstoneKey,
    pub reason: CancelReason,
    pub recorded_at_virtual_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorksLedgerEntry {
    pub work_id: String,
    pub episode: EpisodeKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttemptLedgerEntry {
    pub attempt_id: String,
    pub work_id: String,
    pub consumed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoMappingDecl {
    pub scope_string: String,
    pub subset: String,
    pub recorded_at_virtual_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViolationKind {
    ForeignClaim,
    ForeignTokenBump,
    UnplannedAnchor,
    FenceRejected,
    RegistrationAfterBootstrap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViolationRecord {
    pub kind: ViolationKind,
    pub identity: Option<FetchIdentity>,
    pub detail: String,
    pub recorded_at_virtual_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootstrapRecording {
    pub registration_id: String,
    pub outcome: crate::composition::BootstrapOutcome,
    pub evidence_seq: Option<u64>,
    pub recorded_cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TokenSample {
    pub identity: FetchIdentity,
    pub token: u64,
    pub sampled_at_virtual_ms: i64,
}

/// Bootstrap (b) plan registration (I7.1′(b) only): planner plan
/// state, *not* a claimable M7 work. Carries the
/// `RegistrationRecord` fields minus `definition`, plus the
/// engagement charge and deadline (design §2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootstrapRegistration {
    pub identity: FetchIdentity,
    pub shape: ExecutionShape,
    pub triggers: Vec<TriggerSpec>,
    pub depends_on: Vec<FetchIdentity>,
    pub episode_nonce: u64,
    pub seq: u64,
    pub declared_class: FetchClass,
    pub entitlement: EntitlementBinding,
    pub stamp_family: Option<String>,
    pub executor_id: Option<String>,
    pub restamp_on_rotate: bool,
    pub finisher: FinisherKind,
    pub episode_policy: EpisodePolicy,
    pub critical_deadline_ms: Option<i64>,
    pub episode_terminal: bool,
    /// Engagement slot charge validated by §6 budget validation.
    pub charges: u32,
    pub deadline_ms: Option<i64>,
    /// Ordinary WorkDefinition for the failure re-drive
    /// (I7.1′(b)): on recorded failure honouring
    /// `episode_policy.redrive_b_on_failure`, the planner
    /// registers an ordinary registration under the same
    /// episode from this definition.
    pub definition: Option<WorkDefinition>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TargetId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ManifestBinding {
    pub scope_string: String,
    pub revision: i64,
}

/// Durable claim-time sample, keyed `(attempt_id, work_id)` (§7.1/§8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClaimSample {
    pub attempt_id: String,
    pub work_id: String,
    pub token_at_claim: u64,
    pub seq_at_claim: u64,
    /// Virtual time the arm was claimed (duty-10 attribution:
    /// arms claimed within the sampled interval are
    /// attributable to the planner, finished or live).
    pub claimed_at_virtual_ms: i64,
    /// Effective class charged the slot at claim; slot release
    /// returns the slot to this class (I2.5′/I3.1′).
    pub charged_class: FetchClass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalValue {
    Unmetered,
    Metered,
    StorageFreeBytes(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalSnapshot {
    pub value: SignalValue,
    /// Monotonic stamp for gates-fresh checks (I5.2′).
    pub monotonic_stamp_ms: i64,
}

pub trait SignalProbe: Send + Sync {
    fn snapshot(&self) -> SignalSnapshot;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floor {
    Slot(u32),
    ByteShare(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReservedFloors {
    pub critical: u32,
    pub foreground: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowance {
    pub bytes_per_window: u64,
    pub window_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbeCost {
    pub max_probe_calls_per_turn: u32,
    pub cost_units_per_call: u64,
}

/// Host budget declaration (§6). Host-redeclared at every
/// engagement; only counters are durable (§3). Validated pure by
/// `admission::validate_budget` at `Planner::new` and on every
/// charge-changing registration.
#[derive(Clone, Debug, PartialEq)]
pub struct BudgetDecl {
    /// Global slot cap G.
    pub global_cap: u32,
    /// Per-class caps indexed by `FetchClass::index`.
    pub per_class_caps: [Option<u32>; 4],
    /// Critical/Foreground reserved floors, inside G.
    pub reserved_floors: ReservedFloors,
    pub bulk_floor: Floor,
    pub background_floor: Floor,
    pub small_fetch_allowance: Allowance,
    pub buckets: [BucketParams; 4],
    /// (b) engagement charges keyed by registration id (I7.1′(b)).
    pub bootstrap_b_charges: Vec<(RegistrationId, u32)>,
    pub probe_cost_bound: ProbeCost,
    /// Per-class max wait (I2.4′), indexed by class.
    pub max_wait_ms: [Option<i64>; 4],
    /// Per-class attempt ceilings (I9.1′); None = EpisodePolicy default.
    pub max_attempts_by_class: [Option<u32>; 4],
    /// Per-class retry backoff base, snapshotted into EpisodePolicy.
    pub backoff_ms_by_class: [i64; 4],
    /// Declaration home for the EpisodePolicy backoff_max snapshot.
    pub backoff_max_ms_by_class: [i64; 4],
}

/// Token-bucket parameters (§6/§9). Refill restart state is
/// the §9 conservative default, adopted explicitly (no
/// per-deployment declaration home exists in the design):
/// shared buckets restart empty and reserved byte-share
/// sub-buckets restart at their declared full share — see
/// `clocks::REFILL_RESTART_SHARED_TOKENS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BucketParams {
    pub capacity: u64,
    pub refill_per_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FinisherKind {
    Planner,
    HostExecutor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CancelReason {
    WaiterClose,
    Supersede,
    ScopeClose,
    HostAbandonment,
    Revocation,
    PlannerTerminalize,
    WaitExpired,
    /// Lower-priority speculative occupant yielded to higher-priority
    /// admission pressure (general scheduler preemption).
    Preempted,
}

impl CancelReason {
    pub fn code(self) -> &'static str {
        match self {
            CancelReason::WaiterClose => "waiter_close",
            CancelReason::Supersede => "supersede",
            CancelReason::ScopeClose => "scope_close",
            CancelReason::HostAbandonment => "host_abandonment",
            CancelReason::Revocation => "revocation",
            CancelReason::PlannerTerminalize => "planner_terminalize",
            CancelReason::WaitExpired => "wait_expired",
            CancelReason::Preempted => "preempted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelOutcome {
    Tombstoned,
    AlreadyTerminal,
    BootstrapInFlight,
    AlreadyRecorded,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnReport {
    pub terminalized_wait_expired: Vec<RegistrationId>,
    pub violations_recorded: usize,
    pub preemptions_issued: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngagementReport {
    pub reregistered: usize,
    pub tombstones_discharged: usize,
    pub interrupted_consumed: usize,
    pub slots_recomputed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivationDecision {
    pub accepted: bool,
    pub latch_stamp: Option<LatchStamp>,
}

/// Host snapshot of pinned session ids for the eviction veto (§2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinnedSet(pub std::collections::BTreeSet<String>);

impl PinnedSet {
    pub fn contains(&self, session_id: &str) -> bool {
        self.0.contains(session_id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvictOutcome {
    Evicted,
    VetoedPinned,
    NotFound,
}

/// Erased finisher sample (§2/C5, §8): the planner-side view of
/// `query::FinisherSample` plus the atomic declared stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinishSample {
    pub status_ready_or_empty: bool,
    pub refreshing: bool,
    pub scope_generation: u64,
    pub declared_stamp: Option<u64>,
    pub seq: u64,
    pub current_token: u64,
    pub activation: Option<ActivationRecord>,
}

// ---------------------------------------------------------------------
// Deterministic identity rendering (design §2/C4)
// ---------------------------------------------------------------------

/// Length-prefixed rendering: every component is `{len}:{component}`
/// (byte length), joined by `:`, so a component containing the
/// separator is unambiguous.
fn render_components(components: &[String]) -> String {
    components
        .iter()
        .map(|c| format!("{}:{}", c.len(), c))
        .collect::<Vec<_>>()
        .join(":")
}

/// Deterministic M7 work id for an ordinary registration:
/// components (`fetch`, scope_key, data_key, episode_nonce).
pub fn deterministic_work_id(identity: &FetchIdentity, episode_nonce: u64) -> String {
    render_components(&[
        "fetch".to_string(),
        identity.validity_scope().to_string(),
        identity.data_key.clone(),
        episode_nonce.to_string(),
    ])
}

/// Deterministic source-event key for an ordinary registration:
/// source `fetch_orchestration`, event components (scope_key,
/// data_key, freshness, episode_nonce).
pub fn deterministic_source_event(
    identity: &FetchIdentity,
    episode_nonce: u64,
) -> crate::lifecycle::SourceEventKey {
    crate::lifecycle::SourceEventKey::new(
        "fetch_orchestration",
        render_components(&[
            identity.validity_scope().to_string(),
            identity.data_key.clone(),
            identity.freshness.0.clone(),
            episode_nonce.to_string(),
        ]),
    )
}

// ---------------------------------------------------------------------
// Clock / stamps (design §9 types; logic is a later work package)
// ---------------------------------------------------------------------

pub trait Clock: Send + Sync {
    fn monotonic_ms(&self) -> i64;
    fn wall_ms(&self) -> i64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StampClass {
    TriggerTtl,
    Refill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RestartElection {
    Reanchor,
    Restart,
}

/// Durable per-stamp record, written atomically with the stamp (I5.2′′).
#[derive(Clone, Debug, PartialEq)]
pub struct StampRecord {
    pub class: StampClass,
    pub id: String,
    /// m_c at stamp time (pre-restart domain).
    pub virtual_ms: i64,
    pub wall_ms: i64,
    /// R_c at stamp time.
    pub remaining_ms: i64,
    pub election: RestartElection,
    /// Refill stamps only: bucket parameters in force at stamp time.
    pub bucket_snapshot: Option<BucketParams>,
}

// ---------------------------------------------------------------------
// Endpoint declaration (design §11 types)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointDeclaration {
    /// Host transfer endpoint per payload class: `(payload class,
    /// endpoint id)` pairs.
    pub transfer_endpoints: Vec<(String, String)>,
    pub bootstrap_election: BootstrapElection,
    /// I7.1′′ claim rule (one reading per deployment).
    pub bootstrap_window_claims: ClaimWindowRule,
    /// Residue disposition (I7.1′ consolidation). The bound's unit
    /// is not fixed by the design; carried as a plain count.
    pub residue: ResidueDisposition,
    /// Sections (keys) covered by this bootstrap.
    pub bootstrap_sections: Vec<String>,
    /// §10 typed-refusal kind string (durable, deserializable).
    pub bridge_error_kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BootstrapElection {
    /// (a)(i) DEFAULT: host fetch_remote closure omits
    /// planner-registered sections at request construction.
    WireOmission,
    /// (b) plan registrations; bootstrap outcome is the fetch.
    PlanRegistrations,
    /// (a)(ii) spine filter; refused typed until a spine filter
    /// surface exists (`BootstrapSpineFilterUnavailable`, §11).
    SpineFilter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaimWindowRule {
    WaitForReturn,
    ResampleAfterReturn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResidueDisposition {
    LocalBaselineOnly,
    DeclaredOutsideBudget { bound: u64 },
}

// ---------------------------------------------------------------------
// Executor / finisher ports (design §7.4/§7.5/§8 declarations)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmRef {
    pub work_id: String,
    pub attempt_id: String,
    pub ownership_generation: u64,
    pub identity: FetchIdentity,
}

/// Planner-issued arm context (design §2/C5): never raw stores —
/// progress is reported only through the commit callback.
pub struct ArmContext {
    pub arm: ArmRef,
    pub session_id: Option<String>,
    pub session_generation: u64,
    pub virtual_now_ms: i64,
    pub cancellation_message: String,
    pub commit: Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync>,
}

/// One counted chunk report from an executor (§7.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkCommit {
    pub session_id: String,
    pub attempt_gen: u64,
    pub session_gen: u64,
    pub digest: String,
    pub bytes: Vec<u8>,
    pub cumulative_bytes: u64,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutorOutcome {
    Loaded,
    Failed { message: String },
    Abandoned,
}

pub trait LoadExecutor: Send + Sync {
    fn executor_id(&self) -> &str;
    /// Performs the M1 load for a claimed arm. Returning `Loaded`
    /// requires the arm to have driven a load path that activates
    /// (design §7.4 executor contract).
    fn run_load(&self, ctx: &ArmContext) -> ExecutorOutcome;
    /// Planner cancellation request (I8.2′ step 2). Best-effort.
    fn request_cancel(&self, arm: &ArmRef);
}

pub trait TransferExecutor: Send + Sync {
    fn executor_id(&self) -> &str;
    fn fetch_manifest(&self, endpoint: &str, target: &TargetId) -> Result<Manifest, PlanError>;
    fn run_arm(&self, ctx: &ArmContext) -> ExecutorOutcome;
    fn request_cancel(&self, arm: &ArmRef);
}

/// Expected stamp for the finish check (C1 conjunct (3)), sourced
/// from the durable latch / current handle currency — never
/// derived from the finish sample itself (§7.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StampExpectation {
    HandleGeneration(u64),
    DeclaredStamp(u64),
}

/// Per-data-identity query probe (§8 type erasure): the planner
/// never names the query output type `T`.
pub trait QueryProbe: Send + Sync {
    fn current_token(&self) -> u64;
    /// Bare `(token_at_claim, seq_at_claim)`; the planner wraps it
    /// with the `(attempt_id, work_id)` key (§7.1).
    fn sample_at_claim(&self) -> (u64, u64);
    fn sample_at_finish(&self, expect: &StampExpectation) -> FinishSample;
}

/// Production `QueryProbe` adapter over a real
/// `ObservableQuery<T>` (Module 8 §8): every sample is read
/// from the query's atomic finisher surface — the expectation
/// passed to `sample_at_finish` is never echoed back into the
/// sampled fields. The declared variant samples the declared
/// stamp atomically with the snapshot via
/// `finisher_sample_with_declared`.
pub struct ObservableQueryProbe<T> {
    query: ObservableQuery<T>,
    declared: Option<Arc<dyn Fn() -> u64 + Send + Sync>>,
}

impl<T> ObservableQueryProbe<T> {
    pub fn new(query: ObservableQuery<T>) -> Self {
        ObservableQueryProbe {
            query,
            declared: None,
        }
    }

    /// Handle-less variant: `declared` reads the independent
    /// declared stamp source and is invoked under the query
    /// lock (it must not touch this same query).
    pub fn with_declared(
        query: ObservableQuery<T>,
        declared: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        ObservableQueryProbe {
            query,
            declared: Some(declared),
        }
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> QueryProbe for ObservableQueryProbe<T> {
    fn current_token(&self) -> u64 {
        self.query.current_load_generation()
    }

    fn sample_at_claim(&self) -> (u64, u64) {
        let s = self.query.finisher_sample();
        (s.current_token, s.seq)
    }

    fn sample_at_finish(&self, expect: &StampExpectation) -> FinishSample {
        let (sample, declared_stamp) = match (expect, &self.declared) {
            (StampExpectation::DeclaredStamp(_), Some(declared)) => {
                let (s, stamp) = self.query.finisher_sample_with_declared(declared.as_ref());
                (s, Some(stamp))
            }
            _ => (self.query.finisher_sample(), None),
        };
        FinishSample {
            status_ready_or_empty: matches!(
                sample.state.availability,
                Availability::Full | Availability::Empty | Availability::Partial
            ),
            refreshing: matches!(sample.state.activity, Activity::Refreshing),
            scope_generation: sample.scope_generation,
            declared_stamp,
            seq: sample.seq,
            current_token: sample.current_token,
            activation: sample.activation,
        }
    }
}

// ---------------------------------------------------------------------
// Entitlement / bridge ports (design §12/§10 declarations)
// ---------------------------------------------------------------------

/// Host-declared fetch policy gate (general, no device taxonomy).
/// Returning false defers admission; it is not a fetch error.
pub trait FetchPolicy: Send + Sync {
    fn allows_class(&self, class: FetchClass) -> bool;
}

pub trait EntitlementProbe: Send + Sync {
    fn probe(&self, subset: &str) -> ProbeOutcome;
    /// Declared poll bound.
    fn max_staleness_ms(&self) -> i64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeOutcome {
    Granted,
    Revoked,
    Unknown { observed_at_virtual: i64 },
}

/// Spine-backed currency probe (host adapter over `Composition`, §10).
pub trait HandleCurrencyProbe: Send + Sync {
    fn publication_allowed(&self, handle: &ScopeHandle) -> bool;
    fn durable_generation(&self, handle: &ScopeHandle) -> u64;
    fn owner_epoch(&self, handle: &ScopeHandle) -> u64;
    fn namespace(&self, handle: &ScopeHandle) -> String;
    /// Namespace-keyed durable generation for planners engaged
    /// without a presented `ScopeHandle` (I10.3′ expectation
    /// sourcing): `None` keeps the fail-closed typed outcome.
    /// The M7 validity generation is never substituted.
    fn durable_generation_for(&self, _namespace: &str) -> Option<u64> {
        None
    }
    /// Namespace-keyed owner epoch, as above.
    fn owner_epoch_for(&self, _namespace: &str) -> Option<u64> {
        None
    }
}

/// M5 scope-invalidation adapter (host spine wiring, §10/F16).
pub trait ScopeInvalidater: Send + Sync {
    fn invalidate_scope(&self, namespace: &str) -> Result<(), PlanError>;
}
