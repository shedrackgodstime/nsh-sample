use crate::AppCore;
use crate::lock;
use crate::{
    Connectivity, DiagnosticOutcome, EvidenceKind, EvidenceRecord, PushNotification, PushRegistrar,
};
use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
use sample_storage::Store;
use app_model::ui::{
    FieldError, FieldKind, FieldModel, FieldValue, FormModel, FormOutcome, IntentOutcome,
    RowView, SectionRenderModel, section_render_model,
};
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
    /// Sample preference toggles backing the generic settings form.
    preferences: Mutex<std::collections::HashMap<String, bool>>,
}

impl<S: Store> ApplicationWith<S> {
    pub(crate) fn new(core: AppCore<S>, remote: Arc<dyn RemoteData>) -> Self {
        let mut preferences = std::collections::HashMap::new();
        preferences.insert("notifications".to_string(), true);
        preferences.insert("digest".to_string(), false);
        ApplicationWith {
            core: Arc::new(core),
            remote,
            pending: Mutex::new(Vec::new()),
            preferences: Mutex::new(preferences),
        }
    }

    /// Generic form definition for a form id (`"login"`, `"profile"`,
    /// `"settings"`), or `None` for an unknown id. Field values are
    /// seeded from core state; hosts never invent initial values.
    pub fn form_model(&self, form_id: &str) -> Option<FormModel> {
        match form_id {
            "login" => Some(FormModel {
                id: "login".to_string(),
                fields: vec![
                    text_field("name", FieldKind::Text, ""),
                    text_field("password", FieldKind::Password, ""),
                ],
            }),
            "profile" => {
                let initial = self
                    .core
                    .observe_profile()
                    .snapshot()
                    .data
                    .map(|profile| profile.name)
                    .unwrap_or_default();
                Some(FormModel {
                    id: "profile".to_string(),
                    fields: vec![text_field("name", FieldKind::Text, &initial)],
                })
            }
            "settings" => {
                let prefs = lock(&self.preferences);
                Some(FormModel {
                    id: "settings".to_string(),
                    fields: vec![
                        toggle_field("notifications", prefs.get("notifications").copied().unwrap_or(false)),
                        toggle_field("digest", prefs.get("digest").copied().unwrap_or(false)),
                    ],
                })
            }
            _ => None,
        }
    }

    /// Submit a generic form. Validation lives here in core:
    /// per-field errors are returned typed, never invented by hosts.
    pub fn submit_form(
        &self,
        form_id: &str,
        values: &[(String, FieldValue)],
    ) -> FormOutcome {
        match form_id {
            "login" => {
                let name = text_value(values, "name");
                let password = text_value(values, "password");
                let mut errors = Vec::new();
                if name.trim().is_empty() {
                    errors.push(FieldError {
                        field_id: "name".to_string(),
                        message_key: "name must not be empty".to_string(),
                    });
                }
                if password.is_empty() {
                    errors.push(FieldError {
                        field_id: "password".to_string(),
                        message_key: "password must not be empty".to_string(),
                    });
                }
                if !errors.is_empty() {
                    return FormOutcome::with_errors(errors);
                }
                FormOutcome::from_intent(intent_outcome(self.core.sign_in(name.trim())))
            }
            "profile" => {
                let name = text_value(values, "name");
                if name.trim().is_empty() {
                    return FormOutcome::with_errors(vec![FieldError {
                        field_id: "name".to_string(),
                        message_key: "name must not be empty".to_string(),
                    }]);
                }
                FormOutcome::from_intent(intent_outcome(self.core.rename_profile(name.trim())))
            }
            _ => FormOutcome::failed(),
        }
    }

    /// Commit one generic field immediately (settings pattern:
    /// no submit step). Unknown targets fail typed, never panic.
    pub fn set_field(
        &self,
        form_id: &str,
        field_id: &str,
        value: FieldValue,
    ) -> FormOutcome {
        if form_id == "settings" {
            if let FieldValue::Bool(on) = value {
                let mut prefs = lock(&self.preferences);
                if prefs.contains_key(field_id) {
                    prefs.insert(field_id.to_string(), on);
                    return FormOutcome::success();
                }
            }
        }
        FormOutcome::failed()
    }

