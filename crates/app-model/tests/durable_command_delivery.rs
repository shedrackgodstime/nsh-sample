//! Durable shared-store composition proof (SQLite, one real file).
//!
//! The same Command → Delivery contract as the Mutex reference adapter,
//! now against a real durable store: one SQLite transaction domain for
//! domain rows, command receipts, and delivery records. Reopening the
//! same file simulates restart; two simultaneous connections exercise
//! cross-connection claim contention.

use app_model::command::{
    Command, CommandContext, CommandExecutor, CommandId, CommandOutcome, CommandRuntime,
    CommandScope, DeliveryState, LocalCommit, Mutation, MutationError, OutboxRecord, Rejection,
};
use app_model::delivery::{
    DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx, RecordScope,
    StoredRecord, TransportOutcome,
};
use app_model::readiness::{ReadinessCoordinator, ScopeToken};
use rusqlite::{Connection, OptionalExtension, params};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Values,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS applied_operations (operation_id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS command_outbox (
  operation_id TEXT PRIMARY KEY, command TEXT NOT NULL,
  payload TEXT NOT NULL, created_at_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS delivery_records (
  operation_id TEXT PRIMARY KEY,
  scope_kind TEXT NOT NULL, namespace TEXT, generation INTEGER, scope_lane TEXT,
  command TEXT NOT NULL, payload TEXT NOT NULL, created_at_ms INTEGER NOT NULL,
  ordering_lane TEXT, sequence INTEGER NOT NULL UNIQUE,
  claim_token TEXT, claim_worker TEXT, claim_expires_at_ms INTEGER,
  attempt_count INTEGER NOT NULL, next_attempt_at_ms INTEGER NOT NULL,
  completed INTEGER NOT NULL, terminal_code TEXT, terminal_exhausted INTEGER,
  user_actionable_code TEXT, last_outcome_code TEXT);
";

struct SharedSqlStore {
    conn: Mutex<Connection>,
    fail_next: AtomicBool,
}

impl SharedSqlStore {
    fn open(path: &PathBuf) -> Self {
        let conn = Connection::open(path).expect("open sqlite db");
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "synchronous", "FULL").unwrap();
        conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        Self {
            conn: Mutex::new(conn),
            fail_next: AtomicBool::new(false),
        }
    }

    fn fail_next_commit(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    fn count(&self, table: &str) -> i64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    fn value(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT v FROM kv WHERE k = ?1", params![key], |r| r.get(0))
            .optional()
            .unwrap()
    }
}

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
    Ok(StoredRecord {
        intent: DeliveryIntent {
            operation_id: row.get(0)?,
            scope,
            command: row.get(5)?,
            payload: row.get(6)?,
            created_at_ms: row.get(7)?,
            ordering_lane: row.get(8)?,
        },
        sequence: row.get::<_, i64>(9)? as u64,
        claim: claim_token.map(|token| app_model::delivery::ClaimInfo {
            claim_token: token,
            worker_id: claim_worker.unwrap_or_default(),
            expires_at_ms: claim_expires.unwrap_or(0),
        }),
        attempt_count: row.get::<_, i64>(13)? as u64,
        next_attempt_at_ms: row.get(14)?,
        completed: row.get::<_, i64>(15)? != 0,
        terminal: terminal_code.map(|code| app_model::delivery::TerminalInfo {
            code: leak(code),
            exhausted: terminal_exhausted.unwrap_or(0) != 0,
        }),
        user_actionable_code: user_code.map(leak),
        last_outcome_code: last_code.map(leak),
    })
}

const DELIVERY_COLS: &str = "operation_id, scope_kind, namespace, generation, scope_lane, \
    command, payload, created_at_ms, ordering_lane, sequence, \
    claim_token, claim_worker, claim_expires_at_ms, attempt_count, \
    next_attempt_at_ms, completed, terminal_code, terminal_exhausted, \
    user_actionable_code, last_outcome_code";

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
    )
}

fn insert_record(conn: &Connection, r: &StoredRecord) -> Result<(), ()> {
    let p = record_params(r);
    conn.execute(
        &format!("INSERT INTO delivery_records ({DELIVERY_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)"),
        params![p.0,p.1,p.2,p.3,p.4,p.5,p.6,p.7,p.8,p.9,p.10,p.11,p.12,p.13,p.14,p.15,p.16,p.17,p.18,p.19],
    )
    .map_err(|_| ())?;
    Ok(())
}

