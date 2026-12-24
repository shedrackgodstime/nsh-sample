use app_model::command::{
    AllowAllScopeAuthority, Command, CommandContext, CommandExecutor, CommandId, CommandOutcome,
    CommandRuntime, CommandScope, DeliveryState, LocalCommit, Mutation, MutationError,
    OutboxRecord, Rejection, ScopeAuthority,
};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
struct JournalStore {
    committed: RefCell<HashMap<String, String>>,
    outbox: RefCell<HashMap<String, OutboxRecord>>,
    applied: RefCell<BTreeSet<String>>,
    fail_commit: RefCell<bool>,
}

impl JournalStore {
    fn value(&self, k: &str) -> Option<String> {
        self.committed.borrow().get(k).cloned()
    }
    fn outbox_len(&self) -> usize {
        self.outbox.borrow().len()
    }
    fn has_applied(&self, id: &str) -> bool {
        self.applied.borrow().contains(id)
    }
    fn fail_commit(&self, v: bool) {
        *self.fail_commit.borrow_mut() = v;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cap {
    Counter,
    Audit,
}

struct JournalTx {
    base: HashMap<String, String>,
    staged: HashMap<String, String>,
    allowed: BTreeSet<Cap>,
    staged_outbox: Option<OutboxRecord>,
    staged_applied: Option<String>,
}

impl JournalTx {
    fn read(&self, k: &str) -> Option<String> {
        self.staged
            .get(k)
            .cloned()
            .or_else(|| self.base.get(k).cloned())
    }
    fn write(&mut self, cap: Cap, k: &str, v: String) -> Result<(), ()> {
        if !self.allowed.contains(&cap) {
            return Err(());
        }
        self.staged.insert(k.to_string(), v);
        Ok(())
    }
}

impl CommandRuntime for JournalStore {
    type Tx = JournalTx;
    type Key = Cap;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        Ok(self.applied.borrow().contains(operation_id)
            || self.outbox.borrow().contains_key(operation_id))
    }

    fn transact<T, F>(&self, keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = JournalTx {
            base: self.committed.borrow().clone(),
            staged: HashMap::new(),
            allowed: keys.iter().copied().collect(),
            staged_outbox: None,
            staged_applied: None,
        };
        let out = f(&mut tx)?;
        if *self.fail_commit.borrow() {
            return Err(());
        }
        // atomic apply
        let mut committed = self.committed.borrow_mut();
        for (k, v) in tx.staged {
            committed.insert(k, v);
        }
        if let Some(rec) = tx.staged_outbox {
            if self.outbox.borrow().contains_key(&rec.operation_id)
                || self.applied.borrow().contains(&rec.operation_id)
            {
                return Err(());
            }
            self.outbox
                .borrow_mut()
                .insert(rec.operation_id.clone(), rec);
        }
        if let Some(id) = tx.staged_applied {
            if self.applied.borrow().contains(&id) || self.outbox.borrow().contains_key(&id) {
                return Err(());
            }
            self.applied.borrow_mut().insert(id);
        }
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.staged_applied.as_deref() == Some(operation_id)
            || tx
                .staged_outbox
                .as_ref()
                .is_some_and(|r| r.operation_id == operation_id)
            || tx.base.contains_key(&format!("__applied__:{operation_id}")))
    }
    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.staged_applied = Some(operation_id.to_string());
        tx.staged
            .insert(format!("__applied__:{operation_id}"), "1".into());
        Ok(())
    }
    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        tx.staged_outbox = Some(record);
        Ok(())
    }
}

struct Increment;
impl Command for Increment {
    type Input = i32;
    type Tx = JournalTx;
    type Key = Cap;
    fn id(&self) -> CommandId {
        CommandId("increment")
    }
    fn operation_id(&self, input: &i32) -> String {
        format!("inc:{input}")
    }
    fn validate(&self, input: &i32) -> Result<(), Rejection> {
        if *input < 0 {
            return Err(Rejection::actionable(self.id(), "negative"));
        }
        Ok(())
    }
    fn keys(&self, _: &i32) -> Vec<Self::Key> {
        vec![Cap::Counter]
    }
    fn mutate(&self, input: &i32, m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
        let cur: i32 = m
            .tx()
            .read("count")
            .unwrap_or_else(|| "0".into())
            .parse()
            .unwrap_or(0);
        m.tx()
            .write(Cap::Counter, "count", (cur + *input).to_string())
            .map_err(|_| MutationError::internal(self.id(), "denied"))?;
        m.enqueue_delivery(format!("{{\"delta\":{input}}}"))
            .map_err(MutationError::Failed)?;
        Ok(())
    }
}

