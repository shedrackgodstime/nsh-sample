# M8 Freeze Audit (refresh)

Status: **FROZEN (M8 code scope)** — no unresolved correctness failure found in tested scope; remaining follow-ups are product ergonomics/integration, not authority bypasses.

Date: 2026-03-27 (local)

## Scope
- M8 fetch orchestration (`crates/app-model/src/fetch_orchestration/*`) as single fetch-decision authority.
- Query state contract v2 (only path) in `crates/app-model/src/query/mod.rs`.
- Composition bootstrap boundary (`crates/app-model/src/composition/spine.rs`).
- Contract refs: `docs/module8-invariant-specification.md`, `docs/fetch-timing-priority-contract-v0.md`, `docs/query-state-v2-contract.md`, `docs/module8-fetch-timing-amendment.md`.

## Decisions locked
- **1A:** bootstrap remote fetch is M8-admitted work only. Composition cannot fetch: Spine exposes `begin_bootstrap` -> external/M8-admitted fetch -> `finish_bootstrap_with_remote|without_remote` with opaque `BootstrapArm`.
- **2A:** preemption is slot-starvation only. Byte-pressure preemption is not used because cancelling an occupant does not refund spent byte budget.

## Proven (tests)
- Full app-model lib: **316 passed, 0 failed** (includes W0 1A scheduling proof).
- C6/R1/R2: nav promotion raises effective class, reorder before lower class, no in-flight duplicate (`navigation_promotion_*`).
- R3 slot starvation (narrow): lower Bulk/Background occupant preempted for Critical pressure; tombstone reason `Preempted`; W1 admitted. Fallback safe when lifecycle finish cannot complete (cancel+tombstone, no same-turn slot steal).
- W4/W5 policy gate (general, host-declared `FetchPolicy`): Bulk/Background deferred when disallowed; Critical/Foreground unaffected; deferral is non-terminal (admits when policy allows).
- Query v2 only path: no raw error field, no `can_retry`, no `Status` enum, no string `fail_refresh`; typed `defer_refresh` only (crate-internal). Refresh keeps usable data / calm stale state.
- Composition bootstrap contract: 8 tests migrated to M8-owned split primitives and passing.

## Remaining (explicit, non-blocking)
- Product code should use `schedule_bootstrap_remote_fetch` (M8) after `begin_bootstrap` (local seed) for W0; helper+test exist (`w0_bootstrap_remote_fetch_is_m8_scheduled_not_direct`).
- Preemption observability: `TurnReport.preemptions_issued` + tombstone reason `Preempted` (sufficient for now).
- Byte-pressure handling remains budget-refill/window based (by 2A).
- Broader CI/conformance matrix can be rerun on release.

## Bypass check
- No `QueryManager::refresh()` product path.
- No public `Spine` fetch-taking bootstrap.
- `begin_refresh`/`defer_refresh` crate-internal.
- `QueryState` `#[non_exhaustive]`, no raw error.
- Policy gate is host-declared trait (no device/network/battery taxonomy).
