use super::*;
use std::collections::HashMap;
use std::sync::Barrier;

#[derive(Default)]
struct MemState {
    works: Vec<WorkRecord>,
    attempts: Vec<AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

#[derive(Clone, Default)]
struct MemStore {
    state: Arc<Mutex<MemState>>,
}

struct MemTx {
    works: Vec<WorkRecord>,
    attempts: Vec<AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

impl LifecycleTx for MemTx {
    fn works(&self) -> Vec<WorkRecord> {
        self.works.clone()
    }
    fn attempts(&self) -> Vec<AttemptRecord> {
        self.attempts.clone()
    }
    fn insert_work(&mut self, record: &WorkRecord) -> Result<(), ()> {
        if self.works.iter().any(|w| w.work_id == record.work_id) {
            return Err(());
        }
        if let Some(key) = &record.source_event {
            if self
                .works
                .iter()
                .any(|w| w.source_event.as_ref() == Some(key))
            {
                return Err(());
            }
        }
        self.works.push(record.clone());
        Ok(())
    }
    fn replace_work(&mut self, record: &WorkRecord, expected: u64) -> Result<(), ()> {
        let slot = self
            .works
            .iter_mut()
            .find(|w| w.work_id == record.work_id)
            .ok_or(())?;
        if slot.declaration_generation != expected {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn insert_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        if self
            .attempts
            .iter()
            .any(|a| a.attempt_id == record.attempt_id)
        {
            return Err(());
        }
        self.attempts.push(record.clone());
        Ok(())
    }
    fn replace_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        let slot = self
            .attempts
            .iter_mut()
            .find(|a| a.attempt_id == record.attempt_id)
            .ok_or(())?;
        if slot.outcome.is_some() {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn validity_generation(&self, scope: &str) -> u64 {
        self.generations.get(scope).copied().unwrap_or(0)
    }
    fn set_validity_generation(&mut self, scope: &str, generation: u64) {
        self.generations.insert(scope.to_string(), generation);
    }
    fn scope_lifecycle(&self, scope: &str) -> ScopeLifecycle {
        self.scopes
            .get(scope)
            .copied()
            .unwrap_or(ScopeLifecycle::Active)
    }
    fn set_scope_lifecycle(&mut self, scope: &str, state: ScopeLifecycle) {
        self.scopes.insert(scope.to_string(), state);
    }
    fn data_revision(&self) -> u64 {
        self.generations.get("__data__").copied().unwrap_or(0)
    }
    fn set_data_revision(&mut self, revision: u64) {
        self.generations.insert("__data__".to_string(), revision);
    }
    fn scope_deadline(&self, scope: &str) -> Option<i64> {
        self.deadlines.get(scope).copied()
    }
    fn set_scope_deadline(&mut self, scope: &str, deadline: Option<i64>) {
        match deadline {
            Some(d) => {
                self.deadlines.insert(scope.to_string(), d);
            }
            None => {
                self.deadlines.remove(scope);
            }
        }
    }
    fn scope_fallback(&self, scope: &str) -> Option<ClosurePolicy> {
        self.fallbacks.get(scope).copied()
    }
    fn set_scope_fallback(&mut self, scope: &str, fallback: Option<ClosurePolicy>) {
        match fallback {
            Some(f) => {
                self.fallbacks.insert(scope.to_string(), f);
            }
            None => {
                self.fallbacks.remove(scope);
            }
        }
    }
}

impl LifecycleStore for MemStore {
    type Tx = MemTx;
    fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>,
    {
        let mut st = lock(&self.state);
        let mut tx = MemTx {
            works: st.works.clone(),
            attempts: st.attempts.clone(),
            generations: st.generations.clone(),
            scopes: st.scopes.clone(),
            deadlines: st.deadlines.clone(),
            fallbacks: st.fallbacks.clone(),
        };
        let out = f(&mut tx)?;
        st.works = tx.works;
        st.attempts = tx.attempts;
        st.generations = tx.generations;
        st.scopes = tx.scopes;
        st.deadlines = tx.deadlines;
        st.fallbacks = tx.fallbacks;
        Ok(out)
    }
}

fn definition(id: &str, durability: Durability) -> WorkDefinition {
    WorkDefinition {
        definition_id: id.to_string(),
        version: 1,
        durability,
        dependencies: vec![],
        on_attempt_failed: FailureAction::StayWaiting,
        require_completion_evidence: false,
        delegated_module: None,
        recovery_by_module: false,
        started_reclaim: None,
        on_dependency_failed: DependencyFailure::Block,
        version_mismatch: VersionMismatchPolicy::RequireIntervention,
        dependency_mode: DependencyMode::All,
        max_concurrent_attempts: None,
        periodic: None,
        data_mode: DataMode::Latest,
        uncertain_outcome: UncertainOutcomePolicy::SafeRetry,
        retry_delay_ms: 0,
        serialization_authority: Some("test-authority".to_string()),
    }
}

fn coordinator() -> Arc<LifecycleCoordinator<MemStore>> {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    c.register_definition(definition("task", Durability::DurableObligation));
    c
}

fn register(
    c: &LifecycleCoordinator<MemStore>,
    work: &str,
    source: Option<SourceEventKey>,
) -> Registration {
    c.register_work("task", work, source, "payload", None, "local", None)
        .expect("register")
}

#[test]
fn duplicate_source_event_returns_existing_obligation() {
    let c = coordinator();
    let key = SourceEventKey::new("inbox", "evt-1");
    let first = register(&c, "w1", Some(key.clone()));
    assert!(first.created);
    // Redelivery (even with a different proposed work id) resolves
    // to the existing obligation — exactly one obligation exists.
    let second = register(&c, "w1-retry", Some(key));
    assert!(!second.created);
    assert_eq!(second.work_id, "w1");
}

#[test]
fn same_event_id_from_different_sources_does_not_collide() {
    let c = coordinator();
    let a = register(&c, "wa", Some(SourceEventKey::new("source-a", "evt-1")));
    let b = register(&c, "wb", Some(SourceEventKey::new("source-b", "evt-1")));
    assert!(a.created && b.created);
    assert_ne!(a.work_id, b.work_id);
}

#[test]
fn dependencies_gate_eligibility() {
    let store = Arc::new(MemStore::default());
    let c = Arc::new(LifecycleCoordinator::new(store));
    let mut dep_def = definition("task", Durability::DurableObligation);
    dep_def.dependencies = vec!["prereq".to_string()];
    c.register_definition(dep_def);
    register(&c, "w1", None);
    assert!(
        !c.evaluate("w1").unwrap(),
        "missing dependency record blocks"
    );
    assert_eq!(
        c.claim_attempt("w1", "e1", "a1", 1000),
        Err(LifecycleError::NotEligible(Some(WaitingReason::Dependency)))
    );
}

#[test]
fn concurrent_claims_exactly_one_winner() {
    let c = coordinator();
    register(&c, "w1", None);
    let start = Arc::new(Barrier::new(3));
    let results: Vec<Result<AttemptRecord, LifecycleError>> = std::thread::scope(|s| {
        let mut hs = Vec::new();
        for i in 0..2 {
            let c2 = c.clone();
            let start2 = start.clone();
            hs.push(s.spawn(move || {
                start2.wait();
                c2.claim_attempt("w1", &format!("exec-{i}"), &format!("att-{i}"), 10_000)
            }));
        }
        start.wait();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
}

#[test]
fn attempt_outcome_is_immutable_and_stale_executor_fenced() {
    let c = coordinator();
    register(&c, "w1", None);
    let a1 = c.claim_attempt("w1", "exec-a", "att-1", 100).unwrap();
    // Lease expires: attempt interrupted exactly once, ownership moves.
    assert_eq!(c.expire_claims(200).unwrap(), 1);
    let interrupted = c.attempt_full("att-1").unwrap().unwrap();
    assert_eq!(interrupted.outcome, Some(AttemptOutcome::Interrupted));
    // Old executor can no longer record an outcome.
    assert_eq!(
        c.finish_attempt(
            "att-1",
            "exec-a",
            a1.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::OutcomeAlreadyRecorded)
    );
    // Uncertain-outcome wait blocks claims until recovery reconciles.
    assert_eq!(
        c.claim_attempt("w1", "exec-b", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(
            WaitingReason::UncertainOutcome
        )))
    );
    c.recover().unwrap();
    // New claim under new generation can finish; second finish rejected.
    let a2 = c.claim_attempt("w1", "exec-b", "att-2", 10_000).unwrap();
    assert!(a2.ownership_generation > a1.ownership_generation);
    assert_eq!(
        c.finish_attempt(
            "att-2",
            "exec-a",
            a2.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::StaleExecutor)
    );
    let done = c
        .finish_attempt(
            "att-2",
            "exec-b",
            a2.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
    assert_eq!(done.state, WorkState::ResolvedCompleted);
    assert_eq!(
        c.finish_attempt(
            "att-2",
            "exec-b",
            a2.ownership_generation,
            AttemptOutcome::Failed,
            false
        ),
        Err(LifecycleError::OutcomeAlreadyRecorded)
    );
    assert_eq!(
        c.attempt_full("att-2").unwrap().unwrap().outcome,
        Some(AttemptOutcome::Succeeded)
    );
}

#[test]
fn failed_attempt_does_not_fail_work_under_stay_waiting() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    let w = c
        .finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Failed,
            false,
        )
        .unwrap();
    assert_eq!(
        w.state,
        WorkState::Waiting,
        "attempt failure != work failure"
    );
    assert_eq!(w.waiting_reason, Some(WaitingReason::RetryDelay));
}

#[test]
fn success_without_required_evidence_does_not_resolve() {
    let store = Arc::new(MemStore::default());
    let c = Arc::new(LifecycleCoordinator::new(store));
    let mut def = definition("task", Durability::DurableObligation);
    def.require_completion_evidence = true;
    c.register_definition(def);
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    let w = c
        .finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            false,
        )
        .unwrap();
    assert_eq!(w.state, WorkState::Waiting);
    assert_eq!(w.waiting_reason, Some(WaitingReason::UncertainOutcome));
}

#[test]
fn cancellation_acknowledged_is_not_termination_and_success_after_request_possible() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.mark_running("att-1", "e1", a.ownership_generation)
        .unwrap();
    c.request_cancellation("att-1", "e1", a.ownership_generation)
        .unwrap();
    let ack = c
        .acknowledge_cancellation("att-1", "e1", a.ownership_generation)
        .unwrap();
    assert_eq!(ack.state, AttemptState::CancellationAcknowledged);
    assert_eq!(ack.outcome, None, "acknowledgement is not termination");
    let w = c
        .finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
    assert_eq!(w.state, WorkState::ResolvedCompleted);
}

#[test]
fn recovery_after_restart_dispositions_interrupted_attempts() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c1.register_definition(definition("task", Durability::DurableObligation));
    register(&c1, "w1", None);
    c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    drop(c1);
    // Fresh coordinator over the same store (process restart).
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    c2.register_definition(definition("task", Durability::DurableObligation));
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Resume)]
    );
    let att = c2.attempt_full("att-1").unwrap().unwrap();
    assert_eq!(
        att.outcome,
        Some(AttemptOutcome::Interrupted),
        "interrupted attempt recorded once"
    );
    // Idempotent: second pass makes no new transition.
    let again = c2.recover().unwrap();
    assert_eq!(again, vec![("w1".to_string(), RecoveryDecision::Resume)]);
    assert_eq!(
        c2.attempt_full("att-1").unwrap().unwrap().outcome,
        Some(AttemptOutcome::Interrupted)
    );
}

