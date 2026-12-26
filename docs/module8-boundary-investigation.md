# Module 8 Boundary Investigation — Fetch Orchestration

**Status: investigation only.** No design, no code. Establishes, from
the frozen tree (Modules 1–7 + M6 reference implementation, currently
uncommitted on `main` over `68fe6c4`), what the existing primitives
cover for the post-login fetch problem, and what is missing entirely.

## 1. The problem (general form, no application specifics)

An offline-first app logs in (auth/session establishment is out of
scope here — it produces a scope; everything below happens after).
The app now holds many kinds of data with wildly different shapes:

- **Small, foundational data** — configuration, metadata, catalogs.
  Everything else depends on these being present and current.
- **User data** — entitlements, history, profile facts. Needed to
  decide what the user may see/use; moderate size.
- **Heavy payloads** — products/content from megabytes to gigabytes.
  No device needs all of them, none needs all at once; which ones
  matter depends on the user and changes over time.

Today every section/query loads independently at bootstrap. There is
no shared arbitration: dozens of fetches start together, consume
whatever bandwidth/concurrency exists, and the app feels unusable
for minutes despite each individual mechanism working correctly.
The felt requirements:

1. **Instant shell:** the app is usable immediately from local
   baseline data; sections become ready progressively, independently.
2. **Critical path first:** foundational data, then user data, then
   heavy payloads — in dependency order, not arrival order.
3. **No stampede:** bounded concurrency and bandwidth across all
   fetchers combined; background fetches never starve foreground.
4. **On-demand heavy data:** heavy payloads fetch when needed
   (entitlement gained, section opened, explicit download), with
   resumable chunked transfer — not as part of login.
5. **Variable policy inputs:** user tier, device storage pressure,
   network metering, recency — the planner's inputs are
   application/host facts, not framework constants.

## 2. What exists today (primitives, verified in source)

| Primitive | Where | What it gives | What it does not give |
|---|---|---|---|
| Per-section query snapshots | M1 `query` | Independent `Unresolved/Loading/Ready/Empty/Error` per section; `load_initial`, scoped loads, `refresh` | Any cross-query ordering, priority, or budget |
| Scope-swap bootstrap | M5 spine | Atomic all-query swap on scope change; bootstrap outcomes (fresh/restored/blocked); stale-scope fencing | Post-login fetch sequencing policy |
| Readiness phases | M3 `readiness` (`ReadinessPhase`, local-baseline-loaded events) | Descriptive availability per scope: baseline vs reconciled | Enforcement or sequencing — deliberately descriptive |
| Work eligibility + dependencies | M7 `lifecycle` (`evaluate`, `DependencyMode` ALL/ANY/Threshold, `max_concurrent_attempts` per definition, orthogonal scheduling status, periodic materialization) | A fetch *could* be declared as lifecycle work: dependencies gate eligibility, per-definition concurrency caps exist, triggers are inputs | Cross-definition arbitration, priority classes, byte budgets, a fetch-specific policy surface |
| Server subsets + catch-up | M6 `server_truth` (grants, snapshot-on-gain, revision log, `ClientProjection`) | Entitlement-shaped delivery: server only sends granted subsets; heavy data *can* be modelled as subsets fetched on gain | Any client-side decision of *when* to become eligible / request a subset |
| Write delivery | M4 `delivery` | Reliable queued operations with retry/budget | Read/bulk transfer of any kind |

The frozen rules already prevent the worst outcome — a still-loading
heavy section cannot blank or block sections that are ready, and
locally-committed state renders immediately. What is missing is
everything about **order, priority, and budget across fetches**.

## 3. Gap analysis

### 3.1 No fetch planner owns "which, in what order"

No module holds a declared set of fetch obligations with their
dependencies, criticality, and triggers. M7 can *evaluate* declared
work, but nothing declares fetches as work, and M7's dependency
modes express data-readiness dependencies (work A needs work B
done), not fetch-before-render ordering with priorities and budgets.
**Gap:** a planner layer that owns the fetch graph: nodes =
data needs, edges = dependencies, classes = critical-path /
foreground / background-prefetch / on-demand.

### 3.2 No cross-fetcher budget or arbitration

Concurrency caps in M7 are per-definition; query loads are
unbounded and uncoordinated. Nothing owns total in-flight fetches,
byte throughput, or "foreground beats background." Under contention
the critical path competes equally with bulk prefetch — the stampede.

### 3.3 No bulk/heavy transfer mechanism

