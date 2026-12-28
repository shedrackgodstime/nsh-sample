# Module 9 — Development Diagnostics Contract

**Status: investigation record. Not frozen; no contracts or module
boundaries decided yet.**

This document consolidates Investigations 17–25 (sink plumbing &
emission points; diagnostic contract semantics; inspection contract
semantics; diagnostic analysis contract; embedded-capability
completeness audit, §3; diagnostic session & evidence lifecycle,
§8; simulation harness contract, §9; development feedback
integration, §10; implementation sequencing & first vertical
slice, §11) into one place, on the corrected foundation below.
Companions: [`p12-observability-research.md`](p12-observability-research.md)
(P-12 problem statement, enterprise/Rust research, per-module “why”
questions, DST fit), and [`PROBLEMS.md`](PROBLEMS.md) **P-12** (RED:
blind testing / low development observability). The sample app’s
existing bounded diagnostics feed (`crates/core/src/diagnostics/`)
is the embryonic pattern M9 generalizes — it is not the design.

## 1. Origin: the blind compile–guess loop

P-12, in operational form:

1. A change compiles slowly; each guess is therefore expensive, so
   changes are batched and tested weakly.
2. Failure (or apparent success) arrives with too little information
   to localize the layer: query? lifecycle? fetch? delivery?
   composition? host port?
3. A local pass may be timing, leftovers, or luck — the same bug
   returns later, indistinguishable from its first occurrence.
4. Local success ≠ target truth. The development workspace has one
   OS, scheduler, clock, network, and set of host capabilities;
   devices and production add lifecycle, connectivity, push,
   persistence, and timing differences outside that environment.
5. In production the failing moment cannot be re-run at all.

The objective is not more logging. It is that **one failing run, on
any target, answers what happened, in what order, why each decision
was taken, what environment produced it — and can be replayed
deterministically without another compile–guess cycle.**

## 2. Foundational decision: an embedded library, not a platform

M9 is a **diagnostic library wired into the application being
diagnosed**, compiled and packaged with it. It is not a separate
executable, daemon, workspace coordinator, device agent, or remote
service, and it must never be a prerequisite for the application to
run correctly.

Consequences:

- On a Linux workstation → APK → phone, the library is already
  inside the APK. No diagnostic component is installed on the
  device.
- The library exposes capabilities and data; **presentation is
  host-owned**. The developer decides the interface — a floating
  Debug button opening a diagnostics screen (the sample’s current
  shape), a developer menu, in-app panels, or none. The library
  dictates no UI framework.
- The same library serves development (full capabilities) and
  production (lightweight, selected capabilities, bounded and
  redacted), selected at composition by level/feature — never by
  scattering conditionals through module logic.
- Earlier external-platform framings (coordinators, host–target
  agents, ADB-as-transport architecture) are **discarded**. Their
  capability taxonomy survives, re-housed inside the library (§3).

**Repository roles (do not conflate):** the product under design
is the reusable library — `app-model`, including M9 diagnostics.
`crates/core` (`sample-core`), `ext/nsh-sample-native`, and `src/`
are **example usage**: a worked host application demonstrating
how to consume the library, not the application itself and not
part of the product contract. Consequences: sample-specific
choices (its legacy `DiagnosticEvent` shape and category/outcome
mapping fallbacks, identity label strings, honest-header build
identity limited to target/OS-ARCH, publish-lock publication
pattern, Light-level feed) are demonstration wiring, never
library requirements; nothing sample-specific may leak into
`app-model`. Conversely, library contracts must be provable
without the sample — hence second-adapter/public-contract tests
in `app-model` alongside any sample integration (already the
Phases 1–4 pattern; Phase 6 keeps it).

**Non-goals:** owning application business logic; deciding
correctness; replacing the testing architecture; prescribing a host
architecture, scheduler, or UI; imposing durable/audit-grade
evidence costs on ordinary events; thread suspension as a
general mechanism; replacing Cargo or any build/test system.

## 3. Capability model and completeness audit (Investigation 21)

Investigations 17–20 designed the diagnostic **core** deeply enough
that the broader product vision risked being lost. This section
restores that vision and audits it against the current design.
Status vocabulary: **Preserved** (designed in §§4–7) · **Narrowed**
(present in reduced form, reduction explicit) · **Host** (capability
lives in host integrations, §3.1 layer 2) · **Ecosystem** (lives
outside the app binary, layer 3) · **Gap** (not yet addressed).

### 3.1 Three placements, one product architecture

A unified product architecture does **not** imply one compiled
component. Capabilities live in three placements; nothing in
layer 1 may depend on layers 2–3, and the compiled footprint stays
configurable per application (dev build ≠ production build).

| Layer | Contents |
|---|---|
| **1. Runtime library** (compiled into the app) | Core contracts (§4); explicit-instrumentation producers (§5); app-model inspection projections (§7); analysis rules (§6); optional feature-gated modules: simulation harness, fault-injection wrappers, replay re-drive; null / bounded-feed / vector sinks |
| **2. Host integrations** (compiled in, host-owned) | Presentation (floating button, screen, menu — developer’s choice); automatic-instrumentation bridges (e.g. `tracing` subscriber → sink, panic hook → sink); platform projections (memory/resources/concurrency/config); persistent/export/crash/offline sinks; cooperative execution-control points; infrastructure fault hooks |
| **3. Development ecosystem** (not in the binary) | Build integration & progressive validation; scenario CI; device runs; external debuggers/profilers/logs as complementary tooling |

Dependencies within layer 1 run one way: everything depends on
Core; Core depends on nothing.

### 3.2 Audit against the original capability vision

| Original capability | Status | Where / gap |
|---|---|---|
| Explicit instrumentation (semantic events & decisions) | Preserved | §5 producers; envelope+detail (§4.2) |
| Automatic instrumentation (timing, tasks, network/storage, resources, panics) | Narrowed + Host | Port-wrapping stores/executors can auto-emit I/O outcomes in `app-model`; runtime/task/resource/panic capture is a host bridge (layer 2), not core — named here so it is not lost, mechanism per-host |
| External observation (debugger, profiler, platform logs) | Ecosystem | Deliberately outside the library (embedded decision, §2); complementary, never a prerequisite |
| Evidence types: events, traces, metrics, snapshots, execution records | Narrowed | Events/decisions preserved; snapshots = inspection (§7); traces only implicit via `EntityRef` correlation (§4.4) — no span hierarchy/evidence graph; **metrics otherwise absent** beyond `duration_ms` (hosts may emit counter events; a metrics stream is a gap if consumers need one) |
| Correlation & identity across async/process boundaries | Narrowed | Operation/attempt/claim/scope/source roles (§4.4); cross-process propagation is host-carried identity (precedent: server-truth `Envelope` beside the intent); relationship-graph modelling not adopted |
| Inspection of `app-model` state (records, claims, queues, policies, config) | Preserved | §7 projections, redacted by construction |
| Inspection of memory / concurrency / resources / configuration | Host | Platform/host projections under the same §7 rules (pull-only, bounded, redacted, labelled); types are host-defined |
| Historical inspection | Narrowed | Bounded feed window only in core; durable history = host persistent sink (§3.2 production row) |
| Execution control: time & scheduling | Preserved (sim) | `Clock` port + virtual time; harness stepping of sync `turn()`/coordinators with scripted interleavings |
| Execution control: live pause/resume/step/cancel/budgets | Narrowed + Host | Restored as a named capability: **cooperative points only**, exposed via host ports (pause/resume supported operations, cancel diagnostic tasks, execution budgets, restrict ops during a session). Guarantees labelled fully/partially/uncontrolled per environment. Arbitrary thread suspension remains excluded (§2) |
| Simulation (dependency/environment/time/concurrency/failure/protocol; fidelity-labelled) | Preserved (candidate) | Harness over existing ports (§9), P-12 research §§8–10; fidelity (what was simulated vs real) must be reported, per original Investigation 11; infrastructure-level sim (real DB/network/containers) is Ecosystem |
| Replay (input/event/execution levels; divergence detection; packages) | Narrowed | Scenario re-drive by seed+steps with divergence via trace/inspection comparison (§6 identities help); **no replay packages/portability, no execution replay** — explicit scope limits, revisit only on evidence |
| Fault injection, application-level | Preserved (candidate) | Port wrappers in simulation; dev-only runtime failpoints at host boundaries |
| Fault injection, infrastructure-level | Host + Ecosystem | Network/process/disk manipulation lives outside the lib; the library’s role is the failure taxonomy + labelling substituted-vs-real boundary in evidence |
| Analysis: localization, causal/state comparison, invariant & anomaly checks | Preserved (contract) | §6; rules are module-owned and written incrementally — contract first, coverage grows |
| Runtime introspection (“why wasn’t this claimed?”) | Preserved | Inspection facts-now + analysis why (§6–§7 composition); no separate ask-the-system API — the host UI queries findings |
| Interactive diagnostics (developer-chosen in-app interface) | Host | Presentation host-owned (§2); library supplies feed snapshot + inspection + findings. Pull-on-demand and explicit-expensive-inspection rules in §7.2.7. Diagnostic *actions* beyond viewing belong to execution control / authorized app paths, never to analysis (§6.6) |
| Development feedback: change impact, progressive validation, build intelligence, freshness | Ecosystem | Deliberately outside the runtime library (§2 non-goals); restored here as product scope: targeted module tests → boundary checks → integration → device, with freshness/explainability owned by project workflow/tooling (Investigation 24). The library contributes fast scenario/inspection tests that name the failing layer, and the build-identity stamp below |
| Production diagnostics: privacy/redaction, retention, sampling, crash, offline, activation | Partially preserved | Redaction, bounds, levels in core (§4). **Sampling** is distinct from levels (today: drop-on-full only) — policy gap for host sinks. Crash capture = host panic hook → sink. Offline buffering = host persistent sink. Retention = host sink policy. Activation = session create/drop (runtime toggling deferred, Investigation 22) |
| Build/target identity correlation (evidence ↔ source revision, build, device) | **Gap** | Found by this audit: without it, evidence captured on a device cannot be tied to the code that was built. The session header (Investigation 22) must carry host-supplied build identity (app version, source revision when known, target/platform) |
| Session & evidence lifecycle | Deferred | Investigation 22 (renumbered; the earlier session draft is superseded by this audit) |

Determinism quarantine for simulation (from P-12 research §8):
ids minted from `SystemTime`, `HashMap` iteration on decision paths,
and real threads / the tokio async driver stay outside the
deterministic core; the harness is single-threaded by design.

## 4. Core contracts

Placement: contracts live in `app-model` (candidate home
`app-model::diagnostics`). A separate diagnostics crate cannot be
the producer side — modules would depend on it, inverting the
boundary. This matches the codebase pattern: `app-model` owns
contracts/ports, hosts supply implementations and presentation.
Core never depends on `tracing`; a host may bridge a sink to
`tracing`/OTel.

Precedent: `command::CommandDiagnostics` already establishes the
shape in one module — a trait, a `NoopDiagnostics` default, optional
wiring via `with_diagnostics(...)`. M9 generalizes it. Two
refinements over that precedent: the composition-wide handle must
be **owned and cheap to clone** (`Arc`-backed), not a short-lived
borrow; and sequence/elapsed stamping moves to the handle (§4.4).

### 4.1 Sink and handle

- `DiagnosticSink::record(EvidenceRecord)` — synchronous, by value.
  Sink implementations are chosen by the host: null (production
  default), bounded in-memory feed, test vector sink, or a custom /
  export-adapting sink. The bounded feed (generalizing the sample’s
  200-event ring) is a reusable sink implementation, not part of
  the mandatory footprint; capacity is configurable.
- One **shared handle per diagnostic session**, created at the
  composition root and propagated to all producers. Multiple
  handles over one session would fragment sequence and evidence.
- Sink obligations (contract, for every implementation):
  diagnostic failure never propagates into application decisions;
  sink calls never call back into producers; producers never emit
  while holding application locks (§5); bounded implementations
  never wait indefinitely for capacity (documented
  nonblocking/drop behaviour, e.g. `try_lock` + drop accounting);
  loss is always accounted, never silent. Nonblocking does not by
  itself make the path cheap — record construction has a cost,
  addressed by levels (§4.5).
- The handle stamps the stamp group `{ session_id, seq, elapsed_ms }`
  (§8.2–§8.4; elapsed relative to session creation) **before**
  delegating to the sink, so chained sinks see one consistent
  sequence and a record dropped by a full feed leaves a visible
  gap. Sequence is acceptance order, **not** causal order; elapsed
  is not a wall clock.

### 4.2 Evidence record: envelope + typed detail

Two layers with distinct responsibilities:

- **Envelope** — small, closed, cross-module: `module`
  (Query / Command / Delivery / Lifecycle / Readiness /
  Composition / Fetch / ServerTruth / Host), `kind` (Transition /
  Decision / GateRejected / Outcome / IoOutcome / FaultInjected),
  `outcome` (Succeeded / Rejected / Failed / Deferred / Suppressed
  / StaleIgnored), `reason_code` (§4.3), `entity` (§4.4),
  `from`/`to` state codes, `duration_ms`. If a field is only
  meaningful to one module, it belongs in that module’s detail.
- **Detail** — a `#[non_exhaustive]` enum of module-owned typed
  evidence (e.g. delivery preserves claim/attempt/certainty/
  terminal classification; fetch preserves admission gate, budget,
  cancellation). Constructors live in the owning module. The
  envelope supports filtering/aggregation without understanding
  every module; detail preserves precise meaning — envelope
  outcomes are grouping only (e.g. delivery detail must keep
  `BudgetExhausted` ≠ `TransportTerminal` ≠
  `DefinitivelyNotApplied` distinct).
- Kind vs outcome stays explicit: a start/claim transition is not
  a success. (“Started” is a kind, not an outcome.)
- Evolution: envelope fields additive only; detail
  `#[non_exhaustive]`; hosts construct records via
  builders/constructors, not literals; consumers treat unknown
  future codes/variants as opaque. No per-record schema version
  for in-memory records; a versioned *external* representation
  becomes necessary only if records are persisted/exported across
  independently updated components (§4.6).

### 4.3 Reason codes

Typed enums remain typed in detail (`Problem`/`Recovery`,
`TerminalKind`, `FailureAction`, `CancelReason`, …). Each module
also maps its enums to **stable `&'static str` codes** (single
`code()` mapping, pinned by tests) which the envelope carries for
filtering, storage, and export by consumers that need not
understand every Rust enum. Codes are compatibility contracts:
renaming one is a breaking change, not a refactor. No raw error
strings, payloads, or secrets in codes or records — consistent
with the query snapshot invariant (no raw error strings) and the
sample diagnostics tests (failure recorded without error text).

### 4.4 Entity identity

A structured `EntityRef` of grouped roles — never a string map,
never one invented global trace id:

| Role | Examples |
|---|---|
| Operation | `operation_id` |
| Attempt | attempt id (distinct from operation) |
| Claim | claim token + generation |
| Scope | namespace + generation |
| Source | `SourceEventKey` |
| Query | definition label (below) |
| Worker | worker identity |

Identities reuse what modules already own. Operation ≠ attempt ≠
claim, exactly as delivery/lifecycle already model them.

Query identity (open gap, additive direction): `Query` has no
name today. Provisional: an optional default trait method returning
a **static definition label** (no allocation; the sample’s
definitions already carry string names such as `"session"`,
`"lessons"`). Definition identity is separate from query keys and
from query parameters — parameterized definitions (e.g. one lesson
by id) must not serialize raw parameters as diagnostic identity.
The ephemeral per-instance numeric id `ObservableQuery` already
assigns internally may appear in query *inspection* (§7), labelled
process-local; it is not persistent identity.

### 4.5 Levels: Off / Light / Full

Level selection happens once at composition (enforced at the shared
handle), with cheap producer-side enabled checks so expensive
detail is not constructed when unused:

| Level | Behaviour |
|---|---|
| Off | No construction or emission; behaviour identical to today |
| Light | Envelope + inexpensive operational facts (cf. sample feed: operation, outcome, duration, changed keys) |
| Full | Typed decision detail and inspection-oriented evidence |

**Invariant:** application behaviour, decisions, and outcomes are
identical at every level. Diagnostics observe; they never
participate. (Open: whether Light omits typed detail entirely or
keeps a minimal subset — §14.)

### 4.6 Internal vs external representation

Two compatibility boundaries, evolved differently:

| Boundary | Strategy |
|---|---|
| Internal Rust contract | Additive envelope fields; `#[non_exhaustive]` detail |
| External representation (snapshot feeds, TS facade, exporters, persisted records) | Explicit mapping in the host/adapter + compatibility tests |

The sample’s TS diagnostics snapshot stays stable through
migration; the host UI does not adopt the internal representation
directly. Sample mapping today: feed `seq`/`elapsed_ms` → handle
stamps; `category` → module; `operation` → Host detail identity;
`outcome` → envelope outcome; `changed_keys` → host detail codes.

