//! `Field`: generic form field (frozen contract component).
//!
//! Inside a `Form`, the field registers its value signal into the
//! form context and renders the error core returned for it.
//! Standalone (no form ancestor), the same component commits each
//! change immediately through core's generic field executor —
//! the settings pattern. Skin supplies static label/placeholder
//! and picks the generic `kind`; core owns values and validation.

use nsh_core::prelude::*;
use app_model::ui::{FieldValue, FormOutcome};

use super::form::FormContext;

/// Generic field kind, mapped here to native primitives.
#[derive(Clone, Copy, Debug, Default, PartialEq, PropEnum)]
pub enum FieldKindValue {
    #[default]
    Text,
    Password,
    Toggle,
    /// Fixed-length one-time code (OTP/PIN).
    Code,
    /// Single-choice selection from core-owned options.
    Choice,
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
    /// Code length (Code kind only; skin-owned format).
    #[prop(default = 6)]
    pub length: Prop<u32>,
    /// Visual groups for Code kind (skin-owned format).
    #[prop(default = 1)]
    pub groups: Prop<u32>,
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
    let (value, form_id, errors, options) = match &ctx {
        Some(ctx) => (
            ctx.value_for(&field_id),
            ctx.form_id.clone(),
            Some(ctx.errors.clone()),
            ctx.fields
                .iter()
                .find(|f| f.id == field_id)
                .map(|f| f.options.clone())
                .unwrap_or_default(),
        ),
        None => {
            let form_id = form_prop.clone().unwrap_or_default();
            let model_field = app.form_model(&form_id).and_then(|model| {
                model.fields.into_iter().find(|field| field.id == field_id)
            });
            let (initial, options) = match model_field {
                Some(field) => (field.value, field.options),
                None => (FieldValue::default(), Vec::new()),
            };
            (signal(initial), form_id, None, options)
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
        FieldKindValue::Code => {
            let value_for_input = value.clone();
            let value_for_change = value.clone();
            let commit = commit_instant.clone();
            let length = props.length.get();
            let groups = props.groups.get();
            // Styling copied from gallery's otpCellLook/Controls (field.tsx):
            // recessed cells, focus edge, filled/data-filled states.
            let cell_class = "w-10 h-12 text-lg items-center justify-center rounded-lg border border-input bg-inset font-semibold text-foreground data-filled:border-faint data-filled:bg-card data-filled:focus:border-brand disabled:opacity-50 outline-2 -outline-offset-1 outline-brand/0 focus:outline-brand transition-colors duration-150 motion-reduce:transition-none";
            let group_class = "flex-row gap-1.5";
            let caret_class = "w-0.5 h-6 rounded-full";
            view().flex_col().gap(px(4.0)).child(
                nsh_base::otp_input()
                    .test_id(&format!("{form_id}-{field_id}-code"))
                    .length(length)
                    .groups(groups)
                    .value(move || match value_for_input.get() {
                        FieldValue::Text(text) if !text.is_empty() => Some(SharedString::from(text)),
                        _ => Some(SharedString::from("")),
                    })
                    .cell_class(Some(SharedString::from(cell_class)))
                    .group_class(Some(SharedString::from(group_class)))
                    .caret_class(Some(SharedString::from(caret_class)))
                    .app_class(Some(SharedString::from("flex-row items-center gap-3")))
                    .accessibility_label(Some(props.label.get()))
                    .on_change(move |text: &SharedString| {
                        let next = FieldValue::Text(text.to_string());
                        value_for_change.set(next.clone());
                        commit(next);
                    }),
            )
        }
        FieldKindValue::Choice => {
            let value_for_select = value.clone();
            let value_for_change = value.clone();
            let commit = commit_instant.clone();
            let items: Vec<nsh_base::SelectItem> = options
                .iter()
                .map(|o| nsh_base::SelectItem::new(o.value.clone(), o.label.clone()))
                .collect();
            let options_for_label = options.clone();
            let value_for_label = value.clone();
            view().flex_col().gap(px(4.0)).child(
                nsh_base::select()
                    .test_id(&format!("{form_id}-{field_id}-select"))
                    .items(items)
                    .value(move || match value_for_select.get() {
                        FieldValue::Text(t) => nsh_base::SelectValue::from(t),
                        _ => nsh_base::SelectValue::from(String::new()),
                    })
                    .accessibility_label(Some(props.label.get()))
                    .on_change(move |next: &Option<SharedString>| {
                        let next_val = FieldValue::Text(next.clone().unwrap_or_default().to_string());
                        value_for_change.set(next_val.clone());
                        commit(next_val);
                    })
                    .trigger(
                        nsh_base::button()
                            .app_class(Some(SharedString::from(
                                "flex-row items-center justify-between gap-2 rounded-lg border border-input bg-background px-3 py-2",
                            )))
                            .child(text(move || {
                                let cur = match value_for_label.get() {
                                    FieldValue::Text(t) => t,
                                    _ => String::new(),
                                };
                                SharedString::from(
                                    options_for_label
                                        .iter()
                                        .find(|o| o.value == cur)
                                        .map(|o| o.label.clone())
                                        .unwrap_or_else(|| "Select".to_string()),
                                )
                            })),
                    ),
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
