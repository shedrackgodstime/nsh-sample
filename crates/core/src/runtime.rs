//! Background runtime operations: refreshes and imports. The fetcher
//! is supplied by the caller (network on the other device); it
//! returns the fetched value or an honest message. Success commits
//! through the repository (dependents update via the bus); failure
//! touches no stored data and is reported only on that query, with
//! its previous data retained.
//!
//! Connectivity port: when the host has reported offline, refreshes
//! do not call the fetcher at all — the query fails honestly with
//! "offline: no network route" and the fetcher is deferred until
//! `set_connectivity` reports a route again (see `ports.rs`).

use crate::{lock, AppCore, AppError, AppResult, BookmarksQuery, DataKey};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::Store;
use std::collections::HashSet;
use std::sync::Arc;

/// The one offline message every refresh path reports.
pub(crate) const OFFLINE_MESSAGE: &str = "offline: no network route";

impl<S: Store> AppCore<S> {
    pub fn refresh_lessons(
        &self,
        fetch: impl Fn() -> Result<Vec<Lesson>, String> + Send + Sync + 'static,
    ) -> AppResult<()> {
        self.refresh_lessons_arc(Arc::new(fetch))
    }

    pub fn refresh_profile(
        &self,
        fetch: impl Fn() -> Result<Profile, String> + Send + Sync + 'static,
    ) -> AppResult<()> {
        self.refresh_profile_arc(Arc::new(fetch))
    }

    pub(crate) fn refresh_lessons_arc(
        &self,
        fetch: Arc<dyn Fn() -> Result<Vec<Lesson>, String> + Send + Sync>,
    ) -> AppResult<()> {
        if self.known_offline() {
            let token = self.lessons.begin_refresh();
            lock(&self.conn).pending_lessons = Some(fetch);
            self.lessons
                .fail_refresh_no_retry(token, OFFLINE_MESSAGE.to_string());
            return Ok(());
        }
        // Manual token flow (not obs.refresh): fetch/commit speak in
        // raw lessons; the query publishes joined LessonViews on the
        // commit's publication. Panic policy identical to manager.
        let token = self.lessons.begin_refresh();
        let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fetch()
        })) {
            Ok(r) => r,
            Err(p) => Err(format!(
                "refresh fetch panicked: {}",
                crate::queries::query::panic_message(&p)
            )),
        };
        let result = match fetched {
            Ok(raw) => match self.repo.replace_lessons(&raw) {
                Ok(()) => {
                    self.obs.load(&self.lessons);
                    Ok(())
                }
                Err(e) => {
                    let msg = e.to_string();
                    self.lessons.fail_refresh(token, msg.clone());
                    Err(AppError::CommitFailed(msg))
                }
            },
            Err(message) => {
                self.lessons.fail_refresh(token, message);
                Ok(())
            }
        };
        // Ended in error while (now) offline: retry on reconnect.
        if self.lessons.snapshot().error.is_some() && self.known_offline() {
            lock(&self.conn).pending_lessons = Some(fetch);
        }
        result
    }

    pub(crate) fn refresh_profile_arc(
        &self,
        fetch: Arc<dyn Fn() -> Result<Profile, String> + Send + Sync>,
    ) -> AppResult<()> {
        if self.known_offline() {
            let token = self.profile.begin_refresh();
            lock(&self.conn).pending_profile = Some(fetch);
            self.profile
                .fail_refresh_no_retry(token, OFFLINE_MESSAGE.to_string());
            return Ok(());
        }
        let fetch2 = fetch.clone();
        let result = self
            .obs
            .refresh(&self.profile, move || fetch2(), |r, v| {
                r.save_profile(v).map_err(|e| e.to_string())
            })
            .map_err(AppError::CommitFailed);
        if self.profile.snapshot().error.is_some() && self.known_offline() {
            lock(&self.conn).pending_profile = Some(fetch);
        }
        result
    }

    // --- Split begin/commit/fail for async fetchers (ext) ---
    // A host async fetch drives these steps itself: begin (marks
    // refreshing, issues token), fetch (host/network), then commit
    // (repository write; publication reloads and supersedes the
    // token) or fail with the token. Offline-known fetches are
    // gated before starting via `known_offline`.

    pub fn begin_lessons_refresh(&self) -> u64 {
        self.lessons.begin_refresh()
    }

    /// Gated begin for transport drivers: marks refreshing and, when
    /// known offline, immediately fails the query honestly (no
    /// retry offered — reconnect auto-retries) and returns Err so
    /// the driver stops without fetching. The decision is core's;
    /// the transport only sequences begin → fetch → commit/fail.
    pub fn begin_lessons_refresh_gated(&self) -> Result<u64, String> {
        let token = self.lessons.begin_refresh();
        if self.known_offline() {
            self.lessons
                .fail_refresh_no_retry(token, OFFLINE_MESSAGE.to_string());
            Err(OFFLINE_MESSAGE.to_string())
        } else {
            Ok(token)
        }
    }

    pub fn begin_profile_refresh_gated(&self) -> Result<u64, String> {
        let token = self.profile.begin_refresh();
        if self.known_offline() {
            self.profile
                .fail_refresh_no_retry(token, OFFLINE_MESSAGE.to_string());
            Err(OFFLINE_MESSAGE.to_string())
        } else {
            Ok(token)
        }
    }

    /// Report a failed async fetch/commit. Retry-eligible by the
    /// frozen rule (nothing usable exists): the same semantics the
    /// sync path gets from `fail_refresh`. Offline-gated begins
    /// above are the only no-retry failures (reconnect retries).
    pub fn fail_lessons_refresh(&self, token: u64, message: String) {
        self.lessons.fail_refresh(token, message);
    }

    pub fn commit_lessons(&self, lessons: Vec<Lesson>) -> AppResult<()> {
        Ok(self.repo.replace_lessons(&lessons)?)
    }

    pub fn begin_profile_refresh(&self) -> u64 {
        self.profile.begin_refresh()
    }

    pub fn fail_profile_refresh(&self, token: u64, message: String) {
        self.profile.fail_refresh(token, message);
    }

    pub fn commit_profile(&self, profile: Profile) -> AppResult<()> {
        Ok(self.repo.save_profile(&profile)?)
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
