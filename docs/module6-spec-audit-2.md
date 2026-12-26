# Module 6 Invariant Specification — Second Adversarial Audit (Revised Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: revised `docs/module6-invariant-specification.md` (working tree),
against `docs/module6-boundary-investigation.md`,
`docs/client-server-truth-contract.md` rev. 3, and frozen client semantics in
`crates/app-model/src/delivery/mod.rs` (cited as `delivery/mod.rs:<line>`).

Verdicts: **holds** / **holds-with-missing-condition** (safe only if the stated
correction is added) / **fails** (false or unsafe as written). "Correction" =
exact clause-level change required, not implementation advice.

## Verdict summary

| Clause | Verdict | Headline reason |
|---|---|---|
| I6.1 definitive-from-committed-Terminal | holds-with-missing-condition | Core criterion sound; proof enumeration incomplete (tombstone-mismatch case), and landing on frozen paths is conditional (token-fenced attempt path, generation/time/source-fenced reconcile path) — spec both overstates ("no outcome in reconcile_started") and understates the constraints |
| I3.2 two-record mismatch model | holds-with-missing-condition (canonical-untouched safety **holds**) | No presentation-axis status query (lost definitive response is unrecoverable); presentation-record retention unbounded/uncoupled from canonical+tombstone; flooding unbounded |
| I6.2 UA suspension | **fails** | (i) No capability-fencing predicate required inside the apply transaction (stale-read executor applies after suspension); (ii) record-free UA on `Unknown` reopens I6.1 Attack A; (iii) remedy redelivery is indistinguishable from byte-stable retry; (iv) payload-changing remedy has no exit; (v) lost UA response leaves client undiscoverably suspended |
| I8.4 evidence verification | holds-with-missing-condition; stored-evidence-after-rotation **fails** as stated | (a) correlation token/authenticated-blob binding underspecified (out-of-blob outcome splice); (b) atomic signed binding of all fields not required; (c) no key-validity-window predicate (U6 blocks the invariant); issuer-blind frozen replay slot vs per-issuer `evidence_ref` uniqueness; `OperatorAssertion` channel unspecified |
| I9.2(a) dedupe precedence | holds (within full/minimal retention) | Logic correct given serializable dedupe read |
| I9.2(b) shared serialization with rotation | holds-with-missing-condition | "Head read inside transaction" does not exclude phantom rotation under snapshot isolation; serialization-abort response mapping unstated |
| I9.1 future-generation `Retryable` | holds-with-missing-condition | Frozen budget converts forever-`Retryable` into permanent `BudgetExhausted`+`Uncertain`; no recovery path stated |
| I10.3(a) UA-by-construction | holds-with-missing-condition (contingent on I6.2 fixes) | §11 contains no UA-theft item (dangling cross-reference); no endpoint declaration distinguishes strong vs weak UA issuers |
| I10.3(b) post-purge generation enforcement | holds-with-missing-condition | Sound for stale generations; pending `Accepted` operations crossing rotation are un-dispositioned (see N2) |
| I10.3(c) provability-gated mapping | holds-with-missing-condition | "Presentation record proves" is unsound unless its lifetime ≤ canonical+minimal-tombstone lifetime; same code string used for definitive and plain responses needs an explicit wire eligibility bit (U4) |
| I10.3(d) minimal tombstones | **fails** as written | Tuple lacks terminal code and canonical carriage, contradicting I2.2 "verbatim" and contract §4; full→minimal downgrade atomicity unstated; post-expiry same-generation rebirth (zombie double-apply) precondition/threat model unstated |
| I10.2 never-purge `Accepted` | holds-with-missing-condition | With no UA/abandon exit and no executor-liveness bound, this is an unbounded-retention requirement with no reaper |
| I3.1 digest collision "fail toward poison" | **fails** (unimplementable as stated) | A digest collision is indistinguishable from a duplicate by definition; cannot be detected-and-poisoned |
| ART × async classification (new, N1) | **fails** (composition) | `Accepted→Terminal` after ART issuance makes frozen `CertainApplied` (via `ResponsibilityTransferred`) a permanent lie; RejectOnConflict async capture has no consistent apply-time rule |
| Rotation × pending `Accepted` (new, N2) | **fails** (composition) | I9.2(a) dedupe precedence + I6.2 resume let pre-rotation captures apply post-rotation, contradicting I9.2's own "never smuggled across" |
| Lane-unblocking on Terminal (new, N3) | **fails** vs frozen code | `lane_blocked` (delivery/mod.rs:1369-1379) unblocks only on `completed`; Terminal/UA/budget-exhausted predecessors strand successors |
| Global isolation/fencing (new, X1) | holds-with-missing-condition | Every clause asserts serializable outcomes; none requires predicate revalidation/conditional writes at commit |

**Recommendation: another revision round is required before implementation
design.** The I6.2, ART/rotation-composition, I3.2-query-axis, and I10.3(d)
defects are safety defects, not wording gaps. §11 items U3, U7, U8 are
genuinely non-blocking; U1, U2 (remedy channel), U4 (wire bit), U6 (validity
window) currently block the clauses that depend on them.

---

## 1. I6.2 — suspension (verdict: fails)

Frozen reference points: `UserActionable` in the attempt path is
token-fenced non-completion evidence (delivery/mod.rs:1182-1191, 1244-1248);
it sets `user_actionable_code`, clears the claim, and **does not move
certainty** (still `Uncertain` after `mark_started`). `resume_after_user_action`
(delivery/mod.rs:1322-1345) is a purely local clear of that code — it carries
no remedy proof to the server.

### A1. Executor stale read applies after suspension commits — FAILS

Actors: executor E, suspender/classifier S, client C. Op X =
`Accepted(capable)`, fingerprint F.

1. E reads X (`capable`) in tx/read R_E, computes the effect outside any
   transaction.
2. S runs suspension tx T_S: reads `capable`, writes `UA-suspended`, **commits**.
3. S reads state (suspended, not applied) and issues `UserActionable` to C.
   C pauses.
