# nsh-sample-native (NSH adapter)

NSH host adapter over the Rust app API (`sample-core`). This crate is a **frozen generic boundary**, not an app.

## Contract (static ownership)

**Owns**
- Generic contract transport (`snapshots/contract.rs`): envelope vocab + typed action outcome types.
- Host composition / capability installation (`host/`).
- Platform implementations of app capability ports (`platform/`).
- Reusable Rust UI **contract components** exported to TSX (stable, generic).
- One shared application instance, installed once per engine via `Registry::setup` (`app::shared_app()`).

**Must not own**
- Any app/domain noun, per-domain snapshot/bindings/class, or screen logic. **No sample layer may be added here** (enforced by `scripts/check-boundaries.sh` rule 25).
- Use-case orchestration, domain policy, store/transport, fetch/retry policy.
- Raw error strings / dev details crossing to TSX UI.
- Fast-changing screen layout/static label composition (that is TSX skin).

New app sections are registered in **core** (opaque id → generic render model + intent executor) and placed by TSX skin via the generic `Section` component. Adding a section never touches this crate.

Generic components depend only on the generic `app_model::ui::UiHost` trait (section/form models, subscriptions, intent/form dispatch by opaque id). The sample application in `crates/core` is one example implementation of that trait — it is not part of this crate's contract and can be replaced wholesale. Only `host/` composition and `platform/` port adapters reference the concrete application, as the single per-app wiring point.

## Layout (where new code goes)

- `src/lib.rs` — module wiring + `#[native_module]` registry (exports only) + `setup` shared-app install.
- `src/app.rs` — shared application instance (`shared_app()`), no workflows.
- `src/snapshots/` — generic contract transport only (`contract.rs` + wiring `mod.rs`).
- `src/host/` — NSH host composition/capability install (composition only).
- `src/platform/` — platform capability adapters (one capability per file, e.g. `push`).
  - translate platform facts/calls <-> app port values; no business logic, no UI.
- `src/components/` — contract-enforcing Rust UI components (exported).
  - **contract components**: generic, stable, no domain nouns, no app-specific intent names, no app policy.
  - components take typed snapshot/envelope/props and emit explicit user intents/events, or (for `Section`) subscribe to core by opaque id in Rust.

## Dependency direction (enforced by scripts/check-boundaries.sh)

- `snapshots` must not depend on `components`, `platform`.
- `platform` must not depend on `components` or `snapshots`.
- `components` must not depend on `platform`.

## UI components

- `Section` — frozen generic section renderer: TSX places it by opaque core id + static title; it renders state policy, rows, and row actions from core's generic section model.
- `DataSlot` — section rendering from one snapshot envelope.
- `Screen` — screen chrome summary derived from envelopes.
- `Gate` — present/absent slots by `has_data` (shell selection).
- `ActionRunner` — Rust-owned action lifecycle; TSX supplies an operation `() => ActionOutcome | Promise<ActionOutcome>`, Rust owns submitting/double-submit/outcome signals.
- `ActionNotice` — renders runner state.
- `ListFooter` — local append footer.

## Growth rule (prevents drift)

1. Domain/state/policy -> `sample-core` / `app-model` (register a generic section there).
2. New platform capability -> `platform/<capability>.rs` implementing an app port.
3. New stable UI primitive -> `components/` (generic, no domain nouns) — rare, deliberate thaw.
4. Per-app DTOs/bindings/hooks -> **never here**; core generic sections + TSX skin placement instead.
