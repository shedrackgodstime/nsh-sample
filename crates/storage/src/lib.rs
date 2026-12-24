//! Store abstraction + in-memory proof implementation.
//!
//! `Store` knows nothing about core, repositories or publication: it only
//! persists/retrieves records. `MemoryStore` exists solely to prove the
//! core problem on a device with no database engine — a real impl
//! (SQLite/IndexedDB) later satisfies this same trait and core does not
//! change.

use sample_domain::{Bookmark, Lesson, Profile, Session};

/// Durable outbox record. Storage-level record; meaning belongs to command/delivery layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxRecord {
    /// Stable operation identity (idempotency key).
    pub operation_id: String,
    /// Command identity.
    pub command: String,
    /// Opaque payload (e.g. JSON) for delivery worker.
    pub payload: String,
    /// Creation timestamp in milliseconds.
    pub created_at_ms: i64,
}
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for StoreError {}

pub type StoreResult<T> = Result<T, StoreError>;

/// Object-safe read/write surface shared by stores and
/// transaction sessions. (Kept free of generic methods so sessions
/// can be used as `&dyn CoreStore` inside `transact` closures.)
pub trait CoreStore: Send + Sync {
    fn get_session(&self) -> StoreResult<Option<Session>>;
    fn put_session(&self, session: &Session) -> StoreResult<()>;
    fn clear_session(&self) -> StoreResult<bool>;

    fn get_profile(&self) -> StoreResult<Option<Profile>>;
    fn put_profile(&self, profile: &Profile) -> StoreResult<()>;

    fn get_lessons(&self) -> StoreResult<Vec<Lesson>>;
    fn put_lessons(&self, lessons: &[Lesson]) -> StoreResult<()>;

    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>>;
    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()>;
    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()>;
    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool>;

    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>>;
    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()>;
    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool>;

    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool>;
    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()>;
}

/// A transaction bound to a store. Dropping without `commit_box`
/// rolls back. Real engines map this to a DB transaction
/// (rusqlite `Transaction`, an IndexedDB read-write transaction).
pub trait TxSession: CoreStore {
    fn commit_box(self: Box<Self>) -> StoreResult<()>;
}

/// A store with transactions. Reads/writes come from `CoreStore`.
pub trait Store: CoreStore + Send + Sync + 'static {
    /// Begin a transaction: writes go to the returned session and
    /// are invisible outside until `commit_box`.
    fn transaction(&self) -> StoreResult<Box<dyn TxSession + '_>>;

    /// Run `f` against a transaction: commit on success, roll back
    /// (drop without commit) on any error. All-or-nothing writes.
    fn transact<T>(&self, f: impl FnOnce(&dyn CoreStore) -> StoreResult<T>) -> StoreResult<T> {
        let tx = self.transaction()?;
        match f(&*tx) {
            Ok(value) => {
                tx.commit_box()?;
                Ok(value)
            }
            Err(e) => Err(e),
        }
    }
}

#[derive(Clone, Default)]
struct Mem {
    session: Option<Session>,
    profile: Option<Profile>,
    lessons: Vec<Lesson>,
    bookmarks: Vec<Bookmark>,
    outbox: Vec<OutboxRecord>,
    applied_operations: Vec<String>,
}

pub struct MemoryStore {
    mem: Mutex<Mem>,
    fail_writes: AtomicBool,
    fail_reads: AtomicBool,
}

impl MemoryStore {
    pub fn new() -> Self {
        MemoryStore {
            mem: Mutex::new(Mem::default()),
            fail_writes: AtomicBool::new(false),
            fail_reads: AtomicBool::new(false),
        }
    }

    /// Test/proof seeding: what is already on the device at app open.
    pub fn seeded(session: Option<Session>, profile: Option<Profile>, lessons: Vec<Lesson>, bookmarks: Vec<Bookmark>) -> Self {
        MemoryStore {
            mem: Mutex::new(Mem {
                session,
                profile,
                lessons,
                bookmarks,
                outbox: Vec::new(),
                applied_operations: Vec::new(),
            }),
            fail_writes: AtomicBool::new(false),
            fail_reads: AtomicBool::new(false),
        }
    }

