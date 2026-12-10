//! Fetch transport for refreshes: begin (core gate) → fetch
//! (here, the network) → commit/fail (core). Sequencing lives
//! here; decisions (offline gate, retry policy, messages) live
//! in core. Demo payloads come from the composition fixtures in
//! `lib.rs` — a real transport fetches real bytes instead.

use nsh_core::prelude::*;
use sample_core::AppCore;
use sample_storage::MemoryStore;
use std::sync::Arc;
use std::time::Duration;

type Core = Arc<AppCore<Arc<MemoryStore>>>;

fn app_error(e: sample_core::AppError) -> String {
    e.to_string()
}

/// Lessons refresh transport. `Err` from the gated begin means
/// core already failed the query honestly (offline) — transport
/// stops and reports success-to-caller: the snapshot shows it.
pub(crate) async fn refresh_lessons(core: Core) -> Result<(), String> {
    let token = match core.begin_lessons_refresh_gated() {
        Ok(token) => token,
        Err(_) => return Ok(()),
    };
    timer(Duration::from_millis(30)).await;
    core.commit_lessons(crate::demo_remote_lessons())
        .map_err(app_error)
        .inspect_err(|e| core.fail_lessons_refresh(token, e.clone()))
}

/// Profile refresh transport; see `refresh_lessons`.
pub(crate) async fn refresh_profile(core: Core) -> Result<(), String> {
    let token = match core.begin_profile_refresh_gated() {
        Ok(token) => token,
        Err(_) => return Ok(()),
    };
    timer(Duration::from_millis(30)).await;
    core.commit_profile(crate::demo_profile("Amina"))
        .map_err(app_error)
        .inspect_err(|e| core.fail_profile_refresh(token, e.clone()))
}