#[derive(Clone)]
struct PendingContext {
    scope: RecordScope,
    ordering_lane: Option<String>,
}

thread_local! {
    static INTENT_CONTEXT: RefCell<Option<PendingContext>> = const { RefCell::new(None) };
}

/// RAII guard: restores the previous context on drop, including unwind.
struct IntentGuard(Option<PendingContext>);

impl IntentGuard {
    fn new(ctx: PendingContext) -> Self {
        Self(INTENT_CONTEXT.with(|c| c.borrow_mut().replace(ctx)))
    }
}

impl Drop for IntentGuard {
    fn drop(&mut self) {
        INTENT_CONTEXT.with(|c| *c.borrow_mut() = self.0.take());
    }
}

fn record_scope_of(scope: &CommandScope) -> RecordScope {
    match scope {
        CommandScope::Namespace {
            namespace,
            generation,
        } => RecordScope::namespace(namespace.clone(), *generation),
        CommandScope::Background { lane } => RecordScope::background(lane.clone()),
    }
}

// --- Command side ---

struct CmdTx<'a> {
    conn: &'a Connection,
}

impl CmdTx<'_> {
    fn put(&mut self, key: &str, value: &str) {
        self.conn
            .execute(
                "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                params![key, value],
            )
            .unwrap();
    }
    fn has_op(&self, op: &str) -> bool {
        let applied: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM applied_operations WHERE operation_id=?1)",
                params![op],
                |r| r.get(0),
            )
            .unwrap_or(false);
        let outbox: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM command_outbox WHERE operation_id=?1)",
                params![op],
                |r| r.get(0),
            )
            .unwrap_or(false);
        let delivery: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM delivery_records WHERE operation_id=?1)",
                params![op],
                |r| r.get(0),
            )
            .unwrap_or(false);
        applied || outbox || delivery
    }
}

impl CommandRuntime for SharedSqlStore {
    type Tx = CmdTx<'static>;
    type Key = Key;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        let conn = self.conn.lock().map_err(|_| ())?;
        let applied: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM applied_operations WHERE operation_id=?1)",
                params![operation_id],
                |r| r.get(0),
            )
            .map_err(|_| ())?;
        let outbox: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM command_outbox WHERE operation_id=?1)",
                params![operation_id],
                |r| r.get(0),
            )
            .map_err(|_| ())?;
        Ok(applied || outbox)
    }

    fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let guard = self.conn.lock().map_err(|_| ())?;
        guard.execute_batch("BEGIN IMMEDIATE").map_err(|_| ())?;
        // SAFETY: ctx is used only inside this call while guard lives.
        let mut ctx: CmdTx<'static> = CmdTx {
            conn: unsafe { std::mem::transmute::<&Connection, &'static Connection>(&guard) },
        };
        let out = match f(&mut ctx) {
            Ok(v) => v,
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK");
                return Err(e);
            }
        };
        if self.fail_next.swap(false, Ordering::SeqCst) {
            let _ = guard.execute_batch("ROLLBACK");
            return Err(());
        }
        guard.execute_batch("COMMIT").map_err(|_| ())?;
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.has_op(operation_id))
    }

    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.conn
            .execute(
                "INSERT OR IGNORE INTO applied_operations(operation_id) VALUES(?1)",
                params![operation_id],
            )
            .map_err(|_| ())?;
        Ok(())
    }

    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        let ctx = INTENT_CONTEXT.with(|c| c.borrow().clone()).ok_or(())?;
        tx.conn
            .execute(
                "INSERT INTO command_outbox(operation_id,command,payload,created_at_ms) VALUES(?1,?2,?3,?4)",
                params![record.operation_id, record.command, record.payload, record.created_at_ms],
            )
            .map_err(|_| ())?;
        let sequence: i64 = tx
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sequence),0)+1 FROM delivery_records",
                [],
                |r| r.get(0),
            )
            .map_err(|_| ())?;
        let stored = StoredRecord {
            intent: DeliveryIntent {
                operation_id: record.operation_id,
                command: record.command,
                payload: record.payload,
                created_at_ms: record.created_at_ms,
                scope: ctx.scope,
                ordering_lane: ctx.ordering_lane,
            },
            sequence: sequence as u64,
            claim: None,
            attempt_count: 0,
            next_attempt_at_ms: i64::MIN,
            completed: false,
            terminal: None,
            user_actionable_code: None,
            last_outcome_code: None,
        };
        insert_record(tx.conn, &stored)
    }
}

