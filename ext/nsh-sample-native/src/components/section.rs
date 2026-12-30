//! `Section`: generic core-section renderer (frozen contract component).
//!
//! TSX places this by opaque section `id` plus a static `title`.
//! Everything else — state policy (loading/empty/unavailable/content
//! never blanking usable rows), row rendering, row actions, outcome
//! messages — is derived here from the application's generic section
//! model (the core's [`UiHost`] implementation) and its generic intent
//! executor. This component knows no domain nouns and no section
//! names; new sections appear by registering them in core only.
//!
//! Built directly on NSH primitives (`signal`, `each`, `when`,
//! `nsh_base::button`): the reactive graph is shared with TSX, so
//! core updates re-render bindings in place and TSX never sees data.

use nsh_core::prelude::*;
use app_model::ui::{RowView, SectionNotice, SectionRenderModel, SectionView};

/// Props for [`Section`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SectionProps {
    /// Opaque core section identifier (static, chosen by the skin).
    pub id: Prop<SharedString>,
    /// Static section heading (skin-owned copy). Empty hides the heading.
    #[prop(default)]
    pub title: Prop<SharedString>,
}

/// Events emitted by [`Section`] to the skin. Navigation itself
/// is skin-owned: a row press carrying a navigation target emits
/// it here and the skin decides where it leads.
#[derive(Debug, Clone, PartialEq, Event)]
pub enum SectionEvent {
    /// A row targeted navigation to this opaque section id.
    Navigate(String),
}

fn empty_model() -> SectionRenderModel {
    SectionRenderModel {
        view: SectionView::LoadingInitial,
        rows: Vec::new(),
        message_key: None,
    }
}

fn notice_text(notice: SectionNotice) -> &'static str {
    match notice {
        SectionNotice::RefreshDeferred => "Showing saved content. It will refresh automatically.",
        SectionNotice::ActionNeedsConnectivity => "Connect to the internet to continue.",
        SectionNotice::SyncNeedsAttention => "Some changes need attention.",
        SectionNotice::Offline => "You're offline. Showing what's available on this device.",
    }
}

