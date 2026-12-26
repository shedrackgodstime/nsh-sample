# Module 8 Implementation Design — Fetch Orchestration

**Status: design only — nothing implemented.** Translates
[`module8-invariant-specification.md`](module8-invariant-specification.md)
(STABLE, spec-audit-11) into concrete Rust API/types/traits so an
implementation can be built without reopening any settled election.
Companions, all frozen and consulted as authority:
[`client-lifecycle-contract.md`](client-lifecycle-contract.md) (M7 rev. 5),
[`composition-contract.md`](composition-contract.md) (M5),
[`client-server-truth-contract.md`](client-server-truth-contract.md) (M6),
and frozen code `crates/app-model/src/{lib,query,lifecycle,readiness,
composition/spine,server_truth,delivery}/mod.rs` (plus `spine.rs`).

Disposition style follows `module6-implementation-dispositions.md` /
`module7-implementation-dispositions.md` (status header, authority line,
"what exists" tables replaced here by "what will exist", evidence =
conformance plan, deliberate limitations = §16 flags).

**Source-of-truth rule for this document.** Where the spec and frozen
code disagree, or the spec demands a surface frozen code does not have,
this design does **not** silently design around it: §16 lists each such
place as a numbered flag **[F1]…[F17]** with the exact frozen-code
evidence and the smallest additive change (or spec-owner decision) it
needs. Everything else is a direct translation.

## 0. Elections inherited, not reopened

| Decision | Elected reading (spec) | Design consequence |
|---|---|---|
| U1 placement | M8 module above M7; planner-owned graph; M7 work dependency-free, volatile definitions re-registered verbatim at boot (I1.3′) | New `fetch_orchestration` module in `crates/app-model` (§1); definitions carry `dependencies: vec![]`, `periodic: None` (§2) |
| U7 executor | Host executor only; planner never drives M1 loads directly (I1.1′/I1.2′) | `LoadExecutor`/`TransferExecutor` ports (§7); planner claims, hands off, finishes |
| U8 cross-store | Session-store-authoritative two-store protocol; single-domain election explicitly not taken (I10.2′) | `PlanStore` port is a *separate* store from `LifecycleStore` (§3); reconciliation steps (0b)/(0a)/(1)/(2) |
| U9 entitlement surface | **UNRESOLVED in spec.** Blocks election (a) (new M6 client view) | This design builds only election **(b)** (host probe, I5.1′) behind a port (§12); election (a) later implements the same port. Until a probe is wired, entitlement triggers/predicate registrations are refused typed, no-mapping excepted |
| Bootstrap election | (a) default; (b) mechanics fully specified in I7.1′(ii)–(iv) | Both designed (§11): (a)(i) wire omission is the default; (b) plan-registration path implemented as specified |
| Execution shape | Ordinary arms default; delegated only per-kind at registration (I1.2′) | `ExecutionShape::{Ordinary, Delegated}` in the durable registration (§2, §7) |
| Clock restart | (i) wall-pair re-anchoring or (ii) restart, per stamp class; M7 stamps by call-site translation into one virtual domain (I5.2′′) | `VirtualClock` + `StampRecord` (§9) |

Auth-agnosticism (spec header): the module vocabulary contains scope
activation, stamp sources, and classes — never login/auth/session
concepts. `ext/` is untouched (§1); no NSH knowledge enters `crates/`.

---

## 1. Module placement & layout

New module `crates/app-model/src/fetch_orchestration/`, siblings with
`lifecycle/`, `delivery/`, etc. `crates/app-model/src/lib.rs` gains
exactly one line: `pub mod fetch_orchestration;`. No other frozen file
changes except the admitted M1-additive surfaces in
`query/mod.rs` (§8; read-widening **plus** the atomic
activate-and-record restructuring of `activate_pending*`, WP0/F14 —
new work per I1.2′′/I1.1′). `ext/` untouched;
boundary rule `scripts/check-boundaries.sh` must stay green.

```
crates/app-model/src/fetch_orchestration/
  mod.rs       // re-exports; Planner<S,L> declaration; module docs
  types.rs     // FetchIdentity, FetchClass, triggers, RegistrationRecord,
               //   BudgetDecl, EndpointDeclaration, error taxonomy (§2,§6)
  plan_store.rs// PlanStore/PlanTx port + durable records; PlanError (§3)
  blob.rs      // BlobStore port; chunk-commit ordering helpers (§4)
  clocks.rs    // Clock port, VirtualClock, StampRecord, re-anchoring (§9)
  admission.rs // budget validation, slot accounting, denial taxonomy (§6)
  sessions.rs  // SessionRecord/state machine, manifest, two-write fence,
               //   revocation purge, eviction veto (§4,§7)
  episodes.rs  // EpisodeKey/pointer, ledger, counters, reconciliation (§13)
  planner.rs   // engagement sequence, turn() loop duties, claims (§5)
  executor.rs  // LoadExecutor/TransferExecutor/Finisher/QueryProbe ports,
               //   token-bound evidence predicate (§7,§8)
  bridge.rs    // scope-bridge switch/clear/retirement entries (§10)
  bootstrap.rs // election (a)(i) declaration checks, election (b)
               //   recording transaction + cancellation entry (§11)
  entitlement.rs // EntitlementProbe port + poll wiring (§12)
  tests.rs     // unit tests + in-memory PlanStore/BlobStore adapters
               //   (cfg(test), mirroring lifecycle/tests.rs MemStore)
crates/app-model/tests/
  fetch_common/mod.rs  // shared suite + SQLite adapters (rusqlite,
                       //   dev-dependency only, as in tests/common/mod.rs)
  fetch_conformance.rs // suite over in-memory adapters
  fetch_sqlite.rs      // suite over SQLite adapters + reopen tests
```

**Feature gating, following existing patterns.** The default build is
the synchronous core — exactly as `lifecycle`/`delivery` need no
feature. `Cargo.toml` gains **no new features and no new production
dependencies**. The existing `tokio-watch` feature (`dep:tokio`,
`sync` only) gates one optional file,
`async_driver.rs`: a `std::thread` + `std::sync::Condvar` driver (no tokio `time`/`rt`
features are admitted — `tokio::time::interval` would require them and is **not** used)
that waits on a planner wakeup channel and calls `Planner::turn` on that thread,
forwarding `request_cancellation` wakeups. It is additive convenience, never required
for conformance; the sync `turn()` is the semantics. WP8's gate is
`--features tokio-watch` compiling with the dependency set as admitted in §1. SQLite adapters live in tests only,
`rusqlite 0.32 bundled` already a dev-dependency — matching M7
precisely (production `LifecycleStore` adapters are test-supplied;
see flag **[F8]**).

**Generics.**
> ```rust
> pub struct PlannerConfig {
>     pub engagement: EngagementConfig,           // §5.3 cadences, complete field list below
>     pub clock: Arc<dyn Clock>,                  // §9
>     pub load_executor: Option<Arc<dyn LoadExecutor>>,
>     pub transfer_executor: Option<Arc<dyn TransferExecutor>>,
>     pub query_probes: Vec<(FetchIdentity, Arc<dyn QueryProbe>)>, // §8, one per data identity
>     pub entitlement_probe: Option<Arc<dyn EntitlementProbe>>,   // §12; None => typed refusals
>     pub handle_currency: Option<Arc<dyn HandleCurrencyProbe>>, // §10, defined in bridge.rs
>     pub signal_probe: Option<Arc<dyn SignalProbe>>,             // gates-fresh snapshots (§6)
>     pub declared_local_baseline: Vec<FetchIdentity>,            // C4 (§2): expected-bump keys, I1.4′
>     pub scope_invalidater: Option<Arc<dyn ScopeInvalidater>>,   // §10: M5 invalidation adapter, F16
> }
> pub struct EngagementConfig {
>     pub expire_interval_ms: i64, pub min_arm_lease_ms: i64,
>     pub token_poll_interval_ms: i64,       // I1.1′ duty 10
>     pub anchor_enumeration_interval_ms: i64, // I1.1′ duty 11
>     pub orphan_scan_interval_ms: i64,      // I4.3′ duty 8
>     pub finish_observation_interval_ms: i64, // I8.2′ step (3) declared max interval
>     pub arm_lease_ms: [i64; 4],            // per FetchClass; claim lease = virtual_now + this
>     pub arm_policy: ArmPolicy,             // duty 14 per-turn bound (type in §7.2/§7.4)
> }
> impl<S: PlanStore, L: LifecycleStore> Planner<S, L> {
>     pub fn new(coordinator: Arc<LifecycleCoordinator<L>>, plan_store: Arc<S>,
>                lifecycle_store: Arc<L>, config: PlannerConfig)
>         -> Result<Self, PlanError>; // runs §6 budget validation incl. probe-cost bound
> }
> ```
> Host duties (stated, frozen code cannot check — F3): `lifecycle_store` is the *same*
> instance the coordinator wraps; executors/probes/clock are the deployment's single set.
> At `engage` (new step 1a, before re-registration), for every distinct
> `validity_scope()` among durable registrations — handle-presented and handle-less
> alike — the planner reads `scope_lifecycle` via the handed store: `Active` ⇒ no-op;
> otherwise `coordinator.open_scope(scope)`. If the scope is `Closed`, the planner does
> **not** reopen it (reopen would bump validity generation and orphan deduped works);
> engage refuses typed `PlanError::ScopeClosing` for that scope's registrations
> (frozen `claim_attempt` rejects non-`Active` execution/obligation/validity scopes;
> adapter defaults are not relied on).

The planner holds `Arc<LifecycleCoordinator<L>>`, `Arc<S>`, `Arc<L>` (the *same*
store instance the coordinator wraps — host wiring duty, I9.1′; the
planner reads attempts/works only through `L::transact`, never through
a second store). One planner instance per store pair (§10,
one-coordinator precondition). `ArmPolicy` (§7.2/§7.4) is the host-declared
per-turn arm bound: `{ max_arms_per_turn: usize, max_bytes_per_turn: u64 }`.

**Field notes (§1, audit-2 §4.12).** `declared_local_baseline` is host-redeclared
each engagement like `BudgetDecl` and applies to registered identities (§2/§5.2
duty 10). `scope_invalidater` adapter contract (host over `Composition`):
`invalidate_scope(ns)` calls `clear_scope()` iff `ns` is the current durable head
namespace, else returns `Ok` as a no-op (already superseded); a
`TransitionInProgress` from the spine surfaces typed. No deeper per-namespace
invalidation exists in frozen M5.

## 2. Core types (`types.rs`)

```rust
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopeIdentity {
    Handle { namespace: String }, // generation+epoch are engagement state, not identity:
                                 // captured from the ScopeHandle at engage() and stored
                                 // in LatchStamp / HandleCurrencyProbe checks (below)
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
    /// The frozen-M7 validity_scope string for this identity.
    pub fn validity_scope(&self) -> &str { /* namespace | identity */ }
    pub fn is_handle(&self) -> bool { matches!(self, Self::Handle { .. }) }
}

/// Declared stamp source for handle-less registrations (I5.3′).
/// Admissible only if the finisher sampling surface can sample it
/// atomically with the snapshot (§8) — else registration refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampSourceDecl {
    pub source_id: String,          // host name for diagnostics
    pub sampleable_atomically: bool, // host assertion; see §8/F2
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchClass { Critical, Foreground, Background, Bulk }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionShape { Ordinary, Delegated }

/// Planner-side trigger kinds (I5.1′, I1.1′). `PeriodicRefire` is
/// re-emitted by the planner loop as a fresh trigger instance —
/// never an M7 anchor.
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
pub enum TriggerGate { UnmeteredOnly, StorageMinBytes(u64) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerSpec {
    pub kind: TriggerKind,
    pub gates: Vec<TriggerGate>,
    pub ttl_ms: Option<i64>,        // virtual-domain TTL (I5.3′)
    pub latch_once: bool,           // OnScopeActivation latch semantics
}
```

Trigger combination rule (I5.1′): multiple `TriggerKind`s on one registration
are **OR** (any kind firing fires the trigger instance). There is no
AND-of-kinds field on `TriggerSpec`; AND is expressible only within one
trigger instance, via its `gates` vec (every gate must pass, gates-fresh
per §6). A deployment needing AND across kinds must register separate
registrations/triggers composed by the host — the planner never guesses.

```rust
/// Fire-time latch state, durable (I5.3′, I10.1′).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LatchStamp {
    pub scope_string: String,
    /// Handle-presented: (durable_generation, owner_epoch) of the firing handle.
    /// Handle-less: (declared stamp value, 0).
    pub generation: u64, pub owner_epoch: u64,
    pub stamp: u64, // atomic declared-source value for handle-less; == generation for handles
}
```

Latch equality is full-tuple equality (I5.3′: new handle = new generation **or** new
owner_epoch at the same generation — adoption under a fresh `Composition` instance
re-fires only if the tuple differs; same instance re-engagement never re-fires).

```rust
/// Durable registration record — the plan. One per FetchIdentity
/// per episode pointer; re-registration at boot is verbatim (§5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationRecord {
    pub identity: FetchIdentity,
    pub shape: ExecutionShape,
    /// Exact WorkDefinition contents (id+version+all policy fields),
    /// validated at registration: periodic=None, durability=
    /// DurableObligation (or Persisted+redeclaration step),
    /// dependencies=[], uncertain_outcome=SafeRetry,
    /// require_completion_evidence=true, shape-consistent
    /// delegated_module/recovery_by_module (+started_reclaim iff Delegated),
    /// validity_scope=Some(identity.validity_scope()).
    pub definition: WorkDefinition, // crate::lifecycle::*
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
    pub finisher: FinisherKind, // Planner | HostExecutor
    /// Episode policy stated at registration (I1.1′ periodic re-fire,
    /// I5.4′ UncertainOutcome disposition, I7.1′(b) re-drive).
    pub episode_policy: EpisodePolicy,
    /// Critical deadline (I7.3′), virtual domain.
    pub critical_deadline_ms: Option<i64>,
    /// Set at engage step 1 in the same plan transaction that observes
    /// `created=false` for a terminal work (§2 identity block, audit-2 §4.4).
    pub episode_terminal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntitlementBinding {
    /// Vacuous-true, durable, immutable for sessions created under
    /// it (I4.2′). Host assertion at engagement (§12).
    NoMappingDeclared,
    Mapped { subset: String, record_namespace: String },
}
```

The `RecordScope` generation is resolved at probe time from the current handle
(`handle.record_scope()`); a durable binding never freezes a generation
(rotation is translated through the subset map, I5.1′).

**Record types named by §§3/6/7/11/13** (C5; fields normative for WP1;
adapters persist exactly these):

```rust
pub struct SessionRecord {
    pub session_id: String, pub identity: FetchIdentity, pub target_id: TargetId,
    pub binding: ManifestBinding,            // entitlement binding snapshot at create (I4.2′)
    pub state: SessionState,                 // Queued/Active/Paused/Verifying/Complete/Failed/Abandoned/Revoked
    pub session_generation: u64,             // bumped by step (1) and by revocation (I4.3′)
    pub recorded_attempt_generation: u64,    // sentinel = u64::MAX between steps (1) and (2)
    pub manifest: Option<Manifest>, pub committed_chunks: Vec<ChunkMeta>,
    pub committed_bytes: u64, pub charged_bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState { Queued, Active, Paused, Verifying, Complete, Failed, Abandoned, Revoked }
/// Erased view handed to the finisher for the bulk alternative (§7.5/C1).
pub struct SessionFinishView { pub session_id: String, pub state: SessionState }
pub struct TriggerState { pub identity: FetchIdentity, pub spec_index: usize,
    pub fired_at_virtual_ms: Option<i64>, pub ttl_expires_virtual_ms: Option<i64>,
    pub latch: Option<LatchStamp>, pub consumed: bool }
pub struct WaiterRecord { pub waiter_id: WaiterId, pub identity: FetchIdentity,
    pub class: FetchClass, pub durability_durable: bool /* per I6.2′ table by class */ }
pub struct BudgetCounters { pub slots_in_use: [u32; 4], pub byte_spent: [u64; 4],
    pub byte_refill_credit_ms: [i64; 4], pub episode_plan_count: Vec<(EpisodeKey, u64)>,
    pub episode_b_count: Vec<(EpisodeKey, u64)>, pub small_fetch_spent_bytes: u64,
    pub small_fetch_window_start_virtual_ms: i64,
    pub bucket_tokens: [f64; 4], pub bucket_last_credit_virtual_ms: [i64; 4],
    pub reserved_tokens: [u64; 4], pub episode_nonce_counter: u64,
    pub attempt_id_counter: u64 }
pub struct Tombstone { pub key: TombstoneKey /* RegistrationId | WorkId(occurrence) */,
    pub reason: CancelReason, pub recorded_at_virtual_ms: i64 }
pub struct WorksLedgerEntry { pub work_id: String, pub episode: EpisodeKey }
pub struct AttemptLedgerEntry { pub attempt_id: String, pub work_id: String, pub consumed: bool }
pub struct NoMappingDecl { pub scope_string: String, pub subset: String, pub recorded_at_virtual_ms: i64 }
pub struct ViolationRecord { pub kind: ViolationKind, pub identity: Option<FetchIdentity>,
    pub detail: String, pub recorded_at_virtual_ms: i64 }
pub struct BootstrapRecording { pub registration_id: String, pub outcome: BootstrapOutcome,
    pub evidence_seq: Option<u64>, pub recorded_cancelled: bool }
pub struct TokenSample { pub identity: FetchIdentity, pub token: u64, pub sampled_at_virtual_ms: i64 }
pub struct BootstrapRegistration { /* RegistrationRecord fields minus definition/work_id,
    plus: charges: u32, deadline_ms: Option<i64> — all fields listed in §2 by reuse */ }
pub enum EpisodePolicy { /* per-registration, recorded durable */
    pub max_attempts: u32,                    // per class ceiling applied by default if None at reg
    pub uncertain_disposition: UncertainDisposition, // RecoverSafeRetry | PlannerTerminalize
    pub redrive_b_on_failure: bool,           // I7.1′(b)(ii)
    pub periodic_refire_episode: PeriodicEpisodeRule, // NewEpisodePerRefire | SameEpisodeUntilExhausted
    pub backoff_initial_ms: i64,              // per-class backoff declared in BudgetDecl (§6), snapshotted here
    pub backoff_max_ms: i64,
}
pub struct TargetId(pub String); pub struct ManifestBinding { pub scope_string: String, pub revision: i64 }
pub struct SignalSnapshot { pub value: SignalValue, pub monotonic_stamp_ms: i64 } // I5.2′; SignalValue = Unmetered | Metered | StorageFreeBytes(u64)
pub trait SignalProbe: Send + Sync { fn snapshot(&self) -> SignalSnapshot; }
pub enum Floor { Slot(u32), ByteShare(u64) }
pub struct ReservedFloors { pub critical: u32, pub foreground: u32 }
pub struct Allowance { pub bytes_per_window: u64, pub window_ms: i64 }
pub struct ProbeCost { pub max_probe_calls_per_turn: u32, pub cost_units_per_call: u64 }
pub enum FinisherKind { Planner, HostExecutor }
pub enum CancelReason { WaiterClose, Supersede, ScopeClose, HostAbandonment, Revocation, PlannerTerminalize, WaitExpired }
pub enum CancelOutcome { Tombstoned, AlreadyTerminal, BootstrapInFlight, AlreadyRecorded }
pub struct TurnReport { pub terminalized_wait_expired: Vec<RegistrationId>, pub violations_recorded: usize }
pub struct EngagementReport { pub reregistered: usize, pub tombstones_discharged: usize,
    pub interrupted_consumed: usize, pub slots_recomputed: u32 }
pub struct ActivationDecision { pub accepted: bool, pub latch_stamp: Option<LatchStamp> }
pub struct ArmContext { pub arm: ArmRef, pub session_id: Option<String>, pub session_generation: u64,
    pub virtual_now_ms: i64, pub cancellation_message: String,
    pub commit: Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync> } // planner-side §4 commit; never raw stores
pub struct FinishSample { pub status_ready_or_empty: bool, pub refreshing: bool,
    pub scope_generation: u64, pub declared_stamp: Option<u64>, pub seq: u64,
    pub current_token: u64, pub activation: Option<ActivationRecord> } // erased FinisherSample<T> (§8)
```

