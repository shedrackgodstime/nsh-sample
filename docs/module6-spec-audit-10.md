# Module 6 Invariant Specification — Tenth Adversarial Audit (Round-9 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 9
(working tree, "revision round 9 applied"), against
`docs/module6-spec-audit-9.md` (R9-1..R9-4 — the corrections just
applied in round 9), `docs/module6-spec-audit-8.md` (R8-*),
`docs/module6-spec-audit-7.md` (R7-*), `docs/module6-spec-audit-6.md`
(R6-*), `docs/module6-spec-audit-5.md` (R5-*),
`docs/module6-spec-audit-4.md` (R4-*), `docs/module6-spec-audit-3.md`
(D3-*), `docs/module6-spec-audit-2.md` (C-*),
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R9 correction treated as a claim to verify against
the round-9 text — landed clause quoted, missing / partial / weaker
flagged ("asserted outcome instead of normative predicate" is the
recurring failure shape checked), with propagation checked across
the whole spec (high-water discipline into the restore declaration;
eligibility-flag row into I1.4's predicate enumeration and global
lock order; held-to-commit in apply/resume/rotation + derivation
list; fence pair basis into recovery (iii); epoch/seq re-seed
cross-reference in I1.4's exhaustive list; §11/§12); (2) **only**
the round-9 additions and their compositions falsified with fresh
concrete interleavings, prescriptions themselves checked for
self-consistency (audit-9's standing caveat, now five times
learned). The settled core (I6.1 provability, dedupe precedence,
downgrade atomicity, lane truth, no-record-free UA) is not
re-litigated and survives untouched. Verdicts: **holds** /
**holds-with-missing-condition** / **fails**. Corrections labelled
R10-* give exact clause-level text required.

Audit-9's prediction — *a tenth pass confined to verification if
round 9 lands* — is tested honestly in §1: **round 9 landed
verbatim at audit-9 prescription strength in every home clause
(I6.2(b) high-water + epoch/seq, I10.3(d) eligibility, I1.4
enumeration/order/list, I9.2(c) fence pair/counter), and every
propagation site the brief names is present.** The prediction
nonetheless fails in strict form, for the fifth consecutive time in
the now-familiar shape: the landed prescriptions are themselves
outcome-shaped at four joints — a salt whose *generation* is
specified but whose *freshness across successive restores* is not;
a quiesce stated as a state the allocator/domain "is in" with no
predicate on the record-and-release step that races it (and, for
epoch/seq, no named recorder or release point); a fence timestamp
on an unspecified "domain clock" whose comparability across the
crash/recovery it exists to bound is nowhere required; and a
flip-window quantification that is true only of disabling flips.
The residue is five sentence-level corrections plus one clerical
§11/§12 fix, and contains no redesign — but a tenth pass confined
to verification is not what round 9 earned.

## 0. Frozen-code verification (round-9-relevant facts re-checked)

Round 9 introduces **no new claim resting on frozen client
semantics** — its four corrections are server-side (allocator
marks, domain flag rows, fence marker, watermark list). Re-checked
unchanged this pass, for the record:

- Started marker set in a separate transaction before the `FnOnce`
  transport invocation (:1105-1135), certainty `Uncertain` (:1123);
  completion branches unfenced, non-completion token-fenced
  (:1145-1191); `record_completion` checks only completed /
  `CertainNotApplied` / scope (:1289-1303) and sets `completed,
  terminal=None, claim=None, CertainApplied` (:1304-1309).
- `crates/app-model/docs/delivery-invariants.md` CLAIM-2/CLAIM-3
  (fencing, expiry/reclaim) unchanged; no round-9 sentence cites
  them incorrectly. **No frozen-semantics misstatement introduced
  in round 9 found** (§3, R10-6 clerical item is the only
  round-9-adjacent textual defect, and it is in §12, not frozen
  law).

## 1. R9 landing verification (job 1)

Surface landing is **faithful — verbatim at prescription strength
— in every home clause**, and propagation is complete at every
site the brief names. The weaknesses are not landing failures;
they are prescription self-insufficiencies found in §3.

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R9-1 high-water recording + quiesce | landed verbatim in home clause; propagate. to restore declaration by reference | I6.2(b): "(a) the allocator **durably records each issued incarnation value in the outside-restored-state mark before that incarnation is released for use or dispatch** (the allocator is the recorder; clients declare nothing); (b) the restore act **stops issuance** — the allocator is quiesced before the mark is read for re-seeding, and no incarnation is issued between that read and completion of the re-seed; (c) the branch is used only by **monotone allocators** (random allocators rely on the salt branch under their declared collision bound). The incarnation space and collision bound are declared in the endpoint declaration (the re-seeding mechanism in the restore declaration) (R9-1)." (:897-911) | Quiesce is a state predicate with no record-and-release predicate — in-flight issuance escapes both temporal readings — R10-2 (§3) |
| R9-2 eligibility flag (gating + held + I1.4 position) | landed verbatim in I10.3(d) + I1.4; held wording in all four minting home clauses | I10.3(d): "the deployment act that enables a new fleet/declaration state for minting transactions **completes only after the eligibility-flag flip transaction commits** (declared in the deployment procedure, as I1.5 for the ART flag); mints committing before that flip commit are the declared race residual — the window is the flip transaction's duration, and serving minting transactions before the flip commits is non-conforming, not residual. The creating transaction's eligibility-flag read is a conditional predicate **held to commit** (the I1.5 form) (R9-2)" (:2036-2045); I1.4 enumeration: "the guarantee-class/eligibility flag row" (:75); global order: "head, ART-enabled flag, **guarantee-class/eligibility flag**, quiesce marker, dedupe/canonical, entity, causal, presentation, and fence rows" (:107-109) — third position; held: apply "(in-domain eligibility-flag read per I10.3(d), **held to commit**)" (:967), resume "(in-domain eligibility-flag read, **held to commit**)" (:1001-1002), rotation "per I10.3(d), **held to commit**" (:1792), derivation list itself (:2044-2045) | Flip-window quantification is direction-blind (enabling flips) — R10-4 (§3). Flip-order sentence not repeated at I10.3(d); coverage by I1.4's universal declaration duty + I1.5 "Flip transactions acquire rows in the I1.4 global order" (:245) — judged landed in substance (§3 deadlock recheck holds) |
| R9-3 fence pair + pre-commit disposition + clearing counter | landed verbatim in home clause; pair propagated into recovery | I9.2(c): "the marker transaction durably records fence start as a **pair: (commit sequence at marker commit, domain-clock timestamp of marker commit)**. The declared maximum fence-held duration elapses on wall-duration exceedance measured from that timestamp (and on commit-sequence distance if the bound is declared in sequence terms); crash recovery resumes the same marker against the original pair on both measures — idle or crash-before-commit recovery cycles therefore cannot hold the fence past the maximum. A marker transaction crashed before commit started no fence: no marker, no recorded set, captures proceeded lawfully, the abort counter is unchanged, and rotation may re-attempt. A recovery abort is an abort transaction for counter purposes (R9-3)." (:1710-1723); recovery (iii) (:1708-1709) + pair-resumption (:1716-1717); clearing: "that clearing rule must state the abort counter's disposition on clearing (reset, as a second named reset exception to the head-advancement rule, or retained with the re-flip threshold stated) (R9-3)" (:1777-1780) | "Domain clock" comparability/skew across recovery unstated; governing-measure declaration ambiguous — R10-5 (§3) |
| R9-4 epoch/seq re-seed distinctness + I1.4 list | landed verbatim in home clause + I1.4 cross-ref | I6.2(b): "The restore act **re-seeds the boundary epoch and commit sequence with the incarnation epoch** … a **domain-reinitialization act, not a sequence-advancing commit in the discarded timeline and not a member of I1.4's intra-timeline exhaustive commit list**; it establishes a new epoch/sequence namespace whose values are distinct from every discarded-timeline value — namespaced by the re-seed salt, or beyond externally recorded epoch/sequence high-water marks under the same recorded-at-issuance and quiesce discipline as the incarnation mark (R9-1) — **never reset to initial values**; epoch/seq values from the discarded timeline satisfy no freshness predicate in the restored domain (R9-4). The restore declaration states the re-seeding mechanism." (:915-928); I1.4: "a restore re-seed is a domain-reinitialization act outside this list (I6.2(b)/R9-4)" (:134-135) | Salt freshness across successive restores unstated (R10-1); epoch/seq recorder/release-point/domain-quiesce actor unnamed (R10-3) — §3 |

**Propagation checklist (brief job 1), all present:** high-water
discipline into the restore declaration — by the home clause's own
split ("incarnation space and collision bound … in the endpoint
declaration (the re-seeding mechanism in the restore
declaration)", :909-911; "The restore declaration states the
re-seeding mechanism", :927-928) and I9.1's restore set retains
"**the incarnation allocator state**" (:1623) with the external
mark correctly *outside* that set by definition. Eligibility row
in I1.4 enumeration (:75) + lock order third position (:108);
held-to-commit in apply (:967) / resume (:1001-1002) / rotation
(:1792) / derivation list (:2044-2045) — all four, verbatim form.
Fence pair into recovery: rule (iii) completion-before-reopen
(:1708-1709) composed with pair-resumption on both measures
(:1716-1717). Epoch/seq cross-ref in I1.4's exhaustive list
(:134-135). §11/§12: **the one textual defect** — §12 still reads
"R4-era labels carry their **R5–R8** amendments" (:2268), omitting
R9 although R9 labels are folded in at :911, :925, :135, :1723,
:1780, :2045; U10/U12/U13 seed rows cite R7-2/R7-6/R7-3 without
R9-2/R9-4/R9-3 counterparts — R10-6 (§3, clerical).

**Whole-spec grep:** "held to commit" at all four eligibility
sites ✓. Salt/high-water sites confined to I6.2(b) + I1.4
cross-ref ✓ (no stale companion sentence contradicts them).
"Domain-clock" occurs exactly once (:1712) — the fence timestamp
— with no clock-type/skew sentence anywhere in the spec (contrast
I8.4's declared skew bounds for evidence clocks, :1436-1457).

## 2. Verdict summary (round-9 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) high-water branch (R9-1) | holds-with-missing-condition | Recording duty, recorder identity, monotone-only restriction, bound home all landed sound; crash-between-record-and-release is the safe direction; quiesce lacks a predicate on the in-flight record-and-release step — R10-2 |
| I10.3(d)/I1.4 eligibility flag (R9-2) | holds-with-missing-condition | Gating, held form, I1.4 position, lock-order deadlock recheck all hold (stall extends only the gated window); flip-window claim is true only of disabling flips — enabling flips leave uncovered executors serving under the new flag — R10-4 |
| I9.2(c) fence pair/counter (R9-3) | holds-with-missing-condition | Pair basis, pre-commit disposition, phantom direction, clearing counter all hold; "domain clock" is unspecified in type and skew, and does not elapse across recovery on two of its natural readings — R10-5 |
| I1.4/I6.2(b) epoch/seq re-seed (R9-4) | holds-with-missing-condition | Distinctness outcome + list membership landed; salt *freshness* across successive restores and epoch/seq recorder/release/quiesce actor are unstated — R10-1, R10-3 |
| Salt branch × successive restores × epoch/seq namespacing (R8-1 × R9-4 composition) | holds-with-missing-condition | Independence-from-restored-state does not entail uniqueness across restore acts; systematic reuse reissues incarnation ranges and epoch/seq pairs — R10-1 |
| §11/§12 completeness for R9 items | holds-with-missing-condition (clerical, non-blocking) | §12 amendment range stale (R5–R8); U10/U12/U13 citations lag — R10-6 |
| Frozen semantics touched by round 9 | holds | Round 9 adds no frozen-client claim; §0 re-verified, no misstatement — §3 |

No clause **fails**: no landed paragraph contradicts itself under
its most favourable reading (the fence pair is sound on a realtime
comparable clock; the flip window is sound for disabling flips;
the salt is sound if generation means fresh entropy). Every gap
below is a prescription that lands verbatim and still does not
guarantee its umbrella outcome on a literal reading — the
asserted-outcome shape, fifth occurrence. The R10 set is five
substantive missing conditions and one clerical fix; none touches
the settled core.

## 3. Falsification of the round-9 additions (job 2)

### R10-1. Re-seed salt: generated ≠ fresh — successive-restore reuse reissues ranges and pairs — holds-with-missing-condition

Landing verified (§1). The salt sentences: generated "by a
**declared restore act from a source independent of the restored
domain state** (operator procedure or external entropy, named in
the restore declaration), completed before any rebirth issues
incarnations; a salt derived from restored RNG/clock state does
not satisfy this clause" (:891-896), under the umbrella "restore
must not roll the incarnation allocator back to a previously
issued range" (:888-889) and, since R9-4, "values are distinct
from every discarded-timeline value — namespaced by the re-seed
salt" (:921-923).

1. **Successive-restore reuse — the mechanism does not guarantee
   the umbrella.** Interleaving: Restore-1 runs the declared
   operator procedure; the procedure's salt step retrieves the
   salt from the runbook/external ticket store — a source
   independent of the restored domain state, satisfying every
   mechanism sentence — obtaining `S`. Timeline-2 incarnations
   and (epoch,seq) pairs are namespaced by `S`. Restore-2, months
   later, runs the same declared procedure; the ticket store
   returns the same `S` (the procedure step is idempotent by
   runbook design, or the operator re-enters the memorable salt
   from the previous restore record). Timeline-3's allocator and
   epoch/seq namespaces are again namespaced by `S`: incarnation
   values issued in timeline-2 are reissued, and a discarded
   timeline-2 freshness pair (epoch, seq) again satisfies
   epoch-equality + seq-equality against timeline-3 — a
   definitive answer from a discarded read, the exact lie R9-4
   exists to exclude. Independence from *restored state* is
   satisfied throughout (the reused salt never came from the
   snapshot); uniqueness across *restore acts* is nowhere
   required. Audit-9 held the salt branch on the umbrella plus
   the random-collision bound (:166-169 of audit-9); that holding
   addressed *coincidental* collision under entropy generation.
   Systematic reuse by a declared operator procedure is neither
   coincidental nor bounded — no salt space or collision bound
   is declared anywhere (the endpoint declaration bounds the
   *incarnation* space, :909-911, not the salt space), and the
   round-9 extension of salt-namespacing to epoch/seq freshness
   makes the residue safety-relevant for definitive answers, not
   only fence predicates.
2. **Where the re-seed act is recorded — unstated, and load-bearing
   for (1).** No sentence requires the restore act to record its
   salt anywhere outside the restored domain (a genesis/restore
   record), consult prior salts, or state a freshness mechanism
   in the restore declaration beyond naming the source. The
   restored domain itself records the salt for its own timeline
   (it must, to issue namespaced values), but that record is
   discarded at the next restore — precisely when it would be
   needed to know `S` is spent. Two conforming guarantee modes
   exist (fresh entropy with a declared salt-space bound;
   external spent-salt record consulted and appended by the act);
   the spec currently requires neither, so "generated by a
   declared restore act" is the asserted outcome in mechanism
   dress. Safety-relevant (incarnation predicates I6.2(b) and
   I1.4 freshness equality both rest on it).

**Correction R10-1.** Amend I6.2(b)'s salt sentence: *"The salt
is generated fresh by the declared restore act and is never
reused across successive restores of the domain; the restore
declaration states how freshness is guaranteed — either
independent entropy with a declared salt space and collision
bound (the I3.1 form), or an outside-restored-state record of
salts already used, consulted by the act before rebirth and
appended by the act on completion of the re-seed — and a salt
not fresh under the declared mode does not satisfy this clause."*

### R10-2. High-water quiesce: no predicate on the in-flight record-and-release step — holds-with-missing-condition

Landing verified (§1). Sub-items from the brief, in order:

1. **Crash between record and release — holds (safe direction).**
   Recording precedes release (:898-900); a crash in between
   leaves the mark ahead of the released range by one unissued
   value. Mark-ahead is the safe direction throughout this spec
   (gaps waste values; lags reuse them): the restored allocator
   advances beyond a value nobody holds. No correction.
2. **Recorder = allocator vs mark durability — holds as stated.**
   "Durably records … in the outside-restored-state mark (the
   allocator is the recorder)" (:898-900) places the *ordering*
   obligation on the only actor who can discharge it and places
   the mark outside the snapshot a restore rolls back. A crashed
   recorder process does not roll back a durable external write;
   a mark store that is itself restored from a stale backup is
   not "outside-restored-state" within the clause's meaning —
   that deployment contradicts the predicate rather than
   satisfying it. (Loss of the mark store entirely leaves the
   branch simply unavailable: "conforming only under all of"
   (:897-898) makes the salt branch the fallback, and observed
   maxima are already excluded, :907-909.) No correction beyond
   R10-3's release-point naming for the epoch/seq marks, where
   the recorder is *not* named.
3. **Quiesce-before-read vs in-flight release — NOT excluded.**
   The landed (b) temporal clause covers issuance "between that
   read and completion of the re-seed" (:903-904), and (a)
   separates the allocator's moments into issuance and release
   ("records each issued incarnation value … before that
   incarnation is released", :898-900). Interleaving satisfying
   every mechanism sentence on its literal reading: allocator
   thread A checks quiesce (false), allocates 11, stalls before
   recording. Restore act sets quiesce, reads mark = 10,
   re-seeds beyond 10 (new range starts at 11), completes the
   re-seed. A resumes, durably records 11, releases a dispatch
   bound to (X, 11). On the allocation reading of "issued", A
   issued before the read (clause (b) satisfied); on the release
   reading, A released after completion (clause (b)'s window
   also satisfied). Either way a value the restored allocator
   also issues is released by the discarded allocator — audit-9's
   original (X, 11) collision, surviving inside (b)'s own
   window-dodging gap. What is missing is the predicate form the
   spec itself demands everywhere else (cf. the quiesce-marker
   predicate held by captures, I9.2(c) :1737-1741): the
   record-and-release step must be conditional on not-quiesced,
   serialised against the quiesce transition at the allocator.
   Safety-relevant (stale-executor predicates, I6.2(b)).
4. **Monotone-only restriction vs random salt composition —
   holds.** Branch (c) restricts the high-water branch to
   monotone allocators and routes random allocators to the salt
   branch under their declared bound (:904-906, :909-911). A
   mixed allocator that changes kind between restores changes
   branch with it; each restore's branch is governed by the
   kind *at that restore*, and the umbrella (no rollback) is
   branch-independent. The salt branch's own gap is R10-1, not
   this composition. Holds.

**Correction R10-2.** Amend I6.2(b)(b): *"(b) the restore act
stops issuance — the allocator is quiesced before the mark is
read for re-seeding, and no incarnation is issued between that
read and completion of the re-seed; the allocator's
record-and-release step is a single serialised step conditional
on the allocator not being quiesced, so an issuance in flight
when quiesce begins either durably records before the mark read
or aborts without release, and no pre-quiesce issuance releases
after the read."*

### R10-3. Epoch/seq high-water marks: cross-reference transfers a discipline without an actor or a release point — holds-with-missing-condition

Landing verified (§1). R9-4's second branch: "beyond externally
recorded epoch/sequence high-water marks under the same
recorded-at-issuance and quiesce discipline as the incarnation
mark (R9-1)" (:922-925). The cross-reference imports R9-1's
(a) record-before-release and (b) quiesce-before-read in the
abstract, but for epoch/seq neither transferred element has a
named subject:

1. **Recorder unnamed; release point undefined.** The incarnation
   mark has a natural single recorder (the allocator, just
   named). Epoch/seq values are *issued* by every domain commit
   (watermark_seq "advancing on every domain commit", :130-135)
   and *released* at three distinct moments: commit visibility
   to other transactions, read_seq release to a read path, and
   proof issuance. "Recorded-at-issuance" does not say which.
   Interleaving on the proof-issuance reading: domain commits
   advance (epoch, seq) to (E, 100); a replica read obtains
   read_seq 100 (released, not yet proof-issued); crash before
   any proof carrying (E, 100) is issued, hence before any
   external recording on that reading; restore from snapshot
   seq 50, marks at last proof-issued (E′, 80); re-seed beyond
   the marks reaches (E, 100) again; the pre-crash read pair now
   satisfies I1.4 equality against the restored watermark — a
   definitive from a discarded timeline. On the
   commit-visibility reading the interleaving is excluded, but
   nothing in the landed text selects it, and record-before-
   commit-visibility (mark ahead on abort — the safe direction,
   R10-2(1)) is a real ordering obligation a conforming
   implementer must be told exists.
2. **Quiesce actor is the domain, not the allocator.**
   Transferred (b) quiesces "the allocator". For incarnation
   marks that stops the issuer. For epoch/seq the issuer is the
   serialization domain's commit path: a restore act prepared
   against a live domain (snapshot taken, marks read, domain
   keeps committing through preparation) reads marks at 80,
   the discarded timeline commits to 100 during preparation,
   and the re-seed beyond 80 reissues discarded pairs — audit-9's
   original high-water attack, domain-sized. I9.1's atomic-
   restore precondition (:1618-1630) guarantees snapshot
   *consistency*, not mark currency at re-seed time. The needed
   predicate — no domain commit between mark read and re-seed
   completion — is the transferred discipline's content, but
   its subject (the domain) is never named, so a literal
   implementation quiesces the incarnation allocator, transfers
   faithfully, and still reuses pairs.

**Correction R10-3.** Amend R9-4's marks branch: *"— beyond
externally recorded epoch/sequence high-water marks, recorded
by the domain commit path that assigns the boundary epoch and
commit sequence externally before that commit is visible to any
other transaction or read and before any proof carrying it is
released (a mark ahead of an aborted commit is a gap, in the
safe direction), with the serialization domain itself quiesced
between the mark read and completion of the re-seed (no domain
commit in that window), under the same recorded-at-issuance and
quiesce discipline as the incarnation mark (R9-1) —"*. (With
R10-2 landed, the incarnation mark's record-and-release
predicate is the form this sentence transfers.)

### R10-4. Eligibility flip: lock order, stall and gating hold; the window claim is direction-blind — holds-with-missing-condition

Landing verified (§1), including the lock-order position
(third, after head and ART flag, :107-109) and held-to-commit at
all four minting sites. Brief sub-items:

1. **Lock order vs head-first — holds, deadlock recheck clean.**
   The declared order places head before the eligibility flag,
   and I1.4 requires a writing acceptance transaction to
   acquire head first (:102-103); a single global order
   consistent with head-first must therefore order head → flag
   for every transaction acquiring both, flip transactions
   included (I1.5: "Flip transactions acquire rows in the I1.4
   global order", :245; I1.4's declaration duty covers all
   listed rows, :106-109). A flip tx acquiring flag-then-head
   would violate the declared order it is bound by; the cycle
   constructible in audit-8 (flag→head vs head→flag) is excluded
   by the same single-order rule that closed the ART arm. The
   eligibility flip typically writes only the flag row (no
   cycle constructible from one row in any case). Holds.
2. **Deployment-act gating outside the domain — holds as a
   normative predicate** (same standard audit-9 accepted for
   the ART arm): the act is *defined* to complete only after
   the flip commit, declared in the deployment procedure
   (:2036-2039), and serving before the flip commits is
   non-conforming by definition (:2042-2043). That a fleet
   deployment pipeline cannot atomically couple an external
   traffic switch to a domain transaction is a mechanism
   constraint on deployments, discharged by traffic-gating the
   act (dark launch, then enable) — the spec requires the
   ordering, not atomicity. Holds for the new fleet (see (4)
   for the old fleet).
3. **Flip stall / window quantification — holds in the disabling
   direction.** Window = flip duration (:2041-2042). A stalled
   flip (head held by a long rotation disposition, lock
   contention, abort retries) stretches that duration without
   stretching the unsafe set: new uncovered fleet is gated
   until commit, and mints committing before the flip commit
   read held-to-commit against the *old* flag while the old
   fleet — the fleet the old flag describes — is still the
   serving fleet; a mint spanning the flip commit aborts on
   the held predicate and reclassifies. Stall is liveness
   (deployment delayed), not a safety window. Holds.
4. **Enabling flips (eligible-ward) — the quantification fails.**
   The landed sentences quantify only the pre-flip side
   ("mints committing before that flip commit are the declared
   race residual — the window is the flip transaction's
   duration; serving … before the flip commits is
   non-conforming"). Interleaving: fleet/declaration state A
   is uncovered (out-of-domain executors; flag correctly
   ineligible); deployment act enables covered state B.
   Flip to eligible commits at T1. The deployment act
   completes at T2 ≫ T1 (traffic switch / rolling drain of A
   takes wall time after the flip — the act "completes only
   after" the flip, with no bound on the interval). In
   (T1, T2) executors of state A still serve minting
   transactions, conditionally read the new eligible flag held
   to commit, and mint chain-unbroken definitives their
   outside-domain execution cannot prove. Every landed
   sentence is satisfied: act completed after flip ✓; no
   serving *by the new fleet* before the flip ✓; mints after
   the flip are not in the pre-flip residual class and not
   declared non-conforming. The asymmetry with the ART arm is
   real: ART re-enablement binds the new executor/sink
   identity+version into the re-enumerated check list
   (I1.5(ii)), so a superseded executor minting under the
   re-enabled flag mismatches the bound identity; eligibility
   has no identity check in the minting transaction — the flag
   read *is* the evidence for (i) (:2033-2036), and provenance
   recording "alone does not discharge (i)" (:2046-2047).
   Safety-relevant: false `CertainNotApplied` licences.

**Correction R10-4.** Append to I10.3(d)'s flip sentence:
*"For a flip to eligible, minting transactions served by
executors or declaration states the new declaration does not
cover stop before the flip transaction commits (the
flip-duration window above bounds disabling flips, where the
new uncovered fleet is gated until the flip commit; an enabling
flip has no serving by uncovered executors at or after its
commit)."*

### R10-5. Fence clock: an unspecified clock does not elapse across the recovery it bounds — holds-with-missing-condition

Landing verified (§1). The pair basis (commit seq, domain-clock
timestamp) (:1710-1712) fixes audit-9's crash-before-commit
attack *on a clock that compares across crashes*. The spec
never says the domain clock does:

1. **Clock type unspecified — both natural readings fail a
   recovery scenario.** (a) *Boot-relative monotonic* (the
   ordinary timeout clock): marker commits at uptime-reading
   T0; crash; reboot resets the reading to ~0; recovery computes
   elapsed = now − T0 < 0 and cannot compel abort until uptime
   re-exceeds the pre-crash reading — the fence is held past
   its maximum in every recovery window, indefinitely across a
   crash loop whose period is shorter than T0. (b) *Realtime
   wall clock with a backward step* (NTP correction, operator
   adjustment, VM resume from snapshot): marker timestamped at
   skewed-ahead T0 (or clock stepped back Δ after commit);
   measured elapsed under-reports true duration by the skew/
   step; "idle or crash-before-commit recovery cycles therefore
   cannot hold the fence past the maximum" (:1717-1719) is falsified
   in wall time by up to the step, per cycle, unbounded in
   aggregate across repeated steps. Contrast I8.4, where every
   clock the spec relies on carries a declared skew bound and a
   named declarer (:1436-1457); the fence clock — the one clock
   whose elapsed reading *compels abort* — has neither type,
   comparability, nor skew.
2. **Governing measure on divergence — ambiguous as landed.**
   "Elapses on wall-duration exceedance … (and on
   commit-sequence distance if the bound is declared in
   sequence terms)" (:1713-1716) admits two readings: wall
   maximum mandatory + optional seq trigger (either exceedance
   compels — divergence resolved by first exceedance), or bound
   *unit* chosen by declaration (seq-only declarations have no
   wall threshold). On the second reading the audit-9 attack
   survives verbatim: seq-only bound + idle/crash-before-commit
   loop (seq distance identically 0) holds the fence in wall
   time without limit, contradicting :1718-1719's "idle …
   cannot hold the fence past the maximum". On the first
   reading a heavy-load domain compels abort at seq-distance
   long before wall maximum — a legitimate declared trigger,
   but the spec never states "either", so an implementer
   copying "on both measures" (:1717) could equally implement
   conjunction. Liveness only throughout (the fence blocks
   captures; nothing misapplies while it stands) — hence
   missing-condition, not fail.
3. **Pre-commit marker crash vs captures reading marker absence
   — holds (rechecked in pair composition).** Capture
   transactions predicate-lock the marker range held to commit
   (:1737-1741); a capture reading absence during an uncommitted
   fence/marker transaction conflicts on the range and aborts
   to reclassify (audit-9 R9-3(1), unchanged by the pair basis —
   the pair is recorded *at* marker commit, so captures that
   committed lawfully before any fence are outside every
   duration measure by construction). A marker tx crashed
   pre-commit "started no fence: no marker, no recorded set,
   captures proceeded lawfully, the abort counter is unchanged"
   (:1719-1722) — the pair sentence composes cleanly: no commit,
   no pair, no start. Recovery-abort counter counting and the
   clearing-rule disposition (:1722-1723, :1777-1780) likewise
   hold as landed. No correction in this sub-item.

**Correction R10-5.** Amend I9.2(c)'s fence-duration basis:
*"(a) The timestamp is taken from a declared realtime domain
clock comparable across crash and recovery (a boot-relative
monotonic reading does not satisfy this clause), whose skew and
backward-step bound are declared; recovery computes elapsed
from that clock and compels abort no later than the declared
maximum plus the declared bound — clock steps within the bound
do not extend the fence past it. The declaration states a wall
maximum (mandatory) and may additionally state a commit-sequence
maximum; exceedance of either declared measure compels abort,
measured from the original pair on both measures."* (Items (b)
and (c) of audit-9's R9-3 correction are landed and unchanged.)

### R10-6 (clerical). §11/§12 completeness for round-9 items; frozen misstatements

- **§12 range stale.** §12 closes "R4-era labels carry their
  R5–R8 amendments as folded into the cited clauses" (:2268-2269).
  Round 9 is folded in (R9-1 at :911/:925, R9-4 at :135/:927,
  R9-3 at :1723/:1780, R9-2 at :2045) but the range was not
  advanced. The sentence now *underclaims* — the only §12 defect
  in ten rounds in that direction.
- **§11 seed citations lag (non-blocking, same species as prior
  rounds).** U10 cites the ART flag predicate "(R6-2/R7-2)"
  (:2230) without R9-2's eligibility held form/position; U12
  covers head-restore policy generically (:2232) without R9-4's
  list exclusion; U13 covers the quiesce marker (:2233) without
  R9-3's pair basis and clearing-rule counter. No row is wrong
  in substance; §12 overclaims nothing else.
- **Frozen misstatements introduced in round 9: none** (§0).

**Correction R10-6.** *§12: change "R5–R8 amendments" to
"R5–R9 amendments". §11: append to U10 "(eligibility-flag held
predicate and lock-order position, R9-2)", to U12 "(restore
re-seed outside the exhaustive commit list, R9-4)", and to U13
"(fence-start pair basis and clearing-rule counter
disposition, R9-3)".* Non-blocking; no design consequence.

## 4. Final recommendation

**Not stable for implementation design yet — but the remaining
set is again sentence-level: five missing conditions in the
round-9 prescriptions themselves (landed verbatim, §1) plus one
clerical §12 range.** Audit-9's prediction is half-vindicated
for the fifth time: round 9 is the cleanest landing yet — every
prescription present at full strength in its home clause, every
propagation site on the brief's checklist occupied (restore
declaration, I1.4 enumeration + order position, all four
held-to-commit sites, recovery (iii) pair basis, I1.4 list
cross-reference), no contradiction introduced, frozen semantics
untouched and unmisstated. Yet falsification was not confined
to verification, because the prescriptions carried their own
small insufficiencies, each an asserted outcome wearing a
mechanism: a salt *generated* without being *fresh*; a quiesce
*entered* without a predicate on the step that races it (and,
for epoch/seq, a discipline transferred without its actor);
a fence clock that *records* a timestamp without being
comparable across the crashes it bounds; a flip window
quantified for one direction only. Each is one sentence at
contract level; none reopens a settled invariant.

