# Query UX Research Brief (app-model)

Status: research input (no code changes). Date: 2026-03-27.

## Why this exists

Observed reference behavior (user report, Douyin-class app): no retry buttons and no scary/dev-facing error popups in normal use; after login the app remains usable offline (data pre-warmed, ~15MB before login in that case); the only explicit connectivity prompt is a friendly, reasonable message when network is required for the next action (rare; e.g. payment with bad/no network). The product goal for app-model is the same class of experience: fully offline-feeling, calm degradation, no dev-facing errors, no routine retry-button UX.

This is a design constraint for M1/query and adjacent modules, not a cosmetic skin.

## External patterns (researched)

Sources (web, 2024-2026): web.dev Offline UX Design Guidelines; NN/g skeleton screens; Material loading/empty patterns; Oursky offline-first guidance; RapidNative mobile error-handling guide; FlutterQuery query/fetch-status split; Koder.ai offline-first sync rules; LearningUX everyday patterns (state matrix); stale-while-revalidate implementation notes (SwiftUI/Flutter/Android/React Native); UX writing/error-handling guidance (Choco/Nikola Togoev, Mo4Tech, UX Planet).

Consistent patterns:
- **State matrix, not happy-path only.** Every data surface has loading, empty, error, offline, partial/stale states; design each deliberately (LearningUX/web.dev).
- **Stale-while-revalidate is the default for reads.** Show cached/last-known data immediately; refresh in background; swap quietly when fresh data arrives. First load may show skeleton; subsequent loads should not blank existing content (FlutterQuery, SWR refs, Android Room/offline-first, web.dev).
- **Two-status model.** Separate *data availability* (`pending/ready/empty/error` or data/no-data) from *network/fetch activity* (`idle/fetching/paused/error-refresh`) so "has data + refresh failed" is representable without becoming an error screen (FlutterQuery: `isLoading` vs `isRefetching` vs `isRefetchError`).
- **Failed refresh must not wipe good data.** Keep cached content visible; show a quiet/non-blocking indicator ("couldn't refresh / showing cached data / last updated") only when needed. Full-screen error only when there is no usable cached data (web.dev, LearningUX, BeyondSwift, Choco).
- **Offline is a normal mode, not an error.** Calm copy ("Saved on this device" / "Working offline" / "Will sync when online"); avoid red/scary treatment for ordinary disconnection (Koder.ai, Mo4Tech, Oursky, UX Planet).
- **Retry is contextual, not default chrome.** Retry button is appropriate for explicit no-cache blocking load or user-initiated action with safe semantics; it must not be the only recovery path where pull-to-refresh/re-entry/auto-retry exists; never blind-retry unknown-outcome payments (web.dev, RapidNative, Togoev). Many feeds/content screens use no retry button at all.
- **No dev-facing errors.** User copy states what happened in plain language + safe next step; technical codes/stack/panic strings stay in logs/diagnostics (RapidNative, Togoev, OWASP mobile guidance).
- **Preserve work / queue safely.** Local writes are "saved on this device" first; sync pending state is visible but calm; idempotent/outbox semantics prevent duplicate side effects (Koder.ai, Oursky, web.dev).
- **Preload/warm cache matters.** Instant-feeling offline apps rely on bootstrapped/preloaded local data + durable cache; skeleton only for true cold miss (cache-first/SWR refs).

## Current app-model query/read model (evidence)

`crates/app-model/src/query/mod.rs`:
- `Status` = `Unresolved|Loading|Ready|Empty|Error` (`:51-59`).
- `QueryState<T>` = `data, status, refreshing, error: Option<String>, message: Option<String>, can_retry: bool` (`:61-84`). No freshness timestamp, no data origin, no staleness, no partial-data shape, no sync-pending state, no connectivity/offline-normal state.
- Contract (module doc `:1-45`): "`can_retry` is true only for `Error` outcomes with no usable data..." and "Offline gating is the host's responsibility around `refresh`..." / "known-offline attempt should use `begin_refresh` + `fail_refresh_no_retry` instead of offering manual retry". This acknowledges the problem but leaves semantics to host discipline and still models error+retry as core state.
- Errors are raw strings (`execute` panic -> `"query panicked: ..."`, refresh fetch/commit panic/messages forwarded, `:1500-1557`).
- `refresh()` (`:1518-1565`) is a fetch-trigger convenience (also an M8 authority leak) that drives fetch failure into `fail_refresh(token, message)`; success reloads. It encodes fetch orchestration in the query layer.
- `begin_refresh` sets `Loading+refreshing` when no prior outcome (`:927-953`); keeps prior status when data exists (`Refreshing` flag) — partial SWR skeleton exists, but state names still push error-first rendering.

`crates/app-model/src/readiness/mod.rs`:
- Aggregate availability is `Unknown|KnownEmpty|KnownPresent` and phase `Unscoped|Starting|Reconciling|Ready|Degraded|Blocked` (`:75-117`). This is closer to calm/degraded semantics, but it is aggregate-only and disconnected from per-query UX contract. No user-copy contract, no "connect to internet" affordance rule.

