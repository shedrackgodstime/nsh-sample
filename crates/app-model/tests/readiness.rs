use app_model::command::{
    Command, CommandContext, CommandExecutor, CommandId, CommandOutcome, CommandRuntime,
    CommandScope, Mutation, MutationError, OutboxRecord, Rejection,
};
use app_model::readiness::{DataAvailability, ReadinessCoordinator, ReadinessPhase};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
struct Store {
    data: RefCell<HashMap<String, String>>,
    outbox: RefCell<HashMap<String, OutboxRecord>>,
    applied: RefCell<BTreeSet<String>>,
}

struct Tx {
    staged: HashMap<String, String>,
    staged_outbox: Option<OutboxRecord>,
    staged_applied: Option<String>,
}

impl Tx {
    fn put(&mut self, key: &str, value: String) {
        self.staged.insert(key.to_string(), value);
    }
}

impl CommandRuntime for Store {
    type Tx = Tx;
    type Key = &'static str;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        Ok(self.applied.borrow().contains(operation_id)
            || self.outbox.borrow().contains_key(operation_id))
    }

    fn transact<T, F>(&self, _keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        let mut tx = Tx {
            staged: HashMap::new(),
            staged_outbox: None,
            staged_applied: None,
        };
        let out = f(&mut tx)?;
        // Atomic-ish apply for this isolated test adapter.
        self.data.borrow_mut().extend(tx.staged);
        if let Some(record) = tx.staged_outbox {
            self.outbox
                .borrow_mut()
                .insert(record.operation_id.clone(), record);
        }
        if let Some(id) = tx.staged_applied {
            self.applied.borrow_mut().insert(id);
        }
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.staged_applied.as_deref() == Some(operation_id)
            || tx
                .staged_outbox
                .as_ref()
                .is_some_and(|record| record.operation_id == operation_id))
    }

    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.staged_applied = Some(operation_id.to_string());
        Ok(())
    }

    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        tx.staged_outbox = Some(record);
        Ok(())
    }
}

struct Save;
impl Command for Save {
    type Input = String;
    type Tx = Tx;
    type Key = &'static str;

    fn id(&self) -> CommandId {
        CommandId("save")
    }
    fn operation_id(&self, input: &String) -> String {
        format!("save:{input}")
    }
    fn validate(&self, input: &String) -> Result<(), Rejection> {
        if input.is_empty() {
            return Err(Rejection::actionable(self.id(), "empty"));
        }
        Ok(())
    }
    fn keys(&self, _: &String) -> Vec<Self::Key> {
        vec!["values"]
    }
    fn mutate(&self, input: &String, m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
        m.tx().put("value", input.clone());
        Ok(())
    }
}

#[test]
fn coordinator_authority_rejects_command_after_scope_switch() {
    let store = Store::default();
    let mut readiness = ReadinessCoordinator::new();

    let old_scope = readiness.begin_scope("tenant-a").unwrap();
    assert!(readiness.baseline_loaded(&old_scope, DataAvailability::KnownPresent));

    {
        let exec = CommandExecutor::new(&store).with_scope_authority(&readiness);
        let ctx = CommandContext::new(
            1,
            CommandScope::namespace(old_scope.namespace(), old_scope.generation()),
        );
        let out = exec.execute(&Save, &"before".to_string(), &ctx);
        assert_eq!(
            out,
            CommandOutcome::Committed {
                command: CommandId("save"),
                commit: app_model::command::LocalCommit::Committed,
                delivery: app_model::command::DeliveryState::NotNeeded,
            }
        );
    }

    let new_scope = readiness.begin_scope("tenant-b").unwrap();

    // A late success for the old scope must not resurrect it.
    assert!(!readiness.reconcile_succeeded(&old_scope, DataAvailability::KnownPresent));
    assert_eq!(readiness.snapshot().phase, ReadinessPhase::Starting);
    assert_eq!(readiness.current_scope(), Some(&new_scope));

    let exec = CommandExecutor::new(&store).with_scope_authority(&readiness);
    let stale_ctx = CommandContext::new(
        2,
        CommandScope::namespace(old_scope.namespace(), old_scope.generation()),
    );
    let stale = exec.execute(&Save, &"after".to_string(), &stale_ctx);
    assert_eq!(
        stale,
        CommandOutcome::Rejected(Rejection::precondition(CommandId("save"), "stale_scope"))
    );

    let fresh_ctx = CommandContext::new(
        3,
        CommandScope::namespace(new_scope.namespace(), new_scope.generation()),
    );
    let fresh = exec.execute(&Save, &"after".to_string(), &fresh_ctx);
    assert!(fresh.is_committed());
    assert_eq!(
        store.data.borrow().get("value").map(String::as_str),
        Some("after")
    );
}

#[test]
fn background_command_does_not_need_readiness_scope() {
    let store = Store::default();
    let readiness = ReadinessCoordinator::new();
    let exec = CommandExecutor::new(&store).with_scope_authority(&readiness);
    let out = exec.execute(
        &Save,
        &"bg".to_string(),
        &CommandContext::new(1, CommandScope::background("maintenance")),
    );
    assert!(out.is_committed());
}
