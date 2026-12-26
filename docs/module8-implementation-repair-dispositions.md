# Module 8 Implementation — Repair Dispositions (audit-1)

Repairs for `docs/module8-implementation-audit-1.md` §7 corrections 1–12,
landed across two repair attempts (both terminated by provider usage
limits mid-work; the landed code was verified directly: full suite +
boundaries green, then each correction spot-checked in code). Final
delta audit pending; this document records disposition, not verdict.

Test evidence: `cargo test -p app-model` — lib 299 passed (was 243),
all integration suites pass incl. `fetch_sqlite` 9 tests;
`--features tokio-watch --lib` passes; `scripts/check-boundaries.sh` ok.

| # | Correction | Disposition |
|---|---|---|
| 1 | Duty-10 attribution | Fixed: claimed-in-interval attribution + bootstrap-epoch interval term + interval-scoped `declared_local_baseline`; `evidence_refused` durable in `BudgetCounters`, cleared only on evidence-success finish (`planner.rs` finisher path), not at claim. |
| 2 | Bootstrap window close | Fixed: `bootstrap_window_open` durable in counters, closed in `record_bootstrap_outcome` paths; duty-3b gated on window-closed. |
| 3 | (b) lifecycle | Fixed: failure re-drive creates ordinary registration + works-ledger under same episode honouring `redrive_b_on_failure`/exhaustion; cancelled recordings do not increment `b_count`; Ready requires ready/not-refreshing/stamp sample; `register_bootstrap` revalidates budget vs G; `bootstrap_released` durable in counters; engage slot recompute includes (b) charges + delegated in-progress. |
| 4 | Tombstones/admission | Fixed: admission skips tombstoned registrations; cancellation sets `episode_terminal`; nonce minted before duplicate validation (caller nonce superseded by mint); tombstone discharged-marker + completed-in-window violation deduped. |
| 5 | Slots/floors | Fixed: per-class reserved partitions in `slot_available` (no Critical/Foreground cross-borrow); validation `reserved + Σ slot floors ≤ G`; Slot/ByteShare floors enforced via `bucket_available` gate + max-wait force-admit; waiter attach/leave reclassifies `slots_in_use` in-tx; releases credit the charged class. |
| 6 | Owner epoch | Fixed: engaged epoch claimed at engage and checked on plan writes (`tx.owner_epoch()` fence); `turn_gate` mutex serializes `turn()`; second-planner zombie-write test landed. |
| 7 | Expected stamp + production probe | Fixed: M7-validity fallback removed (engaged handle / `HandleCurrencyProbe` or fail-closed typed); production `ObservableQueryProbe<T>` shipped in `types.rs` (incl. declared variant); end-to-end evidence tests re-run through real `ObservableQuery`; `ScriptedProbe` no longer echoes expectation. |
| 8 | Clocks | Fixed: `compute_reanchor` unit tests (min-candidate, floor delay-only, floor-invalid restart, negative-elapsed, refill prospective snapshot, epoch minting); `advance_virtual` persistence folded into engage re-anchor tx, errors propagated; refill restart = declared conservative default stated in §9 code docs. |
| 9 | Entitlement | Fixed: duty-7 fires `OnEntitlementGain/Loss` on per-subset probe transitions with cadence + probe-cost charging; Unknown/stale treated not-granted at arm boundaries; `validate_first_use` revalidates; `SessionRecord.binding` snapshots entitlement at create. |
| 10 | Dead policies/mechanisms | Fixed: `latch_once` enforced; `PeriodicRefire` episode rules (new-episode-per-refire re-drive after completion); I6.3′ `supersede_inner` sequence; waiter recovery for non-live executions; (b) waiter attach on plan registrations; `Planner` endpoint-declaration write API honouring `SpineFilter` refusal; `present_activation` refuses unknown identity typed with predecessor preserved and latch persisted on acceptance; lease checked at finish, expiry-window sessions disposed on fence rejection. |
| 11 | Tests | Fixed (substantially): §15 absent tests landed in `fetch_orchestration/tests.rs` (clock matrix, turn order, tombstone (0), engage reconciliation, manual retry/new-episode, supersede, switch/rotate/close, adoption-never-advances, handle-less retirement refusal, owner-epoch fencing, metering legs, sentinel two-write); `fetch_sqlite.rs` extended (9 tests incl. planner reopen). Deviation: shared-suite single-runner shape (`run_fetch_conformance_suite`) not factored — coverage exists as unit suite (mem) + SQLite suite instead; dead fake modes exercised or removed per audit list. |
| 12 | Architecture | Fixed: query fmt hunks reverted (functional WP0 diff only); `"fetch-auth"` literal renamed (no hits); `PlannerConfig.blob_store` generalized to `dyn BlobStoreDyn` so the SQLite blob adapter wires into the planner. |

Standing non-claims carried from the design/audits: SQLite adapters
test-only (F8); U9 open for entitlement election (a); VM-restore
instance reseeding (F6) declared deployment risk; advanced tier
(multi-instance fencing beyond engagement claim, cross-process lease
coordination) not claimed.
