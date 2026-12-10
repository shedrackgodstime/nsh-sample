//! Ext composition: wire host capabilities (ports) into the
//! core-composed app. The only place ext-side wiring happens;
//! store choice and initial load already happened in core's
//! `compose()`.

use crate::platform;
use sample_core::ComposedApp;
use std::sync::Arc;

/// Wire host capabilities into the composed core: push registrar
/// injection + token-event forwarding. (Store choice and initial
/// load already happened inside core's `compose()`.)
pub(crate) fn wire_core() -> Arc<ComposedApp> {
    let core = Arc::new(sample_core::compose());
    core.set_push_registrar(platform::push::registrar(core.clone()));
    platform::push::start_events(core.clone());
    core
}