## 5. Plumbing and emission points

**Plumbing — additive, shared, no constructor breakage.** Existing
constructors are preserved. Standalone coordinators follow the
existing builder precedent (`DeliveryCoordinator::with_*`,
`CommandExecutor::with_diagnostics`). Arc-shared inners
(`QueryManager`, `Planner`, composition’s internally-built
readiness) instead carry an **interior sink slot** settable after
construction (`set_diagnostics(&self, …)`), because a consuming
builder cannot reach instances already shared by `Arc`. Adding a
field to `PlannerConfig` is rejected: it breaks host struct
literals. The composition root creates one handle and propagates
the same handle everywhere; per-module sinks are not created.

**Emission — draft-then-emit, after the outcome is established.**

| Event category | Emission point |
|---|---|
| Transactional state transition | After successful commit |
| Rejected / gated / suppressed operation | After the decision is established |
| Read-only evaluation | After evaluation completes |
| External I/O outcome | After the outcome is known |
| Timeout | After timeout classification |
| Claim acquisition | After the claim result is established |
| Recovery classification | After classification is established |

Internal helpers return evidence **drafts** alongside results;
public wrappers emit after transaction commit **and** lock release
(query loaders run under the manager’s serialized phase; planner
state is lock-held across a turn). Emitting before commit could
report transitions that never occurred — prohibited.

**Crash gap, accepted and labelled:** commit-then-crash before
emission loses that event. In the lightweight model this is
accepted; sequence gaps + dropped counts make incompleteness
visible, and absence of an event never proves non-occurrence.
Durable atomic audit evidence, if ever required, is a separate
mechanism — not a tax on every event.

### Evidence producers per module (decision points only)

| Module | Emission points | Constraint |
|---|---|---|
| query | load, refresh begin, `defer_refresh(problem, recovery)`, publish (availability/freshness/origin), stale-kept-on-failure | No emission under manager locks; no callbacks |
| command | started/finished + rejection/failure code + delivery state (extends existing `CommandDiagnostic`) | Preserve existing contract |
| delivery | claim won/lost, started, evidence accepted/rejected (stale/duplicate), certainty transitions, terminal kind, retry eligibility/exhaustion | Preserve claim/attempt/certainty axes |
| lifecycle | eligibility/dependency evaluation, attempt create/claim/fence, supervision action, recovery classification | Preserve fencing semantics |
| readiness | scope begin/clear, stale-token event ignored, phase transitions | Preserve `KnownEmpty` ≠ `Unknown` |
| composition | bootstrap step outcomes, scope-guard pass/fail, receipt dedupe vs fingerprint conflict, publication suppressed (stale scope), scope-switch invalidation | Emit after established outcome |
| fetch orchestration | admission accept/defer/reject/preempt **with the gate named** (budget, entitlement, signal probe, policy), budget charge, episode finish/cancel reason | `TurnReport` is partial evidence today; completion, not replacement |
| server truth | accept, dedupe hit, fingerprint reuse, conflict class, terminal/quarantine, catch-up checkpoint rejection | Preserve authoritative outcomes |
| ui | **none** | Pure/no-IO by design; output is recomputable from `QueryState` |
| host (sample core) | repository publish-after-commit, refresh timeout, offline defer / reconnect drain, connectivity & push setters | Publish-after-commit preserved |

## 6. Diagnostic analysis contract (Investigation 20)

Analysis interprets supplied evidence + inspection results into
**findings**. It is a pure, repeatable computation —
`Findings = f(Evidence, Inspection, Rules)` — not a state manager,
event store, or coordinator. It never re-reads application stores,
never mutates, never remediates, and must be able to conclude
*insufficient evidence* rather than manufacture an explanation.

### 6.1 Finding structure

Common envelope + typed, analysis-owned detail:

| Field | Responsibility |
|---|---|
| `code` | Stable identifier for the finding type (compatibility contract, like reason codes) |
| `subject` | Entity concerned — operation, claim, query, scope (redaction-safe `EntityRef`, §4.4) |
| `conclusion` | Short machine-readable conclusion |
| `certainty` | Epistemic status (§6.2) — not severity |
| `support` | Typed references to evidence records and inspection fields (§6.3) |
| `unknowns` | First-class structured list of what could not be established |
| `alternatives` | Other plausible explanations, each with its own certainty/support (§6.4) |
| `temporal` | Whether the conclusion is about a *recorded decision then* or *current state now* — e.g. “deferred by budget gate at seq N” ≠ “still blocked now” |
| `rule_version` | Version of the rule that produced it, so findings are comparable/trustworthy across rule evolution |
| `detail` | Typed, rule-specific explanation |

A finding is an operational conclusion, **not necessarily an
error**: a correct policy deferral is a finding. Severity/warning
classification is presentation, host-owned, not finding semantics
(provisional; see open questions).

### 6.2 Certainty classes

| Class | Meaning |
|---|---|
| Confirmed | Directly established by supplied evidence or inspection |
| Inferred | Derived from multiple supplied facts by an explicit rule |
| Possible | Plausible, insufficiently established |
| Unknown | Available information cannot establish the conclusion |

Rules: absence of evidence is never evidence of absence (a dropped
feed record does not prove a transition never happened); a failed
inspection is never an empty state (§7.2.6). Certainty describes
the *conclusion’s* support, never severity or importance.

### 6.3 Support and provenance

Support is typed references, never copied records:

- **Evidence reference** — diagnostic sequence, module, kind,
  entity where available. Establishes: a recorded event/decision
  occurred.
- **Inspection reference** — module, projection identity, field/
  typed fact, capture consistency + stamps. Establishes: a state
  was observed.
- **Analysis rule** — the named rule + `rule_version` connecting
  facts to conclusion. E.g. “claim stale” must cite delivery
  inspection (claim generation), readiness inspection (current
  generation), and the rule relating them — all three, always.

References must remain honest about resolvability. A sequence
number whose record has been evicted from a bounded feed is not
inspectable support; each reference therefore distinguishes:
*available and verified* / *referenced but evicted* / *unavailable
through known loss* / *unavailable, reason unknown*. Findings
never silently retain dead references.

### 6.4 Alternatives and unknowns

Multiple explanations coexist, each with its own certainty and
support; no manufactured probabilities or rankings without a
defensible basis. Unknowns are structured first-class output —
which inputs were missing, evicted, inconsistent, or unwired —
so “insufficient evidence” is a normal, inspectable result.

### 6.5 Temporal correctness

Analysis respects §7.2.4 consistency labels and §7.2.5 `at_seq`
watermarks. Combining snapshots captured across a scope switch
must not silently yield a conclusion:

- Sufficiently consistent inputs → finding normally.
- Inconsistent inputs (scope stamps disagree, bundle incoherent)
  → inconclusive finding stating the incompatibility.
- Missing required inputs → Unknown/incomplete, unknowns listed.

A `BundleSequential` bundle may still support a finding when the
rule itself establishes the conclusion is safe under torn reads —
that safety argument belongs to the rule, stated in its detail,
never assumed by default.

### 6.6 Ownership, identity, determinism

- **Rules are module-owned** (query rules in query, delivery rules
  in delivery, …); the common contract defines finding
  representation only. Cross-module conclusions compose rules
  from multiple modules’ facts without making modules depend on
  the analysis implementation.
- **Finding identity is deterministic**: derived from finding
  code + subject (+ `rule_version`). It answers “same kind of
  conclusion about the same subject?” — never “state unchanged”,
  and never a random id or an evidence sequence.
- **Deterministic recomputation:** no wall clock, no randomness,
  no store/network access, no mutation, no dependence on
  iteration order where it affects output. Same inputs + same
  rule version ⇒ same findings. Consumed identically by the
  in-app diagnostics screen, unit/integration tests, and
  simulation invariant checks.
- **Not remediation:** a finding may recommend investigation; it
  must never reclaim, retry, clear scope, modify records, or
  trigger recovery. Any host-presented action executes only
  through the application’s own authorized paths.

### 6.7 Open questions (Investigation 20)

- Finding lifetime: recompute-on-demand only, or may hosts retain
  and compare findings across captures? (Library position:
  recompute; retention/comparison is host-owned, enabled by
  deterministic identity.)
- Rule registration: direct module functions vs host-composed
  rule sets?
- Severity: shared contract field, or wholly presentation-owned
  (provisional lean: presentation-owned)?
- Historical windows: current inspection + recent evidence only,
  or explicitly supplied historical evidence windows?
- Rule evolution: how findings change when a rule changes under
  unchanged evidence (`rule_version` is the proposed carrier).

### 6.8 Implementation matrix & v1 rule set (implemented)

Implemented in `diagnostics::analysis` (`analyze(&AnalysisInput)
-> Vec<Finding>`, `RULE_VERSION = 1`). No producer, feed, or
inspection changes were required. Rules live in the analysis
module grouped by owning module (deviation from §6.6 placement,
recorded: rules are pure consumers of shared types and
cross-module rules need one composition point; modules never
depend on analysis).

| Rule | Existing support | Missing behavior | Changes | Test strategy |
|---|---|---|---|---|
| `query_refresh_deferred` | Query defer records (typed problem in detail) | none | none | unit confirmed + inspection-only Possible w/ evicted unknown; public manager→feed→analyze |
| `delivery_claim_stale` | Delivery + readiness inspections, watermarks | none | none | unit tiers: aligned→Inferred, torn→Possible+InconsistentBundle, unwired→Possible+WatermarkUnavailable, equal→none |
| `delivery_outcome_uncertain` | Delivery inspection certainty | none | none | unit Inferred + Possible alternative |
| `delivery_contradiction` | inspection certainty + evidence outcomes | none | none | unit Unknown w/ InconsistentBundle |
| `lifecycle_waiting` | Lifecycle inspection waiting_reason | none | none | unit Confirmed |
| `server_truth_terminal` | ServerTruth records (server_code, definitive) | none | none | unit Confirmed |
| `fetch_admission_denied` | Fetch GateRejected records w/ typed denial | none | none | unit Confirmed |
| `command_rejected`/`command_failed` | Command records (outcome+reason) | none | none | unit Confirmed |
| `session_mismatch` | stamp session ids + watermarks | none | filter+mismatch finding | unit excludes foreign records |

Deferred deliberately: severity (presentation-owned, §6.1
provisional kept); rule registration extensibility (fixed v1
set behind `RULE_VERSION`); historical windows beyond the
caller-supplied bounded window (eviction is expressed via
unknowns, never fabricated); per-rule typed detail enums
(v1 detail = primary evidence detail clone); fetch
generation-skip evidence (producer-side exclusion from
Phase 9 — analysis only claims what evidence exists).

## 7. Inspection contract

Inspection reports what is true **now**; observation records what
happened. They complement each other and are neither one storage
system nor one API.

### 7.1 Existing snapshot surface (grounding)

| Module | Read access today | Consistency actually provided |
|---|---|---|
| query | `ObservableQuery::snapshot()` (clone under lock); `FinisherSample { state, scope_generation, seq, current_token, activation }`; internal instance id (`pub(crate)`) | Atomic per query |
| readiness | `ReadinessSnapshot` (already payload-free by design) | Atomic |
| composition | `scope_head()`; delegates `readiness_snapshot()` | Store-dependent |
| delivery / lifecycle / fetch | Store tx traits expose `records()` / `attempts()` clones | Adapter transaction semantics |
| server-truth | `snapshot(principal, scope) -> Result<Snapshot, AccessError>` | Authorized, scoped, revision-stamped |
| planner | **None public** — `PlannerInner` state is crate-private (gap) | — |
| command | None owned (stateless executor; truth in stores) | Explicitly none |
| ui | Pure recompute from `QueryState` | Consistent by construction |

### 7.2 Decisions

1. **Owner modules expose inspection.** Inherent methods on the
   owning coordinator/manager return **projection types defined
   beside their owning module**. No privileged diagnostic access
   to internals; no mandatory `Inspectable` trait (a future
   harness may define its own small abstraction over concrete
   operations). Aggregation across modules is composition/host
   work, as with `readiness_snapshot()` delegation today.
2. **Redaction by construction — a core invariant, not a
   presentation option.** Projections are deliberately designed
   diagnostic views, not database dumps. Delivery inspection may
   expose operation identity, scope, certainty, claim
   generation/ownership, expiry and started state, terminal
   classification, reclaim-policy code — never
   `DeliveryIntent.payload` by default. Same for query parameters,
   credentials, request bodies, application data. Full-payload
   inspection, if ever introduced, is a separate explicitly
   activated capability with redaction controls.
3. **Bounded results are mandatory; filter complexity is not.**
   Every operation has a bounded limit with truncation reporting
   and sensible bounded defaults (e.g. “recent delivery records”),
   behind a small filter type. There is no unrestricted
   production-facing dump-all operation. Bounded always; callers
   need not master every filter.
4. **Consistency is labelled on every result.**
   `WithinTx` (one store transaction — no stronger than the
   adapter’s transaction semantics actually provide) /
   `PerModuleAtomic` (one module snapshot) / `BundleSequential`
   (independent sequential reads, torn reads possible) /
   `QuiescentStep` (simulation between steps — truly consistent).
   Bundle coherence is reported in three states only —
   *consistent per available shared scope stamps*, *incoherent
   (stamps disagree)*, *unknown (stamps unavailable)*. Matching
   scope generations never proves global consistency, and modules
   must not grow artificial global revision counters to fake it.
5. **`at_seq` is a capture-start watermark, not a revision.**
   It records the handle sequence when inspection began; state
   captured later in the same inspection is not represented as
   “after” later events, and sequence vs module-state capture are
   not transactionally synchronized. Unwired diagnostics ⇒
   `at_seq = None`, stated — never invented.
6. **Errors never collapse into empty.** Empty collection =
   inspection succeeded, nothing matched. Error = the information
   could not be established. Error contract stays small: module,
   stable code, optional safe context — no raw database errors,
   payloads, or sensitive details across the boundary.
7. **Pull-only and side-effect-free.** Read → project → return.
   No subscriptions, listeners, mutation, or evidence emission.
   Expensive inspection is explicitly invoked per section; opening
   a diagnostics screen must not trigger scans across every
   module. The host controls refresh and presentation lifecycle.
8. **Facts-now vs explanations stay separate.** Inspection
   answers “certainty? claim? waiting on what? phase?” and
   includes raw gate inputs (certainty + claim + terminal kind;
   dependency outcomes; token currency) so analysis is possible
   without re-reading stores. Analysis (§6) answers “why?” and
   must be able to conclude *insufficient evidence*.

Dependency direction:

```text
Owning modules ──► Inspection (redacted, bounded, consistency-labelled facts)
                        │
Evidence ───────────────┴──► Analysis (derived explanations + certainty + alternatives)
                        │              │
                   Host diagnostics UI  Test/simulation harness
```

Both consumers use the same inspection/analysis contracts; the
execution environment determines the consistency guarantees.

## 8. Diagnostic session & evidence lifecycle (Investigation 22)

A session is the unit in which sequence, elapsed time, build
identity, and honesty classifications are meaningful. Session and
evidence contracts belong to the runtime library (§3.1 layer 1);
hosts supply metadata, stamp sources, and sinks through ports —
the library never depends on host integrations or tooling.

### 8.1 Ownership: handle-owned session (model A, refined)

| Model | Consequences |
|---|---|
| **A. Handle-owned** — one `DiagnosticsHandle` = one session; a new session is a new handle | Sequence/stamp state lives in one place; matches existing propagation patterns (`ChangeBus` clones into repository + query manager); test/sim sessions are new handles; sink composition happens *inside* the one sink (chaining), not via extra handles |
| B. Host-owned session context — multiple handles share one host-supplied context | Session-scoped sequence still requires a shared core (atomic counter, stamp source, header) — i.e. A’s internals under a host-facing wrapper; adds context-lifetime management (the borrowed-handle lifetime problem §4 already rejected) for no current consumer |
| C. Coordinator-owned session | **Rejected.** Reintroduces a runtime manager/coordinator, against §2/§5 boundaries; ownership of session lifecycle by a diagnostic coordinator is exactly the external-platform shape discarded in §2 |

**Decision (provisional): A.** Internally the handle wraps a shared
`SessionCore` (identity, atomic sequence, stamp source, header)
cloned by every producer handle clone. If a future consumer
genuinely needs several handles over one session, `SessionCore`
can be exposed then — B becomes an additive generalization, not a
redesign. No explicit close in v1: dropping the composition ends
emission; a host-retained feed stays inspectable. Level is fixed
per session; changing level = new session.

### 8.2 Session identity and build-identity header

- **Session id** is minted by `SessionCore` at creation via an
  injectable id source (live precedent: `LifecycleCoordinator`’s
  `pid:seq:nanos` instance id; simulation/test: seed-derived,
  deterministic). It is opaque — never parsed for meaning
  (cf. `RecordScope`, never parsed from id strings). Exported
  records may carry it in a form the host chooses to redact (§4.6).