Backoff applies only through the M7 definition: at registration and at boot
re-registration the planner sets `definition.retry_delay_ms` from the episode's
snapshot (`backoff_initial_ms`, grown as `min(initial × 2^(consumed−1), backoff_max_ms)`
using the durable episode count), and `BudgetDecl` gains `backoff_max_ms_by_class:
[i64; 4]` as the declaration home for the snapshot. No other backoff mechanism exists;
frozen `retry_not_before_ms` stamping governs per attempt.

`EpisodeKey { identity: FetchIdentity, nonce: u64 }`. `PlanTx` gains
`fn endpoint_declaration(&self) -> Option<EndpointDeclaration>` /
`fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()>` and
`fn restart_elections(&self) -> Vec<(StampClass, RestartElection)>` (C11); all `put_*`
return `Result<(), ()>` uniformly (`put_counters` included).

`BootstrapRegistration` above is planner plan state, *not* a claimable M7 work
(I7.1′(b) only). `WaiterId`/`RegistrationId` are string newtypes (§2, C4);
`TombstoneKey` is `RegistrationId | WorkId(String)`; `ViolationKind` enumerates
`ForeignClaim | ForeignTokenBump | UnplannedAnchor | FenceRejected |
RegistrationAfterBootstrap` (duty-9–11 records, §5.2); `BootstrapOutcome`,
`UncertainDisposition::{RecoverSafeRetry, PlannerTerminalize}`,
`PeriodicEpisodeRule::{NewEpisodePerRefire, SameEpisodeUntilExhausted}`, and
`SignalValue::{Unmetered, Metered, StorageFreeBytes(u64)}` are the closed
enums named inline above. Bucket accrual state (`bucket_tokens`,
`bucket_last_credit_virtual_ms`) is persisted here so §6 accrual is exact
across restarts.

Validation at `Planner::register` (typed `PlanError`, never silent): `definition.periodic.is_some()`
→ `PeriodicForbidden`; `definition.durability == Ephemeral` → `EphemeralForbidden`;
`definition.durability == Recoverable` → `RecoverableForbidden` (spec admits only
`DurableObligation`, or `Persisted` whose stated re-declaration step is §5.1 step 1);
`!definition.dependencies.is_empty()` → `DependenciesForbidden` (planner graph lives in
`depends_on` only, I1.3′); `definition.uncertain_outcome != SafeRetry` →
`UncertainOutcomeForbidden` (I10.2′(3): WaitForEvidence park explicitly avoided);
`!definition.require_completion_evidence` → `EvidenceNotRequired` (frozen finish would
resolve Succeeded without I1.2′′ evidence, `lifecycle:1439`); shape/delegation consistency —
`Ordinary` with `delegated_module.is_some()`, or `Delegated` with
`delegated_module.is_none() || !recovery_by_module` → `ShapeDefinitionMismatch`;
`validity_scope.is_none()` → `ValidityScopeRequired`; cross-kind string collision →
`ScopeStringCollision`; handle-less with `!sampleable_atomically` →
`StampSourceNotSampleable`; entitlement trigger or mapped binding with no probe wired →
`EntitlementSurfaceUnavailable`; graph cycle over `depends_on` → `GraphCycle`;
registration-after-bootstrap-start for a bootstrap-covered key → `BootstrapAlreadyStarted`
(new variant; covered-key set from `EndpointDeclaration.bootstrap_sections`, C8);
duplicate active identity under a different episode pointer while a non-terminal episode
exists → `DuplicateRegistration`. Budget revalidation (G, per-class caps, (b) charges,
probe-cost bound) re-runs on every `register()` that adds charges, not only at `new`.
`RegistrationRecord.class` is deleted; `declared_class` is the sole declared class.
Delegated definitions must additionally declare `started_reclaim` (`Some(..)`, §7.3/C14);
an `Ordinary` definition carrying `started_reclaim` intent is not refused on that field
alone (the frozen claim cross-check applies only to delegated claims).

**Deterministic work identity.** For ordinary registrations the planner mints
`work_id` from the components (`fetch`, `scope_key`, `data_key`, `episode_nonce`)
and `source_event` from (`fetch_orchestration`, `scope_key`, `data_key`,
`freshness`, `episode_nonce`), every component length-prefixed
(`{len}:{component}` joined by `:`; see Rendering below), where `scope_key` is
`identity.validity_scope()`. `payload_ref` = the same work_id;
`execution_scope` = `None`; `obligation_owner` = `identity.validity_scope()` (so
scope-close policies key on the validity string; `open_scope` duty above applies).
Boot re-registration reuses both ids verbatim: frozen dedupe returns the existing work
(created=false); if that work is terminal the episode is complete — the planner records
terminality and does **not** attach (I6.1′); a fresh fetch mints a new episode nonce.
`RegistrationId` is a newtype over `String` = the episode-scoped registration key
`(FetchIdentity, episode_nonce)` rendered canonically; every API taking `RegistrationId`
resolves through it, never through a bare work_id.

**Nonce minting:** `episode_nonce` is allocated from a persisted monotonic counter in
`BudgetCounters`, incremented in the same plan transaction that writes the
registration/pointer using it; a crashed mint consumes the value (gaps are harmless,
reuse is forbidden). **Rendering:** every component of `work_id`, the source-event key
and `RegistrationId` is length-prefixed (`{len}:{component}` joined by `:`); a
component containing the separator is therefore unambiguous. **Terminality:** engage
step 1, in the same plan transaction that observes `created=false` for a terminal work,
sets `RegistrationRecord.episode_terminal = true` (new field); duty 13 never admits a
terminal episode; a fresh fetch requires a new registration with a newly minted nonce.
**`open_scope`:** at engage (new step 1a, before re-registration), for every distinct
`validity_scope()` among durable registrations — handle-presented and handle-less
alike — the planner reads `scope_lifecycle` via the handed store: `Active` ⇒ no-op;
otherwise `coordinator.open_scope(scope)`. If the scope is `Closed`, the planner does
**not** reopen it (reopen would bump validity generation and orphan deduped works);
engage refuses typed `PlanError::ScopeClosing` for that scope's registrations.

**Waiter API.** `pub fn attach_waiter(&self, reg: &RegistrationId, waiter: WaiterRecord) -> Result<(), PlanError>`
and `pub fn leave_waiter(&self, reg: &RegistrationId, waiter: &WaiterId) -> Result<(), PlanError>`,
each performing the §6 same-transaction reclassification. Recovery disposition (I6.2′):
at engage step (6c), for every non-terminal ordinary execution, if its durable waiter set
is empty it is paused/cancelled via the §14 tombstone path (session → `Paused` where a
session exists, else `cancel_work` after tombstone) **without** episode consumption and
without recording abandonment; ephemeral-class executions follow the same rule treated
as expected recovery. Executions with durable waiters resume normally.

**Eviction API.** `pub fn evict(&self, session_id: &str, pinned: &dyn Fn() -> PinnedSet) -> Result<EvictOutcome, PlanError>`
— the delete-time veto is `pinned()` invoked *inside* the eviction plan/blob transaction
sequence (blob delete then session record update), fenced by `session_generation`;
`PinnedSet` is a host-supplied snapshot type defined here (set of session ids). Raw
`BlobTx` handles are never exposed to executors (see C5 `ArmContext`).
`EvictOutcome::{Evicted, VetoedPinned, NotFound}` is returned typed; a vetoed delete
leaves bytes and session record untouched.

**Local-baseline / migration declarations (I1.4′).** `PlannerConfig` gains
`declared_local_baseline: Vec<FetchIdentity>` — host-declared local-store-only reads
whose load-generation bumps are expected (duty 10 re-baselines them at engage and on
scope transitions). The set is host-redeclared each engagement like `BudgetDecl` and
applies to registered identities. Any other host remote refresh/reconnect site for a registered key is
an I1.1′ violation by detection; there is no undeclared retained fetch decision.

## 3. Plan/session store port (`plan_store.rs`)

Mirrors `LifecycleStore`/`LifecycleTx` exactly (lifecycle/mod.rs
§"Store port"): snapshot transaction, closure error rolls back and
propagates typed, `Err(())` conflict channel on puts mapped to
`PlanError::Store` by the planner, **no defaults for core semantics**
(an adapter omitting a required method fails to compile).
`PlanTx` puts are unchecked upserts (unlike frozen generation-CAS
`replace_work`): they are safe only under the single-writer
owner-epoch discipline (§5.1) — exactly one engaged planner writes;
adapters need not CAS session/counter puts, and WOULD two writers
run, fencing (owner epoch + I4.3′ generations) is the stated guard,
not the store port.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    Store,
    NotEngaged,                 // sole-coordinator / engagement preconditions
    PeriodicForbidden, EphemeralForbidden, ValidityScopeRequired,
    RecoverableForbidden, DependenciesForbidden, UncertainOutcomeForbidden,
    EvidenceNotRequired, ShapeDefinitionMismatch,
    ScopeStringCollision, StampSourceNotSampleable,
    EntitlementSurfaceUnavailable, BootstrapSpineFilterUnavailable,
    ScopeTransferUnsupported, RuntimeSuspended,
    GraphCycle, BudgetInvalid,        // §6 validation failures
    DuplicateRegistration, NotFound,
    BootstrapAlreadyStarted,          // §2/§11 registration-after-bootstrap
    BootstrapInFlight, AlreadyRecorded, // §11 typed returns
    ScopeClosing,                       // §2/§5.1 engage step 1a: scope Closed, not reopened
    ExecutorUnconfigured,               // §5.2 duty 9: unbound registration, empty executor set
}
impl From<crate::lifecycle::LifecycleError> for PlanError { /* typed map, §6 table */ }

pub trait PlanTx {
    // registrations + graph (I10.1′)
    fn registrations(&self) -> Vec<RegistrationRecord>;
    fn bootstrap_registrations(&self) -> Vec<BootstrapRegistration>;
    fn graph_edges(&self) -> Vec<(FetchIdentity, FetchIdentity)>;
    fn put_registration(&mut self, r: &RegistrationRecord) -> Result<(), ()>;
    fn put_bootstrap_registration(&mut self, r: &BootstrapRegistration) -> Result<(), ()>;
    // triggers + TTLs + latch (I5.3′)
    fn trigger_states(&self) -> Vec<TriggerState>;
    fn put_trigger_state(&mut self, s: &TriggerState) -> Result<(), ()>;
    // budgets / counters (I3.1′, I9.1′, I10.2′ step 4)
    fn counters(&self) -> BudgetCounters;      // slots per effective class,
                                               // byte-bucket spent/refill,
                                               // ordinary + (b) episode counts
    fn put_counters(&mut self, c: &BudgetCounters) -> Result<(), ()>;
    fn endpoint_declaration(&self) -> Option<EndpointDeclaration>;
    fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()>;
    fn restart_elections(&self) -> Vec<(StampClass, RestartElection)>; // §9/C11, durable per class
    fn put_restart_election(&mut self, class: StampClass, e: RestartElection) -> Result<(), ()>;
    fn scope_close_policies(&self) -> Vec<(String, crate::lifecycle::ClosurePolicy)>; // §14/C15
    fn put_scope_close_policy(&mut self, scope: &str, p: crate::lifecycle::ClosurePolicy) -> Result<(), ()>;
    // sessions + manifests + progress (I4.1′/I4.2′)
    fn sessions(&self) -> Vec<SessionRecord>;
    fn put_session(&mut self, s: &SessionRecord) -> Result<(), ()>;
    // tombstones (I8.2′)
    fn tombstones(&self) -> Vec<Tombstone>;
    fn put_tombstone(&mut self, t: &Tombstone) -> Result<(), ()>;
    // waiters, per durability table (I6.2′): Critical/Foreground durable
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
    fn attempt_ledger(&self) -> Vec<AttemptLedgerEntry>; // (attempt_id, work_id, consumed: bool)
    fn put_attempt_ledger(&mut self, e: &AttemptLedgerEntry) -> Result<(), ()>;
    fn claim_owner_epoch(&mut self) -> Result<u64, ()>; // §5.1: claimed in engage's first tx
}
```

Slot/byte/episode counters are persisted (`counters()`/`put_counters()`) and reconciled,
never derived across stores. `consumed` in the attempt ledger is the exactly-once record
shared by duties 2/3/4 and §13 reconciliation.

pub trait PlanStore {
    type Tx: PlanTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>;
}
```

Every durable content enumerated in I10.1′ has a named slot above:
registrations, graph edges, classes, triggers+TTLs, budgets/episode
counters (including the partitioned (b) count inside
`BudgetCounters::episode_b_count`), manifests+progress (in
`SessionRecord`), exact `WorkDefinition` contents, tombstones,
waiter sets, episode pointers, clock-epoch id, claim-time sequence
samples, works-per-episode and attempt-id ledgers, recorded attempt
ownership generations (in `SessionRecord`), per-stamp
(virtual, wall, R_c) records, last pre-restart virtual value,
no-mapping declarations, latch fire-time state, stamp-source family,
bucket parameter snapshots (in `StampRecord`, §9), the endpoint
declaration, per-class restart elections, scope-close policies, and
the owner epoch. Budget *declarations* (`BudgetDecl`, §6) are **not**
durable: they are host-redeclared at engagement and revalidated
before use; only counters are durable, and a changed declaration
applies prospectively (outstanding stamp snapshots are never
rewritten, §9).

**Adapters, matching M7.** (i) In-memory: `MemPlanTx` clone-state
transaction in `fetch_orchestration/tests.rs` (cfg test), identical
shape to `MemTx` in `lifecycle/tests.rs`. (ii) SQLite: in
`tests/fetch_common/mod.rs`, `rusqlite` dev-dependency, adapter
declaration as in `tests/lifecycle_sqlite.rs`: `BEGIN IMMEDIATE`,
WAL + `synchronous=FULL` + `busy_timeout`, snapshot load/writeback,
**fail-loud loading** — unknown persisted enum strings are explicit
errors, no silent row dropping, no writeback after a failed load.
Schema is per-adapter (M7 dispositions precedent); column layout is
an open point (§17), the *transaction contract* is the conformance
surface.

## 4. Blob store port (`blob.rs`)

`session_blob` domain (I4.3′), distinct from the plan store, keyed by
(session, digest) so re-delivery after crash is idempotent (I4.2′):

```rust
pub trait BlobTx {
    fn get_chunk(&self, session_id: &str, digest: &str) -> Option<Vec<u8>>;
    fn put_chunk(&mut self, session_id: &str, digest: &str, bytes: &[u8]) -> Result<(), ()>;
    fn delete_chunk(&mut self, session_id: &str, digest: &str) -> Result<(), ()>;
    fn chunk_keys(&self) -> Vec<(String, String)>; // orphan scan input
}
pub trait BlobStore {
    type Tx: BlobTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>;
}
```

Ordering duty (planner-side, `sessions.rs`): **bytes durable before
progress record** — `commit_chunk` (§7.4) writes the blob first (its own
transaction), only then the plan-store transaction that advances
progress and charges bytes (I3.3′). Purge deletes bytes **then**
records `Revoked` (I4.3′). Orphan scan is a planner-loop duty at
declared cadence (§5): blob keys not referenced by any live session
manifest chunk are re-purged. `BlobStore` has no M7 precedent — it is
owned here as an M8 invention for the spec's distinct `session_blob`
domain, under the same snapshot-transaction discipline as §3,
adapters in WP7; executors never receive raw `BlobTx` handles (§7.4).

## 5. Planner engine (`planner.rs`)

### 5.1 Engagement sequence (I10.1′ boot order, composed by host)

`bootstrap()` is host/M5-called; the planner never calls it. The host
composes, in this exact order, using planner entry points:

```
host: bridge.prepare_switch / prepare_clear   (§10; advance validity FIRST)
host: spine.begin_scope / clear_scope          (frozen M5)
host: planner.register_critical_set(...)       // if not yet durable; BEFORE engage
                                               //   (I10.1′: critical-set registration/reload
                                               //   precedes re-registration→recover)
planner.engage(handle)                         // steps below
host/planner.begin_bootstrap_window() // REQUIRED: deadline stamps, window opens
host: spine.bootstrap(handle, …)               // frozen M5; (b) finisher records outcome
                                               //   after bootstrap() returns, before first
                                               //   turn() (§11)
planner.turn() …                               // loop, first turn reconciles (b)
```

