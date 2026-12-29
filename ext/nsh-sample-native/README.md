# nsh-sample-native (NSH adapter)

NSH host adapter over the Rust app API (`sample-core`). This crate is a **thin boundary**, not an app.

## Contract (static ownership)

**Owns**
- TSX-facing facade (`NativeApp`) and thin bindings (delegate to app API).
- Boundary snapshots/DTOs (`JsObject`/`PropEnum`) and pure mechanical conversions.
- Host composition / capability installation.
- Platform implementations of app capability ports.
- Reusable Rust UI **contract components** exported to TSX (stable, contract-driven).

**Must not own**
- Use-case orchestration, domain policy, store/transport, fetch/retry policy.
- Screen-specific business rules or ad-hoc UI state machines.
- Raw error strings / dev details crossing to TSX UI.
- Any decision that belongs in `app-model` or `sample-core`.
- Fast-changing screen layout/static label composition (that is TSX skin).

## Layout (where new code goes)

- `src/lib.rs` — module wiring + `#[native_module]` registry (exports only).
- `src/app.rs` — `NativeApp` handle/state (no workflows).
- `src/bindings/` — TSX-facing methods/subscriptions (**thin delegation only**).
  - `mod.rs`: generic subscription plumbing only (reusable).
  - `sample.rs`: sample-app-specific facade methods (**REPLACE for a real app**).
  - no policy, no strings, no branching in generic plumbing.
- `src/snapshots/` — boundary DTOs + **pure** conversions.
  - `contract.rs`: generic envelope vocab + action outcome transport (**reusable, no app nouns**).
  - `sample.rs`: sample-app-specific DTOs/converters/error mapping (**REPLACE for a real app**).
  - `mod.rs`: wiring/re-exports only.
  - no defaults (`unwrap_or`), no policy, no platform/component imports.
- `src/host/` — NSH host composition/capability install (composition only).
- `src/platform/` — platform capability adapters (one capability per file).
  - translate platform facts/calls <-> app port values; no business logic, no UI.
- `src/components/` — contract-enforcing Rust UI components (exported).
  - **contract components**: generic, stable, no domain nouns, no app-specific intent names, no app policy.
  - components take typed snapshot/envelope/props and emit explicit user intents/events.
  - stable contract fallback copy is allowed only as generic contract defaults (not app/domain copy).

## Dependency direction (enforced by scripts/check-boundaries.sh)

- `bindings` may use `app/snapshots/components(host wiring types)/platform` as needed for delegation; keep thin.
- `snapshots` must not depend on `components`, `platform`, `bindings`.
- `platform` must not depend on `components`, `bindings`, `snapshots`.
- `components` must not depend on `bindings` or `platform`.
- `host` composes; no policy/branching.

## UI component rule

Components encode the `app-model` UI contract (section/screen/action/list). They take typed state and emit explicit user intents. No raw errors, no default retry, no content blanking on refresh/failure, no app-specific taxonomy.

Current contract components:
- `Section` — **frozen generic section renderer**: TSX places it by opaque core id + static title; it subscribes to the application's generic section model in Rust and renders rows/actions/state policy itself. New sections are registered in core only; this component never changes per feature.
- `DataSlot` — section rendering from one snapshot envelope.
- `Screen` — screen chrome summary derived from envelopes.
- `Gate` — present/absent slots by `has_data` (shell selection).
- `ActionRunner` — Rust-owned action lifecycle; TSX supplies an operation `() => ActionOutcome | Promise<ActionOutcome>`, Rust owns submitting/double-submit/outcome signals.
- `ActionNotice` — renders runner state.
- `ListFooter` — local append footer.

The shared application instance is installed once per engine via
`Registry::setup` (`src/lib.rs` → `app::shared_app()`); generic
components read it there. TSX skin never creates or holds the app.

## Growth rule (prevents drift)

When adding a feature:
1. Domain/state/policy -> `sample-core` / `app-model` (not here).
2. New platform capability -> `platform/<capability>.rs` implementing an app port.
3. New TSX-facing method -> `bindings/` thin delegation only.
4. New boundary type -> `snapshots/` pure conversion only.
5. New stable UI contract primitive -> `components/` (generic, no domain nouns).
6. Domain-specific screen composition belongs in Rust only when it is a stable contract component; otherwise TSX skin composes contract components with static labels.

Size caps (ratchet): `snapshots/mod.rs` and `bindings/mod.rs` must be split before they become dumps (enforced).
