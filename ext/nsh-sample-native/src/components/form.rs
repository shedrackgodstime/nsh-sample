//! `Form` + `FormSubmit`: generic form container (frozen contract).
//!
//! `Form` provides a context subtree carrying the form's value
//! signals (seeded from core's generic form model), its current
//! per-field errors, and its submit lifecycle. `Field` children
//! register into it; `FormSubmit` dispatches the collected values
//! to core's generic form executor. Validation, initial values,
//! and outcomes are core-owned; skin owns layout and static copy.
//! No domain nouns, no field names, no app policy here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use nsh_core::prelude::*;
use sample_core::app::{FieldValue, FormModel};

use crate::Application;

/// Shared form state provided to descendant fields/submit.
#[derive(Clone)]
pub(crate) struct FormContext {
    pub(crate) form_id: String,
    pub(crate) app: Arc<Application>,
    pub(crate) fields: Vec<sample_core::app::FieldModel>,
    pub(crate) values: Arc<Mutex<HashMap<String, Signal<FieldValue>>>>,
    pub(crate) errors: Signal<HashMap<String, String>>,
    pub(crate) message: Signal<Option<SharedString>>,
    submitting: Signal<bool>,
}

impl FormContext {
    /// The value signal for a field, creating and seeding it from
    /// the core form model on first use.
    pub(crate) fn value_for(&self, field_id: &str) -> Signal<FieldValue> {
        let mut values = self.values.lock().unwrap();
        if let Some(signal) = values.get(field_id) {
            return signal.clone();
        }
        let initial = self
            .fields
            .iter()
            .find(|field| field.id == field_id)
            .map(|field| field.value.clone())
            .unwrap_or_default();
        let signal = signal(initial);
        values.insert(field_id.to_string(), signal.clone());
        signal
    }

    /// Collect current values and submit them to core exactly
    /// once per press; route typed field/form outcomes back.
    pub(crate) fn submit(&self) {
        if self.submitting.get_untracked() {
            return;
        }
        self.submitting.set(true);
        let collected: Vec<(String, FieldValue)> = {
            let values = self.values.lock().unwrap();
            values
                .iter()
                .map(|(id, signal)| (id.clone(), signal.get_untracked()))
                .collect()
        };
        let outcome = self.app.submit_form(&self.form_id, &collected);
        let errors: HashMap<String, String> = outcome
            .field_errors
            .iter()
            .map(|error| (error.field_id.clone(), error.message_key.clone()))
            .collect();
        self.errors.set(errors);
        self.message
            .set(outcome.message_key.map(SharedString::from));
        self.submitting.set(false);
    }
}

/// Props for [`Form`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct FormProps {
    /// Opaque core form identifier (static, chosen by the skin).
    pub id: Prop<SharedString>,
    /// Field/submit children, laid out by the skin between them.
    pub children: Prop<Children>,
}

#[component]
pub fn Form(props: FormProps) -> impl IntoElement {
    let app = crate::app::shared_app();
    let form_id = props.id.get().to_string();
    let model = app.form_model(&form_id).unwrap_or(FormModel {
        id: form_id.clone(),
        fields: Vec::new(),
    });

    let mut values = HashMap::new();
    for field in &model.fields {
        values.insert(field.id.clone(), signal(field.value.clone()));
    }
    let ctx = FormContext {
        form_id: form_id.clone(),
        app: app.clone(),
        fields: model.fields.clone(),
        values: Arc::new(Mutex::new(values)),
        errors: signal(HashMap::new()),
        message: signal(None::<SharedString>),
        submitting: signal(false),
    };
    provide_context(ctx.clone());

    let message = ctx.message.clone();
    view()
        .flex_col()
        .gap(px(8.0))
        .child(props.children)
        .child(when(
            {
                let message = message.clone();
                move || message.get().is_some()
            },
            move || text(move || message.get().unwrap_or_default()).text_size(px(14.0)),
        ))
}

/// Props for [`FormSubmit`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct FormSubmitProps {
    /// Static button label (skin-owned copy).
    pub label: Prop<SharedString>,
}

#[component]
pub fn FormSubmit(props: FormSubmitProps) -> impl IntoElement {
    let ctx = use_context::<FormContext>();
    let label = props.label.clone();
    let test_id = ctx
        .as_ref()
        .map(|ctx| format!("{}-submit", ctx.form_id))
        .unwrap_or_else(|| "submit".to_string());
    nsh_base::button()
        .test_id(&test_id)
        .px(px(12.0))
        .py(px(8.0))
        .child(text(move || label.get()))
        .on_press(move || {
            if let Some(ctx) = &ctx {
                ctx.submit();
            }
        })
}
