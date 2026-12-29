//! `SectionGate`: generic present/absent gate over a core section.
//!
//! TSX supplies the two subtrees as slots and an opaque core
//! section `id`; this component subscribes to that section in
//! Rust and shows `present` iff the section has usable content,
//! otherwise `absent`. TSX never branches on snapshot/data fields
//! itself — page selection is core state, rendered here.

use nsh_core::prelude::*;
use app_model::ui::{SectionRenderModel, SectionView};

/// Props for [`SectionGate`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SectionGateProps {
    /// Opaque core section identifier (static, chosen by the skin).
    pub id: Prop<SharedString>,
    /// Shown iff the section carries usable content.
    pub present: Prop<Option<Slot>>,
    /// Shown otherwise (loading/empty/unavailable/locked).
    pub absent: Prop<Option<Slot>>,
}

#[component]
pub fn SectionGate(props: SectionGateProps) -> impl IntoElement {
    let app = crate::app::shared_app();
    let section_id = props.id.get().to_string();
    let initial = app.section_model(&section_id).unwrap_or(SectionRenderModel {
        view: SectionView::LoadingInitial,
        rows: Vec::new(),
        message_key: None,
    });
    let model = signal(initial);

    let model_for_update = model.clone();
    if let Some(subscription) = app.subscribe_section(&section_id, Box::new(move |next| {
        model_for_update.set(next);
    })) {
        cleanup(move || drop(subscription));
    }

    let has_content = {
        let model = model.clone();
        move || matches!(model.get().view, SectionView::Content { .. })
    };

    view()
        .flex_col()
        .child(when(has_content.clone(), move || {
            view().flex_col().child(props.present.place(|c| c))
        }))
        .child(when(move || !has_content(), move || {
            view().flex_col().child(props.absent.place(|c| c))
        }))
}