- **Header** (creation-time facts, retained by the feed separately
  from the ring so it survives eviction of every record):
  `session_id`, `kind` (§8.5), `clock_kind` (§8.3), `level` (§4.5),
  and host-supplied **build identity** — `app_version`,
  `source_revision`, `target` (e.g. platform/arch), each
  `Option`: `None` means “host cannot supply this” and is stated
  as unknown. The library never invents build identity, reads
  environment variables, or implies a revision it was not given.
  This closes the §3.2 audit gap: device evidence becomes tieable
  to the code that produced it.
- The handle stamps each record with the **stamp group**
  `{ session_id, seq, elapsed_ms }` before delegating (§4.1);
  producers never set these. Build identity itself is header-only
  in-core; exporters include the header with exported batches.

### 8.3 Stamp source (timestamps)

Elapsed-only is now settled for the core (no wall clock in
records; wall-clock enrichment is a host export concern):

- Injectable port: `StampSource::monotonic_ms() -> u64` plus a
  declared `clock_kind` (`RealMonotonic` / `Virtual` / `Fixed`).
  Production uses a real monotonic source; simulation uses a
  virtual source advanced only by harness steps (the same virtual
  timebase family as fetch’s `Clock` port, but a separate tiny
  port — diagnostics must not depend on the fetch module, and must
  not inherit its wall-clock temptation).
- `elapsed_ms` is relative to session creation. In a simulation
  session it is *virtual* elapsed — deterministic under replay.
  Sequence order still proves acceptance order only, never
  causality (§4.1); elapsed proves neither wall time nor causality.

### 8.4 Sequencing, retention, and loss taxonomy

Sequence is session-scoped, atomic, assigned by the handle at
`record()` time (starting at 0, as in the sample feed). Records
dropped downstream still consumed their sequence — gaps are the
visible signature of loss. Three distinct non-evidence outcomes,
never conflated:

| Outcome | Meaning | Counted |
|---|---|---|
| Disabled | Level `Off` / producer gate: record never constructed | Not loss; no sequence consumed |
| Rejected | Constructed, stamped, dropped on arrival by the sink (e.g. `try_lock` failure) | Sink counter |
| Evicted | Accepted into the bounded ring, later pushed out by newer records | Feed counter |

Feed snapshot = `{ header, records window, counters { received,
rejected, evicted }, handle current_seq }`. **No core reset:** a
fresh start is a new session (§8.1). **No core persistence:**
durable history is a host sink implementation (layer 2) behind the
same port, with host-owned redaction/sampling/retention; the core
bounded feed is in-memory only and dies with the session.

### 8.5 Session honesty kinds

Declared by the host at creation, labelled in the header, and
accounted by analysis (§6): the core cannot verify the claim, and
must not upgrade it.

| Kind | Meaning | Determinism claims allowed |
|---|---|---|
| `Live` | Running application (any target) | None beyond labelled consistency (§7.2.4) |
| `Test` | Constructed/unit-test session | Same inputs ⇒ same findings (§6.6) |
| `Simulation` | Deterministic harness run (Investigation 23) | Same seed+steps ⇒ same sequence/trace |

Analysis consequences: evidence and inspection from **different
sessions** combined in one analysis are incoherent by definition
(§6.5 “inconsistent inputs” case — inconclusive, session mismatch
named in unknowns). Deterministic-replay language in findings is
permitted only for `Test`/`Simulation` sessions backed by
`Virtual`/`Fixed` stamp sources.

### 8.6 Sampling — separate from levels and capacity

Three independent policy dimensions, never conflated:
**level** = per-record richness (§4.5); **capacity** = bounded-ring
arrival/eviction loss (§8.4); **sampling** = deliberate admission
policy (e.g. keep all decisions/gates, sample verbose I/O outcomes).

Provisional: v1 core performs **no sampling** (bounded feed evicts
only). Host sinks may sample deterministically (sequence-modulo
admission; record the policy in their own export header) — random
sampling is prohibited in `Test`/`Simulation` sessions, where it
would void replay determinism. A handle-level sampler is deferred
until a production consumer demonstrates the need.

### 8.7 Open questions (Investigation 22)

- Session id format for live sessions (pid-bearing precedent vs
  opaque counter) and its export-redaction default.
- Runtime level toggling / explicit session close — deferred to
  consumer evidence (§8.1).
- Handle-level sampling mechanism, if production volume demands it.
- Whether `InspectionResult.at_seq` should also carry `session_id`
  explicitly (leaning yes — cheap, and makes §8.5 checks local).

## 9. Simulation harness contract (Investigation 23)

Simulation exercises the **same** components and diagnostic
contracts as live execution (§§4–8), replacing nondeterminism only
through existing ports (clock, stores, executors, probes). It must
never become a parallel simulation-only implementation of the
application.

### 9.1 Boundary: application-integrated harness (model A)

| Model | Verdict |
|---|---|
| **A. Application-integrated** — host constructs its real components with simulation ports and hands the assembled “World” to the harness | **Adopted.** Preserves host ownership of construction/composition (store atomicity and wiring are declared host obligations, e.g. composition spine); harness stays orchestration + assertion machinery |
| B. Library-owned runner — library constructs/executes components via registered adapters | Rejected: `app-model` types are generic over host stores/ports (`Planner<S,L>`, coordinators over `Arc<S>`), so B needs host factories + a registry — a runtime manager by another name (cf. §8.1 model C rejection) |

The harness owns: seed + deterministic input generation, virtual
time advancement, step scheduling, fault-plan application,
evidence collection (session kind `Simulation`, §8.5), inspection
capture, assertions, divergence reporting, fidelity reporting.
The host owns: `World` construction, scenario content, expected
outcomes.

### 9.2 Scenario identity (all of it, not seed alone)

| Input | Purpose |
|---|---|
| `seed: u64` | RNG stream, session identity derivation (§8.2), seeded ids where ports accept them |
| Initial-state builder | Deterministic `World`/store seeding (host obligation: no external reads, re-runnable) |
| Virtual clock configuration | Start time + step sizes; same timebase drives fetch `Clock` and diagnostics stamp source (§8.3) |
| Steps | Progression (§9.3) |
| Fault plan | Injected failures (§9.4) |
| Build identity | Into the session header (§8.2) — divergence across builds is reported, not hidden |

### 9.3 Step vocabulary

Advancing time and advancing execution are distinct operations;
`AdvanceTime` must never implicitly run application work.

| Step | Semantics |
|---|---|
| `AdvanceTime { delta_ms }` | Advances virtual clock + stamp source only. Work becoming due does not execute until a `Do` step runs it (e.g. `Planner::turn()`) |
| `Do { name, run }` | One named cooperative operation on `World` (a closure): one `turn()`, one claim, one delivery of a scripted external outcome, … Names appear in divergence reports |
| `RunUntil { condition, max_steps }` | Repeated `Do` steps until a host condition on `World` holds; exceeding the budget is a scenario failure (liveness), never an infinite loop |
| `Capture { label }` | Inspection bundle capture (§7) at a quiescent point between steps |

Evidence collection is continuous (vector sink); inspection
captures only at `Capture` steps and at scenario end. Everything
runs single-threaded between steps: that quiescence is what makes
captured inspection `QuiescentStep`-consistent (§7.2.4). Any real
threads/`async_driver` in `World` voids that — see fidelity (§9.6).

### 9.4 Fault plan (declarative, deterministic)

Host inserts fault wrappers around ports when building `World`
(store/executor/probe/transport wrappers implementing the same
traits); the plan itself is data:

```text
FaultSpec {
  target: &'static str        // port/operation label (host vocabulary)
  kind: Fail{code} | Timeout | Delay{virtual_ms} | Duplicate
      | Missing | Reject{code}
  occurrence: First | Nth(u64) | All{limit}
  activate_from_step: Option<usize>
  expected_effect: &'static str   // assertion hint, documentation-grade
}
```

Occurrence counting is deterministic because execution is
step-controlled. Application-level faults are this plan’s scope;
infrastructure-level faults (real network/process/disk) remain
host/ecosystem (§3.2), with substituted-vs-real always labelled.

### 9.5 Assertions — three distinct outputs

| Output | Assertions | Never proves |
|---|---|---|
| Evidence (§8 feed) | Expected module/kind/code/entity subsequence; ordering; outcome+reason codes; **no loss** (counters §8.4: rejected=evicted=0, sequence contiguous); session id + virtual elapsed correct | Current state |
| Inspection (§7 captures) | Expected projection state at labelled captures; scope/generation values; stale/rejected ops did not mutate; capture consistency sufficient (`QuiescentStep` required for equality assertions) | History |
| Findings (§6) | Analysis over the above yields expected code/certainty, unknowns as declared | — |

An evidence event does not prove state; a snapshot does not prove
history. Assertions preserve that separation.

### 9.6 Replay-by-seed and divergence

Replay = re-drive the same scenario (seed, builder, clock, steps,
fault plan, build identity) and compare normalized outputs:
evidence sequence, labelled inspection captures, declared
outcomes. Report the **earliest** mismatch, categorized:
`MissingEvidence{seq}` · `OrderMismatch{index}` ·
`ContentMismatch{index, fields}` · `InspectionMismatch{label,
fields}` · `IncompatibleSessionOrBuild`. A normalized-trace
fingerprint supports fast equality checks in property/CI loops.

Normalization is explicit: the stamp group (`session_id`, elapsed)
is replaced by role; **live-minted identifiers are a known hazard**
— planner epoch ids and lifecycle instance ids are minted from
pid/`SystemTime` inside the core today (`planner.rs`, `lifecycle`
`new()`), so they are not seed-controlled. Until/unless an
additive seeded `IdSource` port lands, comparison must normalize
them by first-appearance role (host normalizer closure; default
handles the stamp group only), and fidelity must say so.

### 9.7 Fidelity reporting

| Dimension | Classifications | Source |
|---|---|---|
| Clock | Virtual / Fixed / Real | Derived (stamp source) |
| Scheduling | Controlled / Partially / Uncontrolled | Attested (threads, `async_driver`, host executors) |
| Inputs | Fully controlled / Partially / External | Attested |
| Identity | Seeded / Live-minted | Derived per wiring; **Live-minted today** (§9.6) |
| Faults | Deterministic / Partially / Uncontrolled | Derived from plan + attestation |
| State | Isolated / Shared / Externally mutable | Attested |

The overall determinism claim is the **weakest relevant
dimension**: virtual clock + uncontrolled threads is not
deterministic, and today’s honest ceiling is trace-equal *modulo
identity normalization*, not bit-equal. The harness derives what
it wires and requires host attestation for the rest; it never
upgrades a claim.

### 9.8 Placement

`app-model::simulation`, behind a default-off Cargo feature
(`simulation`, following the `tokio-watch` precedent), reusing the
public in-memory stores (`mem.rs`) and virtual-clock domain;
hosts enable it in dev-dependencies for tests. Nothing here enters
a production binary unless the host explicitly enables it.

### 9.9 Open questions (Investigation 23)

- Final step API ergonomics: closures (adopted direction) vs a
  declarative step DSL — resolve at design time with a real
  scenario in hand.
- Seeded `IdSource` port for core modules: additive change,
  scoped separately; until then §9.6 normalization stands.
- Cross-module scenarios (fetch → lifecycle → delivery in one
  `World`) vs per-module first — leaning `World`-defined from the
  start, since `World` is host-shaped anyway.
- Property-based sequence generation (`proptest` as dev-dependency)
  layered on closed scenarios; parallel scenario isolation in CI.

## 10. Development feedback integration (Investigation 24)

The ecosystem layer (§3.1 layer 3) connects M9 outputs to the
developer’s loop without the runtime library becoming a build
system, test runner, IDE, or diagnostic service. The ecosystem
**consumes structured outputs and invokes application-provided
entry points**; it owns no application logic. Current wiring
(`.github/workflows/nsh.yml`: boundary script → `cargo test
--workspace` → headless `nsh test`) is an instance of this layer,
replaceable without touching the library.

### 10.1 Entry points: ordinary Rust APIs, no test-only surface

*Settled:* the library exposes **no test-only API** and no
`#[cfg(test)]` hooks in production modules. Tests are ordinary
Rust integration tests written against the public contracts of
§§4–9 — the same pattern the existing conformance and
second-adapter suites already use to prove frozen module
contracts through public APIs only. Simulation assertion/check
helpers, the vector sink, and the virtual clock are ordinary
public APIs of the `simulation` feature (§9.8); the library does
not know which CI provider, editor, build tool, or runner
executes them. This keeps one contract surface for live, test,
and simulation instead of a parallel test surface to drift.

### 10.2 Feedback levels (progressive confidence, not repetition)

| Level | Repo form | Question it answers |
|---|---|---|
| 1. Targeted module tests | `cargo test -p app-model --lib <filter>` (shared `CARGO_TARGET_DIR`; nextest optional) | Do this module’s invariants, evidence codes, and reason mappings hold? Fails in seconds, names the layer |
| 2. Boundary instruments | (a) `scripts/check-boundaries.sh` — static layer/prevention ratchet over sources; (b) scenario + conformance/second-adapter suites in `crates/*/tests/` driving real components across module boundaries via simulation ports (§9) | (a) Are the layer rules intact? (b) Do modules compose per contract under controlled faults/interleavings? |
| 3. Integration | `cargo test --workspace`; ext crate tests; `nsh check` | Do real host adapters (SQLite store, NSH ext, TS facade) satisfy the same contracts the fakes proved? Fidelity rises, not just scope |
| 4. Device validation | `nsh test` (headless real engine); `nsh test --target …` / `nsh package --target …` on device | Does platform behaviour (lifecycle, connectivity, push, persistence) match, with diagnostics running on the target and build identity matching the artifact (§10.3)? |

Compile-time cost is an ecosystem concern the library cannot fix:
targeted package/filter selection, shared build caches (the
README’s `huacnlee/cargo` practice), and incremental builds are
the levers; M9’s contribution is that level-1/2 failures arrive
**localized with evidence**, so retries stop being guesses.

“Boundary scripts” are therefore both kinds: static ratchets over
sources, and executable scenario tests over behaviour. Neither is
recorded verbatim anywhere in the runtime library.

### 10.3 Build identity pipeline

§8.2’s header is only as truthful as its supply chain:

| Field | Supplied by |
|---|---|
| App version | Host compile-time (`env!("CARGO_PKG_VERSION")` in host code) |
| Target/platform | Host compile-time cfg / ecosystem runner (`nsh --target`) |
| Source revision | Build glue **only when it reliably knows a clean revision** (e.g. host build script); otherwise `None` — a dirty/unknown tree must present as unknown, never as a guessed revision |
| Test/scenario identity | Harness/runner (seed + scenario name, §9.2) |

The library stores and compares these opaquely; it never reads
git, environment, or toolchain state itself. A device session with
unknown revision stays explicitly unassociated (§8.2), and
cross-build result comparison is `IncompatibleSessionOrBuild`
(§9.6), not divergence.

### 10.4 Failure categories

Every ecosystem result is categorized; “diagnostic failure” is
never a single bucket:

| Category | Example |
|---|---|
| Build failure | Compilation/linking |
| Test failure | Assertion/invariant |
| Simulation divergence | Re-drive mismatch (§9.6) |
| Diagnostic contract failure | Missing/malformed evidence, wrong codes |
| Integration failure | Host adapter violates its contract |
| Device failure | Platform behaviour differs |
| Diagnostic infrastructure failure | Sink/inspection unavailable |

**Infrastructure failure never masks application failure:** when
evidence or inspection is unavailable, dependent assertions
degrade to Unknown/incomplete (§6), independently evaluable app
assertions still run, and the result fails as *inconclusive with
category*, never as a pass. Stale results (inputs changed since
the run) are an ecosystem freshness judgement over the build
identity + seed + fidelity stamps every result carries.

### 10.5 Structured output boundary

The library returns structured, machine-consumable results —
scenario results (evidence, captures, findings, fidelity,
divergence), feed snapshots with headers/counters (§8.4),
findings (§6) — and **no presentation**: no terminal formatting,
CI annotations, or editor protocol. Rendering belongs to
ecosystem tooling (cargo/CI/editor/NSH tooling, external
debuggers/profilers), which remains independent and replaceable.
External-representation versioning, when outputs are persisted or
exchanged across tools, follows §4.6.

### 10.6 Open questions (Investigation 24)

- Scenario DSL ergonomics vs closures (carried from §9.9).
- Ecosystem choices expressly not library decisions: nextest
  adoption, device-farm/target CI runs, annotation formats.
- Structured export format + versioning trigger when results
  start crossing tool/version boundaries (§4.6).

## 11. Implementation sequencing & first vertical slice (Investigation 25)

### 11.1 Freeze-readiness

