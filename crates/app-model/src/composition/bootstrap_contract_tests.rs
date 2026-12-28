//! Migration-only bootstrap contract tests (moved in-crate; no public bypass).

//! Composition conformance suite (contract §10, rev. 3.1): all 18
//! probes against the **durable SQLite adapter**, plus the logic-
//! only adapter cases that are honestly provable there.
//!
//! Adapter declaration (contract §5.3): `BEGIN IMMEDIATE`
//! transactions + atomic conditional write on the scope head row.
//! One connection per `transact` call (no shared `Mutex<Connection>`
//! serialization): cross-connection races are real in these probes.
//! WAL + `synchronous=FULL` + `busy_timeout`.
//!
//! What each adapter proves (labelled, never blurred):
//! - SQLite adapter: everything, including restart (reopen file),
//!   cross-connection scope/claim races, purge survival.
//! - In-memory logic adapter: lifecycle logic only. It must NOT be
//!   cited for probes 1, 6, 12–16 (see composition-contract §10).

use crate::command::{
    Command, CommandId, CommandOutcome, DeliveryState, LocalCommit, Mutation, MutationError,
    Rejection, RejectionKind,
};
use crate::composition::ScopeHandle;
use crate::composition::{
    BootstrapOutcome, ComposedTx, Composition, CompositionStore, Receipt, RemoteSnapshot, ScopeHead,
};
use crate::delivery::{
    AttemptOutcome, Claim, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx, GuardOutcome,
    RecordScope, StoredRecord, TransportOutcome,
};
use crate::query::{ChangeBus, ObservableQuery, QueryManager};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Values,
    Profile,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS scope_head (id INTEGER PRIMARY KEY CHECK (id = 1),
  namespace TEXT, generation INTEGER NOT NULL, owner_epoch INTEGER NOT NULL DEFAULT 0);
INSERT OR IGNORE INTO scope_head (id, namespace, generation, owner_epoch) VALUES (1, NULL, 0, 0);
CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sections (section TEXT NOT NULL, k TEXT NOT NULL, v TEXT NOT NULL,
  PRIMARY KEY (section, k));
CREATE TABLE IF NOT EXISTS receipts (
  operation_id TEXT PRIMARY KEY, command TEXT NOT NULL,
  request_fingerprint TEXT NOT NULL, outcome_enqueued INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS delivery_records (
  operation_id TEXT PRIMARY KEY,
  scope_kind TEXT NOT NULL, namespace TEXT, generation INTEGER, scope_lane TEXT,
  command TEXT NOT NULL, payload TEXT NOT NULL, created_at_ms INTEGER NOT NULL,
  ordering_lane TEXT, sequence INTEGER NOT NULL UNIQUE,
  claim_token TEXT, claim_worker TEXT, claim_expires_at_ms INTEGER,
  attempt_count INTEGER NOT NULL, next_attempt_at_ms INTEGER NOT NULL,
  completed INTEGER NOT NULL, terminal_code TEXT, terminal_exhausted INTEGER,
  user_actionable_code TEXT, last_outcome_code TEXT,
  claim_started INTEGER NOT NULL DEFAULT 0, external_certainty TEXT NOT NULL DEFAULT 'not_started',
  uncertain_since_ms INTEGER, last_reconcile_evidence_ref TEXT, started_reclaim TEXT NOT NULL DEFAULT 'retain', terminal_kind TEXT, last_claim_worker TEXT);
";

fn reopen(path: &PathBuf) -> Connection {
    let conn = Connection::open(path).expect("open sqlite db");
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "synchronous", "FULL").unwrap();
    conn.pragma_update(None, "busy_timeout", 10000).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    // ALTER path for pre-existing tables lacking new columns
    // (migration is loud on any other error).
    for col in [
        "claim_started INTEGER NOT NULL DEFAULT 0",
        "external_certainty TEXT NOT NULL DEFAULT 'not_started'",
        "uncertain_since_ms INTEGER",
        "last_reconcile_evidence_ref TEXT",
        "started_reclaim TEXT NOT NULL DEFAULT 'retain'",
        "terminal_kind TEXT",
        "last_claim_worker TEXT",
    ] {
        match conn.execute(
            &format!("ALTER TABLE delivery_records ADD COLUMN {col}"),
            [],
        ) {
            Ok(_) => {}
            Err(e) if e.to_string().contains("duplicate column") => {}
            Err(e) => panic!("delivery_records ALTER failed: {e}"),
        }
    }
    {
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if v < 3 {
            conn.execute_batch(
                "UPDATE delivery_records SET external_certainty='certain_applied' WHERE completed=1;
                 UPDATE delivery_records SET external_certainty='uncertain' WHERE terminal_code IS NOT NULL AND COALESCE(terminal_exhausted,0)=0 AND completed=0 AND attempt_count>0;
                 UPDATE delivery_records SET external_certainty='uncertain' WHERE attempt_count>0 AND completed=0 AND (user_actionable_code IS NOT NULL OR terminal_code IS NOT NULL);
                 UPDATE delivery_records SET terminal_kind=CASE WHEN COALESCE(terminal_exhausted,0)=1 THEN 'budget' ELSE 'transport' END WHERE terminal_code IS NOT NULL AND terminal_kind IS NULL;
                 UPDATE delivery_records SET claim_started=1, external_certainty='uncertain' WHERE claim_token IS NOT NULL AND completed=0;
                 UPDATE delivery_records SET last_claim_worker=claim_worker WHERE claim_worker IS NOT NULL AND last_claim_worker IS NULL;
                 UPDATE delivery_records SET external_certainty='uncertain' WHERE claim_token IS NULL AND attempt_count>0 AND completed=0 AND terminal_code IS NULL AND user_actionable_code IS NULL;
                 PRAGMA user_version=3;",
            ).expect("delivery migration v3 backfill");
        }
    }
    conn
}

/// Deterministic pause inside the first DeliveryStore transaction
/// after arming (probe 13c guard->invoke window).
struct InspectGate {
    entered: Barrier,
    proceed: Barrier,
    fired: AtomicBool,
}

impl InspectGate {
    fn new() -> Self {
        InspectGate {
            entered: Barrier::new(2),
            proceed: Barrier::new(2),
            fired: AtomicBool::new(false),
        }
    }
}

#[derive(Clone)]
struct SqlStore {
    path: PathBuf,
    fail_next_commit: Arc<AtomicBool>,
    fail_next_scope_head: Arc<AtomicBool>,
    inspect_gate: Arc<Mutex<Option<Arc<InspectGate>>>>,
}

impl SqlStore {
    fn open(path: &PathBuf) -> Self {
        let _ = reopen(path);
        SqlStore {
            path: path.clone(),
            fail_next_commit: Arc::new(AtomicBool::new(false)),
            fail_next_scope_head: Arc::new(AtomicBool::new(false)),
            inspect_gate: Arc::new(Mutex::new(None)),
        }
    }

    fn fail_next_scope_head(&self) {
        self.fail_next_scope_head.store(true, Ordering::SeqCst);
    }

    fn fail_next_commit(&self) {
        self.fail_next_commit.store(true, Ordering::SeqCst);
    }

    fn arm_inspect_gate(&self, gate: Arc<InspectGate>) {
        *self.inspect_gate.lock().unwrap() = Some(gate);
    }

