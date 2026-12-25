use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

fn key(scope: &RecordScope, operation_id: &str) -> String {
    match scope {
        RecordScope::Namespace {
            namespace,
            generation,
        } => format!("ns:{namespace}:{generation}:{operation_id}"),
        RecordScope::Background { lane } => format!("bg:{lane}:{operation_id}"),
    }
}

#[derive(Default)]
struct FakeStore {
    records: RefCell<BTreeMap<String, StoredRecord>>,
    fail_next: RefCell<bool>,
}

impl FakeStore {
    fn set_fail_next(&self, v: bool) {
        *self.fail_next.borrow_mut() = v;
    }
    fn count(&self) -> usize {
        self.records.borrow().len()
    }
}

struct FakeTx {
    staged: BTreeMap<String, StoredRecord>,
}

impl DeliveryTx for FakeTx {
    fn records(&self) -> Vec<StoredRecord> {
        self.staged.values().cloned().collect()
    }
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        let k = key(&record.intent.scope, &record.intent.operation_id);
        if self.staged.contains_key(&k) {
            return Err(());
        }
        self.staged.insert(k, record);
        Ok(())
    }
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        let k = key(&record.intent.scope, &record.intent.operation_id);
        if !self.staged.contains_key(&k) {
            return Err(());
        }
        self.staged.insert(k, record);
        Ok(())
    }
    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        self.staged.remove(&key(scope, operation_id));
        Ok(())
    }
}

impl DeliveryStore for FakeStore {
    type Tx = FakeTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        if self.fail_next.take() {
            return Err(());
        }
        let mut tx = FakeTx {
            staged: self.records.borrow().clone(),
        };
        let out = f(&mut tx)?;
        *self.records.borrow_mut() = tx.staged;
        Ok(out)
    }
}

fn policy() -> DeliveryPolicy {
    DeliveryPolicy { max_attempts: 3 }
}

fn intent(id: &str, scope: RecordScope) -> DeliveryIntent {
    DeliveryIntent {
        operation_id: id.to_string(),
        command: "save".to_string(),
        payload: format!("payload:{id}"),
        created_at_ms: 1,
        scope,
        ordering_lane: None,
        started_reclaim: Default::default(),
    }
}

fn coord_idem<'a>(store: &'a FakeStore) -> DeliveryCoordinator<'a, FakeStore> {
    DeliveryCoordinator::new(store, policy())
        .with_started_reclaim_declarations([("test/server".to_string(), 1)])
}

fn scope_a() -> RecordScope {
    RecordScope::namespace("tenant-a", 1)
}

#[test]
fn applied_ack_completes_and_is_idempotent() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();

    let claim = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let out = coord
        .attempt(&claim, 10, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(out, AttemptOutcome::Completed);

    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(stored.completed);
    assert!(stored.claim.is_none());

    // Duplicate completion evidence is a safe no-op.
    assert_eq!(
        coord
            .record_completion("op1", &scope_a(), CompletionEvidence::Applied)
            .unwrap(),
        CompletionOutcome::AlreadyCompleted
    );
}

#[test]
fn progress_does_not_close_record() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let out = coord
        .attempt(&claim, 10, |_| TransportOutcome::Progress {
            next_attempt_at_ms: 50,
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::ProgressRecorded);
    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(!stored.completed);
    assert!(stored.claim.is_none());
    assert_eq!(stored.next_attempt_at_ms, 50);
}

#[test]
fn crash_after_claim_reclaims_after_expiry_with_same_identity() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();

    let first = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    // Simulate crash: drop claim without recording any outcome.
    drop(first);

    // Not yet expired: no second claim.
    assert!(
        coord
            .claim_next(&scope_a(), "w2", 50, 200)
            .unwrap()
            .is_none()
    );
    // After expiry: reclaimable, attempt count advanced, identity same.
    let second = coord
        .claim_next(&scope_a(), "w2", 150, 300)
        .unwrap()
        .unwrap();
    assert_eq!(second.operation_id, "op1");
    assert_eq!(second.attempt_number, 2);
    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(stored.intent.payload, "payload:op1");
}

