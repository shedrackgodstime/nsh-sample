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
| P-01 | Inconsistent behavior: dual refresh paths | One refresh mechanism. The tunnel path defers offline fetchers, auto-retries on reconnect, and sets `can_retry` by the frozen rule. | FIXED-PROVEN — facade defers offline (pending kinds drained on reconnect, ext re-issues) and online failures retry via `fail_refresh` on both paths; deterministic outcomes + 30s fetch timeout. Proof: `tests/application.rs` offline-deferral + retry-eligibility tests through the tunnel path. | Facade-level offline/reconnect/retry test passes against the tunnel path; sync/async divergence deleted. |
| P-02 | Hidden state: push facts invisible | Every fact core holds is an observable query snapshot. No write-only slots. | FIXED-PROVEN — `PushState` observable query (`observe_push`), seeded Ready, diagnostics recorded on every setter; facade getters + ext `on_push`/`initial_push` + TS `usePush`. Proof: `tests/ports.rs` push-state assertions. | Push state published as a query through facade to TS, or subsystem removed. Inventory baseline `mutex-option-core` drops accordingly. |
| P-03 | Invented fallback: fabricated profile identity | Core never invents IDs or rows. Writes obey the same session gate as reads. | FIXED-PROVEN — `rename_profile` derives id from the stored session (no fallback); all writes gate on the session snapshot like reads. Proof: `tests/application.rs` rename test (signed-out refused; created profile id is the session's). | Fallback deleted; no-profile rename is an honest Err; signed-out writes gated or explicitly decided + tested. |
| P-04 | Shell-owned gating: session gate collapses states | The shell selects pages only from frozen snapshot states. `Error` is never presented as signed-out. | FIXED-PROVEN — the shell renders one `SessionGate` (`src/ui/session-gate.tsx`); it branches on the generated session `status` (`ready` → dashboard, every other state → login), and `LoginPage` renders core's error text + `retry_session`. Proof: `src/ui/session-gate.tsx`; `scripts/check-boundaries.sh` no longer finds a data-presence gate in `App.tsx`. | Session presented through the frozen matrix (incl. Error + retry intent), or an explicit tested decision that Error→Login is intended. |
| P-05 | Per-section inconsistency: diagnostics off-matrix | Every section, diagnostics included, crosses as the same frozen snapshot shape. Recording policy lives in one place. | FIXED-PROVEN — `DiagnosticsSnapshot` carries the standard section fields; feed starts Unresolved (no seeded Ready-empty); recording is unconditional in core (bounded), visibility gated once in ext (`diagnosticsEnabled`). | Diagnostics snapshot carries status/refreshing/error/message/can_retry; release recording decided once (in core) and tested. |
| P-06 | Invented copy in TS: diagnostics page | Presentation renders core text verbatim; filtering/slicing of app data does not live in pages. | FIXED-PROVEN — invented literals removed (`(error present)`, initializing/empty/count lines); errors render core text verbatim; category filtering compares the generated union (`event.category === tab`). Slicing classified as debug presentation windowing (last 6/40), not state policy. | Page renders core-owned text only, or each literal is moved into a core snapshot message. |
| P-07 | Misleading state explanations | An `Empty` message is authoritative for the state it names. Gated ≠ absent. | FIXED-PROVEN — profile empty message is gate-accurate (`No profile available`); signed-out writes fail `NotSignedIn` instead of misleading store messages. Proof: lifecycle pins updated + rename/gate test. | Gated outcomes carry gate-accurate messages (or none), pinned by lifecycle tests for signed-out-with-data. |
| P-08 | Hangs are silent | A refresh that never settles is visible and bounded. | FIXED-PROVEN — `refresh::with_timeout` (30s, `futures-timer` race in `application.rs`) settles stuck fetches into query Error. Proof: unit tests `timeout_fires_for_a_never_returning_fetch`, `fast_fetch_wins_the_race`. Same-query listener write remains the documented deadlock contract in `queries`. | Timeout/deadline policy in core with a test proving a stuck fetch settles into Error. |
| P-09 | Frozen state invisible in UI | Every reachable snapshot combination is representable in DataSlot. | FIXED-PROVEN — DataSlot empty branch renders the refreshing indicator (and error line) like ready. Proof: `src/ui/data-slot.tsx` empty branch; headless suite green. | DataSlot empty branch renders refreshing, with a component-level proof or test. |
| P-10 | Second truths accumulate silently | Every stored copy of a fact beyond its query is inventoried and classified. | FIXED-PROVEN (classified, ratchet continues) — duplicates classified: `ConnState.latest` deleted (query is the single copy); diagnostics deque+mirror = storage/publication mechanism; TS `opError` = operation-scoped transient feedback; per-hook mirrors = the seeded-mirror mechanism (one generated mirror per section, copy included). Counts updated below; drift still fails. | Each duplicate classified here as bridge/mechanism (with reason) or removed; counts only ever shrink via ledger updates. |
| P-11 | Facade bypass | Ext reaches core only through `sample_core::app`. | FIXED-PROVEN — `DataKey` re-exported via `sample_core::app`; ext imports via facade only; script rule 16 widened to crate-root type imports. | Facade re-exports `DataKey` (and script rule 16 widened to root imports), or the import moves behind the facade. |
| P-12 | Truth drift: hand-written wire surfaces | One Rust declaration owns every fact and its wire shape. Snapshot DTOs, per-field converters, TS mirrors, status unions and visible copies are generated or do not exist. | FIXED-PROVEN — `sample_core::for_each_section!` is the one section declaration; core types derive `Serialize`/`JsonSchema`; ext has one generic `Wire<T, K>` and no snapshot DTOs (`snapshots.rs` deleted); `truth-gen` emits ext aliases, `.nsh/types` declarations, `src/generated/{wire,sections}.ts` and `docs/generated/FACTS.md`; `truth --check` + boundary rules 22–25 fail stale/hand-written/cast/static-copy surfaces. Proof: `crates/truth-gen`, `ext/.../wire.rs`, `scripts/check-truth.sh`. | Any new fact, field, copy or section must change the Rust declaration and regenerate; a second shape cannot be expressed in TS/ext. |

## Inventories (machine-counted every CI run)

| Metric | Baseline | Notes |
|--------|----------|-------|
| `signal-sites` in `src/` + `App.tsx` | 12 | 7 seeded section mirrors (incl. push), 1 `opError`, 3 form drafts, 1 diagnostics tab. Any new site must be classified here. |
| `mutex-option-core` in `crates/core/src` | 2 | 1 push registrar slot + 1 erased bus-subscription guard in the manager (both structural, classified). Push facts themselves are query state (P-02). |
| `pending-fetchers` in `lib.rs` | 2 | Deferred offline closures (P-01). Invisible in snapshots by design; count ratchets. |

## How a change presents itself

1. Touching a row's code: update the row + baseline in the same commit.
2. Adding any state copy, literal, or bypass: new row or explicit
   classification under P-10 first — the script fails otherwise.
3. CI output is the presentation: `KNOWN VIOLATION` (listed, tracked),
   `NEW VIOLATION` / `STALE BASELINE` / `INVENTORY DRIFT` (red, act).
