//! Pure validation (design §2/C6 registration, §6/C9 budgets)
//! and the admission denial taxonomy types (§6). No planner
//! state lives here; `Planner::new` and the WP3 register path
//! call these functions.

use std::collections::HashMap;

use crate::lifecycle::{Durability, UncertainOutcomePolicy};

use super::EngagementConfig;
use super::plan_store::PlanError;
use crate::lifecycle::LifecycleError;

use super::types::{
    BudgetCounters, BudgetDecl, EntitlementBinding, FetchClass, FetchIdentity, Floor,
    RegistrationRecord, ScopeIdentity, StampClass, StampRecord, TriggerKind,
};

/// Admission denial taxonomy (I3.4′ → typed `AdmissionDenial`, §6).
/// Mapping from frozen `LifecycleError` lands with the WP3
/// admission path; every denial leaves the work in its prior
/// M7 state and releases any reservation with no budget effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionDenial {
    BudgetDenied,
    TriggerNotFired,
    ClaimConflictDenied,
    ScopeClosingDenied,
    StaleValidityDenied,
    RuntimeSuspendedDenied,
    ClaimDeniedNotEligible,
    ClaimDeniedInvalidTransition,
    ClaimDeniedStaleExecutor,
    ClaimDeniedStaleGeneration,
    ClaimDeniedStaleData,
    DelegatedDenied,
    OutcomeAlreadyRecordedDenied,
}

impl AdmissionDenial {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(self) -> &'static str {
        match self {
            AdmissionDenial::BudgetDenied => "budget_denied",
            AdmissionDenial::TriggerNotFired => "trigger_not_fired",
            AdmissionDenial::ClaimConflictDenied => "claim_conflict_denied",
            AdmissionDenial::ScopeClosingDenied => "scope_closing_denied",
            AdmissionDenial::StaleValidityDenied => "stale_validity_denied",
            AdmissionDenial::RuntimeSuspendedDenied => "runtime_suspended_denied",
            AdmissionDenial::ClaimDeniedNotEligible => "claim_denied_not_eligible",
            AdmissionDenial::ClaimDeniedInvalidTransition => "claim_denied_invalid_transition",
            AdmissionDenial::ClaimDeniedStaleExecutor => "claim_denied_stale_executor",
            AdmissionDenial::ClaimDeniedStaleGeneration => "claim_denied_stale_generation",
            AdmissionDenial::ClaimDeniedStaleData => "claim_denied_stale_data",
            AdmissionDenial::DelegatedDenied => "delegated_denied",
            AdmissionDenial::OutcomeAlreadyRecordedDenied => "outcome_already_recorded_denied",
        }
    }
}

/// Full frozen `LifecycleError -> AdmissionDenial` classification
/// (design §6 table, exhaustive over the frozen enum). Claim-time
/// `InvalidTransition` is classified by a gated re-check: the
/// caller pre-checks `runtime_state()` before claiming (flag F4)
/// and passes `runtime_suspended` here (re-checked on the error
/// path). `Store`/`NotFound`/`UnknownDefinition` surface as typed
/// `PlanError`, never as denials/budget.
pub fn denial_for_claim_error(
    err: &LifecycleError,
    runtime_suspended: bool,
) -> Result<AdmissionDenial, PlanError> {
    Ok(match err {
        LifecycleError::NotEligible(_) => {
            if runtime_suspended {
                AdmissionDenial::RuntimeSuspendedDenied
            } else {
                AdmissionDenial::ClaimDeniedNotEligible
            }
        }
        LifecycleError::ClaimConflict => AdmissionDenial::ClaimConflictDenied,
        LifecycleError::StaleExecutor => AdmissionDenial::ClaimDeniedStaleExecutor,
        LifecycleError::StaleGeneration => AdmissionDenial::ClaimDeniedStaleGeneration,
        LifecycleError::StaleValidity => AdmissionDenial::StaleValidityDenied,
        LifecycleError::StaleData => AdmissionDenial::ClaimDeniedStaleData,
        LifecycleError::ScopeClosing => AdmissionDenial::ScopeClosingDenied,
        LifecycleError::InvalidTransition => {
            if runtime_suspended {
                AdmissionDenial::RuntimeSuspendedDenied
            } else {
                AdmissionDenial::ClaimDeniedInvalidTransition
            }
        }
        LifecycleError::Delegated => AdmissionDenial::DelegatedDenied,
        LifecycleError::DelegatedOutcomeConflict => AdmissionDenial::DelegatedDenied,
        LifecycleError::OutcomeAlreadyRecorded => AdmissionDenial::OutcomeAlreadyRecordedDenied,
        LifecycleError::Store => return Err(PlanError::Store),
        LifecycleError::NotFound => return Err(PlanError::NotFound),
        LifecycleError::UnknownDefinition => return Err(PlanError::UnknownDefinition),
        LifecycleError::DuplicateWorkId => return Err(PlanError::DuplicateRegistration),
    })
}

