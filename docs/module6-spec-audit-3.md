# Module 6 Invariant Specification — Third Adversarial Audit (Twice-Revised Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 2
(working tree), against `docs/module6-spec-audit-2.md` (corrections
C-*), `docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`), plus `crates/app-model/docs/delivery-invariants.md`
(RETRY-5).

Method: every round-2 revision was treated as a claim to falsify.
Attacks are concrete interleavings (transaction orderings, crash
points, concurrent requests/devices, rotation/purge races, replay,
key rotation, remedy/abandon races), not prose preferences.
Verdicts: **holds** / **holds-with-missing-condition** (safe only if
the stated correction is added) / **fails** (false, unsafe, or
unimplementable as written). Corrections are labelled D3-* (this
audit) and give clause-level text, per prior rounds' convention.

## 0. Frozen-code verification (claims checked, not assumed)

The following round-2 statements about frozen semantics were verified
line-by-line; corrections to them in §2–§10 rest on these facts:

- `lane_blocked` (delivery/mod.rs:1369-1379): blocked while any
  earlier same-lane record has `completed == false`. `completed` is
  set only by Applied/ResponsibilityTransferred landings
  (:991-1004 reconcile, :1171-1175 attempt completion, :1304-1308
  `record_completion`). Reconcile `NotApplied` clears `terminal` but
  **not** `completed` (:1006-1015); `DefinitivelyNotApplied` attempt
  landing likewise leaves `completed == false` (:1235-1242).
  `claim_next`/`claim_specific` both filter on `lane_blocked` and on
  `terminal.is_none()` / `user_actionable_code.is_none()`
  (:646-650, :788-792). `purge_finished` removes only `completed`
  records (:1349-1366). RETRY-5 (`delivery-invariants.md:93`) requires
  the *app* to declare successor disposition before enabling a lane;
  the coordinator code itself implements only the "held" disposition.
- Reconcile landings (`reconcile_started`, :920-1020): `NotApplied`
  requires `DownstreamStatus` source (:921-925, else
  `InvalidEvidence`), certainty currently `Uncertain` (:952-954,
  else `NotUncertain`), `attempted_generation == attempt_count`
  (:977-979), `observed_at >= uncertain_since` when set (:980-984).
  Replay slot `last_reconcile_evidence_ref` is a single
  issuer-blind string checked before certainty/generation/source
  binding (:941-943). `StillUncertain` consumes the slot (:986-990).
  `OperatorAssertion` is accepted for `Applied`/
  `ResponsibilityTransferred` with generation/time/certainty checks
  only — the live-claim binding applies to `ExecutorReport` alone
  (:955-976).
- `record_completion` (:1269-1320): carries **no** generation, ref,
  source, digest, or revision; accepts Applied/RT for any
  `(operation_id, scope)` record that is not completed and not
  `CertainNotApplied` (:1289-1303). The attempt path's completion
  branch is likewise **unfenced** by claim token (:1149-1179);
  non-completion outcomes including `DefinitivelyNotApplied` and
  `UserActionable` are token-fenced (:1182-1200).
- `StartedEvidence` (:360-368) has no envelope digest, no revision,
  no terminal/UA code. `resume_after_user_action` (:1322-1345) is a
  purely local clear of `user_actionable_code`; it carries no remedy
  proof anywhere. `UserActionable` attempt landing (:1244-1248) sets
  the local code, clears the claim, and does not move certainty.
- Attempt budget: each claim increments `attempt_count` (:672, :808);
  `Retryable`/`Unknown` at `max_attempts` becomes local
  BudgetExhausted terminal with certainty unchanged (:1214-1224).
  Claim-eligibility terminalizes expired/exhausted *unstarted*
  records without ever starting them (:617-640, :660-670).

Round-2 core criteria that **survive** this pass (verified, not
re-litigated below): I6.1's committed-Terminal provability criterion
and Attack-A dedupe-wins race; I9.2(a) dedupe precedence within
retention; I10.3 downgrade single-transaction atomicity; Q7/I7.4
AppendOnly deletion decision; the direction (not the full text) of
C-LANE-1. What fails is concentrated in compositions the round-2
revisions created (ART × UA/rotation, rotation disposition atomicity,
post-purge-created terminal provenance) and in fields/epochs the
revisions introduced but did not fully bind (capability fence on
resume, remedy-signal replay, definitive bit inside the blob,
validity-window time trust, minimal-tombstone tuple content).

## 1. Verdict summary (per revised clause)

| Clause | Verdict | Headline reason |
|---|---|---|
| I1.4 serializable predicates / single domain | holds-with-missing-condition | Write predicates covered; status/snapshot read freshness, presentation-count and remedy predicates, and lock order/abort liveness are not |
| I1.5 ART eligibility | **fails** | Version-reservation mechanics unspecified/unrepresentable under I5.2; async poison has no lawful post-ART transition; ART × UA-suspension and ART × rotation-terminal compositions contradict it |
| I2.2 verbatim scoped to full retention | holds-with-missing-condition | Scope fix correct; I9.2(a)'s unscoped "verbatim" remains; minimal-tombstone fingerprint form (exact bytes vs digest) unstated |
| I2.5 status query axis | holds-with-missing-condition | Queryability fixed; UA answer carries no code/class; fingerprint echo form and query authorization/non-recording unstated; minimal-tier vocabulary unstated |
| I3.1 digest disjunction | holds-with-missing-condition | Collision honesty fixed; algorithm agility mid-retention and propagation of probabilistic precondition into I6.1/I3.2 proofs unstated |
| I3.2 presentation retention + flooding bound | holds-with-missing-condition | Safety core holds; presentation-vs-canonical ordering race (purge/rebirth) can mint a false definitive; bound-filling starves legitimate mismatch proof permanently; "retained exactly while" contradicts bound without a no-eviction sentence |
| I6.1 path-conditional landings | holds-with-missing-condition (criterion **holds**) | Frozen-path description verified accurate; "re-poll/re-attempt" recovery advice is false for never-started terminalized records and locally-terminal records cannot be re-claimed |
| Q6 wire definitive bit (C-U4-1) | holds-with-missing-condition | Per-response bit required; bit not listed inside the I8.4(b) authenticated blob; missing-bit default unstated |
| I6.2(b) capability fencing | holds-with-missing-condition | Conditional-transition core sound under I1.4; resume fence-increment point and exact-fence apply predicate unstated (stale-executor window on re-arming) |
| I6.2(b′) no record-free UA | holds | Committed-state-only UA closes Attack A shape |
| I6.2(c) resume incl. collapsed →Applied | holds-with-missing-condition | Collapse named; resume-time revalidation (stale-at-resume) has no named transition; frozen local-resume ordering vs server remedy unstated |
| I6.2(d) remedy ≠ retry | holds-with-missing-condition | Outside-fingerprint requirement correct; remedy signal does not bind suspension epoch/code → replay across suspensions |
| I6.2(e) discoverability | holds-with-missing-condition | Server re-issuance correct; frozen landing for a *status-query* UA answer does not exist (`ExternalOutcome` has no UA variant) — poll leg underspecified |
| I6.2(f) payload-changing abandonment | holds-with-missing-condition | Exit exists; abandonment signal channel (outside fingerprint) unstated; abandon eligibility for payload-invariant codes ambiguous; no principal abandon for stuck `Accepted(capable)` |
| I6.2(g) guarantee classes strong/weak | holds-with-missing-condition | Class distinction declared; status/evidence answers carry no class, so weak UA is indistinguishable at the query surface the retention argument relies on |
| I6.4 provability-lost exception | holds-with-missing-condition | Direction correct; "catch-up proves non-application" is class-dependent (false for overwriting classes) and non-atomic vs racing original presenter |
| I8.3 issuer namespacing | holds-with-missing-condition | Host namespacing solves cross-issuer slot collision; same-issuer ref reuse is not cured by issuer prefix alone; prefix derivation from *verified* issuer unstated |
| I8.4(a) correlation inside payload | holds-with-missing-condition | In-blob per-attempt token correct; check-then-present atomicity vs unfenced `record_completion` unstated; token entropy/single-use unstated |
| I8.4(b) single authenticated blob | holds-with-missing-condition | Single-blob rule present; asserted-field list omits the new definitive bit, terminal/UA code, evidence_ref, correlation token, guarantee class, reduced-tier catch-up reference |
| I8.4(c) replay/freshness + three paths | holds-with-missing-condition | Path enumeration present; server evidence carries no attempt generation to check — "attempt currency" is host-minted, conflated with frozen `attempt_count` |
| I8.4 validity window | **fails** as stated | Issuer-asserted "authenticated issuance time" does not establish trusted time: backdating with a compromised key passes the predicate |
| I8.5 OperatorAssertion boundary | holds-with-missing-condition | Boundary correct in substance; "only generation/time checks" understates frozen certainty/replay checks (harmless direction, still inaccurate) |
| I9.1 future-gen endgame + head-restore | holds-with-missing-condition | Endgame declaration required; re-mint remedy is lane-blocked by the dead predecessor; UA-paused alternative contradicts "never recorded"; atomic-restore set underspecified |
| I9.2(a) dedupe precedence | holds | Within full/minimal retention, given serializable dedupe read |
| I9.2(b) head-row serialization + abort mapping | holds-with-missing-condition | Phantom excluded; lock order vs other rows and abort-budget liveness unstated |
| I9.2(c) rotation disposition of pending Accepted | **fails** | Disposition atomicity vs head commit unstated (crash windows both directions); drain unbounded; terminalizing ART-issued ops contradicts I1.5; definitive eligibility of rotation terminal unstated |
| Q7 / I7.4 AppendOnly deletion DECIDED | holds | `delete_not_supported` typed rejection, I6.1-eligible when tx-recorded |
| Q10 horizon renames | holds | Naming collision resolved |
| I10.2 never-purge Accepted + liveness | holds-with-missing-condition | ART precondition present; no exit/declaration item for stuck non-ART `capable` or principal abandon of `capable` |
| I10.3(a) UA-by-construction | holds-with-missing-condition | Sound for strong class only; depends on the missing class bit (I6.2(g)) and on resume-time revalidation (I6.2(c)) |
| I10.3(b) post-purge generation enforcement | holds-with-missing-condition | Stale rejection survives purge; eligibility of terminals *created* post-purge is the (d) defect below |
| I10.3(c) provability-gated mapping | **fails** jointly with (d) | Principle correct, but the (d) tuple cannot represent the provenance (c) requires — see §10, attack K1 |
| I10.3(d) minimal tombstone tuple + reduced evidence + downgrade | **fails** (tuple) / holds (downgrade atomicity) | Tuple lacks definitive-provenance flag and digest-form mandate; snapshot-availability inequality vs Q5 compaction unstated |
| I10.3(e) A-REBIRTH | holds-with-missing-condition | Assumption now explicit; no declarer and no enumerated presenter universe — un-declarable as written |
| C-LANE-1 lane corrections | **fails** (residual) | "Terminal does not unblock" now correct; "…or declared RETRY-5 disposition" still implies a frozen unblock path that does not exist — only `completed` unblocks |
| §11 U1/U4/U5/U6, U9–U12 | holds-with-missing-condition | U5 decided correctly; U1/U4/U6 deferrals now block less, but missing items (provenance flag, remedy epoch binding, rotation-disposition atomicity, ART×UA/rotation) are not in §11 at all |
| §12 exit criteria | holds-with-missing-condition | Round-2 list complete for round-2 fixes; omits the compositions above |

