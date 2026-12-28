//! Public-contract proof for M9 Phase 1: the structural
//! diagnostics surface is usable from outside the crate exactly
//! as producers will use it (docs/module9-diagnostics-contract.md
//! §11). No producers are wired yet; this pins handle stamping,
//! levels, and header behaviour through public APIs only.

use app_model::command::{CommandPhase, DeliveryState};
use app_model::diagnostics::{
    BoundedFeedSink, BuildIdentity, CommandEvidence, DiagnosticSink, DiagnosticsHandle,
    EvidenceDetail, EvidenceKind, EvidenceRecord, HostEvidence, Level, ManualStampSource, Module,
    Outcome, SessionConfig, SessionKind,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct CaptureSink {
    records: Mutex<Vec<EvidenceRecord>>,
}

impl DiagnosticSink for CaptureSink {
    fn record(&self, record: EvidenceRecord) {
        self.records.lock().unwrap().push(record);
    }
}

#[test]
fn handle_stamps_drafts_through_public_api_only() {
    let source = Arc::new(ManualStampSource::new(500));
    let config = SessionConfig {
        kind: SessionKind::Simulation,
        level: Level::Full,
        stamp_source: source.clone(),
        id_source: Arc::new(app_model::diagnostics::FixedSessionIdSource::new("sim-42")),
        build: BuildIdentity {
            app_version: Some("0.3.0".to_string()),
            source_revision: None,
            target: Some("test".to_string()),
        },
    };
    let sink = Arc::new(CaptureSink::default());
    let handle = DiagnosticsHandle::new(config, sink.clone());

    let started = EvidenceRecord::new(
        Module::Command,
        EvidenceKind::Transition,
        "started",
        EvidenceDetail::Command(CommandEvidence {
            command: "save_note",
            phase: CommandPhase::Started,
            delivery: None,
        }),
    );
    handle.record(started);
    source.advance(40);
    let finished = EvidenceRecord::new(
        Module::Command,
        EvidenceKind::Outcome,
        "enqueued",
        EvidenceDetail::Command(CommandEvidence {
            command: "save_note",
            phase: CommandPhase::Finished,
            delivery: Some(DeliveryState::Enqueued),
        }),
    )
    .with_outcome(Outcome::Succeeded)
    .with_duration_ms(40);
    handle.record(finished);

    let records = sink.records.lock().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].stamp.session_id.as_ref(), "sim-42");
    assert_eq!(records[0].stamp.seq, 0);
    assert_eq!(records[0].stamp.elapsed_ms, 0);
    assert_eq!(records[1].stamp.seq, 1);
    assert_eq!(records[1].stamp.elapsed_ms, 40);
    assert_eq!(records[1].duration_ms, Some(40));
    assert_eq!(handle.header().kind, SessionKind::Simulation);
    assert_eq!(handle.header().build.app_version.as_deref(), Some("0.3.0"));
    assert_eq!(handle.header().build.source_revision, None);
    assert!(handle.enabled_for(Level::Full));
}

#[test]
fn noop_handle_is_inert_and_off_level_consumes_no_sequence() {
    let sink = Arc::new(CaptureSink::default());
    let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Off), sink.clone());
    let draft = EvidenceRecord::new(
        Module::Host,
        EvidenceKind::Outcome,
        "succeeded",
        EvidenceDetail::Host(HostEvidence {
            operation: "save_profile",
            category_code: "repository",
            changed_key_codes: vec!["profile"],
        }),
    );
    handle.record(draft);
    assert_eq!(handle.current_seq(), 0);
    assert!(sink.records.lock().unwrap().is_empty());
    assert_eq!(DiagnosticsHandle::noop().level(), Level::Off);
}

fn host_draft(operation: &'static str) -> EvidenceRecord {
    EvidenceRecord::new(
        Module::Host,
        EvidenceKind::Outcome,
        "succeeded",
        EvidenceDetail::Host(HostEvidence {
            operation,
            category_code: "repository",
            changed_key_codes: Vec::new(),
        }),
    )
    .with_outcome(Outcome::Succeeded)
}