    /// Current generic render model for a section id (`"profile"`,
    /// `"lessons"`, `"bookmarks"`), or `None` for an unknown id.
    /// Hosts render this without knowing domain data types; new
    /// sections are added here in core, never in the host adapter.
    pub fn section_model(&self, id: &str) -> Option<SectionRenderModel> {
        if let Some(lesson_id) = id.strip_prefix("lesson:") {
            return Some(lesson_detail_model(
                &self.core.observe_lessons().snapshot(),
                lesson_id,
            ));
        }
        match id {
            "session" => Some(session_section_model(&self.core.observe_session().snapshot())),
            "profile" => Some(profile_section_model(&self.core.observe_profile().snapshot())),
            "lessons" => Some(lessons_section_model(&self.core.observe_lessons().snapshot())),
            "bookmarks" => Some(bookmarks_section_model(
                &self.core.observe_bookmarks().snapshot(),
            )),
            _ => None,
        }
    }

    /// Submit a generic one-field form (opaque form id + typed
    /// value) and return its typed, user-safe outcome. Unknown
    /// forms fail typed, never panic.
    pub fn run_text_form(&self, form_id: &str, value: &str) -> IntentOutcome {
        match form_id {
            "login" => intent_outcome(self.core.sign_in(value)),
            "rename" => intent_outcome(self.core.rename_profile(value)),
            _ => IntentOutcome::failed(),
        }
    }

    /// Subscribe to a section's generic render model. The listener
    /// is replayed the current model, then receives every change.
    /// Returns `None` for an unknown id; drop the returned handle
    /// (on this thread) to unsubscribe.
    pub fn subscribe_section(
        &self,
        id: &str,
        listener: impl Fn(SectionRenderModel) + 'static,
    ) -> Option<SectionSubscription> {
        if let Some(lesson_id) = id.strip_prefix("lesson:") {
            let lesson_id = lesson_id.to_string();
            return Some(SectionSubscription {
                inner: SectionSubscriptionInner::Lessons(
                    self.core.observe_lessons().subscribe_local(
                        move |state| listener(lesson_detail_model(state, &lesson_id)),
                    ),
                ),
            });
        }
        match id {
            "session" => Some(SectionSubscription {
                inner: SectionSubscriptionInner::Session(
                    self.core
                        .observe_session()
                        .subscribe_local(move |state| listener(session_section_model(state))),
                ),
            }),
            "profile" => Some(SectionSubscription {
                inner: SectionSubscriptionInner::Profile(
                    self.core
                        .observe_profile()
                        .subscribe_local(move |state| listener(profile_section_model(state))),
                ),
            }),
            "lessons" => Some(SectionSubscription {
                inner: SectionSubscriptionInner::Lessons(
                    self.core
                        .observe_lessons()
                        .subscribe_local(move |state| listener(lessons_section_model(state))),
                ),
            }),
            "bookmarks" => Some(SectionSubscription {
                inner: SectionSubscriptionInner::Bookmarks(
                    self.core.observe_bookmarks().subscribe_local(
                        move |state| listener(bookmarks_section_model(state)),
                    ),
                ),
            }),
            _ => None,
        }
    }

