use super::*;
use crate::queries::ChangeBus;
use crate::repository::{DataKey, Repository};
use crate::{DiagnosticCategory, DiagnosticFeed, DiagnosticOutcome};
use sample_domain::Bookmark;
use sample_storage::{CoreStore, MemoryStore, OutboxRecord, Store, StoreError, StoreResult};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct BookmarkLesson {
    lesson_id: String,
}

impl BookmarkLesson {
    fn new(lesson_id: impl Into<String>) -> Self {
        Self {
            lesson_id: lesson_id.into(),
        }
    }
}

impl Command for BookmarkLesson {
    type Input = ();

    fn id(&self) -> CommandId {
        CommandId("bookmark_lesson")
    }

    fn operation_id(&self, _input: &Self::Input) -> String {
        format!("bookmark:{}", self.lesson_id)
    }

    fn validate(&self, _input: &Self::Input) -> Result<(), Rejection> {
        if self.lesson_id.trim().is_empty() {
            return Err(Rejection::actionable(self.id(), "lesson_id_required"));
        }
        Ok(())
    }

    fn keys(&self, _input: &Self::Input) -> Vec<DataKey> {
        vec![DataKey::Bookmarks]
    }

    fn mutate(&self, _input: &Self::Input, m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
        m.store()
            .put_bookmark(&Bookmark { lesson_id: self.lesson_id.clone() })
            .map_err(|_| MutationError::internal(self.id(), "store_write_failed"))?;
        m.enqueue_delivery(format!("{{\"lesson_id\":\"{}\"}}", self.lesson_id))
            .map_err(|_| MutationError::internal(self.id(), "enqueue_failed"))?;
        Ok(CommandEffect::enqueued())
    }
}

fn setup() -> (Arc<MemoryStore>, Repository<Arc<MemoryStore>>, DiagnosticFeed) {
    let store = Arc::new(MemoryStore::seeded(None, None, vec![], vec![]));
    let diagnostics = DiagnosticFeed::new();
    let repo = Repository::with_diagnostics(store.clone(), ChangeBus::new(), diagnostics.clone());
    (store, repo, diagnostics)
}

fn ctx() -> CommandContext {
    CommandContext::new(1_700_000_000_000, CommandScope::namespace("acct1", 1))
}

#[test]
fn scenario_a_successful_offline_save_commits_and_enqueues_atomically() {
    let (store, repo, diagnostics) = setup();
    let bus_count = Arc::new(AtomicUsize::new(0));
    let count = bus_count.clone();
    let _sub = repo.bus().subscribe(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let exec = CommandExecutor::new(&repo, &diagnostics);

    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());

    assert_eq!(
        out,
        CommandOutcome::Committed {
            command: CommandId("bookmark_lesson"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::Enqueued,
        }
    );
    assert_eq!(store.get_bookmarks().unwrap().len(), 1);
    let outbox = store.get_outbox().unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].operation_id, "ns:acct1:gen:1:bookmark:l1");
    assert_eq!(outbox[0].command, "bookmark_lesson");
    assert_eq!(bus_count.load(Ordering::SeqCst), 1);
}

#[test]
fn scenario_b_delivery_failure_after_commit_does_not_change_command_outcome() {
    let (store, repo, diagnostics) = setup();
    let exec = CommandExecutor::new(&repo, &diagnostics);

    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());
    assert!(out.is_committed());

    // Simulate background delivery worker failing after command success.
    #[derive(Clone, Copy)]
    struct FakeDelivery;
    impl FakeDelivery {
        fn deliver(&self, _record: &OutboxRecord) -> Result<(), &'static str> {
            Err("network_down")
        }
    }

    let delivery = FakeDelivery;
    let mut delivery_failures = 0;
    for record in store.get_outbox().unwrap() {
        let result = delivery.deliver(&record);
        if let Err(code) = result {
            delivery_failures += 1;
            diagnostics.record(
                DiagnosticCategory::Runtime,
                "outbox.delivery",
                DiagnosticOutcome::Failed,
                Vec::new(),
                None,
            );
            assert_eq!(code, "network_down");
        }
    }

    assert_eq!(delivery_failures, 1);
    // Command outcome is still the original committed value (returned before delivery).
    assert_eq!(
        out,
        CommandOutcome::Committed {
            command: CommandId("bookmark_lesson"),
            commit: LocalCommit::Committed,
            delivery: DeliveryState::Enqueued,
        }
    );
    // Local data remains committed.
    assert_eq!(store.get_bookmarks().unwrap().len(), 1);
    // Failure was recorded internally.
    let events = diagnostics.observe().snapshot().data.unwrap_or_default();
    assert!(events.iter().any(|e| e.operation == "outbox.delivery"
        && e.outcome == DiagnosticOutcome::Failed));
}

