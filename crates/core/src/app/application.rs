use crate::AppCore;
use crate::{
    Connectivity, DiagnosticCategory, DiagnosticEvent, DiagnosticOutcome, PushNotification,
    PushRegistrar,
};
use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
use sample_storage::Store;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

pub type RemoteFuture<T> = Pin<Box<dyn Future<Output = Result<T, String>>>>;

/// Application-facing remote data capability. Refresh policy stays
/// in the application, not in a particular host adapter.
pub trait RemoteData: Send + Sync + 'static {
    fn fetch_profile(&self) -> RemoteFuture<Profile>;
    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>>;
}

/// The application instance assembled for a host.
pub struct ApplicationWith<S: Store> {
    core: Arc<AppCore<S>>,
    remote: Arc<dyn RemoteData>,
}

impl<S: Store> ApplicationWith<S> {
    pub(crate) fn new(core: AppCore<S>, remote: Arc<dyn RemoteData>) -> Self {
        ApplicationWith {
            core: Arc::new(core),
            remote,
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

    pub fn connectivity(&self) -> crate::ObservableQuery<Connectivity> {
        self.core.connectivity()
    }

    pub fn observe_diagnostics(&self) -> crate::ObservableQuery<Vec<DiagnosticEvent>> {
        self.core.observe_diagnostics()
    }

    pub fn set_connectivity(&self, connectivity: Connectivity) {
        self.core.set_connectivity(connectivity);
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
        let result = refresh::run(
            core.begin_profile_refresh_gated(),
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
        let failed = result.is_err() || self.core.observe_profile().snapshot().error.is_some();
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
        let result = refresh::run(
            core.begin_lessons_refresh_gated(),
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
        let failed = result.is_err() || self.core.observe_lessons().snapshot().error.is_some();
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

    pub(super) async fn run<T, Fut, Commit, Fail>(
        begin: Result<u64, String>,
        fetch: Fut,
        commit: Commit,
        fail: Fail,
    ) -> Result<(), String>
    where
        Fut: Future<Output = Result<T, String>>,
        Commit: FnOnce(T) -> Result<(), String>,
        Fail: FnOnce(u64, String),
    {
        let token = match begin {
            Ok(token) => token,
            Err(_) => return Ok(()),
        };

        match fetch.await {
            Ok(value) => match commit(value) {
                Ok(()) => Ok(()),
                Err(message) => {
                    fail(token, message.clone());
                    Err(message)
                }
            },
            Err(message) => {
                fail(token, message);
                Ok(())
            }
        }
    }
}
