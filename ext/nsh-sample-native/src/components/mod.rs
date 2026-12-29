//! Rust-authored visual components exported by this extension.
//!
//! Add one module per component and register its type here.

mod action_notice;
mod data_slot;
mod list_footer;
mod screen;

use nsh_core::prelude::Registry;

pub(crate) fn register(registry: &mut Registry) {
    registry.register::<action_notice::ActionNotice>();
    registry.register::<data_slot::DataSlot>();
    registry.register::<list_footer::ListFooter>();
    registry.register::<screen::Screen>();
}
