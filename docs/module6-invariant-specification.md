# Module 6 Invariant Specification — Server-Side Truth & Receiver Contract

**Status: specification phase, revision round 11 applied.
Twelfth adversarial pass (docs/module6-spec-audit-12.md):
**stable for implementation design**. Implementation follows in
`crates/app-model/src/server_truth/` with its own dispositions
doc.**
Companion to [`module6-boundary-investigation.md`](module6-boundary-investigation.md)
(evidence base) and [`client-server-truth-contract.md`](client-server-truth-contract.md)
rev. 3 (normative prose this specification operationalizes).

**Frozen constraints (non-negotiable throughout):**

1. M4/M7 remain frozen. Nothing here changes client semantics;
   every invariant is checked for compatibility with them (§ per
   question, "Frozen compatibility").
2. `DeliveryIntent` is unchanged. Entity identity, base version,
   causal sequence, and fingerprint live in the M6 envelope at the
   transport/server boundary (Q4), never in the frozen intent.
3. Certainty semantics are authoritative. A server response may
   move client certainty to `CertainNotApplied` **only** when the
   server's own transaction history proves the operation's effect
   was not applied and cannot later be applied under that scoped
   id. Conflict/stale rejections are scrutinized under exactly this
   rule (Q6).

Method: for each of the ten boundary-investigation questions, in
order — invariants, ownership/transaction boundary, concurrency,
crash/recovery, failure/ambiguity, frozen compatibility, host
obligations/non-claims — with concrete counterexamples recorded
against each invariant before it is accepted. Decisions taken are
marked **[DECIDED]**; open points are marked **[UNRESOLVED]** and
collected in §11. Nothing here is an implementation plan.

Terminology fix (used throughout): **scope generation** =
`RecordScope::Namespace.generation` (namespace rotation epoch);
**attempt generation** = delivery claim epoch (`attempt_count` /
claim token); **owner epoch** = composition spine fencing epoch
(frozen M5); **`capability_fence`** = the M6 executor-capability
epoch counter (I6.2) — four distinct epochs, never conflated, and
the fence is never called "generation." Q9 shows why scope vs
attempt generation must never be conflated.

---

## Q1. Dedupe atomicity

**Invariants**

- **I1.1 [DECIDED] Single acceptance transaction.** Dedupe-record
  insertion, business effect application, entity mutation,
  revision assignment (Q5), and per-operation status recording
  commit atomically: all durable or none. The revision is assigned
  *inside* the transaction at commit, never before it.
- **I1.2 [DECIDED] Exactly-once effect under at-least-once
  delivery.** For any scoped id, the effect is applied at most
  once, however many times delivered, including across receiver
  crashes at any point.
- **I1.3 [DECIDED] No evidence before commit.** `Applied` evidence
  is issuable only after the acceptance transaction commits.
  `AcceptedResponsibilityTransferred` is issuable only after a
  transaction durably captures the exact operation (state
  `Accepted`, Q2) — a bare receipt, 202, or send-return is
  `Progress` at best (contract §4).
- **I1.4 [DECIDED] Serializable predicates, one declared domain
  (C-X1).** All acceptance, classification, suspension/resume,
  apply, rotation, and purge/downgrade transactions are
  serializable **with respect to their read predicates** (dedupe
  key, entity version row, causal-sequence state, generation head
  row, capability fence, the presentation-record set for the
  scoped id incl. its bound count, the canonical row identity and
  retention tier read by a presentation transaction, the
  remedy/abandonment authorization state, the ART-enabled flag
  row, the guarantee-class/eligibility flag row, the quiesce marker
  range for the draining class/generation,
  and the snapshot
  revision boundary with its membership set — C-X1/D3-G2):
  predicates are revalidated or
  conflict-detected at commit via conditional writes/key-range
  locks; conflicts abort and reclassify from committed state —
  never blind-write, never answer from aborted or snapshot-stale
  state. "Read inside the transaction" under snapshot isolation
  does **not** satisfy this clause (phantom reads are the
  recurring attack shape, §6/§9 audits). These guarantees are
  claimed within a **single declared serialization domain** per
  endpoint; multi-replica receivers are outside the claim unless
  the replicas share that domain (declared per U12).
  **Read freshness (D3-G1).** Status queries, snapshot reads,
  catch-up tail reads, and evidence issuance are reads inside the
  serialization domain or must carry a freshness proof (revision
  / head value / capability fence snapshot) checked by the
  issuer; a read that cannot prove freshness relative to purge,
  downgrade, rotation, and rebirth boundaries may answer only
  non-definitive outcomes (`Progress`/`Unknown`, definitive bit
  clear). (Stale `Accepted` is safe; stale reads across
  purge/rotation boundaries are not — a lagging replica can
  re-issue a definitive terminal for bytes since re-applied.)
  Read-replica lag bounds are part of the U12 domain declaration.
  **Lock order, precedence & abort liveness (D3-G3/R4-17).**
  **Lock acquisition order is independent of logical precedence:**
  a writing acceptance transaction acquires the head-row predicate
  first (held to commit, I9.2(b)) and resolves dedupe precedence
  under it; a read-only duplicate/status path that takes no head
  lock must carry the D3-G1 freshness proof and write nothing.
  Implementations must declare a single global lock/predicate
  acquisition order across head, ART-enabled flag,
  guarantee-class/eligibility flag, quiesce marker,
  dedupe/canonical, entity, causal, presentation, and fence rows (acquisition order, not
  logical precedence, is what prevents the
  head→canonicals vs canonical→head cycle). The abort-bound
  declaration (U12) states: bound value, load model including
  rotation disposition windows (I9.2(c)) and purge/downgrade/
  presentation churn (I3.2), per-endpoint and per-class
  applicability, and reclassify iteration bounds (R4-15). **The
  host sizes frozen attempt budgets** above bound + declared
  normal attempts; the endpoint declares, the host sizes. The
  alternative to sizing is discharged **only** by
  within-invocation abort retry: the host transport retries a
  serialization abort inside the single frozen attempt without
  recording an outcome per abort, up to a declared within-attempt
  bound, after which the abort is recorded once. Answering aborts
  `Progress`/`Retryable` per attempt does not satisfy the
  alternative (each claim already consumed budget). D3-G1's
  freshness proof must be bound to a domain watermark the issuer
  can check against the primary/head — a replica-issued revision
  alone does not prove freshness vs purge/rebirth on the primary.
  **Watermark strength (R5-6/R6-6/R7-6):** `watermark_seq` /
  `read_seq` are the serialization domain's **commit sequence**,
  advancing on every domain commit (acceptance, capture,
  terminal, presentation, downgrade, purge, rotation, flag
  transitions; the list is exhaustive of commit kinds — abort
  and membership commits advance the sequence without bumping
  the boundary epoch; a restore re-seed is a
  domain-reinitialization act outside this list (I6.2(b)/R9-4)),
  distinct from entity revisions; absent that
  definition the `watermark_seq == read_seq` alternative below
  is deleted. A freshness proof for a definitive answer requires
  that the read's **boundary epoch equals** the primary boundary
  epoch at issuance, with watermark_seq ≥ read_seq obtained
  after the read and at issuance, age ≤ declared bound — or,
  under the commit-sequence definition, watermark_seq ==
  read_seq at issuance. The `≥` inequality alone does **not**
  satisfy this clause (it passes *because* the primary moved:
  purge/rebirth crossings inside (read_seq, watermark_seq] are
  exactly the lie it admits, and it never proves the read is
  current). **Boundary bump set (closed):** the epoch bumps
  exactly on purge/minimal-expiry, rebirth, rotation (head
  advancement), and downgrade commits; presentation insertion
  does **not** bump. The epoch-equality form is sound for
  definitive answers because `Applied`/`Terminal` bases are
  absorbing within an incarnation and only boundary events
  break that absorbency (capability transitions and declaration
  changes affect future derivation, not existing flags).
  **Read-your-writes (R7-6):** the presenter's last committed
  write seq is **derived by the issuer from the primary for the
  authenticated scope principal** (presenter-carried values are
  advisory only). **Scope (R8-4):** this requirement scopes to
  **replica/read-path definitive answers**; primary definitive
  answers issued from committed transaction state in the
  acceptance transaction itself (I6.1 attempt path) are
  discharged by that transaction's serialization and do not
  require principal-derived RYW, including in deployments
  declared without delivery authentication (their read-path
  definitives remain non-definitive-only absent principal
  auth). Read_seq must be ≥ that derived seq where RYW applies.
  A stale or absent watermark permits only non-definitive
  answers (a cached watermark alone proves currency at minting,
  not at issuance — definitive answers may require a fresh
  primary round-trip per query; that consequence is declared,
  not hidden). I2.5 answers
  degrade to non-definitive when the proof is unobtainable
  (primary unreachable), with the I6.1 budget/dead-evidence
  endgame cross-referenced there. **Within-invocation abort retry** is
  host-closure-internal to the single frozen attempt return: the
  abort signal must be **wire-distinguishable** from
  `Retryable`/`Progress` outcomes; the loop is bounded by the
  claim lease and the declared within-attempt bound jointly with
  rotation-disposition duration in the U12 load model, stated as
  the sizing inequality in pacing form: **bound × declared
  per-resend wait ≥ disposition duration** (the per-resend wait is
  a **blocking wait by the host transport inside the closure
  invocation**, not a server hint or poll — R8-4), with the lease
  relationship declared (whether the loop may exceed the claim
  lease, and the reclaim consequence when it does); the product
  form disposition_duration ≤ within-attempt bound × claim
  lease is valid only under that pacing (or hosts size budgets to
  cover recorded-once aborts per rotation attempt, declared);
  a crash
  inside the loop converts the record to started-uncertain
  (frozen semantics) — abort-retry liveness does not survive it,
  and a definitive stranded by reclaim (token change) during
  the loop (expiry without reclaim leaves the token unchanged
  and the landing intact; R8-4)
  lands only via re-presentation/reconcile paths (I6.1).
- **I1.5 [DECIDED] ART eligibility (C-ART-1/D3-H1/H2/H3/R4-4/R4-5).**
  Closed-world rule: the capture transaction must perform **every
  check the executor will ever perform**; the eligibility
  declaration enumerates (i) the closed check list, (ii) the
  **executor/sink identity and version bound to that list** —
  any executor or sink change suspends ART issuance for the class
  until the list is re-enumerated — and (iii) that executor and
  sink are **inside the I1.4 serialization domain**; an
  outside-domain sink check is non-capture-decidable and bars
  ART. The executor must apply the capture decision **without
  re-performing any listed check**; re-performance with fresh
  state (authorization, external reference, expiry) is itself a
  non-capture-decidable condition and bars ART for the class.
  An operation subject to any non-capture-decidable terminal
  condition must not be issued ART. **Version/sequence
  reservation is not a conforming mechanism unless its complete
  state machine (state, visibility, release on
  terminalize/abandon/crash, revision interaction, I1.4 predicate)
  is declared under this clause and shown to compose with
  I5.1/I5.2** — round-2 text gestured at reservation without
  defining it; no conforming async RejectOnConflict/
  ClientSequenceOrdered ART endpoint could be constructed from
  that gesture, and the clause now says so.
  **Non-conforming capture incident (R4-4):** post-ART
  `Accepted → Terminal` is forbidden *because* conforming capture
  makes it unreachable, not by executor fiat, and cannot be
  decreed away after the fact. An executor that discovers a
  non-decidable condition on an ART-recorded operation is
  evidence of a non-conforming capture. The discovering
  executor **must** halt apply for that record, quarantine it,
  and signal the declared non-conforming-capture incident
  surface by which ART issuance for the class stops. The
  incident signal flips a **declared in-domain ART-enabled flag**
  for the class; every ART capture transaction conditionally
  reads that flag in its transaction (held to commit — the
  R5-3 quiesce predicate form). Captures committing before the
  flag flip are the declared race-window residual; captures
  after it are non-conforming. The same flag predicate governs
  executor/sink-version suspension (R6-2). An executor/sink
  version change, and the I10.2 stuck-executor stop, suspend ART
  by flipping the same in-domain ART-enabled flag in a domain
  transaction. **Flip gating (R7-2/R8-2):** the deployment act
  that enables a new executor/sink version (or new fleet state)
  for traffic **completes only after the flag-flip transaction
  commits** (the act is gated on the flip commit, declared in
  the deployment procedure); captures/mints committing before
  that flip commit are the declared race residual — the window
  is the flip transaction's duration, and serving traffic before
  the flip commits is non-conforming, not residual. Flip
  transactions acquire rows in the I1.4 global order. Status/
  redelivery answers for a quarantined record are declared
  (never `Applied`-adjacent `Progress`); the record blocks
  rotation until dispositioned under its declared U10
  retention/rotation consequence, which must name the
  rotation-unavailable outcome (I9.2(c)/R5-3). ART issuance for
  the class stops, already-landed client completions are
  **uncorrectable** (the declaration must say so — "claim void"
  has no retroactive effect on landed certainty), apply is
  forbidden for the quarantined record, and its retention bound
  and rotation consequence are declared under U10. Leaving the
  disposition to executor discretion is not conforming.
  **Composition bans (D3-H3/R4-5):** an ART-issued operation must
  not be UA-suspended (I6.2), rotation-terminalized (I9.2(c)),
  or abandoned (I6.2(f)/I10.2). Endpoints offering ART must drain
  pending ART operations **with quiesce** (I9.2(c)): drain begins
  by atomically quiescing new ART issuance and new capable
  captures for the draining class/generation; the pending set is
  frozen at quiesce and the drain bound applies to that frozen
  set. For ART operations the drain-timeout disposition is
  **abort-the-rotation** (head unchanged; abort lawful any time
  before drain completion per the I9.2(c) gate — committed
  dispositions stand) — on drain timeout the fence-duration
  expiry compels abort per the I9.2(c) gate (never continued
  waiting past the declared maximum, never terminalization); an endpoint whose ART pending set
  repeatedly times out declares rotation unavailable for that
  generation rather than terminalizing. Suspension classification
  of an operation requires drain only of *that* operation if it
  is ART-issued (which this clause already forbids suspending);
  unrelated ART pending sets do not block suspension of others.
  (Rationale: frozen client maps ART to `CertainApplied` and
  completion — any later terminalization makes that certainty a
  permanent falsehood with no frozen recovery; I6.2/I9.2(c) are
  other writers to the same row and are bound by this clause.)

**Ownership / transaction boundary.** The receiver owns the whole
acceptance transaction. The client owns nothing here beyond
supplying a byte-stable scoped id and envelope (Q4). The host
transport owns faithful carriage only; it must not acknowledge on
the receiver's behalf.

**Concurrency.** Two concurrent deliveries of the same scoped id
must serialize at the dedupe insertion (unique key inside the
transaction): exactly one transaction applies the effect; concurrent
duplicates observe the committed outcome and return it (stored
canonical result + original revision within full-record
retention; reduced evidence per I10.3(d) within
minimal-tombstone retention) without re-applying or
consuming a revision.
*Attack:* check-then-act (SELECT dedupe, then INSERT effect in a
later step) admits both deliveries past the check → double effect,
violating I1.2. The unique constraint must be *inside* the
accepting transaction, with losers re-reading the winner's
committed record — never erroring into a retryable outcome that
invites a third delivery to re-race.

**Crash & recovery.** Crash mid-transaction ⇒ rollback ⇒ neither
dedupe nor effect nor revision is durable; a retry is a first
delivery, safe by I1.1. There is no crash point at which the
operation is half-known: status after recovery is exactly the last
committed state.
*Attack (the two forbidden orderings):* effect-then-dedupe in
separate commits crashes into duplicate-effect on retry;
dedupe-then-effect crashes into a durable `Applied`/`Accepted`
record for an effect that never happened — the client releases
ownership on evidence for work that does not exist. Both are
excluded only by I1.1's single transaction; no ordering of two
commits suffices.

