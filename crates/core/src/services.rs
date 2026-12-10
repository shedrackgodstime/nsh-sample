//! User-intent operations: writes initiated by the UI/user. They take
//! exactly the same repository path as background writes, so
//! dependents update through their queries either way.

use crate::{AppCore, AppError, AppResult, LessonQuery};
use sample_domain::{Bookmark, Profile};
use sample_storage::Store;

impl<S: Store> AppCore<S> {
    pub fn save_profile(&self, profile: &Profile) -> AppResult<()> {
        Ok(self.repo.save_profile(profile)?)
    }

    pub fn bookmark_lesson(&self, lesson_id: &str) -> AppResult<()> {
        // One-off read through the same definition the UI observes:
        // execute() once for validation, no subscription created.
        let lesson = self
            .obs
            .execute(LessonQuery {
                id: lesson_id.to_string(),
            })
            .map_err(AppError::QueryFailed)?
            .ok_or_else(|| AppError::LessonNotFound(lesson_id.to_string()))?;
        self.repo.save_bookmark(&Bookmark::for_lesson(&lesson))?;
        Ok(())
    }

    pub fn remove_bookmark(&self, lesson_id: &str) -> AppResult<bool> {
        Ok(self.repo.remove_bookmark(lesson_id)?)
    }
}