#[test]
fn expired_worker_outcome_is_fenced() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();

    let old = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    // Expire and reclaim by another worker.
    let _new = coord
        .claim_next(&scope_a(), "w2", 150, 300)
        .unwrap()
        .unwrap();

    // Old worker now tries to record a retryable outcome via attempt():
    // its pre-send fencing check rejects it without invoking transport.
    let mut transport_called = false;
    let out = coord
        .attempt(&old, 150, |_| {
            transport_called = true;
            TransportOutcome::Retryable {
                code: "stale",
                next_attempt_at_ms: 0,
            }
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::ClaimLost);
    assert!(!transport_called);
}

#[test]
fn crash_loop_claims_exhaust_budget() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 2 });
    coord.enqueue(intent("op1", scope_a())).unwrap();

    let _c1 = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    // crash, no outcome
    let _c2 = coord
        .claim_next(&scope_a(), "w1", 150, 200)
        .unwrap()
        .unwrap();
    // crash again; after expiry the next claim_next terminalizes instead of claiming.
    let third = coord.claim_next(&scope_a(), "w1", 250, 300).unwrap();
    assert!(third.is_none());
    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(stored.terminal.is_some_and(|t| t.exhausted));
    assert_eq!(stored.attempt_count, 2);
}

#[test]
fn retryable_outcome_schedules_and_exhausts() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 2 })
        .with_started_reclaim_declarations([("test/server".to_string(), 1)]);
    coord.enqueue(intent_idem("op1", scope_a())).unwrap();

    let c1 = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let out = coord
        .attempt(&c1, 10, |_| TransportOutcome::Retryable {
            code: "net",
            next_attempt_at_ms: 500,
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::RetryScheduled);
    assert!(
        coord
            .claim_next(&scope_a(), "w1", 100, 1000)
            .unwrap()
            .is_none()
    );

    let c2 = coord
        .claim_next(&scope_a(), "w1", 500, 1000)
        .unwrap()
        .unwrap();
    let out = coord
        .attempt(&c2, 500, |_| TransportOutcome::Unknown {
            code: "timeout",
            next_attempt_at_ms: 900,
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::Terminal);
    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(stored.terminal.is_some_and(|t| t.exhausted));
}

#[test]
fn store_failure_during_ack_recording_does_not_complete() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();

    store.set_fail_next(true);
    let err = coord.attempt(&claim, 10, |_| TransportOutcome::Applied);
    assert_eq!(err, Err(DeliveryError::Store));
    let stored = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(!stored.completed);
    // Claim may still be held in storage; after expiry it is reclaimable.
    let reclaim = coord.claim_next(&scope_a(), "w2", 150, 300).unwrap();
    assert!(reclaim.is_some());
}

#[test]
fn ordering_lane_blocks_successor_until_predecessor_completes() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    let mut a = intent("op-a", scope_a());
    a.ordering_lane = Some("lane-1".into());
    let mut b = intent("op-b", scope_a());
    b.ordering_lane = Some("lane-1".into());
    coord.enqueue(a).unwrap();
    coord.enqueue(b).unwrap();

    let ca = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    assert_eq!(ca.operation_id, "op-a");
    // While A is claimed/unfinished, B is not claimable.
    assert!(
        coord
            .claim_next(&scope_a(), "w2", 20, 100)
            .unwrap()
            .is_none()
    );

    coord
        .attempt(&ca, 20, |_| TransportOutcome::Applied)
        .unwrap();
    let cb = coord
        .claim_next(&scope_a(), "w2", 30, 100)
        .unwrap()
        .unwrap();
    assert_eq!(cb.operation_id, "op-b");
}

#[test]
fn user_actionable_pauses_until_resumed() {
    let store = FakeStore::default();
    let coord = coord_idem(&store);
    coord.enqueue(intent_idem("op1", scope_a())).unwrap();
    let claim = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    let out = coord
        .attempt(&claim, 10, |_| TransportOutcome::UserActionable {
            code: "reauth",
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::UserActionablePaused);
    assert!(
        coord
            .claim_next(&scope_a(), "w1", 500, 1000)
            .unwrap()
            .is_none()
    );
    assert!(
        coord
            .resume_after_user_action("op1", &scope_a(), 600)
            .unwrap()
    );
    assert!(
        coord
            .claim_next(&scope_a(), "w1", 600, 1000)
            .unwrap()
            .is_some()
    );
}

#[test]
fn wrong_scope_ack_releases_nothing() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let out = coord
        .record_completion(
            "op1",
            &RecordScope::namespace("tenant-b", 1),
            CompletionEvidence::Applied,
        )
        .unwrap();
    assert_eq!(out, CompletionOutcome::ScopeMismatch);
    assert!(!coord.inspect("op1", &scope_a()).unwrap().unwrap().completed);
}

