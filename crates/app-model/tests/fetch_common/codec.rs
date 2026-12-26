//! Hand-rolled binary codec for the WP7 SQLite test adapters
//! (no serde in this workspace; schema is per-adapter, design
//! §3). Fail-loud: any decode error is `Err(())`, surfaced by
//! the store as `PlanError::Store` with no writeback.

use app_model::composition::BootstrapOutcome;
use app_model::fetch_orchestration::*;
use app_model::lifecycle::{
    ClosurePolicy, DataMode, DependencyFailure, DependencyMode, Durability, FailureAction,
    MissedOccurrencePolicy, PeriodicSpec, UncertainOutcomePolicy, VersionMismatchPolicy,
    WorkDefinition,
};

// ---- writer/reader helpers ----

pub struct W(pub Vec<u8>);
impl W {
    pub fn new() -> Self {
        W(Vec::new())
    }
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    pub fn b(&mut self, v: bool) {
        self.0.push(u8::from(v));
    }
    pub fn s(&mut self, v: &str) {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
    }
    pub fn bytes(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v);
    }
    pub fn opt<T>(&mut self, v: &Option<T>, mut f: impl FnMut(&mut W, &T)) {
        match v {
            None => self.u8(0),
            Some(x) => {
                self.u8(1);
                f(self, x);
            }
        }
    }
    pub fn vec<T>(&mut self, v: &[T], mut f: impl FnMut(&mut W, &T)) {
        self.u32(v.len() as u32);
        for x in v {
            f(self, x);
        }
    }
}

pub struct R<'a> {
    pub buf: &'a [u8],
    pub pos: usize,
}
impl<'a> R<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        R { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ()> {
        let end = self.pos.checked_add(n).ok_or(())?;
        let out = self.buf.get(self.pos..end).ok_or(())?;
        self.pos = end;
        Ok(out)
    }
    pub fn u8(&mut self) -> Result<u8, ()> {
        Ok(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> Result<u32, ()> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| ())?))
    }
    pub fn u64(&mut self) -> Result<u64, ()> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| ())?))
    }
    pub fn i64(&mut self) -> Result<i64, ()> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().map_err(|_| ())?))
    }
    pub fn f64(&mut self) -> Result<f64, ()> {
        Ok(f64::from_bits(
            u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| ())?),
        ))
    }
    pub fn b(&mut self) -> Result<bool, ()> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(()),
        }
    }
    pub fn s(&mut self) -> Result<String, ()> {
        let n = self.u32()? as usize;
        let bytes = self.take(n)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| ())
    }
    pub fn bytes(&mut self) -> Result<Vec<u8>, ()> {
        let n = self.u32()? as usize;
        Ok(self.take(n)?.to_vec())
    }
    pub fn opt<T>(&mut self, mut f: impl FnMut(&mut R<'a>) -> Result<T, ()>) -> Result<Option<T>, ()> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(f(self)?)),
            _ => Err(()),
        }
    }
    pub fn vec<T>(&mut self, mut f: impl FnMut(&mut R<'a>) -> Result<T, ()>) -> Result<Vec<T>, ()> {
        let n = self.u32()? as usize;
        let mut out = Vec::with_capacity(n.min(1 << 20));
        for _ in 0..n {
            out.push(f(self)?);
        }
        Ok(out)
    }
    pub fn done(&self) -> Result<(), ()> {
        if self.pos == self.buf.len() {
            Ok(())
        } else {
            Err(())
        }
    }
}

// ---- identity / scope ----

pub fn enc_identity(w: &mut W, v: &FetchIdentity) {
    match &v.scope {
        ScopeIdentity::Handle { namespace } => {
            w.u8(0);
            w.s(namespace);
        }
        ScopeIdentity::HandleLess {
            identity,
            family,
            stamp_source,
        } => {
            w.u8(1);
            w.s(identity);
            w.s(family);
            w.s(&stamp_source.source_id);
            w.b(stamp_source.sampleable_atomically);
        }
    }
    w.s(&v.data_key);
    w.s(&v.freshness.0);
}
pub fn dec_identity(r: &mut R) -> Result<FetchIdentity, ()> {
    let scope = match r.u8()? {
        0 => ScopeIdentity::Handle {
            namespace: r.s()?,
        },
        1 => {
            let identity = r.s()?;
            let family = r.s()?;
            let source_id = r.s()?;
            let sampleable_atomically = r.b()?;
            ScopeIdentity::HandleLess {
                identity,
                family,
                stamp_source: StampSourceDecl {
                    source_id,
                    sampleable_atomically,
                },
            }
        }
        _ => return Err(()),
    };
    Ok(FetchIdentity {
        scope,
        data_key: r.s()?,
        freshness: FreshnessClass(r.s()?),
    })
}

pub fn enc_class(w: &mut W, v: FetchClass) {
    w.u8(match v {
        FetchClass::Critical => 0,
        FetchClass::Foreground => 1,
        FetchClass::Background => 2,
        FetchClass::Bulk => 3,
    });
}
pub fn dec_class(r: &mut R) -> Result<FetchClass, ()> {
    match r.u8()? {
        0 => Ok(FetchClass::Critical),
        1 => Ok(FetchClass::Foreground),
        2 => Ok(FetchClass::Background),
        3 => Ok(FetchClass::Bulk),
        _ => Err(()),
    }
}

