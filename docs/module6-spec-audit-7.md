# Module 6 Invariant Specification — Seventh Adversarial Audit (Round-6 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 6
(working tree, "revision round 6 applied"), against
`docs/module6-spec-audit-6.md` (R6-1..R6-9 — the corrections just
applied in round 6), `docs/module6-spec-audit-5.md` (R5-*),
`docs/module6-spec-audit-4.md` (R4-*), `docs/module6-spec-audit-3.md`
(D3-*), `docs/module6-spec-audit-2.md` (C-*),
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R6 correction treated as a claim to verify against
the round-6 text — landed clause quoted, missing / partial /
weaker-than-required flagged ("asserted outcome instead of normative
predicate" is the recurring failure shape checked), with propagation
into companion clauses checked (incarnation into minimal
tuple/restore/blob, strong-class into provenance derivation, quiesce
marker into I1.4's predicate list, watermark equality into I2.5
degradation, §11/§12 rows); (2) **only** the round-6 additions and
their compositions falsified with fresh concrete interleavings. The
settled core (I6.1 provability, dedupe precedence, downgrade
atomicity, lane truth, no-record-free UA) is not re-litigated and
again survives untouched. Verdicts: **holds** /
**holds-with-missing-condition** / **fails**. Corrections labelled
R7-* give exact clause-level text required.

Audit-6's prediction — *a seventh pass should finally be confined to
verification if round 6 lands* — is tested honestly in §1: **round 6
landed faithfully in its home clauses** (no correction is wholly
missing; §12 does not overclaim), but the prediction **fails in
strict form**: §3 finds the R6-3 gate sentence internally
contradictory as landed (a defect inherited from audit-6's own
prescription, plus two stale companion sentences round 6 left
standing), and a tail of missing-condition gaps in the *definitions*
the new predicates rest on (seq space, RYW seq source, allocator
restore detection, universal strong-class evidence). The residue is
smaller than round 6's and contains no redesign — but it is not
verification-only, and one item (R6-3) is design-blocking because a
normative contradiction cannot be resolved by implementer choice.

## 0. Frozen-code verification (round-6-relevant facts re-checked)

- Abort signal vs frozen vocabulary: `TransportOutcome`
  (delivery/mod.rs:237-270) has **no abort variant**;
  `Retryable { code: &'static str, .. }` (:247-250) can carry a
  declared distinct code string. A distinct *wire* code consumed
  inside the host closure and converted to `Retryable` only on
  bound exhaustion (spec I9.2(b)/I1.4) therefore requires **no
  frozen change** — verified; see R6-6 in §3.
- Completions land unfenced except certainty-contradiction
  (`attempt_inner` :1149-1179; token-equality fencing :1145-1148;
  non-completions fenced :1182-1191). Lease *expiry* alone stales
  nothing at recording time.
- Claim edges: `claim_next` scan loop terminalizes expired
  exhausted siblings other than the target (:617-640) and
  terminalizes the selected exhausted candidate without
  incrementing, then `continue`s (:660-670); `claim_specific`
  terminalizes without incrementing (:796-807) but only after the
  retained-`Uncertain` exclusion (:783-787), so an exhausted
  candidate it terminalizes can be *started* (with a valid
  idempotency declaration), not only unstarted. Increment precedes
  transport (:672, :808).
- Started marker precedes the single `FnOnce` call and sets
  certainty `Uncertain` (:1120-1135). A UA landing on the final
  claimed attempt therefore leaves a started/`Uncertain` record:
  `reconcile_started` preconditions (certainty `Uncertain`
  :952-954, `attempted_generation == attempt_count` :977-979,
  `observed_at >= uncertain_since` :980-984, `DownstreamStatus`
  for `NotApplied` :921-925) remain satisfiable with **no further
  claim** — the R6-8 zero-remaining endgame is frozen-legal as
  claimed.
- `record_completion` (:1269-1320) checks only completed /
  `CertainNotApplied` / scope (:1289-1303): it has **no
  started/`Uncertain` precondition** and accepts a
  BudgetExhausted-terminal record. `reconcile_started`
  (:926-1018) likewise has no terminal exclusion and clears
  `terminal` on landing (:993, :1008). Spec sentences conditioning
  `record_completion` on started/`Uncertain` are therefore
  narrower than frozen law (R6-5, §3).
- `resume_after_user_action` (:1323-1345) is a purely local clear;
  `ExternalOutcome` (:352-357) has no UA variant. Both unchanged
  this round.

## 1. R6 landing verification (job 1)

Surface landing is **faithful**: every R6 correction appears in its
home clause at near-verbatim audit-6 prescription strength, with two
propagation misses (R6-3 companions, R6-6 into I2.5) and the
definition gaps of §3. No asserted-outcome weakening of the kind
audit-2/4 suffered; the weaknesses are (a) stale sentences round 6
did not touch that now contradict landed text, (b) cross-references
asserted in the home clause but not actually present in the cited
clause (I9.2(c)→I9.1, I1.4→I2.5), and (c) predicates whose *terms*
(seq, boundary epoch, successor, "consecutive") are used before
they are defined.

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R6-1 incarnation / drain exemption | landed | I3.2: "presentation records carry the incarnation of the canonical record they were minted against, and presentation re-derivation/reclassification predicate on that incarnation (R6-1)" (:475-477); I6.2(b): "The exemption is narrow: only the increment-as-fence claim is waived — the (incarnation, state, fence, fingerprint) conditional and the state predicate remain mandatory for drain-apply transactions on such endpoints, so a no-sink-check endpoint's drain-apply still cannot blind-write over a concurrently UA-suspended record (R6-1)" (:840-845); minimal tuple incl. incarnation (:1826); restore set incl. "the incarnation allocator state" (:1497) | Allocator restore detection (§3 R7-1); incarnation absent from I8.4(b) blob field list (compensations exist — R7-9) |
| R6-2 ART incident flag | landed | I1.5: "The incident signal flips a declared in-domain ART-enabled flag for the class; every ART capture transaction conditionally reads that flag in its transaction (held to commit — the R5-3 quiesce predicate form). Captures committing before the flag flip are the declared race-window residual; captures after it are non-conforming. The same flag predicate governs executor/sink-version suspension (R6-2)" (:189-195) | Flip trigger for version/stuck-executor suspension and I1.4 enumeration missing — R7-2 |
| R6-3 quiesce / gate / unavailable | partial — **fails** | I1.4 predicate list incl. "the quiesce marker range for the draining class/generation" (:73-74); I9.2(c): "must conditionally transition on the quiesce marker itself: a predicate/key-range lock on the marker … held to commit; a capture racing the quiesce transaction aborts and reclassifies (head epoch + fence value alone are quiesce-invariant and do not satisfy this clause…)" (:1592-1598); "Abort gate (defined): 'disposition' for the gate means a terminalization commit; drain-apply (Applied) commits do not bar abort" (:1600-1604); compelled abort (:1607-1609); abort-cycle bound + "must not re-attempt rotation … while the declaration stands" (:1613-1616); current-gen surfacing (:1616-1620) | Gate paragraph self-contradictory; stale generic sentences at I1.5 (:215-216) and I9.2(c) fence shape (:1584-1585); counter durability/reset undefined; I9.1 unavailable text asserted, absent; answer shape undefined — R7-3 |
| R6-4 trusted time | landed | I8.4: "Enrollment bootstrap (R6-4): enrollment pinning is a host configuration act authenticated out-of-band (or via a pre-existing trust root), completed before any announcement is accepted as anchoring; announcements received before pinning completes anchor nothing, and endpoint metadata is trusted only as retrieved over the pinned channel after pinning" (:1349-1355); "Receipt anchors are recorded durably (append-only under the declared host trust assumption) at receipt time; a receipt value reconstructed after the fact anchors nothing" (:1355-1358); "Host restore: … domain-reinitialization event — maxima and anchors are restored atomically together or the host store is re-enrolled fail-closed (stored evidence is no-evidence until maxima are re-established over the pinned channel); the I9.1 restore discipline extends to host trust state" (:1358-1364) | Stranding liveness undeclared; skew declarer ambiguous — R7-4 |
| R6-5 fetch-before-completion | landed, propagation partial | I10.3(d): token-terms asymmetry "lease expiry during fetch stales a fetch-failure non-completion only via reclaim/token change, while a fetch-success completion still lands unfenced" (:1916-1919); "Fetch-loop endgame (R6-5): fetch-failure cycles are claim-consuming cycles: either fetch retry is closure-internal within the R5-6 lease/within-attempt bounds, or returned Progress/Retryable cycles are counted in a budget guard (reserved attempts or the I9.1-pattern guard) and the endgame is declared — after local BudgetExhausted terminalization, fetch-gated completion proceeds only via record_completion/reconcile on a started/Uncertain record. The availability inequality binds servability to every presenter in the enumerated universe entitled to duplicate-complete (or, if presenter ≡ scope principal is required … the declaration says so and other presenters' permanent-Uncertain residual is named)" (:1920-1932) | Availability inequality still predicated on "the tombstone's principal" (:1940-1945); joint guard accounting; `record_completion` started condition misstated — R7-5 |
| R6-6 watermark / abort retry | landed, propagation partial | I1.4: "a freshness proof for a definitive answer requires that the read's boundary epoch … equals the primary boundary epoch at issuance, with watermark_seq ≥ read_seq obtained after the read and at issuance, age ≤ declared bound — or, stronger and simpler, watermark_seq == read_seq at issuance. The ≥ inequality alone does not satisfy this clause" (:124-131); "Read-your-writes is implied: read_seq ≥ the presenter's last committed write seq in the domain, failing which only non-definitive answers issue" (:134-136); "I2.5 answers degrade to non-definitive when the proof is unobtainable (primary unreachable), with the I6.1 budget/dead-evidence endgame cross-referenced there" (:140-143); sizing inequality (:149-151); I9.2(b): "distinct wire error code within the Retryable/Unknown class … consumed inside the host closure and converted to a frozen outcome only when the within-attempt bound is exhausted; loop resends are byte-stable with the correlation token outside the fingerprint (I8.4(a))" (:1556-1562) | `seq` space and boundary bump set undefined; RYW seq source unassigned; I2.5 itself carries no degradation sentence; inequality pacing mechanism missing — R7-6 |
| R6-7 provenance | landed | I10.3(d): "'successor record' means a record other than the expiring minimal tombstone, in the same incarnation, existing at the expiry moment and retained beyond it; presentation records (coupled lifetime) are never successors. The chain-break sentence carries this definition (R6-7)" (:1843-1848); "Provenance for (i)–(iii) terminals additionally records executor/sink identity+version and guarantee-class declaration version at creation; a change in either suspends definitive eligibility (flags mint plain) until re-declared" (:1863-1867); "Downgrade transactions predicate on (incarnation, state=finished, provenance value read), held to commit" (:1869-1871); I9.2(c) eligibility "(ii) won the (incarnation, state, fence, fingerprint) conditional" (:1632-1633) | (i) remains declaration for the universal half; precedence sentence still counts presentations; expiry-moment serialization unstated — R7-7 |
| R6-8 future-gen UA budget | landed | I9.1: "The guard also counts the terminalizing claim attempt: a cycle that reaches claim eligibility at attempt_count == max_attempts terminalizes the unstarted record without incrementing — cycle-consuming though not claim-consuming (R6-8). Where remaining budget after first-presentation UA capture is zero, the declared endgame must be the claim-free one (server-side resume + reconcile landing on the started/Uncertain record); a local resume followed by a claim attempt in that configuration is declared to terminalize unstarted and must not be the discovery path" (:1467-1477) | "Unstarted" narrowing vs started-terminalizing edge; sibling scan attribution (benign, §3) — R7-8 minor |
| R6-9 citations | landed | U12 now cites "primary-bound watermark at issuance (D3-G1/R4-17/R5-6/R6-6)" (:2036); §12 list truthful against body text | U13 still future-gen-only (:2037); U6 lacks R6-4 bootstrap/restore; U10 lacks flag; §12 names stay R4-labelled — R7-9 (non-blocking) |

**Propagation summary (brief's checklist):** incarnation →
minimal tuple ✓ (:1826), restore set ✓ (:1497), blob ✗
(I8.4(b) field list :1269-1292 has no incarnation; compensations
analysed in R7-9). Strong-class → provenance derivation ✓
(:1860-1869) with the universal-evidence caveat of R7-7. Quiesce
marker → I1.4 predicate list ✓ (:73-74). Watermark equality →
I2.5 degradation ✗ partial: I1.4 asserts the degradation
(:140-143) but I2.5's own text (:338-360) still states the query
axis unconditionally with no degradation sentence. §11/§12:
U12 ✓; U13/U6/U10 stale citations (R7-9); §12 no overclaim.

## 2. Verdict summary (round-6 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b)+I3.2 incarnation / drain exemption | holds-with-missing-condition | Core landed; allocator-across-restore is a void-clause, not a detection predicate — R7-1 |
| I1.5 ART incident flag | holds-with-missing-condition | Capture predicate landed; flip trigger for version/stuck suspension + I1.4 enumeration missing — R7-2 |
| I9.2(c)+I1.5 quiesce / gate / unavailable | **fails** | Gate paragraph contradicts itself; two stale companions re-impose the deadlocked reading; counter durability/reset and unavailable answer shape undefined — R7-3 |
| I8.4 trusted-time bootstrap / restore | holds-with-missing-condition | Bootstrap terminates the regress acceptably; stranding liveness + skew declarer open — R7-4 |
| I10.3(d) fetch-before-completion | holds-with-missing-condition | Gating + token terms sound; availability inequality still tombstone-principal; guard pool + `record_completion` precondition misstated — R7-5 |
| I1.4 watermark / abort loop | holds-with-missing-condition | Epoch-equality main form holds; `seq` undefined, bump set unclosed, RYW source unassigned, pacing mechanism absent; abort code frozen-compatible ✓ — R7-6 |
| I10.3(d) provenance successor / evidence | holds-with-missing-condition | Successor/downgrade/4-tuple landed; (i) universal half still declarative; precedence sentence stale — R7-7 |
| I9.1 terminalizing cycle / zero-remaining | holds | Frozen-verified endgame (§0); "unstarted" narrowing + sibling scan are benign enumeration imprecisions — R7-8 minor |
| I8.4(b) blob / §11 / §12 | holds | U12 cured; U13/U6/U10 citation touch-ups + blob incarnation note — R7-9 (non-blocking) |

## 3. Falsification of the round-6 additions (job 2)

### R7-1. Incarnation allocator across restore; signal comparison form — holds-with-missing-condition

Landing verified (§1). Two compositions checked:

1. **Signal-only comparison form holds.** The (incarnation, state,
   fence, fingerprint) conditional reads "presented fingerprint =
   stored fingerprint for signal-only presentations" (:832-834).
   This is stored-vs-stored self-equality in whatever form the
   canonical row stores, and there is no cross-form compare to get
   wrong: signal presentations carry no bytes, presentation
   records' digest-only form is a *different* record never compared
   here, and the transitions signal presentations drive
   (resume/abandon on `Accepted`) operate on records that are never
   downgraded (I10.2: `Accepted` never purged; downgrade is
   finished-only), so the full stored fingerprint is present.
   Algorithm agility (D3-J1) governs stored-vs-*presented-bytes*
   comparisons, not this one. The real binder for signal txs
   remains fence+nonce+principal (I6.2(d)). No correction.
2. **Allocator across restore is a disclaimer, not a predicate
   (missing condition).** Landed: incarnation is a "never-reused
   allocator output (monotone or random); reused values across
   rebirth or restore void this clause" (:829-831), and I9.1
   requires the whole domain including "the incarnation allocator
   state" restored atomically (:1494-1504). Interleaving: restore
   point T0 (allocator 10); post-T0, scoped id X expires/rebirths
   at incarnation 11, clients observe it, a stale executor holds
   messages bound to (X, 11); domain restored to T0 (allocator
   rolled back to 10 — required by the atomic-restore sentence);
   X re-expires/rebirths and the allocator issues 11 **again**.
   The stale (X, 11) messages now satisfy every predicate in the
   new incarnation — the exact fence bypass incarnation exists to
   exclude. "Reused values void this clause" does not prevent,
   detect, or even oblige reporting this: a deployment cannot
   reconstruct from restored state alone which values the discarded
   timeline issued. Atomic restore makes monotone rollback *more*
   likely, not less. (Random allocators shrink but do not close
   this; the clause allows monotone.)

**Correction R7-1.** Amend I6.2(b)/I9.1: *"Restore must not roll the
incarnation allocator back to a previously issued range: a restored
domain re-seeds its incarnation epoch (fresh epoch salt/random
namespacing, or advance beyond the maximum value declared observed
by clients pre-restore) before any rebirth issues incarnations;
'void this clause' is not a conformance predicate and no deployment
may rely on it. The restore declaration states the re-seeding
mechanism."*

Drain-apply sink-check absence, for completeness: drain-applied
records are `Applied` (absorbing, I2.2); no later capability
primitive exists for them to mint or lose definitive eligibility,
and duplicate return is stored-outcome verbatim. The narrowed
exemption (:840-845) correctly leaves the tx-level conditional
mandatory. **Holds** on that sub-item.

### R7-2. ART-enabled flag: flip triggers and enumeration — holds-with-missing-condition

Landing verified (§1): incident stop is now a capture-tx predicate,
the recurring asserted-outcome shape cured for the incident path.
Two compositions remain:

1. **Version/stuck-executor suspension has no flip trigger.**
   "The same flag predicate governs executor/sink-version
   suspension" (:194-195) and I10.2's stuck-executor accumulation
   "stops new ART issuance" (:1750-1752) say the flag *governs* /
   issuance *stops*, but unlike the incident path neither states
   the in-domain act that flips it, nor when. An executor/sink
   version change is a deployment act outside the domain: if the
   new version serves traffic before any flag flip commits,
   captures proceed under the old closed check list against the
   new executor — non-conforming captures manufactured after the
   change, each a potential uncorrectable `CertainApplied`,
   without even the incident race-window sentence applying (it is
   scoped to "captures committing before the flag flip" for the
   incident signal, :192-194).
2. **Enumeration gap.** I1.4's predicate list (:68-75) and global
   lock-order enumeration (:103-107) name marker, fence, head,
   canonical, entity, causal, presentation rows — not the
   ART-enabled flag row or the marker row. Two predicates a capture
   tx must hold to commit are absent from the lock-order
   declaration the clause mandates, inviting either omission or
   implementer-chosen order (deadlock surface the clause exists to
   close).

**Correction R7-2.** Amend I1.5/I1.4: *"An executor/sink version
change, and the I10.2 stuck-executor stop, suspend ART by flipping
the same in-domain ART-enabled flag in a domain transaction before
or atomically with the change serving traffic; captures committing
before that flip are the declared race-window residual (as for the
incident signal), captures after it are non-conforming. The
ART-enabled flag and the quiesce marker are added to I1.4's
enumerated predicates and global lock-order declaration."*

### R7-3. Quiesce gate contradiction, stale companions, abort counter, unavailable shape — fails

Landing verified (§1) for the marker predicate itself: the phantom
refill is closed (key-range lock on the marker *range*, hence on
its current absence, held to commit; head predicate independently
bars post-advance captures; marker deletion on completion coincides
with head advancement in the same tx discipline, and on abort a
racing capture aborts/reclassifies then proceeds — all safe).
The failure is in what round 6 built on top of that predicate:

1. **The gate paragraph contradicts itself — deadlock relocated,
   not removed.** Landed: "Abort (lifting the fence) is lawful
   until the first terminalization commits; thereafter the only
   lawful exits are drain completion or abort-with-standing-
   drain-applies, and the declared maximum fence-held duration, on
   expiry without drain completion, compels abort (not continued
   waiting)" (:1604-1609). Interleaving: ART op A stuck; non-ART
   ops terminalize lawfully within their bound (:1627-1628 commits
   the first terminalization); A still stuck when the maximum
   fence-held duration expires. Sentence 1: abort barred (first
   terminalization committed). Sentence 3: expiry *compels* abort.
   Sentence 2 lists abort-with-standing-drain-applies as lawful
   *thereafter*. Three readings, two of them deadlocks (A: obey
   sentence 1 + never-terminalize-ART → no lawful exit; B: obey
   sentence 3 → violates sentence 1), one lawful-but-contrary-to-
   sentence-1. This is audit-6 R6-3(2)'s Implementer-A deadlock
   verbatim, now inside the corrective paragraph itself (the audit-6
   prescription carried the same tension; faithful landing inherits
   it). A spec paragraph that simultaneously compels and forbids
   the only exit is a **fails**, not a wording nit.
2. **Stale companions re-impose the broad reading round 6
   abolished.** I1.5 still says abort is "(head unchanged; fence
   lifted only if no disposition has committed)" (:215-216) and the
   fence-shape text still says "aborting the rotation (lifting the
   fence) is lawful only if no disposition has committed"
   (:1584-1585) — generic "disposition", undefined at those sites,
   naturally read as drain-apply-inclusive (the reading the
   defined gate exists to kill). An implementer following I1.5 for
   ART endpoints (its home clause) deadlocks exactly as in (1)
   whenever any drain-apply commits before an ART timeout. R6-3's
   propagation into its two companion sites did not land.