#[test]
fn purge_then_late_ack_is_ignored() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord
        .claim_next(&scope_a(), "w1", 10, 100)
        .unwrap()
        .unwrap();
    coord
        .attempt(&claim, 10, |_| TransportOutcome::Applied)
        .unwrap();
    assert!(coord.purge_finished("op1", &scope_a()).unwrap());
    assert_eq!(store.count(), 0);
    assert_eq!(
        coord
            .record_completion("op1", &scope_a(), CompletionEvidence::Applied)
            .unwrap(),
        CompletionOutcome::UnknownOperation
    );
    assert!(coord.inspect("op1", &scope_a()).unwrap().is_none());
}

#[test]
fn duplicate_enqueue_rejected() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    assert_eq!(
        coord.enqueue(intent("op1", scope_a())),
        Err(DeliveryError::DuplicateOperation)
    );
}

// ---- review 2F contract tests (claim_specific / started / release / reconcile) ----

fn intent_idem(id: &str, scope: RecordScope) -> DeliveryIntent {
    let mut i = intent(id, scope);
    i.started_reclaim = StartedReclaimPolicy::IdempotentDeclared {
        authority_id: "test/server".to_string(),
        declaration_version: 1,
    };
    i
}

#[test]
fn claim_specific_only_claims_named_operation() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op-b", scope_a())).unwrap();
    coord.enqueue(intent("op-a", scope_a())).unwrap();
    // Earliest is op-b; claiming op-a specifically must not touch op-b.
    let claim = coord.claim_specific("op-a", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    assert_eq!(claim.operation_id, "op-a");
    let b = coord.inspect("op-b", &scope_a()).unwrap().unwrap();
    assert_eq!(b.attempt_count, 0, "wrong record untouched");
    assert!(b.claim.is_none());
    // Same-worker re-claim is idempotent: same claim, no budget burn.
    let again = coord.claim_specific("op-a", &scope_a(), "w1", 20, 100).unwrap().unwrap();
    assert_eq!(again, claim);
    // Other worker while leased: None, nothing stamped.
    assert!(coord.claim_specific("op-a", &scope_a(), "w2", 20, 100).unwrap().is_none());
}

#[test]
fn started_marker_gates_transport_and_second_attempt_is_uncertain() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 1000).unwrap().unwrap();
    // Transport panics after started marker committed (crash simulate).
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("simulated crash mid-transport") })
    }));
    assert!(crashed.is_err());
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.claim.as_ref().unwrap().started, "started marker persisted");
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain);
    // Second attempt with same claim: transport NOT invoked.
    let mut invoked = false;
    let out = coord.attempt(&claim, 20, |_| {
        invoked = true;
        TransportOutcome::Applied
    }).unwrap();
    assert_eq!(out, AttemptOutcome::StartedUncertain);
    assert!(!invoked);
}

#[test]
fn release_refunds_unstarted_and_retains_uncertainty_when_started() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    assert_eq!(coord.release_claim(&claim, 20).unwrap(), ReleaseOutcome::ReleasedRefunded);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.attempt_count, 0, "budget refunded");
    assert!(rec.claim.is_none());
    // Reclaim + start via crashing transport, then release: no refund.
    let claim2 = coord.claim_specific("op1", &scope_a(), "w1", 30, 1000).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim2, 30, |_| -> TransportOutcome { panic!("crash") })
    }));
    assert_eq!(coord.release_claim(&claim2, 40).unwrap(), ReleaseOutcome::ReleasedUncertain);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.attempt_count, 1, "started attempt budget NOT refunded");
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain, "uncertainty sticky after release");
    assert_eq!(rec.last_outcome_code, Some("abandoned_after_start"));
    // Default policy: uncertain record not reclaimable.
    assert!(coord.claim_specific("op1", &scope_a(), "w1", 50, 1000).unwrap().is_none());
}

