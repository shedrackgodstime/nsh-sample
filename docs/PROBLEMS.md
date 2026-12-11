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
| P-01 | Inconsistent behavior: dual refresh paths | One refresh mechanism. The tunnel path defers offline fetchers, auto-retries on reconnect, and sets `can_retry` by the frozen rule. | RED — facade async path (`application.rs`) never stores a pending fetcher and fails everything `no_retry`; deferral/retry proven only on the sync path (`tests/ports.rs`). | Facade-level offline/reconnect/retry test passes against the tunnel path; sync/async divergence deleted. |
| P-02 | Hidden state: push facts invisible | Every fact core holds is an observable query snapshot. No write-only slots. | RED — token/error/press/notification are `Mutex<Option<…>>` slots with no query, no facade getter, no TS surface; registrar never invoked from TS. | Push state published as a query through facade to TS, or subsystem removed. Inventory baseline `mutex-option-core` drops accordingly. |
| P-03 | Invented fallback: fabricated profile identity | Core never invents IDs or rows. Writes obey the same session gate as reads. | RED — `rename_profile` falls back to `id: "u1"` (`services.rs:57`) and saves while signed out. | Fallback deleted; no-profile rename is an honest Err; signed-out writes gated or explicitly decided + tested. |
| P-04 | Shell-owned gating: session gate collapses states | The shell selects pages only from frozen snapshot states. `Error` is never presented as signed-out. | RED — `App.tsx:21` gates on `data != null`; a session load failure renders the login form. | Session presented through the frozen matrix (incl. Error + retry intent), or an explicit tested decision that Error→Login is intended. |
| P-05 | Per-section inconsistency: diagnostics off-matrix | Every section, diagnostics included, crosses as the same frozen snapshot shape. Recording policy lives in one place. | RED — `DiagnosticsSnapshot` carries only `events`; feed is born `Ready(empty)`; `record()` no-ops in release while ext re-gates visibility. | Diagnostics snapshot carries status/refreshing/error/message/can_retry; release recording decided once (in core) and tested. |
| P-06 | Invented copy in TS: diagnostics page | Presentation renders core text verbatim; filtering/slicing of app data does not live in pages. | RED — category filters, slices, `"(error present)"`, initializing/empty literals in `Diagnostics.tsx` (baseline-listed phrases). | Page renders core-owned text only, or each literal is moved into a core snapshot message. |
| P-07 | Misleading state explanations | An `Empty` message is authoritative for the state it names. Gated ≠ absent. | RED — signed-out profile says "No profile saved yet" with data stored; gated toggle says lesson "is not in the local store". | Gated outcomes carry gate-accurate messages (or none), pinned by lifecycle tests for signed-out-with-data. |
| P-08 | Hangs are silent | A refresh that never settles is visible and bounded. | RED — `RemoteData` futures awaited with no timeout anywhere in `application.rs`; stuck = `refreshing` forever. Also documented: same-query listener write deadlocks. | Timeout/deadline policy in core with a test proving a stuck fetch settles into Error. |
| P-09 | Frozen state invisible in UI | Every reachable snapshot combination is representable in DataSlot. | RED — `Empty + refreshing` is a pinned core state but DataSlot's empty branch shows no refreshing affordance. | DataSlot empty branch renders refreshing, with a component-level proof or test. |
| P-10 | Second truths accumulate silently | Every stored copy of a fact beyond its query is inventoried and classified. | RED — inventories baselined: `signal-sites`=11, `mutex-option-core`=6, `pending-fetchers`=2. Known duplicates: `ConnState.latest` vs connectivity query, TS `opError` vs snapshot errors, diagnostics deque vs published mirror, per-hook TS mirrors. | Each duplicate classified here as bridge/mechanism (with reason) or removed; counts only ever shrink via ledger updates. |
| P-11 | Facade bypass | Ext reaches core only through `sample_core::app`. | RED — `snapshots.rs:6` imports `DataKey` from the crate root; facade does not re-export it. | Facade re-exports `DataKey` (and script rule 16 widened to root imports), or the import moves behind the facade. |

## Inventories (machine-counted every CI run)

| Metric | Baseline | Notes |
|--------|----------|-------|
| `signal-sites` in `src/` + `App.tsx` | 11 | 6 seeded section mirrors, 1 `opError`, 3 form drafts, 1 diagnostics tab. Any new site must be classified here. |
| `mutex-option-core` in `crates/core/src` | 6 | 5 push slots (P-02) + 1 erased bus-subscription guard in the manager (structural, classified). |
| `pending-fetchers` in `lib.rs` | 2 | Deferred offline closures (P-01). Invisible in snapshots by design; count ratchets. |

## How a change presents itself

1. Touching a row's code: update the row + baseline in the same commit.
2. Adding any state copy, literal, or bypass: new row or explicit
   classification under P-10 first — the script fails otherwise.
3. CI output is the presentation: `KNOWN VIOLATION` (listed, tracked),
   `NEW VIOLATION` / `STALE BASELINE` / `INVENTORY DRIFT` (red, act).
