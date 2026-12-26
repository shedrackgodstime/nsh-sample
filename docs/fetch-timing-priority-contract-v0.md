# Fetch Timing & Priority Contract v0 (app-model)

Status: proposed decision (owner-called). Date: 2026-03-27.
Purpose: settle "when to fetch" and navigation-priority behavior before QueryState v2 / screen-state matrix work. This resolves the on-demand-fetch gap.

## Decision (settled)

Offline-first in app-model is **local-first, scheduler-fed**. The UI reads local durable state; the network feeds/refreshes local state on a schedule. **On-demand fetch is not the default**.

## Invariants (non-negotiable)

1. **No on-demand default.** Opening a screen does not mean "start from network". Screen renders from local store.
2. **Local-first render.** Usable local data (fresh or stale) renders immediately.
3. **Never blank usable data.** Refresh/fetch failure never replaces visible usable content with an error screen.
4. **Navigation intent wins.** User-visible/navigation-intent work preempts speculative/background work.
5. **M8 is sole fetch authority.** Admission, priority, dedupe, coalescing, budgets, cancellation, episode/attempt lifecycle, and fetch timing decisions go through M8 (not QueryManager.refresh / not screen code).
6. **Calm failure.** No raw/dev-facing errors. No generic retry-button UX. Offline is a normal mode. Connectivity prompt only for actions that truly require network now (e.g. payment/submission gate).
7. **Small, bounded, reusable prefetch.** Prefetch is bounded (count/bytes/TTL), deduped, cancelable, and reusable by later navigation.

## Fetch windows (when to fetch)

| Window | When | Purpose | Default class | Allowed when |
|---|---|---|---|---|
| W0 Bootstrap warm | login / scope open / app start / account switch settled | guarantee first meaningful offline use | Critical (bootstrap) | always (budgeted) |
| W1 Visible revalidate | screen/viewport is active; data missing or stale | keep visible content correct | Critical/Foreground (promoted) | always |
| W2 Navigation intent | press-in / route intent / explicit open | make destination instant | Foreground | always (small) |
| W3 Near viewport | next page/items near fold; next N likely items | prevent scroll-wait | Background-high | any network, small cap; off in data-saver |
| W4 Between-session warm | app background/idle/reconnect/next-session heuristic | TikTok/IG-style "already there" | Background | host-allows-opportunistic by default; disabled when host policy is constrained |
| W5 Speculative | low-confidence opportunity | optional | Bulk | off under constrained host policy; only with spare budget |

Notes:
- W0 produces durable warm cache (seed). A normal session should not cold-miss core surfaces.
- W4 is opportunistic and cancelable; app foreground cancels/deprioritizes it.
- W3/W5 are never required for correctness.

## Priority/promotion rules

Classes (highest -> lowest): `W1 Visible` > `W2 Intent` > `W3 Near` > `W4 Warm` > `W5 Speculative`.

Rules:
- **R1 Promote on navigation.** When user navigates to screen B, B's data identities become W1 (or W2 during intent, then W1 on commit). This promotion is immediate.
- **R2 Dedupe/join.** If same identity is already queued/in-flight, do not duplicate; join it. Promotion raises effective priority.
- **R3 Preempt budget, not correctness.** Lower classes yield slots/bytes to higher classes. Pause/defer/cancel W3-W5 when W1 needs capacity.
- **R4 Don't abort reusable work.** If in-flight prefetch would satisfy promoted screen B, keep it. Abort only irrelevant speculative work or work B cannot use.
- **R5 Visible content first.** No prefetch may starve active-screen W1 requests.
- **R6 Bounded.** Every window has count/byte/concurrency/storage/TTL caps. No unbounded queue growth.
- **R7 Host policy gate.** W4/W5 are subject to host-declared environment/resource policy (abstract constraint signal). W1/W2 honor user intent even under constrained policy but remain byte-capped and calm on failure. The model consumes policy signals; it does not define device-specific meanings.
- **R8 Freshness gate.** Do not refetch fresh data. Use stale-while-revalidate only when stale/missing/forced.

## Normative scenario: B is last in queue, user navigates to B

