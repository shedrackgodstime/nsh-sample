# Module 8 Invariant Specification — Fetch Orchestration

**Status: specification phase complete — STABLE FOR
IMPLEMENTATION DESIGN (spec-audit-11: all questions hold).
Revisions round 1–11 applied from spec-audit-1 … spec-audit-10.
No APIs designed, nothing implemented.**
Companion to [`module8-boundary-investigation.md`](module8-boundary-investigation.md).
Method and constraints mirror Module 6: frozen M1/M3/M4/M5/M6/M7
semantics are not reopened; every proposed invariant carries a
counterexample that was considered before acceptance; unresolved
decisions are collected in §12, not silently decided.

Terminology (qualified at normative predicates — bare "generation"/"claim"/
"session" are forbidden): *M5 handle* (namespace + durable
generation + owner_epoch), *M7 validity generation*, *subset
identity* (planner), *server revision* (M6), *planner episode*
(retry-budget scope, I9.1′), *waiter* (planner registry entry,
never an M7 claim), *critical deadline* (presentation) vs *scope
drain deadline* (closure).

The problem (general form): when a scope becomes active, an
offline-first app must fetch foundational small data, moderate user
data, and heavy payloads (MB–GB, user-dependent, mutually dependent)
without the fetches stampeding each other, while the shell must feel
instant. No existing module owns the plan.

**Auth-agnosticism (foundational).** This module knows nothing
about login, auth, or sessions, and is not specified around them.
Its inputs are scope activations and downgrades of every kind
(host-declared, M5 handles, device-local scopes, background-sync
scopes); how a scope came to be active is entirely the host's
business. The same planner must be usable with no auth concept
anywhere in the stack. Correspondingly there is no "login" trigger
or class in this specification: there is scope activation, and
there is criticality.

**Single fetch-decision authority.** M8 is the sole owner of
*decisions* to fetch over the network: which data, in what order,
under what budget, triggered by what. Every pre-existing fetch
trigger elsewhere — M5 bootstrap's remote snapshot, host-initiated
remote `refresh` calls, lifecycle periodic fetch work, catch-up
pulls after reconnect — is a migration source: each is either
re-expressed as a planner registration/trigger, or explicitly
declared local-baseline mechanics (local-store reads, which are not
fetches and stay in M1/M5). Until a given site is migrated, the
sole-claimer precondition (I1.1′) and this clause together are the
host obligation that routes it through the planner. Each other
module keeps exactly its own job (snapshot mechanics, eligibility
engine, scope swap, entitlement truth); fetch *decisions* have one
owner.

---

## Q1. Planner vs lifecycle placement

**Invariants**

- **I1.1′ [DECIDED] Sole-claimer precondition.** The planner is
  the *sole claimer* for fetch work: hosts must not call
  `claim_attempt`/`claim_delegated` for a registered data key
  outside the planner, **nor issue a remote load/refresh for a
  registered key except as the planner-directed executor of a
  claimed arm; a load-generation bump on a registered query not
  attributable to a planner arm **— detection is a planner-loop
  duty (I5.4′): token polling of all registered queries at a
  declared maximum interval via a named polling surface (new
  M8/M1-additive work: current load-generation token per query,
  distinct from the I1.2′′ finisher activation record), where
  attributable bumps are those of claimed arms for that query
  and of bootstrap epochs inside the I7.1′ window, **and expected
  bumps — scoped resets (scope switch/clear/adoption) and
  local-baseline reloads, which also bump the load generation —
  are not violations: the planner re-baselines its per-query
  token sample after any scope transition it performs or
  observes, and records a violation only for a token delta in a
  polling interval containing no attributable or expected source;
  a foreign bump coalesced into an interval with an
  attributable/expected source is masked by the delta observation
  (stated limitation; per-attempt evidence is still refused by
  I1.2′′'s token-current check)**; any other
  bump is recorded as an I1.1′ violation, refuses evidence for
  any planner attempt on that query until a planner fetch
  supersedes it (the foreign publication itself stands)**.
  Fetch works must not be registered as M7 periodic anchors,
  **and fetch definitions must not carry a periodic spec
  (validated at planner registration)**; host-called periodic
  materialization of a fetch series is an I1.1′ violation,
  **detected by planner-loop enumeration of works for unplanned
  anchors/occurrences (cadence and disposition — cancel
  occurrence works, record violation — in I5.4′)** — periodic
  re-fetch is expressed as a planner trigger **re-emitted by the
  planner loop at a declared interval as a fresh trigger
  instance (episode policy per re-fire stated at registration)**,
  never as an anchor**. This is a **deployment precondition**, not
  an M7-enforced property — M7 claim accepts `Registered` work and
  consults no planner state.
- **I1.2′ [DECIDED] Two execution shapes, elected per fetch kind at
  registration** (recorded in the durable plan): (a) *ordinary
  work* — one short attempt per load or per transfer arm; chunk/arm
  progress goes to the M8 session store only and is fenced per
  I4.3′ as amended. **Arm bounds are enforced by the planner
  loop, not by executor goodwill:** the planner loop must
  (i) call `expire_claims(now)` on the I5.2′′ clock at a declared
  maximum interval, (ii) record episode-attempt consumption and
  slot release for every expiry it observes (I3.1′/I9.3′ name the
  recording actor), and (iii) disposition
  `Waiting(UncertainOutcome)` works in-process (SafeRetry
  recovery or planner-terminalization per episode policy)
  without requiring process restart. A synchronously-hung
  executor cannot be preempted; its arms are fenced by
  ownership-generation bump on expiry; late commits **outside
  the I4.3′ expiry window** are rejected per I4.3′, commits
  inside the window are interim chunks disposed per I4.3′
  step (3). No clause claims an arm-duration bound
  that M7 `finish_attempt` does not check unless the finisher is
  required to check it (I1.2′′); (b) *delegated work* — only
  if bulk is assigned to an M8 session module under M7
  delegation, with the stated compromises: `DelegationState`
  carries no progress, pause, or cancelled value, and
  `sync_delegated` terminal-failed conflates
  cancelled/revoked/failed at obligation level. A fetch must not
  claim both shapes. **Default election: ordinary arms.** M7
  provides no progress, pause, heartbeat, or lease-renewal
  surface and the planner must not pretend otherwise (a
  multi-hour transfer is a sequence of short arms, never one
  long attempt).
- **I1.2′′ [DECIDED] Completion evidence predicate.** Evidence
  for ordinary work is evaluated by the named finisher (planner
  or host executor, per registration) as: an **atomic**
  observation of (owning query snapshot, scope stamp) — via a
  single snapshot-scoped read, never two separate reads — taken
  *after* the attempt's load activation and **re-checked at
  `finish_attempt_at` time**; snapshot `Ready|Empty` with
  `refreshing=false`, scope stamp equal to **the current M5
  durable generation (handle-presented registrations) or the
  declared stamp source's current value (handle-less
  registrations, I5.3′)**, **For handle-less registrations the finisher sampling
  surface must return the declared stamp source's current value
  atomically with the snapshot in the same single read (the
  declared source is admissible at registration only as a value
  the surface samples atomically); a surface returning only the
  M5 scope stamp does not discharge a handle-less registration,
  whose registration is refused typed unless its declared source
  is so sampleable. The predicate compares the declared source's
  value only; disagreement between the M1 scope stamp and the
  declared value is not itself evidence-equality.** and load sequence ≥ the sequence
  **sampled and
  durably recorded at attempt claim** (the sampling actor is the
  claimer — planner or host executor per registration — and the
  sample is recorded in the plan store at claim). Publication by
  any other actor (bootstrap epochs, adoption reloads, listener
  reloads) does not satisfy this predicate for this attempt: the
  sequence advance must be attributable to this attempt's
  activation: the sampled load sequence must be the sequence
  **of the swap activated under this attempt's load-generation
  token, **equal to** the token-bound activation record's
  sequence, with that token **still current at the finish-time
  re-check**, and with no intervening event superseding it —
  intervening reset, epoch swap, scope transition, **or
  load-generation bump / activation by any other attempt or
  reload for the same query**. A token that was current at its
  own swap but has since been superseded does not satisfy this
  predicate, even if the current snapshot is Ready/stamped
  correctly. Mere issuance of a token for this attempt,
  or a latest-sequence comparison, does not satisfy this
  predicate. Where the elected load path does not return a
  token to the finisher (e.g. a `refresh()`-style call discarding
  it internally), the finisher sampling surface must return the
  token-bound activation record; the surface is new
  M8/M1-additive work (unchanged). The load-sequence and atomic
  stamp inputs are **not** provided by frozen M1's public surface
  (`snapshot()` carries neither; the scoped snapshot is
  crate-internal and carries no sequence); this specification
  names a **finisher sampling surface as new M8/M1-additive work**
  and does not claim frozen code provides it. Bulk alternative
  unchanged: session `Complete` after whole-payload verification.
  `Ready` with `refreshing=true` is baseline-preservation, never
  completion evidence. M7 records only the finisher's asserted
  bool.