**Recommendation: another revision round is required; the spec is
not yet stable for implementation design.** Three defects are
safety defects introduced or exposed by the round-2 text itself
(I1.5 × I9.2(c) contradiction, I9.2(c) disposition crash windows,
I10.3(d) provenance), and the lane text still misstates frozen
semantics in the direction C-LANE-1 was meant to retract.

---

## 2. I1.4 — serializable predicates, single domain

### G1. Status/snapshot reads are outside the claimed domain — stale definitive from a lagging replica — holds-with-missing-condition

I1.4 enumerates *transactions* (acceptance, classification,
suspension/resume, apply, rotation, purge/downgrade). Status queries
(I2.5), snapshot reads (I5.3), catch-up tail reads, and evidence
issuance reads are not named. "Multi-replica receivers are outside
the claim unless the replicas share that domain" does not exclude
the common deployment: writes on one primary, status reads on a
lagging replica of the same store.

1. Primary commits `Terminal(generation_stale)` definitive for X
   (gen 4, head 5), downgrades to minimal, expires it; gen==head
   rebirth accepts X's bytes F1 as a new canonical on the primary
   (A-REBIRTH window, other device).
2. Lagging replica still holds the pre-purge `Terminal` record.
   Status query `(X, F1)` routed to the replica returns definitive
   Terminal with wire bit set.
3. Host lands `CertainNotApplied` for bytes that have in fact been
   applied (step 1). Frozen contradiction handling
   (`ContradictoryCertainty`, delivery/mod.rs:1292-1303) makes the
   lie permanent for that record.

The dangerous direction is not ordinary staleness (lagging
`Accepted` is safe) but staleness across purge/rotation boundaries,
where the replica's fact basis no longer exists on the primary.

**Correction D3-G1.** Add to I1.4: *"Status queries, snapshot reads,
and evidence issuance are reads inside the serialization domain or
must carry a freshness proof (revision / head value / capability
fence snapshot) checked by the issuer; a read that cannot prove
freshness relative to purge, downgrade, rotation, and rebirth
boundaries may answer only non-definitive outcomes (`Progress`/
`Unknown`, definitive bit clear). Read-replica lag bounds are part
of the U12 domain declaration."*

### G2. Predicate list incomplete — holds-with-missing-condition

I1.4's parenthetical (dedupe key, entity version row,
causal-sequence state, generation head row, capability fence)
omits three predicates the round-2 text itself created:
the presentation-record set/count (I3.2 bound — two concurrent
distinct-fingerprint presentations both count N−1 and both insert,
bound N+1), the canonical-row identity/epoch read by a presentation
transaction (§4, L1), and the snapshot/cursor set (I5.3 atomicity
at R; I5.4 membership). Serializable-with-respect-to-listed-
predicates is satisfied while each of these phantoms commits.

**Correction D3-G2.** Extend the I1.4 predicate list with *"the
presentation-record set for the scoped id (bound count), the
canonical row identity and retention tier read by a presentation
transaction, the remedy/abandonment authorization state, and the
snapshot revision boundary with its membership set"*.

### G3. Lock order and abort liveness — holds-with-missing-condition

I9.2(b) requires acceptance and rotation to lock/conditionally-write
the single head row held to commit. Acceptance also needs dedupe,
entity, and causal rows; rotation disposition (I9.2(c)) needs every
pending canonical row; apply needs canonical + entity. No global
lock-acquisition order is declared, so the cycle
acceptance(head→dedupe→entity) vs rotation(head→pending canonicals)
vs apply(entity→canonical) is available to any implementation that
orders differently per path. I1.4's abort-and-reclassify resolves
safety, but each abort answered `Retryable`/`Unknown` (I9.2(b))
still consumed a frozen claim (attempt_count incremented at claim,
delivery/mod.rs:672): a contended namespace converts serialization
aborts directly into BudgetExhausted terminal+`Uncertain` records
for operations the server never recorded anything about. Neither
an abort bound nor a budget-sizing obligation is stated.

**Correction D3-G3.** Add to I1.4: *"Implementations must declare a
single global lock/predicate acquisition order across head,
dedupe/canonical, entity, causal, and fence rows. Endpoints must
declare a serialization-abort bound under declared load; client
attempt budgets for ART/idempotent classes must be sized above
that bound, or aborts must be answered in a way that does not
consume the frozen budget endgame declared under I9.1."*

## 3. I1.5 — ART eligibility (fails)

### H1. Version reservation is unspecified and unrepresentable as stated — FAILS

