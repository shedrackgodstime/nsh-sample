# Module 7 — Client Lifecycle Contract

**Status: design draft rev. 5. Not frozen; pending review.**
Rev. 5 (verification invariants): no-override rule for delegated
recovery (§4), terminal attempt-outcome immutability (§7.2),
transfer-record serialization authority (§6.1), concurrent-pass
single-winner rule (§12.2), and matching conformance scenarios
(§17). No new machinery.
Rev. 4 (final clarifications): delegation of dispatch/recovery
to owning modules (§4, §10, §12), attempt state/outcome axes
(§7.2), durable source-event registration (§3), transfer handoff
protocol (§6.1), tier-consistent fencing scenarios (§17), and
reference/scheduling-correlation fixes (§9–§10, §12.2).
Rev. 2 incorporates the independent challenge review: four
subjects (runtime, scope, work, attempt), corrected
eligibility/scheduling separation, explicit durability
guarantees, reconciliation inputs and conditional liveness, the
user-facing error boundary, a non-bypassable coordinator
ownership boundary, tightened M1–M6 boundaries, and tiered
conformance (core / optional / advanced capabilities).

Companions: [`composition-contract.md`](composition-contract.md)
(Module 5, local composition — frozen), and
[`client-server-truth-contract.md`](client-server-truth-contract.md)
(Module 6, client↔server truth — design draft). Module 7 defines
**when** declared work becomes eligible, scheduled, dispatched,
recovered, and resolved — for any application, on any host,
with any subset of optional capabilities. It prescribes no
application's lifecycle: login, accounts, bootstrap fetches, and
synchronization are application events/capabilities, never
assumptions (a fully local application with a single implicit
context and no remote work satisfies this contract trivially).

**Non-goals:** this module does not replace Query (M1), Command
(M2), Readiness (M3), Delivery (M4), or Composition (M5); does
not redefine M6 truth semantics; does not implement platform
schedulers; does not define business workflows; does not
guarantee execution at any exact time; does not require durable
workflows or background execution.

## 1. Principles

1. **One coordinator, one ownership boundary** (§4): once work
   is declared lifecycle-managed, exactly one coordinator owns
   its identity, state transitions, eligibility, attempts,
   completion evidence, and recovery. Handlers perform work;
   hosts provide opportunities; neither redefines logical state.
2. **Four subjects, four lifecycles** (§3): runtime, scope,
   work, attempt. A failed attempt is not failed work.
3. **Eligibility ≠ scheduling ≠ dispatch ≠ execution** (§9–§10).
4. **Durability is explicit and may be absent** (§8): no
   restart guarantee unless the obligation is durably recorded.
5. **Reconciliation precedes unsafe repetition** (§12): uncertain
   external outcomes are resolved or safely idempotent before
   re-execution; a checkpoint is not proof of external effect.
6. **Current validity matters** (§6): scope/dependency validity
   is rechecked at commit of results, not only at declaration.
7. **Host capabilities are conditional** (§14): the contract
   promises only what the host reports it can provide.
8. **Repeated execution is expected**: duplicate triggers,
   interrupted attempts, and repeated reconciliation passes are
   normal inputs, accounted by identity/versioning (§12.2).
9. **Committed effects are not implicitly reversible**:
   cancellation never undoes already-committed effects (§11).
10. **Error boundary is normative** (§13): internal operational
    failure must never masquerade as failure of a user's
    locally-committed action.
11. **Policy is external**: the coordinator applies declared
    policy; it invents no business semantics.

## 2. What this contract is not

It is not a task scheduler framework, a workflow engine, or a
prescribed application startup sequence. The six work profiles
inherited from earlier drafts (initialization, bootstrap,
demand fetch, synchronization, refresh, maintenance) are
**examples/profiles an application may instantiate**, not a
universal taxonomy: applications define their own work types
under identical lifecycle semantics (§7.4). Advanced
workflow/durable-execution machinery is an optional capability
tier (§16), never a baseline conformance requirement.

## 3. Subjects and identities

| Subject | Represents | Lifecycle owner |
|---|---|---|
| **Runtime** | One running application environment/process | Host creates/destroys; coordinator tracks state (§5) |
| **Scope** | A logical execution/validity context | Coordinator (§6) |
| **Work** | A logical obligation (unit of intent) | Coordinator (§7) |
| **Attempt** | One effort to fulfil a work item | Coordinator, claimed by an executor (§7.2, §11) |