#[test]
fn reclaim_started_requires_idempotent_declaration_on_record() {
    let store = FakeStore::default();
    let coord = coord_idem(&store);
    coord.enqueue(intent_idem("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    // Lease expired (100): with IdempotentDeclared on the record,
    // reclaim succeeds and budget advances.
    let again = coord.claim_specific("op1", &scope_a(), "w2", 200, 1000).unwrap().unwrap();
    assert_eq!(again.attempt_number, 2);
}

#[test]
fn recover_claim_worker_bound_and_lease_live_only() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let rec = coord.recover_claim("op1", &scope_a(), "w1", 50).unwrap().unwrap();
    assert_eq!(rec.claim, claim);
    assert!(!rec.started);
    assert!(coord.recover_claim("op1", &scope_a(), "w2", 50).unwrap().is_none(), "foreign worker cannot recover");
    assert!(coord.recover_claim("op1", &scope_a(), "w1", 200).unwrap().is_none(), "expired lease cannot recover");
}

#[test]
fn reconcile_started_evidence_matrix() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 1000).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    let ev = |outcome: ExternalOutcome, source: EvidenceSource, generation: u64, at: i64, r: &str| StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: generation,
        outcome,
        source,
        observed_at_ms: at,
        evidence_ref: r.to_string(),
    };
    // NotApplied from executor report: insufficient authority.
    assert_eq!(
        coord.reconcile_started(&ev(ExternalOutcome::NotApplied, EvidenceSource::ExecutorReport { worker_id: "w1".into() }, 1, 20, "ref-1")),
        Err(DeliveryError::InvalidEvidence)
    );
    // Stale generation rejected.
    assert_eq!(
        coord.reconcile_started(&ev(ExternalOutcome::NotApplied, EvidenceSource::DownstreamStatus { authority_id: "srv".into() }, 9, 20, "ref-2")).unwrap(),
        ReconcileOutcome::StaleEvidence
    );
    // StillUncertain: no mutation.
    assert_eq!(
        coord.reconcile_started(&ev(ExternalOutcome::StillUncertain, EvidenceSource::DownstreamStatus { authority_id: "srv".into() }, 1, 20, "ref-3")).unwrap(),
        ReconcileOutcome::StillUncertain
    );
    assert_eq!(coord.inspect("op1", &scope_a()).unwrap().unwrap().certainty, ExternalCertainty::Uncertain);
    // Authoritative NotApplied clears uncertainty; replay idempotent.
    let applied_ev = ev(ExternalOutcome::NotApplied, EvidenceSource::DownstreamStatus { authority_id: "srv".into() }, 1, 30, "ref-4");
    assert_eq!(coord.reconcile_started(&applied_ev).unwrap(), ReconcileOutcome::ReconciledNotApplied);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied); assert!(rec.claim.is_none());
    assert_eq!(coord.reconcile_started(&applied_ev).unwrap(), ReconcileOutcome::AlreadyReconciled);
}

#[test]
fn terminal_outcome_does_not_prove_non_application() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    coord.attempt(&claim, 10, |_| TransportOutcome::Terminal { code: "stop" }).unwrap();
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain, "Terminal is a scheduling stop, not external proof");
    assert_eq!(rec.terminal.unwrap().kind, TerminalKind::TransportTerminal);
    // record_completion(Applied) after transport-Terminal: certainty
    // is still Uncertain (Terminal is scheduling only), so evidence
    // is accepted and resolves certainty to CertainApplied.
    assert_eq!(
        coord.record_completion("op1", &scope_a(), CompletionEvidence::Applied).unwrap(),
        CompletionOutcome::Recorded
    );
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
}