**Failure & ambiguity.** If the response is lost after commit, the
client stays `Uncertain` and the status query (Q2/T4) is the only
resolver — re-delivery is also safe (duplicate path returns the
stored outcome). Ambiguity is always resolved toward "ask again,"
never toward assuming.

**Frozen compatibility.** Client certainty moves only on evidence
(2F); I1.3 guarantees the evidence the host classification asserts
is never issued pre-commit. `AcceptedResponsibilityTransferred`
mapping to delivery completion is unchanged — the guarantee behind
it is now defined server-side instead of asserted by a registry
string (the registry declaration remains the client's *gate*; I1.1
is what a conforming authority actually provides).

**Host obligations / non-claims.** Hosts must not map transport
receipts to `Applied`/`ART` (already the frozen delivery rule).
M6 makes no claim about endpoints that do not implement I1.1;
their operations remain `RetainUncertain` on the client, fail-closed.

## Q2. Server per-operation state machine

**Invariants**

- **I2.1 [DECIDED] States:** per scoped id, exactly one of
  `Unknown` (never seen, or purged past retention — Q10),
  `Accepted` (durably captured under this contract, effect not yet
  applied), `Applied` (effect committed; canonical result and
  assigned revision retained), `Terminal(code)` (will never apply
  under this id in this classification — stable reason code).
  `Accepted` carries an **execution-capability dimension**
  (adversarial-review addition): *capable* (an executor may apply
  it) vs *UA-suspended* (capability atomically withdrawn, Q6/I6.2).
  Capture (`Accepted`) and permission to apply are distinct facts;
  no invariant may treat "not yet observed applied" as "cannot
  apply.
- **I2.2 [DECIDED] Absorbing terminals.** `Applied` and `Terminal`
  never transition again. Duplicate delivery returns the stored
  outcome verbatim (same revision/canonical result, same terminal
  code) — *verbatim within full-record retention*; within
  minimal-tombstone retention the reduced form of I10.3(d)
  applies, and "retention" in this clause means the applicable
  tier explicitly.
  *Attack:* an `Applied → Terminal(code)` flip (e.g. downstream
  invalidation) would tell a client that already recorded
  `CertainApplied` that its effect was undone — impossible to
  reconcile honestly. Invalidation is a *new* operation (new id)
  mutating the entity, never a status flip.
- **I2.3 [DECIDED] Legal transitions only:**
  `Unknown → Accepted → Applied`; `Unknown → Applied`
  (synchronous-apply endpoints, where `Accepted` is never
  externally observable); `Unknown|Accepted → Terminal(code)`
  (Q6 classifications, Q3 poison); within `Accepted`:
  *capable → UA-suspended* only via the I6.2 suspension
  transaction, *UA-suspended → capable* only on authenticated
  remedy-resume under the same fingerprint, *UA-suspended →
  Applied* only as the named collapsed resume-and-apply
  transition (I6.2(c)), otherwise `Applied` reachable only from
  *capable*, and *UA-suspended → Terminal(UA_superseded)* only
  via the principal abandonment transaction (I6.2(f)).
  **Completeness (R4-3):** the following transitions are legal
  exactly as enumerated here (other clauses govern their
  predicates): *Accepted(capable) → Terminal(code)* by
  apply-revalidation (I6.2(b)/R4-2); *UA-suspended →
  Terminal(code)* by resume-revalidation (I6.2(c)/R4-2); *Accepted(capable) →
  Terminal(code)* and *UA-suspended → Terminal(code)* by rotation
  disposition (I9.2(c)); *Accepted(capable) →
  Terminal(abandoned)* by principal abandonment (I10.2),
  exempting ART-issued records per I1.5. The specific
  within-`Accepted` sentences above are not exhaustive against
  this enumeration. `Accepted → Unknown` (forgetting a captured
  operation) is forbidden within retention — including
  UA-suspended `Accepted` (I10.2): under ART the client has
  released ownership in reliance on capture.
- **I2.4 [DECIDED] `Progress` is not a state.** It is a per-response
  hint while `Accepted`; it is never recorded and never issuable
  as completion evidence (contract §4).
- **I2.5 [DECIDED] Status query axis (C-I3.2-1).** The status query
  (T4) is keyed `(scoped_id, presented_fingerprint)`. If a
  presentation record exists for the presented fingerprint, the
  query returns the presentation outcome; otherwise it returns
  canonical status **with the canonical fingerprint echoed** for
  host digest comparison (I8.4a). The vocabulary includes a
  distinct UA-suspended answer (I6.2(e)). Without the
  presentation axis a lost definitive-mismatch response is
  unrecoverable: the canonical answer (`Applied`) is correctly
  discarded by the mismatched presenter, leaving it uncertain
  forever against an existing durable rejection it cannot query.
  **Query surface conditions (D3-I3):** status queries require
  scope-principal authentication or an explicit endpoint
  declaration accepting outcome disclosure (the fingerprint echo
  is digest-form per D3-I2 — exact-bytes echo to a mismatched
  presenter is forbidden, it would leak the canonical bytes);
  queries **never create presentation records** (else polling
  itself floods the I3.2 bound); the UA-suspended answer carries
  the UA code, its remedy class (I6.2(f)), and guarantee class
  (I6.2(g)) inside the I8.4(b) blob (C-I8.4-1/D3-P2); minimal-tier
  answers return outcome, revision (Applied), terminal code
  (Terminal), definitive eligibility (Q6 bit), and catch-up
  reference — never canonical payload; status answers additionally
  carry the rotation-unavailable declaration (generation,
  metadata version) where it stands (advisory for `==head` ops). When the freshness proof
  is unobtainable (primary unreachable), answers degrade to
  non-definitive (Progress/Unknown class), cross-referencing
  the I6.1 budget/dead-evidence endgame (R7-6).

**Ownership / transaction boundary.** The receiver owns all
transitions; each is a transaction of Q1's kind (`Accepted→Applied`
is its own atomic effect+status+revision commit). The client owns
only its local delivery-side disposition of returned evidence.

**Concurrency.** Duplicate concurrent deliveries race into the same
I1.1 transaction; the loser returns the winner's committed state.
A delivery racing an `Accepted→Applied` transition observes either
pre- or post-commit state wholesale (transaction isolation) —
never effect-without-status or status-without-effect.

**Crash & recovery.** Crash during `Accepted→Applied` ⇒ status
remains `Accepted` (pre-commit); the effect either fully happened
(post-commit) or fully did not. Client retry/status-poll sees
`Accepted` ⇒ still-uncertain, safe to re-deliver (dedupe hit, no
re-effect) or poll. Crash during quarantine ⇒ `Terminal` either
recorded atomically or not at all; unrecorded poison is
re-classified identically on redelivery (deterministic rules, Q6).

**Failure & ambiguity.** `Terminal(code)` must be stable and
meaningful to the client years later (retained record). Codes are
the shared vocabulary of contract §8 — a conforming implementation
uses declared codes, never free text as logic.

**Frozen compatibility.** Client terminal records stop claiming
scheduling-side; server `Terminal` aligns exactly as a scheduling
stop (record retained visible). Lane succession is **not**
unblocked by Terminal in frozen semantics (C-LANE-1/D3-LANE):
frozen succession unblocks only on predecessor `completed`
(Applied/ART evidence); Terminal (plain or definitive),
UserActionable, and BudgetExhausted predecessors block same-lane
successors indefinitely, and no declared policy can unblock,
skip, or supersede a successor through the frozen coordinator —
endpoints needing successor progress after a terminal predecessor
must declare the out-of-coordinator mechanism or accept the dead
lane (U16, Q6). Client `CertainApplied` is reachable
only from `Applied` (or ART, whose guarantee is I2.3's capture
invariant), or OperatorAssertion Applied/RT evidence admitted
by host policy (I8.5) — the sentence is scoped to server evidence
plus that one named frozen exception. `DefinitivelyNotApplied` mapping is Q6's subject.

**Host obligations / non-claims.** Endpoints declare per-endpoint
whether they are synchronous-apply (`Unknown→Applied`) or
capture-then-apply (`Accepted` observable); this declaration is
versioned with the endpoint (contract §4/§6). M6 does not define
processing latency or scheduling of the `Accepted→Applied` step.

## Q3. Fingerprint and operation-ID reuse detection

**Invariants**

- **I3.1 [DECIDED] Fingerprint definition.** The fingerprint is a
  digest over the immutable operation bytes: scoped id, command,
  payload, and the full M6 envelope (Q4) exactly as first
  presented. It is computed once, at first acceptance, and stored
  with the dedupe record. **[UNRESOLVED]** exact-bytes equality vs
  named hash algorithm for production endpoints (reference
  implementations must use exact canonical bytes. A digest
  deployment is a **probabilistic precondition**, not a guarantee
  mechanism: it must name the algorithm and accept a stated
  collision bound as residual risk. "Fail toward poison" applies
  only to *detected* inequality — a digest collision is
  indistinguishable from a duplicate by definition and cannot be
  detected-and-poisoned; specifications must not claim otherwise.)
  **[DECIDED disjunction]** exact-bytes (reference/first
  deployment) or digest-under-stated-precondition (U1).
  **Algorithm agility (D3-J1):** the digest algorithm identifier
  is stored with every fingerprint (full, presentation, minimal)
  and in evidence; changing algorithm within a retention
  generation requires dual-comparison or migration of all stored
  fingerprints for that generation (an unversioned switch makes
  every stored fingerprint uncomparable — duplicates become
  mismatches, tombstones undecidable). Clauses resting on
  fingerprint equality (I3.2, I6.1, I8.2, I10.3(c), I10.3(d))
  **inherit the
  digest deployment's stated collision bound as a precondition**;
  exact-bytes deployments are unaffected. Minimal-tombstone and
  presentation fingerprints are digest-form regardless of the
  full-record form choice (D3-I2).
- **I3.2 [DECIDED] First-seen wins; reuse is poison.** A delivery
  whose scoped id exists with a *different* fingerprint is never
  applied and never returns the stored outcome. It receives
  `Terminal(fingerprint_mismatch)` for that delivery (quarantined
  server-side per contract §4 poison rule; client lane succession
  is governed by frozen `lane_blocked` (only `completed`
  unblocks — C-LANE-1/D3-LANE, Q6), not this outcome),
  mapped per Q6.
  The canonical record for the id is unchanged. (Adversarial-review
  addition — where the rejection lives: the mismatch terminal is
  recorded on a **separate per-presentation rejection record**
  keyed `(scoped_id, presented_fingerprint)`, transitioned to
  `Terminal(fingerprint_mismatch)` in the same transaction that
  reads the canonical record — never on the canonical record
  itself. That transaction must **conditionally insert against
  the canonical row identity and retention tier it read**, held
  to commit (I1.4/D3-G2): if the canonical record has been
  purged, downgraded, or superseded by rebirth since the read,
  the presentation transaction aborts and reclassifies against
  committed state. A presentation record must never commit after
  the canonical basis it cites has expired. The conditional
  insertion is a **predicate lock on (canonical row identity,
  retention tier) held to commit** (I1.4); downgrade and
  minimal-expiry transactions acquire the same predicates in the
  declared lock order (canonical → presentation). Presentation
  reclassify iterations are bounded by a declared bound counted
  in the I1.4 abort bound; on exhaustion the presentation
  receives a non-recorded plain `Terminal` (never definitive)
  rather than retrying indefinitely, and the consequence is the
  declared L2 starvation residual for that presentation (R4-15)
  (else a stale-read
  presenter mints a false definitive for bytes since applied
  under a reborn canonical). Duplicate presentations of the same mismatched bytes
  return that recorded rejection; presentation records carry the
  incarnation of the canonical record they were minted against,
  and presentation re-derivation/reclassification predicate on
  that incarnation (R6-1); the canonical operation's state,
  outcome, and revision are untouched. Q6/I6.1 gives the certainty
  mapping and its provability basis.)
  Presentation records are retained **exactly while the canonical
  record or its minimal tombstone is retained**, purged no later
  than the minimal tombstone (C-I3.2-2; a presentation record
  alone after tombstone expiry proves nothing — I10.3(c)).
  At most a **declared bound** of presentation records per scoped
  id is retained, digest-only (never presented bytes, regardless
  of the I3.1 form choice); presentations beyond the bound
  receive a non-recorded plain `Terminal` scheduling outcome —
  never definitive, since I6.1 requires a committed record — and
  remain subject to endpoint rate limits (C-I3.2-3).
  **Bound-exhaustion residual (D3-L2):** bound-filling is
  first-come-first-kept and can permanently starve a legitimate
  divergent presenter (multi-device fixtures fill the bound; the
  legitimate mismatch then has no record, no queryable proof
  (I2.5), and no eviction path — safety holds, liveness fails).
  Deployments must declare the bound, the presenter
  identity/partitions it is counted per **verified** presenter
  identity: per-principal counting is valid only where
  presentation requires verified scope-principal authentication
  (asserted principal strings do not partition — Sybil presenters
  with fresh strings defeat it; endpoint authentication alone
  gives the server no principal identity). Deployments without
  delivery authentication count per scoped id globally and
  declare the starvation residual without partition relief.
  Every deployment also declares a **global per-scoped-id
  storage cap** bounding bound × declared-principal-universe
  (I10.3(e)) — the declaration must state a **finite universe
  cardinality or the cap value directly** (an unbounded universe
  makes the product cap vacuous, R5-9(v)); within a principal, the partition key may further
  subdivide by presenter/device instance where authentication
  establishes it, and the declaration must state the key exactly.
  The presenter universe enumeration (I10.3(e)) includes the
  authentication basis for every partitioned presenter class.
  (Rate limiting does not reserve space for the legitimate
  presenter, indistinguishable from the flood at the counter.)
  The accepted consequence that divergence proofs beyond the bound
  are unrecoverable for that scoped id. Eviction of a
  presentation record before canonical/tombstone expiry to admit
  a later presentation is **forbidden** (breaks I2.5
  re-derivability); "retained exactly while" means no record
  outlives its basis and none is evicted early — a beyond-bound
  presentation simply has no record.
  *Attack:* returning the stored `Applied` result to a mismatched
  redelivery would assert "your payload was applied" when a
  different payload was. Conversely, overwriting the stored record
  with the mismatched payload would fork one scoped id into two
  truths. Both are excluded by I3.2.
- **I3.3 [DECIDED] Duplicate ≡ same id + same fingerprint.**
  Anything else is a different operation and requires a different
  id (contract §5). Retries must be byte-stable (envelope fields,
  including base version and causal sequence, are frozen at local
  commit — refreshing base version on retry creates a new
  operation by definition and must carry a new id).

**Ownership / boundary.** Receiver computes/stores/compares.
Client command layer freezes the bytes at local commit (Q4);
delivery layer transports opaquely and is innocent here.

**Concurrency.** Concurrent first-deliveries with same id but
different fingerprints: the I1.1 serialization admits exactly one
as the stored operation; the other gets I3.2's mismatch terminal.
Which one wins is the serialization order — either is safe; both
must be detectable after the fact.

**Crash & recovery.** Fingerprint is stored in the acceptance
transaction (I1.1), so a crash cannot leave an applied effect
without its fingerprint (which would make every retry a mismatch)
nor a fingerprint without effect-or-state.

**Failure & ambiguity.** A mismatch verdict is only issuable
after the stored fingerprint is durably read — never guessed from
a possibly-rolled-back concurrent transaction (isolation, Q1).