`Planner::engage(&self, handle: Option<&ScopeHandle>) -> Result<EngagementReport, PlanError>`
performs, in one call, the I10.2′ normative boot execution order
(numbering ≠ execution order):

1a. **`open_scope` pass (before re-registration):** for every distinct
   `validity_scope()` among durable registrations — handle-presented and
   handle-less alike — the planner reads `scope_lifecycle` via the handed
   store: `Active` ⇒ no-op; otherwise `coordinator.open_scope(scope)`. If the
   scope is `Closed`, the planner does **not** reopen it (reopen would bump
   validity generation and orphan deduped works); engage refuses typed
   `PlanError::ScopeClosing` for that scope's registrations (§2).
1. **Reload + verbatim re-registration**: load registrations from the
   plan store; for each ordinary node `coordinator.register_definition(definition.clone())`
   then `register_work(definition_id, work_id, source_event, payload_ref,
   execution_scope, obligation_owner, validity_scope)` with the
   deterministic values of §2 (`work_id`, `source_event` key,
   `payload_ref = work_id`, `execution_scope = None`,
   `obligation_owner = validity_scope()`, `validity_scope =
   Some(identity.validity_scope())`).
   `register_definition` is infallible (frozen, `lifecycle:751`); there is no error to
   surface here. Version currency is enforced by frozen code afterwards: works whose
   durable `definition_version` differs from the re-registered definition are dispositioned
   by `recover()` under the *current* definition's declared `version_mismatch` policy
   (explicit-policy migration under `MigrateToCurrent` is spec-sanctioned; planner-driven
   silent migration is not), and claim/finish against a never-re-registered definition
   fails typed `UnknownDefinition`, which the planner surfaces via `PlanError::from`.
   Boot re-registration returns `created=false` for existing works (incl. terminal ones):
   terminal ⇒ episode complete (C4), never an attach; in the same plan transaction
   `RegistrationRecord.episode_terminal = true` is set (§2, audit-2 §4.4).
   (b) registrations are *not* created as M7 works (§11).
2. **`recover()`** — `recover()` is refused by frozen M7 while `Suspended|Terminated` (`lifecycle:2785`;
   `Created` is accepted, so `runtime_started` is a host precondition, not a frozen gate).
   If refused, `engage` returns `Err(PlanError::RuntimeSuspended)` (new variant, mapped per
   C9) **before** steps 3–7 and the host must not call `bootstrap()`; engagement is retried
   after resume. No partial discharge is claimed across a suspended boot.
   Decisions returned are the actor for
   interrupted-attempt consumption recording (I5.4′): the planner
   snapshots `attempts()` before `recover()`, diffs after, and records
   `Interrupted` consumption per episode (§13) in the same engagement.
3. **(0b) tombstone discharge** (§14) — immediately after `recover()`,
   before clock work, before `bootstrap()`; idempotent re-check is
   the loop's first duty.
4. **(0a) clock re-anchoring** (§9) — one plan-store transaction:
   per-stamp re-anchor/restart + new epoch id.
5. **(1) expiry pass** `expire_claims(virtual_now)` + consumption/slot
   recording for every expiry observed (diff method, §5.3).
6. **(2) episode reconciliation** (§13): `max(plan, history)` per
   episode over ledger works via handed-store `attempts()`; (b)
   episodes use the partitioned formula. Before episode reconciliation, recompute
   live slot occupancy from handed-store `attempts()` (outcome `None`, over ledger works) and
   rewrite `BudgetCounters` slot fields in one plan transaction; persisted counters that
   disagree are corrected to the recomputed occupancy (a crash between slot increment and
   claim/ledger reservation is the only divergence source, and reservation-first bounds it to
   zero live attempts).
   6b. **Slot + token re-baseline.** Recompute slot occupancy (C3) and re-baseline every
   registered query's `TokenSample` to `QueryProbe::current_token()` (scoped resets and
   local-baseline epochs inside host-called `begin_scope`/`bootstrap` are expected bumps,
   I1.1′ — re-baselining at engage is what makes them attributable-expected rather than
   violations). 6c. **Waiter-set recovery disposition** (C4): §2 waiter API recovery
   rule — non-terminal ordinary executions with an empty durable waiter set are
   paused/cancelled via the §14 tombstone path without episode consumption and without
   recording abandonment; ephemeral-class executions are treated as expected recovery;
   executions with durable waiters resume normally.
7. Returns; host calls `bootstrap()`; first `turn()` runs (0)
   re-check, then (3) session-state reconciliation (§5.2 duty list —
   complete sessions whose M7 finish was lost are re-driven to
   evidence-finish idempotently; definitions declare `SafeRetry`,
   `WaitForEvidence` park explicitly avoided, I10.2′(3)). Re-drive
   attempt choice: the existing lost-finish attempt is reused when
   `attempts()`/the attempt ledger shows a live (`outcome = None`)
   attempt for that work under this coordinator instance; otherwise
   a new claim is made under the same episode, ledger entry reserved
   first (§13/C3). Host (b) recording happens between `bootstrap()`
   return and this first `turn()` (§11). Then (4)
   counter durability is already satisfied by the store (only
   volatile rate *estimates* reset — they live in planner memory,
   never in `PlanTx`).

Planner claims occur only after (0b)–(2) (I10.2′): `engage` makes no
claims; the admission path in `turn()` is unreachable before it.

**Engagement precondition (host-declared, I1.1′ sole claimer).**
Engagement requires the host declaration that no foreign claimer
will claim planner-registered works or publish to planner-registered
queries except through the configured executors/probes in
`PlannerConfig` (§1). Frozen code cannot check other processes;
the planner records the declaration at `Planner::new`/`engage` and
enforces it by detection (duty 9/10 violations, §5.2), never by
prevention — prevention rests solely on this deployment
precondition (cf. §14 resurrection window).

**Precondition surfacing (typed, I1.2′/I10.3′).** `Planner::new`
rejects: two planners over one plan store without an owner epoch —
the store port carries `owner_epoch` claimed in `engage`'s first
transaction via `PlanTx::claim_owner_epoch` (§3; like M5's
`claim_owner_epoch`); a second live
`Planner` over the same store gets `PlanError::NotEngaged` until it
admits fenced (zombie chunk commits then rejected by I4.3′ fencing).
A `Planner` constructed over a coordinator whose store is a different
instance than the handed `Arc<L>` cannot be detected from frozen code
(no store accessor) — host duty, flag **[F3]**.

### 5.2 `turn()` — exhaustive duty list (I5.4′), normative order

```rust
pub fn turn(&self) -> Result<TurnReport, PlanError>
```

Virtual now is read from the §9 `Clock` in `PlannerConfig`; wall time
enters only via the clock's pairs (`turn(wall_now_ms)` is deleted to
prevent domain mixing, I5.2′).

1. `promote_retry_due(virtual_now)` on the coordinator.
2. `expire_claims(virtual_now)` at the declared maximum interval
   (validated `expire_interval_ms ≤ min_arm_lease_ms`, §5.3);
   record episode consumption + slot release for each expiry
   observed (actor named: planner loop, I1.2′(ii)/I9.3′(c)).
3. Finish observation: poll the planner's known attempt ids via the
   handed store's `attempts()` (the named observation surface,
   I5.4′); apply slot release (I3.1′) and episode recording
   (I9.1′/I9.3′) exactly once per attempt.
3b. **(b) first-turn reconciliation:** for each bootstrap registration with a recorded outcome, confirm charge released (never
   re-apply); for each with no recording (crash before host recording consumed nothing —
   release its engagement charge exactly once here).
4. `Waiting(UncertainOutcome)` disposition in-process (I1.2′(iii)):
   per-registration reading — `SafeRetry` → `coordinator.recover()`
   in this turn, then tombstone (0) re-check; terminalize per episode
   policy instead where so declared. …then record
   episode consumption + slot release for every attempt this `recover()` flipped to
   `Interrupted` (same before/after diff as engage step 2, recorded via the attempt ledger,
   exactly once); terminalize-per-policy means: write tombstone (C15/§14 step 1) then
   `cancel_work` in duty 5's reconciliation. The in-process `recover()` is *global*: it
   dispositions every non-terminal work (interrupting foreign live attempts, applying
   version policies), not only the named `Waiting(UncertainOutcome)` work — the diff
   therefore covers all attempts it flips. No process restart required.
   During runtime suspension: deferred to resume (episode policy may
   planner-terminalize; one reading per registration), expiry
   recording continues (I5.4′).
5. Tombstone reconciliation, step (0) re-check (I8.2′; boot discharge
   already done in (0b)).
6. Deadline timers (I7.3′): critical-presentation expiry only — never
   cancels bootstrap epochs, never calls M3 `reconcile_*`, never
   claims/finishes M7 work; triggers the Q8′ path for the hung arm.
7. Entitlement revalidation (I4.2′ points: session create, every arm
   boundary, `Verifying`, first use) via probe (§12).
8. Blob orphan scan (declared cadence, I4.3′).
9. Foreign-claim detection (I1.1′): work-record ownership/state
    polling over handed-store `attempts()`/`works()`; executor attribution: a violation iff
    (registration `executor_id` is bound **and** attempt `executor_id` ≠ bound) **or**
    attempt `executor_id` ∉ configured set for that shape, where the configured set is
    `{load_executor.executor_id()}` / `{transfer_executor.executor_id()}` per shape (empty
    when that executor is `None`; such a claim is impossible in-process — admission with
    an unbound registration and empty set refuses typed `PlanError::ExecutorUnconfigured`).
    Delegated claims have no attempt record: attribution there compares the work record's
    `delegated_worker_id` against the same set. Foreign use of the same executor id string
    by an unbound registration is undetectable — stated limitation, same class as I3.3′
    honesty (§15).
10. Token polling of registered queries (declared maximum interval,
    I1.1′): per-query `QueryProbe::current_token()` (§8) vs durable
    `TokenSample`. Duty 10 expected-bump rule: a token delta on a registered query is expected iff
    (a) attributable to a claimed arm/bootstrap epoch, (b) the polling interval contains a
    scope transition the planner performed (bridge entries) or observed (engage/boot), or
    (c) the identity is in `declared_local_baseline` (host-declared local reload; the set
    is host-redeclared each engagement like `BudgetDecl` and applies to registered
    identities). On (b)/(c) the `TokenSample` is updated without violation; all other
    deltas are violations. Engage step 6b re-baselines all registered queries at boot only.
    A delta with no attributable/expected source
    → violation + evidence refusal for that query's attempts until a
    planner fetch supersedes (foreign publication itself stands).
    Masking limitation stated in spec, restated in code docs.
11. Anchor/occurrence enumeration (declared cadence, I5.4′): handed
    store `works()` compared against durable plan registrations;
    unplanned anchor/occurrence → `cancel_work` the occurrence +
    violation record. Frozen limits restated: `cancel_work` refuses
    live-claimed occurrences (fallback §14) and refuses the anchor
    itself, which stands and may re-materialize; enumeration repeats
    at cadence, lag bounded by cadence.
12. Trigger evaluation: TTL expiry (no silent late fire, I5.3′),
    latch evaluation vs handle currency / stamp-source currency,
    entitlement gain/loss events from probe, `PeriodicRefire`
    re-emission as a *fresh trigger instance* at the declared
    interval with the registration's stated episode policy (I1.1′),
    gates-fresh checks (signal snapshots carry monotonic stamps;
    stale degrades conservative, never unbounded — I3.3′ ownership).
   Concretely via `SignalProbe` (§2/§6): `UnmeteredOnly` passes only on
   a fresh `SignalValue::Unmetered` snapshot; `StorageMinBytes(n)` passes
   only on a fresh `StorageFreeBytes(m ≥ n)`; a stale snapshot degrades
   conservative — treated as metered / below-minimum respectively,
   never as unbounded. Frozen M7 `SchedulingStatus::Expired` is
   **not** trigger expiry and never discharges a planner TTL/latch (I5.3′).
13. Admission + claims (§6), strict class order, FIFO by
    (trigger-fire time, registration seq) within class (I2.2′); duty 13 never admits a
    terminal episode (`RegistrationRecord.episode_terminal`, §2).
    `evaluate` is **never** consulted for ordering (I1.3′).
    claims for bootstrap-covered keys are gated by `ClaimWindowRule`: `WaitForReturn` defers
    admission for covered keys while the §11 window is open; `ResampleAfterReturn` admits but
    C1's finish-time re-check (conjuncts 4–7) is the post-return resample.
14. Session arm driving for admitted bulk (§7) — bounded per turn by
    the declared arm policy; chunk reports land via §4 ordering.

Boot-engagement order is the §5.1 sequence (recover → (0b) → (0a) →
(1) expiry → (2) reconciliation, all inside `engage`); `promote_retry_due`
is **not** an engage step — it is duty 1 of the first `turn()` above.
The loop's (0) is an idempotent re-check. No
`expire_claims` call precedes the first post-restart `recover()`
(I5.4′) — enforced structurally: `turn()` refuses `NotEngaged` until
`engage()` completes.

### 5.3 `expire_claims` declared interval

`EngagementConfig` (§1/`PlannerConfig`, complete field list there —
token-poll, anchor-enumeration, orphan-scan, finish-observation
intervals, per-class arm leases and arm policy included; no field
is elided)
validated at `Planner::new`: `expire_interval_ms ≤ min_arm_lease_ms`
(relative to the minimum lease supervised, I5.4′); designs should
declare ≤ lease/2. This bounds recording lag for slot release +
episode consumption. Frozen `expire_claims` returns only a count, so
per-attempt recording uses the before/after `attempts()` diff over
the handed store (flag **[F5]**, implementable as written). The diff
predicate counts only attempts whose outcome transitions
`None → Interrupted` inside the sampled window (newly-interrupted
only); pre-existing `Interrupted` attempts are never re-counted,
and the attempt ledger `consumed` flag (§3) makes the recording
exactly-once across duties 2/3/4 and engage step 2.

## 6. Admission / budgets (`admission.rs`)

```rust
pub struct BudgetDecl {
    pub global_cap: u32,                          // G
    pub per_class_caps: [Option<u32>; 4],          // indexed by class
    pub reserved_floors: ReservedFloors,           // Critical=1, Foreground=1
                                                  //   typical; inside G
    pub bulk_floor: Floor,                         // Slot(u32) | ByteShare(u64)
    pub background_floor: Floor,
    pub small_fetch_allowance: Allowance,          // bytes/window, aggregate
    pub buckets: [BucketParams; 4],                // token buckets (§9)
    pub bootstrap_b_charges: Vec<(RegistrationId, u32)>, // I7.1′(b)
    pub probe_cost_bound: ProbeCost,               // §12, counted in Q3
    pub max_wait_ms: [Option<i64>; 4],             // I2.4′ per class
    pub max_attempts_by_class: [Option<u32>; 4],   // I9.1′ per-class ceiling (None = EpisodePolicy default)
    pub backoff_ms_by_class: [i64; 4],             // I9.1′ per-class retry backoff base, snapshotted into EpisodePolicy
    pub backoff_max_ms_by_class: [i64; 4],         // audit-2 §4.5: declaration home for EpisodePolicy.backoff_max_ms snapshot
}
pub struct BucketParams { pub capacity: u64, pub refill_per_ms: f64 }
```

Validation (pure fn, unit-tested): `G ≥ reserved_critical +
reserved_foreground` (I3.1′); `Σ (b) charges + reserved floors ≤ G`
and per-class caps where declared (I3.1′ second clause) — violation
is typed `BudgetInvalid`, never silent degradation. Evaluated at `Planner::new` and re-run on every `register()`/`record_bootstrap_outcome`
that changes charges: `G ≥ reserved_critical + reserved_foreground`; `Σ(b) charges +
reserved ≤ G` and per-class caps where declared; `probe_cost_bound` counted against G as
`cost_units_per_call × max_probe_calls_per_turn × turns_per_window` (window = engagement
declaration). Violation → typed `BudgetInvalid`, registration refused, never degraded.
`BudgetDecl` itself is host-redeclared at engagement (§3); per-class
attempt ceilings/backoff above snapshot into `EpisodePolicy` at
registration, so later redeclaration applies prospectively only.

**Slot acquire/release points** (all inside plan-store transactions
via persisted counters reconciled at engage, §3/C3 — never derived
across stores): acquire at successful claim (ordinary) or
`claim_delegated` accept (delegated); release **exactly** at
`finish_attempt_at` outcome recording, at delegated terminal sync, at
the loop's `expire_claims` recording, or — for (b) registrations —
at the host finisher's recording transaction (§11), reconciled
idempotently on the loop's first turn. Never at executor pause
signals (pause keeps the slot until the arm finishes, I3.1′).

**Reserved slots never borrowable** (I2.3′/I3.2′): admission for
Critical/Foreground checks its reserved slot first (free by
construction when empty → immediate admit, no yield wait); borrowable
capacity = class-cap headroom above floor only. In-flight lower-class
work yields only at unit boundaries; a unit stalling past its bound
goes to §14, not priority.

**Floors & max wait** (I2.4′): every class holds a declared minimum
share; on `max_wait_ms` expiry the planner admits or terminalizes
with a typed planner-visible outcome (`TurnReport::terminalized_wait_expired`).
Waiting never promotes class.
Byte-share floors are enforced in tokens: a class with `ByteShare(b)` holds a reserved
byte-token sub-bucket of `b` bytes/window inside the class bucket; admission for that
class may spend reserved sub-bucket bytes even when the shared bucket is empty.
`BudgetCounters` gains `reserved_tokens: [u64; 4]` persisted beside `bucket_tokens`,
capped at the class's `ByteShare(b)`, refilled at `b/window_ms` under the same accrual
rule, spent before the shared bucket; the sub-bucket is restored to its declared
restart state whenever the Refill class restarts (§9).
Max-wait terminalization: tombstone (§14 step 1, reason `WaitExpired`) → `cancel_work`
if no live attempt (the only max-wait case: waiting registrations are never in-flight)
→ episode terminalized, outcome surfaced in `TurnReport::terminalized_wait_expired`.
Slot-floor classes admit on max-wait expiry by consuming the floor slot ahead of
lower classes (floors, not aging, bound the wait — I2.4′).