    /// Proof affordance only: make the next writes fail honestly, so tests
    /// can show "failed write publishes nothing".
    pub fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.store(fail, Ordering::SeqCst);
    }

    /// Proof affordance only: make reads fail honestly (initial-load
    /// failure scenarios). Transaction-local reads are unaffected.
    pub fn set_fail_reads(&self, fail: bool) {
        self.fail_reads.store(fail, Ordering::SeqCst);
    }

    fn check_write(&self) -> StoreResult<()> {
        if self.fail_writes.load(Ordering::SeqCst) {
            Err(StoreError("store is unavailable for writing".to_string()))
        } else {
            Ok(())
        }
    }

    fn lock_write(&self) -> StoreResult<std::sync::MutexGuard<'_, Mem>> {
        self.check_write()?;
        self.mem
            .lock()
            .map_err(|_| StoreError("store lock poisoned".to_string()))
    }

    fn lock_read(&self) -> StoreResult<std::sync::MutexGuard<'_, Mem>> {
        if self.fail_reads.load(Ordering::SeqCst) {
            return Err(StoreError("store is unavailable for reading".to_string()));
        }
        self.mem
            .lock()
            .map_err(|_| StoreError("store lock poisoned".to_string()))
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Transaction over `MemoryStore`: snapshot copy-on-write.
/// Reads/writes hit a tx-local copy (snapshot isolation: the tx
/// sees its own writes, never uncommitted writes of others);
/// `commit` atomically swaps it into the store under the store
/// lock; dropping without commit discards it (rollback).
pub struct MemoryTx<'a> {
    store: &'a MemoryStore,
    local: Mutex<Mem>,
}

impl<'a> MemoryTx<'a> {
    fn new(store: &'a MemoryStore) -> StoreResult<Self> {
        let snapshot = store.lock_read()?.clone();
        Ok(MemoryTx {
            store,
            local: Mutex::new(snapshot),
        })
    }

    fn read(&self) -> std::sync::MutexGuard<'_, Mem> {
        self.local.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl TxSession for MemoryTx<'_> {
    fn commit_box(self: Box<Self>) -> StoreResult<()> {
        let this = *self;
        this.store.check_write()?;
        let value = std::mem::take(&mut *this.local.lock().unwrap_or_else(|e| e.into_inner()));
        let mut mem = this.store.mem.lock().map_err(|_| StoreError("store lock poisoned".to_string()))?;
        *mem = value;
        Ok(())
    }
}

impl CoreStore for MemoryTx<'_> {
    fn get_session(&self) -> StoreResult<Option<Session>> {
        Ok(self.read().session.clone())
    }

    fn put_session(&self, session: &Session) -> StoreResult<()> {
        self.store.check_write()?;
        self.read().session = Some(session.clone());
        Ok(())
    }

    fn clear_session(&self) -> StoreResult<bool> {
        self.store.check_write()?;
        Ok(self.read().session.take().is_some())
    }

    fn get_profile(&self) -> StoreResult<Option<Profile>> {
        Ok(self.read().profile.clone())
    }

    fn put_profile(&self, profile: &Profile) -> StoreResult<()> {
        self.store.check_write()?;
        self.read().profile = Some(profile.clone());
        Ok(())
    }

    fn get_lessons(&self) -> StoreResult<Vec<Lesson>> {
        Ok(self.read().lessons.clone())
    }

    fn put_lessons(&self, lessons: &[Lesson]) -> StoreResult<()> {
        self.store.check_write()?;
        self.read().lessons = lessons.to_vec();
        Ok(())
    }

    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>> {
        Ok(self.read().bookmarks.clone())
    }

    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()> {
        self.store.check_write()?;
        self.read().bookmarks = bookmarks.to_vec();
        Ok(())
    }

    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()> {
        self.store.check_write()?;
        let mut mem = self.read();
        mem.bookmarks.retain(|b| b.lesson_id != bookmark.lesson_id);
        mem.bookmarks.push(bookmark.clone());
        Ok(())
    }

    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool> {
        self.store.check_write()?;
        let mut mem = self.read();
        let before = mem.bookmarks.len();
        mem.bookmarks.retain(|b| b.lesson_id != lesson_id);
        Ok(mem.bookmarks.len() != before)
    }

    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>> {
        Ok(self.read().outbox.clone())
    }

    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()> {
        self.store.check_write()?;
        let mut mem = self.read();
        if mem.outbox.iter().any(|r| r.operation_id == record.operation_id) {
            return Err(StoreError("duplicate outbox operation_id".to_string()));
        }
        mem.outbox.push(record.clone());
        Ok(())
    }

    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool> {
        Ok(self.read().outbox.iter().any(|r| r.operation_id == operation_id))
    }

    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool> {
        let mem = self.read();
        Ok(mem.applied_operations.iter().any(|id| id == operation_id)
            || mem.outbox.iter().any(|r| r.operation_id == operation_id))
    }

    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()> {
        self.store.check_write()?;
        let mut mem = self.read();
        if mem.applied_operations.iter().any(|id| id == operation_id)
            || mem.outbox.iter().any(|r| r.operation_id == operation_id)
        {
            return Err(StoreError("duplicate operation_id".to_string()));
        }
        mem.applied_operations.push(operation_id.to_string());
        Ok(())
    }
}