#[test]
fn definitively_not_applied_contradiction_and_reconcile() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    coord.attempt(&claim, 10, |_| TransportOutcome::DefinitivelyNotApplied { code: "invalid" }).unwrap();
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied);
    assert_eq!(rec.terminal.unwrap().kind, TerminalKind::DefinitivelyNotApplied);
    // Contradictory completion evidence rejected on both paths.
    assert_eq!(
        coord.record_completion("op1", &scope_a(), CompletionEvidence::Applied).unwrap(),
        CompletionOutcome::ContradictoryCertainty
    );
    let ev = StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: 1,
        outcome: ExternalOutcome::Applied,
        source: EvidenceSource::DownstreamStatus { authority_id: "srv".to_string() },
        observed_at_ms: 50,
        evidence_ref: "ref-assert".to_string(),
    };
    assert_eq!(coord.reconcile_started(&ev).unwrap(), ReconcileOutcome::ContradictoryEvidence);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied, "unchanged by contradictory evidence");
    assert!(!rec.completed);
}

#[test]
fn budget_terminal_leaves_uncertainty_and_completion_can_land() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 1 });
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    coord.attempt(&claim, 10, |_| TransportOutcome::Retryable { code: "flaky", next_attempt_at_ms: 0 }).unwrap();
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.terminal.unwrap().kind, TerminalKind::BudgetExhausted);
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain, "budget exhaustion proves nothing external");
    // Applied evidence may still land and clear certainty.
    assert_eq!(
        coord.record_completion("op1", &scope_a(), CompletionEvidence::Applied).unwrap(),
        CompletionOutcome::Recorded
    );
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
    assert!(rec.completed);
}

#[test]
fn later_attempt_completion_accepted_after_reconciled_not_applied() {
    // Review 2F final §2 scenario: A started -> reconcile NotApplied
    // (CertainNotApplied) -> B claims & starts (certainty returns to
    // Uncertain via mark_started) -> B Applied evidence accepted.
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy())
        .with_started_reclaim_declarations([("test/server".to_string(), 1)]);
    let mut intent = intent_idem("op1", scope_a());
    intent.started_reclaim = StartedReclaimPolicy::IdempotentDeclared {
        authority_id: "test/server".to_string(),
        declaration_version: 1,
    };
    coord.enqueue(intent).unwrap();
    let claim_a = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim_a, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    let ev = StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: 1,
        outcome: ExternalOutcome::NotApplied,
        source: EvidenceSource::DownstreamStatus { authority_id: "srv".to_string() },
        observed_at_ms: 50,
        evidence_ref: "ref-na".to_string(),
    };
    assert_eq!(coord.reconcile_started(&ev).unwrap(), ReconcileOutcome::ReconciledNotApplied);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied);
    // Applied evidence NOW is contradictory (before B starts).
    assert_eq!(
        coord.record_completion("op1", &scope_a(), CompletionEvidence::Applied).unwrap(),
        CompletionOutcome::ContradictoryCertainty
    );
    // B claims fresh and starts: certainty returns to Uncertain.
    let claim_b = coord.claim_specific("op1", &scope_a(), "w1", 60, 1000).unwrap().unwrap();
    let out = coord.attempt(&claim_b, 60, |_| TransportOutcome::Applied).unwrap();
    assert_eq!(out, AttemptOutcome::Completed, "later attempt's completion must be accepted");
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
    assert!(rec.completed);
}

// ---- Final-audit regressions (B2, M1, m1, m2) ----

#[test]
fn b2_completion_evidence_unfenced_after_release_inside_transport() {
    // 2F agreed rule: completion evidence is unfenced by claim
    // token — it outranks local ownership (certainty contradiction
    // is the only fence). A mid-flight-released executor whose
    // transport nonetheless applied the operation completes the
    // record, exactly like record_completion would.
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let claim_in_transport = claim.clone();
    let out = coord
        .attempt(&claim, 10, |_| {
            // Mid-flight: the claim is released (abandoned) before
            // this executor's Applied outcome is recorded.
            let inner = DeliveryCoordinator::new(&store, policy());
            let _ = inner.release_claim(&claim_in_transport, 10).unwrap();
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::Completed);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.completed, "completion evidence completes despite released claim");
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
}