4. E commits apply tx T_E, whose only predicates are the I1.1 dedupe unique
   key and `state != Applied` (both true). T_E applies the effect and writes
   `Applied`, overwriting `UA-suspended`.

Spec I6.2(b) says an apply racing suspension "either commits first … or
observes the suspension and cannot apply". That is an outcome assertion, not
a requirement. Nothing in I6.2/I2.3/I1.1 normatively requires: capability
revalidation **inside** T_E as a conditional transition
`Accepted(capable) → Applied`; a suspension incrementing a fencing counter
checked by T_E at commit; or that executors may read capability only inside
the apply transaction. "Under the same serialization as acceptance (I1.1)"
names the wrong transaction family: acceptance, suspension, and apply are
three writers to one row, and I1.1 only defines dedupe-insertion
serialization. Mirror attack against T_S: T_S snapshot-reads `capable` at
t0, E commits `Applied` at t1, T_S blindly writes `UA-suspended` at t2
(regressing an absorbing state, violating I2.2) because no
`WHERE state=Accepted AND capability=capable` guard is required.

External-executor variant (stronger): E is a queue worker dispatched a
"capable" message before suspension; the message copy exists outside the
transaction domain and cannot be recalled by any DB transaction. I6.2(b)'s
global wording ("no asynchronous executor remains capable") is then
unprovable regardless of DB isolation — capability must be fenced at the
effect sink, or such endpoints must be excluded from UA-for-captured-ops.

**Correction C-I6.2-1.** Replace I6.2(b)'s serialization sentence with:
> Every apply transaction must conditionally transition the canonical record
> from `Accepted(capable)` (capability fence value observed in that same
> transaction) to `Applied`; a capability read outside the apply transaction
> is a hint only. The suspension transaction must conditionally transition
> from `Accepted(capable)` only, incrementing the capability fence in the
> same commit. A transaction whose fence/state predicate fails at commit
> must abort and reclassify from committed state; it must never blind-write
> over `UA-suspended` or `Applied`. I6.2(b) is claimed only for executors
> inside this serialization/fencing domain; an endpoint with executors
> outside it must not issue UA for captured operations.

### A2. Record-free UA on `Unknown` reopens I6.1 Attack A — FAILS

Spec I6.2: "For a never-captured operation (`Unknown`) this is automatic."
That is false under concurrency, by the spec's own Attack A logic:

1. Delivery D1 (device 1) classifies "needs remedy" record-free, still
   `Unknown`, prepares UA response.
2. Concurrent delivery D2 (device 2 / retry, same fingerprint) captures
   X as `Accepted(capable)`; executor may apply.
3. D1's UA is issued while a capable (or applied) record exists — (a) and
   (b) false at issuance.

Certainty damage is bounded by frozen semantics (UA never moves certainty),
but the UA statement itself ("blocked on remedy, paused") is false, the user
remedies and resumes, and the effect may already have landed. Purged-state
variant: post-tombstone-expiry `Unknown` (I2.1 conflates never-seen and
purged) may be a previously-`Applied` op; UA issued there falsifies (a)
historically, undetectably from `Unknown` alone.

**Correction C-I6.2-2.** Delete the `Unknown` automatic case. Replace with:
> UA is issuable only from committed state: an existing
> `Accepted(UA-suspended)` record, or a classification transaction that
> atomically captures `Unknown → Accepted(UA-suspended)` under the dedupe
> unique key (I1.1) before any UA response is issued. Record-free UA is
> forbidden. `Unknown` after purge is never evidence of non-capture.

### A3. Suspension commits, UA response lost — client never learns; remedy ≡ retry — FAILS

1. T_S commits `UA-suspended`. Crash/response-loss before UA reaches C.
2. C's record was never paused (UA is the only pausing evidence); C retries
   byte-identically (I3.3/I4.2: retries are byte-stable by invariant).
3. Receiver sees same-fingerprint redelivery against `UA-suspended`.

Spec I6.2(c): a "remedy-presenting redelivery with the same fingerprint"
resumes. But a byte-stable retry **is** a same-fingerprint redelivery — the
spec presupposes a presentation channel distinguishing remedy from retry and
never defines one. Both readings break:

- *Any same-fp redelivery resumes:* the lost-UA retry at step 2 silently
  flips to `capable`; suspension is vacuous exactly when the client didn't
  learn of it; the executor may apply with no remedy ever presented.
- *Redelivery without a distinct remedy signal does not resume:* the spec
  never states what the receiver answers (UA again? `Progress`?), and the
  T4 status vocabulary `unknown|accepted|applied|terminal(code)` has no
  UA-suspended answer — a polling client sees `accepted`, maps to
  `Progress`/`StillUncertain`, and can never learn a remedy is needed. The
  op is undiscoverably suspended; client retries burn attempt budget
  (delivery/mod.rs:1214-1224: `Retryable`/`Unknown` at `max_attempts` →
  local `BudgetExhausted` terminal, certainty still `Uncertain`) against a
  server record that can never be purged (I10.2).

Catch-22 for any fix attempted inside the envelope: fingerprint covers "the
full M6 envelope exactly as first presented" (I3.1), so an in-envelope
remedy flag changes the fingerprint → I3.2 mismatch, not resume. The remedy
signal must therefore be defined as authenticated, **outside** the
fingerprint scope — which makes U2 (envelope placement) a blocker for I6.2,
not an implementation detail.

**Correction C-I6.2-3.** Add to I6.2:
> (d) Resumption requires an explicit remedy signal, authenticated as the
> scope principal and carried outside the fingerprint-scoped bytes; a
> byte-stable retry is never a remedy signal. (e) Redelivery or status query
> against `Accepted(UA-suspended)` without a remedy signal must re-issue
> `UserActionable` (idempotent re-issuance); the status-query vocabulary
> must include a distinct UA-suspended answer. Suspension commit without
> UA delivery is therefore recoverable by poll/retry, and the client learns
> of the pause without any server push obligation.