I1.5 permits ART for RejectOnConflict/ClientSequenceOrdered
"without version reservation at capture" as the excluded case —
implying reservation makes it eligible — but no clause defines
reservation. The obvious encodings each violate a decided clause:

- Reserve by bumping the entity version: I5.2 defines per-entity
  version as the revision of the last *accepted mutation*. A
  reservation with no effect and no revision either consumes a
  revision pre-commit (violates I5.1's rolled-back/revision rules
  and I1.1's "revision assigned inside the transaction at commit"
  for the *apply*) or exposes a version via snapshot/catch-up for
  an effect that may never land (clients base operations on a
  phantom version; if the reserved op is later abandoned, the
  version must regress — unmentioned).
- Reserve by a side table (pending-base registry): then a second
  op with the same base must classify at its capture as
  conflict-`Terminal` — but the first op may still be
  `Accepted(capable)` and later terminalize/abandon (UA, rotation),
  leaving the second op definitively rejected over a base that
  never advanced. Worse, the side table is a new read predicate
  absent from I1.4's list.

ClientSequenceOrdered has the mirror problem: recording "last
accepted sequence" at capture lets a later, higher sequence apply
first via a synchronous path; the reserved op then applies out of
sequence order, or must terminalize — forbidden post-ART.

**Correction D3-H1.** Either (i) define reservation normatively in
I1.5 (state, visibility, release on terminalize/abandon/crash,
revision interaction, I1.4 predicate) and show it composes with
I5.1/I5.2, or (ii) delete the implication: *"No endpoint class
with asynchronous apply may offer ART unless capture-time
classification is binding because the executor performs no
check beyond those performed at capture, enumerated closed-list
in the eligibility declaration; version/sequence reservation is
not a conforming mechanism unless its state machine is declared
under this clause."* As written the invariant is unfalsifiable:
a reviewer cannot construct the conforming RejectOnConflict ART
endpoint it gestures at.

### H2. Async-discovered poison post-capture has no lawful transition — FAILS

I1.5 forbids post-ART `Accepted→Terminal` absolutely, and forbids
reclassification "for any reason decidable at capture". Poison
discovered only after capture (external reference deleted between
capture and apply, authorization revoked, sink-side deterministic
rejection not decidable from the capture snapshot) therefore has
exactly three executor options, all non-conforming: apply poison
(violates validation), terminalize (violates the absolute
sentence), or retain `Accepted(capable)` forever (client already
completed `CertainApplied` via frozen ART landing,
delivery/mod.rs:1304-1315 — the record is inert, reconcile returns
`NotUncertain` forever, and I10.2 forbids server purge: unbounded
retention of a full-payload record for an effect that will never
land, certainty a permanent falsehood). "Governed by the
endpoint's ART-eligibility declaration (U10), not discovered by
clients" does not decide which option an executor takes; a
declaration cannot make an undecidable-at-capture check decidable.

**Correction D3-H2.** Replace the absolute sentence with a
closed-world rule: *"The capture transaction must perform every
check the executor will ever perform; the eligibility declaration
enumerates that check list. An operation subject to any
non-capture-decidable terminal condition must not be issued ART.
Post-ART `Accepted→Terminal` is forbidden because conforming
capture makes it unreachable, not by executor fiat; an executor
that discovers a non-decidable condition on an ART-recorded
operation is evidence of a non-conforming capture, and the
endpoint must declare the resulting disposition (e.g. apply is
forbidden; the record remains `Accepted(capable)` and the ART
claim for that endpoint/class is void) rather than leaving it to
executor discretion."*

### H3. ART × suspension and ART × rotation compositions contradict I1.5 — FAILS

Round-2 I6.2(b) suspension and I9.2(c) rotation both transition
`Accepted(capable)` without exempting ART-issued operations:

1. Capture issues ART; frozen client completes `CertainApplied`
   and will never remedy, poll-to-effect, or re-present
   (`resume_after_user_action` is inert once completed;
   delivery/mod.rs:1336-1337).
2. Classifier suspends the op (missing external state) or rotation
   disposition terminalizes it.
3. The effect never lands; client certainty is a permanent lie —
   exactly the outcome I1.5's rationale exists to prevent.

I1.5's text restricts only the *executor's reclassification*; I6.2
and I9.2(c) are other writers to the same row. This is a direct
clause-vs-clause contradiction, not an implementation gap.

**Correction D3-H3.** Add to I1.5: *"An ART-issued operation must
not be UA-suspended, rotation-terminalized, or abandoned.
Endpoints offering ART must disposition pending ART operations by
drain before suspension-issuing classifications and before
rotation (see I9.2(c)); if drain is impossible, ART must not have
been issuable for that endpoint pending set."* (And I9.2(c) must
carry the matching exemption — §8, M2.)

## 4. I2.2 / I2.5 — verbatim scoping, status query axis

### I-1. Cross-references still unscoped — holds-with-missing-condition

I2.2 now scopes "verbatim" to full retention, but I9.2(a) still
requires duplicates to "return the stored outcome verbatim
regardless of the current generation head" with no tier qualifier,
and Q1's concurrency paragraph ("stored canonical result + original
revision") has the same gap for minimal-tier duplicates. An
implementer following I9.2(a) literally either retains canonical
payloads through the minimal tier (contradicting I10.3(d)'s
privacy-minimization) or violates (a).

**Correction D3-I1.** In I9.2(a) and Q1 concurrency, replace
"verbatim" / "stored canonical result" with *"verbatim within
full-record retention; reduced evidence per I10.3(d) within
minimal-tombstone retention"*.

### I-2. Minimal-tier fingerprint form — holds-with-missing-condition

I10.3(d)'s tuple stores `fingerprint` with no form. Under I3.1's
exact-bytes disjunct, the "minimal" tombstone retains the full
operation bytes — payload-sized, retained for `H_dedupe-min`,
contradicting I10.3(d)'s own "Payload contents are not retained
longer than `H_dedupe`" and Q7's minimization position. I3.2
already mandates digest-only for presentation records "regardless
of the I3.1 form choice"; the same mandate is missing for the
canonical minimal fingerprint and for the I2.5 canonical-fingerprint
echo (exact-bytes echo leaks the canonical bytes to a mismatched
presenter).

**Correction D3-I2.** Add to I10.3(d) and I2.5: *"The fingerprint
carried in a minimal tombstone and echoed by status queries is a
digest of the presented bytes under the endpoint's named digest
algorithm, regardless of the I3.1 full-record form choice;
exact-bytes echo to a mismatched presenter is forbidden."*

### I-3. Status query surface — holds-with-missing-condition

Three unstated properties of the new `(scoped_id,
presented_fingerprint)` axis:

- **Authorization.** Anyone who learns a scoped id and can present
  candidate bytes can query outcomes (canonical `Applied` +
  fingerprint echo is returned even to a mismatched presenter whom
  I2.5 expects to discard). No scope-principal authentication is
  required by I2.5, while I6.2(d) requires it for remedy. Outcome
  enumeration by scoped-id guessing is a deployment leak the spec
  should either forbid or name as accepted.
- **Non-recording.** A query must not create a presentation record
  (else polling itself floods the I3.2 bound and can starve real
  presentations, §5 L2, without any delivery). Unstated.
- **UA answer content.** The "distinct UA-suspended answer" carries
  no UA code, remedy class (payload-invariant vs changing), or
  guarantee class (§6, F5) — a poller learns *that* it is paused,
  not what remedy exists. Minimal-tier answers likewise have no
  stated vocabulary (outcome/revision/code? catch-up reference?).

**Correction D3-I3.** Extend I2.5: *"Status queries require
scope-principal authentication or an explicit endpoint declaration
accepting outcome disclosure; queries never create presentation
records. The UA-suspended status answer carries the UA code, its
remedy class (I6.2(f)), and guarantee class (I6.2(g)).
Minimal-tier status answers return outcome, revision (Applied),
terminal code (Terminal), and definitive eligibility (Q6 bit) —
never canonical payload."*

## 5. I3.1 / I3.2 — fingerprint form, presentation records

### L1. Presentation transaction reads stale canonical across purge/rebirth — false definitive — holds-with-missing-condition (safety-relevant)

