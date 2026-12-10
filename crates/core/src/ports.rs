//! Host capability ports: the exceptions to "crates know nothing of
//! the platform", defined the clean way around.
//!
//! Core never depends on `ext` or NSH. Instead core owns the port
//! *types and traits*; the host adapter (`ext`) implements them
//! with platform APIs and wires them in at composition:
//!
//! - **Inbound events (push model):** the adapter translates
//!   platform facts into core values and calls core methods
//!   (`set_connectivity`, `on_push_token`). Core decides policy:
//!   offline refreshes are skipped honestly and retried on
//!   reconnect; the adapter decides nothing.
//! - **Initiated calls (pull model):** core owns a trait
//!   (`PushRegistrar`, fetchers as closures); the adapter injects
//!   an implementation at composition. Absent an implementation,
//!   core fails honestly ("not configured") — never a panic, never
//!   a silent success.
//!
//! Capabilities are added one port at a time, as features need
//! them (connectivity, push, …). Each is core-owned data + trait,
//! host-implemented. Switching frameworks deletes the adapter
//! implementations and rewrites them — `crates/` does not change.

/// How the device reaches the network, as core needs to know it.
/// Mirrors platform reporting without depending on any platform API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Wifi,
    Cellular,
    Wired,
    Other,
    None,
    Unknown,
}

impl LinkKind {
    /// The kind named `name`, as platform reports it.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "wifi" => LinkKind::Wifi,
            "cellular" => LinkKind::Cellular,
            "wired" => LinkKind::Wired,
            "other" => LinkKind::Other,
            "none" => LinkKind::None,
            "unknown" => LinkKind::Unknown,
            _ => return None,
        })
    }

    pub fn name(&self) -> &'static str {
        match self {
            LinkKind::Wifi => "wifi",
            LinkKind::Cellular => "cellular",
            LinkKind::Wired => "wired",
            LinkKind::Other => "other",
            LinkKind::None => "none",
            LinkKind::Unknown => "unknown",
        }
    }
}

/// One reported connectivity fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connectivity {
    /// A route to the network is believed to exist. `false` only
    /// when the platform knows there is none; `Unknown` kind counts
    /// as online (the app tries and learns from its requests).
    pub online: bool,
    pub kind: LinkKind,
    pub expensive: bool,
    pub constrained: bool,
}

impl Connectivity {
    pub fn new(online: bool, kind: LinkKind, expensive: bool, constrained: bool) -> Self {
        Connectivity {
            online,
            kind,
            expensive,
            constrained,
        }
    }

    /// Human-readable state line, owned here so presentation
    /// renders it verbatim and never composes state wording.
    pub fn label(&self) -> String {
        if self.online {
            format!("Online · {}", self.kind.name())
        } else {
            "Offline".to_string()
        }
    }

    pub fn offline() -> Self {
        Connectivity {
            online: false,
            kind: LinkKind::None,
            expensive: false,
            constrained: false,
        }
    }
}

/// Host push-notification registration, injected at composition.
/// The adapter implements it over the platform push service
/// (e.g. NSH's `nsh-extra` push feature); core only delegates.
pub trait PushRegistrar: Send + Sync + 'static {
    fn register_push(&self) -> Result<(), String>;
}

/// One push notification as delivered to core (payload is the
/// service's JSON, verbatim as a string). Untrusted input: core
/// records it; interpretation is a feature decision, not a port's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushNotification {
    pub id: String,
    pub thread_id: String,
    pub payload: String,
}