Minimal remaining set, in dependency order:

1. **Restore re-seeding discipline (design-blocking):** R10-1
   (salt fresh-per-restore, never reused; guarantee mode +
   spent-salt record or entropy bound stated), R10-2
   (allocator record-and-release conditional on not-quiesced),
   R10-3 (epoch/seq recorder = commit path before commit
   visibility; domain itself quiesced across mark-read/re-seed).
2. **Eligibility-flag directionality (design-blocking):**
   R10-4 — enabling flips require uncovered serving to stop
   before the flip commit; the flip-duration window is
   scoped to disabling flips. (Lock order, stall, and
   outside-domain gating hold as landed.)
3. **Fence clock (design-blocking in the small):** R10-5 —
   realtime comparable-across-recovery clock with declared
   skew/step bound; mandatory wall maximum + optional seq
   maximum, either exceedance compels. (Phantom direction,
   pre-commit disposition, counter all hold as landed.)
4. **Clerical:** R10-6 — §12 range R5–R9; U10/U12/U13 citations.

Each R10 correction is clause-level text stated above; none
reopens frozen M4/M7 semantics, and no round-9 sentence
misstates them (§0). If items 1–3 land (item 4 is
non-blocking), an eleventh pass can credibly be confined to
verification — with the caveat now five times learned, stated
once more because round 9 confirms it verbatim: prescriptions
must be checked for self-consistency (mechanisms that guarantee
their umbrella outcomes — fresh salts, release predicates,
comparable clocks, direction-complete windows) and not only for
propagation, since a faithful landing of an insufficient
prescription leaves the spec exactly as inconsistent as a
half-landing would.
