//! Phase 6 boundary proof (Module 9 §11.4): a second, independent
//! host adapter wired only through public `app-model` APIs —
//! `CommandExecutor` + `QueryManager` sharing one diagnostic
//! session over one `BoundedFeedSink`. This is the authoritative
//! contract proof; the sample app is example usage only
//! (docs/module9-diagnostics-contract.md §2/§11.9).
//!
//! Scenario: a command commits a note, the host publishes the
//! changed key (repository role), the query reloads and shows it,
//! then a refresh defers offline-style with data retained. The
//! same scenario runs with diagnostics absent, noop, and on —
//! application outcomes must be identical; only evidence differs.

use app_model::command::{
    Command, CommandContext, CommandExecutor, CommandId, CommandOutcome, CommandRuntime,
    CommandScope, Mutation, MutationError, OutboxRecord, Rejection,
};
use app_model::diagnostics::{
    BoundedFeedSink, DiagnosticSink, DiagnosticsHandle, EvidenceRecord, Level, LossCounters,
    ManualStampSource, SessionConfig,
};
use app_model::query::{ChangeBus, Problem, Query, QueryManager, Recovery};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct SharedDb {
    map: Mutex<BTreeMap<String, String>>,
}

impl CommandRuntime for SharedDb {
    type Tx = BTreeMap<String, String>;
    type Key = &'static str;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        let map = self.map.lock().unwrap();
        Ok(map.contains_key(&applied_key(operation_id))
            || map.contains_key(&outbox_key(operation_id)))
    }

    fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = self.map.lock().unwrap().clone();
        let out = f(&mut tx)?;
        *self.map.lock().unwrap() = tx;
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.contains_key(&applied_key(operation_id))
            || tx.contains_key(&outbox_key(operation_id)))
    }

    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.insert(applied_key(operation_id), "1".to_string());
        Ok(())
    }

    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        tx.insert(outbox_key(&record.operation_id), record.payload);
        Ok(())
    }
}

fn applied_key(operation_id: &str) -> String {
    format!("applied:{operation_id}")
}

fn outbox_key(operation_id: &str) -> String {
    format!("outbox:{operation_id}")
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

struct NoteQuery;

impl Query<SharedDb, &'static str> for NoteQuery {
    type Output = String;

    fn dependencies(&self) -> Vec<&'static str> {
        vec!["notes"]
    }

    fn identity(&self) -> Option<&'static str> {
        Some("note")
    }

    fn execute(&self, source: &SharedDb) -> Result<Option<String>, String> {
        Ok(source.map.lock().unwrap().get("note").cloned())
    }
}

struct PanicSink;

impl DiagnosticSink for PanicSink {
    fn record(&self, _record: EvidenceRecord) {
        panic!("sink exploded");
    }
}

enum Mode {
    None,
    Noop,
    Feed { capacity: usize },
    Panic,
}

struct ScenarioOutput {
    outcome: String,
    snapshot_data: Option<String>,
    availability_code: &'static str,
    records: Vec<EvidenceRecord>,
    counters: Option<LossCounters>,
    header_session_id: Option<String>,
}

