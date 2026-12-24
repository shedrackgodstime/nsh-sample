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
    }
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
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 2 });
    coord.enqueue(intent("op1", scope_a())).unwrap();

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
    let coord = DeliveryCoordinator::new(&store, policy());
    coord.enqueue(intent("op1", scope_a())).unwrap();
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