M1 query loads and M4 delivery both assume small payloads. Gigabyte
products need: chunked resumable transfer, progress as first-class
state, storage-pressure awareness (evict/defer when device full),
cancellation on navigation/revocation, and integrity verification
per chunk/whole. No module provides any of this; M6 subsets give the
*entitlement* shape but not the transfer mechanics.

### 3.4 No trigger policy surface

Fetches today happen at bootstrap (`load_initial`) or explicit
refresh. Missing trigger kinds: on-section-open (lazy), on-entitlement
-gain (M6 subset gain), on-idle/Wi-Fi (prefetch), on-storage-available,
on-reconnect catch-up interleaving with user-facing fetches. M7
scheduling statuses and periodic materialization are adjacent
primitives, but no policy maps events → fetch eligibility classes.

### 3.5 No partial-readiness contract for login

"App usable" has no definition in the framework: M3 phases describe
aggregate availability, M1 describes per-section state, but nothing
declares the login critical path (which sections/data must be ready
before the shell is interactive, which may stream in). Without a
declared critical path, bootstrap has nothing to prioritize against.

### 3.6 No dedupe of concurrent identical fetches

Two sections needing the same product/metadata can trigger parallel
identical transfers; nothing coalesces in-flight identical fetches
(M7 source-event dedupe exists for *work registration*, not for
query loads). Bandwidth waste and racing writers to the same local
store are possible.

## 4. Ownership questions for the invariant-specification phase

1. **Planner vs lifecycle:** does fetch orchestration live *in* M7
   (fetches as declared lifecycle work + a priority/budget extension)
   or as a new M8 module *above* M7 that registers fetch work into
   it? What exactly does each own (graph/policy vs eligibility/
   claims/fencing)?
2. **Criticality classes:** what are the classes (e.g. login-critical,
   foreground, background, bulk), what does each guarantee (ordering,
   budget share, preemption), and who declares which class a fetch
   is in — app declaration at register time, or host policy?
3. **Budgets:** concurrency per class vs global; byte-rate limits;
   who measures (host network/storage signals are inputs the
   framework cannot observe itself).
4. **Bulk transfer ownership:** new mechanism inside M8, extension of
   M4 lanes, or host-owned with M8 owning only scheduling/progress
   state? Chunk integrity, resume tokens, eviction under storage
   pressure — ownership split incl. M6 subset interplay.
5. **Trigger surface:** which events may make a fetch eligible
   (login complete, section open, entitlement gain via M6, idle,
   unmetered network, storage freed), and how stale triggers expire.
6. **Coalescing:** identity of "same fetch" (data key + scope +
   freshness requirement) and who owns the in-flight registry;
   interaction with M1 query loads (does the planner *drive* query
   loads, or do queries register their loads as planned work?).
7. **Login critical path:** how is "usable at login" declared and
   measured — which sections/data are blocking, what does the shell
   render meanwhile (M3 baseline), and what happens when critical
   fetches fail (per-section Error states already exist; does the
   planner retry/escalate, or leave to M1 retry eligibility?).
8. **Cancellation:** user navigates away, entitlement revoked
   (M6 subset loss), storage pressure — who cancels, what state
   partial data is left in, and does cancellation release budget
   immediately?
9. **Failure interplay:** fetch failures must map onto M1 snapshot
   errors without blanking usable data (frozen rule) — planner
   retries vs query `can_retry` ownership boundary.
10. **Entitlement-driven fetches:** M6 grants are server truth;
    the planner consumes grant changes as triggers — who owns the
    grant→fetch subscription, and what happens on grant loss
    mid-transfer (3.3/8 compositions)?

## 5. Non-goals for Module 8

- Auth/session establishment (produces the scope; out of scope).
- Server-side entitlement decisions (M6 owns grants; M8 consumes).
- Write delivery/retry policy (M4, frozen).
- Any application-specific data taxonomy: the planner must be
  generic — classes, budgets, and trigger kinds are framework
  vocabulary; which products exist is app-declared.

## 6. Exit criteria for the specification phase

An invariant specification for M8 is ready for adversarial review
when it states, per question above: the invariants, ownership and
transaction boundaries, concurrency/crash behavior (esp. planner
state recovery — the plan itself is durable state), failure
semantics, frozen M1/M3/M5/M6/M7 compatibility, and host obligations
— with counterexamples recorded against each load-bearing invariant
before acceptance, per the established method. No APIs or code
before that review.
