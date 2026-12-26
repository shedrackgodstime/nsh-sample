# Module 6 Boundary Investigation — Server-Side Truth & Receiver Contract

**Status: investigation only.** No API design, no code. This document
establishes, from the frozen tree at `68fe6c4` (Modules 1–7 core tier
pushed), exactly what the existing delivery lifecycle already proves,
what it merely assumes about a receiver/server, and where
responsibility transfers between them. It is the input to the
invariant-specification phase that follows.

Boundary rule for the whole M6 effort: **frozen M4/M7 contracts are
not reopened.** The delivery lifecycle is treated as existing
evidence. Anything below that reads as a gap is a gap in the
*receiver/server side*, not a defect to repair in the client modules.

Normative basis: `client-server-truth-contract.md` rev. 3 (M6),
`composition-contract.md` (M5), `client-lifecycle-contract.md` rev. 5
(M7), and the final/targeted audits (`module7-final-audit.md`,
`module7-delta-audit-5.md`, `module7-delta-audit-6.md`).

## 1. What is already proven (client side, frozen)

The delivery layer (`crates/app-model/src/delivery/mod.rs`) proves,
under two independent adapter test suites (in-memory `FakeStore` /
`VecStore`, durable SQLite ×2) and six audit rounds:

| Guarantee | Evidence |
|---|---|
| Stable scoped identity: retries resend the same `(RecordScope, operation_id)`; scope is structured, never parsed from strings | `RecordScope` enum; intent immutable after enqueue (`delivery/mod.rs:77-85`) |
| Started-marking before transport; a started attempt re-run returns `StartedUncertain` without invoking transport | `attempt_inner`/`mark_started`; shipped tests |
| Certainty axis independent of scheduling disposition: only evidence moves `ExternalCertainty`; `Terminal` proves nothing external | 2F; audit-6 B2 verification |
| Fail-closed reclaim gate for started/uncertain records; idempotent reclaim only under a *declared* downstream guarantee | `StartedReclaimPolicy` registry — **host assertion**, see §3.1 |
| Completion evidence unfenced by claim token, fenced only by certainty contradiction; non-completion token-fenced; completed records mutation-free | audit-6 (B2 a–f) |
| Reconcile binds evidence by generation (`attempted_generation == attempt_count`), replay identity (`evidence_ref`), and source (ExecutorReport ⇒ live matching claim; NotApplied ⇒ DownstreamStatus only) | audit-6 (m2 a–d) |
| Scope fencing client-side: stale namespace generations rejected at claim/attempt in guarded adapters and the spine | `guard_scope_typed`, spine head guard (standalone default is `AllowAllScopeAuthority` — a host obligation, §3.6) |
| Terminal provenance durable (`TerminalKind` ×3), fail-loud codecs, conservative migration | audit-5/6 (B1, M1–M3) |
| Lifecycle delegation: durable intent before module claim, policy cross-check from the M4 record, retire honesty | audit-5/6 (M4/N1) |

The delivery module's own charter states the boundary in one place
(`delivery/mod.rs:1-10`): *"Host adapters own … transport outcome
classification (including what counts as completion evidence), …
and receiver deduplication."* Everything in that sentence is
currently **assumed**, not implemented, in this repository.

## 2. Responsibility transfer map