// ---- triggers ----

pub fn enc_trigger_kind(w: &mut W, v: &TriggerKind) {
    match v {
        TriggerKind::OnScopeActivation => w.u8(0),
        TriggerKind::OnOpen => w.u8(1),
        TriggerKind::OnIdle => w.u8(2),
        TriggerKind::OnReconnect => w.u8(3),
        TriggerKind::Manual => w.u8(4),
        TriggerKind::OnEntitlementGain => w.u8(5),
        TriggerKind::OnEntitlementLoss => w.u8(6),
        TriggerKind::PeriodicRefire { interval_ms } => {
            w.u8(7);
            w.i64(*interval_ms);
        }
    }
}
pub fn dec_trigger_kind(r: &mut R) -> Result<TriggerKind, ()> {
    Ok(match r.u8()? {
        0 => TriggerKind::OnScopeActivation,
        1 => TriggerKind::OnOpen,
        2 => TriggerKind::OnIdle,
        3 => TriggerKind::OnReconnect,
        4 => TriggerKind::Manual,
        5 => TriggerKind::OnEntitlementGain,
        6 => TriggerKind::OnEntitlementLoss,
        7 => TriggerKind::PeriodicRefire {
            interval_ms: r.i64()?,
        },
        _ => return Err(()),
    })
}
pub fn enc_trigger_spec(w: &mut W, v: &TriggerSpec) {
    enc_trigger_kind(w, &v.kind);
    w.vec(&v.gates, |w, g| match g {
        TriggerGate::UnmeteredOnly => w.u8(0),
        TriggerGate::StorageMinBytes(n) => {
            w.u8(1);
            w.u64(*n);
        }
    });
    w.opt(&v.ttl_ms, |w, x| w.i64(*x));
    w.b(v.latch_once);
}
pub fn dec_trigger_spec(r: &mut R) -> Result<TriggerSpec, ()> {
    let kind = dec_trigger_kind(r)?;
    let gates = r.vec(|r| match r.u8()? {
        0 => Ok(TriggerGate::UnmeteredOnly),
        1 => Ok(TriggerGate::StorageMinBytes(r.u64()?)),
        _ => Err(()),
    })?;
    let ttl_ms = r.opt(|r| r.i64())?;
    Ok(TriggerSpec {
        kind,
        gates,
        ttl_ms,
        latch_once: r.b()?,
    })
}

// ---- WorkDefinition (frozen lifecycle) ----