- **I1.3′ [DECIDED] Planner-owned graph.** The fetch graph is
  planner-owned and durable in the plan store. Registration into
  M7 is per fetch node; M7 definitions carry only what M7 will
  actually enforce for that node. **Election: planner-enforced
  edges** — M7 work is registered dependency-free and the planner
  sequences admission; M7 `evaluate` is not consulted for ordering
  (the alternative, definition-per-node with M7 dependency modes,
  forces volatile definition re-registration at every boot and is
  rejected). Registrations and the graph are durable plan state
  (Q10); M7 definitions are volatile and re-registered verbatim
  at boot from the plan.
- **I1.4′ [DECIDED] Single fetch-decision authority.** M8 is the
  sole owner of network-fetch decisions (header principle).
  Pre-existing fetch triggers in other modules/host code — M5
  bootstrap's remote snapshot fetch, host remote `refresh` calls,
  periodic fetch work, reconnect catch-up pulls — are migration
  sources: each must be re-expressed as a planner registration/
  trigger or explicitly declared local-baseline mechanics
  (local-store reads are not fetches and stay in M1/M5). No other
  module retains a network-fetch decision after migration; before
  migration the host obligation is routing through the planner
  (I1.1′). Auth/session concepts appear nowhere in this module's
  vocabulary: scope activation is an abstract input event.

**Frozen compatibility.** M7 contracts untouched: the planner
consumes registration/evaluate/claim/finish exactly as frozen and
adds no M7 surface. **Exceptions admitted as new work**: the
I1.2′′ finisher sampling surface (M1-additive), **the I1.1′
per-query current-token polling surface (M1-additive, distinct
from the finisher activation record)**, I7.1′ election (a)(ii)
if elected (M5 change), and I5.1′ election (a) if elected (new
M6 view). No other frozen surface is claimed. M1 query loads
remain host-invoked (the executor calls them); M8 adds no
query-manager API beyond the named sampling/polling surfaces.
M5 spine bootstrap outcomes are addressed explicitly in Q7
(bootstrap election (a)). **Four** surfaces this module needs do
**not** exist in frozen code and are named as new work, not
consumption: (i) the finisher sampling surface of I1.2′′, **(ii)
the token-polling surface of I1.1′**, (iii) a bootstrap snapshot
filter if I7.1′ election (a) is implemented spine-side (Q7), and
**(iv)** an entitlement probe/observation surface (I5.1′). The
sole-claimer rule (I1.1′) is a deployment precondition, stated as
such.

**Host obligations.** Host supplies executor(s) that perform loads
and transfers; planner/M7 supply decisions. Hosts must not start
fetches outside the planner once the planner is engaged for a data
key (Q6 coalescing depends on it) — declared deployment precondition.

## Q2. Criticality classes and ordering

**Invariants**

- **I2.1 [DECIDED] Four classes.** Every registered fetch belongs to
  exactly one class, declared at registration by the application:
  `Critical` (shell usability depends on it, Q7),
  `Foreground` (user is waiting on it now — section open, explicit
  refresh), `Background` (prefetch, catch-up, refresh-ahead),
  `Bulk` (heavy resumable transfer, Q4). Classes are framework
  vocabulary; which data sits in which class is app declaration.
- **I2.2′ [DECIDED] Admission order.** Admission is strict class
  order (Critical → Foreground → Background → Bulk),
  enforced **solely by planner admission** (the planner is the
  sole claimer, I1.1′); M7 `evaluate`/scheduling status carry no
  ordering and must not be consulted for it. Within a class,
  admission is FIFO by (trigger-fire time, registration
  sequence). A fetch denied admission remains M7-`Eligible` (or
  planner-pending); that state is claimable by any other claimer,
  which is why I1.1′ is a precondition.
- **I2.3′ [DECIDED] Reserved slots are never borrowable.**
  Reserved slots (one per Critical, one per Foreground,
  inside the global cap G, Q3) are **never borrowable**.
  Borrowable capacity is class-cap headroom above the floor.
  In-flight lower-class work yields only at unit boundaries; a
  higher-class fetch arriving while its reserved slot is free
  admits immediately — reserved slots are free by construction
  when empty, so no yield wait exists for them. (A unit that
  stalls past its declared unit bound is handled by Q8
  cancellation, not by priority.)

- **I2.4′ [DECIDED] Floors for every class; no promotion by
  waiting.** Every class including Bulk and Background holds a
  declared minimum share (slot-floor or byte-share, Q3) and a
  declared maximum wait; on expiry the planner must either admit
  it or terminalize it with a typed planner-visible outcome.
  Waiting never promotes class (aging would invert the critical
  guarantee under load); floors, not age, bound the wait — for
  **all four** classes.
- **I2.5′ [DECIDED] Effective class and reclassification.** The
  effective class of an in-flight execution is max(declared
  class, classes of current waiters); waiter attach/leave
  reclassifies planner counters **in the same plan transaction**
  as the attach/leave. Host promotion signals apply only to
  non-in-flight registrations, or reclassify per this rule;
  class never changes silently at claim time. A foreground
  waiter pinning execution (Q6) therefore holds its slot
  accounting until it leaves, at which point counters
  reclassify atomically.

**Ownership (replacement).** Class declaration: application at
registration. Enforcement: planner admission (Q3). Hosts may request
promotion only per I2.5′ (non-in-flight registrations, or in-flight
reclassification in the attach/leave plan transaction). Effective
class *decreases* exactly when I2.5′ reclassification says so
(waiter leave, host demotion signal) — never by waiting, never
silently at claim time. The earlier blanket "demotion never
happens implicitly" is deleted as contradicting I2.5′.

## Q3. Budgets: concurrency, bytes, and floors

**Invariants**

- **I3.1′ [DECIDED] Validated slot arithmetic.** Global cap G,
  per-class caps, and reserved floors are nested: floors are
  **inside** G. Planner engagement validates the declaration:
  G must be ≥ sum of non-borrowable reserved floors (I2.3′);
  **declared I7.1′(b) charges are validated at engagement: sum
  of (b) charges plus reserved floors ≤ G (and per-class caps
  where declared); a violating declaration is rejected typed**,
  never silently degraded. Planner slot release happens exactly
  at the `finish_attempt` outcome recording for ordinary work
  (or delegated terminal sync), **or at the planner loop's
  `expire_claims` recording for expired arms (the
  expiry-recording actor named in I1.2′), or, for I7.1′(b) plan
  registrations, at the host finisher's outcome recording
  (I7.1′ mechanics (iv) and charge/release paragraph; planner
  loop reconciles idempotently on its first turn)**; not at
  executor pause signals;
  pause keeps the slot until the arm finishes.
- **I3.2′ [DECIDED] Floors inside G, non-borrowable.** Reserved
  slots (Critical, Foreground) are inside G and never
  borrowable (I2.3′). Bulk/Background hold a minimum share per
  I2.4′ (slot-floor or byte-share within G).
- **I3.3′ [DECIDED] Byte metering is an M8 host-executor reporting
  obligation, not an M7 surface.** Each executor chunk/arm report
  carries (session identity, attempt ownership generation,
  session generation, monotonic cumulative bytes, monotonic
  sequence); reports with stale session generation/sequence are ignored;
  a chunk is charged exactly once, at the transition where it
  becomes durable-and-counted in the session store. For ordinary
  (non-session) fetches the same exactly-once rule applies at the
  plan-store counting transition, named here as the metering
  authority for sessionless fetches; "session store" in
  I3.3′/I10.2′ means the plan/session store of I10.1′ for all
  fetch kinds. **Rollback metering:** a chunk charged at its
  durable-and-counted transition **remains charged when later
  disposed as an expiry-window interim chunk (I4.3′ step (3)):
  progress rolls back, the byte charge does not** — silent
  double-counting in either direction is non-conforming.
  Host honesty
  (executor correctness) is a stated trust assumption; the
  planner cannot detect under-reporting. The small-fetch
  exemption is an **aggregate allowance** (bytes per window for
  below-threshold fetches), not a per-fetch exemption; fetches
  of unknown/declared size are charged as-reported. Token refill
  uses the I5.2′ clock discipline **as amended for restart epochs (I5.2′′)**; stale metering signals
  degrade conservative.