/// Effective class (I2.5′): `max(declared, waiter classes)` where
/// "max" is priority — Critical outranks Foreground outranks
/// Background outranks Bulk (smallest index wins).
pub fn effective_class(declared: FetchClass, waiters: &[FetchClass]) -> FetchClass {
    let mut best = declared;
    for w in waiters {
        if w.index() < best.index() {
            best = *w;
        }
    }
    best
}

/// Slots reserved exclusively for `class` inside G (I2.3′):
/// Critical/Foreground reserved floors, and Background/Bulk
/// slot floors. ByteShare floors reserve bytes, not slots.
pub fn own_reserved_slots(class: FetchClass, decl: &BudgetDecl) -> u32 {
    match class {
        FetchClass::Critical => decl.reserved_floors.critical,
        FetchClass::Foreground => decl.reserved_floors.foreground,
        FetchClass::Background => match decl.background_floor {
            Floor::Slot(n) => n,
            Floor::ByteShare(_) => 0,
        },
        FetchClass::Bulk => match decl.bulk_floor {
            Floor::Slot(n) => n,
            Floor::ByteShare(_) => 0,
        },
    }
}

/// Slot availability under the §6 slot arithmetic (I2.3′/
/// I3.2′): global cap G, per-class caps where declared, and
/// per-class reserved partitions that are never borrowable —
/// Critical cannot consume Foreground's reserved slots (or a
/// Background/Bulk slot floor) and vice versa. Beyond its own
/// reserved partition a class may only spend the shared
/// borrowable pool `G − Σ(reserved partitions)`.
pub fn slot_available(counters: &BudgetCounters, class: FetchClass, decl: &BudgetDecl) -> bool {
    let idx = class.index();
    if let Some(cap) = decl.per_class_caps[idx] {
        if counters.slots_in_use[idx] >= cap {
            return false;
        }
    }
    let own = own_reserved_slots(class, decl);
    if counters.slots_in_use[idx] < own {
        // Inside its own reserved partition: free by
        // construction (immediate admit, no yield wait). The
        // partition invariant maintained by this gate keeps
        // total ≤ G whenever every class honoured it.
        return true;
    }
    let reserved_total: u32 = [
        FetchClass::Critical,
        FetchClass::Foreground,
        FetchClass::Background,
        FetchClass::Bulk,
    ]
    .iter()
    .map(|c| own_reserved_slots(*c, decl))
    .sum();
    let borrowable = decl.global_cap.saturating_sub(reserved_total);
    let beyond_used: u32 = [
        FetchClass::Critical,
        FetchClass::Foreground,
        FetchClass::Background,
        FetchClass::Bulk,
    ]
    .iter()
    .map(|c| counters.slots_in_use[c.index()].saturating_sub(own_reserved_slots(*c, decl)))
    .sum();
    let total: u32 = counters.slots_in_use.iter().sum();
    beyond_used < borrowable && total.saturating_add(1) <= decl.global_cap
}

/// Whether `class` declares any floor (slot or byte-share)
/// that max-wait expiry force-admits against (I2.4′).
pub fn class_has_floor(class: FetchClass, decl: &BudgetDecl) -> bool {
    match class {
        FetchClass::Critical => decl.reserved_floors.critical > 0,
        FetchClass::Foreground => decl.reserved_floors.foreground > 0,
        FetchClass::Background => match decl.background_floor {
            Floor::Slot(n) => n > 0,
            Floor::ByteShare(b) => b > 0,
        },
        FetchClass::Bulk => match decl.bulk_floor {
            Floor::Slot(n) => n > 0,
            Floor::ByteShare(b) => b > 0,
        },
    }
}

