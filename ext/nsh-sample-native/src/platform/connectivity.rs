//! Connectivity port: NSH's reactive `network()` fact, reported
//! into core. Core owns the policy (offline gate, reconnect retry);
//! this module only converts and forwards.

use nsh_core::platform::{Network, NetworkKind};
use nsh_core::prelude::*;
use sample_core::{AppCore, Connectivity, LinkKind};
use sample_storage::MemoryStore;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// NSH's platform network fact → core's port type.
pub(crate) fn core_connectivity(network: Network) -> Connectivity {
    Connectivity {
        online: network.online(),
        kind: match network.kind {
            NetworkKind::Wifi => LinkKind::Wifi,
            NetworkKind::Cellular => LinkKind::Cellular,
            NetworkKind::Wired => LinkKind::Wired,
            NetworkKind::Other => LinkKind::Other,
            NetworkKind::None => LinkKind::None,
            _ => LinkKind::Unknown,
        },
        expensive: network.expensive,
        constrained: network.constrained,
    }
}

/// Report the current fact once, synchronously (composition time).
pub(crate) fn report_initial(core: &AppCore<Arc<MemoryStore>>) {
    core.set_connectivity(core_connectivity(network()));
}

/// Start live reporting: an effect re-runs whenever the platform
/// route changes and pushes the fact into core. Started once, on
/// first connectivity subscription (the effect needs a reactive
/// context, which a TS subscription call provides).
pub(crate) fn start_reporting(
    core: Arc<AppCore<Arc<MemoryStore>>>,
    started: &AtomicBool,
) {
    if started.swap(true, Ordering::SeqCst) {
        return;
    }
    effect(move || {
        core.set_connectivity(core_connectivity(network()));
    });
}
