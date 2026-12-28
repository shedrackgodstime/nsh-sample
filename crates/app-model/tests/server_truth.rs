//! M6 server-truth integration: the real reference receiver behind
//! `deliver_via_server`, exercised through the frozen delivery
//! lifecycle (claims, fencing, certainty, reconcile).

use app_model::delivery::{
    AttemptOutcome, DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx,
    ExternalCertainty, RecordScope, StartedReclaimPolicy, StoredRecord, TransportOutcome,
};
use app_model::server_truth::{
    ApplyMode, AuthorityKind, AuthorityRecord, ConflictClass, ContractVersion, Envelope,
    MutationKind, SERVER_CONTRACT, ServerTruth, Signal, UaGuarantee, Validation,
    deliver_via_server, status_evidence,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

#[derive(Default)]
struct MemStore {
    records: Mutex<Vec<StoredRecord>>,
}

struct MemTx {
    staged: Vec<StoredRecord>,
}

impl DeliveryTx for MemTx {
    fn records(&self) -> Vec<StoredRecord> {
        self.staged.clone()
    }
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        if self.staged.iter().any(|r| {
            r.intent.operation_id == record.intent.operation_id
                && r.intent.scope == record.intent.scope
        }) {
            return Err(());
        }
        self.staged.push(record);
        Ok(())
    }
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        let slot = self
            .staged
            .iter_mut()
            .find(|r| {
                r.intent.operation_id == record.intent.operation_id
                    && r.intent.scope == record.intent.scope
            })
            .ok_or(())?;
        *slot = record;
        Ok(())
    }
    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        self.staged
            .retain(|r| !(r.intent.operation_id == operation_id && &r.intent.scope == scope));
        Ok(())
    }
}

impl DeliveryStore for MemStore {
    type Tx = MemTx;
    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut guard = self.records.lock().map_err(|_| ())?;
        let mut tx = MemTx {
            staged: guard.clone(),
        };
        let out = f(&mut tx)?;
        *guard = tx.staged;
        Ok(out)
    }
}

fn scope() -> RecordScope {
    RecordScope::namespace("tenant-a", 1)
}

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn doc_class(mode: ApplyMode) -> AuthorityRecord {
    AuthorityRecord {
        fact_class: "doc".into(),
        origination: AuthorityKind::Client,
        acceptance: AuthorityKind::Server,
        versioning: AuthorityKind::Server,
        conflict_class: ConflictClass::RejectOnConflict,
        deletion_allowed: true,
        apply_mode: mode,
        art_eligible: false,
        ua_guarantee: UaGuarantee::Strong,
    }
}

fn intent(op: &str, payload: &str, idem: bool) -> DeliveryIntent {
    DeliveryIntent {
        operation_id: op.to_string(),
        command: "save".to_string(),
        payload: payload.to_string(),
        created_at_ms: 1,
        scope: scope(),
        ordering_lane: None,
        started_reclaim: if idem {
            StartedReclaimPolicy::IdempotentDeclared {
                authority_id: "test/server".into(),
                declaration_version: 1,
            }
        } else {
            StartedReclaimPolicy::RetainUncertain
        },
    }
}

fn put_env(op: &str, entity: &str, base: Option<u64>, f: &[(&str, &str)]) -> Envelope {
    Envelope {
        scope: scope(),
        operation_id: op.into(),
        fact_class: "doc".into(),
        entity_id: entity.into(),
        base_version: base,
        client_seq: None,
        contract: SERVER_CONTRACT,
        kind: MutationKind::Put { fields: fields(f) },
    }
}

fn coord<'a>(store: &'a MemStore) -> DeliveryCoordinator<'a, MemStore> {
    DeliveryCoordinator::new(store, DeliveryPolicy { max_attempts: 5 })
        .with_started_reclaim_declarations([("test/server".to_string(), 1)])
}