3. **Abort-cycle counter: durability and reset undefined.**
   "After a declared bound of consecutive abort cycles … it must
   declare rotation unavailable" (:1613-1616). Nothing requires
   the count to be durable domain state incremented atomically in
   the abort transaction. A counter in memory (or in the marker,
   if marker deletion on abort destroys it — marker lifecycle on
   abort is unstated) resets on crash: crash → fence recovery
   aborts or resumes → cycled forever, each cycle conforming, the
   bound never reached while "consecutive" is also undefined:
   does one drain-apply of progress between aborts reset
   "consecutive"? If yes, continuous aborts interleaved with
   single drain-applies never trigger the declaration (rotation
   starvation, every cycle lawful). If only ART-timeout aborts
   count, operator/crash aborts cycle unboundedly; if all count,
   say so.
4. **Unavailable surfacing: shape asserted, I9.1 text absent.**
   The declaration is "surfaced in … answers to current-generation
   (== head) presentations, and carries its metadata version"
   (:1617-1620), and "I9.1's endgames state their disposition when
   rotation is unavailable (both alternatives)" (:1620-1622) —
   but I9.1 (:1421-1511) contains no unavailable case at all
   (verified by search: no occurrence), and no answer shape is
   defined anywhere: which field of which answer (capture response?
   status answer? blob?) carries (unavailable-for-generation,
   metadata version), whether it is state-changing (it must not
   be, for ==head: captures proceed under the unchanged head) or
   advisory, and whether I2.5 status answers for already-pending
   ==head ops carry it. "Presentations" read narrowly excludes
   status pollers — the population I9.1's Retryable-endgame ops
   actually poll through. As landed, a conforming endpoint can
   surface the declaration exclusively in endpoint metadata that
   hosts "must not rely on stale" (:1619-1620) — with no freshness
   obligation mechanism, the audit-6(3) complaint survives for the
   current-gen population in weaker form.

