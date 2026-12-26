# Module 8 Cross-Module Scope Audit (line/function)

Date: 2026-03-27 (post-commit `c2b2eb8`)
Scope: all `crates/app-model/src/*` modules + `ext/nsh-sample-native` for M8 (fetch orchestration) responsibility leakage/duplication.
Method: signature inventory (`rg`/manual) + body inspection of suspect functions. No code changed.

## M8 responsibility (authority boundary)

M8 owns fetch-decision authority: what/when/whether to fetch, admission (class/budget/floor/reservation/byte bucket), coalescing + episode identity/lifecycle, bootstrap orchestration (election/window/recording/re-drive/reconcile decision), clock/stamp policy, entitlement-as-fetch-gate, cancellation/reconciliation policy for fetch arms, delegated-session fetch orchestration, finisher/probe sampling contract. Other modules may expose primitives/mechanics; they must not decide/orchestrate fetches.

## Module-by-module

### `fetch_orchestration/` (M8) — owner
- `mod.rs`: module wiring + `ArmPolicy`/`EngagementConfig`/`PlannerConfig`/`Planner::new` (`:54-185`). `#[allow(dead_code)]` is module-wide (`:79`) — hygiene only (broad).
- `planner.rs`: engine (engage/turn/drive/admission/bridge/bootstrap/entitlement/cancel/evidence). Functions are M8-owned by design (C1 finisher, C2 activation recording integration, C3 reservation/slot discipline, duties 1-14, etc.). No NSH/login/auth vocabulary.
- `admission.rs`: pure budget/slot/bucket validation+accounting (`validate_budget`, `slot_available`, `bucket_available`, `spend_bucket`, etc.).
- `plan_store.rs`/`blob.rs`/`mem.rs`: M8 persistence ports/adapters.
- `types.rs`: identities/classes/stamps/records/ports (`FetchIdentity`, `Bootstrap*`, `Finisher`, `QueryProbe`/`ObservableQueryProbe`, etc.).
- `executor.rs`/`async_driver.rs`: arm executors + optional tokio-watch driver (feature-gated).
- Verdict: **belongs to M8**. Residual: narrow `allow(dead_code)`.

### `command/` — CLEAN (no M8 overlap)
- `mod.rs` re-exports only command contract/executor (`mod.rs:1-16`).
- `executor.rs`: `Mutation` tx/outbox helper (`:9-68`), `Command` trait (`:70-89`), `CommandRuntime` tx port (`:91-104`), `CommandScope` + scoped op id (`:106-139`), `ScopeAuthority` (`:141-151`), `CommandContext` (`:153-164`), `CommandExecutor::{new,with_scope_authority,with_diagnostics,execute}` (`:166+`). Executes local-first mutation atomically; scope gate is command safety, not fetch orchestration. No fetch/schedule/admission/bootstrap logic.
- Verdict: **belongs**.

### `readiness/` — CLEAN
- `mod.rs`: `ScopeToken` (`:47-70`), `DataAvailability` (`:75-94`), `ReadinessPhase` (`:96-117`), `ReadinessSnapshot` (`:119-165`), `ReadinessCoordinator` state machine (`:167+`) with `begin_scope/clear_scope/baseline_loaded/reconcile_started/reconcile_succeeded/reconcile_failed/is_current_scope`.
- Pure readiness FSM; no fetch decisions, no network, no scheduling. M8/ composition drive it.
- Verdict: **belongs**.

### `delivery/` — CLEAN (mechanics, not fetch policy)
- `mod.rs`: durable delivery record/intent/claim/attempt/reconcile primitives (`RecordScope`, `DeliveryIntent`, `ClaimInfo`, `StoredRecord`, `DeliveryCoordinator::*`: enqueue/claim/attempt/recover/reconcile_started/record_completion/purge etc.). `attempt*` takes a transport closure (execution mechanic) — analogous to executor ports, but delivery-domain; no fetch admission/class/budget/bootstrap decision.
- Verdict: **belongs** (M4). No M8 duplication.

### `server_truth/` — CLEAN
- `mod.rs`: authority/handshake/receive/execute/status/snapshot/catch-up/scope-rotation state machine. `deliver_via_server` / status evidence helpers are delivery-evidence helpers; comments mention "fetch canonical state" as host obligation (`~224,1714-1718,1751,1777`) — wording only, not fetch orchestration.
- Verdict: **belongs** (M6 server-truth authority). No M8 orchestration.

### `lifecycle/` — MOSTLY CLEAN (M7 mechanics); boundary note
- Owns work/attempt/delegation/validity/scope/transfer/periodic scheduling mechanics: `register_*`, `claim_attempt` (`:1129`), `finish_attempt_at` (`:1375`), `expire_claims` (`:1479`), `promote_retry_due` (`:2702-2745`), `materialize_periodic` (`:2581+`), `request_scheduling/record_scheduler_response` (`:2294+`), `recover` (`:2784`), scope open/close/advance_validity_generation.
- M8 overlap check:
  - `promote_retry_due` applies retry delay already recorded on work (`retry_not_before_ms` / `WaitingReason::RetryDelay`) — **mechanic**, not policy. M8 sets policy (`retry_delay_ms`/episode policy) before registration/drive.
  - `materialize_periodic` coalesces periodic occurrences by `MissedOccurrencePolicy` (`:2639-2655`, payload `#coalescedN`) — **periodic scheduling mechanic** (M7), distinct from M8 fetch coalescing/admission. Name collision only ("coalesce").
  - `evaluate`/dependency/concurrency are M7 execution gating. M8 has its own admission; they govern different layers (work eligibility vs fetch admission) — intentional but requires the invariant that M8 never bypasses M7 claim/finish.