#[test]
fn scenario_c_validation_failure_rejects_before_mutation() {
    let (store, repo, diagnostics) = setup();
    let bus_count = Arc::new(AtomicUsize::new(0));
    let count = bus_count.clone();
    let _sub = repo.bus().subscribe(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let exec = CommandExecutor::new(&repo, &diagnostics);

    let out = exec.execute(&BookmarkLesson::new("   "), &(), &ctx());

    assert_eq!(
        out,
        CommandOutcome::Rejected(Rejection::actionable(
            CommandId("bookmark_lesson"),
            "lesson_id_required"
        ))
    );
    assert!(store.get_bookmarks().unwrap().is_empty());
    assert!(store.get_outbox().unwrap().is_empty());
    assert_eq!(bus_count.load(Ordering::SeqCst), 0);
}

#[test]
fn scenario_d_local_commit_failure_returns_failure_and_publishes_nothing() {
    let (store, repo, diagnostics) = setup();
    let bus_count = Arc::new(AtomicUsize::new(0));
    let count = bus_count.clone();
    let _sub = repo.bus().subscribe(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let exec = CommandExecutor::new(&repo, &diagnostics);

    store.set_fail_writes(true);
    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());
    store.set_fail_writes(false);

    assert_eq!(
        out,
        CommandOutcome::Failed(CommandFailure::local_commit(
            CommandId("bookmark_lesson"),
            "local_commit_failed"
        ))
    );
    assert!(store.get_bookmarks().unwrap().is_empty());
    assert!(store.get_outbox().unwrap().is_empty());
    assert_eq!(bus_count.load(Ordering::SeqCst), 0);
}


/// Store wrapper that fails outbox writes inside a transaction (simulates
/// failure while committing domain mutation + delivery record together).
struct SharedFailOutboxStore {
    inner: Arc<MemoryStore>,
    fail_outbox: Arc<AtomicBool>,
}
impl CoreStore for SharedFailOutboxStore {
    fn get_session(&self) -> StoreResult<Option<sample_domain::Session>> { self.inner.get_session() }
    fn put_session(&self, session: &sample_domain::Session) -> StoreResult<()> { self.inner.put_session(session) }
    fn clear_session(&self) -> StoreResult<bool> { self.inner.clear_session() }
    fn get_profile(&self) -> StoreResult<Option<sample_domain::Profile>> { self.inner.get_profile() }
    fn put_profile(&self, profile: &sample_domain::Profile) -> StoreResult<()> { self.inner.put_profile(profile) }
    fn get_lessons(&self) -> StoreResult<Vec<sample_domain::Lesson>> { self.inner.get_lessons() }
    fn put_lessons(&self, lessons: &[sample_domain::Lesson]) -> StoreResult<()> { self.inner.put_lessons(lessons) }
    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>> { self.inner.get_bookmarks() }
    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()> { self.inner.put_bookmarks(bookmarks) }
    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()> { self.inner.put_bookmark(bookmark) }
    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool> { self.inner.remove_bookmark(lesson_id) }
    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>> { self.inner.get_outbox() }
    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()> {
        if self.fail_outbox.load(Ordering::SeqCst) { return Err(StoreError("outbox unavailable".to_string())); }
        self.inner.put_outbox_record(record)
    }
    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool> { self.inner.has_outbox_operation(operation_id) }
    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool> { self.inner.has_applied_operation(operation_id) }
    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()> { self.inner.put_applied_operation(operation_id) }
}
struct SharedFailTx<'a> {
    inner: Box<dyn sample_storage::TxSession + 'a>,
    fail_outbox: Arc<AtomicBool>,
}
impl CoreStore for SharedFailTx<'_> {
    fn get_session(&self) -> StoreResult<Option<sample_domain::Session>> { self.inner.get_session() }
    fn put_session(&self, session: &sample_domain::Session) -> StoreResult<()> { self.inner.put_session(session) }
    fn clear_session(&self) -> StoreResult<bool> { self.inner.clear_session() }
    fn get_profile(&self) -> StoreResult<Option<sample_domain::Profile>> { self.inner.get_profile() }
    fn put_profile(&self, profile: &sample_domain::Profile) -> StoreResult<()> { self.inner.put_profile(profile) }
    fn get_lessons(&self) -> StoreResult<Vec<sample_domain::Lesson>> { self.inner.get_lessons() }
    fn put_lessons(&self, lessons: &[sample_domain::Lesson]) -> StoreResult<()> { self.inner.put_lessons(lessons) }
    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>> { self.inner.get_bookmarks() }
    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()> { self.inner.put_bookmarks(bookmarks) }
    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()> { self.inner.put_bookmark(bookmark) }
    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool> { self.inner.remove_bookmark(lesson_id) }
    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>> { self.inner.get_outbox() }
    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()> {
        if self.fail_outbox.load(Ordering::SeqCst) { return Err(StoreError("outbox unavailable".to_string())); }
        self.inner.put_outbox_record(record)
    }
    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool> { self.inner.has_outbox_operation(operation_id) }
    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool> { self.inner.has_applied_operation(operation_id) }
    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()> { self.inner.put_applied_operation(operation_id) }
}
impl sample_storage::TxSession for SharedFailTx<'_> {
    fn commit_box(self: Box<Self>) -> StoreResult<()> { self.inner.commit_box() }
}
impl Store for SharedFailOutboxStore {
    fn transaction(&self) -> StoreResult<Box<dyn sample_storage::TxSession + '_>> {
        let inner = self.inner.transaction()?;
        Ok(Box::new(SharedFailTx { inner, fail_outbox: self.fail_outbox.clone() }))
    }
}