pub fn enc_work_definition(w: &mut W, v: &WorkDefinition) {
    w.s(&v.definition_id);
    w.u32(v.version);
    w.u8(match v.durability {
        Durability::Ephemeral => 0,
        Durability::Recoverable => 1,
        Durability::Persisted => 2,
        Durability::DurableObligation => 3,
    });
    w.vec(&v.dependencies, |w, s| w.s(s));
    w.u8(match v.on_attempt_failed {
        FailureAction::StayWaiting => 0,
        FailureAction::FailWork => 1,
        FailureAction::RequireIntervention => 2,
    });
    w.b(v.require_completion_evidence);
    w.opt(&v.delegated_module, |w, s| w.s(s));
    w.b(v.recovery_by_module);
    w.opt(&v.started_reclaim, |w, (a, ver)| {
        w.s(a);
        w.u32(*ver);
    });
    w.u8(match v.on_dependency_failed {
        DependencyFailure::Block => 0,
        DependencyFailure::FailWork => 1,
        DependencyFailure::ContinueDegraded => 2,
        DependencyFailure::Fallback => 3,
        DependencyFailure::RequireIntervention => 4,
        DependencyFailure::Ignore => 5,
    });
    w.u8(match v.version_mismatch {
        VersionMismatchPolicy::RequireIntervention => 0,
        VersionMismatchPolicy::MigrateToCurrent => 1,
        VersionMismatchPolicy::SupersedeSelf => 2,
    });
    match v.dependency_mode {
        DependencyMode::All => w.u8(0),
        DependencyMode::Any => w.u8(1),
        DependencyMode::Threshold(n) => {
            w.u8(2);
            w.u32(n);
        }
    }
    w.opt(&v.max_concurrent_attempts, |w, n| w.u32(*n));
    w.opt(&v.periodic, |w, p| {
        w.i64(p.interval_ms);
        w.u8(match p.missed {
            MissedOccurrencePolicy::Skip => 0,
            MissedOccurrencePolicy::RunOnce => 1,
            MissedOccurrencePolicy::CatchUpAll => 2,
            MissedOccurrencePolicy::Coalesce => 3,
        });
    });
    w.u8(match v.data_mode {
        DataMode::Snapshot => 0,
        DataMode::Latest => 1,
        DataMode::Continuous => 2,
    });
    w.u8(match v.uncertain_outcome {
        UncertainOutcomePolicy::SafeRetry => 0,
        UncertainOutcomePolicy::WaitForEvidence => 1,
        UncertainOutcomePolicy::RequireIntervention => 2,
    });
    w.opt(&v.serialization_authority, |w, s| w.s(s));
    w.i64(v.retry_delay_ms);
}
pub fn dec_work_definition(r: &mut R) -> Result<WorkDefinition, ()> {
    Ok(WorkDefinition {
        definition_id: r.s()?,
        version: r.u32()?,
        durability: match r.u8()? {
            0 => Durability::Ephemeral,
            1 => Durability::Recoverable,
            2 => Durability::Persisted,
            3 => Durability::DurableObligation,
            _ => return Err(()),
        },
        dependencies: r.vec(|r| r.s())?,
        on_attempt_failed: match r.u8()? {
            0 => FailureAction::StayWaiting,
            1 => FailureAction::FailWork,
            2 => FailureAction::RequireIntervention,
            _ => return Err(()),
        },
        require_completion_evidence: r.b()?,
        delegated_module: r.opt(|r| r.s())?,
        recovery_by_module: r.b()?,
        started_reclaim: r.opt(|r| Ok((r.s()?, r.u32()?)))?,
        on_dependency_failed: match r.u8()? {
            0 => DependencyFailure::Block,
            1 => DependencyFailure::FailWork,
            2 => DependencyFailure::ContinueDegraded,
            3 => DependencyFailure::Fallback,
            4 => DependencyFailure::RequireIntervention,
            5 => DependencyFailure::Ignore,
            _ => return Err(()),
        },
        version_mismatch: match r.u8()? {
            0 => VersionMismatchPolicy::RequireIntervention,
            1 => VersionMismatchPolicy::MigrateToCurrent,
            2 => VersionMismatchPolicy::SupersedeSelf,
            _ => return Err(()),
        },
        dependency_mode: match r.u8()? {
            0 => DependencyMode::All,
            1 => DependencyMode::Any,
            2 => DependencyMode::Threshold(r.u32()?),
            _ => return Err(()),
        },
        max_concurrent_attempts: r.opt(|r| r.u32())?,
        periodic: r.opt(|r| {
            let interval_ms = r.i64()?;
            let missed = match r.u8()? {
                0 => MissedOccurrencePolicy::Skip,
                1 => MissedOccurrencePolicy::RunOnce,
                2 => MissedOccurrencePolicy::CatchUpAll,
                3 => MissedOccurrencePolicy::Coalesce,
                _ => return Err(()),
            };
            Ok(PeriodicSpec { interval_ms, missed })
        })?,
        data_mode: match r.u8()? {
            0 => DataMode::Snapshot,
            1 => DataMode::Latest,
            2 => DataMode::Continuous,
            _ => return Err(()),
        },
        uncertain_outcome: match r.u8()? {
            0 => UncertainOutcomePolicy::SafeRetry,
            1 => UncertainOutcomePolicy::WaitForEvidence,
            2 => UncertainOutcomePolicy::RequireIntervention,
            _ => return Err(()),
        },
        serialization_authority: r.opt(|r| r.s())?,
        retry_delay_ms: r.i64()?,
    })
}

// ---- registration records ----

pub fn enc_entitlement(w: &mut W, v: &EntitlementBinding) {
    match v {
        EntitlementBinding::NoMappingDeclared => w.u8(0),
        EntitlementBinding::Mapped {
            subset,
            record_namespace,
        } => {
            w.u8(1);
            w.s(subset);
            w.s(record_namespace);
        }
    }
}
pub fn dec_entitlement(r: &mut R) -> Result<EntitlementBinding, ()> {
    Ok(match r.u8()? {
        0 => EntitlementBinding::NoMappingDeclared,
        1 => EntitlementBinding::Mapped {
            subset: r.s()?,
            record_namespace: r.s()?,
        },
        _ => return Err(()),
    })
}

pub fn enc_episode_policy(w: &mut W, v: &EpisodePolicy) {
    w.u32(v.max_attempts);
    w.u8(match v.uncertain_disposition {
        UncertainDisposition::RecoverSafeRetry => 0,
        UncertainDisposition::PlannerTerminalize => 1,
    });
    w.b(v.redrive_b_on_failure);
    w.u8(match v.periodic_refire_episode {
        PeriodicEpisodeRule::NewEpisodePerRefire => 0,
        PeriodicEpisodeRule::SameEpisodeUntilExhausted => 1,
    });
    w.i64(v.backoff_initial_ms);
    w.i64(v.backoff_max_ms);
}
pub fn dec_episode_policy(r: &mut R) -> Result<EpisodePolicy, ()> {
    Ok(EpisodePolicy {
        max_attempts: r.u32()?,
        uncertain_disposition: match r.u8()? {
            0 => UncertainDisposition::RecoverSafeRetry,
            1 => UncertainDisposition::PlannerTerminalize,
            _ => return Err(()),
        },
        redrive_b_on_failure: r.b()?,
        periodic_refire_episode: match r.u8()? {
            0 => PeriodicEpisodeRule::NewEpisodePerRefire,
            1 => PeriodicEpisodeRule::SameEpisodeUntilExhausted,
            _ => return Err(()),
        },
        backoff_initial_ms: r.i64()?,
        backoff_max_ms: r.i64()?,
    })
}

