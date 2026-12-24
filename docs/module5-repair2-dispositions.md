# Module 5 Repair Dispositions (round 2 — post-repair audit)

Companion to [`module5-post-repair-audit.md`](module5-post-repair-audit.md)
(CONDITIONAL PASS; B-1/B-2/B-3 blocking, M-1..M-5 major, m-1..m-5
minor). This file records what was repaired in this round, what it
changed in the frozen four (each justified as a demonstrated gap),
and what remains partial. **Not committed until instructed.**
Module 5 is **not declared frozen** by this round.

## Repairs

| Finding | Repair | Evidence |
|---|---|---|
| B-1 gate spin + nested transition | Gate is Condvar-backed blocking reentrant (owner+depth); `begin_scope`/`clear_scope` use `try_transition` — nested/concurrent transitions reject `TransitionInProgress` without advancing the durable generation; gate never held across listener dispatch (publish drops gate before bus dispatch; bootstrap holds no gate) | `repair_b1_nested…`, `repair_b1_gate_panic…` (8-thread race: ≥1 win, all others typed rejection) |
| B-2 rehydration | `rehydrate_scope` seeds volatile := durable exactly once; `rehydrated_handle()` idempotent (preserves lifecycle progress, verified via Degraded surviving re-adoption); same-namespace `begin_scope` after restart = **adoption** (no advance); genuine switch advances once; adoption stamps fresh managers | `repair_b2…`, `probe_rehydration…`, probe02 updated |
| B-3 claim guard error conflation | `GuardOutcome::{Current,Stale}` typed channel in both store ports; claim returns `ScopeStale` for stale, `Store` only for genuine failures; spine pre-guard retained as fast path only | `repair_b3_claim_guard_typed_stale` (attempt_count stays 0) |
| M-1 availability source | Availability now derived **only** from query outcomes (`query_outcomes` closure fed by scoped snapshots), baseline and post-apply; store-row presence no longer substitutes. Contract §6.3/§6.6 clarified in-document | `probe_bootstrap_success_reaches_ready`, probe09 |
| M-2 composite baseline | Bootstrap performs ONE scoped query load; availability outcomes come from that load (single read epoch), then post-apply re-derivation from a second scoped load — no independent store reads in the availability path. Store batch read (`snapshot_sections`, one tx) retained for the torn-baseline detector probe | `probe14…` (store-level), bootstrap probes |
| M-3 opaque handle | `ScopeHandle` fields private; accessors `namespace()`, `durable_generation()`, `readiness_token()`, `record_scope()`; construction only via spine (`begin_scope`/`rehydrated_handle`). Contract/README wording corrected: spine entries are the sanctioned path; frozen unscoped paths remain for standalone use and are NOT claimed sealed | API review; compile-level (tests updated to accessors) |
| M-4 linearization probe | Switch constructed *inside* transport (post-guard-commit, pre-return): attempt completes, transport ran once, new scope untouched | `probe13c_initiation_linearization` rewritten |
| M-5 probe01 error arm | Specific refusal assertion (busy/locked/snapshot wording or 0 rows); spine half asserts stale rejection + zero writes | `probe01…` rewritten (true deferred-tx interleaving) |
| m-1 mismatch leaves Reconciling | Mismatch now calls `reconcile_failed` before returning | code + probe06_08 |
| m-3 post-initiation entry public | Documented: spine is the only intended caller; entry is on the frozen coordinator for shape-sharing with `attempt`. Visibility narrowing rejected: `pub(crate)` would break the frozen module's standalone composability story — recorded as accepted convention, not structure | delivery docs |
| Fingerprints (prev. round) | Empty/blank canonical request rejected pre-tx | `probe_empty_fingerprint_rejected` |

## Demonstrated frozen-module changes (this round)

1. **Delivery**: `GuardOutcome` + `guard_scope_typed` (default
   delegates to `guard_scope`); claim path uses the typed channel.
   Justification: §5.6.1 ordering is unobservable without a typed
   stale result (B-3).
2. **Query**: scoped stamps (`ObsInner.scope_generation`),
   `swap_in_scoped`, `activate_pending_scoped`, manager
   `load_initial_scoped`/`load_scoped`/`reset_all_scoped`, scoped
   reset narrowed to `pub(crate)`. Justification: §6.5 atomic
   suppression has no window-free construction without the stamp
   at swap time; public reset violated B4.
3. **Readiness**: `rehydrate_scope` (from previous round, retained).

No other frozen behaviour changed; all pre-existing suites pass
unmodified in both configurations.

## Contract clarifications (not silent redefinitions)

- **§6.3/§6.6 (availability):** availability is a function of
  **query snapshot outcomes** for the current scope (post-load /
  post-apply), mapped by the host-declared mapper. Store-row
  presence is not availability.
- **§6.5 gate:** the in-process gate never spans listener
  dispatch; ordering is by durable-head guard + atomic stamp at
  swap. Nested transitions are typed rejections.
- **§4.2 restart:** adoption (not re-begin) is the restart flow;
  `begin_scope` same-namespace adopts, different namespace switches.

## Remaining limitations (honest)

- Frozen unscoped Query/Command paths remain public for standalone
  use; composition hosts must route scoped work through spine
  entries. Sealing is by spine API shape (opaque handle, typed
  transitions), not by removing standalone surface.
- `attempt_after_initiation` is public on the frozen coordinator
  (m-3 disposition above).
- §6.4 cross-process consistency requires a snapshot-capable
  store; the reference SQLite adapter provides it (WAL deferred
  read tx). Per-section adapters must fence writers — obligation
  stated, not proven for such adapters.
- Probe 3 restart replay is through a fresh manager + bootstrap
  (strengthened this round); probe 15/16 races are constructed at
  the gate/stamp level, not with a mid-flight loader thread.

## Test evidence

- `cargo test -p app-model`: 69 unit + 6 + **24 composition** +
  4 + 8 + 2 + 2 + 4 + 5 + 1 doctest — all pass.
- `--features tokio-watch`: 71 unit, same composition suite — pass.
- `scripts/check-boundaries.sh`: ok.
- Composition suite grew 18 → 24 tests (added: bootstrap success,
  rehydration, empty fingerprint, B-1 nested, B-1 gate race,
  B-2 adoption, B-3 typed stale, 15/16 constructed races,
  probe03 replay).
