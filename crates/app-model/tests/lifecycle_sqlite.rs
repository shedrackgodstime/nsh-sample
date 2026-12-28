//! Module 7 durable SQLite adapter conformance (core tier):
//! restart recovery, cross-connection claim fencing, source-event
//! deduplication across reopen, malformed-record fail-loud
//! loading, shared LifecycleStore conformance suite, and the
//! M5 scope-switch wiring proof. Adapter lives in common/mod.rs.

mod common;

use app_model::lifecycle::*;
use common::*;
use rusqlite::params;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

#[test]
fn sqlite_adapter_conformance_suite() {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    run_conformance_suite(|| {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        Arc::new(SqlStore::open(&temp_db(&format!("conformance-{n}"))))
    });
}

#[test]
fn dedupe_and_recovery_survive_reopen() {
    let path = temp_db("reopen");
    let key = SourceEventKey::new("inbox", "evt-9");
    let att_gen;
    {
        let c = coordinator(Arc::new(SqlStore::open(&path)));
        let r = c
            .register_work("task", "w1", Some(key.clone()), "p", None, "local", None)
            .unwrap();
        assert!(r.created);
        let a = c.claim_attempt("w1", "exec-1", "att-1", 10_000).unwrap();
        att_gen = a.ownership_generation;
    }
    // Reopen with a fresh coordinator over the same file.
    let c2 = coordinator(Arc::new(SqlStore::open(&path)));
    let again = c2
        .register_work("task", "w1-other", Some(key), "p", None, "local", None)
        .unwrap();
    assert!(!again.created, "redelivery after restart dedupes durably");
    assert_eq!(again.work_id, "w1");
    let decisions = c2.recover().unwrap();
    assert_eq!(
        decisions,
        vec![("w1".to_string(), RecoveryDecision::Resume)]
    );
    let att = c2.inspect_attempt("att-1").unwrap().value.unwrap();
    assert_eq!(att.outcome, Some(AttemptOutcome::Interrupted));
    // The pre-restart executor cannot rewrite the recorded outcome.
    assert_eq!(
        c2.finish_attempt("att-1", "exec-1", att_gen, AttemptOutcome::Succeeded, true),
        Err(LifecycleError::OutcomeAlreadyRecorded)
    );
    cleanup(&path);
}