fn feed_and_handle(level: Level, capacity: usize) -> (Arc<BoundedFeedSink>, DiagnosticsHandle) {
    let probe = DiagnosticsHandle::new(
        SessionConfig::test(level),
        Arc::new(app_model::diagnostics::NoopSink),
    );
    let sink = Arc::new(BoundedFeedSink::new(probe.header().clone(), capacity));
    let handle = DiagnosticsHandle::new(SessionConfig::test(level), sink.clone());
    (sink, handle)
}

#[test]
fn empty_feed_exposes_header_and_zero_counters() {
    let (sink, _handle) = feed_and_handle(Level::Light, 4);
    let snap = sink.snapshot();
    assert_eq!(snap.header.session_id, "test-session");
    assert!(snap.records.is_empty());
    assert_eq!(snap.counters.received, 0);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(snap.counters.evicted, 0);
    assert_eq!(sink.capacity(), 4);
}

#[test]
fn feed_preserves_order_evicts_oldest_and_keeps_header() {
    let (sink, handle) = feed_and_handle(Level::Light, 3);
    for _ in 0..5 {
        handle.record(host_draft("op"));
    }
    let snap = sink.snapshot();
    let seqs: Vec<u64> = snap.records.iter().map(|r| r.stamp.seq).collect();
    assert_eq!(seqs, vec![2, 3, 4]);
    assert_eq!(snap.counters.received, 5);
    assert_eq!(snap.counters.evicted, 2);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(snap.header.session_id, "test-session");
    // Invariant: received == stored + evicted.
    assert_eq!(
        snap.counters.received,
        snap.records.len() as u64 + snap.counters.evicted
    );
}

#[test]
fn zero_capacity_is_coerced_to_one() {
    let (sink, handle) = feed_and_handle(Level::Light, 0);
    assert_eq!(sink.capacity(), 1);
    handle.record(host_draft("a"));
    handle.record(host_draft("b"));
    let snap = sink.snapshot();
    assert_eq!(snap.records.len(), 1);
    assert_eq!(snap.records[0].stamp.seq, 1);
    assert_eq!(snap.counters.evicted, 1);
}

#[test]
fn snapshot_is_a_stable_copy_that_does_not_mutate_the_feed() {
    let (sink, handle) = feed_and_handle(Level::Light, 8);
    handle.record(host_draft("before"));
    let first = sink.snapshot();
    handle.record(host_draft("after"));
    let second = sink.snapshot();
    assert_eq!(first.records.len(), 1);
    assert_eq!(first.counters.received, 1);
    assert_eq!(second.records.len(), 2);
    assert_eq!(second.counters.received, 2);
    // Re-snapshotting without new records is identical.
    assert_eq!(sink.snapshot(), second);
}

#[test]
fn off_level_never_reaches_the_feed_and_consumes_no_sequence() {
    let probe = DiagnosticsHandle::new(
        SessionConfig::test(Level::Off),
        Arc::new(app_model::diagnostics::NoopSink),
    );
    let sink = Arc::new(BoundedFeedSink::new(probe.header().clone(), 4));
    let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Off), sink.clone());
    handle.record(host_draft("never-stamped"));
    let snap = sink.snapshot();
    assert!(snap.records.is_empty());
    assert_eq!(snap.counters.received, 0);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(handle.current_seq(), 0);
}

#[test]
fn concurrent_recording_preserves_counter_invariants_and_order() {
    let (sink, handle) = feed_and_handle(Level::Light, 300);
    let threads = 8;
    let per_thread = 250u64;
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let handle = handle.clone();
            scope.spawn(move || {
                for _ in 0..per_thread {
                    handle.record(host_draft("concurrent"));
                }
            });
        }
    });
    let snap = sink.snapshot();
    let presented = threads as u64 * per_thread;
    assert_eq!(snap.counters.received + snap.counters.rejected, presented);
    assert_eq!(
        snap.counters.received,
        snap.records.len() as u64 + snap.counters.evicted
    );
    assert!(snap.records.len() <= 300);
    let seqs: Vec<u64> = snap.records.iter().map(|r| r.stamp.seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]));
}