#[test]
fn recovery_requires_intervention_for_unknown_definition_version() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c1.register_definition(definition("task", Durability::DurableObligation));
    register(&c1, "w1", None);
    drop(c1);
    // New coordinator without the definition re-registered (upgrade
    // removed/changed it): must not silently reinterpret.
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::RequireIntervention)]
    );
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().state,
        WorkState::RequiresIntervention
    );
}

#[test]
fn supersede_generation_cas_admits_exactly_one_winner() {
    let c = coordinator();
    register(&c, "w1", None);
    let start = Arc::new(Barrier::new(3));
    let results: Vec<Result<WorkRecord, LifecycleError>> = std::thread::scope(|s| {
        let mut hs = Vec::new();
        for i in 0..2 {
            let c2 = c.clone();
            let start2 = start.clone();
            hs.push(s.spawn(move || {
                start2.wait();
                c2.supersede("w1", 0, &format!("payload-{i}"))
            }));
        }
        start.wait();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
}

#[test]
fn validity_generation_blocks_stale_results() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    c.register_definition(definition("task", Durability::DurableObligation));
    c.register_work(
        "task",
        "w1",
        None,
        "p",
        None,
        "local",
        Some("scope-a".to_string()),
    )
    .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.advance_validity_generation("scope-a").unwrap();
    assert_eq!(
        c.finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::StaleValidity)
    );
    assert_eq!(
        c.attempt_full("att-1").unwrap().unwrap().outcome,
        None,
        "stale-validity finish records nothing"
    );
}

struct FakeExecutor {
    state: Mutex<DelegationState>,
    claimed: Mutex<bool>,
}

impl DelegatedExecutor for FakeExecutor {
    fn worker_id(&self) -> &str {
        "fake-worker"
    }
    fn abandon(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
        Ok(true)
    }
    fn recover_claim(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
        Ok(false)
    }
    fn claimed_token(&self, _work: &WorkRecord) -> Option<String> {
        None
    }
    fn intent_policy(
        &self,
        _work: &WorkRecord,
    ) -> Result<crate::delivery::StartedReclaimPolicy, LifecycleError> {
        Ok(crate::delivery::StartedReclaimPolicy::RetainUncertain)
    }
    fn claim(&self, _work: &WorkRecord) -> Result<(), LifecycleError> {
        *lock(&self.claimed) = true;
        Ok(())
    }
    fn state(&self, _work: &WorkRecord) -> Result<DelegationState, LifecycleError> {
        Ok(*lock(&self.state))
    }
}

fn delegated_coordinator() -> Arc<LifecycleCoordinator<MemStore>> {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::DurableObligation);
    def.delegated_module = Some("delivery".to_string());
    def.recovery_by_module = true;
    c.register_definition(def);
    c
}

#[test]
fn delegated_work_module_outcome_binds_and_cannot_be_overridden() {
    let c = delegated_coordinator();
    register(&c, "w1", None);
    // Lifecycle claim path refuses delegated work outright.
    assert_eq!(
        c.claim_attempt("w1", "e1", "a1", 10_000),
        Err(LifecycleError::Delegated)
    );
    let exec = FakeExecutor {
        state: Mutex::new(DelegationState::InProgress),
        claimed: Mutex::new(false),
    };
    let claimed = c.claim_delegated("w1", &exec).unwrap();
    assert_eq!(claimed.state, WorkState::InProgress);
    assert!(*lock(&exec.claimed));
    // Module reports terminal failure: binds at obligation level.
    *lock(&exec.state) = DelegationState::TerminalFailed;
    let failed = c.sync_delegated("w1", &exec).unwrap();
    assert_eq!(failed.state, WorkState::ResolvedFailed);
    // Coordinator cannot override with a later "completed" report.
    *lock(&exec.state) = DelegationState::Completed;
    assert_eq!(
        c.sync_delegated("w1", &exec),
        Err(LifecycleError::DelegatedOutcomeConflict)
    );
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::ResolvedFailed
    );
    // Recovery skips module-recovered delegated work entirely.
    register(&c, "w2", None);
    let decisions = c.recover().unwrap();
    assert!(
        decisions.iter().all(|(id, _)| id != "w2"),
        "delegated work untouched by coordinator recovery: {decisions:?}"
    );
}

#[test]
fn scope_drain_blocks_new_claims_and_gates_close() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    c.register_work("task", "w2", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.begin_close("s1", ClosurePolicy::Drain).unwrap();
    assert_eq!(
        c.claim_attempt("w2", "e1", "att-2", 10_000),
        Err(LifecycleError::ScopeClosing)
    );
    assert_eq!(
        c.complete_close("s1"),
        Err(LifecycleError::InvalidTransition)
    );
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    // w2 still unresolved + owned by s1: close remains blocked.
    assert_eq!(
        c.complete_close("s1"),
        Err(LifecycleError::InvalidTransition)
    );
}

#[test]
fn scope_detach_unblocks_close_and_detached_work_continues() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.begin_close("s1", ClosurePolicy::Detach).unwrap();
    c.complete_close("s1")
        .expect("detached work does not block closure");
    // Detached work's attempt can still finish (validity untouched).
    let w = c
        .finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
    assert_eq!(w.state, WorkState::ResolvedCompleted);
    assert!(w.detached);
}

#[test]
fn scope_invalidate_blocks_finish_under_old_validity() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work(
        "task",
        "w1",
        None,
        "p",
        Some("s1".into()),
        "s1",
        Some("s1".into()),
    )
    .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.begin_close("s1", ClosurePolicy::Invalidate).unwrap();
    assert_eq!(
        c.finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::StaleValidity)
    );
}

#[test]
fn transfer_prepare_crash_keeps_transferor_accepted_linearizes() {
    let c = coordinator();
    c.register_work("task", "w1", None, "p", Some("a".into()), "a", None)
        .unwrap();
    let att = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    // Prepare then "crash" (recover before accept): transferor owns.
    c.prepare_transfer("w1", "b").unwrap();
    assert_eq!(c.recover_transfer("w1").unwrap(), "a");
    assert_eq!(c.work_full("w1").unwrap().unwrap().obligation_owner, "a");
    // Prepare + accept, crash before linearize call: recovery linearizes.
    c.prepare_transfer("w1", "b").unwrap();
    c.accept_transfer("w1", "b").unwrap();
    assert_eq!(c.recover_transfer("w1").unwrap(), "b");
    let w = c.work_full("w1").unwrap().unwrap();
    assert_eq!(w.obligation_owner, "b");
    assert!(w.transfer.is_none());
    // Old owner's executor is fenced by the ownership generation bump.
    assert_eq!(
        c.finish_attempt(
            "att-1",
            "e1",
            att.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::StaleExecutor)
    );
}

#[test]
fn scheduling_status_is_orthogonal_and_callbacks_correlate() {
    let c = coordinator();
    register(&c, "w1", None);
    assert!(c.evaluate("w1").unwrap());
    let req = c.request_scheduling("w1").unwrap();
    let w = c.work_full("w1").unwrap().unwrap();
    assert_eq!(w.scheduling_status, SchedulingStatus::Requested);
    assert_eq!(
        w.state,
        WorkState::Eligible,
        "scheduling does not change work state"
    );
    // Scheduler rejects: scheduling status changes, work does not fail.
    assert_eq!(
        c.record_scheduler_response("w1", &req, false).unwrap(),
        SchedulingStatus::Rejected
    );
    let w = c.work_full("w1").unwrap().unwrap();
    assert_eq!(
        w.state,
        WorkState::Eligible,
        "failed scheduling request must not fail work"
    );
    // Stale callback for a superseded request is ignored (typed).
    let req2 = c.request_scheduling("w1").unwrap();
    assert_ne!(req, req2);
    assert_eq!(
        c.record_scheduler_response("w1", &req, true),
        Err(LifecycleError::StaleGeneration)
    );
    assert_eq!(
        c.record_scheduler_response("w1", &req2, true).unwrap(),
        SchedulingStatus::Accepted
    );
}

#[test]
fn dependency_failure_policies() {
    let build = |policy: DependencyFailure| {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut dep_def = definition("dep", Durability::DurableObligation);
        dep_def.on_attempt_failed = FailureAction::FailWork;
        c.register_definition(dep_def);
        let mut def = definition("task", Durability::DurableObligation);
        def.dependencies = vec!["prereq".to_string()];
        def.on_dependency_failed = policy;
        c.register_definition(def);
        c.register_work("dep", "prereq", None, "p", None, "local", None)
            .unwrap();
        let a = c.claim_attempt("prereq", "e1", "att-p", 10_000).unwrap();
        c.finish_attempt(
            "att-p",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Failed,
            false,
        )
        .unwrap();
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
        c
    };
    // Block: stays Waiting.
    let c = build(DependencyFailure::Block);
    assert!(!c.evaluate("w1").unwrap());
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::Waiting
    );
    assert_eq!(
        c.dependency_status("w1").unwrap(),
        vec![("prereq".to_string(), DependencyOutcome::Failed)]
    );
    // FailWork: dependent resolves failed.
    let c = build(DependencyFailure::FailWork);
    assert!(!c.evaluate("w1").unwrap());
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::ResolvedFailed
    );
    // ContinueDegraded: eligible despite failed dependency.
    let c = build(DependencyFailure::ContinueDegraded);
    assert!(c.evaluate("w1").unwrap());
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::Eligible
    );
}

