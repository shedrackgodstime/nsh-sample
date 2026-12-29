//! `DataSlot`: the one section renderer (app-model UI contract).
//!
//! This is the ONLY allowed data-section rendering path. Policy lives here, not in screens.
//!
//! Contract (must hold):
//! - no raw error strings / no dev codes shown
//! - no default retry button; contextual action only when `recovery == UserActionSafe`
//! - usable data is NEVER blanked by refresh/deferred failure/offline
//! - loading skeleton only when no usable data and no problem
//! - empty is a real empty state (not error), host-classified
//! - locked is a calm prerequisite state (not error)
//! - unavailable is calm, typed (problem/recovery/message_key)
//! - section failures are local; this component never forces full-screen behavior
//! - refresh/sync/deferred are calm status signals alongside content

use nsh_core::prelude::*;

use crate::snapshots::{ActivityValue, AvailabilityValue, ProblemValue, RecoveryValue};

/// Host classification for an authoritative empty state.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum EmptyKindValue {
    #[default]
    NoData,
    NoResults,
    NotConfigured,
}

/// Props for [`DataSlot`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DataSlotProps {
    /// Data availability (none/empty/partial/full).
    #[prop(default)]
    pub availability: Prop<AvailabilityValue>,
    /// Current activity (idle/loading/refreshing/...).
    #[prop(default)]
    pub activity: Prop<ActivityValue>,
    /// Typed problem (user-safe).
    #[prop(default)]
    pub problem: Prop<ProblemValue>,
    /// Recovery hint (auto/none/connectivity/userActionSafe).
    #[prop(default)]
    pub recovery: Prop<RecoveryValue>,
    /// Core-owned, user-safe message text for the current state.
    /// Never a raw transport/dev error.
    pub message_key: Prop<Option<SharedString>>,
    /// True while a load/refresh is running.
    #[prop(default)]
    pub refreshing: Prop<bool>,
    /// True when usable data exists (full/partial). Controls content placement.
    #[prop(default)]
    pub has_data: Prop<bool>,
    /// Host-classified empty kind (used when availability == Empty).
    #[prop(default)]
    pub empty_kind: Prop<EmptyKindValue>,
    /// Locked/prerequisite state (no usable data because a prerequisite is not met).
    #[prop(default)]
    pub locked: Prop<bool>,
    /// Optional calm reason key/text for locked state.
    pub locked_reason_key: Prop<Option<SharedString>>,
    /// Contextual recovery action label. Rendered ONLY when no usable data,
    /// problem != None, recovery == UserActionSafe, and a label is provided.
    /// No default label is invented.
    pub action_label: Prop<Option<SharedString>>,
    /// Section content. Placed ONLY when usable data exists.
    pub children: Prop<Children>,
}

#[derive(Debug, Clone, PartialEq, Event)]
pub enum DataSlotEvent {
    /// User triggered the explicit contextual recovery action.
    Action,
}

fn shell() -> View {
    view().flex_col().gap(px(8.0)).p(px(16.0)).rounded(px(8.0)).border_1()
}

fn calm_text(msg: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(msg).text_size(px(14.0))
}

fn dot() -> impl IntoElement {
    view().size(px(8.0)).rounded(px(999.0)).bg(rgb(0x6B7280))
}

fn syncing_row() -> impl IntoElement {
    view().flex_row().items_center().gap(px(8.0)).child(dot())
}

fn notice_text(problem: ProblemValue, recovery: RecoveryValue) -> Option<&'static str> {
    match problem {
        ProblemValue::RefreshDeferred => Some("Showing saved content. It will refresh automatically."),
        ProblemValue::OfflineNoLocalData => Some("You're offline. Showing what's available on this device."),
        ProblemValue::ActionNeedsConnectivity => Some("Connect to the internet to continue."),
        ProblemValue::SyncNeedsAttention => Some("Some changes need attention."),
        ProblemValue::LoadDeferred => Some("Loading was deferred. Showing saved content."),
        ProblemValue::ContentUnavailable => Some("This content isn't available right now."),
        ProblemValue::UnknownRecoverable => Some("Something didn't load. Showing saved content."),
        ProblemValue::None => match recovery {
            RecoveryValue::AutoWhenOnline => Some("Waiting for connection."),
            _ => None,
        },
    }
}

fn empty_fallback(kind: EmptyKindValue) -> &'static str {
    match kind {
        EmptyKindValue::NoData => "Nothing here yet.",
        EmptyKindValue::NoResults => "No results.",
        EmptyKindValue::NotConfigured => "Not set up yet.",
    }
}

