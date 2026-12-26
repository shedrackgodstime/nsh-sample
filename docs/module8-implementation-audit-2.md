# Module 8 Implementation Audit #2 (delta, in-session)

Date: 2026-03-27
Target: uncommitted M8 implementation in `nsh-sample` (`crates/app-model/src/fetch_orchestration/**`, additive WP0 surfaces in `crates/app-model/src/query/mod.rs` + `src/lib.rs`, `tests/fetch_common/*`, `tests/fetch_sqlite.rs`).
Authority: `docs/module8-invariant-specification.md` (stable), `docs/module8-implementation-design.md` (approved), `docs/module8-implementation-audit-1.md`, `docs/module8-implementation-repair-dispositions.md` (claims verified below, not trusted).
Scope: delta over audit-1 corrections 1–12 + the repair-touched seams. This pass was executed in-session (subagent audit attempts hit provider usage limits); it is evidence-backed but not an independent auditor.

## 0. Evidence runs

- `CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER= cargo test -p app-model` → PASS (`lib` 299 passed; all integration/doc suites pass incl. `fetch_sqlite` 9 passed).
- `CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER= cargo test -p app-model --features tokio-watch --lib` → PASS (246 passed).
- `bash scripts/check-boundaries.sh` → `boundaries ok`.
- `git diff --unified=5 -- crates/app-model/src/query/mod.rs` confirms WP0 functional additions (`ActivationRecord` field/recording + finisher/polling surfaces) with no unrelated churn outside the additive surface; no other frozen module diffs.

## 1. Audit-1 correction disposition (code-verified)

### 1 — Duty-10 attribution / durable refusal: HOLDS (with one watch)
- `planner.rs:2962-3095` `duty_token_polling`: interval-scoped `(since, now]`; attributes delta to durable claimed-in-interval arms (`claim_samples`), live attempts, bootstrap-epoch window overlap (`bootstrap_window_opened_at_virtual_ms` / closed bound), scope-transition epoch, and declared-local-baseline epoch (`last_local_baseline_epoch_virtual_ms`, interval-scoped). Foreign delta records `ViolationKind::ForeignTokenBump` once and persists refusal via `evidence_refuse`.
- `evidence_refused` is durable in counters (`plan_store.rs` counter surface; `planner.rs:709-739`) and cleared only by `evidence_clear` at evidence-success finish (`planner.rs:4491`); not cleared at claim.
- Watch: bootstrap-attributable predicate is conservatively redundant (`opened <= now && ... || opened > since || closed > since`) — safe (over-attributes rather than false-foreign-bumps) but should be simplified for clarity in a follow-up; not a correctness defect.

### 2 — Bootstrap window close / duty-3b gating: HOLDS
- `bootstrap_window_open` restored on engage (`planner.rs:796-805`) and closed in `record_bootstrap_outcome_inner` for both new and already-recorded branches (`2306-2311`, `2353-2355`); `bootstrap_window_closed_at_virtual_ms` recorded. `cancel_bootstrap_registration_inner` refuses in-flight while window open. Duty/record paths gate on `bootstrap_window_is_open()`.

### 3 — (b) lifecycle: HOLDS
- `record_bootstrap_outcome_inner` (`~2275-2475`): Ready requires evidence (`BootstrapEvidenceRequired`); `bootstrap_evidence_ok` requires ready/not-refreshing and stamp match vs `expected_stamp_for` (fail-closed for handle when missing). Cancelled/tombstoned does not increment `b_count` (`!completed && !cancelled`); failure increments b_count and, when policy allows and not exhausted, enqueues a same-episode ordinary re-drive registration+works-ledger (`redrive_b_on_failure` honoured). Window closes in recording tx; token sample re-baselined on evidence. `bootstrap_released` is durable in counters (used elsewhere in planner). `register_bootstrap_inner` validates budget (`validate_budget` rebuild incl. B charges) and charges slots in-tx.

### 4 — Tombstones / admission / nonce: MOSTLY HOLDS (minor residual)
- `register_inner` mints nonce before duplicate validation when zero; explicit nonzero reuse refused (`planner.rs:1280-1335`). Ledger reserved before M7 work registration.
- Tombstones discharged/reconciled (`reconcile_tombstones`), cancellation tombstones durable; `tombstone_reason_for` consulted (e.g. delegated drive skips tombstoned). `episode_terminal` set on terminalization (`mark_episode_terminal`, cancel/bootstrap paths).
- Residual: `register_inner` performs an outer counter-mint then a second mint inside the tx for the zero case (redundant but not double-counting because outer set `rec.episode_nonce` nonzero before tx); also lacks `turn_gate_lock` (other mutating entry points do take it / are turn-driven) — low-risk but worth aligning.

