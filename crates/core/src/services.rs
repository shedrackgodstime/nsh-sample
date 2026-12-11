//! User-intent operations: writes initiated by the UI/user. They take
//! exactly the same repository path as background writes, so
//! dependents update through their queries either way. Decisions
//! (validate, toggle direction) live here in core — callers send
//! unconditional intents and render resulting snapshots.

use crate::{AppCore, AppError, AppResult, LessonQuery};

/// Write gate mirroring the read gate: signed-out means
/// authoritatively no user data to mutate. Reads the maintained
/// session snapshot (not the store), so a write whose reload
/// read fails still commits — the failure surfaces on the query,
/// exactly as the lifecycle proofs pin.
fn require_signed_in<S: Store>(core: &AppCore<S>) -> AppResult<()> {
    if core.session.snapshot().data.is_some() {
        Ok(())
    } else {
        Err(AppError::NotSignedIn)
    }
}
use sample_domain::{Bookmark, Profile, Session};
use sample_storage::Store;

impl<S: Store> AppCore<S> {
    /// Placeholder sign-in (sample auth): validates the display
    /// name, then stores the session. Real auth arrives behind a
    /// port in ext (secure storage + network) — core decides the
    /// resulting session state either way.
    pub fn sign_in(&self, display_name: &str) -> AppResult<()> {
        let name = display_name.trim();
        if name.is_empty() {
            return Err(AppError::Validation(
                "name must not be empty".to_string(),
            ));
        }
        self.repo.put_session(&Session {
            user_id: name.to_lowercase(),
            display_name: name.to_string(),
        })?;
        Ok(())
    }

    pub fn sign_out(&self) -> AppResult<()> {
        self.repo.clear_session()?;
        Ok(())
    }

    pub fn save_profile(&self, profile: &Profile) -> AppResult<()> {
        require_signed_in(self)?;
        // Validation is a business rule: core owns it, presentation
        // shows the returned message verbatim. Stored trimmed.
        let name = profile.name.trim();
        if name.is_empty() {
            return Err(AppError::Validation(
                "name must not be empty".to_string(),
            ));
        }
        Ok(self.repo.save_profile(&Profile {
            id: profile.id.clone(),
            name: name.to_string(),
        })?)
    }

    /// Rename the current profile. The id is never invented: it
    /// comes from the stored session (creating the profile row on
    /// first rename after placeholder sign-in), and signed-out
    /// callers are refused like every other write.
    pub fn rename_profile(&self, name: &str) -> AppResult<()> {
        require_signed_in(self)?;
        let session = self
            .repo
            .get_session()?
            .ok_or(AppError::NotSignedIn)?;
        self.save_profile(&Profile {
            id: session.user_id,
            name: name.to_string(),
        })
    }

    pub fn bookmark_lesson(&self, lesson_id: &str) -> AppResult<()> {
        require_signed_in(self)?;
        // One-off read through the same definition the UI observes:
        // execute() once for validation, no subscription created.
        let view = self
            .obs
            .execute(LessonQuery {
                id: lesson_id.to_string(),
            })
            .map_err(AppError::QueryFailed)?
            .ok_or_else(|| AppError::LessonNotFound(lesson_id.to_string()))?;
        self.repo.save_bookmark(&Bookmark::for_lesson(&view.lesson))?;
        Ok(())
    }

    pub fn remove_bookmark(&self, lesson_id: &str) -> AppResult<bool> {
        require_signed_in(self)?;
        Ok(self.repo.remove_bookmark(lesson_id)?)
    }

    /// Toggle a lesson's bookmark: core decides direction from the
    /// same joined view the UI renders, so intent is unconditional
    /// ("toggle this lesson") and can never disagree with display.
    /// Returns the new bookmarked state.
    pub fn toggle_bookmark(&self, lesson_id: &str) -> AppResult<bool> {
        require_signed_in(self)?;
        let view = self
            .obs
            .execute(LessonQuery {
                id: lesson_id.to_string(),
            })
            .map_err(AppError::QueryFailed)?
            .ok_or_else(|| AppError::LessonNotFound(lesson_id.to_string()))?;
        if view.bookmarked {
            self.repo.remove_bookmark(lesson_id)?;
            Ok(false)
        } else {
            self.repo.save_bookmark(&Bookmark::for_lesson(&view.lesson))?;
            Ok(true)
        }
    }
}