- **I3.4′ [DECIDED] Admission denial taxonomy.** Denial includes
  planner budget denial, trigger-not-fired, and M7 claim
  rejections `ClaimConflict` (cap or live-attempt),
  `ScopeClosing`, `StaleValidity` at claim, and
  runtime-suspended errors: all release any planner slot/token
  reservation, record no attempt, consume no failure budget, and
  leave the work in its prior M7 state. Executor-reported
  load/transfer failures and finish-time rejections after bytes
  were spent are failures (Q9 taxonomy), distinct from denial.

**Ownership.** Numbers: host declaration (device/network facts).
Counting: planner (in-flight registry Q6 + executor progress).
Measurement signals (throughput, metering, storage) are host inputs,
declared as snapshots with freshness stamps — stale signals degrade
to conservative defaults (treat as metered/scarce), never to
unbounded.

*Counterexample:* global cap without reservation lets bulk saturate
all slots at activation (the stampede, re-created inside the planner);
per-class caps without a global cap let many classes each saturate.
Both bounds are required; floors prevent inversion.


## Q4. Bulk/heavy transfer ownership

**Invariants**

- **I4.1′ [DECIDED] Sessions live in M8-owned state.** A bulk
  payload is an M8-owned durable transfer session; its state
  machine (`Queued/Active/Paused/Verifying/Complete/Failed/
  Abandoned/Revoked`) lives in the planner session store, **not**
  in M7 work state. M7 work is a coarse obligation: one ordinary
  attempt per transfer *arm* (claim → run until pause/complete/
  fail → finish with the outcome mapping of I1.2′/Q9), chunk
  reports go to the session store only. (Delegated shape I1.2′(b)
  remains available; its state compromises are stated there.)
- **I4.2′ [DECIDED] Manifest source and integrity.** The chunk
  manifest (chunks with per-chunk digests, total size, target
  identity) comes from a **host/server transfer endpoint declared
  per payload class (outside M6)**, bound by content identity to
  (scope identity as in I6.1′, server revision or manifest
  version). M6 supplies only the entitlement predicate (grant
  currently held for the bound scope — a predicate
  **unavailable until the I5.1′ observation surface is elected
  and built**, including for session creation) — **except that a
  scope/subset with no entitlement mapping declared at
  registration evaluates the predicate vacuously true** (local
  or unmetered payloads with no entitlement concept are not
  blocked on a surface for a concept they do not have). **The
  no-mapping declaration is made by the host at engagement, is
  durable plan state (I10.1′), and is immutable for any session
  created under it: a mapping added later applies only to
  sessions created after the amendment (predicate flip
  true→checked is prospective only; chunks committed under the
  vacuous regime are not retroactively fenced). For no-mapping
  sessions the detection-latency bound has no poll term.** **The
  planner validates a no-mapping declaration against nothing —
  no surface exists against which to validate it (U9) — and the
  declaration is therefore a trusted host assertion within the
  host-honesty scope (cf. I3.3′): a false declaration that
  disables the predicate for an entitlement-bearing class is a
  host/deployment fault, effective prospectively as above. A
  later mapping is recorded by the host in durable plan state
  and applies only to sessions created after that recording.**
  — revalidated at
  session create, at **every arm boundary**, at `Verifying`, and
  at first use — not merely at create. Detection latency is
  bounded by max(declared poll staleness under I5.1′ election
  (b), arm-boundary revalidation interval); the spec claims no
  tighter bound. The host executor verifies each chunk digest before
  reporting it counted; the planner records the assertion.
  Chunk bytes become durable **before** their progress record,
  and chunk storage is keyed by digest so re-delivery after
  crash is idempotent. A chunk is counted only when
  durable-and-verified (I4.1′ session store transition).
- **I4.3′ [DECIDED] Revocation fencing and purge order.** The
  session store carries a session generation; revocation bumps
  it in the same store that chunk commits check, so an in-flight
  executor commit with the old session generation is rejected (no
  resurrection after purge). Purge deletes bytes **then** records
  `Revoked` (crash leaves re-purgeable orphans, never a live
  record pointing at purged bytes). Revocation overrides the
  never-blank rule **for the revoked scope only**: already-applied
  revoked content is retracted via scope invalidation (M5 reset
  batch), never by per-session blanking of other scopes' data.
  Detection latency is bounded only by the entitlement
  revalidation points above (Q5) — interim chunks between true
  revocation and detection are disposed on detection, and the
  spec must not claim otherwise. **Attempt-ownership fencing protocol (cross-store, two-write;
  I4.3′ protocol):** (1) **before** reclaim/claim, the planner
  invalidates the session record in the plan/session-store
  transaction (recorded attempt generation set to a sentinel no
  live attempt can report, **and** session generation bumped — both
  writes elected; the "and/or" is deleted); a
  commit in this state is rejected. **Sentinel-stranded sessions:**
  if step (1) commits and the claim then fails (claim conflict,
  scope closing, stale validity, suspension) or the planner
  crashes before `claim_attempt`, re-running step (1) is
  idempotent and precedes any retry; a session left
  sentinel-invalidated whose episode terminalizes (I9.1′
  exhaustion, Q8′ cancellation) exits by the purge order above
  (bytes already orphaned for re-purge; progress rolled back),
  never by a later step (2). (2) **After** `claim_attempt`
  returns (only then is the new ownership generation known) and
  **before** the arm is handed to its executor, the planner
  records the new attempt ownership generation in the session
  store. A chunk commit whose reported attempt generation does
  not equal the session store's recorded generation is rejected
  (fail-closed on disagreement between stores); a report is
  evidence of the handed generation, not a credential — the
  recorded generation is the authority. (3) **Expiry window:**
  planner-loop invalidation at the next turn does **not** reject
  commits between lease expiry and that turn; chunks committed
  in that window are interim chunks, disposed (progress rolled
  back, bytes orphaned for re-purge) on detection, mirroring the
  revocation-interim rule above — the spec claims rejection only
  outside the window. The session-generation bump on revocation
  is unchanged; SafeRetry disposition does not bump session
  generation except via step (1) of the next reclaim. Blob
  storage (**the session blob store — the host store named
  `session_blob` in the endpoint declaration, keyed by
  session**) and session-record storage (**the
  plan/session store of I10.1′**) are distinct named domains,
  with the orphan-scan/re-purge duty over the blob domain
  (keyed by session) assigned to the planner loop at declared
  cadence. **Claimed-but-unrecorded recovery:** if the
  planner crashes between `claim_attempt` commit and step (2),
  recovery either (i) adopts the attempt's ownership generation
  from the M7 attempt record **via the I9.1′ store-port surface
  (`attempts()`, by work_id), only while the attempt is still
  live (`outcome = None`) under the same coordinator instance
  (in-process planner recovery)**, records it per step (2), and
  only then hands off, or (ii) finishes the unhanded attempt
  `Abandoned` and re-runs step (1); no chunk commit is accepted
  in this state (sentinel fails closed). **After a process
  restart, `recover()` (boot order) dispositions the attempt
  first; adoption does not apply — the `Interrupted` recording
  consumes episode budget per I9.3′(c) and step (1) re-runs for
  the next claim.** **Pre-handoff dispatch:** an executor that begins
  before handoff (itself handed nothing) commits against the
  sentinel and is rejected; the arm is re-driven after step (2),
  never retro-accepted. **Trust scope:** the fence assumes a
  correct-but-stale executor — a report is compared against the
  recorded generation, and an executor that reports a generation
  it was not handed is outside the fence's guarantee, exactly as
  under-reporting is outside metering's (I3.3′). Recorded attempt ownership generations are durable
  plan contents (I10.1′). For ordinary (non-session) query loads,
  I6.3′ supersede fencing is the cancel→await-finish→register
  sequence plus the M7 finish fence; no session-store commit
  check is claimed for query swaps. **Delegated exemption:** the
  two-write protocol and the pre-handoff rule apply to ordinary
  arms only. Delegated works (I1.2′(b)) are exempt: their fence
  is the durable delegation intent (`claim_delegated`) plus
  `sync_delegated`; an executor legitimately started inside
  `claim_delegated` is not a pre-handoff dispatch, and no
  attempt-ownership generation is recorded for it.

- **I4.4′ [DECIDED] Eviction requires delete-time veto.** Eviction
  requires a host-supplied pinned-set snapshot **and** a
  delete-time veto check in the chunk/session store transaction
  (host revalidates pin at deletion, fenced by session
  generation). Planner-side snapshots alone never authorize
  eviction. Pause under storage pressure is a session-state
  transition plus arm finish (I4.1′), largest/least-recent first
  per declared policy.