| § | Area | Assessment |
|---|---|---|
| §4 | Core contracts | Substantially defined; exact public types are Phase 0 (§11.3) |
| §5 | Plumbing & emission | Mostly defined; per-module draft-then-emit mechanics remain |
| §6 | Analysis | Conceptually defined; rules/lifecycle deferred beyond slice |
| §7 | Inspection | Substantially defined; projection types per module remain |
| §8 | Session & lifecycle | Strongly defined; stamp/id source contracts are Phase 0 |
| §9 | Simulation | Architecture defined; harness is post-slice |
| §10 | Development feedback | Workflow/boundaries defined; mapped to real CI |

Stable constraints for implementation (from §§2–10): three
placements; no diagnostic coordinator/runner; one handle-owned
session core; envelope + typed module detail; post-outcome,
post-lock emission; pull-only bounded inspection; pure analysis;
real components with substituted ports in simulation;
host-supplied build identity; no core persistence/reset; levels,
sampling, and capacity as separate policies; public-contract
tests only.

### 11.2 Decision: complete structural contract, narrow coverage (model A)

**Adopted A over B.** The slice implements the complete *structural*
contract — envelope, stamp group, session header, levels, sink
interface, loss counters (§§4, 8) — with producers only for
command, query, and the sample host. Detail variants for other
modules are added later additively (`#[non_exhaustive]`, §4.2):
that is the designed evolution path, not a temporary contract.
B (plumbing-first, envelope later) is rejected: every producer
would be written against a throwaway shape, converting the first
rollout into compatibility work.

### 11.3 Phase 0 — concrete type layout (proposed, to confirm before code)

`crates/app-model/src/diagnostics/mod.rs` (+ `feed.rs`), re-exported
as `app_model::diagnostics`. Same-crate references from detail
structs to owning-module enums are acceptable (no external
dependency is introduced); hosts in other crates construct only
`Host` details and envelope builders.

| Type | Slice definition |
|---|---|
| `DiagnosticSink` | `fn record(&self, EvidenceRecord)`; `Send+Sync`; impls: `NoopSink`, `BoundedFeedSink`, `VecSink` (test) |
| `DiagnosticsHandle` | Cloneable; wraps `Arc<SessionCore>` + sink. `noop()`, `new(SessionConfig, sink)`, `level()`, `is_enabled()`, `record(draft)` stamps then delegates |
| `SessionCore` | Opaque; owns `SessionHeader`, atomic seq, stamp source + start. `id()`, `header()`, `current_seq()` |
| `SessionConfig` | `{ kind: SessionKind, level: Level, stamp_source: Arc<dyn StampSource>, build: BuildIdentity, id_source }` — level lives in the core (§8.1: fixed per session) |
| `StampSource` | `monotonic_ms() -> u64`, `kind() -> ClockKind`; `RealStampSource` (Instant-based) + `ManualStampSource` (deterministic tests/sim) |
| `EvidenceRecord` | `{ stamp { session_id: Arc<str>, seq, elapsed_ms } (handle-set, producers leave zeroed via draft constructors), module, kind, outcome: Option<Outcome>, reason_code: &'static str, entity: EntityRef, from/to: Option<&'static str>, duration_ms, detail }` |
| `EntityRef` | Grouped optionals (§4.4): operation/attempt ids, claim {token, generation, worker}, scope {namespace, generation}, source event, query label `Option<&'static str>` + ephemeral query instance `Option<u64>` |
| `EvidenceDetail` | `#[non_exhaustive]`: `Command(CommandEvidence)`, `Query(QueryEvidence)`, `Host(HostEvidence)` in slice; other modules additive later |
| `BoundedFeedSink` | Capacity-configured ring; `try_lock` record (rejected counter on contention, atomic outside the lock); `snapshot() -> FeedSnapshot { header, records, received, rejected, evicted, current_seq }` pull API (no publish machinery in core) |

Reason-code stability: additive `code() -> &'static str` on the
query enums (`Availability`, `Freshness`, `Activity`, `Problem`,
`Recovery`, `DataOrigin`) and command outcomes, each exhaustively
matched so new variants fail compilation until mapped — pinned by
tests (§4.3). Query identity: additive default trait method
`Query::identity(&self) -> Option<&'static str> { None }` (static
definition label only; parameterized definitions return their
static label, instances differ by ephemeral id — no allocation, no
parameter leakage, §4.4).

Producer wiring in slice: `CommandExecutor` gains a handle builder
alongside the existing `CommandDiagnostics` trait (kept working;
migration, not breakage) emitting Started/Finished with
rejection/failure `code` already present on those types.
`QueryManager` gains an interior sink slot in `ManagerInner` +
`set_diagnostics(&self, handle)` (§5), emitting publish/defer
drafts collected during the run and emitted after `run_lock`
release. Sample core: one handle at composition; repository and
runtime/refresh points record `Host` evidence; a sample sink
wrapper publishes mapped snapshots into the existing
`DiagnosticFeed` observable so the TS shape is unchanged (§4.6).

### 11.4 Phases and acceptance

| Phase | Deliverable | Exit condition |
|---|---|---|
| 0 | §11.3 confirmed | No type decision left implicit in code |
| 1 | Core contracts + handle | Noop ≡ off; enabled handle stamps correctly |
| 2 | Bounded feed | Ordering, eviction vs rejection counters, header retention verified |
| 3 | Command producer | Evidence matches real outcomes incl. rejection codes |
| 4 | Query producer | Publish/defer transitions match snapshot outcomes |
| 5 | Sample integration | Existing Diagnostics screen shows feed, TS shape unchanged |
| 6 | Boundary tests | Identical app outcomes with diagnostics off/noop/on (§10.2 levels 1–2) |

Acceptance: existing constructors/tests pass unmodified;
opt-in default noop; one shared handle; post-outcome/post-lock
emission; consistent stamp group; rejected ≠ evicted; diagnostics
failure never changes outcomes; codes stable+tested; sample
displays without owning internals; tests use public APIs only.

**Non-goals for the slice** (sequencing, not cancellation — §3
roadmap intact): analysis rules beyond pass-through display,
inspection aggregation, simulation harness, replay, automatic
instrumentation, platform projections, production sinks, sampling,
execution control, any new UI.

### 11.5 Phase 0 verification (against repository code)

Verified before implementation. **Verdict: PASS for Phase 1
(structural contracts only), with adjustments A1–A5 binding
Phases 3–5.** Baseline before changes: `cargo test -p app-model
--lib` — 351 passed.

**QueryManager locking (`query/mod.rs`).** `run_lock` is acquired
at exactly four sites — `run()` (1278), `load_initial_scoped`
(1524), `load_initial_scoped_epoch` (1559), `load_scoped` (1607) —
always as: lock → all `prepare()`s → all `activate()`s collecting
notifications into a local `pending` vec → block end releases the
lock → `notify()` dispatch outside it (frozen semantics, commented
at 1517–1519: listeners may load other queries without deadlock).
`prepare` closures (`Fn()`) run query `execute` under the lock via
`catch_unwind` + `compute_next`; `activate` closures swap state
under the per-query inner lock and return `Option<Notification>`
(`(seq, QueryState, listeners)`). ChangeBus callbacks enter via
`run()` on the publisher thread (1215); the run lock serializes
racing publishers. `dispatch()` additionally guards stale
publications (`seq <= dispatched_seq || seq != latest_seq`, 971):
two racing runs can collect notifications, and the older one is
suppressed *inside dispatch*, after the run lock is released.

**Adjustments from query findings:**

- **A1 — emission point is the notify closure / query methods,
  not prepare.** Drafts collected inside `prepare`/`activate`
  would have to cross the closure tuple types and still emit
  under `run_lock`. Instead: emit from the `notify` closure in
  `observe()` (runs outside `run_lock` at all four sites, with
  `definition` + handle in scope) deriving the draft from the
  activated `Notification` state — no change to
  `matching`/`matching_full` tuple shapes.
- **A2 — emit only on accepted dispatch.** Emit after
  `dispatch()` returns, gated on acceptance, so stale-suppressed
  publications produce no evidence. Requires `dispatch()` to
  return `bool` (`pub(crate)`, internal callers only — additive
  in effect). Emission before dispatch would record transitions
  that never became visible.
- **A3 — slots live on both manager and query.** `begin_refresh`/
  `defer_refresh`/`publish` are called directly on
  `ObservableQuery` (sample runtime does this; they already
  dispatch outside the inner lock, with clear post-dispatch
  points at 1057/1110–1113/863–865) and bypass the manager
  entirely. Design: interior slot in `ManagerInner` (init `None`
  in both constructors; `QueryManager` clones share the `Arc`
  inner, so the composition spine’s `Arc<QueryManager>` sees it —
  no constructor/signature change) **plus** a slot in `ObsInner`
  set via `ObservableQuery::set_diagnostics`; the manager
  propagates its handle to queries at `observe()` and
  retroactively via handle clones stored in `Registered`
  (private struct; additive field). One emission helper serves
  publish/defer/begin paths. Suppressed activations
  (equal-state/token/scope mismatch → `None`) emit nothing in
  the slice — scope-suppression evidence belongs to the
  composition producer (§5), not query.
- **A4 — `VecSink` deferred.** §11.3 listed it as an impl;
  Phase 1 tests use a test-local capture sink. Public `VecSink`
  lands with the bounded feed (Phase 2), avoiding a premature
  public surface. `QueryManager::execute` (one-off reads, 1621)
  emits nothing in the slice by design.

**CommandExecutor (`command/executor.rs`).** `execute()` emits
legacy `Started` at entry (181, no executor-held locks) and
`Finished` after the outcome closure returns (306) — i.e. after
`runtime.transact` has committed or rolled back. Both points are
already post-lock/post-commit safe for handle emission (Started
as a Transition fact, Finished as Outcome). Additive coexistence
is trivial: fields are private, `new()` unchanged, add an owned
`Option<DiagnosticsHandle>` field + consuming builder; legacy
`&'a dyn CommandDiagnostics` keeps working (it currently has no
workspace callers outside its own tests). All existing call sites
use `new()`/`with_scope_authority()` — zero compatibility risk
for Phase 1 (no producer wiring yet).

**Sample feed (`crates/core`, `ext/`, `src/`).** Current path:
`DiagnosticFeed::record` (publish-lock serialized; seq/elapsed
assigned there; ring 200; publishes `Vec<DiagnosticEvent>`
snapshot) ← repository `finish_write` (records *before*
`bus.publish` on success — order preserved by Phase 5 mapping),
`record_query` (per-query execute timing from `core/src/lib.rs`
query definitions), refresh paths in `app/application.rs`
(Started/Finished+duration) and `runtime.rs`, push setters.
Facade `observe_diagnostics` → ext `diagnostics_snapshot` →
`DiagnosticEventData {sequence, elapsed_ms, category, operation,
outcome, duration_ms, changed_keys}` → TS `useDiagnostics` →
page renders `#{sequence} · {category} / {operation}` and
`{outcome} · {elapsedMs} ms`, filters by category equality.

- **A5 — TS outcome mapping is lossy if unchanged.** New outcomes
  (`Deferred`, `Rejected`, `Suppressed`, `StaleIgnored`) have no
  `OutcomeValue` variant (only Started/Succeeded/Failed).
  Phase 5 must choose explicitly: additive `PropEnum` extension
  (page renders outcome verbatim, so it displays automatically;
  types regenerate via `nsh check`) vs lossy mapping into
  `operation`/`reason_code` text. Recommendation recorded:
  extend the union additively in Phase 5; ext converters must
  still copy core fields only (boundary rule 8). Category has no
  such gap (`HostEvidence.category_code` preserves
  query/repository/runtime; app-model `Module` maps to Query for
  command/query producers shown on the sample screen — sample
  policy, decided in Phase 5).
- Sample `DiagnosticFeed` remains the published observable in
  the slice; the Phase 5 sink wrapper maps `EvidenceRecord` →
  legacy `DiagnosticEvent` and publishes through it, so ext/TS
  contracts are untouched except possibly A5.

**Conventions checked:** `scripts/check-boundaries.sh` rules that
touch this work are rule 8 (ext converters copy only), rule 21
(no invented copy on the diagnostics surface), and rule 0
inventories (new `Mutex<Option<…>>` counts only under
`crates/core/src` — app-model slots are outside that metric, but
sample-core wiring in Phase 5 must re-check it). Existing test
conventions: in-module `#[cfg(test)]` suites plus public-API
integration suites in `crates/app-model/tests/` (second-adapter
proofs) — Phase 1 follows both.

### 11.6 Phase 2 completion — BoundedFeedSink

Implemented in `crates/app-model/src/diagnostics/feed.rs`
(re-exported as `app_model::diagnostics::BoundedFeedSink` /
`FeedSnapshot`). No producers wired; sample/TS untouched.

- **Storage:** `VecDeque` ring, capacity coerced to ≥1 (sample
  precedent). Header is a separate immutable field — retained
  and exposed regardless of eviction, never ring-managed.
- **Loss accounting (exact):** `received` = accepted into ring
  (under lock; invariant `received == stored + evicted` at every
  snapshot); `evicted` = accepted records pushed out (under
  lock); `rejected` = arrival drops on `try_lock` contention
  (atomic outside the lock, point-in-time at snapshot read).
  Presented = `received + rejected`. Level-`Off` records never
  reach the sink and consume no sequence (handle-side, §8.4).
- **Concurrency:** `record()` is one `try_lock` — on contention
  it rejects and counts, never blocks. A poisoned lock is
  recovered via `into_inner` on both paths (acceptance resumes
  instead of rejecting forever; proven by test). `snapshot()`
  is pull-only, clones under a brief lock, returns records
  sorted by stamp sequence (acceptance order under concurrent
  producers can differ from stamp order; snapshot contract is
  stamp order), and never mutates feed state. No callbacks,
  subscriptions, persistence, or reset.
- **Tests:** 3 unit (deterministic rejection via held lock,
  poison recovery, handle+feed ordering) + 7 public-contract
  (empty/header, ordering+eviction+header retention, capacity
  coercion, snapshot stability, off-level, concurrent
  invariants incl. strictly increasing snapshot seqs, panic-sink
  isolation). `VecSink` (A4) remains deferred — not needed by
  this phase’s tests.
- **Results:** `cargo test -p app-model --lib` 362 passed
  (351 baseline + 8 Phase-1 + 3 feed unit);
  `--test diagnostics_contract` 9 passed; boundaries ok.
  Phase 2 exit condition (§11.4) met. Pre-existing unrelated
  blocker unchanged: `fetch_sqlite.rs` `PlannerConfig`
  literal missing `fetch_policy` at HEAD (reported, not fixed).

### 11.7 Phase 3 completion — command producer

`CommandExecutor` (`command/executor.rs`) gained an owned
`Option<DiagnosticsHandle>` field + additive
`with_diagnostic_handle(...)` builder. `new()` and all existing
construction patterns unchanged; legacy `CommandDiagnostics`
trait untouched and still fires at both points (proven by test).

- **Emission points (Phase-0-verified):** `Started`
  (`Kind::Transition`, reason `"started"`, no operation entity —
  it does not exist yet and is never fabricated by calling
  `operation_id()` early) at entry, before validation and before
  any executor-held lock; `Finished` (`Kind::Outcome`) after the
  outcome closure returns — i.e. after `transact` committed or
  rolled back. Evidence construction is gated on
  `enabled_for(Light)` (duration timer likewise), so Off/no-handle
  paths construct nothing.
- **Reason codes (stable, from existing typed facts):**
  committed → `"enqueued" | "not_needed" | "already_applied"`;
  rejected → `Rejection.code` verbatim (`"empty"`,
  `"stale_scope"`, …); failed → `CommandFailure.code` verbatim
  (`"local_commit_failed"`, …). Detail: `CommandEvidence {
  command, phase, delivery }`; entity carries the scoped
  operation id once computed and the namespace scope entity.
- **Transaction boundary proven:** with a failing-commit fake
  runtime, the mutation is absent after rollback *and* Finished
  evidence (Failed/`local_commit_failed`) is present — evidence
  describes the established outcome, never an intention.
- **Isolation:** panicking sink → outcome still Committed and
  mutation persisted (handle-level `catch_unwind`, Phase 1).
- **Tests:** 8 new executor unit tests (success, validation
  rejection, rollback failure, already-applied, stale-scope,
  level parity None/Off/Light/Full with identical outcomes,
  legacy coexistence, panic isolation) + 1 public-contract test
  through `BoundedFeedSink` (Started→Finished seqs 0..3 across
  one success + one rejection). Results: lib 370 passed
  (362 + 8); `diagnostics_contract` 10 passed; second-adapter /
  readiness / command-delivery integration suites pass;
  boundaries ok. No new warnings (executor.rs warnings at
  HEAD: unused `CommandFailureKind` import, dead fake fields —
  both pre-existing). Query producers, sample integration,
  legacy-trait removal: untouched per phase scope.
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.8 Phase 4 completion — query producer

