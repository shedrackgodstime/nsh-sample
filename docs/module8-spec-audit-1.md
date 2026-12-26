# Module 8 Specification — Adversarial Audit 1

**Target:** `docs/module8-invariant-specification.md` (untracked, on base `a1169b8`).
**Method:** contract-level falsification only. Every load-bearing claim about frozen
M1/M3/M5/M6/M7 semantics was checked against the implementations in
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/`.
Line citations below are to those files unless prefixed `spec:` / `contract:`.
No APIs are proposed beyond the exact replacement invariant text each correction requires;
resolving design choices inside that text is the revision's job, not this audit's.

**Headline:** the *placement instinct* (planner above M7, host executes, M5/M3 untouched)
survives. Almost every sentence that says *how* spends surface that frozen M7/M1/M6 do not
have — progress reports, heartbeat/pause, attempt budgets, cancellation-to-`ResolvedCancelled`
for in-flight work, cancellation reasons, grant-change signals, a silent M1 refresh-abort —
or silently assumes a composition step (M5 generation → M7 validity generation; bootstrap
snapshot → planner fetches) that no code performs. §12 of the spec lists these as open
decisions (U1–U7); several invariants have already decided them incompatibly.

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **fails** (as stated) | "Ordinary work + host executor between claim and finish + M7 untouched" cannot simultaneously carry multi-hour bulk with progress/yield; progress, pause, lease-renewal, and per-definition-baked dependencies are not in frozen M7 (§2.1). |
| Q2 Classes/ordering | **fails** | I3.2 contradicts itself on borrowing the reserved slot; Bulk/Background have no floor, so the cited starvation counterexample is not excluded; ordering exists only if the planner is the *sole* claimer, which the spec states as a precondition in one paragraph and as a guarantee elsewhere. |
| Q3 Budgets | **holds-with-missing-condition** | Reservation arithmetic is unsatisfiable for small global caps as written; byte metering has no measurement surface; M7 per-definition cap rejection must be classified as admission denial or slots leak. |
| Q4 Bulk sessions | **fails** | Manifest/digest source is not an M6 subset snapshot; chunk-progress and pause have no M7 surface (ordinary or delegated); revoke-purge and eviction race the executor/display registry with no fencing. |
| Q5 Triggers | **fails** | `OnEntitlementGain`/loss has no signal in `server_truth` (grants are server-side, unobservable, private); trigger TTL is not M7 `SchedulingStatus::Expired`; clock discipline unspecified. |
| Q6 Coalescing | **holds-with-missing-condition** | Registry idea is sound planner-side, but waiter state is unowned across crash, source-event redelivery returns *completed* work, and in-flight supersede is refused by M7. |
| Q7 Critical path | **fails** | M5 `bootstrap()` already load-epochs every query and fetches one whole snapshot before any planner sequencing can happen; "Error-with-baseline-renderable" is not an M1 state; deadline vs drain/lease interaction undefined. |
| Q8 Cancellation | **fails** | In-flight work cannot reach `ResolvedCancelled` via `finish_attempt` (no such path), `cancel_work` refuses in-flight work, there is no reason field, and M1 has no silent refresh-abort — I8.2/I8.3 are unimplementable as written. |
| Q9 Failure/retry | **fails** | Frozen ordinary M7 has **no attempt budget** (no count field anywhere); M1 `can_retry` fires after the *first* failure, inviting manual-retry double execution; "revive via M1" returns the terminal work under source-event dedupe. |
| Q10 Durability | **holds-with-missing-condition** | Split is right in direction, but definitions live in a volatile in-memory map, classes/triggers are in no M7 record, and the M7-store/session-store atomicity hole is undecided (spec hole, must be decided at spec level). |

**Recommendation: another revision round. Not stable.** §5 lists the must-fix set.
Nothing here requires reopening frozen semantics *if* the revision chooses the
planner-side readings offered in the correction texts; two items (bulk progress
surface, M6 grant observability) require either an explicit M8-owned surface or an
explicitly-scoped additive change to M6/M7 — the spec must pick one and stop claiming
both "untouched" and the feature.

## 2. Verified frozen surface (what the falsifications rest on)

### 2.1 M7 (`lifecycle/mod.rs`) — ordinary work

- A work definition is the *only* place dependency mode, per-definition concurrency cap,
  retry delay, and failure/uncertain policies live: `WorkDefinition` fields at
  `lifecycle/mod.rs:168-203` (`dependency_mode:194`, `max_concurrent_attempts:195`,
  `retry_delay_ms:202`). **There is no priority, class, trigger, TTL, deadline, or
  attempt-count/budget field** in `WorkDefinition:168-203` or `WorkRecord:257-299`.
- Dependencies are **definition-baked work_ids**, copied at registration:
  `register_work` takes no per-work dependency parameter (`:773-782`) and copies
  `definition.dependencies` (`:795`). Satisfaction means the dependency work is
  `ResolvedCompleted` (`dep_eval:1002`). Modes `All/Any/Threshold` (`:106-111`) are
  evaluated at `:1016-1047`; `Threshold(n)` is silently clamped to the dependency
  count (`:1022-1027`); failure policies `ContinueDegraded/Fallback/Ignore` all map to
  the same `Proceed` and engage only when the shortfall is already inevitable
  (`:1035-1044`) — `Fallback` has no distinct behavior in code.
- Definitions are **volatile**: the registry is an in-memory `Mutex<HashMap>` on the
  coordinator (`:649-654`), populated by `register_definition` (`:751-753`, plain
  insert/replace by id). Hot paths fail closed with `UnknownDefinition` on
  missing/version-mismatched definitions (`:765-768`). On recovery, a version-mismatched
  definition is migrated (dependencies *replaced*, `:2855-2862`), superseded, or sent to
  intervention per declared policy (`:2848-3137`).
- `evaluate` (`:1050-1125`) is per-work boolean: suspended/terminated runtime is an
  **error**, not `false` (`:1051-1056`); terminal/InProgress → `Ok(false)`
  (`:1063-1076`); `Waiting(RetryDelay|UncertainOutcome)` → `Ok(false)` and is cleared
  only by `promote_retry_due`/recovery, never by `evaluate` (`:1077-1086`); stale
  validity generation → `StaleValidity` (`:1088-1093`). No ordering, no queue.
- `claim_attempt` (`:1129-1266`) re-evaluates dependencies internally (`:1202-1215`),
  accepts `Registered` work without a prior `evaluate` (`:1148-1154`), rejects any
  second live attempt for the same work (`:1195-1201`), and enforces the cap by
  counting live attempts **sharing the definition_id** (`:1222-1240`, count at
  `:1226-1236` includes expired-but-not-yet-expired attempts). It does not consult
  triggers, budgets, scheduling status, or class — none exist.
- Attempts are lease-bound with **no renewal/heartbeat and no progress-report entry
  point**: `claim_expires_at_ms` is stamped once (`:1249,329`); the only transitions
  are `mark_running`/cancellation drives (`:1309-1352`), all fenced by
  executor_id + ownership generation (`:1288-1300`). `expire_claims` terminalizes
  expired attempts as `Interrupted`, bumps ownership generation, and parks the work in
  `Waiting(UncertainOutcome)` (`:1479-1518`, esp. `:1485,1506-1508`).
- `finish_attempt` supervision (`:1357-1473`): `Succeeded` resolves only if the
  *caller-asserted* `completion_evidence_met` bool is true when the definition
  requires evidence (`:1438-1446`); evidence-false success → `Waiting(UncertainOutcome)`
  (`:1443-1445`). `Failed`+`StayWaiting` → `Waiting(RetryDelay)` with
  `retry_not_before_ms = now + retry_delay_ms` (`:1447-1453`) — and the non-`_at`
  convenience entry passes `now_ms = 0` (`:1365-1372`), so `retry_not_before_ms`
  becomes ≈ the raw delay and `promote_retry_due` (`:2702-2733`) treats it as already
  due at any real clock reading. `Interrupted|Abandoned` → `Waiting(UncertainOutcome)`
  (`:1463-1466`). **No outcome path leads to `ResolvedCancelled`.** Validity rejection
  at finish records nothing (`:1417-1422`), leaving the attempt live-but-unfinishable
  until lease expiry.
- Cancellation: `cancel_work` works only on **non-in-flight** work — any live attempt
  → `InvalidTransition` (`:2735-2779`, esp. `:2764-2770`); delegated `InProgress` is
  also refused (`:2761-2763`). `WorkRecord` has **no cancellation-reason field**
  (`:257-299`). `supersede` likewise refuses while a live attempt exists
  (`:1607-1613`) and on terminal work (`:1597-1606`).
- Scope closure: `ClosurePolicy::{Cancel,Drain,Detach,Transfer,Invalidate}` (`:590-596`)
  is applied per `begin_close(scope, policy)` call (`:2036-2092`) — **the definition
  carries no closure policy in code**, despite contract §6.1. `Cancel` only flips
  attempts to `CancellationRequested` (`:2044-2068`); `Drain` is a no-op mark
  (`:2087`) with deadline/fallback only via `begin_drain`/`enforce_drain_deadline`
  (`:2429-2466`, host must call enforce); `Detach` clears execution scope and sets
  `detached` (`:2073-2086`) — detached work *may still claim* (`:1174-1178` skips the
  owner scope when detached); `Invalidate` advances the validity generation
  (`:2069-2072`), which bricks in-flight `finish_attempt` per above.
  `complete_close` refuses while attached unresolved work remains (`:2103-2116`).
- Scheduling is orthogonal and inert for eligibility: `SchedulingStatus` (`:147-154`),
  `request_scheduling` evaluates first (`:2294-2324`), `expire_scheduling` changes
  scheduling status only (`:2365-2396`). `WaitingReason` has no capacity/budget member
  (`:215-220`), so a budget-denied fetch is simply M7-`Eligible`.
- Recovery (`:2784-3301`): delegated work is skipped (`:2806-2812`); a *new* instance
  interrupts another instance's live attempts regardless of lease (`:3150-3161`) —
  there is no M7 owner-epoch analogue to M5's; `Ephemeral` work is invalidated to
  `ResolvedCancelled` (`:2826-2847`); interrupted attempts follow the definition's
  `UncertainOutcomePolicy` — `WaitForEvidence` parks indefinitely (`:3179-3188`),
  `SafeRetry` resumes (`:3190,3231-3282`); runtime suspension interrupts the
  instance's own attempts into `Waiting(UncertainOutcome)` (`:696-737`).
- Store port (`LifecycleTx`, `:602-633`) contains works/attempts/validity/scope
  metadata only — no session, class, trigger, progress, or definition tables.

### 2.2 M7 delegation — is spec I1.1's rejection sound?

- Delegation exists and is Delivery-shaped: `DelegatedExecutor` (`:393-418`) requires
  `intent_policy()` returning an **M4** `StartedReclaimPolicy` (`:414-417`), and
  `claim_delegated` cross-checks it against the definition (`:1659-1671`). The only
  production adapter is over M4, keyed on `payload_ref` = delivery operation id
  (`:420-425`).
- `sync_delegated` (`:1900-1970`) consumes exactly five states
  (`DelegationState:384-390`): `Completed→ResolvedCompleted`,
  `TerminalFailed→ResolvedFailed` (cancelled and failed are conflated,
  `:1933-1939`), `UserActionable→RequiresIntervention`, `InProgress`,
  `Pending` — and `Pending` reported while `InProgress` drives the work to
  `Waiting(UncertainOutcome)` (`:1953-1960`). No bytes, no fraction, no paused,
  no verifying, no revoked.

### 2.3 M1 (`query/mod.rs`, frozen)

- Snapshot table (`:13-22`): `Ready` = data some; `Empty` = ran, nothing;
  `Error` = **data none**. `can_retry` is true only for `Error` with no usable data,
  unless explicitly suppressed (`:21-22`); computed as
  `prev.data.is_none() && status_after_error(prev)==Error` (`:397`; helper `:355-363`:
  data→`Ready`, prev `Empty`→`Empty`, else `Error`). On refresh failure with baseline,
  status stays `Ready`/`Empty` with `error=Some(msg)` — there is no
  "Error-with-baseline" status.
- `begin_refresh` preserves `Ready|Empty` status+data with `refreshing=true`,
  `can_retry=false` (`:766-791`). The **only** refresh-failure exits are
  `fail_refresh`/`fail_refresh_no_retry` (`:793-829`), both of which write
  `error=Some(...)` and clear `refreshing`; a superseded token makes a late failure a
  no-op (`:810-812`). There is no silent-abort/restore-prior-snapshot primitive.
- `refresh(fetch, commit)` (`:1357-1397`) runs a synchronous host fetch closure on the
  caller's thread, then commit+reload; fetch failure always goes through
  `fail_refresh` (retry offered per rule), never the suppressing variant (`:1392-1395`).
- `load_initial` is a synchronous local-store load of *all* registered queries
  (`:1153-1159`); scoped loads suppress stale-scope publication per query
  (`:1226-1253`); listeners must not synchronously reload their own query (`:28-31`).

### 2.4 M3 (`readiness/mod.rs`) and M5 (`composition/spine.rs`)

- M3 phases: `Unscoped/Starting/Reconciling/Ready/Degraded/Blocked` (`:96-114`);
  `Starting` = baseline not yet reported (`:99-100`). `has_available_data` is true in
  `Reconciling|Ready|Degraded` with completed availability (`:149-155`) — usable
  baseline is a *snapshot predicate*, not a phase. `baseline_loaded` moves
  `Starting→Reconciling` (`:266-296`); `reconcile_failed` in `Ready` is ignored
  (`:338-348`). The coordinator is `&mut`-owned; the host must serialize event
  application (`:28-34`).
- M5 `bootstrap()` (`spine.rs:758-846`) is one synchronous owner sequence: fenced-epoch
  check (`:769-774`) → **one scoped load epoch over every registered query**
  (`:777-785`) → `baseline_loaded`+`reconcile_started` (`:783-786`) → the host's single
  `fetch_remote` snapshot closure (`:788-795`) → all-or-nothing apply under the scope
  guard (`:809-828`) → publish → second load epoch → `reconcile_succeeded`. Outcomes:
  `Ready/Degraded/Blocked/DroppedStale/DroppedMismatch/Failed` (`:189-196`), with
  `DroppedStale` returned when the baseline event itself is rejected as stale
  (`:783-785`). `begin_scope` on an already-current namespace is *adoption* (same
  generation returned, `:404-456` esp. `:415-435`). M5 currency is
  namespace + durable generation + **owner_epoch** (`:143-160,245-246`); M7 validity
  currency is a separate counter in a separate store (`lifecycle/mod.rs:619-620,275`),
  advanced only by explicit M7 calls (`advance_validity_generation:924-932`,
  `open_scope:2013-2026`, `begin_close(Invalidate):2069-2072`). Nothing in the spine
  advances it.

### 2.5 M6 (`server_truth/mod.rs`) and M4 contrast

- Grants are **server-side state in the reference receiver**: `grant`/`revoke`
  (`:503-515`) mutate a private map (`:370`); `has_grant` is private (`:517-519`) with
  no public query, subscription, watch, or callback. The client surface is
  `ClientProjection` (`:1796-1883`), which holds cursor/entities/pending markers and
  **no entitlement state at all**. Grant loss is observable only indirectly, when a
  `snapshot`/`catch_up` call returns `AccessError::Revoked` (`:1525-1548`). A grant is
  keyed by `(principal, RecordScope)` where the scope key embeds the **generation**
  (`scope_key:151-156`) — rotating scope generation silently changes the grant key.
- `Snapshot` is `(contract, revision, Vec<(fact_class, entity_id, EntityState)>)`
  (`:278-282`); `EntityState` is fields/facts/tombstone/version (`:211-218`). No chunk
  manifest, sizes, or digests exist anywhere in M6. `LogEntry` (`:268-275`) has no
  access-change kind; membership/rotation entries are cursor-only in the projection
  (`:1852-1854`).
- M4 contrast (delivery/mod.rs): `DeliveryPolicy.max_attempts` (`:394-400`) counts
  claims (`attempt_count` incremented at `:672`/`:808`); never-started release refunds
  (`:334-338`, `:871-905`). This is the semantics spec I9.1/I3.4 language ("attempt
  budget", "consumes no retry budget") is borrowed from — and it is **M4's, not
  ordinary M7's**.

## 3. Per-question attacks and required corrections

### Q1 — Placement. Verdict: **fails**

What holds: planner-above-M7 with one claim path is expressible. What fails is the
conjunction in I1.1–I1.2 + frozen-compatibility (`spec:22-57`): ordinary work,
host-executed long fetches with unit-boundary yielding and chunk progress, M7 untouched.

*Attack 1.1 (lease expiry vs multi-hour bulk).* Planner registers bulk as ordinary work,
sets lease to a sane 60 s. Executor transfers chunk 1 at t+70 s and calls
`finish_attempt(Succeeded, evidence=false)` for the in-progress session arm. If the host
called `expire_claims` at t+61, the attempt is already `Interrupted`, ownership
generation bumped (`lifecycle/mod.rs:1506-1508`); finish is `StaleExecutor`
(`:1411-1416`) and the work sits in `Waiting(UncertainOutcome)` — which `evaluate`
refuses (`:1077-1086`) and only recovery with `SafeRetry` clears. If the host never
calls `expire_claims`, the finish succeeds *after* expiry (finish does not check the
lease, `:1394-1436`), so the "lease" is decorative and a hung executor is
indistinguishable from a slow one. There is no renewal call to fix this
(§2.1). Setting a 4-hour lease instead defers crash detection for 4 hours in-process
(only a *new* coordinator instance's `recover()` interrupts foreign attempts
immediately, `:3150-3161`).

*Attack 1.2 (pause/yield has no outcome).* Bulk must pause at a chunk boundary for a
foreground fetch (I2.3). Executor options under frozen M7: `finish(Failed)` →
`Waiting(RetryDelay)` (works as pause only by lying about failure and burning the
planner's failure accounting, Q9); `finish(Succeeded, evidence=false)` (session not
complete) → `Waiting(UncertainOutcome)` trap above; `Interrupted/Abandoned` → same
trap (`:1463-1466`). `request_cancellation` requires executor_id+ownership_generation
of the claiming executor (`:1324-1337`) — the planner, which did not claim, cannot
drive it; and even then the executor must finish, landing in the same traps.
Chunk progress reports (I4.1 "advanced by executor chunk reports") have **no entry
point**: `AttemptRecord` has no progress field (`:321-334`), and delegated
`DelegationState` has no progress value (§2.2). The only frozen readings that work
(per-chunk attempts finished as `Failed`+`StayWaiting` with a zero/derived retry
delay and `promote_retry_due`, or `Succeeded`+evidence-false plus a `recover()` call
per chunk under `SafeRetry`) both abuse outcome semantics and are nowhere specified.

*Attack 1.3 (graph through definitions).* I1.1 says "its definition carries the
dependency mode and concurrency parameters the planner derived". Dependencies are
definition-level work_ids (§2.1): a fetch graph whose edges are per-node and per-scope
generation forces **one `WorkDefinition` per node per scope incarnation**, each
re-registered into the volatile registry (`:751-753`) at every boot with exact version
match or hot paths fail closed (`:765-768`) and recovery may *migrate* the graph
(dependencies replaced, `:2860`). Alternatively the planner enforces the graph itself
and registers dependency-free M7 work — then M7 `evaluate` is vacuous for ordering and
I1.1's claim about definition-carried modes is decoration. The spec asserts both
readings at once.

*Attack 1.4 (evidence is caller-asserted).* I1.2/I9.2: completion is "snapshot
reaching terminal-usable". M7 sees only the finisher's bool (`:1439`). An executor
that calls `finish(Succeeded, true)` after merely *starting* `refresh` (snapshot
`Ready+refreshing=true` from baseline, `query/mod.rs:774-778`) completes the
obligation fraudulently; a stale-scope suppressed load leaves the *prior* scope's
snapshot in place, also `Ready`. Nothing in M7 binds evidence to (query identity,
scope stamp, load sequence after attempt start).

*Attack 1.5 (sole-claimer is unenforced).* `claim_attempt` accepts `Registered` work
(`:1148-1154`) and checks no trigger/budget/class. Any holder of the coordinator that
claims directly bypasses the planner completely — I1.1's "never bypasses M7 claiming
(mirrors the no-override rule)" states as mechanism what is only a deployment
precondition (acknowledged for coalescing at `spec:59-62`, forgotten for claiming).

**Required correction (replace I1.1–I1.3 and the frozen-compatibility paragraph):**

> **I1.1′** The planner is the *sole claimer* for fetch work: hosts must not call
> `claim_attempt`/`claim_delegated` for a registered data key outside the planner.
> This is a deployment precondition, not an M7-enforced property — M7 claim accepts
> `Registered` work and consults no planner state.
>
> **I1.2′** Two execution shapes, chosen per fetch kind at registration, recorded in
> the durable plan: (a) *ordinary work* — one short attempt per load or per transfer
> arm (Q4), host-enforced maximum duration strictly below the attempt lease, no
> progress reports to M7; chunk/arm progress is reported to the M8 session store
> only (§Q4) and is fenced by (attempt ownership generation, session generation).
> (b) *delegated work* — only if bulk is assigned to an M8 session module under M7
> delegation, with the stated compromises: `DelegationState` carries no progress,
> pause, or cancelled value, and `sync_delegated` terminal-failed conflates
> cancelled/revoked/failed at obligation level. A fetch must not claim both shapes.
>
> **I1.2′′** Completion evidence for ordinary work is evaluated by the finisher
> (planner or host executor, named per registration) as: owning query snapshot
> `Ready|Empty` with `refreshing=false`, scope stamp equal to the current M5 durable
> generation, and load sequence ≥ the sequence at attempt claim — or bulk session
> `Complete` after whole-payload verification. `Ready` with `refreshing=true` is
> baseline-preservation, never completion evidence. M7 records the finisher's
> assertion; the check above is the finisher's obligation.
>
> **I1.3′** The fetch graph is planner-owned and durable in the plan store.
> Registration into M7 is per fetch node; M7 definitions carry only what M7 will
> actually enforce for that node (dependency mode over predecessor *work* ids if the
> planner elects M7-enforced edges — requiring definition-per-node and durable
> definition re-registration at boot — or empty dependencies with planner-sequenced
> admission if it does not). The spec must elect one and delete the other reading.

### Q2 — Classes and ordering. Verdict: **fails**

*Attack 2.1 (internal contradiction).* I3.2 (`spec:111-115`): reserved slots
"Background/Bulk cannot occupy" **and** "Bulk may borrow unused foreground/background
slots". The reserved foreground slot *is* an unused foreground slot. Either reading
falsifies a sentence; under the borrowable reading the floor guarantee is false at the
moment foreground work arrives (it waits for the bulk unit boundary — unbounded if the
chunk stalls, cf. Q7).

*Attack 2.2 (bulk starvation not excluded).* Floors exist only for LoginCritical and
Foreground (I3.2). Under a continuous foreground stream, Background and Bulk are never
admitted: I2.2's order plus yield-at-boundary means each bulk admission is borrowed
and surrendered. The counterexample at `spec:91-93` ("hence Q3 floors") does not cover
the classes with no floor. I2.4's "starvation is prevented by the budget floors" is
false for two of four classes.

*Attack 2.3 (who enforces order).* M7 `evaluate` is per-work boolean with no priority
(§2.1); `request_scheduling` is orthogonal (`:144-154,2294-2324`). Ordering is
therefore 100% planner admission, and M7 state `Eligible` for a not-yet-admitted
fetch is claimable by anyone (Attack 1.5). Within-class order is unspecified (two
foreground fetches, one slot: FCFS? dependency-ready time? LIFO?) — starvation within
class is unaddressed. `WaitingReason` has no capacity member (`:215-220`), so
budget-denial is invisible to M7 diagnostics/recovery.

*Attack 2.4 (promotion/demotion lifecycle).* Host promotion (`spec:98-101`) mutates
effective class of registered work. Class lives nowhere in M7 records; if durably in
the plan, promotion is a plan-store transition racing claim: fetch admitted as
Background (counted against BG slot + borrowed FG slot), host promotes to Foreground
mid-flight — counters now double-count or leak unless reclassified atomically with
the claim. Conversely "demotion never happens implicitly" + Q6 waiter-leave means a
fetch promoted by a foreground waiter that then leaves keeps the foreground reserved
slot forever. I6.2 says foreground waiters "pin execution against background
cancellation" — pinning without specified reclassification contradicts I2.2 yielding.

**Required correction (replace I2.2, I2.4, and the Ownership paragraph):**

> **I2.2′** Admission order is strict class order, enforced solely by planner
> admission (the planner is the sole claimer, I1.1′); M7 `evaluate`/scheduling status
> carry no ordering and must not be consulted for it. Within a class, admission is
> FIFO by (trigger-fire time, registration sequence). A fetch denied admission
> remains M7-`Eligible` (or planner-pending); that state is claimable by any other
> claimer, which is why I1.1′ is a precondition.
>
> **I2.3′** Reserved slots (one per LoginCritical, one per Foreground, within the
> global cap) are **never borrowable**. Borrowable capacity is class-cap headroom
> above the floor. In-flight lower-class work yields only at unit boundaries; a
> higher-class fetch arriving while its reserved slot is free admits immediately —
> reserved slots are free by construction, so no yield wait exists for them.
>
> **I2.4′** Starvation: every class including Bulk and Background holds a declared
> minimum share (slot-floor or byte-share, Q3) and a declared maximum wait; on
> expiry the planner must either admit it or terminalize it with a typed
> planner-visible outcome. "No promotion by waiting" is retained; floors, not age,
> bound the wait — for **all four** classes.
>
> **I2.5′ (new)** Effective class of an in-flight execution is max(declared class,
> classes of current waiters) and reclassifies planner counters in the same plan
> transaction as the waiter attach/leave that changes it. Host promotion/demotion
> signals apply only to non-in-flight registrations, or reclassify per this rule;
> class never changes silently at claim time.

### Q3 — Budgets. Verdict: **holds-with-missing-condition**

*Attack 3.1 (unsatisfiable arithmetic).* I3.1+I3.2 as written: global cap G, reserved
≥1 LoginCritical + ≥1 Foreground that BG/Bulk cannot occupy. For G=1 the floors are
jointly unsatisfiable; for G=2 with both reserved slots idle, Bulk/Background may use
0 slots despite class caps ≥1. The spec never says floors are *inside* G, nor a
config-validation rule. A conforming host declaration can make I3.2 unimplementable.

*Attack 3.2 (who meters bytes).* I3.3: "measured by executor progress reports".
Executors are host code; there is no M7 progress surface (Q1) and no specified
report contract: monotonic per session? cumulative or per-chunk delta? reported
before or after the chunk is counted durable? A buggy/hostile executor under-reports
and the bucket is fiction; a crash-replayed report double-charges. Token refill needs
a clock (Q5 attack). This is a *new M8 host surface* — permissible, but the spec
presents measurement as if it rides on frozen machinery.

*Attack 3.3 (small-fetch exemption stampede).* "Rate-exempt below a declared size
threshold" is per-fetch. N fetches of size threshold−ε in parallel move unbounded
bytes — the exact login stampede, recreated under the exemption. Streamed responses
of unknown size cannot be classified by declared size at admission at all.

*Attack 3.4 (double counting with M7 caps).* Planner admits within its caps, then
`claim_attempt` can still return `ClaimConflict` from the per-definition cap
(`:1222-1240`) — e.g. definition shared across classes, or an expired-but-not-yet
`expire_claims`'d attempt still counted (`:1229`). Unless that error is classified as
*admission denial* (release planner slot, no attempt counted, no failure recorded),
slots leak and I3.4's "denial consumes no retry budget" is violated by accounting,
not intent. Reverse leak: planner frees a slot on executor pause-signal, but the M7
attempt is still live until `finish_attempt`; definition cap still counts it.

**Required correction (amend I3.1–I3.4):**

> **I3.1′** Slot arithmetic is validated at planner engagement: global cap G must be
> ≥ sum of non-borrowable reserved floors; a declaration violating this is rejected
> typed, never silently degraded. Planner slot release happens exactly at the
> `finish_attempt` outcome recording for ordinary work (or delegated terminal sync),
> not at executor pause signals; pause keeps the slot until the arm finishes.
>
> **I3.2′** (per Q2′) floors are inside G and non-borrowable; Bulk/Background hold a
> minimum share per I2.4′.
>
> **I3.3′** Byte metering is an M8 host-executor reporting obligation, not an M7
> surface: each executor chunk/arm report carries (session identity, attempt
> ownership generation, session generation, monotonic cumulative bytes, monotonic
> sequence); reports with stale generation/sequence are ignored; a chunk is charged
> exactly once, at the transition where it becomes durable-and-counted in the
> session store. Host honesty (executor correctness) is a stated trust assumption;
> the planner cannot detect under-reporting. The small-fetch exemption is an
> *aggregate* allowance (bytes per window for below-threshold fetches), not a
> per-fetch exemption; fetches of unknown/declared size are charged as-reported.
>
> **I3.4′** Admission denial includes planner budget denial, trigger-not-fired,
> and M7 claim rejections `ClaimConflict` (cap or live-attempt), `ScopeClosing`,
> `StaleValidity` at claim, and runtime-suspended errors: all release any planner
> slot/token reservation, record no attempt, consume no failure budget, and leave
> the work in its prior M7 state. Executor-reported load/transfer failures and
> finish-time rejections after bytes were spent are failures (Q9 taxonomy).

### Q4 — Bulk sessions. Verdict: **fails**

*Attack 4.1 (manifest source does not exist in M6).* I4.1/I4.3 assume a manifest
(chunks, digests, total size, target identity) bound to an M6-granted subset. M6
`Snapshot` is entities with string fields (§2.5); there is no manifest type, no
digest, no size. "Created only against an M6-granted subset" also conflates subset
with `RecordScope` (namespace:generation, `scope_key:151-156`): in the reference
implementation a grant is per (principal, scope+generation), so every scope rotation
mints a new grant key — the session's entitlement binding must name which.

*Attack 4.1b (session state machine has no M7 home).* `Queued→Active⇄Paused→
Verifying→Complete|Failed|Abandoned|Revoked` (I4.1) vs M7 work states
(`Registered/Waiting/Eligible/InProgress/Resolved*`) and waiting reasons with no
capacity/pause member (§2.1). Under ordinary work every `Paused` is a failed or
uncertain attempt (Attack 1.2); under delegation there is no paused/verifying value
and `Pending`-while-paused parks the obligation in `Waiting(UncertainOutcome)`
(`:1953-1960`). The session machine therefore must live entirely in M8-owned state,
with M7 work as a coarse obligation mirror — which contradicts I4.1's "advanced by
executor chunk reports" as an M7 mechanism and U3's deferral of format only (the
*ownership* question is decided by the invariant text, wrongly).

*Attack 4.2 (revoke-purge race).* I4.3: grant loss → `Revoked`, chunks purged.
Detection itself is late/absent (Q5: no grant signal; interim chunks of revoked
content keep landing). Worse, purge is planner-vs-executor concurrent: executor
commits chunk C to the chunk store while planner purges after revocation — without a
fencing generation checked in the same transaction as the chunk commit, C resurrects
after purge. Crash between purge-file-delete and session-record update leaves either
orphan bytes (leak, possibly revoked content retained — the exact forbidden outcome)
or a record pointing at missing chunks. And if chunks were already *applied* to a
query-visible store, purge must retract displayed data — colliding with I9.3's
never-blank rule, whose revocation priority I4.3 never states.

*Attack 4.3 (eviction atomicity + displayed-data detection).* I4.4 evicts
"completed-but-unopened" payloads and forbids evicting displayed ones. The planner
cannot observe "currently displays" — that is host/UI state communicated by snapshot,
which races eviction: host snapshot says unopened (t=0), section opens payload (t=1),
planner evicts (t=2) on the stale snapshot → displayed data blanked, violating the
frozen rule I4.4 cites. Record-vs-bytes deletion order across crash is unspecified
(delete-bytes-first → record claims `Complete` payload that is gone; delete-record-
first → orphan bytes under storage pressure, the condition eviction exists to relieve).

*Attack 4.4 (integrity ownership).* Per-chunk verification can only be performed by
whoever holds the bytes (host executor); the planner records an assertion. I4.2
" durably stored+verified" must name the verifier, the durability ordering
(bytes durable *before* progress record durable, or resume re-fetches — safe only if
chunk identity is digest-addressed/idempotent), and who re-hashes on resume (I10.2
assumes executor revalidation — an obligation, not a mechanism).

**Required correction (replace I4.1–I4.5):**

> **I4.1′** A bulk payload is an M8-owned durable transfer session; its state machine
> (`Queued/Active/Paused/Verifying/Complete/Failed/Abandoned/Revoked`) lives in the
> planner session store, **not** in M7 work state. M7 work is a coarse obligation:
> one ordinary attempt per transfer *arm* (claim → run until pause/complete/fail →
> finish with the outcome mapping of I1.2′/Q9), or one delegated obligation if
> I1.2′(b) is elected. Chunk reports go to the session store only.
>
> **I4.2′** Manifest source is a host/server transfer endpoint declared per payload
> class (outside M6), bound by content identity to (scope identity as in I6.1′,
> server revision or manifest version). M6 supplies only the entitlement predicate
> (grant currently held for the bound scope, revalidated at session create, at
> `Verifying`, and at first use — not merely at create). The host executor verifies
> each chunk digest before reporting it counted; the planner records the assertion.
> Chunk bytes become durable before their progress record, and chunk storage is
> keyed by digest so re-delivery after crash is idempotent.
>
> **I4.3′** Revocation: the session store carries a session generation; revocation
> bumps it in the same store that chunk commits check, so an in-flight executor
> commit with the old generation is rejected (no resurrection). Purge deletes bytes
> then records `Revoked` (crash leaves re-purgeable orphans, never a live record
> pointing at purged bytes). Revocation overrides I9.3 for the revoked scope only:
> already-applied revoked content is retracted via scope invalidation (M5 reset
> batch), never by per-session blanking of other scopes' data. Detection latency is
> bounded only by the entitlement revalidation points above (Q5) — interim chunks
> between true revocation and detection are disposed on detection, and the spec
> must not claim otherwise.
>
> **I4.4′** Eviction requires a host-supplied pinned-set snapshot *and* a delete-time
> veto check in the chunk/session store transaction (host revalidates pin at
> deletion, fenced by the session generation). Planner-side snapshots alone never
> authorize eviction of a payload. Pause under storage pressure is a session-state
> transition plus arm finish (I4.1′), largest/least-recent first per declared policy.

### Q5 — Triggers and eligibility. Verdict: **fails**

*Attack 5.1 (`OnEntitlementGain`/`Loss` have no source).* §2.5: no public grant
query, no client entitlement view, no notification. In a real deployment the planner
learns of gain only by polling snapshot/catch-up and observing membership — but
membership entries are cursor-only in `ClientProjection` (`:1852-1854`) and
`LogEntry` has no access-change kind (`:268-275`): gain/loss is not even
representable in the frozen client surface, let alone signaled. I5.1 lists it as a
trigger kind "M6 subset grant" as if consuming it were available today. It is not;
this surface must be built (M6-side client entitlement view, or a stated host polling
obligation with interval/staleness bound) — the spec must name it as new work, not
consumption.

*Attack 5.2 (grant key includes generation).* Even with a signal, `grant` is keyed by
namespace+**generation** (`:151-156,503-515`). Scope rotation (same namespace, gen+1)
looks exactly like total entitlement loss under that key, and re-login under a new
generation looks like gain. I5.1/I4.3 never distinguish subset identity from scope
generation — see terminology table (§4).

*Attack 5.3 (TTL ≠ scheduling expiry).* M7 `SchedulingStatus::Expired` requires a
prior `Requested` request and changes nothing about eligibility (`:2365-2396`);
`claim_attempt` never reads scheduling status. Mapping I5.3's trigger TTL onto it
would leave the work claimable forever. Conversely `evaluate` on
`Waiting(RetryDelay|UncertainOutcome)` returns `false` forever
(`:1077-1086`) — a planner that polls `evaluate` as its trigger loop deadlocks
retries unless it also calls `promote_retry_due` (`:2702-2733`, RetryDelay only) or
`recover()`. I5.4's formula omits the promotion step entirely.

*Attack 5.4 (runtime/scope errors masquerade as ineligibility).* `evaluate`,
`claim_attempt`, and `recover()` return `InvalidTransition` under
Suspended/Terminated runtime (`:1051-1056,1155-1160,2785-2790`) and `ScopeClosing`
for Closing/Closed scopes (`:1179-1189`). I5.4 treats eligibility as a boolean
conjunction; a planner mapping `Err(_)→not eligible` will treat suspension as
deferrable-pending (then fire stale triggers at resume, cf. I5.3 counterexample) and
scope-closure as pending-forever instead of fenced.

*Attack 5.5 (clock).* Every M7 time input is a caller-supplied `now_ms`/expiry
(`claim_expires_at_ms`, `retry_not_before_ms`, drain deadlines `:2429-2466`,
`promote_retry_due(now_ms)`); signal freshness (I5.2), trigger TTLs (I5.3), token
refill (I3.3), and deadlines (I7.3) all need timestamps from *some* clock. The spec
never states: one host clock for all of them? monotonic vs wall? A backward wall
step freezes TTLs/leases/buckets; a forward step mass-expires them (stampede). This
is detectable only by declaring the discipline.

**Required correction (replace I5.1–I5.4):**

> **I5.1′** Trigger kinds are planner-side inputs. `OnEntitlementGain/Loss` requires
> a named entitlement-observation surface that does not exist in frozen M6 client
> code: either (a) a new M6 client entitlement view (grant set per subset identity,
> distinct from scope generation), or (b) a host obligation to poll/probe and feed
> the planner with a declared maximum staleness. Until one is elected, entitlement
> triggers are *unavailable*, and sessions/registrations must not declare them.
> Subset identity is planner-declared and distinct from M5 scope generation and M6
> `RecordScope` generation.
>
> **I5.2′** All planner/M7 time comparisons use one host clock discipline, declared
> at engagement: a monotonic source for TTLs, leases, refill, and deadlines, with
> wall-clock used only for reporting. Signal snapshots carry (value, monotonic
> stamp); staleness is judged against the same clock. Backward/forward wall steps
> do not affect eligibility.
>
> **I5.3′** Trigger instances and TTLs are planner state. M7
> `SchedulingStatus::Expired` is not trigger expiry and must not be used as such.
> `AtLogin` latching is defined against M5 handle currency (adoption returns the
> same generation, `spine.rs:415-435`): re-engagement under the same handle does not
> re-fire; a new handle/generation does.
>
> **I5.4′** Eligibility = trigger-fired(planner) ∧ gates-fresh(planner) ∧
> budget-admitted(planner, I3.4′) ∧ M7 `evaluate`/claim gates. Runtime-suspended
> and scope-closing/storage errors from M7 are typed denials (I3.4′), never
> boolean-ineligible. The planner loop must call `promote_retry_due` (and recovery
> disposition for uncertain waits) — polling `evaluate` alone never promotes.

### Q6 — Coalescing. Verdict: **holds-with-missing-condition**

*Attack 6.1 (three identities conflated).* M7 dedupes *registrations* by scoped
`SourceEventKey{source,event_id}` — no scope component (`:28-40`) — returning the
existing work_id in the same atomic transaction (`:826-836,862-884`). Planner identity
is `(scope, data_key, freshness)` (I6.1). Consequences: (a) two scopes sharing a
source/event collide in M7 and merge across scopes; (b) redelivery of an old source
event after completion returns the **completed** work — a planner attaching a new
waiter to it broadcasts stale success with no fetch; (c) two *different* source events
for the same data_key create two M7 obligations, so coalescing lives or dies entirely
in the planner registry mapping identity→work. None of this is stated.

*Attack 6.2 (waiter is not a claim; state unowned).* I6.2's "each waiter holds its
own claim" collides with M7 claim (fenced attempt, §4). A waiter decrement on section
close is planner-registry state; I10.1 classifies the in-flight registry as a
rebuildable cache. Crash with waiters attached → rebuilt registry has zero waiters →
either the session resumes with no consumer (wasted budget, contradicts
last-waiter-cancel) or the planner cancels on recovery (contradicts resume). Waiter
state durability must be decided, not assumed away as cache.

*Attack 6.3 (freshness supersede impossible in-flight).* I6.3's "supersedes per
declared policy": `supersede` refuses with a live attempt (`:1607-1613`). The options
are cancel-arm-then-supersede (Q8 path, with its traps) or a new work_id leaving the
old arm to finish and commit stale data over the fresh fetch (M1 load-sequence
ordering makes the *later-started* load win only if loads actually overlap through
M1; a host executor committing directly can still land the stale commit last).
Unspecified.

*Attack 6.4 (attach reclassification).* A Foreground waiter attaching to a
Background-started execution changes its effective class/budget (Attack 2.4);
I6.2's pinning sentence gestures at cancellation protection only.

**Required correction (replace I6.1–I6.3):**

> **I6.1′** Fetch identity `(scope-identity, data_key, freshness-class)` is a planner
> concept mapped in the durable plan to at most one *active* M7 work per identity.
> M7 source-event keys are namespaced by the planner with scope identity included;
> a registration returning an existing terminal work is never an attach — the
> planner mints a fresh work (new work_id, new source-event key) for a new fetch
> episode. "Waiter" replaces "waiter claim" throughout: a waiter is a planner
> registry entry (durable or explicitly ephemeral per registration class, I10′),
> not an M7 attempt claim, and owns no M7 fencing.
>
> **I6.2′** Waiter attach/leave transitions reclassify the execution's effective
> class and budget counters atomically in the registry (I2.5′). On recovery, an
> execution whose durable waiter set is empty is paused/cancelled per Q8, never
> silently resumed; an execution with waiters resumes. The spec elects per class
> whether waiter state is durable — both readings are stated, one is chosen.
>
> **I6.3′** A freshness-unsatisfied waiter never attaches. Supersede of an in-flight
> execution means: request arm cancellation (Q8′), await finish, then register the
> fresh fetch; the stale arm's executor must not commit after its ownership
> generation is fenced (session/query commit checks the generation, I4.3′ pattern).

### Q7 — Critical path. Verdict: **fails**

*Attack 7.1 (bootstrap pre-empts the planner).* `spine.rs:758-846` (§2.4): login
already runs one load epoch over **all** queries and one whole-snapshot remote fetch
before the planner can sequence anything. I7.1's "planner sequences them ahead of all
other classes" is false for any key included in bootstrap: bootstrap fetches it (or
its section) unconditionally, in snapshot order, with no class, budget, or deadline.
The planner then either re-fetches what bootstrap just applied (double bytes, I7.4
baseline already fresh) or declares bootstrap's result as its evidence (then critical
ordering/deadline never applied). The spec never mentions `bootstrap()` /
`BootstrapOutcome` beyond "inputs, not modified" (`spec:56-57`). This is the largest
silent hole in the document: the login stampede's actual entry point is unaddressed.

*Attack 7.2 (nonexistent M1 state).* I7.2's terminal set includes
"Error-with-baseline-renderable". Frozen M1 (§2.3) has no such status: failure with
usable data is `Ready`+`error=Some`; `Error` implies no data. Shell-interactive
defined over a nonexistent state cannot be implemented as written; and note
`Ready+refreshing=true` (I7.4's baseline rendering) is *in-flight*, contradicting
I1.2's terminal-usable reading of `Ready` (fixed by I1.2′′).

*Attack 7.3 (deadline vs lease/drain/suspension).* I7.3's deadline is planner
presentation logic; nothing in M7 fires it. Three clocks collide: the hung critical
attempt's lease (host-set; expiry requires an `expire_claims` caller, §Q1), a scope
`Drain` deadline with fallback (`:2429-2466`, separate per-scope mechanism the spec
never distinguishes from I7.3), and runtime suspension (`evaluate`/`claim` error,
attempts interrupted to `Waiting(UncertainOutcome)`, `:696-737`). Sequence: critical
fetch hangs mid-chunk → deadline fires → shell degraded (presentation only) → but the
attempt still holds its planner slot and M7 definition-cap slot, no new attempt can
claim the work (`:1195-1201`), and if the scope then begins `Drain`, `complete_close`
blocks on the attached work (`:2103-2116`). "A hung critical fetch can never hold the
shell hostage" is true only of the pixels; resource hostage is unaddressed.

*Attack 7.4 (M3 conflation).* M3 has no shell-interactive phase (§2.4): usable
baseline = `has_available_data` in `Reconciling|Degraded`. If the planner's deadline
drives `reconcile_failed`/`reconcile_succeeded`, it corrupts bootstrap-owned phase
transitions (e.g. deadline-fail during `Reconciling` → `Degraded`/`Blocked`
(`:338-348`), then bootstrap's real `reconcile_succeeded` flips to `Ready` regardless
of the still-hung critical fetch). I7.4's "Where M3 reports a local baseline loaded"
also misplaces ownership: `baseline_loaded` is called by the spine inside
`bootstrap()` (`spine.rs:783`), exactly once per bootstrap — planner fetches must not
report it.

**Required correction (replace I7.1–I7.4):**

> **I7.1′** The critical set is planner-declared and sequences planner fetches ahead
> of other classes (I2.2′). Its relationship to M5 bootstrap is elected explicitly:
> either (a) planner-registered keys are excluded from the bootstrap remote snapshot
> and bootstrap's local load epoch is the baseline (I7.4′), with `BootstrapOutcome`
> mapping `Ready|Degraded`→baseline-present, `Blocked`→no-baseline (critical
> deadlines start at bootstrap return), `DroppedStale|DroppedMismatch`→scope
> superseded (no AtLogin fire for that handle), `Failed`→treat as `Blocked` plus
> diagnostics per spine semantics; or (b) bootstrap sections *are* the fetch for
> listed keys and the planner work completes on the bootstrap outcome with no
> second fetch. Silent double-fetch and silent bootstrap-bypass are both forbidden.
>
> **I7.2′** Shell-interactive is a planner/host presentation state, not an M3 phase
> and not M7 work state. It is reached when every LoginCritical fetch is in
> `Ready|Empty` (not refreshing, current scope stamp, per I1.2′′), or
> `Ready|Empty`-baseline with a recorded refresh error rendering from baseline, or
> its deadline (I7.3′) elapses. The nonexistent "Error-with-baseline" state is
> deleted.
>
> **I7.3′** Critical deadlines are planner timers on the I5.2′ clock. Expiry changes
> presentation only; it must not call M3 `reconcile_*`, must not claim or finish M7
> work, and must trigger the Q8′ cancellation path for the hung arm (whose slot
> release follows I3.1′, not the deadline). Scope drain deadlines
> (`begin_drain`) are a distinct mechanism and are named as such wherever both appear.
>
> **I7.4′** Baseline rendering is M1 frozen behavior (`Ready|Empty` preserved under
> refresh) plus M3's snapshot predicate; the spine remains sole reporter of
> `baseline_loaded`/`reconcile_*`. The planner never clears usable data and never
> reports readiness events for its own fetches.

### Q8 — Cancellation. Verdict: **fails**

*Attack 8.1 (terminal Cancelled unreachable in-flight).* §2.1: `finish_attempt` has no
path to `ResolvedCancelled` (`Succeeded→Completed`, `Failed→policy`,
`Interrupted|Abandoned→Waiting(UncertainOutcome)`); `cancel_work` refuses live
attempts (`:2764-2770`). The only frozen route is two-step: executor finishes
`Abandoned` → work `Waiting(UncertainOutcome)` → planner `cancel_work` →
`ResolvedCancelled`. In the window between steps, `recover()` under `SafeRetry`
resurrects the work to `Eligible` (`:3231-3282`) — a cancellation the recovery pass
undoes. I8.2's single transition "record terminal `Cancelled(reason)` in M7 work
state" is unimplementable, and `reason` has no field (§2.1).

*Attack 8.2 (scope closure policies don't map).* I8.1 lists "scope close/rotation" as
a cancellation source, but frozen closure offers five policies (§2.1) with divergent
meanings: `Drain` cancels nothing and blocks `complete_close`; `Detach` *continues*
the work (claimable, `:1174-1178`) — the opposite of cancellation; `Invalidate`
bricks finish (stale-validity rejection records nothing, `:1417-1422`) leaving a
zombie attempt that counts against the definition cap and blocks supersede/cancel
until lease expiry + `expire_claims`; `Cancel` only *requests* attempt cancellation
(`:2044-2068`). Which policy a fetch's scope rotation applies is nowhere specified,
and per-definition closure policy does not exist in code.

*Attack 8.3 (M1 prior-state restoration impossible).* I8.3: cancellation "writes no
error into the owning query (returns to its prior state)". §2.3: the only exits from
`begin_refresh` write `error=Some(...)`. A cancelled refresh therefore either leaves
`refreshing=true` forever or records an error message (status/data preserved).
"Prior state" (including prior message/error fields) is unreachable through frozen
M1. Claiming it silently changes M1.

*Attack 8.4 (delegated cancellation conflated/refused).* For delegated work
`cancel_work` refuses `InProgress` (`:2761-2763`) and `sync_delegated` has no
cancelled value — module-side cancel surfaces as `TerminalFailed→ResolvedFailed`
(`:1933-1939`), consuming the failure path I8.3 forbids. Budget release "at the next
unit boundary" (I8.3) has no M7 event; slot release follows finish recording (I3.1′).

**Required correction (replace I8.1–I8.3):**

> **I8.1′** Cancellation sources and their per-source mechanism are tabled: waiter/
> section (planner→executor arm cancel), entitlement revocation (I4.3′), storage
> pressure (I4.4′ pause/evict, not cancel), supersede (I6.3′), scope close/rotation
> (policy elected per scope at closure time from the five frozen policies, with
> `Detach` and `Drain` explicitly **not** cancellation). Scope rotation of a fetch
> normally uses `Invalidate`+validity re-stamp rules (I10′) or `Cancel` per elected
> policy; the zombie-attempt consequence of `Invalidate` (lease expiry +
> `expire_claims` required before cap/supersede unblock) is stated.
>
> **I8.2′** Cancellation is a planner-side terminal disposition plus, for
> non-in-flight work, M7 `cancel_work`. For in-flight ordinary work the sequence is:
> executor acknowledges and finishes `Abandoned` → planner immediately `cancel_work`
> in the same planner transaction domain, with recovery passes fenced from
> resurrecting it (planner tombstone checked before any re-claim after `recover()`).
> The cancellation *reason* is planner-recorded; M7 `WorkRecord` carries none and
> the spec must not claim otherwise. Delegated cancellation, if I1.2′(b) is elected,
> is planner-terminal only, with M7 obligation outcome `ResolvedFailed` explicitly
> noted as conflated.
>
> **I8.3′** Cancelled ≠ failed for planner retry/budget accounting (no failure
> counted, per I3.4′ taxonomy). At the M1 boundary, cancellation of an in-flight
> refresh exits via `fail_refresh_no_retry`: status and data return to the
> pre-refresh `Ready|Empty` (or `Unresolved` if none), `error` carries a
> planner-declared cancellation message, `can_retry=false`. "No error written" and
> "prior state restored exactly" are deleted as unimplementable under frozen M1.
> Budget/slot release follows I3.1′ (finish recording), not the cancel request.

### Q9 — Failure interplay. Verdict: **fails**

*Attack 9.1 (no M7 attempt budget).* I9.1: retries occur "inside M7 attempt budget",
exhaustion "terminalizes the fetch work". Ordinary M7 has no attempt count, no
max-attempts, and `StayWaiting` retries forever (`:1447-1453` + `promote_retry_due`);
backoff is a single fixed `retry_delay_ms` per definition (`:202`), not per-class
policy. (M4 counts attempts, §2.5 — borrowed semantics.) Planner-side counting is
required and must be durable (per work episode), which the spec never says; counting
M7 attempts from the store is possible (`LifecycleTx::attempts`) but resets when a
revival registers a new work (Attack 9.3).

*Attack 9.2 (`can_retry` double-execution).* After the planner's *first* failed
attempt with no usable data, M1 sets `can_retry=true` (§2.3) unless the executor used
`fail_refresh_no_retry`. `refresh()` (the natural executor entry) always uses
`fail_refresh` (`query/mod.rs:1392-1395`). Sequence: planner attempt 1 fails →
snapshot `Error, can_retry=true` → user taps retry (host calls refresh directly,
violating the Q1 precondition *through the UI the framework itself offered*) →
planner attempt 2 also running its declared backoff → two executions, two commits,
budget burned twice. I9.1's "manual retry re-registers/revives via M1, planner does
not resurrect exhausted fetches" addresses only post-exhaustion and misses that
`can_retry` is a *pre-exhaustion* signal whose suppression decision belongs to
whoever records the failure — a coupling the spec never states.

*Attack 9.3 (revival identity).* "Manual retry re-registers/revives via M1": the old
work is terminal (`ResolvedFailed`/`ResolvedCancelled`); `supersede` refuses terminal
work (`:1597-1606`); re-registering with the same source-event key returns the
terminal work (`:826-836`); same work_id → `DuplicateWorkId` (`:891-899`). Revival
therefore *requires* minting a fresh work_id + source-event key — unspecified, and
it resets any planner attempt counting keyed by work (Attack 9.1) unless keyed by
fetch identity episode.

*Attack 9.4 (failure taxonomy gaps).* `finish_attempt` rejections after bytes spent —
`StaleValidity` (`:1417-1422`), `StaleData` under `Continuous` mode (`:1427-1431`),
`StaleExecutor` (`:1411-1416`) — record no outcome. Do they consume planner retry
budget? I9.1/I3.4 classify only "executor-reported failures" vs admission denial.
`finish_attempt` with `now_ms=0` (convenience entry, `:1365-1372`) silently nullifies
declared backoff via `promote_retry_due` — an M7 usage trap the spec's "backoff per
class" must fence by mandating the `_at` entry.

**Required correction (replace I9.1–I9.3):**

> **I9.1′** Retry budgets are planner-owned and durable per fetch *episode*
> (identity-scoped, surviving work re-registration): attempts and backoff per class
> are planner policy; M7 supplies only `retry_delay_ms` (single fixed delay per
> definition) and RetryDelay promotion — the spec must not call this an M7 attempt
> budget. Executors must finish via `finish_attempt_at` with the planner clock
> (I5.2′); the `now_ms=0` convenience entry is forbidden for fetch work.
> Exhaustion terminalizes the planner episode and the M7 work (via the Q8′
> two-step if an arm is live); the planner never resurrects an exhausted episode.
>
> **I9.2′** (per I1.2′′) plus: the failure-recording executor chooses
> `fail_refresh` vs `fail_refresh_no_retry` by consulting planner episode state —
> suppress manual retry while planner retries remain, offer it only at episode
> exhaustion (and only where M1's frozen rule yields `can_retry=true`). Manual
> retry registers a *new episode* (fresh work_id and source-event key, I6.1′);
> attaching it to a terminal work is forbidden.
>
> **I9.3′** Failure taxonomy: (a) admission/claim denials — I3.4′, no budget;
> (b) executor-reported load/transfer failure — consumes one episode attempt;
> (c) finish-time fence rejections (`StaleValidity`, `StaleData`, `StaleExecutor`)
> after execution began — consume one episode attempt *and* the bytes already
> reported (I3.3′), terminalizing per episode policy, never recorded as M7 attempt
> outcomes (they record none); (d) cancellation — I8.3′, no attempt consumed.
> I9.3's never-blank rule is retained with the I4.3′ revocation exception.

### Q10 — Durability. Verdict: **holds-with-missing-condition**

*Attack 10.1 (definitions are not durable).* I1.3/I10.1: registrations durable via
the lifecycle store — but the *definitions* that give registrations meaning (mode,
cap, policies, dependencies) live in a volatile map (§2.1). Restart without exact
re-registration (`:751-768`) breaks hot paths; with a newer version registered,
`recover()` may migrate dependencies/failure policy under in-flight work
(`:2855-2862`) — the plan silently changes shape. Durability declared `Ephemeral`
is actively cancelled on recovery (`:2826-2847`) — a natural choice for screen
fetches that the spec never forbids. `Persisted` vs `DurableObligation` (§2.1,
contract §8) is never elected per fetch kind.

*Attack 10.2 (cross-store atomicity hole — spec hole, must decide).* Chunk progress
(session store) and M7 attempt/work state (lifecycle store) commit in different
transactions — no frozen port spans both (`LifecycleTx:602-633`; M5's store domain is
`CompositionStore+DeliveryStore`, `spine.rs:198-205`, a third domain). Crash windows:
chunk durable, session progress not (safe iff digest-keyed idempotent re-delivery,
I4.2′); session `Complete`, M7 finish not recorded → recovery under `WaitForEvidence`
parks a *finished* payload forever (`:3179-3188`), under `SafeRetry` re-executes (must
re-drive to evidence-finish idempotently — unstated). I10.2's "executor revalidates
stored chunks" covers bytes, not the obligation. The spec must elect: single-store
(planner session records inside the lifecycle store domain — requires M7 port
extension, contradicting "untouched") **or** a stated cross-store reconciliation
order (session store authoritative for bytes/progress; M7 authoritative for
obligation; recovery protocol steps 1..n reconciling the two, with the
`WaitForEvidence` trap explicitly avoided by declaring `SafeRetry`+idempotent
re-drive for fetch work).

*Attack 10.3 (budget reset = free bytes after crash).* I10.2 resets budget counters
"from registrations" — registrations contain no counters, so byte buckets and
episode attempt counts reset to full on every restart. A crash-looping executor (or
a crash-loop caused by the fetch itself) earns unbounded bytes/attempts while
concurrency stays bounded by live claims. The I10 counterexample claim ("durability
split excludes stampede recreated by crash loops", `spec:335-337`) is therefore only
half true: slot stampede is excluded, byte/attempt stampede is recreated.

*Attack 10.4 (scope bridging absent).* I10.3/I5.4 assume M5 rotation fences the plan
"exactly as M7 scope closure does". §2.4: M5 durable generation+owner_epoch and M7
validity generation are independent counters/stores with no bridge code. Bridging
(host advances M7 validity generation on M5 switch — via
`advance_validity_generation`/`open_scope`/`begin_close(Invalidate)` — plus planner
checks of M5 handle currency at claim, per chunk, and at finish, plus `restamp_validity`
(`:1975-2004`) policy for reopened scopes) is entirely unspecified host glue. Also
unaddressed: a second planner/coordinator instance over the same store interrupts
the first's live attempts in `recover()` (`:3150-3161`) and a zombie executor's chunk
writes need the I4.3′ generation fence; M7 has no owner-epoch claim like M5's
(`spine.rs:245-246`).

**Required correction (replace I10.1–I10.3):**

> **I10.1′** Durable in the plan/session store: registrations, graph edges, classes,
> triggers+TTLs, budgets/episode counters, session manifests+progress, and the
> *exact* WorkDefinition contents (id+version+all policy fields) per node.
> At boot the planner re-registers definitions verbatim before any `evaluate`/
> `claim`; a version mismatch follows the definition's declared
> `version_mismatch` policy explicitly, never silent migration of a live plan.
> Fetch work declares `DurableObligation` (or `Persisted` with a stated
> re-declaration step); `Ephemeral` is forbidden for planner-registered fetches.
>
> **I10.2′** Cross-store reconciliation is elected and ordered: [single-domain
> election **or** session-store-authoritative protocol]. Fetch definitions declare
> `UncertainOutcomePolicy::SafeRetry` with idempotent executor re-drive (re-fetch
> and re-finish from session state, discovering `Complete` without re-transferring
> verified chunks). Byte-bucket and episode attempt counters are durable in the
> session store (not reset on restart); only volatile rate estimates reset.
>
> **I10.3′** Scope fencing bridge, stated as host/planner obligations: on every M5
> switch/clear/adoption the host advances the corresponding M7 validity generation
> (or closes with `Invalidate`) *before* new-scope exposure; the planner checks M5
> handle currency (namespace+generation+owner_epoch) at registration, claim, each
> chunk commit, and finish; plan state for fenced handles is purged/retired per
> elected policy using `restamp_validity` only where re-establishment is declared.
> Two live planner instances over one store are forbidden unless the session store
> carries an owner generation fenced like M5's (zombie chunk commits rejected by
> I4.3′ fencing).

## 4. Cross-cutting findings

### 4.1 Statements that silently change frozen semantics

1. **I8.3** (no error written / prior state restored on cancel) changes M1 — no such
   primitive exists (§2.3). Fixed by I8.3′ using `fail_refresh_no_retry`.
2. **I7.2** "Error-with-baseline-renderable" invents an M1 status (§2.3). Fixed by I7.2′.
3. **I9.1** "inside M7 attempt budget" imports M4 semantics into ordinary M7 (§2.5).
   Fixed by I9.1′ (planner-owned budgets).
4. **I1.1/I5.4** "never bypasses M7 claiming / no trigger bypasses M7 gates" inverts
   the actual direction: M7 claim consults neither triggers nor budgets
   (`:1148-1215`). Fixed by I1.1′/I5.4′ (precondition framing).
5. **I4.3** purge-on-revocation vs **I9.3** never-blank: the priority exception is a
   semantic change to the frozen no-blank rule and must be stated as one (I4.3′).
6. **I10.3** "fences exactly as M7 closure does" implies an M5→M7 generation bridge
   that does not exist (§2.4). Fixed by I10.3′.

### 4.2 Unimplementable as stated / undetectable / non-atomic across parties

- Terminal `Cancelled(reason)` for in-flight work in one step (Q8) — no path, no field.
- Chunk progress reports into M7 (Q1/Q4) — no surface in ordinary or delegated M7.
- `OnEntitlementGain` consumption from frozen M6 (Q5) — no client signal exists.
- "Revoked chunks purged" without a generation fence in the chunk-commit transaction
  (Q4) — purge-vs-write race resurrects revoked bytes.
- "Evict only unopened/non-displayed" from planner snapshots (Q4) — display state is
  host-side; requires delete-time veto in the store transaction.
- Byte metering by executor self-report (Q3) — undetectable under-reporting; must be
  declared a trust assumption (I3.3′), not a guarantee.
- Trigger/TTL/budget behavior under clock steps (Q5) — undecidable until I5.2′ lands.

### 4.3 Terminology collisions (rename in revision)

| Spec term | Collides with | Required disambiguation |
|---|---|---|
| "scope", "scope generation" (I5.4, I6.1, I10.3) | M5 durable generation (`spine.rs:145`), M5 owner_epoch (`:148`), M7 validity generation (`lifecycle:275`), M6 grant-key generation (`server_truth:153`), M6 revision/`gen_head` | Name per use: *M5 handle* (namespace+generation+owner_epoch), *M7 validity scope+generation*, *subset identity* (planner), *server revision*. |
| "generation" (generally) | M7 declaration (`:269`), ownership (`:271`), scheduling (`:293`) generations; M1 load generation (`query:769`); M6 incarnation (`server_truth:363`) | Never bare "generation"; qualify every occurrence. |
| "claim" (I6.2 waiter claim) | M7 attempt claim, M4 delivery claim | "Waiter attach" (I6.1′). |
| "terminal-usable" (I1.2) | M7 `Resolved*`, M1 statuses, M3 phases | Use I1.2′′ predicate verbatim. |
| "session" states (I4.1) | M7 work states, delegated states | State machine lives in session store (I4.1′); name mapping where mirrored. |
| "drain/deadline" (I7.3) | M7 scope drain deadline (`begin_drain:2429`) | "Critical deadline" (presentation) vs "scope drain deadline" (closure), I7.3′. |
| "attempt budget" (I9.1) | M4 `max_attempts` | "Planner episode budget" (I9.1′). |

## 5. Final recommendation

**Another revision round; do not proceed to APIs.** The revision must, at minimum:

1. Elect the execution shapes and graph placement (I1.1′–I1.3′), deleting claims that
   frozen M7 carries progress, pause, priority, budgets, or reasons.
2. Repair Q2/Q3 arithmetic and starvation (I2.2′–I2.5′, I3.1′–I3.4′): non-borrowable
   floors inside a validated global cap, floors for all classes, aggregate
   small-fetch allowance, M7-cap-as-denial classification.
3. Relocate the bulk state machine to M8-owned session state with fenced chunk
   commits, a named manifest source, and delete-time display veto (I4.1′–I4.4′).
4. Name the missing entitlement-observation surface and the single-clock discipline;
   planner-side TTLs/promotion (I5.1′–I5.4′).
5. Fix waiter ownership, source-event namespacing, and the supersede path (I6.1′–I6.3′).
6. Confront M5 `bootstrap()` explicitly (I7.1′ election), delete the invented M1
   state, and separate presentation deadlines from M3/M7-drain deadlines (I7.2′–I7.4′).
7. Rewrite cancellation around the actual two-step M7 path and
   `fail_refresh_no_retry` (I8.1′–I8.3′), with per-source closure-policy mapping.
8. Replace "M7 attempt budget" with durable planner episode budgets and the
   `can_retry` suppression coupling (I9.1′–I9.3′).
9. Decide definition durability, cross-store reconciliation, counter durability,
   and the M5→M7 fencing bridge (I10.1′–I10.3′); resolve U1–U7 or carry each
   explicitly as undecided with the invariant text weakened accordingly — several
   current invariants silently decide U1/U3/U7 incompatibly.

Once revised, re-audit should target the elected options (per-arm ordinary attempts
vs delegation; single-domain vs reconciled stores; bootstrap election (a) vs (b))
with conformance-style interleavings for: lease expiry mid-arm, revoke-purge race,
crash between stores, clock step, zombie instance, and manual-retry-during-backoff.