Distinct identities (conflating any two is a defect):
work identity (logical obligation), attempt identity (one
effort), **source-event identity** (the external fact/event that
caused an obligation to be registered — e.g. one incoming
message), trigger identity (one prompt to evaluate lifecycle
state), scope identity (logical context), scope instance /
generation (one activation's validity epoch, §6.2), ownership
generation (current authority to commit attempt results, §11).

A trigger never automatically creates work — it prompts
evaluation. But a *newly observed source event* MAY register
new work: repeated delivery of the same source event (same
source-event identity) must not duplicate the obligation,
while different source events create different obligations
even when they arrive through the same trigger mechanism.
Convergence (§12.2) rests on stable work + source-event
identity, not on trigger deduplication.

**Registration durability (normative):** source-event identity
is scoped to an identifiable source (source namespace/stream +
source-event id — unscoped ids from different sources may
collide freely and must never be merged). Registration of a
source event and its obligation — including the deduplication
record — MUST be atomic, or recoverably equivalent (e.g.
insert-if-absent on a durable uniqueness key scoped as above,
in the same transaction wherever the store allows): crash
between observation and registration must, on redelivery,
either return the already-registered obligation or register
it exactly once — never two obligations for one source event,
never a lost one. Re-observation returns the existing work
identity. Distinct source events remain distinct unless the
work definition explicitly declares an equivalence policy
(§10) — payload similarity is never equivalence.

Relationships, kept distinct and each optional:

- **Execution scope** — context under which an attempt runs.
- **Obligation owner** — identified by a stable identity (a
  logical scope identity, or the durable store's own identity
  where no context qualifies) plus an ownership generation;
  responsible for preserving the obligation until resolution.
  This is what "survives context teardown" means mechanically:
  the *obligation owner*, not the initiating screen/scope,
  holds it. Ownership moves only by §6.1 transfer semantics.
- **Validity scope** — context whose current generation decides
  whether a result may still be published/committed.

A durable obligation outliving its initiating context is normal:
execution scope ends, obligation owner persists it, validity
scope may be re-established (new generation) under §6.2 rules.

Scope hierarchy: logical identity, generation, and closure
semantics are defined now (§6); parent–child propagation is a
**future extension, excluded from baseline conformance** (§16). Baseline
scopes are flat, matching Module 5's namespace+generation.

## 4. The coordinator ownership boundary (non-bypassable)

Once an application declares an obligation lifecycle-managed,
the lifecycle coordinator **exclusively owns**:

- work registration and work identity assignment;
- work-state transitions and waiting reasons;
- eligibility evaluation (§9);
- attempt creation, claim/ownership, and attempt outcomes;
- completion-evidence requirements per work definition (§7.4);
- recovery/reconciliation decisions (§12);
- scheduling requests and dispatch coordination (§10).

Application handlers perform the work itself. Host adapters
report execution opportunities and capabilities. **Neither may
independently redefine logical work state, mint attempt
outcomes, or bypass eligibility** — a background task invoked
directly, scheduled independently, or retried by hand is not
lifecycle-managed work and must not claim to be. Two
applications both "implementing Module 7" therefore cannot
diverge in lifecycle behaviour for declared work.

**Delegation rule (normative, §15):** a lifecycle-managed
obligation MAY delegate its domain-specific execution lifecycle
to an owning module. Module 7 coordinates the obligation —
eligibility, scheduling intent, dispatch coordination, recovery
decisions at the obligation level — but does not take ownership
of state transitions the owning module already governs. For
delivery obligations concretely: M7 decides whether delivery
work should be considered and when another opportunity is
requested (subject to M4 policy); M4 owns delivery operation
identity/state, claim and fencing, retry budget, and
terminal/user-actionable outcomes; M6 owns acceptance evidence.
M7's "attempt creation/ownership" above therefore means: for
*coordinator-created* attempts M7 owns claim/outcome recording;
for *delegated* attempts the owning module's attempt lifecycle
is authoritative and M7 consumes its outcomes as evidence. The
§4 list and §15 are consistent under exactly this reading.
Delegation extends to dispatch and recovery: for delegated
work the owning module decides whether its operation can be
claimed/executed and reports resulting state/evidence; M7
requests the opportunity and updates its obligation-level
understanding without creating a competing attempt. Recovery
follows the same split — M7's recovery (§12) discovers and
classifies the obligation, the owning module recovers its
internal attempt state; exactly one recovery authority per
obligation at a time (declared in its definition: coordinator-
recovered or module-recovered), so neither module can
independently dispatch or recover the same logical delivery.

**No-override rule (normative):** the work definition MUST
identify the recovery authority explicitly — including which
module owns each recovery transition type (discover, classify,
resume/retry, resolve-terminal, intervene) for that obligation.
Where recovery is delegated (e.g. delivery-shaped work), M7
MUST NOT override the owning module's authoritative recovery
decision: an M4 terminal/user-actionable outcome, claim state,
or retry-budget exhaustion binds the obligation-level view, and
M7 records it as evidence rather than re-deriving a contrary
decision. Symmetrically, the owning module does not thereby
gain authority over M7-owned transitions (eligibility,
scheduling status, supersession). A recovery decision that
contradicts the declared authority for its transition type is a
conformance failure, however reasonable it looks locally.

Boundary of the boundary: ordinary synchronous operations that
an application does not declare as lifecycle-managed obligations
remain ordinary operations. The coordinator governs declared
obligations; it does not swallow the application.

## 5. Runtime lifecycle

States: `Created → Running ⇄ Suspended → Stopping → Terminated`
(conceptual; exact public names deferred, §18). Rules:

- Runtime termination does not erase durable obligations.
- Suspension does not fail work (§7): in-flight attempts become
  `Interrupted` (ownership suspended, outcome unknown) unless
  the host guarantees continuation, in which case they may keep
  running; either way the *work* remains unresolved and resumes
  via reconciliation (§12), never by assuming the attempt's
  external effect did or did not happen.
- Startup does not imply any capability is ready (§15).
- Runtime availability does not imply background execution is
  permitted (§14).

## 6. Execution scopes

### 6.1 Lifecycle and closure

States: `Created → Active → Closing → Closed`. Closure policy
is declared per work definition, optionally overridden per work
item. Policies and their executable semantics:

- **Cancel** — request cancellation of associated attempts
  (§11 semantics; cancellation requested ≠ terminated).
- **Drain** — admit no new attempts; existing attempts finish.
  A definition SHOULD declare a drain deadline; on expiry the
  declared fallback applies (cancel, suspend, or detach), so
  `Closing` is bounded by policy rather than indefinite. Without
  a deadline, prolonged `Closing` must be observable/diagnosable.
- **Detach** — the execution-scope relationship ends; the work
  continues under its obligation owner. Detach does not change
  the validity scope unless separately declared: results still
  require a currently-valid validity generation (§6.2).
- **Transfer** — obligation ownership moves to a named successor
  scope/store identity by handoff protocol, designed for
  successors on different durable stores (no distributed
  transaction assumed): (1) *Prepare* — successor durably
  records pending-acceptance for the obligation (recorded,
  not yet authoritative); (2) *Accept* — successor durably
  acknowledges acceptance; (3) *Linearize* — a durable,
  generation-checked transition record commits the handoff:
  this commit is the single linearization point; ownership
  generation increments with it. Before linearization the
  transferor is authoritative; after it, the successor is.
  Recovery after interruption at any point determines the
  authoritative owner from the transition record alone — never
  both, never neither (the transferor retains a forwarding
  pointer until the successor confirms post-linearization
  ownership, then may release it). If the successor cannot
  accept, ownership stays with the transferor (scope remains
  `Closing`) or the obligation enters `Requires Intervention`
  per declaration. The transition record itself has a
  designated serialization authority named in the definition
  (a single durable record/store both parties serialize
  through — typically the transferor's obligation record or a
  shared ownership ledger; never each store deciding locally):
  concurrent handoffs serialize by generation-checked
  compare-and-swap on that record, so exactly one linearization
  can commit. Forwarding pointers are routing hints only and
  confer no ownership.
- **Invalidate** — prevents *publication/commit of results*
  under the obsolete validity generation AND prevents starting
  new attempts under it. (It does not rewrite effects already
  committed while valid.)

Invariants: an obligation has at most one authoritative owner
at a time; closure never silently discards a durable
obligation; a scope MUST NOT reach `Closed` while its declared
policy still requires unresolved scope-owned work to remain
attached — detached or successfully transferred obligations do
not block closure. Closure never automatically implies work
cancellation, completion, or invalidity beyond the policy.

### 6.2 Identity and generations

Logical scope identity ≠ instance/generation. Reopening a
logical scope yields a new generation; results produced under
an obsolete generation are validity-checked before publication
and rejected if their validity scope has moved on (the M5
scoped-publication mechanism is the local instance of this rule
where it applies). A new runtime adopting a logical context
continues its identity with a fresh instance/generation — it
does not pretend to be the original process, and stale results
from the old instance do not become valid by adoption alone.

### 6.3 Readiness boundary

Module 7 does **not** own a readiness state machine. It
*consumes* M3 readiness (aggregate phase/availability) and M1
query states as eligibility inputs (§9, §15). Capability
readiness is a derived eligibility view over those existing
states, never a competing readiness authority.

## 7. Work model

### 7.1 Work lifecycle

States: `Registered → Waiting → Eligible → In Progress →
Resolved | Requires Intervention`. `In Progress` is a *derived
logical condition* — at least one attempt is non-terminal
(Claimed, Running, Cancellation Requested, or Cancellation
Acknowledged, §7.2) —
not a separate execution state the coordinator drives by hand;
when the last active attempt ends without resolution, work
returns to `Waiting`/`Eligible` per supervision (§7.5). `In Progress` is a *derived
logical condition* — at least one attempt is Claimed/Running —
not a separate execution state the coordinator drives by hand;
when the last active attempt ends without resolution, work
returns to `Waiting`/`Eligible` per supervision (§7.5). Waiting *reasons* are
recorded separately from state (dependency, network,
capability, capacity, authorization, retry-delay, external-
outcome-uncertainty, scheduling constraint). Terminal outcomes
under `Resolved`: Completed, Failed, Cancelled, Superseded.
**Retry is a policy, not a state**: a retryable attempt failure
leaves work `Waiting` (reason: retry-delay / external-outcome)
or returns it toward `Eligible` per policy — the obligation is
unresolved until evidence (§7.4) resolves it.

### 7.2 Attempt lifecycle

`Created → Claimed → Running → Cancellation Requested →
Cancellation Acknowledged → Terminated`, with terminal attempt
outcomes Succeeded / Failed / Interrupted / Abandoned reachable
from Running or Acknowledged; termination records exactly
one outcome, and an attempt may terminate *successfully even
after cancellation was requested* (work completed before
cleanup mattered; operation semantics decide). Acknowledgement means the
executor received the request and is cleaning up — it is NOT
termination; an attempt may also terminate without
acknowledging (e.g. executor killed). The attempt owns the
execution outcome; the work owns the obligation outcome; an
attempt's termination (any kind) never by itself resolves work.
**Immutability invariant:** every terminated attempt has
exactly one terminal outcome, recorded once and immutable —
no recovery pass, reconciliation, or later attempt may rewrite
it (a corrected understanding is a new attempt or an
obligation-level transition under supervision, never an edit
to history). Supervision (§7.5) maps attempt outcomes to
work transitions.

### 7.3 Work-definition versioning

Persisted work records the definition version it was created
under. On recovery/upgrade the coordinator MUST establish
compatibility before interpreting it, per the definition's
declared policy: continue-compatible, migrate, transform,
supersede, or require-intervention. Silent reinterpretation
under an incompatible newer definition is forbidden.

### 7.4 Work definitions declare

Identity/type, definition version, payload or durable payload
reference, durability guarantee (§8), scope relationships
(execution/obligation/validity, any may be absent), dependencies
(§9), required capabilities and constraints (§10), retry policy,
cancellation policy, equivalence/coalescing policy (§10),
supervision policy (§7.5), recovery strategy (§12), completion
evidence requirements, retention requirements.

Standard profiles (initialization, bootstrap, demand fetch,
synchronization, refresh, maintenance) are reusable example
instantiations of §7.4 — applications define their own types
under the same semantics (document loading, autosave, indexing,
attachment upload, etc. need no new lifecycle rules).

### 7.5 Supervision

Per work class, supervision declares how attempt outcomes
affect the obligation, for failure AND success:
attempt-failed → work stays waiting (retry policy), work fails
terminally, or intervention required; attempt-interrupted →
ownership reconciliation (§11, §12); attempt-succeeded →
resolves the work **only when the definition's completion
evidence is met** (§7.4) — evidence semantics are owned by the
executing module/executor (M4/M6 for delivery-shaped work, the
handler otherwise); M7 declarations *reference* those
requirements, they do not redefine them. Supervision governs
attempt→work effects; it is not a separate retry state machine.

## 8. Durability guarantees

Guarantees are explicit per work definition (not mandatory
runtime types; a definition declares one level):

| Level | Guarantee |
|---|---|
| Ephemeral | No survival guarantee past its execution context |
| Recoverable | Can be reconstructed/rediscovered after interruption (re-derivable from durable facts) |
| Persisted | Relevant state stored durably (may still need re-declaration to resume) |
| Durable obligation | Survives runtime and context teardown until resolved under its own semantics; held by its obligation owner (§3) |
| Durable workflow | Progress/history persisted sufficiently to continue a multi-step process (advanced tier, §16) |

A durable obligation MUST have: stable identity, persistence
before any durable-execution promise, discoverability until its
resolution policy is satisfied, explicit recovery strategy,
incompatible-version handling (§7.3), completion + retention
requirements. The system must never promise durable execution
from an in-memory queue or a scheduling request alone. A
persisted cache refresh is *persisted* work; a committed
outgoing mutation is a *durable obligation* — the levels are
not interchangeable.

## 9. Dependencies and eligibility

Triggers, dependencies, conditions, capabilities, and
scheduling constraints are separate concepts (§10).

**Eligibility (corrected definition):** work is *eligible* when
all correctness prerequisites in its definition hold:
dependencies satisfied (§9.1–9.4), correctness constraints met
(valid scope instance/generation, authorization, required data
revision validity), and the work is registered under a
definition that is still current/compatible. **Host execution
opportunity is not an eligibility input**: eligible work may
wait indefinitely for scheduling without becoming ineligible.
Required *capabilities* (e.g. connectivity) are prerequisites
only when the definition declares them correctness constraints —
absence of a wakeup alone never invalidates eligibility.

### 9.1 Dependency categories

Execution (prior work's outcome), resource (executor/device
capability), data (a revision/state), capability (a service
ability), condition (a logical fact). A dependency describes
the required outcome/condition, not merely another work item.
Boundary with §10 constraints: a *dependency* is a correctness
prerequisite evaluated for eligibility (§9); an *execution
constraint* is a dispatch-time condition (capability present to
run *now*). If a capability must hold for correctness it is
declared as a dependency; if it merely gates when dispatch may
occur it is an execution constraint. Definitions must classify
each requirement in exactly one place.

### 9.2 Dependency evaluation outcomes

`Satisfied | Pending | Unsatisfied | Failed | Invalidated |
Not Applicable | Unknown`. Evaluation is re-done at eligibility
time and, for continuous-validity data (§9.4), at result commit.

### 9.3 Cardinality and failure policies

Cardinality: ALL / ANY / threshold. Failure policies per
dependency: Block, Propagate-failure, Fallback, Continue-
degraded, Require-intervention, Ignore. Optional dependencies
never block unrelated work; unselected conditional paths are
explicitly `Not Applicable`, never silently `Pending`. A
conditional path is *selected* when its governing condition —
declared in the definition (a fact, a branch outcome, a prior
dependency's result) — evaluates true at eligibility
evaluation; selection is recorded with the evaluation (definition
version + input snapshot, §12.1) and re-evaluated if the
governing condition's recorded outcome changes. Unselected ⇒
`Not Applicable` for that evaluation, deterministically.

### 9.4 Data dependency validity

Modes: **Snapshot** (use the captured revision as input; newer
revisions do not silently change the input), **Latest** (resolve
latest valid revision when execution begins — *per attempt*:
each new attempt re-resolves, unless the definition declares
pinned-resolution, in which case the first resolved revision is
retained across retries until the work resolves or is
superseded), **Continuous**
(the required validity condition must still hold when results
are committed). These are distinct: Snapshot does NOT imply the
captured revision must still be current — optimistic-concurrency
"must still be current" is a separate *commit precondition*
declared alongside the mode, not part of Snapshot. Invalidation effects per
declaration: prevent, delay, invalidate result, restart work,
or ignore. Finite dependency cycles are declaration errors;
continuous reconciliation is modelled as recurring work, not
forced into the DAG.

## 10. Scheduling and dispatch

Three independent decisions: eligibility (§9) → scheduling
intent → dispatch. Scheduling status is an **orthogonal
dimension**, not work state: `Not Requested | Requested |
Accepted | Rejected | Unknown | Expired`, tracked per work item
(conceptually; implementations need not persist every value).
`Requested` = registration sent to a scheduler; `Accepted` =
scheduler acknowledged the registration — distinct from an
execution opportunity having arrived, which triggers dispatch
evaluation (`Dispatched` = executor assigned, i.e. an attempt
is Claimed; `Running` = attempt begun, §7.2). Every scheduling
request carries a request identity correlated to (work identity,
request generation); scheduler callbacks are matched by that
identity — delayed/duplicate callbacks for superseded requests
are ignored by generation check, never applied to current work.
For delegated work (§4) dispatch itself is owned by the module:
M7 requests the opportunity, the module decides claimability,
executes, and reports state/evidence; M7's `Dispatched`
understanding updates from that report and M7 creates no
competing attempt. Invariant:
scheduling status cannot determine whether an obligation
exists, whether it is resolved, or whether its correctness
prerequisites hold. A failed/lost/rejected scheduling request
changes scheduling status only — eligible work stays eligible,
never becomes failed work; multiple outstanding requests for
one work item are coalesced by the coordinator (§10
equivalence), and opportunity arrival does not manufacture
eligibility.

- **Scheduling models** express intent only: immediate, deferred,
  periodic, event-driven, condition-driven, deadline-sensitive,
  opportunistic. A request guarantees nothing about execution.
- **Timing:** earliest time, preferred window, deadline are
  distinct; an exact-time requirement is valid only where the
  host contractually provides it (§14).
- **Constraints:** correctness (mandatory, §9), execution
  (required capabilities), optimization preferences (charging,
  unmetered network — relaxable per policy).
- **Priority/fairness:** priority, deadline/urgency, fairness,
  resource cost, scope/global/per-resource concurrency limits,
  mutual exclusion; starvation must be accounted (aging or
  reserved capacity) where priority inversion is possible.
- **Equivalence:** work definitions declare duplicate handling —
  Independent, Coalesce, Supersede, Serialize, Join-existing.
  Equivalence is semantic (same obligation), never payload
  similarity.
- **Periodic work** declares missed-occurrence handling: skip,
  run-once-when-possible, catch-up-all, coalesce, or reconcile.
- **Host scheduler is an adapter, not an authority**: lifecycle
  determines intent; durable work remains recoverable when a
  scheduling notification is lost (reconciliation, §12).

## 11. Ownership, concurrency, cancellation

- **Claiming:** attempts are claimed by executors via a
  mechanism appropriate to the environment (in-process mutex,
  atomic DB claim, cross-process/distributed lease). The
  contract requires coordination *commensurate with where
  executors actually run* and forbids requiring distributed
  coordination for single-process applications.
- **Fencing:** where stale executors could commit, ownership
  carries a monotonic generation (ownership generation, §3);
  obsolete generations cannot publish authoritative results.
  Lease expiry permits re-claim; it does not prove the prior
  executor stopped. **Tiers (§16):** core conformance requires
  the *semantic guarantee* — ownership claims prevent
  conflicting authoritative commits within the execution
  environment covered, and where ownership can be replaced
  while an old executor remains active (in-process or
  cross-process), stale-result rejection at commit is mandatory;
  advanced tier covers distributed lease coordination and
  cross-node fencing mechanisms. The contract defines the
  guarantee, not the locking/lease implementation. **Tiers (§16):** core conformance requires
  the *semantic guarantee* — ownership claims prevent
  conflicting authoritative commits within the execution
  environment covered, and where ownership can be replaced
  while an old executor remains active (in-process or
  cross-process), stale-result rejection at commit is mandatory;
  advanced tier covers distributed lease coordination and
  cross-node fencing mechanisms. The contract defines the
  guarantee, not the locking/lease implementation.
- **Cancellation** has three distinct events: requested,
  acknowledged, terminated. Requested ≠ terminated. Semantics
  per definition: screen fetches may cancel freely; durable
  delivery obligations pause/defer rather than delete (§8,
  M4 semantics govern what "pause" means for delivery);
  external transactions reconcile or compensate; committed
  local effects are never implicitly rolled back.

## 12. Recovery and reconciliation

Recovery ≠ retry. **Recovery** restores the ability to continue;
**reconciliation** compares recorded expectations with current
reality to determine corrective action; **retry** is another
attempt; **replay** reconstructs progress from history.

### 12.1 Reconciliation inputs and determinism

Inputs and their responsibilities (not a hierarchy — definitions
interpret, they do not outrank recorded reality):

| Input | Responsibility |
|---|---|
| Work definitions (versioned, §7.3) | Interpretation and policy: what work means, its dependencies, evidence requirements |
| Persisted obligations | Registered intent and recorded progress: what exists and what state it is in |
| External evidence | Effects outside the coordinator (M6 outcomes, executor receipts, status-query answers) |
| Current scope/dependency state | Present validity and prerequisites (dynamic observations) |

Determinism invariant (scoped): given the same *captured input
snapshot* — same definitions and policy versions, same persisted
obligations, same external evidence, same scope/dependency
observations — reconciliation MUST derive the same logical
decisions. Dynamic evaluation is legitimate: a new authoritative
observation (connectivity, authorization, data revision) may
change subsequent decisions; that is convergence updating, not
nondeterminism. A definition change between passes is a
supersession event with its own identity/version (§12.2), never
a silent reinterpretation.

### 12.2 Convergence (beyond idempotence)

Idempotent passes can still oscillate (schedule → supersede →
stale event reintroduces → …). Convergence requires: stable
work/source-event identity across passes (§3 — triggers never
mint work, duplicate source events never duplicate obligations),
definition versioning (§7.3), monotonic supersession backed by
a *durable mechanism* — a per-obligation declaration generation
persisted in the obligation record and incremented
transactionally on every supersession, so an older generation
cannot be reinstated by any later pass or trigger — and fencing
(§11). Repeated evaluation against stable inputs stops
oscillating because superseded generations are unrepresentable
as current, not merely discouraged. Declaration generation
(supersession ordering for one obligation) is distinct from
scope generation (validity epoch of a scope, §6.2) and from
ownership generation (claim authority for attempts, §11);
none substitutes for another. Delayed/duplicate triggers
are absorbed by identity, not by counting events. Concurrent
passes over identical captured inputs derive identical
decisions (§12.1); where two passes race to *apply* a
transition, the generation-checked durable transition
(declaration/ownership generation, §6.1/§11) admits exactly
one winner — the loser re-derives from the winner's recorded
state on its next pass. Conflicting authoritative transitions
from identical inputs are thereby unrepresentable, not merely
discouraged.

### 12.3 Liveness (conditional, honestly stated)

Guaranteed: durable obligations remain discoverable; recovery
occurs at the next reconciliation opportunity. NOT guaranteed:
eventual execution without any future runtime opportunity.
Host scheduling and periodic passes improve liveness; they are
opportunities, not promises (§10, §14).

### 12.4 Recovery procedure

On any recovery trigger (startup, scope activation,
connectivity/capability change, scheduler callback, ownership
expiry, dependency change, explicit request, periodic pass —
recovery must not depend on receiving every trigger): discover
outstanding obligations → validate identity + definition
version → validate scope/obligation ownership → reconcile
interrupted attempts and ownership → resolve uncertain external
outcomes (status query by stable identity, retry with same
idempotency key, compare external vs intended state,
compensate, or require intervention — never blind-retry an
uncertain side effect, and never treat a checkpoint as proof
an external effect occurred; evidence providers are
per-definition/external-system specific (an M6 status query, an
executor receipt, a transactional callback) — where a system
offers no authoritative outcome evidence, the definition must
declare its degradation (safe-idempotent retry or intervention),
never assume one) → re-evaluate dependencies/
constraints → classify next action (**Resume / Retry / Wait /
Supersede / Invalidate / Resolve-completed / Resolve-failed /
Require-intervention**) → schedule/dispatch eligible work.
Recovery is itself idempotent, concurrency-safe (fenced
ownership — two recoverers cannot both claim an obligation),
bounded, interruptible, observable, and incremental; it
tolerates being interrupted and re-run, and must not block
unrelated capabilities. Unrecoverable obligations persist as
`Requires Intervention`, retained per policy — never dropped.

## 13. Error and outcome boundary (normative)

Three outcome categories, never conflated:

| Category | Meaning | Handling |
|---|---|---|
| **User-actionable** | The requested operation genuinely cannot proceed without something the user can provide/resolve | May cross the user-facing boundary, typed (existing M2/M4 actionable outcomes govern presentation) |
| **Internal operational failure** | Network loss, timeout, host/scheduler unavailability, retryable remote failure | Internal status/diagnostics/recovery only; work remains unresolved-by-policy (waiting/retry-eligible), user action already locally committed stays committed-and-presented as such |
| **Internal defect** | Programming error, invariant violation, unexpected implementation failure | Diagnostics + fault handling; never presented as user error |

Canonical case: user saves → local commit succeeds → delivery
attempt fails offline. The save succeeded; the failure is an
internal operational outcome of a *different* (retryable,
obligation-preserving) process. Lifecycle MUST NOT surface it
as failure of the user's action, and MUST NOT let retry
machinery override an outcome higher modules declared terminal
or user-actionable (M6 poison/quarantine semantics govern;
§15).

## 14. Host capability model

The host reports capabilities/conditions/expiration with
explicit availability states — **available / unavailable /
unsupported / temporarily unavailable / unknown** are distinct
reports (unsupported = never in this environment; temporarily
unavailable = expected to return; unknown = cannot be
determined, treated as unavailable-for-eligibility but never
as failed); lifecycle
declares requirements/intent. Constraints honoured, never
assumed away: mobile background limits, browser suspension,
desktop sleep/shutdown, unpredictable connectivity/power. Core
promises exact timing, uninterrupted execution, or background
availability **only** where the host explicitly guarantees them.
Interruption/expiration notifications feed §12 recovery.

## 15. Boundaries with M1–M6 (tightened)

Module 7 decides **when and why** existing capabilities are
needed; the owning module decides **how** its operation
behaves. It consumes, never redefines:

- **Query (M1):** data state/observation. Lifecycle evaluates
  data dependencies over query states; query publication rules
  are M1/M5's, unchanged.
- **Command (M2):** local commit semantics. Lifecycle may
  coordinate when commands run; commit guarantees unchanged.
- **Readiness (M3):** the readiness state machine. Lifecycle
  consumes phase/availability as eligibility inputs (§6.3); it
  owns no competing readiness state.
- **Delivery (M4):** outgoing-operation lifecycle, claim
  fencing, retry budgets, terminal/user-actionable outcomes.
  Lifecycle coordinates delivery *obligations*; M4 semantics
  (including quarantine of poison ops) prevail over any
  lifecycle retry policy.
- **Composition (M5):** atomic sequencing, scoped publication,
  bootstrap apply, invalidation. Lifecycle declares when
  coordinated transitions are needed; it builds no second
  transaction/publication coordinator.
- **Truth contract (M6):** authority, evidence meanings,
  revisions, checkpoints, hold-vs-rebase, partial-sync,
  conflict classes. Lifecycle scheduling must not override
  M6 outcomes (e.g. retry must not resurrect a terminal or
  quarantined operation; catch-up obeys M6 checkpoint rules).

Boundary invariants: query state ≠ lifecycle state; work state
≠ delivery state; attempt success ≠ work completion; local
commit ≠ server acceptance; scheduling ≠ dispatch; dispatch ≠
execution; scope closure ≠ obligation deletion; recovery ≠
blind replay.

## 16. Conformance tiers

| Tier | Capabilities |
|---|---|
| **Core (baseline conformance)** | Four subjects; basic dependencies (ALL), explicit eligibility (§9), orthogonal scheduling status (§10), attempt-vs-work outcomes, supervision basics, cancellation semantics, semantic fencing guarantee (§11), durable recovery + reconciliation (§12), definition-version compatibility (§7.3), flat scopes with closure policies. Core conformance requires the *implementation* to correctly support declared durability guarantees including durable obligations (§8); it does NOT require every application or work definition to use durable obligations — ephemeral-only applications conform without persistence machinery they never declare |
| **Optional** | ANY-deps, coalescing/join equivalence, periodic scheduling + missed-occurrence policies, concurrency limits, status-query reconciliation for external outcomes |
| **Advanced** | Threshold dependencies, deadline scheduling, fairness aging, distributed fencing/leases, durable-workflow replay, hierarchical scopes (§3) |

An implementation claims a tier by passing its conformance
scenarios (§17); applications declare only what they use.
Complexity is opt-in — a local-only app conforms at core tier
with a fraction of this surface.

## 17. Conformance scenarios

Core: termination during external mutation (uncertain outcome
reconciled, not blind-retried); scope closure mid-execution
(policy honoured, results validity-checked); concurrent claims
within one environment (exactly one owner, no conflicting
authoritative commits); upgrade with outstanding persisted work
(version policy applied, none silently reinterpreted); scheduler
repeatedly failing (obligations discoverable, no false failure);
dependency invalidation mid-execution; prolonged offline;
repeated recovery invocation (idempotent); lost scheduling
notification (recovered by next pass); cancellation after local
commit (effect stands, obligation dispositioned);
intervention-required retention (visible to diagnostics, never
dropped); ownership replacement with a live old executor
*in the same environment* (stale commit rejected at commit —
the core fencing guarantee, §11). Verification scenarios
(core, adversarial): crash injected at every transfer protocol
boundary (prepare, accept, linearize, forwarding-pointer
release — owner reconstructible, never both/neither, obligation
never discarded); source-event redelivery after crash between
observation and registration (existing obligation returned,
exactly one obligation per scoped source event); identical
source-event ids from two different sources (distinct
obligations, no collision); delegated-recovery conflict
(coordinator pass attempts to contradict the owning module's
terminal decision — rejected, module outcome stands); terminal
attempt-outcome rewrite attempt by a recovery pass (rejected,
outcome immutable); concurrent reconciliation passes over
identical captured inputs (derivations identical, exactly one
authoritative transition commits). Optional/advanced scenarios are tier-scoped and run
only when claimed — including ownership expiry with a live old
executor across processes/nodes (stale commit rejected by
fencing) under Advanced, periodic missed-occurrence handling
under Optional. Both state transitions and externally observable
effects are verified.

## 18. Deferred decisions (deliberately not frozen here)

Exact public API/types; persistence schema; attempt-history
retention/compaction; lease durations and fencing mechanics per
environment; recovery batching/prioritization algorithms;
whether recovery is one coordinator or distributed (semantics
here constrain either); definition-migration mechanisms;
retention/cleanup values; host capability interface shape;
whether durable workflows are a separate module; concrete
retry/backoff algorithms; application conflict/compensation
policies (M6 classes govern sync conflicts).

## 19. Freeze rule

Freeze when a core-tier implementation passes §17 against a
durable adapter, in at least the degenerate local-only
instantiation and one remote-capable instantiation, unchanged.
Semantic changes to §§4, 7, 9–13 require dual evidence
(implementation + affected-module owners), never one-sided edits.
Affected owners are identified from §15's boundary table: the
module(s) whose governed state a change touches (M1–M6 owners
for delegated semantics, work-definition owners for application
work), plus coordinator owners for §§4/7/9–13 themselves.
