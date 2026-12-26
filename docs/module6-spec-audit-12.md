# Module 6 Invariant Specification — Twelfth Adversarial Audit (Round-11 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 11
(working tree, "revision round 11 applied"), against
`docs/module6-spec-audit-11.md` (R11-1/R11-2 — the corrections just
applied in round 11), `docs/module6-spec-audit-10.md` (R10-*),
`docs/module6-spec-audit-9.md` (R9-*), `docs/module6-spec-audit-8.md`
(R8-*), `docs/module6-spec-audit-7.md` (R7-*),
`docs/module6-spec-audit-6.md` (R6-*), `docs/module6-spec-audit-5.md`
(R5-*), `docs/module6-spec-audit-4.md` (R4-*),
`docs/module6-spec-audit-3.md` (D3-*), `docs/module6-spec-audit-2.md`
(C-*), `docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`).

Method: (1) every R11 correction treated as a claim to verify against
the round-11 text — landed clause quoted, missing / partial / weaker
flagged ("asserted outcome instead of normative predicate" is the
recurring failure shape checked), with propagation checked across
the whole spec (atomic reservation into I6.2(b)'s salt-freshness
paragraph itself, not merely §11; single-flight and fail-closed
wording; §12 range; U10/U12/U13 citations; stale-companion grep);
(2) **only** the round-11 additions and their compositions falsified
with fresh concrete interleavings, prescriptions themselves checked
for self-consistency (audit-11's standing caveat). The settled core
(I6.1 provability, dedupe precedence, downgrade atomicity, lane
truth, no-record-free UA) is not re-litigated and survives untouched.
Verdicts: **holds** / **holds-with-missing-condition** / **fails**.
Corrections labelled R12-* give exact clause-level text required.

Audit-11's prediction — *a twelfth pass confined to verification if
R11-1 lands* — is tested honestly in §1–§3 and **this time it
holds**: R11-1 and R11-2 landed verbatim at prescription strength in
their home clauses, and every composition the brief probes
(crashed-act waste, reservation-without-install and its re-restore,
overlapping acts and their serialisation points, fail-closed scoped
to the record mode, U13 against its body) closes under the landed
text read as a whole. The sole residue is the one-round §11/§12
citation lag audit-11 itself pre-noted (:481-483 of audit-11) —
clerical, non-blocking, and recorded here as R12-1 so the bookkeeping
is not lost, not as a substantive finding. No clause in round 11
**fails**, and no substantive clause needs a missing condition.

## 0. Frozen-code verification (round-11-relevant facts re-checked)

Round 11 introduces **no new claim resting on frozen client
semantics** — its substantive correction is server-side (restore
salts) and its clerical correction is §11/§12 text. Re-checked
unchanged this pass, for the record:

- Non-completion outcomes including `DefinitivelyNotApplied` remain
  claim-token fenced (`StaleAttemptIgnored` for stale executors,
  `delivery/mod.rs:1182-1194`); `record_completion` checks only
  completed / `CertainNotApplied` / scope (:1289-1303) and sets
  `completed, terminal=None, claim=None, CertainApplied`
  (:1304-1309); reconcile generation gating at :977 unchanged.
- No round-11 sentence cites frozen client semantics, and none
  contradicts `client-server-truth-contract.md` rev. 3 (the salt
  discipline is receiver-side; the contract's evidence/horizon
  rules are untouched). **No frozen-semantics misstatement
  introduced in round 11 found.**

## 1. R11 landing verification (job 1)

Surface landing is **faithful — verbatim at prescription strength —
in every home clause**, and propagation is complete at every site
the brief names, with one clerical exception recorded in §3/R12-1.

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R11-1 spent-salt atomic reservation + single-flight + fail-closed consult | landed verbatim in home clause (I6.2(b) salt-freshness paragraph, not merely §11) | "either independent entropy with a declared salt space and collision bound (the I3.1 form), or an outside-restored-state record of salts already used, **consulted and appended atomically by the act as a reservation before the re-seed is installed or any rebirth issues** (restore acts for the domain are serialised single-flight; a consult that cannot reach the record fails closed) — and a salt not fresh under the declared mode does not satisfy this clause (R11-1). (Reservation-before-install wastes the salt on a crashed act — mark-ahead, the safe direction throughout.)" (:902-910) | None found — composition probes in §3 all hold |
| R11-2 §12 range | landed verbatim | §12: "R4-era labels carry their **R5–R10 amendments** as folded into the cited clauses" (:2308) | Range now lags round 11 itself by the pre-noted one round — R12-1 (§3, clerical) |
| R11-2 U10 citation | landed verbatim | U10: "eligibility-flag held predicate and lock-order position (R9-2), **enabling-flip directionality (R10-4)**" (:2270) | None found |
| R11-2 U12 citation | landed verbatim | U12: "(D3-G3/R4-17/R7-6/R9-4/**R10-1/R10-3**: commit-seq definition, closed bump set, RYW derivation, pacing form, **salt freshness and epoch/seq recorder/quiesce discipline**, restore re-seed outside the exhaustive list)" (:2272) | R11-1's label sits in U13 instead — R12-1 (§3, clerical) |
| R11-2 U13 citation | landed verbatim (targets were round-10 citations) | U13: "fence-start pair basis and clearing-rule counter disposition (R9-3) ; **fence realtime comparable clock, mandatory wall maximum, either-exceedance compels (R10-5)**" (:2273) | Fence citations accurate vs body (§3); trailing salt clause topically belongs to U12 — R12-1 |

**Propagation checklist (brief job 1), all present:** the
atomic-reservation sentence is in I6.2(b)'s salt-freshness paragraph
itself (:902-910, immediately under "**Salt freshness (R10-1):** …
never reused across successive restores", :897-900), composed with
the restore declaration's generic duties ("the restore declaration
states how freshness is guaranteed", :900; "The restore declaration
states the re-seeding mechanism", :953-954). Single-flight
serialisation is stated for restore acts in the same sentence
("restore acts for the domain are serialised single-flight",
:905-906). Fail-closed on an unreachable record is stated in the
same parenthetical ("a consult that cannot reach the record fails
closed", :906-907), backed by the freshness tail (:907-908).
§12's range advanced to R5–R10 (:2308). U10/U12/U13 carry their
round-10 citations (:2270, :2272, :2273). The header carries round
11 and "pending twelfth adversarial pass" (:3-8).

**Whole-spec grep (stale companions):** "consulted and appended
atomically" occurs exactly once (:903-904) — the home clause.
No occurrence of "appended by the act on completion", "on
completion of the re-seed", or "consulted by the act before
rebirth" without atomicity remains anywhere in the spec; the only
other "before rebirth" phrasing is the pre-existing umbrella
"completed before any rebirth issues incarnations" (:895-896),
which the reservation-before-install sentence (:904-905) strictly
strengthens. "single-flight" occurs exactly once (:906); "fails
closed" in the salt context exactly once (:907). Salt/record sites
are confined to I6.2(b) (:888-954) plus the §11 citations — I9.1's
restore set retains "**the incarnation allocator state**"
(:1648-1649) inside the restored state, with the outside record
and marks correctly *outside* that set by definition, and no
companion sentence contradicts the reservation ordering. Status
header and labels: "(R11-1)" at :908 is the only substantive
round-11 label; "(R11-1)" also appears in U13 (:2273, see R12-1).

## 2. Verdict summary (round-11 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) spent-salt reservation (R11-1) | holds | Atomic reservation before install/rebirth + single-flight + fail-closed landed at prescription strength; crashed-act waste is mark-ahead; reservation-without-install safely spent (re-restore consults); overlapping acts excluded per branch (record atomicity / mark windows / distinct salts); fail-closed correctly scoped to the record mode, mode declaration-level |
| §11 U13 fence citations (R11-2) | holds | Pair basis, clearing-rule counter, realtime clock + mandatory wall + either-exceedance all cited and accurate vs I9.2(c) body |
| §11/§12 completeness for R11 items | holds-with-missing-condition (clerical, non-blocking) | R10 citations landed (R11-2 applied); R11's own labels lag one round in §12 range and U12, with R11-1 cited in U13 — the lag audit-11 pre-noted — R12-1 |
| Frozen semantics touched by round 11 | holds | Round 11 adds no frozen-client claim; §0 re-verified, no misstatement — §3 |

No substantive clause carries a missing condition, and no clause
**fails**. The R12 set is one clerical bookkeeping item, pre-noted
in audit-11; it touches no invariant.

## 3. Falsification of the round-11 additions (job 2)

### R11-1. Atomic reservation: waste, crash composition, serialisation points, mode scoping all hold — holds

Landing verified (§1). Brief sub-items, in order:

1. **Reservation-before-install wastes the salt on a crashed act —
   holds (mark-ahead).** The reservation is a durable append to the
   outside-restored-state record that must succeed *before* the
   re-seed is installed or any rebirth issues (:903-905); the
   parenthetical names the consequence ("wastes the salt on a
   crashed act — mark-ahead, the safe direction throughout",
   :908-910). Mark-ahead is the spec's standing safe direction
   (incarnation mark ahead of release, :912-914; epoch/seq mark
   ahead of an aborted commit, :946-947): a spent-but-unused salt
   is a gap in the salt namespace, never a reuse, and the umbrella
   outcome is "never reused across successive restores" (:899),
   not density. Waste is bounded by crashed acts (one entry per
   crashed restore attempt) — a record/salt-space sizing matter
   for the restore declaration, liveness only. A crash *during*
   the atomic step is decided by atomicity itself: either the
   append is durable (salt spent, install barred until a fresh
   reservation — item 2) or it is not (no reservation exists, so
   by the before-install ordering no install or rebirth has
   occurred under that salt, and the retry may reserve again).
   No interleaving issues an incarnation or epoch/seq value under
   a salt whose reservation is not durable. Holds.
2. **Crash between reservation and install; re-restore must consult
   — holds, composed.** Salt spent in the outside record, domain
   unrestored: no value was issued under the salt (reservation
   precedes install *and* any rebirth, :904-905), so nothing
   observed in the discarded timeline can collide with a later
   timeline. The re-restore is a new act under the same
   declaration: it consults the record (which now contains the
   wasted salt), the freshness tail bars any salt "not fresh
   under the declared mode" (:907-908), and its own reservation
   appends a different salt before its install. The three
   sentences compose with no additional condition: reservation-
   before-install (nothing issued), outside-restored-state record
   (survives the crash and the unrestored domain alike), consult-
   and-append-atomically (the retry's consult sees the spent
   salt). A retry that instead *resumes* the crashed act in place
   is the same act, not a successive restore — the salt it
   installs was reserved by that act before any issue, and the
   record already holds it. Holds.
3. **Two restore acts, single-flight serialisation point — holds.**
   The brief's question is where serialisation lives, and whether
   the race shape recurs one level up. Per branch:
   (a) *Spent-record mode:* the serialisation point is the
   outside-restored-state record's atomic consult-and-append
   (:903-905), not the domain quiesce (which lives inside the
   state being discarded and governs only mark windows, below).
   Install(S) requires a prior successful reservation(S); two
   atomic steps on one record serialise, so the second consult
   sees S spent and the freshness tail bars it — even if the
   single-flight *admission* of two controllers raced (check-
   then-act at the operator layer), the same salt cannot be
   reserved twice, and two different salts SA ≠ SB installed in
   either order are successive restores in distinct namespaces
   (no incarnation or epoch/seq equality crosses). The
   single-flight sentence (:905-906) is a normative predicate on
   the acts in the spec's standing idiom for deployment acts
   (cf. flip gating, accepted since R7-2/R9-2: the act "completes
   only after" the flip commits, discharged by the declared
   procedure, mechanism in the declaration) — at contract level
   the predicate is what is required; naming a lock mechanism
   would be API design, out of scope.
   (b) *Entropy mode:* overlapping acts draw independent salts;
   namespaced values collide only under the declared bound
   (:901-902) — the accepted I3.1-form residual, not a silent
   lie. Where distinctness for epoch/seq or incarnations rides
   the high-water branch instead of the salt, the window
   predicates are domain-global (a restored instance is the same
   domain re-initialized, :937-939, not a second domain): the
   allocator is quiesced before the mark read with "no
   incarnation is issued between that read and completion of
   the re-seed" (:915-918), and the serialization domain is
   quiesced between mark read and re-seed completion with "no
   domain commit in that window" (:948-950). Interleaving: acts
   A and B both read mark M=100; A completes and serves commits
   inside B's window — those commits violate B's window
   predicate, so the interleaving is non-conforming deployment
   behaviour, excluded by the predicate. If A completes but
   serves nothing observable (no commits, no issuances, no
   proofs) before B installs from the same starting values,
   there is no observed value to reuse and no lie. If B reads
   the marks A recorded, B re-seeds beyond them. Every
   reuse-critical overlap is thus either excluded by a window
   predicate or harmless for want of observed values — the
   one-level-up race has no satisfying interleaving.
   The domain quiesce is therefore not asked to do the record's
   job in (a), and in (b) it does its own job (mark currency
   against commits) exactly as audit-11 held for R10-2/R10-3.
   Holds.
4. **Fail-closed vs entropy mode; mixed-mode acts — holds.** The
   fail-closed parenthetical is scoped inside the record
   disjunct (:902-907): an entropy-mode deployment has no consult
   to fail, needs no record reachability, and is governed by its
   declared space/bound (:901-902) — correctly, since requiring
   the record there would couple an immune mode to an
   unnecessary store. The mode is elected by the *restore
   declaration* ("the restore declaration states how freshness
   is guaranteed — either … or …", :900-902), not improvised per
   act. Mixed-mode composition closes by conjunction of the
   umbrella and the mode definitions: the outcome is "never
   reused across successive restores of the domain" (:899),
   unqualified by mode or declaration version; a record-mode act
   consults "an outside-restored-state record of salts already
   used" (:902-903) — *already used*, unqualified — so a record
   missing salts spent under a prior entropy declaration does
   not satisfy the description (the same definitional holding
   audit-11 accepted for record loss, R11-1(3) there: the
   deployment contradicts the predicate rather than satisfying
   it, and the freshness tail denies the licence, :907-908); an
   entropy act after record-mode acts draws against the declared
   bound, which as an I3.1-form precondition is sized by the
   deployment for its restore history. A deployment that
   switches modes must therefore make the new mode's predicate
   true over the whole history (complete the record, or size
   the bound) — that duty is already in the landed sentences;
   no mixed-mode interleaving satisfies every sentence and
   reuses a salt. Holds.

No correction.

### R11-2. U13 row vs body; §11/§12 completeness; frozen misstatements

- **U13 fence citations — accurate.** Body: fence start recorded
  as a pair "(commit sequence at marker commit, domain-clock
  timestamp of marker commit)" (:1736-1738, R9-3's basis),
  timestamp from a "declared realtime domain clock comparable
  across crash and recovery" with declared skew/step bound,
  "wall maximum (mandatory)", optional commit-sequence maximum,
  "exceedance of either declared measure compels abort",
  measured from the original pair on both measures (:1739-1746,
  R10-5), and the clearing rule carrying "the abort counter's
  disposition on clearing (reset … or retained with the re-flip
  threshold stated) (R9-3)" (:1810-1813). U13 row (:2273): "fence-
  start pair basis and clearing-rule counter disposition (R9-3) ;
  fence realtime comparable clock, mandatory wall maximum,
  either-exceedance compels (R10-5)" — pair basis ✓, clearing
  counter ✓, realtime clock + mandatory wall + either-exceedance
  ✓. All three brief items cited, labels correct. The row's
  trailing "; spent-salt atomic reservation (R11-1)" is accurate
  as a citation of landed text but topically belongs to U12's
  head-restore policy (:2272), not to rotation disposition —
  bookkeeping only (R12-1).
- **§12 range / U12 for round 11 — the pre-noted one-round lag.**
  §12 advanced to "R5–R10 amendments" (:2308), exactly as R11-2
  prescribed; because round 11 has now landed, the range omits
  R11 (whose label sits at :908), and U12's label list ends at
  R10-1/R10-3 (:2272) with R11-1 cited only in U13. This is the
  lag audit-11 flagged in advance ("When R11-1/R11-2 themselves
  land, the range and citations will want the same one-round
  advance — clerical bookkeeping, noted here so the next pass
  need not rediscover it as a finding", audit-11 :481-483). No
  row is wrong in substance — U12's "salt freshness" citation
  points at the clause that now carries the R11-1 text — and §12's
  acceptance list reaches the salt discipline via "incarnation
  binding (I6.2(b)/R4-1)" (:2296-2297). Non-blocking.
- **Frozen misstatements introduced in round 11: none** (§0).

**Correction R12-1 (clerical, non-blocking).** *§12: change
"R5–R10 amendments" to "R5–R11 amendments". §11 U12: amend "salt
freshness and epoch/seq recorder/quiesce discipline" to "salt
freshness (spent-salt atomic reservation, single-flight acts,
fail-closed consult, R11-1) and epoch/seq recorder/quiesce
discipline". §11 U13: delete the trailing "; spent-salt atomic
reservation (R11-1)".* (Pre-noted in audit-11; no design
consequence. When R12-1 itself lands, the range will want the
same one-round advance if the convention is kept — bookkeeping,
not a finding for a thirteenth pass.)

## 4. Final recommendation

**Stable for implementation design.** Audit-11's prediction is
vindicated in full: the twelfth pass was confined to verification.
R11-1 landed verbatim at prescription strength in its home clause
— atomic reservation before install or any rebirth, single-flight
restore acts, fail-closed consult, freshness tail, mark-ahead
parenthetical, all inside I6.2(b)'s salt-freshness paragraph with
no stale companion anywhere in the spec — and R11-2 landed
verbatim in §12's range and the U10/U12/U13 citations, each
accurate against its body clause. Falsification of the round-11
additions found no gap: reservation waste is the safe direction;
reservation-without-install composes through the outside record
and the re-restore's consult; overlapping acts are excluded per
branch (record atomicity as the salt serialisation point,
domain-global mark windows, distinct entropy salts under the
declared bound) with no residual one-level-up interleaving; and
fail-closed is correctly scoped to the record mode under a
declaration-level mode election whose umbrella spans modes.
Frozen semantics are untouched and unmisstated.

Minimal remaining set:

1. **Clerical only:** R12-1 — §12 range R5–R11; R11-1 citation
   moved to U12 (and off U13). Non-blocking; pre-noted in
   audit-11; apply as bookkeeping whenever §11/§12 next opens.

No substantive correction is required. With R12-1 recorded as
bookkeeping, this specification is **stable for implementation
design**: the invariant set — I6.1 provability, dedupe
precedence, downgrade atomicity, lane truth, no-record-free UA,
capability fencing with restore re-seeding, and the salt
freshness discipline now atomic under reservation — withstands
its twelfth adversarial pass without amendment to any clause.
