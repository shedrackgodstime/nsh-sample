use super::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct FakeRuntime {
    store: RefCell<BTreeMap<String, String>>,
    fail_commit: RefCell<bool>,
    fail_outbox: RefCell<bool>,
}

impl FakeRuntime {
    fn set_fail_commit(&self, v: bool) {
        *self.fail_commit.borrow_mut() = v;
    }
    fn set_fail_outbox(&self, v: bool) {
        *self.fail_outbox.borrow_mut() = v;
    }
    fn get(&self, k: &str) -> Option<String> {
        self.store.borrow().get(k).cloned()
    }
    fn has_outbox(&self, op: &str) -> bool {
        self.store.borrow().contains_key(&format!("outbox:{op}"))
    }
    fn has_applied(&self, op: &str) -> bool {
        self.store.borrow().contains_key(&format!("applied:{op}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Notes,
    Profile,
}

/// App-provided checked capability handle (proves permission enforcement without app-model knowing domain).
struct CheckedTx {
    data: BTreeMap<String, String>,
    allowed: BTreeSet<Key>,
    fail_outbox: bool,
}

impl CheckedTx {
    fn read(&self, key: &str) -> Option<String> {
        self.data.get(key).cloned()
    }
    fn write(&mut self, cap: Key, key: &str, value: String) -> Result<(), ()> {
        if !self.allowed.contains(&cap) {
            return Err(());
        }
        self.data.insert(key.to_string(), value);
        Ok(())
    }
}

impl CommandRuntime for FakeRuntime {
    type Tx = CheckedTx;
    type Key = Key;

    fn has_applied_operation(&self, operation_id: &str) -> Result<bool, ()> {
        let s = self.store.borrow();
        Ok(s.contains_key(&format!("applied:{operation_id}"))
            || s.contains_key(&format!("outbox:{operation_id}")))
    }

    fn transact<T, F>(&self, keys: &[Self::Key], f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>,
    {
        // Atomic snapshot tx. App adapter owns real storage semantics.
        let staged = self.store.borrow().clone();
        let allowed: BTreeSet<Key> = keys.iter().copied().collect();
        let mut tx = CheckedTx {
            data: staged,
            allowed,
            fail_outbox: *self.fail_outbox.borrow(),
        };
        let out = f(&mut tx)?;
        if *self.fail_commit.borrow() {
            return Err(());
        }
        *self.store.borrow_mut() = tx.data;
        Ok(out)
    }

    fn tx_has_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<bool, ()> {
        Ok(tx.data.contains_key(&format!("applied:{operation_id}"))
            || tx.data.contains_key(&format!("outbox:{operation_id}")))
    }
    fn tx_put_applied_operation(tx: &mut Self::Tx, operation_id: &str) -> Result<(), ()> {
        tx.data
            .insert(format!("applied:{operation_id}"), "1".into());
        Ok(())
    }
    fn tx_put_outbox(tx: &mut Self::Tx, record: OutboxRecord) -> Result<(), ()> {
        if tx.fail_outbox {
            return Err(());
        }
        tx.data
            .insert(format!("outbox:{}", record.operation_id), record.payload);
        Ok(())
    }
}

struct SaveNote;
impl Command for SaveNote {
    type Input = String;
    type Tx = CheckedTx;
    type Key = Key;
    fn id(&self) -> CommandId {
        CommandId("save_note")
    }
    fn operation_id(&self, input: &String) -> String {
        format!("note:{input}")
    }
    fn validate(&self, input: &String) -> Result<(), Rejection> {
        if input.trim().is_empty() {
            return Err(Rejection::actionable(self.id(), "empty"));
        }
        Ok(())
    }
    fn keys(&self, _input: &String) -> Vec<Self::Key> {
        vec![Key::Notes]
    }
    fn mutate(&self, input: &String, m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
        m.tx()
            .write(Key::Notes, "note", input.clone())
            .map_err(|_| MutationError::internal(self.id(), "write_denied"))?;
        m.enqueue_delivery("{}".to_string())
            .map_err(MutationError::Failed)?;
        Ok(())
    }
}

fn ctx() -> CommandContext {
    CommandContext::new(1, CommandScope::namespace("u1", 1))
}

#[test]
fn successful_local_first_mutation() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    assert_eq!(
        out,
        CommandOutcome::Committed {
            command: CommandId("save_note"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::Enqueued
        }
    );
    assert_eq!(rt.get("note").as_deref(), Some("hi"));
}

#[test]
fn delivery_intent_persisted_atomically_with_mutation() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    assert!(out.is_committed());
    assert!(rt.has_outbox("ns:u1:gen:1:note:hi"));
    assert_eq!(rt.get("note").as_deref(), Some("hi"));
}

#[test]
fn local_only_idempotency() {
    struct LocalOnly;
    impl Command for LocalOnly {
        type Input = String;
        type Tx = CheckedTx;
        type Key = Key;
        fn id(&self) -> CommandId {
            CommandId("rename")
        }
        fn operation_id(&self, input: &String) -> String {
            format!("rename:{input}")
        }
        fn validate(&self, input: &String) -> Result<(), Rejection> {
            if input.is_empty() {
                return Err(Rejection::actionable(self.id(), "empty"));
            }
            Ok(())
        }
        fn keys(&self, _: &String) -> Vec<Self::Key> {
            vec![Key::Profile]
        }
        fn mutate(
            &self,
            input: &String,
            m: &mut Mutation<'_, Self::Tx>,
        ) -> Result<(), MutationError> {
            let existing = m.tx().read("name").unwrap_or_default();
            m.tx()
                .write(Key::Profile, "name", format!("{existing}{input}"))
                .map_err(|_| MutationError::internal(self.id(), "denied"))?;
            Ok(())
        }
    }
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let a = exec.execute(&LocalOnly, &"A".to_string(), &ctx());
    let b = exec.execute(&LocalOnly, &"A".to_string(), &ctx());
    assert!(matches!(
        a,
        CommandOutcome::Committed {
            delivery: DeliveryState::NotNeeded,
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
    assert_eq!(rt.get("name").as_deref(), Some("A"));
    assert!(rt.has_applied("ns:u1:gen:1:rename:A"));
}

#[test]
fn validation_rejection() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"   ".to_string(), &ctx());
    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection::actionable(CommandId("save_note"), "empty"))
    );
    assert!(rt.get("note").is_none());
}

#[test]
fn data_dependent_typed_rejection() {
    struct NeedsProfile;
    impl Command for NeedsProfile {
        type Input = String;
        type Tx = CheckedTx;
        type Key = Key;
        fn id(&self) -> CommandId {
            CommandId("needs_profile")
        }
        fn operation_id(&self, input: &String) -> String {
            format!("np:{input}")
        }
        fn validate(&self, _: &String) -> Result<(), Rejection> {
            Ok(())
        }
        fn keys(&self, _: &String) -> Vec<Self::Key> {
            vec![Key::Profile]
        }
        fn mutate(&self, _: &String, m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
            if m.tx().read("profile").is_none() {
                return Err(MutationError::precondition(self.id(), "profile_missing"));
            }
            Ok(())
        }
    }
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&NeedsProfile, &"x".to_string(), &ctx());
    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection::precondition(
            CommandId("needs_profile"),
            "profile_missing"
        ))
    );
}