/// Bucket accrual (design §6 arithmetic): per class
/// `elapsed = max(0, now − bucket_last_credit_virtual_ms)`;
/// `credited = elapsed × refill_per_ms`;
/// `tokens = min(capacity, tokens + credited)` with fractional
/// credit carried in the `f64` balance. Params come from the
/// class's latest Refill stamp snapshot when one is outstanding
/// (prospective amendments never rewrite an outstanding stamp,
/// §9); otherwise from the live declaration. Reserved
/// byte-share sub-buckets refill at `b/window_ms`, capped at `b`.
pub fn accrue_buckets(
    counters: &mut BudgetCounters,
    now: i64,
    decl: &BudgetDecl,
    stamps: &[StampRecord],
) {
    let window = decl.small_fetch_allowance.window_ms.max(1);
    for class in [
        FetchClass::Critical,
        FetchClass::Foreground,
        FetchClass::Background,
        FetchClass::Bulk,
    ] {
        let idx = class.index();
        let snapshot = stamps
            .iter()
            .rev()
            .find(|s| s.class == StampClass::Refill && s.id == format!("bucket:{}", idx))
            .and_then(|s| s.bucket_snapshot);
        let params = snapshot.unwrap_or(decl.buckets[idx]);
        let elapsed = (now - counters.bucket_last_credit_virtual_ms[idx]).max(0);
        if elapsed > 0 {
            let credited = elapsed as f64 * params.refill_per_ms;
            let cap = params.capacity as f64;
            counters.bucket_tokens[idx] =
                (counters.bucket_tokens[idx] + credited).min(cap).max(0.0);
            // Reserved sub-bucket refill at b/window under the same
            // accrual instant (§6 floors).
            let floor = match class {
                FetchClass::Bulk => decl.bulk_floor,
                FetchClass::Background => decl.background_floor,
                _ => Floor::Slot(0),
            };
            if let Floor::ByteShare(b) = floor {
                let rate = b as f64 / window as f64;
                let add = (elapsed as f64 * rate) as u64;
                counters.reserved_tokens[idx] =
                    counters.reserved_tokens[idx].saturating_add(add).min(b);
            }
        }
        counters.bucket_last_credit_virtual_ms[idx] = now;
    }
}

/// Declared reserved byte-share for a class, if any (§6 floors).
pub fn reserved_byte_share(class: FetchClass, decl: &BudgetDecl) -> Option<u64> {
    match class {
        FetchClass::Bulk => match decl.bulk_floor {
            Floor::ByteShare(b) => Some(b),
            Floor::Slot(_) => None,
        },
        FetchClass::Background => match decl.background_floor {
            Floor::ByteShare(b) => Some(b),
            Floor::Slot(_) => None,
        },
        _ => None,
    }
}

/// Whether `bytes` can be spent for `class` from reserved
/// sub-bucket + shared bucket tokens (after accrual).
pub fn bucket_available(
    counters: &BudgetCounters,
    class: FetchClass,
    decl: &BudgetDecl,
    bytes: u64,
) -> bool {
    let idx = class.index();
    let reserved = if reserved_byte_share(class, decl).is_some() {
        counters.reserved_tokens[idx]
    } else {
        0
    };
    reserved as f64 + counters.bucket_tokens[idx] >= bytes as f64
}

/// Spend `bytes` for `class`: reserved sub-bucket first (§6),
/// then the shared bucket; never below zero. Returns the amount
/// actually taken from the shared bucket.
pub fn spend_bucket(
    counters: &mut BudgetCounters,
    class: FetchClass,
    decl: &BudgetDecl,
    bytes: u64,
) -> u64 {
    let idx = class.index();
    let mut remaining = bytes;
    if reserved_byte_share(class, decl).is_some() {
        let take = counters.reserved_tokens[idx].min(remaining);
        counters.reserved_tokens[idx] -= take;
        remaining -= take;
    }
    let shared_take = (counters.bucket_tokens[idx] as u64).min(remaining);
    counters.bucket_tokens[idx] = (counters.bucket_tokens[idx] - remaining as f64).max(0.0);
    shared_take
}

/// Engagement cadence validation (§5.3): the declared
/// `expire_interval_ms` must not exceed `min_arm_lease_ms`, the
/// minimum lease supervised.
pub fn validate_engagement_config(cfg: &EngagementConfig) -> Result<(), PlanError> {
    if cfg.expire_interval_ms > cfg.min_arm_lease_ms {
        return Err(PlanError::BudgetInvalid);
    }
    Ok(())
}