    /// Dispatch one generic row intent (opaque action id produced
    /// by [`Self::section_model`] rows) and return its typed,
    /// user-safe outcome. Unknown actions fail typed, never panic.
    pub fn run_section_action(&self, action_id: &str) -> IntentOutcome {
        if let Some(lesson_id) = action_id.strip_prefix("toggle_bookmark:") {
            return match self.core.toggle_bookmark(lesson_id) {
                Ok(_) => IntentOutcome::success(),
                Err(error) => intent_outcome_from_error(error),
            };
        }
        IntentOutcome::failed()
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

    pub fn observe_diagnostics(&self) -> crate::ObservableQuery<Vec<EvidenceRecord>> {
        self.core.observe_diagnostics()
    }

    pub fn observe_push(&self) -> crate::ObservableQuery<crate::PushState> {
        self.core.observe_push()
    }

    pub fn observe_lesson(&self, lesson_id: &str) -> crate::ObservableQuery<LessonView> {
        self.core.observe_lesson(lesson_id)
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
            "runtime",
            "refresh_profile",
            EvidenceKind::Transition,
            None,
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
                let failed =
                    outcome.is_err() || matches!(outcome, Ok(refresh::Outcome::FetchFailed));
                (outcome.map(|_| ()), failed)
            }
        };
        self.core.record_diagnostic(
            "runtime",
            "refresh_profile",
            EvidenceKind::Outcome,
            Some(if failed {
                DiagnosticOutcome::Failed
            } else {
                DiagnosticOutcome::Succeeded
            }),
            Vec::new(),
            Some(started.elapsed()),
        );
        result
    }

    pub async fn refresh_lessons(&self) -> Result<(), String> {
        let core = self.core.clone();
        let started = Instant::now();
        core.record_diagnostic(
            "runtime",
            "refresh_lessons",
            EvidenceKind::Transition,
            None,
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
                let failed =
                    outcome.is_err() || matches!(outcome, Ok(refresh::Outcome::FetchFailed));
                (outcome.map(|_| ()), failed)
            }
        };
        self.core.record_diagnostic(
            "runtime",
            "refresh_lessons",
            EvidenceKind::Outcome,
            Some(if failed {
                DiagnosticOutcome::Failed
            } else {
                DiagnosticOutcome::Succeeded
            }),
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

/// Example host implementation: forwards the generic [`UiHost`]
/// surface to this sample application's inherent facade methods.
/// A real application implements the same trait over its own
/// facade; frozen hosts depend on the trait only.
impl<S: Store> app_model::ui::UiHost for ApplicationWith<S> {
    fn section_model(&self, id: &str) -> Option<SectionRenderModel> {
        ApplicationWith::section_model(self, id)
    }

    fn subscribe_section(
        &self,
        id: &str,
        listener: Box<dyn Fn(SectionRenderModel)>,
    ) -> Option<Box<dyn std::any::Any>> {
        ApplicationWith::subscribe_section(self, id, move |model| listener(model))
            .map(|subscription| Box::new(subscription) as Box<dyn std::any::Any>)
    }

    fn run_section_action(&self, action_id: &str) -> IntentOutcome {
        ApplicationWith::run_section_action(self, action_id)
    }

    fn form_model(&self, form_id: &str) -> Option<FormModel> {
        ApplicationWith::form_model(self, form_id)
    }

    fn submit_form(&self, form_id: &str, values: &[(String, FieldValue)]) -> FormOutcome {
        ApplicationWith::submit_form(self, form_id, values)
    }

    fn set_field(
        &self,
        form_id: &str,
        field_id: &str,
        value: FieldValue,
    ) -> FormOutcome {
        ApplicationWith::set_field(self, form_id, field_id, value)
    }
}

/// Live handle for a [`ApplicationWith::subscribe_section`]
/// subscription. Dropping it (on the subscribing thread)
/// unsubscribes.
pub struct SectionSubscription {
    inner: SectionSubscriptionInner,
}

enum SectionSubscriptionInner {
    Session(crate::LocalSubscription<Session>),
    Profile(crate::LocalSubscription<Profile>),
    Lessons(crate::LocalSubscription<Vec<LessonView>>),
    Bookmarks(crate::LocalSubscription<Vec<Bookmark>>),
}

fn text_field(id: &str, kind: FieldKind, value: &str) -> FieldModel {
    FieldModel {
        id: id.to_string(),
        kind,
        value: FieldValue::Text(value.to_string()),
        options: Vec::new(),
    }
}

fn toggle_field(id: &str, on: bool) -> FieldModel {
    FieldModel {
        id: id.to_string(),
        kind: FieldKind::Toggle,
        value: FieldValue::Bool(on),
        options: Vec::new(),
    }
}

fn text_value(values: &[(String, FieldValue)], field_id: &str) -> String {
    values
        .iter()
        .find(|(id, _)| id == field_id)
        .map(|(_, value)| match value {
            FieldValue::Text(text) => text.clone(),
            FieldValue::Bool(_) => String::new(),
        })
        .unwrap_or_default()
}

/// Map a facade result to the generic typed intent outcome.
/// TS/hosts never see raw error strings beyond core-owned
/// user-safe validation messages.
fn intent_outcome<T>(result: crate::AppResult<T>) -> IntentOutcome {
    match result {
        Ok(_) => IntentOutcome::success(),
        Err(error) => intent_outcome_from_error(error),
    }
}

fn intent_outcome_from_error(error: crate::AppError) -> IntentOutcome {
    match error {
        crate::AppError::Validation(msg) => IntentOutcome::inline_fix(msg),
        crate::AppError::NotSignedIn => {
            IntentOutcome::inline_fix(crate::AppError::NotSignedIn.to_string())
        }
        crate::AppError::LessonNotFound(_) => IntentOutcome::stale_ignored(),
        _ => IntentOutcome::failed(),
    }
}

fn session_section_model(state: &crate::QueryState<Session>) -> SectionRenderModel {
    let rows = state
        .data
        .as_ref()
        .map(|session| {
            vec![RowView {
                id: "session:name".to_string(),
                text: session.display_name.clone(),
                action_id: None,
                action_label: None,
                nav_id: None,
            }]
        })
        .unwrap_or_default();
    section_render_model(state, rows)
}

fn profile_section_model(
    state: &crate::QueryState<Profile>,
) -> SectionRenderModel {
    let rows = state
        .data
        .as_ref()
        .map(|profile| {
            vec![RowView {
                id: "profile:name".to_string(),
                text: profile.name.clone(),
                action_id: None,
                action_label: None,
                nav_id: None,
            }]
        })
        .unwrap_or_default();
    section_render_model(state, rows)
}

fn lessons_section_model(
    state: &crate::QueryState<Vec<LessonView>>,
) -> SectionRenderModel {
    let rows = state
        .data
        .as_ref()
        .map(|lessons| {
            lessons
                .iter()
                .map(|lesson| RowView {
                    id: lesson.lesson.id.clone(),
                    text: lesson.lesson.title.clone(),
                    action_id: Some(format!("toggle_bookmark:{}", lesson.lesson.id)),
                    nav_id: Some(format!("lesson:{}", lesson.lesson.id)),
                    action_label: Some(if lesson.bookmarked {
                        "Remove".to_string()
                    } else {
                        "Bookmark".to_string()
                    }),
                })
                .collect()
        })
        .unwrap_or_default();
    section_render_model(state, rows)
}

fn lesson_detail_model(
    state: &crate::QueryState<Vec<LessonView>>,
    lesson_id: &str,
) -> SectionRenderModel {
    let rows = state
        .data
        .as_ref()
        .and_then(|lessons| lessons.iter().find(|l| l.lesson.id == lesson_id))
        .map(|lesson| {
            vec![
                RowView {
                    id: lesson.lesson.id.clone(),
                    text: lesson.lesson.title.clone(),
                    action_id: None,
                    action_label: None,
                    nav_id: None,
                },
                RowView {
                    id: format!("{}:detail", lesson.lesson.id),
                    text: format!("Detail for {}", lesson.lesson.title),
                    action_id: None,
                    action_label: None,
                    nav_id: None,
                },
            ]
        })
        .unwrap_or_default();
    section_render_model(state, rows)
}

fn bookmarks_section_model(
    state: &crate::QueryState<Vec<Bookmark>>,
) -> SectionRenderModel {
    let rows = state
        .data
        .as_ref()
        .map(|bookmarks| {
            bookmarks
                .iter()
                .map(|bookmark| RowView {
                    id: bookmark.lesson_id.clone(),
                    text: bookmark.lesson_id.clone(),
                    action_id: None,
                    action_label: None,
                    nav_id: None,
                })
                .collect()
        })
        .unwrap_or_default();
    section_render_model(state, rows)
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
