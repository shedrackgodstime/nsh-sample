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

/// One reported connectivity fact — only the semantics core
/// acts on. How the link is technically reached (wifi, cellular,
/// wired…) is platform reporting detail: it stays in the host
/// adapter/presentation, never in core.
///
/// Wire shape: the semantic facts plus core's derived `label`.
/// `label` is not stored — it is computed by this type's
/// `Serialize`/`JsonSchema` impls, so the wire can never carry a
/// second, stale label field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connectivity {
    /// A route to the network is believed to exist. `false` only
    /// when the platform knows there is none; an unknown route
    /// counts as online (the app tries and learns from requests).
    pub online: bool,
    /// The link costs the user (cellular, hotspot, metered).
    pub expensive: bool,
    /// The user asked to save data / low-data mode is on.
    pub constrained: bool,
}

impl Connectivity {
    pub fn new(online: bool, expensive: bool, constrained: bool) -> Self {
        Connectivity {
            online,
            expensive,
            constrained,
        }
    }

    pub fn offline() -> Self {
        Connectivity {
            online: false,
            expensive: false,
            constrained: false,
        }
    }

    /// Human-readable state line, owned here so presentation
    /// renders it verbatim and never composes state wording.
    /// Derived only from the semantic facts above.
    pub fn label(&self) -> String {
        if !self.online {
            "Offline".to_string()
        } else if self.constrained && self.expensive {
            "Online · metered · constrained".to_string()
        } else if self.constrained {
            "Online · constrained".to_string()
        } else if self.expensive {
            "Online · metered".to_string()
        } else {
            "Online".to_string()
        }
    }
}

/// The wire projection of [`Connectivity`]: stored facts plus the one
/// derived label. Kept private so nothing can construct a second,
/// inconsistent wire value.
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ConnectivityWire {
    online: bool,
    label: String,
    expensive: bool,
    constrained: bool,
}

impl serde::Serialize for Connectivity {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        ConnectivityWire {
            online: self.online,
            label: self.label(),
            expensive: self.expensive,
            constrained: self.constrained,
        }
        .serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Connectivity {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Incoming {
            online: bool,
            expensive: bool,
            constrained: bool,
        }
        let value = Incoming::deserialize(deserializer)?;
        Ok(Connectivity {
            online: value.online,
            expensive: value.expensive,
            constrained: value.constrained,
        })
    }
}

impl schemars::JsonSchema for Connectivity {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Connectivity".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::Connectivity").into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        ConnectivityWire::json_schema(generator)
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
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct PushNotification {
    pub id: String,
    pub thread_id: String,
    pub payload: String,
}