fn enc_shape(w: &mut W, v: ExecutionShape) {
    w.u8(match v {
        ExecutionShape::Ordinary => 0,
        ExecutionShape::Delegated => 1,
    });
}
fn dec_shape(r: &mut R) -> Result<ExecutionShape, ()> {
    match r.u8()? {
        0 => Ok(ExecutionShape::Ordinary),
        1 => Ok(ExecutionShape::Delegated),
        _ => Err(()),
    }
}
fn enc_finisher(w: &mut W, v: FinisherKind) {
    w.u8(match v {
        FinisherKind::Planner => 0,
        FinisherKind::HostExecutor => 1,
    });
}
fn dec_finisher(r: &mut R) -> Result<FinisherKind, ()> {
    match r.u8()? {
        0 => Ok(FinisherKind::Planner),
        1 => Ok(FinisherKind::HostExecutor),
        _ => Err(()),
    }
}

pub fn enc_registration(w: &mut W, v: &RegistrationRecord) {
    enc_identity(w, &v.identity);
    enc_shape(w, v.shape);
    enc_work_definition(w, &v.definition);
    w.vec(&v.triggers, |w, t| enc_trigger_spec(w, t));
    w.vec(&v.depends_on, |w, i| enc_identity(w, i));
    w.u64(v.episode_nonce);
    w.u64(v.seq);
    enc_class(w, v.declared_class);
    enc_entitlement(w, &v.entitlement);
    w.opt(&v.stamp_family, |w, s| w.s(s));
    w.opt(&v.executor_id, |w, s| w.s(s));
    w.b(v.restamp_on_rotate);
    enc_finisher(w, v.finisher);
    enc_episode_policy(w, &v.episode_policy);
    w.opt(&v.critical_deadline_ms, |w, x| w.i64(*x));
    w.b(v.episode_terminal);
}
pub fn dec_registration(r: &mut R) -> Result<RegistrationRecord, ()> {
    Ok(RegistrationRecord {
        identity: dec_identity(r)?,
        shape: dec_shape(r)?,
        definition: dec_work_definition(r)?,
        triggers: r.vec(|r| dec_trigger_spec(r))?,
        depends_on: r.vec(|r| dec_identity(r))?,
        episode_nonce: r.u64()?,
        seq: r.u64()?,
        declared_class: dec_class(r)?,
        entitlement: dec_entitlement(r)?,
        stamp_family: r.opt(|r| r.s())?,
        executor_id: r.opt(|r| r.s())?,
        restamp_on_rotate: r.b()?,
        finisher: dec_finisher(r)?,
        episode_policy: dec_episode_policy(r)?,
        critical_deadline_ms: r.opt(|r| r.i64())?,
        episode_terminal: r.b()?,
    })
}

pub fn enc_bootstrap_registration(w: &mut W, v: &BootstrapRegistration) {
    enc_identity(w, &v.identity);
    enc_shape(w, v.shape);
    w.vec(&v.triggers, |w, t| enc_trigger_spec(w, t));
    w.vec(&v.depends_on, |w, i| enc_identity(w, i));
    w.u64(v.episode_nonce);
    w.u64(v.seq);
    enc_class(w, v.declared_class);
    enc_entitlement(w, &v.entitlement);
    w.opt(&v.stamp_family, |w, s| w.s(s));
    w.opt(&v.executor_id, |w, s| w.s(s));
    w.b(v.restamp_on_rotate);
    enc_finisher(w, v.finisher);
    enc_episode_policy(w, &v.episode_policy);
    w.opt(&v.critical_deadline_ms, |w, x| w.i64(*x));
    w.b(v.episode_terminal);
    w.u32(v.charges);
    w.opt(&v.deadline_ms, |w, x| w.i64(*x));
    w.opt(&v.definition, |w, d| enc_work_definition(w, d));
}
pub fn dec_bootstrap_registration(r: &mut R) -> Result<BootstrapRegistration, ()> {
    Ok(BootstrapRegistration {
        identity: dec_identity(r)?,
        shape: dec_shape(r)?,
        triggers: r.vec(|r| dec_trigger_spec(r))?,
        depends_on: r.vec(|r| dec_identity(r))?,
        episode_nonce: r.u64()?,
        seq: r.u64()?,
        declared_class: dec_class(r)?,
        entitlement: dec_entitlement(r)?,
        stamp_family: r.opt(|r| r.s())?,
        executor_id: r.opt(|r| r.s())?,
        restamp_on_rotate: r.b()?,
        finisher: dec_finisher(r)?,
        episode_policy: dec_episode_policy(r)?,
        critical_deadline_ms: r.opt(|r| r.i64())?,
        episode_terminal: r.b()?,
        charges: r.u32()?,
        deadline_ms: r.opt(|r| r.i64())?,
        definition: r.opt(|r| dec_work_definition(r))?,
    })
}

// ---- trigger state / latch ----