fn run_scenario(mode: Mode) -> ScenarioOutput {
    let db = Arc::new(SharedDb::default());
    let (sink, handle) = match &mode {
        Mode::None => (None, None),
        Mode::Noop => (
            None,
            Some(DiagnosticsHandle::new(
                SessionConfig::test(Level::Light),
                Arc::new(app_model::diagnostics::NoopSink),
            )),
        ),
        Mode::Panic => (
            None,
            Some(DiagnosticsHandle::new(
                SessionConfig::test(Level::Light),
                Arc::new(PanicSink),
            )),
        ),
        Mode::Feed { capacity } => {
            let source = Arc::new(ManualStampSource::fixed(0));
            let config = SessionConfig {
                kind: app_model::diagnostics::SessionKind::Test,
                level: Level::Light,
                stamp_source: source,
                id_source: Arc::new(app_model::diagnostics::FixedSessionIdSource::new(
                    "boundary-session",
                )),
                build: app_model::diagnostics::BuildIdentity::default(),
            };
            let probe = DiagnosticsHandle::new(
                SessionConfig {
                    kind: config.kind,
                    level: config.level,
                    stamp_source: Arc::clone(&config.stamp_source),
                    id_source: Arc::clone(&config.id_source),
                    build: config.build.clone(),
                },
                Arc::new(app_model::diagnostics::NoopSink),
            );
            let sink = Arc::new(BoundedFeedSink::new(probe.header().clone(), *capacity));
            let handle = DiagnosticsHandle::new(config, sink.clone());
            (Some(sink), Some(handle))
        }
    };

    let bus = ChangeBus::new();
    let manager = QueryManager::new(db.clone(), bus.clone());
    if let Some(handle) = &handle {
        manager.set_diagnostics(handle.clone());
    }
    let mut exec = CommandExecutor::new(&*db);
    if let Some(handle) = &handle {
        exec = exec.with_diagnostic_handle(handle.clone());
    }

    let query = manager.observe(NoteQuery);
    let ctx = CommandContext::new(1, CommandScope::namespace("host", 1));
    let outcome = exec.execute(&SaveNote, &"hello".to_string(), &ctx);
    // Host publication after commit (the repository role).
    bus.publish(vec!["notes"]);

    let token = query.begin_refresh();
    query.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);

    let snapshot = query.snapshot();
    let (records, counters, header_session_id) = match &sink {
        Some(sink) => {
            let snap = sink.snapshot();
            (
                snap.records,
                Some(snap.counters),
                Some(snap.header.session_id),
            )
        }
        None => (Vec::new(), None, None),
    };

    ScenarioOutput {
        outcome: match &outcome {
            CommandOutcome::Committed { delivery, .. } => {
                format!("committed:{delivery:?}")
            }
            CommandOutcome::Rejected(r) => format!("rejected:{}", r.code),
            CommandOutcome::Failed(f) => format!("failed:{}", f.code),
        },
        snapshot_data: snapshot.data.clone(),
        availability_code: snapshot.availability.code(),
        records,
        counters,
        header_session_id,
    }
}

#[test]
fn boundary_parity_and_shared_session_ordering() {
    let none = run_scenario(Mode::None);
    let noop = run_scenario(Mode::Noop);
    let on = run_scenario(Mode::Feed { capacity: 16 });

    for output in [&none, &noop, &on] {
        assert_eq!(output.outcome, "committed:Enqueued");
        assert_eq!(output.snapshot_data.as_deref(), Some("hello"));
        assert_eq!(output.availability_code, "full");
    }
    assert!(none.records.is_empty());
    assert!(noop.records.is_empty());

    // One session, both producers, commit-ordered evidence.
    let reasons: Vec<&str> = on.records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec![
            "started",
            "enqueued",
            "ready",
            "refreshing",
            "refresh_deferred"
        ]
    );
    let modules: Vec<&str> = on.records.iter().map(|r| r.module.code()).collect();
    assert_eq!(
        modules,
        vec!["command", "command", "query", "query", "query"]
    );
    let sessions: HashSet<&str> = on
        .records
        .iter()
        .map(|r| r.stamp.session_id.as_ref())
        .collect();
    assert_eq!(sessions, HashSet::from(["boundary-session"]));
    assert_eq!(on.header_session_id.as_deref(), Some("boundary-session"));
    let seqs: Vec<u64> = on.records.iter().map(|r| r.stamp.seq).collect();
    assert_eq!(seqs, vec![0, 1, 2, 3, 4]);
    assert_eq!(
        on.records[1].entity.operation_id.as_deref(),
        Some("ns:host:gen:1:note:hello")
    );
    assert!(
        on.records[2..]
            .iter()
            .all(|r| r.entity.query_label == Some("note"))
    );
    assert_eq!(
        on.records[4].outcome,
        Some(app_model::diagnostics::Outcome::Deferred)
    );
    let counters = on.counters.unwrap();
    assert_eq!(counters.received, 5);
    assert_eq!(counters.rejected, 0);
    assert_eq!(counters.evicted, 0);
}

#[test]
fn boundary_eviction_changes_no_outcome() {
    let on = run_scenario(Mode::Feed { capacity: 2 });
    assert_eq!(on.outcome, "committed:Enqueued");
    assert_eq!(on.snapshot_data.as_deref(), Some("hello"));
    let seqs: Vec<u64> = on.records.iter().map(|r| r.stamp.seq).collect();
    assert_eq!(seqs, vec![3, 4]);
    let counters = on.counters.unwrap();
    assert_eq!(counters.received, 5);
    assert_eq!(counters.evicted, 3);
    assert_eq!(counters.rejected, 0);
    assert_eq!(on.header_session_id.as_deref(), Some("boundary-session"));
}

