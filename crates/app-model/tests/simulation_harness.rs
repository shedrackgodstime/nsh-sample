//! Module 9 §9 H1 scenario proofs: the simulation harness
//! (`app_model::simulation`, feature `simulation`) drives the
//! real producers through public APIs only — host-built worlds,
//! real coordinators, deterministic ports — and at quiescent
//! capture points feeds the existing analysis rules. Scenarios:
//! S1 query deferred, S3 delivery claim stale (aligned
//! watermarks), S5 delivery uncertain, S7 lifecycle waiting,
//! S10 command rejection, S11 session mismatch (foreign-session
//! record excluded from the sim session's analysis).

#![cfg(feature = "simulation")]

use app_model::diagnostics::analysis::{
    AnalysisInspections, Certainty, Finding, TemporalScope, Unknown, UnknownReason,
};
use app_model::diagnostics::{
    BuildIdentity, Consistency, DiagnosticSink, DiagnosticsHandle, EvidenceDetail, EvidenceKind,
    EvidenceRecord, FixedSessionIdSource, HostEvidence, InspectionResult, Level, ManualStampSource,
    Module, Outcome, SessionConfig, SessionKind,
};
use app_model::simulation::{Scenario, ScenarioOutput, SimEnv, Step, run};
use std::sync::Arc;

fn finding<'a, C>(output: &'a ScenarioOutput<C>, code: &str) -> &'a Finding {
    output
        .findings
        .iter()
        .find(|f| f.code == code)
        .unwrap_or_else(|| panic!("expected {code} finding, got {:?}", output.findings))
}

// --- S1: query refresh deferred (manager flow) ---

use app_model::query::{ChangeBus, ObservableQuery, Problem, Query, QueryManager, Recovery};
use std::collections::HashMap;
use std::sync::Mutex;

struct GreetingSource {
    values: Mutex<HashMap<&'static str, String>>,
}

struct GreetingQuery;

impl Query<GreetingSource, &'static str> for GreetingQuery {
    type Output = String;

    fn dependencies(&self) -> Vec<&'static str> {
        vec!["greeting"]
    }

    fn identity(&self) -> Option<&'static str> {
        Some("greeting")
    }

    fn execute(&self, source: &GreetingSource) -> Result<Option<String>, String> {
        Ok(source.values.lock().unwrap().get("greeting").cloned())
    }
}

struct QueryWorld {
    manager: QueryManager<GreetingSource, &'static str>,
    query: ObservableQuery<String>,
}

#[test]
fn s1_query_refresh_deferred_is_confirmed_from_evidence() {
    let mut scenario = Scenario::new(
        1,
        Box::new(|env: &mut SimEnv| {
            let source = Arc::new(GreetingSource {
                values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
            });
            let manager = QueryManager::new(source, ChangeBus::new());
            manager.set_diagnostics(env.handle.clone());
            let query = manager.observe(GreetingQuery);
            QueryWorld { manager, query }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "load-initial",
            run: Box::new(|world: &mut QueryWorld| world.manager.load_initial()),
        },
        Step::AdvanceTime { delta_ms: 50 },
        Step::Do {
            name: "defer-refresh",
            run: Box::new(|world: &mut QueryWorld| {
                let token = world.query.begin_refresh();
                world.query.defer_refresh(
                    token,
                    Problem::RefreshDeferred,
                    Recovery::AutoWhenOnline,
                );
            }),
        },
        Step::Capture {
            label: "query",
            run: Box::new(|world: &mut QueryWorld| world.query.inspect()),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &QueryWorld, captures| {
        AnalysisInspections {
            query: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S1 runs");
    assert_eq!(output.header.session_id, "sim-1");
    assert_eq!(output.header.kind, SessionKind::Simulation);
    let reasons: Vec<&str> = output.evidence.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["ready", "refreshing", "refresh_deferred"]);
    assert_eq!(output.evidence[2].stamp.elapsed_ms, 50);
    assert_eq!(output.counters.received, 3);
    assert_eq!(output.counters.evicted, 0);
    assert_eq!(output.counters.rejected, 0);
    let capture = &output.captures[0];
    assert_eq!(capture.label, "query");
    assert_eq!(capture.value.value.problem, Problem::RefreshDeferred);
    assert_eq!(capture.value.value.label, Some("greeting"));

    let deferred = finding(&output, "query_refresh_deferred");
    assert_eq!(deferred.certainty, Certainty::Confirmed);
    assert_eq!(deferred.conclusion, "refresh_deferred");
}

// --- S10: command validation rejection ---

use app_model::command::{
    Command, CommandContext, CommandExecutor, CommandId, CommandOutcome, CommandRuntime,
    CommandScope, Mutation, MutationError, Rejection,
};
use std::collections::BTreeMap;

struct Rt {
    committed: Mutex<BTreeMap<String, String>>,
}

impl CommandRuntime for Rt {
    type Tx = BTreeMap<String, String>;
    type Key = &'static str;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        let committed = self.committed.lock().unwrap();
        Ok(committed.contains_key(&format!("applied:{operation_id}"))
            || committed.contains_key(&format!("outbox:{operation_id}")))
    }

    fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = self.committed.lock().unwrap().clone();
        let out = f(&mut tx)?;
        *self.committed.lock().unwrap() = tx;
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.contains_key(&format!("applied:{operation_id}"))
            || tx.contains_key(&format!("outbox:{operation_id}")))
    }

    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.insert(format!("applied:{operation_id}"), "1".to_string());
        Ok(())
    }

    fn tx_put_outbox(
        tx: &mut Self::Tx,
        record: app_model::command::OutboxRecord,
    ) -> Result<(), ()> {
        tx.insert(format!("outbox:{}", record.operation_id), record.payload);
        Ok(())
    }
}

struct SaveNote;

impl Command for SaveNote {
    type Input = String;
    type Tx = BTreeMap<String, String>;
    type Key = &'static str;

    fn id(&self) -> CommandId {
        CommandId("save_note")
    }

    fn operation_id(&self, input: &String) -> String {
        format!("note:{input}")
    }

    fn validate(&self, input: &String) -> Result<(), Rejection> {
        if input.is_empty() {
            return Err(Rejection::actionable(self.id(), "empty"));
        }
        Ok(())
    }

    fn keys(&self, _input: &String) -> Vec<Self::Key> {
        vec!["notes"]
    }

