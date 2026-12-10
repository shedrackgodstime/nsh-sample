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
use crate::queries::ChangeBus;
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::{CoreStore, Store, StoreResult};

/// Logical data sections. A consumer subscribes to the *data*, not
/// to whoever changed it (UI intent, background runtime, a service).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataKey {
    Profile,
    Lessons,
    Bookmarks,
}

/// The single reader/writer of the store. `AppCore` holds it
/// privately; nothing outside core receives the store.
pub struct Repository<S: Store> {
    store: S,
    bus: ChangeBus<DataKey>,
}

impl<S: Store> Repository<S> {
    pub fn new(store: S, bus: ChangeBus<DataKey>) -> Self {
        Repository { store, bus }
    }

    pub fn bus(&self) -> &ChangeBus<DataKey> {
        &self.bus
    }

    /// Run several store writes inside one store transaction, then
    /// publish `keys` exactly once. If any write fails, the store
    /// rolls back and nothing is published.
    pub fn transact<T>(
        &self,
        keys: Vec<DataKey>,
        write: impl FnOnce(&dyn CoreStore) -> StoreResult<T>,
    ) -> RepoResult<T> {
        // A panicking write closure unwinds through the store
        // transaction (rolling it back) and surfaces here as an
        // honest Err — callers never see the panic, nothing publishes.
        let value = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.store.transact(write)
        })) {
            Ok(r) => r?,
            Err(p) => {
                return Err(crate::error::RepoError::Store(
                    sample_storage::StoreError(format!(
                        "transact panicked: {}",
                        crate::queries::query::panic_message(&p)
                    )),
                ));
            }
        };
        self.bus.publish(keys);
        Ok(value)
    }

    // --- Profile ---

    pub fn get_profile(&self) -> RepoResult<Option<Profile>> {
        Ok(self.store.get_profile()?)
    }

    pub fn save_profile(&self, profile: &Profile) -> RepoResult<()> {
        self.store.put_profile(profile)?;
        self.bus.publish(vec![DataKey::Profile]);
        Ok(())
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
        self.store.put_lessons(lessons)?;
        self.bus.publish(vec![DataKey::Lessons]);
        Ok(())
    }

    // --- Bookmarks ---

    pub fn get_bookmarks(&self) -> RepoResult<Vec<Bookmark>> {
        Ok(self.store.get_bookmarks()?)
    }

    pub fn save_bookmark(&self, bookmark: &Bookmark) -> RepoResult<()> {
        self.store.put_bookmark(bookmark)?;
        self.bus.publish(vec![DataKey::Bookmarks]);
        Ok(())
    }

    pub fn remove_bookmark(&self, lesson_id: &str) -> RepoResult<bool> {
        let removed = self.store.remove_bookmark(lesson_id)?;
        if removed {
            self.bus.publish(vec![DataKey::Bookmarks]);
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sample_storage::{MemoryStore, StoreError};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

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
        let err: Result<(), crate::error::RepoError> = repo.transact(vec![DataKey::Lessons], |tx| {
            tx.put_lessons(&[lesson("b")])?;
            Err(StoreError("boom".to_string()))
        });
        assert!(err.is_err());
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("a")]);
        assert_eq!(publications.load(Ordering::SeqCst), 0);

        // Second write fails mid-transaction: first write rolled back.
        let store2 = store.clone();
        let err = repo.transact(
            vec![DataKey::Lessons, DataKey::Bookmarks],
            move |tx| {
                tx.put_lessons(&[lesson("b")])?;
                store2.set_fail_writes(true);
                tx.put_bookmarks(&[])
            },
        );
        assert!(err.is_err());
        store.set_fail_writes(false);
        assert_eq!(repo.get_lessons().unwrap(), vec![lesson("a")]);
        assert_eq!(repo.get_bookmarks().unwrap().len(), 1);
        assert_eq!(publications.load(Ordering::SeqCst), 0);

        // Panicking write closure: rolled back, Err, no publication.
        let err: Result<(), crate::error::RepoError> = repo.transact(vec![DataKey::Lessons], |tx| {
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
}
