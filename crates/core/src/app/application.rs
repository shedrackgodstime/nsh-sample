use crate::lock;
use crate::AppCore;
use crate::{
    Connectivity, DiagnosticCategory, DiagnosticEvent, DiagnosticOutcome, PushNotification,
    PushRegistrar,
};
use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
use sample_storage::Store;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub type RemoteFuture<T> = Pin<Box<dyn Future<Output = Result<T, String>>>>;

/// Application-facing remote data capability. Refresh policy stays
/// in the application, not in a particular host adapter.
pub trait RemoteData: Send + Sync + 'static {
    fn fetch_profile(&self) -> RemoteFuture<Profile>;
    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>>;
}

/// A refresh the async facade parked while offline-known: the
/// kind only (the fetch is re-issued on reconnect — futures do
/// not survive being stored the way sync closures do).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingRefresh {
    Profile,
    Lessons,
}

/// The application instance assembled for a host.
pub struct ApplicationWith<S: Store> {
    core: Arc<AppCore<S>>,
    remote: Arc<dyn RemoteData>,
    pending: Mutex<Vec<PendingRefresh>>,
}

impl<S: Store> ApplicationWith<S> {
    pub(crate) fn new(core: AppCore<S>, remote: Arc<dyn RemoteData>) -> Self {
        ApplicationWith {
            core: Arc::new(core),
            remote,
            pending: Mutex::new(Vec::new()),
        }
    }

    pub fn observe_session(&self) -> crate::ObservableQuery<Session> {
        self.core.observe_session()
    }

    pub fn observe_profile(&self) -> crate::ObservableQuery<Profile> {
        self.core.observe_profile()
    }

    pub fn observe_lessons(&self) -> crate::ObservableQuery<Vec<LessonView>> {
        self.core.observe_lessons()
    }

    pub fn observe_bookmarks(&self) -> crate::ObservableQuery<Vec<Bookmark>> {
        self.core.observe_bookmarks()
    }

    pub fn observe_copy(&self) -> crate::ObservableQuery<crate::UiCopy> {
        self.core.observe_copy()
    }

    pub fn connectivity(&self) -> crate::ObservableQuery<Connectivity> {
        self.core.connectivity()
    }

    pub fn observe_diagnostics(&self) -> crate::ObservableQuery<Vec<DiagnosticEvent>> {
        self.core.observe_diagnostics()
    }

    pub fn observe_push(&self) -> crate::ObservableQuery<crate::PushState> {
        self.core.observe_push()
    }

    pub fn observe_lesson(
        &self,
        lesson_id: &str,
    ) -> crate::ObservableQuery<LessonView> {
        self.core.observe_lesson(lesson_id)
    }

    /// Retry the session load (the session section's Retry intent).
    pub fn retry_session(&self) {
        self.core.reload_session()
    }

    pub fn push_token(&self) -> Option<String> {
        self.core.push_token()
    }

    pub fn push_registration_error(&self) -> Option<String> {
        self.core.push_registration_error()
    }

    pub fn last_push_press(&self) -> Option<PushNotification> {
        self.core.last_push_press()
    }

    pub fn last_push_notification(&self) -> Option<PushNotification> {
        self.core.last_push_notification()
    }

    /// Forward a connectivity fact to core. On an offline→online
    /// transition, returns the refreshes this facade parked while
    /// offline (drained exactly once) for the host to re-issue —
    /// the async counterpart of AppCore's deferred sync fetchers.
    pub fn set_connectivity(&self, connectivity: Connectivity) -> Vec<PendingRefresh> {
        let was_offline = self.core.known_offline();
        self.core.set_connectivity(connectivity.clone());
        if was_offline && connectivity.online {
            std::mem::take(&mut *lock(&self.pending))
        } else {
            Vec::new()
        }
    }

    fn mark_pending(&self, kind: PendingRefresh) {
        let mut pending = lock(&self.pending);
        if !pending.contains(&kind) {
            pending.push(kind);
        }
    }

    pub fn sign_in(&self, display_name: &str) -> crate::AppResult<()> {
        self.core.sign_in(display_name)
    }

    pub fn sign_out(&self) -> crate::AppResult<()> {
        self.core.sign_out()
    }

    pub fn save_profile(&self, name: &str) -> crate::AppResult<()> {
        self.core.rename_profile(name)
    }

    pub fn toggle_bookmark(&self, lesson_id: &str) -> crate::AppResult<bool> {
        self.core.toggle_bookmark(lesson_id)
    }

    pub async fn refresh_profile(&self) -> Result<(), String> {
        let core = self.core.clone();
        let started = Instant::now();
        core.record_diagnostic(
            DiagnosticCategory::Runtime,
            "refresh_profile",
            DiagnosticOutcome::Started,
            Vec::new(),
            None,
        );
        let (result, failed) = match core.begin_profile_refresh_gated() {
            // Offline-known (or lost the race with a connectivity
            // drop): the gated begin already failed the query
            // honestly with no manual retry; park the kind so
            // reconnect re-issues it — same deferral contract as
            // the sync path, through the facade TS actually uses.
            Err(_) => {
                self.mark_pending(PendingRefresh::Profile);
                (Ok(()), true)
            }
            Ok(token) => {
                let outcome = refresh::run(
                    token,
                    self.remote.fetch_profile(),
                    {
                        let core = core.clone();
                        move |profile| {
                            core.commit_profile(profile)
                                .map_err(|error| error.to_string())
                        }
                    },
                    move |token, message| core.fail_profile_refresh(token, message),
                )
                .await;
                let failed = outcome.is_err()
                    || matches!(outcome, Ok(refresh::Outcome::FetchFailed));
                (outcome.map(|_| ()), failed)
            }
        };
        self.core.record_diagnostic(
            DiagnosticCategory::Runtime,
            "refresh_profile",
            if failed {
                DiagnosticOutcome::Failed
            } else {
                DiagnosticOutcome::Succeeded
            },
            Vec::new(),
            Some(started.elapsed()),
        );
        result
    }

