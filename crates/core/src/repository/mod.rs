//! Repository: the ONLY layer that reads/writes the store.
//!
//! Write pipeline (the whole proven mechanism, in one place):
//!   write to store succeeds  ->  publish changed keys (once)
//!   write fails              ->  publish nothing, return the real error
//!
//! Multi-key writes go through `transact`: all writes land first,
//! then one publication carries every changed key, so dependent
//! queries can never expose a torn intermediate state.

use crate::error::RepoResult;
use app_model::diagnostics::{DiagnosticsHandle, EvidenceDetail, EvidenceKind, Outcome};
use app_model::query::ChangeBus;
use sample_domain::{Bookmark, Lesson, Profile, Session};
use sample_storage::{CoreStore, Store, StoreResult};
use std::time::{Duration, Instant};

/// Logical data sections. A consumer subscribes to the *data*, not
/// to whoever changed it (UI intent, background runtime, a service).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataKey {
    Session,
    Profile,
    Lessons,
    Bookmarks,
}

/// The single reader/writer of the store. `AppCore` holds it
/// privately; nothing outside core receives the store.
pub struct Repository<S: Store> {
    store: S,
    bus: ChangeBus<DataKey>,
    diagnostics: DiagnosticsHandle,
}

impl<S: Store> Repository<S> {
    pub fn new(store: S, bus: ChangeBus<DataKey>) -> Self {
        Self::with_diagnostics(store, bus, crate::sample_diagnostic_session().0)
    }

    pub(crate) fn with_diagnostics(
        store: S,
        bus: ChangeBus<DataKey>,
        diagnostics: DiagnosticsHandle,
    ) -> Self {
        Repository {
            store,
            bus,
            diagnostics,
        }
    }

    pub fn bus(&self) -> &ChangeBus<DataKey> {
        &self.bus
    }

    fn record_host(
        &self,
        operation: &'static str,
        outcome: Outcome,
        keys: Vec<DataKey>,
        started: Instant,
    ) {
        self.diagnostics.record(crate::host_evidence(
            "repository",
            operation,
            EvidenceKind::Outcome,
            Some(outcome),
            &keys,
            Some(started.elapsed().as_millis() as u64),
        ));
    }

    fn finish_write<T>(
        &self,
        operation: &'static str,
        keys: Vec<DataKey>,
        started: Instant,
        result: StoreResult<T>,
    ) -> RepoResult<T> {
        match result {
            Ok(value) => {
                self.record_host(operation, Outcome::Succeeded, keys.clone(), started);
                self.bus.publish(keys);
                Ok(value)
            }
            Err(error) => {
                self.record_host(operation, Outcome::Failed, keys, started);
                Err(error.into())
            }
        }
    }

    pub(crate) fn record_query(
        &self,
        operation: &'static str,
        succeeded: bool,
        duration: Duration,
    ) {
        self.diagnostics.record(crate::host_evidence(
            "query",
            operation,
            EvidenceKind::Outcome,
            Some(if succeeded {
                Outcome::Succeeded
            } else {
                Outcome::Failed
            }),
            &[],
            Some(duration.as_millis() as u64),
        ));
    }