**Correction R7-3.** Amend I9.2(c), I1.5, I9.1, I2.5:
*"The abort gate resolves to exactly one rule: abort is lawful at
any time before drain completion, including after terminalization
commits (terminalizations and drain-applies already committed
stand, absorbing, under the unchanged head) — **or** abort is
barred after the first terminalization and the maximum-duration
expiry then compels declared continued waiting with rotation
declared unavailable for that generation; the spec adopts one of
these and deletes the other sentences. 'Fence lifted only if no
disposition has committed' (I1.5, fence shape) is deleted or
rewritten to the adopted gate definition. Aborted drain-applies
stand under the old head and enter catch-up as ordinary revisions;
remaining pending ops thaw capable under the old head subject to
apply-time revalidation against drain-applied state. The abort
counter is durable domain state incremented atomically in each
abort transaction (all abort causes for the generation count;
reset only on successful head advancement, which ends the
generation); reaching the declared bound flips the unavailable
declaration in the same transaction. The unavailable declaration
is carried as an asserted field of the I8.4(b) blob and of I2.5
status answers, stating (generation, metadata version); for
==head ops it is advisory (capture/apply proceed under the
unchanged head); I9.1 states explicitly that >head Retryable ops
under a standing unavailable declaration take the declared
BudgetExhausted endgame and >head UA-suspended ops take the
abandonment endgame."*

