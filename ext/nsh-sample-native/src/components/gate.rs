//! `Gate`: Rust-owned presence gate over a section snapshot.
//!
//! Renders `present` iff the snapshot carries usable data
//! (`has_data`, populated in Rust converters), otherwise `absent`.
//! This is the one place a shell decides signed-in vs signed-out
//! (or any present/absent split) — TSX passes the snapshot object
//! untouched and supplies the two subtrees as slots; it never
//! branches on snapshot fields itself.
//!
//! Loading/unavailable snapshots have no usable data and therefore
//! render `absent`; recovery is automatic via the snapshot stream.

use nsh_core::prelude::*;

use crate::snapshots::SectionEnvelope;

/// Props for [`Gate`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct GateProps {
    /// The core snapshot envelope (Rust-populated verbatim).
    pub snapshot: Prop<SectionEnvelope>,
    /// Shown iff the snapshot has usable data.
    pub present: Prop<Option<Slot>>,
    /// Shown otherwise (no usable data: loading/empty/unavailable/locked).
    pub absent: Prop<Option<Slot>>,
}

#[component]
pub fn Gate(props: GateProps) -> impl IntoElement {
    let has_data = move || props.snapshot.get().has_data;
    view()
        .flex_col()
        .child(when(has_data, move || {
            view().flex_col().child(props.present.place(|c| c))
        }))
        .child(when(move || !has_data(), move || {
            view().flex_col().child(props.absent.place(|c| c))
        }))
}
