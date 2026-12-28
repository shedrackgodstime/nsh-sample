//! Second independent delivery adapter: Vec-backed storage behind a
//! Mutex, exercised with real threads and Readiness as scope authority.
//! No sample application types are used.

use app_model::delivery::{
    AttemptOutcome, CompletionEvidence, DeliveryCoordinator, DeliveryIntent, DeliveryPolicy,
    DeliveryStore, DeliveryTx, RecordScope, StoredRecord, TransportOutcome,
};
use app_model::readiness::{DataAvailability, ReadinessCoordinator};
use std::sync::Mutex;

#[derive(Default)]
struct VecStore {
    records: Mutex<Vec<StoredRecord>>,
}

struct VecTx {
    staged: Vec<StoredRecord>,
}

impl DeliveryTx for VecTx {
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

impl DeliveryStore for VecStore {
    type Tx = VecTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut guard = self.records.lock().map_err(|_| ())?;
        let mut tx = VecTx {
            staged: guard.clone(),
        };
        let out = f(&mut tx)?;
        *guard = tx.staged;
        Ok(out)
    }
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

#[test]
fn concurrent_claims_exactly_one_wins() {
    let store = VecStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
    let scope = RecordScope::namespace("tenant-a", 1);
    coord.enqueue(intent("op1", scope.clone())).unwrap();

    let results: Vec<Option<String>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in ["w1", "w2"] {
            let coord_ref = &coord;
            let scope_ref = &scope;
            handles.push(s.spawn(move || {
                coord_ref
                    .claim_next(scope_ref, worker, 10, 10_000)
                    .unwrap()
                    .map(|c| c.claim_token)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });

    let winners = results.iter().filter(|r| r.is_some()).count();
    assert_eq!(
        winners, 1,
        "exactly one concurrent claim may succeed: {results:?}"
    );
}

#[test]
fn readiness_switch_pauses_old_scope_and_blocks_pre_send_attempt() {
    let store = VecStore::default();
    let mut readiness = ReadinessCoordinator::new();
    let old_token = readiness.begin_scope("tenant-a").unwrap();
    assert!(readiness.baseline_loaded(&old_token, DataAvailability::KnownPresent));
    let old_scope = RecordScope::namespace(old_token.namespace(), old_token.generation());

    let claim = {
        let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 })
            .with_scope_authority(&readiness);
        coord.enqueue(intent("op-old", old_scope.clone())).unwrap();
        coord
            .claim_next(&old_scope, "w1", 10, 10_000)
            .unwrap()
            .unwrap()
    };

    // Switch namespace: old token is now stale for new claims/attempts.
    let _new_token = readiness.begin_scope("tenant-b").unwrap();

    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 })
        .with_scope_authority(&readiness);
    // New claims for the old scope are refused.
    assert!(coord.claim_next(&old_scope, "w2", 20, 10_000).is_err());
    // The pre-switch claim must not initiate a send now.
    let mut called = false;
    let out = coord
        .attempt(&claim, 20, |_| {
            called = true;
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::ScopeStale);
    assert!(!called);
    // Record is retained paused (not completed, not deleted).
    let stored = coord.inspect("op-old", &old_scope).unwrap().value.unwrap();
    assert!(!stored.completed);
}

#[test]
fn redelivery_after_unknown_uses_same_identity_and_receiver_dedupes() {
    use std::collections::HashSet;

    let store = VecStore::default();
    // This test simulates a deduping receiver: declare idempotency
    // so the certainty gate permits reclaim after Unknown.
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 })
        .with_started_reclaim_declarations([("test/server".to_string(), 1)]);
    let scope = RecordScope::namespace("tenant-a", 1);
    let mut idem = intent("op1", scope.clone());
    idem.started_reclaim = app_model::delivery::StartedReclaimPolicy::IdempotentDeclared {
        authority_id: "test/server".to_string(),
        declaration_version: 1,
    };
    coord.enqueue(idem).unwrap();

    let mut applied_effects: HashSet<String> = HashSet::new();
    let mut send_ids: Vec<String> = Vec::new();

    // Attempt 1: receiver applies, but ack is lost (unknown outcome).
    let c1 = coord.claim_next(&scope, "w1", 10, 100).unwrap().unwrap();
    let out = coord
        .attempt(&c1, 10, |rec| {
            send_ids.push(rec.operation_id.clone());
            applied_effects.insert(rec.operation_id.clone());
            TransportOutcome::Unknown {
                code: "ack_lost",
                next_attempt_at_ms: 200,
            }
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::RetryScheduled);

    // Attempt 2: same identity/payload; receiver dedupes by operation id.
    let c2 = coord.claim_next(&scope, "w1", 200, 1000).unwrap().unwrap();
    let out = coord
        .attempt(&c2, 200, |rec| {
            send_ids.push(rec.operation_id.clone());
            applied_effects.insert(rec.operation_id.clone());
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::Completed);

    assert_eq!(send_ids, vec!["op1".to_string(), "op1".to_string()]);
    assert_eq!(applied_effects.len(), 1, "receiver dedupe by stable id");
}

#[test]
fn async_completion_evidence_after_progress_closes_record() {
    let store = VecStore::default();
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
    let scope = RecordScope::background("uploads");
    coord.enqueue(intent("op-bg", scope.clone())).unwrap();

    let claim = coord.claim_next(&scope, "w1", 10, 100).unwrap().unwrap();
    let out = coord
        .attempt(&claim, 10, |_| TransportOutcome::Progress {
            next_attempt_at_ms: 50,
        })
        .unwrap();
    assert_eq!(out, AttemptOutcome::ProgressRecorded);

    let recorded = coord
        .record_completion("op-bg", &scope, CompletionEvidence::Applied)
        .unwrap();
    assert_eq!(recorded, app_model::delivery::CompletionOutcome::Recorded);
}