fn unavailable_fallback(problem: ProblemValue) -> &'static str {
    match problem {
        ProblemValue::OfflineNoLocalData => "You're offline. Connect to the internet to load this.",
        ProblemValue::RefreshDeferred => "Couldn't refresh right now.",
        ProblemValue::LoadDeferred => "Couldn't load this right now.",
        ProblemValue::ContentUnavailable => "This content isn't available right now.",
        ProblemValue::ActionNeedsConnectivity => "Connect to the internet to continue.",
        ProblemValue::SyncNeedsAttention => "Some changes need attention.",
        ProblemValue::UnknownRecoverable => "Couldn't load this right now.",
        ProblemValue::None => "Unavailable.",
    }
}

#[component]
pub fn DataSlot(props: DataSlotProps, cx: Scope<DataSlotEvent>) -> impl IntoElement {
    let availability = move || props.availability.get();
    let problem = move || props.problem.get();
    let recovery = move || props.recovery.get();
    let activity = move || props.activity.get();
    let refreshing = move || props.refreshing.get();
    let has_data = move || props.has_data.get();
    let locked = move || props.locked.get();

    let is_loading = move || {
        !locked() && !has_data() && availability() == AvailabilityValue::None && problem() == ProblemValue::None
    };
    let is_unavailable = move || {
        !locked()
            && !has_data()
            && ((availability() == AvailabilityValue::None && problem() != ProblemValue::None)
                || availability() == AvailabilityValue::Full
                || availability() == AvailabilityValue::Partial)
    };
    let is_empty = move || !locked() && !has_data() && availability() == AvailabilityValue::Empty;
    let show_content = move || !locked() && has_data();

    let is_syncing = move || {
        let a = activity();
        refreshing()
            || a == ActivityValue::Refreshing
            || a == ActivityValue::Warming
            || a == ActivityValue::SyncingLocal
            || a == ActivityValue::LoadingInitial
    };

    let msg = move || props.message_key.get();
    let msg_or = move |fallback: &'static str| msg().unwrap_or_else(|| fallback.into());

    let show_action = move || {
        is_unavailable()
            && recovery() == RecoveryValue::UserActionSafe
            && props.action_label.get().is_some()
    };

    view()
        .flex_col()
        .gap(px(8.0))
        // Locked (prerequisite/permission/setup) - calm, not an error.
        .child(when(locked, move || {
            shell().child(calm_text(move || {
                props
                    .locked_reason_key
                    .get()
                    .or_else(msg)
                    .unwrap_or_else(|| "This isn't available yet.".into())
            }))
        }))
        // Loading initial (no data, no problem).
        .child(when(is_loading, move || {
            shell()
                .child(
                    view()
                        .flex_col()
                        .gap(px(8.0))
                        .child(view().h(px(16.0)).w(px(240.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
                        .child(view().h(px(16.0)).w(px(200.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
                        .child(view().h(px(16.0)).w(px(160.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB))),
                )
                .child(when(move || msg().is_some(), move || calm_text(move || msg().unwrap_or_default())))
        }))
        // Empty (authoritative).
        .child(when(is_empty, move || {
            let kind = move || props.empty_kind.get();
            shell()
                .child(when(move || !refreshing() && msg().is_some(), move || calm_text(move || msg().unwrap_or_default())))
                .child(when(move || !refreshing() && msg().is_none(), move || calm_text(move || SharedString::from(empty_fallback(kind())))))
                .child(when(refreshing, move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(dot())
                        .child(calm_text(move || msg_or(empty_fallback(kind()))))
                }))
        }))
        // Unavailable (no usable data, typed problem): calm, no raw error, no default retry.
        .child(when(is_unavailable, move || {
            shell()
                .child(calm_text(move || msg_or(unavailable_fallback(problem()))))
                .child(when(show_action, move || {
                    view().flex_row().child(
                        view()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .border_1()
                            .on_press(move |_: &()| cx.emit(DataSlotEvent::Action))
                            .child(text(move || props.action_label.get().unwrap_or_default()).text_size(px(14.0))),
                    )
                }))
        }))
        // Content (usable data exists): ALWAYS rendered; never blanked.
        .child(when(show_content, move || {
            shell()
                .child(props.children)
                // Calm notice for stale/deferred/offline/sync-attention states (content remains visible).
                .child(when(
                    move || {
                        let p = problem();
                        let has_notice = p != ProblemValue::None || recovery() == RecoveryValue::AutoWhenOnline;
                        has_notice && notice_text(p, recovery()).is_some()
                    },
                    move || calm_text(move || {
                        msg().unwrap_or_else(|| notice_text(problem(), recovery()).unwrap_or("").into())
                    }),
                ))
                // Idle message (e.g. "3 items") when no problem notice.
                .child(when(
                    move || {
                        activity() == ActivityValue::Idle
                            && problem() == ProblemValue::None
                            && recovery() != RecoveryValue::AutoWhenOnline
                            && msg().is_some()
                    },
                    move || calm_text(move || msg().unwrap_or_default()),
                ))
                // Syncing/refreshing indicator (subtle, non-blocking).
                .child(when(is_syncing, syncing_row))
        }))
}