#[test]
fn version_migration_policies_in_recovery() {
    // MigrateToCurrent: stored version 1, current definition version 2 migrates.
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c1.register_definition(definition("task", Durability::DurableObligation));
    register(&c1, "w1", None);
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut ver2 = definition("task", Durability::DurableObligation);
    ver2.version = 2;
    ver2.version_mismatch = VersionMismatchPolicy::MigrateToCurrent;
    c2.register_definition(ver2);
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Resume)]
    );
    assert_eq!(c2.work_full("w1").unwrap().unwrap().definition_version, 2);

    // SupersedeSelf: stored version 1 superseded by version 2 definition.
    let store2 = Arc::new(MemStore::default());
    let c3 = Arc::new(LifecycleCoordinator::new(store2.clone()));
    c3.register_definition(definition("task", Durability::DurableObligation));
    register(&c3, "w1", None);
    drop(c3);
    let c4 = Arc::new(LifecycleCoordinator::new(store2));
    let mut ver2 = definition("task", Durability::DurableObligation);
    ver2.version = 2;
    ver2.version_mismatch = VersionMismatchPolicy::SupersedeSelf;
    c4.register_definition(ver2);
    let decisions = c4.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Supersede)]
    );
    assert_eq!(
        c4.work_full("w1").unwrap().unwrap().state,
        WorkState::ResolvedSuperseded
    );
}

#[test]
fn drain_deadline_applies_fallback_policy() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.mark_running("att-1", "e1", a.ownership_generation)
        .unwrap();
    c.begin_drain("s1", 100, ClosurePolicy::Cancel).unwrap();
    assert!(
        !c.enforce_drain_deadline("s1", 50).unwrap(),
        "before deadline: no-op"
    );
    assert_eq!(
        c.attempt_full("att-1").unwrap().unwrap().state,
        AttemptState::Running
    );
    assert!(
        c.enforce_drain_deadline("s1", 200).unwrap(),
        "after deadline: fallback applies"
    );
    assert_eq!(
        c.attempt_full("att-1").unwrap().unwrap().state,
        AttemptState::CancellationRequested
    );
}

// ---- real M4-backed delegation (milestone 6) ----

#[derive(Default)]
struct MemDeliveryState {
    records: Vec<StoredRecord>,
}

#[derive(Clone, Default)]
struct MemDeliveryStore {
    state: Arc<Mutex<MemDeliveryState>>,
}

struct MemDeliveryTx {
    records: Vec<StoredRecord>,
}

impl crate::delivery::DeliveryTx for MemDeliveryTx {
    fn records(&self) -> Vec<StoredRecord> {
        self.records.clone()
    }
    fn insert(&mut self, r: StoredRecord) -> Result<(), ()> {
        self.records.push(r);
        Ok(())
    }
    fn replace(&mut self, r: StoredRecord) -> Result<(), ()> {
        let slot = self
            .records
            .iter_mut()
            .find(|x| {
                x.intent.operation_id == r.intent.operation_id && x.intent.scope == r.intent.scope
            })
            .ok_or(())?;
        *slot = r;
        Ok(())
    }
    fn remove(&mut self, id: &str, scope: &RecordScope) -> Result<(), ()> {
        self.records
            .retain(|x| !(x.intent.operation_id == id && &x.intent.scope == scope));
        Ok(())
    }
}

impl crate::delivery::DeliveryStore for MemDeliveryStore {
    type Tx = MemDeliveryTx;
    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut st = lock(&self.state);
        let mut tx = MemDeliveryTx {
            records: st.records.clone(),
        };
        let out = f(&mut tx)?;
        st.records = tx.records;
        Ok(out)
    }
}

use crate::delivery::{
    DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, RecordScope, StoredRecord,
    TransportOutcome,
};

#[test]
fn delegated_delivery_module_outcome_binds_coordinator() {
    let coord = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    let dc = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 });
    for op in ["op-1", "op-2"] {
        dc.enqueue(DeliveryIntent {
            operation_id: op.to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        })
        .unwrap();
    }
    let exec = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        100,
        10_000,
    );
    // w1: real M4 claim + attempt Applied -> sync resolves completed.
    coord
        .register_work("task", "w1", None, "op-1", None, "local", None)
        .unwrap();
    assert_eq!(
        coord.claim_attempt("w1", "e", "a", 10_000),
        Err(LifecycleError::Delegated)
    );
    coord.claim_delegated("w1", &exec).unwrap();
    exec.attempt("w1", 100, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(
        coord.sync_delegated("w1", &exec).unwrap().state,
        WorkState::ResolvedCompleted
    );

    // w2: M4 terminal failure binds; coordinator cannot override.
    coord
        .register_work("task", "w2", None, "op-2", None, "local", None)
        .unwrap();
    coord.claim_delegated("w2", &exec).unwrap();
    exec.attempt("w2", 100, |_| TransportOutcome::Terminal {
        code: "invalid",
    })
    .unwrap();
    assert_eq!(
        coord.sync_delegated("w2", &exec).unwrap().state,
        WorkState::ResolvedFailed
    );
    // Even if the module record were later flipped to completed,
    // the coordinator refuses to rewrite the bound outcome.
    {
        let mut st = lock(&store_d.state);
        for r in st.records.iter_mut() {
            if r.intent.operation_id == "op-2" {
                r.completed = true;
                r.terminal = None;
                r.user_actionable_code = None;
            }
        }
    }
    assert_eq!(
        coord.sync_delegated("w2", &exec),
        Err(LifecycleError::DelegatedOutcomeConflict)
    );
    assert_eq!(
        coord.work_full("w2").unwrap().unwrap().state,
        WorkState::ResolvedFailed
    );
}

#[test]
fn any_dependency_mode_proceeds_on_first_satisfied() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut dep_def = definition("dep", Durability::DurableObligation);
    c.register_definition(dep_def.clone());
    let mut def = definition("task", Durability::DurableObligation);
    def.dependencies = vec!["d1".to_string(), "d2".to_string()];
    def.dependency_mode = DependencyMode::Any;
    c.register_definition(def);
    dep_def.definition_id = "dep".to_string();
    c.register_work("dep", "d1", None, "p", None, "local", None)
        .unwrap();
    c.register_work("dep", "d2", None, "p", None, "local", None)
        .unwrap();
    register(&c, "w1", None);
    assert!(!c.evaluate("w1").unwrap(), "nothing satisfied yet");
    let a = c.claim_attempt("d1", "e1", "att-d1", 10_000).unwrap();
    c.finish_attempt(
        "att-d1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert!(
        c.evaluate("w1").unwrap(),
        "one satisfied dependency suffices under ANY"
    );
    assert_eq!(
        c.dependency_status("w1").unwrap(),
        vec![
            ("d1".to_string(), DependencyOutcome::Satisfied),
            ("d2".to_string(), DependencyOutcome::Pending),
        ]
    );
}

#[test]
fn concurrency_limit_per_definition_blocks_excess_claims() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::DurableObligation);
    def.max_concurrent_attempts = Some(1);
    c.register_definition(def);
    register(&c, "w1", None);
    register(&c, "w2", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    assert_eq!(
        c.claim_attempt("w2", "e1", "att-2", 10_000),
        Err(LifecycleError::ClaimConflict)
    );
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert!(
        c.claim_attempt("w2", "e1", "att-2", 10_000).is_ok(),
        "slot frees after finish"
    );
}

#[test]
fn scheduling_expiry_is_orthogonal() {
    let c = coordinator();
    register(&c, "w1", None);
    assert!(c.evaluate("w1").unwrap());
    let req = c.request_scheduling("w1").unwrap();
    assert_eq!(
        c.expire_scheduling("w1", &req).unwrap(),
        SchedulingStatus::Expired
    );
    let w = c.work_full("w1").unwrap().unwrap();
    assert_eq!(
        w.state,
        WorkState::Eligible,
        "expiry never changes work state"
    );
    assert_eq!(
        c.expire_scheduling("w1", "bogus"),
        Err(LifecycleError::StaleGeneration)
    );
}

#[test]
fn scope_cancel_requests_cancellation_on_running_attempts() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.mark_running("att-1", "e1", a.ownership_generation)
        .unwrap();
    c.begin_close("s1", ClosurePolicy::Cancel).unwrap();
    assert_eq!(
        c.attempt_full("att-1").unwrap().unwrap().state,
        AttemptState::CancellationRequested
    );
}

fn periodic_coordinator(missed: MissedOccurrencePolicy) -> Arc<LifecycleCoordinator<MemStore>> {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::Persisted);
    def.periodic = Some(PeriodicSpec {
        interval_ms: 100,
        missed,
    });
    c.register_definition(def);
    c
}

#[test]
fn periodic_skip_materializes_latest_only_once() {
    let c = periodic_coordinator(MissedOccurrencePolicy::Skip);
    c.register_periodic("task", "series", 1000).unwrap();
    assert_eq!(
        c.materialize_periodic("series", 1250).unwrap(),
        vec!["series@1200"]
    );
    assert!(
        c.materialize_periodic("series", 1250).unwrap().is_empty(),
        "idempotent"
    );
    assert_eq!(
        c.materialize_periodic("series", 1350).unwrap(),
        vec!["series@1300"]
    );
    // Anchor itself is never claimable; occurrences are.
    assert_eq!(
        c.claim_attempt("series", "e1", "att-s", 10_000),
        Err(LifecycleError::InvalidTransition)
    );
    assert!(
        c.claim_attempt("series@1200", "e1", "att-o", 10_000)
            .is_ok()
    );
}

