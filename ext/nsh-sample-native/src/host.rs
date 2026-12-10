//! Install NSH host capabilities around the Rust-composed app.

use crate::Application;
use crate::platform;
use sample_core::app::demo::compose_demo;
use std::sync::Arc;

/// Build the Rust application, then attach NSH-owned capabilities and
/// event listeners. No application services or policies are assembled
/// in this host adapter.
pub(crate) fn install() -> Arc<Application> {
    let app = Arc::new(compose_demo());
    app.set_push_registrar(platform::push::registrar(&app));
    platform::push::start_events(&app);
    app
}
