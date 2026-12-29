//! SAMPLE APP bindings (APP-SPECIFIC).
//!
//! Replace this module for a real app. These are the TSX-facing methods
//! for the sample domain. Generic subscription plumbing lives in `mod.rs`.

use crate::NativeApp;
use crate::components::action_runner::ActionRunner;
use crate::platform;
use crate::snapshots::{
    ActionOutcome, BookmarksSnapshot, ConnectivitySnapshot, DiagnosticsSnapshot, LessonsSnapshot,
    ProfileSnapshot, PushSnapshot, SessionSnapshot, bookmarks_snapshot, connectivity_snapshot,
    diagnostics_snapshot, lessons_snapshot, outcome, outcome_bool, outcome_str, profile_snapshot,
    push_snapshot, session_snapshot,
};
use nsh_core::prelude::*;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::subscribe_section;

#[class]
impl NativeApp {
    /// A new Rust-owned action runner for one action lifecycle.
    pub fn new_action(&self) -> ActionRunner {
        ActionRunner::new()
    }

    /// Creates the Rust application and installs NSH host capabilities.
    pub fn new() -> Self {
        NativeApp {
            app: crate::app::shared_app(),
            connectivity_started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Subscribes to session snapshots; see `on_profile`.
    pub fn on_session(&mut self, listener: Callback<SessionSnapshot>) -> Stop {
        subscribe_section(self.app.observe_session(), session_snapshot, listener)
    }

    /// Subscribes to profile snapshots.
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
        subscribe_section(self.app.observe_diagnostics(), diagnostics_snapshot, listener)
    }

    /// Subscribes to connectivity snapshots, and starts reporting
    /// NSH's reactive `network()` fact into the application on first use.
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

    /// Current session snapshot, synchronously.
    pub fn initial_session(&self) -> SessionSnapshot {
        session_snapshot(&self.app.observe_session().snapshot())
    }

    /// Subscribes to push-state snapshots.
    pub fn on_push(&mut self, listener: Callback<PushSnapshot>) -> Stop {
        subscribe_section(self.app.observe_push(), push_snapshot, listener)
    }

    /// Current push snapshot, synchronously.
    pub fn initial_push(&self) -> PushSnapshot {
        push_snapshot(&self.app.observe_push().snapshot())
    }

    /// Signs in with a display name (sample auth).
    pub fn sign_in(&mut self, name: String) -> ActionOutcome {
        outcome(self.app.sign_in(&name))
    }

    /// Signs out.
    pub fn sign_out(&mut self) -> ActionOutcome {
        outcome(self.app.sign_out())
    }

    /// Saves the profile name.
    pub fn save_profile(&mut self, name: String) -> ActionOutcome {
        outcome(self.app.save_profile(&name))
    }

    /// Toggles a lesson's bookmark.
    pub fn toggle_bookmark(&mut self, lesson_id: String) -> ActionOutcome {
        outcome_bool(self.app.toggle_bookmark(&lesson_id))
    }

    /// Current profile snapshot, synchronously.
    pub fn initial_profile(&self) -> ProfileSnapshot {
        profile_snapshot(&self.app.observe_profile().snapshot())
    }

    /// Current lessons snapshot, synchronously.
    pub fn initial_lessons(&self) -> LessonsSnapshot {
        lessons_snapshot(&self.app.observe_lessons().snapshot())
    }

    /// Current bookmarks snapshot, synchronously.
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

    /// Current connectivity snapshot, synchronously.
    pub fn initial_connectivity(&self) -> ConnectivitySnapshot {
        connectivity_snapshot(&self.app.connectivity().snapshot())
    }

    /// Refreshes the profile.
    pub async fn refresh_profile(this: Instance<Self>) -> ActionOutcome {
        let app = this.with(|a| a.app.clone());
        outcome_str(app.refresh_profile().await)
    }

    /// Refreshes lessons.
    pub async fn refresh_lessons(this: Instance<Self>) -> ActionOutcome {
        let app = this.with(|a| a.app.clone());
        outcome_str(app.refresh_lessons().await)
    }

    /// Starts push registration.
    pub async fn register_push(this: Instance<Self>) -> ActionOutcome {
        outcome_str(this.with(|app| app.app.register_push()))
    }
}