    fn count(&self, table: &str) -> i64 {
        let conn = reopen(&self.path);
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    fn value(&self, key: &str) -> Option<String> {
        let conn = reopen(&self.path);
        conn.query_row("SELECT v FROM kv WHERE k = ?1", params![key], |r| r.get(0))
            .optional()
            .unwrap()
    }

    fn receipt_count(&self) -> i64 {
        self.count("receipts")
    }
}

// ---- scope head helpers (used inside adapter tx) ----

fn read_head(conn: &Connection) -> ScopeHead {
    let (ns, generation, owner_epoch): (Option<String>, i64, i64) = conn
        .query_row(
            "SELECT namespace, generation, owner_epoch FROM scope_head WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    ScopeHead {
        namespace: ns,
        generation: generation as u64,
        owner_epoch: owner_epoch as u64,
    }
}

struct SqlTx {
    conn: Connection,
    fail_commit: bool,
}

impl ComposedTx for SqlTx {
    fn scope_head(&self) -> ScopeHead {
        read_head(&self.conn)
    }

    fn claim_owner_epoch(&mut self) -> Result<u64, ()> {
        self.conn
            .execute(
                "UPDATE scope_head SET owner_epoch = owner_epoch + 1 WHERE id = 1",
                [],
            )
            .map_err(|_| ())?;
        Ok(read_head(&self.conn).owner_epoch)
    }

    fn guard_scope(&mut self, expected: Option<&(String, u64, u64)>) -> Result<bool, ()> {
        let Some((ns, generation, owner_epoch)) = expected else {
            return Ok(true);
        };
        // §5.3 atomic conditional write: no-op UPDATE that must take
        // the head row's write lock. Under BEGIN IMMEDIATE the writer
        // lock is already ours; the conditional UPDATE additionally
        // asserts currency at write time.
        let changed = self
            .conn
            .execute(
                "UPDATE scope_head SET generation = generation \
                 WHERE id = 1 AND namespace = ?1 AND generation = ?2 \
                 AND (?3 = 0 OR owner_epoch = ?3)",
                params![ns, *generation as i64, *owner_epoch as i64],
            )
            .map_err(|_| ())?;
        Ok(changed == 1)
    }

    fn advance_scope(&mut self, namespace: Option<String>, owner_epoch: u64) -> Result<u64, ()> {
        self.conn
            .execute(
                "UPDATE scope_head SET namespace = ?1, generation = generation + 1, \
                 owner_epoch = CASE WHEN ?2 > 0 THEN ?2 ELSE owner_epoch END WHERE id = 1",
                params![namespace, owner_epoch as i64],
            )
            .map_err(|_| ())?;
        Ok(read_head(&self.conn).generation)
    }

    fn receipt(&self, operation_id: &str) -> Option<Receipt> {
        self.conn
            .query_row(
                "SELECT operation_id, command, request_fingerprint, outcome_enqueued, created_at_ms \
                 FROM receipts WHERE operation_id = ?1",
                params![operation_id],
                |r| {
                    Ok(Receipt {
                        operation_id: r.get(0)?,
                        command: r.get(1)?,
                        request_fingerprint: r.get(2)?,
                        outcome_enqueued: r.get::<_, i64>(3)? != 0,
                        created_at_ms: r.get(4)?,
                    })
                },
            )
            .optional()
            .unwrap()
    }

    fn put_receipt(&mut self, receipt: Receipt) -> Result<(), ()> {
        self.conn
            .execute(
                "INSERT INTO receipts(operation_id,command,request_fingerprint,outcome_enqueued,created_at_ms) \
                 VALUES(?1,?2,?3,?4,?5)",
                params![
                    receipt.operation_id,
                    receipt.command,
                    receipt.request_fingerprint,
                    receipt.outcome_enqueued as i64,
                    receipt.created_at_ms
                ],
            )
            .map_err(|_| ())?;
        Ok(())
    }

    fn insert_delivery(&mut self, record: StoredRecord) -> Result<(), ()> {
        insert_record(&self.conn, &record)
    }

    fn delivery_records(&self) -> Vec<StoredRecord> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {DELIVERY_COLS} FROM delivery_records ORDER BY sequence"
            ))
            .unwrap();
        let rows = stmt.query_map([], decode_record).unwrap();
        // Fail loud on corrupt/unknown-enum rows: never silently
        // drop a delivery record (audit M2). Test adapter only.
        rows.collect::<Result<Vec<_>, _>>()
            .expect("delivery_records decode failed: corrupt or unknown enum value")
    }

    fn delivery_replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        replace_record(&self.conn, &record)
    }

    fn delivery_remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        delete_record(&self.conn, operation_id, scope)
    }

    fn domain_get(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT v FROM kv WHERE k = ?1", params![key], |r| r.get(0))
            .optional()
            .unwrap()
    }

    fn domain_put(&mut self, key: &str, value: &str) -> Result<(), ()> {
        self.conn
            .execute(
                "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                params![key, value],
            )
            .map_err(|_| ())?;
        Ok(())
    }

    fn apply_section(&mut self, section: &str, rows: &[(String, String)]) -> Result<(), ()> {
        for (k, v) in rows {
            self.conn
                .execute(
                    "INSERT INTO sections(section,k,v) VALUES(?1,?2,?3) \
                     ON CONFLICT(section,k) DO UPDATE SET v=excluded.v",
                    params![section, k, v],
                )
                .map_err(|_| ())?;
        }
        Ok(())
    }
}

impl CompositionStore for SqlStore {
    type Tx = SqlTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let conn = reopen(&self.path);
        conn.execute_batch("BEGIN IMMEDIATE").map_err(|_| ())?;
        let mut tx = SqlTx {
            conn,
            fail_commit: self.fail_next_commit.swap(false, Ordering::SeqCst),
        };
        match f(&mut tx) {
            Ok(v) => {
                if tx.fail_commit {
                    let _ = tx.conn.execute_batch("ROLLBACK");
                    return Err(());
                }
                tx.conn.execute_batch("COMMIT").map_err(|_| ())?;
                Ok(v)
            }
            Err(e) => {
                let _ = tx.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    fn scope_head(&self) -> Result<ScopeHead, ()> {
        if self.fail_next_scope_head.swap(false, Ordering::SeqCst) {
            return Err(());
        }
        Ok(read_head(&reopen(&self.path)))
    }

    fn snapshot_sections(&self, sections: &[&str]) -> Vec<(String, Vec<(String, String)>)> {
        // §6.4: ONE deferred read transaction for the whole batch —
        // every section comes from the same WAL snapshot, even
        // while writers commit on other connections.
        let conn = reopen(&self.path);
        conn.execute_batch("BEGIN").unwrap();
        let mut out = Vec::new();
        for section in sections {
            let mut stmt = conn
                .prepare("SELECT k, v FROM sections WHERE section = ?1 ORDER BY k")
                .unwrap();
            let rows = stmt
                .query_map(params![section], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .unwrap();
            let collected: Vec<(String, String)> = rows.filter_map(Result::ok).collect();
            out.push(((*section).to_string(), collected));
        }
        let _ = conn.execute_batch("COMMIT");
        out
    }
}

impl DeliveryStore for SqlStore {
    type Tx = SqlDelivTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        // Probe 13c hook: pause inside the first delivery tx after
        // arming, before BEGIN — i.e. after the initiation guard
        // committed, before transport is invoked.
        let gate = self.inspect_gate.lock().unwrap().clone();
        if let Some(g) = gate {
            if !g.fired.swap(true, Ordering::SeqCst) {
                g.entered.wait();
                g.proceed.wait();
            }
        }
        let conn = reopen(&self.path);
        conn.execute_batch("BEGIN IMMEDIATE").map_err(|_| ())?;
        let mut tx = SqlDelivTx { conn };
        match f(&mut tx) {
            Ok(v) => {
                tx.conn.execute_batch("COMMIT").map_err(|_| ())?;
                Ok(v)
            }
            Err(e) => {
                let _ = tx.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

struct SqlDelivTx {
    conn: Connection,
}

impl DeliveryTx for SqlDelivTx {
    fn guard_scope(&mut self, scope: &RecordScope) -> Result<bool, ()> {
        // §5.3/§5.6.1 conditional write on the head row, inside the
        // claim transaction (BEGIN IMMEDIATE already held).
        match scope {
            RecordScope::Namespace {
                namespace,
                generation,
            } => {
                let changed = self
                    .conn
                    .execute(
                        "UPDATE scope_head SET generation = generation \
                         WHERE id = 1 AND namespace = ?1 AND generation = ?2",
                        params![namespace, *generation as i64],
                    )
                    .map_err(|_| ())?;
                Ok(changed == 1)
            }
            RecordScope::Background { .. } => Ok(true),
        }
    }

    fn guard_scope_typed(
        &mut self,
        scope: &RecordScope,
        owner_epoch: Option<u64>,
    ) -> Result<GuardOutcome, ()> {
        let current = self.guard_scope(scope)?;
        if !current {
            return Ok(GuardOutcome::Stale);
        }
        if let (RecordScope::Namespace { .. }, Some(epoch)) = (scope, owner_epoch) {
            if epoch > 0 {
                let head_epoch: i64 = self
                    .conn
                    .query_row("SELECT owner_epoch FROM scope_head WHERE id = 1", [], |r| {
                        r.get(0)
                    })
                    .map_err(|_| ())?;
                if head_epoch != epoch as i64 {
                    return Ok(GuardOutcome::Stale);
                }
            }
        }
        Ok(GuardOutcome::Current)
    }

    fn records(&self) -> Vec<StoredRecord> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {DELIVERY_COLS} FROM delivery_records ORDER BY sequence"
            ))
            .unwrap();
        let rows = stmt.query_map([], decode_record).unwrap();
        // Fail loud on corrupt/unknown-enum rows: never silently
        // drop a delivery record (audit M2). Test adapter only.
        rows.collect::<Result<Vec<_>, _>>()
            .expect("delivery_records decode failed: corrupt or unknown enum value")
    }
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        insert_record(&self.conn, &record)
    }
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        replace_record(&self.conn, &record)
    }
    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        delete_record(&self.conn, operation_id, scope)
    }
}