**Effective class** (I2.5′): `effective = max(declared, classes of
current waiters)`, recomputed in the *same* plan transaction as any
waiter attach/leave (`attach_waiter`/`leave_waiter`, §2 — the only
attach/leave entry points); host promotion applies only to non-in-flight
registrations or via that reclassification. Never silently at claim.

**Byte metering** (I3.3′): report shape
`MeterReport { session_id, attempt_gen, session_gen, cumulative_bytes, seq }`
(chunks) / arm reports same shape at arm end. Disposition in the
session-store transaction: stale `session_gen`/`seq` ignored;
duplicate `seq` ignored (exactly-once); charge applied **only** at
the durable-and-counted transition — for sessions that is the
blob-then-progress commit (§4), for sessionless fetches the
plan-store counting transition (metering authority named). Rollback
of an expiry-window interim chunk rolls progress back, **charge
stays** (I3.3′ rollback metering). Host honesty is a stated trust
assumption; under-reporting is undetectable and out of scope.
Token refill uses the virtual clock (§9); stale metering signals
degrade conservative. Fetches of unknown declared size are charged
**as-reported**: bytes actually transferred/reported by the executor
at the durable-and-counted transition are charged, never an estimate
and never zero for lack of a declaration. **Bucket accrual
arithmetic:** at each admission/metering decision at virtual `now`,
per class `elapsed = max(0, now − bucket_last_credit_virtual_ms)`;
credited `= elapsed × refill_per_ms` (from the bucket's
`BucketParams`/stamp snapshot, §9); `bucket_tokens =
min(capacity, bucket_tokens + credited)` — fractional credit is
carried in `bucket_tokens: f64`, never truncated per-event to zero —
and `bucket_last_credit_virtual_ms = now` is persisted in the same
plan transaction as the spend/charge. Spend decrements
`bucket_tokens` and never below zero; a ByteShare reserved
sub-bucket (§6 floors) is spent first for its class. Accrual beyond
capacity is discarded (cap behaviour), prospective amendments do
not rewrite outstanding stamps (§9). Signal snapshots for gates
(`SignalProbe`, §2) follow duty 12's conservative-stale rule.

**Denial taxonomy** (I3.4′ → typed `AdmissionDenial`):

| Spec denial | Design outcome | Budget effect |
|---|---|---|
| Planner budget denial | `BudgetDenied` | slot/token reservation released, no attempt, no failure budget |
| Trigger not fired | `TriggerNotFired` | same |
| `ClaimConflict` (cap/live attempt) | `ClaimConflictDenied` | same |
| `ScopeClosing`, `StaleValidity` at claim | `ScopeClosingDenied` / `StaleValidityDenied` | same |
| Runtime-suspended | `RuntimeSuspendedDenied` — classified by pre-checking `coordinator.runtime_state()` **before** claiming, because frozen `claim_attempt` surfaces suspension as `InvalidTransition` (flag **[F4]**) | same |
| Executor load/transfer failure; finish-time rejection after bytes spent | *failures*, Q9 taxonomy (§13), never denials | consume per I9.3′(b)(c) |

All denials leave the work in its prior M7 state.

Additional frozen outcomes, mapped in `From<LifecycleError>`: `NotEligible(_)` at claim
→ `ClaimDeniedNotEligible` (no reservation held, no budget — planner pre-gates in duties
1/4/12 make this unreachable in-process; if reached via foreign state change it is still
a denial, never a failure); `InvalidTransition` at claim → classify by gated re-check:
if `runtime_state()` is now `Suspended|Terminated` → `RuntimeSuspendedDenied`, else
`ClaimDeniedInvalidTransition` (terminal/anchor — record violation, never budget).
Delegated claims (`claim_delegated`): frozen final-tx conversions apply — scope/validity/
suspension failures surface as `ClaimConflict` there, so the planner pre-checks
`runtime_state()` + handle currency **before** `claim_delegated` and maps its
`ClaimConflict` to `ClaimConflictDenied` only when those pre-checks pass; document that
delegated denial classification is therefore coarser than ordinary (frozen surface).
Delegated pre-checks before the module claim return typed errors
(`StaleValidity`/`ScopeClosing`/`NotEligible`, suspension and intent-policy mismatch as
`InvalidTransition`); only races inside the final committing transaction surface as
`ClaimConflict`. An intent-policy `InvalidTransition` is recorded as a violation against
the adapter, never as terminal/anchor.
Full `LifecycleError -> AdmissionDenial` table lives in §6 and is exhaustive over the
frozen enum (`lifecycle:337-353`).

```rust
pub enum AdmissionDenial {
    BudgetDenied, TriggerNotFired, ClaimConflictDenied,
    ScopeClosingDenied, StaleValidityDenied, RuntimeSuspendedDenied,
    ClaimDeniedNotEligible, ClaimDeniedInvalidTransition,
    ClaimDeniedStaleExecutor, ClaimDeniedStaleGeneration, ClaimDeniedStaleData,
    DelegatedDenied, OutcomeAlreadyRecordedDenied,
}
```

| Frozen `LifecycleError` | Claim-time outcome | Finish/sync-time outcome |
|---|---|---|
| `Store` | `PlanError::Store` (internal error; reservation released, never a denial budget) | same |
| `DuplicateWorkId` | registration-time `DuplicateRegistration` | — |
| `NotFound` | `PlanError::NotFound` (never budget) | same |
| `NotEligible(_)` (`RetryDelay\|UncertainOutcome\|Dependency\|Intervention`) | `ClaimDeniedNotEligible` | — |
| `ClaimConflict` | `ClaimConflictDenied` (delegated: only when §6 pre-checks pass, above) | `DelegatedOutcomeConflict` path below |
| `StaleExecutor` | `—` (unreachable from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths) | finish fence rejection, §13 limb (c) via finisher's caller |
| `StaleGeneration` | `—` (unreachable from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths) | `—` (unreachable from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths) |
| `StaleValidity` | `StaleValidityDenied` | finish fence rejection, §13 limb (c) |
| `OutcomeAlreadyRecorded` | — | `OutcomeAlreadyRecordedDenied` (exactly-once guard; no second episode count, attempt-ledger flag) |
| `InvalidTransition` | gated re-check → `RuntimeSuspendedDenied` or `ClaimDeniedInvalidTransition` (above) | typed `PlanError` surface + violation record |
| `UnknownDefinition` | `PlanError::from` typed surface (never budget, §5.1 step 1) | same |
| `Delegated` | `DelegatedDenied` (shape mismatch; also caught at registration, §2) | `DelegatedDenied` |
| `DelegatedOutcomeConflict` | — | typed `PlanError` surface + violation; episode consumption only per §7.3 tombstone rule |
| `ScopeClosing` | `ScopeClosingDenied` | `—` (unreachable from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths) |
| `StaleData` | `—` (unreachable from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths) | finish fence rejection, §13 limb (c) |

## 7. Execution shapes, executor & finisher ports (`executor.rs`, `sessions.rs`)

### 7.1 Ordinary arms (default, I1.2′(a), I4.3′)

Sequence per arm, all steps planner-side except the executor call:

**Sessionless ordinary arms** (query loads) run steps 2(sample/record)–3(claim)–5(hand-off)–6(finish)
only, plus the C1 finisher gate: there is no session record, so spec steps (1)/(2) session
writes do not apply; fencing is C1 token-current + M7 finish fence + I6.3′
cancel→await-finish→register (no session-store commit check is claimed for query swaps).
Design steps 1–2(session) apply to bulk arms only.

1. **Pre-claim fence (spec step (1), design step 1)**: in one plan-store transaction,
   set the session's recorded attempt generation to the sentinel
   `u64::MAX` **and** bump `session_generation` (both writes elected;
   I4.3′). Commit against sentinel is rejected. Idempotent re-run
   precedes any retry; a sentinel-stranded session whose episode
   terminalizes exits via purge order, never step (2).
2. Step 2 is the **reservation transaction** for every ordinary arm (sessionless and bulk
   alike): one plan-store transaction, before `claim_attempt`, writing the works-ledger
   entry, the attempt-ledger entry (attempt id chosen here, §13), and the durable
   `ClaimSample`. The durable claim-sample record is keyed `(attempt_id, work_id)`; the
   probe returns the bare `(token_at_claim, seq_at_claim)` pair and the planner wraps it
   with the key. `token_at_claim` is sampled in this transaction, before claim and before
   hand-off. Adoption re-sampling overwrites the same `(attempt_id, work_id)` key.
   Sampling actor is the **planner** for every ordinary arm in this design (session and
   sessionless alike). The per-registration `finisher` election is an independent axis —
   it names who *asserts* `evidence_met` (§7.5), never who claims or samples.
   Host-claimed ordinary arms do not exist in this design.
3. `coordinator.claim_attempt(work_id, executor_id, attempt_id, lease_expires_at_virtual)`
   with `lease_expires_at_virtual = virtual_now +
   EngagementConfig.arm_lease_ms[declared_class]` (§1) and
   `executor_id` = the registration's bound executor or the
   configured shape executor (§2) (empty when that executor is `None`; such a claim is
   impossible in-process — admission with an unbound registration and empty set refuses
   typed `PlanError::ExecutorUnconfigured`, §5.2 duty 9) — never the `now_ms=0` convenience `finish_attempt` path; all
   `now_ms` in the virtual domain (§9/I9.1′: `now_ms=0` forbidden for
   fetch work).
4. **Record generation (spec step (2), design step 4)**: record the new ownership generation in the session
   store **before** hand-off. Fail-closed on disagreement: a chunk
   whose reported attempt generation ≠ recorded generation is
   rejected. A report is evidence of the handed generation, not a
   credential.
5. Hand the arm to the executor (`LoadExecutor::run_load` /
   `TransferExecutor::run_arm`, synchronous in core; the executor
   performs the actual M1 load/transfer and reports chunks via
   `commit_chunk` / meter reports). Pre-handoff dispatch (executor
   begins before step 2) commits against the sentinel → rejected;
   arm re-driven after step (2), never retro-accepted.
6. Finisher evaluates I1.2′′ evidence (§7.3) and calls
   `finish_attempt_at(..., virtual_now)`. Slot release + episode
   recording happen at that recording (planner loop observes).