#[test]
fn concurrent_claim_two_connections_exactly_one_winner() {
    let path = temp_db("race");
    {
        let c = coordinator(Arc::new(SqlStore::open(&path)));
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
    }
    let start = Arc::new(Barrier::new(3));
    let results: Vec<Result<AttemptRecord, LifecycleError>> = std::thread::scope(|s| {
        let mut hs = Vec::new();
        for i in 0..2 {
            let start2 = start.clone();
            let path2 = path.clone();
            hs.push(s.spawn(move || {
                let c = coordinator(Arc::new(SqlStore::open(&path2)));
                start2.wait();
                c.claim_attempt("w1", &format!("exec-{i}"), &format!("att-{i}"), 10_000)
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
    cleanup(&path);
}

#[test]
fn concurrent_recovery_single_authoritative_transition() {
    let path = temp_db("recover-race");
    {
        let c = coordinator(Arc::new(SqlStore::open(&path)));
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
        c.claim_attempt("w1", "exec-1", "att-1", 10_000).unwrap();
    }
    let start = Arc::new(Barrier::new(3));
    let all: Vec<Vec<(String, RecoveryDecision)>> = std::thread::scope(|s| {
        let mut hs = Vec::new();
        for _ in 0..2 {
            let start2 = start.clone();
            let path2 = path.clone();
            hs.push(s.spawn(move || {
                let c = coordinator(Arc::new(SqlStore::open(&path2)));
                start2.wait();
                c.recover().unwrap()
            }));
        }
        start.wait();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    // Both passes derive Resume; the attempt outcome is recorded once.
    for decisions in &all {
        assert_eq!(decisions.len(), 1);
    }
    let c = coordinator(Arc::new(SqlStore::open(&path)));
    let att = c.inspect_attempt("att-1").unwrap().value.unwrap();
    assert_eq!(att.outcome, Some(AttemptOutcome::Interrupted));
    let w = c.inspect_work("w1").unwrap().value.unwrap();
    assert_eq!(w.state, WorkState::Eligible);
    // Exactly one new claim can now succeed.
    assert!(c.claim_attempt("w1", "exec-2", "att-2", 10_000).is_ok());
    assert_eq!(
        c.claim_attempt("w1", "exec-3", "att-3", 10_000),
        Err(LifecycleError::ClaimConflict)
    );
    cleanup(&path);
}

#[test]
fn transfer_survives_reopen_and_linearizes_once() {
    let path = temp_db("transfer");
    let att_gen;
    {
        let c = coordinator(Arc::new(SqlStore::open(&path)));
        c.register_work("task", "w1", None, "p", Some("a".into()), "a", None)
            .unwrap();
        let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
        att_gen = a.ownership_generation;
        c.prepare_transfer("w1", "b").unwrap();
        c.accept_transfer("w1", "b").unwrap();
        // Crash here: accepted but not linearized by the old coordinator.
    }
    let c2 = coordinator(Arc::new(SqlStore::open(&path)));
    // Recovery linearizes from the durable transition record.
    assert_eq!(c2.recover_transfer("w1").unwrap(), "b");
    let w = c2.inspect_work("w1").unwrap().value.unwrap();
    assert_eq!(w.obligation_owner, "b");
    assert!(w.transfer.is_none());
    assert_eq!(
        c2.finish_attempt("att-1", "e1", att_gen, AttemptOutcome::Succeeded, true),
        Err(LifecycleError::StaleExecutor),
        "pre-transfer executor fenced after linearization"
    );
    cleanup(&path);
}

#[test]
fn malformed_work_row_aborts_load_and_survives_no_writeback() {
    let path = temp_db("malformed-work");
    let c = coordinator(Arc::new(SqlStore::open(&path)));
    c.register_work("task", "good-1", None, "p", None, "local", None)
        .unwrap();
    {
        let conn = reopen(&path);
        conn.execute(
            "INSERT INTO lifecycle_work (work_id, definition_id, definition_version, durability, state,\
             dependencies, payload_ref, declaration_generation, ownership_generation, obligation_owner,\
             validity_generation, transfer_generation) VALUES (X'FFFE', 'task', 1, 'durable', 'registered', '', 'p', 0, 0, 'local', 0, 0)",
            [],
        ).unwrap();
    }
    // Any transaction now fails loudly at load...
    assert_eq!(
        c.register_work("task", "good-2", None, "p", None, "local", None),
        Err(LifecycleError::Store)
    );
    // ...and the corrupt row was NOT deleted by a writeback.
    let conn = reopen(&path);
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM lifecycle_work", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        n, 2,
        "valid row + corrupt row both still present; load failure touched nothing"
    );
    cleanup(&path);
}

#[test]
fn malformed_attempt_and_generation_rows_abort_load() {
    let path = temp_db("malformed-att");
    let c = coordinator(Arc::new(SqlStore::open(&path)));
    c.register_work("task", "w1", None, "p", None, "local", None)
        .unwrap();
    c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    {
        let conn = reopen(&path);
        conn.execute(
            "INSERT INTO lifecycle_attempt (attempt_id, work_id, executor_id, ownership_generation, state, claim_expires_at_ms, claim_instance) VALUES (X'FFFE', 'w1', 'e', 1, 'claimed', 100, 'i')", []).unwrap();
        conn.execute(
            "INSERT INTO lifecycle_generations (scope, generation) VALUES (X'FFFE', 7)",
            [],
        )
        .unwrap();
    }
    assert_eq!(
        c.inspect_work("w1").unwrap_err().code,
        "store",
        "load failure is explicit, tx aborted"
    );
    let conn = reopen(&path);
    let attempts: i64 = conn
        .query_row("SELECT COUNT(*) FROM lifecycle_attempt", [], |r| r.get(0))
        .unwrap();
    let gens: i64 = conn
        .query_row("SELECT COUNT(*) FROM lifecycle_generations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        (attempts, gens),
        (2, 1),
        "no writeback after failed load: rows untouched"
    );
    cleanup(&path);
}

#[test]
fn unknown_persisted_enum_values_are_explicit_errors() {
    let path = temp_db("malformed-enum");
    let c = coordinator(Arc::new(SqlStore::open(&path)));
    c.register_work("task", "w1", None, "p", None, "local", None)
        .unwrap();
    {
        let conn = reopen(&path);
        conn.execute(
            "UPDATE lifecycle_work SET durability='bogus' WHERE work_id='w1'",
            [],
        )
        .unwrap();
    }
    assert_eq!(
        c.inspect_work("w1").unwrap_err().code,
        "store",
        "unknown durability must error, not default"
    );
    {
        let conn = reopen(&path);
        conn.execute(
            "UPDATE lifecycle_work SET durability='durable', state='bogus' WHERE work_id='w1'",
            [],
        )
        .unwrap();
    }
    assert_eq!(
        c.inspect_work("w1").unwrap_err().code,
        "store",
        "unknown work state must error"
    );
    cleanup(&path);
}

#[test]
fn writeback_failure_rolls_back_atomically() {
    let path = temp_db("writeback-fail");
    let c = coordinator(Arc::new(SqlStore::open(&path)));
    c.register_work("task", "orig", None, "p", None, "local", None)
        .unwrap();
    {
        // Force every lifecycle_work INSERT to abort at writeback.
        let conn = reopen(&path);
        conn.execute_batch(
            "CREATE TRIGGER fail_insert BEFORE INSERT ON lifecycle_work              BEGIN SELECT RAISE(ABORT, 'injected writeback failure'); END;",
        ).unwrap();
    }
    let r = c.register_work("task", "new1", None, "p", None, "local", None);
    assert!(r.is_err(), "writeback failure surfaces as Err: {r:?}");
    {
        let conn = reopen(&path);
        conn.execute_batch("DROP TRIGGER fail_insert").unwrap();
    }
    // Original row intact, no partial writeback visible.
    let ids: Vec<String> = {
        let conn = reopen(&path);
        let mut stmt = conn
            .prepare("SELECT work_id FROM lifecycle_work ORDER BY work_id")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    };
    assert_eq!(ids, vec!["orig".to_string()]);
    cleanup(&path);
}

// ---- M5+M7 wiring proof: Composition scope switches drive lifecycle
// validity generations (host wiring pattern from M7 contract §6.2). ----
// Minimal CompositionStore over the same file/store handle. Only the
// scope-head surface is persistent; delivery/domain methods are
// in-transaction stubs unused by this test (labelled, not proof).

use app_model::composition::{
    Composition, CompositionStore, Receipt as CompReceipt, ScopeHead as CompScopeHead,
};

pub struct CompTx {
    head: CompScopeHead,
}

impl app_model::composition::ComposedTx for CompTx {
    fn scope_head(&self) -> CompScopeHead {
        self.head.clone()
    }
    fn claim_owner_epoch(&mut self) -> Result<u64, ()> {
        self.head.owner_epoch += 1;
        Ok(self.head.owner_epoch)
    }
    fn guard_scope(&mut self, expected: Option<&(String, u64, u64)>) -> Result<bool, ()> {
        let Some((ns, gen_val, ep)) = expected else {
            return Ok(true);
        };
        Ok(self.head.namespace.as_deref() == Some(ns.as_str())
            && self.head.generation == *gen_val
            && (*ep == 0 || self.head.owner_epoch == *ep))
    }
    fn advance_scope(&mut self, ns: Option<String>, ep: u64) -> Result<u64, ()> {
        self.head.namespace = ns;
        self.head.generation += 1;
        if ep > 0 {
            self.head.owner_epoch = ep;
        }
        Ok(self.head.generation)
    }
    fn receipt(&self, _id: &str) -> Option<CompReceipt> {
        None
    }
    fn put_receipt(&mut self, _r: CompReceipt) -> Result<(), ()> {
        Ok(())
    }
    fn insert_delivery(&mut self, _r: StoredRecord) -> Result<(), ()> {
        Ok(())
    }
    fn delivery_records(&self) -> Vec<StoredRecord> {
        vec![]
    }
    fn delivery_replace(&mut self, _r: StoredRecord) -> Result<(), ()> {
        Ok(())
    }
    fn delivery_remove(&mut self, _id: &str, _s: &RecordScope) -> Result<(), ()> {
        Ok(())
    }
    fn domain_get(&self, _k: &str) -> Option<String> {
        None
    }
    fn domain_put(&mut self, _k: &str, _v: &str) -> Result<(), ()> {
        Ok(())
    }
    fn apply_section(&mut self, _s: &str, _rows: &[(String, String)]) -> Result<(), ()> {
        Ok(())
    }
}

use app_model::delivery::{RecordScope, StoredRecord};

impl CompositionStore for SqlStore {
    type Tx = CompTx;
    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let conn = reopen(&self.path);
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS comp_head (id INTEGER PRIMARY KEY CHECK (id=1),\
             namespace TEXT, generation INTEGER NOT NULL, owner_epoch INTEGER NOT NULL DEFAULT 0);\
             INSERT OR IGNORE INTO comp_head VALUES (1, NULL, 0, 0);",
        )
        .map_err(|_| ())?;
        conn.execute_batch("BEGIN IMMEDIATE").map_err(|_| ())?;
        let (ns, gen_val, ep): (Option<String>, i64, i64) = conn
            .query_row(
                "SELECT namespace, generation, owner_epoch FROM comp_head WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| ())?;
        let mut tx = CompTx {
            head: CompScopeHead {
                namespace: ns,
                generation: gen_val as u64,
                owner_epoch: ep as u64,
            },
        };
        match f(&mut tx) {
            Ok(v) => {
                conn.execute(
                    "UPDATE comp_head SET namespace=?1, generation=?2, owner_epoch=?3 WHERE id=1",
                    params![
                        tx.head.namespace,
                        tx.head.generation as i64,
                        tx.head.owner_epoch as i64
                    ],
                )
                .map_err(|_| ())?;
                conn.execute_batch("COMMIT").map_err(|_| ())?;
                Ok(v)
            }
            Err(()) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(())
            }
        }
    }
    fn scope_head(&self) -> Result<CompScopeHead, ()> {
        // Reuse transact read path via a fresh connection.
        let conn = reopen(&self.path);
        let _ = conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS comp_head (id INTEGER PRIMARY KEY CHECK (id=1),\
             namespace TEXT, generation INTEGER NOT NULL, owner_epoch INTEGER NOT NULL DEFAULT 0);\
             INSERT OR IGNORE INTO comp_head VALUES (1, NULL, 0, 0);",
        );
        let (ns, gen_val, ep): (Option<String>, i64, i64) = conn
            .query_row(
                "SELECT namespace, generation, owner_epoch FROM comp_head WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| ())?;
        Ok(CompScopeHead {
            namespace: ns,
            generation: gen_val as u64,
            owner_epoch: ep as u64,
        })
    }
    fn snapshot_sections(&self, sections: &[&str]) -> Vec<(String, Vec<(String, String)>)> {
        sections.iter().map(|s| (s.to_string(), vec![])).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WireKey {
    Values,
}

// Stub DeliveryStore for the wiring test: Composition's type bound
// requires it; delivery behaviour is NOT exercised here (proof for
// delivery lives in composition_sqlite.rs / delivery suites).
pub struct StubDelivTx;
impl app_model::delivery::DeliveryTx for StubDelivTx {
    fn records(&self) -> Vec<StoredRecord> {
        vec![]
    }
    fn insert(&mut self, _r: StoredRecord) -> Result<(), ()> {
        Ok(())
    }
    fn replace(&mut self, _r: StoredRecord) -> Result<(), ()> {
        Err(())
    }
    fn remove(&mut self, _id: &str, _scope: &RecordScope) -> Result<(), ()> {
        Ok(())
    }
}
impl app_model::delivery::DeliveryStore for SqlStore {
    type Tx = StubDelivTx;
    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = StubDelivTx;
        f(&mut tx)
    }
}

struct WireSource;
struct WireQuery;
impl app_model::query::Query<WireSource, WireKey> for WireQuery {
    type Output = u64;
    fn dependencies(&self) -> Vec<WireKey> {
        vec![WireKey::Values]
    }
    fn execute(&self, _s: &WireSource) -> Result<Option<u64>, String> {
        Ok(None)
    }
}

use app_model::query::{ChangeBus as WireBus, QueryManager as WireQM};

#[test]
fn composition_scope_switch_invalidates_lifecycle_validity() {
    let path = temp_db("wire");
    let store = SqlStore::open(&path);
    let bus = WireBus::<WireKey>::new();
    let queries = Arc::new(WireQM::new(Arc::new(WireSource), bus.clone()));
    let _q = queries.observe(WireQuery);
    let comp = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries,
        bus,
        app_model::delivery::DeliveryPolicy { max_attempts: 5 },
    ));
    let life = coordinator(Arc::new(SqlStore::open(&path)));
    // Host wiring: composition gen 1 -> lifecycle validity gen 1.
    let h1 = comp.begin_scope("tenant-a").unwrap();
    assert_eq!(h1.durable_generation(), 1);
    life.advance_validity_generation("tenant-a").unwrap();
    life.register_work(
        "task",
        "w1",
        None,
        "p",
        Some("tenant-a".into()),
        "tenant-a",
        Some("tenant-a".into()),
    )
    .unwrap();
    let att = life.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
    // Composition switches scope (gen 2); host mirrors validity.
    comp.begin_scope("tenant-b").unwrap();
    life.advance_validity_generation("tenant-a").unwrap();
    // Finishing under the stale validity generation is rejected
    // and records nothing.
    assert_eq!(
        life.finish_attempt(
            "att-1",
            "e1",
            att.ownership_generation,
            AttemptOutcome::Succeeded,
            true
        ),
        Err(LifecycleError::StaleValidity)
    );
    assert_eq!(life.inspect_attempt("att-1").unwrap().value.unwrap().outcome, None);
    cleanup(&path);
}