/// Budget validation (§6/C9), pure: `G ≥ reserved_critical +
/// reserved_foreground`; `Σ(b) charges + reserved floors ≤ G`
/// and per-class caps where declared; probe-cost bound counted
/// against G. Violation is typed `BudgetInvalid`, never silent
/// degradation.
///
/// Deviation forced by a design gap: §6 counts the probe bound as
/// `cost_units_per_call × max_probe_calls_per_turn ×
/// turns_per_window`, but no `turns_per_window` field exists
/// anywhere in the design's `ProbeCost`/`EngagementConfig`. Until
/// the design declares one, the per-turn product alone is counted
/// against G (the `turns_per_window == 1` reading).
pub fn validate_budget(decl: &BudgetDecl) -> Result<(), PlanError> {
    let invalid = || PlanError::BudgetInvalid;
    let g = u64::from(decl.global_cap);
    let reserved_critical = u64::from(decl.reserved_floors.critical);
    let reserved_foreground = u64::from(decl.reserved_floors.foreground);
    let reserved = reserved_critical
        .checked_add(reserved_foreground)
        .ok_or_else(invalid)?;
    if g < reserved {
        return Err(invalid());
    }
    // Declared per-class caps must at least hold their reserved floors.
    if let Some(cap) = decl.per_class_caps[FetchClass::Critical.index()] {
        if reserved_critical > u64::from(cap) {
            return Err(invalid());
        }
    }
    if let Some(cap) = decl.per_class_caps[FetchClass::Foreground.index()] {
        if reserved_foreground > u64::from(cap) {
            return Err(invalid());
        }
    }
    // Slot floors live inside G (I3.2′): reserved floors plus
    // every slot floor must fit inside G together — an
    // unsatisfiable floor declaration is refused typed.
    let mut slot_floor_sum: u64 = 0;
    for floor in [decl.bulk_floor, decl.background_floor] {
        if let Floor::Slot(n) = floor {
            if u64::from(n) > g {
                return Err(invalid());
            }
            slot_floor_sum = slot_floor_sum
                .checked_add(u64::from(n))
                .ok_or_else(invalid)?;
        }
    }
    if reserved.checked_add(slot_floor_sum).ok_or_else(invalid)? > g {
        return Err(invalid());
    }
    let sum_b: u64 = decl
        .bootstrap_b_charges
        .iter()
        .map(|(_, charge)| u64::from(*charge))
        .sum();
    let probe_per_turn = u64::from(decl.probe_cost_bound.max_probe_calls_per_turn)
        .checked_mul(decl.probe_cost_bound.cost_units_per_call)
        .ok_or_else(invalid)?;
    let total = reserved
        .checked_add(sum_b)
        .and_then(|t| t.checked_add(probe_per_turn))
        .ok_or_else(invalid)?;
    if total > g {
        return Err(invalid());
    }
    Ok(())
}

/// Context for pure registration validation (§2/C6). The WP3
/// `Planner::register` path supplies the durable existing set,
/// whether an entitlement probe is wired, and the bootstrap
/// window state from `EndpointDeclaration`.
pub struct RegistrationContext<'a> {
    pub existing: &'a [RegistrationRecord],
    pub entitlement_probe_wired: bool,
    pub bootstrap_started: bool,
    pub bootstrap_sections: &'a [String],
}

