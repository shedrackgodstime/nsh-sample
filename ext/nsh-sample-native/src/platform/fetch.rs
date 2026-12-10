//! Fetch transport for refreshes: begin (core gate) → fetch
//! (here, the network) → commit/fail (core). Sequencing lives
//! here; decisions (offline gate, retry policy, messages) live
//! in core. Demo payloads come from the composition fixtures in
//! `lib.rs` — a real transport fetches real bytes instead.

use nsh_core::prelude::*;
use sample_core::ComposedApp;
use std::sync::Arc;
use std::time::Duration;

type Core = Arc<ComposedApp>;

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
    core.commit_lessons(demo_remote_lessons())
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
    core.commit_profile(demo_profile("Amina"))
        .map_err(app_error)
        .inspect_err(|e| core.fail_profile_refresh(token, e.clone()))
}

// Demo transport payloads (sample only): a real transport returns
// the server's actual values instead. Kept here, with fetching,
// never in operations or core logic.

fn demo_profile(name: &str) -> sample_domain::Profile {
    sample_domain::Profile {
        id: "u1".to_string(),
        name: name.to_string(),
    }
}

fn demo_remote_lessons() -> Vec<sample_domain::Lesson> {
    vec![
        sample_domain::Lesson {
            id: "a".to_string(),
            title: "Lesson a".to_string(),
        },
        sample_domain::Lesson {
            id: "b".to_string(),
            title: "Lesson b".to_string(),
        },
        sample_domain::Lesson {
            id: "c".to_string(),
            title: "Lesson c".to_string(),
        },
    ]
}