| # | Transfer point | Client/delivery side (frozen) | Host transport owns | Receiver/server must own |
|---|---|---|---|---|
| T1 | Intent → wire mutation | Owns immutable intent: `(scope, operation_id, command, payload, ordering_lane)` | Encoding the intent into a wire mutation | Interpreting the mutation per fact class (entity, base version, causal sequence — see §4 gap) |
| T2 | Receiver acceptance | Nothing; assumes atomicity | Carrying the scoped id byte-for-byte, surfacing the outcome honestly | **One transaction: dedupe check + business effect + revision assignment** (§3.1/§3.2) |
| T3 | Evidence issuance & classification | Consumes `TransportOutcome` / `CompletionEvidence` / `StartedEvidence`; binds scope+id (and generation for reconcile) | Classifying wire responses into evidence kinds; presenting only authentic evidence | **Issuing evidence**: `Applied` (+ canonical result + revision, §4), `AcceptedResponsibilityTransferred` only under the dedupe guarantee, stable terminal codes, poison quarantine |
| T4 | Status query | `reconcile_started` consumes DownstreamStatus evidence | Polling path to the server | Answering `unknown \| accepted \| applied \| terminal(code)` for any scoped id within retention (§4, §7) |
| T5 | Catch-up stream | Nothing (no entity catch-up applicator exists; spine bootstrap snapshot apply-or-drop is scope-generation machinery only) | Transport of snapshots/deltas | Revision-ordered log, commit-ordered revision assignment, per-subset snapshots/cursors, access-change signalling (§3.3), tombstone retention |

## 3. Per-area findings

### 3.1 Receiver idempotency — *assumed by declaration, not proven*

- **Delivery assumes:** a declared `(authority_id, version)` in the
  per-coordinator registry means "this downstream dedupes by scoped
  id, so re-execution after `Unknown` cannot double-apply." The
  registry is a host out-of-band assertion (`delivery/mod.rs:435-440`);
  nothing in-repo verifies it. The only dedupe evidence is a
  test-local simulation: `redelivery_after_unknown_uses_same_identity_and_receiver_dedupes`
  (`tests/delivery_second_adapter.rs:156`) dedupes with a `HashSet`
  in the transport closure.
- **Receiver must own:** the guarantee that repeated delivery of the
  same scoped id produces at most one logical effect, *including
  under its own crashes* — i.e. dedupe record and effect commit
  atomically. Two forbidden windows define the design:
  effect-without-dedupe (retry double-applies) and
  dedupe-without-effect (retry is told `Applied` for an effect that
  never happened). Neither window is expressible, let alone tested,
  until a receiver exists.
- **Unproven:** everything on the receiver side of T2.
  `AcceptedResponsibilityTransferred` additionally requires the
  server to durably capture the exact operation in that same
  transaction and surface terminal rejection via a pollable durable
  channel (contract §4) — a server state machine
  (`unknown/accepted/applied/terminal`) that does not exist yet.

### 3.2 Scoped deduplication — *key proven client-side; fingerprint absent*

- **Proven:** the dedupe key shape `(RecordScope, operation_id)` is
  already the delivery record key on every adapter; scope echo is
  checked client-side (`ScopeMismatch` outcomes everywhere).