// ---- delivery record codec (same shape as durable test) ----

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn scope_columns(scope: &RecordScope) -> (String, Option<String>, Option<i64>, Option<String>) {
    match scope {
        RecordScope::Namespace {
            namespace,
            generation,
        } => (
            "namespace".to_string(),
            Some(namespace.clone()),
            Some(*generation as i64),
            None,
        ),
        RecordScope::Background { lane } => {
            ("background".to_string(), None, None, Some(lane.clone()))
        }
    }
}

fn decode_scope(
    kind: String,
    namespace: Option<String>,
    generation: Option<i64>,
    lane: Option<String>,
) -> RecordScope {
    if kind == "namespace" {
        RecordScope::namespace(
            namespace.unwrap_or_default(),
            generation.unwrap_or(0) as u64,
        )
    } else {
        RecordScope::background(lane.unwrap_or_default())
    }
}

fn decode_record(row: &rusqlite::Row) -> rusqlite::Result<StoredRecord> {
    let scope = decode_scope(row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?);
    let terminal_code: Option<String> = row.get(16)?;
    let terminal_exhausted: Option<i64> = row.get(17)?;
    let user_code: Option<String> = row.get(18)?;
    let last_code: Option<String> = row.get(19)?;
    let claim_token: Option<String> = row.get(10)?;
    let claim_worker: Option<String> = row.get(11)?;
    let claim_expires: Option<i64> = row.get(12)?;
    let claim_started_flag = row.get::<_, i64>(20)? != 0;
    let decoded_terminal_kind: Option<crate::delivery::TerminalKind> = {
        let raw_kind: Option<String> = row.get(25).unwrap_or(None);
        match raw_kind.as_deref() {
            Some("budget") => Some(crate::delivery::TerminalKind::BudgetExhausted),
            Some("transport") => Some(crate::delivery::TerminalKind::TransportTerminal),
            Some("definitive") => Some(crate::delivery::TerminalKind::DefinitivelyNotApplied),
            Some(_) => return Err(rusqlite::Error::InvalidQuery),
            None => {
                // Legacy rows predating the kind column. The
                // exhausted fallback applies ONLY to NULL here:
                // migration backfills kinds at open, so a NULL
                // kind with a terminal code should not arise on
                // migrated files — this path is the documented
                // legacy residue (audit-5 N3), never a decision
                // input for present-but-bogus values (those Err).
                if terminal_code.is_some() {
                    Some(if terminal_exhausted.unwrap_or(0) != 0 {
                        crate::delivery::TerminalKind::BudgetExhausted
                    } else {
                        crate::delivery::TerminalKind::TransportTerminal
                    })
                } else {
                    None
                }
            }
        }
    };
    Ok(StoredRecord {
        intent: DeliveryIntent {
            operation_id: row.get(0)?,
            scope,
            command: row.get(5)?,
            payload: row.get(6)?,
            created_at_ms: row.get(7)?,
            ordering_lane: row.get(8)?,
            started_reclaim: {
                let raw: String = row.get(24)?;
                if let Some(rest) = raw.strip_prefix("idem:") {
                    match rest.rsplit_once('@') {
                        Some((authority, version)) => {
                            crate::delivery::StartedReclaimPolicy::IdempotentDeclared {
                                authority_id: authority.to_string(),
                                declaration_version: version
                                    .parse()
                                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                            }
                        }
                        None => return Err(rusqlite::Error::InvalidQuery),
                    }
                } else if raw == "retain" {
                    crate::delivery::StartedReclaimPolicy::RetainUncertain
                } else {
                    return Err(rusqlite::Error::InvalidQuery);
                }
            },
        },
        sequence: row.get::<_, i64>(9)? as u64,
        claim: claim_token.map(|token| crate::delivery::ClaimInfo {
            claim_token: token,
            worker_id: claim_worker.unwrap_or_default(),
            expires_at_ms: claim_expires.unwrap_or(0),
            started: claim_started_flag,
        }),
        attempt_count: row.get::<_, i64>(13)? as u64,
        next_attempt_at_ms: row.get(14)?,
        completed: row.get::<_, i64>(15)? != 0,
        terminal: terminal_code.map(|code| crate::delivery::TerminalInfo {
            code: leak(code),
            exhausted: terminal_exhausted.unwrap_or(0) != 0,
            kind: decoded_terminal_kind.expect("terminal row must decode a terminal kind"),
        }),
        user_actionable_code: user_code.map(leak),
        last_outcome_code: last_code.map(leak),
        certainty: match row.get::<_, String>(21)?.as_str() {
            "not_started" => crate::delivery::ExternalCertainty::NotStarted,
            "uncertain" => crate::delivery::ExternalCertainty::Uncertain,
            "certain_applied" => crate::delivery::ExternalCertainty::CertainApplied,
            "certain_not_applied" => crate::delivery::ExternalCertainty::CertainNotApplied,
            _other => return Err(rusqlite::Error::InvalidQuery),
        },
        uncertain_since_ms: row.get(22)?,
        last_reconcile_evidence_ref: row.get(23)?,
        last_claim_worker: row.get(26)?,
    })
}

