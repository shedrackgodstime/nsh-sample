//! `TextForm`: generic one-field form (frozen contract component).
//!
//! TSX places this with an opaque core form `id` and static
//! label/placeholder/submit copy. The field value lives in a Rust
//! signal owned here; submitting dispatches the typed value to
//! core's generic form executor and shows core's typed outcome
//! message. TSX holds no input state and decides no validation.

use nsh_core::prelude::*;

/// Props for [`TextForm`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TextFormProps {
    /// Opaque core form identifier (static, chosen by the skin).
    pub id: Prop<SharedString>,
    /// Static field label (skin-owned copy).
    pub label: Prop<SharedString>,
    /// Static placeholder (skin-owned copy).
    pub placeholder: Prop<SharedString>,
    /// Static submit button label (skin-owned copy).
    pub submit_label: Prop<SharedString>,
}

#[component]
pub fn TextForm(props: TextFormProps) -> impl IntoElement {
    let app = crate::app::shared_app();
    let form_id = props.id.get().to_string();
    let value = signal(String::new());
    let message = signal(None::<SharedString>);

    let value_for_input = value.clone();
    let placeholder = props.placeholder.clone();
    let label = props.label.clone();
    let submit_label = props.submit_label.clone();
    let form_id_for_submit = form_id.clone();
    let app_for_submit = app.clone();
    let value_for_submit = value.clone();
    let message_for_submit = message.clone();

    view()
        .flex_col()
        .gap(px(8.0))
        .child(text(move || label.get()))
        .child(
            nsh_base::input()
                .test_id(&format!("{form_id}-input"))
                .value(move || value_for_input.get())
                .placeholder(move || placeholder.get().to_string())
                .on_change(move |text: &str| value.set(text.to_owned())),
        )
        .child(
            nsh_base::button()
                .test_id(&format!("{form_id}-submit"))
                .px(px(12.0))
                .py(px(8.0))
                .child(text(move || submit_label.get()))
                .on_press(move || {
                    let outcome = app_for_submit
                        .run_text_form(&form_id_for_submit, &value_for_submit.get());
                    message_for_submit.set(outcome.message_key.map(SharedString::from));
                }),
        )
        .child(when(
            {
                let message = message.clone();
                move || message.get().is_some()
            },
            move || text(move || message.get().unwrap_or_default()).text_size(px(14.0)),
        ))
}