#[test]
fn boundary_panicking_sink_changes_no_outcome() {
    let panicked = run_scenario(Mode::Panic);
    assert_eq!(panicked.outcome, "committed:Enqueued");
    assert_eq!(panicked.snapshot_data.as_deref(), Some("hello"));
    assert_eq!(panicked.availability_code, "full");
}

// --- Phase 8: lifecycle producer, same shared-session pattern ---

use app_model::lifecycle::{
    AttemptOutcome as LifecycleAttemptOutcome, ClosurePolicy, DataMode, DependencyFailure,
    DependencyMode, Durability, FailureAction, LifecycleCoordinator, LifecycleError,
    LifecycleStore, LifecycleTx, ScopeLifecycle, SourceEventKey, UncertainOutcomePolicy,
    VersionMismatchPolicy, WorkDefinition,
};
use std::collections::HashMap;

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

    fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>,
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

#[test]
fn lifecycle_producer_shares_session_through_public_api() {
    let sink = Arc::new(BoundedFeedSink::new(
        DiagnosticsHandle::new(
            SessionConfig::test(Level::Light),
            Arc::new(app_model::diagnostics::NoopSink),
        )
        .header()
        .clone(),
        16,
    ));
    let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink.clone());
    let coord =
        LifecycleCoordinator::new(Arc::new(LifeDb::default())).with_diagnostic_handle(handle);
    coord.register_definition(WorkDefinition {
        definition_id: "task".to_string(),
        version: 1,
        durability: Durability::DurableObligation,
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
    });

    let registration = coord
        .register_work(
            "task",
            "w1",
            Some(SourceEventKey::new("inbox", "evt-9")),
            "SECRET-REF",
            None,
            "local",
            None,
        )
        .unwrap();
    assert!(registration.created);
    assert!(coord.evaluate("w1").unwrap());
    let attempt = coord.claim_attempt("w1", "exec-1", "att-1", 1000).unwrap();
    coord
        .mark_running("att-1", "exec-1", attempt.ownership_generation)
        .unwrap();
    let finished = coord
        .finish_attempt(
            "att-1",
            "exec-1",
            attempt.ownership_generation,
            LifecycleAttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
    assert_eq!(
        finished.state,
        app_model::lifecycle::WorkState::ResolvedCompleted
    );

    let snap = sink.snapshot();
    let reasons: Vec<&str> = snap.records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec!["registered", "eligible", "claimed", "running", "completed"]
    );
    assert!(
        snap.records
            .iter()
            .all(|r| r.module == app_model::diagnostics::Module::Lifecycle)
    );
    assert!(
        snap.records
            .iter()
            .all(|r| r.stamp.session_id.as_ref() == snap.header.session_id)
    );
    assert_eq!(
        snap.records[0]
            .entity
            .source_event
            .as_ref()
            .unwrap()
            .event_id,
        "evt-9"
    );
    assert_eq!(snap.counters.received, 5);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(snap.counters.evicted, 0);

    // Phase 12c: redacted public inspection over the same session.
    let inspected = coord.inspect_work("w1").unwrap();
    assert_eq!(
        inspected.consistency,
        app_model::diagnostics::Consistency::WithinTx
    );
    assert_eq!(inspected.session_id(), Some("test-session"));
    assert_eq!(inspected.at_seq(), Some(5));
    let view = inspected.value.expect("work exists");
    assert_eq!(
        view.state,
        app_model::lifecycle::WorkState::ResolvedCompleted
    );
    assert_eq!(view.ownership_generation, 1);
    assert!(
        !format!("{view:?}").contains("SECRET-REF"),
        "payload_ref must never project: {view:?}"
    );
    let attempt_view = coord.inspect_attempt("att-1").unwrap().value.unwrap();
    assert_eq!(attempt_view.executor_id, "exec-1");
    assert_eq!(
        attempt_view.outcome,
        Some(LifecycleAttemptOutcome::Succeeded)
    );
}

// --- Phase 12d: fetch planner inspection through public APIs ---