**Frozen compatibility.** Client sees a terminal outcome for the
colliding delivery stops scheduling (contract §4 poison rule);
ordering-lane succession for successors is frozen
`lane_blocked` semantics (only predecessor `completed` unblocks;
C-LANE-1/D3-LANE), never implied by Terminal.
The original operation's client record (same id, other device or
buggy resubmission) is unaffected — different client record,
different fate, correctly.

**Host obligations / non-claims.** Client hosts must never reuse
ids across payloads (already frozen client rule). M6 does not
forgive id reuse by "close enough" payloads; normalization is the
server's acceptance transform (contract §4), applied *after*
fingerprint comparison on presented bytes.

## Q4. Envelope ownership and transport boundary

**Invariants**

- **I4.1 [DECIDED] `DeliveryIntent` unchanged.** Entity id, fact
  class, base version, causal sequence, contract version, and
  fingerprint inputs are carried in an M6 envelope at the
  transport boundary, constructed beside the intent — never by
  expanding, mutating, or interpreting the frozen intent or its
  payload semantics in the delivery layer.
- **I4.2 [DECIDED] Envelope frozen at local commit.** All envelope
  fields are fixed when the operation id is assigned (the same
  moment §5 freezes identity) and are byte-stable across retries.
  In particular base version and causal sequence are *not*
  refreshed on retry (I3.3).
- **I4.3 [DECIDED] Echo binding.** Every server response and piece
  of evidence echoes the scoped id; the envelope digest is part of
  what the echo binds (Q3). Mismatched echo ⇒ no effect, client-side
  (already frozen: scope-mismatch outcomes).

**Ownership.** Construction: the client command/application layer
that read the entity (it alone knows the base version it saw).
Persistence client-side: **the host's obligation** — the envelope
must survive exactly as long as the delivery record does, be stored
imperatively beside it, and be presented identically on every
attempt. Delivery layer remains payload-opaque (frozen). Grammar
of the envelope (field set, canonical encoding) is M6's to specify
at design time for the implementation phase; business meaning of
entity ids is application-owned (contract §9).

**Concurrency / crash.** Envelope construction races nothing: it
happens once, at local commit, before enqueue. Crash before
envelope persist ⇒ operation never existed client-side (no id was
published); crash after ⇒ envelope and intent recover together or
the host has violated its persistence obligation (non-claim).

**Failure & ambiguity.** An envelope that cannot be reconstructed
byte-identically after restart must be treated as *not sendable*
(client keeps the record; host defect surfaced) — never
reconstructed approximately, which would manufacture fingerprint
mismatches (I3.2 poison) out of a storage bug.

**Frozen compatibility.** Delivery attempts invoke host transport
with `(intent)` today; the host presents `(intent, envelope)` —
additive at the transport boundary, zero change to frozen types or
semantics. Spine enqueue paths are unaffected.

**Host obligations / non-claims.** **[UNRESOLVED]** whether the
reference envelope travels inside `payload` by convention or as a
distinct transport structure; the invariant is only that delivery
core never parses either. Storage mechanism is host-owned.

## Q5. Revision ordering and catch-up scope

**Invariants**

- **I5.1 [DECIDED] Commit-ordered global revision.** Revisions are
  sequential integers assigned inside the acceptance transaction
  (I1.1), in commit order. Rolled-back transactions consume no
  revision. Client wall-clocks are never ordering evidence
  (contract §3/§10).
  *Attack:* pre-commit sequence assignment lets a slow transaction
  commit with revision *below* a cursor a client already advanced
  past via fast transactions — the mutation is never delivered by
  catch-up (rev. 3's stated defect). I5.1 excludes it structurally.
- **I5.2 [DECIDED] Per-entity version** = global revision of the
  last accepted mutation touching that entity (tombstone included,
  Q7). Acceptance compares mutation base version against it (Q6).
- **I5.3 [DECIDED] Snapshot + delta catch-up.** A subset snapshot
  is `(contract version, revision R, entity states)`; deltas are
  entries with revision `> R` in strict order. Responses at or
  below the client's last-applied revision are dropped, never
  merged backwards (contract §10 convergence rule). Snapshot reads
  are atomic at revision R (no torn entity sets).
- **I5.4 [DECIDED] Per-subset cursors; access-change protocol.**
  Cursors are per `(principal, subset)`, never one global client
  cursor. Gaining a subset requires a fresh snapshot (delta from
  an old cursor would miss pre-existing rows); losing a subset is
  signalled explicitly by the server (typed removal), because
  absence in deltas teaches nothing. Membership changes are
  themselves versioned log entries. (An empty subset — no
  entries exist for it — may answer empty catch-up without a
  snapshot; the snapshot-on-gain rule exists to not miss
  pre-existing rows.)
  *Attack:* a single global cursor across subsets silently skips
  a newly granted subset's history (revisions interleaved from
  other subsets make "since" meaningless for the new subset) →
  permanent divergence that looks like convergence. Per-subset
  cursors + snapshot-on-grant exclude it.
- **I5.5 [DECIDED scope] The catch-up applicator is specified by
  M6's contract, sequenced after the server core.** Checkpoint
  atomicity (cursor advances only on complete checkpoints),
  hold-vs-rebase over pending entities, and per-entity pending
  markers (contract §10 rev. 3) are client obligations whose
  invariants belong to this specification because convergence
  (§10) is a joint property. *Implementation* order (server first,
  applicator second) is an execution choice, recorded here so the
  scope decision is explicit, not drifted into.
  **[UNRESOLVED]** whether the applicator lands in the M6
  implementation tranche or the immediately following client
  tranche.

**Ownership.** Receiver: revision authority, log, snapshots,
cursor issuance, membership changes. Client: applicator rules
(checkpoint/hold/rebase/markers) per I5.5.

**Concurrency.** Revision assignment serializes at the acceptance
transaction's commit point (single serialization order; concurrent
transactions may interleave work but commit order defines
revisions). Snapshot reads observe a single revision boundary.
Catch-up delivery may reorder responses; application is
revision-ordered regardless (contract §10 forbidden list).

**Crash & recovery.** Crash after commit, before response: entry
is in the log with its revision; catch-up redelivers it; client
dedupe by revision (drop ≤ cursor) makes re-application a no-op.
Crash mid-checkpoint (client): cursor unadvanced ⇒ whole
checkpoint re-fetched and re-applied atomically.

**Failure & ambiguity.** A gap in delivered revisions at the
client is never jumped over: fetch missing range or re-snapshot.
A future revision from the server (cursor ahead of server head)
is a typed protocol error, never silently clamped.

**Frozen compatibility.** Bootstrap snapshots already carry
`(contract version, revision)` into the spine's apply-or-drop
(composition contract §6) — same shape, now with an issuing
authority behind it. No delivery/lifecycle semantics change:
catch-up is a new client consumption path, not a delivery outcome.

**Host obligations / non-claims.** Subset/ACL modelling is
application-owned; M6 fixes only cursor/access invariants.
Retention of the delta log itself is bounded by Q10 (snapshot
regeneration is always possible from entity state; log entries
older than the oldest live cursor may be compacted, forcing
re-snapshot — a declared server policy).

## Q6. Conflict classification and client certainty mapping

*This is the contract-critical section: it joins the server's
transaction history to the client's certainty model.*

**Classification (server-side, at acceptance).** For a presented
mutation the receiver classifies exactly one of: **duplicate**
(I3.3), **applicable**, **stale/conflict** (per fact-class rule
below), **invalid** (deterministic validation failure, incl.
poison per Q3), **transiently-unavailable** (not a classification
of the operation — a statement about now). Classification compares
base version to the entity's current version (I5.2), subject to
the class:

| Conflict class | Acceptance rule (proposed invariants) |
|---|---|
| ServerOrdered | Applicable regardless of base version; later accepted value is truth. No stale rejection exists for this class. |
| AppendOnlyUnion | Facts append if integrity-valid; invalid fact ⇒ typed integrity rejection for that operation (entity unchanged). Duplicates dedupe by scoped id (I3.3), integrity is per-fact, never merge-away. |
| ClientSequenceOrdered | Applicable iff causal sequence is ≥ the entity's last accepted sequence (equal-sequence ties broken by server arrival/commit order, recorded deterministically); strictly older ⇒ conflict rejection. |
| RejectOnConflict | Applicable iff base version equals current entity version (create: base must be the agreed empty version). Else ⇒ conflict rejection. No silent overwrite either direction. |

**Certainty mapping — the scrutinized rule.**

