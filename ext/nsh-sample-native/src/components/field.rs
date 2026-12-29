//! `Field`: generic form field (frozen contract component).
//!
//! Inside a `Form`, the field registers its value signal into the
//! form context and renders the error core returned for it.
//! Standalone (no form ancestor), the same component commits each
//! change immediately through core's generic field executor —
//! the settings pattern. Skin supplies static label/placeholder
//! and picks the generic `kind`; core owns values and validation.

use nsh_core::prelude::*;
use sample_core::app::{FieldValue, FormOutcome};

use super::form::FormContext;

/// Generic field kind, mapped here to native primitives.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum FieldKindValue {
    #[default]
    Text,
    Password,
    Toggle,
}

/// Props for [`Field`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct FieldProps {
    /// Core form identifier. Inside a `Form` it is informational;
    /// standalone it selects the instant-commit target.
    #[prop(default)]
    pub form: Prop<Option<SharedString>>,
    /// Core field identifier within the form.
    pub id: Prop<SharedString>,
    /// Static field label (skin-owned copy).
    pub label: Prop<SharedString>,
    /// Static placeholder (skin-owned copy, text kinds only).
    #[prop(default)]
    pub placeholder: Prop<Option<SharedString>>,
    /// Generic field kind (skin-chosen presentation shape).
    #[prop(default)]
    pub kind: Prop<FieldKindValue>,
}

#[component]
pub fn Field(props: FieldProps) -> impl IntoElement {
    let app = crate::app::shared_app();
    let field_id = props.id.get().to_string();
    let form_prop = props.form.get().map(|value| value.to_string());
    let kind = props.kind.get();
    let label = props.label.clone();
    let placeholder = props.placeholder.clone();

    let ctx = use_context::<FormContext>();
    let (value, form_id, errors) = match &ctx {
        Some(ctx) => (
            ctx.value_for(&field_id),
            ctx.form_id.clone(),
            Some(ctx.errors.clone()),
        ),
        None => {
            let form_id = form_prop.clone().unwrap_or_default();
            let initial = app
                .form_model(&form_id)
                .and_then(|model| {
                    model
                        .fields
                        .into_iter()
                        .find(|field| field.id == field_id)
                })
                .map(|field| field.value)
                .unwrap_or_default();
            (signal(initial), form_id, None)
        }
    };
    let instant = ctx.is_none();
    let message = signal(None::<SharedString>);

    let error_view = {
        let errors = errors.clone();
        let message = message.clone();
        let field_id = field_id.clone();
        move || {
            let errors = errors.clone();
            let message = message.clone();
            let field_id = field_id.clone();
            text(move || match &errors {
                Some(errors) => SharedString::from(
                    errors.get().get(&field_id).cloned().unwrap_or_default(),
                ),
                None => message.get().unwrap_or_default(),
            })
            .text_size(px(13.0))
        }
    };
    let has_error_text = {
        let errors = errors.clone();
        let message = message.clone();
        let field_id = field_id.clone();
        move || match &errors {
            Some(errors) => errors.get().contains_key(&field_id),
            None => message.get().is_some(),
        }
    };

    let commit_instant = {
        let app = app.clone();
        let form_id = form_id.clone();
        let field_id = field_id.clone();
        let message = message.clone();
        move |value: FieldValue| {
            if instant {
                let outcome: FormOutcome = app.set_field(&form_id, &field_id, value);
                message.set(outcome.message_key.map(SharedString::from));
            }
        }
    };

    let control = match kind {
        FieldKindValue::Text | FieldKindValue::Password => {
            let value_for_input = value.clone();
            let value_for_change = value.clone();
            let commit = commit_instant.clone();
            view().flex_col().gap(px(4.0)).child(
                nsh_base::input()
                    .test_id(&format!("{form_id}-{field_id}-input"))
                    .value(move || match value_for_input.get() {
                        FieldValue::Text(text) => text,
                        FieldValue::Bool(_) => String::new(),
                    })
                    .placeholder(move || {
                        placeholder.get().map(|text| text.to_string()).unwrap_or_default()
                    })
                    .masked(kind == FieldKindValue::Password)
                    .on_change(move |text: &str| {
                        let next = FieldValue::Text(text.to_owned());
                        value_for_change.set(next.clone());
                        commit(next);
                    }),
            )
        }
        FieldKindValue::Toggle => {
            let value_for_label = value.clone();
            let value_for_press = value.clone();
            let commit = commit_instant.clone();
            view().flex_row().items_center().justify_between().gap(px(8.0)).child(
                nsh_base::button()
                    .test_id(&format!("{form_id}-{field_id}-toggle"))
                    .px(px(12.0))
                    .py(px(6.0))
                    .child(text(move || {
                        SharedString::from(match value_for_label.get() {
                            FieldValue::Bool(true) => "On",
                            FieldValue::Bool(false) => "Off",
                            FieldValue::Text(_) => "Off",
                        })
                    }))
                    .on_press(move || {
                        let next = match value_for_press.get() {
                            FieldValue::Bool(on) => !on,
                            FieldValue::Text(_) => true,
                        };
                        let next_value = FieldValue::Bool(next);
                        value_for_press.set(next_value.clone());
                        commit(next_value);
                    }),
            )
        }
    };

    view()
        .flex_col()
        .gap(px(4.0))
        .child(text(move || label.get()).text_size(px(14.0)))
        .child(control)
        .child(when(has_error_text, error_view))
}
