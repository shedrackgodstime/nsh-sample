use std::sync::Arc;
use std::sync::OnceLock;

use app_model::ui::UiHost;
use sample_core::app::ComposedApp;

pub(crate) type Application = ComposedApp;

/// The one UI host for this engine, installed once by
/// `Registry::setup` (see `lib.rs`) and shared by the generic
/// Rust components, which depend only on the generic [`UiHost`]
/// trait — never on a concrete application type. The concrete
/// `Application` alias remains for host/platform composition,
/// the single per-app wiring point.
static SHARED_APP: OnceLock<Arc<dyn UiHost>> = OnceLock::new();

pub(crate) fn shared_app() -> Arc<dyn UiHost> {
    SHARED_APP
        .get_or_init(|| crate::host::install() as Arc<dyn UiHost>)
        .clone()
}
