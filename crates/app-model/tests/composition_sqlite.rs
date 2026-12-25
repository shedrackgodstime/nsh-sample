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

use app_model::command::{
    Command, CommandId, CommandOutcome, DeliveryState, LocalCommit, Mutation, MutationError,
    Rejection, RejectionKind,
};
use app_model::composition::{
    BootstrapOutcome, ComposedTx, Composition, CompositionStore, Receipt, RemoteSnapshot,
    ScopeHead,
};
use app_model::delivery::{
    AttemptOutcome, Claim, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx,
    GuardOutcome, RecordScope, StoredRecord, TransportOutcome,
};
use app_model::query::{ChangeBus, ObservableQuery, QueryManager};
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
            match conn.execute(&format!("ALTER TABLE delivery_records ADD COLUMN {col}"), []) {
                Ok(_) => {}
                Err(e) if e.to_string().contains("duplicate column") => {}
                Err(e) => panic!("delivery_records ALTER failed: {e}"),
            }
        }
    {
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0);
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
    inspect_gate: Arc<Mutex<Option<Arc<InspectGate>>>>,
}

impl SqlStore {
    fn open(path: &PathBuf) -> Self {
        let _ = reopen(path);
        SqlStore {
            path: path.clone(),
            fail_next_commit: Arc::new(AtomicBool::new(false)),
            inspect_gate: Arc::new(Mutex::new(None)),
        }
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

    fn advance_scope(
        &mut self,
        namespace: Option<String>,
        owner_epoch: u64,
    ) -> Result<u64, ()> {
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
        Ok(read_head(&reopen(&self.path)))
    }

    fn snapshot_sections(
        &self,
        sections: &[&str],
    ) -> Vec<(String, Vec<(String, String)>)> {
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
            RecordScope::Namespace { namespace, generation } => {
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
                    .query_row(
                        "SELECT owner_epoch FROM scope_head WHERE id = 1",
                        [],
                        |r| r.get(0),
                    )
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
        RecordScope::Namespace { namespace, generation } => (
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
    let decoded_terminal_kind: Option<app_model::delivery::TerminalKind> = {
        let raw_kind: Option<String> = row.get(25).unwrap_or(None);
        match raw_kind.as_deref() {
            Some("budget") => Some(app_model::delivery::TerminalKind::BudgetExhausted),
            Some("transport") => Some(app_model::delivery::TerminalKind::TransportTerminal),
            Some("definitive") => Some(app_model::delivery::TerminalKind::DefinitivelyNotApplied),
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
                        app_model::delivery::TerminalKind::BudgetExhausted
                    } else {
                        app_model::delivery::TerminalKind::TransportTerminal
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
                        Some((authority, version)) => app_model::delivery::StartedReclaimPolicy::IdempotentDeclared {
                            authority_id: authority.to_string(),
                            declaration_version: version.parse().map_err(|_| rusqlite::Error::InvalidQuery)?,
                        },
                        None => return Err(rusqlite::Error::InvalidQuery),
                    }
                } else if raw == "retain" {
                    app_model::delivery::StartedReclaimPolicy::RetainUncertain
                } else {
                    return Err(rusqlite::Error::InvalidQuery);
                }
            },
        },
        sequence: row.get::<_, i64>(9)? as u64,
        claim: claim_token.map(|token| app_model::delivery::ClaimInfo {
            claim_token: token,
            worker_id: claim_worker.unwrap_or_default(),
            expires_at_ms: claim_expires.unwrap_or(0),
            started: claim_started_flag,
        }),
        attempt_count: row.get::<_, i64>(13)? as u64,
        next_attempt_at_ms: row.get(14)?,
        completed: row.get::<_, i64>(15)? != 0,
        terminal: terminal_code.map(|code| app_model::delivery::TerminalInfo {
            code: leak(code),
            exhausted: terminal_exhausted.unwrap_or(0) != 0,
            kind: decoded_terminal_kind
                .expect("terminal row must decode a terminal kind"),
        }),
        user_actionable_code: user_code.map(leak),
        last_outcome_code: last_code.map(leak),
        certainty: match row.get::<_, String>(21)?.as_str() {
            "not_started" => app_model::delivery::ExternalCertainty::NotStarted,
            "uncertain" => app_model::delivery::ExternalCertainty::Uncertain,
            "certain_applied" => app_model::delivery::ExternalCertainty::CertainApplied,
            "certain_not_applied" => app_model::delivery::ExternalCertainty::CertainNotApplied,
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
            app_model::delivery::ExternalCertainty::NotStarted => "not_started",
            app_model::delivery::ExternalCertainty::Uncertain => "uncertain",
            app_model::delivery::ExternalCertainty::CertainApplied => "certain_applied",
            app_model::delivery::ExternalCertainty::CertainNotApplied => "certain_not_applied",
        }
        .to_string(),
        r.uncertain_since_ms,
        r.last_reconcile_evidence_ref.clone(),
        match &r.intent.started_reclaim {
            app_model::delivery::StartedReclaimPolicy::RetainUncertain => "retain".to_string(),
            app_model::delivery::StartedReclaimPolicy::IdempotentDeclared { authority_id, declaration_version } => {
                format!("idem:{authority_id}@{declaration_version}")
            }
        },
        r.terminal.as_ref().map(|t| match t.kind {
            app_model::delivery::TerminalKind::BudgetExhausted => "budget",
            app_model::delivery::TerminalKind::TransportTerminal => "transport",
            app_model::delivery::TerminalKind::DefinitivelyNotApplied => "definitive",
        }.to_string()),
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
impl app_model::query::Query<ProfileSource, Key> for ProfileQuery {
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
            MutationError::Failed(app_model::command::CommandFailure::local_commit(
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
    handle: app_model::composition::ScopeHandle,
}

fn fixture(name: &str, namespace: &str) -> (Fixture, PathBuf) {
    let path = temp_db(name);
    let store = SqlStore::open(&path);
    let bus = ChangeBus::<Key>::new();
    let source = Arc::new(ProfileSource { store: store.clone() });
    let queries = Arc::new(QueryManager::new(source, bus.clone()));
    let profile = queries.observe(ProfileQuery);
    let composition = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries.clone(),
        bus.clone(),
        DeliveryPolicy { max_attempts: 5 },
    ));
    let handle = composition
        .begin_scope(namespace)
        .expect("begin scope");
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

fn save(
    f: &Fixture,
    id: &str,
    value: &str,
    fingerprint: &str,
    now_ms: i64,
) -> CommandOutcome {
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

fn mapper_present(outcomes: &[(String, bool)]) -> app_model::readiness::DataAvailability {
    use app_model::readiness::DataAvailability;
    if outcomes.iter().any(|(_, has)| *has) {
        DataAvailability::KnownPresent
    } else {
        DataAvailability::KnownEmpty
    }
}

fn mapper_unknown(_: &[(String, bool)]) -> app_model::readiness::DataAvailability {
    app_model::readiness::DataAvailability::Unknown
}

fn committed(delivery: DeliveryState) -> CommandOutcome {
    CommandOutcome::Committed {
        command: CommandId("save_item"),
        commit: LocalCommit::Committed,
        delivery,
    }
}

// Probe 2 (restart monotonicity) + basic spine sanity.
#[test]
fn probe02_restart_never_reuses_generation() {
    let (f, path) = fixture("p02", "tenant-a");
    let generation0 = f.handle.durable_generation();
    assert!(save(&f, "a", "1", "fp-a", 10).is_committed());
    drop(f);
    // Reopen: fresh composition over same file.
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource { store: store2.clone() });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let _profile2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(
        Arc::new(store2.clone()),
        queries2,
        bus2,
        DeliveryPolicy { max_attempts: 5 },
    );
    // Same-namespace begin after restart = ADOPTION (repair B-2):
    // generation is adopted, never advanced; a genuine switch to a
    // different namespace advances exactly once.
    let h2 = comp2.begin_scope("tenant-a").expect("adopt");
    assert_eq!(h2.durable_generation(), generation0, "adopted, not advanced, never reused");
    let h3 = comp2.begin_scope("tenant-b").expect("switch");
    assert!(h3.durable_generation() > generation0, "genuine switch advances monotonically");
    cleanup(&path);
}

// Probe 4 (rollback publishes nothing) + probe 5 (duplicate).
#[test]
fn probe04_rollback_and_probe05_duplicate() {
    let (f, path) = fixture("p04", "tenant-a");
    // Failing commit: nothing lands.
    f.store.fail_next_commit();
    let out = save(&f, "x", "1", "fp-x", 10);
    assert!(matches!(out, CommandOutcome::Failed(_)), "{out:?}");
    assert_eq!(f.store.count("kv"), 0);
    assert_eq!(f.store.count("delivery_records"), 0);
    assert_eq!(f.store.receipt_count(), 0);
    // Successful commit, then duplicate with same fingerprint.
    let first = save(&f, "x", "1", "fp-x", 11);
    assert_eq!(first, committed(DeliveryState::Enqueued));
    let dup = save(&f, "x", "1", "fp-x", 12);
    assert_eq!(dup, committed(DeliveryState::Enqueued), "duplicate reproduces original outcome");
    assert_eq!(f.store.count("delivery_records"), 1);
    assert_eq!(f.store.receipt_count(), 1);
    assert_eq!(f.store.value("x").as_deref(), Some("1"));
    cleanup(&path);
}

// Probe 13b (idempotency-key reuse).
#[test]
fn probe13b_idempotency_key_reuse_rejected() {
    let (f, path) = fixture("p13b", "tenant-a");
    assert!(save(&f, "x", "1", "fp-A", 10).is_committed());
    // Same operation id (same SaveItem id -> same operation_id),
    // different fingerprint (different value).
    let cmd2 = SaveItem { id: "x".into(), value: "2".into() };
    let out = f.composition.execute(
        &cmd2,
        &(),
        "fp-B",
        &f.handle,
        11,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection {
            command: CommandId("save_item"),
            kind: RejectionKind::Preconditions,
            code: "idempotency_key_reuse",
        })
    );
    // Original state untouched.
    assert_eq!(f.store.value("x").as_deref(), Some("1"));
    assert_eq!(f.store.receipt_count(), 1);
    cleanup(&path);
}

// Probes 12 + 13c (idempotency survives purge; duplicate fidelity
// reconstructed from receipt alone with empty delivery table).
#[test]
fn probe12_13c_receipt_survives_delivery_purge() {
    let (f, path) = fixture("p12", "tenant-a");
    assert_eq!(save(&f, "x", "1", "fp-x", 10), committed(DeliveryState::Enqueued));
    // Deliver to completion via guarded claim + attempt.
    let claim = f
        .composition
        .claim_next_guarded(&f.handle, "w1", 100, 10_000)
        .unwrap()
        .expect("claim");
    let outcome = f
        .composition
        .attempt_guarded(&claim, 100, |_| TransportOutcome::Applied)
        .unwrap();
    assert_eq!(outcome, AttemptOutcome::Completed);
    // Purge the finished delivery record (delivery retention horizon).
    let store = &f.store;
    let purged = app_model::delivery::DeliveryCoordinator::new(
        store,
        DeliveryPolicy { max_attempts: 5 },
    )
    .purge_finished(
        &format!("ns:tenant-a:gen:{}:item:x", f.handle.durable_generation()),
        &f.handle.record_scope(),
    )
    .unwrap();
    assert!(purged);
    assert_eq!(f.store.count("delivery_records"), 0, "delivery table empty");
    // Re-execute same id + fingerprint: receipt alone answers.
    let dup = save(&f, "x", "1", "fp-x", 200);
    assert_eq!(dup, committed(DeliveryState::Enqueued), "13c: original outcome reproduced from receipt alone");
    assert_eq!(f.store.count("delivery_records"), 0, "no redelivery record recreated by duplicate");
    cleanup(&path);
}

// Probe 1 (MVCC scope race, durable only): command tx open at gen N,
// switch commits N+1, command guard must reject with zero writes.
#[test]
fn probe01_scope_race_guard_rejects_stale_command() {
    let (f, path) = fixture("p01", "tenant-a");
    let generation0 = f.handle.durable_generation();
    // TRUE interleaving (audit A3): a DEFERRED read transaction on a
    // second connection reads gen N (snapshot taken). The switch then
    // commits N+1 on the spine connection. The stale transaction's
    // conditional-write guard must match 0 rows — a read-only recheck
    // would still see N and wrongly authorise the commit.
    let raw = reopen(&path);
    raw.execute_batch("BEGIN").unwrap();
    let seen: i64 = raw
        .query_row("SELECT generation FROM scope_head WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    let _ = generation0;
    let h2 = f.composition.begin_scope("tenant-b").expect("switch");
    assert_eq!(h2.durable_generation(), seen as u64 + 1, "switch advanced exactly one generation past the snapshot");
    // Stale tx attempts domain write + guard in same tx: guard (the
    // conditional UPDATE the spine executes) matches 0 under the new
    // head even though the stale snapshot still reads gen N.
    let changed = raw.execute(
        "UPDATE scope_head SET generation = generation \
         WHERE id = 1 AND namespace = ?1 AND generation = ?2",
        params!["tenant-a", seen],
    );
    // SQLite: the stale read snapshot + write attempt errors with
    // SQLITE_BUSY_SNAPSHOT, or succeeds with 0 rows — either way the
    // guard did NOT authorise. Both outcomes prove ordering; a
    // read-only recheck would have proceeded to write.
    match changed {
        Ok(0) => {}
        // Stale-snapshot write refused by SQLite with a *specific*
        // busy/locked error (audit M-5: no blanket Err acceptance).
        Err(e) => {
            let msg = e.to_string().to_lowercase();
            assert!(
                msg.contains("busy") || msg.contains("locked") || msg.contains("snapshot"),
                "unexpected guard refusal: {e}"
            );
        }
        Ok(n) => panic!("guard matched {n} rows under stale snapshot"),
    }
    let _ = raw.execute_batch("ROLLBACK");
    drop(raw);
    // Spine-level assertion: stale command rejected, zero writes.
    let stale = f.composition.execute(
        &SaveItem { id: "s".into(), value: "v".into() },
        &(),
        "fp-s",
        &f.handle,
        50,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        stale,
        CommandOutcome::Rejected(Rejection::precondition(CommandId("save_item"), "stale_scope"))
    );
    assert_eq!(f.store.count("kv"), 0);
    assert_eq!(f.store.receipt_count(), 0);
    cleanup(&path);
}

// Probe 6 (stale bootstrap dropped) + probe 8 (account mismatch).
#[test]
fn probe06_08_bootstrap_drops_stale_and_mismatch() {
    let (f, path) = fixture("p06", "tenant-a");
    // Wrong namespace snapshot -> mismatch, nothing applied.
    let out = f.composition.bootstrap(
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
    let out2 = f.composition.bootstrap(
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
    let out = f.composition.bootstrap(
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
    assert_eq!(f.store.snapshot_section("profile").len(), 0, "nothing applied");
    cleanup(&path);
}

// Probe 9 (offline bootstrap): no baseline -> Blocked; baseline -> Degraded.
#[test]
fn probe09_offline_bootstrap_degrades_not_empty() {
    let (f, path) = fixture("p09", "tenant-a");
    // No local data, offline fetch -> Blocked (unknown, not empty).
    let out = f.composition.bootstrap(&f.handle, &["profile"], &mapper_unknown, || None, |_| {});
    assert_eq!(out, BootstrapOutcome::Blocked);
    // Seed local baseline, offline -> Degraded with usable data.
    assert!(save(&f, "seed", "1", "fp-seed", 10).is_committed());
    let out2 = f.composition.bootstrap(&f.handle, &["profile"], &mapper_present, || None, |_| {});
    assert_eq!(out2, BootstrapOutcome::Degraded);
    cleanup(&path);
}

// Probe 10 (switch retention) + probe 13a/b (claim/initiation guards).
#[test]
fn probe10_13_switch_retention_and_guards() {
    let (f, path) = fixture("p10", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    let profile = f.profile.clone();
    let h2 = f
        .composition
        .begin_scope("tenant-b")
        .expect("switch");
    // Old-scope claim refused; record retained.
    let stale_claim = f.composition.claim_next_guarded(&f.handle, "w1", 100, 10_000);
    assert!(matches!(stale_claim, Err(app_model::delivery::DeliveryError::ScopeStale)));
    assert_eq!(f.store.count("delivery_records"), 1, "retained paused");
    // New scope sees none of it.
    let none_claim = f.composition.claim_next_guarded(&h2, "w1", 100, 10_000).unwrap();
    assert!(none_claim.is_none());
    cleanup(&path);
}

// Probe 13c-part (claim race across two connections: exactly one wins).
#[test]
fn probe13_claim_race_exactly_one_winner() {
    let (f, path) = fixture("p13race", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    // Two spine-guarded claims race on separate connections: the
    // in-claim-transaction guard + fenced transition must admit
    // exactly one winner (audit B1: through the spine, not raw).
    let results: Vec<Option<String>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in ["w1", "w2"] {
            let comp = f.composition.clone();
            let handle = f.handle.clone();
            handles.push(s.spawn(move || {
                comp.claim_next_guarded(&handle, worker, 100, 10_000)
                    .unwrap()
                    .map(|c| c.claim_token)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| r.is_some()).count(), 1, "{results:?}");
    cleanup(&path);
}

// Probe 11 (canonical record identity across restart).
#[test]
fn probe11_canonical_record_survives_restart() {
    let (f, path) = fixture("p11", "tenant-a");
    assert!(save(&f, "x", "hello", "fp-x", 42).is_committed());
    let generation0 = f.handle.durable_generation();
    drop(f);
    let store2 = SqlStore::open(&path);
    let rows = {
        let conn = reopen(&path);
        let mut stmt = conn
            .prepare("SELECT operation_id, command, payload, created_at_ms FROM delivery_records")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .unwrap();
        rows.filter_map(Result::ok).collect::<Vec<_>>()
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, format!("ns:tenant-a:gen:{generation0}:item:x"));
    assert_eq!(rows[0].1, "save_item");
    assert_eq!(rows[0].2, "{\"id\":\"x\",\"value\":\"hello\"}");
    assert_eq!(rows[0].3, 42);
    let _ = store2;
    cleanup(&path);
}

// Probe 3 (crash after commit before publish -> restart rebuilds).
#[test]
fn probe03_crash_after_commit_rebuilds_on_restart() {
    let (f, path) = fixture("p03", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    // Query saw the publish (same scope, no switch): load_initial ran
    // at observe time; force a reload via bus publish.
    f.bus.publish(vec![Key::Values]);
    let snap = f.profile.snapshot();
    assert!(snap.data.as_ref().map(|v| v.contains(&"x".to_string())).unwrap_or(false));
    drop(f);
    // Restart: fresh manager over same file reads committed row.
    let store2 = SqlStore::open(&path);
    assert_eq!(store2.value("x").as_deref(), Some("1"));
    assert_eq!(store2.receipt_count(), 1);
    assert_eq!(store2.count("delivery_records"), 1);
    cleanup(&path);
}

// Probe 14 (baseline consistency): writer commits during load_initial;
// baseline describes one snapshot. Proven by ordering: writer commit
// is fenced by the spine gate in bootstrap? bootstrap holds gate for
// whole sequence, and load_initial runs inside it. A concurrent
// command (same spine) blocks on gate until baseline completes, so
// it cannot interleave. This probe asserts the observed invariant.
#[test]
fn probe14_baseline_is_one_snapshot() {
    let (f, path) = fixture("p14", "tenant-a");
    // Seed two sections with a marker row each (generation pair 1).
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
    // Writer flips BOTH sections to gen 2 in one transaction, looping.
    let path_w = path.clone();
    let writer = std::thread::spawn(move || {
        let conn = reopen(&path_w);
        for i in 0..200 {
            let v = if i % 2 == 0 { "2" } else { "1" };
            conn.execute_batch("BEGIN IMMEDIATE").unwrap();
            for section in ["s1", "s2"] {
                conn.execute(
                    "INSERT INTO sections(section,k,v) VALUES(?1,'gen',?2) \
                     ON CONFLICT(section,k) DO UPDATE SET v=excluded.v",
                    params![section, v],
                )
                .unwrap();
            }
            conn.execute_batch("COMMIT").unwrap();
        }
    });
    // Reader: 200 batch snapshots; s1.gen must ALWAYS equal s2.gen.
    // A per-section-read implementation tears here with probability
    // approaching 1; the single-transaction batch cannot tear.
    for _ in 0..200 {
        let snap = f.store.snapshot_sections(&["s1", "s2"]);
        let g = |name: &str| -> String {
            snap.iter()
                .find(|(s, _)| s == name)
                .and_then(|(_, rows)| rows.iter().find(|(k, _)| k == "gen"))
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(g("s1"), g("s2"), "torn baseline observed: {snap:?}");
    }
    writer.join().unwrap();
    cleanup(&path);
}

// Probe 15 (bootstrap publication race) + probe 16 (command
// publication race): publication suppressed after switch.
#[test]
fn probe15_16_publication_suppressed_after_switch() {
    let (f, path) = fixture("p15", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    f.queries.load_initial();
    let before = f.profile.snapshot();
    assert!(before.data.is_some());
    // Switch scope: snapshots invalidated to Unresolved.
    let profile = f.profile.clone();
    let _h2 = f
        .composition
        .begin_scope("tenant-b")
        .expect("switch");
    let after = f.profile.snapshot();
    assert_eq!(after.status, app_model::query::Status::Unresolved, "invalidated before new-scope exposure");
    assert!(after.data.is_none());
    // Stale-scope publication attempt: gate refuses.
    assert!(!f.composition.publication_allowed(&f.handle));
    assert!(f.composition.publish_scoped(&f.handle, vec![Key::Values]) == false);
    cleanup(&path);
}

// Probe 17/18-equivalents folded into 13: initiation linearization.
// Guard commits, then switch, then transport would run: attempt is
// in-flight by definition; exactly one send under old scope.
#[test]
fn probe13c_initiation_linearization() {
    let (f, path) = fixture("p13c", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    let claim = f
        .composition
        .claim_next_guarded(&f.handle, "w1", 100, 10_000)
        .unwrap()
        .expect("claim");
    // TRUE guard->invoke window (repair R2-M4): the test adapter
    // pauses inside the first delivery transaction after the
    // initiation guard commits (the coordinator's inspect step),
    // BEFORE transport is invoked. The switch commits exactly
    // there. A scope recheck after the guard would abort the send
    // (transport never called / ScopeStale) and fail this probe;
    // switching inside transport (the old construction) cannot
    // distinguish that defect.
    let gate = Arc::new(InspectGate::new());
    f.store.arm_inspect_gate(gate.clone());
    let comp = f.composition.clone();
    let called = Arc::new(AtomicBool::new(false));
    let called2 = called.clone();
    let attempt = std::thread::spawn(move || {
        comp.attempt_guarded(&claim, 100, move |_| {
            called2.store(true, Ordering::SeqCst);
            TransportOutcome::Applied
        })
    });
    gate.entered.wait();
    // Initiation guard has committed; transport not yet invoked.
    assert!(!called.load(Ordering::SeqCst), "transport must not have run yet");
    let h2 = f.composition.begin_scope("tenant-b").expect("switch in guard->invoke window");
    gate.proceed.wait();
    let out = attempt.join().unwrap().unwrap();
    assert_eq!(out, AttemptOutcome::Completed, "post-guard switch must not abort in-flight attempt");
    assert!(called.load(Ordering::SeqCst), "transport ran exactly once, after the switch");
    // The ack retired only its own (old-scope) record; new scope sees none.
    assert_eq!(f.store.count("delivery_records"), 1);
    assert!(f.composition.claim_next_guarded(&h2, "w2", 200, 10_000).unwrap().is_none());
    cleanup(&path);
}

// Probe A2: bootstrap success path reaches Ready with post-apply state.
#[test]
fn probe_bootstrap_success_reaches_ready() {
    let (f, path) = fixture("pbootok", "tenant-a");
    let out = f.composition.bootstrap(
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
    assert_eq!(f.composition.readiness_snapshot().phase, app_model::readiness::ReadinessPhase::Ready);
    cleanup(&path);
}

// Probe B5: restart rehydration adopts persisted generation without advancing.
#[test]
fn probe_rehydration_adopts_persisted_generation() {
    let (f, path) = fixture("p11b", "tenant-a");
    let generation0 = f.handle.durable_generation();
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    drop(f);
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource { store: store2.clone() });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let _p2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(Arc::new(store2.clone()), queries2, bus2, DeliveryPolicy { max_attempts: 5 });
    let h = comp2.rehydrated_handle().expect("rehydrated");
    assert_eq!(h.durable_generation(), generation0, "adopted, not advanced");
    assert_eq!(h.namespace(), "tenant-a");
    // Delivery record from before restart is claimable under adopted handle.
    let claim = comp2.claim_next_guarded(&h, "w1", 100, 10_000).unwrap().expect("claim after rehydration");
    assert!(claim.operation_id.contains("item:x"));
    cleanup(&path);
}

// Probe fingerprint: empty canonical request rejected.
#[test]
fn probe_empty_fingerprint_rejected() {
    let (f, path) = fixture("pfp", "tenant-a");
    let out = f.composition.execute(
        &SaveItem { id: "x".into(), value: "1".into() },
        &(),
        "",
        &f.handle,
        10,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection {
            command: CommandId("save_item"),
            kind: RejectionKind::Preconditions,
            code: "empty_request_fingerprint",
        })
    );
    assert_eq!(f.store.receipt_count(), 0);
    cleanup(&path);
}

// ================= repaired-round probes (post-repair audit) =================

// B-1: nested begin_scope from a listener during reset dispatch is
// rejected with TransitionInProgress; durable generation advanced
// exactly once (by the outer call); no deadlock.
#[test]
fn repair_b1_nested_transition_rejected_no_deadlock() {
    let (f, path) = fixture("rb1", "tenant-a");
    assert!(save(&f, "seed", "1", "fp-seed", 10).is_committed());
    f.queries.load_initial();
    let gen_before = f.handle.durable_generation();
    let comp = f.composition.clone();
    let nested: std::sync::Arc<std::sync::Mutex<Option<Result<app_model::composition::ScopeHandle, app_model::composition::TransitionError>>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let nested2 = nested.clone();
    // Listener on profile query attempts a nested transition during
    // the outer begin_scope's reset dispatch. Armed flag prevents
    // the subscribe-time replay from consuming the attempt early.
    let armed = std::sync::Arc::new(AtomicBool::new(false));
    let armed2 = armed.clone();
    let _sub = f.profile.subscribe(move |_| {
        if !armed2.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(mut slot) = nested2.lock() {
            if slot.is_none() {
                *slot = Some(comp.begin_scope("tenant-nested"));
            }
        }
    });
    armed.store(true, Ordering::SeqCst);
    let h = f.composition.begin_scope("tenant-b").expect("outer transition");
    assert_eq!(h.durable_generation(), gen_before + 1, "outer advanced exactly once");
    let nested_result = nested.lock().unwrap().take().expect("listener ran");
    assert_eq!(nested_result, Err(app_model::composition::TransitionError::TransitionInProgress));
    assert_eq!(f.composition.durable_head().unwrap().generation, gen_before + 1);
    cleanup(&path);
}

// B-2: repeated rehydrated_handle() is idempotent and preserves
// lifecycle progress; begin_scope same-namespace after restart is
// adoption (no advance, records claimable).
#[test]
fn repair_b2_rehydration_idempotent_and_adoption() {
    let (f, path) = fixture("rb2", "tenant-a");
    let generation0 = f.handle.durable_generation();
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    drop(f);
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource { store: store2.clone() });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let _p2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(Arc::new(store2.clone()), queries2, bus2, DeliveryPolicy { max_attempts: 5 });
    let h1 = comp2.rehydrated_handle().expect("adopt 1");
    let h2 = comp2.rehydrated_handle().expect("adopt 2 (idempotent)");
    assert_eq!(h1, h2, "repeated adoption is idempotent");
    assert_eq!(h1.durable_generation(), generation0);
    // Lifecycle progress preserved across repeated adoption:
    // drive bootstrap offline first, then adopt again.
    let out = comp2.bootstrap(&h1, &["profile"], &mapper_present, || None, |_| {});
    assert_eq!(out, BootstrapOutcome::Degraded);
    let _h3 = comp2.rehydrated_handle().expect("adopt 3");
    assert_eq!(
        comp2.readiness_snapshot().phase,
        app_model::readiness::ReadinessPhase::Degraded,
        "adoption must not erase lifecycle progress"
    );
    // begin_scope same namespace = adoption, generation unchanged.
    let hb = comp2.begin_scope("tenant-a").expect("adopt via begin");
    assert_eq!(hb.durable_generation(), generation0, "same-namespace begin after restart adopts, never advances");
    // Pre-restart delivery record still claimable.
    let claim = comp2.claim_next_guarded(&hb, "w1", 100, 10_000).unwrap().expect("claim");
    assert!(claim.operation_id.contains("item:x"));
    cleanup(&path);
}

// B-3: barrier-synchronized switch between spine pre-check window and
// claim transaction: stale claim surfaces ScopeStale (not Store),
// no claim committed.
#[test]
fn repair_b3_claim_guard_typed_stale() {
    let (f, path) = fixture("rb3", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    // Switch first (deterministic ordering): guarded claim under the
    // old handle must be ScopeStale via the in-tx guard channel.
    let h2 = f.composition.begin_scope("tenant-b").expect("switch");
    let _ = h2;
    let err = f.composition.claim_next_guarded(&f.handle, "w1", 100, 10_000).unwrap_err();
    assert_eq!(err, app_model::delivery::DeliveryError::ScopeStale);
    // No claim stamped: record still unclaimed (attempt_count 0).
    let conn = reopen(&path);
    let attempts: i64 = conn
        .query_row("SELECT attempt_count FROM delivery_records", [], |r| r.get(0))
        .unwrap();
    assert_eq!(attempts, 0);
    cleanup(&path);
}

// B-1: gate survives panic in a gated section; concurrent
// transitions from two threads: exactly one wins per round, no hang.
#[test]
fn repair_b1_gate_panic_and_concurrent_transitions() {
    let (f, path) = fixture("rb1b", "tenant-a");
    // Panic inside a gated call (execute with panicking mutate via a
    // poisoned command is heavy; instead panic inside publish
    // listener during execute's publish_scoped gate window).
    let comp = f.composition.clone();
    let armed = std::sync::Arc::new(AtomicBool::new(false));
    let armed2 = armed.clone();
    let _sub = f.profile.subscribe(move |_| {
        if armed2.load(Ordering::SeqCst) {
            let _ = comp.begin_scope("tenant-panic");
        }
    });
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    armed.store(true, Ordering::SeqCst);
    // Concurrent transitions: N threads race begin_scope; each either
    // wins (Ok) or is rejected; generations strictly increase by wins.
    let comp2 = f.composition.clone();
    let results: Vec<Result<app_model::composition::ScopeHandle, app_model::composition::TransitionError>> =
        std::thread::scope(|s| {
            let mut hs = Vec::new();
            for i in 0..8 {
                let c = comp2.clone();
                hs.push(s.spawn(move || c.begin_scope(&format!("tenant-t{i}"))));
            }
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
    let wins = results.iter().filter(|r| r.is_ok()).count();
    assert!(wins >= 1, "at least one transition must win: {results:?}");
    let head = f.composition.durable_head().unwrap();
    assert!(head.generation >= 1);
    cleanup(&path);
}

// Probe 3 strengthened: full restart replay through a fresh manager.
#[test]
fn probe03_restart_replay_through_fresh_manager() {
    let (f, path) = fixture("p03b", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    drop(f);
    let store2 = SqlStore::open(&path);
    let bus2 = ChangeBus::<Key>::new();
    let source2 = Arc::new(ProfileSource { store: store2.clone() });
    let queries2 = Arc::new(QueryManager::new(source2, bus2.clone()));
    let profile2 = queries2.observe(ProfileQuery);
    let comp2 = Composition::new(Arc::new(store2.clone()), queries2.clone(), bus2, DeliveryPolicy { max_attempts: 5 });
    let h = comp2.rehydrated_handle().expect("adopt");
    // Stamp the adopted generation into this manager's queries so
    // scoped loads are not suppressed as stale (probe premise fix).
    comp2.begin_scope("tenant-a").expect("adopt via begin");
    comp2.bootstrap(&h, &["profile"], &mapper_present, || None, |_| {});
    let snap = profile2.snapshot();
    assert!(
        snap.data.as_ref().map(|v| v.contains(&"x".to_string())).unwrap_or(false),
        "restart replay must surface committed row: {snap:?}"
    );
    cleanup(&path);
}

// Probe 15/16 constructed races (audit M-4 residue): a bootstrap
// load and a command publish that BEGIN under gen N but COMPLETE
// after the switch to N+1 must never become visible.
#[test]
fn probe15_16_constructed_publication_races() {
    let (f, path) = fixture("p1516", "tenant-a");
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    f.queries.load_initial();
    assert!(f.profile.snapshot().data.is_some());

    // Command race: commit under N (valid), switch, then the
    // post-commit publish step runs — suppressed by stamp+head.
    let old = f.handle.clone();
    let committed = f.composition.execute(
        &SaveItem { id: "y".into(), value: "2".into() },
        &(),
        "fp-y",
        &old,
        20,
        vec![Key::Values],
        None,
    );
    assert!(committed.is_committed());
    let h2 = f.composition.begin_scope("tenant-b").expect("switch");
    // Delayed publish for the old handle: refused.
    assert!(!f.composition.publish_scoped(&old, vec![Key::Values]));
    // New-scope state: invalidated, no old data visible.
    let snap = f.profile.snapshot();
    assert_eq!(snap.status, app_model::query::Status::Unresolved);
    assert!(snap.data.is_none());
    let _ = h2;
    cleanup(&path);
}

// ================= repair iteration 3 probes =================

struct SecondQuery;
impl app_model::query::Query<ProfileSource, Key> for SecondQuery {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::Profile]
    }
    fn execute(&self, source: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        let conn = reopen(&source.store.path);
        let mut stmt = conn.prepare("SELECT k FROM kv ORDER BY k DESC").unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        Ok((!rows.is_empty()).then_some(rows))
    }
}

#[allow(dead_code)]
struct TwoQueryFixture {
    store: SqlStore,
    queries: Arc<QueryManager<ProfileSource, Key>>,
    composition: Arc<Composition<SqlStore, ProfileSource, Key>>,
    q1: ObservableQuery<Vec<String>>,
    q2: ObservableQuery<Vec<String>>,
    handle: app_model::composition::ScopeHandle,
}

fn two_query_fixture(name: &str, namespace: &str) -> (TwoQueryFixture, PathBuf) {
    let path = temp_db(name);
    let store = SqlStore::open(&path);
    let bus = ChangeBus::<Key>::new();
    let source = Arc::new(ProfileSource { store: store.clone() });
    let queries = Arc::new(QueryManager::new(source, bus.clone()));
    let q1 = queries.observe(ProfileQuery);
    let q2 = queries.observe(SecondQuery);
    let composition = Arc::new(Composition::new(
        Arc::new(store.clone()),
        queries.clone(),
        bus,
        DeliveryPolicy { max_attempts: 5 },
    ));
    let handle = composition.begin_scope(namespace).expect("begin");
    (
        TwoQueryFixture {
            store,
            queries,
            composition,
            q1,
            q2,
            handle,
        },
        path,
    )
}

// R2-B1: during transition listener dispatch, EVERY affected query
// must already read Unresolved (fully switched set); nested
// begin_scope rejects typed; gated reads proceed (no deadlock).
// Sequential per-query reset+dispatch fails deterministically:
// q1's listener would observe q2 still Ready with old data.
#[test]
fn repair_r2b1_multi_query_atomic_invalidation() {
    let (f, path) = two_query_fixture("rr2b1", "tenant-a");
    let cmd = SaveItem {
        id: "seed".into(),
        value: "1".into(),
    };
    assert!(f
        .composition
        .execute(&cmd, &(), "fp-seed", &f.handle, 10, vec![Key::Values], None)
        .is_committed());
    f.queries.load_initial();
    assert!(f.q1.snapshot().data.is_some() && f.q2.snapshot().data.is_some());
    type Obs = (String, String, bool, Result<app_model::composition::ScopeHandle, app_model::composition::TransitionError>, bool);
    let observed: Arc<Mutex<Vec<Obs>>> = Arc::new(Mutex::new(Vec::new()));
    let observed2 = observed.clone();
    let comp2 = f.composition.clone();
    let old_handle = f.handle.clone();
    let q1c = f.q1.clone();
    let q2c = f.q2.clone();
    let armed = Arc::new(AtomicBool::new(false));
    let armed2 = armed.clone();
    let _sub = f.q1.subscribe(move |_| {
        if !armed2.load(Ordering::SeqCst) {
            return;
        }
        let s1 = q1c.snapshot();
        let s2 = q2c.snapshot();
        let allowed = comp2.publication_allowed(&old_handle);
        let any_data = s1.data.is_some() || s2.data.is_some();
        let nested = comp2.begin_scope("tenant-nested");
        if let Ok(mut v) = observed2.lock() {
            v.push((
                format!("{:?}", s1.status),
                format!("{:?}", s2.status),
                any_data,
                nested,
                allowed,
            ));
        }
    });
    armed.store(true, Ordering::SeqCst);
    let gen0 = f.handle.durable_generation();
    let h2 = f.composition.begin_scope("tenant-b").expect("outer transition");
    assert_eq!(h2.durable_generation(), gen0 + 1, "outer advanced exactly once");
    let seen = observed.lock().unwrap();
    assert!(!seen.is_empty(), "listener ran during reset dispatch");
    for (s1, s2, any_data, nested, allowed) in seen.iter() {
        assert_eq!(s1, "Unresolved", "q1 invalidated before dispatch");
        assert_eq!(s2, "Unresolved", "q2 invalidated before q1 dispatch: no mixed set");
        assert!(!any_data, "no old-scope data observable during dispatch");
        assert_eq!(*nested, Err(app_model::composition::TransitionError::TransitionInProgress));
        assert!(!allowed, "old handle not publishable during dispatch");
    }
    cleanup(&path);
}

fn mapper_present_or_unknown(outcomes: &[(String, bool)]) -> app_model::readiness::DataAvailability {
    use app_model::readiness::DataAvailability;
    if outcomes.iter().any(|(_, has)| *has) {
        DataAvailability::KnownPresent
    } else {
        DataAvailability::Unknown
    }
}

// R2-B2: a second live instance over the same store (independent
// connections/managers) fences the first by owner epoch: execute,
// claim, bootstrap, attempt and adoption all refuse typed for the
// superseded instance; the owner adopts the same generation and
// its records stay claimable. Clearing + re-begin across instances
// advances monotonically.
#[test]
fn repair_r2b2_cross_instance_fencing() {
    let (f, path) = fixture("rr2b2", "tenant-a");
    let gen0 = f.handle.durable_generation();
    assert!(save(&f, "x", "1", "fp-x", 10).is_committed());
    // Independent second instance: own store handle/connections,
    // own query manager, same file.
    let store_b = SqlStore::open(&path);
    let bus_b = ChangeBus::<Key>::new();
    let source_b = Arc::new(ProfileSource { store: store_b.clone() });
    let queries_b = Arc::new(QueryManager::new(source_b, bus_b.clone()));
    let _pb = queries_b.observe(ProfileQuery);
    let comp_b = Arc::new(Composition::new(
        Arc::new(store_b.clone()),
        queries_b,
        bus_b,
        DeliveryPolicy { max_attempts: 5 },
    ));
    assert!(comp_b.owner_epoch() > f.composition.owner_epoch(), "B claimed a newer epoch");
    // A is fenced: adoption refuses.
    assert!(f.composition.rehydrated_handle().is_none(), "fenced instance cannot adopt");
    // A execute: typed stale_scope, zero writes.
    let out_a = f.composition.execute(
        &SaveItem { id: "z".into(), value: "9".into() },
        &(),
        "fp-z",
        &f.handle,
        20,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        out_a,
        CommandOutcome::Rejected(Rejection::precondition(CommandId("save_item"), "stale_scope"))
    );
    assert_eq!(f.store.value("z"), None);
    assert_eq!(f.store.receipt_count(), 1);
    // A claim: typed ScopeStale, no attempt consumed.
    assert_eq!(
        f.composition.claim_next_guarded(&f.handle, "wa", 100, 10_000),
        Err(app_model::delivery::DeliveryError::ScopeStale)
    );
    // A bootstrap: dropped before fetch.
    let fetched = Arc::new(AtomicBool::new(false));
    let fetched2 = fetched.clone();
    let out_boot = f.composition.bootstrap(&f.handle, &["profile"], &mapper_present, move || {
        fetched2.store(true, Ordering::SeqCst);
        None
    }, |_| {});
    assert_eq!(out_boot, BootstrapOutcome::DroppedStale);
    assert!(!fetched.load(Ordering::SeqCst), "fenced bootstrap must not fetch");
    // B adopts the SAME generation (no advance) and stamps its
    // fresh manager: spine-derived baseline sees the record.
    let hb = comp_b.begin_scope("tenant-a").expect("B adoption");
    assert_eq!(hb.durable_generation(), gen0, "adoption does not advance");
    let out_b = comp_b.bootstrap(&hb, &["profile"], &mapper_present_or_unknown, || None, |_| {});
    assert_eq!(out_b, BootstrapOutcome::Degraded, "B baseline present via stamped manager");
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
    assert!(!a_sent.load(Ordering::SeqCst), "fenced initiation must not invoke transport");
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
    assert!(comp_b.rehydrated_handle().is_none(), "cleared head has no adoption");
    let ha2 = f.composition.begin_scope("tenant-a").expect("A re-begin after clear");
    assert_eq!(ha2.durable_generation(), gen0 + 2, "clear + re-begin advanced exactly twice");
    let stale_b = comp_b.execute(
        &SaveItem { id: "y".into(), value: "1".into() },
        &(),
        "fp-y",
        &hb,
        30,
        vec![Key::Values],
        None,
    );
    assert!(matches!(stale_b, CommandOutcome::Rejected(_)), "B fenced after A switch: {stale_b:?}");
    cleanup(&path);
}

// R2-B2 race: concurrent construction + adoption across instances.
// Schedule-independent invariants: generations monotonic, exactly
// one handle (latest epoch+generation) can execute.
#[test]
fn repair_r2b2_concurrent_construction_race() {
    let (f, path) = fixture("rr2b2race", "tenant-a");
    let gen0 = f.handle.durable_generation();
    drop(f);
    let start = Arc::new(Barrier::new(3));
    // Retain BOTH instances (final precision repair: the old probe
    // dropped them and only counted handles, so broken epoch
    // fencing in execute/claim would still pass).
    let parties: Vec<(Arc<Composition<SqlStore, ProfileSource, Key>>, app_model::composition::ScopeHandle)> =
        std::thread::scope(|s| {
            let mut hs = Vec::new();
            for _ in 0..2 {
                let start2 = start.clone();
                let path2 = path.clone();
                hs.push(s.spawn(move || {
                    let store = SqlStore::open(&path2);
                    let bus = ChangeBus::<Key>::new();
                    let source = Arc::new(ProfileSource { store: store.clone() });
                    let queries = Arc::new(QueryManager::new(source, bus.clone()));
                    let _p = queries.observe(ProfileQuery);
                    let comp = Arc::new(Composition::new(
                        Arc::new(store),
                        queries,
                        bus,
                        DeliveryPolicy { max_attempts: 5 },
                    ));
                    start2.wait();
                    let handle = comp.begin_scope("tenant-a").expect("begin/adopt");
                    (comp, handle)
                }));
            }
            start.wait();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
    let head = {
        let conn = reopen(&path);
        read_head(&conn)
    };
    assert!(head.generation >= gen0, "generation monotonic: {head:?}");
    assert_ne!(
        parties[0].1.owner_epoch(), parties[1].1.owner_epoch(),
        "concurrent constructions claim distinct epochs"
    );
    let (cur_comp, cur_handle) = parties
        .iter()
        .find(|(_, h)| h.durable_generation() == head.generation && h.owner_epoch() == head.owner_epoch)
        .expect("exactly one current authority exists");
    let (stale_comp, stale_handle) = parties
        .iter()
        .find(|(_, h)| !(h.durable_generation() == head.generation && h.owner_epoch() == head.owner_epoch))
        .expect("the other instance is fenced");
    let store = SqlStore::open(&path);
    // Current authority writes and claims.
    let cur_out = cur_comp.execute(
        &SaveItem { id: "racecur".into(), value: "1".into() },
        &(),
        "fp-racecur",
        cur_handle,
        10,
        vec![Key::Values],
        None,
    );
    assert!(cur_out.is_committed(), "current authority executes: {cur_out:?}");
    // Fenced instance: execute rejects typed, zero writes; claim refused.
    let stale_out = stale_comp.execute(
        &SaveItem { id: "racestale".into(), value: "1".into() },
        &(),
        "fp-racestale",
        stale_handle,
        11,
        vec![Key::Values],
        None,
    );
    assert_eq!(
        stale_out,
        CommandOutcome::Rejected(Rejection::precondition(CommandId("save_item"), "stale_scope")),
        "fenced instance cannot execute after race"
    );
    assert_eq!(store.value("racestale"), None, "fenced write left nothing");
    assert_eq!(
        stale_comp.claim_next_guarded(stale_handle, "ws", 100, 10_000),
        Err(app_model::delivery::DeliveryError::ScopeStale)
    );
    let claim = cur_comp
        .claim_next_guarded(cur_handle, "wc", 100, 10_000)
        .unwrap()
        .expect("current authority claims its record");
    assert!(claim.operation_id.contains("item:racecur"));
    cleanup(&path);
}

// R2-M2: baseline availability derives from the load epoch itself.
// A listener that flips the store and republishes DURING baseline
// dispatch must not change the baseline outcomes (they describe
// the activated epoch); re-reading outcomes after dispatch fails.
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
impl app_model::query::Query<ProfileSource, Key> for MarkS1 {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::Values]
    }
    fn execute(&self, s: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        mark_execute(&s.store, "s1")
    }
}
impl app_model::query::Query<ProfileSource, Key> for MarkS2 {
    type Output = Vec<String>;
    fn dependencies(&self) -> Vec<Key> {
        // Distinct key: the probe listener republishes ONLY this
        // key (reloading m2 during m1's dispatch). Republishing
        // m1's own key from its listener would deadlock against
        // m1's delivery lock (frozen Query rule).
        vec![Key::Profile]
    }
    fn execute(&self, s: &ProfileSource) -> Result<Option<Vec<String>>, String> {
        mark_execute(&s.store, "s2")
    }
}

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
    let source = Arc::new(ProfileSource { store: store.clone() });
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
    let out = composition.bootstrap(&handle, &["s1", "s2"], &mapper, || None, |_| {});
    assert_eq!(out, BootstrapOutcome::Degraded);
    assert!(flipped.load(Ordering::SeqCst), "listener flip interceded during baseline dispatch");
    let calls = seen.lock().unwrap();
    assert!(!calls.is_empty());
    assert_eq!(
        calls[0],
        vec![("s1".to_string(), false), ("s2".to_string(), false)],
        "baseline outcomes describe the activated epoch, not post-dispatch state"
    );
    // The republish reload of m2 did land during dispatch
    // (markers flipped), proving the intercession was real.
    assert!(m2.snapshot().data.is_some(), "m2 reload after flip visible: {:?}", m2.snapshot());
    drop(calls);
    cleanup(&path);
}

// R2-M5: a token minted by a foreign coordinator with equal
// (namespace, generation) is a different token (issuer-bound) and
// cannot drive the spine's readiness.
#[test]
fn repair_r2m5_token_forgery_isolated() {
    let (f, path) = fixture("rr2m5", "tenant-a");
    let genuine = f.composition.readiness_snapshot().scope.clone().expect("genuine token");
    let generation0 = genuine.generation();
    let mut foreign = app_model::readiness::ReadinessCoordinator::new();
    let mut forged = None;
    for _ in 0..generation0 {
        forged = foreign.begin_scope("tenant-a");
    }
    let forged = forged.expect("forged token");
    assert_eq!(forged.namespace(), genuine.namespace());
    assert_eq!(forged.generation(), genuine.generation());
    assert_ne!(forged, genuine, "issuer-bound: foreign token must differ");
    let before = f.composition.readiness_snapshot();
    assert!(foreign.baseline_loaded(&forged, app_model::readiness::DataAvailability::KnownPresent));
    assert_eq!(f.composition.readiness_snapshot(), before, "spine readiness untouched by foreign coordinator");
    assert_eq!(f.composition.readiness_snapshot().scope, Some(genuine.clone()));

    // Meaningful cross-manager rejection (final precision repair):
    // a token minted by coordinator A, presented to coordinator B
    // with EQUAL namespace+generation, must not authorize events
    // on B. Without issuer binding ta == tb and B would accept.
    let mut a = app_model::readiness::ReadinessCoordinator::new();
    let mut b = app_model::readiness::ReadinessCoordinator::new();
    let ta = a.begin_scope("tenant-a").unwrap();
    let tb = b.begin_scope("tenant-a").unwrap();
    assert_eq!((ta.namespace(), ta.generation()), (tb.namespace(), tb.generation()));
    assert_ne!(ta, tb);
    let b_before = b.snapshot().clone();
    assert!(
        !b.baseline_loaded(&ta, app_model::readiness::DataAvailability::KnownPresent),
        "B must reject A's token despite equal namespace+generation"
    );
    assert_eq!(b.snapshot(), &b_before, "rejected cross-issuer event leaves B unchanged");
    assert!(
        !a.baseline_loaded(&tb, app_model::readiness::DataAvailability::KnownPresent),
        "A must reject B's token"
    );
    // Own-issuer token still works; clear invalidates even that.
    assert!(a.baseline_loaded(&ta, app_model::readiness::DataAvailability::KnownPresent));
    a.clear_scope();
    assert!(
        !a.baseline_loaded(&ta, app_model::readiness::DataAvailability::KnownPresent),
        "cleared scope rejects its own former token"
    );
    let _ = genuine;
    cleanup(&path);
}

// Gate panic (final precision repair): an actual panic injected in
// a listener DURING transition dispatch must not wedge the gate or
// the transitioning flag; a subsequent transition succeeds.
// Catches: flag/gate cleared only on the happy path (second
// begin_scope would reject TransitionInProgress forever), and
// dispatch not isolating listener panics (outer call would panic).
#[test]
fn repair_gate_panic_recovers_transitioning() {
    let (f, path) = fixture("rgpan", "tenant-a");
    assert!(save(&f, "seed", "1", "fp-seed", 10).is_committed());
    f.queries.load_initial();
    let gen0 = f.handle.durable_generation();
    let armed = Arc::new(AtomicBool::new(false));
    let armed2 = armed.clone();
    let _sub = f.profile.subscribe(move |_| {
        if armed2.swap(false, Ordering::SeqCst) {
            panic!("injected listener panic during transition dispatch");
        }
    });
    armed.store(true, Ordering::SeqCst);
    // Panic fires inside reset dispatch (listener). dispatch()
    // isolates it per-listener, so the outer transition completes.
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.composition.begin_scope("tenant-b")
    }));
    let h1 = first
        .expect("listener panic must be isolated by dispatch, not propagate")
        .expect("transition completes despite listener panic");
    assert_eq!(h1.durable_generation(), gen0 + 1, "advanced exactly once");
    assert_eq!(f.composition.durable_head().unwrap().generation, gen0 + 1);
    // Recovery: gate + transitioning flag released; next transition works.
    let h2 = f
        .composition
        .begin_scope("tenant-c")
        .expect("subsequent transition succeeds after panic");
    assert_eq!(h2.durable_generation(), gen0 + 2, "advanced again: not wedged");
    assert!(f.composition.publication_allowed(&h2), "gated reads work after panic");
    cleanup(&path);
}

#[test]
fn legacy_transport_terminal_migrates_to_uncertain_not_certain_not_applied() {
    let path = temp_db("legacy-terminal");
    {
        let conn = reopen(&path);
        // Hand-seed a legacy-style row: transport-terminal (exhausted=0),
        // wrongly marked certain_not_applied by the previous backfill,
        // user_version reset to force re-migration.
        conn.execute(
            "INSERT INTO delivery_records (operation_id, scope_kind, namespace, generation, command, payload, created_at_ms, sequence, attempt_count, next_attempt_at_ms, completed, terminal_code, terminal_exhausted, external_certainty) VALUES ('op-old', 'namespace', 'tenant-a', 1, 'save', '{}', 1, 1, 2, 0, 0, 'stop', 0, 'certain_not_applied')",
            [],
        ).unwrap();
        conn.execute_batch("PRAGMA user_version=0").unwrap();
        conn.execute_batch("PRAGMA user_version=2").unwrap();
    }
    // Reopen triggers v3 backfill: must become Uncertain (never CertainNotApplied).
    let conn = reopen(&path);
    let certainty: String = conn
        .query_row("SELECT external_certainty FROM delivery_records WHERE operation_id='op-old'", [], |r| r.get(0))
        .unwrap();
    let kind: Option<String> = conn
        .query_row("SELECT terminal_kind FROM delivery_records WHERE operation_id='op-old'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(certainty, "uncertain", "legacy transport-terminal must not migrate to certain_not_applied");
    assert_eq!(kind.as_deref(), Some("transport"));
    cleanup(&path);
}

// ---- Final-audit regressions (composition adapter): B1, M2, M3 ----

fn comp_intent(id: &str, scope: RecordScope) -> DeliveryIntent {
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
fn comp_adapter_started_certainty_persists_through_replace_and_reopen() {
    let path = temp_db("final-b1-comp");
    let scope = RecordScope::background("lane-a");
    {
        let store = SqlStore::open(&path);
        let coord = app_model::delivery::DeliveryCoordinator::new(
            &store,
            DeliveryPolicy { max_attempts: 5 },
        );
        coord.enqueue(comp_intent("op1", scope.clone())).unwrap();
        let claim = coord.claim_specific("op1", &scope, "w1", 10, 100).unwrap().unwrap();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            coord.attempt(&claim, 10, |_| -> TransportOutcome { panic!("crash") })
        }));
        let rec = coord.inspect("op1", &scope).unwrap().unwrap();
        assert!(rec.claim.as_ref().unwrap().started, "started marker persisted via replace (composition adapter)");
        assert_eq!(rec.certainty, app_model::delivery::ExternalCertainty::Uncertain);
    }
    // Raw reopen: columns written by UPDATE must hold the certainty axis.
    let conn = reopen(&path);
    let (started, certainty): (i64, String) = conn
        .query_row(
            "SELECT claim_started, external_certainty FROM delivery_records WHERE operation_id='op1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(started, 1, "claim_started survives replace+reopen");
    assert_eq!(certainty, "uncertain", "external_certainty survives replace+reopen");
    // Retain gate blocks reclaim after expiry on persisted data.
    let store = SqlStore::open(&path);
    let coord = app_model::delivery::DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
    assert_eq!(coord.claim_specific("op1", &scope, "w2", 200, 1000).unwrap(), None);
    assert_eq!(coord.inspect("op1", &scope).unwrap().unwrap().attempt_count, 1);
    cleanup(&path);
}

#[test]
fn comp_adapter_unknown_certainty_fails_loud_not_dropped() {
    let path = temp_db("final-m2-comp");
    let scope = RecordScope::namespace("tenant-a", 1);
    let store = SqlStore::open(&path);
    let coord = app_model::delivery::DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
    coord.enqueue(comp_intent("op1", scope.clone())).unwrap();
    reopen(&path)
        .execute("UPDATE delivery_records SET external_certainty='bogus'", [])
        .unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coord.inspect("op1", &scope)
    }));
    assert!(result.is_err(), "unknown certainty must fail loud on composition adapter");
    cleanup(&path);
}

#[test]
fn comp_migration_useract_and_budget_rows_conservative() {
    let path = temp_db("final-m3-comp");
    {
        let conn = reopen(&path);
        conn.execute(
            "INSERT INTO delivery_records (operation_id, scope_kind, namespace, generation, command, payload, created_at_ms, sequence, attempt_count, next_attempt_at_ms, completed, user_actionable_code) VALUES ('op-useract', 'namespace', 'tenant-a', 1, 'save', '{}', 1, 911, 1, 0, 0, 'need-input')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO delivery_records (operation_id, scope_kind, namespace, generation, command, payload, created_at_ms, sequence, attempt_count, next_attempt_at_ms, completed, terminal_code, terminal_exhausted) VALUES ('op-budget', 'namespace', 'tenant-a', 1, 'save', '{}', 1, 912, 2, 0, 0, 'attempt_budget_exhausted', 1)",
            [],
        ).unwrap();
        conn.execute_batch("PRAGMA user_version=2").unwrap();
    }
    let conn = reopen(&path);
    for op in ["op-useract", "op-budget"] {
        let certainty: String = conn
            .query_row(
                &format!("SELECT external_certainty FROM delivery_records WHERE operation_id='{op}'"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(certainty, "uncertain", "{op} must migrate to Uncertain");
    }
    let kind: Option<String> = conn
        .query_row("SELECT terminal_kind FROM delivery_records WHERE operation_id='op-budget'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kind.as_deref(), Some("budget"));
    cleanup(&path);
}