/// Registration validation (design §2): every refusal is a typed
/// `PlanError`, never silent. `Planner::register` (WP3) wraps
/// this with the §6 budget revalidation on charge-adding
/// registrations.
///
/// Deviation forced by frozen code: the design refuses a
/// definition whose `validity_scope` is `None`, but the frozen
/// `WorkDefinition` has no `validity_scope` field — it is a
/// `register_work` parameter the planner always passes as
/// `Some(identity.validity_scope())`, so the check cannot arise.
pub fn validate_registration(
    record: &RegistrationRecord,
    ctx: &RegistrationContext<'_>,
) -> Result<(), PlanError> {
    let def = &record.definition;
    if def.periodic.is_some() {
        return Err(PlanError::PeriodicForbidden);
    }
    match def.durability {
        Durability::Ephemeral => return Err(PlanError::EphemeralForbidden),
        Durability::Recoverable => return Err(PlanError::RecoverableForbidden),
        Durability::Persisted | Durability::DurableObligation => {}
    }
    if !def.dependencies.is_empty() {
        return Err(PlanError::DependenciesForbidden);
    }
    if def.uncertain_outcome != UncertainOutcomePolicy::SafeRetry {
        return Err(PlanError::UncertainOutcomeForbidden);
    }
    if !def.require_completion_evidence {
        return Err(PlanError::EvidenceNotRequired);
    }
    let shape_mismatch = match record.shape {
        super::types::ExecutionShape::Ordinary => def.delegated_module.is_some(),
        super::types::ExecutionShape::Delegated => {
            def.delegated_module.is_none()
                || !def.recovery_by_module
                || def.started_reclaim.is_none()
        }
    };
    if shape_mismatch {
        return Err(PlanError::ShapeDefinitionMismatch);
    }
    if let ScopeIdentity::HandleLess { stamp_source, .. } = &record.identity.scope {
        if !stamp_source.sampleable_atomically {
            return Err(PlanError::StampSourceNotSampleable);
        }
    }
    for existing in ctx.existing {
        check_string_collisions(&record.identity, &existing.identity)?;
    }
    let mapped = matches!(record.entitlement, EntitlementBinding::Mapped { .. });
    let entitlement_trigger = record.triggers.iter().any(|t| {
        matches!(
            t.kind,
            TriggerKind::OnEntitlementGain | TriggerKind::OnEntitlementLoss
        )
    });
    if (mapped || entitlement_trigger) && !ctx.entitlement_probe_wired {
        return Err(PlanError::EntitlementSurfaceUnavailable);
    }
    if ctx.bootstrap_started
        && ctx
            .bootstrap_sections
            .iter()
            .any(|s| s == &record.identity.data_key)
    {
        return Err(PlanError::BootstrapAlreadyStarted);
    }
    for existing in ctx.existing {
        if existing.identity == record.identity
            && existing.episode_nonce != record.episode_nonce
            && !existing.episode_terminal
        {
            return Err(PlanError::DuplicateRegistration);
        }
    }
    if has_graph_cycle(record, ctx.existing) {
        return Err(PlanError::GraphCycle);
    }
    Ok(())
}

/// Cross-kind string uniqueness and one-family-per-string (§10),
/// checked at registration as typed `ScopeStringCollision`.
fn check_string_collisions(
    candidate: &FetchIdentity,
    existing: &FetchIdentity,
) -> Result<(), PlanError> {
    use ScopeIdentity::{Handle, HandleLess};
    let cross_kind = matches!(
        (&candidate.scope, &existing.scope),
        (HandleLess { identity, .. }, Handle { namespace })
            | (Handle { namespace }, HandleLess { identity, .. })
            if identity == namespace
    );
    let family_collision = matches!(
        (&candidate.scope, &existing.scope),
        (
            HandleLess {
                identity: a,
                family: fa,
                ..
            },
            HandleLess {
                identity: b,
                family: fb,
                ..
            },
        ) if a == b && fa != fb
    );
    if cross_kind || family_collision {
        return Err(PlanError::ScopeStringCollision);
    }
    Ok(())
}

fn has_graph_cycle(record: &RegistrationRecord, existing: &[RegistrationRecord]) -> bool {
    let mut edges: HashMap<FetchIdentity, Vec<FetchIdentity>> = HashMap::new();
    for r in existing.iter().chain(std::iter::once(record)) {
        edges.insert(r.identity.clone(), r.depends_on.clone());
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Visiting,
        Done,
    }
    fn visit(
        node: &FetchIdentity,
        edges: &HashMap<FetchIdentity, Vec<FetchIdentity>>,
        marks: &mut HashMap<FetchIdentity, Mark>,
    ) -> bool {
        match marks.get(node) {
            Some(Mark::Done) => return false,
            Some(Mark::Visiting) => return true,
            None => {}
        }
        marks.insert(node.clone(), Mark::Visiting);
        if let Some(deps) = edges.get(node) {
            for dep in deps {
                if visit(dep, edges, marks) {
                    return true;
                }
            }
        }
        marks.insert(node.clone(), Mark::Done);
        false
    }
    let mut marks: HashMap<FetchIdentity, Mark> = HashMap::new();
    for node in edges.keys() {
        if !marks.contains_key(node) && visit(node, &edges, &mut marks) {
            return true;
        }
    }
    false
}
