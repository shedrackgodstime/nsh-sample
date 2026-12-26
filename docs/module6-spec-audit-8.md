# Module 6 Invariant Specification — Eighth Adversarial Audit (Round-7 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 7
(working tree, "revision round 7 applied"), against
`docs/module6-spec-audit-7.md` (R7-1..R7-9 — the corrections just
applied in round 7, including the R7-9 touch-ups), `docs/module6-spec-audit-6.md`
(R6-*), `docs/module6-spec-audit-5.md` (R5-*), `docs/module6-spec-audit-4.md`
(R4-*), `docs/module6-spec-audit-3.md` (D3-*), `docs/module6-spec-audit-2.md`
(C-*), `docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R7 correction treated as a claim to verify against
the round-7 text — landed clause quoted, missing / partial /
weaker-than-required flagged ("asserted outcome instead of normative
predicate" is the recurring failure shape checked), with propagation
checked across the whole spec (single abort-gate rule into
I1.5/fence-shape/I9.2(c) with a whole-spec grep for
"only if no disposition" / "first terminalization commits" remnants;
watermark definitions into I2.5 degradation; incarnation into blob
list; U13 row; §12 truthfulness); (2) **only** the round-7 additions
and their compositions falsified with fresh concrete interleavings.
The settled core (I6.1 provability, dedupe precedence, downgrade
atomicity, lane truth, no-record-free UA) is not re-litigated and
again survives untouched. Verdicts: **holds** /
**holds-with-missing-condition** / **fails**. Corrections labelled
R8-* give exact clause-level text required.

Audit-7's prediction — *an eighth pass confined to verification if
round 7 lands*, with its own caveat that prescriptions must be
checked for self-consistency, not merely landings for fidelity — is
tested honestly in §1: **round 7 landed faithfully in every home
clause at full strength; the single abort-gate rule is now genuinely
the spec's only gate rule in its home paragraph, and no
"only if no disposition" / "first terminalization commits" remnant
survives anywhere (whole-spec grep, §1)**. The prediction nonetheless
fails in strict form, for the third consecutive time in the now-
familiar shape: (a) one stale companion phrase survives in I1.5
("or declared continued waiting", directly contradicting the gate's
"(not continued waiting)"), (b) two R7-3 propagation sites the
executor copies (the I8.4(b) field enumeration, I2.5's own text)
were not updated, and (c) the definitions round 7 built its
predicates on have their own missing conditions (re-seed salt
authority and the client-observed-max disjunct; RYW scope vs
unauthenticated deployments; flip-gating of deployment acts for both
new flags). The residue is sentence-level and contains no redesign —
but an eighth pass confined to verification is not what round 7
earned, and §12 cannot yet be signed as written (R8-8).

## 0. Frozen-code verification (round-7-relevant facts re-checked)

- `record_completion` (delivery/mod.rs:1269-1320) checks only
  completed / `CertainNotApplied` / scope (:1289-1303): **no
  started/`Uncertain` precondition** — the round-7 sentence in
  I10.3(d) ("via `record_completion` (which in frozen law has **no**
  started/`Uncertain` precondition — certainty must simply not be
  `CertainNotApplied`)") is **accurate**. Verified directly this pass.
- `TransportOutcome` (:237-270) still has no abort variant;
  `Retryable { code }` can carry the distinct code. The abort wire
  code consumed in-closure (I9.2(b)/I1.4) requires no frozen change —
  unchanged from audit-7 §0, still holds.
- Token fencing remains token-equality only: lease *expiry* without
  reclaim stales nothing; only a token *change* (reclaim) fences
  non-completions. One round-7 sentence misstates this trigger
  (I1.4: "a definitive stranded by lease expiry during the loop…" —
  §3 R8-4(3)); all other round-7 token-terms sentences are accurate.
- Claim terminalization edges unchanged: exhausted candidates
  (started or unstarted, per filters) terminalize without
  incrementing — the R7-8 noun fix in I9.1 ("started or unstarted,
  per the frozen claim filters") is accurate.

## 1. R7 landing verification (job 1)

Surface landing is **faithful in every home clause**: each R7
correction appears at audit-7 prescription strength, as a normative
predicate rather than an asserted outcome. The weaknesses are the
third-round recurrence of (a) one stale companion phrase the
correction orphaned but did not delete (I1.5 "continued waiting"),
(b) cross-references asserted in the home clause but absent from the
enumerated list implementers copy (unavailable declaration in
I8.4(b)'s field list and in I2.5's text), and (c) citation staleness
in §11 (§12 is truthful in substance but names no R7 item).

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R7-1 allocator re-seed | landed | I6.2(b): "**Restore re-seeding (R7-1):** restore must not roll the incarnation allocator back to a previously issued range — a restored domain re-seeds its incarnation epoch (fresh epoch salt/random namespacing, or advance beyond the maximum value declared observed by clients pre-restore) before any rebirth issues incarnations; 'reused values void this clause' is not a conformance predicate and no deployment may rely on it. The restore declaration states the re-seeding mechanism" (:861-868) | Salt authority + client-observed-max disjunct unsafe as stated; random-collision bound undeclared — R8-1 (§3) |
| R7-2 ART flag triggers | landed | I1.5: "An executor/sink version change, and the I10.2 stuck-executor stop, suspend ART by flipping the same in-domain ART-enabled flag in a domain transaction **before or atomically with** the change serving traffic; captures committing before that flip are the declared race-window residual…, captures after it are non-conforming (R7-2)" (:216-222); I1.4 enumeration: "the ART-enabled flag row, the quiesce marker range" (:73-74) and lock order "head, ART-enabled flag, quiesce marker, dedupe/canonical, entity, causal, presentation, and fence rows" (:105-106) | Flip act is a deployment act outside the domain; "before serving" is asserted, not gated on flip commit — R8-2 (§3) |
| R7-3 single abort gate / counter / unavailable | landed in home clause; propagation partial — **one stale companion survives** | I9.2(c): "**Abort gate (defined, R7-3 — exactly one rule):** abort is lawful at any time before drain completion, including after terminalization commits — terminalizations and drain-applies already committed stand (absorbing, under the unchanged head) and enter catch-up as ordinary revisions; remaining pending ops thaw capable under the old head subject to apply-time revalidation against drain-applied state. The declared maximum fence-held duration, on expiry without drain completion, **compels abort** (not continued waiting). … no sentence of this clause bars abort after a disposition commits. **Abort counter:** durable domain state incremented atomically in each abort transaction (all abort causes for the generation count); reset only on successful head advancement (which ends the generation); reaching the declared bound flips the unavailable declaration in the same transaction" (:1662-1678); fence shape rewritten: "aborting the rotation (lifting the fence) is lawful any time before drain completion (I9.2(c) abort gate); committed dispositions stand under the unchanged head" (:1645-1647); I1.5 rewritten: "(head unchanged; abort lawful any time before drain completion per the I9.2(c) gate — committed dispositions stand)" (:242-244); I9.1 unavailable case actually present: "**Rotation-unavailable case (R7-3):** where rotation is declared unavailable for the op's generation (I9.2(c)), the Retryable endgame is the visible terminal+`Uncertain` record … and the UA endgame's exit is principal abandonment (head arrival never comes)" (:1543-1550) | (i) I1.5 still offers "**or declared continued waiting**" (:244) as a drain-timeout disposition — contradicts the gate's "(not continued waiting)" (whole-spec grep: exactly these two sites); (ii) unavailable declaration absent from I8.4(b)'s enumerated field list (:1307-1328) and from I2.5's text (:366-391), though I9.2(c) asserts both carry it (:1682-1683); (iii) fence-duration basis across crash recovery and unavailable-clearing undefined — R8-3 (§3) |
| R7-4 trusted time | landed | I8.4: "**Skew declarer (R7-4):** the skew bound used in the acceptance inequality is the **consuming host's own declared assumption for its own clock**; endpoint metadata may recommend a bound but does not discharge the host's declaration, and a host whose true skew exceeds its declared bound is outside this clause (named residual…)" (:1388-1394); "**Restore stranding:** after a fail-closed re-enrollment, receipt-branch stored evidence whose anchors were lost is **permanently** no-evidence (re-established maxima are current maxima and cannot resurrect a lost pre-revocation receipt); rescue is only via the trusted-timestamp branch or server re-issuance under the current key" (:1395-1401) | Earlier restore sentence still says evidence is no-evidence "**until** maxima are re-established" (:1414-1415) without the branch qualification — minor tension, R8-7 |
| R7-5 fetch-before-completion | landed | I10.3(d): inequality "binds servability to **every presenter in the enumerated universe entitled to duplicate-complete** (or, if presenter ≡ scope principal is required…, the declaration says so and other presenters' permanent-`Uncertain` residual is named)" (:2013-2017); "the endpoint must retain the ability to serve a snapshot ≥ its revision … to **every presenter entitled to duplicate-complete** (R7-5; the tombstone's principal only when presenter ≡ scope principal is the declared entitlement, with other presenters' named permanent-`Uncertain` residual)" (:2026-2031); joint pool: "Fetch-guard and I9.1-guard cycles draw on the **single remaining frozen attempt pool** of the record and are jointly accounted in the declaration" (:2008-2012); "`record_completion` (which in frozen law has **no** started/`Uncertain` precondition…)" (:2004-2006, frozen-verified §0) | None in home clause; compositions checked §3 R8-6 — holds |
| R7-6 watermark / RYW / pacing | landed | I1.4: "`watermark_seq` / `read_seq` are the serialization domain's **commit sequence**, advancing on every domain commit (acceptance, capture, terminal, presentation, downgrade, purge, rotation, flag transitions), distinct from entity revisions; absent that definition the `watermark_seq == read_seq` alternative below is deleted" (:125-130); "**Boundary bump set (closed):** the epoch bumps exactly on purge/minimal-expiry, rebirth, rotation (head advancement), and downgrade commits; presentation insertion does **not** bump. The epoch-equality form is sound for definitive answers because `Applied`/`Terminal` bases are absorbing within an incarnation and only boundary events break that absorbency…" (:140-147); "**Read-your-writes (R7-6):** the presenter's last committed write seq is **derived by the issuer from the primary for the authenticated scope principal** (presenter-carried values are advisory only; absent principal authentication only non-definitive answers issue); read_seq must be ≥ that seq" (:148-152); pacing: "**bound × declared per-resend wait ≥ disposition duration**, with the lease relationship declared (whether the loop may exceed the claim lease, and the reclaim consequence when it does); the product form … is valid only under that pacing…" (:166-172); I2.5 degradation in I2.5: "When the freshness proof is unobtainable (primary unreachable), answers degrade to non-definitive (Progress/Unknown class), cross-referencing the I6.1 budget/dead-evidence endgame (R7-6)" (:388-391) | RYW scope unscoped (bars definitive attempt-path answers in unauthenticated deployments if read whole-clause); commit list closedness for abort/restore commits; one expiry-vs-token imprecision — R8-4 (§3) |
| R7-7 provenance successor / flag evidence | landed in I10.3(d); home-clause propagation partial | I10.3(d): "**Precedence (R5-7/R7-7):** … 'without a successor record' means no record **other than the expiring minimal tombstone** exists **at the expiry moment and is retained beyond it** (checkable at the purge transaction: a record that transaction does not purge, e.g. a renewed tombstone in the same incarnation; presentation records are never successors)" (:1901-1907); eligibility "(i) … **as evidenced at creation**: the creating transaction conditionally reads the in-domain guarantee-class/eligibility flag for the class (the R6-2 flag pattern) — a fleet or declaration change flips that flag before the new fleet state serves minting transactions, the mixed-fleet window is the declared race residual, and provenance recording of executor/class-version alone does not discharge (i) (R7-7)" (:1931-1939), enumerated for "Rotation, abandonment, resume-revalidation, and apply-revalidation terminals" (:1929-1931) | (i) flag-read obligation lives only in I10.3(d); I6.2(b) apply (:907-912), I6.2(c) resume (:941-942), I9.2(c) rotation (:1696-1703) home clauses state (i) as bare strong-class without the flag read; renewal tx undefined — R8-5 (§3) |
| R7-8 noun fix | landed | I9.1: "terminalizes the exhausted record (**started or unstarted**, per the frozen claim filters) without incrementing" (:1520-1523) | None — frozen-verified §0 |
| R7-9 touch-ups | partial (non-blocking) | Blob incarnation added: "…and trusted-time issuance-proof digest (validity window), **incarnation,**" (:1318-1319) ✓; U13 updated: "fence-shape abort gate (single rule, R7-3), declared drain bound/timeout with ART timeout = abort-rotation, rotation-unavailable declaration surfaced in current-gen and future-gen answers" (:2125) ✓ | U6 (:2118) still cites only R5-4 independence — no R6-4 bootstrap/restore, no R7-4 skew-declarer/stranding; U10 (:2122) still no ART-enabled-flag citation; U12 (:2124) no R7-6 commit-seq/RYW/pacing citation; §12 (:2132-2164) lists every theme truthfully but names no R5/R6/R7 item and does not state that R4 labels carry their amendments — R8-8 |

**Whole-spec grep (brief's checklist):** "only if no disposition" —
absent. "first terminalization commits" — absent. "no disposition
has committed" — absent. The only gate-adjacent remnants are
"consecutive abort cycles" (:1679, now defined by the reset rule —
see §3 R8-3(2)) and I1.5's "or declared continued waiting" (:244),
which directly contradicts the gate's "(not continued waiting)"
(:1670). Watermark → I2.5 degradation ✓ present in I2.5 itself
(:388-391). Incarnation → blob list ✓ (:1319). U13 row current ✓.
§12 truthful in substance ✓ (every listed theme is in the body;
no absent text claimed), citation-stale in labels (R8-8).

## 2. Verdict summary (round-7 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) allocator re-seeding | holds-with-missing-condition | Predicate landed; salt authority unnamed, client-observed-max disjunct unsound, random-collision bound + restore epoch re-seed missing — R8-1 |
| I1.5 ART flag triggers / I1.4 enumeration | holds-with-missing-condition | Capture predicate + enumeration landed; deployment-act flip not gated on flip commit; flip-tx lock order unstated — R8-2 |
| I9.2(c) single abort gate / counter / unavailable | holds-with-missing-condition | Home clause clean and exactly-one-rule; I1.5 "continued waiting" remnant contradicts it; crash-recovery duration basis + unavailable clearing undefined; blob/I2.5 enumeration miss — R8-3 |
| I1.4 watermark seq / bump set / RYW / pacing | holds-with-missing-condition | Definitions landed and sound in main form; RYW auth scope overbroad for unauthenticated/attempt-path definitives; abort/restore in commit list unstated; expiry-vs-token slip — R8-4 |
| I10.3(d) provenance flag / successor | holds-with-missing-condition | Flag read + successor form landed in derivation clause; four home clauses not propagated; renewal tx undefined — R8-5 |
| I10.3(d) fetch-before-completion | holds | Gating, joint pool, `record_completion` precondition all frozen-accurate; closure-internal cycles coherently non-claim-consuming; entitlement discoverable at fetch time via fetch outcome + metadata — §3 R8-6 |
| I8.4 trusted-time bootstrap / re-enrollment | holds | Regress terminates at configuration act; re-issuance rescue real; one "until" wording tension — R8-7 minor |
| I9.1 guard noun / blob / §11 / §12 | holds | Noun fixed; blob incarnation landed; U6/U10/U12 + §12 label staleness non-blocking — R8-8 |

No clause **fails**: unlike rounds 5–6, no normative paragraph
contradicts itself, and every R7 home clause is at prescription
strength. The R8 set is five missing-condition corrections plus
touch-ups — smaller than R7's, and all sentence-level.

## 3. Falsification of the round-7 additions (job 2)

### R8-1. Allocator re-seeding: salt authority, the client-observed-max disjunct, random collisions, restore epoch — holds-with-missing-condition

Landing verified (§1). Compositions:

1. **Salt generation authority unnamed.** "Fresh epoch salt/random
   namespacing" (:864) — generated from what? If from the restored
   domain's own RNG/clock state (the state just rolled back), the
   "fresh" salt can repeat the discarded timeline's salt: restore
   to T0 restores the entropy state at T0. The clause needs the
   enrollment-pinning shape (I8.4/R6-4): the salt is generated by a
   source independent of the restored state, by a named act
   (operator/restore procedure, declared in the restore
   declaration), before any rebirth issues. As landed, "fresh" is
   the asserted-outcome shape inside the re-seed clause.
2. **The client-observed-max disjunct is unsound.**
   "advance beyond the maximum value declared observed by clients
   pre-restore" (:865-866). Interleaving: pre-restore, allocator
   issues incarnation 11 to a server-internal stale executor
   dispatch that no client ever observes (the I10.3(e) universe
   explicitly includes "server-internal stale executor/dispatch
   messages" as presenters). Clients declare max observed = 10.
   Restore re-seeds to >10, i.e. 11. The stale dispatch bound to
   (X, 11) now satisfies predicates in the new incarnation — the
   exact bypass re-seeding exists to exclude, through the
   disjunct the clause offers as conforming. Client-observed max is
   a lower bound on issued values, never an upper bound; only a
   high-water mark durably recorded *outside* the restored state,
   or an independent salt, discharges this.
3. **Random incarnations reintroduce the probabilistic shape
   undeclared.** The value "is a never-reused allocator output
   (monotone or random)" (:860-861). A random allocator's
   never-reused claim is probabilistic (birthday bound over the
   incarnation space, which is nowhere sized), yet unlike digest
   fingerprints (I3.1: named algorithm + stated collision bound
   inherited as precondition into every clause resting on equality)
   no bound is stated and no inheritance into the
   (incarnation, state, fence, fingerprint) predicates is declared.
   A small incarnation space makes collisions a practical
   fence-bypass, conforming to the letter.
4. **Restore re-seeds incarnations but not the boundary epoch /
   commit seq.** I9.1 declares restore a domain-reinitialization
   (:1564-1565) and R7-1 re-seeds the incarnation epoch — but
   nothing re-seeds `boundary_epoch` or the commit sequence the
   watermark predicate compares. Restored domain resets both to
   initial values; a pre-restore replica read carrying
   (epoch E0, read_seq S0) then satisfies epoch-equality and even
   seq-equality against the restored domain's fresh (E0, S0) —
   definitive answers from a discarded timeline's read. The
   incarnation re-seed and the epoch re-seed are the same act and
   must be stated together (or pre-restore reads invalidated by
   the reinitialization declaration).

**Correction R8-1.** Amend I6.2(b) restore re-seeding: *"The re-seed
salt is generated by a declared restore act from a source
independent of the restored domain state (operator procedure or
external entropy, named in the restore declaration), completed
before any rebirth issues incarnations; a salt derived from
restored RNG/clock state does not satisfy this clause. 'Advance
beyond observed maximum' is conforming only against a high-water
mark durably recorded outside the restored state; client-observed
maxima alone do not bound issued values (server-internal dispatches
may hold unobserved incarnations). Random incarnation allocators
are a probabilistic precondition: the incarnation space and
collision bound are declared, and clauses resting on incarnation
equality inherit the bound (the I3.1 form). The restore act
re-seeds the boundary epoch and commit sequence with the
incarnation epoch (or pre-restore reads are declared invalid);
epoch/seq values from the discarded timeline satisfy no freshness
predicate in the restored domain."*

### R8-2. ART flag triggers: deployment-act flip gating and lock order — holds-with-missing-condition

Landing verified (§1): the capture predicate is now the quiesce-form
predicate (flag row, held to commit), and both rows are enumerated
in I1.4's predicate list and global lock order. Two compositions:

1. **"Before or atomically with the change serving traffic" is
   asserted, not gated.** The flip is a domain transaction; serving
   traffic is a deployment act outside the domain. Nothing binds
   the deployment act to the flip *commit* (the quiesce lesson,
   unapplied here): new executor version enabled at T1, flip tx
   commits at T2 > T1. Every capture in (T1, T2) commits against
   the old closed check list under the *new* executor. The landed
   text classifies these as "the declared race-window residual" —
   but that residual was defined (:213-214, for the incident path)
   as captures committing *before the flip*, a window whose size
   is the flip tx's duration. Pre-flip *serving* stretches the
   window to however long the deployment act precedes its flip —
   unbounded, and if the flip simply never happens, captures run
   forever under the old list against the new executor, each
   "before the flip" and therefore each residual by the letter.
   The incident path is safe against this because the flip *is*
   the discovery act ("the discovering executor flips" precedes
   any further capture by construction of the incident flow); the
   version-change path has no such construction. Same shape,
   unquantified, for the eligibility flag of R7-7 ("flips that
   flag before the new fleet state serves minting transactions"
   :1935-1936): pre-flip minting under a new outside-domain fleet
   member mints chain-unbroken definitives — the mixed-fleet
   window has no stated bound.
2. **Flip-tx lock order unstated (deadlock surface).** I1.4
   mandates one global order (head → flag → marker → …) and says
   a *writing acceptance* transaction acquires head first. The
   flip transactions (ART flag, eligibility flag) are writers to
   the flag rows; if a flip tx acquires flag-then-head (e.g. to
   re-check generation), it can deadlock against a capture tx
   holding head and awaiting flag. Serialization aborts resolve
   deadlock safely (abort bound, I1.4) — so this is liveness, not
   safety — but the clause exists to close exactly this surface,
   and flip txs are the one writer class it does not name.

**Correction R8-2.** Amend I1.5 and I10.3(d) flag sentences: *"The
deployment act that enables a new executor/sink version (or a new
fleet state) for traffic completes only after the flag-flip
transaction commits (the act is gated on the flip commit, declared
in the deployment procedure); captures/mints committing before that
flip commit are the declared race residual — the window is the flip
transaction's duration, and serving traffic before the flip commits
is non-conforming, not residual. Flip transactions acquire rows in
the I1.4 global order."* (Apply identically to the I10.3(d)
eligibility-flag flip: "flips that flag before the new fleet state
serves minting transactions" → gated on flip commit, window =
flip duration.)

### R8-3. Abort gate compositions: the continued-waiting remnant, crash-recovery duration basis, unavailable lifecycle, enumeration propagation — holds-with-missing-condition

The gate itself: landed clean (§1), exactly one rule, greedily
verified — no stale "only if no disposition" / "first
terminalization" sentence survives (grep). Sub-items:

1. **Abort compositions that hold.** (a) *Aborted drain-applies
   standing under old head:* they assigned revisions in their
   drain txs and "enter catch-up as ordinary revisions" (:1665-1666);
   head unchanged, so no generation-crossing catch-up question
   arises; subset snapshots at revision ≥ theirs include the
   entity state (I5.3 atomicity). Safe. (b) *Second rotation
   attempt:* pending set re-freezes over `Accepted` only; standing
   `Applied`/terminalized records are absorbing (I2.2) and are not
   re-dispositioned — no double-disposition constructible.
   (c) *Compelled abort vs in-flight drain-apply txs:* a drain-apply
   tx predicates on (incarnation, state, fence, fingerprint) +
   apply-time revalidation predicates held to commit (I6.2(b));
   the abort tx writes marker/counter/declaration, not the record
   row. Serialization admits two orders, both safe: drain-apply
   commits first → stands (gate text); abort commits first →
   drain-apply either commits after as an ordinary capable apply
   (its revalidation predicates still held to its own commit —
   the op thawed capable under the old head, which is the
   sanctioned post-abort state) or aborts/reclassifies if the
   abort also advanced the fence. The spec does not state whether
   abort advances pending records' fence values; both readings
   are safe, but the sink-side dispatch check for pre-abort
   dispatches relies on the apply tx's own revalidation, which
   is stated. Holds, with the fence-effect-of-abort worth one
   clarifying clause (folded into the correction).
   (d) *Unavailable + fence-lifted captures:* after the bound, the
   declaration flips in the abort tx and rotation "must not
   re-attempt … while the declaration stands" (:1680-1681), so
   captures under `==head` proceed as ordinary captures under
   the unchanged head, advisory only (:1684-1685) — no immediate
   re-quiesce constructible. Holds as far as it goes; see (3).
2. **Stale companion survives in I1.5 (the one partial landing).**
   "For ART operations the drain-timeout disposition is
   **abort-the-rotation** (…abort lawful any time before drain
   completion per the I9.2(c) gate — committed dispositions
   stand) **or declared continued waiting**" (:241-245) vs
   I9.2(c) "on expiry without drain completion, **compels
   abort** (not continued waiting)" (:1669-1670). An implementer
   following I1.5 — ART endpoints' home clause — may declare
   continued waiting past the maximum fence duration: fence held,
   captures blocked by the marker indefinitely, abort counter
   never increments, unavailable never declared. Safety holds
   (nothing misapplied); liveness deadlocks in a conforming
   reading. This is audit-7 R7-3(2)'s stale-companion shape,
   reduced to one phrase: the gate's home paragraph is now clean,
   but the companion sentence its adoption orphaned was rewritten
   rather than reconciled. ("Consecutive" at :1679 is vestigial
   but now defined: reset only on head advancement ⇒ cumulative
   per generation; rename is touch-up, not correction.)
3. **Crash-recovery duration basis undefined.** The counter is
   durable and abort-tx-incremented ✓, but the *maximum fence-held
   duration* has no stated clock basis. Fence-shape recovery
   (iii) "completes disposition of the recorded set before any
   acceptance, apply, or resume reopens" (:1643-1644). Interleaving:
   marker commits at t0; crash at t0+max−ε; recovery resumes the
   fence (restarting any in-memory timer); crash again; repeat.
   No abort ever commits (counter never increments), the marker
   never lifts, captures stay blocked forever — compelled abort
   evaded by crash loop, each cycle conforming. The marker tx
   must durably record fence start (commit seq/time in domain
   terms), recovery must resume against the *original* marker
   (not a fresh fence), and duration elapses across recovery; a
   recovery that aborts counts as an abort (all causes count,
   :1675 — stated, but recovery-abort being an "abort transaction"
   for counter purposes should be explicit since recovery is a
   distinct act named in (iii)).
4. **Unavailable lifecycle: no clearing rule.** Reset "only on
   successful head advancement (which ends the generation)"
   (:1676-1677) + "must not re-attempt rotation while the
   declaration stands" (:1680-1681) ⇒ once flipped, the
   declaration is permanent for the generation *by construction*:
   the only resetting event is the event the declaration forbids.
   Interleaving: bound reached via stuck ART executor; executor
   later drains naturally under the old head (ART ops apply,
   pending set empties); rotation is now trivially drainable —
   but the declaration stands and re-attempt is barred forever.
   Permanent-per-generation may be the intent (audit-7's
   prescription said the same), but the spec never *states* it,
   and an implementer cannot tell a permanent declaration from a
   missing clearing rule. Either state permanence as the declared
   consequence or define clearing (e.g. pending set empty +
   declared re-check epoch).
5. **Enumeration propagation miss (remnant of R7-3/R7-9).**
   I9.2(c) asserts the declaration "is carried as an asserted
   field of the I8.4(b) blob and of I2.5 status answers"
   (:1682-1683) — but I8.4(b)'s field enumeration (:1307-1328)
   does not list it (incarnation was added; unavailable was not),
   and I2.5's text (:366-391) does not carry it. The obligation
   exists in I9.2(c) (normative home), so this is propagation,
   not absence — but the enumeration is what blob implementers
   copy, and audit-7's R7-3 correction explicitly required both
   carriers.

**Correction R8-3.** (i) Delete "**or declared continued waiting**"
from I1.5 (:244), or rewrite to "abort-the-rotation on drain
timeout or fence-duration expiry (I9.2(c) gate — committed
dispositions stand)". (ii) Amend fence-shape recovery (iii):
*"The marker transaction durably records fence start in domain
commit-sequence terms; crash recovery resumes the same marker
against the original start, the maximum fence-held duration
elapses across recovery, and a recovery abort is an abort
transaction for counter purposes. Abort (thaw) does not advance
pending records' fence values [or: advances them — pick one];
in-flight drain-apply transactions serialize per I6.2(b)."* (iii)
State the unavailable lifecycle: *"the declaration is permanent
for the generation (reset only on head advancement, which the
declaration itself bars) — endpoints declare this consequence —
or is cleared by [declared rule]"*. (iv) Add the unavailable
declaration (generation, metadata version) to I8.4(b)'s enumerated
fields and to I2.5's answer contents.

### R8-4. Watermark: RYW scope, commit-list closedness, pacing duty, expiry slip — holds-with-missing-condition

Landing verified (§1); definitions are real predicates now. The
epoch-equality main form and the closed bump set with the
absorbency argument hold against the audit-7 attacks (presentation
insertion not bumping is sound: a pre-insertion read answered
post-insertion returns canonical status, which the mismatched host
discards by digest comparison, and a post-insertion definitive
basis read carries the insertion in read_seq — seq-advancing,
epoch-unbumped, safe in both directions).

1. **RYW authentication scope is overbroad as landed.**
   "absent principal authentication only non-definitive answers
   issue" (:151-152) is unscoped. Read whole-clause, it bars
   *all* definitive answers absent scope-principal authentication
   — including primary synchronous attempt-path definitives under
   I6.1 in deployments the spec elsewhere contemplates without
   delivery authentication ("Deployments without delivery
   authentication count per scoped id globally", I3.2 :532-534;
   I2.5's explicit declaration "accepting outcome disclosure"
   :378-379), where the definitive issues from the primary's own
   committed tx state and RYW is discharged by tx serialization
   itself. The derivation requirement (issuer derives principal's
   last-write from primary) is a *replica-read* requirement; the
   sentence needs that scope, or unauthenticated deployments lose
   attempt-path definitives the settled core grants them.
2. **Commit-sequence list closedness.** "advancing on every domain
   commit (acceptance, capture, terminal, presentation,
   downgrade, purge, rotation, flag transitions)" (:127-129):
   the parenthetical does not obviously include abort transactions
   (marker/counter/unavailable flips), membership changes, or a
   restore re-seed (R8-1(4)). Checked candidates are all safe
   under epoch-equality (none breaks Applied/Terminal absorbency;
   unavailable is advisory for `==head`), and seq-equality merely
   becomes more conservative if they do advance it — but "every
   domain commit" with an illustrative list invites an
   implementer to omit abort commits and then pass seq-equality
   across an abort+thaw for an `Accepted`-basis answer. One
   sentence ("the list is exhaustive of commit kinds; abort and
   membership commits advance the sequence; the boundary epoch
   does not bump on them") closes it.
3. **Pacing: who waits; one expiry slip.** The pacing form
   (bound × declared per-resend wait ≥ disposition duration,
   lease relationship declared, :166-172) correctly assigns the
   wait to the host closure (the loop is "host-closure-internal"
   :160-161, so the *host transport* waits between resends — a
   blocking wait inside the single frozen `FnOnce` invocation, not
   a server backoff hint; worth one explicit clause since spinning
   vs blocking is the audit-7 complaint's substance and
   "per-resend wait" alone does not say the wait *blocks* rather
   than polls). Stranded-definitive endgame (:173-177) is correct
   except the trigger word: "a definitive stranded **by lease
   expiry** during the loop" — expiry alone strands nothing
   (token-equality fencing, §0); only reclaim (token change)
   fences the attempt-path definitive, after which
   re-presentation/reconcile is indeed the only landing. The
   fetch section already restates this in token terms (R7-5);
   this sentence reintroduces the expiry form.

**Correction R8-4.** Amend I1.4: *"The principal-authentication
requirement scopes to replica/read-path definitive answers;
primary definitive answers issued from committed transaction state
in the acceptance transaction itself (I6.1 attempt path) are
discharged by that transaction's serialization and do not require
principal-derived RYW, including in deployments declared without
delivery authentication (their read-path definitives remain
non-definitive-only absent principal auth). The commit-kind list
is exhaustive; abort, membership, and flag commits advance the
sequence without bumping the boundary epoch. The per-resend wait
is a blocking wait by the host transport inside the closure
invocation (not a server hint); total loop wall-time belongs in
the U12 load model. 'Stranded by lease expiry' reads 'stranded by
reclaim (token change) during the loop; expiry without reclaim
leaves the token unchanged and the landing intact.' "*

### R8-5. Provenance: flag-read propagation to the four home clauses; renewal tx — holds-with-missing-condition

Landing verified (§1) in the derivation clause. Compositions:

1. **The flag read is obligatory only where implementers of three
   of the four kinds don't look.** I10.3(d) enumerates all four
   kinds under the flag-read requirement (:1929-1939) — complete
   as a derivation rule. But each kind's home clause states its
   own eligibility list without the flag read: apply-revalidation
   I6.2(b) "(i) strong-class… (ii) won the conditional, and (iii)
   recorded" (:907-912); resume-revalidation I6.2(c) "definitive
   eligibility per I6.1" with no (i)–(iii) at all (:941-942);
   rotation I9.2(c) (i)–(iii) with (i) as bare strong-class
   (:1697-1703); capable-abandonment I10.2 by cross-reference to
   I10.3(d) provenance (:1828-1829 — the one adequate pointer).
   This is the recurring propagation shape (audit-7 §1 R6-3/R6-5):
   the normative obligation exists, in the clause least likely to
   be read by the implementer of the minting transaction. An
   endpoint implementing I6.2(b)'s list verbatim mints
   chain-unbroken apply-revalidation definitives with no flag
   read — conforming to its home clause, false under mixed fleet.
2. **Renewal tx racing purge.** "a renewed tombstone in the same
   incarnation" (:1906-1907) is the only concrete successor
   example, but no renewal transaction is defined anywhere: who
   renews, on what trigger, extending which horizon, predicate
   on what. If renewal exists, its race with the purge tx is
   decided by the I1.4 general form (purge predicates on the
   tombstone row/expiry read; renewal conditional-writes the same
   row; serialization orders them — renewal first ⇒ purge tx
   re-reads the extended expiry and does not purge; purge first
   ⇒ renewal aborts/reclassifies plain). That composition *holds*
   via I1.4 — but the spec never says purge txs predicate on the
   expiry value they read, and "retained beyond it (checkable at
   the purge transaction)" (:1904-1906) is checkable only under
   that predicate. If renewal does not exist in a deployment,
   the successor set may be empty by construction and the chain
   always breaks at expiry — audit-7's R7-7 correction asked for
   exactly that sentence ("in deployments where no successor can
   exist, the chain always breaks at expiry and this is stated");
   it did not land.
3. **Presentation-derived definitives and the flag — holds.**
   Presentation terminals derive from basis provenance at
   minting (:1927-1929) without a fresh (i) read; the proof for
   presented bytes is canonical fingerprint inequality against a
   chain-unbroken basis, executor-fleet-independent. No false
   definitive constructible. No correction.

**Correction R8-5.** Amend the four home clauses' eligibility
lists to carry the flag read (or an explicit "per I10.3(d)(i),
including the in-domain eligibility-flag read at creation"
pointer in each): I6.2(b) apply, I6.2(c) resume-revalidation
(state (i)–(iii) there), I9.2(c) rotation. Amend I10.3(d)
successor: *"Renewal, where offered, is a domain transaction
predicating on (incarnation, tombstone row, expiry value read);
the purge transaction predicates on the same expiry value held to
commit, so renewal/purge serialize under I1.4. In deployments
offering no renewal or successor-creating transaction, no
successor can exist and the chain always breaks at minimal
expiry — stated in the endpoint declaration."*

### R8-6. Fetch-before-completion compositions — holds

Checked against the brief's three compositions; no correction:

1. **Joint pool vs frozen counting — coherent.** Closure-internal
   fetch retry consumes no claims (retries occur inside the single
   `FnOnce` invocation of one claim — claim increment precedes
   transport exactly once); returned `Progress`/`Retryable`
   fetch-failure outcomes each consume exactly one claim cycle,
   counted in the fetch guard. The joint-pool sentence (:2008-2012)
   binds the two guards to the one `attempt_count` pool, and the
   either/or (closure-internal *or* counted cycles, :1999-2002) is
   a per-path deployment choice — no double-counting or
   zero-counting reading is conforming. Closure-internal loops
   import the R5-6 bounds, now in pacing form (R8-4's blocking-wait
   clarification applies there too, by the same cross-reference).
2. **Presenter ≡ principal at fetch time — discoverable without
   the blob.** The entitlement declaration lives in versioned
   endpoint metadata; the blob carries tier + catch-up reference
   (:1320-1323), not entitlement. At fetch time the host holds its
   authenticated principal and subset; entitlement failure *is*
   fetch-unsatisfiability, discovered by the fetch attempt itself
   (sat predicate per (principal, subset) at fetch time,
   :1985-1987), and access loss between issuance and fetch is the
   same predicate re-evaluated. Safety never depends on the host
   pre-knowing entitlement (no fetch ⇒ no completion, on all three
   paths); the residual (permanent `Uncertain` for non-entitled
   presenters) is named in the declaration (:2015-2017). A blob
   entitlement field would be defence-in-depth only. Holds.
3. **`record_completion` endgame — frozen-accurate** (§0).

### R8-7. Trusted time: bootstrap and re-issuance rescue — holds (one wording tension)

1. **Bootstrap regress — holds.** Enrollment pinning as an
   out-of-band/pre-existing-root configuration act completed
   before any announcement anchors, metadata trusted only over
   the pinned channel after pinning (:1401-1406), terminates the
   regress at a declared host assumption. No bootstrap-within-
   bootstrap constructible from the text: pinning authenticity is
   a named precondition, not discovered in retrieved metadata.
2. **Re-issuance rescue — real.** Post-re-enrollment, server
   re-issuance under the current key via status re-query
   (dedupe precedence returns the stored outcome; fresh evidence,
   fresh receipt anchor recorded after re-pinning, verifiable
   against re-established maxima over the pinned channel) rescues
   receipt-branch losses except where the underlying record has
   itself expired in the interim — that wider liveness loss is
   the declared restore residual, not a safety hole. Evidence
   issued under the current key *before* anchor loss, with no TSA
   branch, is permanently no-evidence as landed (:1395-1401) —
   correctly fail-closed; pre-repinning acceptance is excluded
   because no-evidence holds "until maxima are re-established
   over the pinned channel" and re-established maxima cannot
   resurrect lost receipts (stated). Holds.
3. **Minor tension (touch-up, folded into R8-8):** the host-restore
   sentence "stored evidence is no-evidence **until** maxima are
   re-established over the pinned channel" (:1414-1415) reads, for
   receipt-branch-only evidence, as implying recovery at
   re-establishment that the stranding sentence denies. One-word
   branch qualification ("TSA-branch evidence…; receipt-branch
   per the stranding sentence") closes it. Not a correction-grade
   gap: the two sentences compose unambiguously in the safe
   direction (no-evidence is the conservative reading of both).

### R8-8. §11 / §12 completeness — holds (non-blocking touch-ups)

§12 (:2132-2164) is truthful: every listed theme is present in the
body at the strength claimed, including all round-7 themes
(single-rule gate under "rotation-disposition atomicity and drain
bounds (I9.2(c))" :2145-2146; watermark under "the global
serializable-predicates/single-domain invariant (I1.4)" :2142-2143;
incarnation under "capability-fence epoch discipline … incl.
incarnation binding (I6.2(b)/R4-1)" :2148-2149). No overclaim —
the round-4 failure shape remains cured. Residual label staleness,
none creating a conforming-but-unsafe reading alone:

- U6 (:2118): add R6-4 (bootstrap, receipt durability, host
  restore) and R7-4 (skew declarer, stranding residual).
- U10 (:2122): add the ART-enabled flag predicate (R6-2/R7-2).
- U12 (:2124): add R7-6 (commit-seq definition, closed bump set,
  RYW derivation, pacing form).
- U13 (:2125): current ✓ (R7-3 gate, current+future-gen surfacing).
- §12: either name the R5/R6/R7 amendments or add one sentence —
  "R4-era labels carry their R5–R7 amendments as folded into the
  cited clauses" — so the list is self-auditing.
- I1.4 (:1679 companion): "consecutive abort cycles" → "abort
  cycles (cumulative per generation; reset only on head
  advancement)".

**Correction R8-8 (touch-up, non-blocking).** The citation updates
above, applied as one editorial pass with R8-3(i)'s deletion.

### Frozen-semantics misstatements introduced in round 7

Checked every round-7 sentence resting on frozen semantics:
I10.3(d) `record_completion` precondition (§0 ✓), I9.1
started/unstarted terminalizing noun (§0 ✓), abort wire code (§0
✓), crash-inside-loop → started-uncertain (§0 ✓), token-terms fetch
asymmetry (carried, accurate). **One slip**: I1.4 "a definitive
stranded by lease expiry during the loop" (R8-4(3)) — expiry vs
reclaim/token-change, the exact imprecision the fetch clause was
corrected to avoid in R6-5/R7-5. No other frozen misstatement found
in round-7 additions; client-server-truth-contract rev. 3
composition checked (catch-up ordering, lane, carriage narrowing
via fetch-before-completion — all consistent as landed).

## 4. Final recommendation

**Not stable for implementation design yet — but the remaining set
is five sentence-level missing conditions and two editorial
touch-ups, with no invariant needing redesign and nothing in the
settled core disturbed.** Audit-7's prediction is again half-
vindicated in the now-familiar shape: round 7 landed faithfully in
every home clause (verification passes; the abort gate is finally a
single clean rule with no stale "only if no disposition" remnant
anywhere, §12 does not overclaim), yet falsification was not
confined to verification, because (as in rounds 5 and 6) prescriptions
carried their own small insufficiencies (re-seed disjuncts stated
without authorities; "before serving traffic" asserted for a
deployment act; a gate adoption that rewrote rather than deleted a
companion's alternative) and two enumerated-list propagations
(blob fields, I2.5 contents, four eligibility home clauses) lagged
their home clauses by one round.

Minimal remaining set, in dependency order:

1. **Gate completeness (design-blocking only in the small):**
   R8-3 — delete I1.5's "or declared continued waiting"; durable
   fence-start basis across recovery; unavailable lifecycle stated
   (permanent or clearing rule); unavailable declaration into the
   I8.4(b) enumeration and I2.5.
2. **Definition authorities (design-blocking):** R8-1 (re-seed salt
   authority, high-water-mark correction, random-collision bound,
   epoch/seq re-seed on restore) and R8-4 (RYW scope to read paths,
   exhaustive commit list, blocking-wait pacing, token-terms slip).
3. **Flip gating:** R8-2 — both flags' flips gate the deployment
   act on flip commit (window = flip duration, not pre-flip
   serving); flip txs in global lock order.
4. **Propagation:** R8-5 — flag read into the apply/resume/rotation
   home clauses' eligibility lists; renewal predicate + no-successor
   deployments stated.
5. **Touch-ups:** R8-8 (§11 U6/U10/U12 citations, §12 label sentence,
   "consecutive" rename), R8-7(3) branch qualification of the
   restore "until" sentence.

Each R8 correction is clause-level text stated above; none reopens
frozen M4/M7 semantics — §0's frozen facts (token-equality fencing,
`record_completion`'s missing started precondition, no abort variant
in `TransportOutcome`, closure-internal retries consuming no claims)
are what several corrections consist in respecting. If items 1–4
land, a ninth pass can credibly be confined to verification — with
the caveat, now three times learned, that prescriptions must be
checked for self-consistency and for propagation into the enumerated
lists implementers copy, since a faithful landing in the home clause
plus a stale companion is still a contradiction in the spec.