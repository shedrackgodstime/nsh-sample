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
5. **Fetch windows as policy (W0-W5).** Need mapping of windows to classes/admission gates + network/battery/data-saver profile inputs.
6. **W0 seed guarantee.** Bootstrap exists, but "core surfaces render without network after bootstrap" needs explicit seed-set conformance and warm-cache completeness checks.
7. **Query/M8 boundary cleanup.** `QueryManager::refresh()` remains an on-demand trigger outside M8 (migration source; see scope audit). Product fetch must enter via M8.

## Required M8 API/behavior (proposed)

- `note_navigation_intent(identity|scope, ids)` / `promote(...)` input.
- Admission order key includes effective class after promotion + fairness/age.
- `join_or_enqueue(identity)` returns joined/in-flight/queued/admitted.
- Preempt rule: when admitting W1, scheduler may defer/cancel W4/W5 occupants up to budget; never cancel W1/W2 reusable work.
- Cancel reason taxonomy includes `PromotionPreempted`, `NoLongerRelevant`, `BudgetYield`.
- Profile input: `NetworkClass {Unmetered,Metered,Offline,Unknown}`, `DataSaver`, `LowBattery`.
- Conformance: cases C6/C8/C10 from QueryState v2 contract.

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