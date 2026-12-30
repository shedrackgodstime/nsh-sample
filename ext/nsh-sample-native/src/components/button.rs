//! `Button`: generic styled press target (frozen contract component).
//!
//! Pure UI primitive — no core, no action ids. Emits `Press`;
//! the skin (or an all-Rust app) decides what the press means.
//! Styling is owned here so features pick variants, not classes.

use nsh_core::prelude::*;

/// Visual variant (skin picks; no behavior meaning).
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Ghost,
}

/// Size variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum ButtonSize {
    Sm,
    #[default]
    Md,
}

/// Props for [`Button`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ButtonProps {
    /// Static label (skin-owned copy).
    pub label: Prop<SharedString>,
    /// Visual variant.
    #[prop(default)]
    pub variant: Prop<ButtonVariant>,
    /// Size.
    #[prop(default)]
    pub size: Prop<ButtonSize>,
    /// Disable presses.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Busy/running (announced; does not block presses by itself).
    #[prop(default)]
    pub busy: Prop<bool>,
}

/// Events emitted by [`Button`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ButtonEvent {
    /// The button was pressed.
    Press,
}

fn variant_classes(variant: ButtonVariant) -> &'static str {
    match variant {
        ButtonVariant::Primary => {
            "border border-primary/30 bg-primary text-primary-foreground active:bg-primary/80 disabled:opacity-50"
        }
        ButtonVariant::Secondary => {
            "border border-border bg-secondary text-secondary-foreground active:bg-accent disabled:opacity-50"
        }
        ButtonVariant::Ghost => {
            "border border-transparent bg-transparent text-foreground active:bg-accent disabled:opacity-50"
        }
    }
}

fn label_class(variant: ButtonVariant) -> &'static str {
    match variant {
        ButtonVariant::Primary => "text-primary-foreground",
        ButtonVariant::Secondary => "text-secondary-foreground",
        ButtonVariant::Ghost => "text-foreground",
    }
}

fn size_classes(size: ButtonSize) -> &'static str {
    match size {
        ButtonSize::Sm => "min-h-9 px-3 text-sm",
        ButtonSize::Md => "min-h-10 px-4 text-sm",
    }
}

#[component]
pub fn Button(props: ButtonProps, cx: Scope<ButtonEvent>) -> impl IntoElement {
    let variant = props.variant.clone();
    let variant_for_label = props.variant.clone();
    let size = props.size.clone();
    nsh_base::button()
        .disabled(props.disabled)
        .busy(props.busy)
        .app_class(move || {
            let v = variant.get();
            let s = size.get();
            Some(SharedString::from(format!(
                "inline-flex items-center justify-center rounded-lg font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring {} {}",
                variant_classes(v),
                size_classes(s),
            )))
        })
        .on_press(move || cx.emit(ButtonEvent::Press))
        .child(text(move || props.label.get()).app_class(move || Some(SharedString::from(label_class(variant_for_label.get())))))
}