#[test]
fn periodic_run_once_and_catch_up_all() {
    let c = periodic_coordinator(MissedOccurrencePolicy::RunOnce);
    c.register_periodic("task", "s", 1000).unwrap();
    assert_eq!(c.materialize_periodic("s", 1250).unwrap(), vec!["s@1000"]);
    assert_eq!(
        c.materialize_periodic("s", 1250).unwrap(),
        vec!["s@1100"],
        "next outstanding only"
    );
    let c = periodic_coordinator(MissedOccurrencePolicy::CatchUpAll);
    c.register_periodic("task", "s", 1000).unwrap();
    assert_eq!(
        c.materialize_periodic("s", 1250).unwrap(),
        vec!["s@1000", "s@1100", "s@1200"]
    );
    assert!(c.materialize_periodic("s", 1250).unwrap().is_empty());
}

#[test]
fn periodic_coalesce_counts_missed_in_payload() {
    let c = periodic_coordinator(MissedOccurrencePolicy::Coalesce);
    c.register_periodic("task", "s", 1000).unwrap();
    let made = c.materialize_periodic("s", 1250).unwrap();
    assert_eq!(made, vec!["s@1200"]);
    assert_eq!(
        c.work_full("s@1200").unwrap().unwrap().payload_ref,
        "s@1200#coalesced3"
    );
}

#[test]
fn threshold_dependencies_require_declared_count() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut dep_def = definition("dep", Durability::DurableObligation);
    dep_def.on_attempt_failed = FailureAction::FailWork;
    c.register_definition(dep_def);
    let mut def = definition("task", Durability::DurableObligation);
    def.dependencies = vec!["d1".to_string(), "d2".to_string(), "d3".to_string()];
    def.dependency_mode = DependencyMode::Threshold(2);
    c.register_definition(def);
    for d in ["d1", "d2", "d3"] {
        c.register_work("dep", d, None, "p", None, "local", None)
            .unwrap();
    }
    register(&c, "w1", None);
    assert!(!c.evaluate("w1").unwrap(), "0 of 3 satisfied");
    for (i, d) in ["d1", "d2"].iter().enumerate() {
        let a = c
            .claim_attempt(d, "e1", &format!("att-{d}"), 10_000)
            .unwrap();
        c.finish_attempt(
            &format!("att-{d}"),
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
        let _ = i;
    }
    assert!(
        c.evaluate("w1").unwrap(),
        "2 of 3 satisfies Threshold(2) even with d3 pending"
    );
}

#[test]
fn all_mode_mixed_satisfied_and_failed_does_not_proceed() {
    // Regression: ALL with one satisfied + one terminally failed
    // dependency must engage the failure policy, not proceed.
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut dep_def = definition("dep", Durability::DurableObligation);
    dep_def.on_attempt_failed = FailureAction::FailWork;
    c.register_definition(dep_def);
    let mut def = definition("task", Durability::DurableObligation);
    def.dependencies = vec!["d1".to_string(), "d2".to_string()];
    def.on_dependency_failed = DependencyFailure::FailWork;
    c.register_definition(def);
    c.register_work("dep", "d1", None, "p", None, "local", None)
        .unwrap();
    c.register_work("dep", "d2", None, "p", None, "local", None)
        .unwrap();
    let a = c.claim_attempt("d1", "e1", "att-d1", 10_000).unwrap();
    c.finish_attempt(
        "att-d1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    let a = c.claim_attempt("d2", "e1", "att-d2", 10_000).unwrap();
    c.finish_attempt(
        "att-d2",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Failed,
        false,
    )
    .unwrap();
    register(&c, "w1", None);
    assert!(!c.evaluate("w1").unwrap());
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::ResolvedFailed,
        "ALL shortfall engages FailWork policy even with one dependency satisfied"
    );
}

// ---- audit regression probes (B1/B2/B3, M1-M3) ----

#[test]
fn b1_terminal_work_cannot_be_reclaimed_or_superseded() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert_eq!(
        c.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::InvalidTransition)
    );
    assert_eq!(
        c.supersede("w1", 0, "p2"),
        Err(LifecycleError::InvalidTransition)
    );
}

#[test]
fn b2_finish_with_unregistered_definition_fails_closed() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut def = definition("task", Durability::DurableObligation);
    def.require_completion_evidence = true;
    def.on_attempt_failed = FailureAction::FailWork;
    c1.register_definition(def);
    register(&c1, "w1", None);
    let a = c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    assert_eq!(
        c2.finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            false
        ),
        Err(LifecycleError::UnknownDefinition)
    );
    assert_eq!(
        c2.attempt_full("att-1").unwrap().unwrap().outcome,
        None,
        "nothing recorded under fabricated supervision"
    );
}

#[test]
fn b3_recover_never_interrupts_own_live_attempts() {
    let c = coordinator();
    register(&c, "w1", None);
    c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    let decisions = c.recover().unwrap();
    assert!(
        decisions.iter().all(|(id, _)| id != "w1"),
        "own live attempt untouched: {decisions:?}"
    );
    let att = c.attempt_full("att-1").unwrap().unwrap();
    assert_eq!(att.state, AttemptState::Claimed);
    assert_eq!(att.outcome, None);
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::InProgress
    );
}

#[test]
fn m1_evaluate_is_noop_in_progress_and_checks_validity() {
    let c = coordinator();
    c.register_work("task", "w1", None, "p", None, "local", Some("s1".into()))
        .unwrap();
    c.advance_validity_generation("s1").unwrap();
    assert_eq!(c.evaluate("w1"), Err(LifecycleError::StaleValidity));
    // Fresh work under current generation: InProgress evaluate is a no-op.
    let c2 = coordinator();
    register(&c2, "w1", None);
    c2.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    assert_eq!(c2.evaluate("w1"), Ok(false));
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().state,
        WorkState::InProgress
    );
}

#[test]
fn m2_cancel_policy_covers_claimed_attempts_and_retry_gate() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::DurableObligation);
    def.retry_delay_ms = 500;
    c.register_definition(def);
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.begin_close("s1", ClosurePolicy::Cancel).unwrap();
    assert_eq!(
        c.attempt_full("att-1").unwrap().unwrap().state,
        AttemptState::CancellationRequested,
        "Claimed (not just Running) attempts are cancelled"
    );
    c.finish_attempt_at(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Failed,
        false,
        1000,
    )
    .unwrap();
    c.open_scope("s1").unwrap();
    // Retry gate: claimable only after promotion at/after retry time.
    assert_eq!(
        c.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)))
    );
    assert_eq!(c.promote_retry_due(1200).unwrap(), 0);
    assert_eq!(c.promote_retry_due(1600).unwrap(), 1);
    assert!(c.claim_attempt("w1", "e1", "att-2", 10_000).is_ok());
}

#[test]
fn m3_prepared_transfer_blocks_close_and_open_reopens_with_new_generation() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    c.prepare_transfer("w1", "s2").unwrap();
    assert_eq!(
        c.complete_close("s1"),
        Err(LifecycleError::InvalidTransition),
        "Prepared transfer: transferor still authoritative, blocks close"
    );
    assert_eq!(c.scope_state("s1").unwrap(), ScopeLifecycle::Active);
}

#[test]
fn uncertain_outcome_intervention_policy_in_recovery() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut def = definition("task", Durability::DurableObligation);
    def.uncertain_outcome = UncertainOutcomePolicy::RequireIntervention;
    c1.register_definition(def.clone());
    register(&c1, "w1", None);
    c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    c2.register_definition(def);
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::RequireIntervention)]
    );
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().state,
        WorkState::RequiresIntervention
    );
    assert_eq!(
        c2.attempt_full("att-1").unwrap().unwrap().outcome,
        Some(AttemptOutcome::Interrupted)
    );
}

#[test]
fn threshold_zero_is_not_vacuously_eligible() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::DurableObligation);
    def.dependencies = vec!["d1".to_string()];
    def.dependency_mode = DependencyMode::Threshold(0);
    c.register_definition(def);
    register(&c, "w1", None);
    assert!(
        !c.evaluate("w1").unwrap(),
        "Threshold(0) clamped: pending dep still blocks"
    );
}

#[test]
fn migration_copies_current_definition_fields() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c1.register_definition(definition("task", Durability::DurableObligation));
    register(&c1, "w1", None);
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    let mut ver2 = definition("task", Durability::DurableObligation);
    ver2.version = 2;
    ver2.dependencies = vec!["prereq".to_string()];
    ver2.version_mismatch = VersionMismatchPolicy::MigrateToCurrent;
    c2.register_definition(ver2);
    let decisions = c2.recover().unwrap();
    let w = c2.work_full("w1").unwrap().unwrap();
    assert_eq!(w.definition_version, 2);
    assert_eq!(
        w.dependencies,
        vec!["prereq".to_string()],
        "migration copies updated dependencies, not stale leftovers"
    );
    assert_eq!(
        decisions,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::Dependency))
        )]
    );
}

#[test]
fn direct_linearize_transfer_path() {
    let c = coordinator();
    register(&c, "w1", None);
    c.prepare_transfer("w1", "b").unwrap();
    c.accept_transfer("w1", "b").unwrap();
    let w = c.linearize_transfer("w1").unwrap();
    assert_eq!(w.obligation_owner, "b");
    assert!(w.transfer.is_none());
}

#[test]
fn audit_q1_evaluate_preserves_retry_and_uncertain_waits() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Failed,
        false,
    )
    .unwrap();
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().waiting_reason,
        Some(WaitingReason::RetryDelay)
    );
    assert_eq!(
        c.evaluate("w1"),
        Ok(false),
        "evaluate must not clear RetryDelay"
    );
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::Waiting
    );
    assert_eq!(
        c.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)))
    );
    // Promote then claim succeeds.
    assert_eq!(c.promote_retry_due(0).unwrap(), 1);
    assert!(c.claim_attempt("w1", "e1", "att-2", 10_000).is_ok());
}

#[test]
fn audit_q2_wait_for_evidence_persists_across_recover_passes() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut def = definition("task", Durability::DurableObligation);
    def.uncertain_outcome = UncertainOutcomePolicy::WaitForEvidence;
    c1.register_definition(def.clone());
    register(&c1, "w1", None);
    c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    c2.register_definition(def);
    let d1 = c2.recover().unwrap();
    assert_eq!(
        d1,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome))
        )]
    );
    let d2 = c2.recover().unwrap();
    assert_eq!(
        d2,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome))
        )],
        "second pass must not blind-resume"
    );
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().state,
        WorkState::Waiting
    );
    assert_eq!(
        c2.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(
            WaitingReason::UncertainOutcome
        )))
    );
}

