//! Connectivity port: NSH's reactive `network()` fact, reported
//! into core. Core owns the policy (offline gate, reconnect retry);
//! this module only converts and forwards — field by field, no
//! variant enumeration, no strings, no policy.

use nsh_core::platform::Network;
use nsh_core::prelude::*;
use sample_core::{ComposedApp, Connectivity};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// NSH's platform network fact → core's connectivity semantics.
pub(crate) fn core_connectivity(network: Network) -> Connectivity {
    Connectivity {
        online: network.online(),
        expensive: network.expensive,
        constrained: network.constrained,
    }
}

/// Start live reporting: an effect re-runs whenever the platform
/// route changes and pushes the fact into core. Started once, on
/// first connectivity subscription (the effect needs a reactive
/// context, which a TS subscription call provides).
pub(crate) fn start_reporting(
    core: Arc<ComposedApp>,
    started: &AtomicBool,
) {
    if started.swap(true, Ordering::SeqCst) {
        return;
    }
    effect(move || {
        core.set_connectivity(core_connectivity(network()));
    });
}