// --- Delivery side ---

struct DelivTx<'a> {
    conn: &'a Connection,
}

impl DeliveryTx for DelivTx<'_> {
    fn records(&self) -> Vec<StoredRecord> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {DELIVERY_COLS} FROM delivery_records ORDER BY sequence"
            ))
            .unwrap();
        let rows = stmt.query_map([], decode_record).unwrap();
        rows.filter_map(Result::ok).collect()
    }

    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        insert_record(self.conn, &record)
    }

    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        let p = record_params(&record);
        let changed = self
            .conn
            .execute(
                "UPDATE delivery_records SET scope_kind=?2,namespace=?3,generation=?4,scope_lane=?5,\
                 command=?6,payload=?7,created_at_ms=?8,ordering_lane=?9,sequence=?10,\
                 claim_token=?11,claim_worker=?12,claim_expires_at_ms=?13,attempt_count=?14,\
                 next_attempt_at_ms=?15,completed=?16,terminal_code=?17,terminal_exhausted=?18,\
                 user_actionable_code=?19,last_outcome_code=?20 WHERE operation_id=?1",
                params![p.0,p.1,p.2,p.3,p.4,p.5,p.6,p.7,p.8,p.9,p.10,p.11,p.12,p.13,p.14,p.15,p.16,p.17,p.18,p.19],
            )
            .map_err(|_| ())?;
        if changed == 0 {
            return Err(());
        }
        Ok(())
    }

    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()> {
        let (kind, ns, generation_value, lane) = scope_columns(scope);
        self.conn
            .execute(
                "DELETE FROM delivery_records WHERE operation_id=?1 AND scope_kind=?2 \
                 AND IFNULL(namespace,'')=IFNULL(?3,'') AND IFNULL(generation,-1)=IFNULL(?4,-1) \
                 AND IFNULL(scope_lane,'')=IFNULL(?5,'')",
                params![operation_id, kind, ns, generation_value, lane],
            )
            .map_err(|_| ())?;
        Ok(())
    }
}

impl DeliveryStore for SharedSqlStore {
    type Tx = DelivTx<'static>;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let guard = self.conn.lock().map_err(|_| ())?;
        guard.execute_batch("BEGIN IMMEDIATE").map_err(|_| ())?;
        // SAFETY: ctx is used only inside this call while guard lives.
        let mut ctx: DelivTx<'static> = DelivTx {
            conn: unsafe { std::mem::transmute::<&Connection, &'static Connection>(&guard) },
        };
        let out = match f(&mut ctx) {
            Ok(v) => v,
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK");
                return Err(e);
            }
        };
        if self.fail_next.swap(false, Ordering::SeqCst) {
            let _ = guard.execute_batch("ROLLBACK");
            return Err(());
        }
        guard.execute_batch("COMMIT").map_err(|_| ())?;
        Ok(out)
    }
}

// --- Command + facade ---

struct SaveItem {
    id: String,
    value: String,
}

impl Command for SaveItem {
    type Input = ();
    type Tx = CmdTx<'static>;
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
        m.tx().put(&self.id, &self.value);
        m.enqueue_delivery(format!(
            "{{\"id\":\"{}\",\"value\":\"{}\"}}",
            self.id, self.value
        ))
        .map_err(MutationError::Failed)?;
        Ok(())
    }
}

fn run_save(
    store: &SharedSqlStore,
    authority: &ReadinessCoordinator,
    token: &ScopeToken,
    now_ms: i64,
    lane: Option<&str>,
    cmd: &SaveItem,
) -> CommandOutcome {
    let ctx = CommandContext::new(
        now_ms,
        CommandScope::namespace(token.namespace(), token.generation()),
    );
    let _guard = IntentGuard::new(PendingContext {
        scope: record_scope_of(&ctx.scope),
        ordering_lane: lane.map(str::to_string),
    });
    let coordinator = CommandExecutor::new(store).with_scope_authority(authority);
    coordinator.execute(cmd, &(), &ctx)
}

fn record_scope(token: &ScopeToken) -> RecordScope {
    RecordScope::namespace(token.namespace(), token.generation())
}