#[test]
fn b2_completion_does_not_overwrite_reconciled_not_applied() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let out = coord
        .attempt(&claim, 10, |_| {
            // Mid-flight: authoritative NotApplied lands first.
            let inner = DeliveryCoordinator::new(&store, policy());
            let ev = StartedEvidence {
                operation_id: "op1".to_string(),
                scope: scope_a(),
                attempted_generation: 1,
                outcome: ExternalOutcome::NotApplied,
                source: EvidenceSource::DownstreamStatus { authority_id: "srv".to_string() },
                observed_at_ms: 50,
                evidence_ref: "ref-midflight-na".to_string(),
            };
            assert_eq!(inner.reconcile_started(&ev).unwrap(), ReconcileOutcome::ReconciledNotApplied);
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::StaleAttemptIgnored);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied, "contradiction must win over last-writer");
    assert!(!rec.completed);
}

#[test]
fn b2_noncompletion_after_release_inside_transport_is_fenced() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let claim_in_transport = claim.clone();
    let out = coord
        .attempt(&claim, 10, |_| {
            let inner = DeliveryCoordinator::new(&store, policy());
            let _ = inner.release_claim(&claim_in_transport, 10).unwrap();
            TransportOutcome::Retryable { code: "late-retry", next_attempt_at_ms: 999 }
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::StaleAttemptIgnored);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.terminal.is_none(), "stale Retryable must not terminalize");
    assert_eq!(rec.next_attempt_at_ms, i64::MIN, "stale Retryable must not reschedule");
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain);
}

#[test]
fn m1_reconcile_applied_after_transport_terminal_accepted_like_record_completion() {
    // Evidence hierarchy is uniform: kind/certainty decide, and a
    // transport-Terminal (certainty still Uncertain) does not block
    // authoritative Applied evidence on EITHER evidence path.
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    coord.attempt(&claim, 10, |_| TransportOutcome::Terminal { code: "stop" }).unwrap();
    let ev = StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: 1,
        outcome: ExternalOutcome::Applied,
        source: EvidenceSource::DownstreamStatus { authority_id: "srv".to_string() },
        observed_at_ms: 50,
        evidence_ref: "ref-after-terminal".to_string(),
    };
    assert_eq!(coord.reconcile_started(&ev).unwrap(), ReconcileOutcome::ReconciledCompleted);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.completed);
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
    assert!(rec.terminal.is_none());
}

#[test]
fn m2_executor_report_requires_live_claim_of_reporting_worker() {
    // 2F agreed rule: ExecutorReport binds only while the
    // reporting worker holds the LIVE claim. Former-claimant
    // identity (last_claim_worker is provenance only) does not
    // authorize resolving uncertainty after release — downstream
    // status is the authoritative path for that window.
    let ev_for = |worker: &str, r: &str| StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: 1,
        outcome: ExternalOutcome::Applied,
        source: EvidenceSource::ExecutorReport { worker_id: worker.to_string() },
        observed_at_ms: 50,
        evidence_ref: r.to_string(),
    };
    // Live-claim window: wrong worker refused; holder (after a
    // restart recover_claim reattach) lands.
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    assert_eq!(
        coord.reconcile_started(&ev_for("w2", "ref-wrong-live")).unwrap(),
        ReconcileOutcome::SourceMismatch,
        "wrong worker refused while claim live (record still Uncertain: discriminating)"
    );
    let recovered = coord.recover_claim("op1", &scope_a(), "w1", 30).unwrap().unwrap();
    assert_eq!(recovered.claim.claim_token, claim.claim_token);
    assert_eq!(
        coord.reconcile_started(&ev_for("w1", "ref-live-holder")).unwrap(),
        ReconcileOutcome::ReconciledCompleted
    );

    // After-release window (fresh record): former holder's report
    // alone must NOT resolve uncertainty.
    let store2 = FakeStore::default();
    let coord2 = DeliveryCoordinator::new(&store2, policy());
    coord2.enqueue(intent("op1", scope_a())).unwrap();
    let claim2 = coord2.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord2.attempt(&claim2, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    coord2.release_claim(&claim2, 20).unwrap();
    let rec = coord2.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.claim.is_none());
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain);
    assert_eq!(
        coord2.reconcile_started(&ev_for("w1", "ref-after-release")).unwrap(),
        ReconcileOutcome::SourceMismatch,
        "former claimant report is not authoritative after release"
    );
    let rec = coord2.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain, "uncertainty unresolved by former holder");
    assert!(!rec.completed);
}

