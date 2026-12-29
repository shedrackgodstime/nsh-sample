//! `ActionNotice`: calm, typed action/command status (app-model UI contract).
//!
//! Renders command outcome state without raw errors, without retry loops,
//! and without treating delivery-pending as failure. Preserve input; disable
//! only the submitting control (handled by caller).

use nsh_core::prelude::*;

/// Typed action UI state.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ActionState {
    #[default]
    Idle,
    Submitting,
    /// Local commit succeeded and delivery is done/not needed.
    Success,
    /// Local commit succeeded but delivery/sync is pending (NOT a failure).
    SuccessPendingSync,
    /// User can fix input/action locally.
    InlineFix,
    /// Stale/precondition/no-op.
    StaleIgnored,
    /// Connectivity required for this action.
    ConnectivityRequired,
    /// Calm recoverable failure / needs attention.
    Failed,
    /// Needs review/conflict resolution.
    NeedsReview,
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct ActionNoticeProps {
    /// Typed action state to display.
    #[prop(default)]
    pub state: Prop<ActionState>,
    /// Optional calm, user-safe message key/text. Never a raw error string.
    pub message_key: Prop<Option<SharedString>>,
}

#[component]
pub fn ActionNotice(props: ActionNoticeProps) -> impl IntoElement {
    let state = move || props.state.get();
    let msg = move || props.message_key.get();
    let fallback = move |s: &'static str| msg().unwrap_or_else(|| s.into());

    view().flex_col().child(when(move || state() == ActionState::Submitting, move || {
        view().flex_row().items_center().gap(px(8.0))
            .child(view().size(px(8.0)).rounded(px(999.0)).bg(rgb(0x6B7280)))
            .child(text(fallback("Working…")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::Success, move || {
        view().child(text(fallback("Done.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::SuccessPendingSync, move || {
        view().child(text(fallback("Saved on this device. Waiting to sync.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::InlineFix, move || {
        view().child(text(fallback("Check the details and try again.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::StaleIgnored, move || {
        view().child(text(fallback("This is already up to date.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::ConnectivityRequired, move || {
        view().child(text(fallback("Connect to the internet to continue.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::Failed, move || {
        view().child(text(fallback("Couldn't complete that right now.")).text_size(px(13.0)))
    }))
    .child(when(move || state() == ActionState::NeedsReview, move || {
        view().child(text(fallback("Needs review.")).text_size(px(13.0)))
    }))
}