### R7-4. Trusted time: bootstrap holds; stranding and skew declarer — holds-with-missing-condition

1. **Bootstrap regress terminates — holds.** "Authenticated
   out-of-band (or via a pre-existing trust root)" (:1350-1351)
   names the precondition rather than discovering it in the
   metadata it produces; announcements before pinning anchor
   nothing (:1352-1353). This is the standard configuration-act
   termination (compare TLS trust-anchor provisioning): the regress
   stops at a declared host configuration assumption, which the
   clause now honestly locates ("append-only under the declared
   host trust assumption" :1356-1357) instead of chasing one more
   level. No correction.
2. **Fail-closed restore strands receipt-branch evidence —
   liveness residual undeclared.** Restore without atomic
   maxima+anchors → "stored evidence is no-evidence until maxima
   are re-established over the pinned channel" (:1361-1363).
   Re-established maxima are *current* maxima; they cannot
   resurrect a lost pre-revocation receipt anchor. Evidence whose
   only validity branch is host-receipt anchoring is therefore
   stranded **permanently** by the restore, not merely until
   re-enrollment — unless rescued by the independent-TSA branch
   (proof travels in the blob) or server re-issuance under the
   current key via status re-query. The landed text's "until"
   implies recovery the mechanism does not provide for that
   branch, and no clause declares the residual (contrast the
   care taken elsewhere to name dead-evidence).
3. **Skew declarer.** "The host-clock skew bound is a host
   deployment assumption declared with the endpoint declaration"
   (:1334-1336): the server cannot declare a host's clock bound,
   and a host adopting a server-declared (smaller) bound for its
   own acceptance inequality (`receipt_time + skew_bound <
   revocation_effective`) is not covered by "undiscovered skew
   exceedance is a named residual" (:1337-1338) — the exceedance
   is then *manufactured by the declaration*, not undiscovered.
   Acceptance must use the consuming host's own bound.

**Correction R7-4.** Amend I8.4: *"The skew bound used in the
acceptance inequality is the consuming host's declared assumption
for its own clock; endpoint metadata may recommend a bound but
does not discharge the host's declaration, and a host whose true
skew exceeds its declared bound is outside this clause (named
residual). After a fail-closed re-enrollment, receipt-branch
stored evidence whose anchors were lost is permanently
no-evidence; rescue is only via the trusted-timestamp branch or
server re-issuance under the current key — this stranding is the
declared liveness residual of host restore."*

### R7-5. Fetch-before-completion: inequality principal, guard pool, `record_completion` precondition — holds-with-missing-condition

Landing verified (§1). Compositions:

1. **Fetch-after-reclaim benign — holds.** Closure-internal fetch
   completing after reclaim lands unfenced (frozen :1149-1179,
   §0) — but the fetched canonical state and the `Applied`
   outcome are genuine, absorbing, and idempotent for the same
   scoped id; the superseded claim was for the same record under
   the same presenter principal, and I8.4(a) host atomicity
   governs presentation vs eviction/reclaim. A fetch satisfied by
   a snapshot ≥ revision may include later mutations, but
   completion marks the record completed; projection ordering is
   the catch-up applicator's checkpoint discipline (contract §10),
   not the completion path's. No false certainty is constructible.
2. **Availability inequality not amended (propagation miss).**
   The R6-5 sentence binds servability "to every presenter …
   entitled to duplicate-complete" (:1928-1930), then the
   inequality paragraph still obliges serving only "to the
   tombstone's principal" (:1942-1943). Under a declaration
   entitling presenter ≠ tombstone principal, an endpoint
   conforming to the inequality sentence permanently starves that
   presenter's fetch — the exact audit-6 R6-5(2) interleaving,
   now between two adjacent sentences with no precedence rule.
3. **Two guards, one pool.** Fetch cycles may be counted in "the
   I9.1-pattern guard" (:1923-1924) — a *pattern*, not I9.1's guard
   itself. Fetch-loop records (minimal-`Applied` duplicates) and
   future-gen UA records are largely disjoint populations, but
   both guards draw on the single frozen `attempt_count` pool of
   their record, and a record population transition (suspended op
   applied, then duplicate-completed via reduced evidence on the
   same client record) can draw on both. Neither guard sentence
   states the shared-pool accounting; two guards each sized
   "≤ remaining budget" independently can jointly overspend,
   terminalizing the record both meant to rescue.
4. **`record_completion` precondition misstated (frozen, §0).**
   "Fetch-gated completion proceeds only via
   record_completion/reconcile on a started/Uncertain record"
   (:1925-1927) reads as a frozen precondition for both paths.
   `record_completion` has none (:1289-1303): it accepts a
   never-started BudgetExhausted record (certainty not
   `CertainNotApplied`), which is precisely the async-ack fetch
   path (I8.4(a)(ii)) where completion evidence arrives without a
   started attempt. The started/`Uncertain` condition belongs to
   reconcile only.

**Correction R7-5.** Amend I10.3(d): *"The availability inequality
obliges servability to every presenter entitled to
duplicate-complete (or the presenter ≡ scope principal
declaration and its named residual, per the fetch-loop sentence);
'to the tombstone's principal' is deleted. Fetch-guard and I9.1
guard cycles draw on the single remaining frozen attempt pool of
the record and are jointly accounted in the declaration. After
BudgetExhausted terminalization, fetch-gated completion proceeds
via record_completion (no started precondition in frozen law;
certainty must not be CertainNotApplied) or via reconcile on a
started/Uncertain record at the current attempt generation."*

### R7-6. Watermark seq space, boundary set, RYW source, pacing; abort code — holds-with-missing-condition

Landing verified (§1), including the honest propagation into
I9.2(b). The epoch-equality main form genuinely excludes audit-6's
attack (purge+rebirth in (read_seq, watermark_seq] bumps the epoch,
equality fails). The abort wire code is frozen-compatible (§0:
consumed in-closure, `Retryable{code}` on exhaustion — no frozen
type change required, and the spec correctly never asks for one).
Four definition gaps in the new predicate's own terms:

1. **`seq` is undefined, and one reading of it is unsafe.**
   `watermark_seq`, `read_seq`, "boundary epoch at read_seq"
   (:125-130) appear nowhere else defined. If `seq` is the global
   *revision* (I5.1), the "stronger and simpler" alternative
   `watermark_seq == read_seq` is **unsound**: purges, downgrades,
   captures, presentations and rotations need not advance the
   revision counter (revisions assign on accepted mutations;
   purge/rebirth of a tombstone is not a mutation revision), so
   equality passes across exactly the boundary crossings the
   clause exists to exclude. If `seq` is a domain commit sequence
   advancing on every domain commit, it works — but the spec never
   says so, and the two seq spaces (revision vs commit) are
   conflated throughout the clause.
2. **Boundary bump set unclosed.** "(purge/rebirth/rotation/
   downgrade epoch…)" names four kinds without stating the set is
   closed or that unlisted events cannot affect a definitive
   basis. Checked candidates: presentation insertion (creates the
   definitive basis for mismatched presenters; a pre-insertion
   read answered post-insertion with canonical status is safe —
   host digest-compare discards — but the spec should say whether
   insertion bumps), capability transitions (UA-suspension/
   resume change an `Accepted` basis; epoch equality is scoped to
   *definitive* answers, and absorbing `Applied`/`Terminal`
   bases cannot be un-made by non-boundary events — this
   absorbency argument is the clause's real justification and is
   nowhere stated), declaration-version/executor changes (affect
   future derivation, not existing flags). Implementers must
   either guess the bump set or bump conservatively on everything;
   the spec must pick and state the absorbency reason.
