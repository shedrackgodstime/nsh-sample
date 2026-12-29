//! Rust-authored visual components exported by this extension.
//!
//! Add one module per component and register its type here.

pub(crate) mod action_notice;
pub(crate) mod action_runner;
pub(crate) mod gate;
mod data_slot;
mod list_footer;
mod screen;
mod section;

use nsh_core::prelude::Registry;

pub(crate) fn register(registry: &mut Registry) {
    registry.register::<action_notice::ActionNotice>();
    registry.class::<action_runner::ActionRunner>();
    registry.register::<gate::Gate>();
    registry.register::<data_slot::DataSlot>();
    registry.register::<list_footer::ListFooter>();
    registry.register::<screen::Screen>();
    registry.register::<section::Section>();
}
