//! Shared-store Command → Delivery composition proof.
//!
//! This is a host/store-boundary adapter living in tests: one durable
//! `Db` backs both `CommandRuntime` and `DeliveryStore`. The mapping
//! from a command's outbox record to a delivery intent happens inside
//! the command transaction (`tx_put_outbox`), using a thread-local
//! intent context set by the composition facade — never by parsing the
//! operation-id text and never via a copy between stores.

use app_model::command::{
    Command, CommandContext, CommandExecutor, CommandId, CommandOutcome, CommandRuntime,
    CommandScope, DeliveryState, LocalCommit, Mutation, MutationError, OutboxRecord, Rejection,
};
use app_model::delivery::{
    DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore, DeliveryTx, RecordScope,
    StoredRecord, TransportOutcome,
};
use app_model::readiness::{ReadinessCoordinator, ScopeToken};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Values,
}

#[derive(Clone, Default)]
struct Db {
    values: BTreeMap<String, String>,
    command_outbox: Vec<OutboxRecord>,
    delivery: Vec<StoredRecord>,
    applied: BTreeSet<String>,
}

struct SharedStore {
    db: Mutex<Db>,
    fail_next_commit: AtomicBool,
}

impl SharedStore {
    fn new() -> Self {
        Self {
            db: Mutex::new(Db::default()),
            fail_next_commit: AtomicBool::new(false),
        }
    }
    fn fail_next_commit(&self) {
        self.fail_next_commit.store(true, Ordering::SeqCst);
    }
    fn snapshot(&self) -> Db {
        self.db.lock().unwrap().clone()
    }
}

#[derive(Clone)]
struct PendingContext {
    scope: RecordScope,
    ordering_lane: Option<String>,
}

thread_local! {
    static INTENT_CONTEXT: RefCell<Option<PendingContext>> = const { RefCell::new(None) };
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

// --- Command-side transaction view ---

struct CmdTx {
    staged: Db,
}

impl CmdTx {
    fn put(&mut self, key: &str, value: &str) {
        self.staged
            .values
            .insert(key.to_string(), value.to_string());
    }
    fn get(&self, key: &str) -> Option<String> {
        self.staged.values.get(key).cloned()
    }
    fn has_op(&self, op: &str) -> bool {
        self.staged.applied.contains(op)
            || self
                .staged
                .command_outbox
                .iter()
                .any(|r| r.operation_id == op)
            || self
                .staged
                .delivery
                .iter()
                .any(|r| r.intent.operation_id == op)
    }
}

impl CommandRuntime for SharedStore {
    type Tx = CmdTx;
    type Key = Key;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        let db = self.db.lock().map_err(|_| ())?;
        Ok(db.applied.contains(operation_id)
            || db
                .command_outbox
                .iter()
                .any(|r| r.operation_id == operation_id)
            || db
                .delivery
                .iter()
                .any(|r| r.intent.operation_id == operation_id))
    }

    fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut guard = self.db.lock().map_err(|_| ())?;
        let mut tx = CmdTx {
            staged: guard.clone(),
        };
        let out = f(&mut tx)?;
        if self.fail_next_commit.swap(false, Ordering::SeqCst) {
            return Err(());
        }
        *guard = tx.staged;
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.has_op(operation_id))
    }

    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.staged.applied.insert(operation_id.to_string());
        Ok(())
    }

    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        let ctx = INTENT_CONTEXT.with(|c| c.borrow().clone()).ok_or(())?;
        tx.staged.command_outbox.push(record.clone());
        let sequence = tx
            .staged
            .delivery
            .iter()
            .map(|r| r.sequence)
            .max()
            .unwrap_or(0)
            + 1;
        tx.staged.delivery.push(StoredRecord {
            intent: DeliveryIntent {
                operation_id: record.operation_id,
                command: record.command,
                payload: record.payload,
                created_at_ms: record.created_at_ms,
                scope: ctx.scope,
                ordering_lane: ctx.ordering_lane,
                started_reclaim: Default::default(),
            },
            sequence,
            claim: None,
            attempt_count: 0,
            next_attempt_at_ms: i64::MIN,
            completed: false,
            terminal: None,
            user_actionable_code: None,
            last_outcome_code: None,
            certainty: app_model::delivery::ExternalCertainty::NotStarted,
            last_claim_worker: None,
            uncertain_since_ms: None,
            last_reconcile_evidence_ref: None,
        });
        Ok(())
    }
}

// --- Delivery-side transaction view over the same Db ---