#[test]
fn scenario_e_atomicity_domain_and_outbox_commit_together() {
    let inner = Arc::new(MemoryStore::seeded(None, None, vec![], vec![]));
    let flag = Arc::new(AtomicBool::new(false));
    let store = SharedFailOutboxStore { inner: inner.clone(), fail_outbox: flag.clone() };
    let diagnostics = DiagnosticFeed::new();
    let repo = Repository::with_diagnostics(store, ChangeBus::new(), diagnostics.clone());
    let exec = CommandExecutor::new(&repo, &diagnostics);

    flag.store(true, Ordering::SeqCst);
    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());
    flag.store(false, Ordering::SeqCst);

    assert_eq!(
        out,
        CommandOutcome::Failed(CommandFailure::local_commit(CommandId("bookmark_lesson"), "local_commit_failed"))
    );
    // Neither domain nor outbox committed.
    assert!(inner.get_bookmarks().unwrap().is_empty());
    assert!(inner.get_outbox().unwrap().is_empty());
}

#[test]
fn scenario_f_repeated_execution_does_not_duplicate_delivery_record() {
    let (store, repo, diagnostics) = setup();
    let bus_count = Arc::new(AtomicUsize::new(0));
    let count = bus_count.clone();
    let _sub = repo.bus().subscribe(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let exec = CommandExecutor::new(&repo, &diagnostics);

    let first = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());
    let second = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());
    let third = exec.execute(&BookmarkLesson::new("l1"), &(), &ctx());

    assert_eq!(first, CommandOutcome::Committed { command: CommandId("bookmark_lesson"), commit: LocalCommit::Committed, delivery: DeliveryState::Enqueued });
    assert_eq!(second, CommandOutcome::Committed { command: CommandId("bookmark_lesson"), commit: LocalCommit::Committed, delivery: DeliveryState::AlreadyEnqueued });
    assert_eq!(third, CommandOutcome::Committed { command: CommandId("bookmark_lesson"), commit: LocalCommit::Committed, delivery: DeliveryState::AlreadyEnqueued });

    let outbox = store.get_outbox().unwrap();
    assert_eq!(outbox.len(), 1, "no duplicate outbox records");
    let bookmarks = store.get_bookmarks().unwrap();
    assert_eq!(bookmarks.len(), 1);
    // Only the first execution published a domain change.
    assert_eq!(bus_count.load(Ordering::SeqCst), 1);
}