pub fn enc_latch(w: &mut W, v: &LatchStamp) {
    w.s(&v.scope_string);
    w.u64(v.generation);
    w.u64(v.owner_epoch);
    w.u64(v.stamp);
}
pub fn dec_latch(r: &mut R) -> Result<LatchStamp, ()> {
    Ok(LatchStamp {
        scope_string: r.s()?,
        generation: r.u64()?,
        owner_epoch: r.u64()?,
        stamp: r.u64()?,
    })
}
pub fn enc_trigger_state(w: &mut W, v: &TriggerState) {
    enc_identity(w, &v.identity);
    w.u64(v.spec_index as u64);
    w.opt(&v.fired_at_virtual_ms, |w, x| w.i64(*x));
    w.opt(&v.ttl_expires_virtual_ms, |w, x| w.i64(*x));
    w.opt(&v.latch, |w, l| enc_latch(w, l));
    w.b(v.consumed);
}
pub fn dec_trigger_state(r: &mut R) -> Result<TriggerState, ()> {
    Ok(TriggerState {
        identity: dec_identity(r)?,
        spec_index: r.u64()? as usize,
        fired_at_virtual_ms: r.opt(|r| r.i64())?,
        ttl_expires_virtual_ms: r.opt(|r| r.i64())?,
        latch: r.opt(|r| dec_latch(r))?,
        consumed: r.b()?,
    })
}

// ---- counters ----

pub fn enc_episode_key(w: &mut W, v: &EpisodeKey) {
    enc_identity(w, &v.identity);
    w.u64(v.nonce);
}
pub fn dec_episode_key(r: &mut R) -> Result<EpisodeKey, ()> {
    Ok(EpisodeKey {
        identity: dec_identity(r)?,
        nonce: r.u64()?,
    })
}
pub fn enc_counters(w: &mut W, v: &BudgetCounters) {
    for x in v.slots_in_use {
        w.u32(x);
    }
    for x in v.byte_spent {
        w.u64(x);
    }
    for x in v.byte_refill_credit_ms {
        w.i64(x);
    }
    w.vec(&v.episode_plan_count, |w, (k, n)| {
        enc_episode_key(w, k);
        w.u64(*n);
    });
    w.vec(&v.episode_b_count, |w, (k, n)| {
        enc_episode_key(w, k);
        w.u64(*n);
    });
    w.u64(v.small_fetch_spent_bytes);
    w.i64(v.small_fetch_window_start_virtual_ms);
    for x in v.bucket_tokens {
        w.f64(x);
    }
    for x in v.bucket_last_credit_virtual_ms {
        w.i64(x);
    }
    for x in v.reserved_tokens {
        w.u64(x);
    }
    w.u64(v.episode_nonce_counter);
    w.u64(v.attempt_id_counter);
    w.vec(&v.evidence_refused, |w, s| w.s(s));
    w.vec(&v.bootstrap_released, |w, s| w.s(s));
    w.b(v.bootstrap_window_open);
    w.opt(&v.bootstrap_window_opened_at_virtual_ms, |w, x| w.i64(*x));
    w.opt(&v.bootstrap_window_closed_at_virtual_ms, |w, x| w.i64(*x));
    w.vec(&v.entitlement_prev_outcome, |w, (s, b)| {
        w.s(s);
        w.b(*b);
    });
    w.u64(v.probe_cost_units_spent);
    w.vec(&v.sessionless_seen, |w, (s, n)| {
        w.s(s);
        w.u64(*n);
    });
}
pub fn dec_counters(r: &mut R) -> Result<BudgetCounters, ()> {
    let mut slots_in_use = [0u32; 4];
    for x in slots_in_use.iter_mut() {
        *x = r.u32()?;
    }
    let mut byte_spent = [0u64; 4];
    for x in byte_spent.iter_mut() {
        *x = r.u64()?;
    }
    let mut byte_refill_credit_ms = [0i64; 4];
    for x in byte_refill_credit_ms.iter_mut() {
        *x = r.i64()?;
    }
    let episode_plan_count = r.vec(|r| Ok((dec_episode_key(r)?, r.u64()?)))?;
    let episode_b_count = r.vec(|r| Ok((dec_episode_key(r)?, r.u64()?)))?;
    let small_fetch_spent_bytes = r.u64()?;
    let small_fetch_window_start_virtual_ms = r.i64()?;
    let mut bucket_tokens = [0.0f64; 4];
    for x in bucket_tokens.iter_mut() {
        *x = r.f64()?;
    }
    let mut bucket_last_credit_virtual_ms = [0i64; 4];
    for x in bucket_last_credit_virtual_ms.iter_mut() {
        *x = r.i64()?;
    }
    let mut reserved_tokens = [0u64; 4];
    for x in reserved_tokens.iter_mut() {
        *x = r.u64()?;
    }
    Ok(BudgetCounters {
        slots_in_use,
        byte_spent,
        byte_refill_credit_ms,
        episode_plan_count,
        episode_b_count,
        small_fetch_spent_bytes,
        small_fetch_window_start_virtual_ms,
        bucket_tokens,
        bucket_last_credit_virtual_ms,
        reserved_tokens,
        episode_nonce_counter: r.u64()?,
        attempt_id_counter: r.u64()?,
        evidence_refused: r.vec(|r| r.s())?,
        bootstrap_released: r.vec(|r| r.s())?,
        bootstrap_window_open: r.b()?,
        bootstrap_window_opened_at_virtual_ms: r.opt(|r| r.i64())?,
        bootstrap_window_closed_at_virtual_ms: r.opt(|r| r.i64())?,
        entitlement_prev_outcome: r.vec(|r| Ok((r.s()?, r.b()?)))?,
        probe_cost_units_spent: r.u64()?,
        sessionless_seen: r.vec(|r| Ok((r.s()?, r.u64()?)))?,
    })
}

// ---- endpoint declaration ----

