# nsh-sample-native (NSH adapter)

NSH host adapter over the Rust app API (`sample-core`). This crate is a **thin boundary**, not an app.

## Contract

**Owns**
- TSX-facing facade (`NativeApp`) and thin bindings (delegate to app API).
- Boundary snapshots/DTOs (`JsObject`/`PropEnum`) and pure mechanical conversions.
- Host composition / capability installation.
- Platform implementations of app capability ports.
- Reusable Rust UI contract components exported to TSX (render typed state only).

**Must not own**
- Use-case orchestration, domain policy, store/transport, fetch/retry policy.
- Screen-specific business rules or ad-hoc UI state machines.
- Raw error strings / dev details crossing to TSX UI.
- Any decision that belongs in `app-model` or `sample-core`.

## Layout

- `src/lib.rs` — module wiring + `#[native_module]` registry (exports only).
- `src/app.rs` — `NativeApp` handle/state.
- `src/bindings/` — TSX-facing methods/subscriptions (thin delegation).
- `src/snapshots/` — boundary DTOs + pure conversions.
- `src/host/` — NSH host composition/capability install.
- `src/platform/` — platform capability adapters.
- `src/components/` — contract-enforcing Rust UI components (generic, no app policy).

## UI component rule

Components encode the `app-model` UI contract (section/screen/action/list). They take typed state and emit explicit user intents. No raw errors, no default retry, no content blanking on refresh/failure, no app-specific taxonomy.

Current components (all generic — no domain nouns, no intent names):

- `DataSlot` — section rendering from one snapshot envelope.
- `Screen` — screen chrome summary derived from envelopes.
- `Gate` — present/absent slots by `has_data` (shell selection).
- `ActionRunner` — Rust-owned action lifecycle; TSX supplies an operation `() => ActionOutcome | Promise<ActionOutcome>`, Rust owns submitting/double-submit/outcome signals.
- `ActionNotice` — renders runner state.
- `ListFooter` — local append footer.

`bindings/` additionally holds the one-line `new_action()` factory and the app-specific intent methods returning typed `ActionOutcome` — the only place app intent names appear on the Rust side of the boundary.