### 5 — Slots/floors: HOLDS (code-level)
- `admission.rs`: per-class reserved partitioning (`own_reserved_slots`/`shared_slots`), `slot_available` denies when class would consume another class's reserved floor; `bucket_available`/`spend_bucket` enforce reserved byte share then shared bucket. `validate_budget` enforces reserved+Σslot floors ≤ G. Planner uses `bucket_available`/slot checks and waiter reclassification paths (present in planner; covered by added tests).

### 6 — Owner epoch fencing / turn serialization: HOLDS
- `ensure_epoch_current` + `EpochFencedStore` (`fenced_store` used pervasively; `planner.rs:666-700`) refuse stale engaged epoch; engage claims epoch and stores `expected_epoch`. `turn_gate_lock()` serializes turn (`used by turn path`). `fetch_sqlite.rs`/tests include owner-epoch/zombie coverage (per dispositions + suite).

### 7 — Expected stamp / production probe: HOLDS
- `expected_stamp_for` (`planner.rs:2643-2685`) derives from engaged handle/currency probe or durable latch; returns `None` for missing handle-less latch (fail closed) — no M7 validity-generation fallback. Non-session evidence path returns false when no probe or no expected stamp (`4590-4635` area). Session/bulk path uses planner-synthesized sample but finisher decides by `SessionState::Complete` only (`TokenBoundFinisher`), so no false evidence from missing stamp.
- `ObservableQueryProbe<T>` exists in `types.rs` (production adapter) and tests exercise real `ObservableQuery` paths; `ScriptedProbe` no longer echoes expectation.

### 8 — Clocks: HOLDS (per tests + code)
- Re-anchor/epoch/delay clock matrix tests landed in `fetch_orchestration/tests.rs`; engage folds virtual persistence into re-anchor tx (`persist_virtual_now` / transact path) and errors propagate typed.

### 9 — Entitlement: HOLDS
- `entitlement_ok_binding` treats unknown/stale as not-granted (only explicit `Granted` passes). Duty-7 fires gain/loss on transitions (per planner code), `validate_first_use_inner` revalidates snapshot binding, session snapshots entitlement at create (`planner.rs` session create/validate_first_use). Revoked entitlement paths revoke sessions / deny arms.

### 10 — Dead policies/mechanisms: HOLDS (implemented; breadth covered by tests)
- `latch_once`, `PeriodicRefire` handling, I6.3′ supersede (`supersede_inner`), waiter recovery, endpoint declaration/SpineFilter refusal, present_activation refusal/latch semantics, lease check at finish / expiry-window disposal present in planner (multiple grep-confirmed sites). Specific behavioral edge cases rely on the added §15 tests.

### 11 — Tests: IMPROVED, not a single shared harness
- 299 lib tests total (up from 243) plus integration suites including `fetch_sqlite` (9). Audit-1 named gaps largely landed as unit/sqlite tests per dispositions.
- Residual (known, non-blocking for this delta): no single factored `run_fetch_conformance_suite` over both mem+SQLite adapters; SQLite planner wiring is exercised by `fetch_sqlite.rs` but not the full unit matrix. This matches the disposition note and F8 (test-only SQLite adapters).

### 12 — Architecture: HOLDS
- `PlannerConfig.blob_store` generalized to `Arc<dyn BlobStoreDyn>` (`types/mod` config surface; planner uses `blob_apply` dyn). `fetch-auth` literal removed. `query/mod.rs` diff is additive WP0 only. No NSH/login/auth vocabulary introduced in crates; boundaries check passes; tokio behind feature (`async_driver.rs`, feature-gated).

## 2. Remaining risks / not fully proven here

1. **No independent second audit pass** (this is in-session). A fresh auditor should falsify corrections 4/5/10 edge cases (tombstone+admission ordering under all arm kinds, waiter slot reclassification on every leave path, PeriodicRefire + supersede + episode exhaustion interactions).
2. **SQLite not wired into the full conformance matrix** (only targeted `fetch_sqlite.rs` cases). `BlobStoreDyn` generalization exists but a compile-time wiring test against `SqliteBlobStore` inside the planner path would close the gap.
3. **Bootstrap-attributable predicate complexity** in duty 10 (conservative but opaque).
4. **register_inner minor redundancy/race surface** (outer+inner nonce mint; no turn_gate) — align with other mutating entry points.
5. **Session-evidence synthetic `HandleGeneration(0)` placeholder** is harmless because `TokenBoundFinisher` ignores it for session-complete, but it is misleading; consider an explicit session-only expectation kind or a comment-tightened constructor.

## 3. Verdict

- Corrections 1,2,3,5,6,7,8,9,12: **hold** on code+tests.
- Corrections 4,10,11: **hold with minor residuals** (not load-bearing defects evidenced).
- Overall: **CONDITIONAL PASS for freeze candidacy**, pending one independent delta/implementation audit confirming no missed edge-case composition in corrections 4/5/10 and (optionally) a small cleanup for risks 3–5.

No code changed by this audit. No commit.
