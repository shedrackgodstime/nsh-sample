//! Push port: NSH's `nsh-extra` push feature behind core's
//! `PushRegistrar` port. Registration is fire-and-forget into a
//! task (the token may arrive later, offline); the outcome reaches
//! core only as `on_push_token`. Token events are also forwarded
//! from composition, so a changed token lands in core even when
//! nobody just called register. Press/notification forwarding to
//! core is deferred until core handles those events.

use nsh_core::prelude::*;
use sample_core::{AppCore, PushRegistrar};
use sample_storage::MemoryStore;
use std::sync::Arc;

pub struct NshPushRegistrar {
    core: Arc<AppCore<Arc<MemoryStore>>>,
}

impl PushRegistrar for NshPushRegistrar {
    fn register_push(&self) -> Result<(), String> {
        let core = self.core.clone();
        spawn(async move {
            match nsh_extra::push::register().await {
                Ok(token) => core.on_push_token(token.as_str().to_string()),
                Err(e) => log::warn!("push registration failed: {e}"),
            }
        });
        Ok(())
    }
}

/// The registrar injected into core at composition.
pub(crate) fn registrar(
    core: Arc<AppCore<Arc<MemoryStore>>>,
) -> Arc<dyn PushRegistrar> {
    Arc::new(NshPushRegistrar { core })
}

/// Forward push-token events into core for the app's lifetime.
/// (Observer registration is append-only in nsh-extra; starting it
/// once at composition is the intended lifetime.)
pub(crate) fn start_events(core: Arc<AppCore<Arc<MemoryStore>>>) {
    nsh_extra::push::on_event(move |event| {
        if let nsh_extra::push::PushEvent::Token(token) = event {
            core.on_push_token(token.as_str().to_string());
        }
    });
}
