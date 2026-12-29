//! `ListFooter`: local pagination/append footer (app-model UI contract).
//!
//! Append failures must not erase already-loaded items. The footer is local state.

use nsh_core::prelude::*;

/// Footer state for paged/append lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ListFooterState {
    /// No footer state.
    #[default]
    Hidden,
    /// Loading next page; keep existing rows visible.
    LoadingMore,
    /// Next page failed; keep rows visible and offer local retry.
    AppendFailed,
    /// No more items.
    EndReached,
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct ListFooterProps {
    /// Footer state (hidden/loadingMore/appendFailed/endReached).
    #[prop(default)]
    pub state: Prop<ListFooterState>,
    /// Optional calm message (core/host owned). Never a raw error.
    pub message_key: Prop<Option<SharedString>>,
    /// Label for local retry action (only shown on AppendFailed).
    pub action_label: Prop<Option<SharedString>>,
}

#[derive(Debug, Clone, PartialEq, Event)]
pub enum ListFooterEvent {
    /// User requested local append retry (explicit, safe, local only).
    Action,
}

#[component]
pub fn ListFooter(props: ListFooterProps, cx: Scope<ListFooterEvent>) -> impl IntoElement {
    let state = move || props.state.get();
    view()
        .flex_col()
        .child(when(move || state() == ListFooterState::LoadingMore, move || {
            view().flex_row().items_center().gap(px(8.0)).p(px(8.0))
                .child(view().size(px(8.0)).rounded(px(999.0)).bg(rgb(0x6B7280)))
                .child(text(move || props.message_key.get().unwrap_or_else(|| "Loading more…".into())).text_size(px(13.0)))
        }))
        .child(when(move || state() == ListFooterState::AppendFailed, move || {
            view().flex_row().items_center().gap(px(8.0)).p(px(8.0))
                .child(text(move || props.message_key.get().unwrap_or_else(|| "Couldn't load more.".into())).text_size(px(13.0)))
                .child(
                    view().px(px(8.0)).py(px(4.0)).rounded(px(6.0)).border_1()
                        .on_press(move |_: &()| cx.emit(ListFooterEvent::Action))
                        .child(text(move || props.action_label.get().unwrap_or_else(|| "Try again".into())).text_size(px(13.0))),
                )
        }))
        .child(when(move || state() == ListFooterState::EndReached, move || {
            view().p(px(8.0)).child(text(move || props.message_key.get().unwrap_or_else(|| "No more items.".into())).text_size(px(13.0)))
        }))
}