`crates/app-model/src/composition/spine.rs:758-860`:
- `bootstrap()` drives readiness transitions and returns `Ready/Degraded/Blocked/Dropped*` but also owns fetch orchestration (`fetch_remote` callback) — overlaps M8 and mixes "fetch decision" with "readiness meaning".

## Gaps / mismatches (what app-model is missing)

1. **No user-facing query UX contract.** QueryState models mechanic outcomes, not product states. Missing explicit state matrix for: cold loading; warm cached+refreshing; warm cached+refresh failed silently; cold no-cache offline; empty-authoritative; partial; local-mutation pending sync; action requires connectivity.
2. **No stale-while-revalidate first-class semantics.** `refreshing` exists but there is no freshness metadata (`observed_at`, `stale_after`/TTL, `source`, `is_stale`), no "show cached data instantly, refresh silently" rule, no distinction between background refresh failure and primary load failure.
3. **Error model is dev-shaped.** `error: Option<String>` carries arbitrary strings (including panics). No typed user-safe error category, no separation of diagnostic detail vs display message, no "never show raw error" invariant.
4. **`can_retry` encourages retry-button UX.** A boolean affordance pushes hosts toward generic Retry. Missing: recovery policy by context (auto-retry/backoff silent, pull-to-refresh, reconnect-when-online, no action, CTA only for required online action like payment).
5. **No calm offline/degraded representation per query.** Readiness has `Degraded/Blocked`, query has `Error/Empty/Unresolved`. No per-surface "usable stale content, last synced X / offline" state; no "connect to internet for next step" action model.
6. **No partial-data/section model.** Query is all-or-nothing per observable; no per-section failure that keeps other sections usable (web.dev/Choco pattern).
7. **No mutation-sync visibility contract tied to reads.** Delivery/command know pending/uncertain/ack states, but query/read UX has no "saved on device / waiting to sync / synced / needs attention" projection.
8. **Bootstrap/prewarm not modeled as UX guarantee.** User-observed Douyin behavior depends on preloaded/warm data. App-model has composition bootstrap mechanics but no product contract for warm-start cache, seed data, or "first meaningful paint from local data".
9. **Fetch trigger leaks authority.** `QueryManager::refresh()` combines state transitions + fetch execution outside M8; this also makes UX policy (when to fetch, silent vs visible) impossible to centralize.
10. **No "never blank usable content" invariant at API level.** Doc says prior outcome kept during refresh, but nothing prevents hosts from rendering `Error` as full-screen replacement; the type makes wrong rendering easy.

## Design directions to research/decide next (not decisions)

- **QueryState v2 shape (candidate):** split `dataAvailability` (none/empty/some/partial) + `freshness` (fresh/stale/unknown) + `activity` (idle/loading/refreshing/syncing) + `connectivity` (online/offline/unknown, or host-classified) + `problem` (none / typed user-safe problem with recovery policy). Keep raw diagnostic out of snapshot.
- **User-safe problem taxonomy:** e.g. `None | NeedsConnectionForAction | ContentUnavailableOffline | RefreshDeferred | SyncPending | ActionNeedsAttention | InternalRecoverable` (names TBD) mapped to copy/behavior rules; raw error only in logs.
- **Recovery policy enum, not `can_retry`:** `NoAction | AutoWhenOnline | PullToRefresh | UserInitiatedSafeRetry | Contact/SupportPath | PaymentConnectivityGate` (TBD) with "retry button forbidden by default for content screens".
- **Freshness metadata:** `last_success_at_ms`, `origin` (local cache / remote / seed), `stale_reason` optional.
- **Render invariants:** "if usable data exists, keep rendering it"; "background refresh failure never becomes blocking error"; "cold miss + offline => calm empty/offline state with no scary copy"; "skeleton only on true cold miss".
- **Prewarm/bootstrap contract:** define seed/preload requirements and what "usable before first network" means per scope.
- **Mutation/read integration:** project delivery outbox/sync state into calm status lines ("Saved on this device", "Waiting to sync") not error toasts.
- **M8 boundary:** move fetch triggering behind M8; query exposes state transitions/primitives only.

## Suggested next research artifacts

1. Screen/state matrix for core surfaces (feed/list/detail/editor/payment/settings) with exact allowed UI per state.
2. Copy/tone rules: banned words/patterns ("error", "retry", raw codes) and approved offline/connectivity phrasing.
3. QueryState v2 proposal + migration map from current `QueryState`/`ReadinessSnapshot`/delivery states.
4. Prewarm/bootstrap data-budget plan (what is cached before login/first scope).
5. Conformance tests: "stale data not blanked on refresh failure", "no raw error string reaches snapshot", "offline cold miss renders calm state", "payment connectivity gate only where required".