struct DelivTx {
    staged: Db,
}

impl DeliveryTx for DelivTx {
    fn records(&self) -> Vec<StoredRecord> {
        self.staged.delivery.clone()
    }
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()> {
        if self.staged.delivery.iter().any(|r| {
            r.intent.operation_id == record.intent.operation_id
                && r.intent.scope == record.intent.scope
        }) {
            return Err(());
        }
        self.staged.delivery.push(record);
        Ok(())
    }
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()> {
        let slot = self
            .staged
            .delivery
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
            .delivery
            .retain(|r| !(r.intent.operation_id == operation_id && &r.intent.scope == scope));
        Ok(())
    }
}

impl DeliveryStore for SharedStore {
    type Tx = DelivTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut guard = self.db.lock().map_err(|_| ())?;
        let mut tx = DelivTx {
            staged: guard.clone(),
        };
        let out = f(&mut tx)?;
        if self.fail_next_commit.swap(false, Ordering::SeqCst) {
            return Err(());
        }
        *guard = tx.staged;
        Ok(out)
    }
}

// --- Composition facade + a concrete command ---

struct SaveItem {
    id: String,
    value: String,
}

impl Command for SaveItem {
    type Input = ();
    type Tx = CmdTx;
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
        let _ = m.tx().get(&self.id);
        m.enqueue_delivery(format!(
            "{{\"id\":\"{}\",\"value\":\"{}\"}}",
            self.id, self.value
        ))
        .map_err(MutationError::Failed)?;
        Ok(())
    }
}

fn run_save(
    store: &SharedStore,
    authority: &ReadinessCoordinator,
    scope_token: &ScopeToken,
    now_ms: i64,
    lane: Option<&str>,
    cmd: &SaveItem,
) -> CommandOutcome {
    let ctx = CommandContext::new(
        now_ms,
        CommandScope::namespace(scope_token.namespace(), scope_token.generation()),
    );
    let previous = INTENT_CONTEXT.with(|c| {
        c.borrow_mut().replace(PendingContext {
            scope: record_scope_of(&ctx.scope),
            ordering_lane: lane.map(str::to_string),
        })
    });
    let coordinator = CommandExecutor::new(store).with_scope_authority(authority);
    let out = coordinator.execute(cmd, &(), &ctx);
    INTENT_CONTEXT.with(|c| *c.borrow_mut() = previous);
    out
}

fn delivery_coord<'a>(
    store: &'a SharedStore,
    authority: &'a ReadinessCoordinator,
) -> DeliveryCoordinator<'a, SharedStore> {
    DeliveryCoordinator::new(store, DeliveryPolicy { max_attempts: 5 })
        .with_scope_authority(authority)
}

fn record_scope(token: &ScopeToken) -> RecordScope {
    RecordScope::namespace(token.namespace(), token.generation())
}

#[test]
fn command_commit_atomically_creates_delivery_intent_with_same_identity_and_payload() {
    let store = SharedStore::new();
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

    let db = store.snapshot();
    assert_eq!(db.values.get("note-1").map(String::as_str), Some("hello"));
    assert_eq!(db.command_outbox.len(), 1);
    assert_eq!(db.delivery.len(), 1);

    let command_record = &db.command_outbox[0];
    let delivery = &db.delivery[0];
    // Identity and payload preserved exactly; scope/lane are structured.
    assert_eq!(delivery.intent.operation_id, command_record.operation_id);
    assert_eq!(
        delivery.intent.operation_id,
        format!("ns:tenant-a:gen:{}:item:note-1", token.generation())
    );
    assert_eq!(delivery.intent.payload, command_record.payload);
    assert_eq!(
        delivery.intent.payload,
        "{\"id\":\"note-1\",\"value\":\"hello\"}"
    );
    assert_eq!(delivery.intent.command, "save_item");
    assert_eq!(delivery.intent.created_at_ms, 42);
    assert_eq!(delivery.intent.scope, record_scope(&token));
    assert_eq!(delivery.intent.ordering_lane.as_deref(), Some("notes"));
}

#[test]
fn transaction_failure_rolls_back_domain_receipt_and_delivery_together() {
    let store = SharedStore::new();
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };

    store.fail_next_commit();
    let out = run_save(&store, &readiness, &token, 42, None, &cmd);
    assert!(matches!(out, CommandOutcome::Failed(_)), "{out:?}");

    let db = store.snapshot();
    assert!(db.values.is_empty());
    assert!(db.command_outbox.is_empty());
    assert!(db.delivery.is_empty());
    assert!(db.applied.is_empty());

    // Retry after the injected failure commits all three together.
    let out = run_save(&store, &readiness, &token, 43, None, &cmd);
    assert!(out.is_committed());
    let db = store.snapshot();
    assert_eq!(db.values.len(), 1);
    assert_eq!(db.command_outbox.len(), 1);
    assert_eq!(db.delivery.len(), 1);
}