3. **Read-your-writes seq source unassigned.**
   "read_seq ≥ the presenter's last committed write seq in the
   domain" (:134-136): the *issuer* is a server replica, the
   *presenter* is a client host. Interleaving: principal P writes
   via device A (commit seq 105); device B (same principal, local
   last-write 90) queries a replica read at seq 100 presenting its
   own 90 — RYW passes (100 ≥ 90), epoch equality passes (A's
   write is a non-boundary revision event), and B receives a
   definitive classification against pre-A state. Presenter-
   asserted per-device seq is insufficient; principal-level
   last-write must be derived by the issuer (primary lookup for
   the authenticated principal — I2.5 already requires scope-
   principal authentication or an explicit declaration) or the
   RYW check degenerates to the primary round-trip the clause
   elsewhere tries to make optional. The spec assigns neither the
   derivation nor the carriage (in-fingerprint? outside?).
4. **Sizing inequality has no mechanism.** "disposition_duration
   ≤ within-attempt bound × claim lease" (:149-151): the product
   is dimensionally time only if each loop iteration *waits* a
   lease; no pacing/backoff/blocking between closure resends is
   stated, so a bound of N iterations can elapse in milliseconds
   of spinning against a disposition lasting longer than
   N × lease on paper. Duty assignment is otherwise clean
   (endpoint declares bound+load in U12, host sizes frozen budgets,
   :111-113) — the missing piece is what one iteration waits for.
   (For fetch-retry closure loops, R6-5's "within the R5-6
   lease/within-attempt bounds" imports the same unstated pacing.)

Minor propagation: I2.5 carries no degradation sentence (§1) —
the obligation lives only in I1.4's assertion about I2.5.

**Correction R7-6.** Amend I1.4/I2.5: *"Define watermark_seq /
read_seq as the serialization domain's commit sequence,
advancing on every domain commit (acceptance, capture, terminal,
presentation, downgrade, purge, rotation, flag transitions),
distinct from entity revisions; absent that definition the
watermark_seq == read_seq alternative is deleted. The boundary
epoch bumps exactly on purge/minimal-expiry, rebirth, rotation
(head advancement), and downgrade commits (presentation insertion
does/does not bump — declare; the epoch-equality form is sound
for definitive answers because Applied/Terminal bases are
absorbing within an incarnation and only boundary events break
that absorbency). The presenter's last committed write seq is
derived by the issuer from the primary for the authenticated
scope principal (presenter-carried values are advisory only);
absent principal authentication only non-definitive answers
issue. The sizing inequality is stated with its pacing term:
bound × declared per-resend wait ≥ disposition duration, with
the lease relationship (loop may/may not exceed claim lease, and
the reclaim consequence) declared. I2.5 states the degradation:
when the freshness proof is unobtainable, status answers are
non-definitive (Progress/Unknown class), cross-referencing the
I6.1 endgame."*

### R7-7. Provenance: universal (i), precedence sentence, expiry serialization — holds-with-missing-condition

Landing verified (§1). Sub-items:

1. **Downgrade predicate vs concurrent terminal creation —
   holds.** Downgrade predicates on (incarnation,
   state=finished, provenance read) held to commit (:1869-1871).
   A concurrent terminal creation either commits first (downgrade
   reads finished + final provenance — flags are immutable
   post-creation, computed once :1849-1851) or loses the predicate
   (downgrade read pre-finish state → abort/reclassify). Absorbing
   terminals make the race safe in both orders; provenance append-
   only-ness is the load-bearing fact and it is stated. No
   correction.
2. **Successor temporal edge — holds, given serialization.**
   Expiry racing a creation tx is totally ordered by the I1.4
   domain: creation committing first exists at the purge tx and
   is flag-derived from a live basis (I3.2's predicate lock on
   (canonical identity, tier) independently bars a presentation
   committing after the tier change); creation after aborts and
   reclassifies plain. "Retained beyond it" is checkable at the
   purge tx (renewed/extended tombstone). Multi-replica wall-clock
   skew in expiry decisions is outside the claim unless the
   replicas share the domain (I1.4/U12) — and within a shared
   domain the expiry *moment* is the purge commit, not a replica
   clock. The spec should say this once (it currently relies on
   the reader composing I1.4+U12), because "expiry moment" reads
   as wall-clock time.
3. **(i) universal half is still declaration, not creation-time
   evidence (missing condition).** Provenance records the
   creating transaction's executor/sink identity+version
   (:1864-1866) — evidence of *which* executor created this
   terminal, not of (i)'s universal claim ("all executors
   inside the I6.2(b) domain", I9.2(c) :1630-1631). Rolling
   deployment: new in-domain executor mints an apply-revalidation
   terminal recording its own (eligible) identity, while an old
   outside-domain worker still holds a capable dispatch for the
   same record and applies at its sink after the terminal —
   false definitive from a provenance-conforming mint. The landed
   gloss "so (i) is creation-time evidence, not a bare declaration"
   (:1868-1869) overclaims: suspension still triggers on
   operator-declared change, with no in-domain predicate binding
   the creating tx to fleet state (the R6-2 flag pattern, unapplied
   here).
4. **Precedence sentence still counts presentations.**
   "without a successor record means no canonical/minimal/
   presentation record exists at the expiry moment" (:1835-1837)
   retains the pre-R6-7 counting the successor definition
   (:1843-1847) abolished for presentations. The two sentences
   disagree on the presentation-only case; precedence resolves it
   legally ("creation rule governs") but the operational sentence
   implementers copy is the stale one — audit-6's exact complaint,
   one sentence higher.

**Correction R7-7.** Amend I10.3(d)/I9.2(c): *"Eligible minting
((i)–(iii)) additionally requires the creating transaction to
conditionally read the in-domain guarantee-class/eligibility flag
for the class (the R6-2 flag pattern): an executor-fleet or
declaration change flips that flag before the new fleet state
serves minting transactions, and the mixed-fleet window is the
declared race residual; provenance recording alone does not
discharge (i). The precedence sentence is rewritten to the
successor definition (presentation records are never successors).
'Expiry moment' means the purge transaction's commit point in the
serialization domain; a successor is a record that transaction
does not purge (e.g. a renewed tombstone in the same incarnation)
— in deployments where no successor can exist, the chain always
breaks at expiry and this is stated."*

### R7-8. Budget guard: terminalizing enumeration and sibling scan — holds (minor enumeration imprecision)

Landing verified against frozen code (§0), including the
zero-remaining endgame: UA captured on the final claim leaves a
started/`Uncertain` record (marker :1120-1124 precedes transport;
UA landing does not clear certainty), so server-side resume +
reconcile re-mint at `attempt_count == max_attempts` (no claim
increment) lands — the landed preconditions (:1471-1483) are
exactly the frozen ones. Two candidate attacks checked and found
**benign**:

- **Started-terminalizing edge.** Landed text says the counted
  cycle "terminalizes the unstarted record" (:1469-1470). Frozen
  `claim_specific` can terminalize a *started* exhausted record
  (valid idempotency path, :796-807), and `claim_next`'s candidate
  loop likewise (:660-670, filtered at :651-654). The general
  sentence ("counts every discovery cycle that reaches a claim
  attempt, including the terminalizing attempt") already counts
  these cycles; only the illustrative noun is wrong. Consequence
  nil for started records (reconcile/`record_completion` still
  land, terminal cleared, §0).
- **Sibling scan-loop terminalization.** One record's `claim_next`
  terminalizes exhausted siblings (:617-640) that never reach
  their own guard-counted cycle. Checked against landings:
  started siblings remain reconcile/`record_completion`-landable
  (attempt_count unchanged, terminal cleared on landing);
  unstarted exhausted siblings are dead-evidence regardless of
  *which* claim call terminalizes them (they could never start —
  that is what exhausted means). Timing side effect exists, outcome
  equivalence holds. No correction required beyond the noun.

Non-blocking touch-up (folded into R7-9): replace "the unstarted
record" with "the exhausted record (started or unstarted, per the
frozen claim filters)".

### R7-9. Blob / §11 / §12 completeness — holds (non-blocking touch-ups)

Verification: I8.4(b) blob enumeration (:1269-1292) unchanged and
complete for round-6 fields (R6-6 abort code is wire-level, not a
blob field, correctly; R6-3's unavailable declaration is the one
new field candidate — see R7-3 correction); U12 row cured
(:2036); §12 (:2044-2072) lists all round-6 themes (incarnation,
ART, rotation, trusted time, minimal tombstone/provenance, I1.4
global invariant) under their R4-era labels without overclaiming
any absent text — **holds**. Residual citation staleness, none
creating a conforming-but-unsafe reading on its own:

- U13 (:2037) still says unavailable is "surfaced in future-gen
  answers" only (current-gen surfacing landed in body :1617-1620),
  and cites "fence-shape abort gate" without its (to-be-resolved)
  definition.
- U6 (:2030) cites R5-4 independence but not R6-4 bootstrap /
  receipt durability / host restore.
- U10 (:2034) cites the incident disposition but not the R6-2 flag.
- §12 names carry R4 labels (fetch-before-completion and the R6
  predicates ride namelessly). Acceptable per audit-6's R6-9
  judgement; naming R6/R7 items would make §12 self-auditing.
- **Blob incarnation (propagation check).** The blob field list
  has no incarnation. Cross-incarnation replay of a genuine old
  definitive `Terminal` blob after rebirth+reapply would be a
  false `CertainNotApplied` — but the paths composing against it
  all require freshness the host already owes: single-use token
  consumption + no-live-entry discard (I8.4(a) :1220-1236),
  reconcile re-mint at current attempt generation (I8.4(c)),
  attempt-currency checks (I9.4(ii)), plus A-REBIRTH/I10.1
  preconditions excluding post-expiry presenters from the
  guarantee. Defence-in-depth only; either add the field or state
  the reliance explicitly (R7-3's unavailable-field amendment is
  the natural place to decide).

**Correction R7-9 (touch-up, non-blocking).** *"Update U13 to
current+future-gen surfacing and the adopted gate definition; add
R6-4 bootstrap/restore to U6 and the ART-enabled flag to U10;
name R6/R7 items in §12 or state that R4 labels carry their
amendments; either add incarnation to the I8.4(b) asserted fields
or state explicitly that cross-incarnation evidence rejection
relies on token single-use, re-mint currency, and A-REBIRTH."*

## 4. Final recommendation

**Not stable for implementation design yet — but the remaining set
is sentence-level, and no invariant needs redesign.** The audit-6
prediction is half-vindicated in a now-familiar shape: round 6
landed faithfully (verification passes in every home clause; the
round-4 failure mode — missing corrections under a false §12 — is
gone for the second consecutive round), yet falsification was not
confined to verification, because (as in round 5) two prescriptions
were themselves insufficient as written (the gate paragraph's
compelled-vs-barred abort; the watermark `seq` left undefined) and
round 6 did not update two companion sentences its gate definition
orphaned. The settled core again survives untouched; every core
criterion round 6 targeted — marker-range predicate, epoch
equality, successor form, in-domain ART flag, fetch gating,
enrollment bootstrap — is sound in its main form.

Minimal remaining set, in dependency order:

1. **Determinacy (design-blocking):** R7-3 — adopt one abort-gate
   rule, delete/rewrite the stale I1.5/fence-shape sentences,
   durable abort counter with reset rule, unavailable answer shape
   + actual I9.1 text.
2. **Predicate definitions (design-blocking):** R7-6 — commit-seq
   space, closed boundary bump set + absorbency statement, RYW
   seq derivation, pacing term; I2.5 degradation in I2.5.
3. **Evidence binding:** R7-7 (in-domain eligibility flag read by
   minting txs; precedence-sentence rewrite; expiry-moment =
   purge commit), R7-2 (flag flip triggers; I1.4 enumeration),
   R7-1 (allocator re-seeding across restore).
4. **Lifecycle residuals:** R7-5 (inequality principal, joint
   guard pool, `record_completion` precondition), R7-4 (skew
   declarer; stranding residual).
5. **Touch-ups:** R7-9 (§11/§12 citations, blob incarnation
   decision, R7-8's one-noun enumeration fix).

Each R7 correction is clause-level text stated above; none reopens
frozen M4/M7 semantics — §0's frozen facts (token-equality fencing,
`record_completion`'s missing started precondition, no abort
variant in `TransportOutcome`, scan-loop terminalization) are what
several corrections consist in respecting. If items 1–4 land, an
eighth pass can credibly be confined to verification — with the
caveat, now twice learned, that prescriptions must be checked for
self-consistency before they are folded in, since a faithful
landing of a contradictory prescription is still a contradiction
in the spec.