#[test]
fn audit_q5_detached_work_claimable_after_scope_close() {
    let c = coordinator();
    c.open_scope("s1").unwrap();
    c.register_work("task", "w1", None, "p", Some("s1".into()), "s1", None)
        .unwrap();
    c.begin_close("s1", ClosurePolicy::Detach).unwrap();
    c.complete_close("s1").unwrap();
    assert_eq!(c.scope_state("s1").unwrap(), ScopeLifecycle::Closed);
    assert!(
        c.claim_attempt("w1", "e1", "att-1", 10_000).is_ok(),
        "detached work remains claimable under its obligation owner"
    );
}

#[test]
fn audit_q6b_second_delegated_claim_rejected() {
    let c = delegated_coordinator();
    register(&c, "w1", None);
    let exec = FakeExecutor {
        state: Mutex::new(DelegationState::Pending),
        claimed: Mutex::new(false),
    };
    c.claim_delegated("w1", &exec).unwrap();
    assert_eq!(
        c.claim_delegated("w1", &exec),
        Err(LifecycleError::ClaimConflict)
    );
}

#[test]
fn runtime_suspension_interrupts_own_attempts_and_resume_recovers() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.runtime_started();
    c.runtime_suspended();
    assert_eq!(c.runtime_state(), RuntimeState::Suspended);
    let att = c.attempt_full("att-1").unwrap().unwrap();
    assert_eq!(att.outcome, Some(AttemptOutcome::Interrupted));
    // Old executor fenced by ownership generation bump at suspension.
    assert_eq!(
        c.finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::OutcomeAlreadyRecorded)
    );
    c.runtime_resumed();
    let decisions = c.recover().unwrap();
    // SafeRetry (helper definition): uncertain wait resolves to Resume.
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Resume)]
    );
}

// ---- delta-audit-2 regression probes (R1/R2/R4/R6/R9) ----

#[test]
fn r1_recover_preserves_retry_delay() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Failed,
        false,
    )
    .unwrap();
    let decisions = c.recover().unwrap();
    assert_eq!(
        decisions,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::RetryDelay))
        )]
    );
    assert_eq!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::Waiting
    );
    assert_eq!(
        c.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)))
    );
}

#[test]
fn r2_migration_preserves_preexisting_uncertain_wait() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut def = definition("task", Durability::DurableObligation);
    def.uncertain_outcome = UncertainOutcomePolicy::WaitForEvidence;
    c1.register_definition(def.clone());
    register(&c1, "w1", None);
    c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c2.register_definition(def.clone());
    assert_eq!(
        c2.recover().unwrap(),
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome))
        )]
    );
    drop(c2);
    // version-2 migration must not blind-resume the pre-existing wait.
    let c3 = Arc::new(LifecycleCoordinator::new(store));
    let mut ver2 = def;
    ver2.version = 2;
    ver2.version_mismatch = VersionMismatchPolicy::MigrateToCurrent;
    c3.register_definition(ver2);
    let decisions = c3.recover().unwrap();
    assert_eq!(
        decisions,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome))
        )],
        "migration must not clear pre-existing UncertainOutcome"
    );
    assert_eq!(
        c3.work_full("w1").unwrap().unwrap().state,
        WorkState::Waiting
    );
}

#[test]
fn r4_expire_and_ephemeral_recover_never_resurrect_terminal_work() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    c1.register_definition(definition("task", Durability::Ephemeral));
    c1.register_work("task", "w1", None, "p", None, "local", None)
        .unwrap();
    c1.claim_attempt("w1", "e1", "att-1", 100).unwrap();
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    c2.register_definition(definition("task", Durability::Ephemeral));
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Invalidate)]
    );
    let att = c2.attempt_full("att-1").unwrap().unwrap();
    assert_eq!(
        att.outcome,
        Some(AttemptOutcome::Interrupted),
        "orphan attempt dispositioned with ephemeral cancel"
    );
    // Lease expiry afterwards must not resurrect cancelled work.
    assert_eq!(c2.expire_claims(10_000).unwrap(), 0);
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().state,
        WorkState::ResolvedCancelled
    );
}

#[test]
fn r6_anchor_cancel_and_terminal_transfer_rejected() {
    let c = periodic_coordinator(MissedOccurrencePolicy::Skip);
    c.register_periodic("task", "series", 1000).unwrap();
    assert_eq!(
        c.cancel_work("series"),
        Err(LifecycleError::InvalidTransition)
    );
    let made = c.materialize_periodic("series", 1500).unwrap();
    assert_eq!(
        made,
        vec!["series@1500"],
        "anchor still materializes (not cancelled)"
    );
    let a = c
        .claim_attempt("series@1500", "e1", "att-1", 10_000)
        .unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert_eq!(
        c.prepare_transfer("series@1500", "b"),
        Err(LifecycleError::InvalidTransition)
    );
}

#[test]
fn r9_supersede_preserves_retry_wait() {
    let c = coordinator();
    register(&c, "w1", None);
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Failed,
        false,
    )
    .unwrap();
    let w = c.work_full("w1").unwrap().unwrap();
    let sup = c.supersede("w1", w.declaration_generation, "p2").unwrap();
    assert_eq!(
        sup.state,
        WorkState::Waiting,
        "supersede preserves the wait"
    );
    assert_eq!(sup.waiting_reason, Some(WaitingReason::RetryDelay));
    assert_eq!(
        c.claim_attempt("w1", "e1", "att-2", 10_000),
        Err(LifecycleError::NotEligible(Some(WaitingReason::RetryDelay)))
    );
}

struct AnchorizeOnClaim {
    coord: Arc<LifecycleCoordinator<MemStore>>,
}

impl DelegatedExecutor for AnchorizeOnClaim {
    fn worker_id(&self) -> &str {
        "anchorize-worker"
    }
    fn abandon(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
        Ok(true)
    }
    fn recover_claim(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
        Ok(false)
    }
    fn claimed_token(&self, _work: &WorkRecord) -> Option<String> {
        None
    }
    fn intent_policy(
        &self,
        _work: &WorkRecord,
    ) -> Result<crate::delivery::StartedReclaimPolicy, LifecycleError> {
        Ok(crate::delivery::StartedReclaimPolicy::RetainUncertain)
    }
    fn claim(&self, work: &WorkRecord) -> Result<(), LifecycleError> {
        // Side effect mid-claim: work becomes a periodic anchor.
        self.coord
            .register_periodic_scoped("task", &work.work_id, 1000, None, "local", None)?;
        Ok(())
    }
    fn state(&self, _work: &WorkRecord) -> Result<DelegationState, LifecycleError> {
        Ok(DelegationState::Pending)
    }
}

#[test]
fn s1_anchorized_during_delegated_claim_rejected_in_final_tx() {
    let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
    let mut def = definition("task", Durability::DurableObligation);
    def.delegated_module = Some("delivery".to_string());
    def.recovery_by_module = true;
    def.periodic = Some(PeriodicSpec {
        interval_ms: 100,
        missed: MissedOccurrencePolicy::Skip,
    });
    c.register_definition(def);
    register(&c, "w1", None);
    let exec = AnchorizeOnClaim { coord: c.clone() };
    assert_eq!(
        c.claim_delegated("w1", &exec),
        Err(LifecycleError::ClaimConflict)
    );
    let w = c.work_full("w1").unwrap().unwrap();
    assert_ne!(
        w.state,
        WorkState::InProgress,
        "anchor must not be force-committed InProgress"
    );
}

#[test]
fn s3_runtime_suspended_blocks_claim_evaluate_recover() {
    let c = delegated_coordinator();
    register(&c, "w1", None);
    c.runtime_started();
    c.runtime_suspended();
    assert_eq!(c.evaluate("w1"), Err(LifecycleError::InvalidTransition));
    assert_eq!(c.recover(), Err(LifecycleError::InvalidTransition));
    let exec = FakeExecutor {
        state: Mutex::new(DelegationState::Pending),
        claimed: Mutex::new(false),
    };
    assert_eq!(
        c.claim_delegated("w1", &exec),
        Err(LifecycleError::InvalidTransition)
    );
    c.runtime_resumed();
    assert!(c.evaluate("w1").unwrap());
}

#[test]
fn s2_periodic_repair_applies_scoped_params_and_stamp() {
    let c = periodic_coordinator(MissedOccurrencePolicy::Skip);
    c.advance_validity_generation("scope-a").unwrap();
    c.advance_validity_generation("scope-a").unwrap();
    // Ordinary work first, then repair into a scoped anchor.
    c.register_work("task", "series", None, "p", None, "local", None)
        .unwrap();
    c.register_periodic_scoped(
        "task",
        "series",
        1000,
        Some("exec2".into()),
        "owner2",
        Some("scope-a".into()),
    )
    .unwrap();
    let w = c.work_full("series").unwrap().unwrap();
    assert!(w.is_periodic_anchor);
    assert_eq!(w.execution_scope.as_deref(), Some("exec2"));
    assert_eq!(w.obligation_owner, "owner2");
    assert_eq!(w.validity_scope.as_deref(), Some("scope-a"));
    assert_eq!(
        w.validity_generation, 2,
        "anchor stamped from tx generation"
    );
}

#[test]
fn s5_migration_blocked_decision_matches_preserved_uncertain_state() {
    let store = Arc::new(MemStore::default());
    let c1 = Arc::new(LifecycleCoordinator::new(store.clone()));
    let mut def = definition("task", Durability::DurableObligation);
    def.uncertain_outcome = UncertainOutcomePolicy::SafeRetry;
    c1.register_definition(def.clone());
    register(&c1, "w1", None);
    let a = c1.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c1.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Interrupted,
        false,
    )
    .unwrap();
    assert_eq!(
        c1.work_full("w1").unwrap().unwrap().waiting_reason,
        Some(WaitingReason::UncertainOutcome)
    );
    drop(c1);
    let c2 = Arc::new(LifecycleCoordinator::new(store));
    let mut ver2 = def;
    ver2.version = 2;
    ver2.dependencies = vec!["d1".to_string()];
    ver2.version_mismatch = VersionMismatchPolicy::MigrateToCurrent;
    c2.register_definition(ver2);
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![(
            "w1".to_string(),
            RecoveryDecision::Wait(Some(WaitingReason::UncertainOutcome))
        )],
        "decision must match preserved state, not relabel as Dependency"
    );
    assert_eq!(
        c2.work_full("w1").unwrap().unwrap().waiting_reason,
        Some(WaitingReason::UncertainOutcome)
    );
}