    pub async fn refresh_lessons(&self) -> Result<(), String> {
        let core = self.core.clone();
        let started = Instant::now();
        core.record_diagnostic(
            DiagnosticCategory::Runtime,
            "refresh_lessons",
            DiagnosticOutcome::Started,
            Vec::new(),
            None,
        );
        let (result, failed) = match core.begin_lessons_refresh_gated() {
            Err(_) => {
                self.mark_pending(PendingRefresh::Lessons);
                (Ok(()), true)
            }
            Ok(token) => {
                let outcome = refresh::run(
                    token,
                    self.remote.fetch_lessons(),
                    {
                        let core = core.clone();
                        move |lessons| {
                            core.commit_lessons(lessons)
                                .map_err(|error| error.to_string())
                        }
                    },
                    move |token, message| core.fail_lessons_refresh(token, message),
                )
                .await;
                let failed = outcome.is_err()
                    || matches!(outcome, Ok(refresh::Outcome::FetchFailed));
                (outcome.map(|_| ()), failed)
            }
        };
        self.core.record_diagnostic(
            DiagnosticCategory::Runtime,
            "refresh_lessons",
            if failed {
                DiagnosticOutcome::Failed
            } else {
                DiagnosticOutcome::Succeeded
            },
            Vec::new(),
            Some(started.elapsed()),
        );
        result
    }

    pub fn set_push_registrar(&self, registrar: Arc<dyn PushRegistrar>) {
        self.core.set_push_registrar(registrar);
    }

    pub fn register_push(&self) -> Result<(), String> {
        self.core.register_push()
    }

    pub fn on_push_token(&self, token: String) {
        self.core.on_push_token(token);
    }

    pub fn on_push_registration_failed(&self, message: String) {
        self.core.on_push_registration_failed(message);
    }

    pub fn on_push_press(&self, notification: PushNotification) {
        self.core.on_push_press(notification);
    }

    pub fn on_push_notification(&self, notification: PushNotification) {
        self.core.on_push_notification(notification);
    }
}

mod refresh {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Duration;

    /// How long one fetch may run before the refresh fails with a
    /// timeout error instead of leaving `refreshing` stuck forever.
    /// Panics were already isolated; hangs are now too.
    pub(super) const REFRESH_TIMEOUT: Duration = Duration::from_secs(30);

    /// Deterministic refresh outcome (diagnostics and deferral
    /// decisions read this, never a racy snapshot re-read).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Outcome {
        Committed,
        FetchFailed,
    }

    /// Race `fut` against a timer (no runtime assumed: the timer
    /// thread wakes the task). A timeout is an ordinary fetch
    /// failure with an honest message.
    pub(super) async fn with_timeout<Fut, T>(fut: Fut, timeout: Duration) -> Result<T, String>
    where
        Fut: Future<Output = Result<T, String>>,
    {
        let mut fut: Pin<Box<Fut>> = Box::pin(fut);
        let mut delay: Pin<Box<futures_timer::Delay>> =
            Box::pin(futures_timer::Delay::new(timeout));
        std::future::poll_fn(|cx: &mut Context<'_>| match fut.as_mut().poll(cx) {
            Poll::Ready(value) => Poll::Ready(value),
            Poll::Pending => match delay.as_mut().poll(cx) {
                Poll::Ready(()) => Poll::Ready(Err(format!(
                    "refresh timed out after {}s",
                    timeout.as_secs()
                ))),
                Poll::Pending => Poll::Pending,
            },
        })
        .await
    }

    pub(super) async fn run<T, Fut, Commit, Fail>(
        token: u64,
        fetch: Fut,
        commit: Commit,
        fail: Fail,
    ) -> Result<Outcome, String>
    where
        Fut: Future<Output = Result<T, String>>,
        Commit: FnOnce(T) -> Result<(), String>,
        Fail: FnOnce(u64, String),
    {
        match with_timeout(fetch, REFRESH_TIMEOUT).await {
            Ok(value) => match commit(value) {
                Ok(()) => Ok(Outcome::Committed),
                Err(message) => {
                    fail(token, message.clone());
                    Err(message)
                }
            },
            Err(message) => {
                fail(token, message);
                Ok(Outcome::FetchFailed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::refresh;
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::time::Duration;

    struct ParkingWaker(std::thread::Thread);

    impl Wake for ParkingWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(ParkingWaker(std::thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::park_timeout(Duration::from_millis(5)),
            }
        }
    }

    #[test]
    fn timeout_fires_for_a_never_returning_fetch() {
        let result = block_on(refresh::with_timeout(
            std::future::pending::<Result<(), String>>(),
            Duration::from_millis(20),
        ));
        assert_eq!(result, Err("refresh timed out after 0s".to_string()));
    }

    #[test]
    fn fast_fetch_wins_the_race() {
        let result = block_on(refresh::with_timeout(
            async { Ok::<u32, String>(7) },
            Duration::from_secs(30),
        ));
        assert_eq!(result, Ok(7));
    }
}