I3.2 commits the presentation `Terminal(fingerprint_mismatch)` "in
the same transaction that reads the canonical record". Nothing
requires that read to be predicate-fenced against purge, downgrade,
or rebirth (I1.4's list omits it, §2 G2):

1. Canonical X = F1 `Applied` (full record). Presenter P delivers
   F2; presentation tx T_P reads canonical F1.
2. T_P stalls. Full purge + minimal insertion commit; minimal
   expires; gen==head rebirth accepts F2 itself as the new
   canonical X (presenter is also the rebirther, or a second
   device presents F2 legitimately after expiry).
3. T_P commits presentation `Terminal(fingerprint_mismatch)` for
   F2 based on its stale F1 read.

P's bytes have been applied under X; P receives (and on the attempt
path lands) `CertainNotApplied` for F2 — a certainty lie minted by
ordering, inside retention rules as written. The symmetric race
(minimal tombstone read, expiry between read and commit) needs no
rebirth: T_P's proof basis expires before its record becomes
durable, violating I3.2's own coupling sentence.

**Correction D3-L1.** Add to I3.2: *"The presentation transaction
must conditionally insert against the canonical row identity and
retention tier it read, held to commit (I1.4): if the canonical
record has been purged, downgraded, or superseded by rebirth since
the read, the presentation transaction aborts and reclassifies
against committed state. A presentation record must never commit
after the canonical basis it cites has expired."*

### L2. Flooding bound permanently starves legitimate mismatch proof — holds-with-missing-condition (liveness)

Bound-filling is first-come-first-kept with no eviction (I3.2
retains records "exactly while" the canonical/tombstone lives).
Hence:

1. Canonical X applied (F1). A buggy multi-device fleet (or a
   malicious credentialed presenter) generates N distinct divergent
   payloads for X, filling the declared presentation bound.
2. Device B's divergent-but-legitimate payload F_B arrives.
   Beyond-bound rule: non-recorded plain `Terminal`. Frozen
   attempt landing stops scheduling, certainty unchanged
   (delivery/mod.rs:1226-1234); each retry burns budget to
   BudgetExhausted+`Uncertain`.
3. B polls status `(X, F_B)`: no presentation record exists, so
   I2.5 returns canonical `Applied` + F1 echo, which host
   correlation correctly discards. B can **never** obtain the
   definitive proof the server could have minted at step 2, and
   the bound can never free up within X's retention.

Safety holds (no false certainty); liveness fails for exactly the
multi-device divergence case I3.2 exists to resolve. The spec
names rate limits as the mitigation but rate limiting does not
reserve space for the legitimate presenter, who is
indistinguishable from the flood at the counter.

**Correction D3-L2.** Add to I3.2: *"Bound exhaustion is a named
liveness residual: deployments must declare the bound, the
presenter identity/partitions the bound is counted per (per
authenticated principal where available, not only per scoped id),
and the accepted consequence that divergence proofs beyond the
bound are unrecoverable for that scoped id. Eviction of a
presentation record before canonical/tombstone expiry to admit a
later presentation is forbidden (it would break I2.5
re-derivability); 'retained exactly while' means no record
outlives its basis and none is evicted early — a beyond-bound
presentation simply has no record."* (The last sentence also
reconciles the "exactly while" wording with the bound.)

### J1. Digest agility and precondition propagation — holds-with-missing-condition

I3.1's disjunction is honest about collisions, but two propagations
are missing: (i) an endpoint that upgrades its named digest
algorithm mid-retention makes every stored fingerprint
uncomparable — all duplicates become mismatches (poison) and all
minimal tombstones become undecidable; no clause forbids or
versions algorithm change. (ii) Under a digest deployment every
"proof" downstream (I6.1 definitive, I3.2 presentation definitive,
I10.3(c) tombstone proof) is probabilistic with the stated
collision bound, yet I6.1 states its criterion as proof simpliciter;
the residual-risk acceptance must be inherited by those clauses or
two reviewers will read different guarantees.

**Correction D3-J1.** Add to I3.1: *"The digest algorithm identifier
is stored with every fingerprint (full, presentation, minimal) and
evidence; changing algorithm within a retention generation
requires dual-comparison or migration of all stored fingerprints
for that generation. Clauses resting on fingerprint equality
(I3.2, I6.1, I8.2, I10.3(c)) inherit the digest deployment's stated
collision bound as a precondition; exact-bytes deployments are
unaffected."*

## 6. Q6 — I6.1, wire bit, I6.4

Round-2's path-conditional rewrite of I6.1 Attack 1 was verified
against frozen code (§0) and is accurate. Three residual defects:

### N-1. "Re-poll/re-attempt to re-bind" is false for a class of records — holds-with-missing-condition

1. Record never started (certainty `NotStarted`, e.g. claim-count
   crash or `max_attempts` edge): definitive status evidence →
   reconcile returns `NotUncertain` (delivery/mod.rs:952-954).
   Spec: proof "stranded until a further attempt".
2. The further attempt may be structurally impossible: claim
   eligibility excludes `terminal.is_some()` records (:646, :789),
   and claim-path terminalization (:660-670, :796-807) sets
   `terminal` on exhausted unstarted records *without* starting
   them. Attempt budget also caps claims. The record is then
   terminal + `NotStarted` + `Uncertain`-unreachable forever:
   reconcile can never land (certainty gate), attempt can never
   run (terminal gate). The definitive proof exists server-side
   and is permanently unlandable client-side.
3. Mirror case: first attempt lands plain local `Terminal`
   (certainty `Uncertain`, terminal set). Re-attempt is impossible
   (terminal gate); only fresh-poll reconcile can land, and only
   if the host re-mints evidence at the *current* `attempt_count`
   with `observed_at ≥ uncertain_since` — a loop that itself races
   reclaim (:977-979).

**Correction D3-N1.** Replace "hosts must re-poll/re-attempt…"
with: *"Hosts must re-poll and re-mint reconcile evidence at the
record's current attempt generation; re-attempt is not always
available (frozen claim eligibility excludes locally-terminal
records, and never-started records terminalized by the claim path
can neither start nor reconcile). Endpoints/hosts must declare
this dead-evidence residual for never-started records; where the
host can present evidence before any local terminalization, it
must do so on the attempt path."*

### N-2. Definitive bit is not inside the authenticated blob; missing-bit default unstated — holds-with-missing-condition

C-U4-1 mandates the per-response eligibility bit but I8.4(b)'s
field list (§7, P2) does not include it. Attack: genuine plain
`Terminal(code)` blob (post-purge, bit=0 in a side channel) +
relayed/flipped bit=1 → host maps `DefinitivelyNotApplied` on a
provability-lost record. This is the round-2 splice attack
re-applied to the round-2-added field. Separately, a missing bit
(endpoint bug, downgrade relay) has no stated default; sound
default is fail-closed (bit absent ⇒ not eligible).

**Correction D3-N2.** Add to Q6 host obligations: *"The
definitive-eligibility bit is itself an asserted field bound in
the I8.4(b) single authenticated blob; a missing or unverifiable
bit is treated as not eligible. The bit is derived at issuance
from committed proof basis (I6.1/I10.3(c)), never from code
vocabulary."*

### N-3. I6.4 catch-up proof is class-dependent and racy — holds-with-missing-condition

I6.4 licenses minting a replacement "only when catch-up proves
non-application". For ServerOrdered (later value is truth) and
RejectOnConflict (version overwritten by intervening ops),
snapshot absence proves nothing about whether *this* op applied
pre-purge — the effect may have been overwritten. Only classes
with monotonic observable effects (AppendOnlyUnion facts,
tombstones) admit snapshot proof. And the proof is not atomic
with minting: between catch-up inspection and the new op's
capture, a racing redelivery of the original (same gen==head,
post-expiry) can apply, making the licensed mint a double-apply.
The guard for the second race is A-REBIRTH, which I6.4 does not
cite.