fn ctx() -> CommandContext {
    CommandContext::new(10, CommandScope::namespace("tenant-a", 7))
}

#[test]
fn second_adapter_atomic_commit_and_idempotency() {
    let rt = JournalStore::default();
    let exec = CommandExecutor::new(&rt);
    let a = exec.execute(&Increment, &2, &ctx());
    let b = exec.execute(&Increment, &2, &ctx());
    assert!(matches!(
        a,
        CommandOutcome::Committed {
            delivery: DeliveryState::Enqueued,
            ..
        }
    ));
    assert!(matches!(
        b,
        CommandOutcome::Committed {
            delivery: DeliveryState::AlreadyApplied,
            ..
        }
    ));
    assert_eq!(rt.value("count").as_deref(), Some("2"));
    assert_eq!(rt.outbox_len(), 1);
}

#[test]
fn second_adapter_rollback_on_commit_failure() {
    let rt = JournalStore::default();
    rt.fail_commit(true);
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&Increment, &2, &ctx());
    assert!(matches!(out, CommandOutcome::Failed(_)));
    assert_eq!(rt.value("count"), None);
    assert_eq!(rt.outbox_len(), 0);
}

#[test]
fn second_adapter_stale_scope_rejected() {
    struct Auth;
    impl ScopeAuthority for Auth {
        fn is_active_generation(&self, _namespace: &str, generation: u64) -> bool {
            generation == 8
        }
    }
    let rt = JournalStore::default();
    let exec = CommandExecutor::new(&rt).with_scope_authority(&Auth);
    let out = exec.execute(&Increment, &1, &ctx());
    assert!(matches!(out, CommandOutcome::Rejected(_)));
    assert_eq!(rt.value("count"), None);
}

#[test]
fn second_adapter_capability_enforced() {
    struct Bad;
    impl Command for Bad {
        type Input = ();
        type Tx = JournalTx;
        type Key = Cap;
        fn id(&self) -> CommandId {
            CommandId("bad")
        }
        fn operation_id(&self, _: &()) -> String {
            "bad:1".into()
        }
        fn validate(&self, _: &()) -> Result<(), Rejection> {
            Ok(())
        }
        fn keys(&self, _: &()) -> Vec<Self::Key> {
            vec![Cap::Counter]
        }
        fn mutate(&self, _: &(), m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
            m.tx()
                .write(Cap::Audit, "audit", "x".into())
                .map_err(|_| MutationError::internal(self.id(), "denied"))?;
            Ok(())
        }
    }
    let rt = JournalStore::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&Bad, &(), &ctx());
    assert!(matches!(out, CommandOutcome::Failed(_)));
    assert_eq!(rt.value("audit"), None);
}

#[test]
fn second_adapter_data_dependent_rejection_rolls_back() {
    struct NeedsAudit;
    impl Command for NeedsAudit {
        type Input = ();
        type Tx = JournalTx;
        type Key = Cap;
        fn id(&self) -> CommandId {
            CommandId("needs_audit")
        }
        fn operation_id(&self, _: &()) -> String {
            "needs:1".into()
        }
        fn validate(&self, _: &()) -> Result<(), Rejection> {
            Ok(())
        }
        fn keys(&self, _: &()) -> Vec<Self::Key> {
            vec![Cap::Counter]
        }
        fn mutate(&self, _: &(), m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
            m.tx()
                .write(Cap::Counter, "count", "1".into())
                .map_err(|_| MutationError::internal(self.id(), "denied"))?;
            if m.tx().read("audit").is_none() {
                return Err(MutationError::precondition(self.id(), "missing_audit"));
            }
            Ok(())
        }
    }
    let rt = JournalStore::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&NeedsAudit, &(), &ctx());
    assert!(matches!(out, CommandOutcome::Rejected(_)));
    assert_eq!(rt.value("count"), None);
}