Implemented per adjustments A1–A3 (§11.5) in
`crates/app-model/src/query/mod.rs` (+ tests in `query/tests.rs`
and public tests in `tests/diagnostics_contract.rs`). No
constructor or public signature changed except additive
`Query::identity()` (default `None`), `code()` on the six
snapshot enums, `ObservableQuery::set_diagnostics`,
`QueryManager::set_diagnostics`, and `dispatch()` returning
`bool` (`pub(crate)`).

- **Propagation:** manager slot in `ManagerInner` (init `None` in
  the single construction site; clones share the `Arc` inner, so
  the spine’s `Arc<QueryManager>` sees it). `set_diagnostics`
  stores + retroactively applies to registered queries via
  per-registration setter closures (invoked after the registry
  lock is dropped); `observe()` applies the current manager
  handle + static `definition.identity()` label to queries
  registered afterwards. One handle/session everywhere; no
  per-query sessions or sinks.
- **Emission points (all post-lock, accepted-only):** manager
  publications in the `notify` closure (outside `run_lock` at
  all four sites, after `dispatch` accepts); standalone
  `publish()`; `begin_refresh` (reason = activity code); 
  `defer_refresh` (kind Outcome, reason = requested problem
  code, outcome Deferred — note the empty-availability branch
  stores `Problem::None` in the snapshot while the reason code
  remains the requested classification; detail shows the
  resulting snapshot). Publish outcome mapping: no problem →
  Succeeded, deferred problems → Deferred, else Failed; publish
  reason: problem code, else `"empty"`/`"ready"`.
- **Suppression honesty:** equal-state republishes, token/scope
  mismatches, and stale dispatches produce **no** evidence
  (tested: equal-state, `load_initial_scoped(999,999)`, direct
  stale `dispatch` returns `false`). Scoped resets emit nothing
  in this slice (composition producer owns reset/suppression
  evidence later).
- **Identity safety:** label is the static `identity()` string
  only; parameterized definitions contribute their static label
  plus the ephemeral numeric instance id — no parameters or keys.
- **Tests:** 8 new unit (ready/empty+labels, retroactive
  propagation via bus change, standalone begin/defer with data
  retained, suppression ×2, stale-dispatch contract, snapshot
  parity with/without diagnostics, panic-sink publication,
  code pinning) + 2 public (manager→feed ready/refreshing/
  deferred with counters; off-by-default snapshot unchanged).
  Results: query unit 44 passed; lib **378 passed**;
  `diagnostics_contract` 12 passed; second-adapter suites pass;
  boundaries ok. No new warnings (`reset_to_initial` dead-code
  warning is pre-existing). `rustfmt` also normalized a few
  pre-existing long lines in `query/mod.rs` (cosmetic only).
  Sample integration untouched; pre-existing
  `fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.9 Phase 5 completion — sample integration

Sample diagnostics migrated onto the M9 contracts; TS-facing
shape preserved except the additive A5 outcome union.

- **Shared session:** one `DiagnosticsHandle` per `DiagnosticFeed`
  (created in `AppCore::new_with_diagnostics`, wired into the
  `QueryManager` before any query is observed — future-observe
  propagation; retroactive path covered by Phase 4 tests).
  Level `Light` (recording unconditional+bounded as before;
  visibility stays gated once in ext by `debug_assertions`).
  Header build identity is honest: target `OS-ARCH` from
  compile-time consts, version/revision `None` (not reliably
  available to library code — never guessed, §8.2).
- **Feed architecture:** `DiagnosticFeed` now owns a
  `BoundedFeedSink` (capacity = `DIAGNOSTIC_EVENT_LIMIT`, 200)
  behind a publishing wrapper sink: under the pre-existing
  publish lock it records into the bounded sink, snapshots,
  maps to legacy `DiagnosticEvent`s, and publishes the same
  observable as before — one storage system, no second copy.
  The feed observable itself is deliberately never attached to
  the handle (its sink publishing into it would cycle).
- **Host producers migrated:** `DiagnosticFeed::record` now
  builds typed `Host` evidence (operation `&'static str`
  signatures threaded through repository `finish_write`/
  `record_query` and `AppCore::record_diagnostic`); all existing
  call sites keep their ordering — repository records after the
  store write and before bus publication, refresh
  Started/Finished around the fetch, push setters unchanged.
  Query-manager publication evidence now also flows into the
  same feed (labels from new `identity()` impls on the five
  sample queries, matching legacy operation names); offline
  defers additionally surface as Query/`Deferred` events beside
  the legacy Runtime record — additive, semantics preserved.
- **A5 resolved additively, no lossy mapping:** core
  `DiagnosticOutcome` gains `Deferred`/`Rejected`/`Suppressed`/
  `StaleIgnored`; ext `OutcomeValue` gains the same four
  `PropEnum` variants with exhaustive conversion. Page renders
  outcome verbatim, so new values display with no TS change;
  generated `.nsh/types` are build artifacts (not tracked) and
  regenerate on next `nsh check`/build — `nsh check` itself was
  not run in this environment (ext `cargo test` compiles the
  Rust side: ok, 0 tests as before; lockfile version churn from
  that run reverted).
- **Tests:** existing suites pass unmodified incl. the pinned
  legacy assertions (`Query/profile/Succeeded`,
  `Repository/save_profile`, Runtime refresh Started/Succeeded)
  in `core/tests/application.rs`; new unit tests cover
  Deferred/Rejected round-trip, Off feed publishing nothing and
  stamping nothing, and AppCore Off-vs-Light outcome parity
  (identical session snapshots; only the feed differs).
  Results: sample-core 30 passed (lib 9 incl. 6 diagnostics,
  application 5, ports 6, proof 10); app-model lib unaffected
  (378 from Phase 4; one hardening fix: live session-id counter
  is now process-global per the lifecycle precedent, avoiding
  same-tick collisions across feeds); boundaries ok.
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.10 Phase 6 completion — boundary tests (slice gate)

Exit condition (§11.4): identical app outcomes with diagnostics
off/noop/on, proven at the contract level first (per §2
repository roles: `app-model` proof leads, sample is example).

- **Second-adapter proof** (`crates/app-model/tests/
  diagnostics_second_adapter.rs`, new): an independent minimal
  host wires `CommandExecutor` + `QueryManager` to one shared
  handle/`BoundedFeedSink` through public APIs only. One
  scenario (command commit → host bus publication → query
  reload → begin/defer refresh) run as None/Noop/Feed/Panic:
  outcomes and snapshots identical in all modes; on-mode records
  are one session (`boundary-session`), seq-contiguous 0–4,
  modules `[command, command, query, query, query]`, reasons
  `[started, enqueued, ready, refreshing, refresh_deferred]`,
  counters received 5/rejected 0/evicted 0. Capacity-2 variant:
  same outcomes, retained seqs `[3,4]`, evicted 3, header kept.
- **Sample level:** feed ordering/loss at capacity 3 (seqs
  `[2,3,4]`, received 5/evicted 2/rejected 0, header session ==
  handle session, revision honestly `None`) and AppCore
  Off/Light/Full parity over a seeded load→refresh→toggle flow
  (identical snapshots + bookmark result; Light≡Full event
  shapes; legacy Repository/Query events present).
- **Results:** app-model lib 378 passed; `diagnostics_contract`
  12 passed; `diagnostics_second_adapter` 3 passed; sample-core
  32 passed (lib 11 incl. 8 diagnostics, application 5, ports 6,
  proof 10); ext crate compiles/tests ok (0 tests, as before);
  boundaries ok (P-04 known only). `nsh check` **not executed**
  (no `nsh` binary in this environment): TS risk is nil by
  inspection — `OutcomeValue` is only rendered verbatim, no
  exhaustive outcome switch exists in `src/` — but the generated
  union should be confirmed at the next `nsh check` on a
  equipped machine. One test-double defect found & fixed during
  Phase 6 (double-lock deadlock in the new test’s
  `has_applied_operation`; test code only, no product change).
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.
- **Slice gate assessment:** §11.4 acceptance met at contract
  level — constructors/tests unmodified, opt-in noop default,
  one shared handle, post-outcome/post-lock emission, consistent
  stamp group, rejected≠evicted, failure isolation, stable
  tested codes, sample display without owning internals,
  public-API tests only. Remaining §3 capabilities (other
  producers, inspection projections, analysis rules, simulation,
  replay, execution control, production sinks) are post-slice
  rollout, in §3 order.

### 11.11 Sample diagnostics removal — core’s own feed deleted

`crates/core/src/diagnostics/` (the sample’s own
`DiagnosticFeed`/`DiagnosticEvent`/legacy enums and mapping
layer from Phase 5) is **deleted**. Safety was inventoried
first: consumers were only sample-internal call sites, the
facade, the ext converter, and sample tests; the TS-facing
`DiagnosticEventData` shape is unchanged.

Where everything went:

- **Publication moved into the library sink.**
  `BoundedFeedSink` now owns an `ObservableQuery` window
  (`observe()`, born no-data) published on each accepted record
  under its publish lock — the sample wrapper’s exact ordering
  semantics, now reusable by any host. Phase 2’s pure
  try-lock-only recording is amended accordingly: ring
  acceptance remains try-lock/reject-counted; publication adds
  a bounded blocking publish lock (snapshot clone + listener
  dispatch), matching the pre-migration sample feed.
- **Mapping moved to ext** (conversion belongs in the adapter):
  `snapshots.rs` converts `EvidenceRecord` → `DiagnosticEventData`
  directly (category/operation/outcome/changed-keys), with no
  `unwrap_or` defaults (boundary rule 8) and no string fields
  (rule 13). Facade re-exports app-model evidence types under
  the existing `DiagnosticModule`/`DiagnosticOutcome` aliases.
- **Producers speak evidence directly:** repository and
  runtime/push call sites build `Host` evidence via one
  `host_evidence` helper in sample `lib.rs`; the legacy
  `record(category, operation, outcome, keys, duration)`
  adapter and its enum types are gone. Session construction
  (`sample_diagnostic_session_with`: honest header, target-only
  build identity, Light default, capacity 200) is example
  wiring in `AppCore` composition — not a library contract.
- **Tests migrated, coverage kept:** feed ordering/loss,
  off-level no-publish/no-stamp, and Off/Light/Full AppCore
  parity now live in `crates/core/src/lib.rs` tests against
  `EvidenceRecord`; the pinned application-test assertions were
  rewritten to evidence fields (module/labels/codes) with the
  same intent. Results: sample-core 28 passed (lib 7 incl.
  migrated, application 5, ports 6, proof 10); app-model lib
  379 passed; ext compiles (0 tests); boundaries ok —
  including retargeting the rule-0 `release-diagnostics-off`
  candidate from the deleted path to `crates/core/src/lib.rs`
  (recording must stay unconditional there).
- Pre-existing `fetch_sqlite.rs:228` blocker unchanged.

### 11.12 Phase 7 completion — delivery producer

Scope confirmed from §3/§5/§15 before coding: Delivery is the
next rollout producer; §5 row is its contract (claim
won/lost, started, evidence accepted/rejected, certainty
transitions, terminal kind, retry eligibility/exhaustion).
Exit condition follows the §11.4 pattern per producer.

Implemented in `delivery/mod.rs` (+ `Delivery` detail variant
and `DeliveryPhase` in `diagnostics`, additive `code()` on
`ExternalCertainty`/`TerminalKind`/`DeliveryError`):

- **Wiring:** owned `Option<DiagnosticsHandle>` on
  `DeliveryCoordinator` + additive `with_diagnostic_handle`
  builder (existing `with_*` precedent); gated on
  `enabled_for(Light)`; emission only after the relevant
  transaction returns (post-commit/post-rollback, no locks held).
- **Boundaries instrumented:** `enqueue` (enqueued +
  duplicate/invalid rejections), `claim_next`/`claim_specific`
  (claimed on new-token claims only — idempotent same-worker
  re-claim emits nothing, via enabled-only pre-claim token
  read; empty polls emit nothing; scope-stale/store errors
  emit GateRejected/Failed), `attempt`/`attempt_after_initiation`
  via wrapper around the renamed impl (Started transition at
  the mark-committed point, transport not yet run; one Finished
  outcome record per call — completed/already/progress/retry/
  terminal (kind+code read back via enabled-only inspect)/
  user-actionable/started-uncertain/stale-ignored/claim-lost/
  scope-stale/unknown/store), `record_completion`,
  `reconcile_started` (incl. pre-tx invalid-evidence gate;
  worker entity from ExecutorReport provenance), `release_claim`,
  `resume_after_user_action`/`purge_finished` (transition
  records only on `true`). `recover_claim`/`inspect` remain
  evidence-free reads.
- **Semantics:** certainty transitions are evidence, never
  inferred from scheduling outcomes (progress/retry keep
  `Uncertain`; only completion/definitively-not-applied move
  certainty — exactly as the coordinator mutates it);
  terminal detail distinguishes `budget_exhausted` /
  `transport_terminal` / `definitively_not_applied` with the
  terminal `code` as reason. Side-effect terminalizations
  inside claim sweeps (other records) emit nothing this slice.
- **Tests:** 9 new unit tests in `delivery/tests.rs` (happy
  path ordering/codes/certainty/entity, budget-exhaustion and
  definitively-not-applied terminal kinds, progress→recorded,
  reconcile not-applied + already + stale, idempotent-claim
  dedup, enqueue duplicate/invalid, release/resume/purge
  only-on-transition, None/Noop/Feed/Panic outcome parity) +
  1 public test through `BoundedFeedSink`. Results: delivery
  unit filter 43 passed; lib **388 passed**;
  `diagnostics_contract` 13 passed; pre-existing delivery
  integration suites pass unmodified (delivery_second_adapter 6,
  command_delivery_integration 4, durable_command_delivery 13);
  boundaries ok; no new warnings. One test-flow correction
  during development (retained-uncertain re-claim needs the
  declared idempotency policy — product behavior, test fixed).
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.
  No lifecycle/fetch/composition/server-truth producer,
  inspection, analysis, or simulation work in this phase.

### 11.13 Phase 8 completion — lifecycle producer

Scope from §5 row (eligibility/dependency evaluation, attempt
create/claim/fence, supervision action, recovery
classification), confirmed next in §15 before coding. Implemented
in `lifecycle/mod.rs` (+ `Lifecycle` detail variant, additive
`code()` on `WorkState`/`WaitingReason`/`AttemptOutcome`/
`FailureAction`/`LifecycleError`/`RecoveryDecision`):

- **Wiring:** owned optional handle + `with_diagnostic_handle`
  builder on `LifecycleCoordinator` (constructors unchanged);
  emission post-transaction at every boundary below.
- **Boundaries:** `register_work` (created only — source-event
  dedupe redeliveries emit nothing), `evaluate` (only when a
  transition actually persisted, mirroring evaluate’s own
  change-guard; reason = resulting state code, outcome mapped
  eligible→Succeeded / waiting→Deferred / failed→Failed /
  intervention→Deferred), `claim_attempt` (claimed, fencing
  generation in entity via attempt record), `mark_running`,
  `finish_attempt_at` (supervision derived from the *returned*
  record: StayWaiting→`retry_scheduled`, FailWork→`failed`,
  RequireIntervention→`requires_intervention`, evidence-gated
  success→`evidence_required`), `recover` (one Decision record
  per returned decision, post-transaction). Errors at all of
  these emit GateRejected/Failed records with `LifecycleError`
  codes. Excluded, documented: definition registration,
  runtime start/suspend flips, read paths (`work`, `attempt`,
  `dependency_status`, `scope_state`), cancellation
  sub-transitions, `expire_claims` sweep (count-only return,
  like delivery sweeps), and all transfer/scheduling/periodic/
  drain/scope-closure methods (outside the §5 row).
- **Tests:** 6 unit (happy path incl. evaluate-dedup assertion,
  dependency blocked→proceeds, both supervision actions,
  dedupe+claim-error codes, recover decision, None/Noop/Feed/
  Panic parity) + 1 public second-adapter test (compact
  `LifecycleStore` host, shared session, reasons
  `[registered, eligible, claimed, running, completed]`).
  Results: lifecycle filter 72 passed; lib **394 passed**;
  `diagnostics_contract` 13, `diagnostics_second_adapter` 4,
  `lifecycle_conformance` 1 (unmodified); boundaries ok; no new
  warnings (`deps_satisfied` dead-code pre-existing at HEAD).
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.14 Phase 9 completion — fetch producer

Scope from §5 row (admission accept/defer/reject/preempt with
gate named, budget charge, episode finish/cancel), confirmed
next in §15. **Blocker assessment first:**
`fetch_sqlite.rs:228` (`PlannerConfig` literal missing
`fetch_policy`) breaks only that integration target at HEAD
(verified: 2× E0063 on `--test fetch_sqlite --no-run`); the
planner library and its 121 unit tests compile/run, so the
producer is implementable lib-side. It was not fixed here
(unrelated defect) and that one suite remains unrunnable.