- Verdict: **belongs**. No fetch orchestration logic; keep policy ownership in M8.

### `query/` — MIGRATION-SOURCE OVERLAP (real)
- M1 state machine primitives (belong): `QueryState/Status` (`:51-84`), `ObservableQuery` snapshot/subscribe/watch/activation recording (`:306+`, `begin_refresh/fail_refresh/fail_refresh_no_retry` `:927-980`, `finisher_sample*`/`current_load_generation` `:616-660`), `ChangeBus/QueryManager` local source reload/reset/scoped load (`load*`, `reset_all_scoped`, `scoped_outcomes`, `execute`).
- Overlap:
  - `QueryManager::refresh(query, fetch, commit)` (`:1521-1565`): takes a caller `fetch` closure, runs it, commits, reloads/fails refresh token. This is a direct "do fetch now" execution path outside M8 admission/scheduling/budget/episode authority. **Migration source / scope leak** under M8's single-authority rule. (The M1 state transitions themselves are fine; the orchestration trigger is not.)
  - `load_initial_scoped_epoch` / `load_initial_scoped*` are local-store loads (not network fetch) — fine, but composition bootstrap uses them as part of bootstrap orchestration.
- Verdict: **state machine belongs; `refresh()` is a fetch-trigger surface that bypasses M8.**

### `composition/` — REAL OVERLAP (second bootstrap/scope orchestration)
- Belongs (M5 join primitives): `ScopeHandle`/`ScopeHead`/`ComposedTx`/`CompositionStore` durable scope+atomic guard (`store.rs`, `spine.rs:143-170`), `begin_scope/clear_scope` (`:404-493`) scope head + readiness + query reset, `publication_allowed/publish_scoped` (`:495-514`), `execute` sealed command path (`:515+`), guarded delivery `claim_next_guarded/attempt_guarded` (`:686-757`).
- Overlaps:
  - `Spine::bootstrap(handle, sections, mapper, fetch_remote, publish)` (`spine.rs:758-860`): full bootstrap orchestration — derives baseline from scoped load epoch, transitions readiness (`baseline_loaded/reconcile_started/reconcile_failed/reconcile_succeeded`), calls host `fetch_remote()`, guards/applies snapshot in store tx, publishes, re-derives post-apply. This duplicates M8 bootstrap authority (I7.1′ election/window/recording/re-drive/reconcile decision). **Second bootstrap orchestrator / migration source.**
  - `TransitionError` / `BootstrapOutcome` naming intersects M8 bootstrap model (`BootstrapOutcome` reused by M8; conceptual collision).
  - Scope orchestration is split: composition owns scope head/readiness/query reset; M8 bridge owns plan-side scope switch/clear/present_activation. Not wrong by itself, but the boundary must be explicit (M8 decides fetch-plan consequences; composition owns durable scope/readiness join) to avoid dual authority.
- Verdict: **join/guard/publication belong; `bootstrap()` is an M8-overlapping orchestration path.**

### `ext/nsh-sample-native` — CLEAN
- No M8 types/logic; extension adapter boundary only (not inspected line-by-line for Rust semantics here, but no `fetch_orchestration`/planner symbols). 

## Confirmed duplications / leaks (actionable)

1. **Composition bootstrap orchestrates fetch+reconcile outside M8** (`composition/spine.rs:758-860`, contract in `composition/mod.rs:32-45`). Competes with M8 I7.1′ bootstrap authority.
2. **QueryManager.refresh() is a fetch trigger outside M8** (`query/mod.rs:1521-1565`). Bypasses M8 admission/budget/episode/single-authority.
3. **Dual scope-switch surfaces** (composition `begin_scope/clear_scope` vs M8 bridge `switch_scope/clear_scope`) — acceptable only as layered roles; currently easy to misuse as two authorities. Needs explicit contract note/tests.
4. **Naming collision**: `BootstrapOutcome` shared/reused; "coalesce" means different things in lifecycle periodic policy vs M8 fetch coalescing.

## Not duplicates (confirmed)

- Delivery attempts/transport closures, command execution, readiness FSM, server-truth authority, lifecycle retry/dependency/periodic mechanics, query local load/reset/activation state machine.

## Recommended boundary tightening (no code done)

- Route bootstrap through M8 planner (M8 decides/records; composition performs only the scoped-apply/publish mechanics under M8 direction), or demote `Spine::bootstrap` to `legacy_bootstrap` / adapter-only.
- Route `QueryManager::refresh` behind M8 arm execution (or rename/document as internal test/migration helper; prevent product use).
- Add a boundary test/doc asserting: no module outside `fetch_orchestration` constructs fetch admission decisions or bootstrap window records; only M8 calls `begin_refresh` as part of an admitted arm.
- Narrow `fetch_orchestration/mod.rs` `#[allow(dead_code)]`.