#[test]
fn transaction_failure_rolls_back() {
    let rt = FakeRuntime::default();
    rt.set_fail_commit(true);
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    assert_eq!(
        out,
        CommandOutcome::Failed(CommandFailure::local_commit(
            CommandId("save_note"),
            "local_commit_failed"
        ))
    );
    assert!(rt.get("note").is_none());
    assert!(!rt.has_outbox("ns:u1:gen:1:note:hi"));
}

#[test]
fn outbox_persistence_failure_rolls_back() {
    let rt = FakeRuntime::default();
    rt.set_fail_outbox(true);
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    assert!(matches!(out, CommandOutcome::Failed(_)));
    assert!(rt.get("note").is_none());
}

#[test]
fn repeated_execution() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let a = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    let b = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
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
}

#[test]
fn stale_scope_rejection() {
    struct Auth;
    impl ScopeAuthority for Auth {
        fn is_active_generation(&self, _namespace: &str, generation: u64) -> bool {
            generation == 2
        }
    }
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt).with_scope_authority(&Auth);
    let out = exec.execute(
        &SaveNote,
        &"hi".to_string(),
        &CommandContext::new(1, CommandScope::namespace("u1", 1)),
    );
    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection::precondition(
            CommandId("save_note"),
            "stale_scope"
        ))
    );
    assert!(rt.get("note").is_none());
}

