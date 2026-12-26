# Module 6 Invariant Specification — Eleventh Adversarial Audit (Round-10 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 10
(working tree, "revision round 10 applied"), against
`docs/module6-spec-audit-10.md` (R10-1..R10-6 — the corrections just
applied in round 10), `docs/module6-spec-audit-9.md` (R9-*),
`docs/module6-spec-audit-8.md` (R8-*), `docs/module6-spec-audit-7.md`
(R7-*), `docs/module6-spec-audit-6.md` (R6-*),
`docs/module6-spec-audit-5.md` (R5-*),
`docs/module6-spec-audit-4.md` (R4-*), `docs/module6-spec-audit-3.md`
(D3-*), `docs/module6-spec-audit-2.md` (C-*),
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R10 correction treated as a claim to verify against
the round-10 text — landed clause quoted, missing / partial / weaker
flagged ("asserted outcome instead of normative predicate" is the
recurring failure shape checked), with propagation checked across
the whole spec (salt freshness into the restore declaration duties;
the record-and-release conditional against the flip/quiesce
predicates; the epoch/seq recorder against I1.4's exhaustive list;
the enabling-flip sentence inside I10.3(d)'s derivation; the fence
clock into recovery (iii); §11 U10/U12/U13 and the §12 range); (2)
**only** the round-10 additions and their compositions falsified
with fresh concrete interleavings, prescriptions themselves checked
for self-consistency (audit-10's standing caveat). The settled core
(I6.1 provability, dedupe precedence, downgrade atomicity, lane
truth, no-record-free UA) is not re-litigated and survives untouched.
Verdicts: **holds** / **holds-with-missing-condition** / **fails**.
Corrections labelled R11-* give exact clause-level text required.

Audit-10's prediction — *an eleventh pass confined to verification
if round 10 lands* — is tested honestly in §1: **round 10 landed
verbatim at audit-10 prescription strength in every home clause
(I6.2(b) salt freshness, record-and-release, epoch/seq recorder;
I10.3(d) enabling flips; I9.2(c) fence clock), and every propagation
site the brief names is present.** The prediction nonetheless fails
in strict form, for the sixth consecutive time and now in the
smallest shape yet: one of the five landed prescriptions — the
spent-salt record — is a check-then-append sequence with no
atomicity or single-flight condition, so two overlapping restore
acts can both consult a record that does not yet contain the salt
either is about to use. The residue is one sentence-level missing
condition plus the now-routine one-round §11/§12 citation lag, and
contains no redesign — but a pass confined to verification is not
quite what round 10 earned.

## 0. Frozen-code verification (round-10-relevant facts re-checked)

Round 10 introduces **no new claim resting on frozen client
semantics** — its five substantive corrections are server-side
(restore salts, allocator marks, domain commit marks, eligibility
flips, fence clock). Re-checked unchanged this pass, for the record:

- Started marker set in a separate transaction before the `FnOnce`
  transport invocation (:1105-1135), certainty `Uncertain` (:1123);
  completion branches unfenced, non-completion token-fenced
  (:1145-1191); `record_completion` checks only completed /
  `CertainNotApplied` / scope (:1289-1303) and sets `completed,
  terminal=None, claim=None, CertainApplied` (:1304-1309).
- `crates/app-model/docs/delivery-invariants.md` CLAIM-2/CLAIM-3
  (fencing, expiry/reclaim) unchanged; no round-10 sentence cites
  them incorrectly. **No frozen-semantics misstatement introduced
  in round 10 found** (§3, R11-2 clerical item is the only
  round-10-adjacent textual defect, and it is in §11/§12, not frozen
  law).

## 1. R10 landing verification (job 1)

Surface landing is **faithful — verbatim at prescription strength
— in every home clause**, and propagation is complete at every
site the brief names. The one weakness is not a landing failure;
it is a prescription self-insufficiency found in §3 (R11-1).

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R10-1 salt freshness | landed verbatim in home clause; propagate. to restore declaration within the same sentence | I6.2(b): "**Salt freshness (R10-1):** the salt is generated fresh by the declared restore act and is **never reused across successive restores** of the domain; the restore declaration states how freshness is guaranteed — either independent entropy with a declared salt space and collision bound (the I3.1 form), or an outside-restored-state record of salts already used, consulted by the act before rebirth and appended by the act on completion of the re-seed — and a salt not fresh under the declared mode does not satisfy this clause." (:896-905) | Spent-record mode is consult-then-append-on-completion with no atomicity/single-flight condition — overlapping restore acts race it — R11-1 (§3) |
| R10-2 record-and-release conditional | landed verbatim in I6.2(b)(b) | "the allocator's record-and-release step is a **single serialised step conditional on the allocator not being quiesced**, so an issuance in flight when quiesce begins either durably records before the mark read or aborts without release, and no pre-quiesce issuance releases after the read (R10-2)" (:913-918), under "(b) the restore act **stops issuance** — the allocator is quiesced before the mark is read for re-seeding, and no incarnation is issued between that read and completion of the re-seed" (:910-913) | None found — stall / mid-record / wasted-value sub-items all hold (§3) |
| R10-3 epoch/seq recorder + domain quiesce | landed verbatim in home clause; list exclusion cross-referenced in I1.4 | I6.2(b): "beyond externally recorded epoch/sequence high-water marks, recorded by the **domain commit path** that assigns the boundary epoch and commit sequence **externally before that commit is visible to any other transaction or read and before any proof carrying it is released** (a mark ahead of an aborted commit is a gap, in the safe direction), with the **serialization domain itself quiesced** between the mark read and completion of the re-seed (no domain commit in that window), under the same recorded-at-issuance and quiesce discipline as the incarnation mark (R9-1/R10-3)" (:937-946); I1.4: "a restore re-seed is a domain-reinitialization act outside this list (I6.2(b)/R9-4)" (:134-135) | None found — gaps / quiesce-attempts / recorder-crash sub-items all hold (§3) |
| R10-4 enabling-flip directionality | landed verbatim inside I10.3(d) derivation (i); disabling scoping folded into the parent sentence | I10.3(d): "mints committing before that flip commit are the declared race residual — the window is the flip transaction's duration **(disabling flips)**, and serving minting transactions before the flip commits is non-conforming, not residual. **Enabling flips (R10-4):** for a flip to eligible, minting transactions served by executors or declaration states the new declaration does not cover stop **before** the flip transaction commits (the flip-duration window above bounds disabling flips, where the new uncovered fleet is gated until the flip commit; an enabling flip has no serving by uncovered executors at or after its commit)." (:2068-2078), immediately before the held-to-commit sentence (:2079-2080) | None found — stop-mechanism circularity and residual-disjointness sub-items hold (§3) |
| R10-5 fence realtime clock + mandatory wall / either-exceedance | landed verbatim in home clause; pair-resumption propagated into recovery | I9.2(c): "where the timestamp is taken from a **declared realtime domain clock comparable across crash and recovery** (a boot-relative monotonic reading does not satisfy this clause), whose skew and backward-step bound are declared. The declaration states a **wall maximum (mandatory)** and may additionally state a commit-sequence maximum; **exceedance of either declared measure compels abort**, measured from the original pair on both measures; recovery computes elapsed from that clock and compels abort no later than the declared maximum plus the declared bound — clock steps within the bound do not extend the fence past it. Crash recovery resumes the same marker against the original pair on both measures — idle or crash-before-commit recovery cycles therefore cannot hold the fence past the maximum (R10-5)." (:1733-1747) | None found — snapshot-restore / declarer / seq-unreachable sub-items hold (§3) |
| R10-6 clerical (§12 range, U10/U12/U13) | landed verbatim (targets were round-9 citations) | §12: "R4-era labels carry their **R5–R9 amendments** as folded into the cited clauses" (:2303-2304); U10: "eligibility-flag held predicate and lock-order position (R9-2)" (:2265); U12: "(D3-G3/R4-17/R7-6/R9-4: commit-seq definition, closed bump set, RYW derivation, pacing form, restore re-seed outside the exhaustive list)" (:2267); U13: "fence-start pair basis and clearing-rule counter disposition (R9-3)" (:2268) | Round-10's own citations now lag by the same one round — R11-2 (§3, clerical) |

**Propagation checklist (brief job 1), all present:** salt
freshness into the restore declaration duties — in the home
sentence itself ("the restore declaration states how freshness is
guaranteed", :899), composed with the declaration's generic
re-seeding duties ("the re-seeding mechanism in the restore
declaration", :924-925; "The restore declaration states the
re-seeding mechanism", :948-949). The record-and-release
conditional against the flip/quiesce predicates: the conditional
is confined to its one necessary site (allocator internal
serialization, :914-918 — the phrase "single serialised step"
occurs exactly once in the spec), and the flip/quiesce predicates
it parallels already carry the stronger transactional held form —
ART flag read "held to commit — the R5-3 quiesce predicate form"
(:229-231, I1.5), eligibility flag "held to commit (the I1.5 form)"
(:2079-2080), quiesce-marker predicate lock "held to commit"
(:1765-1767, I9.2(c)) — so no propagation is owed and no stale
companion sentence contradicts the allocator form. Epoch/seq
recorder into I1.4's exhaustive list: the recorder sentence lives
in its home clause (:938-946) and the list carries the membership
exclusion with cross-reference (:132-135) — the recorder detail is
a mechanism, not a commit kind, and correctly is not repeated in
the list (the label there still reads R9-4, the round that created
the exclusion; R10-3's recorder is named at :946). Enabling-flip
sentence into I10.3(d) derivation: inside condition (i), between
the flip-gating sentences and the held-to-commit sentence
(:2064-2080) — present at derivation strength. Fence clock into
recovery (iii): rule (iii) (:1729-1730) unchanged, composed with
pair-resumption on both measures (:1744-1747) immediately after
the clock basis. §11/§12: the R10-6 targets all landed (table
above); the R10 labels themselves lag by one round (R11-2).

**Whole-spec grep:** "single serialised step" exactly once (:914);
"realtime" exactly once (:1734); "domain commit path" exactly once
(:938); "Enabling flips" exactly once (:2072); salt/record sites
confined to I6.2(b) + the I1.4 cross-reference — no stale companion
sentence anywhere above (I9.1's restore set retains "**the
incarnation allocator state**" (:1643-1644) with the external marks
and spent-salt record correctly *outside* that set by definition,
and the enabling sentence's parenthetical "(disabling flips)" at
:2070 is the one place the round-10 direction split touches
pre-existing text — landed). Status header carries round 10 and
"pending eleventh adversarial pass" (:3-8).

## 2. Verdict summary (round-10 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) salt freshness (R10-1) | holds-with-missing-condition | Never-reused outcome + two guarantee modes landed; spent-record mode races under overlapping restore acts (consult … append-on-completion is not atomic, no single-flight condition) — R11-1. Entropy joint bound and record-loss composition hold |
| I6.2(b) record-and-release (R10-2) | holds | Serialised conditional step + outcome sentence close the stall interleaving; mid-record quiesce/crash is mark-ahead safe; abort-wasted gaps are safe |
| I6.2(b) epoch/seq recorder (R10-3) | holds | Record-before-visibility + domain quiesce + transferred discipline land; seq gaps never falsify equality freshness; quiesce-window attempts abort to I9.2(b) mapping; recorder crash is mark-ahead safe |
| I10.3(d) enabling flips (R10-4) | holds | Stop-before-flip is a deployment-act predicate (no circularity via the flag read); residual classes partition disjointly by direction × commit time |
| I9.2(c) fence clock (R10-5) | holds | Realtime comparable clock + either-exceedance land; VM-snapshot rollback is atomic restore (I9.1), not crash recovery; declarer is the endpoint declaration (no host inequality consumes it); seq-unreachability is consistent under mandatory wall |
| §11/§12 completeness for R10 items | holds-with-missing-condition (clerical, non-blocking) | R9 citations landed (R10-6 applied); R10 citations lag one round in U10/U12/U13 and the §12 range — R11-2 |
| Frozen semantics touched by round 10 | holds | Round 10 adds no frozen-client claim; §0 re-verified, no misstatement — §3 |

Exactly one clause carries a missing condition, and no clause
**fails**: no landed paragraph contradicts itself under its most
favourable reading (the salt mode is sound if restore acts are
single-flight; the serialised allocator step is sound if quiesce
transitions share the allocator's serialization — which is what
"serialised" says). The R11 set is one substantive missing
condition and one clerical fix; neither touches the settled core.

## 3. Falsification of the round-10 additions (job 2)

### R11-1. Spent-salt record: consult … append-on-completion races under overlapping restore acts — holds-with-missing-condition

Landing verified (§1): freshness outcome, both guarantee modes,
and the fail-closed tail ("a salt not fresh under the declared
mode does not satisfy this clause", :904-905) are present. Brief
sub-items, in order:

1. **Spent-record race — NOT excluded.** The spent-record disjunct
   reads: "an outside-restored-state record of salts already used,
   **consulted by the act before rebirth and appended by the act
   on completion of the re-seed**" (:901-903). Consultation and
   append are separated by the whole re-seed, and no sentence
   serialises restore acts, reserves the candidate salt at consult
   time, or requires append to precede installing the re-seed.
   Interleaving satisfying every mechanism sentence on its literal
   reading: two restore controllers (primary + failover) execute
   the declared procedure for the same domain. Both use the
   spent-record mode with the procedure's operator-supplied salt
   step — the deterministic candidate audit-10's R10-1 attack ran
   on. Act A consults (candidate `S` unused), generates `S`,
   begins its re-seed. Act B consults **before A completes**
   (record still lacks `S`), generates the same `S`, begins its
   re-seed. A completes: appends `S`, installs its restored
   domain namespaced by `S`, serves; clients observe incarnation
   values and (epoch, seq) pairs in namespace `S`. B completes
   later and replaces the domain: B's timeline is again namespaced
   by `S` — incarnation values reissue and discarded-timeline
   freshness pairs again satisfy I1.4 equality — the exact lies
   R10-1/R9-4 exist to exclude. Every landed sentence is satisfied
   by both acts (fresh generation ✓, consulted before rebirth ✓,
   appended on completion ✓); only the umbrella outcome ("never
   reused across successive restores") fails, and overlapping acts
   are successive restores in completion order. This is the spec's
   own Q1 check-then-act attack shape, one level up, applied to
   the restore act itself. The entropy disjunct is immune (fresh
   draws collide only under the declared bound); the spent-record
   disjunct, whose candidate may be deterministic, is not.
   Single-act crash between installing the re-seed and the
   append-on-completion is the same gap in miniature (favourable
   reading: nothing is served before rebirth issues, so an
   incomplete act's instance is discarded harmlessly — but the
   text does not make append part of completion atomically, and
   the concurrent case needs no crash at all). What is missing is
   the predicate form the spec demands of the parallel marks:
   reserve-at-consult serialised with the append, before the
   re-seed is installed, and restore acts single-flight. Safety-
   relevant (incarnation predicates I6.2(b) and I1.4 freshness
   equality both rest on the salt, for the epoch/seq namespacing
   branch as for incarnations).
2. **Entropy mode × incarnation-space joint bound — holds.**
   The composition dissolves by allocator kind. Monotone
   allocators under salt-namespacing: a cross-restore collision
   occurs iff the salts collide (counters restart aligned), so
   the declared salt collision bound (:900-901) *is* the joint
   bound — no incarnation random bound is declared for monotone
   allocators (:926-929 scopes the probabilistic precondition to
   random allocators), and no product claim is licensed or needed.
   Random allocators: both bounds are declared (salt :900-901;
   incarnation space + bound :926-928), and the joint bound is
   whatever the deployment's namespacing model states (product
   for salt-prefixed draws, union bound otherwise) — the spec
   requires each bound stated as an accepted probabilistic
   precondition in the I3.1 form, which is the standing pattern
   for every inherited bound in this spec; the guarantee is
   conditional on no collision, and a salt collision is an
   explicitly accepted residual, not a silent lie. No correction.
3. **Record durability vs mark-store loss composition — holds as
   stated.** A lost or rolled-back spent-salt record leaves the
   predicate "outside-restored-state record of salts already
   used" unmet — the deployment contradicts the clause rather than
   satisfying it, by the same reasoning audit-10 accepted for the
   incarnation mark (R10-2(2) there): a store that is itself
   restored from a stale backup is not outside-restored-state
   within the clause's meaning, and "a salt not fresh under the
   declared mode does not satisfy this clause" (:904-905) already
   denies the restore licence when freshness cannot be established
   under the mode. The composition with the high-water branch
   adds nothing: if marks and spent-salt record share a lost
   store, both branches' predicates are unmet simultaneously and
   the restore must not proceed under either — worse only for a
   deployment that declared both modes dependent on one store,
   which is a deployment contradiction, not a spec gap. (The
   correction below makes fail-closed-on-unreachable-record
   explicit inside the disjunct, as belt-and-braces wording, not
   because the held reading depends on it.)

**Correction R11-1.** Amend I6.2(b)'s spent-record disjunct:
*"— either independent entropy with a declared salt space and
collision bound (the I3.1 form), or an outside-restored-state
record of salts already used, consulted and appended atomically
by the act as a reservation before the re-seed is installed or
any rebirth issues (restore acts for the domain are serialised
single-flight; a consult that cannot reach the record fails
closed) —"*. (Reservation-before-install wastes the salt on a
crashed act — mark-ahead, the safe direction throughout.)

### R10-2. Record-and-release conditional: stall, mid-record quiesce, and wasted values all hold — holds

Landing verified (§1). Brief sub-items:

1. **Stall between conditional check and record — excluded.**
   The attack would rerun audit-10's interleaving one level down:
   allocator thread checks not-quiesced, stalls; restore act
   quiesces, reads mark, re-seeds; thread resumes, records and
   releases a value the restored allocator also issues. The
   landed text closes it in the spec's own predicate idiom: the
   step is a "**single serialised step conditional on the
   allocator not being quiesced**" (:914-915) with the normative
   outcome attached ("either durably records before the mark read
   or aborts without release, and no pre-quiesce issuance releases
   after the read", :915-918). Quiesce is the allocator's own
   state transition ("the allocator is quiesced before the mark
   is read", :911); a transition of the allocator serialises with
   the allocator's steps, so a thread stalled *inside* the
   serialised step holds the step's serialization — the quiesce
   transition either precedes the step (conditional sees quiesced,
   abort without release) or follows it (record durable before
   the quiesce, hence before the mark read that quiesce precedes).
   The interleaving requires the quiesce flag to flip *during*
   the step without entering the step's serialization, which
   contradicts "single serialised step" on any reading. This is
   the held-to-commit form translated to the (non-transactional)
   allocator: check, record, and release are one step held across
   the predicate. Holds.
2. **Quiesce begins mid-record — holds (safe direction).**
   Serialization order decides: step-first puts the durable
   record before the mark read (value included in the re-seed
   bound); quiesce-first aborts the step without release. A crash
   mid-record after the durable write but before release leaves
   the mark ahead by one unissued value (audit-10 R10-2(1)); a
   crash before the write is durable leaves the value unreleased
   and held by nobody, so its later reissue in the restored
   timeline fences nothing stale. Holds.
3. **Abort-without-release wasted values vs monotone high-water —
   holds.** Monotonicity requires never-reuse, not density; gaps
   are the safe direction spec-wide (R10-3's aborted-commit gap,
   :941-942; mark-ahead throughout). Waste is bounded by the
   in-flight issuances at quiesce-begin (the serialised step's
   concurrency), i.e. one restore race per restore — a declared-
   space sizing matter for the endpoint declaration, not a safety
   window. Holds.

No correction.

### R10-3. Epoch/seq recorder: gaps, quiesce-window attempts, recorder crash all hold — holds

Landing verified (§1). Brief sub-items:

1. **Aborted-commit gaps vs seq-equality freshness — holds.**
   Freshness by equality (watermark_seq == read_seq, :141-143)
   compares *observed* values; a gap skips values, never reuses
   them, so gaps fail equality closed (a read at N−1 facing a
   watermark at N+1 after aborted N is simply not fresh —
   non-definitive, liveness only) and can never manufacture a
   false equality. The epoch-equality + ≥ form is likewise
   gap-insensitive (monotonicity, not density, is load-bearing).
   Externally recorded marks include aborted commits' assigned
   values (record precedes visibility), so the re-seed advances
   beyond *assigned* values including aborted ones; I1.4 already
   contemplates abort commits advancing the sequence (:132-133).
   Entity revisions remain gapless-by-rule (I5.1) and are a
   distinct space (:136). Holds.
2. **Commits attempted during domain quiesce — holds.** The
   window predicate is stated as an outcome ("no domain commit
   in that window", :943-945) under "the same recorded-at-
   issuance and quiesce discipline as the incarnation mark"
   (:945-946) — which after R10-2 includes the serialised
   conditional step, transferred expressly (audit-10 prescribed
   this transfer). A commit stalled between assignment and
   external record cannot become visible inside the window
   without violating the outcome; it either recorded before the
   mark read or aborts unreleased. Attempted *acceptance*
   transactions aborting on the quiesce answer per the standing
   mapping — `Retryable`/`Unknown`, never definitive, retry
   reclassifies from committed state (:1699-1702, I9.2(b)) — and
   after the restore that retry reclassifies in the new timeline
   (dedupe precedence over the restored state), which is safe
   because the aborted attempt never committed in any timeline
   clients could observe definitively. Other domain commits
   aborting in the window are simply never visible; their
   callers are the restore procedure itself. Answer-class
   consequences during a restore window are liveness (budget
   spent on Retryable cycles, recoverable post-restore), and no
   landed sentence claims otherwise. Holds.
3. **Recorder crash between external record and commit
   visibility — holds (mark ahead).** The landed order is record
   → visible → proof release (:939-941); a crash in the first
   interval is indistinguishable from the aborted-commit case
   the parenthetical names ("a mark ahead of an aborted commit
   is a gap, in the safe direction", :941-942): the commit never
   becomes visible, no proof carrying its values is released,
   and the restored domain re-seeds beyond the advanced mark.
   Holds.

No correction.

### R10-4. Enabling flips: stop mechanism is not circular; residual classes are disjoint — holds

Landing verified (§1). Brief sub-items:

1. **Stop mechanism / circularity — holds.** The objection was
   that uncovered executors' minting transactions are gated only
   by reading the eligibility flag, so requiring them to stop
   *before* the flip commits seems to ask the flag to gate its
   own flip. It does not: the stop is a **deployment-act**
   predicate, not a flag predicate. The parent sentences already
   establish the pattern — the deployment act "completes only
   after the eligibility-flag flip transaction commits (declared
   in the deployment procedure)", and the new fleet is gated
   until then (:2064-2068) — accepted in audit-10 (R10-4(2)) as a
   normative predicate on the act, discharged by traffic gating,
   requiring ordering rather than atomicity. The enabling
   direction is the mirror act: drain/stop the uncovered fleet
   (traffic switch, deregistration — external deployment
   machinery, declared in the same procedure), *then* flip, *then*
   enable the covered fleet. In-flight mints from the draining
   fleet spanning the flip commit are caught by the existing
   held-to-commit flag predicate (:2079-2080): they abort and
   reclassify, or committed before the flip under the old
   ineligible flag and mint plain. No serving interval exists in
   which an uncovered executor reads the new eligible flag held
   to commit — that is exactly the sentence's content ("no
   serving by uncovered executors at or after its commit",
   :2077-2078). Holds.
2. **Disabling-window quantification / disjointness — holds.**
   The flag is boolean per class, so flip direction is unique.
   Partitioning mints by (direction × commit-before/after flip):
   disabling — before: mint from the still-serving covered (old)
   fleet under the old eligible flag, the declared race residual
   (:2068-2070, now scoped "(disabling flips)"); after: reads
   ineligible, mints plain. Enabling — before: reads ineligible,
   mints plain (no residual); after: eligible mints only from
   covered executors (uncovered serving is non-conforming, not
   residual). The four cells are disjoint and exhaustive, and
   the round-10 parentheticals at :2070 and :2075-2077 state the
   scoping in both places. Holds.

No correction.

### R10-5. Fence clock: snapshot rollback, declarer, and seq-unreachability all hold — holds

Landing verified (§1). Brief sub-items:

1. **VM-snapshot restore / negative elapsed — holds.** The probe
   conflates two recovery modes the spec keeps apart. *Crash
   recovery* (state survives, clock must compare across it) is
   what the comparable-realtime requirement governs, and the
   landed deadline form — compel "no later than the declared
   maximum plus the declared bound" (:1741-1743) — absorbs any
   backward step within the declared bound, negative elapsed
   included (the absolute deadline timestamp+maximum+bound is
   unaffected in kind by step direction within bound). *VM
   snapshot restore* is a domain restore under I9.1, not a crash:
   the entire serialization domain state is restored atomically
   to the same point as a declared reinitialization event
   (:1641-1651), fence marker and clock baseline rolling back
   *together* (unlike the crash case, where state survived and
   only the clock reset — the asymmetry the round-10 sentence
   targets). A snapshot predating the marker restores no marker,
   hence no fence; a snapshot postdating it restores a clock
   reading at or after the marker's (in that timeline's clock
   history, modulo the same bounded steps), so elapsed at restore
   is ≥ −bound and the deadline absorbs it. Rollback beyond the
   declared backward-step bound is a clock that is not
   "comparable across recovery" within the clause's definition —
   a precondition breach by the deployment, exactly as a
   restored-from-backup mark store was in audit-10's precedent.
   Repeated operator restores to one snapshot are declared
   restore cycles under I9.1 (each a coherent reinitialized
   timeline, epoch/seq re-seeded), not crash-recovery cycles;
   the fence maximum is an in-domain measure, and no sentence
   claims an external-wall bound across discarded timelines.
   Holds.
2. **Skew-bound declarer — holds.** The declarer problem that
   forced R7-4 in I8.4 (the *consuming host's* own clock bound,
   which endpoint metadata must not discharge) does not arise
   here: no host-side inequality consumes the fence bound. The
   declaration that states the wall maximum is the endpoint
   declaration — same sentence (:1737-1738), and U13 carries
   "bound values … per endpoint" (:2268) — and abort compulsion
   is server-internal. A deployment whose domain clock exceeds
   its declared skew/step bound has breached a declared
   precondition, the standing status of declared bounds whose
   exceedance is not runtime-detectable (cf. I10.1 horizons,
   :1923-1925). Holds.
3. **Seq-maximum unreachable while fence held — holds,
   consistent.** While the fence stands, captures for the
   draining generation are blocked (:1724-1726) but other domain
   commits (other generations/classes, status and presentation
   traffic) still advance the commit sequence, so a declared
   seq maximum can fire early under load — a declared trigger.
   In an idle domain seq distance stays 0 and cannot fire; the
   mandatory wall maximum (:1737-1738) is the measure that
   fires, and "exceedance of either declared measure compels
   abort" (:1739-1740) takes whichever comes first. There is no
   reading left on which seq-only declaration leaves wall time
   unbounded (the audit-10 R10-5(2) ambiguity), and no
   conjunction reading (either, not both). Downtime exceeding
   the maximum compels abort at recovery before any reopen
   (recovery (iii), :1729-1730). Holds.

No correction.

### R11-2 (clerical). §11/§12 completeness for round-10 items; frozen misstatements

- **§12 range stale by one round.** §12 closes "R4-era labels
  carry their R5–R9 amendments as folded into the cited clauses"
  (:2303-2304). Round 10 is folded in (R10-1 at :896, R10-2 at
  :918, R10-3 at :946, R10-5 at :1747, R10-4 at :2072) but the
  range was not advanced — the same underclaim species as
  audit-10's R10-6, recurring by construction whenever a round
  lands without touching §12.
- **§11 seed citations lag (non-blocking, same species).** U10
  cites the eligibility held predicate/lock-order (R9-2, :2265)
  without R10-4's enabling directionality; U12 cites the re-seed
  list exclusion (R9-4, :2267) without R10-1's salt freshness or
  R10-3's recorder/quiesce discipline; U13 cites the pair basis
  (R9-3, :2268) without R10-5's comparable clock, mandatory wall
  maximum, and either-exceedance rule. No row is wrong in
  substance — each points at the clause that now carries the
  round-10 text.
- **Frozen misstatements introduced in round 10: none** (§0).

**Correction R11-2.** *§12: change "R5–R9 amendments" to
"R5–R10 amendments". §11: append to U10 "(enabling-flip
directionality, R10-4)", to U12 "(salt freshness and epoch/seq
recorder/quiesce discipline, R10-1/R10-3)", and to U13 "(fence
realtime comparable clock, mandatory wall maximum, either-
exceedance compels, R10-5)".* Non-blocking; no design consequence.
(When R11-1/R11-2 themselves land, the range and citations will
want the same one-round advance — clerical bookkeeping, noted
here so the next pass need not rediscover it as a finding.)

## 4. Final recommendation

**Not stable for implementation design yet — but the remaining
set is a single sentence-level condition: one missing atomicity
clause in round 10's spent-salt prescription (landed verbatim, §1)
plus clerical §11/§12 bookkeeping.** Audit-10's prediction is
substantially vindicated, in the smallest form yet: round 10 is
the cleanest landing of the ten rounds — every prescription
present at full strength in its home clause, every propagation
site on the brief's checklist occupied (restore declaration
freshness duty, allocator conditional confined to its one site
beside the already-held flip/quiesce predicates, epoch/seq
recorder beside I1.4's list exclusion, enabling sentence inside
the derivation, fence clock composed into recovery (iii)), no
contradiction introduced, frozen semantics untouched and
unmisstated. Falsification was not *quite* confined to
verification, because one prescription carried its own small
insufficiency: a spent-salt record consulted and appended as two
acts separated by the re-seed, under no single-flight condition —
check-then-act, the shape this specification has attacked since
Q1, surviving at the operator-act layer it had not previously
been applied to. The other four round-10 prescriptions withstand
their probes outright (serialised allocator step against the
stall interleaving; record-before-visibility against gaps,
quiesce attempts, and recorder crash; deployment-act stop
against the circularity charge, with disjoint residual classes;
comparable realtime clock against snapshot rollback, declarer,
and seq-unreachability), which is the first round in which that
is true of more than the clerical item.

Minimal remaining set, in dependency order:

1. **Spent-salt atomicity (design-blocking, one sentence):**
   R11-1 — consult-and-append as one atomic reservation before
   the re-seed installs (or any rebirth issues), restore acts
   serialised single-flight, unreachable record fails closed.
   (Entropy joint bound and record-loss composition hold as
   landed; the serialised-step, recorder, flip-directionality,
   and fence-clock additions hold outright.)
2. **Clerical:** R11-2 — §12 range R5–R10; U10/U12/U13 round-10
   citations. Non-blocking.

Each R11 correction is clause-level text stated above; none
reopens frozen M4/M7 semantics, and no round-10 sentence misstates
them (§0). If R11-1 lands (R11-2 is bookkeeping), this
specification is **stable for implementation design**, and a
twelfth pass can credibly be confined to verification — with the
caveat now six times learned, stated once more because round 10
confirms it verbatim and in its smallest form: prescriptions must
be checked for self-consistency at *every* layer they touch,
including the operator acts above the domain (fresh salts were
checked across successive restores, but not across overlapping
ones), since a faithful landing of a prescription that races
itself leaves the spec exactly as inconsistent as a half-landing
would.