**Correction D3-N3.** Amend I6.4's exception: *"Minting is
licensed only when (i) the endpoint's declared catch-up proof
method is sound for the operation's conflict class (snapshot
absence is not proof for overwriting classes), and (ii) the
A-REBIRTH presenter assumption (I10.3(e)) holds for the scoped
id. Where no sound proof method exists for the class, the
dead-end is permanent and must be declared as such."*

## 7. I6.2 — UA suspension rewrite (sub-verdicts in §1)

The round-2 rewrite closes audit-2 A1–A4 in criterion form. The
residual attacks are against the new machinery's unspecified
points.

### F1. Capability fence: resume increment point and exact-fence predicate — holds-with-missing-condition

(b) requires suspension to increment `capability_fence`, and apply
to transition from `Accepted(capable)` with the fence
"observed/revalidated in that same transaction". (c) is silent on
whether resume increments. Two conforming readings diverge:

- Apply predicates on *state only* (fence read as a hint inside
  the tx): an executor dispatched in capable-epoch f (queued
  message, the exact external-executor shape (b) excludes only
  for *issuing* UA) whose apply tx begins after resume R
  (capable again, fence still f+1 if R did not increment, or
  restored to f if R "re-arms" by restoring the pre-suspension
  value — also not forbidden) applies under a dispatch the
  suspension was supposed to fence out. Benign if nothing
  intervened (the resumed apply is legitimate); unsafe in the
  four-way race: E_old reads capable+fence in tx snapshot →
  second suspension S2 commits (capable→suspended, fence+1) → UA
  issued → E_old commits a state-only conditional write that
  snapshot isolation does not conflict on the fence row it never
  wrote. I1.4's predicate list includes "capability fence", but
  I6.2(b) never states the apply predicate *equals* the observed
  fence value, so an implementation can satisfy both texts with a
  state-only predicate and a fence it merely reads.
- Who increments on resume matters for the same reason:
  resume→capable is a *new* capability epoch regardless of
  remedy; executors from epoch f must stay fenced out forever,
  not become valid again when capability returns.

The four-way race itself (apply/suspend/resume/abandon) is safe
*iff* every transition is conditional on (state, exact fence):
apply(capable,f)→Applied(f), suspend(capable,f)→suspended(f+1),
resume(suspended,f+1)→capable(f+2), abandon(suspended,f+1)→
Terminal(f+2). Exactly one conditional succeeds per epoch;
losers abort and reclassify. Spec text gestures at this but seals
only the suspension increment.

**Correction D3-F1.** Replace (b)'s fence sentences with:
*"`capability_fence` increments on every capability transition:
suspension, resume (including collapsed resume), abandonment,
and rotation terminalization. Every apply, suspension, resume,
and abandonment transaction must conditionally transition on
(state, capability_fence = value read in that transaction);
a fence read outside the transaction, or a state-only predicate,
does not satisfy this clause. Monotonicity: the fence never
decreases or repeats a value for a scoped id."*

### F2. Collapsed resume→Applied vs racing suspender; resume-time revalidation — holds-with-missing-condition

The collapse itself serializes correctly under D3-F1 predicates
(suspender's capable→suspended conditional fails against either
suspended or Applied). The missing condition is *what the resume
transaction is allowed to conclude*:

1. X suspended (external dependency missing). During the pause,
   an intervening op bumps X's entity version (RejectOnConflict)
   or X's dependency state changes adversely.
2. Remedy presented; collapsed resume tx transitions
   suspended→Applied and applies — a stale-base overwrite
   (contract §10 forbidden) — or, if the endpoint rechecks,
   terminalizes. I2.3/I6.2(c) name no
   suspended→Terminal(stale/invalid) transition at resume and no
   revalidation duty; (f) names only abandonment→UA_superseded.
   An implementer following (c) literally re-arms/applies blind.
3. Same gap on the non-collapsed path: resume→capable followed
   by executor apply without recheck.

I10.3(a)'s "safe at any age" argues only that nothing applied
*during* the pause; it says nothing about applicability *at*
resume after an arbitrarily long pause (tombstoned entity,
superseded sequence, revoked authorization). Resurrection-by-resume
(I7.2) is the concrete instance: base predates a tombstone created
during suspension.

**Correction D3-F2.** Add to I6.2(c): *"The resume transaction
must revalidate applicability (validation, base/causal checks,
tombstone/deletion state) against committed state at remedy
time. If the operation is no longer applicable, resume must
transition `UA-suspended → Terminal(code)` directly (definitive
eligibility per I6.1; this transition is distinct from
abandonment (f), which is principal-initiated) and must not
re-arm capability or apply. Collapsed resume→Applied is legal
only when this revalidation passes in the same transaction."*

### F3. Remedy/abandon signals are replayable across suspensions — holds-with-missing-condition

(d) requires authentication as scope principal, outside
fingerprint bytes — but binds the signal to nothing else. A
remedy signal captured/replayed from suspension S1 (same
principal, older session, relayed channel where authentication
outlives the session) presented against suspension S2 (different
code, different remedy) satisfies every stated requirement and
resumes without the S2 remedy ever being performed. Abandonment
signals have the same shape (and additionally lack the
outside-fingerprint placement statement (d) gives remedy — an
in-envelope abandon flag would fingerprint-mismatch per I3.2 and
leave the canonical suspended forever).

**Correction D3-F3.** Extend I6.2(d)/(f): *"Remedy and
abandonment signals are single-use and bound to the suspension
instance they answer: (scoped id, UA code, capability_fence at
suspension, and a server-issued challenge/nonce or equivalent
epoch binding). A signal minted for a prior suspension is
invalid after any fence increment. Both signal kinds travel
outside the fingerprint-scoped bytes, authenticated as the scope
principal, exactly as (d) requires for remedy."*

### F4. Discoverability (e): the status-query leg has no frozen landing — holds-with-missing-condition

(e) promises recovery "by poll/retry". Retry works: host locally
resumes (frozen local clear), re-presents, server re-issues UA on
the attempt path where `TransportOutcome::UserActionable` exists.
Poll does not: `ExternalOutcome` has no UA variant
(delivery/mod.rs:351-357), so a status-query UA answer cannot be
fed to `reconcile_started`; and a locally UA-paused record is
excluded from claiming (:647, :790), so the frozen coordinator
will not spontaneously poll either. The host-side mapping from
"status says UA-suspended" to a frozen local pause (or to a
sanctioned retry) is exactly the kind of path-conditional landing
I6.1 now carefully states for definitive evidence — and (e) omits.
Multi-device variant: device A remedies+resumes (server capable,
applies), device B's local record stays UA-paused indefinitely;
B's lane successors stay blocked (§11) though the server truth is
`Applied`. No server push exists (accepted), but then the spec
must assign the poll/retry duty and its frozen mechanics.

**Correction D3-F4.** Extend (e): *"Discoverability is discharged
as follows (frozen-path conditional, cf. I6.1): a status-query
UA-suspended answer is host-side knowledge only; it pauses the
local record only via a subsequent attempt-path `UserActionable`
landing (host locally resumes any stale local UA code, claims,
re-presents without remedy signal, receives UA). Hosts must
declare this poll→retry obligation; a UA answer must never be
constructed into `StartedEvidence`."*

### F5. Guarantee-class leakage through status answers — holds-with-missing-condition

(g) makes theft "detectable via the declaration", but the
discoverability surface (I2.5 status answer, UA wire response)
carries only "UA-suspended" — no class. A consumer of the status
answer (host sizing `W_max` exclusions per I10.3(a), a gateway, a
second device) cannot distinguish strong from weak without
consulting versioned endpoint metadata, and no clause obliges
status consumers to consult it before relying on I10.3(a).
Declaration *changes* (strong→weak or version skew between
cached metadata and server) are likewise unversioned. Weak-UA
harm sequence: weak endpoint issues UA while a capable executor
remains (its declared weakness); user, told "paused, no executor
capable" by an indistinguishable answer, performs a
payload-changing remedy via abandon+new-id on a *different*
endpoint path; the original then applies — double-apply of one
intent, dedupe-invisible across ids.