**Claimed-but-unrecorded recovery** (crash between claim commit and
step 2): in-process recovery adopts the generation from the M7
attempt record via handed-store `attempts()` by `work_id`, only while
`outcome = None` under the same coordinator instance, records per
step (2), then hands off; or finishes `Abandoned` and re-runs step
(1). **Claimed-but-unrecorded adoption** additionally re-samples `ClaimSample` via
`QueryProbe` at adoption (still pre-handoff; the C1 `!= token_at_claim` relation holds
because the arm's load has not activated) and records it in the step-(2) transaction.
Adoption re-sampling overwrites the same `(attempt_id, work_id)` key.
No chunk accepted meanwhile (sentinel fails closed). After a
process restart, `recover()` dispositions first — adoption does not
apply; `Interrupted` consumes budget (I9.3′(c)) and step (1) re-runs
for the next claim.

**Expiry window (spec step (3) expiry window, design step 6)**: loop invalidation at the next turn does
not reject commits between lease expiry and that turn; such chunks
are interim — disposed on detection (progress rolled back, bytes
orphaned for re-purge, **charge kept**, §6). Rejection is claimed
only outside the window. Synchronously-hung executor: cannot be
preempted; arms fenced by ownership-generation bump on expiry
(frozen `expire_claims` behavior). Arm bounds are enforced
by the planner loop with detection lag bounded by the §5.3 expire interval **after the arm
returns**; a synchronously-hung executor cannot be preempted and its bound is therefore
fencing-on-return (ownership-generation bump at expiry observation), not interruption —
the spec's own hung-executor disposition, stated here without claiming more.

Trust scope restated in code docs: fence assumes correct-but-stale
executor; an executor reporting a generation it was not handed is
outside the fence, exactly as under-reporting is outside metering.
A `SafeRetry` disposition (duty 4 `recover()`, §5.2) does **not**
bump `session_generation` except via spec step (1) of the next
reclaim — retry disposition alone never fences a session.

### 7.2 Bulk sessions (I4.1′–I4.5′)

`SessionRecord` in the plan store; state machine
`Queued/Active/Paused/Verifying/Complete/Failed/Abandoned/Revoked`
planner-owned. M7 work = coarse obligation, one ordinary attempt per
transfer *arm*. Manifest from the host transfer endpoint declared
per payload class in `EndpointDeclaration` (§11), bound to
`(scope identity, server revision | manifest version)`; planner
stores `Manifest { chunks: Vec<ChunkMeta{index,digest,len}>, total_size, target_id, binding }`.
Host executor verifies each chunk digest before reporting counted;
planner records the assertion (I4.2′). Binding validation point:
at session create the planner validates `Manifest.binding`
(`ManifestBinding`, §2) against the current handle currency /
entitlement binding snapshot and refuses create typed on mismatch;
`TargetId` (§2) is the manifest's target identity carried verbatim.
First-use revalidation entry point: `Planner::validate_first_use(
&self, session_id: &str) -> Result<(), PlanError>` — host-called
before first delivery/use of a session; it revalidates binding +
entitlement predicate and refuses typed on loss. Entitlement predicate
revalidated at create, every arm boundary, `Verifying`, first use
(via `validate_first_use`/arm-boundary checks);
points and latency bound = max(probe staleness, arm-boundary
interval) (§12). Revocation (detected loss): bump session
generation in the same store commits check, purge bytes then record
`Revoked`, override never-blank **for the revoked scope only**
(retraction via M5 scope invalidation through the configured
`ScopeInvalidater` (§10/F16), never per-session blanking of
other scopes; with no invalidater wired, the purge still records
`Revoked` and the host must invalidate before rendering revoked
content). Interim chunks between true revocation and detection
disposed on detection — no tighter bound claimed.
Eviction (I4.4′): only via `Planner::evict` (§2) — host pinned-set
snapshot **plus** delete-time veto `pinned()` invoked inside the
eviction transaction sequence fenced by session
generation; planner snapshots alone never authorize, and raw
`BlobTx` deletes never bypass it. Pause = session
transition + arm finish, largest/least-recent first per declared
policy. Cancellation preserves resumability except revocation and
host-declared abandonment (I4.5).

Session state `Complete` is set planner-side in the commit transaction that fulfils the
manifest (`committed_chunks` covers all manifest chunks), never by the finisher; the
finisher only reads it.

### 7.3 Delegated shape (I1.2′(b))

Wiring: `coordinator.claim_delegated(work_id, executor)` /
`coordinator.sync_delegated(work_id, executor)` with the host's
frozen `lifecycle::DelegatedExecutor` impl; definitions carry
`delegated_module = Some(..)`, `recovery_by_module = true`.
Compromises stated at registration and in docs: `DelegationState`
has no progress/pause/cancelled value; `sync_delegated`
terminal-failed conflates cancelled/revoked/failed at obligation
level. **Delegated exemption** (I4.3′): no two-write protocol, no
pre-handoff rule, no recorded ownership generation — the durable
delegation intent inside `claim_delegated` plus `sync_delegated` is
the fence; an executor started inside `claim_delegated` is not
pre-handoff dispatch. A fetch never claims both shapes (validated
at registration).
The `DelegatedExecutor` for fetch work is an **M8 session-module adapter implemented in
`executor.rs`** (not the M4 `DeliveryDelegatedExecutor`, whose `payload_ref` convention
is delivery-operation ids): `claim(&record)` starts the session arm via
`TransferExecutor` bookkeeping in the plan store; `state(&record)` maps session state
(`Active→InProgress`, `Complete→Completed`, `Failed|Revoked→TerminalFailed`,
`Paused→Pending`, else `Pending`); `abandon(&record)` marks the session `Abandoned` and
releases the module claim honestly per the frozen trait contract (`lifecycle:399-405`);
`intent_policy(&record)` returns the policy matching `definition.started_reclaim`
(validated consistent at registration, C6) read from the durable
`RegistrationRecord.definition` (plan-store lookup by identity), never from the caller
or the session record. §2 validation requires delegated fetch definitions to declare `started_reclaim`.
Consumption: `sync_delegated` terminal outcomes record episode consumption **only** when
the planner-side tombstone reason is absent (genuine module failure, limb (b)); a
tombstoned delegated work reaching `TerminalFailed` via `Abandoned`/revocation consumes
nothing (limb (d)) — the `ResolvedFailed` conflation is thereby contained planner-side
by the durable tombstone reason, stated as the reason this rule is sound.

The adapter implements the full frozen trait: `worker_id()` returns the registration's
bound `executor_id` or the configured delegated executor id (stable across restarts);
`recover_claim(&record)` returns true iff a session for this work is `Active` under
the same claim token in the plan store; `claimed_token(&record)` returns
`Some("{session_id}:{session_generation}")` for that session (stable across restart);
`abandon(&record)` returns `true` iff after the call no module claim is held by this
executor and none by another for this operation (frozen `lifecycle:399-405`).
`intent_policy` reads `started_reclaim` from the durable `RegistrationRecord.definition`
(plan-store lookup by identity), never from the caller or the session record.

### 7.4 Executor ports (host-implemented)

```rust
pub struct ArmRef { pub work_id: String, pub attempt_id: String,
                    pub ownership_generation: u64, pub identity: FetchIdentity }

pub trait LoadExecutor: Send + Sync {
    fn executor_id(&self) -> &str;
    /// Performs the M1 load for a claimed arm (host-invoked loads,
    /// U7). May report progress only via the planner commit callback
    /// in `ArmContext` (§2/C5). Returns the outcome the
    /// finisher will record.
    fn run_load(&self, ctx: &ArmContext) -> ExecutorOutcome;
    /// Planner cancellation request (I8.2′ step 2). Best-effort for
    /// synchronous executors; the finish still arrives via outcome.
    fn request_cancel(&self, arm: &ArmRef);
}

pub trait TransferExecutor: Send + Sync {
    fn executor_id(&self) -> &str;
    fn fetch_manifest(&self, endpoint: &str, target: &TargetId)
        -> Result<Manifest, PlanError>;
    fn run_arm(&self, ctx: &ArmContext) -> ExecutorOutcome; // one arm
    fn request_cancel(&self, arm: &ArmRef);
}

pub enum ExecutorOutcome {
    Loaded,                       // finisher still gates on evidence
    Failed { message: String },   // I9.3′(b)
    Abandoned,                    // cancellation (I8.3′): no budget
}
```

`ArmContext` (§2/C5) carries only planner-issued values (attempt/work ids,
ownership generation, session id + generation, virtual now) plus a
planner-side commit callback — **never raw stores**: `commit:
Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync>`. The
recorded generation in the store remains the authority, never the
context copy; commits passing anywhere else do not exist, so fencing
and metering (§§4/6/7.1) cannot be bypassed via `BlobTx`/`PlanTx`.

Executor contract: `run_load`/`run_arm` returning `Loaded` must have driven this arm
through a load path that activates (`load`/`load_scoped`/`refresh()` success reload —
`compute_next` + activation), never `execute()`-only or a cache-hit short-circuit; a load
that does not activate cannot return `Loaded`.

```rust
/// One counted chunk report from an executor (arm end or per chunk).
pub struct ChunkCommit {
    pub session_id: String, pub attempt_gen: u64, pub session_gen: u64,
    pub digest: String, pub bytes: Vec<u8>,
    pub cumulative_bytes: u64, pub seq: u64,
}
/// Planner-side chunk commit (`sessions.rs`): ownership-generation
/// fence check, then §4 ordering (blob tx, then plan tx advancing
/// progress/charging), then §6 meter disposition. This is the sole
/// callable surface behind `ArmContext::commit`.
pub fn commit_chunk(&self, c: ChunkCommit) -> Result<(), PlanError>;
```

### 7.5 Finisher (I1.2′′)

```rust
pub trait Finisher: Send + Sync {
    /// The named finisher asserts the bool (planner or host executor,
    /// per registration). M7 records only the asserted bool.
    fn evidence_met(&self, ctx: &FinishCtx) -> bool;
}
/// Expected stamp for the finish check (C1 conjunct (3)): sourced
/// from the durable latch / current handle currency — never derived
/// from the finish sample itself (vacuous, forbidden).
pub enum StampExpectation { HandleGeneration(u64), DeclaredStamp(u64) }
pub struct FinishCtx {
    pub claim_sample: ClaimSample,          // recorded at claim
    pub activation: Option<ActivationRecord>, // token-bound (§8)
    pub finish_sample: FinishSample,         // erased FinisherSample<T>, atomic, this call (§8)
    pub expected_stamp: StampExpectation,    // handle gen | declared src value (durable latch, C1)
    pub session: Option<SessionFinishView>,  // bulk alternative (C1)
}
/// Default planner finisher: pure predicate, unit-tested directly.
pub struct TokenBoundFinisher;
```

Predicate (I1.2′′ exactly, all conjuncts required): let `cs` be the `ClaimSample` recorded
durably at claim for this attempt, `fs` the finish-time atomic sample, `act` =
`fs.activation`. Evidence holds iff: (1) `act.is_some()`; (2) `fs.state` is `Ready|Empty`
with `refreshing == false`; (3) stamp equality — handle-presented: `fs.scope_generation`
equals the current handle's M5 durable generation obtained from `HandleCurrencyProbe` at
finish time; handle-less: the declared-source value sampled atomically in `fs` equals the
durable `LatchStamp.stamp` for this registration (never a value sampled at finish time —
an expectation derived from the finish sample itself is vacuous and forbidden);
(4) `act.seq == fs.seq`; (5) `act.seq >= cs.seq_at_claim`; (6) `act.token == fs.current_token`
(token still current at the finish-time re-check); (7) `act.token != cs.token_at_claim`
(excludes predecessor publication: a predecessor activation's token is ≤ the generation
sampled at claim, and equals it when nothing has bumped since; this attempt's own load
bumps the generation at least once before activation — `compute_next` +1, `refresh()`
begin+compute +2 — so its activation token is strictly greater).
`FinishCtx` gains `pub session: Option<SessionFinishView>` (session id + state) for the
bulk alternative: `session.state == Complete` after whole-payload verification,
evaluated instead of conjuncts (1),(4)–(7) for bulk arms.
Stated limitation (spec I1.1′): conjuncts (1)–(7) exclude predecessor publication and
superseded activations; a *successor* foreign publication after this attempt's activation
satisfies (1)–(7) and is excluded only by the sole-claimer precondition plus the duty-10
violation refusal (evidence refused for that query until a planner fetch supersedes),
not by this predicate alone. The finisher sample is taken by the finisher's caller
immediately before the `finish_attempt_at` call with no intervening planner operation.
Sole carve-out: I7.1′(b) recordings (§11). `Ready + refreshing=true` is
baseline-preservation, never evidence (conjunct (2)).

## 8. M1-additive surfaces (new work, minimal)

Frozen `query/mod.rs` facts this builds on: `snapshot()` (public) is
state-only; `snapshot_scoped()` is `pub(crate)` and returns
`(QueryState<T>, u64)` with **no sequence and no load token**;
`ObsInner` already carries `generation` (load-generation token,
bumped in `compute_next`/`begin_refresh`/reset), `seq_counter`/
`latest_seq`, and `scope_generation`, all under one `Mutex` — so the
additive surface extends existing locked reads, and the
activation-record write requires restructuring the activate paths
to record in the same lock acquisition as the token check and swap
(below; **not** a pure read-widening, F14), no new
locking domain. This is the spec-admitted finisher sampling surface
(I1.2′′) plus the distinct current-token polling surface (I1.1′).

Proposed additive API on `ObservableQuery<T>` (all new methods,
frozen signatures unchanged):

```rust
/// Token-bound record of the last activation (swap) of this query:
/// the pending generation token that activation consumed, the
/// load sequence it published, and its scope stamp. None before
/// the first activation / after a scoped reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivationRecord { pub token: u64, pub seq: u64, pub scope_generation: u64 }

pub struct FinisherSample<T> {
    pub state: QueryState<T>,
    pub scope_generation: u64,   // stamp of the sampled state
    pub seq: u64,                // load sequence of the sampled state
    pub current_token: u64,      // load generation right now
    pub activation: Option<ActivationRecord>,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> ObservableQuery<T> {
    /// One lock acquisition: state + stamp + seq + token + activation.
    pub fn finisher_sample(&self) -> FinisherSample<T>;
    /// Handle-less variant: `declared` is invoked *while the query
    /// lock is held*, so the returned stamp is atomic with the
    /// snapshot w.r.t. query swaps. See flag F2 for the host-source
    /// half of atomicity. Precondition (F2): `declared` must not
    /// touch the same query (the lock is a non-reentrant std
    /// `Mutex`; a sampler re-reading the query deadlocks) — it may
    /// only read the independent declared source.
    pub fn finisher_sample_with_declared(&self, declared: &dyn Fn() -> u64)
        -> (FinisherSample<T>, u64);
    /// I1.1′ polling surface: current load-generation token.
    /// Distinct from the activation record; cheap, lock-only.
    pub fn current_load_generation(&self) -> u64;
}
```

Internal change required: `activate_pending` and `activate_pending_scoped` must record the
activation **in the same lock acquisition that performs the token check and the swap**
(today the token is checked under one lock and `swap_in` re-locks without it,
`query:647-654`): carry the consumed pending token into the swap helper and, under that
one lock, set `ObsInner::last_activation = Some(ActivationRecord { token, seq, scope_generation })`
where `seq` is the `seq_counter` value assigned by this swap, or the unchanged
`latest_seq` when the swap is suppressed as equal-state. Scope-suppressed activations
(`swap_in_scoped` expected-generation mismatch) must **not** record an activation.
`swap_and_notify` paths (`begin_refresh`, `fail_refresh_inner`) must **not** record
activations — they are not pending activations. `reset_to_initial_deferred` clears
`last_activation`. Frozen dispatch semantics are unchanged: suppressed swaps still return
`None` and notify nobody; only the bookkeeping record moves. This is a restructuring of
the activate paths, not a pure read-widening; WP0's gate must include tests for
equal-state activation, scope-suppressed activation, refresh()-path activation
(token = reload's compute token), and reset clearing, and the preservation behaviours
listed at the end of this section (audit-2 §4.2) — WP0 waits on audit-2 §4.2.
Note the interaction with C1 conjunct (7): an equal-state activation records the
*activating actor's* token with an unchanged seq; sole-claimer + duty-10 refusal, not
the record alone, exclude a foreign identical-data reload.
Flag **[F9]**.

**`refresh()` discarding its token** (I1.2′′): frozen
`QueryManager::refresh` calls `begin_refresh()` (token), then on
success `reload_one` — the token is used only for `fail_refresh` on
the error limb and then dropped. Executor contract therefore does
**not** require hosts to abandon `refresh()` *for evidence*: the activation record
is populated by the reload's activation regardless of who triggered
it, and the finisher reads it via `finisher_sample()`. Hosts that
need the token on the failure limb (`fail_refresh_no_retry` with
their own token, §14) use `begin_refresh` + commit +
`QueryManager::load`/`load_scoped` directly; a `refresh()`-path
executor cannot satisfy §14's cancellation contract and must not
be registered for it (§14/C13; mapping `RetriesRemain →
fail_refresh_no_retry`, `Exhausted → fail_refresh` in §13 applies
only on the token-holding path). Note `reload_one` is
unscoped (`activate_pending`); scoped hosts should prefer
`load_scoped` so the stamp moves with the activation — either way
the finisher's stamp-equality check is the gate.

**Type erasure for the planner.** The planner is output-type
agnostic; hosts register one probe per data identity at registration:

```rust
pub trait QueryProbe: Send + Sync {
    fn current_token(&self) -> u64;                       // §5.2 duty 10
    fn sample_at_claim(&self) -> (u64, u64);                // bare (token_at_claim, seq_at_claim); planner wraps with (attempt_id, work_id) key (§7.1)
    fn sample_at_finish(&self, expect: &StampExpectation) -> FinishSample; // erased FinisherSample<T> (§2/C5)
}
```

A blanket host-side adapter over `ObservableQuery<T>` (+ optional
declared-source closure) provides this in ~20 lines; the planner
never names `T`. The durable claim-sample record is keyed `(attempt_id, work_id)`; the
probe returns the bare `(token_at_claim, seq_at_claim)` pair and the planner wraps it
with the key. `token_at_claim` is sampled in this transaction, before claim and before
hand-off (§7.1 step 2 reservation transaction). `ClaimSample { attempt_id: String,
work_id: String, token_at_claim: u64, seq_at_claim: u64 }` is durable (§3).
`snapshot_scoped` stays crate-private; the new
surfaces are the *only* public widening, and `QueryManager` gains no
new API (spec: "M8 adds no query-manager API beyond the named
sampling/polling surfaces" — both live on the query handle).

The merged activate paths preserve frozen behaviours exactly: pending is taken (and
dropped) on token mismatch and on scoped expected-generation mismatch (both the
activate-time check and `swap_in_scoped`'s check record nothing); the recorded
activation is written before the equal-state suppressed return; `mirror_watch` and
listener dispatch remain outside the query lock, on the notification returned exactly
as frozen `swap_in`/`swap_in_scoped` do today. WP0 waits on audit-2 §4.2: this
preservation list is part of WP0's gate (§17).

## 9. Clocks (`clocks.rs`)

```rust
pub trait Clock: Send + Sync {
    fn monotonic_ms(&self) -> i64;
    fn wall_ms(&self) -> i64;
}
/// Declared at engagement (I5.2′): the monotonic source used for
/// TTLs/leases/refill/deadlines; wall only for reporting + pairs.
pub struct ClockDecl {
    pub initial_virtual_origin_ms: i64,
    /// Per-class election, persisted at first engagement (PlanTx.restart_elections, C5)
    /// and immutable thereafter for outstanding stamps; a deployment changing an
    /// election must do so only when no stamp of that class is outstanding.
    pub elections: Vec<(StampClass, RestartElection)>, // TriggerTtl + Refill only
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StampClass { TriggerTtl, Refill }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartElection { Reanchor, Restart } // (i) | (ii) per class
```

`StampClass::CriticalDeadline` is **removed**: critical deadlines (I7.3′) are planner
timers over the virtual domain and are not electing-(i) stamp classes; they contribute
no re-anchoring candidate (spec I5.2′′ (a) classes are trigger TTLs + refill only).
Deadline expiry across restart is presentation recomputation from the re-anchored
virtual now, stated in §11. `StampRecord` gains `pub election: RestartElection`.
Most-recent stamp per class = max `virtual_ms`, tie-break max `wall_ms`; its
`(virtual_ms, wall_ms, remaining_ms)` triple is taken atomically from that one record.

```rust

/// Durable per-stamp record, written atomically with the stamp (I5.2′′).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampRecord {
    pub class: StampClass,
    pub id: String,               // trigger id / bucket id / registration id
    pub virtual_ms: i64,          // m_c at stamp time (pre-restart domain)
    pub wall_ms: i64,             // wall at stamp time
    pub remaining_ms: i64,        // R_c at stamp time
    pub election: RestartElection, // election in force for this stamp (C11)
    /// Refill stamps only: bucket parameters in force at stamp
    /// time. Amendments apply prospectively only; an outstanding
    /// stamp's R_c/m_c are never rewritten (I5.2′′).
    pub bucket_snapshot: Option<BucketParams>,
}
```

**Virtual domain.** Between engagements the virtual clock advances
1:1 with the monotonic source from the declared origin. All
planner-supplied `now_ms` to M7 (`claim_attempt` lease,
`finish_attempt_at`, `promote_retry_due`, `expire_claims`) are
virtual-domain values; stamps are never mixed across domains in one
call (call-site translation, I5.2′′(b) adopted; no M7 surface
claimed). `last_virtual_ms` is durable and updated at each
virtual-clock advance (each `turn`/stamp write).

**Re-anchoring transaction** (I10.2′ step (0a), §5.1 step 4, one
plan-store transaction together with the new epoch id; crash before
commit ⇒ affected classes restart under (ii)):

- For each electing-(i) class with ≥1 durable stamp pair:
  `m_c` = that class's most-recent stamp time in the pre-restart
  virtual domain (most-recent = max `virtual_ms`, tie-break max
  `wall_ms`, triple taken atomically from that one record, above);
  `candidate = m_c + clamp(wall_now − wall_of_that_stamp, 0, R_c)`
  with `R_c` from the durable record (trigger TTL: TTL−age; refill:
  time to next token due under the snapshot params).
- Classes with no pair contribute no candidate; no candidates ⇒
  `virtual_now₀ = floor` (on first engagement, when `clock_epoch_id` is `None`, there is
  no floor and `virtual_now₀ = initial_virtual_origin_ms`). `floor = last_virtual_ms`.
- Floor validation (design decision): `floor` is valid iff a `last_virtual_ms` record
  exists (on first engagement, when `clock_epoch_id` is `None`, there is no floor and
  `virtual_now₀ = initial_virtual_origin_ms`) and `floor ≥ max m_c` over all durable
  stamps. If invalid, exactly the classes owning a stamp with `virtual_ms > floor`
  restart under (ii); classes with all stamps `≤ floor` re-anchor normally, and
  `virtual_now₀ = max(floor, min(candidate))` over surviving classes (no surviving
  candidate ⇒ `floor`). A Refill restart resets `bucket_tokens` and
  `bucket_last_credit_virtual_ms` in the same (0a) transaction. (Floor and stamps are
  co-resident in the plan store, so this check fires only on non-atomic restore.)
  Floor-dominated `now₀` cannot fire any stamp before its pre-restart virtual due time
  (delay-only).
- **Restart (ii) per class**: trigger TTLs expire at engagement —
  fail-closed, **no fresh TTL granted**, and restart-(ii) TTL expiry
  neither fires nor consumes the latch (I5.3′; latched fetch stays
  pending until re-triggered or new handle/identity+stamp); refill
  stamps reset to engagement time with the bucket at its declared
  restart state (conservative default on any doubt).
- **Epoch minting**: engagement always mints a new epoch id
  (`{pid}:{seq}:{nanos}:{persisted_counter}` — same shape as frozen
  `LifecycleCoordinator::instance_id`, plus the persisted counter so
  a repeated pid/seq/nanos cannot reproduce an id *within* the plan
  store). Within one plan-store lifetime the persisted counter prevents reuse even under repeated
  pid/seq/nanos. Across a VM restore that rolls the store back together with the counter,
  reuse is possible in exactly the F6 shape; deployments restoring VM snapshots must treat
  clock-epoch identity as rolled back with the store (classes restart per the VM-restore
  rule below) — this residual is flagged here rather than claimed away.
- **VM-restore disposition**: if stores/clock baseline were not
  restored atomically, classes whose wall pairs cannot be validated
  restart per class — concretely, `wall_now < stamp.wall_ms`
  (negative elapsed beyond the clamp) means the pair is not
  validated by the never-early clamp alone ⇒ restart that class
  (I5.2′′). Skew rule either way: re-anchored remaining clamped to
  `[0, R_c]`; wall steps during downtime saturate. Bare monotonic
  stamps never compared across epochs. In-process wall steps never
  affect eligibility.
- **Leases**: post-restart leases void only via `recover()` under a
  fresh coordinator `claim_instance` per process epoch (frozen
  constructor guarantee; no host duty) — with the named VM exception
  (flag **[F6]**). `expire_claims` must not be called on pre-recovery
  live attempts (structural, §5.1).

## 10. Scope bridge (`bridge.rs`, I10.3′)

Planner-performed advance duty (reader elected: planner, deriving
liveness from the handed `LifecycleStore` read):

```rust
pub enum BridgeError {
    CrossKindCollision { string: String },       // §10 uniqueness
    FamilyCollision { string: String },
    UnregisteredScope { namespace: String },     // derivation mismatch
    DerivationMismatch { namespace: String },    // registered scope ≠ M5 ns
    AdvanceFailed(crate::lifecycle::LifecycleError),
    Store(PlanError),
}
impl BridgeError { pub fn code(&self) -> &'static str } // static variant name; endpoint kind string is EndpointDeclaration.bridge_error_kind: String (§11)
```

```rust
/// Spine-backed currency probe (host adapter over `Composition`):
/// the frozen surface is `publication_allowed(handle)` + handle
/// getters (`namespace`, `durable_generation`, `owner_epoch`,
/// `record_scope`). Wired via `PlannerConfig.handle_currency` (§1);
/// `None` ⇒ handle-presented claims/finishes are refused typed.
pub trait HandleCurrencyProbe: Send + Sync {
    fn publication_allowed(&self, handle: &ScopeHandle) -> bool;
    fn durable_generation(&self, handle: &ScopeHandle) -> u64;
    fn owner_epoch(&self, handle: &ScopeHandle) -> u64;
    fn namespace(&self, handle: &ScopeHandle) -> String;
}
/// M5 scope-invalidation adapter (host spine wiring, F16): used by
/// §7.2 revocation retraction. `None` in config ⇒ host-duty fallback
/// stated in §7.2.
pub trait ScopeInvalidater: Send + Sync {
    fn invalidate_scope(&self, namespace: &str) -> Result<(), PlanError>;
}
```

`ScopeInvalidater` adapter contract (host over `Composition`): `invalidate_scope(ns)`
calls `clear_scope()` iff `ns` is the current durable head namespace, else returns
`Ok` as a no-op (already superseded); a `TransitionInProgress` from the spine surfaces
typed. No deeper per-namespace invalidation exists in frozen M5.

```rust
/// Host orchestration entry: interposes BEFORE spine.begin_scope.
/// Advances the OUTGOING scope's validity generation, then runs
/// `begin` only on success. Typed refusal ⇒ begin never called,
/// predecessor remains current.
pub fn switch_scope(&self, outgoing: Option<&ScopeHandle>,
    begin: impl FnOnce() -> Result<ScopeHandle, TransitionError>)
    -> Result<ScopeHandle, BridgeError>;

/// Advances validity for EVERY namespace with planner-registered
/// fetch works (derived from durable plan state + handed-store
/// liveness), then runs `clear`.
pub fn clear_scope(&self, clear: impl FnOnce() -> Result<(), TransitionError>)
    -> Result<(), BridgeError>;

/// Handle-less retirement (I10.3′): presenting a new
/// identity+stamp replaces the stream predecessor; validity is
/// advanced before the new identity fires / any claim under it.
/// Refusal ⇒ predecessor stays current, latch not consumed, no
/// durable latch write.
pub fn present_activation(&self, family: &str, identity: &str, stamp: u64)
    -> Result<ActivationDecision, BridgeError>;
```

Rules enforced: switch advances the namespace of the handle held
**before** `begin_scope`; clear advances every registered namespace
before `clear_scope` (advancing after return is forbidden as the
mechanism). Adoption excluded — same M5 durable generation, never
advance. Incoming works register only after `begin_scope` returns.
Identity mapping is static host configuration validated at
registration (`validity_scope` string == M5 namespace for
handle-presented). Derivation at advance time reads live registered
`validity_scope`s from plan state (including handle-less strings).
Liveness predicate (stated): a registered work is **live** iff its
handed-store work record is non-terminal — work state in
`Registered|Waiting|Eligible|InProgress|RequiresIntervention`
(not `ResolvedCompleted|ResolvedFailed|ResolvedCancelled|
ResolvedSuperseded`) — or it has an attempt with `outcome = None`;
terminal works never contribute a scope to the advance set.
a registered scope ≠ its M5 namespace, or a namespace with registered
works missing from the advance set, is the typed refusal above —
never a silent advance of an unregistered string (frozen
`advance_validity_generation` succeeds on any string; the planner
pre-checks). Concurrent live identities within one stream unsupported.

**Cross-kind string uniqueness** (whole frozen key space): a
handle-less identity string equals no handle-presented namespace in
durable plan state, and vice versa — refused typed at registration;
the switch entry likewise refuses advancing an outgoing namespace
whose string equals a live handle-less identity (namespace begun
after the handle-less registration cannot fence that stream
silently). Same string in two families refused (one family per
string). Currency checks at registration/claim/chunk/finish:
handle-presented via host-supplied `HandleCurrencyProbe`
(spine-backed: `publication_allowed(handle)` + handle getters are
the frozen surface); handle-less via declared stamp-source value
sampled at §8. `restamp_validity` used only where re-establishment
is declared at registration (`RegistrationRecord.restamp_on_rotate`,
§14/C15 — `Planner::rotate_scope` is the sole caller); adoption
never restamps, its stamped lag handled by evidence re-sampling
(C8 latch), not advance. Advancing with live arms creates unfinishable attempts
— expiry/disposition per §5.2 duty 2/4.

## 11. Bootstrap elections (`bootstrap.rs`, I7.1′)

`EndpointDeclaration` (durable plan state, declared at engagement):

```rust
pub struct EndpointDeclaration {
    /// Host transfer endpoint per payload class (outside M6): the
    /// host implementation behind these names owns wire format,
    /// chunk size, integrity algorithm (U3 — spec fixes atomicity
    /// and verification invariants only).
    pub transfer_endpoints: Vec<(String /*payload class*/, String /*endpoint id*/)>,
    pub bootstrap_election: BootstrapElection,
    /// I7.1′′ claim rule (one reading per deployment):
    pub bootstrap_window_claims: ClaimWindowRule, // WaitForReturn | ResampleAfterReturn
    /// Residue disposition (I7.1′ consolidation): sections not
    /// planner-registered at engagement are exactly one of:
    pub residue: ResidueDisposition, // LocalBaselineOnly | DeclaredOutsideBudget{bound}
    /// Sections (keys) covered by this bootstrap; registration-after-
    /// bootstrap-start determination for covered keys (C6/C8).
    pub bootstrap_sections: Vec<String>,
    pub bridge_error_kind: String, // §10 typed-refusal kind string (durable, deserializable)
}
pub enum BootstrapElection {
    /// (a)(i) DEFAULT: host fetch_remote closure omits
    /// planner-registered sections at request construction.
    WireOmission,
    /// (b) plan registrations; bootstrap outcome is the fetch.
    PlanRegistrations,
    /// `SpineFilter` — (a)(ii), admitted M5 change; until a spine filter
    /// surface exists, registering a critical key under it is refused typed
    /// `EntitlementSurfaceUnavailable`-style as `BootstrapSpineFilterUnavailable` (never silent
    /// fallback to (a)(i)).
    SpineFilter,
}
```

**(a)(i) binding.** Planner registration for a key must precede
`bootstrap()`; registration-after-bootstrap-start for a
snapshot-covered key (covered = key ∈ `EndpointDeclaration.bootstrap_sections`, above) is a typed violation `PlanError::BootstrapAlreadyStarted` (`BootstrapOutcome`
mapping applied by the finisher/probe: `Ready|Degraded` →
baseline-present, `Blocked` → no-baseline (deadline starts at
`bootstrap()` entry per I7.3′), `DroppedStale|DroppedMismatch` →
scope superseded (no `OnScopeActivation` fire for that handle),
`Failed` → `Blocked` + diagnostics). Wire-bytes disposition binds
the **host fetch implementation behind the closure** — frozen
`fetch_remote: FnOnce() -> Option<RemoteSnapshot>` carries no
request shape, so whole-snapshot-fetch-behind-closure is forbidden
by declaration, unenforceable in-crate (flag **[F7]**). Detection is host-side only: the host's `fetch_remote` closure inspects its snapshot
before returning it and a planner-registered section present there is a host-declared
violation it must drop before return (post-return it is already applied by the frozen
spine and cannot be un-applied in-crate; the planner's only recourse is the I6.3′/I10.3′
data disposition). No planner apply-check is claimed. Bootstrap's
local load epoch is the baseline (I7.4′); the spine remains sole
reporter of `baseline_loaded`/`reconcile_*`.

**(b) plan registrations.** Not created as claimable M7 obligations;
registration is plan state, trigger = bootstrap entry, evidence =
bootstrap epoch activation record sampled post-return (I7.1′′).
Host finisher recording is **one plan-store transaction keyed by
registration id**, idempotent, second recording refused
(`AlreadyRecorded`); outcome mapping decides: only `Ready`
completes; every other outcome (`Blocked|Failed|DroppedStale|
DroppedMismatch`, `Degraded` for the remote section) never completes
on sampling alone (sole I1.2′′ carve-out, stated). Episode pointer
with **no** works-ledger entry; recorded (b) failure consumes one
attempt (I9.3′(b) host-reported limb) and planner re-drives as
ordinary work under the same episode (ledger entry reserved before
`register_work` in the re-drive plan transaction, §13/C3) unless episode policy terminalizes; crash
before durable recording consumes nothing and next boot's
`bootstrap()` re-entry re-fires. Counters partitioned: `b_count`
incremented in the recording transaction, ordinary count separate
(§13 formula). Waiters attach per I6.2′ table (plan-store accounting
until bootstrap returns); success satisfies via evidence record,
failure converts to ordinary re-drive; empty durable waiter set
pauses/cancels the plan registration itself (§14). Charge at
engagement (validated §6), released by the recording transaction;
hung bootstrap holds the charge; first loop turn reconciles
(idempotent read, releases exactly once iff recording absent).

```rust
pub enum BootstrapRecordOutcome { RecordedCompleted, RecordedFailed, AlreadyRecorded }
```

```rust
impl<S: PlanStore, L: LifecycleStore> Planner<S, L> {
    /// Host finisher entry: ONE plan-store transaction keyed by registration id —
    /// writes BootstrapRecording, increments b_count on failure, releases the (b)
    /// slot charge, records Cancelled (never completion) if a tombstone exists.
    /// Second call for the same id => AlreadyRecorded (never rewrites).
    pub fn record_bootstrap_outcome(&self, reg_id: &RegistrationId,
        outcome: BootstrapOutcome, evidence: Option<FinishSample>)
        -> Result<BootstrapRecordOutcome, PlanError>;
}
```
`evidence` is the post-return `QueryProbe::sample_at_finish` for the registration's
query (I7.1′′ epoch activation); required iff `outcome == Ready`, ignored otherwise.
The boot sequence is the only writer window: host calls this between `bootstrap()`
return and first `turn()`; `turn()` refuses `NotEngaged` until `engage()` completes and
duty 3b (C7) reconciles afterwards. The window guard is **default-deny**: the planner
starts each engagement in-window-closed=false; `begin_bootstrap_window()` must be called
by the host before `bootstrap()` (it also writes critical-deadline stamps at the current
virtual time, I7.3′) — `cancel_bootstrap_registration` outside a begun window and before
recording writes the tombstone immediately; inside the window it returns
`BootstrapInFlight`. A host that never calls `begin` gets pre-bootstrap cancellation
semantics, which is the spec's writer election — never an in-flight tombstone.

`begin_bootstrap_window(&self) -> Result<(), PlanError>` refuses
`NotEngaged` before engage completes; it writes absolute critical deadlines
(`virtual_now + declared duration`, persisted on the registration) in one plan
transaction and opens the window for this engagement. `record_bootstrap_outcome` with
`outcome == Ready` and `evidence.is_none()` refuses typed (no recording written).

```rust
/// Cancellation entry for (b): planner cancel entry point. Outside a
/// begun window and before recording it writes the tombstone
/// immediately; inside the window it returns BootstrapInFlight typed;
/// already-recorded ⇒ AlreadyRecorded no-op (never rewrites).
pub fn cancel_bootstrap_registration(&self, reg_id: &str, reason: CancelReason)
    -> Result<CancelOutcome, PlanError>;
```

(b) tombstone writer/window (I7.1′(iv)): no actor writes between
`bootstrap()` entry and host recording (loop hasn't run; deadline
expiry in-window is presentation-only, writes no tombstone). The
window guard is the default-deny guard stated above
(`begin_bootstrap_window()` host-called before `bootstrap()`; no
begin ⇒ pre-bootstrap cancellation semantics); cancellation
requested in-window → `BootstrapInFlight`, dispositioned by the
loop against the recorded outcome. Synchronous `bootstrap()` cannot
be cancelled before return — tombstone takes effect at recording
(host checks tombstone at receipt, records `Cancelled`, never
completion).

**Critical deadlines** (I7.3′): start at `bootstrap()` entry for all
outcomes; expiry during bootstrap = presentation only. Deadline
expiry never releases a (b) charge or cancels bootstrap epochs.
Critical deadlines are planner timers over the virtual domain, not
a `StampClass` (§9/C11): they contribute no re-anchoring candidate,
and across restart their expiry is presentation recomputation from
the re-anchored virtual now. They are distinct from §14 scope
`Drain` deadlines (frozen `begin_drain`/`enforce_drain_deadline`).
`ShellInteractive` (I7.2′) API: `pub fn shell_interactive(&self)
-> bool` on `Planner` (host presentation calls it; no M1/M3/M7
state). Inputs per Critical fetch: the registration's durable
state plus its latest finish/activation sample via its
`QueryProbe` (§8) — reached when every Critical fetch is
`Ready|Empty` current-stamp, or baseline-with-recorded-refresh-error,
or deadline elapsed; empty critical set reaches it vacuously at
engagement. No such state in M1/M3/M7.

## 12. Entitlement (`entitlement.rs`, I5.1′ election (b); U9)

```rust
pub trait EntitlementProbe: Send + Sync {
    /// Host periodically probes (snapshot/catch-up Revoked
    /// observation on the frozen M6 client surface wrapped by the
    /// host, or a future view's query call) and reports grant state
    /// for one planner subset identity.
    fn probe(&self, subset: &str) -> ProbeOutcome;
    fn max_staleness_ms(&self) -> i64;   // declared poll bound
}
pub enum ProbeOutcome { Granted, Revoked, Unknown { observed_at_virtual: i64 } }
```

Wiring: registration declares `EntitlementBinding::Mapped{subset,
record_namespace}` (§2/C8); the M6 `RecordScope` generation is
resolved at probe time from the current handle and its rotation is
translated through the map, never read as entitlement loss (subset
identity is planner-declared, distinct from both M5 scope generation
and M6 `RecordScope` generation). Probe duty runs in `turn()` duty 7
at the declared interval; probe cost (interval × payload) is counted
in Q3 budgets via `BudgetDecl::probe_cost_bound` (§6 validation).
Loss events fire `OnEntitlementLoss`, drive I4.2′ revalidation and
revocation purge; gain fires `OnEntitlementGain`. `Unknown`/stale
probe results degrade conservative (treat as not-granted for new
arm boundaries; in-flight chunks disposed only on detected loss).
**Vacuous-true no-mapping**: `NoMappingDeclared` is a host assertion
recorded durably at engagement (trusted within host-honesty scope;
planner validates against nothing — U9, I4.2′), immutable for
sessions created under it; a later mapping applies prospectively
only to sessions created after its recording; no-mapping sessions
have no poll term in the detection bound. Sessions/registrations
must not declare entitlement triggers or mapped bindings until a
probe is wired — typed refusal `EntitlementSurfaceUnavailable`
(§2). Election (a) (new M6 client view): same trait, host-supplied
view adapter; **U9 remains open for (a)** — this design does not
claim the view exists (frozen `server_truth` grant state is
server-side receiver state; its `snapshot`/`catch_up` Revoked
observation is what the host probe wraps). Flag **[F10]**.

## 13. Episodes / failures (`episodes.rs`, I9.1′–I9.3′)

Episode keying: pointer `(FetchIdentity, nonce)` durable in the
registration; nonce minted at episode creation; identity→episode
pointer in plan store; work re-registration reuses it (work_id may
change); manual retry after terminalization mints a new nonce
(fresh budget, new work_id + source-event key, I6.1′/I9.2′);
re-trigger of a non-terminal identity never mints. **Reserved before the claim:** for bulk arms in the §7.1 step-(1) fence transaction,
for sessionless ordinary arms in the §7.1 step-(2) reservation transaction (§7.1/C1),
and for delegated arms (works-ledger entry only — delegated claims create no M7
attempt, so no attempt-ledger entry and no claim sample) in a plan transaction before
`claim_delegated`. The attempt id is minted here from a persisted counter, unique
across restarts. A reservation alone never increments any episode counter. If
`claim_attempt` is denied, the next admission attempt for the same work **reuses** the
reserved attempt id and re-samples under the same key (overwriting, never
accumulating); works-ledger puts are idempotent upserts by `work_id`. (No single transaction spans the two stores —
U8 — so reservation-first is the only crash-safe order: a crash after reservation but
before `claim_attempt` leaves a ledger entry with no attempts, which reconciliation
counts as zero history; a crash after the claim always finds its ledger entry.) The
(b)→ordinary re-drive (§11) likewise writes its ledger entry in the plan-store
transaction that reuses the episode pointer, before `register_work` creates the work.
Per-class attempts/backoff (I9.1′): `BudgetDecl.max_attempts_by_class` /
`backoff_ms_by_class` / `backoff_max_ms_by_class` (§6) are the per-class declaration home;
`EpisodePolicy` (§2) snapshots the applicable ceiling/backoff at
registration (durable), and exhaustion is judged against the
snapshot, never a later redeclaration.

Consumption recording actors (single writer per limb):

| Limb (I9.3′) | Actor | Counted? |
|---|---|---|
| (a) admission/claim denials (I3.4′) | planner admission | no |
| (b) executor-reported load/transfer failure; (b)-registration failure | executor reports Failed (finish recording); host finisher for (b) | yes, 1 |
| (c) finish-time fence rejections (`StaleValidity/StaleData/StaleExecutor`) — record **no** M7 outcome; planner-observed lease expiries — record `Interrupted` | Finish-time fence rejections: recorded **by the finisher's caller** in the plan-store tx immediately after `finish_attempt_at` returns `StaleValidity|StaleData|StaleExecutor` (attempt-ledger `consumed=true`, episode +1, bytes already charged stay charged); planner-observed lease expiries: planner loop duty 2 records `Interrupted` likewise. The two limbs are mutually exclusive per attempt (ledger flag), so a fence-rejected attempt later expiring is counted once, at the fence rejection. Anchor attribution: planner loop per I9.1′ for the expiry limb; finisher caller for the rejection limb (spec actor naming preserved in effect, mechanism stated). | yes, 1 (+ bytes already reported stay charged) |
| (d) cancellation / `Abandoned` | planner tombstone path | no |

Reconciliation (I10.2′ step (2), after recovery expiry pass — crash
between M7 outcome recording and plan increment cannot resurrect
budget): ordinary-only episodes `consumed = max(plan_count,
history_count)` where history = outcomes `Failed|Interrupted` over
exactly the ledger works from exactly one surface, handed-store
`LifecycleTx::attempts()` read-only in `transact`. Episodes
containing a (b) attempt:
`consumed = b_count + max(ordinary_plan_count, history_over_ledger_works)`;
partitions durable and disjoint, never combined by a single max;
(b) count is zero by construction for ordinary-only episodes.
Exhaustion terminalizes planner episode + M7 work (Q8′ two-step if
an arm is live); planner never resurrects an exhausted episode.

**`can_retry` coupling (I9.2′):** the failure-recording executor
chooses `fail_refresh` vs `fail_refresh_no_retry` by consulting
planner episode state:

```rust
impl Planner { pub fn episode_state(&self, id: &FetchIdentity) -> Option<EpisodeState>; }
// EpisodeState::{RetriesRemain, Exhausted}
//   Some(RetriesRemain) -> fail_refresh_no_retry (suppress manual retry)
//   Some(Exhausted)     -> fail_refresh (offer only where frozen M1 yields can_retry=true)
//   None (no episode)   -> must NOT suppress retry; caller uses fail_refresh
//                          (or does not call either M1 exit for this fetch)
```

Planner exposes the query; the host executor performs the M1 call
with its token (§8). Manual retry registers a new episode; attaching
to a terminal work is forbidden (I6.3′ supersede = cancel →
await finish → register fresh).

## 14. Cancellation (`planner.rs`, I8.1′–I8.3′)

Sources tabled by mechanism (I8.1′): waiter/section-close →
request arm cancellation; entitlement revocation → §7.2 purge;
storage pressure → pause/evict, not cancel; supersede → §13 sequence;
scope close/rotation row: Scope close/rotation entry: `Planner::close_scope(&self, scope: &str, policy: ClosurePolicy) -> Result<(), PlanError>`
(frozen `crate::lifecycle::ClosurePolicy`) calls frozen `coordinator.begin_close(scope, policy)` (`lifecycle:2036`) and records the
elected policy durably per scope in the plan store (new `PlanTx` slot
`scope_close_policies`). `Cancel` additionally tombstones affected registrations (§14
steps 1–3); `Drain` uses frozen `begin_drain`/`enforce_drain_deadline` with the planner
clock and is not cancellation; `Detach`/`Transfer` follow frozen semantics (`Transfer`
for fetch works is refused typed `PlanError::ScopeTransferUnsupported` — M8 fetch works
carry no `serialization_authority` declaration and transfer rehoming is out of this
design; stated limitation); `Invalidate` advances validity ( §10 bridge machinery) and
the zombie consequence applies (lease expiry + duty-2 `expire_claims` recording before
cap/supersede unblock). Rotation-by-`Invalidate`+restamp: `Planner::rotate_scope(&self, scope: &str) -> Result<usize, PlanError>` (returns works
restamped) runs bridge advance for `scope`, then `coordinator.restamp_validity(work_id)`
(`lifecycle:1975`) per live work of that scope derived from durable registrations —
**only** where `restamp_on_rotate` is declared; adoption never restamps. (C8 latch
evidence re-sampling governs adoption.)

Normative order:

```rust
pub fn cancel(&self, reg: &RegistrationId, reason: CancelReason)
    -> Result<CancelOutcome, PlanError>;
// (1) durable tombstone in plan store BEFORE requesting arm cancel
//     (reason is planner-recorded; M7 WorkRecord carries none)
// (2) executor finishes Abandoned (request_cancel + coordinator
//     request_cancellation on the live attempt)
// (3) planner loop, observing the finish (declared max observation
//     interval = EngagementConfig.finish_observation_interval_ms, §1 —
//     duty 3 polling at that cadence), immediately cancel_work
```

Step (0)/(0b) reconciliation (`reconcile_tombstones`, called in
`engage` and turn duty 5): after any `recover()`, before any
evaluate-driven claim, every tombstoned non-terminal work is
`cancel_work`ed or confirmed terminal. Fallbacks: live-claimed in
the window (`cancel_work` refuses) → re-apply (1)–(3), record the
foreign claim as I1.1′ violation; already-completed in the window →
cancellation impossible, record violation, dispose data consequence
per I6.3′/I10.3′. Delegated cancellation sequence:
(1) tombstone with reason; (2) `executor.abandon(&record)` releases the module claim
(sync executors: abandon returns honestly whether the claim is gone); (3) `sync_delegated`
observes the terminal state and the planner loop records it (consumption per §7.3 rule).
`cancel_work` is used only for delegated works in `Registered|Waiting|Eligible` (frozen
`lifecycle:2761-2763` refuses in-flight delegated); the loop never calls it on an
`InProgress` delegated work. Obligation outcome `ResolvedFailed` conflation stated in §7.3. Step (0) does not block foreign
claims (resurrection commits inside M7 before any planner check);
prevention rests solely on the I1.1′ deployment precondition, window
damage bounded by §5.2 detection duties. Boot discharge is
immediately after `recover()` (§5.1); in-process `recover()`
dispositions in the same turn are followed by (0).

At the M1 boundary (I8.3′): cancellation of an in-flight refresh
exits via `fail_refresh_no_retry` — status/data return to
pre-refresh `Ready|Empty` (or `Unresolved`), `error` carries the
planner-declared cancellation message (`ArmContext::cancellation_message`),
`can_retry=false`. Cancelled ≠ failed: no episode budget, slot
release only at finish recording (I3.1′). Executor contract restriction:
`fail_refresh_no_retry` requires the `begin_refresh` token. Executors using
`QueryManager::refresh()` do not hold it (discarded on success, §8) and therefore must
implement cancellation/failure exits via `begin_refresh` + commit + `load`/`load_scoped`
directly; a `refresh()`-path executor cannot satisfy this paragraph and must not be
registered. §8's mapping (`RetriesRemain → fail_refresh_no_retry`, `Exhausted →
fail_refresh`) applies only on the token-holding path.

## 15. Conformance & testing (§17 contract tiers, mirrored)

Tiers mirror M7 (§16 of client-lifecycle-contract): an
implementation claims a tier only by passing its suite scenarios.

Tiers below are **delivery milestones**, not spec conformance: the M8 spec defines no
tiers and every invariant in `module8-invariant-specification.md` is normative. A
milestone claim ("core tier passing") must never be stated as spec conformance; full
§18 traceability at full strength is the conformance bar. Milestone contents are
re-scoped accordingly (core = WP0–WP4+WP7 mem/SQLite ordinary path only).

- **Core tier** (milestone claim, not spec conformance; claimable only
  after WP7 passes both adapters): ordinary query loads end-to-end (claim →
  executor → token-bound evidence → finish); classes/FIFO/floors/
  reserved slots; budget validation arithmetic; trigger TTL+latch
  (handle-presented); episodes+reconciliation; cancellation steps
  (1)–(3)+(0b); clocks restart-(ii) + re-anchor-(i) basics; plan
  store in-memory + SQLite conformance (same suite, both adapters).
- **Optional tier** (milestone contents, not spec conformance): bulk sessions + blob store (durable-before-
  progress, idempotent re-delivery, purge order, orphan scan);
  two-write fence incl. expiry window + claimed-but-unrecorded
  recovery; delegated shape; bootstrap (b) incl. partitioned
  counters; handle-less streams + cross-kind uniqueness; byte
  metering incl. rollback-keeps-charge; token polling + foreign-claim
  detection; anchor enumeration; entitlement probe (b) incl.
  no-mapping vacuous-true; periodic re-fire; eviction veto.
- **Advanced tier**: *not claimed* — multi-instance owner fencing
  beyond the engagement claim, cross-process lease coordination,
  VM-restore instance reseeding (flag F6). Stated so conformance
  never silently implies it.

Shared suite shape exactly as M7: `run_fetch_conformance_suite(factory)`
in `tests/fetch_common/mod.rs`, run by `tests/fetch_conformance.rs`
(in-memory) and `tests/fetch_sqlite.rs` (SQLite + reopen + two-connection
races). Fake clock (`Clock` test impl with settable mono/wall), fake
executors (scripted chunk/failure/cancel outcomes), fake probes.

**Test matrix — spec question → discriminating tests** (names are the
intended test ids):

| Q | Invariant(s) | Tests |
|---|---|---|
| Q1 | I1.1′ sole claimer | `foreign_claim_detected_and_evidence_refused`, `foreign_token_bump_violation_and_rebaseline`, `periodic_definition_refused_at_registration`, `unplanned_anchor_enumerated_and_cancelled` |
| Q1 | I1.2′ arms | `arm_expiry_records_consumption_and_releases_slot_in_loop`, `hung_sync_executor_fenced_by_generation_bump`, `uncertain_outcome_dispositioned_in_process` |
| Q1 | I1.2′′ evidence | `finisher_requires_own_activation_token_current`, `finisher_rejects_other_actor_publication`, `finisher_rejects_ready_refreshing`, `finisher_handle_less_atomic_stamp`, `finisher_refresh_discarded_token_still_evidence`, `finisher_rejects_predecessor_activation_token_at_claim` |
| Q1 | I1.3′/I1.4′ | `m7_definitions_dependency_free_edges_planner_side`, `boot_reregisters_definitions_verbatim`, `version_mismatch_follows_declared_policy` |
| Q2 | I2.1–I2.5′ | `strict_class_order_fifo_within_class`, `reserved_slot_admits_immediately_no_yield`, `floor_bounds_wait_no_promotion_by_waiting`, `waiter_attach_leave_reclassifies_atomically` |
| Q3 | I3.1′–I3.4′ | `budget_validation_g_vs_floors_and_b_charges`, `slot_release_exactly_at_finish_recording`, `chunk_charged_exactly_once_durable_and_counted`, `rollback_keeps_charge`, `denial_taxonomy_releases_reservation_no_budget` (incl. suspended pre-check), `malformed_planstore_row_fails_loud_no_writeback` (SQLite, both adapters) |
| Q4 | I4.1′–I4.5 | `session_state_machine_planner_owned`, `manifest_bound_and_digest_verified_before_counted`, `revocation_bumps_generation_stale_commit_rejected`, `purge_bytes_then_revoked_crash_orphans`, `two_write_fence_step1_sentinel_step2_record`, `expiry_window_interim_disposed_charge_kept`, `claimed_but_unrecorded_adoption_and_restart_no_adoption`, `eviction_requires_delete_time_veto`, `cancelled_session_resumes`, `entitlement_gain_loss_fires_and_rotation_is_not_loss` |
| Q5 | I5.1′–I5.4′ | `trigger_ttl_expires_no_silent_late_fire`, `latch_same_handle_no_refire_new_handle_fires`, `handle_less_latch_identity_plus_stamp`, `restart_ii_ttl_expiry_consumes_no_latch`, `turn_order_recover_0b_0a_expire_promote`, `suspended_recover_deferred_expiry_continues`, `reanchor_candidate_min_clamp_and_floor_delay_only`, `vm_negative_elapsed_restarts_class`, `refill_snapshot_amendment_prospective`, `epoch_id_monotonic_within_store`, `entitlement_gain_loss_fires_and_rotation_is_not_loss` |
| Q6 | I6.1′–I6.3′ | `identity_includes_freshness_no_attach_when_unsatisfied`, `terminal_work_never_attach_fresh_work_minted`, `waiter_durability_table_critical_durable_background_ephemeral`, `supersede_cancel_await_finish_register` |
| Q7 | I7.1′–I7.4′ | `bootstrap_a_wire_omission_registration_before_bootstrap`, `bootstrap_b_ready_only_completes`, `bootstrap_b_failure_consumes_and_redrives_same_episode`, `bootstrap_b_cancel_in_flight_typed`, `bootstrap_b_recording_idempotent_first_turn_reconcile`, `deadline_starts_at_bootstrap_entry_presentation_only`, `shell_interactive_empty_critical_vacuous`, `bootstrap_b_degraded_never_completes`, `window_claim_rule_wait_for_return_defers` |
| Q8 | I8.1′–I8.3′ | `tombstone_before_cancel_request_ordering`, `tombstone_step0_after_recover_resurrection`, `foreign_claim_in_window_fallback_steps_1_to_3`, `cancelled_refresh_exits_fail_refresh_no_retry`, `delegated_cancel_planner_terminal_only`, `invalidate_scope_zombie_expire_before_unblock` |
| Q9 | I9.1′–I9.3′ | `episode_reconciliation_max_plan_history`, `consumption_actors_per_limb`, `finish_fence_rejection_no_m7_outcome_expiry_interrupted`, `manual_retry_new_episode_fresh_budget`, `can_retry_suppressed_while_retries_remain` |
| Q10 | I10.1′–I10.3′ | `durable_contents_survive_reopen_both_adapters`, `boot_order_advance_begin_engage_reregister_recover_0b_0a_bootstrap_loop`, `recovery_steps_0b_0a_1_2_before_claims`, `complete_session_lost_finish_redriven`, `switch_advances_outgoing_before_begin`, `clear_advances_every_registered_namespace`, `adoption_never_advances`, `cross_kind_string_collision_refused`, `handle_less_retirement_refusal_preserves_predecessor`, `second_planner_engagement_fenced_by_owner_epoch`, `invalidate_scope_zombie_expire_before_unblock` |

Boundary tests: `check-boundaries.sh` green; `ext/` zero-copy rules
unaffected (no ext changes, no new ext surface); `crates/` carries no
NSH strings (grep gate in CI script style of M6/M7 evidence).
How to run (proposed, mirrors M6/M7 evidence commands):

```
CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER= cargo test -p app-model
CARGO_TARGET_DIR=… cargo test -p app-model --features tokio-watch
bash scripts/check-boundaries.sh
```

## 16. Flags — where frozen code / spec text blocks design as written

Each flag is evidence-backed; none is silently designed around.

- **[F1] Finisher + polling surfaces do not exist.** Frozen
  `snapshot()` is state-only; `snapshot_scoped()` is crate-private,
  returns `(state, scope_generation)` — no sequence, no token.
  I1.2′′ evidence is **unimplementable against frozen M1** until §8
  lands. This is spec-admitted new work, sequenced first (WP0).
  WP0 scope is the atomic activate-and-record restructuring of F14,
  not only the read-widening stated here.
- **[F2] Handle-less atomicity is half the surface's.** §8 holds the
  query lock while calling the declared-source sampler, making the
  pair atomic w.r.t. query swaps. Atomicity w.r.t. the host source
  itself requires the host source to be a lock-free/atomic cell (or
  the same lock discipline); a host source mutated under its own
  lock can still interleave. Spec admission rule ("admissible only
  as a value the surface samples atomically") therefore remains a
  **host assertion at registration** (`sampleable_atomically`),
  not a planner-verifiable property. Design matches spec text;
  verification is deployment evidence, not code. Reentrancy
  precondition (§8): the declared sampler runs under the query
  `Mutex` and must not touch the same query (non-reentrant std
  mutex — a re-reading sampler deadlocks).
- **[F3] Same-store and one-coordinator are host duties frozen code
  cannot check.** `LifecycleCoordinator` exposes no store accessor;
  the planner cannot verify it was handed the coordinator's own
  store instance, nor mint-check `claim_instance` freshness. The
  plan-store `owner_epoch` claim (§5.1) fences two *planners*, but
  two *coordinators* over one lifecycle store remain a deployment
  precondition (typed only where detectable).
- **[F4] Runtime-suspended at claim is ambiguous in frozen M7.**
  `claim_attempt` returns `InvalidTransition` for suspension —
  indistinguishable from other invalid transitions. §6 pre-checks
  `runtime_state()` to classify `RuntimeSuspendedDenied` correctly;
  without the pre-check the I3.4′ taxonomy would misclassify. A
  frozen-code additive `LifecycleError::RuntimeSuspended` would be
  cleaner but is an M7 change the spec does not admit — not assumed.
  Delegated limb (§6/C9): `claim_delegated`'s final tx converts
  suspension to `ClaimConflict`, so the planner pre-checks
  `runtime_state()` before delegating; a suspend racing the
  pre-check classifies `ClaimConflictDenied` (coarser — frozen
  surface, stated).
- **[F5] `expire_claims` returns a count only.** Per-attempt slot/
  consumption recording (I1.2′(ii)) requires the handed-store
  `attempts()` before/after diff (§5.3). Implementable as written
  (surface named in I9.1′), but the diff must be computed from a
  snapshot taken *before* the call in the same turn — planner-local
  discipline, conformance-tested. Diff predicate (§5.3): newly-
  `Interrupted` transitions only (`None → Interrupted` in-window),
  exactly-once via the attempt ledger.
- **[F6] VM-restore `claim_instance` collision has no frozen remedy.**
  Frozen instance ids are `{pid}:{seq}:{nanos}` from construction;
  no reseeding constructor exists, and the spec admits no M7 surface
  for one. Spec text declares this a deployment risk requiring
  external reseeding *before* `recover()`. Design therefore: (a)
  documents the deployment duty, (b) mints plan-store epoch ids with
  a persisted counter (§9) so the *planner* epoch cannot collide
  **within one plan-store lifetime**; across a VM restore rolling
  the store (and counter) back together, reuse is possible in
  exactly this F6 shape and §9 flags it rather than claiming it away,
  (c) does **not** invent `LifecycleCoordinator::with_instance_id` —
  that needs a spec amendment (listed §17 as a decision for the spec
  owner, the smallest such amendment).
- **[F7] Bootstrap (a)(i) wire omission is unenforceable in-crate.**
  Frozen `fetch_remote` is `FnOnce() -> Option<RemoteSnapshot>` —
  no request shape exists to exclude sections from. Omission binds
  the host implementation behind the closure via the endpoint
  declaration (§11) as a trusted assertion. Detection is host-side only: the host's `fetch_remote` closure inspects its snapshot
  before returning it and a planner-registered section present there is a host-declared
  violation it must drop before return (post-return it is already applied by the frozen
  spine and cannot be un-applied in-crate; the planner's only recourse is the I6.3′/I10.3′
  data disposition). No planner apply-check is claimed. (a)(ii)
  spine filter is an M5 change, not designed as default (election
  variant `SpineFilter` exists in §11 and refuses typed, C8).
- **[F8] SQLite adapters are test-only under the M7 pattern.**
  `rusqlite` is a dev-dependency; production builds ship no SQLite
  `PlanStore`/`BlobStore`. Matching M7 is deliberate (trait is the
  contract), but a deployment wanting a shipped durable adapter
  must promote the dependency behind a feature — open point (§17),
  not silently decided.
- **[F9] Equal-state activation suppression.** Frozen `swap_in`
  returns `None` when `next == state` (no seq bump). Without §8's
  activation-record-on-suppressed-swap change, an identical-data
  reload can never produce fresh I1.2′′ evidence. Internal-only
  additive change; dispatch semantics frozen. Recorded on equal-state activation with `seq` = unchanged
  `latest_seq` (see §8); scope-stale suppressions record nothing. Scoped
  equal-state-with-new-stamp swaps bump seq and notify (distinct
  suppression kind, §8/C2); sole-claimer + duty-10 refusal, not the
  record alone, exclude a foreign identical-data reload (C1 conjunct (7)).
- **[F10] Entitlement election (a) has no client surface.**
  `server_truth` grants are server receiver state; there is no
  client grant-set view. §12 builds (b) only. Until (b) is wired by
  a host, entitlement triggers/predicate are typed refusals — per
  spec, not a design shortcut. **U9 stays open for (a).**
- **[F11] `claim_attempt` accepts `Registered|Waiting|Eligible|
  InProgress`** (frozen): planner admission must therefore gate on
  its own trigger/budget state *before* calling claim, never rely on
  M7 refusal to enforce ordering — consistent with I2.2′ ("M7
  evaluate carries no ordering") but worth stating: a foreign
  claimer can claim `Registered` work the planner has not admitted,
  which is exactly why I1.1′ is a deployment precondition and §5.2
  duty 9 exists.
- **[F12] `recover()` decisions don't name interrupted attempts.**
  Consumption recording for recovery-interrupted attempts (I5.4′
  actor: "decisions returned by `recover()`") requires the
  before/after `attempts()` diff (§5.1 step 2) — decisions alone
  underdetermine which attempts flipped to `Interrupted`. The diff
  is the named mechanism in this design; spec wording is satisfied
  in effect (actor is still the planner consuming `recover()`), but
  a literalist reading ("decisions only") is unimplementable.
- **[F13] Planner wiring surfaces were undefined.** `Planner::new`
  was invoked but never signatured, and the `Planner` fields omitted
  executors, the `QueryProbe` registry, entitlement/signal/handle-
  currency probes and every cadence/lease config the duties consume
  (`EngagementConfig`'s ellipsis was load-bearing). Mechanism home:
  `PlannerConfig`/`EngagementConfig` complete field list and
  `Planner::new` signature (§1/C4); validation runs there (§6).
- **[F14] Activation-record atomicity (vs F1's read-widening
  framing).** Recording must happen inside `activate_pending*`
  under the token-check lock (§8/C2); WP0 is an atomic
  check+swap+record restructure preserving frozen dispatch
  (`None` on suppressed swaps), gated by equal-state,
  scope-suppressed, `refresh()`-path and reset tests.
- **[F15] Ledger-first ordering + slot reconciliation.** No
  transaction spans the two stores (U8), so works/attempt ledger
  reservation precedes `claim_attempt` (§13/C3) and live slot
  occupancy is recomputed from handed-store `attempts()` at engage
  step (6) (§5.1), correcting persisted counters.
- **[F16] Composition/spine and M7 scope-lifecycle are not
  `Planner` dependencies by default.** `Planner<S,L>` (§1) cannot
  call `publication_allowed` without a composition probe, cannot
  retract revoked content via M5 invalidation without an entry
  point, cannot sample per-query (b) activations without host probe
  plumbing, and nothing called frozen `open_scope` so
  `claim_attempt`'s `ScopeLifecycle::Active` check rested on
  adapter defaults. Mechanism homes: `handle_currency` +
  `scope_invalidater` in `PlannerConfig` (§1/C4), traits in §10,
  `open_scope` at engage (§1), revocation retraction (§7.2), (b)
  `QueryProbe` evidence (§11/C8).
- **[F17] Deterministic work identity was undefined.** `work_id`,
  source-event key format, `payload_ref`, `execution_scope` and
  `obligation_owner` determine boot idempotence, dedupe (frozen
  dedupe returns existing terminal works), episode attribution and
  scope-close matching. Mechanism home: deterministic identity
  (§2/C4) — `work_id`/`source_event` minted from
  `(scope_key, data_key, freshness, episode_nonce)`, terminal
  dedupe ⇒ episode complete, never attach.

## 17. Implementation sequence & open points

Ordered work packages, each independently testable; no package
reopens a frozen contract. M1-additive (§8) is WP0 because everything
evidentiary depends on it.

| WP | Contents | Gate |
|---|---|---|
| WP0 | §8 additive query surfaces (`finisher_sample`, `finisher_sample_with_declared`, `current_load_generation`, activation record incl. F9) **plus the F14 atomic activate-and-record restructure of `activate_pending*` (§8/C2)** + unit tests — **WP0 waits on audit-2 §4.2** (preservation list folded into this gate) | frozen query tests unchanged-green; new surface tests incl. equal-state activation, scope-suppressed activation, `refresh()`-path activation (token = reload's compute token), reset clearing; merged activate paths preserve frozen behaviours exactly per §8 preservation list (audit-2 §4.2): pending taken/dropped on token and scoped expected-generation mismatch (recording nothing), recorded activation written before the equal-state suppressed return, `mirror_watch` and listener dispatch outside the query lock as frozen `swap_in`/`swap_in_scoped` |
| WP1 | Ports + types (§2 incl. C4/C5 records: `SessionRecord`, `EpisodePolicy`, `RegistrationId`, `executor_id`, deterministic identity, waiter/eviction API types; §3 trait incl. attempt ledger/owner-epoch/endpoint/restart-election/scope-close slots, §4 trait) + `PlannerConfig`/`EngagementConfig` complete cadence/lease fields (§1/C4) + `SignalProbe` port (§2) + pure validation (registration §2/C6, budgets §6/C9) | unit tests for every typed refusal |
| WP2 | In-memory `PlanStore`/`BlobStore` adapters (§3/§4) + store conformance skeleton | adapter suite runs (mem) |
| WP3 | Clock trait + virtual-now advance + stamp writes (§9 subset), planner core ordinary path (§5.1 engage incl. C3/C7 steps, §5.2 duties 1–6/12–13, §7.1 sessionless + session arms steps, finisher §7.5/C1) with fake executor/probe/clock. Explicit no-home items (audit §5.2): token re-baseline at engage (step 6b), slot reconciliation at engage (step 6/C3), waiter attach/leave + recovery disposition (§2/C4, step 6c), signal probe duty 12, `open_scope` wiring at engage (§1/C4), claim-sample re-sampling on adoption (§7.1/C7) | core-path suite (mem): ordinary loads, evidence, classes/budgets, episodes basic recording |
| WP4 | Clocks remainder (§9: re-anchor/restart, epoch minting) + episodes reconciliation (§13/C3) + cancellation (§14 incl. (0b), C15) | clock/episode/cancel tests §15 |
| WP5 | Sessions/bulk + blob (§7.2: manifest, two-write fence, expiry window, purge, eviction veto via `Planner::evict`, orphan scan) | no-mapping session tests + fence legs (mapped-session legs land WP6) |
| WP6 | Bridge (§10: `HandleCurrencyProbe`/`ScopeInvalidater` traits, switch/clear/retirement) + bootstrap elections (§11: (a)(i) declaration + host-side closure detection duty, (a)(ii) `SpineFilter` typed refusal, (b) `record_bootstrap_outcome` recording signature + first-turn duty 3b reconciliation + default-deny window guard, claim-window rule) + entitlement probe wiring (§12 port wiring; WP8 lands duty-7 revalidation cadence) | bridge/bootstrap/probe tests |
| WP7 | SQLite `PlanStore`/`BlobStore` adapters (§3/§4, fail-loud load, BEGIN IMMEDIATE) — the **core milestone claim is only after WP7** (milestone name, §15/C12, not a tier claim at WP3) | same suite over SQLite + reopen/race tests |
| WP8 | Remaining loop duties (§5.2 duties 7–11: duty-7 revalidation cadence — WP6 wires the probe port, WP8 lands the cadence; foreign/token detection incl. WP1 `executor_id` attribution binding, anchor enumeration) + delegated shape (§7.3/C14 adapter + §14 sequence) + `tokio-watch` async driver (§1/C10, std thread+condvar) | full §15 suite (all milestones), both features |

**Explicitly not in this module:** host fetch implementations behind
`LoadExecutor`/`TransferExecutor` (wire formats, endpoint client
code — U3), M6 server / entitlement truth (M6-owned; probe is a
host port, §12), UI/presentation beyond the `ShellInteractive`
predicate inputs (I7.2′), M1 load scheduling, M7 internals, any
`ext/` code. ["measure/transport/storage signals are host inputs" —
ownership table, I3.3′.]

**Open points the design flags honestly (spec-owner / deployment
decisions, not silently taken):** endpoint declaration concrete
shape beyond §11 fields (endpoint ids vs closures — host registry
type is deployment-side); error-type naming (`PlanError`/
`BridgeError`/`AdmissionDenial` above are proposals — the spec fixes
only that refusals are typed and the bridge error *kind* is declared
in the endpoint declaration); SQLite schema specifics (per-adapter,
M7 precedent — only the transaction/fail-loud contract is frozen by
conformance); shipped-vs-test-only SQLite adapter (F8); whether to
admit an M7 `with_instance_id` additive constructor for F6 (needs
spec amendment — smallest unblock for VM-restore deployments); the
`expire_interval ≤ min_lease` bound stated as hard cap with ≤/2 as
recommended declaration (§5.3). U2 (budget numbers), U3 (chunk
size/manifest format/integrity algorithm), U4 (deadline defaults),
U5 (eviction policy details) remain host/deployment declarations —
framework fixes shapes and invariants only, per spec §11 table. U9
remains open for election (a) (F10).

## 18. Traceability — every spec invariant → design element

| Invariant | Enforced by | Test ids (§15) |
|---|---|---|
| I1.1′ sole claimer, token polling, periodic ban | §5.2 duties 9–11 (duty 9 executor binding §2 `executor_id`); §2 validation (periodic + C6 refusals); §8 polling surface; §5.1 engagement precondition + step 6b token re-baseline; §2 declared-local-baseline | foreign_*, periodic_*, unplanned_anchor_* |
| I1.2′ two shapes, arm bounds by loop | §7.1/§7.3; §5.2 duties 2–4; §5.3 (detection lag after arm returns, §7.1/C13); §1 arm leases | arm_expiry_*, hung_sync_*, uncertain_* |
| I1.2′′ evidence predicate | §7.5 conjuncts (1)–(7) (C1) + §8 surfaces/C2; successor-foreign excluded by sole-claimer + duty-10 refusal, stated | finisher_*, finisher_rejects_predecessor_activation_token_at_claim |
| I1.3′ planner-owned graph | §2 `depends_on` + C6 validation (`DependenciesForbidden` etc.); §5.1 verbatim re-register | m7_definitions_*, boot_reregisters_* |
| I1.4′ single fetch authority | §2 declared-local-baseline declarations (C4); §5.2 duty 10 detection/re-baseline | foreign_token_bump_* (migration duty declared per §2) |
| I2.1 four classes | §2 `FetchClass` | strict_class_order_* |
| I2.2′ admission order | §5.2 duty 13 | strict_class_order_* |
| I2.3′ reserved never borrowable | §6 | reserved_slot_* |
| I2.4′ floors, no promotion by waiting | §6 floors (ByteShare sub-bucket, max-wait tombstone terminalization C9) | floor_bounds_* |
| I2.5′ effective class | §6 same-tx attach/leave via §2 waiter API; `declared_class` sole (§2/C6) | waiter_attach_leave_* |
| I3.1′ slot arithmetic + release points | §6 validation + release table; persisted counters reconciled §3/§5.1 step 6 (C3) | budget_validation_*, slot_release_* |
| I3.2′ floors inside G | §6 | budget_validation_* |
| I3.3′ byte metering exactly-once, rollback | §6 meter reports + charged-as-reported + bucket accrual; §4 ordering; signals §2 `SignalProbe` | chunk_charged_*, rollback_keeps_charge |
| I3.4′ denial taxonomy | §6 tables incl. full `LifecycleError` mapping (C9, +F4 pre-check) | denial_taxonomy_* |
| I4.1′ sessions in M8 state | §7.2 + §2 `SessionRecord`/`SessionState` definitions (C5) | session_state_machine_* |
| I4.2′ manifest/integrity/no-mapping | §7.2 binding validation + `validate_first_use`, §11 endpoints, §12 | manifest_bound_* |
| I4.3′ revocation fence + purge + two-write | §7.1 spec steps (1)/(2)/(3) labelled inline + sessionless sequence (C7), §7.2 purge, §4; SafeRetry no-bump (§7.1) | two_write_*, expiry_window_*, claimed_but_unrecorded_* |
| I4.4′ eviction veto | §2 `Planner::evict` API + §7.2 (C4) | eviction_requires_* |
| I4.5 cancellation preserves resumability | §7.2, §14 | cancelled_session_resumes |
| I5.1′ trigger kinds, entitlement surface | §2 triggers (OR rule + gates vec, C8 binding generation), §12 probe | entitlement_gain_loss_fires_and_rotation_is_not_loss |
| I5.2′ one clock discipline | §9 `ClockDecl` per-class elections; `turn()` virtual-only (§5.2/C7); signal snapshots §2 | turn_order_*, entitlement_gain_loss_* |
| I5.2′′ restart epochs, re-anchoring | §9 (C11: candidate set TTL+refill only, floor decision, epoch VM residual flagged) | reanchor_candidate_min_clamp_and_floor_delay_only, vm_negative_elapsed_restarts_class, refill_snapshot_amendment_prospective, epoch_id_monotonic_within_store, restart_ii_* |
| I5.3′ trigger instances/TTL/latch | §2 `TriggerState`/`LatchStamp` full tuple (C8); §5.2 duty 12 (`SchedulingStatus::Expired` ≠ expiry) | trigger_ttl_*, latch_*, restart_ii_* |
| I5.4′ eligibility composition + loop duties + turn order | §5.2 (exhaustive, incl. duty 3b (b) reconciliation + duty 4 global-recover diff, C7) | turn_order_*, suspended_*, bootstrap_b_recording_idempotent_first_turn_reconcile |
| I6.1′ fetch identity | §2 `FetchIdentity` + deterministic work identity/source-event key (C4) | identity_includes_*, terminal_work_never_attach_* |
| I6.2′ waiter durability table | §3 waiter slots; §2 waiter API; §5.1 step 6c recovery disposition (C4/C7) | waiter_durability_table_*, waiter_attach_leave_* |
| I6.3′ freshness supersede | §13 sequence; §7.1 sessionless sequence (C7) | supersede_* |
| I7.1′ critical set + bootstrap election (a)/(b) | §11 (incl. `BootstrapAlreadyStarted`/`bootstrap_sections`, `SpineFilter` refusal C8; (b) `record_bootstrap_outcome` signature) | bootstrap_a_*, bootstrap_b_*, bootstrap_b_degraded_never_completes |
| I7.1′′ bootstrap-window claims | §11 `ClaimWindowRule` + §5.2 duty 13 gating (C8) | window_claim_rule_wait_for_return_defers |
| I7.2′ shell-interactive | §11 `Planner::shell_interactive()` API + per-fetch probe inputs | shell_interactive_* |
| I7.3′ critical deadlines | §11 (not a stamp class, C11; distinct from §14 Drain) + §5.2 duty 6 | deadline_starts_* |
| I7.4′ baseline rendering | §11 (spine sole reporter; planner never reports) | bootstrap_a_* |
| I8.1′ cancellation sources | §14 sources incl. `close_scope`/`rotate_scope` wiring (C15) | tombstone_*, invalidate_scope_zombie_expire_before_unblock |
| I8.2′ mechanics (1)–(3), (0)/(0b) | §14 (delegated sequence C14; step (3) cadence §1), §5.1 step 3 | tombstone_* |
| I8.3′ cancelled ≠ failed, M1 exit | §14 `fail_refresh_no_retry` contract + executor token restriction (C13) | cancelled_refresh_* |
| I9.1′ episode budgets + reconciliation | §13 ledger-first (C3) + §2 `EpisodePolicy`/§6 per-class attempts/backoff | episode_reconciliation_*, consumption_actors_* |
| I9.2′ completion/failure recording, can_retry | §13 `episode_state -> Option<EpisodeState>` (None = no episode) | can_retry_* |
| I9.3′ failure taxonomy limbs | §13 actor table (fence-rejection caller C13, delegated tombstone rule C14) | consumption_actors_*, finish_fence_* |
| I10.1′ durable contents + boot order | §3 slots incl. endpoint/restart-elections/attempt-ledger/scope-close (C3/C5/C15); budget declaration redeclared (§6) | durable_contents_*, boot_order_*, malformed_planstore_row_fails_loud_no_writeback |
| I10.2′ cross-store reconciliation (0a)(0b)(1)(2)(3)(4) | §5.1 steps 1–7 incl. 6b/6c (C3/C7), step-7 re-drive attempt choice | recovery_steps_*, second_planner_engagement_fenced_by_owner_epoch |
| I10.3′ scope fencing bridge | §10 (`HandleCurrencyProbe` trait defined, liveness predicate, `ActivationDecision` §2) | switch_*, clear_*, adoption_*, cross_kind_*, handle_less_* |

**Freeze recommendation (design phase).** This text now incorporates
audit corrections C1–C15 and flags F13–F17 at their home clauses;
implementation may start at WP0 (gated on C2/F14) once reviewers
accept the revised §§2–3 signatures as written here (tests must
cover the types §2 now defines, not merely name them). No
implementation is claimed by this document; per M6/M7 precedent,
freeze follows a core-*milestone* implementation passing §15
against both adapters, with full §18 traceability at full strength
— not a tier label — as the spec-conformance bar (§15/C12).