    /// Run several store writes inside one store transaction, then
    /// publish `keys` exactly once. If any write fails, the store
    /// rolls back and nothing is published.
    pub fn transact<T>(
        &self,
        keys: Vec<DataKey>,
        write: impl FnOnce(&dyn CoreStore) -> StoreResult<T>,
    ) -> RepoResult<T> {
        let started = Instant::now();
        // A panicking write closure unwinds through the store
        // transaction (rolling it back) and surfaces here as an
        // honest Err — callers never see the panic, nothing publishes.
        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.store.transact(write)
        })) {
            Ok(result) => result,
            Err(p) => Err(sample_storage::StoreError(format!(
                "transact panicked: {}",
                crate::panic_message(&p)
            ))),
        };
        self.finish_write("transact", keys, started, result)
    }

    // --- Profile ---

    pub fn get_profile(&self) -> RepoResult<Option<Profile>> {
        Ok(self.store.get_profile()?)
    }

    // --- Session ---

    pub fn get_session(&self) -> RepoResult<Option<Session>> {
        Ok(self.store.get_session()?)
    }

    pub fn put_session(&self, session: &Session) -> RepoResult<()> {
        let started = Instant::now();
        let result = self.store.put_session(session);
        self.finish_write("put_session", vec![DataKey::Session], started, result)
    }

    pub fn clear_session(&self) -> RepoResult<bool> {
        let started = Instant::now();
        let cleared = match self.store.clear_session() {
            Ok(cleared) => {
                self.record_host(
                    "clear_session",
                    Outcome::Succeeded,
                    if cleared {
                        vec![DataKey::Session]
                    } else {
                        Vec::new()
                    },
                    started,
                );
                cleared
            }
            Err(error) => {
                self.record_host(
                    "clear_session",
                    Outcome::Failed,
                    vec![DataKey::Session],
                    started,
                );
                return Err(error.into());
            }
        };
        if cleared {
            self.bus.publish(vec![DataKey::Session]);
        }
        Ok(cleared)
    }

    // --- Profile ---

    pub fn save_profile(&self, profile: &Profile) -> RepoResult<()> {
        let started = Instant::now();
        let result = self.store.put_profile(profile);
        self.finish_write("save_profile", vec![DataKey::Profile], started, result)
    }

    // --- Lessons ---

    pub fn get_lessons(&self) -> RepoResult<Vec<Lesson>> {
        Ok(self.store.get_lessons()?)
    }

    pub fn get_lesson(&self, lesson_id: &str) -> RepoResult<Option<Lesson>> {
        Ok(self
            .store
            .get_lessons()?
            .into_iter()
            .find(|l| l.id == lesson_id))
    }

    pub fn replace_lessons(&self, lessons: &[Lesson]) -> RepoResult<()> {
        let started = Instant::now();
        let result = self.store.put_lessons(lessons);
        self.finish_write("replace_lessons", vec![DataKey::Lessons], started, result)
    }

    // --- Bookmarks ---

    pub fn get_bookmarks(&self) -> RepoResult<Vec<Bookmark>> {
        Ok(self.store.get_bookmarks()?)
    }

    pub fn save_bookmark(&self, bookmark: &Bookmark) -> RepoResult<()> {
        let started = Instant::now();
        let result = self.store.put_bookmark(bookmark);
        self.finish_write("save_bookmark", vec![DataKey::Bookmarks], started, result)
    }

    pub fn remove_bookmark(&self, lesson_id: &str) -> RepoResult<bool> {
        let started = Instant::now();
        let removed = match self.store.remove_bookmark(lesson_id) {
            Ok(removed) => {
                self.record_host(
                    "remove_bookmark",
                    Outcome::Succeeded,
                    if removed {
                        vec![DataKey::Bookmarks]
                    } else {
                        Vec::new()
                    },
                    started,
                );
                removed
            }
            Err(error) => {
                self.record_host(
                    "remove_bookmark",
                    Outcome::Failed,
                    vec![DataKey::Bookmarks],
                    started,
                );
                return Err(error.into());
            }
        };
        if removed {
            self.bus.publish(vec![DataKey::Bookmarks]);
        }
        Ok(removed)
    }

    // --- Outbox (command delivery intents) ---

    pub fn has_outbox_operation(&self, operation_id: &str) -> RepoResult<bool> {
        Ok(self.store.has_outbox_operation(operation_id)?)
    }

    pub fn has_applied_operation(&self, operation_id: &str) -> RepoResult<bool> {
        Ok(self.store.has_applied_operation(operation_id)?)
    }

    pub fn get_outbox(&self) -> RepoResult<Vec<sample_storage::OutboxRecord>> {
        Ok(self.store.get_outbox()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sample_storage::{MemoryStore, StoreError};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn lesson(id: &str) -> Lesson {
        Lesson {
            id: id.to_string(),
            title: id.to_string(),
        }
    }

    #[test]
    fn transact_rolls_back_on_partial_failure_and_publishes_once_on_success() {
        let store = Arc::new(MemoryStore::seeded(
            None,
            None,
            vec![lesson("a")],
            vec![Bookmark {
                lesson_id: "a".to_string(),
            }],
        ));
        let bus = ChangeBus::new();
        let publications = Arc::new(AtomicUsize::new(0));
        let counter = publications.clone();
        let _sub = bus.subscribe(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let repo = Repository::new(store.clone(), bus);

        // Error after a write: rolled back, nothing published.
        let err: Result<(), crate::error::RepoError> =
            repo.transact(vec![DataKey::Lessons], |tx| {
                tx.put_lessons(&[lesson("b")])?;
                Err(StoreError("boom".to_string()))
            });
        assert!(err.is_err());
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("a")]);
        assert_eq!(publications.load(Ordering::SeqCst), 0);

        // Second write fails mid-transaction: first write rolled back.
        let store2 = store.clone();
        let err = repo.transact(vec![DataKey::Lessons, DataKey::Bookmarks], move |tx| {
            tx.put_lessons(&[lesson("b")])?;
            store2.set_fail_writes(true);
            tx.put_bookmarks(&[])
        });
        assert!(err.is_err());
        store.set_fail_writes(false);
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("a")]);
        assert_eq!(repo.get_bookmarks().unwrap().len(), 1);
        assert_eq!(publications.load(Ordering::SeqCst), 0);

        // Panicking write closure: rolled back, Err, no publication.
        let err: Result<(), crate::error::RepoError> =
            repo.transact(vec![DataKey::Lessons], |tx| {
                tx.put_lessons(&[lesson("b")])?;
                panic!("tx boom");
            });
        let err = err.unwrap_err();
        assert!(err.to_string().contains("transact panicked"), "{err}");
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("a")]);
        assert_eq!(publications.load(Ordering::SeqCst), 0);

        // Success: both writes land, exactly one publication.
        repo.transact(vec![DataKey::Lessons, DataKey::Bookmarks], |tx| {
            tx.put_lessons(&[lesson("b")])?;
            tx.put_bookmarks(&[])
        })
        .unwrap();
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("b")]);
        assert!(repo.get_bookmarks().unwrap().is_empty());
        assert_eq!(publications.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn diagnostics_distinguish_commits_from_failed_writes() {
        let store = Arc::new(MemoryStore::new());
        let (handle, feed) = crate::sample_diagnostic_session();
        let repo = Repository::with_diagnostics(store.clone(), ChangeBus::new(), handle);

        repo.save_profile(&Profile {
            id: "u1".to_string(),
            name: "Amina".to_string(),
        })
        .unwrap();
        store.set_fail_writes(true);
        assert!(
            repo.save_profile(&Profile {
                id: "u1".to_string(),
                name: "Bello".to_string(),
            })
            .is_err()
        );

        let snap = feed.snapshot();
        assert_eq!(snap.records.len(), 2);
        assert_eq!(snap.records[0].outcome, Some(Outcome::Succeeded));
        assert_eq!(snap.records[1].outcome, Some(Outcome::Failed));
        for record in &snap.records {
            match &record.detail {
                EvidenceDetail::Host(host) => {
                    assert_eq!(host.category_code, "repository");
                    assert_eq!(host.operation, "save_profile");
                    assert_eq!(host.changed_key_codes, vec!["profile"]);
                }
                other => panic!("expected host detail, got {other:?}"),
            }
        }
    }
}