#[test]
fn m1_revoked_declaration_gates_same_worker_live_claim_return() {
    let store = FakeStore::default();
    let coord = coord_idem(&store);
    coord.enqueue(intent_idem("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 1000).unwrap().unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("crash") })
    }));
    // Control: registry-holding coordinator returns the live claim.
    assert!(coord.claim_specific("op1", &scope_a(), "w1", 50, 1000).unwrap().is_some());
    // Revoked (coordinator rebuilt without the declaration): even
    // the same-worker live-claim return is gated (audit m1).
    let revoked = DeliveryCoordinator::new(&store, policy());
    assert_eq!(revoked.claim_specific("op1", &scope_a(), "w1", 50, 1000).unwrap(), None);
}

#[test]
fn n2_notapplied_reconcile_clears_user_actionable_provenance() {
    let store = FakeStore::default();
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
    let claim = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    coord.attempt(&claim, 10, |_| TransportOutcome::UserActionable { code: "need" }).unwrap();
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.user_actionable_code, Some("need"));
    assert_eq!(rec.certainty, ExternalCertainty::Uncertain);
    let ev = StartedEvidence {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        attempted_generation: 1,
        outcome: ExternalOutcome::NotApplied,
        source: EvidenceSource::DownstreamStatus { authority_id: "srv".to_string() },
        observed_at_ms: 50,
        evidence_ref: "ref-na-after-ua".to_string(),
    };
    assert_eq!(coord.reconcile_started(&ev).unwrap(), ReconcileOutcome::ReconciledNotApplied);
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert_eq!(rec.certainty, ExternalCertainty::CertainNotApplied);
    assert_eq!(rec.user_actionable_code, None, "UA provenance cleared (audit-5 N2)");
    assert!(rec.terminal.is_none());
}

#[test]
fn b2_stale_completion_clears_newer_claim_and_displaced_writes_do_not_mutate() {
    // 2F table, third row: completion evidence may clear a newer
    // claim; subsequent writes from the displaced claimant must
    // not mutate the completed record.
    let store = FakeStore::default();
    let coord = coord_idem(&store);
    coord.enqueue(intent_idem("op1", scope_a())).unwrap();
    let claim_a = coord.claim_specific("op1", &scope_a(), "w1", 10, 100).unwrap().unwrap();
    let claim_a_in_transport = claim_a.clone();
    let mut claim_b_token = String::new();
    let out = coord
        .attempt(&claim_a, 10, |_| {
            // Mid-flight: A releases, B (idempotent reclaim) claims gen2.
            let inner = coord_idem(&store);
            let _ = inner.release_claim(&claim_a_in_transport, 15).unwrap();
            let b = inner.claim_specific("op1", &scope_a(), "w2", 20, 1000).unwrap().unwrap();
            claim_b_token = b.claim_token.clone();
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(claim_b_token, "op1#2");
    assert_eq!(out, AttemptOutcome::Completed, "A's completion evidence lands unfenced");
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.completed);
    assert!(rec.claim.is_none(), "newer claim cleared by completion evidence");
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
    assert_eq!(rec.last_outcome_code, Some("applied"));

    // Displaced claimant B: pre-send fencing (mark_started) refuses
    // both outcomes without invoking transport; record unchanged.
    let b_claim = Claim {
        operation_id: "op1".to_string(),
        scope: scope_a(),
        claim_token: claim_b_token.clone(),
        attempt_number: 2,
        expires_at_ms: 1000,
    };
    let mut called = false;
    let out_b = coord.attempt(&b_claim, 30, |_| {
        called = true;
        TransportOutcome::AcceptedResponsibilityTransferred
    }).unwrap();
    assert_eq!(out_b, AttemptOutcome::AlreadyCompleted);
    assert!(!called, "transport never invoked for displaced claimant");
    let rec = coord.inspect("op1", &scope_a()).unwrap().unwrap();
    assert!(rec.completed);
    assert_eq!(rec.last_outcome_code, Some("applied"), "completed record not mutated by displaced claimant");
    assert_eq!(rec.certainty, ExternalCertainty::CertainApplied);
}
