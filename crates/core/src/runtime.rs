//! Background runtime operations: refreshes and imports. The fetcher
//! is supplied by the caller (network on the other device); it
//! returns the fetched value or an honest message. Success commits
//! through the repository (dependents update via the bus); failure
//! touches no stored data and is reported only on that query, with
//! its previous data retained.

use crate::{AppCore, AppError, AppResult, BookmarksQuery, DataKey};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::Store;
use std::collections::HashSet;

impl<S: Store> AppCore<S> {
    pub fn refresh_lessons(
        &self,
        fetch: impl FnOnce() -> Result<Vec<Lesson>, String>,
    ) -> AppResult<()> {
        self.obs
            .refresh(&self.lessons, fetch, |r, v| {
                r.replace_lessons(v).map_err(|e| e.to_string())
            })
            .map_err(AppError::CommitFailed)
    }

    pub fn refresh_profile(
        &self,
        fetch: impl FnOnce() -> Result<Profile, String>,
    ) -> AppResult<()> {
        self.obs
            .refresh(&self.profile, fetch, |r, v| {
                r.save_profile(v).map_err(|e| e.to_string())
            })
            .map_err(AppError::CommitFailed)
    }

    /// Atomic two-section import: replace lessons and prune bookmarks
    /// pointing at removed lessons, published once — no observer can
    /// catch lessons new with bookmarks still stale (or vice versa).
    pub fn replace_lessons_and_prune_bookmarks(&self, lessons: Vec<Lesson>) -> AppResult<()> {
        let keep: HashSet<&str> = lessons.iter().map(|l| l.id.as_str()).collect();
        let current = self
            .obs
            .execute(BookmarksQuery)
            .map_err(AppError::QueryFailed)?
            .unwrap_or_default();
        let kept: Vec<Bookmark> = current
            .into_iter()
            .filter(|b| keep.contains(b.lesson_id.as_str()))
            .collect();
        self.repo.transact(
            vec![DataKey::Lessons, DataKey::Bookmarks],
            |store| {
                store.put_lessons(&lessons)?;
                store.put_bookmarks(&kept)
            },
        )?;
        Ok(())
    }
}