pub fn enc_endpoint(w: &mut W, v: &EndpointDeclaration) {
    w.vec(&v.transfer_endpoints, |w, (a, b)| {
        w.s(a);
        w.s(b);
    });
    w.u8(match v.bootstrap_election {
        BootstrapElection::WireOmission => 0,
        BootstrapElection::PlanRegistrations => 1,
        BootstrapElection::SpineFilter => 2,
    });
    w.u8(match v.bootstrap_window_claims {
        ClaimWindowRule::WaitForReturn => 0,
        ClaimWindowRule::ResampleAfterReturn => 1,
    });
    match v.residue {
        ResidueDisposition::LocalBaselineOnly => w.u8(0),
        ResidueDisposition::DeclaredOutsideBudget { bound } => {
            w.u8(1);
            w.u64(bound);
        }
    }
    w.vec(&v.bootstrap_sections, |w, s| w.s(s));
    w.s(&v.bridge_error_kind);
}
pub fn dec_endpoint(r: &mut R) -> Result<EndpointDeclaration, ()> {
    Ok(EndpointDeclaration {
        transfer_endpoints: r.vec(|r| Ok((r.s()?, r.s()?)))?,
        bootstrap_election: match r.u8()? {
            0 => BootstrapElection::WireOmission,
            1 => BootstrapElection::PlanRegistrations,
            2 => BootstrapElection::SpineFilter,
            _ => return Err(()),
        },
        bootstrap_window_claims: match r.u8()? {
            0 => ClaimWindowRule::WaitForReturn,
            1 => ClaimWindowRule::ResampleAfterReturn,
            _ => return Err(()),
        },
        residue: match r.u8()? {
            0 => ResidueDisposition::LocalBaselineOnly,
            1 => ResidueDisposition::DeclaredOutsideBudget { bound: r.u64()? },
            _ => return Err(()),
        },
        bootstrap_sections: r.vec(|r| r.s())?,
        bridge_error_kind: r.s()?,
    })
}

// ---- sessions ----

pub fn enc_chunk_meta(w: &mut W, v: &ChunkMeta) {
    w.u64(v.index);
    w.s(&v.digest);
    w.u64(v.len);
}
pub fn dec_chunk_meta(r: &mut R) -> Result<ChunkMeta, ()> {
    Ok(ChunkMeta {
        index: r.u64()?,
        digest: r.s()?,
        len: r.u64()?,
    })
}
pub fn enc_binding(w: &mut W, v: &ManifestBinding) {
    w.s(&v.scope_string);
    w.i64(v.revision);
}
pub fn dec_binding(r: &mut R) -> Result<ManifestBinding, ()> {
    Ok(ManifestBinding {
        scope_string: r.s()?,
        revision: r.i64()?,
    })
}
pub fn enc_manifest(w: &mut W, v: &Manifest) {
    w.vec(&v.chunks, |w, c| enc_chunk_meta(w, c));
    w.u64(v.total_size);
    w.s(&v.target_id.0);
    enc_binding(w, &v.binding);
}
pub fn dec_manifest(r: &mut R) -> Result<Manifest, ()> {
    Ok(Manifest {
        chunks: r.vec(|r| dec_chunk_meta(r))?,
        total_size: r.u64()?,
        target_id: TargetId(r.s()?),
        binding: dec_binding(r)?,
    })
}
pub fn enc_session_state(w: &mut W, v: SessionState) {
    w.u8(match v {
        SessionState::Queued => 0,
        SessionState::Active => 1,
        SessionState::Paused => 2,
        SessionState::Verifying => 3,
        SessionState::Complete => 4,
        SessionState::Failed => 5,
        SessionState::Abandoned => 6,
        SessionState::Revoked => 7,
    });
}
pub fn dec_session_state(r: &mut R) -> Result<SessionState, ()> {
    Ok(match r.u8()? {
        0 => SessionState::Queued,
        1 => SessionState::Active,
        2 => SessionState::Paused,
        3 => SessionState::Verifying,
        4 => SessionState::Complete,
        5 => SessionState::Failed,
        6 => SessionState::Abandoned,
        7 => SessionState::Revoked,
        _ => return Err(()),
    })
}
pub fn enc_session(w: &mut W, v: &SessionRecord) {
    w.s(&v.session_id);
    enc_identity(w, &v.identity);
    w.s(&v.target_id.0);
    enc_binding(w, &v.binding);
    enc_entitlement(w, &v.entitlement);
    enc_session_state(w, v.state);
    w.u64(v.session_generation);
    w.u64(v.recorded_attempt_generation);
    w.opt(&v.manifest, |w, m| enc_manifest(w, m));
    w.vec(&v.committed_chunks, |w, c| enc_chunk_meta(w, c));
    w.u64(v.committed_bytes);
    w.u64(v.charged_bytes);
}
pub fn dec_session(r: &mut R) -> Result<SessionRecord, ()> {
    Ok(SessionRecord {
        session_id: r.s()?,
        identity: dec_identity(r)?,
        target_id: TargetId(r.s()?),
        binding: dec_binding(r)?,
        entitlement: dec_entitlement(r)?,
        state: dec_session_state(r)?,
        session_generation: r.u64()?,
        recorded_attempt_generation: r.u64()?,
        manifest: r.opt(|r| dec_manifest(r))?,
        committed_chunks: r.vec(|r| dec_chunk_meta(r))?,
        committed_bytes: r.u64()?,
        charged_bytes: r.u64()?,
    })
}