// --- Contract validation probes ---

struct SaveQuestionProgress {
    question_id: String,
    score: i32,
}

impl Command for SaveQuestionProgress {
    type Input = ();
    fn id(&self) -> CommandId { CommandId("save_question_progress") }
    fn operation_id(&self, _: &()) -> String { format!("qprogress:{}:{}", self.question_id, self.score) }
    fn validate(&self, _: &()) -> Result<(), Rejection> {
        if self.question_id.trim().is_empty() { return Err(Rejection::actionable(self.id(), "question_id_required")); }
        Ok(())
    }
    fn keys(&self, _: &()) -> Vec<DataKey> { vec![DataKey::Profile] } // placeholder key for local state
    fn mutate(&self, _: &(), m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
        // Local-only: persist progress in profile.name field as a tiny proof (no outbox).
        let current = m.store().get_profile().map_err(|_| MutationError::internal(self.id(), "read_failed"))?;
        let name = current.map(|p| p.name).unwrap_or_default();
        let next = format!("{}|{}={}", name, self.question_id, self.score);
        m.store().put_profile(&sample_domain::Profile { id: "u1".into(), name: next })
            .map_err(|_| MutationError::internal(self.id(), "write_failed"))?;
        Ok(CommandEffect::none())
    }
}

#[test]
fn local_only_command_is_idempotent_by_operation_id() {
    let (store, repo, diagnostics) = setup();
    let exec = CommandExecutor::new(&repo, &diagnostics);
    let cmd = SaveQuestionProgress { question_id: "q1".into(), score: 3 };
    let a = exec.execute(&cmd, &(), &ctx());
    let b = exec.execute(&cmd, &(), &ctx());
    assert_eq!(a, CommandOutcome::Committed { command: CommandId("save_question_progress"), commit: LocalCommit::Committed, delivery: DeliveryState::NotNeeded });
    assert_eq!(b, CommandOutcome::Committed { command: CommandId("save_question_progress"), commit: LocalCommit::Committed, delivery: DeliveryState::AlreadyEnqueued });
    // Applied once only (durable execution receipt prevents replay).
    let profile = store.get_profile().unwrap().unwrap();
    assert_eq!(profile.name, "|q1=3");
    assert!(store.get_outbox().unwrap().is_empty());
}

struct UpdateProfileName;
impl Command for UpdateProfileName {
    type Input = String;
    fn id(&self) -> CommandId { CommandId("update_profile_name") }
    fn operation_id(&self, input: &String) -> String { format!("profile_name:{}", input) }
    fn validate(&self, input: &String) -> Result<(), Rejection> {
        if input.trim().is_empty() { return Err(Rejection::actionable(self.id(), "name_required")); }
        Ok(())
    }
    fn keys(&self, _: &String) -> Vec<DataKey> { vec![DataKey::Profile] }
    fn mutate(&self, input: &String, m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
        let existing = m.store().get_profile().map_err(|_| MutationError::internal(self.id(), "read_failed"))?;
        let Some(mut p) = existing else {
            // Data-dependent precondition: typed rejection, not internal failure.
            return Err(MutationError::precondition(self.id(), "profile_missing"));
        };
        p.name = input.clone();
        m.store().put_profile(&p).map_err(|_| MutationError::internal(self.id(), "write_failed"))?;
        Ok(CommandEffect::none())
    }
}