### A4. Payload-changing remedy → mismatch poison, no exit — FAILS

Remedy = user supplies the missing field in the payload. New fingerprint
F′ ≠ F. Per I6.2(c)/I3.2: presentation record `Terminal(fingerprint_mismatch)`
for F′, canonical stays `UA-suspended` **forever** — I2.3 defines no
`UA-suspended → Terminal`, no abandonment, and I10.2 forbids purge. The
legitimate remedy path (mint new id per I6.4) leaves the suspended canonical
retained eternally, and if any later same-fp retry were to resume it (A3
first reading), both ids' effects land (double-apply of one user intent,
dedupe-invisible because ids differ).

**Correction C-I6.2-4.** Add to I2.3/I6.2:
> UA remedy semantics per code must declare whether the remedy is
> payload-invariant (external-state fix; same-fingerprint resume per (c)/(d))
> or payload-changing. For payload-changing remedies the suspended operation
> must transition `UA-suspended → Terminal(UA_superseded)` only via an
> explicit abandonment transaction by the scope principal (serialized
> against resume/apply per C-I6.2-1), after which I6.4's new-operation-new-id
> remedy applies and the terminal record enters normal retention/purge.
> Absent such a transition, a UA code whose remedy changes payload bytes
> must not be issuable in UA-suspended form.

### A5. Resume racing second suspension — holds only with C-I6.2-1 plus one clarification

With conditional transitions (C-I6.2-1), resume vs re-suspension serializes
safely: either order yields a well-defined committed state. Two residual
gaps: (i) spec does not say whether the resume transaction may also apply
the effect (collapsing `UA-suspended → capable → Applied`); synchronous-apply
endpoints already collapse `Unknown → Applied`, so the collapse must be
explicitly permitted or forbidden, since it changes what "observed capable"
means for a racing suspender; (ii) remedy-presenter authorization is
unstated (any holder of the scoped id bytes can present a same-fp retry —
moot once C-I6.2-3 requires an authenticated remedy signal, but the spec
must say the signal binder is the scope principal).

**Correction C-I6.2-5.** State in I6.2(c) whether resume-and-apply in one
transaction (direct `UA-suspended → Applied` under remedy signal) is legal;
if legal, I2.3's "Applied reachable only from capable" must be amended to
name this collapsed transition explicitly.

---

## 2. I6.1 + I3.2 two-record model (verdict: holds-with-missing-condition)

Safety core **holds**: mismatch never touches the canonical record;
presentation definitive is sound while the canonical record (or its minimal
tombstone, see §5) is absorbing. The defects are queryability, retention
coupling, and abuse bounds.

### B1. Concurrent first-insertion vs mismatch insertion — holds, given C-X1

A (F1) inserts canonical; B (F2) snapshot-reads "no canonical" and attempts
canonical insertion → unique-key conflict at commit → must abort and
reclassify as mismatch. Spec Q1 already requires losers to re-read, never
error into `Retryable`. Holds **iff** abort-reclassify (not blind retry of
the same branch) is required for every insertion loser, including
stale-generation Terminal insertion races (I6.1 Attack A).

### B2. Lost definitive-mismatch response is unrecoverable via status query — FAILS (liveness)

1. Canonical X applied with F1. Device B presents F2 ≠ F1; presentation
   record `Terminal(fingerprint_mismatch)` commits; definitive response lost.
2. B polls T4 status by scoped id. Spec's query vocabulary is per scoped id
   (`unknown|accepted|applied|terminal(code)`); the answer is canonical
   `Applied` (F1).
3. Host correlation (I8.4a) correctly rejects it for B's bytes (digest
   mismatch) → no evidence → B stays `Uncertain` forever, polling an answer
   it must discard. The presentation record exists but is **unqueryable**:
   no query key includes the presented fingerprint.

Frozen compounding: B's local record key is `(scope, operation_id)` only —
fingerprint lives host-side in the envelope (I4). Two payloads, one id, two
devices is exactly the I3.2 case, and the spec gives the losing presenter no
durable way to re-derive its outcome.

**Correction C-I3.2-1.** Amend I2.1/Q2 status semantics:
> The status query is keyed `(scoped_id, presented_fingerprint)`. If a
> presentation record exists for the presented fingerprint, the query
> returns the presentation outcome; otherwise it returns canonical status
> (with canonical fingerprint echoed for host digest comparison per I8.4a).

### B3. Presentation-record retention vs canonical purge — missing condition

Spec states no retention horizon for presentation records at all. Attacks:
(a) Presentation record outlives canonical + minimal tombstone → definitive
re-issuable from a record whose proof basis (canonical absorbing, id closed)
has expired; post-expiry same-generation rebirth (§5) can then apply F2,
retroactively falsifying a `CertainNotApplied` the client has already
absorbed (frozen: terminal records are never re-claimed; later `Applied`
evidence meets `CertainNotApplied` → `ContradictoryCertainty`, ignored —
delivery/mod.rs:1292-1303 — so the lie is permanent). (b) I6.1's proof
enumeration ("canonical Terminal **or** presentation Terminal") omits the
mismatch-against-`Applied`-tombstone case that I10.3(c) relies on;
I10.3(c) lists "presentation record" as standalone proof, which (a) shows
is unsound once the canonical basis is gone.

**Correction C-I3.2-2 / C-I10.3-1.** Add:
> Presentation records are retained exactly while the canonical record or
> its minimal tombstone is retained, and are purged no later than the
> minimal tombstone. I6.1's proof enumeration is amended to include
> mismatch-against-tombstone (tombstone fingerprint ≠ presented
> fingerprint, within tombstone retention, is proof for the presented
> bytes). A presentation record alone, after tombstone expiry, proves
> nothing and must not license `DefinitivelyNotApplied`.

### B4. Mismatch against already-`Terminal` canonical — holds

Canonical `Terminal(codeX)`/F1 absorbing; F2 presenter gets presentation
`Terminal(fingerprint_mismatch)`; F1 duplicate gets canonical verdict
verbatim. Sound, given B2's query fix so F2's outcome is re-derivable.