    fn mutate(&self, input: &String, m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
        m.tx().insert("note".to_string(), input.clone());
        m.enqueue_delivery("{}").map_err(MutationError::Failed)?;
        Ok(())
    }
}

struct CommandWorld {
    rt: Arc<Rt>,
    handle: DiagnosticsHandle,
    outcome: Option<String>,
}

#[test]
fn s10_command_validation_rejection_is_confirmed_from_evidence() {
    let mut scenario = Scenario::new(
        10,
        Box::new(|env: &mut SimEnv| CommandWorld {
            rt: Arc::new(Rt {
                committed: Mutex::new(BTreeMap::new()),
            }),
            handle: env.handle.clone(),
            outcome: None,
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "execute-empty",
            run: Box::new(|world: &mut CommandWorld| {
                let executor =
                    CommandExecutor::new(&*world.rt).with_diagnostic_handle(world.handle.clone());
                let ctx = CommandContext::new(1, CommandScope::namespace("u1", 1));
                let outcome = executor.execute(&SaveNote, &String::new(), &ctx);
                world.outcome = Some(match outcome {
                    CommandOutcome::Rejected(_) => "rejected".to_string(),
                    _ => "other".to_string(),
                });
            }),
        },
        Step::Capture {
            label: "outcome",
            run: Box::new(|world: &mut CommandWorld| world.outcome.clone().unwrap_or_default()),
        },
    ];

    let output = run(scenario).expect("S10 runs");
    assert_eq!(output.header.session_id, "sim-10");
    let reasons: Vec<&str> = output.evidence.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["started", "empty"]);
    assert_eq!(output.evidence[1].outcome, Some(Outcome::Rejected));
    assert_eq!(output.captures[0].value, "rejected");

    let rejected = finding(&output, "command_rejected");
    assert_eq!(rejected.certainty, Certainty::Confirmed);
    assert_eq!(rejected.conclusion, "empty");
}

// --- Delivery worlds (S3 claim stale, S5 uncertain) ---

use app_model::delivery::{
    Claim, DeliveryCoordinator, DeliveryInspection, DeliveryIntent, DeliveryPolicy, DeliveryStore,
    DeliveryTx, ExternalCertainty, RecordScope, StoredRecord, TransportOutcome,
};

fn delivery_key(scope: &RecordScope, operation_id: &str) -> String {
    match scope {
        RecordScope::Namespace {
            namespace,
            generation,
        } => format!("ns:{namespace}:{generation}:{operation_id}"),
        RecordScope::Background { lane } => format!("bg:{lane}:{operation_id}"),
    }
}

#[derive(Default)]
struct MemDeliveryStore {
    records: Mutex<BTreeMap<String, StoredRecord>>,
}

struct MemTx {
    staged: BTreeMap<String, StoredRecord>,
}

impl DeliveryTx for MemTx {
    fn records(&self) -> Vec<StoredRecord> {
        self.staged.values().cloned().collect()
    }

    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        let key = delivery_key(&record.intent.scope, &record.intent.operation_id);
        if self.staged.contains_key(&key) {
            return Err(());
        }
        self.staged.insert(key, record);
        Ok(())
    }

    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        let key = delivery_key(&record.intent.scope, &record.intent.operation_id);
        if !self.staged.contains_key(&key) {
            return Err(());
        }
        self.staged.insert(key, record);
        Ok(())
    }

    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        self.staged.remove(&delivery_key(scope, operation_id));
        Ok(())
    }
}

impl DeliveryStore for MemDeliveryStore {
    type Tx = MemTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = MemTx {
            staged: self.records.lock().unwrap().clone(),
        };
        let out = f(&mut tx)?;
        *self.records.lock().unwrap() = tx.staged;
        Ok(out)
    }
}

fn delivery_intent(scope: &RecordScope) -> DeliveryIntent {
    DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: "payload".to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    }
}

struct DeliveryWorld {
    store: MemDeliveryStore,
    handle: DiagnosticsHandle,
    scope: RecordScope,
    claim: Option<Claim>,
    ready: app_model::readiness::ReadinessCoordinator,
}

impl DeliveryWorld {
    fn coordinator(&self) -> DeliveryCoordinator<'_, MemDeliveryStore> {
        DeliveryCoordinator::new(&self.store, DeliveryPolicy { max_attempts: 3 })
            .with_diagnostic_handle(self.handle.clone())
    }

    fn enqueue_and_claim(&mut self) {
        let intent = delivery_intent(&self.scope);
        DeliveryCoordinator::new(&self.store, DeliveryPolicy { max_attempts: 3 })
            .with_diagnostic_handle(self.handle.clone())
            .enqueue(intent)
            .unwrap();
        let claim = DeliveryCoordinator::new(&self.store, DeliveryPolicy { max_attempts: 3 })
            .with_diagnostic_handle(self.handle.clone())
            .claim_next(&self.scope, "w1", 10, 100)
            .unwrap();
        self.claim = claim;
    }
}