Implemented in `fetch_orchestration/{planner,mod,admission,
plan_store,types}.rs` (+ `Fetch` detail variant, additive
`code()` on `FetchClass`/`CancelReason`/`AdmissionDenial`/
`PlanError`):

- **Wiring:** interior slot in `PlannerInner` +
  `Planner::set_diagnostics` (no `PlannerConfig` change — the
  broken-literal lesson applied); drafts collected inside
  `admission_pass` (converted to indexed loop, decisions
  identical — 121 existing planner tests pass unmodified) and
  emitted by the `turn()` wrapper **after** `turn_inner`
  returns (turn gate released; error turns emit only the error
  record, partial-turn drafts dropped — documented).
- **Boundaries:** `engage`, `register`, `turn` (per-candidate
  drafts: admitted / arm-bound & byte-bound remaining-candidate
  deferrals / host-policy deferral / slot·byte-share deferrals
  with named gates / wait-expired terminalization / drive
  denials with typed `AdmissionDenial` / skipped; plus a
  `turn_completed` summary with terminalized/violations/
  preemptions counts), `cancel` (typed `CancelReason`).
  Pre-candidate generation skips (terminal/tombstone/window/
  deps/exhausted/no-trigger) emit nothing: they are per-turn
  re-evaluations with no state transition, and evidencing them
  every turn needs a dedup-state design that must not be
  invented here. Other public entries (scope/session/transfer/
  bootstrap/scheduling surfaces) are excluded this slice.
- **Tests:** 6 unit (engage+register+admitted ordering with
  turn counts, not-engaged error, slot-cap deferral →
  wait-expiry terminalization via max-wait, arm-bound deferral
  of the second candidate, typed cancel, None/Noop/Feed/Panic
  parity) in `fetch_orchestration/tests.rs` using the existing
  harness idioms. Results: fetch filter 127 passed (121 + 6);
  lib **400 passed**; `diagnostics_contract` 13;
  `diagnostics_second_adapter` 4; boundaries ok; no new
  warnings (`evidence_is_refused`/`Claim` dead-code warnings
  pre-existing at HEAD). No public-contract test added via the
  sqlite suite (blocked target); black-box coverage is the
  unit harness above plus Phase 6 second-adapter patterns.
  `fetch_sqlite` blocker unchanged/reported.

### 11.15 Phase 10 completion — composition producer

Scope from §5 row (bootstrap step outcomes, scope-guard
pass/fail, receipt dedupe vs fingerprint conflict, publication
suppressed stale scope, scope-switch invalidation), confirmed
next in §15. Implemented in `composition/spine.rs` (+ additive
`Composition` detail variant, `code()` on `TransitionError`/
`BootstrapOutcome`):

- **Wiring:** interior slot + `Composition::set_diagnostics`
  (propagates to the query manager; per-call delivery
  coordinators in `claim_next_guarded`/`attempt_guarded`
  receive the same handle, so delivery evidence flows under
  the composition session without double-counting guard
  failures — in-tx guard failures surface as delivery records,
  fast-path/initiation-guard failures as composition records).
- **Boundaries:** `begin_scope` (genuine switch vs
  adoption-with-reset distinguished; already-stamped adoption
  emits nothing), `clear_scope`, `rehydrated_handle`
  (slow-path adoption only), `publish_scoped` (suppressed
  only — allowed publications are query evidence downstream),
  `execute` (one record per call: applied enqueued/not-needed,
  receipt duplicate, idempotency reuse, stale scope, captured
  rejection, local-commit failure; pre-tx empty-fingerprint/
  validation/missing-id rejections recorded with scope entity
  only — operation id never fabricated), `begin_bootstrap`
  (begun + baseline fact; fence/stale drops), both finish
  paths (one record per call via wrapper; readiness phases the
  spine drives are represented by these bootstrap records —
  `ReadinessCoordinator` itself stays uninstrumented).
  Construction emits nothing (handle attaches afterwards).
- **Tests:** 5 new tests in `bootstrap_contract_tests.rs`
  reusing its SQLite fixture (scope+execute ordering/dedupe/
  reuse/stale/suppression with exact reason sequence, bootstrap
  begun→ready→stale-rebegin, clear+restart adoption generations
  1→2→3, guarded claim propagation to delivery + attempt-guard
  stale, None/Noop/Feed/Panic parity). Results: composition
  filter 13 passed (8 existing probes unmodified); lib **405
  passed**; `diagnostics_contract` 13; `diagnostics_second_
  adapter` 4; `composition_sqlite` 26 passed; boundaries ok;
  no new warnings. Noted during implementation (not fixed —
  existing-producer constraint): delivery `claim_next`/
  `claim_specific` pre-transaction `ScopeStale` early return
  emits no delivery record (in-tx guard path does); composition
  fast-path fence evidence covers the spine entry points.
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.16 Phase 11 completion — server-truth producer

Scope from §5 row (acceptance, deduplication, conflict,
terminal classification; authoritative outcomes preserved),
confirmed last producer in §15. Implemented in
`server_truth/mod.rs` (+ `ServerTruth` detail variant, additive
`code()` on `HandshakeError`/`AccessError`):

- **Wiring:** interior handle slot + `set_diagnostics`;
  wrapper-around-inner pattern for `receive`/`execute`/
  `suspend`/`resume`/`abandon`/`rotate_generation`/
  `catch_up`/`handshake` — emission only after the inner
  method returns and the serialization lock is released.
  Authority semantics are documented in the mapping itself:
  capture `Accepted` is Deferred (not application), only
  `Applied`/`ReducedApplied` report Succeeded with
  `definitive=Some(true)`, terminal codes travel losslessly in
  `detail.server_code` under a coarse static `"terminal"`
  envelope reason, duplicate presentations are separate
  records (`duplicate=true`), fingerprint conflicts are
  terminal evidence — never inferred success from transport.
  Conflict class is read back (enabled-only) on `receive`.
- **Excluded, documented:** `status`/`snapshot`/`entity`/
  `watermark`/`suspension_challenge`/`canonical_fingerprint`/
  `minimal_tombstone_info` reads, grant/revoke/register_class
  deployment acts, generation seeding/expiry/downgrade admin,
  `deliver_via_server`/`status_evidence` helpers (their
  receiver calls emit via the wrappers), and
  `ClientProjection` checkpointing — client-side local
  projection application is not server authority and must not
  be evidenced as such; it needs its own client-side producer
  design if wanted.
- **Tests:** 5 unit (applied/duplicate/fingerprint-terminal
  with certainty+conflict detail, async accept→suspend→
  invalid-signal→resume→execute→abandon chain, validator
  terminal + future-generation, catch-up/rotate/handshake,
  None/Noop/Feed/Panic parity) + 1 public through
  `BoundedFeedSink`. Results: server-truth filter 33 passed;
  lib **410 passed**; `diagnostics_contract` 14;
  `diagnostics_second_adapter` 4; boundaries ok; no new
  warnings. One wrapper bug found by test and fixed in-phase:
  `rotate_generation` returns the new **revision**, not the
  generation — detail now labels both correctly.
  Pre-existing `fetch_sqlite.rs:228` blocker unchanged/reported.
  **All §5 producers are now implemented** (query, command,
  delivery, lifecycle, fetch, composition, server-truth;
  readiness remains spine-driven via composition bootstrap
  records, ui emits nothing by design).

### 11.17 Phase 12 scope investigation — inspection projections BLOCKED on unresolved §7 semantics

No code was changed in Phase 12. The Phase 12 prompt framed
projections as views over the diagnostic **feed** (filtering/
aggregation over records, eviction representation, multiple
sessions). §7 as written defines something different:
**per-module state inspection** — inherent methods on owning
coordinators/managers returning redacted, bounded,
consistency-labelled projection types beside their owners,
consumed by hosts/harness (and §6 analysis); the feed remains
the separate evidence source, joined only via the `at_seq`
capture-start watermark (§7.2.5). Feed-record filtering is
nowhere defined in §§4–11, and a single feed is single-session
by construction (§8), so “multiple sessions” cannot arise
there. Implementing the prompt’s framing would invent a new
capability; implementing §7 as written still has unresolved
semantics (below). Per the prompt’s own gate, work stops here
for decisions.

**Existing surface vs §7 (inventory):**

| Module | Exists today | §7 gap |
|---|---|---|
| query | `snapshot()` atomic per query; `FinisherSample` | No manager enumeration of registered queries; no `InspectionResult` labelling; data T exposed by design (the query read itself) |
| readiness | `ReadinessSnapshot` payload-free ✓ | No labelling/at_seq wrapper; standalone coordinator has no handle (`at_seq=None` honest) |
| composition | `readiness_snapshot()`, `durable_head()` | No bundle helper (host aggregation per §7.2.1 is decided enough); no labelling |
| delivery | `inspect(op,scope) -> StoredRecord` | **Conflicts §7.2.2:** returns full record incl. `DeliveryIntent.payload`; redacted projection + fate of `inspect()` (breaking change?) undecided |
| lifecycle | `work()`/`attempt()` full records (`payload_ref` only) | No redacted projections, no filter/limit, no labelling |
| fetch/planner | `episode_state()`, `virtual_now()` only | No registrations/episodes/budgets accessor (`PlannerInner` private, §7.1 gap stands) |
| server-truth | `snapshot(principal,scope)` authorized + revision-stamped ✓ | Exposes domain `EntityState.fields` by design — principal-authorized vs §7 redaction tension unresolved |
| command | none (by §7.1 design) | — |
| feed | `BoundedFeedSink::snapshot()` header+records+counters (§8.4) ✓ | Record filtering/aggregation API does not exist and is not in §7 |

**Unresolved questions blocking safe implementation:**

1. Exact `InspectionResult<T>` shape (value/consistency/`at_seq`/
   truncation metadata placement) and consistency enum
   representation — semantics are decided (§7.2.4–5), types are not.
2. Per-module projection fields beyond delivery’s example list
   (§7.2.2): query enumeration?, lifecycle work/attempt fields,
   fetch registrations/episodes/budgets surfaces.
3. Fate of existing unredacted reads (`DeliveryCoordinator::
   inspect` payload, lifecycle full records, server `snapshot`
   domain fields): wrap, deprecate, or classify as
   host-trusted non-§7 APIs — a breaking-change decision.
4. Filter types + bounded defaults per module (§7.2.3 principle
   decided; values not).
5. Snapshot ownership (owned clones vs shared) and inspection
   timeouts against slow store adapters (carried §11 opens);
   freshness display (capture time vs `at_seq` vs revision).
6. Feed-record filtering/aggregation (prompt framing): new
   capability needing its own semantics (filter dimensions,
   aggregation shapes, eviction representation beyond existing
   counters) — not §7, decide separately if wanted.

**Recommended resumed breakdown** (each like a producer phase,
with Phase-0-style type pinning first): 12a `InspectionResult`/
consistency/`at_seq` core types + readiness/composition
labelling of existing snapshots; 12b delivery redacted
projection (+ `inspect()` fate decision); 12c lifecycle
projections; 12d fetch planner inspect accessor; 12e query
enumeration + server-truth snapshot labelling. Feed-record
filtering, if pursued, is a separate numbered decision.

#### Phase 12a decisions — inspection core types & consistency (implemented)

Pinned in `app_model::diagnostics` (additive; no existing API
changed):

- `InspectionResult<T> { value, consistency, watermark:
  Option<CaptureWatermark>, limit: Option<usize>, truncated:
  bool }` — a *successful* inspection only (constructors `new`
  for whole-snapshot reads, `bounded` for collection reads).
  Failure is `Err(InspectionError { module, code })`: small
  typed errors, never an empty successful result; empty
  collections are successful results with empty values.
- `Consistency` with exact guarantees: `WithinTx` (one store
  transaction, no stronger than the adapter provides) /
  `PerModuleAtomic` (one module-local atomic snapshot) /
  `BundleSequential` (sequential reads, torn reads possible) /
  `QuiescentStep` (simulation-only; no live producer emits it).
  Codes: `within_tx`/`per_module_atomic`/`bundle_sequential`/
  `quiescent_step`.
- `bundle_coherence(&[Option<u64>])`: disagreement among
  present stamps → `Incoherent` (dominates); ≥2 present, all
  equal, none missing → `ConsistentPerStamps`; otherwise
  `Unknown`. Matching stamps never prove global consistency.
- `CaptureWatermark { session_id, at_seq }`: captured via
  `DiagnosticsHandle::watermark()` **before** the state read;
  `at_seq` is the stamped-record count at capture start
  (exclusive end: `seq < at_seq` predates capture). It is a
  correlation watermark in that session’s sequence domain —
  never a snapshot revision, never cross-session comparable,
  and unwired inspections report `None` honestly.
- Applied only where scoped: `ReadinessCoordinator::inspect`
  (`PerModuleAtomic`, watermark `None` — standalone is
  unwired) and `Composition::inspect_readiness`
  (`PerModuleAtomic`, handle watermark) / `inspect_head`
  (`PerModuleAtomic` — correcting an initial `WithinTx`
  mislabel found by test: `scope_head` is a direct single-row
  read outside a transaction; store failure →
  typed `store` error). Existing `snapshot()`/
  `readiness_snapshot()`/`durable_head()` unchanged.
- Tests: consistency/bundle/watermark/empty-vs-error/readiness
  unit tests in `diagnostics`, composition labelling tests in
  the bootstrap contract suite (incl. typed store-error via a
  one-shot scope-head failure switch in the test store).
  Results: lib **418 passed**; boundaries ok; no new warnings.
  Remaining §11.17 questions (12b–12e, snapshot ownership,
  timeouts, freshness, feed-filtering decision) stay open.

#### Phase 12b decision gate — fate of `DeliveryCoordinator::inspect()` (awaiting approval, no code changed)

`inspect(op, scope) -> Result<Option<StoredRecord>, _>` returns
the full stored record **including `DeliveryIntent.payload`** —
in conflict with §7.2.2 redaction-by-construction for any
diagnostic use. Caller inventory (grep-verified): production
callers are delivery itself (`recover_claim`, attempt
precheck, Phase-7 terminal read-back) and the lifecycle
delegated adapter (abandon/state/`intent_policy` — the last
needs the full `StartedReclaimPolicy` incl. authority+version);
~30 test call sites in `delivery/tests.rs` (one asserts
`intent.payload`); **no** callers in composition, fetch,
sample-core, or ext. The crate is `publish = false` in this
workspace today, so external breakage cost is currently nil.

Proposed redacted projection fields (from §7.2.2 + record):
operation_id, scope, sequence, attempt_count,
next_attempt_at_ms, completed, certainty, uncertain_since,
claim{token, worker, expires, started}, terminal{code,
exhausted, kind}, user_actionable_code, last_outcome_code,
last_claim_worker, created_at_ms, reclaim-policy-code.
Excluded: `intent.payload` (always). Undecided sub-fields:
`intent.command` (name only), full reclaim-policy enum vs
code-only (lifecycle adapter needs the enum if it migrates),
`last_reconcile_evidence_ref`, `ordering_lane`.

| Option | Compatibility | Security posture |
|---|---|---|
| 1. Preserve + add redacted | Zero breakage; internal callers untouched; two read APIs | Payload stays reachable via public `inspect()` — must be documented host-trusted/non-diagnostic; misuse risk for future diagnostic screens |
| 2. Deprecate + add | `inspect()` compiles with deprecation; internal callers migrate (adapter needs full policy in projection or a crate-private full read); test payload assertion migrates/drops | Intent signalled; payload reachable until removal |
| 3. Replace (breaking) | Signature+return change; ~35 call sites migrate (all in-repo); crate unpublished today so no external breakage proven | Strongest: payload unreachable via inspection surface; single API |

Awaiting explicit approval of an option (and sub-field
decisions) before any 12b implementation.

#### Phase 12b completion — Option 3 implemented (replace)

Approved decision: **Option 3** — `inspect()` replaced by the
redacted projection; no public full-record API remains.
Sub-decisions as approved: `intent.command` (name only)
included; reclaim policy as **code only**; payload,
`last_reconcile_evidence_ref`, and `ordering_lane` excluded.

- `DeliveryInspection` (in `delivery/mod.rs` beside
  `StoredRecord`): operation id, scope, command name,
  created-at, sequence, attempt count, next-attempt,
  completed, certainty, uncertain-since, claim {token,
  worker, expiry, started}, terminal {code, exhausted, kind},
  user-actionable/last-outcome codes, last claimant,
  `reclaim_policy_code` (new `StartedReclaimPolicy::code()`).
- `inspect()` returns
  `Result<InspectionResult<Option<DeliveryInspection>>,
  InspectionError>`: watermark captured **before** the read,
  `WithinTx` (one store transaction), missing = `Ok(None)`,
  store failure = typed `store` error, single-record bounded
  (`limit: None`, `truncated: false`), pull-only, emits nothing.