struct PanicSink;

impl DiagnosticSink for PanicSink {
    fn record(&self, _record: EvidenceRecord) {
        panic!("sink exploded");
    }
}

// --- Phase 3: command producer through public APIs only ---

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

#[test]
fn command_producer_visible_through_bounded_feed_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 8);
    let rt = Rt {
        committed: Mutex::new(BTreeMap::new()),
    };
    let exec = CommandExecutor::new(&rt).with_diagnostic_handle(handle);
    let ctx = CommandContext::new(1, CommandScope::namespace("u1", 1));

    let ok = exec.execute(&SaveNote, &"hi".to_string(), &ctx);
    assert!(matches!(ok, CommandOutcome::Committed { .. }));
    let rejected = exec.execute(&SaveNote, &String::new(), &ctx);
    assert!(rejected.is_rejected());

    let snap = sink.snapshot();
    assert_eq!(snap.records.len(), 4);
    assert_eq!(snap.records[0].reason_code, "started");
    assert_eq!(snap.records[1].reason_code, "enqueued");
    assert_eq!(snap.records[1].outcome, Some(Outcome::Succeeded));
    assert_eq!(
        snap.records[1].entity.operation_id.as_deref(),
        Some("ns:u1:gen:1:note:hi")
    );
    assert_eq!(snap.records[3].reason_code, "empty");
    assert_eq!(snap.records[3].outcome, Some(Outcome::Rejected));
    let seqs: Vec<u64> = snap.records.iter().map(|r| r.stamp.seq).collect();
    assert_eq!(seqs, vec![0, 1, 2, 3]);
}

#[test]
fn panicking_sink_is_isolated_through_public_api() {
    let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), Arc::new(PanicSink));
    handle.record(host_draft("a"));
    handle.record(host_draft("b"));
    assert_eq!(handle.current_seq(), 2);
}

// --- Phase 4: query producer through public APIs only ---

use app_model::query::{ChangeBus, Problem, Query, QueryManager, Recovery};
use std::collections::HashMap;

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

#[test]
fn query_producer_visible_through_bounded_feed_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
    let source = Arc::new(GreetingSource {
        values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
    });
    let bus = ChangeBus::new();
    let manager = QueryManager::new(source.clone(), bus.clone());
    manager.set_diagnostics(handle);

    let query = manager.observe(GreetingQuery);
    manager.load_initial();
    assert_eq!(query.snapshot().data.as_deref(), Some("hello"));

    let token = query.begin_refresh();
    query.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);
    assert_eq!(query.snapshot().data.as_deref(), Some("hello"));

    let snap = sink.snapshot();
    let reasons: Vec<&str> = snap.records.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["ready", "refreshing", "refresh_deferred"]);
    assert!(
        snap.records
            .iter()
            .all(|r| r.entity.query_label == Some("greeting"))
    );
    assert_eq!(snap.records[2].outcome, Some(Outcome::Deferred));
    assert_eq!(snap.counters.received, 3);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(snap.counters.evicted, 0);
}

// --- Phase 7: delivery producer through public APIs only ---