use app_model::fetch_orchestration::{
    Allowance, ArmPolicy, BucketParams, BudgetDecl, Clock, ClockDecl, EngagementConfig,
    EntitlementBinding, ExecutionShape, FetchClass, FetchIdentity, FinisherKind, Floor,
    FreshnessClass, InMemoryPlanStore, PlanStore, PlanTx, Planner, PlannerConfig, ProbeCost,
    QueryProbe, RegistrationId, RegistrationRecord, ReservedFloors, ScopeIdentity,
    StampExpectation, TriggerKind, TriggerSpec,
};
use std::sync::Arc as StdArc;
use std::sync::Mutex as StdMutex;

struct TestClock(StdMutex<i64>);

impl Clock for TestClock {
    fn monotonic_ms(&self) -> i64 {
        *self.0.lock().unwrap()
    }

    fn wall_ms(&self) -> i64 {
        *self.0.lock().unwrap()
    }
}

struct TestProbe;

impl QueryProbe for TestProbe {
    fn current_token(&self) -> u64 {
        1
    }

    fn sample_at_claim(&self) -> (u64, u64) {
        (1, 1)
    }

    fn sample_at_finish(
        &self,
        _expect: &StampExpectation,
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

fn test_budget() -> BudgetDecl {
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

fn test_identity(data_key: &str) -> FetchIdentity {
    FetchIdentity {
        scope: ScopeIdentity::Handle {
            namespace: "scope-a".to_string(),
        },
        data_key: data_key.to_string(),
        freshness: FreshnessClass("fresh".to_string()),
    }
}

fn test_registration(identity: FetchIdentity, seq: u64) -> RegistrationRecord {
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
        seq,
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

#[test]
fn fetch_planner_inspection_visible_publicly() {
    let sink = Arc::new(BoundedFeedSink::new(
        DiagnosticsHandle::new(
            SessionConfig::test(Level::Light),
            Arc::new(app_model::diagnostics::NoopSink),
        )
        .header()
        .clone(),
        16,
    ));
    let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink.clone());
    let life = StdArc::new(LifeDb::default());
    let coord = StdArc::new(LifecycleCoordinator::new(life.clone()));
    coord.runtime_started();
    let plan = StdArc::new(InMemoryPlanStore::new());
    let id1 = test_identity("k1");
    let id2 = test_identity("k2");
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
        budget: test_budget(),
        clock: StdArc::new(TestClock(StdMutex::new(0))),
        load_executor: None,
        transfer_executor: None,
        query_probes: vec![
            (
                id1.clone(),
                StdArc::new(TestProbe) as StdArc<dyn QueryProbe>,
            ),
            (
                id2.clone(),
                StdArc::new(TestProbe) as StdArc<dyn QueryProbe>,
            ),
        ],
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
    let planner = Planner::new(coord.clone(), plan.clone(), life.clone(), config).unwrap();
    planner.set_diagnostics(handle);

    let reg_id = planner.register(test_registration(id1.clone(), 1)).unwrap();
    planner.engage(None).unwrap();

    // Seeded out-of-band record carrying entitlement secrets.
    let mut secret = test_registration(id2.clone(), 2);
    secret.entitlement = EntitlementBinding::Mapped {
        subset: "SECRET-SUBSET".to_string(),
        record_namespace: "SECRET-NS".to_string(),
    };
    plan.transact(|tx| {
        tx.put_registration(&secret)?;
        Ok(())
    })
    .unwrap();

    let state = planner.inspect_state();
    assert!(state.value.engaged);
    assert_eq!(state.session_id(), Some("test-session"));
    assert_eq!(state.at_seq(), Some(2), "registered + engaged stamped");

    let limited = planner.inspect_registrations(1).unwrap();
    assert_eq!(limited.limit, Some(1));
    assert!(limited.truncated);
    assert_eq!(limited.value.total_count, 2);
    assert_eq!(limited.value.registrations[0].registration_id, reg_id.0);

    let all = planner.inspect_registrations(10).unwrap();
    assert_eq!(all.value.registrations.len(), 2);
    assert_eq!(all.value.registrations[0].definition_id, "fetch");
    assert_eq!(
        all.value.registrations[0].declared_class,
        FetchClass::Foreground
    );
    let debug = format!("{:?}", all.value);
    assert!(
        !debug.contains("SECRET-SUBSET"),
        "entitlement subset must never project: {debug}"
    );
    assert!(
        !debug.contains("SECRET-NS"),
        "entitlement namespace must never project"
    );
    assert_eq!(all.value.counters.slots_in_use, [0; 4]);
}