#[test]
fn t1_runtime_suspension_during_delegated_claim_rejected_in_final_tx() {
    let c = delegated_coordinator();
    register(&c, "w1", None);
    struct SuspendOnClaim {
        coord: Arc<LifecycleCoordinator<MemStore>>,
    }
    impl DelegatedExecutor for SuspendOnClaim {
        fn worker_id(&self) -> &str {
            "suspend-worker"
        }
        fn abandon(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
            Ok(true)
        }
        fn recover_claim(&self, _work: &WorkRecord) -> Result<bool, LifecycleError> {
            Ok(false)
        }
        fn claimed_token(&self, _work: &WorkRecord) -> Option<String> {
            None
        }
        fn intent_policy(
            &self,
            _work: &WorkRecord,
        ) -> Result<crate::delivery::StartedReclaimPolicy, LifecycleError> {
            Ok(crate::delivery::StartedReclaimPolicy::RetainUncertain)
        }
        fn claim(&self, _work: &WorkRecord) -> Result<(), LifecycleError> {
            self.coord.runtime_suspended();
            Ok(())
        }
        fn state(&self, _work: &WorkRecord) -> Result<DelegationState, LifecycleError> {
            Ok(DelegationState::Pending)
        }
    }
    let exec = SuspendOnClaim { coord: c.clone() };
    assert_eq!(
        c.claim_delegated("w1", &exec),
        Err(LifecycleError::ClaimConflict)
    );
    assert_ne!(
        c.work_full("w1").unwrap().unwrap().state,
        WorkState::InProgress
    );
}

#[test]
fn t2_periodic_repair_rejects_terminal_work() {
    let c = periodic_coordinator(MissedOccurrencePolicy::Skip);
    c.register_work("task", "w1", None, "p", None, "local", None)
        .unwrap();
    let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    c.finish_attempt(
        "att-1",
        "e1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert_eq!(
        c.register_periodic_scoped("task", "w1", 1000, Some("exec".into()), "owner", None),
        Err(LifecycleError::InvalidTransition)
    );
    let w = c.work_full("w1").unwrap().unwrap();
    assert!(
        !w.is_periodic_anchor,
        "terminal work not mutated into anchor"
    );
    assert_eq!(
        w.obligation_owner, "local",
        "scopes untouched on rejected repair"
    );
}

#[test]
fn delegated_intent_persisted_supersede_blocked_then_retire() {
    let (c, _store_d, _scope) = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        (
            c,
            MemDeliveryStore::default(),
            RecordScope::namespace("acct", 1),
        )
    };
    register(&c, "w1", None);
    let exec = FakeExecutor {
        state: Mutex::new(DelegationState::Pending),
        claimed: Mutex::new(false),
    };
    c.claim_delegated("w1", &exec).unwrap();
    let w = c.work_full("w1").unwrap().unwrap();
    assert_eq!(w.delegated_operation_id.as_deref(), Some("payload"));
    assert_eq!(w.delegated_worker_id.as_deref(), Some("fake-worker"));
    assert_eq!(w.delegation_declaration_generation, Some(0));
    // Supersede refused while intent present.
    assert_eq!(
        c.supersede("w1", w.declaration_generation, "p2"),
        Err(LifecycleError::ClaimConflict)
    );
    // Retire clears intent; supersede then proceeds.
    c.retire_delegation("w1", &exec).unwrap();
    let w = c.work_full("w1").unwrap().unwrap();
    assert!(w.delegated_operation_id.is_none() && w.delegated_claim_token.is_none());
    assert!(c.supersede("w1", w.declaration_generation, "p2").is_ok());
}

#[test]
fn delegated_crash_reattach_with_same_worker_no_extra_budget() {
    let c = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .enqueue(DeliveryIntent {
            operation_id: "op-A".to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        })
        .unwrap();
    c.register_work("task", "wA", None, "op-A", None, "local", None)
        .unwrap();
    let exec1 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        100,
        10_100,
    );
    c.claim_delegated("wA", &exec1).unwrap();
    // Executor "crashes": dropped with its claim map. New executor,
    // same worker identity, reattaches via recover_claim.
    drop(exec1);
    let exec2 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        200,
        10_200,
    );
    let before = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .inspect_full("op-A", &scope)
        .unwrap()
        .unwrap();
    assert_eq!(before.attempt_count, 1);
    c.claim_delegated("wA", &exec2).unwrap();
    let after = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .inspect_full("op-A", &scope)
        .unwrap()
        .unwrap();
    assert_eq!(
        after.attempt_count, 1,
        "reattach must not burn budget again"
    );
    exec2
        .attempt("wA", 200, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(
        c.sync_delegated("wA", &exec2).unwrap().state,
        WorkState::ResolvedCompleted
    );
}

#[test]
fn p5_policy_mismatch_refuses_before_any_m4_claim() {
    let c = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .enqueue(DeliveryIntent {
            operation_id: "op-A".to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        })
        .unwrap();
    // M4 record carries IdempotentDeclared; M7 definition expects Retain.
    {
        let dc = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
            .with_started_reclaim_declarations([("test/server".to_string(), 1)]);
        let _ = dc;
    }
    // Re-enqueue as idempotent: replace record intent policy via direct store write.
    {
        let mut st = lock(&store_d.state);
        for r in st.records.iter_mut() {
            r.intent.started_reclaim = crate::delivery::StartedReclaimPolicy::IdempotentDeclared {
                authority_id: "test/server".to_string(),
                declaration_version: 1,
            };
        }
    }
    c.register_work("task", "wA", None, "op-A", None, "local", None)
        .unwrap();
    let exec = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        100,
        10_100,
    );
    assert_eq!(
        c.claim_delegated("wA", &exec),
        Err(LifecycleError::InvalidTransition)
    );
    let rec = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .inspect_full("op-A", &scope)
        .unwrap()
        .unwrap();
    assert_eq!(
        rec.attempt_count, 0,
        "mismatch refused before any M4 claim stamped"
    );
    assert!(rec.claim.is_none());
}

#[test]
fn p5_matching_declaration_claims_specific_operation_not_earliest() {
    let c = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        def.started_reclaim = Some(("test/server".to_string(), 1));
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    let dc = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .with_started_reclaim_declarations([("test/server".to_string(), 1)]);
    for op in ["op-B", "op-A"] {
        let mut intent = DeliveryIntent {
            operation_id: op.to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        };
        intent.started_reclaim = crate::delivery::StartedReclaimPolicy::IdempotentDeclared {
            authority_id: "test/server".to_string(),
            declaration_version: 1,
        };
        dc.enqueue(intent).unwrap();
    }
    c.register_work("task", "wA", None, "op-A", None, "local", None)
        .unwrap();
    let exec = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
            .with_started_reclaim_declarations([("test/server".to_string(), 1)]),
        scope.clone(),
        "worker-1",
        100,
        10_100,
    );
    c.claim_delegated("wA", &exec).unwrap();
    let dc2 = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 });
    let b = dc2.inspect_full("op-B", &scope).unwrap().unwrap();
    let a = dc2.inspect_full("op-A", &scope).unwrap().unwrap();
    assert_eq!(
        b.attempt_count, 0,
        "earliest record B untouched by identity-bound claim"
    );
    assert!(b.claim.is_none());
    assert_eq!(a.attempt_count, 1);
    assert!(a.claim.is_some());
}

#[test]
fn m4_retire_by_rebuilt_different_worker_refuses_and_preserves_intent() {
    // Audit M4: retire via a rebuilt executor whose worker_id does
    // not match the claiming worker must NOT clear the delegation
    // intent (or unblock supersede) while the M4 claim is still
    // live under the original holder.
    let c = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .enqueue(DeliveryIntent {
            operation_id: "op-A".to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        })
        .unwrap();
    c.register_work("task", "wA", None, "op-A", None, "local", None)
        .unwrap();
    let exec1 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        100,
        10_100,
    );
    c.claim_delegated("wA", &exec1).unwrap();
    let exec2 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-2",
        100,
        10_100,
    );
    assert_eq!(
        c.retire_delegation("wA", &exec2),
        Err(LifecycleError::ClaimConflict)
    );
    let w = c.work_full("wA").unwrap().unwrap();
    assert_eq!(
        w.delegated_operation_id.as_deref(),
        Some("op-A"),
        "intent preserved"
    );
    assert_eq!(
        c.supersede("wA", w.declaration_generation, "op-B"),
        Err(LifecycleError::ClaimConflict),
        "supersede remains blocked while module claim live"
    );
    let dc = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 });
    let rec = dc.inspect_full("op-A", &scope).unwrap().unwrap();
    assert!(rec.claim.is_some());
    c.retire_delegation("wA", &exec1).unwrap();
    let w = c.work_full("wA").unwrap().unwrap();
    assert!(w.delegated_operation_id.is_none());
    let rec = dc.inspect_full("op-A", &scope).unwrap().unwrap();
    assert!(
        rec.claim.is_none(),
        "module claim released by claiming executor"
    );
}

