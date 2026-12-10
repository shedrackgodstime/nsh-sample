//! The whole TSX-facing surface of `NativeApp`: subscriptions
//! (snapshot forwarding) and operations (core calls). Rules,
//! enforced by
//! `scripts/check-boundaries.sh`: every subscription goes through
//! `subscribe_section`; every operation is a one-line delegation
//! to core; no branching or string-formatting decisions here —
//! ext converts and forwards, crates decide.

use crate::platform;
use crate::snapshots::{
    bookmarks_snapshot, connectivity_snapshot, lessons_snapshot, profile_snapshot,
    BookmarksSnapshot, ConnectivitySnapshot, LessonsSnapshot, ProfileSnapshot,
};
use crate::NativeApp;
use nsh_core::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn app_error(e: sample_core::AppError) -> String {
    e.to_string()
}

/// The one subscription path every section follows: subscribe to a
/// core query, convert each snapshot, post it to TS. Sections add
/// no variations of this — `check-boundaries.sh` enforces that this
/// helper is the only `subscribe_local` call site in this file.
fn subscribe_section<T, S>(
    query: sample_core::ObservableQuery<T>,
    convert: fn(&sample_core::QueryState<T>) -> S,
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
    /// Creates the app core over a seeded in-memory store and runs
    /// the store-first initial load of every section.
    pub fn new() -> Self {
        // Composition lives in lib.rs/core; no reactive reads here:
        // a sync constructor called from JS module scope has no
        // reactive runtime. The initial connectivity fact arrives
        // with the effect started by `on_connectivity`.
        NativeApp {
            core: crate::wire_core(),
            connectivity_started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Subscribes to profile snapshots. The listener is replayed the
    /// current snapshot, then receives every change. The returned
    /// stop function unsubscribes.
    pub fn on_profile(&mut self, listener: Callback<ProfileSnapshot>) -> Stop {
        subscribe_section(self.core.observe_profile(), profile_snapshot, listener)
    }

    /// Subscribes to lessons snapshots; see `on_profile`.
    pub fn on_lessons(&mut self, listener: Callback<LessonsSnapshot>) -> Stop {
        subscribe_section(self.core.observe_lessons(), lessons_snapshot, listener)
    }

    /// Subscribes to bookmarks snapshots; see `on_profile`.
    pub fn on_bookmarks(&mut self, listener: Callback<BookmarksSnapshot>) -> Stop {
        subscribe_section(self.core.observe_bookmarks(), bookmarks_snapshot, listener)
    }

    /// Subscribes to connectivity snapshots, and starts reporting
    /// NSH's reactive `network()` fact into the core on first use.
    /// Async because starting the reporting effect needs a reactive
    /// runtime, which a plain sync call does not have (creating it
    /// there panics: "no reactive runtime"). Returns a promise in TS.
    pub async fn on_connectivity(
        this: Instance<Self>,
        listener: Callback<ConnectivitySnapshot>,
    ) -> Stop {
        this.with(|app| {
            platform::connectivity::start_reporting(
                app.core.clone(),
                &app.connectivity_started,
            );
            subscribe_section(
                app.core.connectivity(),
                connectivity_snapshot,
                listener,
            )
        })
    }

    /// Saves the profile name; resolves when committed locally.
    /// On failure the error message is the core's, unchanged.
    pub fn save_profile(&mut self, name: String) -> Result<(), String> {
        self.core.rename_profile(&name).map_err(app_error)
    }

    /// Toggles a lesson's bookmark; the direction decision is
    /// core's. Returns the new bookmarked state.
    pub fn toggle_bookmark(&mut self, lesson_id: String) -> Result<bool, String> {
        self.core.toggle_bookmark(&lesson_id).map_err(app_error)
    }

    /// Current profile snapshot, synchronously (seeds the TS mirror
    /// with a real core snapshot — TS never fabricates one).
    pub fn initial_profile(&self) -> ProfileSnapshot {
        profile_snapshot(&self.core.observe_profile().snapshot())
    }

    /// Current lessons snapshot, synchronously; see `initial_profile`.
    pub fn initial_lessons(&self) -> LessonsSnapshot {
        lessons_snapshot(&self.core.observe_lessons().snapshot())
    }

    /// Current bookmarks snapshot, synchronously; see `initial_profile`.
    pub fn initial_bookmarks(&self) -> BookmarksSnapshot {
        bookmarks_snapshot(&self.core.observe_bookmarks().snapshot())
    }

    /// Current connectivity snapshot, synchronously; see `initial_profile`.
    pub fn initial_connectivity(&self) -> ConnectivitySnapshot {
        connectivity_snapshot(&self.core.connectivity().snapshot())
    }

    /// Refreshes the profile from the remote via the generic
    /// fetch transport (`platform/fetch.rs`); the offline gate,
    /// commit and failure policy are core's. (Demo payload: see
    /// `demo.rs`, sample only.)
    pub async fn refresh_profile(this: Instance<Self>) -> Result<(), String> {
        let core = this.with(|a| a.core.clone());
        let begin = core.begin_profile_refresh_gated();
        let core2 = core.clone();
        platform::fetch::run(
            begin,
            async {
                timer(std::time::Duration::from_millis(30)).await;
                Ok::<_, String>(crate::demo::demo_profile("Amina"))
            },
            move |v| core2.commit_profile(v).map_err(app_error),
            move |token, msg| core.fail_profile_refresh(token, msg),
        )
        .await
    }

    /// Refreshes lessons from the remote; see `refresh_profile`.
    pub async fn refresh_lessons(this: Instance<Self>) -> Result<(), String> {
        let core = this.with(|a| a.core.clone());
        let begin = core.begin_lessons_refresh_gated();
        let core2 = core.clone();
        platform::fetch::run(
            begin,
            async {
                timer(std::time::Duration::from_millis(30)).await;
                Ok::<_, String>(crate::demo::remote_lessons())
            },
            move |v| core2.commit_lessons(v).map_err(app_error),
            move |token, msg| core.fail_lessons_refresh(token, msg),
        )
        .await
    }

    /// Starts push registration with the platform push service.
    /// The token arrives asynchronously via core's push token.
    /// Async for the same reason as `on_connectivity`: the
    /// registrar spawns a task, which needs a reactive runtime.
    pub async fn register_push(this: Instance<Self>) -> Result<(), String> {
        this.with(|app| app.core.register_push())
    }
}
