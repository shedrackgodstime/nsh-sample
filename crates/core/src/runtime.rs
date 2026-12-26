//! Background runtime operations: refreshes and imports. The fetcher
//! is supplied by the caller (network on the other device); it
//! returns the fetched value or an honest message. Success commits
//! through the repository (dependents update via the bus); failure
//! touches no stored data and is reported only on that query, with
//! its previous data retained.
//!
//! Connectivity port: when the host has reported offline, refreshes
//! do not call the fetcher at all — the query is deferred with a
//! typed offline problem and the fetcher is deferred until
//! `set_connectivity` reports a route again (see `ports.rs`).
//! Snapshot problems are typed (`app_model::query::Problem`); raw
//! fetch/commit messages go to the caller and the diagnostics
//! feed, never into snapshots.

use crate::{AppCore, AppError, AppResult, BookmarksQuery, DataKey, lock, panic_message};
use app_model::query::{ObservableQuery, Problem, Recovery};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::Store;
use std::collections::HashSet;
use std::sync::Arc;

/// The one offline message every refresh path reports to its
/// caller. Snapshots carry the typed problem instead.
pub(crate) const OFFLINE_MESSAGE: &str = "offline: no network route";

/// Typed deferral for a failed/deferred refresh, by what the
/// query currently holds: usable data → `RefreshDeferred`;
/// otherwise `LoadDeferred`. Recovery is automatic (reconnect
/// retries parked fetchers; a later manual refresh re-issues).
fn failure_problem<T: Clone + PartialEq + Send + Sync + 'static>(
    query: &ObservableQuery<T>,
) -> (Problem, Recovery) {
    if query.snapshot().has_usable_data() {
        (Problem::RefreshDeferred, Recovery::AutoWhenOnline)
    } else {
        (Problem::LoadDeferred, Recovery::AutoWhenOnline)
    }
}

fn offline_problem<T: Clone + PartialEq + Send + Sync + 'static>(
    query: &ObservableQuery<T>,
) -> (Problem, Recovery) {
    if query.snapshot().has_usable_data() {
        (Problem::RefreshDeferred, Recovery::AutoWhenOnline)
    } else {
        (Problem::OfflineNoLocalData, Recovery::AutoWhenOnline)
    }
}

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
            let (problem, recovery) = offline_problem(&self.lessons);
            self.lessons.defer_refresh(token, problem, recovery);
            return Ok(());
        }
        // Manual token flow: fetch/commit speak in raw lessons; the
        // query publishes joined LessonViews on the commit's
        // publication (which supersedes the token). Panic policy
        // identical to the query manager's.
        let token = self.lessons.begin_refresh();
        let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch())) {
            Ok(r) => r,
            Err(p) => Err(format!("refresh fetch panicked: {}", panic_message(&p))),
        };
        let result = match fetched {
            Ok(raw) => match self.repo.replace_lessons(&raw) {
                Ok(()) => {
                    self.obs.load(&self.lessons);
                    Ok(())
                }
                Err(e) => {
                    let msg = e.to_string();
                    let (problem, recovery) = failure_problem(&self.lessons);
                    self.lessons.defer_refresh(token, problem, recovery);
                    Err(AppError::CommitFailed(msg))
                }
            },
            Err(_) => {
                let (problem, recovery) = failure_problem(&self.lessons);
                self.lessons.defer_refresh(token, problem, recovery);
                Ok(())
            }
        };
        // Ended deferred while (now) offline: retry on reconnect.
        if self.lessons.snapshot().problem != Problem::None && self.known_offline() {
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
            let (problem, recovery) = offline_problem(&self.profile);
            self.profile.defer_refresh(token, problem, recovery);
            return Ok(());
        }
        let token = self.profile.begin_refresh();
        let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch())) {
            Ok(r) => r,
            Err(p) => Err(format!("refresh fetch panicked: {}", panic_message(&p))),
        };
        let result = match fetched {
            Ok(value) => match self.repo.save_profile(&value) {
                Ok(()) => Ok(()),
                Err(e) => {
                    let (problem, recovery) = failure_problem(&self.profile);
                    self.profile.defer_refresh(token, problem, recovery);
                    Err(AppError::CommitFailed(e.to_string()))
                }
            },
            Err(_) => {
                let (problem, recovery) = failure_problem(&self.profile);
                self.profile.defer_refresh(token, problem, recovery);
                Ok(())
            }
        };
        if self.profile.snapshot().problem != Problem::None && self.known_offline() {
            lock(&self.conn).pending_profile = Some(fetch);
        }
        result
    }

    // --- Split begin/commit/fail for async fetchers (ext) ---
    // A host async fetch drives these steps itself: begin (marks
    // refreshing, issues token), fetch (host/network), then commit
    // (repository write; publication reloads and supersedes the
    // token) or defer with the token. Offline-known fetches are
    // gated before starting via `known_offline`.

    pub fn begin_lessons_refresh(&self) -> u64 {
        self.lessons.begin_refresh()
    }

    /// Gated begin for transport drivers: marks refreshing and, when
    /// known offline, immediately defers the query honestly (typed
    /// offline problem, auto-recovery — reconnect retries parked
    /// refreshes) and returns Err so the driver stops without
    /// fetching. The decision is core's; the transport only
    /// sequences begin → fetch → commit/defer.
    pub fn begin_lessons_refresh_gated(&self) -> Result<u64, String> {
        let token = self.lessons.begin_refresh();
        if self.known_offline() {
            let (problem, recovery) = offline_problem(&self.lessons);
            self.lessons.defer_refresh(token, problem, recovery);
            Err(OFFLINE_MESSAGE.to_string())
        } else {
            Ok(token)
        }
    }

    pub fn begin_profile_refresh_gated(&self) -> Result<u64, String> {
        let token = self.profile.begin_refresh();
        if self.known_offline() {
            let (problem, recovery) = offline_problem(&self.profile);
            self.profile.defer_refresh(token, problem, recovery);
            Err(OFFLINE_MESSAGE.to_string())
        } else {
            Ok(token)
        }
    }

    /// Report a failed async fetch/commit under `token`. The raw
    /// `message` is not published (snapshots carry typed problems
    /// only); callers surface it via their own result/diagnostics.
    /// Dropped if the token was superseded by a newer commit.
    pub fn fail_lessons_refresh(&self, token: u64, _message: String) {
        let (problem, recovery) = failure_problem(&self.lessons);
        self.lessons.defer_refresh(token, problem, recovery);
    }

    pub fn commit_lessons(&self, lessons: Vec<Lesson>) -> AppResult<()> {
        Ok(self.repo.replace_lessons(&lessons)?)
    }

    pub fn begin_profile_refresh(&self) -> u64 {
        self.profile.begin_refresh()
    }

    pub fn fail_profile_refresh(&self, token: u64, _message: String) {
        let (problem, recovery) = failure_problem(&self.profile);
        self.profile.defer_refresh(token, problem, recovery);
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
        self.repo
            .transact(vec![DataKey::Lessons, DataKey::Bookmarks], |store| {
                store.put_lessons(&lessons)?;
                store.put_bookmarks(&kept)
            })?;
        Ok(())
    }
}