fn delivery_coord<'a>(
    store: &'a SharedSqlStore,
    authority: &'a ReadinessCoordinator,
) -> DeliveryCoordinator<'a, SharedSqlStore> {
    DeliveryCoordinator::new(store, DeliveryPolicy { max_attempts: 5 })
        .with_scope_authority(authority)
}

fn temp_db(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "app-model-durable-{name}-{}.db",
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

#[test]
fn durable_atomic_commit_preserves_identity_payload_scope_and_lane() {
    let path = temp_db("atomic");
    let store = SharedSqlStore::open(&path);
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };

    let out = run_save(&store, &readiness, &token, 42, Some("notes"), &cmd);
    assert_eq!(
        out,
        CommandOutcome::Committed {
            command: CommandId("save_item"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::Enqueued,
        }
    );
    assert_eq!(store.value("note-1").as_deref(), Some("hello"));
    assert_eq!(store.count("command_outbox"), 1);
    assert_eq!(store.count("delivery_records"), 1);

    let coord = delivery_coord(&store, &readiness);
    let stored = coord
        .inspect(
            &format!("ns:tenant-a:gen:{}:item:note-1", token.generation()),
            &record_scope(&token),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.intent.payload,
        "{\"id\":\"note-1\",\"value\":\"hello\"}"
    );
    assert_eq!(stored.intent.scope, record_scope(&token));
    assert_eq!(stored.intent.ordering_lane.as_deref(), Some("notes"));
    assert_eq!(stored.intent.created_at_ms, 42);
    cleanup(&path);
}

#[test]
fn durable_rollback_leaves_no_domain_receipt_or_delivery_row() {
    let path = temp_db("rollback");
    let store = SharedSqlStore::open(&path);
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };

    store.fail_next_commit();
    let out = run_save(&store, &readiness, &token, 42, None, &cmd);
    assert!(matches!(out, CommandOutcome::Failed(_)), "{out:?}");
    assert_eq!(store.count("kv"), 0);
    assert_eq!(store.count("command_outbox"), 0);
    assert_eq!(store.count("delivery_records"), 0);

    let out = run_save(&store, &readiness, &token, 43, None, &cmd);
    assert!(out.is_committed());
    assert_eq!(store.count("kv"), 1);
    assert_eq!(store.count("delivery_records"), 1);
    cleanup(&path);
}

#[test]
fn durable_duplicate_execution_creates_one_delivery_record() {
    let path = temp_db("dup");
    let store = SharedSqlStore::open(&path);
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };
    assert!(run_save(&store, &readiness, &token, 42, None, &cmd).is_committed());
    let second = run_save(&store, &readiness, &token, 43, None, &cmd);
    assert_eq!(
        second,
        CommandOutcome::Committed {
            command: CommandId("save_item"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::AlreadyApplied,
        }
    );
    assert_eq!(store.count("command_outbox"), 1);
    assert_eq!(store.count("delivery_records"), 1);
    cleanup(&path);
}

#[test]
fn durable_restart_reopen_recovers_and_completes_intent() {
    let path = temp_db("restart");
    let token;
    {
        let store = SharedSqlStore::open(&path);
        let mut readiness = ReadinessCoordinator::new();
        token = readiness.begin_scope("tenant-a").unwrap();
        let cmd = SaveItem {
            id: "note-1".to_string(),
            value: "hello".to_string(),
        };
        assert!(run_save(&store, &readiness, &token, 42, None, &cmd).is_committed());
    } // store + readiness dropped: simulated process restart

    let store = SharedSqlStore::open(&path);
    let mut readiness2 = ReadinessCoordinator::new();
    let token2 = readiness2.begin_scope(token.namespace()).unwrap();
    // New generation: use a fresh delivery scope for claim authority by
    // re-issuing readiness for the same token identity is impossible;
    // instead verify with the allow-all authority that the durable
    // record itself survived with its original scope.
    let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
    let claim = coord
        .claim_next(&record_scope(&token), "w1", 100, 10_000)
        .unwrap()
        .expect("durable intent must survive reopen");
    let out = coord
        .attempt(&claim, 100, |rec| {
            assert_eq!(rec.payload, "{\"id\":\"note-1\",\"value\":\"hello\"}");
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, app_model::delivery::AttemptOutcome::Completed);
    let _ = token2;
    cleanup(&path);
}

#[test]
fn durable_scope_switch_retains_old_record_and_rejects_stale_paths() {
    let path = temp_db("scope");
    let store = SharedSqlStore::open(&path);
    let mut readiness = ReadinessCoordinator::new();
    let old = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };
    assert!(run_save(&store, &readiness, &old, 42, None, &cmd).is_committed());

    let _new = readiness.begin_scope("tenant-b").unwrap();
    let stale = run_save(
        &store,
        &readiness,
        &old,
        43,
        None,
        &SaveItem {
            id: "note-2".to_string(),
            value: "x".to_string(),
        },
    );
    assert_eq!(
        stale,
        CommandOutcome::Rejected(Rejection::precondition(
            CommandId("save_item"),
            "stale_scope"
        ))
    );

    let coord = delivery_coord(&store, &readiness);
    assert!(
        coord
            .claim_next(&record_scope(&old), "w1", 100, 1000)
            .is_err()
    );
    assert_eq!(
        store.count("delivery_records"),
        1,
        "retained paused, not deleted"
    );
    cleanup(&path);
}