- **I4.5 [DECIDED] Cancellation preserves resumability** except on
  revocation (I4.3′) and host-declared abandonment (explicit signal,
  mirrors M6 I6.2(f) shape): cancelled sessions keep progress and
  resume on re-trigger (Q5).

**Ownership.** Session state machine + manifest/progress records:
planner (durable, Q10). Bytes on the wire: host executor.
Entitlement truth: M6. Storage facts: host.

*Counterexample:* treating bulk as a big query load loses resume
(crashes restart gigabytes) and has no place to hang chunk
integrity, revocation purge, or storage policy — hence a distinct
session mechanism co-owned by planner (state) + host (bytes).


## Q5. Triggers and eligibility

**Invariants**

- **I5.1′ [DECIDED] Trigger kinds are planner-side inputs.**
  `OnEntitlementGain/Loss` requires a named
  entitlement-observation surface that does not exist in frozen
  M6 client code: either (a) a new M6 client entitlement view
  (grant set per subset identity, distinct from scope
  generation), or (b) a host obligation to poll/probe and feed
  the planner with a declared maximum staleness. Election (b)
  names its **probe operation** here: the host periodically
  calls the elected probe (snapshot/catch-up `Revoked` observation
  on the frozen M6 client surface, or the new view's query call),
  naming the `RecordScope` each planner subset identity maps to
  (declared mapping per subset; M6 RecordScope generation rotation is
  translated through the map, never read as entitlement loss),
  with a declared cost bound (probe interval × payload) counted
  in Q3 budgets. Until one election is built, entitlement
  triggers **and** the I4.2′ session predicate are unavailable,
  and sessions/registrations must not declare them (the
  I4.2′ no-mapping vacuous-true rule excepted). Subset identity
  is planner-declared and distinct from M5 scope generation and
  M6 `RecordScope` generation. Other kinds: `OnScopeActivation` (scope
  established), `OnOpen` (owning section opened), `OnIdle`,
  `UnmeteredOnly` (combinable gate), `OnReconnect`, `Manual`;
  multiple kinds = OR unless declared AND-gated with
  metering/storage gates (I5.2′′).
- **I5.2′ [DECIDED] One clock discipline.** All planner/M7 time
  comparisons use one host clock discipline, declared at
  engagement: a monotonic source for TTLs, leases, refill, and
  deadlines, with wall-clock used only for reporting. Signal
  snapshots carry (value, monotonic stamp); staleness is judged
  against the same clock. Backward/forward wall steps do not
  affect eligibility.
- **I5.2′′ [DECIDED] Clock restart epochs (owner-classed).**
  The monotonic source's epoch is declared at engagement and a
  clock-epoch identifier is durable plan state (I10.1′). Durable
  monotonic stamps are classified by owner. (a) **Planner-owned
  stamps** (trigger TTLs, refill timestamps): election (i)
  wall-pair re-anchoring or (ii) restart per class, recorded
  atomically with the stamp in the plan store. **The durable
  stamp record for an electing-(i) stamp comprises, recorded
  atomically with the stamp in the plan store: the stamp time in
  the pre-restart virtual domain (*m_c* at stamp time), the wall
  time at stamp time, and *R_c* computed at stamp time (for
  refill stamps, from a snapshot of the bucket parameters in
  force at stamp time; the snapshot or the computed *R_c* is the
  durable field, not the live registration parameters). Bucket
  parameters are thereafter amendable only prospectively: an
  amendment applies to stamps created after it and never
  rewrites *R_c* or *m_c* of an outstanding stamp.** Election (ii)
  **restart** means, per stamp class: trigger TTLs **expire at
  engagement (fail-closed; no fresh TTL is granted)**; refill
  timestamps **reset to engagement time with the bucket at its
  declared restart state (conservative default on any doubt)**. (b) **M7-owned
  stamps** (`retry_not_before_ms`, `claim_expires_at_ms`): elect
  exactly one mechanism here — **call-site translation**
  (adopted): all planner-supplied `now_ms` arguments (claim
  lease, `finish_attempt_at`, `promote_retry_due`,
  `expire_claims`) are expressed in one virtual clock domain
  re-anchored at engagement from the wall pairs of (a), and
  stamps are never mixed across domains in one M7 call. (The
  named-M7-restamp-surface alternative is not taken; no M7
  surface is claimed.) **Continuity:** call-site
  translation is numerically continuous with the pre-restart
  domain: **the last pre-restart virtual value is durable plan
  state (I10.1′) updated at each virtual-clock advance. **For
  each electing-(i) class with at least one durable stamp pair,
  *m_c* is that class's most-recent stamp time expressed in the
  pre-restart virtual domain (the virtual clock advances 1:1
  with the monotonic source between engagements; the
  initial-engagement virtual origin is declared with the clock
  discipline), and the candidate is *m_c + clamp(elapsed wall
  since that class's most-recent stamp pair, 0, R_c)*, where
  *R_c* is that stamp's original remaining duration at stamp
  time (trigger TTL: TTL minus age; refill timestamp: time from
  stamp to next token due under the declared bucket parameters,
  which are durable plan state with the registration). Classes
  with no stamp pair contribute no candidate; if no class
  contributes, virtual-now₀ is the floor. Virtual-now₀ is
  max(floor, minimum candidate): the floor is a virtual value
  actually reached pre-restart (validated as below), so
  floor-dominated now₀ cannot fire any stamp before its
  pre-restart virtual due time, although it may advance the
  minimum candidate's class past its candidate (disagreement is
  delay-only below the floor and floor-dominated above it, never
  early against virtual due times); if the floor itself cannot
  be validated the engagement restarts the affected classes
  under (ii).** The "*last pre-restart virtual value plus
  clamped elapsed downtime*" construction is deleted as
  inequivalent**; at engagement the planner sets the
  virtual clock's initial value to virtual-now₀, so stored
  pre-restart M7 stamps compare correctly against
  post-engagement `now_ms` arguments in `promote_retry_due`/
  `expire_claims` scans, and new stamps are written in the same
  continuous scale. A fresh numeric domain unrelated to the
  stored scale is non-conforming. **Epoch minting:** engagement
  always mints a new clock-epoch identifier (the durable id is
  never reused across process or VM-snapshot restore);
  **re-anchoring atomicity:** the re-anchoring of all
  planner-owned stamps plus the new epoch id is one plan-store
  transaction, and a crash before it commits restarts the
  affected classes under election (ii). **Restore acts:** a VM
  snapshot restore in which stores and clock baseline were not
  restored atomically together is a restore act under this
  clause — classes whose wall pairs cannot be validated against
  the restored planner-owned stamps restart per class
  (never-early clamp alone does not validate them). Leases: post-restart leases are void only
  via `recover()` under a **fresh coordinator claim_instance per
  process epoch** — the guarantee lives where frozen code puts it
  (the coordinator constructor mints a per-construction instance
  id; no host duty exists to discharge), with one named exception:
  **VM snapshot restore can repeat pid/seq/nanos and mint an
  identical instance id** against an external store, treating the
  other timeline's live attempts as its own; deployments restoring
  VM snapshots must re-seed the coordinator instance (fresh
  construction epoch) before `recover()`, and twin-timeline
  instance collision is a declared deployment risk, not a silent
  pass; `expire_claims` must not be called on pre-recovery
  live attempts. **Skew rule (either mechanism):** re-anchored
  remaining duration is clamped to [0, original remaining
  duration] — never-early, never-frozen; wall steps during
  downtime beyond the clamp saturate. Bare monotonic stamps must
  not be compared across epochs. In-process wall steps still do
  not affect eligibility.
- **I5.3′ [DECIDED] Trigger instances and TTLs are planner state.**
  M7 `SchedulingStatus::Expired` is not trigger expiry and must
  not be used as such. A trigger instance carries a declared
  TTL; an expired trigger does not fire later silently — the
  fetch returns to pending until re-triggered or its class
  policy declares latch-once semantics. `OnScopeActivation` latching is
  defined against M5 handle currency (adoption returns the same
  M5 durable generation) **for activations presented as M5
  handles; a host-declared activation presented without an M5
  handle must carry a planner scope-identity and a stamp source
  declared at registration, against which the same latch rule is
  evaluated (same identity+stamp: no re-fire; new
  identity/stamp: fires), or the registration is refused typed**:
  re-engagement under the same handle does not re-fire; a new
  handle/M5 durable generation does.
  **Restart-(ii) TTL expiry at engagement neither fires nor
  consumes the latch: a latched `OnScopeActivation` fetch whose
  TTL expires at engagement remains pending until re-triggered
  or a new handle/identity+stamp (stated as the fail-closed
  reading), and the fire-time handle (or identity+stamp) is
  durable latch state (I10.1′).**
- **I5.4′ [DECIDED] Eligibility composition.** Eligibility =
  trigger-fired (planner) ∧ gates-fresh (planner) ∧
  budget-admitted (planner, I3.4′) ∧ M7 validity/suspension claim
  gates (which carry **no** ordering content for dependency-free
  registrations, I1.3′).
  Runtime-suspended and scope-closing/stale-validity errors from
  M7 are **typed denials** (I3.4′), never boolean-ineligible.
  The planner loop duties are exhaustively:
  `promote_retry_due`, `expire_claims` (I1.2′; observation by
  polling the planner's known work/attempt ids, the observation
  surface named here), finish observation (slot release and
  episode recording, I3.1′/I9.1′), `Waiting(UncertainOutcome)` disposition (I1.2′(iii)),
  including consumption recording for
  `recover()`-interrupted attempts (actor: decisions returned by
  `recover()`), tombstone reconciliation after any `recover()`
  (I8.2′ step (0)), deadline timers (I7.3′),
  entitlement-session revalidation (I4.2′), blob orphan scan
  (I4.3′), and foreign-claim detection (I1.1′; detection by
  work-record ownership/state polling, executor attribution via
  the named attempt-enumeration surface of I9.1′ or report-only),
  token polling of registered queries (I1.1′; declared maximum
  interval, polling surface named there, attributable bumps =
  claimed arms and bootstrap epochs in the I7.1′ window), and
  anchor/occurrence enumeration (I1.1′; **by `works()`
  enumeration via the handed `LifecycleStore` transact read
  (I9.1′), compared against durable plan registrations; cadence
  declared at engagement**; disposition: cancel occurrence
  works, record violation — **with this frozen limit stated:
  `cancel_work` performs on a `Registered` occurrence with no
  live attempt, refuses a live-claimed occurrence (fallback per
  I8.2′ steps (1)–(3) applies) and refuses the anchor itself,
  which therefore stands and may re-materialize; enumeration
  repeats at cadence and detection lag is bounded by that
  cadence**).
  **Turn order (normative):** `recover()` (where invoked) →
  tombstone reconciliation (I8.2′ step (0); at boot discharged
  immediately after `recover()` per I8.2′) → clock re-anchoring
  (I10.2′ step (0a)) → `expire_claims`/`promote_retry_due`; no
  `expire_claims` call precedes the first
  post-restart `recover()`. The declared maximum
  `expire_claims` interval is declared **relative to the minimum
  arm lease it supervises** and bounds the recording lag for slot
  release and episode consumption. During runtime suspension
  `recover()` is refused by frozen M7: disposition of
  `Waiting(UncertainOutcome)` works is deferred to resume
  (episode policy may instead planner-terminalize; one reading
  is stated per registration), while expiry recording continues.
  Polling
  `evaluate` alone never promotes retries and never enforces
  ordering (I1.3′/I2.2′).

*Counterexample:* latch-forever triggers re-fire stale intents
(e.g. "prefetch product X" from a stale scope's activation) — TTL + revalidation at admission (entitlement still
held? section still relevant?) exclude it.


## Q6. Coalescing identical fetches

**Invariants**

- **I6.1′ [DECIDED] Fetch identity is a planner concept** mapped
  in the durable plan to at most one *active* M7 work per
  identity `(scope-identity, data_key, freshness-class)`. M7
  source-event keys are namespaced by the planner **with scope
  identity included**; a registration returning an existing
  terminal work is never an attach — the planner mints a fresh
  work (new work_id, new source-event key) for a new fetch
  episode. "Waiter" replaces "waiter claim" throughout: a waiter
  is a planner registry entry (durable or explicitly ephemeral
  per registration class, I6.2′ table; durable contents I10.1′), not an M7 attempt claim, and
  owns no M7 fencing.
- **I6.2′ [DECIDED] Waiter lifecycle and reclassification.**
  Waiter attach/leave transitions reclassify the execution's
  effective class and budget counters atomically in the registry
  (I2.5′). On recovery, an execution whose durable waiter set is
  empty is paused/cancelled per Q8, never silently resumed; an
  execution with waiters resumes. **Waiter-durability election
  (table, normative):** Critical/Foreground waiters are
  **durable** (persisted in the plan store, I10.1′ list);
  Background/Bulk waiters are **ephemeral** (persisted none;
  recovery of an ephemeral-class execution with no durable
  waiters is *expected*, handled by the pause/cancel rule
  without consuming episode budget or counting as abandonment).
  The sentence "both readings are stated, one is chosen per
  registration class" is deleted; this table *is* the election.
- **I6.3′ [DECIDED] Freshness supersede.** A freshness-unsatisfied
  waiter never attaches. Supersede of an in-flight execution
  means: request arm cancellation (Q8′), await finish, then
  register the fresh fetch; the stale arm's executor must not
  commit after its ownership generation is fenced **(M7 finish
  fence plus the cancel→await-finish→register sequence; no
  session-store commit check is claimed for query swaps, per
  I4.3′)**.

*Counterexample:* keying coalescing on data_key alone merges a
"must be current" request into a load started minutes ago —
identity includes the freshness requirement precisely to exclude it.


## Q7. Critical path and interactive readiness

**Invariants**

- **I7.1′ [DECIDED] Critical set and the bootstrap election.** The
  critical set is planner-declared and sequences planner fetches
  ahead of other classes (I2.2′). Its relationship to M5 bootstrap
  is elected explicitly: **(a) default election** — planner-registered
  keys are excluded from the bootstrap remote snapshot and
  bootstrap's local load epoch is the baseline (I7.4′), with the
  exclusion performed by exactly one of: (i) the host
  `fetch_remote` closure omits planner-registered sections before
  returning the snapshot — planner registration for a key must
  precede `bootstrap()` (ordering duty: the host registers the
  critical set before calling `bootstrap`), "excluded" means
  excluded from apply. **Wire-bytes disposition (elected):**
  omission occurs at request construction — the server request
  the host closure issues excludes planner-registered sections
  (a whole-snapshot fetch behind the closure is forbidden under
  (a)(i); noting the frozen `fetch_remote` signature carries no
  request shape, this discipline binds the host's fetch
  implementation behind the closure and is declared in the
  endpoint declaration); and no spine change is claimed; or (ii) a named
  spine/bootstrap filter surface, admitted as an M5 change.
  Registration-after-bootstrap-start for a snapshot-covered key
  is a typed violation, not silent, with
  `BootstrapOutcome` mapping `Ready|Degraded` → baseline-present,
  `Blocked` → no-baseline (deadline start per I7.3′), `DroppedStale|DroppedMismatch` → scope superseded (no
  OnScopeActivation fire for that handle), `Failed` → treat as `Blocked`
  plus diagnostics per spine semantics; or (b) bootstrap sections
  *are* the fetch for listed keys and the planner work completes
  on the bootstrap outcome with no second fetch — the finisher is
  the host that receives `BootstrapOutcome`, completing planner
  work with I1.2′′ evidence (as amended). **Election-(b) mechanics
  (one reading elected): the (b) work is not created as a
  claimable M7 obligation; its registration is planner plan
  state whose trigger is bootstrap entry, its evidence is the
  bootstrap epoch activation record sampled post-return per
  I7.1′′, and the host finisher records completion (or failure)
  in the plan store at `BootstrapOutcome` receipt — no claim, no
  `finish_attempt_at`, no second fetch. **More precisely: (i)
  the `BootstrapOutcome` mapping decides completion/failure —
  every outcome other than `Ready` (`Blocked|Failed|DroppedStale|
  DroppedMismatch`, and `Degraded` for the remote section) never
  completes a (b) registration on sampling alone, a `Ready`
  local baseline notwithstanding; sampling is the evidence
  record for a `Ready` outcome only. This is the sole I1.2′′
  carve-out for (b) registrations (no claim-sampled sequence, no
  `finish_attempt_at` limb), stated here as the amendment I1.2′′
  incorporates by reference; host plan-store completion recording
  is not `baseline_loaded`/`reconcile_*` reporting (I7.4′: the
  spine remains sole reporter of those, inside `bootstrap()`).
  (ii) Episode: the (b) registration owns an episode pointer
  with no works-per-episode ledger entry (no work); recovery
  reconciliation takes the plan count as authority for (b)
  attempts (M7 history count is zero by construction); a
  recorded (b) failure consumes one episode attempt (I9.3′(b),
  host-reported limb) and the planner re-drives the fetch as
  ordinary work under the same episode unless episode policy
  terminalizes; a crash before any durable outcome recording
  consumes nothing, and the next boot's `bootstrap()` re-entry
  (boot sequence, not a planner second fetch) re-fires the (b)
  trigger. **Re-driving the fetch as ordinary work under the
  same episode creates that work's works-per-episode ledger
  entry in the same plan-store transaction that reuses the
  episode pointer. Episode consumption counters are partitioned
  durably: a (b) count (host-reported (b) failures, incremented
  in the host recording transaction) and an ordinary-work plan
  count. Reconciled consumption for an episode containing a (b)
  attempt is *(b) count + max(ordinary plan count, M7 history
  over ledger works)*; the two counts are never combined by a
  single max. For ordinary-only episodes I9.1′'s `max(plan
  count, history)` applies unchanged, and the partitioned (b)
  count is zero by construction.** (iii) Waiters may attach to a (b) plan registration
  per the I6.2′ durability table (effective-class accounting is
  plan-store only until bootstrap returns); success satisfies
  attached waiters via the evidence record, failure converts
  the execution to the ordinary re-drive in (ii) for those
  waiters; an empty durable waiter set pauses/cancels the plan
  registration itself per Q8. (iv) Cancellation/deadline for (b)
  is a plan-store tombstone on the registration (no work exists
  to `cancel_work`); the host finisher checks the tombstone at
  outcome receipt and records `Cancelled`, never completion,
  for a tombstoned registration; a hung synchronous
  `bootstrap()` cannot be cancelled before it returns (charge
  holds, presentation deadline per I7.3′), and the tombstone
  takes effect at that recording. **Writer elected: no actor
  writes a (b) tombstone between `bootstrap()` entry and the
  host recording — the planner loop has not run, the boot
  sequence is synchronous, and deadline expiry in that window
  is presentation-only per I7.3′ and writes no tombstone. A (b)
  tombstone is written only by the planner cancellation entry
  point invoked on the boot sequence before `bootstrap()`
  entry (after engagement), and is checked by the host finisher
  at receipt as above. A cancellation requested while
  `bootstrap()` is in flight is not accepted in that window:
  the entry point returns typed `BootstrapInFlight` and the
  request is dispositioned by the planner loop against the
  recorded outcome (completion/failure already recorded ⇒
  cancellation is a no-op typed `AlreadyRecorded`; it never
  rewrites a recording).** Budget charge/release
  for (b): charged by the planner at engagement (validated
  against G at engagement, I3.1′), released by the host
  finisher's outcome recording at bootstrap return (success or
  failure; the planner loop reconciles on its first turn); a
  hung `bootstrap()` holds the charge (I7.3′ expiry does not
  release it). **The host recording is a single plan-store
  transaction keyed by the (b) registration id (idempotent;
  performed on the boot sequence before the planner loop's
  first turn, the only window with no concurrent planner
  writer; a second recording for the same key refused), and
  first-turn reconciliation reads the recording — it never
  re-applies a release the recording already made, and releases
  exactly once if the recording is absent.** Silent
  double-fetch and silent bootstrap-bypass are both forbidden.
  M5 `bootstrap()` itself (one load epoch over all queries + one
  whole-snapshot remote fetch) is the entry point this election
  governs — the planner does not sequence inside it.
  **Consolidation disposition:** sections not planner-registered
  at engagement are disposed exactly one way, declared at
  engagement: either they are local-baseline mechanics (local
  load epoch only, no remote fetch outside the planner), or
  their bootstrap remote fetch is declared outside Q3/G with a
  host-declared bound — silent retention is non-conforming.
  Election (b) registrations (plan state, not claimable M7
  obligations, per the mechanics above) have bootstrap entry as
  trigger, declared at engagement with their budget charge
  (inside G accounting, outside loop admission); the
  bootstrap fetch for (b) keys is the planner's fetch by this
  registration, not a retained spine decision.
- **I7.1′′ [DECIDED] Bootstrap-window claim rule.** No planner
  claim for a bootstrap-covered key may *complete*
  (evidence-satisfy) during the bootstrap window on the strength
  of an epoch swap: evidence for claims begun before
  `bootstrap()` returns is re-sampled after return (I1.2′′ as
  amended). **Election:** planner claims for covered keys wait
  for bootstrap return (the delay is priced into I7.3′ deadlines);
  alternatively claims may proceed but their completions are
  re-sampled post-return before any finish. One reading is
  chosen per deployment and stated in the endpoint declaration;
  silent satisfaction by epoch swap is forbidden either way.
- **I7.2′ [DECIDED] Shell-interactive is a planner/host presentation
  state**, not an M3 phase and not M7 work state. It is reached
  when every Critical fetch is in `Ready|Empty` (not
  refreshing, current scope stamp, per I1.2′′), or
  `Ready|Empty`-baseline with a recorded refresh error rendering
  from baseline, or its deadline (I7.3′) elapses.
  **Shell-interactive is inapplicable where no shell is declared
  (the critical set may be empty; an empty critical set reaches
  this state vacuously at engagement).** The nonexistent
  "Error-with-baseline-renderable" state is deleted: frozen M1
  failure-with-data is `Ready`+`error=Some`, never a distinct
  status.
- **I7.3′ [DECIDED] Critical deadlines are planner timers** on the
  I5.2′′ clock. **Start rule (uniform, all `BootstrapOutcome`s
  including `Blocked`/`Failed`): deadlines start at `bootstrap()`
  entry**, so a hung `fetch_remote` is inside the budget; outcomes
  known only at return (Blocked/Failed) inherit the elapsed
  interval. Expiry during bootstrap changes presentation only and
  must not cancel bootstrap's own load epochs (which are not
  planner arms); it must not call
  M3 `reconcile_*`, must not claim or finish M7 work, and must
  trigger the Q8′ cancellation path for the hung arm (whose slot
  release follows I3.1′, not the deadline). Scope drain deadlines
  (`begin_drain`) are a distinct mechanism and are named as such
  wherever both appear. A hung critical fetch can never hold the
  shell hostage *in presentation*; resource release follows Q8′.
- **I7.4′ [DECIDED] Baseline rendering** is M1 frozen behavior
  (`Ready|Empty` preserved under refresh) plus M3's snapshot
  predicate (`has_available_data`); the spine remains sole
  reporter of `baseline_loaded`/`reconcile_*`. The planner never
  clears usable data and never reports readiness events for its
  own fetches.

*Counterexample:* waiting for all critical fetches to *succeed*
re-creates the 5-minute useless app when one dependency is down;
deadline + per-section error states make degradation explicit and
bounded instead.


## Q8. Cancellation

**Invariants**

- **I8.1′ [DECIDED] Cancellation sources, tabled by mechanism:**
  waiter/section-close (planner→executor arm cancel),
  entitlement revocation (I4.3′), storage pressure (I4.4′
  pause/evict, not cancel), supersede (I6.3′), scope
  close/rotation (policy elected per scope at closure time from
  the five frozen policies, with `Detach` and `Drain` explicitly
  **not** cancellation). Scope rotation of a fetch normally uses
  `Invalidate` + validity re-stamp rules (I10.3′) or `Cancel` per
  elected policy; the zombie-attempt consequence of `Invalidate`
  (lease expiry + `expire_claims` required before cap/supersede
  unblock) is stated wherever it applies.
- **I8.2′ [DECIDED] Cancellation mechanics (amended).**
  Order is normative: (1) planner durably records the
  cancellation tombstone in the plan store **before** requesting
  arm cancellation (tombstones are I10.1′ durable contents);
  (2) executor finishes `Abandoned`; (3) the planner loop — the
  actor that observes the finish, with a declared maximum
  observation interval, same status as the I5.4′
  `promote_retry_due` duty — immediately calls `cancel_work`.
  `recover()` (M7-internal) is **not** fenced by the tombstone and
  may resurrect the work to `Eligible` under SafeRetry; therefore
  I10.2′ recovery gains step (0): after any `recover()`, before
  any `evaluate`-driven claim, the planner reconciles tombstones
  — every tombstoned work found non-terminal is `cancel_work`ed
  (or confirmed terminal) before the planner loop resumes — with
  this fallback, stated here: if the work is live-claimed in the
  window (by any claimer), `cancel_work` will refuse it; the
  planner then re-applies steps (1)–(3) (tombstone already
  durable → request arm cancellation → executor finishes
  `Abandoned` → planner loop `cancel_work`), and records the
  foreign claim as an I1.1′ violation (I5.4′). If the work already
  completed in the window, cancellation is impossible; the planner
  records the violation and disposes the data consequence per
  I6.3′/I10.3′. Delegated tombstoned works are carved out: step (0)
  applies the planner-terminal-only rule of this clause, never
  `cancel_work` on an in-flight delegated work. Step (0) does
  **not** block foreign claims — `recover()` commits resurrection
  inside M7 before any planner check can run, in-process
  disposition (I1.2′(iii)/I5.4′) included; prevention rests solely
  on the I1.1′ precondition, the window's damage is bounded only
  by the detection duties of I5.4′ and the fallback above, and
  every foreign claim in the window is recorded as an I1.1′
  violation. **At boot, step (0) is discharged immediately after
  `recover()` — before clock re-anchoring and before
  `bootstrap()` — and the planner loop's "(step (0) first)" is an
  idempotent re-check; the foreign-claim window at boot is
  thereby bounded by the boot sequence itself (re-registration →
  `recover()` → step (0)), with `bootstrap()` outside the
  window. In-process `recover()` dispositions (I1.2′(iii)) are
  followed by step (0) in the same planner turn (I5.4′).** The phrases
  "same planner transaction domain" and "recovery passes fenced
  from resurrecting it" are deleted as unimplementable claims
  across the elected two-store split. Cancellation is a
  planner-side terminal disposition plus, for non-in-flight work,
  M7 `cancel_work`. The cancellation *reason* is planner-recorded;
  M7 `WorkRecord` carries none and the spec must not claim
  otherwise. Delegated cancellation, if I1.2′(b) is elected, is
  planner-terminal only, with M7 obligation outcome
  `ResolvedFailed` explicitly noted as conflated.
- **I8.3′ [DECIDED] Cancelled ≠ failed.** No failure counted
  (I3.4′ taxonomy, I9.3′). At the M1 boundary, cancellation of an
  in-flight refresh exits via `fail_refresh_no_retry`: status and
  data return to the pre-refresh `Ready|Empty` (or `Unresolved`
  if none), `error` carries a planner-declared cancellation
  message, `can_retry=false`. "No error written" and "prior state
  restored exactly" are deleted as unimplementable under frozen
  M1. Budget/slot release follows I3.1′ (finish recording), not
  the cancel request.

*Counterexample:* writing cancellation as query Error would blank
usable baseline data on navigation — violating the frozen rule;
I8.3′ forbids it structurally.


## Q9. Failure interplay and retry ownership

**Invariants**

- **I9.1′ [DECIDED] Planner-owned durable episode budgets.**
  Retry budgets are planner-owned and durable per fetch *episode*.
  An **episode key** is defined here as (fetch identity per
  I6.1′, episode nonce minted at episode creation and recorded
  durably with the identity→episode pointer in the plan store);
  work re-registration for crash recovery reuses the episode
  (pointer unchanged, work_id may change); manual retry after
  terminalization mints a new nonce (fresh budget); re-trigger of
  a non-terminal identity never mints a nonce. Episode-attempt
  consumption is recorded in the plan/session store (I10.1′) and
  reconciled at recovery as max(plan count, M7 attempt-history
  count over the episode's works) **for ordinary-only episodes;
  for an episode containing an I7.1′(b) attempt, as (b) count +
  max(ordinary plan count, history over the ledger works) per
  I7.1′(ii), the counters being durable and disjoint (I10.1′)**,
  where the history count is
  taken over exactly the episode's works (durable works-per-episode
  ledger, I10.1′) from exactly one named surface elected here: the
  planner's direct read of the M7 store port
  (`LifecycleTx::attempts()`). Engagement hands the planner the
  **same `LifecycleStore` instance** the coordinator wraps (host
  wiring duty, stated here); the direct store-port read is
  read-only inside `transact`. The count includes only outcomes
  `Failed` and `Interrupted` (I9.3′(b)(c)); `Abandoned`
  (cancellation) and `Succeeded` never count as consumption.
  Fence-rejected attempts with no recorded outcome count only when
  planner-observed expiry/recovery records them (I9.3′(c) actor:
  planner loop, per I1.2′/I5.4′), and reconciliation runs after
  the recovery expiry pass (ordering normative in I10.2′:
  `recover()` → boot tombstone discharge (0b) → re-anchoring
  (0a) → expiry pass (1) → episode reconciliation (2) → planner
  claims) — so a crash between M7 outcome
  recording and plan increment cannot resurrect budget; the
  increment's actor is the planner loop observing the
  finish/expiry (I1.2′/I5.4′). Attempts and backoff per class are
  planner policy; M7 supplies only `retry_delay_ms` (single fixed
  delay per definition) and RetryDelay promotion — the spec must
  not call this an M7 attempt budget. Executors must finish via
  `finish_attempt_at` with the planner clock (I5.2′′); the
  `now_ms=0` convenience entry is forbidden for fetch work.
  Exhaustion terminalizes the planner episode and the M7 work
  (via the Q8′ two-step if an arm is live); the planner never
  resurrects an exhausted episode.
- **I9.2′ [DECIDED] Completion and failure recording.** Completion
  evidence per I1.2′′. The failure-recording executor chooses
  `fail_refresh` vs `fail_refresh_no_retry` by consulting planner
  episode state — suppress manual retry while planner retries
  remain, offer it only at episode exhaustion (and only where
  M1's frozen rule yields `can_retry=true`). Manual retry
  registers a *new episode* (fresh work_id and source-event key,
  I6.1′); attaching it to a terminal work is forbidden.
- **I9.3′ [DECIDED] Failure taxonomy:** (a) admission/claim
  denials — I3.4′, no budget; (b) executor-reported load/transfer
  failure — consumes one episode attempt; (c) finish-time fence
  rejections (`StaleValidity`, `StaleData`, `StaleExecutor`)
  **and planner-observed lease expiries** after execution began —
  consume one episode attempt *and* the
  bytes already reported (I3.3′), terminalizing per episode
  policy (actor: planner loop per I9.1′); finish-time fence
  rejections record no M7 outcome, while planner-observed lease
  expiries record `Interrupted` — the two limbs are distinguished
  in history counting per I9.1′; (d) cancellation — I8.3′, no
  attempt consumed. The
  never-blank rule is retained with the I4.3′ revocation
  exception.



## Q10. Durable plan state and recovery

**Invariants**

- **I10.1′ [DECIDED] Durable plan contents.** Durable in the
  plan/session store: registrations, graph edges, classes,
  triggers+TTLs, budgets/episode counters, session
  manifests+progress, and the *exact* WorkDefinition contents
  (id+version+all policy fields) per node. Durable contents
  additionally: cancellation tombstones (I8.2′), waiter sets for
  classes elected durable (I6.2′ table), episode keys/pointers
  (I9.1′), the clock-epoch identifier (I5.2′′), claim-time
  sequence samples (I1.2′′), works-per-episode and attempt-id
  ledgers (I9.1′), recorded attempt ownership generations
  (I4.3′), per-stamp (virtual time, wall time, *R_c*) records
  for electing-(i) planner-owned stamps (I5.2′′) and the last
  pre-restart virtual-clock value (I5.2′′), no-mapping
  entitlement declarations (I4.2′), latch fire-time
  handle/identity+stamp, and stamp-source family (I5.3′/I10.3′).  At boot the planner
  re-registers definitions verbatim before any
  `evaluate`/`claim`. **Boot order:** advance validity
  (I10.3′) → `begin_scope` → planner engagement and critical-set
  registration/reload from durable plan state → verbatim
  definition re-registration → `recover()` → tombstone discharge
  (step (0b), I8.2′) → clock re-anchoring (step (0a)) →
  `bootstrap()` → planner loop (step (0) re-check first; step (0)
  discharged at boot immediately after `recover()`, before
  `bootstrap()`, per I8.2′). The before-evaluate/claim duty
  is in addition to, not instead of, registration-before-bootstrap; a version mismatch follows the definition's
  declared `version_mismatch` policy explicitly, never silent
  migration of a live plan. Fetch work declares
  `DurableObligation` (or `Persisted` with a stated
  re-declaration step); `Ephemeral` is forbidden for
  planner-registered fetches.
- **I10.2′ [DECIDED] Cross-store reconciliation (elected).**
  Session-store-authoritative protocol: the session store is
  authoritative for bytes/progress; M7 is authoritative for the
  obligation. **"step (0)" in I8.2′/I5.4′/I10.1′ ≡ step (0b) here.**
  Recovery steps: **numbering is not execution order at boot.
  Normative boot execution order is: `recover()` → (0b)
  tombstone discharge → (0a) clock re-anchoring → (1) expiry
  pass → (2) episode reconciliation → (3) session state → (4)
  counters; (0a) is an engagement/boot step only (in-process
  recovery runs (0b) in the same turn per I8.2′ with no (0a)).
  Planner claims occur only after (0b)–(2).** Steps: **(0a)
  clock-epoch re-anchoring/restart per I5.2′′ (before any
  `promote_retry_due`/`expire_claims` call; `recover()` itself
  takes no clock and precedes this step at boot per I10.1′);
  (0b) tombstone reconciliation (I8.2′ as amended; at boot
  discharged immediately after `recover()`, before (0a) and
  before `bootstrap()` — it needs no clock — and re-checked at
  the planner loop); (1) recovery expiry pass; (2) episode
  reconciliation (I9.1′); (3) reconcile session state (complete
  sessions whose M7 finish was lost are re-driven to
  evidence-finish idempotently — fetch definitions declare
  `UncertainOutcomePolicy::SafeRetry` with idempotent executor
  re-drive discovering `Complete` without re-transferring
  verified chunks; the `WaitForEvidence` park is explicitly
  avoided for fetch work); (4) byte-bucket and episode attempt
  counters durable (not reset on restart); only volatile rate
  estimates reset.** Planner claims (`evaluate`-driven or
  otherwise) occur only after (0b)–(2). Single-domain election
  (session records inside the lifecycle store domain) is **not**
  taken — it requires an M7 port extension this specification
  does not claim.
- **I10.3′ [DECIDED] Scope fencing bridge.** Scope fencing bridge, as host/planner obligations with
  performable ordering: on every M5 **switch**, the host advances
  the **outgoing** scope's M7 validity generation (the namespace
  of the handle held before the call) **before calling**
  `begin_scope`; on **clear**, the host advances the validity
  generation of **every namespace with planner-registered fetch
  works** before calling `clear_scope` (clear has no single
  namespace to key on; advancing after return is too late and is
  forbidden as the stated mechanism). Adoption is excluded — it
  returns the same M5 durable generation and must not advance M7
  validity. Incoming-scope works register only after
  `begin_scope` returns the new handle. Every fetch work is
  registered with `validity_scope = Some(...)` bound to its M5
  handle's namespace **(handle-presented), or to its I5.3′
  declared scope-identity string with the declared stamp source
  substituted for M5 handle currency at
  registration/claim/chunk/finish (handle-less) — one binding
  rule per presentation kind, stated here; a `None` validity
  scope remains forbidden** (a `None` validity scope makes the
  bridge vacuous and is forbidden for planner-registered
  fetches).
  **Mapping source of truth (elected):** static host configuration
  — the identity mapping (`validity_scope` string == M5 namespace),
  identical at registration and at advance, planner-validated at
  registration. **Advance-time derivation:** at advance
  time the advancing actor derives the scope set from durable
  plan state (the registered `validity_scope`s of live planner
  fetch works — **including handle-less scope-identity strings**
  — **reader elected here: the planner performs the advance as
  an engagement duty, deriving liveness from the handed
  `LifecycleStore` read (I9.1′)**); a registered scope that does
  not equal its M5 namespace **(handle-presented)**, or a
  namespace with
  registered works missing from the advance set, is a **typed
  refusal returned by the switch/clear orchestration entry that
  interposes before `begin_scope`/`clear_scope` (error kind
  declared in the endpoint declaration)**, never a silent advance
  of an unregistered string (frozen `advance_validity_generation`
  succeeds on any string).
  **For handle-less scopes there is no `begin_scope`/`clear_scope`
  pair: the planner advances a handle-less `validity_scope`
  when the host declares that scope-identity retired or
  replaced (new identity+stamp presented per I5.3′), before the
  new identity fires and before any claim under it; the typed
  refusal for a failed handle-less advance is returned by the
  activation-presentation entry (planner latch evaluation)
  before the new identity is accepted. **Presentation streams
  are single-active: presenting a new handle-less identity+stamp
  in a stream (same declared stamp-source family) is the
  replacement declaration for that stream's predecessor, whose
  validity the planner advances before the new identity fires;
  identities in distinct streams are independent and no advance
  crosses streams. **The stamp-source family is declared at
  registration together with the stamp source (I5.3′) and is
  durable registration contents (I10.1′); a scope-identity
  string belongs to exactly one family (stream): a registration
  presenting a scope-identity string already registered under a
  different family is refused typed, because the handle-less
  `validity_scope` is that string in frozen M7 and an advance
  keyed by it cannot be stream-independent. **The same
  uniqueness covers the whole frozen `validity_scope` key space
  across presentation kinds: a handle-less scope-identity string
  equals no M5 namespace bound as a handle-presented
  `validity_scope` in durable plan state, and a handle-presented
  registration whose namespace equals an already-registered
  handle-less scope-identity string is refused typed at
  registration (the I5.3′ registration surface), because both
  bindings write the same frozen generation key and a switch
  advance keyed by that namespace cannot be independent of the
  handle-less stream; the switch orchestration entry likewise
  typed-refuses advancing the outgoing namespace when its
  string equals a live handle-less scope-identity string (the
  I10.3′ derivation-refusal surface), so a namespace begun after
  the handle-less registration cannot fence that stream
  silently at switch-away.** Concurrent live
  identities within one stream are not supported. If the advance or its derivation fails,
  the typed refusal is returned before the new identity is
  accepted, the predecessor remains the current presentation
  with its validity unadvanced and its works continuing, and
  the latch is not consumed (no durable latch write on
  refusal).**
  Advancing while arms are live creates unfinishable attempts;
  their expiry/disposition follows I1.2′'s planner-loop duty.
  The planner checks M5 handle currency (namespace + M5 durable
  generation + owner_epoch) at registration, claim, each chunk
  commit, and finish **(handle-presented registrations); for
  handle-less registrations it checks declared stamp-source
  currency in substitution, at the same points**; plan state
  for fenced handles is purged/retired per
  elected policy using `restamp_validity` only where
  re-establishment is declared (adoption's stamped durable-generation-lag
  reset is handled by I1.2′′ evidence re-sampling, not by validity
  advance). Two live planner
  instances over one store are forbidden unless the session
  store carries an owner epoch fenced like M5's owner_epoch (zombie
  chunk commits rejected by I4.3′ fencing).

*Counterexample:* in-memory-only plans lose bulk resume points and
re-fire critical fetches on every restart (the stampede,
recreated by crash loops) — durability split excludes it.


## 11. Consolidated unresolved decisions

| # | Decision | Seed position |
|---|---|---|
| U1 | Planner placement: M8 module above M7 vs M7 extension | **[DECIDED]** M8 module above M7 (I1.1′–I1.3′): planner-owned graph, dependency-free M7 work, ordinary arms default; delegation only if elected per fetch kind |
| U2 | Budget numbers & metering thresholds | Host-declared per deployment; framework fixes only shape (I3.1′–I3.4′) |
| U3 | Bulk chunk size / manifest format / integrity algorithm | Implementation design; spec fixes atomicity+verification invariants only |
| U4 | Critical-path deadline defaults | App-declared per fetch/set (I7.3′) |
| U5 | Eviction policy details (LRU vs priority-based) | Declared per deployment (I4.4′); framework fixes the delete-time veto rule |
| U6 | Freshness-requirement vocabulary for coalescing identity | Seed: declared freshness class per registration (I6.1′); supersede mechanics in I6.3′ |
| U7 | Whether planner drives M1 loads directly or only via host executor | **[DECIDED]** host executor only (I1.1′/I1.2′); planner signals via M7 claim + executor contract |
| U8 | Cross-store election: single-domain vs session-authoritative reconciliation | **[DECIDED]** session-store-authoritative protocol (I10.2′); single-domain would require an M7 port extension and is not claimed |
| U9 | M6 entitlement-observation surface (client view vs host polling obligation) | **[UNRESOLVED]** — blocks `OnEntitlementGain/Loss` triggers, the I4.2′ session predicate (including session creation, the I4.2′ no-mapping vacuous-true exception excepted), I4.3′ detection bound, I8.1′ revocation source, and Q5 admission revalidation (I5.1′); all other triggers unaffected |

## 12. Phase exit criteria

Ready for adversarial review when reviewers accept or amend: the
planner/lifecycle split (Q1), class ordering + floors (Q2/Q3), bulk
session ownership (Q4), trigger TTLs (Q5), coalescing identity
(Q6), critical-path deadlines (Q7), cancellation semantics (Q8),
and the durability split (Q10). Review attacks with
concurrency/crash/contention scenarios before any API or code work.
Frozen M1/M3/M4/M5/M6/M7 contracts are not reopened by any outcome.