#[test]
fn s5_delivery_uncertain_is_inferred_with_alternative() {
    let mut scenario = Scenario::new(
        5,
        Box::new(|env: &mut SimEnv| DeliveryWorld {
            store: MemDeliveryStore::default(),
            handle: env.handle.clone(),
            scope: RecordScope::namespace("tenant", 1),
            claim: None,
            ready: app_model::readiness::ReadinessCoordinator::new(),
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "enqueue-and-claim",
            run: Box::new(|world: &mut DeliveryWorld| world.enqueue_and_claim()),
        },
        Step::Do {
            name: "attempt-unknown",
            run: Box::new(|world: &mut DeliveryWorld| {
                let claim = world.claim.clone().expect("claimed");
                world
                    .coordinator()
                    .attempt(&claim, 10, |_| TransportOutcome::Unknown {
                        code: "timeout",
                        next_attempt_at_ms: 20,
                    })
                    .unwrap();
            }),
        },
        Step::Capture {
            label: "delivery",
            run: Box::new(|world: &mut DeliveryWorld| {
                let scope = world.scope.clone();
                world.coordinator().inspect("op1", &scope).unwrap()
            }),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &DeliveryWorld, captures| {
        AnalysisInspections {
            delivery: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S5 runs");
    assert_eq!(output.header.session_id, "sim-5");
    let reasons: Vec<&str> = output.evidence.iter().map(|r| r.reason_code).collect();
    assert_eq!(&reasons[..3], ["enqueued", "claimed", "started"]);
    let view = output.captures[0]
        .value
        .value
        .clone()
        .expect("delivery exists");
    assert_eq!(view.certainty, ExternalCertainty::Uncertain);

    let uncertain = finding(&output, "delivery_outcome_uncertain");
    assert_eq!(uncertain.certainty, Certainty::Inferred);
    assert_eq!(uncertain.alternatives.len(), 1);
    assert_eq!(
        uncertain.alternatives[0].conclusion,
        "effect_may_have_applied_unrecorded"
    );
    assert_eq!(uncertain.alternatives[0].certainty, Certainty::Possible);
}

#[test]
fn s3_delivery_claim_stale_aligned_watermarks_is_inferred() {
    let mut scenario = Scenario::new(
        3,
        Box::new(|env: &mut SimEnv| {
            let mut ready = app_model::readiness::ReadinessCoordinator::new();
            // Two volatile scopes: generation 2 is current while
            // the delivery record still carries generation 1.
            let _ = ready.begin_scope("tenant");
            let _ = ready.begin_scope("tenant");
            DeliveryWorld {
                store: MemDeliveryStore::default(),
                handle: env.handle.clone(),
                scope: RecordScope::namespace("tenant", 1),
                claim: None,
                ready,
            }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "enqueue-and-claim",
            run: Box::new(|world: &mut DeliveryWorld| world.enqueue_and_claim()),
        },
        Step::Capture {
            label: "delivery",
            run: Box::new(|world: &mut DeliveryWorld| {
                let scope = world.scope.clone();
                world.coordinator().inspect("op1", &scope).unwrap()
            }),
        },
    ];
    scenario.analyze_with = Some(Box::new(|world: &DeliveryWorld, captures| {
        // Quiescent end: no record is stamped between the two
        // captures (inspections emit nothing), so the delivery
        // capture watermark and this readiness watermark align.
        let delivery = captures.first().map(|capture| capture.value.clone());
        let readiness = InspectionResult::new(
            world.ready.snapshot().clone(),
            Consistency::PerModuleAtomic,
            Some(world.handle.watermark()),
        );
        AnalysisInspections {
            delivery,
            readiness: Some(readiness),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S3 runs");
    assert_eq!(output.header.session_id, "sim-3");
    let stale = finding(&output, "delivery_claim_stale");
    assert_eq!(stale.certainty, Certainty::Inferred);
    assert!(
        stale.unknowns.is_empty(),
        "aligned watermarks carry no unknowns: {:?}",
        stale.unknowns
    );
    assert_eq!(
        stale.subject.scope.as_ref().unwrap().generation,
        2,
        "subject scope is the current readiness generation"
    );
}

// --- S7: lifecycle waiting on a dependency ---

use app_model::lifecycle::{
    ClosurePolicy, DataMode, DependencyFailure, DependencyMode, Durability, FailureAction,
    LifecycleCoordinator, LifecycleStore, LifecycleTx, LifecycleWorkInspection, ScopeLifecycle,
    UncertainOutcomePolicy, VersionMismatchPolicy, WorkDefinition,
};

#[derive(Default)]
struct LifeState {
    works: Vec<app_model::lifecycle::WorkRecord>,
    attempts: Vec<app_model::lifecycle::AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

#[derive(Default)]
struct LifeDb {
    state: Mutex<LifeState>,
}

struct LifeTx {
    works: Vec<app_model::lifecycle::WorkRecord>,
    attempts: Vec<app_model::lifecycle::AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

impl LifecycleTx for LifeTx {
    fn works(&self) -> Vec<app_model::lifecycle::WorkRecord> {
        self.works.clone()
    }

    fn attempts(&self) -> Vec<app_model::lifecycle::AttemptRecord> {
        self.attempts.clone()
    }

    fn insert_work(&mut self, record: &app_model::lifecycle::WorkRecord) -> Result<(), ()> {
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

    fn replace_work(
        &mut self,
        record: &app_model::lifecycle::WorkRecord,
        expected: u64,
    ) -> Result<(), ()> {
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

    fn insert_attempt(&mut self, record: &app_model::lifecycle::AttemptRecord) -> Result<(), ()> {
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

    fn replace_attempt(&mut self, record: &app_model::lifecycle::AttemptRecord) -> Result<(), ()> {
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

    fn scope_deadline(&self, scope: &str) -> Option<i64> {
        self.deadlines.get(scope).copied()
    }

    fn set_scope_deadline(&mut self, scope: &str, deadline: Option<i64>) {
        match deadline {
            Some(deadline) => {
                self.deadlines.insert(scope.to_string(), deadline);
            }
            None => {
                self.deadlines.remove(scope);
            }
        }
    }

    fn data_revision(&self) -> u64 {
        self.generations.get("__data__").copied().unwrap_or(0)
    }

    fn set_data_revision(&mut self, revision: u64) {
        self.generations.insert("__data__".to_string(), revision);
    }

    fn scope_fallback(&self, scope: &str) -> Option<ClosurePolicy> {
        self.fallbacks.get(scope).copied()
    }

    fn set_scope_fallback(&mut self, scope: &str, fallback: Option<ClosurePolicy>) {
        match fallback {
            Some(fallback) => {
                self.fallbacks.insert(scope.to_string(), fallback);
            }
            None => {
                self.fallbacks.remove(scope);
            }
        }
    }
}

impl LifecycleStore for LifeDb {
    type Tx = LifeTx;

    fn transact<T, F>(&self, f: F) -> Result<T, app_model::lifecycle::LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, app_model::lifecycle::LifecycleError>,
    {
        let mut state = self.state.lock().unwrap();
        let mut tx = LifeTx {
            works: state.works.clone(),
            attempts: state.attempts.clone(),
            generations: state.generations.clone(),
            scopes: state.scopes.clone(),
            deadlines: state.deadlines.clone(),
            fallbacks: state.fallbacks.clone(),
        };
        let out = f(&mut tx)?;
        state.works = tx.works;
        state.attempts = tx.attempts;
        state.generations = tx.generations;
        state.scopes = tx.scopes;
        state.deadlines = tx.deadlines;
        state.fallbacks = tx.fallbacks;
        Ok(out)
    }
}

struct LifecycleWorld {
    coord: LifecycleCoordinator<LifeDb>,
}

#[test]
fn s7_lifecycle_waiting_on_dependency_is_confirmed() {
    let mut scenario = Scenario::new(
        7,
        Box::new(|env: &mut SimEnv| {
            let coord = LifecycleCoordinator::new(Arc::new(LifeDb::default()))
                .with_instance_id("sim-instance")
                .with_diagnostic_handle(env.handle.clone());
            coord.register_definition(WorkDefinition {
                definition_id: "task".to_string(),
                version: 1,
                durability: Durability::DurableObligation,
                dependencies: vec!["prereq".to_string()],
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
            });
            LifecycleWorld { coord }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "register-work",
            run: Box::new(|world: &mut LifecycleWorld| {
                world
                    .coord
                    .register_work("task", "w1", None, "ref", None, "local", None)
                    .unwrap();
            }),
        },
        Step::Do {
            name: "evaluate",
            run: Box::new(|world: &mut LifecycleWorld| {
                assert!(
                    !world.coord.evaluate("w1").unwrap(),
                    "missing dependency blocks eligibility"
                );
            }),
        },
        Step::Capture {
            label: "work",
            run: Box::new(|world: &mut LifecycleWorld| world.coord.inspect_work("w1").unwrap()),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &LifecycleWorld, captures| {
        AnalysisInspections {
            lifecycle_work: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S7 runs");
    assert_eq!(output.header.session_id, "sim-7");
    let view: &LifecycleWorkInspection = output.captures[0]
        .value
        .value
        .as_ref()
        .expect("work exists");
    assert_eq!(view.state, app_model::lifecycle::WorkState::Waiting);
    assert_eq!(
        view.waiting_reason,
        Some(app_model::lifecycle::WaitingReason::Dependency)
    );

    let waiting = finding(&output, "lifecycle_waiting");
    assert_eq!(waiting.certainty, Certainty::Confirmed);
    assert_eq!(waiting.conclusion, "dependency");
}

// --- S11: foreign-session record excluded from analysis ---

struct ForeignWorld {
    foreign: DiagnosticsHandle,
}

#[test]
fn s11_foreign_session_record_is_excluded_and_reported_unknown() {
    let mut scenario: Scenario<ForeignWorld, String> = Scenario::new(
        11,
        Box::new(|env: &mut SimEnv| {
            // Mis-wired host: a second session feeds the sim
            // session's bounded feed.
            let foreign = DiagnosticsHandle::new(
                SessionConfig {
                    kind: SessionKind::Simulation,
                    level: Level::Light,
                    stamp_source: Arc::new(ManualStampSource::new(0)),
                    id_source: Arc::new(FixedSessionIdSource::new("foreign-session")),
                    build: BuildIdentity::default(),
                },
                env.feed.clone() as Arc<dyn DiagnosticSink>,
            );
            ForeignWorld { foreign }
        }),
    );
    scenario.steps = vec![Step::Do {
        name: "foreign-record",
        run: Box::new(|world: &mut ForeignWorld| {
            world.foreign.record(
                EvidenceRecord::new(
                    Module::Host,
                    EvidenceKind::Outcome,
                    "succeeded",
                    EvidenceDetail::Host(HostEvidence {
                        operation: "foreign_op",
                        category_code: "repository",
                        changed_key_codes: vec![],
                    }),
                )
                .with_outcome(Outcome::Succeeded),
            );
        }),
    }];

    let output = run(scenario).expect("S11 runs");
    assert_eq!(output.header.session_id, "sim-11");
    assert_eq!(output.evidence.len(), 1);
    assert_eq!(
        output.evidence[0].stamp.session_id.as_ref(),
        "foreign-session"
    );
    assert_eq!(output.findings.len(), 1);
    let mismatch = &output.findings[0];
    assert_eq!(mismatch.code, "session_mismatch");
    assert_eq!(mismatch.certainty, Certainty::Unknown);
    assert_eq!(mismatch.unknowns.len(), 1);
    assert_eq!(mismatch.unknowns[0].reason, UnknownReason::SessionMismatch);
}

// --- H2: remaining scenarios (S2, S4, S6, S8, S9, S12) ---

fn host_succeeded(operation: &'static str) -> EvidenceRecord {
    EvidenceRecord::new(
        Module::Host,
        EvidenceKind::Outcome,
        "succeeded",
        EvidenceDetail::Host(HostEvidence {
            operation,
            category_code: "repository",
            changed_key_codes: vec![],
        }),
    )
    .with_outcome(Outcome::Succeeded)
}

// --- S2: deferral evidence evicted before analysis ---

struct EvictWorld {
    manager: QueryManager<GreetingSource, &'static str>,
    query: ObservableQuery<String>,
    handle: DiagnosticsHandle,
}

#[test]
fn s2_evicted_deferral_evidence_yields_possible_with_evicted_unknown() {
    let mut scenario = Scenario::new(
        2,
        Box::new(|env: &mut SimEnv| {
            let source = Arc::new(GreetingSource {
                values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
            });
            let manager = QueryManager::new(source, ChangeBus::new());
            manager.set_diagnostics(env.handle.clone());
            let query = manager.observe(GreetingQuery);
            EvictWorld {
                manager,
                query,
                handle: env.handle.clone(),
            }
        }),
    );
    scenario.feed_capacity = 2;
    scenario.steps = vec![
        Step::Do {
            name: "load-initial",
            run: Box::new(|world: &mut EvictWorld| world.manager.load_initial()),
        },
        Step::AdvanceTime { delta_ms: 50 },
        Step::Do {
            name: "defer-refresh",
            run: Box::new(|world: &mut EvictWorld| {
                let token = world.query.begin_refresh();
                world.query.defer_refresh(
                    token,
                    Problem::RefreshDeferred,
                    Recovery::AutoWhenOnline,
                );
            }),
        },
        Step::Do {
            name: "saturate-feed",
            run: Box::new(|world: &mut EvictWorld| {
                world.handle.record(host_succeeded("saturate_a"));
                world.handle.record(host_succeeded("saturate_b"));
            }),
        },
        Step::Capture {
            label: "query",
            run: Box::new(|world: &mut EvictWorld| world.query.inspect()),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &EvictWorld, captures| {
        AnalysisInspections {
            query: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S2 runs");
    assert_eq!(output.header.session_id, "sim-2");
    // Retained window holds only the two saturating host records:
    // ready(0), refreshing(1) and refresh_deferred(2) are evicted.
    assert_eq!(output.evidence.len(), 2);
    let seqs: Vec<u64> = output.evidence.iter().map(|r| r.stamp.seq).collect();
    assert_eq!(seqs, vec![3, 4]);
    assert!(
        output.evidence.iter().all(|r| r.module == Module::Host),
        "no query deferral record may survive in the window"
    );
    assert_eq!(output.counters.received, 5);
    assert_eq!(output.counters.evicted, 3);
    assert_eq!(output.counters.rejected, 0);
    assert_eq!(
        output.captures[0].value.value.problem,
        Problem::RefreshDeferred
    );

    assert_eq!(output.findings.len(), 1);
    let deferred = &output.findings[0];
    assert_eq!(deferred.code, "query_refresh_deferred");
    assert_eq!(deferred.certainty, Certainty::Possible);
    assert_eq!(deferred.temporal, TemporalScope::CurrentState);
    assert_eq!(deferred.conclusion, "refresh_deferred");
    assert_eq!(
        deferred.unknowns,
        vec![Unknown {
            missing: "query_deferral_evidence",
            reason: UnknownReason::EvidenceEvicted,
        }]
    );
}

// --- S4/S12: torn delivery/readiness captures ---

enum BundleSnap {
    Delivery(InspectionResult<Option<DeliveryInspection>>),
    Readiness(InspectionResult<app_model::readiness::ReadinessSnapshot>),
}

fn torn_bundle_scenario(seed: u64, ready_begins: usize) -> Scenario<DeliveryWorld, BundleSnap> {
    let mut scenario = Scenario::new(
        seed,
        Box::new(move |env: &mut SimEnv| {
            let mut ready = app_model::readiness::ReadinessCoordinator::new();
            for _ in 0..ready_begins {
                let _ = ready.begin_scope("tenant");
            }
            DeliveryWorld {
                store: MemDeliveryStore::default(),
                handle: env.handle.clone(),
                scope: RecordScope::namespace("tenant", 1),
                claim: None,
                ready,
            }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "enqueue-and-claim",
            run: Box::new(|world: &mut DeliveryWorld| world.enqueue_and_claim()),
        },
        Step::Capture {
            label: "delivery",
            run: Box::new(|world: &mut DeliveryWorld| {
                BundleSnap::Delivery(
                    world
                        .coordinator()
                        .inspect("op1", &world.scope.clone())
                        .unwrap(),
                )
            }),
        },
        Step::Do {
            name: "stamp-between-captures",
            run: Box::new(|world: &mut DeliveryWorld| {
                world.handle.record(host_succeeded("between"));
            }),
        },
        Step::Capture {
            label: "readiness",
            run: Box::new(|world: &mut DeliveryWorld| {
                BundleSnap::Readiness(InspectionResult::new(
                    world.ready.snapshot().clone(),
                    Consistency::PerModuleAtomic,
                    Some(world.handle.watermark()),
                ))
            }),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &DeliveryWorld, captures| {
        let mut inspections = AnalysisInspections::default();
        for capture in captures {
            match &capture.value {
                BundleSnap::Delivery(delivery) => inspections.delivery = Some(delivery.clone()),
                BundleSnap::Readiness(readiness) => inspections.readiness = Some(readiness.clone()),
            }
        }
        inspections
    }));
    scenario
}

fn bundle_delivery_at_seq(output: &ScenarioOutput<BundleSnap>) -> Option<u64> {
    match &output.captures[0].value {
        BundleSnap::Delivery(delivery) => delivery.at_seq(),
        BundleSnap::Readiness(_) => panic!("first capture must be delivery"),
    }
}

fn bundle_readiness_at_seq(output: &ScenarioOutput<BundleSnap>) -> Option<u64> {
    match &output.captures[1].value {
        BundleSnap::Readiness(readiness) => readiness.at_seq(),
        BundleSnap::Delivery(_) => panic!("second capture must be readiness"),
    }
}

#[test]
fn s4_torn_watermarks_yield_possible_stale_with_inconsistent_bundle() {
    let output = run(torn_bundle_scenario(4, 2)).expect("S4 runs");
    assert_eq!(output.header.session_id, "sim-4");
    let reasons: Vec<&str> = output.evidence.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["enqueued", "claimed", "succeeded"]);
    assert_eq!(bundle_delivery_at_seq(&output), Some(2));
    assert_eq!(bundle_readiness_at_seq(&output), Some(3));

    assert_eq!(output.findings.len(), 1);
    let stale = &output.findings[0];
    assert_eq!(stale.code, "delivery_claim_stale");
    assert_eq!(stale.certainty, Certainty::Possible);
    assert_eq!(
        stale.unknowns,
        vec![Unknown {
            missing: "consistent_capture",
            reason: UnknownReason::InconsistentBundle,
        }]
    );
    assert_eq!(stale.subject.scope.as_ref().unwrap().generation, 2);
}

#[test]
fn s12_equal_generations_with_torn_watermarks_produce_no_stale_finding() {
    let output = run(torn_bundle_scenario(12, 1)).expect("S12 runs");
    assert_eq!(output.header.session_id, "sim-12");
    assert_eq!(bundle_delivery_at_seq(&output), Some(2));
    assert_ne!(
        bundle_delivery_at_seq(&output),
        bundle_readiness_at_seq(&output),
        "the bundle is misaligned"
    );
    let delivery_generation = match &output.captures[0].value {
        BundleSnap::Delivery(delivery) => match &delivery.value.as_ref().unwrap().scope {
            RecordScope::Namespace { generation, .. } => *generation,
            other => panic!("expected namespace scope, got {other:?}"),
        },
        BundleSnap::Readiness(_) => panic!("first capture must be delivery"),
    };
    let readiness_generation = match &output.captures[1].value {
        BundleSnap::Readiness(readiness) => readiness
            .value
            .scope
            .as_ref()
            .expect("readiness scope")
            .generation(),
        BundleSnap::Delivery(_) => panic!("second capture must be readiness"),
    };
    assert_eq!(delivery_generation, readiness_generation);

    assert!(
        output
            .findings
            .iter()
            .all(|f| f.code != "delivery_claim_stale"),
        "equal generations must produce no stale finding, got {:?}",
        output.findings
    );
    assert!(
        output.findings.is_empty(),
        "no other rule fires at NotStarted certainty: {:?}",
        output.findings
    );
}

// --- S6: delivery contradiction from torn captures across purge/re-enqueue ---

#[test]
fn s6_torn_captures_across_purge_reenqueue_yield_unknown_contradiction() {
    let mut scenario = Scenario::new(
        6,
        Box::new(|env: &mut SimEnv| DeliveryWorld {
            store: MemDeliveryStore::default(),
            handle: env.handle.clone(),
            scope: RecordScope::namespace("tenant", 1),
            claim: None,
            ready: app_model::readiness::ReadinessCoordinator::new(),
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "enqueue-and-claim",
            run: Box::new(|world: &mut DeliveryWorld| world.enqueue_and_claim()),
        },
        Step::Do {
            name: "attempt-applied",
            run: Box::new(|world: &mut DeliveryWorld| {
                let claim = world.claim.clone().expect("claimed");
                world
                    .coordinator()
                    .attempt(&claim, 10, |_| TransportOutcome::Applied)
                    .unwrap();
            }),
        },
        Step::Capture {
            label: "delivery-completed",
            run: Box::new(|world: &mut DeliveryWorld| {
                let scope = world.scope.clone();
                world.coordinator().inspect("op1", &scope).unwrap()
            }),
        },
        Step::Do {
            name: "purge-finished",
            run: Box::new(|world: &mut DeliveryWorld| {
                let scope = world.scope.clone();
                assert!(
                    world.coordinator().purge_finished("op1", &scope).unwrap(),
                    "completed operation purges"
                );
            }),
        },
        Step::Do {
            name: "re-enqueue-and-claim",
            run: Box::new(|world: &mut DeliveryWorld| world.enqueue_and_claim()),
        },
        Step::Do {
            name: "attempt-terminal-boom",
            run: Box::new(|world: &mut DeliveryWorld| {
                let claim = world.claim.clone().expect("re-claimed");
                world
                    .coordinator()
                    .attempt(&claim, 10, |_| TransportOutcome::Terminal { code: "boom" })
                    .unwrap();
            }),
        },
    ];
    scenario.analyze_with = Some(Box::new(|_world: &DeliveryWorld, captures| {
        AnalysisInspections {
            delivery: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));

    let output = run(scenario).expect("S6 runs");
    assert_eq!(output.header.session_id, "sim-6");
    let early = output.captures[0]
        .value
        .value
        .clone()
        .expect("completed operation");
    assert_eq!(early.certainty, ExternalCertainty::CertainApplied);
    assert!(early.completed);

    let completed = output
        .evidence
        .iter()
        .find(|r| r.reason_code == "completed")
        .expect("earlier completed record");
    assert_eq!(completed.outcome, Some(Outcome::Succeeded));
    let failed = output
        .evidence
        .iter()
        .find(|r| {
            r.outcome == Some(Outcome::Failed) && r.entity.operation_id.as_deref() == Some("op1")
        })
        .expect("later failed record");
    assert_eq!(failed.reason_code, "boom");

    assert_eq!(output.findings.len(), 1);
    let contradiction = &output.findings[0];
    assert_eq!(contradiction.code, "delivery_contradiction");
    assert_eq!(contradiction.certainty, Certainty::Unknown);
    assert_eq!(contradiction.temporal, TemporalScope::CurrentState);
    assert_eq!(contradiction.conclusion, "contradictory_certainty");
    assert_eq!(
        contradiction.unknowns,
        vec![Unknown {
            missing: "consistent_authoritative_state",
            reason: UnknownReason::InconsistentBundle,
        }]
    );
}

// --- S8: server-truth fingerprint conflict ---

use app_model::server_truth::{
    ApplyMode, AuthorityKind, AuthorityRecord, ConflictClass, Envelope, MutationKind,
    ReceiveOutcome, SERVER_CONTRACT, ServerOpStateKind, ServerTruth,
    ServerTruthOperationInspection, UaGuarantee,
};

struct ServerWorld {
    srv: ServerTruth,
    scope: RecordScope,
}

fn server_intent(scope: &RecordScope, payload: &str) -> DeliveryIntent {
    DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: payload.to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    }
}

fn server_envelope(scope: &RecordScope, title: &str) -> Envelope {
    Envelope {
        scope: scope.clone(),
        operation_id: "op1".to_string(),
        fact_class: "doc".to_string(),
        entity_id: "d1".to_string(),
        base_version: None,
        client_seq: None,
        contract: SERVER_CONTRACT,
        kind: MutationKind::Put {
            fields: BTreeMap::from([("t".to_string(), title.to_string())]),
        },
    }
}

#[test]
fn s8_fingerprint_conflict_is_confirmed_terminal_finding() {
    let mut scenario: Scenario<
        ServerWorld,
        InspectionResult<Option<ServerTruthOperationInspection>>,
    > = Scenario::new(
        8,
        Box::new(|env: &mut SimEnv| {
            let srv = ServerTruth::new("test/server");
            srv.register_class(
                AuthorityRecord {
                    fact_class: "doc".to_string(),
                    origination: AuthorityKind::Client,
                    acceptance: AuthorityKind::Server,
                    versioning: AuthorityKind::Server,
                    conflict_class: ConflictClass::RejectOnConflict,
                    deletion_allowed: true,
                    apply_mode: ApplyMode::SyncApply,
                    art_eligible: false,
                    ua_guarantee: UaGuarantee::Strong,
                },
                None,
            )
            .unwrap();
            srv.set_diagnostics(env.handle.clone());
            let scope = RecordScope::namespace("tenant-a", 1);
            srv.grant("alice", scope.clone());
            ServerWorld { srv, scope }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "receive-p1",
            run: Box::new(|world: &mut ServerWorld| {
                let outcome = world.srv.receive(
                    &server_intent(&world.scope, "p1"),
                    &server_envelope(&world.scope, "a"),
                );
                assert!(matches!(
                    outcome,
                    ReceiveOutcome::Applied {
                        duplicate: false,
                        ..
                    }
                ));
            }),
        },
        Step::Do {
            name: "receive-duplicate-p1",
            run: Box::new(|world: &mut ServerWorld| {
                let outcome = world.srv.receive(
                    &server_intent(&world.scope, "p1"),
                    &server_envelope(&world.scope, "a"),
                );
                assert!(matches!(
                    outcome,
                    ReceiveOutcome::Applied {
                        duplicate: true,
                        ..
                    }
                ));
            }),
        },
        Step::Do {
            name: "receive-conflicting-p2",
            run: Box::new(|world: &mut ServerWorld| {
                let outcome = world.srv.receive(
                    &server_intent(&world.scope, "p2"),
                    &server_envelope(&world.scope, "a"),
                );
                assert_eq!(
                    outcome,
                    ReceiveOutcome::Terminal {
                        code: "fingerprint_mismatch".to_string(),
                        definitive: true,
                    }
                );
            }),
        },
        Step::Capture {
            label: "operation",
            run: Box::new(|world: &mut ServerWorld| {
                world
                    .srv
                    .inspect_operation("alice", &world.scope, "op1")
                    .unwrap()
            }),
        },
    ];

    let output = run(scenario).expect("S8 runs");
    assert_eq!(output.header.session_id, "sim-8");
    let reasons: Vec<&str> = output.evidence.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["applied", "duplicate", "terminal"]);
    let terminal = &output.evidence[2];
    assert_eq!(terminal.outcome, Some(Outcome::Failed));
    match &terminal.detail {
        EvidenceDetail::ServerTruth(detail) => {
            assert_eq!(detail.server_code.as_deref(), Some("fingerprint_mismatch"));
            assert_eq!(detail.definitive, Some(true));
            assert_eq!(detail.conflict_class, Some(ConflictClass::RejectOnConflict));
        }
        other => panic!("expected server-truth detail, got {other:?}"),
    }

    let view = output.captures[0]
        .value
        .value
        .clone()
        .expect("operation exists");
    assert_eq!(view.state, ServerOpStateKind::Applied);
    assert_eq!(view.revision, Some(1));

    assert_eq!(output.findings.len(), 1);
    let terminal_finding = &output.findings[0];
    assert_eq!(terminal_finding.code, "server_truth_terminal");
    assert_eq!(terminal_finding.certainty, Certainty::Confirmed);
    assert_eq!(terminal_finding.temporal, TemporalScope::RecordedDecision);
    assert_eq!(terminal_finding.conclusion, "terminal");
    assert_eq!(
        terminal_finding.finding_id(),
        "server_truth_terminal:op1:v1"
    );
    match &terminal_finding.detail {
        Some(EvidenceDetail::ServerTruth(detail)) => {
            assert_eq!(detail.server_code.as_deref(), Some("fingerprint_mismatch"));
        }
        other => panic!("expected server-truth finding detail, got {other:?}"),
    }
}

// --- S9: fetch admission denied under suspended runtime ---

use app_model::fetch_orchestration::admission::AdmissionDenial;
use app_model::fetch_orchestration::{
    Allowance, ArmPolicy, BucketParams, BudgetDecl, ClockDecl, EngagementConfig,
    EntitlementBinding, ExecutionShape, FetchClass, FetchIdentity, FetchPlanInspection,
    FetchPlannerStateInspection, FinisherKind, Floor, FreshnessClass, InMemoryPlanStore, Planner,
    PlannerConfig, ProbeCost, QueryProbe, RegistrationId, RegistrationRecord, ReservedFloors,
    ScopeIdentity, TriggerKind, TriggerSpec,
};
struct SimProbe;

impl QueryProbe for SimProbe {
    fn current_token(&self) -> u64 {
        1
    }

    fn sample_at_claim(&self) -> (u64, u64) {
        (1, 1)
    }

    fn sample_at_finish(
        &self,
        _expect: &app_model::fetch_orchestration::StampExpectation,
    ) -> app_model::fetch_orchestration::FinishSample {
        app_model::fetch_orchestration::FinishSample {
            status_ready_or_empty: false,
            refreshing: false,
            scope_generation: 0,
            declared_stamp: None,
            seq: 1,
            current_token: 1,
            activation: None,
        }
    }
}

fn sim_budget() -> BudgetDecl {
    BudgetDecl {
        global_cap: 10,
        per_class_caps: [None; 4],
        reserved_floors: ReservedFloors {
            critical: 1,
            foreground: 1,
        },
        bulk_floor: Floor::Slot(1),
        background_floor: Floor::ByteShare(1024),
        small_fetch_allowance: Allowance {
            bytes_per_window: 4096,
            window_ms: 1000,
        },
        buckets: [BucketParams {
            capacity: 100,
            refill_per_ms: 1.0,
        }; 4],
        bootstrap_b_charges: vec![(RegistrationId("b1".to_string()), 2)],
        probe_cost_bound: ProbeCost {
            max_probe_calls_per_turn: 2,
            cost_units_per_call: 1,
        },
        max_wait_ms: [None; 4],
        max_attempts_by_class: [None; 4],
        backoff_ms_by_class: [100; 4],
        backoff_max_ms_by_class: [1000; 4],
    }
}

fn sim_identity(data_key: &str) -> FetchIdentity {
    FetchIdentity {
        scope: ScopeIdentity::Handle {
            namespace: "scope-a".to_string(),
        },
        data_key: data_key.to_string(),
        freshness: FreshnessClass("fresh".to_string()),
    }
}

fn sim_registration(identity: FetchIdentity) -> RegistrationRecord {
    RegistrationRecord {
        identity,
        shape: ExecutionShape::Ordinary,
        definition: WorkDefinition {
            definition_id: "fetch".to_string(),
            version: 1,
            durability: Durability::DurableObligation,
            dependencies: vec![],
            on_attempt_failed: FailureAction::StayWaiting,
            require_completion_evidence: true,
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
            serialization_authority: None,
        },
        triggers: vec![TriggerSpec {
            kind: TriggerKind::Manual,
            gates: vec![],
            ttl_ms: None,
            latch_once: false,
        }],
        depends_on: vec![],
        episode_nonce: 1,
        seq: 1,
        declared_class: FetchClass::Foreground,
        entitlement: EntitlementBinding::NoMappingDeclared,
        stamp_family: None,
        executor_id: None,
        restamp_on_rotate: false,
        finisher: FinisherKind::Planner,
        episode_policy: app_model::fetch_orchestration::EpisodePolicy {
            max_attempts: 3,
            uncertain_disposition:
                app_model::fetch_orchestration::UncertainDisposition::RecoverSafeRetry,
            redrive_b_on_failure: false,
            periodic_refire_episode:
                app_model::fetch_orchestration::PeriodicEpisodeRule::NewEpisodePerRefire,
            backoff_initial_ms: 100,
            backoff_max_ms: 1000,
        },
        critical_deadline_ms: None,
        episode_terminal: false,
    }
}

struct FetchWorld {
    planner: Planner<InMemoryPlanStore, LifeDb>,
    coord: Arc<LifecycleCoordinator<LifeDb>>,
    identity: FetchIdentity,
}

enum FetchSnap {
    State(InspectionResult<FetchPlannerStateInspection>),
    Registrations(InspectionResult<FetchPlanInspection>),
}

#[test]
fn s9_suspended_runtime_admission_denied_is_confirmed() {
    let mut scenario = Scenario::new(
        9,
        Box::new(|env: &mut SimEnv| {
            let life = Arc::new(LifeDb::default());
            let coord =
                Arc::new(LifecycleCoordinator::new(life.clone()).with_instance_id("sim-instance"));
            coord.runtime_started();
            let identity = sim_identity("k1");
            let config = PlannerConfig {
                engagement: EngagementConfig {
                    expire_interval_ms: 50,
                    min_arm_lease_ms: 100,
                    token_poll_interval_ms: 100,
                    anchor_enumeration_interval_ms: 100,
                    orphan_scan_interval_ms: 100,
                    finish_observation_interval_ms: 100,
                    arm_lease_ms: [100; 4],
                    arm_policy: ArmPolicy {
                        max_arms_per_turn: 4,
                        max_bytes_per_turn: 1 << 20,
                    },
                },
                budget: sim_budget(),
                clock: env.fetch_clock.clone(),
                load_executor: None,
                transfer_executor: None,
                query_probes: vec![(identity.clone(), Arc::new(SimProbe) as Arc<dyn QueryProbe>)],
                entitlement_probe: None,
                handle_currency: None,
                signal_probe: None,
                declared_local_baseline: vec![],
                scope_invalidater: None,
                clock_decl: ClockDecl {
                    initial_virtual_origin_ms: 0,
                    elections: vec![],
                },
                blob_store: None,
                host_finisher: None,
                fetch_policy: None,
            };
            let planner = Planner::new(
                coord.clone(),
                Arc::new(InMemoryPlanStore::new()),
                life,
                config,
            )
            .unwrap();
            planner.set_diagnostics(env.handle.clone());
            FetchWorld {
                planner,
                coord,
                identity,
            }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "engage",
            run: Box::new(|world: &mut FetchWorld| {
                world.planner.engage(None).unwrap();
            }),
        },
        Step::Do {
            name: "register",
            run: Box::new(|world: &mut FetchWorld| {
                world
                    .planner
                    .register(sim_registration(world.identity.clone()))
                    .unwrap();
            }),
        },
        Step::Do {
            name: "suspend-and-notify",
            run: Box::new(|world: &mut FetchWorld| {
                world.coord.runtime_suspended();
                assert!(
                    world
                        .planner
                        .notify_trigger(&world.identity, &TriggerKind::Manual)
                        .unwrap(),
                    "manual trigger latches"
                );
            }),
        },
        Step::Do {
            name: "turn-denied",
            run: Box::new(|world: &mut FetchWorld| {
                world.planner.turn().unwrap();
            }),
        },
        Step::Capture {
            label: "planner-state",
            run: Box::new(|world: &mut FetchWorld| FetchSnap::State(world.planner.inspect_state())),
        },
        Step::Capture {
            label: "registrations",
            run: Box::new(|world: &mut FetchWorld| {
                FetchSnap::Registrations(world.planner.inspect_registrations(10).unwrap())
            }),
        },
    ];

    let output = run(scenario).expect("S9 runs");
    assert_eq!(output.header.session_id, "sim-9");
    assert!(
        output
            .evidence
            .iter()
            .all(|r| r.reason_code != "not_engaged"),
        "no pre-engagement rejection records may be generated"
    );
    assert!(
        output.evidence.iter().all(|r| r.reason_code != "admitted"),
        "no admitted record under suspension"
    );
    let denied = output
        .evidence
        .iter()
        .find(|r| r.reason_code == "runtime_suspended_denied")
        .expect("suspended-runtime denial record");
    assert_eq!(denied.module, Module::Fetch);
    assert_eq!(denied.kind, EvidenceKind::GateRejected);
    assert_eq!(denied.outcome, Some(Outcome::Rejected));
    match &denied.detail {
        EvidenceDetail::Fetch(detail) => {
            assert_eq!(detail.phase, app_model::diagnostics::FetchPhase::Denied);
            assert_eq!(detail.denial, Some(AdmissionDenial::RuntimeSuspendedDenied));
            assert_eq!(detail.effective_class, Some(FetchClass::Foreground));
        }
        other => panic!("expected fetch detail, got {other:?}"),
    }
    let registration_id = denied
        .entity
        .operation_id
        .clone()
        .expect("denial carries the registration id");

    let (state, registrations) = match (&output.captures[0].value, &output.captures[1].value) {
        (FetchSnap::State(state), FetchSnap::Registrations(registrations)) => {
            (state, registrations)
        }
        _ => panic!("capture order must be state then registrations"),
    };
    assert!(state.value.engaged);
    assert_eq!(registrations.value.total_count, 1);
    assert_eq!(registrations.value.registrations.len(), 1);
    assert_eq!(
        registrations.value.registrations[0].declared_class,
        FetchClass::Foreground
    );
    assert_eq!(
        registrations.value.registrations[0].registration_id,
        registration_id
    );

    assert_eq!(output.findings.len(), 1);
    let denied_finding = &output.findings[0];
    assert_eq!(denied_finding.code, "fetch_admission_denied");
    assert_eq!(denied_finding.certainty, Certainty::Confirmed);
    assert_eq!(denied_finding.temporal, TemporalScope::RecordedDecision);
    assert_eq!(denied_finding.conclusion, "runtime_suspended_denied");
    assert_eq!(
        denied_finding.subject.operation_id.as_deref(),
        Some(registration_id.as_str())
    );
    match &denied_finding.detail {
        Some(EvidenceDetail::Fetch(detail)) => {
            assert_eq!(detail.denial, Some(AdmissionDenial::RuntimeSuspendedDenied));
        }
        other => panic!("expected fetch finding detail, got {other:?}"),
    }
}