use app_model::delivery::{
    DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx,
    ExternalCertainty, RecordScope, StoredRecord, TransportOutcome,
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

#[test]
fn delivery_producer_visible_through_bounded_feed_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
    let store = MemDeliveryStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 3 })
        .with_diagnostic_handle(handle);
    let scope = RecordScope::namespace("tenant", 1);
    let make_intent = || DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: "payload".to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    };

    coord.enqueue(make_intent()).unwrap();
    assert!(coord.enqueue(make_intent()).is_err());
    let claim = coord.claim_next(&scope, "w1", 10, 100).unwrap().unwrap();
    let out = coord
        .attempt(&claim, 10, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(
        format!("{out:?}"),
        "Completed",
        "delivery attempt outcome unchanged by diagnostics"
    );

    let snap = sink.snapshot();
    let reasons: Vec<&str> = snap.records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec![
            "enqueued",
            "duplicate_operation",
            "claimed",
            "started",
            "completed"
        ]
    );
    assert!(
        snap.records
            .iter()
            .all(|r| r.module == app_model::diagnostics::Module::Delivery)
    );
    let certainties: Vec<Option<ExternalCertainty>> = snap
        .records
        .iter()
        .map(|r| match &r.detail {
            app_model::diagnostics::EvidenceDetail::Delivery(detail) => detail.certainty,
            other => panic!("expected delivery detail, got {other:?}"),
        })
        .collect();
    assert_eq!(
        certainties,
        vec![
            Some(ExternalCertainty::NotStarted),
            None,
            None,
            Some(ExternalCertainty::Uncertain),
            Some(ExternalCertainty::CertainApplied),
        ]
    );
    assert_eq!(snap.counters.received, 5);
    assert_eq!(snap.counters.rejected, 0);
    assert_eq!(snap.counters.evicted, 0);
    assert_eq!(snap.header.session_id, "test-session");
}

#[test]
fn query_diagnostics_off_by_default_changes_no_snapshot() {
    let source = Arc::new(GreetingSource {
        values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
    });
    let bus = ChangeBus::new();
    let manager = QueryManager::new(source, bus);
    let query = manager.observe(GreetingQuery);
    manager.load_initial();
    let token = query.begin_refresh();
    query.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);
    assert_eq!(query.snapshot().data.as_deref(), Some("hello"));
    assert_eq!(query.snapshot().problem, Problem::RefreshDeferred);
}

// --- Phase 11: server-truth producer through public APIs only ---

use app_model::server_truth::{
    ApplyMode, AuthorityKind, AuthorityRecord, ConflictClass, Envelope, MutationKind,
    ReceiveOutcome, SERVER_CONTRACT, ServerTruth, UaGuarantee,
};

#[test]
fn server_truth_visible_through_bounded_feed_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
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
    srv.set_diagnostics(handle);

    let scope = RecordScope::namespace("tenant-a", 1);
    let make_env = |payload_title: &str| Envelope {
        scope: scope.clone(),
        operation_id: "op1".to_string(),
        fact_class: "doc".to_string(),
        entity_id: "d1".to_string(),
        base_version: None,
        client_seq: None,
        contract: SERVER_CONTRACT,
        kind: MutationKind::Put {
            fields: BTreeMap::from([("t".to_string(), payload_title.to_string())]),
        },
    };
    let make_intent = |payload: &str| DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: payload.to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    };

    let first = srv.receive(&make_intent("p1"), &make_env("a"));
    assert!(matches!(
        first,
        ReceiveOutcome::Applied {
            duplicate: false,
            ..
        }
    ));
    let dup = srv.receive(&make_intent("p1"), &make_env("a"));
    assert!(matches!(
        dup,
        ReceiveOutcome::Applied {
            duplicate: true,
            ..
        }
    ));
    let conflict = srv.receive(&make_intent("p2"), &make_env("a"));
    assert_eq!(
        conflict,
        ReceiveOutcome::Terminal {
            code: "fingerprint_mismatch".to_string(),
            definitive: true
        }
    );
    // Canonical state untouched by the conflict presentation.
    let state = srv.entity(&scope, "doc", "d1").unwrap();
    assert_eq!(state.fields.get("t").map(|s| s.as_str()), Some("a"));

    let snap = sink.snapshot();
    let reasons: Vec<&str> = snap.records.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["applied", "duplicate", "terminal"]);
    assert!(
        snap.records
            .iter()
            .all(|r| r.module == app_model::diagnostics::Module::ServerTruth)
    );
    match &snap.records[2].detail {
        app_model::diagnostics::EvidenceDetail::ServerTruth(detail) => {
            assert_eq!(detail.server_code.as_deref(), Some("fingerprint_mismatch"));
            assert_eq!(detail.conflict_class, Some(ConflictClass::RejectOnConflict));
            assert_eq!(detail.definitive, Some(true));
        }
        other => panic!("expected server-truth detail, got {other:?}"),
    }
    assert_eq!(snap.counters.received, 3);
    assert_eq!(snap.counters.rejected, 0);
}