#[test]
fn durable_ordering_lane_gates_claims() {
    let path = temp_db("lane");
    let store = SharedSqlStore::open(&path);
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    for (id, value) in [("a", "1"), ("b", "2")] {
        let cmd = SaveItem {
            id: id.to_string(),
            value: value.to_string(),
        };
        assert!(run_save(&store, &readiness, &token, 1, Some("lane"), &cmd).is_committed());
    }
    let coord = delivery_coord(&store, &readiness);
    let scope = record_scope(&token);
    let first = coord.claim_next(&scope, "w1", 10, 10_000).unwrap().unwrap();
    assert!(first.operation_id.ends_with("item:a"));
    assert!(
        coord
            .claim_next(&scope, "w2", 10, 10_000)
            .unwrap()
            .is_none()
    );
    coord
        .attempt(&first, 10, |_| TransportOutcome::Applied)
        .unwrap();
    let second = coord.claim_next(&scope, "w2", 20, 10_000).unwrap().unwrap();
    assert!(second.operation_id.ends_with("item:b"));
    cleanup(&path);
}

#[test]
fn intent_context_guard_restores_on_panic_and_nesting() {
    INTENT_CONTEXT.with(|c| *c.borrow_mut() = None);
    let outer = PendingContext {
        scope: RecordScope::namespace("outer", 1),
        ordering_lane: None,
    };
    let result = std::panic::catch_unwind(|| {
        let _outer_guard = IntentGuard::new(outer.clone());
        let inner_result = std::panic::catch_unwind(|| {
            let _inner_guard = IntentGuard::new(PendingContext {
                scope: RecordScope::namespace("inner", 2),
                ordering_lane: None,
            });
            panic!("simulated unwind");
        });
        assert!(inner_result.is_err());
        let restored = INTENT_CONTEXT.with(|c| c.borrow().clone());
        assert_eq!(restored.unwrap().scope, RecordScope::namespace("outer", 1));
        panic!("outer unwind");
    });
    assert!(result.is_err());
    let after = INTENT_CONTEXT.with(|c| c.borrow().clone());
    assert!(
        after.is_none(),
        "guard must restore previous (None) on unwind"
    );
}

#[test]
fn two_connections_same_file_exactly_one_claim_wins() {
    let path = temp_db("race");
    let scope = RecordScope::namespace("tenant-a", 1);
    {
        let store_a = std::sync::Arc::new(SharedSqlStore::open(&path));
        let coord = DeliveryCoordinator::new(&*store_a, DeliveryPolicy { max_attempts: 5 });
        coord
            .enqueue(DeliveryIntent {
                operation_id: "op-race".to_string(),
                command: "save".to_string(),
                payload: "payload".to_string(),
                created_at_ms: 1,
                scope: scope.clone(),
                ordering_lane: None,
            })
            .unwrap();
    }

    let results: Vec<Option<String>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in ["w1", "w2"] {
            let path_clone = path.clone();
            let scope_clone = scope.clone();
            handles.push(s.spawn(move || {
                let store = SharedSqlStore::open(&path_clone);
                let coord = DeliveryCoordinator::new(&store, DeliveryPolicy { max_attempts: 5 });
                coord
                    .claim_next(&scope_clone, worker, 10, 10_000)
                    .unwrap()
                    .map(|c| c.claim_token)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let winners = results.iter().filter(|r| r.is_some()).count();
    assert_eq!(
        winners, 1,
        "exactly one cross-connection claim may win: {results:?}"
    );
    cleanup(&path);
}