// ---- tombstones / waiters / ledgers ----

pub fn enc_cancel_reason(w: &mut W, v: CancelReason) {
    w.u8(match v {
        CancelReason::WaiterClose => 0,
        CancelReason::Supersede => 1,
        CancelReason::ScopeClose => 2,
        CancelReason::HostAbandonment => 3,
        CancelReason::Revocation => 4,
        CancelReason::PlannerTerminalize => 5,
        CancelReason::WaitExpired => 6,
        CancelReason::Preempted => 7,
    });
}
pub fn dec_cancel_reason(r: &mut R) -> Result<CancelReason, ()> {
    Ok(match r.u8()? {
        0 => CancelReason::WaiterClose,
        1 => CancelReason::Supersede,
        2 => CancelReason::ScopeClose,
        3 => CancelReason::HostAbandonment,
        4 => CancelReason::Revocation,
        5 => CancelReason::PlannerTerminalize,
        6 => CancelReason::WaitExpired,
        7 => CancelReason::Preempted,
        _ => return Err(()),
    })
}
pub fn enc_tombstone(w: &mut W, v: &Tombstone) {
    match &v.key {
        TombstoneKey::RegistrationId(id) => {
            w.u8(0);
            w.s(&id.0);
        }
        TombstoneKey::WorkId(id) => {
            w.u8(1);
            w.s(id);
        }
    }
    enc_cancel_reason(w, v.reason);
    w.i64(v.recorded_at_virtual_ms);
}
pub fn dec_tombstone(r: &mut R) -> Result<Tombstone, ()> {
    let key = match r.u8()? {
        0 => TombstoneKey::RegistrationId(RegistrationId(r.s()?)),
        1 => TombstoneKey::WorkId(r.s()?),
        _ => return Err(()),
    };
    Ok(Tombstone {
        key,
        reason: dec_cancel_reason(r)?,
        recorded_at_virtual_ms: r.i64()?,
    })
}
pub fn enc_waiter(w: &mut W, v: &WaiterRecord) {
    w.s(&v.waiter_id.0);
    enc_identity(w, &v.identity);
    enc_class(w, v.class);
    w.b(v.durability_durable);
}
pub fn dec_waiter(r: &mut R) -> Result<WaiterRecord, ()> {
    Ok(WaiterRecord {
        waiter_id: WaiterId(r.s()?),
        identity: dec_identity(r)?,
        class: dec_class(r)?,
        durability_durable: r.b()?,
    })
}
pub fn enc_works_ledger(w: &mut W, v: &WorksLedgerEntry) {
    w.s(&v.work_id);
    enc_episode_key(w, &v.episode);
}
pub fn dec_works_ledger(r: &mut R) -> Result<WorksLedgerEntry, ()> {
    Ok(WorksLedgerEntry {
        work_id: r.s()?,
        episode: dec_episode_key(r)?,
    })
}
pub fn enc_attempt_ledger(w: &mut W, v: &AttemptLedgerEntry) {
    w.s(&v.attempt_id);
    w.s(&v.work_id);
    w.b(v.consumed);
}
pub fn dec_attempt_ledger(r: &mut R) -> Result<AttemptLedgerEntry, ()> {
    Ok(AttemptLedgerEntry {
        attempt_id: r.s()?,
        work_id: r.s()?,
        consumed: r.b()?,
    })
}

// ---- stamps / elections / close policies ----

pub fn enc_stamp_class(w: &mut W, v: StampClass) {
    w.u8(match v {
        StampClass::TriggerTtl => 0,
        StampClass::Refill => 1,
    });
}
pub fn dec_stamp_class(r: &mut R) -> Result<StampClass, ()> {
    match r.u8()? {
        0 => Ok(StampClass::TriggerTtl),
        1 => Ok(StampClass::Refill),
        _ => Err(()),
    }
}
pub fn enc_restart_election(w: &mut W, v: RestartElection) {
    w.u8(match v {
        RestartElection::Reanchor => 0,
        RestartElection::Restart => 1,
    });
}
pub fn dec_restart_election(r: &mut R) -> Result<RestartElection, ()> {
    match r.u8()? {
        0 => Ok(RestartElection::Reanchor),
        1 => Ok(RestartElection::Restart),
        _ => Err(()),
    }
}
pub fn enc_bucket_params(w: &mut W, v: &BucketParams) {
    w.u64(v.capacity);
    w.f64(v.refill_per_ms);
}
pub fn dec_bucket_params(r: &mut R) -> Result<BucketParams, ()> {
    Ok(BucketParams {
        capacity: r.u64()?,
        refill_per_ms: r.f64()?,
    })
}
pub fn enc_stamp_record(w: &mut W, v: &StampRecord) {
    enc_stamp_class(w, v.class);
    w.s(&v.id);
    w.i64(v.virtual_ms);
    w.i64(v.wall_ms);
    w.i64(v.remaining_ms);
    enc_restart_election(w, v.election);
    w.opt(&v.bucket_snapshot, |w, b| enc_bucket_params(w, b));
}
pub fn dec_stamp_record(r: &mut R) -> Result<StampRecord, ()> {
    Ok(StampRecord {
        class: dec_stamp_class(r)?,
        id: r.s()?,
        virtual_ms: r.i64()?,
        wall_ms: r.i64()?,
        remaining_ms: r.i64()?,
        election: dec_restart_election(r)?,
        bucket_snapshot: r.opt(|r| dec_bucket_params(r))?,
    })
}
pub fn enc_closure(w: &mut W, v: ClosurePolicy) {
    w.u8(match v {
        ClosurePolicy::Cancel => 0,
        ClosurePolicy::Drain => 1,
        ClosurePolicy::Detach => 2,
        ClosurePolicy::Transfer => 3,
        ClosurePolicy::Invalidate => 4,
    });
}
pub fn dec_closure(r: &mut R) -> Result<ClosurePolicy, ()> {
    Ok(match r.u8()? {
        0 => ClosurePolicy::Cancel,
        1 => ClosurePolicy::Drain,
        2 => ClosurePolicy::Detach,
        3 => ClosurePolicy::Transfer,
        4 => ClosurePolicy::Invalidate,
        _ => return Err(()),
    })
}