#[test]
fn n1_maphit_stale_retire_refuses_and_preserves_intent() {
    // Audit-5 N1: executor-1 still alive with gen1 in its map, but
    // the claim was reclaimed by worker-2 after lease expiry.
    // Retire via exec1 must refuse (abandon reports the foreign
    // live claim) and preserve the delegation intent.
    let c = {
        let c = Arc::new(LifecycleCoordinator::new(Arc::new(MemStore::default())));
        let mut def = definition("task", Durability::DurableObligation);
        def.delegated_module = Some("delivery".to_string());
        def.recovery_by_module = true;
        c.register_definition(def);
        c
    };
    let store_d = MemDeliveryStore::default();
    let scope = RecordScope::namespace("acct", 1);
    DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 })
        .enqueue(DeliveryIntent {
            operation_id: "op-A".to_string(),
            command: "save".to_string(),
            payload: "{}".to_string(),
            created_at_ms: 1,
            scope: scope.clone(),
            ordering_lane: None,
            started_reclaim: Default::default(),
        })
        .unwrap();
    c.register_work("task", "wA", None, "op-A", None, "local", None)
        .unwrap();
    let exec1 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-1",
        100,
        150, // short lease: expires before reclaim below
    );
    c.claim_delegated("wA", &exec1).unwrap();

    // Worker-2 reclaims after expiry (gen2), via standalone M4.
    let dc = DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 });
    let claim2 = dc
        .claim_specific("op-A", &scope, "worker-2", 200, 1000)
        .unwrap()
        .unwrap();
    assert_eq!(claim2.claim_token, "op-A#2");

    // Stale-map retire via exec1: refuse, intent preserved.
    assert_eq!(
        c.retire_delegation("wA", &exec1),
        Err(LifecycleError::ClaimConflict)
    );
    let w = c.work_full("wA").unwrap().unwrap();
    assert_eq!(
        w.delegated_operation_id.as_deref(),
        Some("op-A"),
        "intent preserved under foreign live claim"
    );
    assert_eq!(
        c.supersede("wA", w.declaration_generation, "op-B"),
        Err(LifecycleError::ClaimConflict)
    );
    let rec = dc.inspect_full("op-A", &scope).unwrap().unwrap();
    assert_eq!(
        rec.claim.as_ref().unwrap().claim_token,
        "op-A#2",
        "foreign claim untouched"
    );

    // Retire via the current holder's executor succeeds: recover
    // reattaches gen2, abandon releases it, intent clears.
    let exec2 = DeliveryDelegatedExecutor::new(
        DeliveryCoordinator::new(&store_d, DeliveryPolicy { max_attempts: 5 }),
        scope.clone(),
        "worker-2",
        200,
        1200,
    );
    c.retire_delegation("wA", &exec2).unwrap();
    let w = c.work_full("wA").unwrap().unwrap();
    assert!(w.delegated_operation_id.is_none());
    let rec = dc.inspect_full("op-A", &scope).unwrap().unwrap();
    assert!(rec.claim.is_none(), "gen2 claim released by its holder");
}

// --- Module 9 Phase 8: lifecycle diagnostic producer ---

use crate::diagnostics::{
    DiagnosticSink, DiagnosticsHandle, EvidenceDetail, EvidenceKind, EvidenceRecord, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, SessionConfig,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct CaptureSink {
    records: Mutex<Vec<EvidenceRecord>>,
}

impl CaptureSink {
    fn take(&self) -> Vec<EvidenceRecord> {
        self.records.lock().unwrap().clone()
    }
}

impl DiagnosticSink for CaptureSink {
    fn record(&self, record: EvidenceRecord) {
        self.records.lock().unwrap().push(record);
    }
}

struct PanicSink;

impl DiagnosticSink for PanicSink {
    fn record(&self, _record: EvidenceRecord) {
        panic!("sink exploded");
    }
}

fn diag_coordinator(sink: Arc<dyn DiagnosticSink>) -> LifecycleCoordinator<MemStore> {
    let c = LifecycleCoordinator::new(Arc::new(MemStore::default())).with_diagnostic_handle(
        DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink),
    );
    c.register_definition(definition("task", Durability::DurableObligation));
    c
}

fn lifecycle_detail(record: &EvidenceRecord) -> crate::diagnostics::LifecycleEvidence {
    match &record.detail {
        EvidenceDetail::Lifecycle(detail) => detail.clone(),
        other => panic!("expected lifecycle detail, got {other:?}"),
    }
}

#[test]
fn happy_path_emits_registered_eligible_claimed_running_completed() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    register(&c, "w1", Some(SourceEventKey::new("inbox", "evt-1")));
    assert!(c.evaluate("w1").unwrap());
    // Second evaluate: no persisted transition, no evidence.
    assert!(c.evaluate("w1").unwrap() || !c.evaluate("w1").unwrap());
    let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    c.mark_running("att-1", "exec-1", a.ownership_generation)
        .unwrap();
    let finished = c
        .finish_attempt(
            "att-1",
            "exec-1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
    assert_eq!(finished.state, WorkState::ResolvedCompleted);

    let records = sink.take();
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec!["registered", "eligible", "claimed", "running", "completed"]
    );
    assert!(
        records
            .iter()
            .all(|r| r.module == DiagnosticModule::Lifecycle)
    );
    assert_eq!(
        records[0].entity.source_event.as_ref().unwrap().event_id,
        "evt-1"
    );
    assert_eq!(records[2].entity.attempt_id.as_deref(), Some("att-1"));
    assert_eq!(records[2].entity.worker_id.as_deref(), Some("exec-1"));
    assert_eq!(
        lifecycle_detail(&records[4]).attempt_outcome,
        Some(AttemptOutcome::Succeeded)
    );
    assert_eq!(lifecycle_detail(&records[4]).supervision, None);
    assert!(records.windows(2).all(|w| w[0].stamp.seq < w[1].stamp.seq));
}

#[test]
fn dependency_blocked_then_proceeds_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let c = LifecycleCoordinator::new(Arc::new(MemStore::default())).with_diagnostic_handle(
        DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink.clone()),
    );
    c.register_definition(definition("base", Durability::DurableObligation));
    let mut dep_def = definition("task", Durability::DurableObligation);
    dep_def.dependencies = vec!["prereq".to_string()];
    c.register_definition(dep_def);

    register(&c, "w1", None);
    assert!(!c.evaluate("w1").unwrap());
    c.register_work("base", "prereq", None, "payload", None, "local", None)
        .unwrap();
    assert!(c.evaluate("prereq").unwrap());
    let a = c.claim_attempt("prereq", "exec-1", "att-p", 1000).unwrap();
    c.finish_attempt(
        "att-p",
        "exec-1",
        a.ownership_generation,
        AttemptOutcome::Succeeded,
        true,
    )
    .unwrap();
    assert!(c.evaluate("w1").unwrap());

    let records = sink.take();
    let w1_reasons: Vec<&str> = records
        .iter()
        .filter(|r| r.entity.operation_id.as_deref() == Some("w1"))
        .map(|r| r.reason_code)
        .collect();
    assert_eq!(w1_reasons, vec!["registered", "waiting", "eligible"]);
    let waiting = records.iter().find(|r| r.reason_code == "waiting").unwrap();
    assert_eq!(waiting.outcome, Some(DiagnosticOutcome::Deferred));
    assert_eq!(
        lifecycle_detail(waiting).waiting_reason,
        Some(WaitingReason::Dependency)
    );
}

#[test]
fn finish_failed_supervision_stay_waiting_and_fail_work() {
    // StayWaiting (helper definition default).
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    register(&c, "w1", None);
    assert!(c.evaluate("w1").unwrap());
    let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    let work = c
        .finish_attempt(
            "att-1",
            "exec-1",
            a.ownership_generation,
            AttemptOutcome::Failed,
            true,
        )
        .unwrap();
    assert_eq!(work.state, WorkState::Waiting);
    let last = sink.take().pop().unwrap();
    assert_eq!(last.reason_code, "retry_scheduled");
    assert_eq!(last.outcome, Some(DiagnosticOutcome::Deferred));
    assert_eq!(
        lifecycle_detail(&last).supervision,
        Some(FailureAction::StayWaiting)
    );
    assert_eq!(
        lifecycle_detail(&last).waiting_reason,
        Some(WaitingReason::RetryDelay)
    );

    // FailWork definition.
    let sink2 = Arc::new(CaptureSink::default());
    let c2 = LifecycleCoordinator::new(Arc::new(MemStore::default())).with_diagnostic_handle(
        DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink2.clone()),
    );
    let mut def = definition("task", Durability::DurableObligation);
    def.on_attempt_failed = FailureAction::FailWork;
    c2.register_definition(def);
    register(&c2, "w1", None);
    assert!(c2.evaluate("w1").unwrap());
    let a = c2.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    let work = c2
        .finish_attempt(
            "att-1",
            "exec-1",
            a.ownership_generation,
            AttemptOutcome::Failed,
            true,
        )
        .unwrap();
    assert_eq!(work.state, WorkState::ResolvedFailed);
    let last = sink2.take().pop().unwrap();
    assert_eq!(last.reason_code, "failed");
    assert_eq!(last.outcome, Some(DiagnosticOutcome::Failed));
    assert_eq!(
        lifecycle_detail(&last).supervision,
        Some(FailureAction::FailWork)
    );
}

#[test]
fn register_dedupe_and_claim_errors_emit_only_real_outcomes() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    let key = SourceEventKey::new("inbox", "evt-1");
    register(&c, "w1", Some(key.clone()));
    let again = register(&c, "w1-retry", Some(key));
    assert!(!again.created);
    assert_eq!(
        c.claim_attempt("missing", "exec-1", "att-x", 1000),
        Err(LifecycleError::NotFound)
    );
    let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    assert_eq!(
        c.claim_attempt("w1", "exec-2", "att-2", 1000),
        Err(LifecycleError::ClaimConflict)
    );
    assert_eq!(a.work_id, "w1");

    let records = sink.take();
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec!["registered", "not_found", "claimed", "claim_conflict"]
    );
    assert_eq!(records[1].kind, EvidenceKind::GateRejected);
    assert_eq!(records[3].entity.attempt_id.as_deref(), Some("att-2"));
}

#[test]
fn recover_emits_per_decision_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    register(&c, "w1", None);
    let decisions = c.recover().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].1, RecoveryDecision::Resume);

    let records = sink.take();
    let recovery_records: Vec<_> = records
        .iter()
        .filter(|r| r.kind == EvidenceKind::Decision)
        .collect();
    assert_eq!(recovery_records.len(), 1);
    assert_eq!(recovery_records[0].reason_code, "resume");
    assert_eq!(
        recovery_records[0].outcome,
        Some(DiagnosticOutcome::Succeeded)
    );
    assert_eq!(
        lifecycle_detail(recovery_records[0]).recovery,
        Some(RecoveryDecision::Resume)
    );
}