const DELIVERY_COLS: &str = "operation_id, scope_kind, namespace, generation, scope_lane, \
    command, payload, created_at_ms, ordering_lane, sequence, \
    claim_token, claim_worker, claim_expires_at_ms, attempt_count, \
    next_attempt_at_ms, completed, terminal_code, terminal_exhausted, \
    user_actionable_code, last_outcome_code, claim_started, external_certainty, \
    uncertain_since_ms, last_reconcile_evidence_ref, started_reclaim, terminal_kind, last_claim_worker";

fn record_params(
    r: &StoredRecord,
) -> (
    String,
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
    String,
    String,
    i64,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<i64>,
    i64,
    i64,
    i64,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    i64,
    String,
    Option<i64>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
) {
    let (kind, ns, generation_value, lane) = scope_columns(&r.intent.scope);
    (
        r.intent.operation_id.clone(),
        kind,
        ns,
        generation_value,
        lane,
        r.intent.command.clone(),
        r.intent.payload.clone(),
        r.intent.created_at_ms,
        r.intent.ordering_lane.clone(),
        r.sequence as i64,
        r.claim.as_ref().map(|c| c.claim_token.clone()),
        r.claim.as_ref().map(|c| c.worker_id.clone()),
        r.claim.as_ref().map(|c| c.expires_at_ms),
        r.attempt_count as i64,
        r.next_attempt_at_ms,
        r.completed as i64,
        r.terminal.as_ref().map(|t| t.code.to_string()),
        r.terminal.as_ref().map(|t| t.exhausted as i64),
        r.user_actionable_code.map(str::to_string),
        r.last_outcome_code.map(str::to_string),
        r.claim.as_ref().map(|c| c.started as i64).unwrap_or(0),
        match r.certainty {
            crate::delivery::ExternalCertainty::NotStarted => "not_started",
            crate::delivery::ExternalCertainty::Uncertain => "uncertain",
            crate::delivery::ExternalCertainty::CertainApplied => "certain_applied",
            crate::delivery::ExternalCertainty::CertainNotApplied => "certain_not_applied",
        }
        .to_string(),
        r.uncertain_since_ms,
        r.last_reconcile_evidence_ref.clone(),
        match &r.intent.started_reclaim {
            crate::delivery::StartedReclaimPolicy::RetainUncertain => "retain".to_string(),
            crate::delivery::StartedReclaimPolicy::IdempotentDeclared {
                authority_id,
                declaration_version,
            } => {
                format!("idem:{authority_id}@{declaration_version}")
            }
        },
        r.terminal.as_ref().map(|t| {
            match t.kind {
                crate::delivery::TerminalKind::BudgetExhausted => "budget",
                crate::delivery::TerminalKind::TransportTerminal => "transport",
                crate::delivery::TerminalKind::DefinitivelyNotApplied => "definitive",
            }
            .to_string()
        }),
        r.last_claim_worker.clone(),
    )
}

fn insert_record(conn: &Connection, r: &StoredRecord) -> Result<(), ()> {
    let p = record_params(r);
    conn.execute(
        &format!("INSERT INTO delivery_records ({DELIVERY_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27)"),
        params![p.0,p.1,p.2,p.3,p.4,p.5,p.6,p.7,p.8,p.9,p.10,p.11,p.12,p.13,p.14,p.15,p.16,p.17,p.18,p.19,p.20,p.21,p.22,p.23,p.24,p.25,p.26],
    )
    .map_err(|_| ())?;
    Ok(())
}

fn replace_record(conn: &Connection, r: &StoredRecord) -> Result<(), ()> {
    let p = record_params(r);
    let changed = conn
        .execute(
            "UPDATE delivery_records SET scope_kind=?2,namespace=?3,generation=?4,scope_lane=?5,\
             command=?6,payload=?7,created_at_ms=?8,ordering_lane=?9,sequence=?10,\
             claim_token=?11,claim_worker=?12,claim_expires_at_ms=?13,attempt_count=?14,\
             next_attempt_at_ms=?15,completed=?16,terminal_code=?17,terminal_exhausted=?18,\
             user_actionable_code=?19,last_outcome_code=?20,claim_started=?21,external_certainty=?22,uncertain_since_ms=?23,last_reconcile_evidence_ref=?24,started_reclaim=?25,terminal_kind=?26,last_claim_worker=?27 WHERE operation_id=?1",
            params![p.0,p.1,p.2,p.3,p.4,p.5,p.6,p.7,p.8,p.9,p.10,p.11,p.12,p.13,p.14,p.15,p.16,p.17,p.18,p.19,p.20,p.21,p.22,p.23,p.24,p.25,p.26],
        )
        .map_err(|_| ())?;
    if changed == 0 {
        return Err(());
    }
    Ok(())
}

fn delete_record(conn: &Connection, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
    let (kind, ns, generation_value, lane) = scope_columns(scope);
    conn.execute(
        "DELETE FROM delivery_records WHERE operation_id=?1 AND scope_kind=?2 \
         AND IFNULL(namespace,'')=IFNULL(?3,'') AND IFNULL(generation,-1)=IFNULL(?4,-1) \
         AND IFNULL(scope_lane,'')=IFNULL(?5,'')",
        params![operation_id, kind, ns, generation_value, lane],
    )
    .map_err(|_| ())?;
    Ok(())
}

// ---- test fixtures ----

struct ProfileSource {
    store: SqlStore,
}

struct ProfileQuery;
impl crate::query::Query<ProfileSource, Key> for ProfileQuery {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::Values]
    }
    fn execute(&self, source: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        // Read domain kv through the store (test source).
        let conn = reopen(&source.store.path);
        let mut stmt = conn.prepare("SELECT k FROM kv ORDER BY k").unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        Ok((!rows.is_empty()).then_some(rows))
    }
}

struct SaveItem {
    id: String,
    value: String,
}

impl Command for SaveItem {
    type Input = ();
    type Tx = SqlTx;
    type Key = Key;

    fn id(&self) -> CommandId {
        CommandId("save_item")
    }
    fn operation_id(&self, _input: &()) -> String {
        format!("item:{}", self.id)
    }
    fn validate(&self, _input: &()) -> Result<(), Rejection> {
        if self.id.trim().is_empty() {
            return Err(Rejection::actionable(self.id(), "empty_id"));
        }
        Ok(())
    }
    fn keys(&self, _input: &()) -> Vec<Key> {
        vec![Key::Values]
    }
    fn mutate(&self, _input: &(), m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
        m.tx().domain_put(&self.id, &self.value).map_err(|_| {
            MutationError::Failed(crate::command::CommandFailure::local_commit(
                self.id(),
                "domain_put_failed",
            ))
        })?;
        m.enqueue_delivery(format!(
            "{{\"id\":\"{}\",\"value\":\"{}\"}}",
            self.id, self.value
        ))
        .map_err(MutationError::Failed)?;
        Ok(())
    }
}

fn temp_db(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "app-model-composition-{name}-{}.db",
        std::process::id()
    ));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    path
}

fn cleanup(path: &PathBuf) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

struct Fixture {
    store: SqlStore,
    queries: Arc<QueryManager<ProfileSource, Key>>,
    bus: ChangeBus<Key>,
    composition: Arc<Composition<SqlStore, ProfileSource, Key>>,
    profile: ObservableQuery<Vec<String>>,
    handle: crate::composition::ScopeHandle,
}

fn fixture(name: &str, namespace: &str) -> (Fixture, PathBuf) {
    let path = temp_db(name);
    let store = SqlStore::open(&path);
    let bus = ChangeBus::<Key>::new();
    let source = Arc::new(ProfileSource {
        store: store.clone(),
    });
    let queries = Arc::new(QueryManager::new(source, bus.clone()));
    let profile = queries.observe(ProfileQuery);
    let composition = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries.clone(),
        bus.clone(),
        DeliveryPolicy { max_attempts: 5 },
    ));
    let handle = composition.begin_scope(namespace).expect("begin scope");
    (
        Fixture {
            store,
            queries,
            bus,
            composition,
            profile,
            handle,
        },
        path,
    )
}