Initial state:
- B data identity `b` is queued as W5 (last), not ready.
- Lower/higher unrelated prefetches may exist.
- User navigates to B.

Required behavior:
1. **Local render (immediate):**
   - if local usable data exists (fresh/stale/partial): render it immediately; mark refreshing if revalidating.
   - if no local data: render B shell + skeleton/layout placeholders immediately (not blank, not global spinner, not error).
2. **Promote `b` to W1:** reorder `b` ahead of W3-W5. Record navigation-intent promotion.
3. **Resolve in-flight/queued state:**
   - queued only => dispatch as W1 when admitted.
   - already in-flight => join; do not duplicate. Ensure W3-W5 do not starve it (defer/cancel competing low work as needed).
   - already complete in local store => no network fetch; SWR only if stale.
4. **Admission:** M8 admits `b` under W1 budget/class. W5 work may be denied/deferred.
5. **Completion:**
   - success => write local store, query updates, UI swaps smoothly; no visible error.
   - failure + usable stale local => keep stale content visible; quiet deferred/refresh-failed status (non-blocking, no scary copy, no forced retry button).
   - failure + no local + offline => calm unavailable-offline state for that content region ("Connect to internet to load this content." or equivalent friendly copy); auto-recover on reconnect/re-entry; optional explicit user action only if safe.
   - failure + no local + online => plain-language problem state, safe recovery path, no raw/dev error.
6. **Post-resolution:** resume/defer remaining queue by class; W4/W5 only within budget.

Forbidden:
- B waits behind W3-W5.
- duplicate fetch for same identity.
- blank screen while data exists locally.
- stale content wiped on refresh failure.
- raw error string / dev-facing message.
- generic Retry button as default.

## Cold-miss UX rule (settled)

- **Core warmed surfaces (W0 seed):** should not cold-miss in normal use.
- **Non-seeded surface, online:** shell + skeleton, then content.
- **Non-seeded surface, offline, no local data:** calm offline-unavailable state (friendly), no scary error.
- **Non-seeded surface, offline, stale local data:** show stale data + calm offline/freshness status.

## NSH W0 seed set (default)

Must be locally available after successful login/bootstrap for active scope (size-bounded):
- app shell/session-critical metadata
- home/dashboard summary model
- current user/profile essentials
- first page of primary list(s)
- recent/detail stubs for top N items
- badge/unread/count summaries
- drafts/outbox/pending-mutation metadata needed for continuity

(Exact per-scope list is a follow-up matrix item; this is the minimum contract.)

## Budget profile defaults (v0, abstract)

The model defines **profile slots**, not device/network taxonomy. Host maps its environment to a profile.

- **Constrained profile (default-safe):** W0/W1/W2 allowed (byte-capped). W3 small cap. W4/W5 disabled unless host explicitly allows.
- **Permissive profile:** W4 enabled (bounded). W5 small cap.
- **Restricted profile:** disable W4/W5; shrink W3; keep W1/W2.

All profiles: dedupe, TTL, storage cap, eviction, cancel on irrelevance.

## Mapping to app-model (implementation direction)

- **M8**: represent W1-W5 as admission classes/priorities; add promotion-on-navigation input; enforce dedupe/join/cancel/defer/preempt rules; expose reason codes.
- **M1 Query**: state = data availability + freshness + activity + user-safe problem; remove raw-error/`can_retry` default UX.
- **M5/M6 Composition/Readiness**: bootstrap guarantees W0 seed and calm degraded readiness.
- **M7 Lifecycle**: execution/retry mechanics only; no fetch policy.
- **Delivery/Command**: mutation sync states projected as calm "saved/syncing/waiting/needs attention".

## Conformance cases (must test)

1. Navigate-to-B while B is last queued => B promoted, renders local/skeleton immediately, no W5 starvation.
2. B in-flight prefetch + navigate => join (no duplicate), reused.
3. Refresh failure with stale data => stale remains visible.
4. Offline cold miss => calm offline state, no raw error, no retry loop.
5. W4 cancelled on foreground; no wasted active-screen bandwidth.
6. Raw error string never reaches user-facing snapshot.
7. W0 seed present after bootstrap => core screens render without network.