#[test]
fn duplicate_execution_creates_one_delivery_record() {
    let store = SharedStore::new();
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };

    let first = run_save(&store, &readiness, &token, 42, None, &cmd);
    let second = run_save(&store, &readiness, &token, 43, None, &cmd);
    assert!(matches!(
        first,
        CommandOutcome::Committed {
            delivery: DeliveryState::Enqueued,
            ..
        }
    ));
    assert_eq!(
        second,
        CommandOutcome::Committed {
            command: CommandId("save_item"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::AlreadyApplied,
        }
    );

    let db = store.snapshot();
    assert_eq!(db.command_outbox.len(), 1);
    assert_eq!(db.delivery.len(), 1);
}

#[test]
fn restart_recovers_delivery_intent_and_completes_it() {
    let store = SharedStore::new();
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };
    assert!(run_save(&store, &readiness, &token, 42, None, &cmd).is_committed());

    // Simulate restart: fresh coordinators over the same durable store.
    let coord = delivery_coord(&store, &readiness);
    let claim = coord
        .claim_next(&record_scope(&token), "w1", 100, 10_000)
        .unwrap()
        .expect("intent must survive coordinator restart");
    let out = coord
        .attempt(&claim, 100, |rec| {
            assert_eq!(rec.payload, "{\"id\":\"note-1\",\"value\":\"hello\"}");
            TransportOutcome::Applied
        })
        .unwrap();
    assert_eq!(out, app_model::delivery::AttemptOutcome::Completed);
    let stored = coord
        .inspect(&claim.operation_id, &record_scope(&token))
        .unwrap()
        .value
        .unwrap();
    assert!(stored.completed);
}

#[test]
fn scope_switch_retains_old_delivery_and_rejects_stale_command_and_claim() {
    let store = SharedStore::new();
    let mut readiness = ReadinessCoordinator::new();
    let old_token = readiness.begin_scope("tenant-a").unwrap();
    let cmd = SaveItem {
        id: "note-1".to_string(),
        value: "hello".to_string(),
    };
    assert!(run_save(&store, &readiness, &old_token, 42, None, &cmd).is_committed());

    let new_token = readiness.begin_scope("tenant-b").unwrap();

    // Stale command rejected before mutation/enqueue.
    let stale = run_save(
        &store,
        &readiness,
        &old_token,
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
    // Old-scope claim refused; record retained paused, not deleted/rescoped.
    assert!(
        coord
            .claim_next(&record_scope(&old_token), "w1", 100, 1000)
            .is_err()
    );
    assert!(
        coord
            .inspect("ns:tenant-a:gen:1:item:note-1", &record_scope(&old_token))
            .unwrap()
            .value
            .is_some()
    );
    // New scope sees none of the old scope's intents.
    assert!(
        coord
            .claim_next(&record_scope(&new_token), "w1", 100, 1000)
            .unwrap()
            .is_none()
    );
    let db = store.snapshot();
    assert_eq!(db.delivery.len(), 1);
    assert_eq!(db.delivery[0].intent.scope, record_scope(&old_token));
}

#[test]
fn ordering_lane_from_command_time_gates_delivery_claims() {
    let store = SharedStore::new();
    let mut readiness = ReadinessCoordinator::new();
    let token = readiness.begin_scope("tenant-a").unwrap();

    let a = SaveItem {
        id: "a".to_string(),
        value: "1".to_string(),
    };
    let b = SaveItem {
        id: "b".to_string(),
        value: "2".to_string(),
    };
    assert!(run_save(&store, &readiness, &token, 1, Some("lane"), &a).is_committed());
    assert!(run_save(&store, &readiness, &token, 2, Some("lane"), &b).is_committed());

    let coord = delivery_coord(&store, &readiness);
    let scope = record_scope(&token);
    let first = coord.claim_next(&scope, "w1", 10, 10_000).unwrap().unwrap();
    assert!(
        first.operation_id.ends_with("item:a"),
        "{}",
        first.operation_id
    );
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
    assert!(
        second.operation_id.ends_with("item:b"),
        "{}",
        second.operation_id
    );
}