/// Shared ownership: lets a composition root (and the failure-mode
/// proof) keep a handle to the same store core writes through.
impl CoreStore for std::sync::Arc<MemoryStore> {
    fn get_session(&self) -> StoreResult<Option<Session>> {
        (**self).get_session()
    }
    fn put_session(&self, session: &Session) -> StoreResult<()> {
        (**self).put_session(session)
    }
    fn clear_session(&self) -> StoreResult<bool> {
        (**self).clear_session()
    }
    fn get_profile(&self) -> StoreResult<Option<Profile>> {
        (**self).get_profile()
    }
    fn put_profile(&self, profile: &Profile) -> StoreResult<()> {
        (**self).put_profile(profile)
    }
    fn get_lessons(&self) -> StoreResult<Vec<Lesson>> {
        (**self).get_lessons()
    }
    fn put_lessons(&self, lessons: &[Lesson]) -> StoreResult<()> {
        (**self).put_lessons(lessons)
    }
    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>> {
        (**self).get_bookmarks()
    }
    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()> {
        (**self).put_bookmarks(bookmarks)
    }
    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()> {
        (**self).put_bookmark(bookmark)
    }
    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool> {
        (**self).remove_bookmark(lesson_id)
    }
    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>> {
        (**self).get_outbox()
    }
    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()> {
        (**self).put_outbox_record(record)
    }
    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool> {
        (**self).has_outbox_operation(operation_id)
    }
    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool> {
        (**self).has_applied_operation(operation_id)
    }
    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()> {
        (**self).put_applied_operation(operation_id)
    }
}

impl CoreStore for MemoryStore {
    fn get_session(&self) -> StoreResult<Option<Session>> {
        Ok(self.lock_read()?.session.clone())
    }

    fn put_session(&self, session: &Session) -> StoreResult<()> {
        self.lock_write()?.session = Some(session.clone());
        Ok(())
    }

    fn clear_session(&self) -> StoreResult<bool> {
        Ok(self.lock_write()?.session.take().is_some())
    }

    fn get_profile(&self) -> StoreResult<Option<Profile>> {
        Ok(self.lock_read()?.profile.clone())
    }

    fn put_profile(&self, profile: &Profile) -> StoreResult<()> {
        self.lock_write()?.profile = Some(profile.clone());
        Ok(())
    }

    fn get_lessons(&self) -> StoreResult<Vec<Lesson>> {
        Ok(self.lock_read()?.lessons.clone())
    }

    fn put_lessons(&self, lessons: &[Lesson]) -> StoreResult<()> {
        self.lock_write()?.lessons = lessons.to_vec();
        Ok(())
    }

    fn get_bookmarks(&self) -> StoreResult<Vec<Bookmark>> {
        Ok(self.lock_read()?.bookmarks.clone())
    }

    fn put_bookmarks(&self, bookmarks: &[Bookmark]) -> StoreResult<()> {
        self.lock_write()?.bookmarks = bookmarks.to_vec();
        Ok(())
    }

    fn put_bookmark(&self, bookmark: &Bookmark) -> StoreResult<()> {
        let mut mem = self.lock_write()?;
        mem.bookmarks.retain(|b| b.lesson_id != bookmark.lesson_id);
        mem.bookmarks.push(bookmark.clone());
        Ok(())
    }

    fn remove_bookmark(&self, lesson_id: &str) -> StoreResult<bool> {
        let mut mem = self.lock_write()?;
        let before = mem.bookmarks.len();
        mem.bookmarks.retain(|b| b.lesson_id != lesson_id);
        Ok(mem.bookmarks.len() != before)
    }

    fn get_outbox(&self) -> StoreResult<Vec<OutboxRecord>> {
        Ok(self.lock_read()?.outbox.clone())
    }

    fn put_outbox_record(&self, record: &OutboxRecord) -> StoreResult<()> {
        let mut mem = self.lock_write()?;
        if mem.outbox.iter().any(|r| r.operation_id == record.operation_id) {
            return Err(StoreError("duplicate outbox operation_id".to_string()));
        }
        mem.outbox.push(record.clone());
        Ok(())
    }

    fn has_outbox_operation(&self, operation_id: &str) -> StoreResult<bool> {
        Ok(self.lock_read()?.outbox.iter().any(|r| r.operation_id == operation_id))
    }

    fn has_applied_operation(&self, operation_id: &str) -> StoreResult<bool> {
        let mem = self.lock_read()?;
        Ok(mem.applied_operations.iter().any(|id| id == operation_id)
            || mem.outbox.iter().any(|r| r.operation_id == operation_id))
    }

    fn put_applied_operation(&self, operation_id: &str) -> StoreResult<()> {
        let mut mem = self.lock_write()?;
        if mem.applied_operations.iter().any(|id| id == operation_id)
            || mem.outbox.iter().any(|r| r.operation_id == operation_id)
        {
            return Err(StoreError("duplicate operation_id".to_string()));
        }
        mem.applied_operations.push(operation_id.to_string());
        Ok(())
    }
}

impl Store for MemoryStore {
    fn transaction(&self) -> StoreResult<Box<dyn TxSession + '_>> {
        Ok(Box::new(MemoryTx::new(self)?))
    }
}

impl Store for std::sync::Arc<MemoryStore> {
    fn transaction(&self) -> StoreResult<Box<dyn TxSession + '_>> {
        Ok(Box::new(MemoryTx::new(&**self)?))
    }
}