// --- Phase 12b: delivery redacted inspection through public APIs ---

#[test]
fn delivery_inspect_is_redacted_and_labelled_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
    let store = MemDeliveryStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 3 })
        .with_diagnostic_handle(handle);
    let scope = RecordScope::namespace("tenant", 1);
    let mut secret_intent = DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: "SECRET-PAYLOAD".to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: Some("SECRET-LANE".to_string()),
        started_reclaim: Default::default(),
    };
    coord.enqueue(secret_intent.clone()).unwrap();
    let claim = coord.claim_next(&scope, "w1", 10, 100).unwrap().unwrap();
    secret_intent.payload = "unused".to_string();

    let inspected = coord.inspect("op1", &scope).unwrap();
    assert_eq!(
        inspected.consistency,
        app_model::diagnostics::Consistency::WithinTx
    );
    assert_eq!(inspected.session_id(), Some("test-session"));
    assert_eq!(
        inspected.at_seq(),
        Some(2),
        "enqueue + claimed stamped before capture"
    );
    let view = inspected.value.expect("record exists");
    assert_eq!(view.command, "save");
    assert_eq!(view.attempt_count, 1);
    assert_eq!(view.claim.as_ref().unwrap().claim_token, claim.claim_token);
    assert_eq!(view.claim.as_ref().unwrap().worker_id, "w1");
    assert_eq!(view.reclaim_policy_code, "retain_uncertain");
    let debug = format!("{view:?}");
    assert!(
        !debug.contains("SECRET-PAYLOAD"),
        "payload must never project: {debug}"
    );
    assert!(
        !debug.contains("SECRET-LANE"),
        "ordering lane must never project"
    );

    // Missing is an empty success, reads emit no evidence.
    let before = sink.snapshot().records.len();
    let missing = coord.inspect("nope", &scope).unwrap();
    assert_eq!(missing.value, None);
    assert_eq!(sink.snapshot().records.len(), before);
}

// --- Phase 12e: query enumeration + server-truth inspection (public) ---

#[test]
fn query_enumeration_visible_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
    let source = Arc::new(GreetingSource {
        values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
    });
    let bus = ChangeBus::new();
    let manager = QueryManager::new(source, bus);
    manager.set_diagnostics(handle);
    let _first = manager.observe(GreetingQuery);
    let _second = manager.observe(GreetingQuery);
    manager.load_initial();

    let stamped_before = sink.snapshot().records.len() as u64;
    let all = manager.inspect_queries(10);
    assert_eq!(
        all.consistency,
        app_model::diagnostics::Consistency::BundleSequential
    );
    assert_eq!(all.session_id(), Some("test-session"));
    assert_eq!(all.at_seq(), Some(stamped_before));
    assert_eq!(all.value.total_count, 2);
    assert_eq!(all.value.queries.len(), 2);
    assert!(
        all.value
            .queries
            .iter()
            .all(|q| q.label == Some("greeting") && q.has_data)
    );
    assert!(
        !format!("{:?}", all.value).contains("hello"),
        "query result data must never project"
    );
    assert_eq!(sink.snapshot().records.len() as u64, stamped_before);

    let limited = manager.inspect_queries(1);
    assert!(limited.truncated);
    assert_eq!(limited.value.queries.len(), 1);
    assert_eq!(limited.value.total_count, 2);
}