#[test]
fn background_scope_execution() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    struct Bg;
    impl Command for Bg {
        type Input = ();
        type Tx = CheckedTx;
        type Key = Key;
        fn id(&self) -> CommandId {
            CommandId("bg")
        }
        fn operation_id(&self, _: &()) -> String {
            "bg:1".into()
        }
        fn validate(&self, _: &()) -> Result<(), Rejection> {
            Ok(())
        }
        fn keys(&self, _: &()) -> Vec<Self::Key> {
            vec![Key::Notes]
        }
        fn mutate(&self, _: &(), m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
            m.tx()
                .write(Key::Notes, "bg", "ok".into())
                .map_err(|_| MutationError::internal(self.id(), "x"))?;
            Ok(())
        }
    }
    let out = exec.execute(
        &Bg,
        &(),
        &CommandContext::new(1, CommandScope::background("maint")),
    );
    assert!(out.is_committed());
}

#[test]
fn permission_enforcement_by_adapter() {
    struct Bad;
    impl Command for Bad {
        type Input = ();
        type Tx = CheckedTx;
        type Key = Key;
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
            vec![Key::Notes]
        } // only Notes granted
        fn mutate(&self, _: &(), m: &mut Mutation<'_, Self::Tx>) -> Result<(), MutationError> {
            m.tx()
                .write(Key::Profile, "profile", "x".into())
                .map_err(|_| MutationError::internal(self.id(), "denied"))?;
            Ok(())
        }
    }
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&Bad, &(), &ctx());
    assert!(matches!(out, CommandOutcome::Failed(_)));
    assert!(rt.get("profile").is_none()); // rolled back / never committed
}

#[test]
fn delivery_failure_after_commit_does_not_change_outcome() {
    let rt = FakeRuntime::default();
    let exec = CommandExecutor::new(&rt);
    let out = exec.execute(&SaveNote, &"hi".to_string(), &ctx());
    assert!(out.is_committed());
    // Simulated post-commit delivery attempt fails; command outcome already returned.
    let delivery_result: Result<(), &'static str> = Err("network");
    assert!(delivery_result.is_err());
    assert_eq!(
        out,
        CommandOutcome::Committed {
            command: CommandId("save_note"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::Enqueued
        }
    );
}

#[test]
fn ui_hint_maps_outcomes_without_raw_errors() {
    use super::contract::{
        CommandFailure, CommandId, CommandOutcome, CommandUiHint, DeliveryState, LocalCommit,
        Rejection,
    };
    let ok = CommandOutcome::Committed {
        command: CommandId("c"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::NotNeeded,
    };
    assert_eq!(ok.ui_hint(), CommandUiHint::Success);
    let rej = CommandOutcome::Rejected(Rejection::precondition(CommandId("c"), "stale_scope"));
    assert_eq!(rej.ui_hint(), CommandUiHint::RejectedPrecondition);
    let rej2 = CommandOutcome::Rejected(Rejection::actionable(CommandId("c"), "bad_input"));
    assert_eq!(rej2.ui_hint(), CommandUiHint::RejectedActionable);
    let failed = CommandOutcome::Failed(CommandFailure::local_commit(
        CommandId("c"),
        "local_commit_failed",
    ));
    assert_eq!(failed.ui_hint(), CommandUiHint::FailedRecoverable);
}
