# Module 6 Invariant Specification — Ninth Adversarial Audit (Round-8 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 8
(working tree, "revision round 8 applied"), against
`docs/module6-spec-audit-8.md` (R8-1..R8-8 — the corrections just
applied in round 8, including the R8-8 touch-ups), `docs/module6-spec-audit-7.md`
(R7-*), `docs/module6-spec-audit-6.md` (R6-*), `docs/module6-spec-audit-5.md`
(R5-*), `docs/module6-spec-audit-4.md` (R4-*), `docs/module6-spec-audit-3.md`
(D3-*), `docs/module6-spec-audit-2.md` (C-*),
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R8 correction treated as a claim to verify against
the round-8 text — landed clause quoted, missing / partial /
weaker-than-required flagged ("asserted outcome instead of normative
predicate" is the recurring failure shape checked), with propagation
checked across the whole spec (single abort-gate rule across
I1.5/I9.2(c) with a whole-spec grep for "continued waiting"
contradicting the gate; unavailable declaration in I8.4(b)'s
enumeration and I2.5's text; incarnation allocator in I9.1's restore
set; flag read in the apply/resume/rotation eligibility lists;
§11/§12 rows); (2) **only** the round-8 additions and their
compositions falsified with fresh concrete interleavings,
prescriptions themselves checked for self-consistency (audit-8's
standing caveat). The settled core (I6.1 provability, dedupe
precedence, downgrade atomicity, lane truth, no-record-free UA) is
not re-litigated and again survives untouched. Verdicts: **holds** /
**holds-with-missing-condition** / **fails**. Corrections labelled
R9-* give exact clause-level text required.

Audit-8's prediction — *a ninth pass confined to verification if
round 8 lands* — is tested honestly in §1: **round 8 landed at full
strength in the I1.5/I1.4/I9.2(c)/I6.2(b) home clauses; the abort
gate is genuinely single-rule spec-wide (no contradicting
"continued waiting" site survives — grep §1), the unavailable
declaration is now in both enumerations, and §11/§12 are current.**
The prediction nonetheless fails in strict form, for the fourth
consecutive time in the now-familiar shape: (a) one R8-2 arm did not
propagate (I10.3(d)'s eligibility-flag sentence is byte-identical to
round 7 — no flip-commit gating, no held-to-commit predicate, no
lock-order position, no window bound), (b) two round-8 mechanism
sentences are asserted outcomes whose guaranteeing predicate is
missing (external high-water mark with no recording/quiesce
discipline; epoch/seq "values satisfy no predicate" with no
distinctness mechanism and no place in the exhaustive commit list),
and (c) the fence-duration basis round 8 chose (commit-seq terms,
audit-8's own prescription) does not elapse across a
crash-before-any-commit recovery loop — prescription
self-inconsistency, the exact caveat audit-8 attached. The residue
is four sentence-level corrections and contains no redesign — but
an ninth pass confined to verification is not what round 8 earned.

## 0. Frozen-code verification (round-8-relevant facts re-checked)

- `record_completion` (delivery/mod.rs:1269-1320) checks only
  completed / `CertainNotApplied` / scope (:1289-1303) and on
  success sets `completed=true, terminal=None, claim=None,
  certainty=CertainApplied` (:1304-1309): **a BudgetExhausted-
  terminal record (certainty `Uncertain` if started, `NotStarted`
  if never started) accepts completion evidence and clears its
  terminal** — the round-8 fetch endgame sentence in I10.3(d)
  ("via `record_completion` (which in frozen law has **no**
  started/`Uncertain` precondition — certainty must simply not be
  `CertainNotApplied`)") is **accurate**. Verified directly this pass.
- Token fencing after the started marker is token-equality only:
  completion branches are unfenced (:1149-1179); non-completion
  branches require `claim_token == claim.claim_token` (:1145-1148,
  :1182-1191) with no lease-expiry check at outcome recording
  (expiry is checked only pre-send / at `mark_started`,
  :1093, :1114). A reclaim replaces the claim with a new token
  (`attempt_count` increment, :672-682; candidate candidacy on
  claim expiry, :649). The round-8 pacing sentence ("a definitive
  stranded by reclaim (token change) during the loop (expiry
  without reclaim leaves the token unchanged and the landing
  intact)") is **accurate**; the round-7 expiry slip is gone.
- The started marker is set in a separate transaction *before*
  the single `FnOnce` transport invocation (:1105-1135) and sets
  certainty `Uncertain` (:1123): a blocking wait inside the
  closure therefore runs on a started/`Uncertain` record, and a
  crash inside it yields started-uncertain exactly as I1.4 states.
  Closure-internal retries consume no claims (the claim increment
  precedes transport, :672).
- Claim terminalization without increment is unchanged (expired
  exhausted :625-639; unclaimed exhausted :660-670).
- `TransportOutcome` (:237-270) still has no abort variant;
  `Retryable { code }` can carry the distinct code. Unchanged (§0
  of audit-8) — still holds, no frozen change required.

## 1. R8 landing verification (job 1)

Surface landing is **faithful in the I6.2(b), I1.5 (ART arm), I1.4,
I9.2(c) and I10.3(d)-renewal home clauses**: each R8 correction
appears at audit-8 prescription strength, as a normative predicate
rather than an asserted outcome. The weaknesses are (a) the one
propagation site audit-8's R8-2 explicitly named (I10.3(d)'s
eligibility-flag sentence) was not updated, (b) two mechanisms are
stated as outcomes ("durably recorded outside", "values satisfy no
predicate") without the discipline/mechanism that guarantees them,
and (c) the fence-start basis landed in its weaker of audit-8's two
options.

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R8-1 allocator re-seed | landed in home clause; mechanism incomplete | I6.2(b): "The re-seed salt is generated by a **declared restore act from a source independent of the restored domain state** (operator procedure or external entropy, named in the restore declaration), completed before any rebirth issues incarnations; a salt derived from restored RNG/clock state does not satisfy this clause." (:887-892) "conforming only against a **high-water mark durably recorded outside the restored state**; client-observed maxima alone do not bound issued values (server-internal dispatches may hold unobserved incarnations)" (:892-896) "Random incarnation allocators are a probabilistic precondition: the incarnation space and collision bound are declared, and clauses resting on incarnation equality inherit the bound (the I3.1 form)" (:896-900) "The restore act **re-seeds the boundary epoch and commit sequence with the incarnation epoch** (or pre-restore reads are declared invalid); epoch/seq values from the discarded timeline satisfy no freshness predicate in the restored domain" (:900-904) | Recorder/quiesce discipline for the external mark unstated; epoch/seq distinctness mechanism + place in I1.4's exhaustive list unstated; random-bound declaration home unnamed — R9-1, R9-4 (§3) |
| R8-2 flag flip gating + lock order | **partial: ART arm landed full strength; eligibility arm absent** | I1.5: "**Flip gating (R7-2/R8-2):** the deployment act that enables a new executor/sink version (or new fleet state) for traffic **completes only after the flag-flip transaction commits** … captures/mints committing before that flip commit are the declared race residual — the window is the flip transaction's duration, and serving traffic before the flip commits is non-conforming, not residual. Flip transactions acquire rows in the I1.4 global order." (:233-241); ART flag position in global order: "head, ART-enabled flag, quiesce marker, …" (:105-107) | I10.3(d) eligibility sentence unchanged from round 7: "a fleet or declaration change flips that flag before the new fleet state serves minting transactions, the mixed-fleet window is the declared race residual" (:2000-2002) — no flip-commit gating, no window bound, no held-to-commit, eligibility flag absent from I1.4's predicate enumeration (:66-77) and lock order (:105-107) — R9-2 (§3) |
| R8-3 quiesce durability / counter / unavailable lifecycle + enumeration | landed in home clause and both enumerations; duration basis weaker; clearing-rule counter ambiguous | Fence basis: "the marker transaction durably records fence start in domain commit-sequence terms; crash recovery resumes the same marker against the original start, the maximum fence-held duration elapses across recovery, and a recovery abort is an abort transaction for counter purposes. Abort (thaw) does **not** advance pending records' fence values; in-flight drain-apply transactions serialize per I6.2(b) (commit-first stands; abort-first thaws capable subject to apply-time revalidation)" (:1686-1694); lifecycle: "the declaration is **permanent for the generation** (reset only on head advancement, which the declaration itself bars) … endpoints for whom a later-empty pending set should re-enable rotation must declare a clearing rule … instead" (:1737-1744); blob: "rotation-unavailable declaration (generation, metadata version) where present" (:1366-1367); I2.5: "status answers additionally carry the rotation-unavailable declaration (generation, metadata version) where it stands (advisory for `==head` ops)" (:408-410); counter rename: "abort cycles (cumulative per generation; reset only on head advancement)" (:1728-1730) | (i) Commit-seq-only start does not elapse across crash-before-commit/idle loops (§3 R9-3); (ii) declared clearing rule's counter disposition contradicts / is not folded into "reset only on head advancement" (:1726-1727) — R9-3 |
| R8-4 RYW scope / exhaustive list / blocking wait / token terms | landed | Scope: "this requirement scopes to **replica/read-path definitive answers**; primary definitive answers issued from committed transaction state in the acceptance transaction itself (I6.1 attempt path) are discharged by that transaction's serialization and do not require principal-derived RYW, including in deployments declared without delivery authentication (their read-path definitives remain non-definitive-only absent principal auth)" (:154-162); list: "the list is exhaustive of commit kinds — abort and membership commits advance the sequence without bumping the boundary epoch" (:130-132); pacing: "a **blocking wait by the host transport inside the closure invocation**, not a server hint or poll — R8-4" (:177-179); token terms: "stranded by reclaim (token change) during the loop (expiry without reclaim leaves the token unchanged and the landing intact; R8-4)" (:188-190) | Restore re-seed commit absent from / in tension with the exhaustive list — R9-4 (§3); RYW derivation and pacing compositions hold (§3) |
| R8-5 flag-read propagation + renewal predicate | landed (pointer form as prescribed) | Apply: "(i) … **as evidenced at creation (in-domain eligibility-flag read per I10.3(d))**" (:943-944); resume: "definitive eligibility per I6.1 incl. I10.3(d)(i) as evidenced at creation (in-domain eligibility-flag read)" (:977-979) — (ii) via I6.2(b)'s every-capability-transition conditional (:869-874), (iii) via I10.3(d)'s derivation list (:1994-1995); rotation: "(i) … **as evidenced at creation (in-domain eligibility-flag read per I10.3(d))**" (:1755-1756) with (ii)/(iii) stated (:1757-1761); abandonment by I10.2's pointer to I10.3(d) provenance (:1886-1887); renewal: "**Renewal (R8-5):** renewal, where offered, is a domain transaction predicating on (incarnation, tombstone row, expiry value read); the purge transaction predicates on the same expiry value held to commit, so renewal/purge serialize under I1.4. In deployments offering no renewal or successor-creating transaction, no successor can exist and the chain always breaks at minimal expiry — stated in the endpoint declaration." (:1966-1972) | Renewal winner semantics derivable via I1.4 (holds, §3); flag-read *predicate form* (held-to-commit enumeration + lock order) missing — folded into R9-2 |
| R8-6 fetch-before-completion (hold confirmed) | holds | Joint pool: "Fetch-guard and I9.1-guard cycles draw on the **single remaining frozen attempt pool** of the record and are jointly accounted in the declaration" (:2073-2075); closure-internal alternative: "either fetch retry is closure-internal within the R5-6 lease/within-attempt bounds, or returned `Progress`/`Retryable` cycles are counted in a budget guard … and the endgame is declared" (:2063-2068); `record_completion` frozen-accurate (§0) | None — compositions re-checked §3, holds |
| R8-7 trusted time (hold confirmed) | holds; touch-up landed | Host-restore qualification landed: "(stored evidence is no-evidence until maxima are re-established over the pinned channel — for TSA-branch evidence; receipt-branch evidence per the stranding sentence above)" (:1452-1456); stranding sentence as round 7 (:1434-1439) | None — bootstrap/re-issuance compositions unchanged, hold |
| R8-8 touch-ups | landed | U6 adds R6-4 bootstrap/restore + R7-4 skew/stranding (:2183); U10 adds ART-enabled flag predicate "R6-2/R7-2" (:2187); U12 adds "R7-6: commit-seq definition, closed bump set, RYW derivation, pacing form" (:2189); U13 current + R7-3 (:2190); §12: "R4-era labels carry their R5–R8 amendments as folded into the cited clauses" (:2225-2226); "consecutive" gone (grep: absent) | None blocking (U13 could cite R8-3's basis/lifecycle — non-blocking, §3) |

**Whole-spec grep (brief's checklist):** "continued waiting" —
exactly two sites, both negations agreeing with the gate: I1.5
"(never continued waiting past the declared maximum, never
terminalization)" (:264-265) and I9.2(c) "**compels abort** (not
continued waiting)" (:1720). No contradicting site survives; the
single abort-gate rule now governs I1.5, fence-shape and I9.2(c)
without a stale companion. "Only if no disposition" / "first
terminalization commits" — absent. Unavailable declaration in
I8.4(b) enumeration ✓ (:1366) and I2.5 text ✓ (:408-410).
Incarnation allocator in I9.1 restore set ✓ ("**the incarnation
allocator state**" :1599). Flag read in apply ✓ / resume ✓ /
rotation ✓ eligibility lists. §11 U6/U10/U12 ✓, §12 label sentence
✓, truthful in substance (every listed theme present at claimed
strength; no round-8 absentee claimed).

## 2. Verdict summary (round-8 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) allocator re-seeding (salt / high-water / random) | holds-with-missing-condition | Salt + random-bound + client-max rejection landed sound; external high-water branch lacks recording-duty and allocator-quiesce discipline — race reuses issued range — R9-1 |
| I1.5/I10.3(d)/I1.4 flag flip gating, predicates, lock order | holds-with-missing-condition | ART arm landed full strength (gating, window, lock order, held predicate); eligibility arm not propagated: no gating bound, no held-to-commit form, no I1.4 enumeration/order position — R9-2 |
| I9.2(c) quiesce marker / fence basis / counter / unavailable | holds-with-missing-condition | Marker predicate, recovery-abort counting, thaw-fence, permanence all hold; commit-seq-only fence start does not elapse across crash-before-commit loops; clearing-rule counter disposition unstated — R9-3 |
| I1.4 watermark commit-seq / RYW scope / pacing | holds-with-missing-condition | RYW scope, exhaustive-list sentence, blocking wait, token terms landed; RYW-source and pacing-reclaim compositions hold; restore re-seed vs exhaustive list + epoch distinctness mechanism missing — R9-4 |
| I10.3(d) provenance successor / renewal | holds | Renewal predicate form, purge predicate, no-successor deployments all landed; winner semantics follows I1.4; flag computed at creation unaffected by renewal-less deployments; presentation-after-renewal sound — §3 |
| I10.3(d) fetch-before-completion / joint pool | holds | Closure-internal cycles coherently non-claim-consuming; `record_completion` endgame frozen-verified (§0) — §3 |
| I8.4 trusted time | holds | Bootstrap regress, re-issuance rescue, TSA-branch qualification landed — §3 |
| Blob / I2.5 / I9.1 restore set / §11 / §12 | holds | unavailable in both enumerations; allocator in restore set; U6/U10/U12 + §12 sentence current — §3 |

No clause **fails**: no normative paragraph contradicts itself
(the eligibility-flag sentence is the *old* round-7 sentence, not a
new contradiction; the high-water and epoch sentences state correct
outcomes whose guaranteeing predicates are missing, not outcomes
themselves reversed). The R9 set is four missing-condition
corrections — two propagation/partial landings, two round-8
prescription self-insufficiencies. Smaller than R8's five, and
none touches the settled core.

## 3. Falsification of the round-8 additions (job 2)

### R9-1. Allocator re-seeding: the high-water branch has no recording duty and no quiesce — holds-with-missing-condition

Landing verified (§1). Compositions:

1. **Salt branch — holds.** Regress terminates correctly: the salt
   is generated by a named declared restore act from a source
   independent of restored state, completed before rebirth — the
   enrollment-pinning shape (I8.4/R6-4, audit-8 R8-7 held): an
   out-of-band operator act is the terminating assumption, not a
   value derived from the restored domain. A salt coinciding with
   the discarded epoch's salt would roll the allocator back to a
   previously issued range, which the clause's umbrella sentence
   ("restore must not roll the incarnation allocator back to a
   previously issued range", :884-885) forbids outright; the random
   branch's collision bound (3) covers the probabilistic residue.
   No bootstrap-within-bootstrap constructible from the text.
2. **High-water branch — the mechanism does not guarantee its
   umbrella.** "'Advance beyond observed maximum' is conforming
   only against a high-water mark durably recorded outside the
   restored state" (:892-894) names no recorder, no recording
   moment, and no stop on issuance during the restore act.
   Interleaving: restore declaration prepared; external mark
   recorded at 10; allocator (still issuing in the not-yet-switched
   discarded timeline — nothing in the landed text quiesces it
   during the restore act, and "completed before any rebirth"
   binds only the restored domain) issues 11 to a server-internal
   dispatch that no client observes (the exact presenter audit-8
   R8-1(2) constructed); restore re-seeds beyond the recorded
   mark 10 → 11; the in-flight dispatch bound to (X, 11) now
   satisfies predicates against post-restore incarnation-11
   records. Every mechanism sentence is satisfied (mark durably
   outside, advance beyond it, clients declared nothing); only the
   umbrella outcome is violated — the asserted-outcome shape,
   inside the re-seed clause itself. This is audit-8's own
   prescription incompleteness (its correction text required
   "durably recorded outside" and nothing more), checked for
   self-consistency as instructed: a mark that lags issuance, or
   is read while issuance continues, bounds nothing. The salt
   branch is immune (namespacing is timing-independent); the
   high-water branch is not.
3. **Random branch — holds; declaration home unnamed (touch-up).**
   Inheritance into fence predicates is explicit ("clauses resting
   on incarnation equality inherit the bound", :898-900 — the
   (incarnation, state, fence, fingerprint) conditional of
   I6.2(b)/I9.2(c)/I10.3(d) rests on incarnation equality by
   construction, so the bound reaches every fence predicate).
   "Declared" has no named home for the non-restore case (the
   restore declaration states the *mechanism*, :904-905); folded
   into the correction below as one phrase.

**Correction R9-1.** Amend I6.2(b)'s high-water sentence: *"'Advance
beyond observed maximum' is conforming only under all of: (a) the
allocator durably records each issued incarnation value in the
outside-restored-state mark before that incarnation is released for
use or dispatch (the allocator is the recorder; clients declare
nothing); (b) the restore act stops issuance — the allocator is
quiesced before the mark is read for re-seeding, and no incarnation
is issued between that read and completion of the re-seed; (c) the
branch is used only by monotone allocators (random allocators rely
on the salt branch under their declared collision bound). The
incarnation space and collision bound are declared in the endpoint
declaration (the re-seeding mechanism in the restore declaration)."*

### R9-2. Eligibility-flag flip: the R8-2 arm that never propagated — holds-with-missing-condition

Landing verified partial (§1). The ART arm holds completely:
flip-commit gating, window = flip duration, serving-before-commit
non-conforming, flip txs in the I1.4 global order (whose flag
position is named, :106), capture predicate held to commit with
the quiesce form (:225-227). Deadlock surface for ART flips closed
as audit-8 required (capture takes head→flag, flip takes the same
global order; no flag→head cycle constructible).

The eligibility arm — audit-8 R8-2's explicit "(apply identically
to the I10.3(d) eligibility-flag flip)" — did not land:

1. **Gating asserted, window unbounded (audit-8 R8-2(1) shape,
   second flag).** I10.3(d) still reads "flips that flag **before**
   the new fleet state serves minting transactions, the
   mixed-fleet window is the declared race residual" (:2000-2002).
   Interleaving: new fleet member serves minting transactions at
   T1; eligibility-flag flip commits T2 ≫ T1 (or never — a flag
   flip is a domain transaction a deployment act can simply not
   perform). Every mint in (T1, T2) conditionally reads the *old*
   flag under the new outside-domain fleet and mints
   chain-unbroken definitives; each is "before the flip" and
   therefore residual by the letter — an unbounded window, the
   exact defect R8-2 closed for captures. I1.5's landed gating
   sentence does not cover it: its flag-flip antecedent is the
   ART-enabled flag of I1.5's paragraph, and flips of the two rows
   are distinct transactions no sentence couples.
2. **Predicate form and lock order absent.** The minting
   transactions "conditionally read" the flag (:1998) with no
   held-to-commit form (contrast the ART flag's explicit "held to
   commit — the R5-3 quiesce predicate form", :226-227, and
   downgrade's explicit held form, :2012-2014) and the flag row
   appears neither in I1.4's predicate enumeration (:66-77) nor in
   its global lock order (:105-107). Two consequences: (i) phantom
   — a minting tx reads eligible in snapshot, the fleet-change
   flip commits, the mint commits after it (flip commits inside
   the mint tx's window, unbounded by flip duration) unless the
   flag row is a held predicate; (ii) deadlock surface —
   "flip transactions acquire rows in the I1.4 global order"
   (I1.5 :240-241) has no position to apply to this flip tx, and
   minting txs' acquisition order relative to the flag row is
   unstated — flag→canonical vs canonical→flag cycles remain
   constructible exactly as audit-8 R8-2(2) described for ART
   flips (serialization aborts keep this liveness, not safety).
   The apply/resume/rotation home-clause pointers landed in R8-5
   say "flag read" without the held form (§1) — propagation of the
   *pointer* is complete, propagation of the *predicate* is not.

**Correction R9-2.** Amend I10.3(d)'s eligibility sentence and
I1.4: *"The deployment act that enables a new fleet/declaration
state for minting transactions completes only after the
eligibility-flag flip transaction commits (declared in the
deployment procedure, as I1.5 for the ART flag); mints committing
before that flip commit are the declared race residual — the
window is the flip transaction's duration, and serving minting
transactions before the flip commits is non-conforming, not
residual. The creating transaction's eligibility-flag read is a
conditional predicate held to commit (the I1.5 form). The
guarantee-class/eligibility flag row is added to I1.4's predicate
enumeration and to the global lock/acquisition order [state its
position]; eligibility-flag flip transactions and minting
transactions acquire rows in that order."* (Apply the
held-to-commit wording in the I6.2(b) apply, I6.2(c)
resume-revalidation and I9.2(c) rotation pointers.)

### R9-3. Fence duration basis: commit-seq-only start does not elapse across crash-before-commit loops; clearing-rule counter — holds-with-missing-condition

Landing verified (§1). Sub-items:

1. **Marker predicate / phantom direction — holds.** Capture txs
   predicate-lock the marker range held to commit (:1704-1706);
   the fence tx inserting the marker and recording the pending
   set is a predicate reader under I1.4's general form (pending
   set is its read predicate; conflicts abort and reclassify,
   :78-82). Both directions serialize on the common marker-range
   predicate: capture-first → fence insert conflicts, fence
   retries and records the capture; fence-first (capture reading
   marker absence during the uncommitted fence tx) → capture's
   range lock conflicts, capture aborts and reclassifies. The
   reversed phantom is constructible only if the capture's lock
   is a row lock on an existing marker row, which the
   "predicate/key-range lock on the marker … a capture racing
   the quiesce transaction aborts" normative sentence excludes —
   a gap-covering lock is a design-phase discharge of a stated
   predicate, not a spec gap. Holds.
2. **Marker tx crashed pre-commit — holds (disposition implicit;
   correction (b) makes it explicit).** No marker committed ⇒ no
   fence started, no recorded set, captures that proceeded
   serialized lawfully before any fence (transactionality,
   Q1 crash paragraph), abort counter unchanged (no abort tx
   committed), rotation may re-attempt with a fresh marker/start.
   The fence-shape recovery rule (iii) binds only a committed
   marker. No unsafe disposition constructible; one clarifying
   sentence removes the only reading under which a recovered
   system might honour an uncommitted fence (folded into the
   correction for completeness, not because a conforming reading
   currently permits it).
3. **Fence-start basis — seq-only does not elapse (audit-8
   R8-3(3) attack, surviving in commit-seq terms).** The marker
   records start "in domain commit-sequence terms" (:1687). The
   audit-8 interleaving was wall-clock: crash at t0+max−ε,
   resume, crash, repeat — compelled abort evaded, captures
   blocked in every window forever, each cycle conforming.
   In seq terms: recovery crashes *during its first disposition
   transaction, before any commit*, repeatedly (single-class
   domain: the fence blocks the only captures that could advance
   the sequence; stuck-executor disposition attempts abort
   without committing). commit_seq never advances; elapsed
   seq-distance is identically 0 at every recovery; wall time is
   unbounded; the maximum fence-held duration never expires in
   the only terms the marker recorded. The landing thus chose
   the weaker of audit-8's two prescribed bases ("commit
   seq/time") and the attack survives the choice — prescription
   self-inconsistency, fourth occurrence of audit-8's caveat
   shape. Safety holds throughout (fence blocks captures;
   nothing misapplies) — liveness only.
4. **Recovery-abort counting and counter durability — holds.**
   "a recovery abort is an abort transaction for counter
   purposes" (:1689-1690) + "durable domain state incremented
   atomically in each abort transaction (all abort causes for
   the generation count); reset only on successful head
   advancement" (:1724-1727): recovery aborts across fence-shape
   recovery increment the same durable counter, and nothing but
   head advancement resets it. Stated at full strength.
5. **Abort-thaw vs in-flight drain-apply dispatch — holds,
   composed correctly.** Abort does not advance fence values
   (:1691); a pre-abort drain-apply dispatch's sink check
   (state, fence, incarnation, fingerprint — I6.2(b) :911-913)
   therefore still matches post-thaw — and matching is
   *correct*, not stale: thaw restores capability under the
   unchanged old head ("thaw capable subject to apply-time
   revalidation", :1693-1694; gate :1717-1718), so the dispatched
   executor applying post-thaw is an ordinary capable apply
   whose apply tx revalidates held predicates (I6.2(b)
   parallelism: abort-first transactions either commit as
   ordinary applies or abort/reclassify — both sanctioned
   post-abort states, neither a blind write). The dispatch was
   issued under the same head the thaw restores; no
   generation-crossing application is constructible. Holds.
6. **Unavailable lifecycle — permanent default holds; declared
   clearing rule leaves the counter contradictory.** Permanence
   is now stated as declared consequence with the self-barring
   reset stated (:1738-1741) — audit-8 R8-3(4) closed. But the
   alternative escape ("must declare a clearing rule … instead",
   :1741-1744) composes with "reset **only** on successful head
   advancement" (:1726-1727, :1729-1730): an endpoint declaring
   clearing (pending-empty + re-check) has no stated authority
   to reset the counter on clearing, so the counter stands at
   the bound; the next abort increments past it and "reaching
   the declared bound flips the unavailable declaration in the
   same transaction" (:1727-1728) re-flips after a single cycle.
   Clearing as written cannot restore a full abort budget —
   either that is intended (clearing buys one attempt) or the
   clearing event is a second reset exception. The spec must
   pick; currently both sentences are absolute and the
   composition is undefined. Liveness/clerical, not safety.

**Correction R9-3.** Amend I9.2(c)'s fence-duration basis:
*"(a) The marker transaction records fence start as a pair:
(commit sequence at marker commit, domain-clock timestamp of
marker commit). The declared maximum fence-held duration elapses
on wall-duration exceedance measured from that timestamp (and on
commit-sequence distance if the bound is declared in sequence
terms); crash recovery resumes the same marker against the
original pair on both measures — idle or crash-before-commit
recovery cycles therefore cannot hold the fence past the maximum.
(b) A marker transaction crashed before commit started no fence:
no marker, no recorded set, captures proceeded lawfully, the
abort counter is unchanged, and rotation may re-attempt. (c) A
declared clearing rule for the unavailable declaration must state
the abort counter's disposition on clearing (reset, as a second
named reset exception to the head-advancement rule, or retained
with the re-flip threshold stated)."*

### R9-4. Watermark: restore re-seed vs the exhaustive commit list; RYW source and pacing compositions hold — holds-with-missing-condition

Landing verified (§1). Sub-items:

1. **RYW derivation source and unauthenticated scope — hold.**
   Landed scope sentence (:154-162) states exactly the required
   scoping: replica/read-path definitives derive the
   authenticated scope principal's last-write seq from the
   primary; primary attempt-path definitives (I6.1) are discharged
   by the acceptance transaction's own serialization *including
   in deployments declared without delivery authentication*,
   whose read-path definitives "remain non-definitive-only absent
   principal auth". No conforming reading bars attempt-path
   definitives in unauthenticated deployments. Principal identity
   source composed: status/read paths require scope-principal
   authentication (I2.5 :397-399) or degrade (unauthenticated →
   non-definitive-only, landed); asserted (unverified) principal
   strings are already excluded as identity basis by I3.2's
   counting precondition (:550-554) and I2.5's query conditions.
   A spoofed-low derived seq is constructible only by presenting
   an *authenticated-as* principal that is not the scope
   principal — excluded by I2.5's requirement, not by RYW itself.
   Holds.
2. **Pacing: blocking wait vs frozen started-marker — holds;
   stranded endgame named.** Blocking wait inside the closure
   runs after `mark_started` (frozen §0): the record is
   started/`Uncertain` throughout the block. Long block →
   lease expiry alone changes nothing (token-equality fencing)
   → reclaim (only where the started record is reclaimable at
   all — frozen claim filters exclude `Uncertain` without a
   valid idempotency declaration, delivery/mod.rs:651-654, a
   deployment declaration the lease relationship now requires
   stating, :180-182) → token change → attempt-path definitive
   fenced (`StaleAttemptIgnored`, certainty unchanged). Endgame
   named in the clause itself: "lands only via re-presentation/
   reconcile paths (I6.1)" (:188-191) — re-presentation under a
   fresh current claim, or reconcile re-mint at the current
   attempt generation on the started/`Uncertain` record (I6.1
   recovery advice :829-831; reconcile requires precisely
   started/`Uncertain` + current generation, delivery/mod.rs:
   952-979). No stranded-but-unlandable definitive constructible
   from the blocking wait. Holds. (Pre-existing product-form
   caveat :181-184 is settled text, not re-litigated.)
3. **Exhaustive commit list vs restore re-seed — missing
   condition (the one R9-4 gap).** The list is declared
   exhaustive (:130) and enumerates acceptance, capture,
   terminal, presentation, downgrade, purge, rotation, flag
   transitions, abort, membership. A restore re-seed *is* a
   domain commit of a kind not in the list, and its seq treatment
   is contradictory across the two landed sentences if read as
   list members: as a list commit it must "advance the sequence"
   in the old timeline (old_seq+1 under the old epoch — which
   would leave pre-restore (epoch, seq) pairs one step from
   satisfying equality after one further commit); as R8-1's
   re-seed it must *reset/namespace* epoch and seq to values the
   discarded timeline never held (:900-904) — an operation no
   intra-timeline commit performs. Compounding it, "re-seeds …
   with the incarnation epoch" names no distinctness mechanism:
   an implementation resetting epoch/seq to initial values (the
   natural reading of "re-seed" a counter) satisfies the sentence
   and violates the next ("values from the discarded timeline
   satisfy no freshness predicate") exactly when post-restore
   (E0, S0) again pairs with a pre-restore read (E0, S0) — audit-8
   R8-1(4)'s interleaving, now wearing an outcome sentence
   instead of a mechanism. Asserted-outcome shape, second
   instance this round (cf. R9-1). Safety-relevant (definitive
   answers from a discarded timeline's read), hence correction
   grade despite its one-sentence size; the epoch-equality +
   seq-equality predicate it feeds is in I1.4's home clause.

**Correction R9-4.** Append to I6.2(b)'s epoch/seq re-seed
sentence (and cross-reference from I1.4's exhaustive list):
*"The restore re-seed of boundary epoch and commit sequence is a
domain-reinitialization act, not a sequence-advancing commit in
the discarded timeline and not a member of I1.4's intra-timeline
exhaustive commit list; it establishes a new epoch/sequence
namespace whose values are distinct from every discarded-timeline
value — namespaced by the re-seed salt, or beyond externally
recorded epoch/sequence high-water marks under the same
recorded-at-issuance and quiesce discipline as the incarnation
mark (R9-1) — never reset to initial values."*

### R9-5 (hold). Renewal / successor compositions

Checked against the brief's three compositions; no correction:

1. **Renewal vs purge winner semantics — holds via I1.4.**
   Both predicates are now stated in matching form (renewal on
   (incarnation, tombstone row, expiry value read); purge on the
   same expiry value held to commit, :1966-1970). Winner
   semantics follow without further text: renewal commits first
   → purge's held predicate on the old expiry value fails at
   commit → purge aborts and reclassifies from committed state
   (I1.4 :80-82), re-reading the extended expiry and not purging
   this cycle; purge commits first → renewal's row/expiry
   predicate fails → renewal aborts/reclassifies, chain break
   stands. "Checkable at the purge transaction" (:1963-1964) is
   now checkable under a stated predicate. Holds.
2. **No-successor deployments: pre-expiry eligibility
   unaffected — holds.** The flag is "computed once, at terminal
   creation, and never recomputed at downgrade or at duplicate
   return" (:1985-1987); a canonical terminal created pre-expiry
   with an eligible basis carries its provenance through
   minimal-tombstone retention and duplicate return derives the
   wire bit from the blob's provenance class (:1361-1365)
   regardless of whether renewal exists. Renewal-less
   deployments change only the expiry moment's consequence
   (chain always breaks, stated :1970-1972) — post-expiry
   terminals plain, pre-expiry terminals exactly as before.
   Holds.
3. **Presentation-derived definitives after renewal — holds.**
   Renewal is an in-place expiry extension of the same tombstone
   row in the same incarnation (its predicate is on that row);
   presentation eligibility derives from basis outcome +
   provenance "in the same incarnation" (:1992-1994) and
   presentation re-derivation predicates on the basis incarnation
   (:528-530) — both continuity conditions are renewal-invariant.
   A presentation minted pre-renewal against the basis remains
   coupled to the (renewed) tombstone's retention exactly as
   I3.2's "retained exactly while … its minimal tombstone is
   retained" (:533-535) measures it; a presentation minted
   post-renewal derives from the renewed basis's preserved
   provenance verbatim (renewal predicates on row+expiry only;
   no field other than expiry is a renewal transition output).
   No false definitive and no chain break constructible. Holds.

### R9-6 (hold). Fetch-loop joint pool compositions

Re-checked; no correction:

1. **Closure-internal cycles vs guard accounting — coherent.**
   Closure-internal fetch retry happens inside the single
   `FnOnce` invocation of one claim (frozen §0): it consumes no
   claims and therefore correctly draws nothing from the joint
   pool; it is bounded instead by the lease/within-attempt
   bounds the fetch sentence cross-references (:2064-2065) and
   the R8-4 blocking-wait pacing of I1.4. Returned
   `Progress`/`Retryable` fetch-failure outcomes each consume
   exactly one claim cycle, counted in the fetch guard. The
   either/or is a per-path deployment choice; the joint-pool
   sentence (:2073-2075) binds fetch-guard + I9.1-guard cycles
   (including the terminalizing cycle-consuming claim attempt,
   I9.1 :1560-1565, frozen delivery/mod.rs:660-670) to the one
   remaining pool. No double-counting and no zero-counting
   reading is conforming. Long closure-internal fetch blocking
   past the lease lands completions unfenced and strands
   non-completions by token change — the token-terms asymmetry
   is stated in the fetch clause itself (:2059-2062). Holds.
2. **`record_completion` endgame — frozen-verified (§0).**
   BudgetExhausted-terminal + `Uncertain` (started) records
   accept completion and clear the terminal; never-started
   exhausted records (certainty `NotStarted`) likewise pass the
   sole certainty check. The spec's endgame sentence (:2068-2072)
   is accurate in both cases. Holds.

### R9-7 (hold). Trusted time, §11/§12, frozen misstatements

- **Trusted time:** bootstrap regress terminates at the
  enrollment-pinning configuration act (audit-8 R8-7, unchanged
  this round); re-issuance rescue real; the R8-7 touch-up landed
  (TSA-branch qualification, :1453-1456). Holds.
- **Salt regress (completes R9-1 check):** terminates at the
  named operator restore act (R9-1(1)) — no in-band bootstrap
  constructible. Holds.
- **§11/§12:** U6/U10/U12 citations landed, U13 current, §12
  label sentence landed, "consecutive" gone. Non-blocking
  residuals, no correction required: U13 could cite R8-3's
  fence-start basis and permanent lifecycle beside R7-3; U12's
  "pacing form" citation could spell "total loop wall-time in
  the load model" (the product form at I1.4 :176-179 already
  carries it). §12 overclaims nothing — every round-8 theme it
  implies via the label sentence is present at claimed strength.
  Holds.
- **Frozen-semantics misstatements introduced in round 8:**
  checked every round-8 sentence resting on frozen semantics —
  pacing token terms (§0 ✓), blocking-wait-in-closure geometry
  (§0 ✓), crash-inside-loop → started-uncertain (§0 ✓),
  `record_completion` precondition (§0 ✓), fetch token asymmetry
  (carried, accurate). **None found.** The round-7 expiry slip
  is fixed and no new slip of its species appears; the fetch
  clause's token terms and I1.4's now agree. Client-server-truth-
  contract rev. 3 composition checked (catch-up ordering, lane,
  carriage narrowing via fetch-before-completion) — consistent
  as landed.

## 4. Final recommendation

**Not stable for implementation design yet — but the remaining set
is four sentence-level missing conditions with no invariant
needing redesign and nothing in the settled core disturbed.**
Audit-8's prediction is again half-vindicated in the now-familiar
shape: round 8 landed faithfully in every home clause it touched
(verification passes; the abort gate is a single clean rule
spec-wide with no "continued waiting" remnant; both captures of
the unavailable declaration landed; §12 does not overclaim), yet
falsification was not confined to verification, because (as in
rounds 5–8) prescriptions carried their own small insufficiencies
— a high-water mark stated without its recording duty or quiesce,
a fence start recorded in the one basis that cannot elapse during
a crash loop, an epoch re-seed stated as outcome without
mechanism or list membership — and one named propagation site
(I10.3(d)'s eligibility sentence, audit-8 R8-2's explicit
"apply identically") lagged its home clause by one round.
This is the narrowest residue yet: four corrections, each
one-to-three sentences.

Minimal remaining set, in dependency order:

1. **Restore discipline (design-blocking):** R9-1 (high-water
   recorder = allocator at issuance, issuance quiesced across
   mark-read/re-seed, monotone-only branch, bound declared in
   endpoint declaration) and R9-4 (epoch/seq re-seed as
   reinitialization outside the exhaustive list, values distinct
   from every discarded-timeline value, never reset).
2. **Eligibility-flag predicate (design-blocking):** R9-2 —
   flip-commit gating with flip-duration window at I10.3(d),
   held-to-commit predicate form in all four home clauses,
   flag row into I1.4's enumeration and lock order.
3. **Fence clock (design-blocking in the small):** R9-3 —
   fence start as (commit seq, wall timestamp) pair elapsing on
   wall exceedance across recovery; pre-commit-crash disposition
   sentence; clearing-rule counter disposition.

Each R9 correction is clause-level text stated above; none
reopens frozen M4/M7 semantics — §0's frozen facts (token-only
fencing after the started marker, `record_completion` clearing a
BudgetExhausted terminal, no abort variant in `TransportOutcome`,
closure-internal retries consuming no claims) are what several
corrections consist in respecting, and no round-8 sentence
misstates them. If items 1–3 land, a tenth pass can credibly be
confined to verification — with the caveat, now four times
learned, that prescriptions must be checked for self-consistency
(mechanisms that guarantee their umbrella outcomes, bases that
elapse in the failure shape they were built for) and for
propagation into the enumerated lists implementers copy, since a
faithful landing in the home clause plus an un-updated companion
sentence is still a contradiction in the spec.