#[test]
fn server_truth_inspection_visible_publicly() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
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
    srv.set_diagnostics(handle);
    let scope = RecordScope::namespace("tenant-a", 1);
    srv.grant("alice", scope.clone());
    let env = Envelope {
        scope: scope.clone(),
        operation_id: "op1".to_string(),
        fact_class: "doc".to_string(),
        entity_id: "d1".to_string(),
        base_version: None,
        client_seq: None,
        contract: SERVER_CONTRACT,
        kind: MutationKind::Put {
            fields: BTreeMap::from([("secret".to_string(), "SECRET-VALUE".to_string())]),
        },
    };
    let intent = DeliveryIntent {
        operation_id: "op1".to_string(),
        command: "save".to_string(),
        payload: "p1".to_string(),
        created_at_ms: 1,
        scope: scope.clone(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    };
    let received = srv.receive(&intent, &env);
    assert!(matches!(
        received,
        ReceiveOutcome::Applied {
            duplicate: false,
            ..
        }
    ));

    let inspected = srv.inspect_operation("alice", &scope, "op1").unwrap();
    assert_eq!(
        inspected.consistency,
        app_model::diagnostics::Consistency::PerModuleAtomic
    );
    assert_eq!(inspected.at_seq(), Some(1));
    let view = inspected.value.expect("operation exists");
    assert_eq!(
        view.state,
        app_model::server_truth::ServerOpStateKind::Applied
    );
    assert_eq!(view.revision, Some(1));
    assert_eq!(view.conflict_class, Some(ConflictClass::RejectOnConflict));
    assert!(
        !format!("{view:?}").contains("SECRET-VALUE"),
        "domain field values must never project: {view:?}"
    );

    let denied = srv
        .inspect_operation("mallory", &scope, "op1")
        .expect_err("ungranted read must fail typed");
    assert_eq!(denied.code, "revoked");

    let entity = srv.inspect_entity("alice", &scope, "doc", "d1").unwrap();
    let entity = entity.value.expect("entity exists");
    assert_eq!(entity.version, 1);
    assert!(
        !format!("{entity:?}").contains("SECRET-VALUE"),
        "entity domain fields must never project"
    );
    assert_eq!(sink.snapshot().records.len(), 1, "inspections emit nothing");
}

// --- §6 analysis: manager flow -> feed -> findings (public) ---

use app_model::diagnostics::analysis::{AnalysisInput, AnalysisInspections, Certainty, analyze};

#[test]
fn analysis_over_feed_window_finds_query_deferral() {
    let (sink, handle) = feed_and_handle(Level::Light, 16);
    let source = Arc::new(GreetingSource {
        values: Mutex::new(HashMap::from([("greeting", "hello".to_string())])),
    });
    let bus = ChangeBus::new();
    let manager = QueryManager::new(source, bus);
    manager.set_diagnostics(handle);
    let query = manager.observe(GreetingQuery);
    manager.load_initial();
    let token = query.begin_refresh();
    query.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);
    assert_eq!(query.snapshot().data.as_deref(), Some("hello"));

    let snapshot = sink.snapshot();
    let input = AnalysisInput {
        evidence: snapshot.records.clone(),
        session_id: Some("test-session".to_string()),
        counters: snapshot.counters,
        inspections: AnalysisInspections::default(),
    };
    let before = input.clone();
    let findings = analyze(&input);
    assert_eq!(input, before, "analysis must not mutate its input");
    let deferred = findings
        .iter()
        .find(|f| f.code == "query_refresh_deferred")
        .expect("deferral finding");
    assert_eq!(deferred.certainty, Certainty::Confirmed);
    assert_eq!(deferred.conclusion, "refresh_deferred");
    assert!(
        deferred
            .finding_id()
            .starts_with("query_refresh_deferred:greeting#")
    );
    assert_eq!(deferred.rule_version, 1);
}