fn save(f: &Fixture, id: &str, value: &str, fingerprint: &str, now_ms: i64) -> CommandOutcome {
    let cmd = SaveItem {
        id: id.to_string(),
        value: value.to_string(),
    };
    f.composition.execute(
        &cmd,
        &(),
        fingerprint,
        &f.handle,
        now_ms,
        vec![Key::Values],
        None,
    )
}

// ============================= probes =============================

fn mapper_present(outcomes: &[(String, bool)]) -> crate::readiness::DataAvailability {
    use crate::readiness::DataAvailability;
    if outcomes.iter().any(|(_, has)| *has) {
        DataAvailability::KnownPresent
    } else {
        DataAvailability::KnownEmpty
    }
}

fn mapper_unknown(_: &[(String, bool)]) -> crate::readiness::DataAvailability {
    crate::readiness::DataAvailability::Unknown
}

fn committed(delivery: DeliveryState) -> CommandOutcome {
    CommandOutcome::Committed {
        command: CommandId("save_item"),
        commit: LocalCommit::Committed,
        delivery,
    }
}

// Probe 2 (restart monotonicity) + basic spine sanity.

fn mapper_present_or_unknown(outcomes: &[(String, bool)]) -> crate::readiness::DataAvailability {
    use crate::readiness::DataAvailability;
    if outcomes.iter().any(|(_, has)| *has) {
        DataAvailability::KnownPresent
    } else {
        DataAvailability::Unknown
    }
}

struct MarkS1;
struct MarkS2;
fn mark_execute(store: &SqlStore, section: &str) -> Result<Option<Vec<String>>, String> {
    let conn = reopen(&store.path);
    let v: String = conn
        .query_row(
            "SELECT v FROM sections WHERE section=?1 AND k='gen'",
            params![section],
            |r| r.get(0),
        )
        .unwrap_or_default();
    Ok((v == "2").then(|| vec![v]))
}
impl crate::query::Query<ProfileSource, Key> for MarkS1 {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::Values]
    }
    fn execute(&self, s: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        mark_execute(&s.store, "s1")
    }
}
impl crate::query::Query<ProfileSource, Key> for MarkS2 {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::Profile]
    }
    fn execute(&self, s: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        mark_execute(&s.store, "s2")
    }
}

fn run_bootstrap_m8_owned(
    composition: &Composition<SqlStore, ProfileSource, Key>,
    handle: &ScopeHandle,
    sections: &[&str],
    mapper: &dyn Fn(&[(String, bool)]) -> crate::readiness::DataAvailability,
    fetch_remote: impl FnOnce() -> Option<RemoteSnapshot>,
    publish: impl FnOnce(&RemoteSnapshot),
) -> BootstrapOutcome {
    // M8 is the only fetch authority: fetch happens outside Spine.
    match composition.begin_bootstrap(handle, sections, mapper) {
        Err(out) => out,
        Ok(arm) => match fetch_remote() {
            Some(snapshot) => {
                composition.finish_bootstrap_with_remote(arm, snapshot, mapper, publish)
            }
            None => composition.finish_bootstrap_without_remote(arm),
        },
    }
}

// Bootstrap contract tests using the M8-owned split:
// M8/caller owns fetch; Spine owns baseline+apply+readiness primitives.

#[test]
fn probe06_08_bootstrap_drops_stale_and_mismatch() {
    let (f, path) = fixture("p06", "tenant-a");
    // Wrong namespace snapshot -> mismatch, nothing applied.
    let out = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        || {
            Some(RemoteSnapshot {
                namespace: "tenant-b".into(),
                generation: f.handle.durable_generation(),
                revision: 1,
                sections: vec![("profile".into(), vec![("k".into(), "v".into())])],
            })
        },
        |_| {},
    );
    assert_eq!(out, BootstrapOutcome::DroppedMismatch);
    assert_eq!(f.store.snapshot_section("profile").len(), 0);
    // Stale generation snapshot -> dropped stale.
    let out2 = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        || {
            Some(RemoteSnapshot {
                namespace: "tenant-a".into(),
                generation: f.handle.durable_generation() + 99,
                revision: 2,
                sections: vec![("profile".into(), vec![("k".into(), "v".into())])],
            })
        },
        |_| {},
    );
    assert_eq!(out2, BootstrapOutcome::DroppedStale);
    assert_eq!(f.store.snapshot_section("profile").len(), 0);
    cleanup(&path);
}

// Probe 7 (torn bootstrap: apply failure rolls back everything).
#[test]
fn probe07_torn_bootstrap_rolls_back() {
    let (f, path) = fixture("p07", "tenant-a");
    f.store.fail_next_commit();
    let out = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        || {
            Some(RemoteSnapshot {
                namespace: "tenant-a".into(),
                generation: f.handle.durable_generation(),
                revision: 1,
                sections: vec![("profile".into(), vec![("k".into(), "v".into())])],
            })
        },
        |_| {},
    );
    assert_eq!(out, BootstrapOutcome::Failed);
    assert_eq!(
        f.store.snapshot_section("profile").len(),
        0,
        "nothing applied"
    );
    cleanup(&path);
}

// Probe 9 (offline bootstrap): no baseline -> Blocked; baseline -> Degraded.
#[test]
fn probe09_offline_bootstrap_degrades_not_empty() {
    let (f, path) = fixture("p09", "tenant-a");
    // No local data, offline fetch -> Blocked (unknown, not empty).
    let out = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_unknown,
        || None,
        |_| {},
    );
    assert_eq!(out, BootstrapOutcome::Blocked);
    // Seed local baseline, offline -> Degraded with usable data.
    assert!(save(&f, "seed", "1", "fp-seed", 10).is_committed());
    let out2 = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        || None,
        |_| {},
    );
    assert_eq!(out2, BootstrapOutcome::Degraded);
    cleanup(&path);
}

// Probe 10 (switch retention) + probe 13a/b (claim/initiation guards).
#[test]
fn probe_bootstrap_success_reaches_ready() {
    let (f, path) = fixture("pbootok", "tenant-a");
    let out = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        || {
            Some(RemoteSnapshot {
                namespace: "tenant-a".into(),
                generation: f.handle.durable_generation(),
                revision: 7,
                sections: vec![("profile".into(), vec![("name".into(), "amai".into())])],
            })
        },
        |_| {},
    );
    assert_eq!(out, BootstrapOutcome::Ready);
    let rows = f.store.snapshot_section("profile");
    assert_eq!(rows, vec![("name".to_string(), "amai".to_string())]);
    assert_eq!(
        f.composition.readiness_snapshot().phase,
        crate::readiness::ReadinessPhase::Ready
    );
    cleanup(&path);
}

