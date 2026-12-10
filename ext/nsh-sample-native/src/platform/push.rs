//! NSH's `nsh-extra` implementation of the application's push
//! registrar port. Registration is fire-and-forget into a
//! task (the token may arrive later, offline); every platform
//! event is forwarded into the application as data — this module
//! decides nothing about what notifications mean.

use crate::Application;
use nsh_core::prelude::*;
use sample_core::app::{PushNotification, PushRegistrar};
use std::sync::{Arc, Weak};

pub struct NshPushRegistrar {
    app: Weak<Application>,
}

impl PushRegistrar for NshPushRegistrar {
    fn register_push(&self) -> Result<(), String> {
        let app = self.app.clone();
        spawn(async move {
            // Failure arrives as a registration-failed event via
            // `start_events` too; register()'s own error is the
            // same fact — forward it verbatim into app state.
            match nsh_extra::push::register().await {
                Ok(token) => {
                    if let Some(app) = app.upgrade() {
                        app.on_push_token(token.as_str().to_string());
                    }
                }
                Err(e) => {
                    if let Some(app) = app.upgrade() {
                        app.on_push_registration_failed(e.to_string());
                    }
                }
            }
        });
        Ok(())
    }
}

/// The registrar injected into the application at host setup.
pub(crate) fn registrar(app: &Arc<Application>) -> Arc<dyn PushRegistrar> {
    Arc::new(NshPushRegistrar {
        app: Arc::downgrade(app),
    })
}

fn to_core(n: &nsh_extra::push::RemoteNotification) -> PushNotification {
    PushNotification {
        id: n.id.clone(),
        thread_id: n.thread_id.clone(),
        payload: n.payload.to_string(),
    }
}

/// Forward every push event into the application for its lifetime.
/// (Observer registration is append-only in nsh-extra; starting it
/// once at composition is the intended lifetime. Background
/// deliveries complete as no-data: forwarding records the fact,
/// the application does no work yet — a feature handling them would report
/// through the completion explicitly.)
pub(crate) fn start_events(app: &Arc<Application>) {
    let app = Arc::downgrade(app);
    nsh_extra::push::on_event(move |event| {
        let Some(app) = app.upgrade() else {
            return;
        };
        use nsh_extra::push::PushEvent;
        match event {
            PushEvent::Token(token) => {
                app.on_push_token(token.as_str().to_string());
            }
            PushEvent::RegistrationFailed(error) => {
                app.on_push_registration_failed(error.to_string());
            }
            PushEvent::Notification(notification) => {
                app.on_push_notification(to_core(notification));
            }
            PushEvent::Background { notification, .. } => {
                app.on_push_notification(to_core(notification));
            }
            PushEvent::Press(notification) => {
                app.on_push_press(to_core(notification));
            }
            _ => {}
        }
    });
}