- **Gap:** `DeliveryIntent` carries **no fingerprint, no entity id,
  no base version, no causal sequence** (fields at
  `delivery/mod.rs:77-85`). Contract §5 ("ids never reused for a
  different payload") and §4 (fingerprint/reuse mismatch is poison)
  therefore cannot be enforced by the intent alone: the receiver
  must store a fingerprint (derivable from command+payload, or an
  explicit field in the wire envelope — an invariant-spec decision)
  at first acceptance and classify reuse-with-different-payload as
  poison-quarantine terminal, never as duplicate, never as new
  operation.
- **Receiver must own:** dedupe store keyed by scoped id, retained
  for the declared horizon (§7), with purge semantics that keep
  post-purge status honest (`unknown` after horizon expiry is only
  safe while client retry/reconcile windows are provably shorter).

### 3.3 Revision ordering & catch-up — *absent on both sides*

- **Proven:** nothing server-side. The only "revision" in `src/` is
  the query snapshot revision (M1) and scope-head data revision
  (M5) — neither is a server revision. There is no accepted-mutation
  log, no per-entity version, no snapshot/delta stream, and no
  client catch-up applicator (checkpoint atomicity, hold/rebase,
  per-subset cursors, pending markers — contract §10 rev. 3 — are
  all unimplemented anywhere).
- **Receiver must own:** commit-ordered global revision assignment
  (rev. 3's core correction: revision assigned *at commit*, never
  pre-commit — a late-committing transaction must not slip past a
  cursor), per-entity version = revision of last modification, and
  the catch-up log in revision order with per-subset access control.
- **Boundary question (for invariant spec):** the catch-up
  *applicator* (checkpoint atomicity, hold/rebase over pending
  intents) is client-side machinery consuming the server stream.
  Whether it lands inside M6 scope or a following client module is
  an explicit decision to record, not an assumption to drift into.

### 3.4 Conflict classification — *client assumes classification; server must perform it*

- **Proven:** the client faithfully implements whatever
  classification the host transport asserts (`Applied`, `Terminal`,
  `DefinitivelyNotApplied`, `UserActionable` each carry the exact
  certainty/scheduling consequences audited in 2F). It cannot
  distinguish duplicate / stale / conflicting / invalid / applicable
  — by design.
- **Receiver must own:** acceptance-time classification comparing
  the mutation's base version against the entity's current version
  under the fact class's conflict class (§10 table), plus
  deterministic validation (poison), plus tombstone-aware deletion.
  The classification outcome must map onto the frozen evidence
  vocabulary — and that mapping has certainty consequences that must
  be decided explicitly. Example: a stale-base rejection under
  RejectOnConflict will never apply *that operation id*; whether it
  is `Terminal` (scheduling stop, certainty unchanged) or
  `DefinitivelyNotApplied` (certainty → `CertainNotApplied`) changes
  what the client may conclude about the *effect*, so it is a
  contract decision, not an implementation detail.
- **Unproven:** conflict classes, base-version comparison,
  tombstones, rejection visibility semantics on the receiver side —
  all of §10 is currently prose.

### 3.5 Evidence authenticity — *consumed, never authenticated*

- **Proven (client-side binding only):** `StartedEvidence` carries
  `(operation_id, scope, attempted_generation, source, observed_at,
  evidence_ref)`; reconcile enforces generation equality, replay
  identity, staleness vs `uncertain_since`, source-variant rules
  (NotApplied ⇒ DownstreamStatus; ExecutorReport ⇒ live claim), and
  certainty contradictions. `record_completion` binds only
  `(operation_id, scope)` — generation freshness is an explicit
  documented non-claim (m3): *"the host/M6 obligation …
  generation-aware ack channels."*
- **Unproven:** `authority_id`, `operator_id`, `evidence_ref` are
  unauthenticated strings. Nothing in-repo proves a
  `DownstreamStatus` assertion came from the authority it names, or
  that an `evidence_ref` is unique across issuers. The delivery
  layer *cannot* fix this — authentication must occur at or before
  the host adapter that classifies transport responses (T3).
- **Receiver must own:** evidence issuance that the client can
  bind: issuer identity verifiable by the consuming side (mechanism
  is per §9 an endpoint declaration — signature scheme, channel
  authentication, or equivalent), scoped-id echo, revision
  inclusion on `Applied` (§4 canonical-result rule), and
  `evidence_ref` uniqueness/replay discipline.

### 3.6 Generation-bound freshness — *client fence proven; server fence absent*

- **Proven:** namespace generations are structured scope; guarded
  adapters and the spine fence stale generations at claim and
  initiation (typed `ScopeStale`, no transport invoked). The dedupe
  key includes the generation, so old-generation operations can
  never collide with new-generation ones.
- **Assumed:** standalone coordinators default to
  `AllowAllScopeAuthority` — with a permissive host authority, the
  client fence is vacuous. The spine/host must supply a real
  authority; this is a documented host obligation, not a guarantee.
- **Receiver must own:** a decision the contract currently leaves
  implicit — what happens when a mutation arrives for a generation
  the server has rotated past? Reject with a typed terminal,
  accept under its own scoped key (forcing the client to reconcile
  visibly), or accept-and-version? Each interacts differently with
  catch-up subsets and §10 rejection visibility. Also unproven:
  evidence freshness for the `record_completion` path (m3) — the
  server issuing generation-bound evidence is necessary but not
  sufficient; a generation-aware ack channel must feed only
  attempt-current evidence into the frozen API.

## 4. The envelope gap (cross-cutting finding)

Frozen `DeliveryIntent` = `(scope, operation_id, command, payload,
ordering_lane, started_reclaim)`. M6 acceptance needs, per mutation:
fact class / entity identity, per-entity **base version**, client
causal sequence (ClientSequenceOrdered), and a **fingerprint**
(§5 reuse detection). None exist as fields. Payload is an opaque
string the delivery layer must not interpret (frozen boundary).
Therefore the invariant-spec phase must decide where the M6
envelope lives — inside the payload by host convention, or in a
transport-level envelope defined by M6 beside the frozen intent —
without modifying the frozen intent shape.

## 5. Proven vs unproven matrix (summary)

| Area | Delivery layer (client) | Receiver/server |
|---|---|---|
| Idempotency | Gate proven; guarantee *declared*, simulated once in a test closure | **Absent** — atomic dedupe+effect tx, ART state machine unbuilt |
| Scoped dedupe | Key shape + echo proven | **Absent** — dedupe store, fingerprint, retention/purge unbuilt |
| Revision ordering | Local sequence only; no applicator | **Absent** — commit-ordered revision, log, snapshots, cursors |
| Conflict classification | Classification consumed correctly | **Absent** — base-version compare, 4 classes, tombstones, rejection mapping |
| Evidence authenticity | Binding rules proven; issuer trust assumed | **Absent** — authenticated issuance, evidence_ref discipline, canonical-result-on-Applied |
| Generation freshness | Spine/guard fencing proven; standalone host obligation | **Absent** — stale-generation acceptance/rejection policy, generation-bound ack channel |

Nothing in the right-hand column is a client defect. It is the
unbuilt half of the contract, previously carried as explicit
non-claims (audit-6 freeze scope; audit §11b/§11c).

## 6. Open questions for the invariant-specification phase

No decisions are made here. Each question is ordered by dependency.

1. **Dedupe transaction:** is "dedupe record + effect + revision in
   one transaction, revision assigned at commit" the atomicity unit
   for every fact class, and what is the receiver's crash semantics
   (which outcomes are durable at each crash point)?
2. **State machine:** server per-operation states and transitions
   (`unknown/accepted/applied/terminal`), including who may issue
   `Progress` vs `AcceptedResponsibilityTransferred` per endpoint
   declaration, and poison quarantine transitions.
3. **Fingerprint:** definition (over what bytes), stored where,
   mismatch disposition (confirm §4 poison⇒terminal), and collision
   handling.
4. **Envelope:** where do entity id, base version, causal sequence,
   and contract version live, given the frozen intent (§4)?
5. **Revision & catch-up:** commit-order serialization point,
   per-entity version derivation, snapshot format, per-subset
   cursor issuance, access gain/loss protocol (full download on
   gain; explicit removal on loss), and whether the client
   catch-up applicator is in M6 scope or a following module.
6. **Conflict mapping:** for each conflict class, the exact
   evidence outcome for applicable / duplicate / stale / conflict /
   invalid — in particular which rejections are `Terminal` vs
   `DefinitivelyNotApplied`, with certainty consequences stated.
7. **Tombstones:** retention floor vs §7 horizon, post-delete edit
   disposition per class.
8. **Evidence authenticity:** issuer authentication mechanism
   boundary (what M6 defines vs what endpoints declare under §9),
   `evidence_ref` uniqueness scope, and canonical-result carriage
   on `Applied` (full state vs versioned delta).
9. **Generation freshness:** server policy for rotated generations;
   the generation-aware ack channel that closes the m3 non-claim on
   the `record_completion` path without changing its frozen API.
10. **Retention alignment:** server dedupe horizon vs client
    receipt retention vs client max retry/reconcile window (§7) —
    who declares the numbers, and what status answers after purge.

Adversarial review (concurrency, crashes at every T2/T3 window,
retries, stale messages, partial failures) follows invariant
specification, *before* implementation — per the agreed working
method. No code is written in this phase.