// Probe B5: restart rehydration adopts persisted generation without advancing.
#[test]
fn repair_b2_rehydration_idempotent_and_adoption() {
    let (f, path) = fixture("rb2", "tenant-a");
    let generation0 = f.handle.durable_generation();
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    drop(f);
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource {
        store: store2.clone(),
    });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let _p2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(
        Arc::new(store2.clone()),
        queries2,
        bus2,
        DeliveryPolicy { max_attempts: 5 },
    );
    let h1 = comp2.rehydrated_handle().expect("adopt 1");
    let h2 = comp2.rehydrated_handle().expect("adopt 2 (idempotent)");
    assert_eq!(h1, h2, "repeated adoption is idempotent");
    assert_eq!(h1.durable_generation(), generation0);
    // Lifecycle progress preserved across repeated adoption:
    // drive bootstrap offline first, then adopt again.
    let out = run_bootstrap_m8_owned(&comp2, &h1, &["profile"], &mapper_present, || None, |_| {});
    assert_eq!(out, BootstrapOutcome::Degraded);
    let _h3 = comp2.rehydrated_handle().expect("adopt 3");
    assert_eq!(
        comp2.readiness_snapshot().phase,
        crate::readiness::ReadinessPhase::Degraded,
        "adoption must not erase lifecycle progress"
    );
    // begin_scope same namespace = adoption, generation unchanged.
    let hb = comp2.begin_scope("tenant-a").expect("adopt via begin");
    assert_eq!(
        hb.durable_generation(),
        generation0,
        "same-namespace begin after restart adopts, never advances"
    );
    // Pre-restart delivery record still claimable.
    let claim = comp2
        .claim_next_guarded(&hb, "w1", 100, 10_000)
        .unwrap()
        .expect("claim");
    assert!(claim.operation_id.contains("item:x"));
    cleanup(&path);
}

// B-3: barrier-synchronized switch between spine pre-check window and
// claim transaction: stale claim surfaces ScopeStale (not Store),
// no claim committed.
#[test]
fn probe03_restart_replay_through_fresh_manager() {
    let (f, path) = fixture("p03b", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    drop(f);
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource {
        store: store2.clone(),
    });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let profile2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(
        Arc::new(store2.clone()),
        queries2.clone(),
        bus2,
        DeliveryPolicy { max_attempts: 5 },
    );
    let h = comp2.rehydrated_handle().expect("adopt");
    // Stamp the adopted generation into this manager's queries so
    // scoped loads are not suppressed as stale (probe premise fix).
    comp2.begin_scope("tenant-a").expect("adopt via begin");
    run_bootstrap_m8_owned(&comp2, &h, &["profile"], &mapper_present, || None, |_| {});
    let snap = profile2.snapshot();
    assert!(
        snap.data
            .as_ref()
            .map(|v| v.contains(&"x".to_string()))
            .unwrap_or(false),
        "restart replay must surface committed row: {snap:?}"
    );
    cleanup(&path);
}

// Probe 15/16 constructed races (audit M-4 residue): a bootstrap
// load and a command publish that BEGIN under gen N but COMPLETE
// after the switch to N+1 must never become visible.
#[test]
fn repair_r2b2_cross_instance_fencing() {
    let (f, path) = fixture("rr2b2", "tenant-a");
    let gen0 = f.handle.durable_generation();
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    // Independent second instance: own store handle/connections,
    // own query manager, same file.
    let store_b = SqlStore::open(&path);
    let bus_b = ChangeBus::<Key>::new();
    let source_b = Arc::new(ProfileSource {
        store: store_b.clone(),
    });
    let queries_b = Arc::new(QueryManager::new(source_b, bus_b.clone()));
    let _pb = queries_b.observe(ProfileQuery);
    let comp_b = Arc::new(Composition::new(
        Arc::new(store_b.clone()),
        queries_b,
        bus_b,
        DeliveryPolicy { max_attempts: 5 },
    ));
    assert!(
        comp_b.owner_epoch() > f.composition.owner_epoch(),
        "B claimed a newer epoch"
    );
    // A is fenced: adoption refuses.
    assert!(
        f.composition.rehydrated_handle().is_none(),
        "fenced instance cannot adopt"
    );
    // A execute: typed stale_scope, zero writes.
    let out_a = f.composition.execute(
        &SaveItem {
            id: "z".into(),
            value: "9".into(),
        },
        &(),
        "fp-z",
        &f.handle,
        20,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        out_a,
        CommandOutcome::Rejected(Rejection::precondition(
            CommandId("save_item"),
            "stale_scope"
        ))
    );
    assert_eq!(f.store.value("z"), None);
    assert_eq!(f.store.receipt_count(), 1);
    // A claim: typed ScopeStale, no attempt consumed.
    assert_eq!(
        f.composition
            .claim_next_guarded(&f.handle, "wa", 100, 10_000),
        Err(crate::delivery::DeliveryError::ScopeStale)
    );
    // A bootstrap: dropped before fetch.
    let fetched = Arc::new(AtomicBool::new(false));
    let fetched2 = fetched.clone();
    let out_boot = run_bootstrap_m8_owned(
        &f.composition,
        &f.handle,
        &["profile"],
        &mapper_present,
        move || {
            fetched2.store(true, Ordering::SeqCst);
            None
        },
        |_| {},
    );
    assert_eq!(out_boot, BootstrapOutcome::DroppedStale);
    assert!(
        !fetched.load(Ordering::SeqCst),
        "fenced bootstrap must not fetch"
    );
    // B adopts the SAME generation (no advance) and stamps its
    // fresh manager: spine-derived baseline sees the record.
    let hb = comp_b.begin_scope("tenant-a").expect("B adoption");
    assert_eq!(hb.durable_generation(), gen0, "adoption does not advance");
    let out_b = run_bootstrap_m8_owned(
        &comp_b,
        &hb,
        &["profile"],
        &mapper_present_or_unknown,
        || None,
        |_| {},
    );
    assert_eq!(
        out_b,
        BootstrapOutcome::Degraded,
        "B baseline present via stamped manager"
    );
    // B claims; A cannot initiate the send; B completes it.
    let claim_b = comp_b
        .claim_next_guarded(&hb, "wb", 100, 10_000)
        .unwrap()
        .expect("B claim after adoption");
    let a_sent = Arc::new(AtomicBool::new(false));
    let a_sent2 = a_sent.clone();
    let attempt_a = f.composition.attempt_guarded(&claim_b, 100, move |_| {
        a_sent2.store(true, Ordering::SeqCst);
        TransportOutcome::Applied
    });
    assert_eq!(attempt_a.unwrap(), AttemptOutcome::ScopeStale);
    assert!(
        !a_sent.load(Ordering::SeqCst),
        "fenced initiation must not invoke transport"
    );
    let b_sent = Arc::new(AtomicBool::new(false));
    let b_sent2 = b_sent.clone();
    let attempt_b = comp_b.attempt_guarded(&claim_b, 100, move |_| {
        b_sent2.store(true, Ordering::SeqCst);
        TransportOutcome::Applied
    });
    assert_eq!(attempt_b.unwrap(), AttemptOutcome::Completed);
    assert!(b_sent.load(Ordering::SeqCst));
    // B clears; A re-begins: cleared head never re-adopts, generation
    // advances monotonically and A (now latest switcher) owns it.
    comp_b.clear_scope().expect("B clear");
    assert!(
        comp_b.rehydrated_handle().is_none(),
        "cleared head has no adoption"
    );
    let ha2 = f
        .composition
        .begin_scope("tenant-a")
        .expect("A re-begin after clear");
    assert_eq!(
        ha2.durable_generation(),
        gen0 + 2,
        "clear + re-begin advanced exactly twice"
    );
    let stale_b = comp_b.execute(
        &SaveItem {
            id: "y".into(),
            value: "1".into(),
        },
        &(),
        "fp-y",
        &hb,
        30,
        vec![Key::Values],
        None,
    );
    assert!(
        matches!(stale_b, CommandOutcome::Rejected(_)),
        "B fenced after A switch: {stale_b:?}"
    );
    cleanup(&path);
}