### B5. Presentation flooding — missing condition

Unbounded distinct fingerprints per scoped id → unbounded durable
presentation records (payload-sized if I3.1's exact-bytes option is chosen).
Canonical cannot be poisoned (safety holds), but storage/CPU exhaustion is
unbounded and no spec bound exists (contract §9 defers rate limits per
endpoint, but cardinality is a correctness-of-retention issue, not a limit
value).

**Correction C-I3.2-3.** Add:
> At most a declared bound of presentation records per scoped id is
> retained (digest-only, never presented bytes); presentations beyond the
> bound receive a non-recorded plain `Terminal` scheduling outcome (never
> definitive, since I6.1 requires a committed record) and are subject to
> endpoint rate limits. Presentation-record storage is digest-sized
> regardless of the I3.1 exact-bytes-vs-digest choice for canonical records.

### B6. I6.1 landing paths on frozen client (spec text inaccurate) — correction required

Spec Attack 1 claims status-query `Terminal` has "no outcome in
`reconcile_started` that resolves uncertainty". False as written:
`ExternalOutcome::NotApplied` via `DownstreamStatus` source resolves an
`Uncertain` record to `CertainNotApplied` and clears terminal state
(delivery/mod.rs:1006-1015), terminal or not. What is true: plain
`TransportOutcome::Terminal` on the attempt path never moves certainty
(delivery/mod.rs:1226-1234), and **every** definitive landing is conditional:

- attempt path: `DefinitivelyNotApplied` is token-fenced non-completion →
  stale claim ⇒ `StaleAttemptIgnored`, certainty unchanged
  (delivery/mod.rs:1182-1191);
- reconcile path: requires `DownstreamStatus` source (else
  `InvalidEvidence`, :921-925), `attempted_generation == attempt_count`
  (:977-979), `observed_at >= uncertain_since` (:980-984), certainty
  currently `Uncertain` (:952-954) — a never-started (`NotStarted`) record
  returns `NotUncertain` and the proof is stranded until a further attempt;
- `record_completion` has **no** not-applied variant at all (:1269-1320).

**Correction C-I6.1-1.** Replace Attack 1's middle sentences with the
path-conditional statement above, and add:
> A definitive-eligible Terminal licenses `CertainNotApplied` only when the
> host can present it on a landing path the frozen rules accept
> (attempt-current `DefinitivelyNotApplied`, or `DownstreamStatus`
> `NotApplied` reconcile evidence at the record's current attempt
> generation). Otherwise the record remains honestly `Uncertain`; hosts
> must re-poll/re-attempt to re-bind evidence to current generation rather
> than reusing stale-generation evidence (cf. C-I8.4-3).

Also: I5.1/Q6 "classification reads inside the transaction" inherits the
same predicate-fencing gap (entity version, causal sequence, generation
head are read predicates) — subsumed by C-X1 (§6).

---

## 3. I8.4 — correlation, semantic binding, replay (verdict: holds-with-missing-condition; rotation sub-claim fails)

Frozen facts constraining I8.4: `StartedEvidence` carries **no envelope
digest and no revision** (delivery/mod.rs:360-368) — I8.2's binding can only
be established host-side and is then stripped before the frozen API sees it;
`record_completion` evidence carries no generation/ref/source (:1269-1320);
replay check is a single issuer-blind slot `last_reconcile_evidence_ref`
(:941-943), consulted before source binding for `Applied`-family outcomes.

### D1. Correlation token attacker-controlled / outcome splice — missing condition

Spec (a) requires per-request correlation "the verifier can check" plus
byte-exact echo. Attack (stored/relayed evidence): evidence blob =
`{signed: (scope,id,digest)}` spliced with unauthenticated
`{outcome: Applied, revision: 99}` taken from a genuine `Progress` blob for
the same op. A verifier that "establishes" (b)'s components separately
passes; the assertion was never made. Attack (multiplexed channel):
correlation ids are client-minted sequential values in a routing header
outside the authenticated envelope; a relay (or a second tenant on a shared
sync service) swaps headers — spec's digest echo check saves the scoped-id
case, but spec never requires the correlation value itself to be inside the
authenticated data, minted per attempt, or discarded if it arrives after
its in-flight entry was evicted (late-genuine responses must be discarded
at T3 even though frozen `record_completion` would accept them).

**Correction C-I8.4-1.** Amend (a)/(b):
> (a) Correlation values are minted per attempt by the host, are carried
> inside the channel-authenticated/signed response payload (not solely in
> unauthenticated routing headers), and are checked against the in-flight
> map keyed `(scope, operation_id, envelope digest, attempt)`; responses
> with no live entry are discarded as no-evidence. (b) All asserted fields
> — issuer, scope incl. generation, operation_id, outcome kind, envelope
> digest, revision for `Applied` — must be bound in a single authenticated
> blob; component-wise verification across separately-authenticated fields
> does not satisfy (b).

### D2. Replay op-A-as-op-B; digest collision — holds except U1 case

Scoped-id + digest binding excludes cross-op replay; same-id replay is
idempotent by I2.2. The residual is exactly an I3.1 digest collision
(different bytes, same digest → duplicate treatment returns canonical
evidence for wrong payload), which spec's "fail toward poison" cannot
detect (§7, X4).

### D3. Stored evidence after key rotation — FAILS as stated (U6 blocks)

Spec requires stored evidence be "verifiable at consumption" and records
key rotation as an **[UNRESOLVED]** detail. But the invariant itself needs
a validity predicate, and none exists: evidence signed under K1 at t0;
rotation to K2 and K1 revocation at t1; consumption at t2. Rejecting
revoked-K1 evidence strands genuine assertions (`Uncertain` forever —
fail-closed but is that the claimed invariant?); accepting retired K1
admits forgeries if K1 later compromises. No issuance-time/trust-window
semantics are stated, so two conforming implementations diverge on the same
evidence. Seed position is therefore **not** sufficient as an invariant.

**Correction C-I8.4-2.** Add:
> Stored evidence carries authenticated issuance time and signing-key
> identifier. It verifies at consumption iff the key was trusted for the
> interval covering issuance time under the endpoint's declared rotation
> policy (including revocation effective time and grace window). Evidence
> outside any declared window is no-evidence (fail-closed); endpoints must
> declare the window or must not issue stored evidence across rotations.

### D4. `evidence_ref` per-issuer uniqueness vs issuer-blind frozen slot — missing condition

Frozen replay compares the ref string only (delivery/mod.rs:941). Two
issuers independently minting ref `"1"`: operator `StillUncertain` lands
first (sets the slot, no certainty change), then genuine
`DownstreamStatus` `NotApplied` with ref `"1"` returns `AlreadyReconciled`
and the resolution is swallowed. Fail-safe (stays uncertain) but a spec
liveness violation the per-issuer rule was supposed to exclude — it cannot,
because the frozen check has no issuer dimension.

**Correction C-I8.4-3.** Amend I8.3:
> `evidence_ref` values presented to the frozen reconcile path must be
> issuer-namespaced (or globally unique per record) so the issuer-blind
> single-slot replay check cannot cross issuers; host construction of
> `StartedEvidence` owns the namespacing. [Also: evidence minted for attempt
> generation g is stale for reconcile after reclaim (attempt_count > g,
> delivery/mod.rs:977-979); hosts must re-poll and re-mint rather than
> replay — insert in I8.4(c).]

### D5. `OperatorAssertion` under correlation rules — missing condition

Frozen reconcile accepts `OperatorAssertion` for `Applied`/
`ResponsibilityTransferred` with only generation/time checks — no
live-claim check (that binds `ExecutorReport` only, :955-976) and no
digest/revision exists in the struct to check. An operator assertion of
`Applied` (or worse, `ResponsibilityTransferred` where the server never
captured) therefore completes a record as `CertainApplied` with no server
evidence at all. Spec's "M6 neither upgrades nor downgrades it" does not
state the operative predicates: operator evidence is outside I8.1/I8.2
server-evidence guarantees, `operator_id`/`basis` are unauthenticated
strings the host must authenticate by its own channel, and operator
assertions must never be relabelled `DownstreamStatus` (relabelled
`NotApplied` is rejected `InvalidEvidence` by frozen rules — fail-closed,
but spec should state label fidelity is a host obligation, since I6.1's
reconcile landing depends on it).

**Correction C-I8.4-4.** Add:
> Operator-sourced evidence does not satisfy I8.1/I8.2 and confers no M6
> guarantee; hosts admitting it must authenticate operator identity and
> basis out-of-band, must preserve source fidelity when constructing
> `StartedEvidence`, and must not present operator `Applied`/
> `ResponsibilityTransferred` as discharging canonical-result carriage
> (contract §4) or ART capture (I1.3).

### D6. Path precision (minor)

I8.4(a) blends three feeding paths with different correlation mechanics:
synchronous transport closure (correlation by invocation context),
async ack channel → `record_completion` (host-side token+digest map; frozen
API carries neither), polled status → `reconcile_started` (digest + fresh
query + generation re-minting per C-I8.4-3). **Correction:** enumerate the
three paths in I8.4 and attach (a)/(c) requirements per path.

---

## 4. I9.2 — dedupe precedence & rotation serialization (verdict: holds-with-missing-condition)

### E1. Rotation commits, acceptance rolls back — resolves safely, mapping unstated

1. Head=4. Acceptance T_A (gen-4 op) reads head 4, does effect work.
2. Rotation T_R commits head=5 (permitted only if T_R and T_A are in
   different lock domains — see E2).
3. T_A aborts (serialization conflict) or crashes → rollback: no canonical,
   no effect, no revision (I1.1).

Client retry: no canonical → generation check under head=5 →
`Terminal(generation_stale)` tx-recorded → definitive. Truthful (effect
never landed). But spec never states the abort response mapping: if the
host maps the internal abort to a definitive/terminal outcome directly,
and the abort was for a reason other than rollback-completeness… (rollback
is atomic, so definitive happens to be true here — but the spec must not
rely on implementers reasoning this through per error path).

**Correction C-I9.2-1.** Add to I9.2(b):
> A serialization-aborted acceptance transaction must be answered
> `Retryable`/`Unknown` (never definitive, never terminal-from-aborted-state);
> the retry reclassifies from committed state (dedupe precedence, then
> generation check).

### E2. "Head read inside transaction" ≠ shared serialization (phantom) — missing condition

If rotation is a versioned-log **insert** and head is read as
max-generation under snapshot isolation, T_A's snapshot predates T_R's
insert; T_A reads head=4 twice (inside its transaction!) and commits a
gen-4 canonical **after** the rotation log entry, with a revision greater
than the rotation's. The spec's attack ("reads head outside the
transaction") is excluded, but the snapshot-phantom variant is not: temporal
inclusion ≠ conflict domain.

**Correction C-I9.2-2.** Amend (b):
> Generation validation, canonical insertion, and rotation must conflict
> on a single head row (or equivalent predicate lock): both rotation and
> acceptance lock/conditionally-write the namespace head row held to
> commit, so a concurrent rotation either precedes validation or aborts
> the acceptance transaction per C-I9.2-1. Head advancement and its log
> entry commit in the same transaction.

### E3. Future-generation `Retryable` forever × frozen budget — missing condition

Frozen: each claim increments `attempt_count`; `Retryable` at
`attempt_count >= max_attempts` becomes local `BudgetExhausted` terminal,
certainty `Uncertain` (delivery/mod.rs:1214-1224, 660-670). A gen->head op
whose head never arrives therefore ends as a permanent
terminal+`Uncertain` record; no frozen path un-terminals it
(`resume_after_user_action` clears only UA codes; `purge_finished` removes
only `completed`, :1349-1366). Server-side "never terminal-recorded"
(I9.1) means no definitive proof can ever be issued for it either (I6.1/I10.5:
unknown ≠ not-applied). Spec's diagnosable-code requirement does not address
budget conversion or recovery (re-mint after head sync is safe **only**
because the server guarantees non-capture, but that guarantee is
uncertainty-preserving by design — the spec must state the intended endgame
or declare the dead record an accepted outcome).

**Correction C-I9.1-1.** Add:
> Future-generation `Retryable` consumes frozen attempt budget; endpoints
> must declare the intended endgame (budget exhaustion to a visible
> terminal+`Uncertain` record, with new-operation re-issue after head sync
> licensed by the server's never-recorded guarantee) — or classify
> future-generation as UA-paused under I6.2 instead. Unbounded
> forever-`Retryable` without a declared endgame is not conforming.

### E4. Stale-gen definitive mapping for mismatched presentations — see B3

Within canonical/tombstone retention, mismatch-vs-canonical proof is sound
regardless of current head. After tombstone expiry, stale-gen rejection
must be plain `Terminal` (I10.3c) and any surviving presentation record
must not upgrade it (C-I3.2-2). Spec (c)'s "presentation record proves"
must be deleted or scoped exactly as C-I3.2-2 states.

### E5. Head monotonicity vs restore/rollback — missing precondition

I9.1/I10.3(b) assume head never regresses. A backup restore to pre-rotation
state regresses head, resurrects gen-4 as current, and reopens rebirth for
ops purged post-rotation. **Correction:** state as endpoint precondition:
head restoration across a rotation boundary voids I9.2/I10.3(b) guarantees
unless dedupe/tombstone state is restored atomically with it.

---

## 5. I10.3 — post-purge honesty & minimal tombstones (verdict: fails as written)

### F1. Tombstone-`Applied` duplicate vs §4 canonical carriage — FAILS

Timeline: X applied (full record) → full purge at H_dedupe → minimal
tombstone `(id, fingerprint, outcome class, revision)` retained → duplicate
redelivery inside tombstone window. I9.2(a)/I10.3(b) return "stored outcome
verbatim" (I2.2) = `Applied` + revision, **without canonical result** —
contract §4 requires `Applied` evidence to carry canonical state or its
versioned delta, and I8.2 binds canonical result. Two readings, both
currently unspecified: (i) reduced evidence (`Applied`+revision+catch-up
reference) with a host obligation to fetch delta/snapshot ≥ revision before
projecting — but Q5 permits log compaction older than the oldest live
cursor, so the delta may not exist; snapshot is the fallback and must be
named; (ii) retain canonical result until tombstone expiry, contradicting
(d)'s "no payload/effect state". Also (d)'s tuple omits the **terminal
code**: a `Terminal(codeX)` tombstone reduced to "outcome class" loses the
code verbatim-return and definitive-eligibility distinctions entirely.
And I2.2's "forever within retention" never defines which tier (full vs
minimal) "retention" denotes.

**Correction C-I10.3-2.** Replace (d)'s tuple and add:
> Minimal tombstone = `(scoped_id, fingerprint, outcome, revision?,
> terminal_code?)` — terminal code retained for Terminal outcomes.
> Duplicate against a minimal `Applied` tombstone returns reduced evidence
> `Applied(revision, catch-up-reference)`; hosts must obtain canonical
> state via delta at that revision or a snapshot ≥ revision before
> projection. This reduced form, not verbatim canonical carriage, is what
> I2.2 means within minimal-tombstone retention; I2.2's "verbatim" is
> scoped to full-record retention.

### F2. Same-generation zombie double-apply after minimal expiry — precondition must be made exact

After H_dedupe + max-offline-window, gen==head redelivery is first
acceptance → effect re-applies under a brand-new revision (I10.3b explicitly
permits). (d) does not forbid it; safety rests entirely on "no legitimate
asker remains". But the spec's W_max (I10.1) counts a *frozen coordinator's*
attempts×backoff. Presenters the server cannot distinguish from legitimate
retries include: device offline past the window waking and sending its
scheduled retry; restored client backup re-presenting captured bytes; manual
host re-enqueue of the same id after client-side purge; and a
credentialed-but-malicious presenter replaying captured bytes at any time
(server-side, indistinguishable from a zombie retry). The last case makes
the guarantee threat-model-dependent in a way the spec never states:
horizons cannot defeat a credentialed replay; only perpetual tombstones can.

**Correction C-I10.3-3.** Add an explicit assumption clause:
> **A-REBIRTH.** After minimal-tombstone expiry, first acceptance is safe
> only under the declared assumption that no presenter (legitimate,
> restored, manual, or credentialed-replay) presents the scoped id after
> expiry. Deployments whose threat model includes credentialed replay must
> retain minimal tombstones indefinitely or accept double-apply as a
> declared residual risk. The expiry bound must cover last-possible
> presentation (offline wake, restore, manual re-submission), not only
> frozen-coordinator retry windows.

### F3. Full→minimal downgrade atomicity — missing condition

Q10 concurrency asserts purge/delivery serialization at the dedupe key but
never states the downgrade is one transaction. Crash between "delete full
record" and "insert minimal tombstone" (two commits) leaves a no-record
window inside the protected horizon → same-id redelivery accepted as new →
double-apply **within** retention, violating I1.2 outright.

**Correction C-I10.3-4.** Add:
> Full-record purge and minimal-tombstone insertion are a single
> transaction on the dedupe key; no committed state exists with neither
> record nor tombstone before minimal expiry.

### F4. UA-suspended / stuck-`Accepted` unbounded retention — missing exit

I10.2 (never purge `Accepted`) + I6.2 (no abandon exit, A4) = every
UA-classified or executor-stuck operation retained at full payload size,
forever, on both sides (client-side UA records are equally unpurgeable:
`purge_finished` removes only `completed`). A buggy client minting
UA-classified ops (e.g. systematically missing-field validations) grows
server storage without bound and no conforming reaper exists.

**Correction C-I10.2-1.** Add the A4 abandonment transition (which bounds
UA retention to principal action) and state:
> `Accepted(capable)` liveness (eventual apply-or-terminal by the executor)
> is an endpoint declaration precondition for ART-capable endpoints;
> stuck-executor accumulation beyond a declared bound voids the endpoint's
> ART claim (clients retain ownership via `Progress` instead). UA-suspended
> retention is bounded by the abandonment transition, not by purge.

### F5. Post-purge plain-`Terminal` recovery path — unstated (and lane-blocked, N3)

I10.3(c)'s plain `Terminal(generation_stale)` ends the client record as
terminal + `Uncertain` forever: reconcile `NotApplied` may not be fabricated
from it (that is precisely the lie (c) forbids), operator `NotApplied` is
frozen-rejected, the record is unpurgeable (not `completed`), and a remedy
new op in the same ordering lane is never claimable while the predecessor
stands (N3). The only honest recovery is catch-up inspection (did the effect
land pre-purge?) — endpoint-specific evidence the spec never names. I6.4's
"mint a new operation" is **unsafe advice** in exactly this case (minting
double-applies if the original landed — the reason mapping is plain).

**Correction C-I10.3-5.** Add:
> Plain-Terminal post-purge records are terminal visible dead-ends by
> design: certainty remains `Uncertain` permanently in the delivery record.
> Resolution of the underlying user intent comes from catch-up inspection
> (snapshot/log at/after the original revision), not from the delivery
> record; minting a replacement operation is licensed only when catch-up
> proves non-application for that endpoint. I6.4's new-operation remedy
> does not apply to provability-lost cases without that proof.

### F6. I10.3(a) UA argument — dangling §11 reference, no distinguishing declaration

Text claims UA-theft residual risk is "recorded in §11"; §11 (U1–U8)
contains no such item (verified). Nor does any endpoint declaration field
distinguish strong-I6.2 UA from weak UA, so theft is undetectable by
clients. **Correction C-I10.3-6:** add U9 to §11 (UA strength declaration +
theft residual) and require in I6.2/Q2 host obligations: endpoints declare
UA guarantee class (strong I6.2-suspended vs weak); the I10.1 `W_max`
UA-exclusion and I10.3(a) argument apply only to strong-class endpoints.

### F7. Horizon naming collisions

"H_tomb" denotes the entity-tombstone floor (I7.3) and (d)'s minimal-dedupe
horizon borrows its formula by analogy — are they one horizon or two
coincidentally equal? The zombie bound (F2) covers offline-wake/restore
presentation times, which the entity-resurrection bound was not designed
for. **Correction:** name them distinctly (`H_dedupe`, `H_dedupe-min`,
`H_entity-tomb`) with independent declarations, noting equal formulas are a
deployment choice, not an identity.

---

## 6. Cross-cutting & new findings

### X1. Global isolation/fencing underspecification — holds-with-missing-condition

I1.1, Q6 concurrency, I9.2(b), I6.2(b) all assert serializable outcomes
("reads inside the transaction", "commit order") without requiring
serializable predicate semantics. Under snapshot isolation, every read
predicate in the spec (dedupe existence, entity version, causal sequence,
head, capability) is phantom-vulnerable (A1, E2 are instances). Also
unstated: the whole spec assumes a **single serialization domain** (one
writer/DB); multi-replica receivers break I1.1/I5.1 as stated.

**Correction C-X1.** Add a global invariant (Q1 header):
> All acceptance, classification, suspension/resume, apply, rotation, and
> purge/downgrade transactions are serializable with respect to their read
> predicates (dedupe key, entity version row, generation head row,
> capability fence): predicates are revalidated or conflict-detected at
> commit via conditional writes/key-range locks; conflicts abort and
> reclassify from committed state (never blind-write, never answer from
> aborted state). These guarantees are claimed within a single declared
> serialization domain per endpoint.

### N1. ART × post-capture Terminal — FAILS (composition)

1. Capture-then-apply endpoint captures X `Accepted(capable)`, issues ART.
2. Frozen client: `record_completion(ResponsibilityTransferred)` ⇒
   `completed`, `CertainApplied` (delivery/mod.rs:1304-1315). Record is now
   inert: reconcile returns `NotUncertain`/`AlreadyCompleted` forever.
3. Executor later classifies stale/poison ⇒ canonical `Terminal`, no effect.

Client certainty `CertainApplied` is permanently false; contract §4's
"surfaces terminal rejection through a durable channel the client can
poll" is useless post-completion in frozen semantics. RejectOnConflict
variant: capture-time base check passes, intervening commit bumps entity
version, executor must either recheck (→ step 3 lie) or apply blindly
(silent overwrite, contract §10 forbidden). Spec never restricts ART by
conflict class or requires classification-before-ART binding.

**Correction C-ART-1.** Add to I1.3/Q2:
> ART is issuable only when the capture transaction has already classified
> the operation applicable (validation + base/sequence checks binding at
> apply time) and the executor may not reclassify to Terminal for any
> reason decidable at capture. Endpoints/classes that cannot so guarantee
> (in particular async RejectOnConflict/ClientSequenceOrdered without
> version reservation at capture) must not offer ART; they answer
> `Progress`. Post-ART `Accepted→Terminal` transitions are forbidden;
> async-discovered poison post-capture is governed by this clause's
> eligibility declaration, not discovered by clients.

### N2. Rotation × pending `Accepted`/UA-suspended — FAILS (composition)

X captured gen-4 (`Accepted(capable)` or UA-suspended, never purged per
I10.2); rotation to gen-5 commits; executor applies (or remedy-resume +
apply) with effect revision **after** the rotation entry. I9.2(a) blesses
this as dedupe-precedence duplicate, but I9.2's counter-attack requires
old-gen in-flight work "never smuggled across" rotation. Spec conflates
acceptance-commit with application-commit for async endpoints: (b) says
operations "committed before rotation stand (revision precedes rotation)" —
true only for synchronous apply.

**Correction C-ROT-1.** Add to I9.2:
> Rotation must disposition pre-rotation `Accepted` operations explicitly:
> either application commits before the rotation entry (drain), or pending
> `Accepted` (capable and UA-suspended alike) transitions at rotation to a
> declared terminal outcome visible via status. Dedupe precedence (a)
> protects already-`Applied` duplicates across rotation; it does not
> license post-rotation first application of a pre-rotation capture.

### N3. "Lane unblocks on Terminal" contradicts frozen `lane_blocked` — FAILS

Spec asserts lane-unblocking in I3.2, Q2 frozen-compat ("lane unblocks,
record retained visible"), Q6. Frozen delivery/mod.rs:1369-1379:
`lane_blocked` is true while any earlier same-lane record has
`completed == false`. Terminal (both kinds), UA-paused, budget-exhausted,
and even reconcile-resolved `NotApplied` (terminal cleared, `completed`
still false, :1006-1015) all leave successors unclaimable via
`claim_next`/`claim_specific`; `purge_finished` cannot remove them
(completed-only). Frozen lane policy documentation (RETRY-5,
`crates/app-model/docs/delivery-invariants.md:93`) requires a *declared*
terminal-predecessor disposition — the opposite of asserting unblocking.

**Correction C-LANE-1.** Delete/replace every "lane unblocks" claim:
> Server `Terminal` stops scheduling of that operation. Frozen delivery
> lane succession is governed by the endpoint's declared RETRY-5 lane
> policy (held until predecessor completion or declared supersede);
> a terminal predecessor does not by itself unblock an ordering lane in
> `delivery/mod.rs` semantics. Poison quarantine (contract §4) is a
> server-side queue property and must not be stated as a frozen-client
> lane property.

(This also lands F5: remedy new-ops in the same lane may be held by the
dead predecessor under the declared policy — endpoints must declare it.)

### X2. Terminology: four epochs, one word — correction required

Header fixes scope vs attempt generation, but the spec ecosystem now also
contains composition `owner_epoch` (frozen spine fencing) and any
capability fence added per C-I6.2-1, while I8.4(c) says "the
generation/revision it asserts about" without saying **scope** generation.
**Correction:** I8.4(c) → "the scope generation and revision"; capability
fence (if added) named distinctly (e.g. `capability_fence`), never
"generation"; header terminology note extended to owner-epoch.

### X3. Definitive wire bit (U4 sharpening) — missing condition

Pre-purge `Terminal(generation_stale)` = definitive; post-purge same code =
plain (I10.3c). Identical code strings with opposite certainty instructions
cannot be host-mapped without an explicit per-response eligibility signal.

**Correction C-U4-1.** Add to I6.1 host obligations:
> The wire response must carry definitive-eligibility explicitly per
> response (distinct from the reason code); host mapping keys on that bit
> under I6.1 admission, never on code vocabulary alone. U4's code table
> must assign eligibility per code **and** the wire must still carry the
> per-response bit for provability-lost cases (I10.3c).

### X4. Unimplementable-as-stated items

1. **I3.1 collision fail-to-poison**: impossible to detect (see D2).
   **Correction:** mandate exact canonical bytes for reference/first
   deployment, or restate digest deployment as a probabilistic precondition
   (named algorithm + collision bound accepted as residual risk); delete
   "must fail toward poison" for the collision case (it remains valid for
   *detected* inequality).
2. **I6.2(b) global executor quantification**: unprovable outside a fenced
   serialization domain (A1 correction scopes the claim).
3. **I5.1 commit-ordered revision** assumes single serialization domain
   (C-X1 states it).

### X5. §11 blockers assessment

| Item | Blocks? | Required disposition |
|---|---|---|
| U1 fingerprint form | **Yes** for digest deployments (I3.2/I8.2 soundness) | Adopt C-X4.1 disjunction in I3.1 itself |
| U2 envelope placement | **Yes** for I6.2 remedy channel (A3 catch-22) | Spec must fix the invariant (remedy signal outside fingerprint, authenticated) now; placement mechanics may defer |
| U4 code vocabulary | Partially (conformance), plus wire bit | C-U4-1 now; code table at implementation |
| U6 evidence minimum/rotation | **Yes** for stored evidence (D3) | Validity-window invariant (C-I8.4-2) now; mechanism may defer |
| U5 AppendOnly deletion | No, if seed adopted | Promote seed to [DECIDED] or mark I7.4 conditional on it |
| U3 applicator tranche, U7 declaration format, U8 privacy | No | Deferral acceptable as-is |
| *(missing)* UA strength/exit, ART eligibility, presentation retention bound, single-domain precondition | **Yes** | Add U9–U12 or fold into clauses per corrections above |

Spec §12 exit criteria should be amended to name I6.2 fencing/remedy,
ART eligibility, rotation×pending, presentation query axis, and tombstone
composition as review-acceptance items.

---

## 7. Final recommendation

**Another revision round is required; the spec is not yet stable for
implementation design.** The revision correctly closed the first-pass gaps
in criterion form (I6.1 record-free exception deleted, I9.2 precedence,
I10.3 provability gating) — those criteria survive this pass. What fails is
that several revised clauses assert serialization/knowledge outcomes
without requiring the transaction predicates, query axes, retention
couplings, or wire declarations that would make the outcomes true, and two
compositions (ART×async-terminal, rotation×pending-`Accepted`) plus the
frozen lane semantics contradict spec text outright. Minimum revision set,
in dependency order: C-X1 (global fencing/single-domain), C-I6.2-1…5,
C-ROT-1, C-ART-1, C-I3.2-1…3 + C-I6.1-1, C-I10.3-2…6 + C-I10.2-1,
C-I8.4-1…4, C-I9.2-1…2, C-I9.1-1, C-LANE-1, C-U4-1, C-X4.1, and the §11
amendments in X5. Each is a clause-level addition or replacement stated
above; none requires reopening frozen M4/M7 semantics — several corrections
consist precisely in retracting spec claims that misstate them.