**Correction D3-F5.** Require in I2.5/I6.2(e)–(g): *"Every UA
wire response and UA-suspended status answer carries the UA code
and guarantee class (strong/weak) inside the I8.4(b) blob.
Reliance on the I10.3(a) retention argument is permitted only
for strong-class answers; hosts must not apply it from classless
UA answers or stale declaration versions."*

## 8. I9.1 / I9.2 — generations and rotation

### M1. I9.1 endgame remedy is lane-dead; UA alternative contradicts itself — holds-with-missing-condition

Round-2's declared endgame (budget-exhausted terminal+`Uncertain`,
re-mint after head sync "licensed by never-recorded") ignores the
lane: the new operation, if it belongs to the same ordering lane
(the normal case — it *is* the successor intent), is blocked by
the dead predecessor forever (§11). The alternative offered —
classify future-gen as UA-paused under I6.2 — contradicts I9.1's
own "never terminal-recorded" only if capture is required, and
I6.2(b′) *does* require capture (`Unknown→Accepted(UA-suspended)`)
before any UA: a future-gen op captured suspended, head never
arrives, is `Accepted` never purged (I10.2) with no endgame
anyway. The two declared options are respectively lane-blocked
and self-contradictory.

**Correction D3-M1.** Amend I9.1: *"The declared endgame must
state the lane disposition of the BudgetExhausted predecessor
(C-LANE-1): re-mint under the same ordering lane is not a remedy
while the predecessor is uncompleted. The UA-paused alternative
requires the I6.2(b′) capture; endpoints choosing it must declare
the suspension's exit when the head never arrives (principal
abandonment per I6.2(f) is available; purge is not). A
future-generation op must never be captured capable."*

### M2. I9.2(c) disposition atomicity, drain bound, and ART contradiction — FAILS

Three independent defects:

**(i) Crash windows.** (c) says pending `Accepted` "transitions
at rotation" but never states the disposition's transaction
relative to the head-advance transaction (I9.2(b) seals only
head+log). Both separations falsify (c):

- *Head first, disposition after:* rotation commits head=5;
  disposition worker crashes; gen-4 executor applies X with a
  revision after the rotation entry — precisely the smuggling
  (c) forbids. Dedupe precedence (a) then blesses it as a
  duplicate.
- *Disposition first, head after:* workers terminalize the
  known pending set; a new gen-4 acceptance commits meanwhile
  (head still 4); head advances; the new pending op was never
  dispositioned and applies post-rotation.

The only sound shape — disposition of the pending set frozen at
the rotation linearization point, atomically with (or fenced
against) head advance — is not stated, and its cost (unbounded
scan under the head lock) is not acknowledged.

**(ii) Drain is unbounded.** "Application commits before the
rotation entry (drain)" with no bound and no fallback: a stuck
`Accepted(capable)` executor (I10.2's liveness precondition is
ART-only) blocks rotation forever, or the endpoint silently
abandons drain semantics. No timeout→terminalize rule, no
rotation-liveness declaration.

**(iii) ART contradiction** (§3 H3): terminalizing ART-issued
pending ops violates I1.5; *not* terminalizing them violates (c)
for "capable and UA-suspended alike". As written an ART+async
endpoint cannot conform to both clauses at a rotation.

**Correction D3-M2.** Replace I9.2(c) with: *"Rotation must
linearize disposition atomically with head advancement: in the
rotation transaction (or under a rotation-pending fence that
makes apply/resume conditional on the pre-rotation epoch and is
recovered before reopening), every pre-rotation `Accepted`
operation transitions either by completed application (drain,
with a declared bound and a declared timeout disposition) or to
its declared terminal outcome. ART-issued operations are
exempt from terminalization and must drain (I1.5); an endpoint
that cannot drain its ART pending set must not rotate while it
is non-empty, and must declare this rotation precondition.
UA-suspended operations terminalized at rotation lose resume
semantics by declaration (remedy is new-operation-new-id,
I6.4); their terminal outcome's definitive eligibility is
stated per code under Q6 — eligible iff the disposition
transaction won the capability conditional fencing all executors
(I6.2(b)), ineligible for ART-exempt or unfenced dispositions
(but ART records are already completed client-side and cannot
land definitive evidence in any case)."*

### M3. Head-restore precondition scope — holds-with-missing-condition

"Unless dedupe/tombstone state is restored atomically with it"
understates the restore set: presentation records, minimal
tombstones *and their provenance flags* (§10), capability fences
and suspension states, entity versions/revisions, and the
catch-up log must restore together, or the restored domain
reissues revisions/fences already observed by clients (I5 future-
revision protocol error; fence reuse revalidates stale executors).
Restore is also the one operation that can resurrect a
UA-suspended op whose abandonment committed pre-restore.

**Correction D3-M3.** Amend I9.1's precondition: *"…unless the
entire serialization domain state (dedupe, presentations,
tombstones with provenance, fences/suspensions, entity versions,
revision log) is restored atomically to the same point; partial
restore voids I9.2/I10.3(b) and I6.2 guarantees wholesale, and
deployments must declare restore as a domain-reinitialization
event, not a rollback."*

## 9. Q8 — I8.3 / I8.4 / I8.5

### P1. I8.3 namespacing: same-issuer reuse survives an issuer prefix — holds-with-missing-condition

Host prefixing by issuer cures cross-issuer slot collisions
(audit-2 D4; verified code §0). It does not cure the first
sentence's own threat — an issuer reusing a ref for a different
assertion on the same record (`StillUncertain` ref "1" then
`NotApplied` ref "1" from the same server): issuer prefix yields
the same namespaced string both times, replay slot swallows the
resolution. The host owns construction and can do better —
namespace by (verified issuer, scope, operation, outcome) — but
the spec requires only "issuer-namespaced (or globally unique per
record)", and prefix derivation from the `authority_id` string
(verified per I8.4(b), but I8.3 doesn't say the prefix must use
the *verified* identity) is spoofable by an operator assertion
claiming the server's `authority_id`.

**Correction D3-P1.** Amend I8.3: *"Host namespacing must
incorporate the verified issuer identity (I8.4(b)) and the
assertion identity (scope, operation_id, outcome) — or some
injective equivalent — so that neither cross-issuer nor
same-issuer ref reuse can collide in the frozen slot. Server
refs are namespaced by the host at `StartedEvidence`
construction; the server's per-issuer uniqueness obligation
remains, but host construction must not depend on it for
correctness."*

### P2. I8.4(b) asserted-field list omits round-2's own new fields — holds-with-missing-condition

The single-blob list (issuer, scope+generation, operation_id,
outcome kind, envelope digest, canonical payload integrity,
revision-for-Applied) omits: definitive-eligibility bit (§6 N-2),
terminal/UA code strings, `evidence_ref`, the per-attempt
correlation token that (a) requires inside the payload, guarantee
class (§7 F5), and for reduced minimal-tier evidence the
catch-up reference + tier marker (I10.3(d)). Each omission is a
spliceable unauthenticated field under a literal reading of (b).

**Correction D3-P2.** Extend (b)'s list to *"issuer identity,
scope incl. scope generation, operation_id, outcome kind,
terminal/UA code where present, definitive-eligibility bit,
envelope digest, correlation token (a), evidence_ref (I8.3),
guarantee class for UA answers, assigned revision and
catch-up reference/tier for Applied (full or reduced), canonical
payload integrity for full Applied"*.

### P3. I8.4(a) check-then-present atomicity vs unfenced completion — holds-with-missing-condition

The in-flight-map check and the frozen presentation are two
steps; frozen `record_completion` and the attempt completion
branch are unfenced (§0), so a race between host map eviction
(recording "no-evidence") and an in-flight verification that
already passed the map check still presents stale-attempt
evidence. For genuine `Applied` the landing is benign (even
correct, I9.4); for genuine ART captured before a later
suspension/rotation-terminalization it mints `CertainApplied`
over an op that will now never apply or has been terminalized
(§3 H3). The spec's discipline ("host simply never presents
them") is stated as a state, not as an atomicity requirement on
the host's own check+present sequence, and token
entropy/single-use (a guessable sequential token in a shared
async channel lets a co-tenant pre-claim the map slot) is
unstated. Also: server evidence carries no attempt generation —
the "attempt" in the (a) map key is the host-minted token, while
(c)/I9.4(ii) speak of frozen attempt_count; conflating them
lets a host present token-valid but generation-stale evidence
(fresh token, reclaimed coordinator attempt) as current.

