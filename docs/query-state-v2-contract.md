# QueryState v2 Contract (draft, from v0 fetch-timing decision)

Status: draft design artifact (no code). Date: 2026-03-27.
Depends on: `docs/fetch-timing-priority-contract-v0.md`, `docs/query-ux-research-brief.md`.

## Goal

Replace mechanic/error-shaped query state with a user-safe, offline-first state model that can express: warm cached content, silent refresh, calm offline, cold miss, and connectivity-gated actions — without raw errors or default retry buttons.

## Render invariants (MUST)

1. If usable data exists, render it. Never replace usable data with an error screen because refresh failed.
2. Background refresh failure is non-blocking when data exists.
3. Offline is normal. No scary/offline-as-error treatment for ordinary disconnection.
4. Cold miss + no local data + loading => shell/skeleton (real layout), not blank screen.
5. Cold miss + no local data + offline => calm unavailable-offline state (friendly copy), not raw error.
6. No raw/dev-facing error string in user-facing snapshot (no panic text, stack, code, transport detail).
7. No generic `Retry` button by default on content surfaces. Recovery is policy-driven (auto reconnect/revalidate, pull-to-refresh, explicit safe action only).
8. Connectivity prompt appears only when a user action truly requires network now (e.g. payment/submission gate).

## Proposed state model

Split query snapshot into orthogonal fields (names provisional):

```text
QuerySnapshot<T> {
  data: Option<T>                 // usable payload (may be stale/partial)
  availability: Availability      // None | Empty | Partial | Full
  freshness: Freshness            // Fresh | Stale | Unknown
  activity: Activity              // Idle | LoadingInitial | Refreshing | Warming | SyncingLocal
  problem: Problem                // None | ...
  recovery: Recovery              // None | AutoWhenOnline | PullToRefresh | UserActionSafe | ConnectivityRequired
  last_success_at_ms: Option<i64> // local clock or declared source
  origin: DataOrigin              // Unknown | Seed | LocalCache | Remote
  message_key: Option<MessageKey> // user-safe, localizable; no raw text
}
```

### Enums (provisional)

- `Availability`: `None` (no usable data), `Empty` (authoritatively empty), `Partial` (some usable data, incomplete), `Full`.
- `Freshness`: `Fresh`, `Stale`, `Unknown`.
- `Activity`: `Idle`, `LoadingInitial` (cold miss), `Refreshing` (has usable data), `Warming` (bootstrap/prewarm), `SyncingLocal` (local mutation pending sync).
- `Problem` (user-safe, typed): `None`, `OfflineNoLocalData`, `RefreshDeferred` (had data; refresh couldn't complete), `LoadDeferred` (no data; needs network later), `ContentUnavailable`, `ActionNeedsConnectivity`, `SyncNeedsAttention` (requires user decision, rare), `UnknownRecoverable`.
- `Recovery`: `None`, `AutoWhenOnline`, `PullToRefresh`, `UserActionSafe`, `ConnectivityRequired`.
- `DataOrigin`: `Unknown`, `Seed`, `LocalCache`, `RemoteApplied`.

Diagnostics (raw error, transport code, panic, stack) live in logs/diagnostic events, never in `QuerySnapshot`.

## Mapping from current QueryState

| Current | v2 |
|---|---|
| `Unresolved` | `availability=None, freshness=Unknown, activity=Idle, problem=None` |
| `Loading` (no data) | `availability=None, activity=LoadingInitial` |
| `Ready + !refreshing` | `availability=Full/Partial, freshness=Fresh|Stale, activity=Idle` |
| `Ready + refreshing` | same availability/data, `activity=Refreshing` |
| `Ready/Empty + refresh error (suppressed)` | keep data/availability, `problem=RefreshDeferred, recovery=AutoWhenOnline|PullToRefresh` |
| `Empty` authoritative | `availability=Empty, activity=Idle, problem=None` |
| `Error + no data` | `availability=None, problem=LoadDeferred|OfflineNoLocalData|ContentUnavailable (typed), recovery=AutoWhenOnline|PullToRefresh` (no raw string) |
| `can_retry=true` | no direct field; map to policy (`PullToRefresh`/`UserActionSafe`) only when safe and useful |
| `error: String` | removed from snapshot; diagnostic event only |

## Surface state matrix (normative)

| Case | Local data | Network | Activity | Problem | UI |
|---|---|---:|---|---|---|
| Warm open | yes | any | Idle/Refreshing | None | render data immediately; optional subtle freshness |
| Stale revalidate | yes stale | ok | Refreshing | None | render stale now; silent swap |
| Refresh failed, has data | yes | failed/offline | Idle | RefreshDeferred | keep data; quiet status, no wipe, no modal |
| Cold miss, online | no | ok/loading | LoadingInitial | None | shell + skeleton |
| Cold miss, offline | no | offline | Idle/LoadingInitial | OfflineNoLocalData | calm friendly offline-unavailable; auto on reconnect |
| Cold miss, failed online | no | failed | Idle | LoadDeferred/UnknownRecoverable | plain-language unavailable; safe recovery |
| Authoritative empty | none by truth | ok | Idle | None | empty state (not error) |
| Local mutation pending | yes | offline/queued | SyncingLocal | None | show data + "saved/waiting to sync" calm status |
| Connectivity-gated action | any | offline | Idle | ActionNeedsConnectivity | friendly prompt only at action point (e.g. payment) |

## Conformance cases

C1. Warm cached data renders before any network response.
C2. Refresh failure does not clear/wipe existing usable data.
C3. No raw error string/panic/code appears in snapshot `message_key`/problem.
C4. Cold miss offline shows calm OfflineNoLocalData (no scary error, no retry loop).
C5. Cold miss online shows skeleton/layout, not blank.
C6. Navigate-to-B last-queued (contract v0): B promoted to W1, local/skeleton immediate, no W5 starvation, no duplicate.
C7. W0 seed after bootstrap => core surfaces open without network.
C8. Constrained host policy profile: W4/W5 suppressed; W1/W2 still work.
C9. Connectivity prompt only for ActionNeedsConnectivity-gated actions.
C10. Pull-to-refresh/manual action never causes duplicate side effect (idempotent).

## Migration notes

- Keep M1 primitives (`begin_refresh`, activation recording, query load) but move orchestration behind M8.
- Replace `QueryManager::refresh()` product use with M8-driven arm execution + query state transitions.
- Add diagnostic channel for raw errors (logs/telemetry), separate from snapshot.
- Update readiness mapping: `Degraded`+available => usable data + `RefreshDeferred`/quiet status; `Blocked`+no data => `OfflineNoLocalData/LoadDeferred` (calm).
- Add tests before behavior changes (conformance C1-C10).