- Trusted internal path: `pub(crate) inspect_full()` returning
  the full `StoredRecord`. Migrated callers: delivery
  `recover_claim`/attempt precheck/attempt terminal read-back,
  lifecycle delegated adapter (abandon/state/`intent_policy`),
  and all in-crate tests. Integration suites (external crates)
  migrated to the projection (`.value` unwraps); the one
  payload assertion in `durable_command_delivery` now reads
  the test-owned store directly — the public API can no
  longer retrieve payloads, by design.
- Tests: 4 unit (redaction of payload/ref/lane proven by
  seeded-record Debug absence + full metadata presence,
  reclaim code-only incl. authority-id absence, missing-vs-
  store-error, watermark capture-start + read-only) + 1 public
  contract test. Results: delivery filter 48 passed; lib
  **422 passed**; `diagnostics_contract` 15 passed;
  command-delivery/composition-sqlite/delivery-second-adapter/
  durable/server-truth integration suites green unmodified in
  behavior; boundaries ok; no new warnings. Pre-existing
  `fetch_sqlite.rs:228` blocker unchanged/reported.

#### Phase 12c completion — lifecycle redacted projections

Option-3 pattern applied (as approved for delivery in 12b):
`work()`/`attempt()` demoted to crate-private
`work_full()`/`attempt_full()`; new public
`inspect_work`/`inspect_attempt`/`inspect_dependency_status`/
`inspect_scope_state` return `InspectionResult` (`WithinTx`,
watermark captured before the read; missing = `Ok(None)`;
store failure = typed `InspectionError`, never empty success;
single-record bounded, `limit: None`). `dependency_status`
already returned redacted pairs and is unchanged underneath.

- **Projection fields:** work — identity, definition
  id/version, durability, state, waiting reason, dependencies,
  source event, declaration/ownership generations, execution
  scope, obligation owner, validity scope+generation,
  delegated module/worker + delegation generation, detached,
  transfer {stage, generation}, scheduling status+generation,
  periodic anchor, next-due, retry-not-before, data revision.
  Attempt — identity, executor, ownership generation, state,
  outcome, lease expiry, claim instance.
- **Excluded by construction:** `payload_ref`,
  `forwarded_from`, `delegated_operation_id`,
  `delegated_claim_token` (bearer fencing material),
  `scheduling_request_id`, transfer `successor_owner`.
  Proven by seeded-record Debug-absence test (payload ref)
  plus compile-level absence of the fields.
- **Migrations:** internal trusted callers (lifecycle
  `dependency_status`, fetch planner `work_of`/lease check,
  lifecycle delegated adapter already on delivery
  `inspect_full`) use the crate-private full reads; in-crate
  tests migrated mechanically; external suites
  (`lifecycle_conformance` via shared harness,
  `lifecycle_sqlite`, `fetch_sqlite`’s one `work()` site)
  migrated to projection accessors — load-failure assertions
  now check typed `store` codes, same intent. The
  `fetch_sqlite` target itself remains blocked only by the
  pre-existing `PlannerConfig` E0063 (verified: exactly the 2
  pre-existing errors, no new ones).
- **Tests:** 5 unit (redaction+metadata+watermark, attempt
  fencing fields, typed store errors via failing store,
  dependency/scope labelling, Off/Noop/Feed/Panic parity with
  read-only inspection) + public asserts in the second-adapter
  lifecycle test (watermark at stamped count, payload-ref
  absent from Debug). Results: lifecycle filter 77 passed;
  lib **427 passed**; `diagnostics_second_adapter` 4;
  `lifecycle_conformance` 1; `lifecycle_sqlite` 10;
  `composition_sqlite` 26; boundaries ok; no new warnings.

#### Phase 12d completion — fetch planner inspection accessor

Blocker assessment first: `fetch_sqlite.rs:228` breaks only
that integration target at HEAD (lib planner tests run fine),
so lib-side implementation was safe; the target still does
not compile (verified exactly 2× E0063, unchanged) and was
not fixed or worked around.

- **API (additive, on `Planner`):** `inspect_state()` →
  `InspectionResult<FetchPlannerStateInspection>`
  (`PerModuleAtomic`: engaged, owner epoch, virtual now,
  bootstrap window, bytes-this-turn, scope handle identity);
  `inspect_registrations(limit)` →
  `Result<InspectionResult<FetchPlanInspection>,
  InspectionError>` (`WithinTx`: registrations + counters in
  one fenced plan transaction, sorted by seq, total reported,
  `limit`/`truncated` metadata; fenced reads are typed
  `owner_epoch_fenced` errors, never empty successes).
  Watermarks captured before reads from the Phase-9 slot.
- **Redaction:** projections carry identity/class/triggers/
  graph/episode policy/counters only. Excluded:
  `EntitlementBinding` (authority material — proven by seeded
  secret test), session records (entitlement bindings live
  there), waiters/trigger states, internal mint counters and
  evidence-refusal markers. Full `WorkDefinition` represented
  by id+version only. No existing public read was demoted
  (`episode_state`/`virtual_now` expose only enums/values);
  internal planner paths keep full `PlanTx` access untouched.
- **Tests:** 4 unit (state+registration projection with
  watermark/ordering, bounds+truncation incl. limit 0,
  entitlement-secret exclusion via seeded record, empty-vs-
  fenced-error) + 1 public second-adapter test (external
  harness: test clock/probe, seeded secret record, engaged
  state, bounded window). Results: fetch filter 127+4 passed
  within lib **431 passed**; `diagnostics_second_adapter` 5
  passed; boundaries ok; no new warnings. `fetch_sqlite`
  blocker unchanged/reported.

#### Phase 12e completion — query + server-truth inspection

- **Query:** `QueryInspection` projection beside `QueryState`
  (classifications, label, instance, has_data, message_key,
  scope generation, seq/current token — never result data);
  `ObservableQuery::inspect()` (`PerModuleAtomic` via the
  existing one-lock `finisher_sample`) and bounded
  `QueryManager::inspect_queries(limit)` (registration order,
  `BundleSequential`, total+truncation metadata, watermark
  captured before enumeration). Unregistered queries are
  absent from enumeration; unresolved (`Availability::None`)
  is distinct from authoritative `Empty`. Enumeration is
  safe: registration list cloned under the registry lock,
  per-query atomic reads after it drops.
- **Server-truth:** principal-gated `inspect_operation` /
  `inspect_entity` returning redacted projections
  (`ServerOpStateKind`, conflict class, revision/definitive/
  server_code; entity version/tombstone/last_seq only) under
  `PerModuleAtomic` (one inner-lock read). Authorization is
  the existing grant check — ungranted reads are typed
  `revoked` errors, domain field values and fingerprints
  never project. Existing host-trusted reads (`entity`,
  `status`, authorized `snapshot`) are unchanged; diagnostics
  consumers use the new gated projections. `ClientProjection`
  is deliberately not instrumented: its full local cache is
  client state, not server authority (proven distinct by
  test).
- **Tests:** query unit (enumeration bounds/labels/states,
  unresolved-vs-empty, standalone payload redaction) +
  server-truth unit (grant-gated redaction, missing-vs-revoked,
  client-projection distinction, None/Noop/Feed/Panic parity)
  + 2 public (enumeration through bounded feed with payload
  absence; grant-gated operation/entity inspection).
  Results: lib **437 passed**; `diagnostics_contract` 17;
  `query_second_adapter` 2; `server_truth` integration 4;
  boundaries ok; no new warnings. Pre-existing
  `fetch_sqlite.rs:228` blocker unchanged/reported.
  **All §7 inspection surfaces are now implemented**
  (12a core types, 12b delivery, 12c lifecycle, 12d fetch,
  12e query/server-truth; readiness/composition labelled in
  12a). Remaining carried opens: snapshot ownership,
  inspection timeouts, freshness display.

### 11.20 §6 Analysis completion — v1 rule set

Implemented `app_model::diagnostics::analysis`: typed
`Finding`/`SupportRef`/`Unknown`/`Alternative`/`Certainty`/
`TemporalScope`, `AnalysisInput` (evidence window + loss
counters + optional inspections + expected session), pure
deterministic `analyze()` (evidence sorted + deduped by
session seq, findings sorted by code/subject/conclusion,
deterministic `finding_id` = `code:subject:v1`). Rules per
§6.8 matrix: query deferral (evidence-confirmed and
inspection-only Possible with evicted/unavailable unknowns),
delivery uncertain (+Possible alternative), claim-stale
watermark tiers, delivery contradiction (Unknown), lifecycle
waiting (Confirmed), recorded outcomes for server-truth
terminal / fetch denial / command rejected+failed, and
cross-cutting session-mismatch exclusion+finding. No
producer, feed, or inspection contract changes; no severity
field; no registration API (fixed v1 set).

Tests: 9 unit (positive/negative, missing-evidence Possible,
evicted unknown, session mismatch, watermark tiers,
contradiction Unknown, determinism+read-only with shuffled
input) + 1 public end-to-end (manager flow → bounded feed →
analyze → Confirmed deferral finding, input unchanged).
Results: lib **446 passed**; `diagnostics_contract` 18
passed; boundaries ok; no new warnings. Pre-existing
`fetch_sqlite.rs:228` blocker unchanged/reported.

### 11.21 §9 Simulation harness — design investigation (gate, no implementation)

Investigation only (per Phase 12 prompt): no harness code was
written. §9.1–9.9 (Investigation 23) already adopted model A
(application-integrated, real components + substituted ports);
this section pins the remaining design surface against
Shipped Phases 1–12e reality and lists approval decisions.

**Deterministic boundaries that already exist (no prod changes
needed):** all producer cores are synchronous and port-based
(command executor, query manager `run`, delivery/lifecycle
coordinators with host `now_ms`, planner `turn()` over the
`Clock` port, composition spine, server-truth receiver);
`ManualStampSource` (Virtual/Fixed) + `FixedSessionIdSource`
give deterministic sessions (`SessionConfig` fields are
public — a simulation session is constructible today with
kind `Simulation`, id `sim-<seed>`); `BoundedFeedSink` needs
no VecSink (snapshot = evidence window, capacity parameter
drives eviction scenarios); failure injection is test-side
port wrappers (existing idioms: fail-next stores, scripted
executors/probes — zero production hooks); analysis is a pure
public function the harness can call at quiescent points.

**Scenario matrix** (derived §6 v1 rules; setup idioms exist
in unit/second-adapter tests):

| # | Scenario | Trigger | Expected analysis |
|---|---|---|---|
| S1 | Query deferred (manager flow) | producer: Query | `query_refresh_deferred` Confirmed |
| S2 | Deferred evidence evicted (cap-2 feed saturated after defer; inspection shows problem) | Query + feed | Possible + `EvidenceEvicted` unknown |
| S3 | Claim stale, aligned watermarks | Delivery + Readiness inspections same `at_seq` | Inferred `delivery_claim_stale` |
| S4 | Claim stale, torn watermarks (record stamped between captures) | Delivery + Readiness | Possible + `InconsistentBundle` |
| S5 | Delivery uncertain (Unknown outcome) | Delivery producer/inspection | Inferred + Possible alternative |
| S6 | Delivery contradiction (terminal evidence + CertainApplied inspection) | Delivery | Unknown `delivery_contradiction` |
| S7 | Lifecycle waiting (dependency) | Lifecycle producer/inspection | Confirmed `lifecycle_waiting` |
| S8 | Server fingerprint conflict | ServerTruth producer | Confirmed `server_truth_terminal` + server_code |
| S9 | Fetch admission denied | Fetch drive Denied path (idiom to pin in H1) | Confirmed `fetch_admission_denied` |
| S10 | Command validation rejection | Command producer | Confirmed `command_rejected` |
| S11 | Session mismatch (foreign-session records in window) | feed assembly | excluded + Unknown `session_mismatch` |
| S12 | Bundle misalignment, generations equal | inspections across a stamped record | no stale finding (negative) |

**Proposed API (G1/G2/G5 approved; G4 revised below):**
top-level `app_model::simulation` behind default-off
`simulation` feature (§9.8 placement): `SimEnv {
stamp_source: Arc<ManualStampSource>, fetch_clock: Arc<SimClock>,
handle, feed, rng }` (SimClock reads the same stamp source —
single timebase, no drift); `Scenario<W, C> { seed, build,
initial: FnOnce(&mut SimEnv) -> W, steps: Vec<Step<W, C>>,
faults, analyze_with: Option<fn(&W, &[Capture<C>]) ->
AnalysisInspections> }` with `Step::AdvanceTime |
Do{name, FnOnce} | RunUntil{name, FnMut step, condition,
max_steps} | Capture{label, FnOnce(&mut W) -> C}`;
`FaultSpec/FaultPlan` counters embedded in host wrappers;
`run()` → `ScenarioOutput<C> { evidence, captures:
Vec<Capture<C>>, findings, fidelity, divergence }` with
step-panic containment, normalized fingerprint compare, and
earliest-mismatch divergence categories per §9.6. Assertions
stay host-side over structured outputs (no assertion DSL in
v1). Typed captures (revised G4): the host’s `C` is one enum
or struct aggregating every capture point in the scenario
(one variant per capture site); the harness stores
`Capture<C> { label: &'static str, value: C }` in step order
and never inspects `C` — labels drive reporting/divergence,
host-supplied `PartialEq`/compare closure drives capture
equality. No downcasting anywhere; heterogeneous capture
points are variants of the host’s own `C`.

**Gaps / decisions for approval:**

- G1 Step API shape: hybrid enum+closures — **APPROVED** (unchanged).
- G2 Placement/feature: `simulation` feature + top-level module — **APPROVED** (unchanged).
- G3 Identifier determinism (revised; approval pending): full
  inventory of minting sources in `app-model` —
  *host-supplied or pure renderings (already deterministic):*
  work/attempt/operation ids (host params), `registration_id`
  / `deterministic_work_id` (pure renderings), delivery claim
  tokens (`{op}#{attempt_count}`), planner attempt ids
  (persisted `attempt_id_counter` in `BudgetCounters` —
  deterministic given same initial store), server incarnation
  (in-memory counter from 1; never projected), session ids
  (`FixedSessionIdSource("sim-<seed>")` in sim).
  *Internally minted, value surfaces in outputs:*
  lifecycle `instance_id` (`pid:global-seq:SystemTime`,
  appears only as `claim_instance` in attempt inspections) →
  **deterministic injection** via additive
  `LifecycleCoordinator::with_instance_id` builder (H0; the id
  is otherwise arbitrary unique-per-coordinator and compared
  only for equality within a run — semantics unchanged).
  *Internally minted, never in outputs (verified):* planner
  epoch id (`mint_epoch_id(pid, nanos)` at engage re-anchor;
  equality-only fencing, absent from evidence/projections),
  readiness token issuer (private, unprojected).
  *Cannot reasonably be made deterministic:* query instance
  id — process-global static counter is load-bearing (the
  thread-local listener registry is keyed by it alone across
  managers). **Sole documented normalization field:** mapped
  by first-appearance order in compare/fingerprint; labels,
  counts, and ordering still catch behavioral divergence.
  No production identifier semantics change.
- G4 Typed captures (revised; approval pending):
  `Scenario<W, C>` + `Capture<C>{label, value}` as above —
  no `Box<dyn Any>`, no downcasting, harness never inspects
  `C`; capture equality via host `PartialEq`/compare closure
  supplied to the divergence compare.
- G5 Analysis assembly: final-capture closure at quiescent
  end + public `analyze()` for mid-scenario checks — **APPROVED** (unchanged).
- G6 Fetch Denied scenario idiom: pin from existing planner denial setups during H1 (no design blocker).

**Recommended implementation phases:** H0 prerequisite —
additive `LifecycleCoordinator::with_instance_id` builder +
determinism test (G3 injection); H1 core runner/env/faults/
compare/fingerprint + typed captures + S1/S3/S5/S7/S10/S11;
H2 fetch + eviction scenarios S2/S4/S6/S8/S9/S12; H3
replay/determinism proofs (same-seed rerun equality incl.
injected instance ids, divergence reports, query-instance
normalization proof) + public second-adapter scenario suite.
**Design-gate exit (revised):** approval of revised G3+G4
(G1/G2/G5 already approved; G6 pinned in H1) authorizes H0;
until then no harness code.

**H0 completion (implemented):** additive
`LifecycleCoordinator::with_instance_id(impl Into<String>)`
builder. Investigation confirmed `instance_id` is used only
as an equality discriminator (stamped onto claims;
own-vs-foreign comparisons in `recover()`/`runtime_suspended`
sweep) — never parsed or ordered — so injection changes no
execution semantics provided supplied IDs are unique among
co-active coordinators in one identity domain (documented on
the builder). Default minting (`pid:global-seq:SystemTime`)
unchanged; no simulation dependency in the normal lifecycle
implementation. Tests: same explicit ID ⇒ identical
`claim_instance` in the public attempt projection across two
independent coordinators; different IDs distinguishable;
default construction still mints independent identities;
own-vs-foreign recovery discrimination preserved under
injected IDs (same-ID recovery skips own live attempts,
foreign-ID recovery interrupts exactly as default-minted).
Results: lifecycle filter 82 passed; lib **450 passed**;
`lifecycle_conformance` 1 passed; boundaries ok. Query
instance IDs untouched (documented normalization field
stands); H1 remains separate.

