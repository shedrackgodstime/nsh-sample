//! The TSX-facing binding surface: generic wire forwarding and calls to
//! the Rust application API. Application workflows live in core modules.
//!
//! Every section uses the same `subscribe_section` bridge and the
//! generated `Wire<QueryState<T>, K>` alias. There is no per-section DTO
//! or converter to drift from the core type.

use crate::NativeApp;
use crate::generated::{
    BookmarksSnapshot, ConnectivitySnapshot, CopySnapshot, DiagnosticsSnapshot, LessonsSnapshot,
    ProfileSnapshot, PushSnapshot, SessionSnapshot,
};
use crate::platform;
use crate::wire::{Wire, WireKind};
use nsh_core::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn app_error(e: sample_core::app::AppError) -> String {
    e.to_string()
}

/// The one subscription path every section follows: subscribe to a core
/// query, serialise each snapshot generically, post it to TS. Sections add
/// no variations of this — `check-boundaries.sh` enforces that this helper
/// is the only `subscribe_local` call site in this file.
fn subscribe_section<T, K>(
    query: sample_core::app::ObservableQuery<T>,
    listener: Callback<Wire<sample_core::app::QueryState<T>, K>>,
) -> Stop
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static,
    K: WireKind + 'static,
{
    let sub = query.subscribe_local(move |state| listener.post(Wire::new(state.clone())));
    Stop::new(move || drop(sub))
}

#[class]
impl NativeApp {
    /// Creates the Rust application and installs NSH host capabilities.
    pub fn new() -> Self {
        NativeApp {
            app: crate::host::install(),
            connectivity_started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Subscribes to session snapshots; see `on_profile`.
    pub fn on_session(&mut self, listener: Callback<SessionSnapshot>) -> Stop {
        subscribe_section(self.app.observe_session(), listener)
    }

    /// Subscribes to profile snapshots. The listener is replayed the
    /// current snapshot, then receives every change. The returned
    /// stop function unsubscribes.
    pub fn on_profile(&mut self, listener: Callback<ProfileSnapshot>) -> Stop {
        subscribe_section(self.app.observe_profile(), listener)
    }

    /// Subscribes to lessons snapshots; see `on_profile`.
    pub fn on_lessons(&mut self, listener: Callback<LessonsSnapshot>) -> Stop {
        subscribe_section(self.app.observe_lessons(), listener)
    }

    /// Subscribes to bookmarks snapshots; see `on_profile`.
    pub fn on_bookmarks(&mut self, listener: Callback<BookmarksSnapshot>) -> Stop {
        subscribe_section(self.app.observe_bookmarks(), listener)
    }

    /// Subscribes to the bounded, redacted application diagnostics feed.
    pub fn on_diagnostics(&mut self, listener: Callback<DiagnosticsSnapshot>) -> Stop {
        subscribe_section(self.app.observe_diagnostics(), listener)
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
            subscribe_section(app.app.connectivity(), listener)
        })
    }

    /// Subscribes to the core-owned UI copy section.
    pub fn on_copy(&mut self, listener: Callback<CopySnapshot>) -> Stop {
        subscribe_section(self.app.observe_copy(), listener)
    }

    /// Current session snapshot, synchronously; see `initial_profile`.
    pub fn initial_session(&self) -> SessionSnapshot {
        Wire::new(self.app.observe_session().snapshot())
    }

    /// Subscribes to push-state snapshots; see `on_profile`.
    pub fn on_push(&mut self, listener: Callback<PushSnapshot>) -> Stop {
        subscribe_section(self.app.observe_push(), listener)
    }

    /// Current push snapshot, synchronously; see `initial_profile`.
    pub fn initial_push(&self) -> PushSnapshot {
        Wire::new(self.app.observe_push().snapshot())
    }

    /// Retries the session load (the session section's Retry intent).
    pub fn retry_session(&mut self) {
        self.app.retry_session();
    }

    /// Signs in with a display name (placeholder auth: validates
    /// and stores the session; real auth arrives behind a port).
    pub fn sign_in(&mut self, name: String) -> Result<(), String> {
        self.app.sign_in(&name).map_err(app_error)
    }

    /// Signs out: clears the stored session.
    pub fn sign_out(&mut self) -> Result<(), String> {
        self.app.sign_out().map_err(app_error)
    }

    /// Saves the profile name; resolves when committed locally.
    /// On failure the application error is returned unchanged.
    pub fn save_profile(&mut self, name: String) -> Result<(), String> {
        self.app.save_profile(&name).map_err(app_error)
    }

    /// Toggles a lesson's bookmark; the direction decision is
    /// application policy's. Returns the new bookmarked state.
    pub fn toggle_bookmark(&mut self, lesson_id: String) -> Result<bool, String> {
        self.app.toggle_bookmark(&lesson_id).map_err(app_error)
    }

    /// Current profile snapshot, synchronously (seeds the TS mirror
    /// with a real application snapshot — TS never fabricates one).
    pub fn initial_profile(&self) -> ProfileSnapshot {
        Wire::new(self.app.observe_profile().snapshot())
    }

    /// Current lessons snapshot, synchronously; see `initial_profile`.
    pub fn initial_lessons(&self) -> LessonsSnapshot {
        Wire::new(self.app.observe_lessons().snapshot())
    }

    /// Current bookmarks snapshot, synchronously; see `initial_profile`.
    pub fn initial_bookmarks(&self) -> BookmarksSnapshot {
        Wire::new(self.app.observe_bookmarks().snapshot())
    }

    /// Current application diagnostics snapshot.
    pub fn initial_diagnostics(&self) -> DiagnosticsSnapshot {
        Wire::new(self.app.observe_diagnostics().snapshot())
    }

    /// Current UI copy snapshot (core-owned labels).
    pub fn initial_copy(&self) -> CopySnapshot {
        Wire::new(self.app.observe_copy().snapshot())
    }

    /// Diagnostics are enabled only in debug builds.
    pub fn diagnostics_enabled(&self) -> bool {
        cfg!(debug_assertions)
    }

    /// Current connectivity snapshot, synchronously; see `initial_profile`.
    pub fn initial_connectivity(&self) -> ConnectivitySnapshot {
        Wire::new(self.app.connectivity().snapshot())
    }

    /// Refreshes the profile through the application use case.
    pub async fn refresh_profile(this: Instance<Self>) -> Result<(), String> {
        let app = this.with(|a| a.app.clone());
        app.refresh_profile().await
    }

    /// Refreshes lessons through the application use case.
    pub async fn refresh_lessons(this: Instance<Self>) -> Result<(), String> {
        let app = this.with(|a| a.app.clone());
        app.refresh_lessons().await
    }

    /// Starts push registration with the platform push service.
    /// The token arrives asynchronously via the application push event.
    /// Async for the same reason as `on_connectivity`: the
    /// registrar spawns a task, which needs a reactive runtime.
    pub async fn register_push(this: Instance<Self>) -> Result<(), String> {
        this.with(|app| app.app.register_push())
    }
}
