//! `Screen`: screen-level chrome composition (app-model UI contract).
//!
//! Screen chrome is a SUMMARY only. Section views own local rendering.
//! - Normal: render sections independently (children).
//! - FullScreenLoading: no usable content anywhere and sections still loading.
//! - FullScreenOffline: no usable content anywhere because offline/unavailable.
//! - FullScreenUnavailable: no usable content anywhere; calm unavailable.
//!
//! Forbidden: full-screen error when any section has usable content.

use nsh_core::prelude::*;

/// Minimal per-section state for chrome derivation. No raw errors.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SectionState {
    pub has_usable_data: bool,
    pub loading_initial: bool,
    pub empty: bool,
    pub locked: bool,
    pub offline_unavailable: bool,
    pub unavailable: bool,
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct ScreenProps {
    /// Per-section summaries (same order as children). Used only for chrome derivation.
    pub sections: Prop<Vec<SectionState>>,
    /// Section components (each section renders itself independently).
    pub children: Prop<Children>,
}

fn calm_screen(message: &'static str) -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(12.0))
        .p(px(24.0))
        .child(text(SharedString::from(message)).text_size(px(15.0)))
}

fn loading_screen() -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(12.0))
        .p(px(24.0))
        .child(view().h(px(16.0)).w(px(240.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
        .child(view().h(px(16.0)).w(px(200.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
        .child(view().h(px(16.0)).w(px(160.0)).rounded(px(4.0)).bg(rgb(0xE5E7EB)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chrome {
    Normal,
    FullScreenLoading,
    FullScreenOffline,
    FullScreenUnavailable,
}

fn derive_chrome(sections: &[SectionState]) -> Chrome {
    let mut any_content = false;
    let mut any_loading = false;
    let mut any_empty_or_locked = false;
    let mut any_non_offline_unavailable = false;
    let mut any_offline_unavailable = false;

    for s in sections {
        if s.has_usable_data {
            any_content = true;
        } else if s.loading_initial {
            any_loading = true;
        } else if s.empty || s.locked {
            any_empty_or_locked = true;
        } else if s.offline_unavailable {
            any_offline_unavailable = true;
        } else if s.unavailable {
            any_non_offline_unavailable = true;
        } else {
            // Unknown/no-data state: treat as unavailable (calm), not as content.
            any_non_offline_unavailable = true;
        }
    }

    if any_content || any_empty_or_locked {
        return Chrome::Normal;
    }
    if sections.is_empty() {
        return Chrome::FullScreenUnavailable;
    }
    if any_loading && !any_offline_unavailable && !any_non_offline_unavailable {
        return Chrome::FullScreenLoading;
    }
    if any_offline_unavailable && !any_non_offline_unavailable && !any_loading {
        return Chrome::FullScreenOffline;
    }
    if any_loading {
        return Chrome::FullScreenLoading;
    }
    Chrome::FullScreenUnavailable
}

#[component]
pub fn Screen(props: ScreenProps) -> impl IntoElement {
    let chrome = move || derive_chrome(&props.sections.get());

    view()
        .flex_col()
        .gap(px(0.0))
        // Screen chrome is summary only; sections still render independently.
        .child(when(move || chrome() == Chrome::FullScreenLoading, move || {
            loading_screen()
        }))
        .child(when(move || chrome() == Chrome::FullScreenOffline, move || {
            calm_screen("You're offline. Connect to the internet to load this.")
        }))
        .child(when(
            move || chrome() == Chrome::FullScreenUnavailable,
            move || calm_screen("This content isn't available right now."),
        ))
        .child(view().flex_col().gap(px(0.0)).child(props.children))
}
