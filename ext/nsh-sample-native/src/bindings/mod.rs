//! The TSX-facing binding surface: snapshot forwarding and calls to
//! the Rust application API. Application workflows live in core modules.

use crate::NativeApp;

use crate::platform;
use crate::snapshots::{
    ActionOutcome, ActionOutcomeKind, BookmarksSnapshot, ConnectivitySnapshot,
    DiagnosticsSnapshot, LessonsSnapshot, ProfileSnapshot, PushSnapshot, SessionSnapshot,
    bookmarks_snapshot, connectivity_snapshot, diagnostics_snapshot, lessons_snapshot,
    profile_snapshot, push_snapshot, session_snapshot,
};
use nsh_core::prelude::*;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The one outcome mapping every intent follows. TS never sees a raw
/// error string: core-owned copy crosses verbatim only where core
/// states a user-safe rule/message; anything else is a calm typed
/// failure and the Rust ActionNotice fallback speaks.
fn outcome<T>(r: Result<T, sample_core::app::AppError>) -> ActionOutcome {
    use sample_core::app::AppError;
    match r {
        Ok(_) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: None,
        },
        Err(AppError::Validation(msg)) => ActionOutcome {
            kind: ActionOutcomeKind::InlineFix,
            message_key: Some(msg),
            value: None,
        },
        Err(AppError::NotSignedIn) => ActionOutcome {
            kind: ActionOutcomeKind::InlineFix,
            message_key: Some(AppError::NotSignedIn.to_string()),
            value: None,
        },
        Err(AppError::LessonNotFound(_)) => ActionOutcome {
            kind: ActionOutcomeKind::StaleIgnored,
            message_key: None,
            value: None,
        },
        Err(AppError::CommitFailed(_)
        | AppError::QueryFailed(_)
        | AppError::Repo(_)) => ActionOutcome {
            kind: ActionOutcomeKind::Failed,
            message_key: None,
            value: None,
        },
    }
}

/// Async facade paths still report `Result<(), String>` inside core
/// (disposable sample core); the boundary drops the string — detail
/// lives in diagnostics, TS receives only the typed outcome.
fn outcome_str(r: Result<(), String>) -> ActionOutcome {
    match r {
        Ok(()) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: None,
        },
        Err(_) => ActionOutcome {
            kind: ActionOutcomeKind::Failed,
            message_key: None,
            value: None,
        },
    }
}

fn outcome_bool(r: Result<bool, sample_core::app::AppError>) -> ActionOutcome {
    match r {
        Ok(v) => ActionOutcome {
            kind: ActionOutcomeKind::Success,
            message_key: None,
            value: Some(v),
        },
        Err(e) => outcome::<bool>(Err(e)),
    }
}

/// The one subscription path every section follows: subscribe to a
/// core query, convert each snapshot, post it to TS. Sections add
/// no variations of this — `check-boundaries.sh` enforces that this
/// helper is the only `subscribe_local` call site in this file.
fn subscribe_section<T, S>(
    query: sample_core::app::ObservableQuery<T>,
    convert: fn(&sample_core::app::QueryState<T>) -> S,
    listener: Callback<S>,
) -> Stop
where
    T: Clone + PartialEq + Send + Sync + 'static,
    S: JsValue + 'static,
{
    let sub = query.subscribe_local(move |state| listener.post(convert(state)));
    Stop::new(move || drop(sub))
}

#[class]
impl NativeApp {
    /// A new Rust-owned action runner for one action lifecycle.
    pub fn new_action(&self) -> crate::components::action_runner::ActionRunner {
        crate::components::action_runner::ActionRunner::new()
    }

