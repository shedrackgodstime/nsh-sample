//! `ActionRunner`: the generic, Rust-owned intent lifecycle.
//!
//! One instance owns one action lifecycle: Idle -> Submitting ->
//! outcome. TSX supplies an operation — a zero-argument function
//! returning an `ActionOutcome` or a promise of one (a facade intent
//! call) — and Rust owns everything else: the state machine, the
//! double-submit refusal, promise settling, typed failure on throw,
//! and the signals `ActionNotice` renders.
//!
//! This module knows no application language: no domain nouns, no
//! intent names, no copy. Intents live behind the app facade
//! (the application facade); this is the reusable runner every intent shares.

use nsh_core::element::{CallbackRet, JsIn, PropError, TsTypes};
use nsh_core::prelude::*;

use crate::components::action_notice::ActionState;
use crate::snapshots::{ActionOutcome, ActionOutcomeKind};

/// An operation's result as the runner receives it: the TS function
/// may return the outcome directly or a promise of it (async facade
/// intents); `call_async` settles either to the plain outcome.
pub struct SettledOutcome(pub ActionOutcome);

impl CallbackRet for SettledOutcome {
    fn ts_type(_types: &mut TsTypes) -> String {
        "ActionOutcome | Promise<ActionOutcome>".to_string()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        <ActionOutcome as JsValue>::from_js(value).map(SettledOutcome)
    }
}

/// One Rust-owned action lifecycle.
#[class]
pub struct ActionRunner {
    state: Signal<ActionState>,
    message_key: Signal<Option<String>>,
}

impl ActionRunner {
    pub(crate) fn new() -> Self {
        ActionRunner {
            state: signal(ActionState::Idle),
            message_key: signal(None),
        }
    }

    fn apply(&self, o: &ActionOutcome) {
        self.state.set(match o.kind {
            ActionOutcomeKind::Success => ActionState::Success,
            ActionOutcomeKind::InlineFix => ActionState::InlineFix,
            ActionOutcomeKind::StaleIgnored => ActionState::StaleIgnored,
            ActionOutcomeKind::Failed => ActionState::Failed,
        });
        self.message_key.set(o.message_key.clone());
    }
}

/// The outcome of a refused (double) submit: typed, calm, no copy —
/// the Rust `ActionNotice` fallback speaks.
fn refused() -> ActionOutcome {
    ActionOutcome {
        kind: ActionOutcomeKind::Failed,
        message_key: None,
        value: None,
    }
}

#[class]
impl ActionRunner {
    /// Current action state; Rust is the only writer.
    #[getter]
    pub fn state(&self) -> Signal<ActionState> {
        self.state
    }

    /// Current core-owned message, if any; Rust is the only writer.
    #[getter]
    pub fn message_key(&self) -> Signal<Option<String>> {
        self.message_key
    }

    /// Runs one operation under this lifecycle. While a previous run
    /// is submitting, further runs are refused without calling the
    /// operation. A throw/rejection becomes a typed `Failed` with no
    /// message (detail stays in diagnostics, never in copy).
    pub async fn run(
        this: Instance<Self>,
        operation: Callback<(), SettledOutcome>,
    ) -> ActionOutcome {
        let allowed = this.with(|a| {
            if a.state.get_untracked() == ActionState::Submitting {
                false
            } else {
                a.state.set(ActionState::Submitting);
                a.message_key.set(None);
                true
            }
        });
        if !allowed {
            return refused();
        }
        let o = match operation.call_async(()).await {
            Ok(settled) => settled.0,
            Err(_) => refused(),
        };
        this.with(|a| a.apply(&o));
        o
    }
}