// R2-B2 race: concurrent construction + adoption across instances.
// Schedule-independent invariants: generations monotonic, exactly
// one handle (latest epoch+generation) can execute.
#[test]
fn repair_r2m2_bootstrap_epoch_coherent() {
    let path = temp_db("rr2m2");
    let store = SqlStore::open(&path);
    {
        let conn = reopen(&path);
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        for section in ["s1", "s2"] {
            conn.execute(
                "INSERT INTO sections(section,k,v) VALUES(?1,'gen','1')",
                params![section],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
    }
    let bus = ChangeBus::<Key>::new();
    let source = Arc::new(ProfileSource {
        store: store.clone(),
    });
    let queries = Arc::new(QueryManager::new(source, bus.clone()));
    let m1 = queries.observe(MarkS1);
    let m2 = queries.observe(MarkS2);
    let composition = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries.clone(),
        bus.clone(),
        DeliveryPolicy { max_attempts: 5 },
    ));
    let handle = composition.begin_scope("tenant-a").expect("begin");
    // Listener flips both markers and republishes during the
    // baseline load's dispatch — after activation, before any
    // post-dispatch outcome re-read could occur.
    let flipped = Arc::new(AtomicBool::new(false));
    let flipped2 = flipped.clone();
    let path_l = path.clone();
    let bus_l = bus.clone();
    let _sub = m1.subscribe(move |_| {
        if flipped2.swap(true, Ordering::SeqCst) {
            return;
        }
        let conn = reopen(&path_l);
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        for section in ["s1", "s2"] {
            conn.execute(
                "UPDATE sections SET v='2' WHERE section=?1 AND k='gen'",
                params![section],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
        bus_l.publish(vec![Key::Profile]);
    });
    // Start listener disarmed for replay: subscribe replays the
    // initial state immediately, which would flip early. Reset the
    // once-flag so the flip happens during bootstrap dispatch, and
    // pre-flip guard: replay flip already made markers '2' — flip
    // back to '1' first in that case.
    {
        let conn = reopen(&path);
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        for section in ["s1", "s2"] {
            conn.execute(
                "UPDATE sections SET v='1' WHERE section=?1 AND k='gen'",
                params![section],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
        flipped.store(false, Ordering::SeqCst);
    }
    let seen: Arc<Mutex<Vec<Vec<(String, bool)>>>> = Arc::new(Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    let mapper = move |outcomes: &[(String, bool)]| {
        seen2.lock().unwrap().push(outcomes.to_vec());
        mapper_present(outcomes)
    };
    let out = run_bootstrap_m8_owned(
        &composition,
        &handle,
        &["s1", "s2"],
        &mapper,
        || None,
        |_| {},
    );
    assert_eq!(out, BootstrapOutcome::Degraded);
    assert!(
        flipped.load(Ordering::SeqCst),
        "listener flip interceded during baseline dispatch"
    );
    let calls = seen.lock().unwrap();
    assert!(!calls.is_empty());
    assert_eq!(
        calls[0],
        vec![("s1".to_string(), false), ("s2".to_string(), false)],
        "baseline outcomes describe the activated epoch, not post-dispatch state"
    );
    // The republish reload of m2 did land during dispatch
    // (markers flipped), proving the intercession was real.
    assert!(
        m2.snapshot().data.is_some(),
        "m2 reload after flip visible: {:?}",
        m2.snapshot()
    );
    drop(calls);
    cleanup(&path);
}

// R2-M5: a token minted by a foreign coordinator with equal
// (namespace, generation) is a different token (issuer-bound) and
// cannot drive the spine's readiness.

// ===================== Module 9 Phase 10: composition producer =====================

use crate::diagnostics::{
    DiagnosticSink, DiagnosticsHandle, EvidenceDetail, EvidenceKind, EvidenceRecord, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, SessionConfig,
};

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

fn composition_detail(record: &EvidenceRecord) -> crate::diagnostics::CompositionEvidence {
    match &record.detail {
        EvidenceDetail::Composition(detail) => detail.clone(),
        other => panic!("expected composition detail, got {other:?}"),
    }
}

fn composition_records(sink: &CaptureSink) -> Vec<EvidenceRecord> {
    sink.take()
        .into_iter()
        .filter(|r| r.module == DiagnosticModule::Composition)
        .collect()
}

fn diag_fixture(name: &str, sink: Option<Arc<dyn DiagnosticSink>>) -> (Fixture, PathBuf) {
    let path = temp_db(name);
    let store = SqlStore::open(&path);
    let bus = ChangeBus::<Key>::new();
    let source = Arc::new(ProfileSource {
        store: store.clone(),
    });
    let queries = Arc::new(QueryManager::new(source, bus.clone()));
    let profile = queries.observe(ProfileQuery);
    let composition = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries.clone(),
        bus.clone(),
        DeliveryPolicy { max_attempts: 5 },
    ));
    if let Some(sink) = sink {
        composition.set_diagnostics(DiagnosticsHandle::new(
            SessionConfig::test(Level::Light),
            sink,
        ));
    }
    let handle = composition.begin_scope("tenant-x").expect("begin scope");
    (
        Fixture {
            store,
            queries,
            bus,
            composition,
            profile,
            handle,
        },
        path,
    )
}

#[test]
fn scope_and_execute_evidence_ordering_dedupe_and_stale() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-scope-exec", Some(sink.clone()));

    let first = save(&f, "i1", "v1", "fp1", 10);
    assert!(matches!(
        first,
        CommandOutcome::Committed {
            delivery: DeliveryState::Enqueued,
            ..
        }
    ));
    let duplicate = save(&f, "i1", "v1", "fp1", 11);
    assert!(matches!(duplicate, CommandOutcome::Committed { .. }));
    let reuse = save(&f, "i1", "v2", "fp2", 12);
    assert!(matches!(reuse, CommandOutcome::Rejected(_)));

    let handle2 = f.composition.begin_scope("tenant-y").unwrap();
    assert_eq!(handle2.durable_generation(), 2);
    let stale = f.composition.execute(
        &SaveItem {
            id: "i2".to_string(),
            value: "v".to_string(),
        },
        &(),
        "fp3",
        &f.handle,
        13,
        vec![Key::Values],
        None,
    );
    assert!(matches!(stale, CommandOutcome::Rejected(_)));
    assert!(!f.composition.publish_scoped(&f.handle, vec![Key::Values]));

    let records = composition_records(&sink);
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec![
            "scope_begun",
            "enqueued",
            "duplicate",
            "idempotency_key_reuse",
            "scope_begun",
            "stale_scope",
            "suppressed_stale_scope",
        ]
    );
    assert_eq!(composition_detail(&records[0]).generation, Some(1));
    assert_eq!(composition_detail(&records[1]).enqueued, Some(true));
    assert!(!composition_detail(&records[1]).duplicate);
    assert!(composition_detail(&records[2]).duplicate);
    assert_eq!(
        records[1].entity.operation_id.as_deref(),
        Some("ns:tenant-x:gen:1:item:i1")
    );
    assert_eq!(records[5].kind, EvidenceKind::GateRejected);
    assert_eq!(
        composition_detail(&records[6]).phase,
        crate::diagnostics::CompositionPhase::Published
    );
    cleanup(&path);
}

#[test]
fn bootstrap_evidence_begun_finished_and_stale_rebegin() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-bootstrap", Some(sink.clone()));
    let unknown = |_: &[(String, bool)]| crate::readiness::DataAvailability::Unknown;

    let arm = f
        .composition
        .begin_bootstrap(&f.handle, &["values"], &unknown)
        .expect("begin bootstrap");
    let outcome = f.composition.finish_bootstrap_with_remote(
        arm,
        RemoteSnapshot {
            namespace: "tenant-x".to_string(),
            generation: f.handle.durable_generation(),
            revision: 1,
            sections: vec![(
                "values".to_string(),
                vec![("k".to_string(), "v".to_string())],
            )],
        },
        &mapper_present,
        |_| {},
    );
    assert_eq!(outcome, BootstrapOutcome::Ready);

    let records = composition_records(&sink);
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert!(reasons.contains(&"bootstrap_begun"));
    assert!(reasons.contains(&"ready"));
    let begun = records
        .iter()
        .find(|r| r.reason_code == "bootstrap_begun")
        .unwrap();
    assert_eq!(composition_detail(begun).baseline_has_data, Some(false));
    let ready = records.iter().find(|r| r.reason_code == "ready").unwrap();
    assert_eq!(ready.outcome, Some(DiagnosticOutcome::Succeeded));

    // Re-begin on the reconciled token is dropped stale, evidenced.
    let again = f
        .composition
        .begin_bootstrap(&f.handle, &["values"], &unknown);
    assert_eq!(again.map(|_| ()), Err(BootstrapOutcome::DroppedStale));
    let records = composition_records(&sink);
    assert!(
        records.iter().any(|r| r.reason_code == "dropped_stale"
            && r.outcome == Some(DiagnosticOutcome::StaleIgnored))
    );
    cleanup(&path);
}