#[test]
fn shape_remove_bookmark_local_only() {
    let (store, repo, diagnostics) = setup();
    // seed bookmark
    store.put_bookmark(&Bookmark { lesson_id: "l1".into() }).unwrap();
    let exec = CommandExecutor::new(&repo, &diagnostics);

    struct RemoveBookmark { lesson_id: String }
    impl Command for RemoveBookmark {
        type Input = ();
        fn id(&self) -> CommandId { CommandId("remove_bookmark") }
        fn operation_id(&self, _: &()) -> String { format!("unbookmark:{}", self.lesson_id) }
        fn validate(&self, _: &()) -> Result<(), Rejection> {
            if self.lesson_id.is_empty() { return Err(Rejection::actionable(self.id(), "lesson_id_required")); }
            Ok(())
        }
        fn keys(&self, _: &()) -> Vec<DataKey> { vec![DataKey::Bookmarks] }
        fn mutate(&self, _: &(), m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
            m.store().remove_bookmark(&self.lesson_id).map_err(|_| MutationError::internal(self.id(), "write_failed"))?;
            Ok(CommandEffect::none()) // no delivery intent
        }
    }

    let out = exec.execute(&RemoveBookmark { lesson_id: "l1".into() }, &(), &ctx());
    assert_eq!(out, CommandOutcome::Committed { command: CommandId("remove_bookmark"), commit: LocalCommit::Committed, delivery: DeliveryState::NotNeeded });
    assert!(store.get_bookmarks().unwrap().is_empty());
}

#[test]
fn shape_update_profile_field_validation_depends_on_local_data() {
    let (store, repo, diagnostics) = setup();
    store.put_profile(&sample_domain::Profile { id: "u1".into(), name: "Old".into() }).unwrap();
    let exec = CommandExecutor::new(&repo, &diagnostics);
    let out = exec.execute(&UpdateProfileName, &"New".to_string(), &ctx());
    assert!(out.is_committed());
    assert_eq!(store.get_profile().unwrap().unwrap().name, "New");
}

#[test]
fn data_dependent_precondition_is_typed_rejection_not_internal_failure() {
    // validate() has no store/repo access, so data-dependent checks happen in mutate.
    // They must surface as typed rejection, not internal failure.
    let (store, repo, diagnostics) = setup();
    let bus_count = Arc::new(AtomicUsize::new(0));
    let count = bus_count.clone();
    let _sub = repo.bus().subscribe(move |_| { count.fetch_add(1, Ordering::SeqCst); });
    let exec = CommandExecutor::new(&repo, &diagnostics);
    let out = exec.execute(&UpdateProfileName, &"New".to_string(), &ctx());
    assert_eq!(out, CommandOutcome::Rejected(Rejection::precondition(CommandId("update_profile_name"), "profile_missing")));
    assert!(store.get_profile().unwrap().is_none());
    assert_eq!(bus_count.load(Ordering::SeqCst), 0);
}

#[test]
fn undeclared_key_write_is_rejected_and_rolls_back() {
    let (store, repo, diagnostics) = setup();
    let exec = CommandExecutor::new(&repo, &diagnostics);

    struct BadCommand;
    impl Command for BadCommand {
        type Input = ();
        fn id(&self) -> CommandId { CommandId("bad_write") }
        fn operation_id(&self, _: &()) -> String { "bad:1".into() }
        fn validate(&self, _: &()) -> Result<(), Rejection> { Ok(()) }
        fn keys(&self, _: &()) -> Vec<DataKey> { vec![DataKey::Bookmarks] } // declares bookmarks only
        fn mutate(&self, _: &(), m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
            // undeclared profile write
            m.store().put_profile(&sample_domain::Profile { id: "u1".into(), name: "x".into() })
                .map_err(|_| MutationError::internal(self.id(), "undeclared_write_blocked"))?;
            Ok(CommandEffect::none())
        }
    }

    let out = exec.execute(&BadCommand, &(), &ctx());
    assert!(matches!(out, CommandOutcome::Failed(_)));
    assert!(store.get_profile().unwrap().is_none());
    assert!(store.get_bookmarks().unwrap().is_empty());
}

#[test]
fn scope_prevents_operation_id_collision_across_namespaces() {
    let (store, repo, diagnostics) = setup();
    let exec = CommandExecutor::new(&repo, &diagnostics);
    let cmd = BookmarkLesson::new("l1");
    let a = exec.execute(&cmd, &(), &CommandContext::new(1, CommandScope::namespace("acct1", 1)));
    let b = exec.execute(&cmd, &(), &CommandContext::new(2, CommandScope::namespace("acct2", 1)));
    assert!(matches!(a, CommandOutcome::Committed { delivery: DeliveryState::Enqueued, .. }));
    assert!(matches!(b, CommandOutcome::Committed { delivery: DeliveryState::Enqueued, .. }));
    let outbox = store.get_outbox().unwrap();
    assert_eq!(outbox.len(), 2);
    assert_eq!(outbox[0].operation_id, "ns:acct1:gen:1:bookmark:l1");
    assert_eq!(outbox[1].operation_id, "ns:acct2:gen:1:bookmark:l1");
}