fn skeleton() -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(8.0))
        .child(view().h(px(16.0)).w(px(240.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
        .child(view().h(px(16.0)).w(px(200.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
        .child(view().h(px(16.0)).w(px(160.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
}

#[component]
pub fn Section(props: SectionProps, cx: Scope<SectionEvent>) -> impl IntoElement {
    let app = crate::app::shared_app();
    let section_id = props.id.get().to_string();
    let initial = app.section_model(&section_id).unwrap_or_else(empty_model);
    let model = signal(initial);

    let model_for_update = model.clone();
    if let Some(subscription) = app.subscribe_section(&section_id, Box::new(move |next| {
        model_for_update.set(next);
    })) {
        cleanup(move || drop(subscription));
    }

    let outcome_message = signal(None::<SharedString>);
    let pending = signal(false);

    let is_loading = {
        let model = model.clone();
        move || matches!(model.get().view, SectionView::LoadingInitial)
    };
    let locked_message = {
        let model = model.clone();
        move || match &model.get().view {
            SectionView::Locked { reason_key } => Some(
                reason_key
                    .clone()
                    .or_else(|| model.get().message_key.clone())
                    .unwrap_or_else(|| "This isn't available yet.".to_string()),
            ),
            _ => None,
        }
    };
    let empty_message = {
        let model = model.clone();
        move || match &model.get().view {
            SectionView::Empty { message_key, .. } => Some(
                message_key
                    .clone()
                    .or_else(|| model.get().message_key.clone())
                    .unwrap_or_else(|| "Nothing here yet.".to_string()),
            ),
            _ => None,
        }
    };
    let unavailable_message = {
        let model = model.clone();
        move || match &model.get().view {
            SectionView::Unavailable { message_key, .. } => Some(
                message_key
                    .clone()
                    .or_else(|| model.get().message_key.clone())
                    .unwrap_or_else(|| "Unavailable.".to_string()),
            ),
            _ => None,
        }
    };
    let show_content = {
        let model = model.clone();
        move || matches!(model.get().view, SectionView::Content { .. })
    };
    let notice_message = {
        let model = model.clone();
        move || match &model.get().view {
            SectionView::Content { notice: Some(notice), .. } => {
                Some(notice_text(*notice).to_string())
            }
            _ => None,
        }
    };

    let rows_app = app.clone();
    let rows_outcome = outcome_message.clone();
    let rows_pending = pending.clone();
    let model_for_rows = model.clone();

    let title = props.title.clone();
    let has_title = {
        let title = title.clone();
        move || !title.get().is_empty()
    };

    view()
        .flex_col()
        .gap(px(8.0))
        .p(px(16.0))
        .child(when(has_title, move || {
            text(move || title.get()).text_size(px(16.0))
        }))
        .child(when(is_loading, skeleton))
        .child(when(
            {
                let locked_message = locked_message.clone();
                move || locked_message().is_some()
            },
            move || text(move || SharedString::from(locked_message().unwrap_or_default())),
        ))
        .child(when(
            {
                let empty_message = empty_message.clone();
                move || empty_message().is_some()
            },
            move || text(move || SharedString::from(empty_message().unwrap_or_default())),
        ))
        .child(when(
            {
                let unavailable_message = unavailable_message.clone();
                move || unavailable_message().is_some()
            },
            move || {
                text(move || SharedString::from(unavailable_message().unwrap_or_default()))
            },
        ))
        .child(when(show_content, move || {
            view()
                .flex_col()
                .gap(px(8.0))
                .child(each(
                    move || model_for_rows.get().rows,
                    |row: &RowView| row.id.clone(),
                    {
                        let app = rows_app.clone();
                        let outcome_message = rows_outcome.clone();
                        move |row: ReadSignal<RowView>, _index: ReadSignal<usize>| {
                            let row_for_text = row;
                            let row_for_nav = row;
                            let row_for_nav_check = row;
                            let row_for_button = row;
                            let row_for_action = row;
                            let app = app.clone();
                            let outcome_message = outcome_message.clone();
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(when(
                                    move || row_for_nav_check.get().nav_id.is_some(),
                                    move || {
                                        let nav_cx = cx;
                                        nsh_base::button()
                                            .test_id(&format!(
                                                "row-nav-{}",
                                                row_for_nav.get().id
                                            ))
                                            .py(px(4.0))
                                            .child(text(move || {
                                                SharedString::from(row_for_nav.get().text.clone())
                                            }))
                                            .on_press(move || {
                                                if let Some(nav_id) = row_for_nav.get().nav_id.clone() {
                                                    nav_cx.emit(SectionEvent::Navigate(nav_id));
                                                }
                                            })
                                    },
                                ))
                                .child(when(
                                    move || row_for_text.get().nav_id.is_none(),
                                    move || {
                                        text(move || {
                                            SharedString::from(row_for_text.get().text.clone())
                                        })
                                    },
                                ))
                                .child(when(
                                    move || row_for_button.get().action_label.is_some(),
                                    move || {
                                        let app = app.clone();
                                        let outcome_message = outcome_message.clone();
                                        let pending = rows_pending.clone();
                                        let pending_for_disable = rows_pending.clone();
                                        nsh_base::button()
                                            .test_id(&format!(
                                                "row-action-{}",
                                                row_for_action.get().id
                                            ))
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .disabled(move || pending_for_disable.get())
                                            .child(text(move || {
                                                SharedString::from(
                                                    row_for_action
                                                        .get()
                                                        .action_label
                                                        .clone()
                                                        .unwrap_or_default(),
                                                )
                                            }))
                                            .on_press(move || {
                                                if pending.get_untracked() {
                                                    return;
                                                }
                                                if let Some(action_id) =
                                                    row_for_action.get().action_id.clone()
                                                {
                                                    pending.set(true);
                                                    let app = app.clone();
                                                    let outcome_message = outcome_message.clone();
                                                    let pending = pending.clone();
                                                    spawn(async move {
                                                        let outcome = app
                                                            .run_section_action_async(&action_id)
                                                            .await;
                                                        outcome_message.set(
                                                            outcome.message_key.map(SharedString::from),
                                                        );
                                                        pending.set(false);
                                                    });
                                                }
                                            })
                                    },
                                ))
                        }
                    },
                ))
                .child(when(
                    {
                        let notice_message = notice_message.clone();
                        move || notice_message().is_some()
                    },
                    move || {
                        text(move || SharedString::from(notice_message().unwrap_or_default()))
                            .text_size(px(14.0))
                    },
                ))
                .child(when(
                    move || outcome_message.get().is_some(),
                    move || {
                        text(move || outcome_message.get().unwrap_or_default())
                            .text_size(px(14.0))
                    },
                ))
        }))
}