#[test]
fn clear_and_restart_adoption_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-clear-adopt", Some(sink.clone()));
    f.composition.clear_scope().unwrap();
    let handle3 = f.composition.begin_scope("tenant-x").unwrap();
    assert_eq!(handle3.durable_generation(), 3);

    // Restart-style adoption: a fresh composition over the same
    // store adopts the persisted head without advancing it.
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource {
        store: f.store.clone(),
    });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let comp2 = Arc::new(Composition::new(
        Arc::new(f.store.clone()),
        queries2,
        bus2,
        DeliveryPolicy { max_attempts: 5 },
    ));
    comp2.set_diagnostics(DiagnosticsHandle::new(
        SessionConfig::test(Level::Light),
        sink.clone(),
    ));
    let adopted = comp2.begin_scope("tenant-x").unwrap();
    assert_eq!(adopted.durable_generation(), 3);

    let records = composition_records(&sink);
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec![
            "scope_begun",
            "scope_cleared",
            "scope_begun",
            "scope_adopted"
        ]
    );
    assert_eq!(composition_detail(&records[1]).generation, Some(2));
    assert_eq!(composition_detail(&records[3]).generation, Some(3));
    cleanup(&path);
}

#[test]
fn guarded_claim_propagates_to_delivery_and_attempt_guard_stale() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-guarded", Some(sink.clone()));
    let saved = save(&f, "i1", "v1", "fp1", 10);
    assert!(matches!(saved, CommandOutcome::Committed { .. }));

    let claim = f
        .composition
        .claim_next_guarded(&f.handle, "w1", 10, 100)
        .unwrap()
        .expect("guarded claim");
    let out = f
        .composition
        .attempt_guarded(&claim, 10, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(out, AttemptOutcome::Completed);

    let all = sink.take();
    assert!(
        all.iter()
            .any(|r| { r.module == DiagnosticModule::Delivery && r.reason_code == "claimed" })
    );
    assert!(
        all.iter()
            .any(|r| { r.module == DiagnosticModule::Delivery && r.reason_code == "completed" })
    );

    // After a scope switch the old claim's initiation guard fails.
    let _handle2 = f.composition.begin_scope("tenant-z").unwrap();
    let stale = f
        .composition
        .attempt_guarded(&claim, 20, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(stale, AttemptOutcome::ScopeStale);
    let records = composition_records(&sink);
    assert!(records.iter().any(|r| {
        r.reason_code == "scope_stale"
            && composition_detail(r).phase == crate::diagnostics::CompositionPhase::Guarded
    }));
    cleanup(&path);
}

#[test]
fn outcomes_identical_with_none_noop_feed_and_panic_sink() {
    fn run(mode: u8) -> (String, Vec<String>) {
        let sink = Arc::new(CaptureSink::default());
        let sink_arg: Option<Arc<dyn DiagnosticSink>> = match mode {
            0 => None,
            1 => Some(Arc::new(crate::diagnostics::NoopSink)),
            2 => Some(sink.clone()),
            _ => Some(Arc::new(PanicSink)),
        };
        let (f, path) = diag_fixture(&format!("diag-parity-{mode}"), sink_arg);
        let first = save(&f, "i1", "v1", "fp1", 10);
        let duplicate = save(&f, "i1", "v1", "fp1", 11);
        f.composition.clear_scope().unwrap();
        let profile_data = f.profile.snapshot().data;
        let reasons = composition_records(&sink)
            .iter()
            .map(|r| r.reason_code.to_string())
            .collect::<Vec<_>>();
        cleanup(&path);
        (format!("{first:?}|{duplicate:?}|{profile_data:?}"), reasons)
    }
    let baseline = run(0);
    assert!(baseline.1.is_empty());
    for mode in [1, 3] {
        let got = run(mode);
        assert_eq!(got.0, baseline.0, "mode {mode} changed application outcome");
        assert!(
            got.1.is_empty(),
            "mode {mode} must not record composition evidence"
        );
    }
    let fed = run(2);
    assert_eq!(fed.0, baseline.0);
    assert_eq!(
        fed.1,
        vec!["scope_begun", "enqueued", "duplicate", "scope_cleared"]
    );
}

// --- Module 9 Phase 12a: composition inspection labelling ---

#[test]
fn inspect_readiness_and_head_are_labelled_with_watermark() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-inspect-labelled", Some(sink.clone()));

    let stamped_before = sink.take().len() as u64;
    let readiness = f.composition.inspect_readiness();
    assert_eq!(
        readiness.consistency,
        crate::diagnostics::Consistency::PerModuleAtomic
    );
    assert_eq!(readiness.value, f.composition.readiness_snapshot());
    assert_eq!(readiness.at_seq(), Some(stamped_before));
    assert_eq!(readiness.session_id(), Some("test-session"));
    assert_eq!(readiness.limit, None);
    assert!(!readiness.truncated);

    let head = f.composition.inspect_head().expect("head inspection");
    assert_eq!(head.value, f.composition.durable_head().unwrap());
    assert_eq!(
        head.consistency,
        crate::diagnostics::Consistency::PerModuleAtomic,
        "scope_head is a direct single-row read outside a transaction"
    );
    assert_eq!(head.session_id(), Some("test-session"));
    cleanup(&path);
}

#[test]
fn inspect_head_store_failure_is_typed_error_not_empty_head() {
    let sink = Arc::new(CaptureSink::default());
    let (f, path) = diag_fixture("diag-inspect-error", Some(sink.clone()));
    f.store.fail_next_scope_head();
    let err = f.composition.inspect_head().expect_err("store failure");
    assert_eq!(err.module, crate::diagnostics::Module::Composition);
    assert_eq!(err.code, "store");
    // One-shot failure consumed: the next inspection succeeds.
    assert!(f.composition.inspect_head().is_ok());
    cleanup(&path);
}

#[test]
fn unwired_composition_reports_no_watermark() {
    let (f, path) = fixture("diag-inspect-unwired", "tenant-x");
    let readiness = f.composition.inspect_readiness();
    assert_eq!(readiness.watermark, None);
    assert_eq!(readiness.at_seq(), None);
    assert_eq!(readiness.value, f.composition.readiness_snapshot());
    let head = f.composition.inspect_head().expect("head inspection");
    assert_eq!(head.watermark, None);
    assert_eq!(head.value, f.composition.durable_head().unwrap());
    cleanup(&path);
}