#[test]
fn outcomes_identical_with_none_noop_feed_and_panic_sink() {
    fn run(mode: u8) -> (WorkState, Option<AttemptOutcome>, Vec<String>) {
        let sink = Arc::new(CaptureSink::default());
        let mut c = LifecycleCoordinator::new(Arc::new(MemStore::default()));
        c.register_definition(definition("task", Durability::DurableObligation));
        c = match mode {
            0 => c,
            1 => c.with_diagnostic_handle(DiagnosticsHandle::noop()),
            2 => c.with_diagnostic_handle(DiagnosticsHandle::new(
                SessionConfig::test(Level::Light),
                sink.clone(),
            )),
            _ => c.with_diagnostic_handle(DiagnosticsHandle::new(
                SessionConfig::test(Level::Light),
                Arc::new(PanicSink),
            )),
        };
        register(&c, "w1", None);
        assert!(c.evaluate("w1").unwrap());
        let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
        c.mark_running("att-1", "exec-1", a.ownership_generation)
            .unwrap();
        let work = c
            .finish_attempt(
                "att-1",
                "exec-1",
                a.ownership_generation,
                AttemptOutcome::Failed,
                true,
            )
            .unwrap();
        let attempt = c.attempt_full("att-1").unwrap().unwrap();
        let reasons = sink
            .take()
            .iter()
            .map(|r| r.reason_code.to_string())
            .collect();
        (work.state, attempt.outcome, reasons)
    }
    let baseline = run(0);
    assert_eq!(baseline.0, WorkState::Waiting);
    assert_eq!(baseline.1, Some(AttemptOutcome::Failed));
    assert!(baseline.2.is_empty());
    for mode in [1, 3] {
        let got = run(mode);
        assert_eq!(got.0, baseline.0);
        assert_eq!(got.1, baseline.1);
        assert!(got.2.is_empty());
    }
    let fed = run(2);
    assert_eq!(fed.0, baseline.0);
    assert_eq!(fed.1, baseline.1);
    assert_eq!(
        fed.2,
        vec![
            "registered",
            "eligible",
            "claimed",
            "running",
            "retry_scheduled"
        ]
    );
}

// --- Module 9 Phase 12c: redacted inspection projections ---

use crate::diagnostics::Consistency;

struct AlwaysFailStore;

impl LifecycleStore for AlwaysFailStore {
    type Tx = MemTx;

    fn transact<T, F>(&self, _f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>,
    {
        Err(LifecycleError::Store)
    }
}

#[test]
fn inspect_work_redacts_payload_ref_and_projects_metadata() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    c.register_work(
        "task",
        "w1",
        Some(SourceEventKey::new("inbox", "evt-1")),
        "SECRET-PAYLOAD-REF",
        Some("exec-scope".to_string()),
        "owner-1",
        Some("valid-scope".to_string()),
    )
    .unwrap();

    let inspected = c.inspect_work("w1").unwrap();
    assert_eq!(inspected.consistency, Consistency::WithinTx);
    assert_eq!(inspected.session_id(), Some("test-session"));
    assert_eq!(
        inspected.at_seq(),
        Some(1),
        "registered stamped before capture"
    );
    let view = inspected.value.expect("work exists");
    assert_eq!(view.definition_id, "task");
    assert_eq!(view.definition_version, 1);
    assert_eq!(view.durability, Durability::DurableObligation);
    assert_eq!(view.state, WorkState::Registered);
    assert_eq!(view.source_event.as_ref().unwrap().event_id, "evt-1");
    assert_eq!(view.execution_scope.as_deref(), Some("exec-scope"));
    assert_eq!(view.obligation_owner, "owner-1");
    assert_eq!(view.validity_scope.as_deref(), Some("valid-scope"));
    assert_eq!(view.validity_generation, 0);
    assert_eq!(view.scheduling_status, SchedulingStatus::NotRequested);
    assert!(!view.detached);
    assert!(!view.is_periodic_anchor);
    let debug = format!("{view:?}");
    assert!(
        !debug.contains("SECRET-PAYLOAD-REF"),
        "payload_ref must never project: {debug}"
    );

    // Missing is an empty success, distinct from an error.
    let missing = c.inspect_work("nope").unwrap();
    assert_eq!(missing.value, None);
}

#[test]
fn inspect_attempt_projects_fencing_metadata() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    register(&c, "w1", None);
    assert!(c.evaluate("w1").unwrap());
    let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();

    let inspected = c.inspect_attempt("att-1").unwrap();
    assert_eq!(inspected.consistency, Consistency::WithinTx);
    let view = inspected.value.expect("attempt exists");
    assert_eq!(view.work_id, "w1");
    assert_eq!(view.executor_id, "exec-1");
    assert_eq!(view.ownership_generation, a.ownership_generation);
    assert_eq!(view.state, AttemptState::Claimed);
    assert_eq!(view.outcome, None);
    assert_eq!(view.claim_expires_at_ms, 1000);
    assert_eq!(view.claim_instance, c.instance_id());
}

#[test]
fn inspect_store_failure_is_typed_error_never_empty_success() {
    let c = LifecycleCoordinator::new(Arc::new(AlwaysFailStore));
    let err = c.inspect_work("w1").expect_err("store failure");
    assert_eq!(err.module, DiagnosticModule::Lifecycle);
    assert_eq!(err.code, "store");
    let err = c.inspect_attempt("a1").expect_err("store failure");
    assert_eq!(err.code, "store");
    let err = c.inspect_scope_state("s1").expect_err("store failure");
    assert_eq!(err.code, "store");
}

#[test]
fn inspect_dependency_status_and_scope_state_are_labelled() {
    let sink = Arc::new(CaptureSink::default());
    let c = diag_coordinator(sink.clone());
    register(&c, "w1", None);

    let deps = c.inspect_dependency_status("w1").unwrap();
    assert_eq!(deps.consistency, Consistency::WithinTx);
    assert!(deps.value.is_empty(), "no dependencies is an empty success");
    assert_eq!(deps.at_seq(), Some(1));

    let scope = c.inspect_scope_state("s1").unwrap();
    assert_eq!(scope.consistency, Consistency::WithinTx);
    assert_eq!(scope.value, ScopeLifecycle::Active);
}

#[test]
fn inspection_is_read_only_and_preserves_outcomes() {
    let run = |with_inspection: bool| {
        let sink = Arc::new(CaptureSink::default());
        let c = if with_inspection {
            diag_coordinator(sink.clone())
        } else {
            let plain = LifecycleCoordinator::new(Arc::new(MemStore::default()));
            plain.register_definition(definition("task", Durability::DurableObligation));
            plain
        };
        register(&c, "w1", None);
        assert!(c.evaluate("w1").unwrap());
        let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
        let _ = c.inspect_work("w1").unwrap();
        let _ = c.inspect_attempt("att-1").unwrap();
        c.mark_running("att-1", "exec-1", a.ownership_generation)
            .unwrap();
        let work = c
            .finish_attempt(
                "att-1",
                "exec-1",
                a.ownership_generation,
                AttemptOutcome::Failed,
                true,
            )
            .unwrap();
        let records_after = sink.take().len();
        (work.state, work.waiting_reason, records_after)
    };
    let (plain_state, plain_waiting, plain_records) = run(false);
    let (diag_state, diag_waiting, diag_records) = run(true);
    assert_eq!(plain_state, diag_state);
    assert_eq!(plain_waiting, diag_waiting);
    assert_eq!(plain_records, 0);
    assert_eq!(
        diag_records, 5,
        "inspections emit nothing: registered/eligible/claimed/running/finished only"
    );
}

// --- Module 9 H0: explicit instance identity injection ---

fn injected_coordinator(store: Arc<MemStore>, instance_id: &str) -> LifecycleCoordinator<MemStore> {
    let c = LifecycleCoordinator::new(store).with_instance_id(instance_id.to_string());
    c.register_definition(definition("task", Durability::DurableObligation));
    c
}

#[test]
fn same_explicit_instance_id_projects_same_claim_instance() {
    let claim_instance = |instance_id: &str| {
        let c = injected_coordinator(Arc::new(MemStore::default()), instance_id);
        register(&c, "w1", None);
        let a = c.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
        assert_eq!(c.instance_id(), instance_id);
        let view = c.inspect_attempt("att-1").unwrap().value.expect("attempt");
        assert_eq!(view.claim_instance, a.claim_instance);
        view.claim_instance
    };
    assert_eq!(
        claim_instance("sim-instance-1"),
        claim_instance("sim-instance-1")
    );
}

#[test]
fn different_explicit_instance_ids_remain_distinguishable() {
    let a = injected_coordinator(Arc::new(MemStore::default()), "sim-a");
    let b = injected_coordinator(Arc::new(MemStore::default()), "sim-b");
    assert_ne!(a.instance_id(), b.instance_id());
    register(&a, "w1", None);
    register(&b, "w1", None);
    let att_a = a.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    let att_b = b.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    assert_eq!(att_a.claim_instance, "sim-a");
    assert_eq!(att_b.claim_instance, "sim-b");
    assert_ne!(att_a.claim_instance, att_b.claim_instance);
}

#[test]
fn default_construction_still_mints_independent_identities() {
    let a = coordinator();
    let b = coordinator();
    assert!(!a.instance_id().is_empty());
    assert_ne!(a.instance_id(), b.instance_id());
}

#[test]
fn injected_id_preserves_own_vs_foreign_recovery_discrimination() {
    let store = Arc::new(MemStore::default());
    let owner = injected_coordinator(store.clone(), "sim-a");
    register(&owner, "w1", None);
    let claimed = owner.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    assert_eq!(claimed.claim_instance, "sim-a");

    // Same injected identity over the same store: the live
    // attempt is its own, so recovery skips the work entirely.
    let same = injected_coordinator(store.clone(), "sim-a");
    let own_decisions = same.recover().unwrap();
    assert!(
        own_decisions.iter().all(|(id, _)| id != "w1"),
        "own live attempt must survive recovery: {own_decisions:?}"
    );
    let still = same.inspect_attempt("att-1").unwrap().value.unwrap();
    assert_eq!(still.state, AttemptState::Claimed);
    assert_eq!(still.outcome, None);

    // A different injected identity treats the attempt as
    // foreign: recovery interrupts it exactly as default-minted
    // foreign coordinators do.
    let foreign = injected_coordinator(store.clone(), "sim-b");
    let foreign_decisions = foreign.recover().unwrap();
    assert!(
        foreign_decisions.iter().any(|(id, _)| id == "w1"),
        "foreign recovery must disposition the work: {foreign_decisions:?}"
    );
    let interrupted = foreign.inspect_attempt("att-1").unwrap().value.unwrap();
    assert_eq!(interrupted.outcome, Some(AttemptOutcome::Interrupted));
}