- **I6.1 [DECIDED] `DefinitivelyNotApplied` is issuable iff** the
  receiver's durable state proves, for this scoped id: no effect
  was applied, **and** no asynchronous process remains capable of
  applying it. Concretely that is exactly when a committed
  `Terminal(code)` record proves it (I2.1) at response issuance:
  either the canonical dedupe record committed `Terminal(code)` in
  the acceptance transaction, or — for fingerprint mismatches —
  the per-presentation rejection record (I3.2) committed
  `Terminal(fingerprint_mismatch)` for the presented bytes.
  **There is no record-free exception** (adversarial-review
  correction): a "synchronous-deterministic rejection with nothing
  recorded" is safe only under an explicit serialization/exclusion
  guarantee against concurrent acceptance of the same scoped id —
  "no record visible to the rejecting request" does not provide
  it. *Attack A:* request A validates deterministically while
  request B concurrently captures the same id; A answers
  definitive, B commits and applies — a certainty lie. The
  exclusion is therefore structural, not observational: the
  deterministic rejection must **win the dedupe insertion race
  inside its own transaction** (recording Terminal under the
  scoped-id unique key, I1.1 serialization). A concurrent capture
  then observes the committed Terminal and is a duplicate-of-
  terminal, never an apply; and a rejection transaction that
  loses the race reads the winner's canonical record and follows
  duplicate/mismatch rules instead of answering definitive.
  Every deterministic classification above (integrity-invalid
  fact, sequence loser, stale-base rejection, fingerprint
  mismatch *for the presented payload*) satisfies I6.1 **provided
  it is tx-recorded as Terminal before the response is issued** —
  synchronous validation may *decide* the classification, but the
  definitive response is issued only from committed state.
  *Attack 1 (against mapping conflict-rejection to plain
  `Terminal`):* plain `Terminal` on the attempt path never moves
  certainty (frozen), so an operation the server has proven
  rejected would remain certainty-unresolved on that path. (The
  reconcile path *can* resolve it — DownstreamStatus `NotApplied`
  evidence moves `Uncertain → CertainNotApplied` — but every
  definitive landing is **path-conditional** in frozen semantics:
  attempt-path `DefinitivelyNotApplied` is token-fenced
  (stale claim ⇒ `StaleAttemptIgnored`, certainty unchanged);
  reconcile requires DownstreamStatus source, current attempt
  generation, `observed_at ≥ uncertain_since`, and certainty
  currently `Uncertain` (a never-started record gets
  `NotUncertain`, stranding the proof until a further attempt);
  `record_completion` has no not-applied variant at all.
  **A definitive-eligible Terminal licenses
  `CertainNotApplied` only when the host can present it on a
  landing path the frozen rules accept** (attempt-current
  `DefinitivelyNotApplied`, or DownstreamStatus `NotApplied`
  reconcile evidence at the record's current attempt generation).
  Otherwise the record remains honestly `Uncertain`. Recovery
  advice (D3-N1): hosts must re-poll and **re-mint** reconcile
  evidence at the record's current attempt generation;
  re-attempt is not always available — frozen claim eligibility
  excludes locally-terminal records, and never-started records
  terminalized by the claim path (budget exhaustion without
  starting) can neither start nor reconcile, so server-side
  definitive proof for them is permanently unlandable client-side
  (a **dead-evidence residual** endpoints/hosts must declare;
  where the host can present evidence before any local
  terminalization, it must do so on the attempt path). Mirror
  case: a first-attempt plain local `Terminal` record can only
  be re-bound by fresh-poll reconcile at current attempt_count,
  racing reclaim. Stale-generation evidence must never be reused
  as current (I8.4(c)).)
  *Attack 2 (against mapping to `DefinitivelyNotApplied`):*
  suppose rejection is issued pre-commit as a courtesy response
  and the operation was in fact captured `Accepted` by a racing
  path that later applies it. Certainty `CertainNotApplied` would
  then be false while the effect lands — the one unforgivable
  certainty lie. I6.1's tx-recorded precondition exists precisely
  to exclude this: definitive responses are issued only from
  committed Terminal state, with the rejection having won the
  dedupe serialization for that scoped id (Attack A).
  An endpoint that cannot prove I6.1 must answer `Terminal`
  (scheduling stop, certainty unchanged) or `Retryable` — the
  mapping is per-response provability, not per-error-code habit.
- **I6.2 [DECIDED] `UserActionable` never records Terminal, and
  is issuable only from a provably non-applying state.**
  (Capture ≠ permission to apply, I2.1.) A UserActionable
  response may be issued only when **all** of the following hold
  at issuance:
  (a) no effect has been applied for this scoped id;
  (b) **no asynchronous executor remains capable of applying
  it.** Capability is fenced at the effect sink, inside the
  transaction domain (C-I6.2-1/D3-F1): `capability_fence` (a
  distinct epoch counter, never called "generation"; header
  terminology) **increments on every capability transition**:
  suspension (including capture-directly-to-suspended, whose
  initial fence value is declared), resume (including collapsed
  resume), abandonment (suspended or capable), rotation
  drain-apply, and rotation terminalization. **Every** such
  transaction must conditionally transition on **(canonical row
  identity including incarnation, state, capability_fence =
  value read in that transaction, presented fingerprint)**; a
  fence read outside the transaction, or a state-only predicate,
  does not satisfy this clause (a rotation scan that merely
  reads the fence row and blind-writes Terminal is exactly the
  state-only shape excluded). The fence is scoped to a
  **canonical incarnation**: expiry-and-rebirth creates a new
  incarnation value stored with the record; monotonicity is
  claimed within an incarnation plus the incarnation binding,
  never for the bare scoped id across rebirth (a stale-executor
  message from a prior incarnation satisfies no predicate in a
  later incarnation). The incarnation value is a **never-reused
  allocator output** (monotone or random). **Restore re-seeding
  (R7-1):** restore must not roll the incarnation allocator back
  to a previously issued range — a restored domain re-seeds its
  incarnation epoch before any rebirth issues incarnations. The
  re-seed salt is generated by a **declared restore act from a
  source independent of the restored domain state** (operator
  procedure or external entropy, named in the restore
  declaration), completed before any rebirth issues
  incarnations; a salt derived from restored RNG/clock state
  does not satisfy this clause. **Salt freshness (R10-1):** the
  salt is generated fresh by the declared restore act and is
  **never reused across successive restores** of the domain; the
  restore declaration states how freshness is guaranteed —
  either independent entropy with a declared salt space and
  collision bound (the I3.1 form), or an outside-restored-state
  record of salts already used, **consulted and appended
  atomically by the act as a reservation before the re-seed is
  installed or any rebirth issues** (restore acts for the domain
  are serialised single-flight; a consult that cannot reach the
  record fails closed) — and a salt not fresh under the declared
  mode does not satisfy this clause (R11-1). (Reservation-before-
  install wastes the salt on a crashed act — mark-ahead, the
  safe direction throughout.) "Advance beyond observed
  maximum" is conforming **only under all of**: (a) the allocator
  **durably records each issued incarnation value in the
  outside-restored-state mark before that incarnation is
  released for use or dispatch** (the allocator is the recorder;
  clients declare nothing); (b) the restore act **stops
  issuance** — the allocator is quiesced before the mark is read
  for re-seeding, and no incarnation is issued between that
  read and completion of the re-seed; the allocator's
  record-and-release step is a **single serialised step
  conditional on the allocator not being quiesced**, so an
  issuance in flight when quiesce begins either durably records
  before the mark read or aborts without release, and no
  pre-quiesce issuance releases after the read (R10-2); (c) the branch is used
  only by **monotone allocators** (random allocators rely on
  the salt branch under their declared collision bound).
  Client-observed maxima alone do not bound issued values
  (server-internal dispatches may hold unobserved
  incarnations). The incarnation space and collision bound are
  declared in the endpoint declaration (the re-seeding mechanism
  in the restore declaration) (R9-1). Random
  incarnation allocators are a probabilistic precondition: the
  incarnation space and collision bound are declared, and
  clauses resting on incarnation equality inherit the bound
  (the I3.1 form). The restore act **re-seeds the boundary
  epoch and commit sequence with the incarnation epoch** (or
  pre-restore reads are declared invalid) — a
  **domain-reinitialization act, not a sequence-advancing commit
  in the discarded timeline and not a member of I1.4's
  intra-timeline exhaustive commit list**; it establishes a new
  epoch/sequence namespace whose values are distinct from every
  discarded-timeline value — namespaced by the re-seed salt, or
  beyond externally recorded epoch/sequence high-water marks,
  recorded by the **domain commit path** that assigns the
  boundary epoch and commit sequence **externally before that
  commit is visible to any other transaction or read and before
  any proof carrying it is released** (a mark ahead of an
  aborted commit is a gap, in the safe direction), with the
  **serialization domain itself quiesced** between the mark read
  and completion of the re-seed (no domain commit in that
  window), under the same recorded-at-issuance and quiesce
  discipline as the incarnation mark (R9-1/R10-3) — **never reset to initial
  values**; epoch/seq values from the discarded timeline
  satisfy no freshness predicate in the restored domain (R9-4). The restore declaration states the
  re-seeding mechanism. The (incarnation, state,
  fence, fingerprint) conditional reads **presented fingerprint =
  stored fingerprint** for signal-only presentations (remedy/
  abandonment signals presented without operation bytes) and the
  presented bytes' fingerprint otherwise; the presentation shape
  for each transition kind is declared. Drain-apply's fence
  increment is consumed by the sink-side dispatch check (state,
  fence, incarnation, fingerprint); if no such check exists the
  endpoint must not claim drain-apply as a fencing transition.
  The exemption is narrow: only the increment-as-fence claim is
  waived — the (incarnation, state, fence, fingerprint)
  conditional and the state predicate remain mandatory for
  drain-apply transactions on such endpoints, so a no-sink-check
  endpoint's drain-apply still cannot blind-write over a
  concurrently UA-suspended record (R6-1).
  The disposition transaction of I9.2(c) is
  a capability transition under this clause for every operation
  it drains or terminalizes. (Resume is a *new* capability epoch
  regardless: executors dispatched in a prior epoch stay fenced
  out forever.) A transaction whose fence/state predicate
  fails at commit must abort and reclassify from committed state;
  it must never blind-write over `UA-suspended` or `Applied`. I6.2(b) is claimed only for
  executors inside this serialization/fencing domain (I1.4); an
  endpoint with executors outside it (e.g. queued workers holding
  pre-suspension "capable" messages the transaction domain
  cannot recall) **must not issue UA for captured operations**.
  **An operation can never be classified UserActionable while an
  executor still capable of applying it holds responsibility** —
  `Accepted` alone never satisfies (b).
  **Apply-time revalidation (R4-2):** every apply transaction
  (from `Accepted(capable)`, including a newly resumed record)
  must revalidate applicability — validation, base/causal
  predicates, tombstone/deletion state, and generation head —
  against committed state **inside the apply transaction**,
  conditionally on the entity-version/causal/head predicates read
  there (I1.4). If revalidation fails, the apply transaction must
  transition the record directly to `Terminal(code)` and must
  not apply; distinct from abandonment. Such a terminal is
  **definitive-eligible iff** (i) the endpoint is strong-class
  with all executors inside the I6.2(b) domain **as evidenced at creation (in-domain eligibility-flag read per I10.3(d), held to commit)**, (ii) the apply
  transaction won the R4-1 (incarnation, state, fence,
  fingerprint) conditional, and (iii) that win is recorded in
  provenance atomically (I10.3(d) derivation list includes
  apply-revalidation terminals; the wire bit derives from (iii)). (Capture-time classification
  is stale by apply time in general — for non-ART records the
  executor's revalidation is its duty; for ART-issued records
  this failure mode is non-capture-decidable by definition and
  governed by I1.5: conforming ART capture has made it
  unreachable, and its occurrence is a non-conforming capture,
  never a lawful executor terminalization.)
  (b′) **No record-free UA** (C-I6.2-2): UA is issuable only from
  committed state — an existing `Accepted(UA-suspended)` record,
  or a classification transaction that atomically captures
  `Unknown → Accepted(UA-suspended)` under the dedupe unique key
  before any UA response. "Never captured" is not an observable
  instant under concurrency (a racing delivery may capture
  meanwhile — I6.1 Attack A), and post-purge `Unknown` is never
  evidence of non-capture.
  (c) identity and fingerprint are preserved unchanged for
  resumption. Resumption requires an explicit **remedy signal**
  (d) and is a defined transition, not a restart: on an
  authenticated remedy presentation with the same fingerprint,
  `Accepted(UA-suspended) → Accepted(capable)` — or, collapsed,
  directly `→ Applied` in the same transaction where the endpoint
  applies synchronously (**[DECIDED]** collapse is legal and
  named here; I2.3's "Applied only from capable" is amended to
  include this direct transition). **Resume-time revalidation
  (D3-F2):** the resume transaction must revalidate applicability
  (validation, base/causal checks, tombstone/deletion state)
  against committed state at remedy time. If the operation is no
  longer applicable (e.g. entity tombstoned/superseded during the
  pause, authorization revoked), resume must transition
  `UA-suspended → Terminal(code)` directly — definitive
  eligibility per I6.1 incl. I10.3(d)(i) as evidenced at creation
  (in-domain eligibility-flag read, held to commit), distinct
  from principal
  abandonment (f) —
  and must not re-arm capability or apply. Collapsed
  resume→Applied is legal only when this revalidation passes in
  the same transaction. (I10.3(a)'s any-age argument covers
  non-application *during* the pause; applicability *at* resume
  is this paragraph's charge.) No new revision is consumed
  by pausing or resuming; revision is assigned only on actual
  application (I5.1). The remedy signal's binder is the **scope
  principal** (authenticated, I8.4).
  (d) **Remedy ≠ retry** (C-I6.2-3): resumption requires an
  explicit remedy signal, authenticated as the scope principal
  and carried **outside the fingerprint-scoped bytes** (an
  in-envelope flag would change the fingerprint into an I3.2
  mismatch — catch-22). A byte-stable retry is never a remedy
  signal, and fingerprint scope therefore excludes the remedy
  channel by definition (U2 placement mechanics defer; this
  invariant does not). **Epoch binding:** remedy and abandonment
  signals are single-use and bound to the suspension instance
  they answer — `(scoped id, UA code, capability_fence at
  suspension, server-issued challenge/nonce or equivalent epoch
  binding)`. A signal minted for a prior suspension is invalid
  after any fence increment (no replay across suspensions, codes,
  or sessions). **Both** signal kinds travel outside the
  fingerprint-scoped bytes, authenticated as the scope principal,
  exactly as (d) requires for remedy (an in-envelope abandon flag
  would fingerprint-mismatch per I3.2 and strand the canonical
  suspended forever). Abandonment of an `Accepted(capable)`
  record (I10.2) is bound as `(scoped id, capability_fence at
  abandonment issuance, single-use nonce)`, outside the
  fingerprint-scoped bytes, authenticated as the scope principal;
  a suspension-instance binding is undefined for capable records
  and must not be required of them (R4-3).
  (e) **Discoverability:** redelivery or status query against
  `Accepted(UA-suspended)` without a remedy signal must re-issue
  `UserActionable` (idempotent re-issuance), and the status
  vocabulary includes a distinct UA-suspended answer (I2.5).
  Suspension commit with lost UA response is thus recoverable by
  poll/retry; no server push obligation exists. **Frozen landing
  (D3-F4):** discoverability is path-conditional, cf. I6.1 — a
  status-query UA-suspended answer is host-side knowledge only
  (frozen `ExternalOutcome` has no UA variant, so it cannot be
  constructed into `StartedEvidence`, and a locally UA-paused
  record is excluded from claiming, so the coordinator will not
  spontaneously poll). It pauses the local record only via a
  subsequent attempt-path `UserActionable` landing: the host
  locally resumes any stale local UA code, claims, re-presents
  without a remedy signal, and receives UA again. Hosts must
  declare this poll→retry obligation. Multi-device corollary: a
  remedy+resume on device A does not lift device B's local UA
  pause (lane successors stay blocked per C-LANE-1) until B's own
  poll→retry path runs; B's remedy signal, if presented after A
  resumed, is stale-epoch and invalid per (d).
  (f) **Payload-changing remedies** (C-I6.2-4): each UA code must
  declare whether its remedy is payload-invariant (external-state
  fix; same-fingerprint resume via (c)/(d)) or payload-changing.
  For payload-changing remedies the suspended operation exits via
  `Accepted(UA-suspended) → Terminal(UA_superseded)`, only by an
  explicit **abandonment transaction by the scope principal**,
  serialized against resume/apply per (b); thereafter I6.4's
  new-operation-new-id remedy applies and the terminal record
  enters normal retention. Absent that transition in an
  endpoint's declaration, a payload-changing UA code must not be
  issuable in UA-suspended form at all. **Future-generation UA
  is its own remedy class** (R4-16): a future-generation pause's
  remedy is head advancement, which is neither payload-invariant
  principal remedy nor payload-changing — resume is triggered by
  head advancement to the op's generation (server-side,
  revalidated per (c) at that moment; no principal remedy signal
  required) or by principal remedy signal; principal abandonment
  is available for this code regardless of the
  payload-invariant/changing classification (successor
  `Terminal(generation_abandoned)` with provenance per
  I10.3(d)); the capture-suspended record is created with
  declared initial fence and binding values carried in the UA
  blob/status answer (I8.4(b)).
  Recording UA itself as Terminal remains forbidden (resume would
  become an I3.2 collision). The suspended state is durable,
  survives crashes, and is never purged while suspended (I10.2).
  (g) **UA guarantee class** (C-I10.3-6): (b′) binds strong-class
  endpoints; weak-class UA is record-free by declaration and no
  suspension/resume semantics exist for it. Endpoints declare UA
  guarantee class — *strong* (this clause, incl. (b) fencing) vs
  *weak* (anything weaker). The I10.1 `W_max` UA-exclusion and
  I10.3(a) retention argument apply **only** to strong-class
  endpoints; weak-class UA pauses must be bounded inside `W_max`
  by the endpoint declaration or the deployer accepts the
  post-purge ambiguity as a named residual (U9). Every UA wire
  response and UA-suspended status answer carries the UA code and
  guarantee class inside the I8.4(b) blob (D3-F5); reliance on
  I10.3(a) is permitted only for strong-class answers — hosts
  must not apply it from classless UA answers or stale declaration
  versions (class changes are versioned declarations; skew
  between cached metadata and server voids reliance until
  refreshed).
- **I6.3 [DECIDED] `Progress`/`Retryable` assert nothing about
  certainty.** Transient unavailability, in-flight `Accepted`
  processing, and dependency-not-yet-arrived are all
  non-classifications; none may be recorded as Terminal, and none
  moves client certainty (frozen).
- **I6.4 [DECIDED] Rejection is visible and final for that id.**
  A rejected operation is never auto-resubmitted under a new id by
  the server or the contract machinery (that would forge a new
  operation, §5). The originator's remedy is a *new* operation
  (new id, fresh base version) issued by the application after
  reconciling to server state via catch-up. **Provability-lost
  exception (I10.3(c)):** this remedy does not apply where
  non-application cannot be proven (post-purge plain-Terminal
  dead-ends). Minting is licensed only when **(i)** the endpoint's
  declared catch-up proof method is sound for the operation's
  conflict class (snapshot absence proves nothing for overwriting
  classes — ServerOrdered/RejectOnConflict effects may have been
  overwritten; only monotonic-effect classes admit snapshot proof)
  **and (ii)** the A-REBIRTH presenter assumption (I10.3(e)) holds
  for the scoped id (a racing redelivery of the original between
  inspection and mint must not be able to apply). Where no sound
  proof method exists for the class, the dead-end is permanent
  and must be declared as such.
  Local projection
  reconciles to server state for affected entities; the user's
  local commit is never silently rolled back client-side
  (contract §10 rejection visibility — client applicator duty,
  I5.5).

**Ownership / boundary.** Classification and its durable recording
are receiver-owned. The client maps responses to frozen outcomes
exactly as today; I6.1 is what entitles the host classification to
assert `DefinitivelyNotApplied` for M6-conforming endpoints (the
host adapter performs this mapping using the server's recorded
state — cf. Q8).

**Concurrency.** Classification reads entity version inside the
acceptance transaction (I1.1 isolation): a concurrent accepted
mutation either precedes (visible to base comparison) or follows
(commit order) — never a torn middle. **Apply-time
revalidation (R4-2)** applies the same discipline at apply:
capture-time classification is stale by apply time, so every
apply transaction revalidates base/causal/tombstone/head
predicates inside itself (I6.2(b)); failure transitions to
`Terminal(code)` without applying, except ART-issued records
where failure is a non-conforming capture (I1.5), never a lawful
terminalization. Two conflicting concurrent
mutations under RejectOnConflict: exactly one is applicable; the
other classifies stale against the winner's committed version.

**Crash & recovery.** Crash before Terminal-record commit ⇒ no
definitive response was issuable; client remains `Uncertain`,
redelivery re-classifies identically (deterministic rules).
Crash after commit, before response ⇒ status query returns the
recorded `Terminal(code)`; I6.1 mapping applies on reconcile.

**Ambiguity.** The only irreducible ambiguity is response loss,
resolved by status query (T4) — never by inference from silence.

**Frozen compatibility.** No client type or rule changes:
`DefinitivelyNotApplied` already exists with exactly I6.1's
meaning (2F §2); `Terminal` already stops scheduling without
touching certainty. M6 conforming receivers simply become able to
assert the stronger outcome truthfully. `RetainUncertain` client
records become resolvable to `CertainNotApplied` through server
evidence instead of remaining uncertain forever — an liveness
gain, not a semantics change.

**Host obligations / non-claims.** Hosts must not upgrade a
server `Terminal(code)` response to `DefinitivelyNotApplied`
unless I6.1 admits it. The wire response must carry
**definitive-eligibility explicitly per response** (C-U4-1),
distinct from the reason code; host mapping keys on that bit
under I6.1 admission, never on code vocabulary alone — the same
code string can be definitive pre-purge and plain post-purge
(I10.3(c)), which no code table can express. **[UNRESOLVED]**
the exact code vocabulary mapping (which declared codes are
definitive-eligible) — to be fixed as endpoint declarations in
the implementation phase, under I6.1 as the admission rule,
with the per-response wire bit mandatory regardless. The bit is
itself an asserted field bound in the I8.4(b) single authenticated
blob (D3-N2 — a side-channel or flipped bit on a genuine plain
blob must not upgrade eligibility); **a missing or unverifiable
bit is treated as not eligible** (fail-closed default). The bit
is derived at issuance from committed proof basis (I6.1/I10.3(c)
provenance), never from code vocabulary.

## Q7. Tombstones and deletion semantics

**Invariants**

- **I7.1 [DECIDED] Deletion is a mutation.** It carries base
  version, is classified under the entity's conflict class (Q6),
  and on acceptance creates a tombstone: entity state =
  deleted-marker at the new revision (its per-entity version is
  that revision). Deletion clears fields and facts (the
  tombstone carries the marker and version only); deletion of a
  never-seen entity with base `None` creates a tombstone at the
  new revision. Deletion of a nonexistent entity under
  RejectOnConflict with a stale base ⇒ conflict rejection (I6.1
  applies); under ServerOrdered ⇒ accepted tombstone (later value
  is truth: deleted).
- **I7.2 [DECIDED] No accidental resurrection.** A `Put` whose
  base version predates the tombstone version is decided by rule,
  per class: RejectOnConflict/ClientSequenceOrdered ⇒ rejection
  (I6.1); ServerOrdered ⇒ accepted (resurrection by rule, visible
  in catch-up, never silent). A `Put` whose base version equals
  the tombstone version (originator saw the deletion) may
  resurrect under class rule — that is a deliberate, visible act.
- **I7.3 [DECIDED] Tombstone retention floor.** Tombstones are
  retained at least as long as: dedupe horizon (Q10) **plus** the
  declared maximum client offline window for the endpoint.
  Purging a tombstone earlier re-opens resurrection-by-forgetting.
  *Attack:* purge tombstone, then a long-offline client's stale
  `Put` arrives against a now-unknown entity. I7.4 is the second
  line of defense if retention math fails.
- **I7.4 [DECIDED] Unknown entity + nonzero base version** is
  never a silent create under RejectOnConflict/ClientSequenceOrdered:
  the originator claims to have seen a version the server no
  longer knows — typed conflict rejection (I6.1). Under
  ServerOrdered it is an accepted create (rule-decided). Under
  AppendOnlyUnion, deletion is **[DECIDED]** a typed integrity
  rejection (`delete_not_supported`, I6.1-eligible): append-only
  fact classes declare deletion semantics = none in their
  authority record (contract §3 requires the declaration either
  way), and a class needing delete modelling must declare a
  different conflict class/deletion_semantics explicitly rather
  than reuse AppendOnlyUnion silently completing deletes.

**Ownership.** Receiver owns tombstone creation/retention and
post-delete classification. Client catch-up applicator owns
projection of deletions (tombstone ⇒ entity presented deleted;
pending local edits over a tombstone follow hold/rebase, I5.5).

**Concurrency / crash.** Delete vs concurrent Put race serializes
in commit order (I1.1): whichever commits second classifies
against the first's committed version. Tombstone + dedupe record
commit in the same transaction as the delete's status (I1.1) — a
crash cannot leave a deleted effect without its tombstone.

**Failure & ambiguity.** A delete rejected as stale is
`DefinitivelyNotApplied` for the delete operation (I6.1): the
entity provably was not deleted by it. Certainty about the
*entity's* state comes from catch-up, never from the delete's own
outcome alone.

**Frozen compatibility.** Deletes travel as ordinary delivery
operations (new ids, frozen transport outcomes). No frozen client
type changes.

**Host obligations / non-claims.** Applications declare deletion
semantics per fact class (authority record, §3). Privacy-driven
hard erasure beyond tombstoning is out of scope (contract §9);
tombstone *contents* retention is minimized by design (marker +
version, not payload) — stated here as the M6 position, **[UNRESOLVED]**
for privacy review in implementation phase.

## Q8. Evidence authenticity

**Invariants**

- **I8.1 [DECIDED] Authenticity is a precondition, not a
  hardening.** Client certainty moves only on evidence; forged or
  misattributed evidence is a safety failure (a forged `Applied`
  releases client ownership for work that may never have happened;
  a forged `NotApplied` — restricted to DownstreamStatus — can
  push certainty to `CertainNotApplied` and license re-execution
  decisions on a lie). Every evidence-consuming path requires
  evidence verified as issued by the declared authority for that
  fact class/endpoint.
- **I8.2 [DECIDED] Required binding.** Authentic evidence binds
  `(scope incl. scope generation, operation_id, outcome,
  envelope digest)` and, for `Applied`, the canonical result +
  assigned revision (contract §4) or its versioned delta. Evidence
  presented for any other scope releases nothing (already frozen
  client-side; I8.2 makes the server's issuance carry enough to
  verify).
- **I8.3 [DECIDED] `evidence_ref` uniqueness per issuer, namespaced
  for the frozen slot (C-I8.4-3).** An issuer never reuses a
  reference for a different assertion. Because the frozen replay
  check compares the ref string only (single issuer-blind slot),
  refs **presented to the frozen reconcile path must be
  issuer-namespaced (or globally unique per record)** so the
  check cannot cross issuers; host construction of
  `StartedEvidence` owns the namespacing. Namespacing must be
  **injective over (verified issuer identity per I8.4(b), scope,
  operation_id, outcome, and issuance instance)** — or some
  injective equivalent — so
  neither cross-issuer nor *same-issuer* ref reuse can collide in
  the frozen slot (an issuer-prefix alone does not cure
  same-issuer reuse: `StillUncertain` ref "1" then `NotApplied`
  ref "1" from the same server namespaced identically still
  swallows the resolution). The prefix must derive from the
  **verified** issuer identity, never the asserted
  `authority_id` string (spoofable by an operator assertion
  claiming the server's id). Server refs are namespaced by the
  host at construction; the server's per-issuer uniqueness
  obligation remains, but host construction must not depend on
  it for correctness. *Attack:* ref reuse —
  or cross-issuer collision in the blind slot — makes the replay
  check (`AlreadyReconciled`) swallow a genuinely new assertion
  (e.g. operator `StillUncertain` consuming the slot ahead of a
  genuine DownstreamStatus `NotApplied` with the same ref) —
  fail-safe (stays uncertain) but a liveness/spec violation the
  issuer/host must not commit.
- **I8.4 [DECIDED] Verification point is the host classification
  boundary (T3).** Frozen delivery consumes `TransportOutcome` /
  `StartedEvidence` structs with unauthenticated string ids; M6
  does not change those types. Authenticity is therefore
  established where wire responses become those structs: the host
  adapter verifies (endpoint-authenticated channel and/or signed
  evidence, per endpoint declaration) *before* classification.
  Verification has three distinct parts (adversarial-review
  additions); endpoint authentication alone discharges none of
  the last two:
  The three feeding paths have distinct correlation mechanics and
  (a)/(c) attach per path: (i) synchronous transport closure
  (correlation by invocation context), (ii) async ack channel →
  `record_completion` (host-side token+digest map; the frozen API
  carries neither), (iii) polled status → `reconcile_started`
  (digest + fresh query + generation re-minting, C-I8.4-3).
  **(a) Correlation.** Correlation values are minted per attempt
  by the host, are carried **inside** the channel-authenticated/
  signed response payload (not solely in unauthenticated routing
  headers — a relay or co-tenant swapping headers must not be
  able to re-associate a genuine response), and are checked
  against the in-flight map keyed `(scope, operation_id,
  envelope digest, attempt)`; responses with no live entry are
  discarded as no-evidence, including late-genuine responses
  arriving after eviction (frozen `record_completion` acceptance
  does not rescue host-side misassociation — the host simply
  never presents them). Correlation tokens are **unguessable,
  single-use**, and minted per host attempt (a guessable
  sequential token in a shared async channel lets a co-tenant
  pre-claim the map slot). Tokens travel **outside the
  fingerprint-scoped bytes on the request side**
  (transport/auth channel), are echoed inside the authenticated
  response blob, and are ignored by server dedupe and fingerprint
  comparison (a per-attempt value inside the envelope would
  manufacture I3.2 mismatches on every retry). Single-use
  consumption occurs at successful host presentation; a discarded
  duplicate acknowledgement is recovered by status re-query, on
  which the server reissues evidence bound to the new attempt's
  token with a fresh per-issuance `evidence_ref`;
  stored-outcome verbatim return (I2.2) binds outcome fields, not
  blob bytes (R4-12). The map check and the frozen
  presentation must be **atomic with respect to eviction and
  reclaim in the host** (one host-side step: present, or
  discard — no check-then-present window in which
  eviction/reclaim intervenes; frozen completion landings are
  unfenced, so only this host atomicity prevents stale-attempt
  evidence from landing as current). **Scope (R4-13):** the
  atomic step covers host-internal eviction, reclaim, and the
  I9.4(ii) currency check explicitly, held across the frozen
  presentation call; it makes no claim about server-side
  transitions after issuance, whose safety for completion
  evidence follows from I1.1 (`Applied` absorbing), I1.5 (ART
  non-transition), and I9.2(c) (disposition bans), and for
  non-completion evidence from frozen token fencing. Discarding
  genuine `Applied` evidence for staleness is a liveness choice,
  not a safety requirement (I9.4). Hosts must distinguish
  **transport correlation identity from frozen attempt
  generation**: evidence presented as current-attempt must
  satisfy both the live token entry *and* I9.4(ii) currency at
  presentation time (a fresh token does not cure a reclaimed
  coordinator attempt — server evidence carries no attempt
  generation, so "attempt currency" in (c) is host-minted
  correlation plus frozen `attempt_count` checks at the landing
  paths, never a server-carried attempt field). Byte-exact echo of `(scope incl. scope
  generation, operation_id, envelope digest)` (I8.2) is required
  in addition. *Attack:* operation B's authentic response delayed
  and associated with in-flight operation A on the same
  authenticated endpoint — endpoint authentic, evidence wrong
  for A. Correlation failure is *no evidence*: misassociated
  responses are discarded with a diagnosable host error, never
  classified by best-effort matching.
  **(b) Semantic binding — single authenticated blob.** All
  asserted fields — issuer identity bound to the fact
  class/endpoint declaration (the `authority_id` string is
  verified, not trusted), scope incl. scope generation,
  operation_id, outcome kind, terminal/UA code where present,
  definitive-eligibility bit (Q6), envelope digest, correlation
  token (a), `evidence_ref` (I8.3), guarantee class for UA
  answers, **UA remedy class (I6.2(f)) and suspension binding
  values (`capability_fence` at suspension and/or server
  challenge nonce, I6.2(d)) for UA answers, fingerprint algorithm
  identifier wherever a digest appears, signing-key identifier
  and trusted-time issuance-proof digest (validity window),
  incarnation,**
  assigned revision and catch-up reference/tier for `Applied`
  (full or reduced, I10.3(d)) **with tier ∈ {full, reduced,
  projection-unavailable} as an asserted value distinct from
  the catch-up reference, catch-up reference for minimal-tier
  Terminal answers, and asserted definitive-provenance class
  (chain-unbroken / plain, I10.3(d)) for Terminal answers from
  which the eligibility bit is derived — a blob whose bit and
  provenance class disagree is unverifiable (no-evidence)**,
  rotation-unavailable declaration (generation, metadata version)
  where present, canonical payload integrity for full Applied — must be
  bound in **one** authenticated blob; component-wise
  verification across separately-authenticated fields does not
  satisfy (b). *Attack:* `{signed: (scope,id,digest)}` spliced
  with unauthenticated `{outcome: Applied, revision: 99}` from a
  genuine `Progress` blob for the same operation — component-wise
  verification passes an assertion that was never made.
  **(c) Replay & freshness.** Synchronous responses are bound to
  their request context (a); stored/polled evidence additionally
  carries issuer-namespaced `evidence_ref` uniqueness (I8.3) and
  the **scope generation** and revision it asserts about, and
  the consuming host must check attempt currency where the
  evidence carries it (I9.4(ii)) — replayed *genuine* evidence
  for a superseded attempt must not be presented as
  current-attempt evidence; evidence minted for attempt
  generation `g` is stale for reconcile after reclaim
  (`attempt_count > g`), so hosts must re-poll and re-mint
  rather than replay (C-I8.4-3).
  Replay of genuinely bound evidence for the same scoped id and
  outcome is idempotent client-side by frozen rules (duplicate
  `Applied` decisions are stable, I2.2).
  Evidence that crosses a trust boundary unverified (stored
  status responses, relayed assertions) requires cryptographic
  verification at consumption, because channel authentication
  does not survive storage/relay. **[UNRESOLVED]** the minimum
  mechanism per evidence kind — to be fixed as endpoint
  declarations (§9 defers mechanics, not the requirement):
  seed position is *channel-authenticated synchronous responses
  suffice for transport outcomes consumed immediately; stored or
  polled status evidence (T4) must be verifiable at consumption
  (signed or equivalently bound), because it is consumed later,
  possibly offline, possibly after relay.*
  **Validity window (C-I8.4-2/D3-P4/R5-4).** Stored evidence
  carries the signing-key identifier and an **issuance proof
  bound to a declared trusted-time source**. The issuance proof
  must be (i) authenticated **independently of the
  evidence-signing key**, (ii) bound to the digest of the single
  I8.4(b) blob including signing-key id, and (iii) verifiable
  against a trust interval the host establishes without trusting
  issuer-asserted time: trusted timestamping, or host receipt
  anchored before the revocation announcement. Rotation/
  revocation announcements are accepted only over the
  **enrollment-pinned authenticated channel** (trust root
  declared at enrollment in endpoint metadata); announcements
  authenticated only by a signing key whose validity they assert
  do not anchor. The host-clock skew bound is a **host deployment
  assumption** declared with the endpoint declaration; acceptance
  requires `receipt_time + skew_bound <
  revocation_effective` (conservative), and consumption during
  an undiscovered skew exceedance is a named residual.
  Host-tracked epoch maxima must be **durable**. Each time
  source's compromise exposure is declared per source (a
  single-TSA endpoint must say so; issuer-clock assertions and
  key-epoch numbers authenticated only by the signing key are
  issuer-asserted time and do not satisfy this clause). Evidence
  whose issuance proof is absent, beyond declared skew, or after
  host receipt time + skew is no-evidence. Grace windows after
  revocation must declare their forgery-exposure bound.
  Endpoints must declare the window or must not issue stored
  evidence across rotations (U6 mechanism may defer; the
  predicate may not). **Skew declarer (R7-4):** the skew bound
  used in the acceptance inequality is the **consuming host's
  own declared assumption for its own clock**; endpoint metadata
  may recommend a bound but does not discharge the host's
  declaration, and a host whose true skew exceeds its declared
  bound is outside this clause (named residual — consumption
  inside an undiscovered exceedance is unrecallable).
  **Restore stranding:** after a fail-closed re-enrollment,
  receipt-branch stored evidence whose anchors were lost is
  **permanently** no-evidence (re-established maxima are current
  maxima and cannot resurrect a lost pre-revocation receipt);
  rescue is only via the trusted-timestamp branch or server
  re-issuance under the current key — this stranding is the
  declared liveness residual of host restore. **Enrollment bootstrap (R6-4):** enrollment
  pinning is a host configuration act authenticated out-of-band
  (or via a pre-existing trust root), completed **before** any
  announcement is accepted as anchoring; announcements received
  before pinning completes anchor nothing, and endpoint metadata
  is trusted only as retrieved over the pinned channel after
  pinning. **Receipt durability:** receipt anchors are recorded
  durably (append-only under the declared host trust assumption)
  at receipt time; a receipt value reconstructed after the fact
  anchors nothing. **Host restore:** host restore of epoch
  maxima, receipt anchors, or the pinned channel is a
  domain-reinitialization event — maxima and anchors are
  restored atomically together or the host store is re-enrolled
  fail-closed (stored evidence is no-evidence until maxima are
  re-established over the pinned channel — for TSA-branch
  evidence; receipt-branch evidence per the stranding sentence
  above); the I9.1 restore
  discipline extends to host trust state.
- **I8.5 [DECIDED] OperatorAssertion boundary (C-I8.4-4).**
  Operator-sourced evidence does not satisfy I8.1/I8.2 and
  confers no M6 guarantee: frozen reconcile accepts it for
  `Applied`/`ResponsibilityTransferred` subject to replay-slot,
  certainty-contradiction, generation, and time checks — no
  digest, liveness, or server-evidence binding exists in the
  struct — so it can complete a record as `CertainApplied` with
  no server evidence at all. Hosts admitting
  it must authenticate operator identity and basis out-of-band,
  must preserve source fidelity when constructing
  `StartedEvidence` (never relabel operator evidence as
  `DownstreamStatus` — frozen rules reject relabelled
  `NotApplied`, and I6.1 landings depend on label fidelity), and
  must not present operator `Applied`/
  `ResponsibilityTransferred` as discharging canonical-result
  carriage (contract §4) or ART capture (I1.3/I1.5).

**Ownership.** Issuance: receiver (only it knows its transaction
history — cf. I6.1 provability). Verification: client host at T3.
The delivery layer neither issues nor verifies (frozen); it binds.

**Concurrency / crash.** Authenticity is crash-irrelevant except
replay: a response replayed after receiver restart must still
verify (signatures/keys outlive process) or the channel model
must state its session guarantees. Key rotation is an endpoint
declaration concern, recorded as **[UNRESOLVED]** detail.

**Failure & ambiguity.** Unverifiable evidence is treated as *no
evidence* (client stays `Uncertain`, surfaces a diagnosable
verification failure — never a silent downgrade to a weaker
outcome, contract §8.4). Partial verification (authenticated
channel, garbled payload) ⇒ classification refuses completion
kinds entirely.

**Frozen compatibility.** `evidence_ref` replay, generation
binding, and source-variant rules already exist client-side
(audit-6 m2); I8.1–I8.3 add the missing issuer side of the same
checks. `OperatorAssertion` remains a distinct, explicitly
operator-trusted source — M6 neither upgrades nor downgrades it;
host policy decides its admissibility (frozen behavior preserved).

**Host obligations / non-claims.** Hosts own key/channel
management and the verifier. M6 makes no claim for deployments
where host classification consumes unauthenticated wire data —
that deployment cannot assert any M6 evidence guarantee, and its
client records correctly remain whatever unauthenticated
classification produced (documented precondition, §11(b)-style).

## Q9. Generation freshness

Terminology: **scope generation** (namespace rotation) vs
**attempt generation** (claim epoch) — see header. Both are
"generations"; conflating them produces wrong invariants.

**Invariants**

- **I9.1 [DECIDED] Scope-generation head.** Per namespace the
  server maintains a monotonic current generation. Mutations for
  generation `< head` (stale) are rejected under I9.2; mutations
  for generation `> head` (future) are *never* definitive and
  never terminal-recorded server-side: they answer
  `Retryable`-class (transient), because the generation may
  become current. **Declared endgame required (C-I9.1-1):**
  future-generation `Retryable` consumes frozen attempt budget
  and, if the head never arrives, converts client-side to a
  permanent `BudgetExhausted` + `Uncertain` record with no
  frozen un-terminal path and no server definitive proof ever
  issuable. Endpoints must therefore declare the intended
  endgame — visible terminal+`Uncertain`, with new-operation
  re-issue after head sync licensed by the server's
  never-recorded guarantee (re-mint is safe *only* because
  nothing was captured; certainty meanwhile stays honestly
  `Uncertain`) — or classify future-generation as UA-paused
  under I6.2 instead. **Lane disposition is part of the endgame
  (D3-M1):** re-mint under the same ordering lane is not a
  remedy while the BudgetExhausted predecessor stands
  (C-LANE-1/D3-LANE — only `completed` unblocks); the endgame
  must state the predecessor's lane disposition or declare the
  out-of-coordinator successor mechanism (U16). The UA-paused
  alternative (R4-16) requires the I6.2(b′) capture
  (`Unknown → Accepted(UA-suspended)`) with declared initial
  fence and binding values in the UA blob/status answer; its
  exit when the head never arrives is principal abandonment
  under its own remedy class (I6.2(f) future-generation class,
  successor `Terminal(generation_abandoned)`; purge is not).
  Resume on head arrival is server-side (revalidated per
  I6.2(c)) or principal-remedy-triggered. **Budget edge:**
  endpoints choosing the UA alternative must issue it on
  **first presentation** (or declare reserved attempts) — a UA
  landing reachable only on the final budgeted claim is
  self-defeating (local resume then terminalizes unstarted at
  frozen budget exhaustion, client undiscoverable thereafter).
  Remedy and head-arrival resume must be presentable/
  discoverable **without a frozen claim** after a local UA pause
  at budget exhaustion (server-side resume + reconcile landing
  per I6.1), and the I6.2(e) poll→retry cycle must be
  budget-guarded. **Guard accounting (R5-8):** the budget guard
  counts **every claim-consuming discovery cycle** — poll→retry
  cycles, stale-claim UA non-landings (token-fenced UA lost to
  reclaim; first presentation itself can lose the fence), and
  re-presentations — maximum declared cycles ≤ remaining budget
  after first-presentation UA capture, host-sized per R4-17.
  The guard also counts the **terminalizing claim attempt**: a
  cycle that reaches claim eligibility at
  `attempt_count == max_attempts` terminalizes the exhausted
  record (started or unstarted, per the frozen claim filters)
  without incrementing — cycle-consuming though not
  claim-consuming (R6-8). Where remaining budget after
  first-presentation UA capture is **zero**, the declared
  endgame must be the claim-free one (server-side resume +
  reconcile landing on the started/`Uncertain` record); a local
  resume followed by a claim attempt in that configuration is
  declared to terminalize unstarted and must not be the
  discovery path.
  **Landing preconditions:** head-advance resume and
  resume-revalidation-failure terminals are discoverable by
  status poll without a claim; revalidation-failure terminals
  land client-side only via reconcile re-mint (requires a
  started/`Uncertain` record; never-started exhausted records
  are the I6.1 dead-evidence residual, cross-referenced here),
  resume-to-capable lands only when application follows and
  status shows `Applied`. Remedy and abandonment signals for
  this class travel on a **claim-independent host channel**
  (never via frozen attempt claim), with binding values
  enumerated in the I8.4(b) blob (R5-9(i)).
  A future-generation op must **never be captured capable**.
  **Rotation-unavailable case (R7-3):** where rotation is declared
  unavailable for the op's generation (I9.2(c)), the Retryable
  endgame is the visible terminal+`Uncertain` record (re-mint
  licensed only on head sync or principal abandonment of the
  predecessor's intent) and the UA endgame's exit is principal
  abandonment (head arrival never comes); neither alternative
  may present rotation as forthcoming while the declaration
  stands.
  Unbounded forever-`Retryable` without a declared endgame is
  not conforming. **Head monotonicity
  precondition (D3-M3):** head restoration across a rotation
  boundary (e.g. backup restore) voids I9.2/I10.3(b) guarantees
  unless the **entire serialization domain state** — dedupe,
  presentation records, minimal tombstones with provenance flags
  (I10.3(d)), capability fences and suspension states, **the
  incarnation allocator state**, entity versions, revision log,
  **and snapshot-regeneration state (I10.3(d) inequality)** — is
  restored atomically to the same
  point; partial restore voids I9.2/I10.3(b) and I6.2 guarantees
  wholesale (reissued revisions/fences already observed by
  clients; resurrection of UA-suspended ops whose abandonment
  committed pre-restore). Deployments must declare restore as a
  domain-reinitialization event, not a rollback.
  *Attack (accepting stale generations):* a stale-gen write
  accepted under its own low-generation scope dedupes and applies
  in a subset the current-generation client will never read via
  catch-up; the originator releases ownership on `Applied` while
  the truth it needs lives in an orphaned scope — silent
  divergence, the exact failure §10 convergence forbids. Rejection
  is the only convergence-safe policy for synchronized classes.
- **I9.2 [DECIDED] Stale scope-generation rejection is
  tx-recorded Terminal** (hence `DefinitivelyNotApplied` under
  I6.1, subject to the post-purge provability restriction in
  I10.3): the operation's effect is provably not applied and —
  recorded terminal under that scoped id — never will be. The
  client's remedy is a new operation in the current generation
  (new id; the old record reconciles visibly, I6.4). Two ordering
  conditions are part of the invariant (adversarial-review
  additions):
  **(a) Dedupe precedence.** Generation validation applies only
  to *new* operations. Acceptance first resolves any existing
  canonical record by scoped id: fingerprint match ⇒ return the
  stored outcome verbatim within full-record retention (reduced
  evidence per I10.3(d) within minimal-tombstone retention)
  regardless of the current generation head (an operation accepted under generation 4 and retried
  after rotation to 5 is a duplicate, never retroactively
  "stale"); fingerprint mismatch ⇒ I3.2 presentation path. Only
  when no canonical record exists does the generation check run.
  *Attack:* checking generation before dedupe would record an
  already-accepted operation as stale Terminal on its ack-lost
  retry — rewriting history (I2.2 violation) and telling the
  client `CertainNotApplied` about an applied effect. Excluded
  by (a)'s ordering. Symmetrically, a future-generation
  submission (`> head`) is never terminal-recorded (I9.1) and,
  checked only in the no-canonical-record branch, cannot shadow
  a real current-generation operation.
  **(b) Shared serialization with rotation (C-I9.2-2).**
  Generation validation, canonical insertion, and scope rotation
  must **conflict on a single head row** (or equivalent predicate
  lock): both rotation and acceptance lock/conditionally-write
  the namespace head row held to commit, so a concurrent rotation
  either precedes validation or aborts the acceptance
  transaction. Head advancement and its log entry commit in the
  same transaction. *Attack (phantom):* under snapshot isolation,
  "head read inside the transaction" as max-generation over a
  versioned log does not exclude rotation — the acceptance
  snapshot predates the rotation insert, reads head=4 twice
  inside its transaction, and commits a gen-4 canonical after
  the rotation entry. Temporal inclusion ≠ conflict domain; only
  the head-row conflict excludes it. **Abort mapping
  (C-I9.2-1):** a serialization-aborted acceptance transaction
  must be answered `Retryable`/`Unknown` — never definitive,
  never terminal-from-aborted-state; the retry reclassifies from
  committed state (dedupe precedence, then generation check).
  **Abort-signal reconciliation (R6-6):** the serialization-abort
  answer carries a **distinct wire error code within the
  Retryable/Unknown class** (amending this mapping for that code
  only); it is consumed inside the host closure and converted to
  a frozen outcome only when the within-attempt bound is
  exhausted; loop resends are byte-stable with the correlation
  token outside the fingerprint (I8.4(a)). Generic
  `Retryable`/`Progress` answers without the distinct code do
  not satisfy the within-invocation retry discharge (I1.4).
  **(c) Pending `Accepted` at rotation
  (C-ROT-1/D3-M2/R4-5/R4-6/R4-7).** Rotation must linearize
  disposition atomically with head advancement. Two conforming
  shapes:
  *Single-transaction shape* — in the rotation transaction,
  every pre-rotation `Accepted` operation transitions either by
  completed application (**drain**) or to its declared terminal
  outcome; permitted only when pending-set size and disposition
  duration are within the declared bound (disposition duration
  under the head lock is declared load for the I1.4 abort bound,
  U12/U13).
  *Rotation-pending fence shape* — permitted only when
  (i) the fence transaction durably records the frozen pending
  set and **blocks new capable captures and new ART issuance**
  for the pre-rotation generation (apply/resume conditionality
  alone is insufficient), (ii) head advancement occurs only
  after every recorded operation is dispositioned, and
  (iii) crash recovery completes disposition of the recorded
  set before any acceptance, apply, or resume reopens. **Fence
  duration basis (R8-3):** the marker transaction durably
  records fence start as a **pair: (commit sequence at marker
  commit, domain-clock timestamp of marker commit)**, where the
  timestamp is taken from a **declared realtime domain clock
  comparable across crash and recovery** (a boot-relative
  monotonic reading does not satisfy this clause), whose skew
  and backward-step bound are declared. The declaration states a
  **wall maximum (mandatory)** and may additionally state a
  commit-sequence maximum; **exceedance of either declared
  measure compels abort**, measured from the original pair on
  both measures; recovery computes elapsed from that clock and
  compels abort no later than the declared maximum plus the
  declared bound — clock steps within the bound do not extend
  the fence past it. Crash recovery resumes the same marker
  against the original pair on both measures — idle or
  crash-before-commit recovery cycles therefore cannot hold
  the fence past the maximum (R10-5). A marker transaction crashed before commit started
  no fence: no marker, no recorded set, captures proceeded
  lawfully, the abort counter is unchanged, and rotation may
  re-attempt. A recovery abort is an abort transaction for
  counter purposes (R9-3).
  Abort (thaw) does **not** advance pending records' fence
  values; in-flight drain-apply transactions serialize per
  I6.2(b) (commit-first stands; abort-first thaws capable subject
  to apply-time revalidation).
  aborting the rotation (lifting the fence) is lawful any time
  before drain completion (I9.2(c) abort gate); committed
  dispositions stand under the unchanged head. (Both naive orderings —
  head-first, disposition-first — leave crash windows in which
  pre-rotation work applies post-rotation; the fence/recorded-set
  predicates are what close them, not the word "recovered".)
  **Quiesce & drain timeout (R4-5/R5-3/R6-3):** quiesce is a
  **durable marker transaction**; every capture/ART-issuance
  transaction for the draining class/generation must
  conditionally transition on the **quiesce marker itself**: a
  predicate/key-range lock on the marker (added to I1.4's
  enumerated predicates), held to commit; a capture racing the
  quiesce transaction aborts and reclassifies (head epoch +
  fence value alone are quiesce-invariant and do not satisfy
  this clause — a transient head lock that releases before
  capture takes it refills the set unchecked). Drain begins at
  that marker; the pending set is frozen at quiesce and the
  drain bound applies to that frozen set. **Abort gate (defined, R7-3 — exactly one rule):** abort is
  lawful at any time before drain completion, including after
  terminalization commits — terminalizations and drain-applies
  already committed stand (absorbing, under the unchanged head)
  and enter catch-up as ordinary revisions; remaining pending
  ops thaw capable under the old head subject to apply-time
  revalidation against drain-applied state. The declared maximum
  fence-held duration, on expiry without drain completion,
  **compels abort** (not continued waiting). "Disposition" in
  this paragraph means any committed drain disposition
  (drain-apply or terminalization) — both stand on abort; no
  sentence of this clause bars abort after a disposition
  commits. **Abort counter:** durable domain state incremented
  atomically in each abort transaction (all abort causes for the
  generation count); reset only on successful head advancement
  (which ends the generation); reaching the declared bound flips
  the unavailable declaration in the same transaction. After a
  declared bound of abort cycles (cumulative per generation;
  reset only on head advancement) the endpoint must
  declare rotation unavailable for that generation and must not
  re-attempt rotation for it while the declaration stands.
  The unavailable declaration is carried as an asserted field of
  the I8.4(b) blob and of I2.5 status answers, stating
  (generation, metadata version); for `==head` ops it is
  advisory (capture/apply proceed under the unchanged head).
  Hosts must not rely on a stale cached declaration. **Lifecycle
  (R8-3):** the declaration is **permanent for the generation**
  (reset only on head advancement, which the declaration itself
  bars) — stated here as the declared consequence, not an
  omission: endpoints for whom a later-empty pending set should
  re-enable rotation must declare a clearing rule (e.g. pending
  set empty + declared re-check epoch) in endpoint metadata
  instead, and that clearing rule must state the abort counter's
  disposition on clearing (reset, as a second named reset
  exception to the head-advancement rule, or retained with the
  re-flip threshold stated) (R9-3). I9.1's
  endgames state their disposition when rotation is unavailable
  for the op's generation (both alternatives — the text is in
  I9.1 itself, not merely asserted here).
  **ART-issued operations are exempt from
  terminalization and must drain** (I1.5); an endpoint that
  cannot drain its ART pending set must not rotate while it is
  non-empty, and must declare this rotation precondition.
  Non-ART operations timeout-disposition to their declared
  terminal outcome within the bound.
  **Eligibility (R4-7):** a rotation terminal (capable or
  UA-suspended) is definitive-eligible iff (i) the endpoint is
  strong-class with all executors inside the I6.2(b) domain **as evidenced at creation (in-domain eligibility-flag read per I10.3(d), held to commit)**,
  (ii) the disposition transaction won the (incarnation, state,
  fence, fingerprint) conditional of R4-1 for that operation, and
  (iii) that win is recorded in the record's provenance
  (I10.3(d)) atomically with the terminal; the wire bit is
  derived from (iii), never from the code. Landing on a
  UA-paused or otherwise locally paused record follows I6.1's
  path conditions (reconcile re-mint or attempt-path
  re-presentation); eligibility asserts server-side provability
  only. ART-issued operations receive no rotation terminal
  (I1.5/R4-5). UA-suspended operations terminalized at rotation
  lose resume semantics by declaration (remedy is
  new-operation-new-id, I6.4) within these eligibility rules.
  Dedupe precedence (a) protects already-`Applied` duplicates
  across rotation; it does **not** license post-rotation first
  application of a pre-rotation capture.
  *Counter-attack:* could a legitimately in-flight operation
  cross a rotation and be killed unfairly? Yes — and that is
  correct behavior made visible per (c): rotation is a declared
  breaking boundary (new scope), in-flight old-gen work must be
  re-issued deliberately, never smuggled across. The client spine
  fence normally prevents the send at all (frozen); I9.2 is the
  server backstop for permissive-authority standalone paths
  (§3.6 of the investigation).
- **I9.3 [DECIDED] Evidence binds scope generation.** Server
  evidence carries the scope generation it was issued under
  (I8.2); client-side scope binding already rejects cross-generation
  evidence. This closes the *scope-generation* half of freshness.
- **I9.4 [DECIDED decomposition] Attempt-generation freshness
  (m3 closure) decomposes into three obligations:** (i) server —
  evidence is attempt-boundable: issued per delivery attempt with
  the envelope digest + revision, so a host *can* tell which
  attempt it answers (I8.2 binding includes envelope digest;
  revision orders evidence causally); (ii) host ack channel —
  must feed `record_completion` only attempt-current evidence
  (frozen API has no generation parameter and gains none);
  (iii) delivery — binds scope+id and (for reconcile) attempt
  generation, already proven. **Non-claim preserved:** if (ii)
  is violated by a host, a stale same-scope ack can still land —
  that is the documented m3 residual, now with (i) making the
  host's obligation dischargeable. M6 does not pretend the frozen
  API changed.
  *Attack on "completion is unfenced" (audit-6) vs freshness:*
  an old attempt's genuine `Applied` landing after reclaim is
  *correct* **on the unfenced paths** (attempt-path completion,
  `record_completion` — evidence outranks ownership,
  I6.1-compatible); reconcile-path Applied is generation-gated
  and lands only via current-generation re-mint (I8.4(c)) —
  attempt-generation freshness governs *which* evidence the host
  may present as current, not whether genuine application
  evidence counts. The two rules compose; neither cancels the
  other.

**Ownership.** Head maintenance and stale/future policy:
receiver. Spine/head guard client-side: frozen. Ack-channel
currency: host (ii).

**Concurrency / crash.** Rotation vs in-flight acceptance races
serialize at commit: an operation committed before rotation
stands (its revision precedes the rotation entry); one classified
after sees the new head and rejects per I9.2. Crash cannot split
head advancement from its log entry (membership/head changes are
versioned log entries, I5.4, same transaction discipline as I1.1).

**Failure & ambiguity.** Future-generation `Retryable` must carry
a diagnosable code (never presented as user error, contract §6
handshake spirit). Handshake version mismatch (contract §6) is
the same species: typed, diagnosable, never silent downgrade —
**[DECIDED]** as a handshake invariant, mechanism per endpoint.

**Frozen compatibility.** Spine apply-or-drop on bootstrap
`(contract version, revision)` already anticipates generation
checks client-side; I9.x gives the server half. No frozen API
changes (I9.4(ii) is host discipline).

**Host obligations / non-claims.** Hosts must supply a real
`ScopeAuthority` on standalone paths or accept that their fence
is vacuous while I9.2 still bounds damage server-side. Ack-channel
currency (ii) is a named host obligation in the freeze non-claims.

## Q10. Retention and deduplication-horizon alignment

**Horizons.** `H_dedupe` (server dedupe/status retention),
`H_entity-tomb ≥ H_dedupe + max offline window` (I7.3, entity
tombstones), `H_dedupe-min` (minimal dedupe tombstone retention,
I10.3(d)), `H_receipt` — distinct horizons with independent
declarations; equal formulas are a deployment choice, not an
identity (C-F7).
(client command-receipt retention, frozen §7), and client
`W_max` = maximum time a delivery record can remain
unresolved-and-retryable (attempts × backoff + reconcile polling),
**excluding** server-`UserActionable` pauses. The exclusion is
*not* because paused lifetimes are bounded — they may be
unbounded — but because strengthened I6.2 makes the paused
operation provably unapplied with no capable executor for the
entire pause, so no retention clock needs to bound it (I10.3).

**Invariants**

- **I10.1 [DECIDED] `H_dedupe > W_max`** for every operation class,
  declared per endpoint. Within the horizon: duplicates always
  dedupe (I3.3), status always answers (I2.1), terminal codes stay
  stable. The horizon is sized from client-side maxima the server
  cannot observe directly — hence *declared*, and a deployment
  whose real `W_max` exceeds the declaration has left the
  guarantee (precondition, not a runtime detection).
- **I10.2 [DECIDED] `Accepted` is never purged.** ART capture
  (I2.3) may be forgotten only after transition to `Applied` or
  `Terminal` — explicitly including UA-suspended `Accepted`
  (I6.2): a suspended operation is unfinished, not dormant
  garbage, and its record is the durable proof its pause was
  non-applying. Purging `Accepted` breaks the ART guarantee at its
  foundation (client released ownership; server lost the work).
  *Attack:* "Accepted is rare/long-lived, purge the tail" ⇒
  silent loss of released operations. Excluded absolutely.
  **Liveness precondition (C-I10.2-1/D3-K4):**
  `Accepted(capable)` liveness — eventual apply-or-terminal by
  the executor — is an endpoint declaration precondition for
  ART-capable endpoints; stuck-executor accumulation beyond a
  declared bound **stops new ART issuance** for the class
  (existing records follow the I1.5 non-conforming-capture
  disposition; rotation consequence per I9.2(c) drain rules) —
  it has no retroactive effect on already-landed ART completions,
  whose certainty cannot be recalled (R4-4). UA-suspended retention is
  bounded by the I6.2(f) abandonment transition (principal
  action), not by purge. Every other `Accepted` accumulation
  path must have a declared exit or this clause is an
  unbounded-retention requirement with no reaper — not
  conforming. Concretely: a **principal abandonment transition
  for `Accepted(capable)`** (serialized per I6.2(b) fencing,
  successor state `Terminal(abandoned)` with provenance per
  I10.3(d)) must be declared, **or** the endpoint must declare
  an executor-liveness bound covering non-ART capable records;
  the declaration joins U10/U12 in §11. (Abandonment signals for
  capable records obey the I6.2(d) capable binding — `(scoped id,
  capability_fence at issuance, single-use nonce)`, R4-3 — and
  ART-issued records are exempt from abandonment per I1.5.)
- **I10.3 [DECIDED] Post-purge honesty.** After horizon expiry the
  server may answer `unknown` and may treat redelivery as new —
  both only safe because I10.1 bounds who can still be asking.
  Three precision conditions (adversarial-review additions):
  **(a) UA-paused operations are safe at any age, by construction,
  not by horizon arithmetic.** Strengthened I6.2 guarantees at
  pause issuance: no effect applied, no executor capable of
  applying, identity/fingerprint preserved — and I10.2 retains
  the suspended record for the whole pause. Resumption after any
  duration is therefore a continuation whose application, when it
  happens, is genuinely the first. The previously stated shortcut
  ("UA issuable only pre-application") was insufficient:
  `Accepted`-but-capable operations could apply *while paused*;
  only I6.2(b)'s atomic capability withdrawal closes that.
  Insurance stands: hosts issuing UA under weaker semantics may
  not reuse this argument (named obligation, I6.2(g) guarantee
  classes). Theft of the argument by looser UA issuers is the
  residual risk, recorded as U9 with the class declaration that
  makes theft detectable.
  **(b) Generation enforcement survives dedupe expiry.** The
  generation head (I9.1/I9.2) is retained independently of dedupe
  records. A post-purge redelivery is classified: canonical/tombstone
  record exists ⇒ dedupe precedence (I9.2a); no record and
  generation `< head` ⇒ stale-generation rejection still applies
  (never accepted as new into the current generation); no record
  and generation `== head` ⇒ first acceptance (safe only under
  I10.1's precondition that no legitimate asker remains).
  **(c) Provability governs the definitive mapping at the purge
  boundary.** I6.1 requires proof. After purge, the server may no
  longer be able to prove a stale-generation (or any) operation
  was never applied — e.g. an operation applied pre-purge whose
  record has expired, redelivered post-rotation, must not be
  told `CertainNotApplied`. Rule: stale/any rejection maps to
  `DefinitivelyNotApplied` only when committed state (canonical
  record, presentation record *within its coupled lifetime*
  (I3.2: retained exactly while canonical/minimal tombstone is
  retained), or retained minimal tombstone below) proves
  non-application; a presentation record alone after tombstone
  expiry proves nothing and must never license definitive —
  otherwise it maps to plain `Terminal(generation_stale)` —
  scheduling stops, certainty is unchanged, and the client
  remains honestly `Uncertain`. **Recovery path for
  plain-Terminal post-purge records (C-I10.3-5):** such records
  are terminal visible dead-ends by design — certainty remains
  `Uncertain` permanently in the delivery record. Resolution of
  the underlying user intent comes from catch-up inspection
  (snapshot/log at or after the original revision), not from the
  delivery record; minting a replacement operation is licensed
  only when catch-up proves non-application for that endpoint
  (I6.4's exception). Note also the frozen lane interaction
  (C-LANE-1): successors in the same ordering lane may be held
  by the dead predecessor under frozen `lane_blocked` semantics —
  endpoints must declare the out-of-coordinator successor
  mechanism or accept the dead lane (U16).
  **(d) Minimal dedupe tombstones (C-I10.3-2/4/D3-K1/K2).**
  **[DECIDED]** Beyond full `H_dedupe`, the server retains a
  minimal tombstone per finished scoped id for `H_dedupe-min`
  (declared ≥ `H_dedupe + max offline window`; distinct horizon
  per C-F7): `(scoped_id, incarnation, fingerprint_digest,
  fingerprint_alg_id, outcome, revision?, terminal_code?,
  definitive_provenance)` — terminal
  code retained for Terminal outcomes, no payload/effect state,
  so (b)/(c) distinctions remain decidable and same-generation
  duplicates remain recognizable through the window any
  legitimate client could still ask within. The fingerprint is
  **digest-form** regardless of the I3.1 full-record form choice
  (D3-I2). **Precedence (R5-7/R7-7):** the creation rule governs
  over the chain-break sentence — "without a successor record"
  means no record **other than the expiring minimal tombstone**
  exists **at the expiry moment and is retained beyond it**
  (checkable at the purge transaction: a record that
  transaction does not purge, e.g. a renewed tombstone in the
  same incarnation; presentation records are never successors).
  **Renewal (R8-5):** renewal, where offered, is a domain
  transaction predicating on (incarnation, tombstone row, expiry
  value read); the purge transaction predicates on the same
  expiry value held to commit, so renewal/purge serialize under
  I1.4. In deployments offering no renewal or successor-creating
  transaction, no successor can exist and the chain always
  breaks at minimal expiry — stated in the endpoint declaration.
  A record created after expiry never rejoins
  the chain, and terminals derived from a plain basis are plain
  forever (flag copied verbatim, never recomputed).
  **`definitive_provenance`** records eligibility
  (D3-K1/R4-8) under this operational definition: **the dedupe
  chain for a scoped id breaks exactly at minimal-tombstone
  expiry without a successor record** — where "successor record"
  means a record **other than the expiring minimal tombstone**,
  in the same incarnation, existing at the expiry moment **and
  retained beyond it**; presentation records (coupled lifetime)
  are never successors. The chain-break sentence carries this
  definition (R6-7). Downgrade full→minimal
  does not break it and **copies `definitive_provenance`
  verbatim — the flag is computed once, at terminal creation,
  and never recomputed at downgrade or at duplicate return**. A
  terminal created while a canonical record, minimal tombstone,
  or presentation record with an eligible basis exists in the
  same incarnation carries the basis's provenance; a terminal
  created with no such basis (post-expiry rejection/
  reclassification) is plain forever. Presentation-record
  eligibility derives from its basis record's outcome and
  provenance in the same incarnation (R4-1). Rotation,
  abandonment, resume-revalidation, and apply-revalidation
  terminals are eligible only when (i) strong-class in-domain
  (R4-7(i)) **as evidenced at creation**: the creating
  transaction conditionally reads the in-domain
  guarantee-class/eligibility flag for the class (the R6-2 flag
  pattern) — the deployment act that enables a new fleet/
  declaration state for minting transactions **completes only
  after the eligibility-flag flip transaction commits**
  (declared in the deployment procedure, as I1.5 for the ART
  flag); mints committing before that flip commit are the
  declared race residual — the window is the flip transaction's
  duration (disabling flips), and serving minting transactions
  before the flip commits is non-conforming, not residual.
  **Enabling flips (R10-4):** for a flip to eligible, minting
  transactions served by executors or declaration states the new
  declaration does not cover stop **before** the flip transaction
  commits (the flip-duration window above bounds disabling
  flips, where the new uncovered fleet is gated until the flip
  commit; an enabling flip has no serving by uncovered executors
  at or after its commit). The creating
  transaction's eligibility-flag read is a conditional predicate
  **held to commit** (the I1.5 form) (R9-2), and
  provenance recording of executor/class-version alone does not
  discharge (i) (R7-7), (ii) their creating transaction won the
  R4-1 (incarnation, state, fence, fingerprint) conditional, and
  (iii) provenance records that win atomically. Provenance for
  (i)–(iii) terminals additionally records **executor/sink
  identity+version and guarantee-class declaration version at
  creation**; a change in either suspends definitive eligibility
  (flags mint plain) until re-declared — the I6.2(g) skew rule
  extended to derivation, so (i) is creation-time evidence, not
  a bare declaration (R4-7). Downgrade transactions predicate on
  **(incarnation, state=finished, provenance value read)**,
  held to commit (R4-7). All proofs in this clause
  inherit the I3.1 digest collision bound (add I10.3(d) to the
  D3-J1 list); for a digest-collided presenter against a
  minimal Terminal the definitive is truthful only because the
  incarnation is absorbing-terminal, and against a minimal
  Applied it is the declared collision residual. (Without the
  flag, a post-purge-created
  `generation_stale` terminal downgrades byte-identically to a
  genuinely definitive one and the next duplicate mints a false
  `CertainNotApplied` for an applied operation. **I6.1's
  enumeration is amended accordingly:** a committed Terminal
  licenses definitive only when its provenance is chain-unbroken
  (or it is a presentation record whose canonical/tombstone
  basis is chain-unbroken, I3.2 retention coupling); a terminal
  recorded after expiry is plain at creation and remains plain
  in every reduced form. Payload contents are not retained
  longer than `H_dedupe` (privacy minimization, cf. Q7/U8).
  **Downgrade atomicity:** full-record
  purge and minimal-tombstone insertion are a **single
  transaction on the dedupe key**; no committed state exists with
  neither record nor tombstone before minimal expiry (a crash
  between two commits would open a no-record window inside the
  protected horizon → double-apply within retention, violating
  I1.2). **Reduced evidence:** a duplicate against a minimal
  `Applied` tombstone returns reduced evidence
  `Applied(revision, catch-up-reference)` — canonical state is
  then obtained via delta at that revision or a snapshot ≥
  revision before projection (snapshot is the named fallback
  when the log has compacted past it, Q5). This reduced form,
  not verbatim canonical carriage, is what I2.2 means within
  minimal-tombstone retention. **Fetch-before-completion
  (R4-9/R5-5):** reduced `Applied` evidence must not be presented
  to any frozen completion path (attempt return,
  `record_completion`, reconcile construction) until the host has
  obtained canonical state **at fetch time** via delta at that
  revision or a snapshot ≥ revision containing the entity state
  or tombstone marker **for the presenter's (principal,
  subset)**; servability is predicated at fetch time per
  (principal, subset), not only at issuance. On
  fetch-unsatisfiable (access lost, subset removed, not servable
  to this presenter) the host must not complete: attempt-path
  transports return `Progress`/`Retryable`, async/reconcile hosts
  withhold presentation and re-issue via status query. (All three
  frozen paths are host-gated before the frozen call — closure
  return value, `record_completion` call timing, evidence
  construction — and lease expiry during fetch stales a
  fetch-failure non-completion only via reclaim/token change,
  while a fetch-success completion still lands unfenced; that
  asymmetry is declared here in token terms, not expiry terms.)
  **Fetch-loop endgame (R6-5):** fetch-failure cycles are
  claim-consuming cycles: either fetch retry is closure-internal
  within the R5-6 lease/within-attempt bounds, or returned
  `Progress`/`Retryable` cycles are counted in a budget guard
  (reserved attempts or the I9.1-pattern guard) and the endgame
  is declared — after local BudgetExhausted terminalization,
  fetch-gated completion proceeds via `record_completion` (which
  in frozen law has **no** started/`Uncertain` precondition —
  certainty must simply not be `CertainNotApplied`) or via
  reconcile on a started/`Uncertain` record at the current
  attempt generation. Fetch-guard and I9.1-guard cycles draw on
  the **single remaining frozen attempt pool** of the record and
  are jointly accounted in the declaration (two guards each
  sized "≤ remaining budget" independently can jointly
  overspend).
  The availability inequality binds servability to **every
  presenter in the enumerated universe entitled to
  duplicate-complete** (or, if presenter ≡ scope principal is
  required for that entitlement, the declaration says so and
  other presenters' permanent-`Uncertain` residual is named). Satisfying the availability inequality
  requires retaining tombstone markers for referenced entities
  in snapshot-regeneration state until minimal expiry,
  extending beyond `H_entity-tomb` for those entities (I7.3 is a
  floor). The reduced form is a declared narrowing of contract
  §4 carriage, satisfied only by this fetch-before-completion
  sequence — a catch-up reference alone is neither state nor
  delta and does not satisfy §4. **Availability inequality (D3-K2):** for every minimal
  `Applied` tombstone live during `H_dedupe-min`, the endpoint
  must retain the ability to serve a snapshot ≥ its revision
  containing that entity's state (or its tombstone) to **every
  presenter entitled to duplicate-complete** (R7-5; the
  tombstone's principal only when presenter ≡ scope principal
  is the declared entitlement, with other presenters' named
  permanent-`Uncertain` residual) — snapshot-regeneration state for such
  entities is retained at least `H_dedupe-min`, an inequality
  **independent** of `H_entity-tomb` and of Q5 log compaction.
  Reduced evidence whose fetch obligation is unsatisfiable must
  be declared projection-unavailable at issuance (tier/bit in the
  I8.4(b) blob), and hosts must not present it as full canonical
  carriage.
  **(e) Rebirth assumption (A-REBIRTH, C-I10.3-3/D3-K3).** The
  endpoint declaration must **enumerate the presenter universe**
  the horizons cover (client builds/coordinators, restore/backup
  behavior, manual re-enqueue paths, credentialed-replay stance)
  and name the party responsible for that enumeration.
  Presenters outside the enumerated universe are outside the
  guarantee **by declaration**, not by after-the-fact precondition
  failure; deployments with multiple client populations must size
  horizons to the union or declare per-population horizons
  (U7/U15). An un-enumerated universe makes I10.1's inequality
  unfalsifiable ex ante and is not conforming. After
  minimal-tombstone expiry, same-generation redelivery is first
  acceptance and re-applies — safe only under the declared
  assumption that **no presenter** (legitimate retry, offline
  wake, restored backup, manual re-enqueue, credentialed-replay,
  or **server-internal stale executor/dispatch messages** — the
  presenters incarnation binding exists to fence) presents the
  scoped id after expiry.
  Horizons cannot defeat credentialed replay of captured bytes
  (server-indistinguishable from a zombie retry); only perpetual
  tombstones can. Deployments whose threat model includes
  credentialed replay must retain minimal tombstones indefinitely
  or accept double-apply as a declared residual risk. The expiry
  bound must cover last-possible presentation (offline wake,
  restore, manual re-submission), not only frozen-coordinator
  retry windows (W_max counts a coordinator's attempts; presenters
  are broader).
- **I10.4 [DECIDED] Client horizons stay independent** (contract
  §7): purging delivery records never shortens receipt retention
  and vice versa — already frozen client invariants; the server
  horizon is a third, independent number. Alignment rule:
  `H_receipt ≥ server-authoritative window` for the same scoped
  id, so a re-submitted command within receipt retention always
  meets a server dedupe record still authoritative.
- **I10.5 [DECIDED] Unknown ≠ not-applied after purge.** A
  post-purge `unknown` status answer never licenses the client to
  conclude non-application (certainty stays `Uncertain`;
  reconcile treats unknown as no-evidence, §3.5/Q8). Only a
  tx-recorded Terminal licenses `CertainNotApplied` (I6.1).
  *Attack:* "server says unknown, therefore it never applied,
  therefore safe to mint a new id" — forges a new operation
  (I6.4 violation) and double-applies if the original landed.
  Excluded by I10.5 + I6.4 jointly.

**Ownership.** Server owns `H_dedupe`/`H_entity-tomb` enforcement and
per-endpoint declaration. Client owns `H_receipt` and its retry
windows (frozen). The *alignment inequality* is a joint deployment
obligation, declared in endpoint metadata, not runtime-negotiated.

**Concurrency / crash.** Purge is a background transition;
a delivery racing purge either dedupes pre-purge (committed
outcome returned) or arrives post-purge as new — serialization at
the dedupe key makes the boundary atomic. Purge never touches
`Accepted` (I10.2) nor tombstones within I7.3's floor.

**Failure & ambiguity.** Horizon mis-declaration degrades to
post-purge duplicate risk (I10.3) — detectable only by declaration
audit, hence the freeze non-claim below.

**Frozen compatibility.** Client purge invariants (delivery purge
never resurrects on late ack; receipt/delivery independence) are
already proven/frozen; M6 horizons are additive server-side.

**Host obligations / non-claims.** Deployments must declare
horizons & `W_max` and keep `H_dedupe > W_max` true; unbounded
offline duration voids I10.1 (named precondition). **[UNRESOLVED]**
numeric declaration format/location (endpoint metadata vs handshake
extension under contract §6).

---

## 11. Consolidated unresolved decisions

| # | Decision | Seed position in this spec |
|---|---|---|
| U1 | Fingerprint: exact bytes vs named digest; collision semantics | **[DECIDED disjunction]** exact canonical bytes (reference/first deployment) or digest as probabilistic precondition with named algorithm + stated collision bound as residual risk; "fail toward poison" only for detected inequality (I3.1, C-X4.1). Invariant-level pieces decided: algorithm identifier stored with every fingerprint, mid-retention change rules, collision-bound inheritance into I3.2/I6.1/I8.2/I10.3(c)/I10.3(d) proofs (D3-J1/R5-7); digest deployments block nothing else |
| U2 | Envelope placement: inside payload by convention vs distinct transport structure; canonical grammar | Delivery core parses neither; grammar fixed at implementation design (I4.1–I4.2) |
| U3 | Catch-up applicator tranche (with M6 server core vs following client tranche) | Invariants specified now (I5.5); sequencing **[UNRESOLVED]** |
| U4 | Definitive-eligibility code vocabulary (which declared codes may map to `DefinitivelyNotApplied`) | Admission rule is I6.1 provability + chain-unbroken provenance with operational chain-break definition and downgrade-copy predicate (D3-K1/R4-8); per-response wire bit inside the blob mandatory now (C-U4-1/D3-N2); code table enumerated per endpoint at implementation |
| U5 | AppendOnlyUnion deletion semantics | **[DECIDED]** typed integrity rejection `delete_not_supported`, I6.1-eligible (I7.4); other models require explicit different class/declaration |
| U6 | Evidence minimum mechanism per kind; key rotation mechanics | Validity-window **invariant decided incl. trusted-time independence** (I8.4/R5-4: issuance proof independent of signing key, digest-bound, enrollment-pinned announcement channel, declared skew bound + forgery exposure; fail-closed outside windows); mechanism (signature scheme, TSA/rotation mechanics) per endpoint declaration — mechanism deferral does not defer the predicate; bootstrap/restore predicates (R6-4) and skew-declarer/stranding (R7-4) decided in I8.4 |
| U7 | Horizon declaration format (endpoint metadata vs §6 handshake) | Declared, versioned, per endpoint (I10.1) |
| U8 | Tombstone content minimization vs privacy erasure obligations | Marker+version only; privacy review at implementation (Q7) |
| U9 | UA guarantee-class declaration (strong I6.2 vs weak) and theft residual | Class declaration required per endpoint (I6.2(g)) **and carried in every UA wire response/status answer inside the blob** (D3-F5) — reliance on I10.3(a) only for strong-class answers; theft by weak issuers reusing the strong retention argument is the residual risk, detectable via the carried class |
| U10 | ART eligibility declaration format (capture-time classification guarantee per endpoint/class) + executor-liveness / capable-abandon declaration (I10.2) | Invariant decided (I1.5/R4-4: closed check list bound to executor/sink version, in-domain sink, no re-performance, non-conforming-capture incident disposition); format deferred — blocks ART offering, not the rest of M6; ART-enabled flag predicate (R6-2/R7-2), eligibility-flag held predicate and lock-order position (R9-2), enabling-flip directionality (R10-4) |
| U11 | Presentation-record bound value per scoped id + partition key and authentication basis | Invariant decided: declared bound, digest-only storage, per-verified-principal counting precondition, global per-scoped-id cap (I3.2/R4-14); bound value and partition key per endpoint |
| U12 | Single-serialization-domain declaration (incl. multi-replica stance, head-restore policy per I9.1) | Invariant decided (I1.4/I9.2(b)); declaration must now also cover read-freshness stance/lag bounds + primary-bound watermark at issuance (D3-G1/R4-17/R5-6/R6-6), global lock order, abort-bound load model incl. rotation-disposition and churn load, and host budget-sizing duty (endpoint declares bound+load model, host sizes) (D3-G3/R4-17/R7-6/R9-4/R10-1/R10-3: commit-seq definition, closed bump set, RYW derivation, pacing form, salt freshness and epoch/seq recorder/quiesce discipline, restore re-seed outside the exhaustive list); format deferred — blocks multi-replica claims, not single-domain deployment ; spent-salt atomic reservation (R11-1) |
| U13 | Rotation-disposition atomicity + drain bound + ART pending-set precondition | Invariant decided (I9.2(c): durable quiesce marker with conditional capture predicate, fence-shape abort gate (single rule, R7-3), declared drain bound/timeout with ART timeout = abort-rotation, rotation-unavailable declaration surfaced in current-gen and future-gen answers); bound values and drain mechanics per endpoint ; fence-start pair basis and clearing-rule counter disposition (R9-3) ; fence realtime comparable clock, mandatory wall maximum, either-exceedance compels (R10-5) |
| U14 | Remedy/abandon signal epoch binding; placement mechanics | Invariant decided (I6.2(d)/D3-F3: single-use, fence+code+nonce bound, outside fingerprint); transport placement mechanics deferred |
| U15 | Presenter-universe enumeration + horizon-declaration authority | Invariant decided (I10.3(e)/D3-K3: enumerated universe + responsible party + union/per-population sizing); enumeration content per deployment |
| U16 | Lane successor mechanism after terminal predecessors | Frozen truth decided (D3-LANE: only `completed` unblocks in-coordinator); endpoints declare out-of-coordinator mechanism or accept dead lane per remedy path (I6.4/I9.1/I10.3(c)) |

## 12. Phase exit criteria

This specification is ready for implementation design when
reviewers accept or amend: the I6.1 provability rule, wire bit,
and path-conditional landings (Q6); I6.2 capability fencing,
remedy channel, abandonment exit, and guarantee classes (Q6);
ART eligibility incl. the async-classification dilemma (I1.5);
rotation × pending-`Accepted` disposition and head-row
serialization (Q9); presentation-axis query and retention
coupling (I3.2/I2.5); tombstone composition — tuple, reduced
evidence, downgrade atomicity, rebirth assumption, horizon
naming (Q10); evidence correlation/semantic binding/validity
windows (Q8); the global serializable-predicates/single-domain
invariant (I1.4); and the corrected frozen lane semantics
(C-LANE-1); ART×UA/rotation composition and capture-check
closure (I1.5); rotation-disposition atomicity and drain bounds
(I9.2(c)); minimal-tombstone provenance and snapshot-availability
inequality (I10.3(d)); presentation ordering/starvation
(I3.2); capability-fence epoch discipline across all transitions
incl. incarnation binding (I6.2(b)/R4-1); apply-time and
resume-time revalidation (I6.2(b)/(c)/R4-2); I2.3 transition
completeness (R4-3); ART quiesce/timeout and closed-world
verifiability (I1.5/R4-4/R4-5); rotation fence recovery
predicates (R4-6); weak-class rotation eligibility (R4-7);
trusted-time independence (I8.4/R4-10); blob field completeness
(I8.4(b)/R4-11); correlation-token placement and atomicity scope
(I8.4(a)/R4-12/R4-13); per-principal authentication precondition
(I3.2/R4-14); presentation loop bound (R4-15); future-gen UA
budget edge (I9.1/R4-16); lock-order/precedence reconciliation
and host budget sizing (I1.4/R4-17); presenter-universe
enumeration authority (I10.3(e)/R4-19); R4-era labels carry their R5–R11 amendments as
folded into the cited clauses. Adversarial review attacks these invariants with
concurrency/crash/stale-message scenarios *before* any API or
code work, per the agreed method. Frozen M4/M7 contracts are
not reopened by any outcome of that review; disagreements land
in §11 or in M6's own text.