#[test]
fn stale_generation_does_not_collide_with_new_generation_receipts() {
    let (store, repo, diagnostics) = setup();
    let exec = CommandExecutor::new(&repo, &diagnostics);
    let cmd = BookmarkLesson::new("l1");
    let old = exec.execute(&cmd, &(), &CommandContext::new(1, CommandScope::namespace("acct1", 1)));
    let newg = exec.execute(&cmd, &(), &CommandContext::new(2, CommandScope::namespace("acct1", 2)));
    assert!(matches!(old, CommandOutcome::Committed { delivery: DeliveryState::Enqueued, .. }));
    assert!(matches!(newg, CommandOutcome::Committed { delivery: DeliveryState::Enqueued, .. }));
    // Different generations are distinct execution scopes (no receipt collision).
    assert_eq!(store.get_outbox().unwrap().len(), 2);
}

struct FixedAuthority { namespace: String, generation: u64 }
impl ScopeAuthority for FixedAuthority {
    fn is_active_generation(&self, namespace: &str, generation: u64) -> bool {
        self.namespace == namespace && self.generation == generation
    }
}

#[test]
fn stale_generation_is_rejected_before_commit() {
    let (store, repo, diagnostics) = setup();
    let authority = FixedAuthority { namespace: "acct1".into(), generation: 2 };
    let exec = CommandExecutor::new(&repo, &diagnostics).with_scope_authority(&authority);
    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &CommandContext::new(1, CommandScope::namespace("acct1", 1)));
    assert_eq!(out, CommandOutcome::Rejected(Rejection::precondition(CommandId("bookmark_lesson"), "stale_scope")));
    assert!(store.get_bookmarks().unwrap().is_empty());
    assert!(store.get_outbox().unwrap().is_empty());
}

#[test]
fn namespace_switch_invalidates_old_scope() {
    let (store, repo, diagnostics) = setup();
    let authority = FixedAuthority { namespace: "acct2".into(), generation: 1 };
    let exec = CommandExecutor::new(&repo, &diagnostics).with_scope_authority(&authority);
    let out = exec.execute(&BookmarkLesson::new("l1"), &(), &CommandContext::new(1, CommandScope::namespace("acct1", 1)));
    assert_eq!(out, CommandOutcome::Rejected(Rejection::precondition(CommandId("bookmark_lesson"), "stale_scope")));
    assert!(store.get_bookmarks().unwrap().is_empty());
}

#[test]
fn background_scope_is_allowed_without_namespace_authority() {
    let (store, repo, diagnostics) = setup();
    let authority = FixedAuthority { namespace: "acct1".into(), generation: 1 }; // only acct1 active
    let exec = CommandExecutor::new(&repo, &diagnostics).with_scope_authority(&authority);
    struct BgCmd;
    impl Command for BgCmd {
        type Input = ();
        fn id(&self) -> CommandId { CommandId("bg_cleanup") }
        fn operation_id(&self, _: &()) -> String { "cleanup:1".into() }
        fn validate(&self, _: &()) -> Result<(), Rejection> { Ok(()) }
        fn keys(&self, _: &()) -> Vec<DataKey> { vec![DataKey::Profile] }
        fn mutate(&self, _: &(), m: &mut Mutation<'_>) -> Result<CommandEffect, MutationError> {
            m.store().put_profile(&sample_domain::Profile { id: "sys".into(), name: "ok".into() })
                .map_err(|_| MutationError::internal(self.id(), "write_failed"))?;
            Ok(CommandEffect::none())
        }
    }
    let out = exec.execute(&BgCmd, &(), &CommandContext::new(1, CommandScope::background("maintenance")));
    assert!(out.is_committed());
    assert_eq!(store.get_profile().unwrap().unwrap().name, "ok");
}
