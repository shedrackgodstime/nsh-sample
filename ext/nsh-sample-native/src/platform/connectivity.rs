//! Connectivity port: NSH's reactive `network()` fact, reported
//! into core. Core owns the policy (offline gate, reconnect retry);
//! this module only converts and forwards — via the platform
//! kind's name into core's `LinkKind::parse`, so this file
//! enumerates no variants of either side.

use nsh_core::platform::Network;
use nsh_core::prelude::*;
use sample_core::{ComposedApp, Connectivity, LinkKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// NSH's platform network fact → core's port type, by name.
pub(crate) fn core_connectivity(network: Network) -> Connectivity {
    Connectivity {
        online: network.online(),
        kind: LinkKind::parse(network.kind.name()).unwrap_or(LinkKind::Unknown),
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
