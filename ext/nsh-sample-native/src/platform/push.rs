//! Push port: NSH's `nsh-extra` push feature behind core's
//! `PushRegistrar` port. Registration is fire-and-forget into a
//! task (the token may arrive later, offline); every platform
//! event is forwarded into core verbatim as data — this module
//! decides nothing about what notifications mean.

use nsh_core::prelude::*;
use sample_core::{ComposedApp, PushNotification, PushRegistrar};
use std::sync::Arc;

pub struct NshPushRegistrar {
    core: Arc<ComposedApp>,
}

impl PushRegistrar for NshPushRegistrar {
    fn register_push(&self) -> Result<(), String> {
        let core = self.core.clone();
        spawn(async move {
            // Failure arrives as a registration-failed event via
            // `start_events` too; register()'s own error is the
            // same fact — forward it verbatim into core state.
            match nsh_extra::push::register().await {
                Ok(token) => core.on_push_token(token.as_str().to_string()),
                Err(e) => core.on_push_registration_failed(e.to_string()),
            }
        });
        Ok(())
    }
}

/// The registrar injected into core at composition.
pub(crate) fn registrar(
    core: Arc<ComposedApp>,
) -> Arc<dyn PushRegistrar> {
    Arc::new(NshPushRegistrar { core })
}

fn to_core(n: &nsh_extra::push::RemoteNotification) -> PushNotification {
    PushNotification {
        id: n.id.clone(),
        thread_id: n.thread_id.clone(),
        payload: n.payload.to_string(),
    }
}

/// Forward every push event into core for the app's lifetime.
/// (Observer registration is append-only in nsh-extra; starting it
/// once at composition is the intended lifetime. Background
/// deliveries complete as no-data: forwarding records the fact,
/// core does no work yet — a feature handling them would report
/// through the completion explicitly.)
pub(crate) fn start_events(core: Arc<ComposedApp>) {
    nsh_extra::push::on_event(move |event| {
        use nsh_extra::push::PushEvent;
        match event {
            PushEvent::Token(token) => {
                core.on_push_token(token.as_str().to_string());
            }
            PushEvent::RegistrationFailed(error) => {
                core.on_push_registration_failed(error.to_string());
            }
            PushEvent::Notification(notification) => {
                core.on_push_notification(to_core(notification));
            }
            PushEvent::Background { notification, .. } => {
                core.on_push_notification(to_core(notification));
            }
            PushEvent::Press(notification) => {
                core.on_push_press(to_core(notification));
            }
            _ => {}
        }
    });
}