    /// Creates the Rust application and installs NSH host capabilities.
    pub fn new() -> Self {
        NativeApp {
            app: crate::host::install(),
            connectivity_started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Subscribes to session snapshots; see `on_profile`.
    pub fn on_session(&mut self, listener: Callback<SessionSnapshot>) -> Stop {
        subscribe_section(self.app.observe_session(), session_snapshot, listener)
    }

    /// Subscribes to profile snapshots. The listener is replayed the
    /// current snapshot, then receives every change. The returned
    /// stop function unsubscribes.
    pub fn on_profile(&mut self, listener: Callback<ProfileSnapshot>) -> Stop {
        subscribe_section(self.app.observe_profile(), profile_snapshot, listener)
    }

    /// Subscribes to lessons snapshots; see `on_profile`.
    pub fn on_lessons(&mut self, listener: Callback<LessonsSnapshot>) -> Stop {
        subscribe_section(self.app.observe_lessons(), lessons_snapshot, listener)
    }

    /// Subscribes to bookmarks snapshots; see `on_profile`.
    pub fn on_bookmarks(&mut self, listener: Callback<BookmarksSnapshot>) -> Stop {
        subscribe_section(self.app.observe_bookmarks(), bookmarks_snapshot, listener)
    }

    /// Subscribes to the bounded, redacted application diagnostics feed.
    pub fn on_diagnostics(&mut self, listener: Callback<DiagnosticsSnapshot>) -> Stop {
        subscribe_section(
            self.app.observe_diagnostics(),
            diagnostics_snapshot,
            listener,
        )
    }

    /// Subscribes to connectivity snapshots, and starts reporting
    /// NSH's reactive `network()` fact into the application on first use.
    /// Async because starting the reporting effect needs a reactive
    /// runtime, which a plain sync call does not have (creating it
    /// there panics: "no reactive runtime"). Returns a promise in TS.
    pub async fn on_connectivity(
        this: Instance<Self>,
        listener: Callback<ConnectivitySnapshot>,
    ) -> Stop {
        this.with(|app| {
            let facade = app.app.clone();
            platform::connectivity::start_reporting(
                app.app.clone(),
                &app.connectivity_started,
                move |pending| {
                    for kind in pending {
                        let facade = facade.clone();
                        spawn(async move {
                            let _ = match kind {
                                sample_core::app::PendingRefresh::Profile => {
                                    facade.refresh_profile().await
                                }
                                sample_core::app::PendingRefresh::Lessons => {
                                    facade.refresh_lessons().await
                                }
                            };
                        });
                    }
                },
            );
            subscribe_section(app.app.connectivity(), connectivity_snapshot, listener)
        })
    }

    /// Current session snapshot, synchronously; see `initial_profile`.
    pub fn initial_session(&self) -> SessionSnapshot {
        session_snapshot(&self.app.observe_session().snapshot())
    }

    /// Subscribes to push-state snapshots; see `on_profile`.
    pub fn on_push(&mut self, listener: Callback<PushSnapshot>) -> Stop {
        subscribe_section(self.app.observe_push(), push_snapshot, listener)
    }

    /// Current push snapshot, synchronously; see `initial_profile`.
    pub fn initial_push(&self) -> PushSnapshot {
        push_snapshot(&self.app.observe_push().snapshot())
    }

    /// Signs in with a display name (placeholder auth: validates
    /// and stores the session; real auth arrives behind a port).
    pub fn sign_in(&mut self, name: String) -> ActionOutcome {
        outcome(self.app.sign_in(&name))
    }

    /// Signs out: clears the stored session.
    pub fn sign_out(&mut self) -> ActionOutcome {
        outcome(self.app.sign_out())
    }

    /// Saves the profile name; resolves when committed locally.
    /// On failure the application error is returned unchanged.
    pub fn save_profile(&mut self, name: String) -> ActionOutcome {
        outcome(self.app.save_profile(&name))
    }

    /// Toggles a lesson's bookmark; the direction decision is
    /// application policy's. Returns the new bookmarked state.
    pub fn toggle_bookmark(&mut self, lesson_id: String) -> ActionOutcome {
        outcome_bool(self.app.toggle_bookmark(&lesson_id))
    }

    /// Current profile snapshot, synchronously (seeds the TS mirror
    /// with a real application snapshot — TS never fabricates one).
    pub fn initial_profile(&self) -> ProfileSnapshot {
        profile_snapshot(&self.app.observe_profile().snapshot())
    }

    /// Current lessons snapshot, synchronously; see `initial_profile`.
    pub fn initial_lessons(&self) -> LessonsSnapshot {
        lessons_snapshot(&self.app.observe_lessons().snapshot())
    }

    /// Current bookmarks snapshot, synchronously; see `initial_profile`.
    pub fn initial_bookmarks(&self) -> BookmarksSnapshot {
        bookmarks_snapshot(&self.app.observe_bookmarks().snapshot())
    }

    /// Current application diagnostics snapshot.
    pub fn initial_diagnostics(&self) -> DiagnosticsSnapshot {
        diagnostics_snapshot(&self.app.observe_diagnostics().snapshot())
    }

    /// Diagnostics are enabled only in debug builds.
    pub fn diagnostics_enabled(&self) -> bool {
        cfg!(debug_assertions)
    }

    /// Current connectivity snapshot, synchronously; see `initial_profile`.
    pub fn initial_connectivity(&self) -> ConnectivitySnapshot {
        connectivity_snapshot(&self.app.connectivity().snapshot())
    }

    /// Refreshes the profile through the application use case.
    pub async fn refresh_profile(this: Instance<Self>) -> ActionOutcome {
        let app = this.with(|a| a.app.clone());
        outcome_str(app.refresh_profile().await)
    }

    /// Refreshes lessons through the application use case.
    pub async fn refresh_lessons(this: Instance<Self>) -> ActionOutcome {
        let app = this.with(|a| a.app.clone());
        outcome_str(app.refresh_lessons().await)
    }

    /// Starts push registration with the platform push service.
    /// The token arrives asynchronously via the application push event.
    /// Async for the same reason as `on_connectivity`: the
    /// registrar spawns a task, which needs a reactive runtime.
    pub async fn register_push(this: Instance<Self>) -> ActionOutcome {
        outcome_str(this.with(|app| app.app.register_push()))
    }
}