// ---- samples / violations / misc ----

pub fn enc_claim_sample(w: &mut W, v: &ClaimSample) {
    w.s(&v.attempt_id);
    w.s(&v.work_id);
    w.u64(v.token_at_claim);
    w.u64(v.seq_at_claim);
    w.i64(v.claimed_at_virtual_ms);
    enc_class(w, v.charged_class);
}
pub fn dec_claim_sample(r: &mut R) -> Result<ClaimSample, ()> {
    Ok(ClaimSample {
        attempt_id: r.s()?,
        work_id: r.s()?,
        token_at_claim: r.u64()?,
        seq_at_claim: r.u64()?,
        claimed_at_virtual_ms: r.i64()?,
        charged_class: dec_class(r)?,
    })
}
pub fn enc_no_mapping(w: &mut W, v: &NoMappingDecl) {
    w.s(&v.scope_string);
    w.s(&v.subset);
    w.i64(v.recorded_at_virtual_ms);
}
pub fn dec_no_mapping(r: &mut R) -> Result<NoMappingDecl, ()> {
    Ok(NoMappingDecl {
        scope_string: r.s()?,
        subset: r.s()?,
        recorded_at_virtual_ms: r.i64()?,
    })
}
pub fn enc_violation(w: &mut W, v: &ViolationRecord) {
    w.u8(match v.kind {
        ViolationKind::ForeignClaim => 0,
        ViolationKind::ForeignTokenBump => 1,
        ViolationKind::UnplannedAnchor => 2,
        ViolationKind::FenceRejected => 3,
        ViolationKind::RegistrationAfterBootstrap => 4,
    });
    w.opt(&v.identity, |w, i| enc_identity(w, i));
    w.s(&v.detail);
    w.i64(v.recorded_at_virtual_ms);
}
pub fn dec_violation(r: &mut R) -> Result<ViolationRecord, ()> {
    Ok(ViolationRecord {
        kind: match r.u8()? {
            0 => ViolationKind::ForeignClaim,
            1 => ViolationKind::ForeignTokenBump,
            2 => ViolationKind::UnplannedAnchor,
            3 => ViolationKind::FenceRejected,
            4 => ViolationKind::RegistrationAfterBootstrap,
            _ => return Err(()),
        },
        identity: r.opt(|r| dec_identity(r))?,
        detail: r.s()?,
        recorded_at_virtual_ms: r.i64()?,
    })
}
pub fn enc_bootstrap_recording(w: &mut W, v: &BootstrapRecording) {
    w.s(&v.registration_id);
    w.u8(match v.outcome {
        BootstrapOutcome::Ready => 0,
        BootstrapOutcome::Degraded => 1,
        BootstrapOutcome::Blocked => 2,
        BootstrapOutcome::DroppedStale => 3,
        BootstrapOutcome::DroppedMismatch => 4,
        BootstrapOutcome::Failed => 5,
    });
    w.opt(&v.evidence_seq, |w, x| w.u64(*x));
    w.b(v.recorded_cancelled);
}
pub fn dec_bootstrap_recording(r: &mut R) -> Result<BootstrapRecording, ()> {
    Ok(BootstrapRecording {
        registration_id: r.s()?,
        outcome: match r.u8()? {
            0 => BootstrapOutcome::Ready,
            1 => BootstrapOutcome::Degraded,
            2 => BootstrapOutcome::Blocked,
            3 => BootstrapOutcome::DroppedStale,
            4 => BootstrapOutcome::DroppedMismatch,
            5 => BootstrapOutcome::Failed,
            _ => return Err(()),
        },
        evidence_seq: r.opt(|r| r.u64())?,
        recorded_cancelled: r.b()?,
    })
}
pub fn enc_token_sample(w: &mut W, v: &TokenSample) {
    enc_identity(w, &v.identity);
    w.u64(v.token);
    w.i64(v.sampled_at_virtual_ms);
}
pub fn dec_token_sample(r: &mut R) -> Result<TokenSample, ()> {
    Ok(TokenSample {
        identity: dec_identity(r)?,
        token: r.u64()?,
        sampled_at_virtual_ms: r.i64()?,
    })
}
