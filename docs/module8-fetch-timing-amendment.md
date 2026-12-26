# M8 Amendment Note — Fetch Timing / Navigation Promotion (v0)

Status: gap note (no code). Date: 2026-03-27.
Depends on: `docs/fetch-timing-priority-contract-v0.md`, `docs/module8-invariant-specification.md`.

## Why

M8 currently provides single fetch authority, classes/budgets, coalescing, bootstrap window, cancellation, and arm driving. The new fetch-timing contract requires additional scheduler behavior M8 does not fully express.

## Gaps vs M8 current implementation/spec

1. **Navigation promotion (R1).** No explicit input to promote an identity from W3-W5 to W1/W2 on navigation intent/commit. Needed: `promote(identity, target_class, reason)` (or equivalent) that reorders admission without duplicating work.
2. **Join in-flight on promotion (R2/R4).** Coalescing exists by identity, but contract requires explicit "join existing in-flight/reusable prefetch; do not abort reusable work" semantics across priority change.
3. **Preempt/defer lower classes (R3).** Budgets exist, but active starvation prevention for visible W1 over W4/W5 needs an explicit rule (pause/defer/cancel losers; bounded).
4. **Reusable in-flight protection (R4).** Cancellation policy must distinguish irrelevant speculative work (cancel/defer) from reusable work serving promoted target (keep).
5. **Fetch windows as policy (W0-W5).** Need mapping of windows to classes/admission gates + host-declared policy profile/constraint inputs (abstract; no device taxonomy in model).
6. **W0 seed guarantee.** Bootstrap exists, but "core surfaces render without network after bootstrap" needs explicit seed-set conformance and warm-cache completeness checks.
7. **Query/M8 boundary cleanup.** `QueryManager::refresh()` remains an on-demand trigger outside M8 (migration source; see scope audit). Product fetch must enter via M8.

## Required M8 API/behavior (proposed)

- `note_navigation_intent(identity|scope, ids)` / `promote(...)` input.
- Admission order key includes effective class after promotion + fairness/age.
- `join_or_enqueue(identity)` returns joined/in-flight/queued/admitted.
- Preempt rule: when admitting W1, scheduler may defer/cancel W4/W5 occupants up to budget; never cancel W1/W2 reusable work.
- Cancel reason taxonomy includes `PromotionPreempted`, `NoLongerRelevant`, `BudgetYield`.
- Profile input: host-declared abstract `FetchPolicyProfile`/constraint flags (model-owned shape, host-mapped meaning); no device/network/battery taxonomy baked into core.
- Conformance: cases C6/C8/C10 from QueryState v2 contract.

## C6/R3 investigation (2026-03-27, not ignored without analysis)

Repro (local test): `navigation_promotion_preempts_lower_class_when_slot_starved` (now setup-valid).
Observed: promoted Critical W1 candidate is not admitted (`a_attempts == 0`) when the only slot is held by an in-flight Bulk occupant.

Code path:
- `planner.rs` admission pass computes `slot_ok = slot_available(...)`; when `!force_admit && (!slot_ok || !byte_ok)` it `continue`s (starves/defers). No preemption path.
- Occupant is a real in-flight claim (attempt ledger + claim sample + `slots_in_use` charged).
- Existing primitives: `tombstone_and_request`, `request_arm_cancellation`, `consume_triggers`, `reconcile_tombstones`/expiry, slot counters, claim/lease fences.

Why the quick patch was rolled back (unsafe):
- It terminalized the occupant registration and decremented `slots_in_use` ad hoc. This bypasses normal lifecycle/counter reconciliation ordering and risks slot/ledger/lease/fence drift (double-release, orphaned in-flight claim accounting, wrong terminalization).
- Correct fix must use existing cancellation/reconciliation paths and preserve: owner-epoch fence, claim/lease validity, slot accounting single-source, no same/higher-class preemption, no bootstrap-critical violation, no duplicate attempt, deterministic admission.

Safe implementation checklist (required before code):
1. Select occupant only when candidate is higher priority and occupant is strictly lower + preemptible (Bulk/Background speculative; never Critical/Foreground; never protected bootstrap-critical unless contract allows).
2. Issue cancellation through existing arm-cancellation path (tombstone + executor/coordinator cancel request) with explicit reason (`Preempted`).
3. Release slot/budget only via the same accounting path used by normal cancellation/expiry/reconciliation (no ad-hoc counter decrement).
4. Recompute admission after reconciliation/slot release in same turn; do not loop unbounded.
5. Keep registration/episode/work lifecycle consistent (terminalization only where contract permits; otherwise let normal resolution happen).
6. Add conformance: W1 admitted after preempt; preempted occupant gets typed reason; no slot leak; no duplicate attempt; no higher-class preempt.

Status update (local, no push):
- R3 narrow slot preemption landed in `planner.rs` (`preempt_lower_slot_occupant` + admission wiring). Preempts only Critical/Foreground pressure over Bulk/Background occupant; uses tombstone+cancel request, then `finish_attempt_at(Interrupted)` + M8 `record_attempt_outcome` (normal slot-release path). Unsafe finish falls back to cancel-request-only (no same-turn slot steal).
- Tests passing: `navigation_promotion_raises_effective_class_and_replaces`, `navigation_promotion_does_not_duplicate_inflight_attempt`, `navigation_promotion_reorders_admission_before_lower_class`, `navigation_promotion_preempts_lower_class_when_slot_starved`, `navigation_promotion_preempt_fallback_requests_cancel_without_slot_steal`.
- W4/W5 host policy gate landed (`FetchPolicy` trait, general/no device taxonomy): Bulk/Background deferred when host disallows; Critical/Foreground unaffected. Tests: `host_policy_gate_defers_speculative_without_blocking_critical`, `host_policy_gate_is_deferral_not_terminal`, `c10_policy_defers_speculative_but_nav_promoted_critical_wins`.
- QueryState v2 is now the only query model (no legacy status/error/can_retry/fail_refresh/refresh). `defer_refresh` is typed+crate-internal.
- Composition bootstrap fetch path removed from Spine; replaced by M8-owned split primitives (`begin_bootstrap` -> external/M8 fetch -> `finish_bootstrap_with_remote|without_remote`) with opaque `BootstrapArm`. 8 bootstrap contract tests migrated and passing.
- Decision (user): **1A + 2A**. 1A = bootstrap remote fetch is M8-admitted work (no direct fetch; composition split enforces no fetch-taking bootstrap path; fetch result may be applied only after M8 admission/execution). 2A = slot-starvation preemption only; byte pressure is not preempted (spent bytes are not refunded by cancellation).
- Remaining: a dedicated planner-native bootstrap registration/trigger helper for 1A ergonomics, W0 warm-seed scheduling guarantee wiring, preemption observability counter/report, formal M8 freeze audit update.

## Non-goals / cautions

- Do not weaken M7 lifecycle fences/ownership/epoch safety.
- Do not make query own fetch decisions.
- Do not add blind retries or raw error surfacing.
- Promotion changes scheduling priority, not identity/episode correctness.

## Suggested implementation order

1. Add promotion input + admission reorder (no behavior change for existing callers).
2. Add join/reuse rule for in-flight same-identity work.
3. Add preempt/defer for W4/W5 under W1 pressure.
4. Wire network/data-saver profile gates.
5. Remove/lock down `QueryManager::refresh()` product path.
6. Land conformance tests first.