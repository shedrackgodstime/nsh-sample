//! Module 8 — fetch orchestration (design:
//! docs/module8-implementation-design.md; WP0–WP8 landed:
//! M1 additive surfaces, planner engine, clocks/episodes/
//! cancellation, bulk sessions, bridge/bootstrap/entitlement,
//! duties 7–11 + delegated shape + async driver, SQLite test
//! adapters in `tests/fetch_common/`).
//!
//! The planner owns the fetch graph above the Module 7
//! lifecycle coordinator: durable plan records, budget-validated
//! admission inputs, and host executor/probe ports. The
//! synchronous `turn()` shape is the semantics; the
//! `tokio-watch`-gated async driver is a later work package
//! (WP8) and no feature is added by this module — the default
//! build is the synchronous core, exactly as `lifecycle` and
//! `delivery` need no feature.
//!
//! The synchronous `turn()` is the semantics; the
//! `tokio-watch` async driver (`async_driver`) is additive.

pub mod admission;
#[cfg(feature = "tokio-watch")]
pub mod async_driver;
pub mod blob;
pub mod clocks;
pub mod executor;
pub mod mem;
pub mod plan_store;
pub mod planner;
pub mod types;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::Mutex;

use crate::lifecycle::{LifecycleCoordinator, LifecycleStore};

use admission::{validate_budget, validate_engagement_config};

pub use admission::{RegistrationContext, validate_registration};
pub use blob::{BlobStore, BlobStoreDyn, BlobTx};
pub use clocks::{ClockDecl, compute_reanchor, mint_epoch_id};
pub use mem::{InMemoryBlobStore, InMemoryBlobTx, InMemoryPlanStore, InMemoryPlanTx};
pub use plan_store::{EpochFencedStore, PlanError, PlanStore, PlanTx};
pub use planner::{
    BootstrapRecordOutcome, BridgeError, EpisodeState, FetchCountersInspection,
    FetchPlanInspection, FetchPlannerStateInspection, FetchRegistrationInspection, FinishCtx,
    Finisher, TokenBoundFinisher,
};
pub use types::*;

/// Per-turn arm bound, host-declared (design §1/§7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmPolicy {
    pub max_arms_per_turn: usize,
    pub max_bytes_per_turn: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngagementConfig {
    pub expire_interval_ms: i64,
    pub min_arm_lease_ms: i64,
    /// I1.1′ duty 10 token-poll cadence.
    pub token_poll_interval_ms: i64,
    /// I1.1′ duty 11 anchor-enumeration cadence.
    pub anchor_enumeration_interval_ms: i64,
    /// I4.3′ duty 8 orphan-scan cadence.
    pub orphan_scan_interval_ms: i64,
    /// I8.2′ step (3) declared max finish-observation interval.
    pub finish_observation_interval_ms: i64,
    /// Per-`FetchClass` arm leases (virtual domain); claim lease =
    /// virtual_now + this.
    pub arm_lease_ms: [i64; 4],
    /// Duty 14 per-turn bound.
    pub arm_policy: ArmPolicy,
}

/// Host wiring for one planner instance (design §1).
#[allow(dead_code)]
pub struct PlannerConfig {
    pub engagement: EngagementConfig,
    /// Deviation from the §1 listing: `Planner::new` runs §6
    /// budget validation, which needs a `BudgetDecl`, but the
    /// §1 `PlannerConfig` field list omits it. Carried here so
    /// the constructor signature stays as designed.
    pub budget: BudgetDecl,
    pub clock: Arc<dyn Clock>,
    pub load_executor: Option<Arc<dyn LoadExecutor>>,
    pub transfer_executor: Option<Arc<dyn TransferExecutor>>,
    /// One probe per data identity (§8).
    pub query_probes: Vec<(FetchIdentity, Arc<dyn QueryProbe>)>,
    /// §12; `None` ⇒ entitlement triggers/mapped bindings refused typed.
    pub entitlement_probe: Option<Arc<dyn EntitlementProbe>>,
    /// §10; `None` ⇒ handle-presented claims/finishes refused typed.
    pub handle_currency: Option<Arc<dyn HandleCurrencyProbe>>,
    /// Gates-fresh snapshots (§6).
    pub signal_probe: Option<Arc<dyn SignalProbe>>,
    /// §2/C4: expected-bump keys re-baselined at engage and on
    /// scope transitions (I1.4′).
    pub declared_local_baseline: Vec<FetchIdentity>,
    /// §10: M5 invalidation adapter (F16).
    pub scope_invalidater: Option<Arc<dyn ScopeInvalidater>>,
    /// §9 clock declaration (WP3 addition: WP1's field list had
    /// no home for the declared origin/per-class elections).
    pub clock_decl: ClockDecl,
    /// §4 blob store (WP3 addition: WP1's field list omitted the
    /// session-blob store the §7.4 commit callback writes to).
    /// Generalized over the blob-store trait as a dyn surface
    /// (`BlobStoreDyn`, the object-safe erasure of `BlobStore`)
    /// so a durable SQLite/host adapter wires into production
    /// planners exactly like the in-memory adapter.
    pub blob_store: Option<Arc<dyn BlobStoreDyn>>,
    /// §7.5 host finisher (WP3 addition, symmetric to the blob
    /// field): named by `RegistrationRecord.finisher ==
    /// HostExecutor`; the planner finisher is the default.
    pub host_finisher: Option<Arc<dyn Finisher>>,
    /// Host-declared policy gate (general). None = allow all classes.
    pub fetch_policy: Option<Arc<dyn types::FetchPolicy>>,
}

/// Fetch-orchestration planner over a plan store `S` and the
/// lifecycle store `L` the coordinator wraps. One planner
/// instance per store pair (§10/D1); the handed `lifecycle_store`
/// is the *same* instance the coordinator wraps — a host wiring
/// duty frozen code cannot check (F3).
pub struct Planner<S: PlanStore, L: LifecycleStore> {
    pub(crate) inner: Arc<planner::PlannerInner<S, L>>,
}

impl<S: PlanStore, L: LifecycleStore> Planner<S, L> {
    /// Runs §6 budget validation (incl. the probe-cost bound)
    /// and the §5.3 engagement-cadence validation.
    pub fn new(
        coordinator: Arc<LifecycleCoordinator<L>>,
        plan_store: Arc<S>,
        lifecycle_store: Arc<L>,
        config: PlannerConfig,
    ) -> Result<Self, PlanError> {
        validate_engagement_config(&config.engagement)?;
        validate_budget(&config.budget)?;
        let expected_epoch = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let fenced_store = Arc::new(plan_store::EpochFencedStore::new(
            plan_store.clone(),
            expected_epoch.clone(),
        ));
        Ok(Planner {
            inner: Arc::new(planner::PlannerInner {
                coordinator,
                plan_store,
                fenced_store,
                expected_epoch,
                turn_gate: Mutex::new(()),
                lifecycle_store,
                config,
                state: Mutex::new(planner::PlannerState::default()),
                diagnostics: Mutex::new(None),
            }),
        })
    }
}