**Correction D3-P3.** Add to I8.4(a)/(c): *"Correlation tokens
are unguessable, single-use, and minted per host attempt; the
map check and frozen presentation must be atomic with respect
to eviction and reclaim in the host (a response verified
against a live entry must be presented, or discarded, as one
host-side step). Hosts must distinguish transport correlation
identity from frozen attempt generation: evidence presented as
current-attempt must satisfy both the live token entry and
I9.4(ii) currency at presentation time."*

### P4. Validity window: issuer-asserted time is not trusted time — FAILS as stated

I8.4's predicate verifies iff the key "was trusted for the
interval covering issuance time", where issuance time is carried
in the evidence — i.e., asserted by the issuer, signed with the
very key whose trust interval is being judged:

1. K1 compromised at t₁₀, revoked effective t₁₁.
2. Attacker (holding K1) signs forged `Applied` evidence at
   t₁₂ with issuance_time = t₉.
3. Signature verifies (K1); predicate trusts K1 at t₉ → forged
   evidence accepted, ownership released for work never done.

The signature authenticates *that the issuer asserted* t₉, not
that t₉ is when it was issued. Host-clock attacks are symmetric
(host clock skewed future accepts not-yet-valid windows). The
invariant "does not exist until the window is declared" is right;
the declared window as defined is still insufficient.

**Correction D3-P4.** Replace the predicate with: *"Stored
evidence carries the signing-key identifier and an issuance
proof bound to a declared trusted-time source (e.g. issuer
clock with declared maximum skew and backdating bound, trusted
timestamping, or key-epoch sequence tracked by the host).
Issuer-asserted wall-clock time alone does not establish the
trust interval. Evidence whose issuance proof is absent, beyond
declared skew, or after host receipt time + skew is
no-evidence. Grace windows after revocation must declare their
forgery exposure bound."*

### P5. I8.5 wording vs frozen checks — holds-with-missing-condition

I8.5 says operator evidence is accepted "with only
generation/time checks". Frozen reconcile also applies the replay
slot first (:941-943) and certainty contradiction
(`CertainNotApplied` + operator `Applied` →
`ContradictoryEvidence`, :944-951) — both fail-safe directions
the spec's phrasing obscures. Minor, but I8.5 is the clause
host implementers will quote.

**Correction D3-P5.** Replace with *"frozen reconcile accepts it
for `Applied`/`ResponsibilityTransferred` subject to replay-slot,
certainty-contradiction, generation, and time checks — no
digest, liveness, or server-evidence binding exists in the
struct"*.

## 10. Q10 — horizons, I10.2, I10.3

### K1. Minimal tuple cannot represent the provenance I10.3(c) requires — FAILS

The tuple `(scoped_id, fingerprint, outcome, revision?,
terminal_code?)` has no field recording *why* the terminal is
definitive-eligible. I10.3(c) requires host/issuer to distinguish
a terminal whose non-application is proven from a plain terminal
with the same code — and the wire bit (Q6) must be derivable at
re-issuance time during the minimal window. It is not, in this
sequence:

1. X (gen 4) applied pre-purge; full record purged to minimal;
   minimal expires. Head now 5.
2. Redelivery (X, F1): no record, gen < head → rejection tx
   records `Terminal(generation_stale)` — correctly *plain*
   (bit=0): the server cannot prove F1 never applied; it did.
3. That plain terminal downgrades to a minimal tombstone:
   `(X, F1, Terminal, generation_stale)` — byte-identical to the
   tombstone of a genuinely definitive pre-purge
   `generation_stale`.
4. Redelivery again inside the minimal window: minimal tombstone
   found; code table says `generation_stale` definitive-eligible;
   the just-created record "proves" (per (c)'s enumeration:
   canonical record / minimal tombstone) non-application.
   Definitive issued for an applied op. Certainty lie, permanent
   per frozen contradiction handling.