#[test]
fn bridge_redelivery_after_unknown_dedupes_at_real_server() {
    let srv = ServerTruth::new("test/server");
    srv.register_class(doc_class(ApplyMode::SyncApply), None)
        .unwrap();
    let store = MemStore::default();
    let c = coord(&store);
    let env = put_env("op1", "d1", None, &[("t", "a")]);
    c.enqueue(intent("op1", "p1", true)).unwrap();

    // Attempt 1: server applies, ack lost on the wire.
    let claim1 = c
        .claim_specific("op1", &scope(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let env1 = env.clone();
    let srv_ref = &srv;
    let out1 = c
        .attempt(&claim1, 10, move |it| {
            let _ = srv_ref.receive(it, &env1);
            TransportOutcome::Unknown {
                code: "ack_lost",
                next_attempt_at_ms: 200,
            }
        })
        .unwrap();
    assert_eq!(out1, AttemptOutcome::RetryScheduled);

    // Attempt 2 (after backoff): bridge returns duplicate Applied.
    let claim2 = c
        .claim_specific("op1", &scope(), "w1", 200, 1000)
        .unwrap()
        .unwrap();
    let env2 = env.clone();
    let out2 = c
        .attempt(&claim2, 200, move |it| {
            deliver_via_server(srv_ref, it, &env2)
        })
        .unwrap();
    assert_eq!(out2, AttemptOutcome::Completed);
    // Effect applied exactly once server-side.
    let st = srv.entity(&scope(), "doc", "d1").unwrap();
    assert_eq!(st.version, 1);
    let rec = c.inspect("op1", &scope()).unwrap().value.unwrap();
    assert!(rec.completed);
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
}

#[test]
fn bridge_conflict_rejection_lands_definitively_not_applied() {
    let srv = ServerTruth::new("test/server");
    srv.register_class(doc_class(ApplyMode::SyncApply), None)
        .unwrap();
    let store = MemStore::default();
    let c = coord(&store);
    let mut envs: HashMap<String, Envelope> = HashMap::new();
    envs.insert("op1".into(), put_env("op1", "d1", None, &[("t", "a")]));
    envs.insert("op2".into(), put_env("op2", "d1", None, &[("t", "b")])); // stale base
    for op in ["op1", "op2"] {
        c.enqueue(intent(op, "p", false)).unwrap();
    }
    let srv_ref = &srv;
    let claim1 = c
        .claim_specific("op1", &scope(), "w1", 10, 1000)
        .unwrap()
        .unwrap();
    let e1 = envs["op1"].clone();
    assert_eq!(
        c.attempt(&claim1, 10, move |it| deliver_via_server(srv_ref, it, &e1))
            .unwrap(),
        AttemptOutcome::Completed
    );
    let claim2 = c
        .claim_specific("op2", &scope(), "w1", 20, 1000)
        .unwrap()
        .unwrap();
    let e2 = envs["op2"].clone();
    let out = c
        .attempt(&claim2, 20, move |it| deliver_via_server(srv_ref, it, &e2))
        .unwrap();
    assert_eq!(out, AttemptOutcome::Terminal);
    let rec = c.inspect("op2", &scope()).unwrap().value.unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied);
    assert_eq!(
        rec.terminal.map(|t| t.kind),
        Some(app_model::delivery::TerminalKind::DefinitivelyNotApplied)
    );
    assert_eq!(srv.entity(&scope(), "doc", "d1").unwrap().fields["t"], "a");
}

fn needs_remedy(_kind: &MutationKind, payload: &str) -> Validation {
    if payload == "needs-input" {
        // External remedy: first presentation needs remedy; after the
        // remedy signal the same bytes validate Ok.
        static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if SEEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
            Validation::Ok
        } else {
            Validation::NeedsRemedy("need_input")
        }
    } else {
        Validation::Ok
    }
}

#[test]
fn bridge_ua_pause_resume_completes() {
    let srv = ServerTruth::new("test/server");
    srv.register_class(doc_class(ApplyMode::SyncApply), Some(needs_remedy))
        .unwrap();
    let store = MemStore::default();
    let c = coord(&store);
    let env = put_env("op1", "d1", None, &[("t", "a")]);
    c.enqueue(intent("op1", "needs-input", true)).unwrap();

    let srv_ref = &srv;
    let claim1 = c
        .claim_specific("op1", &scope(), "w1", 10, 1000)
        .unwrap()
        .unwrap();
    let e1 = env.clone();
    let out1 = c
        .attempt(&claim1, 10, move |it| deliver_via_server(srv_ref, it, &e1))
        .unwrap();
    assert_eq!(out1, AttemptOutcome::UserActionablePaused);

    // Remedy presented server-side (fence=1 capture-direct), collapsed resume applies.
    let challenge = srv.suspension_challenge(&scope(), "op1").unwrap();
    let sig = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: challenge,
    };
    assert!(matches!(
        srv.resume(&scope(), "op1", &sig, true).unwrap(),
        app_model::server_truth::ResumeOutcome::Applied { .. }
    ));

    // Client resumes locally; next attempt hits dedupe Applied.
    c.resume_after_user_action("op1", &scope(), 20).unwrap();
    let claim2 = c
        .claim_specific("op1", &scope(), "w1", 20, 1000)
        .unwrap()
        .unwrap();
    // Payload now remedy-clean? The persisted intent payload is still
    // "needs-input"; server dedupe precedence returns stored Applied
    // before validation, so the bridge completes regardless.
    let e2 = env.clone();
    let out2 = c
        .attempt(&claim2, 20, move |it| deliver_via_server(srv_ref, it, &e2))
        .unwrap();
    assert_eq!(out2, AttemptOutcome::Completed);
}

#[test]
fn status_evidence_reconciles_after_crash() {
    let srv = ServerTruth::new("test/server");
    srv.register_class(doc_class(ApplyMode::SyncApply), None)
        .unwrap();
    let store = MemStore::default();
    let c = coord(&store);
    let env = put_env("op1", "d1", None, &[("t", "a")]);
    c.enqueue(intent("op1", "p1", false)).unwrap();
    let claim = c
        .claim_specific("op1", &scope(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let env_c = env.clone();
    let srv_ref = &srv;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        c.attempt(&claim, 10, move |it| -> TransportOutcome {
            let _ = srv_ref.receive(it, &env_c);
            panic!("crash after apply, before ack")
        })
    }));
    let rec = c.inspect("op1", &scope()).unwrap().value.unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain);
    let fp = env.fingerprint("save", "p1");
    let ev = status_evidence(
        &srv,
        &scope(),
        "op1",
        &fp,
        rec.attempt_count,
        50,
        "ref-crash-1",
    )
    .unwrap();
    assert_eq!(
        c.reconcile_started(&ev).unwrap(),
        app_model::delivery::ReconcileOutcome::ReconciledCompleted
    );
    let rec = c.inspect("op1", &scope()).unwrap().value.unwrap();
    assert!(rec.completed);
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
    let _ = ContractVersion::new(1, 1);
}