**H1 completion (implemented):** `app_model::simulation`
behind default-off `simulation` feature (no new dependencies;
module absent from default builds — lib without the feature
stays at 450 tests, with it 460). `SimEnv` wires one
`ManualStampSource` (Virtual) to both the `Simulation` session
(`sim-<seed>`, `FixedSessionIdSource`) and `SimClock` (fetch
`Clock`) — single timebase; `AdvanceTime` moves only that
timebase and never runs work (pinned by test). Typed
`Step::{AdvanceTime, Do, RunUntil, Capture}` over host
`Scenario<W, C>`; captures are host-typed `Capture<C>` in step
order, never inspected or downcast by the harness. Runner
contains step panics by name (`ScenarioFailure::StepPanicked`),
enforces `RunUntil` budgets, binds the current step for the
declarative `FaultPlan` (host wrappers consult
`before_call(target)`; occurrence/activation semantics pinned;
never-fired specs are reported in `unused_faults`), and calls
the existing public `analyze()` at the quiescent end with the
bounded-feed snapshot (header session as expected session) and
the host `analyze_with` assembly. Clock fidelity is derived
by the runner from the stamp source; other dimensions are
host-attested with honest defaults (identity `LiveMinted`
unless the host attests `Seeded`). Compare/fingerprint (§9.6):
categories `MissingEvidence` / `OrderMismatch` /
`ContentMismatch{fields}` / `InspectionMismatch{label,fields}`
/ `IncompatibleSessionOrBuild` (session/build checked first);
the sole normalization is query-instance first-appearance
ordinal mapping plus session-id role replacement in evidence
stamps and finding support (revised G3); FNV-1a fingerprint
over header + normalized evidence/findings/counters +
host-rendered captures. Scenario proofs (public APIs only,
`tests/simulation_harness.rs`, feature-gated): S1 query
deferred → Confirmed; S3 claim stale aligned watermarks →
Inferred with no unknowns; S5 delivery uncertain → Inferred +
Possible alternative; S7 lifecycle dependency waiting →
Confirmed; S10 command validation rejection → Confirmed
(evidence-only analysis); S11 foreign-session record in the
sim feed → excluded + `session_mismatch` Unknown. Core unit
tests (10): RNG determinism, fault occurrence/activation and
wrapper firing, AdvanceTime-without-work, RunUntil success and
budget failure, panic containment (message extracted from the
boxed payload — coercing to `&(dyn Any)` first loses the type
id), fidelity derivation/weakest-dimension, normalization
equality, and all five divergence categories. Results:
feature lib **460 passed**; default lib **450 passed**;
`simulation_harness` **6 passed** (0 without the feature, as
gated); `diagnostics_contract` 18 and
`diagnostics_second_adapter` 5 unaffected; boundaries ok.
No production-code changes beyond the feature-gated module,
its Cargo feature, and the `lib.rs` gate. H2 (fetch +
eviction scenarios S2/S4/S6/S8/S9/S12) remains a separate
phase on explicit instruction.

**H2 completion (implemented):** remaining scenarios
S2/S4/S6/S8/S9/S12 in `tests/simulation_harness.rs` (12
scenarios total with H1), public APIs only, no rule/producer/
`AnalysisInspections` changes and no fabricated-record tests
(approved D1–D4). Compatibility investigation resolved the
S8/S9 premise: §6.8/§11.20 already record both rules
implemented and the producers emit exactly their preconditions
— the gap was zero test coverage, now closed by real-producer
scenario proofs asserting the Confirmed findings. S2:
capacity-2 feed saturated *past* the deferral record (host
records seq 3–4; counters received 5/evicted 3) → inspection-only
Possible + `EvidenceEvicted`. S4: S3 setup + one stamped record
between captures (at_seq 2 vs 3) → Possible + `InconsistentBundle`,
subject generation 2. S12: same torn bundle, generations equal
(1==1) → no `delivery_claim_stale` (findings empty). S6:
Applied capture (CertainApplied) → purge → re-enqueue → Terminal
`boom`; earlier capture assembled with later Failed evidence →
single Unknown `delivery_contradiction` (inconsistent assembled
inputs, never a current-state claim). S8: apply/duplicate/
conflict receives → terminal Failed record (`fingerprint_mismatch`,
definitive, RejectOnConflict), inspection still Applied@rev1,
single Confirmed `server_truth_terminal:op1:v1`. S9: engage →
register Manual/Foreground → suspend runtime → notify → turn →
`runtime_suspended_denied` GateRejected (no admitted/not_engaged
records), planner-state/registration captures, single Confirmed
`fetch_admission_denied`. Results: harness **12 passed**;
feature lib **460 passed**; default lib **450 passed** (harness
gates to 0 tests without the feature); `diagnostics_contract`
18 + `diagnostics_second_adapter` 5 unaffected; boundaries ok.
H3 (replay/determinism proofs + second-adapter scenario suite)
not started; remains a separate phase on explicit instruction.

**H3 completion (implemented):** replay/determinism proofs
and fidelity proofs in new `tests/simulation_second_adapter.rs`
(9 tests, public APIs only, feature-gated) plus one defect fix
in `compare()` (below). Real double-runs of a query scenario:
evidence seqs/elapsed, counters, findings deterministic;
raw query instances genuinely differ across runs while
normalized `compare`/`fingerprint` agree (capture closures
exclude only the query-instance field — revised G3 sole
normalization); host-side `analyze()` recomputation equals
runner findings exactly. Changed build → `IncompatibleSessionOrBuild`
(+fingerprint differs); changed initial input → ContentMismatch
at index 0; changed step timing → ContentMismatch
`stamp.elapsed_ms`; dropped step → `MissingEvidence`; real
host-record reorder → `OrderMismatch`; findings-only divergence
→ ContentMismatch `findings`; inspection divergences carry
capture labels, evidence stage precedes captures (earliest).
Two-query identity test: deferring the other query still
diverges (`entity.query_instance` at the refreshing record) —
normalization preserves relationships, hides nothing. Fault
plan: fired fault diverges (InspectionMismatch + fingerprint);
unfired plan change leaves the trace equal but stays visible
via `unused_faults` (trace equality ≠ scenario identity).
Fidelity: each single-dimension weakening of the strongest
report breaks determinism and names itself weakest; defaults
stay honestly LiveMinted; repeated runs report identical
fidelity (no silent upgrade); attested-Uncontrolled preserved
while clock stays runner-derived. Second adapter: independent
weather host (own source/query types, no sample coupling)
proving SimEnv determinism (one shared timebase, seeded RNG),
handle+feed integration, typed captures, analysis assembly,
repeated-run comparison. Defect fixed: `OrderMismatch`
detection previously compared whole records including
positional `stamp.seq`, unreachable for real recordings
(proven by the real reorder test); detection now compares
records modulo positional seq (elapsed retained — a reorder
that also moved virtual time remains content divergence).
Results: second-adapter **9 passed** (stable across 3 runs);
12 scenarios + feature lib 460 + default lib 450 unaffected;
`diagnostics_contract` 18, `diagnostics_second_adapter` 5;
boundaries ok; no warnings from new code. No producer or
analysis-semantics changes; H3 rollout complete — replay/
execution-control/host integrations (§3 layers 2–3) remain a
separate phase on explicit instruction.

### 11.22 Phase 0 re-confirmation (post-rollout, Investigation 25 restart)

Fresh verification against the current codebase before any
further implementation phase (no code changed). Verdict:
**contracts hold; no producer/locking drift found.** The
remaining rollout is §3 layers 2–3 (host/ecosystem-owned by
design) plus the gaps below.

**QueryManager locking/registration — confirmed.** `run_lock`
at four sites (`run` + three scoped variants): all `prepare()`s,
then `activate()`s collecting into a local pending vec, lock
released, `notify` dispatch outside. A1 shipped exactly as
adjusted (emission in the `observe()` notify closure deriving
drafts from the activated `Notification`); A2 shipped
(`dispatch() -> bool` at `query/mod.rs:1209`, emission gated on
acceptance — stale-suppressed publications leave no evidence);
A3 shipped (slots in `ManagerInner` + `ObsInner`, retroactive
propagation at `observe()`, `Registered` carries the setter
closure). Registration is append-to-`Vec` (deterministic
registration order, load-bearing for replay determinism) with
`unregister` by id. `QueryManager::execute` (one-off reads)
still emits nothing (A4, by design).

**CommandExecutor — confirmed.** Started emitted at entry with
no executor locks held; Finished after the transact outcome
(rollback or commit) — post-lock/post-commit as §11.5 recorded
(current `executor.rs` ~223–235 / ~370–398).
`with_diagnostic_handle` is additive; legacy
`CommandDiagnostics` trait + `with_diagnostics` builder retained
with zero callers outside executor tests. All construction
sites use unchanged `new()`/`with_scope_authority()`. No
sample-core call sites exist (sample commands do not flow
through `CommandExecutor`; the producer is proven via
second-adapter/harness suites) — design fact, not drift.

**Core types vs §11.3 — hold with recorded deviations.**
`enabled_for(level)` supersedes the proposed `is_enabled`;
`FeedSnapshot { header, records, counters }` supersedes the
flat sketch; `VecSink` (G-b below) never shipped;
`BoundedFeedSink::observe()` publication was added when sample
diagnostics were removed (recorded in the Phase 5ff records).

**Sample wiring — confirmed current.** One Live session
(handle + bounded feed, Light) built in `crates/core/src/lib.rs`
(`sample_diagnostic_session`), repository records `Host`
evidence, query diagnostics wired at composition
(`lib.rs:231`); ext converter (`ext/nsh-sample-native`) maps
feed records to `DiagnosticEventData`. A5 is done Rust-side:
`OutcomeValue` covers Deferred/Rejected/Suppressed/StaleIgnored
exhaustively (`snapshots.rs:349-357`).

**Gaps (all pre-known or newly confirmed, none blocking):**

- G-a TS generated types cannot be regenerated here (`nsh`
  unavailable): the generated `OutcomeValue` union may still
  lack the new variants until the next `nsh check`. Ext Rust
  side is complete; sample TS consumes outcomes verbatim.
- G-b `VecSink` from §11.3 never landed; superseded by
  `BoundedFeedSink` snapshot + test-local capture sinks
  (simulation decision §11.21). §11.3 text is historical.
- G-c `QueryManager::execute` one-off reads emit no evidence
  (A4 by design) — a coverage limit for hosts using it.
- G-d **Completed (build-identity slice, `crates/core` only).**
  `honest_build_identity()` now supplies `app_version` as
  `Some(env!("CARGO_PKG_VERSION").to_string())`; `target`
  remains populated (compile-time `os-arch`); `source_revision`
  remains `None` (honest unknown, never guessed, per §10.3).
  The sample session-header test asserts `app_version ==
  Some(env!("CARGO_PKG_VERSION"))`, target present, and
  `source_revision == None`. Verification:
  `cargo test -p sample-core` — 28 passed, 0 failed;
  `bash scripts/check-boundaries.sh` — passed (known P-04
  only). No `app-model`/execution-control/export/sampling/
  metrics changes.
- G-e Recorded deliberate limitations unchanged: delivery
  pre-transaction `ScopeStale` emits no record; fetch
  generation-skip admissions emit nothing; `ClientProjection`
  uninstrumented; server `entity()`/`status()` ungated
  host-trusted reads.

**Boundary/integration layers already largely exist:** static
ratchet (`scripts/check-boundaries.sh`, ok), conformance +
second-adapter suites, workspace suite green (593 passed
after the `fetch_sqlite` fix). `nsh check` remains blocked
only by binary availability (G-a).

**Next (awaiting explicit instruction):** no further slice
proposed. Layers 2–3 design items (cooperative execution-
control ports, structured export format/versioning, sampling
policy, metrics stream) stay gated on a concrete consumer
need.

## 12. Invariants (summary)

1. Diagnostics never affect application behaviour, decisions, or
   outcomes — at any level, with any sink, including a failing one.
2. One shared handle per session; handle stamps sequence/elapsed;
   loss is counted and visible; absence of evidence proves nothing.
3. Emission only after outcomes are established (post-commit,
   post-lock); sink never calls back into producers.
4. Evidence is typed; cross-module language is the small envelope;
   stable codes are contracts; no raw errors, payloads, or secrets.
5. Production footprint is contracts + null/light sink; heavy
   capabilities are opt-in modules, absent unless composed in.
6. Inspection is pull-only, redacted by construction, bounded,
   consistency-labelled, and error ≠ empty.
7. UI/presentation is host-owned; `ui` module itself emits nothing.
8. Simulation consumes the same contracts; its nondeterminism
   quarantine (§3) is explicit, and live-vs-sim consistency claims
   differ honestly (§7.2.4).
9. Analysis is pure and deterministic over supplied inputs (§6):
   no store access, no mutation, no remediation; certainty is
   labelled and “insufficient evidence” is a first-class result.

## 13. Migration shape (sample app)

1. Add `app-model::diagnostics` contracts (§4) + null/vector/
   bounded sinks; sample `DiagnosticFeed` becomes a host mapping
   over the bounded sink (TS snapshot unchanged).
2. Wire producers (§5 table) starting with command (existing
   precedent) and sample-core host points (repository, runtime
   refresh, connectivity/push), then query defer/publish.
3. Add per-module inspection projections (§7), planner accessor
   included; host diagnostics screen pulls sections on demand.
4. Analysis (§6), then deterministic simulation harness over the
   ports (P-12 research §10 layout), as separate investigations.

## 14. Open questions (carried, not silently decided)

From contract semantics (Investigation 18):

- Light level detail retention: none, or a minimal subset?
- `EntityRef`: flat vs grouped typed references (leaning grouped)?
- External representation: exact compatibility boundary and
  mapping tests; versioning trigger for persisted/exported records.
- Multiple sinks: composition inside the handle or outside it?

From inspection semantics (Investigation 19):

- Snapshot ownership: independently owned projections vs shared
  immutable snapshots where safe?
- Inspection timeouts when a store adapter is slow/unavailable —
  inspection must not block application-critical execution
  indefinitely (note: store tx reads share the adapter’s locks;
  this interacts with §5 no-callbacks-under-lock on the read side).
- Bundle composition helper at the spine, or wholly host-owned?
- Freshness display: capture time distinct from `at_seq`/revision?
- Harness assertions: consume projections directly or via a
  separate assertion abstraction?

From plumbing (Investigation 17):

- QueryManager/Planner emission capture cost under their locks
  (draft-then-emit allocation); sink-slot initial values during
  construction (e.g. composition rehydration must not emit
  spuriously).

## 15. Next steps

1. **Phases 0–11 complete** (§11.5–§11.16): slice gate passed
   and **all §5 producers implemented** (query, command,
   delivery, lifecycle, fetch, composition, server-truth).
   **Phase 12a complete** (§11.17 decisions): shared
   `InspectionResult`/consistency/`at_seq` types pinned and
   applied to Readiness + Composition snapshots only.
   Remaining inspection breakdown, each on explicit instruction:
   12b delivery **complete** → 12c lifecycle **complete** →
   12d fetch **complete** → 12e query/server-truth **complete**
   (§11.17). Next steps thereafter, each on explicit instruction:
   analysis rules (§6) **complete** (§6.8, §11.20) → simulation
   harness (§9) **design approved, H0–H3 complete** (§11.21;
   G1–G5 approved as revised, lifecycle instance injection,
   simulation core, all twelve scenarios, replay/determinism
   proofs and public second adapter shipped) → Phase 0
   re-confirmation complete (§11.22; contracts hold, gaps
   G-a–G-e recorded) → G-d build-identity slice **complete**
   (`crates/core` only; §11.22) → replay/execution-control/host
   integrations (§3 layers 2–3, gated on a concrete consumer
   need; no slice proposed).
   Outstanding (unrelated): confirming the generated TS
   `OutcomeValue` union at the next available `nsh check`
   (`nsh` unavailable here; ext Rust side complete).
   G-d verification: `honest_build_identity()` supplies
   `app_version = Some(env!("CARGO_PKG_VERSION"))`; `target`
   remains populated; `source_revision` remains `None`.
   `cargo test -p sample-core`: 28 passed, 0 failed.
   `bash scripts/check-boundaries.sh`: passed (known P-04
   only). (The pre-existing `fetch_sqlite.rs` `PlannerConfig`
   `fetch_policy` compile blocker was fixed earlier: both
   literals gained `fetch_policy: None`; full workspace suite
   green, 593 passed.)