Note step 2's record creation doesn't help: I6.1's enumeration
("canonical record committed `Terminal` in the acceptance
transaction") is true of step 2's tx and false as proof — the
enumeration silently assumes first-ever presentation. Any
terminal *created after the dedupe chain broke* (post-expiry
rejection, invalid reclassification after purge) has the same
problem. This is a tuple-content defect, fixable only by carrying
provenance.

**Correction D3-K1.** Amend I10.3(d): *"The minimal tombstone
carries, in addition, (i) a definitive-provenance flag recording
whether the terminal was recorded with an unbroken dedupe chain
from first presentation (eligible) or created after chain expiry
(plain forever, through downgrade and all subsequent duplicate
returns), and (ii) the fingerprint in digest form (D3-I2).
I6.1's enumeration is amended: a committed Terminal licenses
definitive only when its provenance is chain-unbroken (or it is
a presentation record whose canonical basis is chain-unbroken);
a terminal recorded after expiry is plain at creation and
remains plain in every reduced form."*

### K2. Reduced Applied evidence vs snapshot availability — holds-with-missing-condition

I10.3(d)'s host fetch obligation ("delta at that revision or a
snapshot ≥ revision") has no availability guarantee inside
`H_dedupe-min`: Q5 permits compacting log entries older than the
oldest live cursor, and entity tombstones purge at
`H_entity-tomb` — an independent horizon that may be *shorter*
than `H_dedupe-min`. Sequence: X applied rev100 → minimal
tombstone (long `H_dedupe-min`) → log compacted past 100 (no
live cursor) → entity deleted rev150, tombstone purged → duplicate
at minimal stage gets `Applied(100, catch-up-ref)`; snapshot ≥100
no longer contains the entity, delta is gone; host can neither
project canonical state nor distinguish "deleted at 150" from
"snapshot subset never contained it" (I5.4 subset loss compounds:
originator may no longer hold the subset at all). If the host
withholds frozen presentation pending fetch (per D3-P3-style
discipline), certainty starves; if it presents, it completes
without canonical carriage — the spec asserts §4 is "satisfied by
the catch-up reference" but the reference may be unresolvable
for most of the minimal window.

**Correction D3-K2.** Add the retention inequality: *"For every
minimal `Applied` tombstone live during `H_dedupe-min`, the
endpoint must retain the ability to serve a snapshot ≥ its
revision containing that entity's state (or its tombstone) to
the tombstone's principal — i.e. snapshot-regeneration state
for such entities is retained at least `H_dedupe-min`, an
inequality independent of `H_entity-tomb` and of Q5 log
compaction. Reduced evidence whose fetch obligation is
unsatisfiable must be declared projection-unavailable at
issuance (bit/tier), and hosts must not present it as
full canonical carriage."*

### K3. A-REBIRTH has no declarer and no universe — holds-with-missing-condition

(e) now states the assumption honestly, but no clause assigns
who declares the presenter universe or bounds its maximum:
`W_max` counts a frozen coordinator; presenters include restored
backups, second devices, manual re-enqueue, and credentialed
replay — none measurable by the endpoint, none negotiable in the
declared-metadata model (I10 ownership: "not runtime-negotiated";
U7 format unresolved). A server-declared `H_dedupe-min` based on
one client's `W_max` silently excludes another legitimate
client's offline/restore horizon; "the deployment has left the
guarantee" (I10.1) is unfalsifiable ex ante because no party is
obliged to enumerate the universe ex ante.

**Correction D3-K3.** Add to I10.3(e)/I10.1: *"The endpoint
declaration must enumerate the presenter universe the horizons
cover (client builds/coordinators, restore/backup behavior,
manual re-enqueue paths, credentialed-replay stance) and the
party responsible for that enumeration. Presenters outside the
enumerated universe are outside the guarantee by declaration,
not by after-the-fact precondition failure; deployments with
multiple client populations must size horizons to the union or
declare per-population horizons."*

### K4. I10.2 exits for stuck `Accepted(capable)` — holds-with-missing-condition

Round-2 bounds UA-suspended retention by abandonment and ART
retention by an executor-liveness precondition. Remaining
unbounded paths: non-ART `Accepted(capable)` whose executor
sticks (Progress answers forever; never purged per I10.2; no
abandon transition — I6.2(f) abandon is suspended-only; no
principal-cancel for capable), and ART pending sets blocked at
rotation (§8 M2). "Every other `Accepted` accumulation path must
have a declared exit" names the requirement but §11 has no item
carrying executor-liveness declarations for non-ART endpoints.

**Correction D3-K4.** Add to I10.2: *"A principal abandonment
transition for `Accepted(capable)` (serialized per I6.2(b)
fencing, successor-state `Terminal(abandoned)` with provenance
per D3-K1) must be declared or the endpoint must declare an
executor-liveness bound covering non-ART capable records; the
declaration joins U10/U12 in §11."*

Downgrade atomicity (single tx on the dedupe key) itself
**holds** — concurrent redelivery serializes on the key and
returns either full verbatim or reduced evidence; crash rolls
back both halves. The presentation-record purge at minimal
expiry needs the same single-tx treatment vs presentation
insertion (D3-L1 covers the insert side).

## 11. C-LANE-1 — residual frozen misstatement (fails)

Round-2 correctly retracts "lane unblocks on Terminal", but the
replacement sentence — *"lane succession … held until predecessor
completion or the endpoint's declared RETRY-5 lane policy
disposition"* (Q2), echoed in I3.2/Q6/I10.3(c) — still implies a
policy disposition can unblock succession in frozen semantics.
It cannot: `lane_blocked` has exactly one exit, `completed=true`
(§0), and RETRY-5's "superseded by app policy" is an *app-layer
declaration* obligation (`delivery-invariants.md:93`, owner "App
declaration; lifecycle enforcement"), not a coordinator
mechanism. Concretely: I6.4's remedy (new op, new id) in the same
lane after a definitive rejection is **never claimable** through
`claim_next`/`claim_specific` while the predecessor record
exists, and `purge_finished` cannot remove it (completed-only).
Even a `CertainNotApplied` predecessor blocks forever. The only
frozen exits are (a) false completion evidence — forbidden by
the spec's own honesty rules — or (b) host/app bypass of the
coordinator claim path entirely, which no clause sanctions or
even mentions. Every "successors may be held under the declared
policy" hedge therefore understates: under frozen code successors
in-lane are *always* held until completion, full stop.

**Correction D3-LANE.** Replace all RETRY-5 disposition
language with: *"Frozen lane succession unblocks only on
predecessor `completed` (Applied/ART evidence). Terminal —
plain or definitive — UserActionable, and BudgetExhausted
predecessors block same-lane successors indefinitely in frozen
semantics; a declared RETRY-5 policy can choose hold-vs-not-
enabling the lane, but cannot unblock, skip, or supersede a
successor through the frozen coordinator. Endpoints whose
remedy model (I6.4, I9.1, I10.3(c)) requires successor progress
after a terminal predecessor must declare the out-of-coordinator
mechanism (e.g. host-mediated completion with genuine evidence,
lane abandonment by new sequence epoch) or accept the dead lane
as the declared outcome."*

## 12. §11 / §12 — unresolved items

Verified current state of the round-2 §11 updates: U5 promotion
to DECIDED is correct and consistent with I7.4. U1/U4/U6
deferrals are narrower than round 1 but still block dependent
clauses in ways §11 does not state:

| Item | Still blocks | Why |
|---|---|---|
| U1 (digest form) | I3.2, I2.5 echo, I10.3(d), I6.1 proofs | Algorithm agility (D3-J1) and digest-form mandates (D3-I2) are invariant-level, not format-level; presentation-record digest is used regardless of U1's choice and its collision semantics are nowhere stated |
| U4 (code vocabulary) | I10.3(c)/(d), I9.2(c) | Wire bit mandated, but *which* post-purge-created terminals are plain forever is the provenance invariant (D3-K1), not a code table; rotation-terminal eligibility (D3-M2) likewise |
| U6 (evidence mechanism) | I8.4 validity, I8.4(b) | Mechanism deferral fine; trusted-time predicate (D3-P4) and blob field list (D3-P2) are invariant-level and currently wrong/incomplete |
| U9 (UA class) | I10.3(a), I6.2(e) | Declaration required but answers carry no class (D3-F5); detectable-theft claim false at the query surface |
| U10 (ART eligibility) | I1.5, I9.2(c) | Format deferral acceptable; the invariant beneath it fails (D3-H1/H2) and exempts nothing from rotation (D3-M2) |
| U11 (presentation bound) | I3.2 | Value deferral fine; counting partition + starvation residual (D3-L2) unstated |
| U12 (single domain) | I1.4, I9.2(b) | Read-freshness stance (D3-G1) and lock order (D3-G3) are domain-declaration content, not yet named |
| *(missing)* | I6.2(c)(d)(f), I9.2(c), I10.2, §11 lane | Resume revalidation rule (D3-F2), signal epoch binding (D3-F3), rotation-disposition atomicity (D3-M2), capable-abandon exit (D3-K4), presenter-universe enumeration (D3-K3), lane dead-end mechanism (D3-LANE) have no §11 home |

**Correction D3-U.** Add §11 items U13 (rotation disposition
atomicity + drain bound + ART pending-set precondition), U14
(remedy/abandon signal epoch binding; placement mechanics may
stay deferred), U15 (presenter-universe enumeration and
horizon-declaration authority), U16 (lane successor mechanism
after terminal predecessors, per D3-LANE); and amend U1/U4/U6/U9
rows to state the invariant-level pieces above as decided.
§12: add ART×UA/rotation composition, presentation ordering,
provenance flag, and lane-mechanism acceptance to the
review-acceptance list.

## 13. Final recommendation

**Another revision round is required. The specification is not
stable for implementation design.**

Progress over round 2 is real: the provability criterion (I6.1),
dedupe precedence (I9.2(a)), no-record-free UA (I6.2(b′)),
single-transaction downgrade, and the AppendOnly decision all
survive adversarial attack. What remains is not residual wording
but three clause-contradictions the round-2 text introduced and
several bindings it added incompletely:

1. **ART cannot coexist with I6.2 suspension or I9.2(c) rotation**
   as written (D3-H3, D3-M2) — the spec's flagship completion
   guarantee is falsifiable by its own other clauses.
2. **Rotation disposition has crash windows in both orderings**
   (D3-M2(i)) and an unbounded drain (D3-M2(ii)).
3. **Post-purge definitive eligibility is unrepresentable** in the
   minimal tuple while I10.3(c) requires it (D3-K1) — a concrete
   false-certainty sequence exists inside the stated rules.
4. The lane correction still overstates frozen RETRY-5 mechanics
   (D3-LANE), and the validity window trusts issuer-asserted time
   (D3-P4).
5. New-epoch machinery (capability fence on resume, remedy
   signals, guarantee class, correlation tokens) is specified at
   introduction but not at binding (D3-F1, D3-F3, D3-F5, D3-P3).

Minimum revision set, in dependency order: D3-H1/H2/H3 + D3-M2
(ART/rotation/suspension composition as one problem), D3-K1/K2
(provenance + snapshot inequality), D3-F1/F2/F3/F4/F5 (fence
epochs, resume revalidation, signal binding, status landing,
class bit), D3-P2/P4 + D3-N2 (blob completeness, trusted time,
bit default), D3-L1/L2 + D3-G1/G2/G3 (presentation ordering,
starvation declaration, read freshness, lock order), D3-LANE,
D3-M1/M3, D3-K3/K4, D3-N1/N3, D3-I1/I2/I3, D3-J1, D3-P1/P3/P5,
D3-U. Each is a clause-level addition or replacement stated
above; none reopens frozen M4/M7 semantics — several consist
precisely in retracting round-2 claims that exceed what the
frozen code (§0) can discharge. When these land, a fourth pass
should be able to confine itself to verification rather than
falsification.
