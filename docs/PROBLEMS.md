# Red Ledger — the problems this architecture exists to prevent

One row per problem class. **Nothing is omitted**: a class with no proof is
shown `RED`, never blank. This file is the presentation layer over
`scripts/check-boundaries.sh` rule 0 (prevention ratchet) and
`scripts/prevention-baseline.txt`:

- `KNOWN VIOLATION [P-xx]` — the defect is listed here, with its removal
  condition. It does not block CI, but it cannot grow silently.
- `NEW VIOLATION` — unlisted recurrence. CI fails. Classify it here (new
  P-xx row + baseline line in the same commit) or fix it.
- `STALE BASELINE` — a listed defect no longer matches the code. The fix
  landed: remove its baseline line and update its row to `FIXED-PROVEN`
  with the proof (file + test). CI fails until the ledger tells the truth.

A fix is only `FIXED-PROVEN` when its proof exists in code/tests — prose in
a commit message does not count. Audits present in this order: red first,
fixes-with-proof second, holds third, unknowns last.

| ID | Problem class | Invariant | Status | Removal condition |
|----|---------------|-----------|--------|-------------------|
| P-01 | Inconsistent behavior: dual refresh paths | One refresh mechanism. The tunnel path defers offline fetchers, auto-retries on reconnect, and sets `can_retry` by the frozen rule. | FIXED-PROVEN — facade defers offline (pending kinds drained on reconnect, ext re-issues) and online failures land as typed `defer_refresh` problems on both paths; deterministic outcomes + 30s fetch timeout. Proof: `tests/application.rs` offline-deferral + retry-eligibility tests through the tunnel path. | Facade-level offline/reconnect/retry test passes against the tunnel path; sync/async divergence deleted. |
| P-02 | Hidden state: push facts invisible | Every fact core holds is an observable query snapshot. No write-only slots. | FIXED-PROVEN — `PushState` observable query (`observe_push`), seeded Ready, diagnostics recorded on every setter; facade getters + ext `on_push`/`initial_push` + TS `usePush`. Proof: `tests/ports.rs` push-state assertions. | Push state published as a query through facade to TS, or subsystem removed. Inventory baseline `mutex-option-core` drops accordingly. |
| P-03 | Invented fallback: fabricated profile identity | Core never invents IDs or rows. Writes obey the same session gate as reads. | FIXED-PROVEN — `rename_profile` derives id from the stored session (no fallback); all writes gate on the session snapshot like reads. Proof: `tests/application.rs` rename test (signed-out refused; created profile id is the session's). | Fallback deleted; no-profile rename is an honest Err; signed-out writes gated or explicitly decided + tested. |
| P-04 | Shell-owned gating: session gate collapses states | The shell selects pages only from frozen snapshot states. `Error` is never presented as signed-out. | RED (mitigated, Rust-owned) — the gate now lives in the Rust `Gate` component (`ext/.../components/gate.rs`): TSX passes the session envelope untouched and supplies present/absent slots; no snapshot branching remains in TSX. Loading/unavailable renders absent (login) as an explicit decision in that one Rust place. Removal still requires the Error→absent decision to be proven by a headless test. | Session presented through the frozen matrix (incl. Error + retry intent), or an explicit tested decision that Error→Login is intended. |
| P-05 | Per-section inconsistency: diagnostics off-matrix | Every section, diagnostics included, crosses as the same frozen snapshot shape. Recording policy lives in one place. | FIXED-PROVEN — `DiagnosticsSnapshot` carries the standard section fields (availability/activity/problem/recovery/message_key); feed starts with no data (no seeded empty); recording is unconditional in core (bounded), visibility gated once in ext (`diagnosticsEnabled`). | Diagnostics snapshot carries status/refreshing/error/message/can_retry; release recording decided once (in core) and tested. |
| P-06 | Invented copy in TS: diagnostics page | Presentation renders core text verbatim; filtering/slicing of app data does not live in pages. | FIXED-PROVEN — invented literals removed (`(error present)`, initializing/empty/count lines); errors render core text verbatim; category filtering compares the generated union (`event.category === tab`). Slicing classified as debug presentation windowing (last 6/40), not state policy. | Page renders core-owned text only, or each literal is moved into a core snapshot message. |
| P-07 | Misleading state explanations | An `Empty` message is authoritative for the state it names. Gated ≠ absent. | FIXED-PROVEN — profile empty message is gate-accurate (`No profile available`); signed-out writes fail `NotSignedIn` instead of misleading store messages. Proof: lifecycle pins updated + rename/gate test. | Gated outcomes carry gate-accurate messages (or none), pinned by lifecycle tests for signed-out-with-data. |
| P-08 | Hangs are silent | A refresh that never settles is visible and bounded. | FIXED-PROVEN — `refresh::with_timeout` (30s, `futures-timer` race in `application.rs`) settles stuck fetches into query Error. Proof: unit tests `timeout_fires_for_a_never_returning_fetch`, `fast_fetch_wins_the_race`. Same-query listener write remains the documented deadlock contract in `queries`. | Timeout/deadline policy in core with a test proving a stuck fetch settles into Error. |
| P-09 | Frozen state invisible in UI | Every reachable snapshot combination is representable in DataSlot. | FIXED-PROVEN — Rust DataSlot empty branch renders the refreshing indicator like ready. Proof: `ext/nsh-sample-native/src/components/data_slot.rs` empty branch. | DataSlot empty branch renders refreshing, with a component-level proof or test. |
| P-10 | Second truths accumulate silently | Every stored copy of a fact beyond its query is inventoried and classified. | FIXED-PROVEN (classified, ratchet continues) — duplicates classified: `ConnState.latest` deleted (query is the single copy); diagnostics deque+mirror = storage/publication mechanism; per-hook mirrors = the seeded-mirror mechanism. Demo signals/hooks moved to quarantined `src/examples/` (excluded from template-skin count); template signal-sites now 0. Counts updated below; drift still fails. | Each duplicate classified here as bridge/mechanism (with reason) or removed; counts only ever shrink via ledger updates. |
| P-11 | Facade bypass | Ext reaches core only through `sample_core::app`. | FIXED-PROVEN — `DataKey` re-exported via `sample_core::app`; ext imports via facade only; script rule 16 widened to crate-root type imports. | Facade re-exports `DataKey` (and script rule 16 widened to root imports), or the import moves behind the facade. |
| P-12 | Blind testing / low development observability | For any Rust app built on `app-model`, a behavior change can be understood, reproduced, and localized without guess-run-rebuild loops. Execution is observable, state is inspectable, scenarios are deterministic/reproducible, failures localize to a layer, and runtime behavior can explain decisions. | RED — problem recorded; no solution chosen yet. Research pending (professional/enterprise practice, then Rust ecosystem/libs/guides/docs). Scope is `app-model`-level (reusable across apps), not app-specific. | Problem recorded; research completed; solution/design direction chosen; deterministic observable/inspectable scenario workflow proven for `app-model` apps with a fast feedback loop. |

## Inventories (machine-counted every CI run)

| Metric | Baseline | Notes |
|--------|----------|-------|
| `signal-sites` in `src/` + `App.tsx` | 11 | 7 seeded section mirrors (incl. push), 2 form drafts, 1 diagnostics tab, 1 diagnostics-open toggle. (`opError` deleted with the TS action runner; action state is Rust-owned.) Any new site must be classified here. |
| `mutex-option-core` in `crates/core/src` | 1 | 1 push registrar slot (structural, classified). Push facts themselves are query state (P-02). |
| `pending-fetchers` in `lib.rs` | 2 | Deferred offline closures (P-01). Invisible in snapshots by design; count ratchets. |

## How a change presents itself

1. Touching a row's code: update the row + baseline in the same commit.
2. Adding any state copy, literal, or bypass: new row or explicit
   classification under P-10 first — the script fails otherwise.
3. CI output is the presentation: `KNOWN VIOLATION` (listed, tracked),
   `NEW VIOLATION` / `STALE BASELINE` / `INVENTORY DRIFT` (red, act).
