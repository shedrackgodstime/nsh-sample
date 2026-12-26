# Module 6 Invariant Specification — Fifth Adversarial Audit (Round-4 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 4
(working tree, "revision round 4 applied"), against
`docs/module6-spec-audit-4.md` (R4-1..R4-19 — the corrections just
applied in round 4), `docs/module6-spec-audit-3.md` (D3-*),
`docs/module6-spec-audit-2.md` (C-*),
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R4 correction from audit-4 treated as a claim to
verify against the round-4 text — landed clause quoted, missing /
partial / weaker-than-required flagged, with propagation into
companion clauses checked (I8.4(b) blob field list, I2.3 enumeration,
§11 rows U4/U6/U10–U13, §12 list, minimal-tombstone tuple, I10.2
abandonment site, I9.1 restore set); (2) round-4 additions and their
compositions falsified with fresh concrete interleavings. Settled
core criteria are **not** re-litigated (per brief): I6.1 provability,
dedupe precedence, downgrade atomicity, D3-LANE lane truth,
no-record-free UA — all verified as surviving in §0/§1 and excluded
from §3 attacks.
Verdicts: **holds** / **holds-with-missing-condition** / **fails**.
Corrections labelled R5-* give exact clause-level text required.

Audit-4's prediction — *a fifth pass should be confined to
verification rather than falsification if round-4 lands faithfully* —
is tested honestly in §1: **the prediction fails**. Five corrections
(R4-9..R4-13) did not land at all in their home clauses, while §12
lists them as accepted; several landed corrections did not propagate
into companion clauses. What landed, landed near-verbatim and its
core criteria largely survive §3 — the failures are again
concentrated in bindings, propagations, and compositions of the
round-4 additions themselves.

## 0. Frozen-code verification (newly checked this pass)

- Attempt invocation shape (`attempt`/`attempt_after_initiation` →
  `attempt_inner`, delivery/mod.rs:1029-1063, 1065-1257): the
  transport is `FnOnce(&DeliveryIntent) -> TransportOutcome`, invoked
  **exactly once** (:1135). A persisted started marker precedes the
  call (:1105-1133; `certainty = Uncertain`, `uncertain_since_ms`
  set) and an already-started claim refuses transport
  (:1117-1130 → `StartedUncertain`). Completion outcomes
  (`Applied`/`AcceptedResponsibilityTransferred`) land **unfenced**
  (:1149-1179); all non-completion outcomes including
  `DefinitivelyNotApplied` and `UserActionable` are token-fenced
  (:1182-1191; UA landing :1244-1248). `fenced` is token-equality
  only (:1145-1148), not lease-expiry-checked at recording time.
- Claim counting: `attempt_count` increments at claim
  (`claim_next` :672, `claim_specific` :808) before any transport;
  claim eligibility terminalizes exhausted unstarted records
  without starting them (:660-670, :796-807) and excludes
  `terminal`/`user_actionable_code` records (:646-650, :788-792).
  `resume_after_user_action` (:1322-1345) is a purely local clear.
- Reconcile (`reconcile_started` :920-1020): `NotApplied` requires
  `DownstreamStatus` source (:921-925), certainty `Uncertain`
  (:952-954), `attempted_generation == attempt_count` (:977-979),
  `observed_at >= uncertain_since` (:980-984). `ExternalOutcome`
  (:352-357) has **no UA variant** — UA cannot be constructed into
  `StartedEvidence` (:360-368). `record_completion` (:1269-1320)
  is unfenced and has no generation/ref/source binding.
- Transport retries inside one frozen attempt are therefore
  possible **only** as host-closure-internal loops before the
  single `FnOnce` return (§3 R5-6); there is no frozen loop.

Round-4 core criteria that **survive** this pass (verified, not
re-litigated): I6.1 committed-Terminal provability + dedupe-wins
race; I9.2(a) dedupe precedence; single-transaction downgrade
atomicity; C-LANE-1/D3-LANE (only `completed`, :1369-1379,
unblocks); I6.2(b′) no-record-free UA; Q2 OperatorAssertion scoping
and I9.4 unfenced-path qualification (R4-18 items 1–2, §1).

## 1. R4 landing verification (job 1)

Surface landing is split: R4-1..R4-8 and R4-14..R4-17 landed
near-verbatim in their home clauses; **R4-9, R4-10, R4-11, R4-12 and
R4-13 are absent from their home clauses** (pre-round-4 text
retained word-for-word), and §12 nonetheless lists them as accepted.
The recurring weakness is again propagation: a field/epoch/duty
introduced in one clause is not carried into the companion clause
that must consume it (incarnation into the minimal tuple/restore
set/blob; strong-class into the provenance flag; remedy-class/fence/
tier into the blob list that sibling clauses already cite).

| R4 | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R4-1 fence incarnation | partial | I6.2(b): "**Every** such transaction must conditionally transition on **(canonical row identity including incarnation, state, capability_fence = value read…, presented fingerprint)**" (:760-763); "expiry-and-rebirth creates a new incarnation value stored with the record" (:767-769); drain-apply + rotation terminalization in increment list (:760) | Incarnation absent from minimal tuple (:1627-1628), I8.2 binding (:1085-1087), blob list; restore set (:1332-1335) omits incarnation allocator; I10.3(e) universe (:1695-1709) still client-only (no stale executor messages); allocator uniqueness unstated — R5-1 |
| R4-2 apply revalidation | partial | I6.2(b): "**Apply-time revalidation (R4-2):** every apply transaction… must revalidate… If revalidation fails… transition… to `Terminal(code)` (definitive eligibility per I6.1 with provenance per I10.3(d))" (:787-796); propagated to Q6 concurrency (:957-964) | Apply `capable→Terminal` not enumerated in I2.3 (same defect R4-3 fixed for siblings); I10.3(d) eligible-list omits apply terminals and strong-class condition — R5-2 |
| R4-3 I2.3 + capable binding | partial | I2.3: "**Completeness (R4-3):**… *UA-suspended → Terminal(code)* by resume-revalidation (I6.2(c)/R4-2); *Accepted(capable) → Terminal(code)* and *UA-suspended → Terminal(code)* by rotation disposition (I9.2(c)); *Accepted(capable) → Terminal(abandoned)* by principal abandonment (I10.2), exempting ART-issued records per I1.5" (:271-278); I6.2(d) capable binding "(scoped id, capability_fence at abandonment issuance, single-use nonce)" (:852-857) | I10.2 site still says "(Abandonment signals obey I6.2(d) epoch binding per D3-F3.)" (:1567-1568) — suspension-instance reading, contradicts (d); no ART exemption at I10.2 site — R5-9 |
| R4-4 ART incident | landed | I1.5: executor/sink identity+version bound (:126-128), in-domain sink (:129-130), "without re-performing any listed check" (:131-133), "**Non-conforming capture incident (R4-4):**… already-landed client completions are **uncorrectable**" (:145-153); U10 row (:1776) | Landing faithful; incident mechanics (detection duty, status surface, rotation consequence) falsified — R5-2 |
| R4-5 ART quiesce | landed | I1.5 "drain… **with quiesce**… atomically quiescing new ART issuance and new capable captures… frozen at quiesce" (:159-164), "**abort-the-rotation** (head unchanged; fence lifted only if no disposition has committed) or declared continued waiting — **never terminalization**… declares rotation unavailable" (:164-169); same in I9.2(c) (:1416-1426) | Landing faithful; predicate form + fence-shape abort atomicity + discoverability falsified — R5-3 |
| R4-6 fence recovery | partial | I9.2(c) fence shape (i)–(iii) verbatim (:1403-1415); single-tx bound sentence (:1399-1402) | U13 row **not** updated — still "atomic-with-head disposition, declared drain bound/timeout, ART must drain or rotation blocked" (:1779), pre-quiesce/pre-recovery text |
| R4-7 rotation eligibility | partial | I9.2(c): "**Eligibility (R4-7):**… (i) strong-class… (ii) won the (incarnation, state, fence) conditional… (iii) recorded in provenance… wire bit derived from (iii)" (:1432-1440) | (i) not propagated into I10.3(d) flag derivation (:1647-1650 lists only conditional-win) — R5-7 |
| R4-8 provenance | partial | I10.3(d): "chain… **breaks exactly at minimal-tombstone expiry without a successor record**;… **copies `definitive_provenance` verbatim — computed once, at terminal creation, never recomputed**" (:1635-1640); J1 list now "(I3.2, I6.1, I8.2, I10.3(c), **I10.3(d)**)" (:384-385); U4 row (:1770) | Tuple lacks incarnation + algorithm-id fields sibling clauses require (:1627-1628 vs I3.1 :377-379); break/successor wording conflict — R5-7 |
| R4-9 fetch-before-completion | **missing** | — (retained text: "contract §4 canonical-carriage **is satisfied by the catch-up reference + host obligation to fetch before projecting; hosts must not project** from the reduced form alone" :1680-1683; issuance-time bit :1690-1692) | No completion gate, no fetch-time per-(principal,subset) predicate, no tombstone-extension sentence — R5-5 |
| R4-10 trusted-time independence | **missing** | — (retained text: "e.g. **issuer clock** with declared maximum skew…, trusted timestamping, or **key-epoch sequence tracked by the host**" :1212-1215; "after host receipt time + skew" :1223-1225) | The two forgeable examples stand as satisfying; no independence/digest-binding/receipt-anchoring — R5-4 |
| R4-11 blob completeness | **missing** | — (retained list :1170-1180 ends at "canonical payload integrity for full Applied"; catch-up ref scoped to `Applied` only) | Remedy class, fence/challenge, alg id, key-id/time-proof, tier/projection-unavailable marker, minimal-Terminal catch-up ref, provenance class all absent — while I2.5 (:304-306), I6.2(f) (:899-900), I10.3(d) (:1691) already cite the blob for them — R5-9 |
| R4-12 token placement/reissue | **missing** | — (retained: tokens "unguessable, single-use" :1145-1147, no request-side placement; I8.3 tuple "injective over (verified issuer…, scope, operation_id, outcome)" :1100-1101, no issuance instance) | Envelope-token poison path open; reissue shape unstated; verbatim-binds-outcome sentence absent |
| R4-13 atomicity scope | **missing** | — (retained rationale: "only this host atomicity prevents stale-attempt evidence from landing as current" :1152-1154) | No host-internal scope sentence; no server-side-transition disclaimer |
| R4-14 per-principal auth | landed | I3.2: "per-principal counting is valid only where presentation requires **verified** scope-principal authentication (asserted principal strings do not partition)"; global cap (:441-456); U11 row (:1777) | Global cap = bound × universe vacuous if universe unbounded — minor, §3 R5-9 |
| R4-15 loop bound | landed | I3.2: "**predicate lock on (canonical row identity, retention tier)** held to commit… downgrade and minimal-expiry acquire same predicates (canonical → presentation)… reclassify iterations bounded… non-recorded plain `Terminal`" (:410-420); I1.4 counts them (:108-109) | — |
| R4-16 future-gen UA | partial | I6.2(f): "**Future-generation UA is its own remedy class (R4-16)**… resume triggered by head advancement… or by principal remedy; abandonment available regardless… `Terminal(generation_abandoned)`… declared initial fence and binding values carried in the UA blob/status answer (I8.4(b))" (:888-900); I9.1 budget edge + no-claim discovery + budget-guarded poll (:1315-1327) | Binding-values-in-blob cross-ref dangling (R4-11 missing); stale-claim + reconcile preconditions falsified — R5-8 |
| R4-17 lock order/host sizing | landed-but-weaker | I1.4 verbatim: "**Lock acquisition order is independent of logical precedence:** head-row first… read-only path… freshness proof"; "**host sizes** frozen attempt budgets"; "**within-invocation abort retry**… without recording an outcome per abort"; watermark sentence (:118-121); U12 row (:1778) | Watermark predicate weaker than required (capability, not checked-at-issuance); abort signal + lease unstated — R5-6 |
| R4-18 residual text | partial | Items 1 (Q2 :346-350), 2 (I9.4 :1476-1482 "on the unfenced paths"), 4 (I10.2 "stops **new** ART issuance" :1552-1557) landed; 5/6 via R4-6/R4-17 | Item 7 (§4 satisfaction) **not** landed — follows R4-9 |
| R4-19 §11/§12 | partial | U10/U11/U12/U4 rows updated (:1770, :1776-1778); §12 lists R4-1..R4-17 items (:1802-1814) | U6 row stale D3-P4 (:1772); U13 row stale; U1 row omits I10.3(d); **§12 overclaims R4-10/11/12/13** as accepted while body lacks them |

**Verification summary:** 19 R4 items checked. Fully landed:
R4-4, R4-5, R4-14, R4-15. Landed with propagation gaps:
R4-1, R4-2, R4-3, R4-6, R4-7, R4-8, R4-16, R4-17, R4-18, R4-19.
Wholly missing from home clauses: R4-9, R4-10, R4-11, R4-12, R4-13.
§12's acceptance list is therefore false for five items — a
spec-internal inconsistency, not merely an omission.

## 2. Verdict summary (round-4 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) fence + incarnation | holds-with-missing-condition | Allocator/tuple/restore/signal-presentation undefined — R5-1 |
| I6.2(b) apply-time revalidation | holds-with-missing-condition | Terminal derivation (strong-class, flag, I2.3) missing — R5-2 |
| I1.5 ART incident | holds-with-missing-condition | No detection duty, status surface, or rotation consequence — R5-2 |
| I1.5/I9.2(c) ART quiesce + abort-rotation | **fails** (fence shape) | Abort unavailable after first disposition; quiesce predicate unstated; unavailable un-discoverable — R5-3 |
| I8.4 validity window | **fails** (R4-10 missing) | Forgeable examples retained — R5-4 |
| I10.3(d) reduced evidence | **fails** (R4-9 missing) | Completion precedes fetch; §4 MUST asserted away — R5-5 |
| I1.4 lock order / watermark / within-attempt retry | holds-with-missing-condition | Watermark check-at-issuance + lease/signal unstated — R5-6 |
| I10.3(d) provenance chain | holds-with-missing-condition | Successor/precedence + strong-class propagation — R5-7 |
| I6.2(f)/I9.1 future-gen UA | holds-with-missing-condition | Stale-claim burn uncounted; reconcile preconditions unstated; blob ref dangling — R5-8 |
| I8.4(b) blob / I8.3 / I8.4(a) | **fails** (R4-11/12/13 missing) | Sibling clauses cite unenumerated fields — R5-9 |
| §11/§12 completeness | **fails** | U6/U13/U1 stale; §12 overclaims — R5-9 |
| I9.2(c) rotation shape/eligibility (home clause) | holds-with-missing-condition | R4-6/R4-7 text faithful; compositions in R5-3/R5-7 |

## 3. Falsification of the round-4 additions (job 2)

### R5-1. Fence incarnation: allocator, tuple, restore, and the presented-fingerprint predicate — holds-with-missing-condition

R4-1's conditional is now required of every transition including
rotation drain-apply and terminalization (:760-763), and incarnation
scoping is stated (:767-773). Four lifecycle holes remain:

1. **Allocator and storage unstated.** "Expiry-and-rebirth creates a
   new incarnation value stored with the record" — stored where,
   taken from what monotone source? The minimal tuple
   `(scoped_id, fingerprint_digest, outcome, revision?,
   terminal_code?, definitive_provenance)` (:1627-1628) has no
   incarnation field, so downgrade either drops the binding (the
   exact stale-executor hole R4-1 closed, reopened at downgrade) or
   carries it undeclared. Restore is worse: I9.1's set (:1332-1335)
   lists "capability fences and suspension states" but not the
   incarnation allocator; a restored domain can reissue an
   incarnation value already observed, revalidating prior-incarnation
   executor messages wholesale.
2. **Presented-fingerprint vs signal-only presentations.** Every
   transition predicates on "presented fingerprint". Remedy and
   abandonment signals travel *outside* the fingerprint-scoped bytes
   (I6.2(d) :837-855) and placement mechanics are deferred (U2/U14).
   A signal-only presentation (abandon a suspended op without
   re-presenting its bytes — the natural shape for payload-changing
   abandonment, where the principal sends a new op plus an abandon
   signal for the old) presents **no** fingerprint: the predicate is
   unsatisfiable as written, or "presented" silently means "stored",
   which reopens the stale-executor reading for signal txs. Resume
   is satisfiable only under the unstated assumption that remedy
   presentations re-present the full original bytes. The predicate
   must define its operand per transition kind.
3. **Drain-apply increment has no observer.** Drain-apply is now a
   capability transition (fence increments, :760). Post-drain the
   record is `Applied` (absorbing); the increment is observable
   nowhere — no clause puts fence value in `Applied` evidence (blob
   list lacks it, R4-11), and a stale second executor is already
   excluded by the state predicate alone. Harmless, but it means the
   increment list asserts a transition with no consuming predicate —
   the recurring asserted-outcome shape. Either name the observer
   (sink fence check on dispatch messages) or drop drain-apply from
   the increment list and rely on state+fingerprint there.
4. **Presenter universe still client-only.** I10.3(e) enumerates
   retries/backups/manual/credentialed-replay (:1695-1709) but not
   server-internal stale executor messages — the very presenters
   incarnation binding exists to fence. A deployment enumerating
   only client presenters satisfies I10.3(e) literally while its
   queue workers replay across rebirth (excluded only if (1)'s
   allocator+predicate-fingerprint are fixed).

**Correction R5-1.** Amend I6.2(b)/I10.3(d)/I9.1: *"The incarnation
value is a never-reused allocator output (monotone or random);
reused values across rebirth or restore void this clause. The
minimal tombstone carries `incarnation` and the fingerprint
algorithm identifier; presentation records carry the incarnation
they were minted against. The (incarnation, state, fence,
fingerprint) conditional reads **presented fingerprint = stored
fingerprint** for signal-only presentations (remedy/abandon signals
presented without operation bytes) and the presented bytes'
fingerprint otherwise; the presentation shape for each transition
kind is declared. Drain-apply's fence increment is consumed by the
sink-side dispatch check (state, fence, incarnation, fingerprint);
if no such check exists the endpoint must not claim drain-apply as
a fencing transition. The I9.1 restore set includes the incarnation
allocator state. The I10.3(e) presenter universe includes
server-internal executor/dispatch messages."*

### R5-2. Apply-time revalidation terminals and the ART incident — holds-with-missing-condition

Non-ART path: apply tx revalidation failure → `Terminal(code)`
"definitive eligibility per I6.1 with provenance per I10.3(d)"
(:793-795). Two derivation gaps:

1. **Eligibility derivation undefined and class-blind.** I6.1
   definitive requires no async process remains capable. That is
   proved by the apply tx *winning the R4-1 conditional* — only
   for in-domain executors (strong-class shape, cf. R4-7(i)).
   The landed sentence grants eligibility unconditionally for
   non-ART, and I10.3(d)'s derivation list ("Rotation, abandonment,
   and resume-revalidation terminals are eligible only when…")
   (:1647-1650) omits apply-revalidation terminals entirely — so
   the flag for the commonest new terminal kind has no derivation
   rule, and a weak-class endpoint (outside executor applies at
   sink after the DB terminal commits) mints a false definitive
   conformingly. Chain-unbrokenness does not save it: the record
   existed throughout, but capable executors existed too — the
   proof is the conditional win, not the chain.
2. **I2.3 omission reintroduced.** `Accepted(capable) →
   Terminal(code)` *by apply-revalidation* is not in R4-3's
   enumeration (:271-278 lists resume-revalidation, rotation,
   abandonment). The generic `Unknown|Accepted → Terminal`
   arguably covers it — the same argument R4-3 rejected for its
   three siblings. Implementers build state machines from the
   specific list.

ART path (the incident mechanics the brief asks about): I1.5 says
discovery "stops ART issuance… apply is forbidden… retention bound
and rotation consequence declared under U10" (:148-156), and I6.2(b)
"never a lawful executor terminalization" (:799-802). Unstated:
**(a) detection duty** — the executor that discovers the condition
must do what, observably? (Halt is not a clause-level outcome; an
executor retrying apply forever is conforming to every landed
sentence and wedges rotation per R5-3.) **(b) declaration surface** —
who flips "ART issuance stops" (config action by whom, on what
signal from the discovering executor)? **(c) client-visible
outcome** — the record remains `Accepted(capable)` quarantined;
status vocabulary (:284-309) has no quarantined-ART answer, so
redelivery returns `Progress`? `Accepted`? A second device gets no
distinct answer; the landed client is inert (`CertainApplied`,
frozen) regardless. **(d) rotation consequence** — a quarantined
ART record "must drain" (I9.2(c)) and "apply is forbidden"
simultaneously: rotation is blocked forever, which is R5-3's
unavailable case with no exit.

**Correction R5-2.** Amend I6.2(b)/I1.5/I2.3/I10.3(d): *"An
apply-revalidation terminal is definitive-eligible iff (i) the
endpoint is strong-class with all executors inside the I6.2(b)
domain, (ii) the apply transaction won the R4-1 conditional, and
(iii) that win is recorded in provenance atomically (add
apply-revalidation to the I10.3(d) derivation list; the wire bit
derives from (iii)). Enumerate `Accepted(capable) → Terminal(code)`
by apply-revalidation (I6.2(b)/R4-2) in I2.3. An executor
discovering a non-decidable condition on an ART-recorded operation
**must** halt apply for that record, quarantine it, and signal the
declared non-conforming-capture incident surface by which ART
issuance for the class stops; status/redelivery answers for a
quarantined record are declared (never `Applied`-adjacent
`Progress`); the record blocks rotation until dispositioned under
its declared U10 retention/rotation consequence, which must name
the rotation-unavailable outcome (R5-3)."*

### R5-3. ART quiesce: predicate form, abort atomicity, rotation-unavailable — fails

1. **Quiesce predicate unstated.** "Drain begins by atomically
   quiescing… under the rotation-pending fence or head lock"
   (I9.2(c) :1417-1419; I1.5 :160-163). Under the *head-lock-only*
   reading, a quiesce tx that locks head, freezes the set, and
   **releases** blocks nothing after release: a capture tx starting
   afterwards takes the head row (now free), snapshots gen=head,
   and captures capable — refilling the "frozen" set. I9.2(b)'s
   head conflict covers captures racing the *rotation* tx, not
   captures after a preliminary quiesce tx. The fence shape's (i)
   "blocks new capable captures" (:1405-1406) is likewise an
   asserted outcome: no clause requires the capture tx to
   conditionally read the fence/quiesce marker. (Contrast I6.2(b),
   which learned "a fence read outside the transaction does not
   satisfy this clause.")
2. **Abort-rotation is not atomic in the fence shape.** Single-tx
   shape: abort = rollback, trivially atomic. Fence shape: drain
   applies commit incrementally (each is a capability transition
   committing its own tx); non-ART timeout dispositions may commit
   definitive terminals during the same drain. After the first
   disposition commits, (iii) forbids lifting the fence (:1411-1412)
   — so the advertised ART timeout disposition "abort-the-rotation"
   (:1421-1423) is **unavailable exactly when needed** (ART set
   stuck, other dispositions already committed): neither abort
   (unlawful), nor terminalize ART (banned), nor reopen (head must
   not advance) — wait forever with new capable captures blocked
   indefinitely. The clause presents abort/wait as a free choice;
   in the fence shape the choice expires at the first committed
   disposition.
3. **Repeated-timeout declaration undiscoverable; I9.1 stranded.**
   "Declares rotation unavailable for that generation" (:1424-1426)
   names no surface (endpoint metadata? handshake? status answer?).
   Future-gen presenters learn nothing: under Retryable endgame
   they burn budget to BudgetExhausted (I9.1 :1292-1296); under the
   UA alternative they suspend awaiting a head that the unavailable
   declaration says will never arrive, exitable only by abandonment
   (:1311-1313) — which no clause connects to this declaration.
   I9.1's endgame must state the rotation-unavailable case.

**Correction R5-3.** Amend I1.5/I9.2(c)/I9.1: *"Quiesce is a durable
marker transaction; every capture/ART-issuance transaction for the
draining class/generation must conditionally transition on the
quiesce/fence predicate (head epoch + fence value read in that
transaction, held to commit) — a quiesce that only locks the head
row transiently does not satisfy this clause. In the fence shape,
no irreversible disposition (terminalization) may commit until the
ART pending set has drained or the rotation has aborted; abort
(lifting the fence) is lawful only before the first disposition
commits, after which the only lawful dispositions are completion
of drain or continued waiting under a declared maximum fence-held
duration. The rotation-unavailable declaration is carried in
versioned endpoint metadata and surfaced in future-generation
answers; I9.1 endgames must state their disposition when rotation
is unavailable for the op's generation."*

### R5-4. Trusted time: correction missing, and the prescribed text's bootstrap holes — fails

R4-10 did not land (§1): the validity window still certifies
"issuer clock with declared maximum skew" and "key-epoch sequence
tracked by the host" (:1212-1215) — proof sources authenticated by
the very key whose compromise is the attack (issuer-asserted
integers signed by K1; a clock assertion the K1 holder controls).
Any of the three audit-4 forgeries passes the landed text.

The prescribed R4-10 text itself, had it landed, still leaves:

1. **Announcement authenticity bootstrap.** "Host receipt anchored
   before the revocation announcement" presumes announcements the
   host can trust. Signed by K1 (compromised) → attacker announces
   "K1 valid, epoch 99"; signed by successor K2 → host must already
   trust K2, whose introduction is the announcement. No clause
   pins the trust root (enrollment-time endpoint declaration?
   out-of-band?) from which the first announcement is anchored.
2. **Skew bound declarer.** "Declared host-clock skew bound whose
   source is declared" — the host declaring a bound on its own
   clock is self-certification; an endpoint declaring the host's
   clock bound is unfounded. The bound is meaningful only as a
   *host deployment assumption* recorded in the endpoint/host
   declaration, with conservative acceptance (receipt + bound must
   precede revocation effective time), and a stated failure mode
   when the host clock is later found skewed (evidence consumed in
   the gap is unrecallable — residual must be named).
3. **Timestamp-source compromise.** A compromised/colluding TSA
   backdates within its domain indistinguishably. Per-source
   compromise exposure must be declared (the R4-10 draft's last
   sentence gestures at this) and a single-TSA endpoint must say
   so — otherwise "trusted timestamping" re-imports a single
   trusted party by adjective.
4. **Host epoch persistence.** "Key-epoch sequence tracked by the
   host" survives only if the host's highest-epoch record is
   durable; crash/rollback of host storage reopens old windows.
   Unstated.

**Correction R5-4.** Land R4-10 verbatim into I8.4, extended: *"The
issuance proof must be (i) authenticated independently of the
evidence-signing key, (ii) bound to the digest of the single
I8.4(b) blob including signing-key id, (iii) verifiable against a
trust interval the host establishes without trusting issuer-asserted
time: trusted timestamping, or host receipt anchored before the
revocation announcement. Rotation/revocation announcements are
accepted only over the enrollment-pinned authenticated channel
(trust root declared at enrollment in endpoint metadata);
announcements authenticated only by a signing key whose validity
they assert do not anchor. The host-clock skew bound is a host
deployment assumption declared with the endpoint declaration;
acceptance requires receipt_time + skew_bound < revocation_effective
(conservative), and consumption during an undiscovered skew
exceedance is a named residual. Host-tracked epoch maxima must be
durable. Each time source's compromise exposure is declared per
source. The (b) blob enumerates signing-key id and issuance-proof
digest (R4-11)."*

### R5-5. Fetch-before-completion: correction missing; host gating paths — fails

R4-9 did not land (§1): landed text gates only *projection*
("hosts must not project from the reduced form alone", :1682-1683)
and asserts contract §4 "is satisfied by the catch-up reference +
host obligation to fetch" (:1680-1682). Frozen completion precedes
fetch on every path: attempt-path `Applied` lands unfenced the
moment the transport closure returns (:1149-1179); `record_completion`
lands on the host's call (:1269-1320). Ownership (`CertainApplied`)
releases before the host has — or can have — the canonical state;
a subsequent fetch failure (subset lost mid-window, I5.4 typed
removal; snapshot servable to tombstone's principal but not to
this presenter) leaves certainty truthful and convergence
permanently failed, exactly audit-4's attack, still open.

Composition (which paths *can* the host gate?): all three frozen
paths are host-gated **before** the frozen call — (a) attempt path:
inside the transport closure, fetch before returning `Applied`
(the closure already holds the wire `Applied(reduced)`; returning
it is the presentation); (b) async ack: withhold `record_completion`
until fetch completes; (c) reconcile: fetch before constructing
`StartedEvidence`. So the obligation is dischargeable — but only
if stated per-path with the fetch-failure mapping, which landed
text omits: on fetch-unsatisfiable the closure must return a
non-completion outcome (`Progress`/`Retryable`), never `Applied`;
redelivery re-issues reduced evidence (loop bounded by frozen
budget, R5-8); lease expiry during fetch makes the
fetch-failure non-completion `StaleAttemptIgnored` (token-fenced,
:1182-1191) while a fetch-*success* completion still lands
(unfenced) — asymmetry must be declared, not discovered.

**Correction R5-5.** Land R4-9 into I10.3(d), extended: *"Reduced
`Applied` evidence must not be presented to any frozen completion
path (attempt return, `record_completion`, reconcile construction)
until the host has obtained canonical state at fetch time via delta
at that revision or a snapshot ≥ revision containing the entity
state or tombstone marker **for the presenter's (principal,
subset)**; servability is predicated at fetch time per
(principal, subset), not only at issuance. On fetch-unsatisfiable
(access lost, subset removed, not servable to this presenter) the
host must not complete: attempt-path transports return
`Progress`/`Retryable`, async/reconcile hosts withhold presentation
and re-issue via status query. Satisfying the availability
inequality requires retaining tombstone markers for referenced
entities in snapshot-regeneration state until minimal expiry,
extending beyond `H_entity-tomb` for those entities (I7.3 is a
floor). The reduced form is a declared narrowing of contract §4,
satisfied only by this fetch-before-completion sequence."*

### R5-6. Lock order, watermark, within-invocation retry — holds-with-missing-condition

Landings are verbatim (I1.4 :95-121). Compositions:

1. **Watermark clause is implementable only in a stronger form
   than written.** "Freshness proof must be bound to a domain
   watermark the issuer **can check** against the primary/head"
   (:119-121) states a capability. A cached watermark proves the
   read was current when the watermark was minted, not at answer
   issuance: replica reads pre-purge `Terminal` at seq 100 holding
   watermark W100; primary purges + rebirths by seq 110; replica
   answers definitive "bound to" W100 — audit-3 G1's lie, now
   watermark-flavoured. The invariant becomes implementable only
   with: acquisition moment (watermark seq ≥ read seq, obtained
   at issuance), max age bound, and stale-watermark behaviour
   (non-definitive only). If definitive answers require a fresh
   primary round-trip per query, that is the honest (if
   replica-defeating) consequence and must be said.
2. **Within-invocation retry vs frozen attempt structure.**
   Compatible in principle (§0: loop inside the `FnOnce` closure,
   one outcome returned, no per-abort recording) — the brief's
   question answered *yes, with conditions*, none stated:
   (a) the loop must fit the claim lease — a loop overrunning
   expiry + reclaim makes the eventual non-completion
   token-stale (`StaleAttemptIgnored`); completions still land
   (unfenced). Read-only duplicate returns are completions/
   definitives: definitive attempt landings are token-fenced, so
   a long abort-loop can strand a definitive the server minted;
   (b) crash inside the loop leaves `StartedUncertain` with
   transport refused on that claim (:1117-1130) — retry liveness
   is invocation-scoped only, must be stated; (c) the host closure
   needs a wire-detectable serialization-abort signal distinct
   from `Retryable`/`Progress` outcomes, else it cannot loop
   "without recording an outcome" — signal surface unstated
   (contract-level gap, not mechanism design).
3. **Head-first × rotation scan.** Single-tx rotation holds the
   head row for scan+disposition; every writer aborts into
   within-attempt loops for the duration. The declared load model
   includes rotation windows (:106-109) — but the interaction
   bound (disposition duration ≤ within-attempt bound × claim
   lease, else the recorded-once abort burns a claim per rotation
   attempt) is unstated. Holds only if sizing uses the joint bound.

**Correction R5-6.** Amend I1.4: *"A freshness proof for a
definitive answer requires a primary-domain watermark with
seq ≥ the read's seq, obtained at issuance, of age ≤ declared
bound; a stale or absent watermark permits only non-definitive
answers. (A cached watermark alone does not prove freshness vs
purge/rebirth since its minting.) Within-invocation abort retry
is host-closure-internal to the single frozen attempt return: the
abort signal must be wire-distinguishable from `Retryable`/
`Progress` outcomes; the loop is bounded by the claim lease and
the declared within-attempt bound jointly with rotation-disposition
duration in the U12 load model; a crash inside the loop converts
the record to started-uncertain (frozen semantics), abort-retry
liveness does not survive it."*

### R5-7. Provenance chain: successor definition and derivation gaps — holds-with-missing-condition

Landed definition (:1635-1655) is operational for the downgrade
case. Residuals:

1. **Successor loop (wording conflict).** "Chain breaks exactly at
   expiry **without a successor record**" vs "a terminal created
   with no such basis (post-expiry…) is plain forever". A
   post-expiry rejection *creates* a record — its own successor.
   Read literally by the first sentence, the chain never breaks
   when a rejection follows expiry (successor exists) → the plain
   terminal is chain-unbroken → eligible — the exact false
   definitive K1 exists to prevent, re-entered through the
   definition's wording. The second sentence must be given
   precedence and "successor" defined temporally: a record
   existing **at** the expiry moment. (No true loop exists under
   that reading: plain basis → plain derivatives, flag copied
   verbatim. But two conforming implementers can read the two
   sentences in opposite priority.)
2. **Strong-class omission.** I10.3(d): "eligible only when…
   won the R4-1 conditional and provenance records that win"
   (:1648-1650). I9.2(c) R4-7(i) additionally requires strong-class
   in-domain executors (:1433-1434). A weak endpoint wins the DB
   conditional, records the win, sets the flag — while its queued
   outside executor applies at the sink. Flag derivation must
   consume (i) for rotation/abandon/resume/apply terminals alike
   (see R5-2).
3. **Downgrade concurrency holds** (verified, not falsified):
   downgrade applies to finished records only (:1624-1625);
   concurrent presentation-terminal creation is serialized by the
   (row-identity, tier) predicate lock in canonical→presentation
   order (I3.2 :410-415) and reclassifies against the minimal
   tombstone's copied flag. Accepted-record terminals
   (apply/resume-revalidation) cannot race downgrade (not
   finished). The one unstated predicate: downgrade tx must
   predicate on state=finished + provenance value read — an
   implementer downgrading on scoped-id alone after a
   rebirth-flip is excluded only by the row-identity rule. Fold
   into correction.

**Correction R5-7.** Amend I10.3(d): *"Precedence: the creation
rule governs. 'Without a successor record' means no canonical,
minimal, or presentation record for the scoped id exists **at the
expiry moment**; a record created after expiry never rejoins the
chain, and terminals derived from a plain basis are plain forever
(flag copied verbatim, never recomputed). Rotation, abandonment,
resume-revalidation, and apply-revalidation terminals are eligible
only when (i) strong-class in-domain (R4-7(i)), (ii) the creating
transaction won the R4-1 conditional, (iii) provenance records the
win atomically. Downgrade transactions predicate on
(incarnation, state=finished, provenance value read), held to
commit."*

### R5-8. Future-gen UA: claim counting, stale-claim burn, landing preconditions — holds-with-missing-condition

Landings (I6.2(f) class, I9.1 budget edge/no-claim/budget-guard,
:888-900, :1315-1327) are faithful. Compositions from frozen code
(§0) not accounted:

1. **First presentation still consumes a claim, and the UA landing
   is token-fenced.** Claim increments `attempt_count` before
   transport (:672); the capture+UA response returns through the
   closure; if the claim is reclaimed in between (lease expiry
   under load/rotation contention — R5-6 loops make long transports
   normal), UA lands `StaleAttemptIgnored` (:1182-1191): server
   record `Accepted(UA-suspended)`, client record **not paused**.
   Retry = new claim; each lost race burns budget toward
   BudgetExhausted+`Uncertain` with the server suspended forever.
   Bounded by `max_attempts`, but the landed budget guard counts
   only *poll→retry cycles* (:1324-1326), not stale-claim UA
   non-landings — the guard's accounting is incomplete. "Issue on
   first presentation (or declare reserved attempts)" (:1317-1319)
   ignores that first presentation itself can lose the fence.
2. **Head-advance resume → revalidation-failure terminal:
   landing path exists but preconditions unstated.** Local record
   is UA-paused (claim-excluded) or BudgetExhausted-terminal;
   attempt-path landing needs a claim it cannot get. Reconcile
   `NotApplied` works **iff** the record was started
   (`Uncertain`, `uncertain_since` set by the started marker —
   true for attempt-path UA captures) and host re-mints at current
   `attempt_count` after a head-advance-triggered poll (no push
   exists; polling duty after head advance unnamed). A
   never-started BudgetExhausted sibling cannot reconcile
   (`NotUncertain`) — the dead-evidence residual (I6.1) applies and
   I9.1 does not cross-reference it. Resume-to-capable (revalidation
   passes) has no landing at all until executor applies and status
   shows `Applied` — discoverability sentence ("server-side resume
   + reconcile landing per I6.1", :1322-1324) elides the
   capable-intermediate state.
3. **Abandon without a claim unstated.** At budget exhaustion the
   spec requires remedy "presentable/discoverable without a frozen
   claim" — for abandonment signals (out-of-band host transport)
   this is dischargeable, but no clause states the signal channel
   is claim-independent; an implementer routing all presentations
   through attempts reintroduces the dead end the sentence exists
   to close. Plus the R4-11 dangling blob ref (binding values
   "carried in the UA blob" — blob enumerates none).

**Correction R5-8.** Amend I9.1/I6.2(e)/(f): *"The budget guard
counts every claim-consuming discovery cycle: poll→retry cycles,
stale-claim UA non-landings (token-fenced UA lost to reclaim), and
re-presentations — maximum declared cycles ≤ remaining budget
after first-presentation UA capture, host-sized per R4-17.
Head-advance resume and resume-revalidation failure are
discoverable by status poll without a claim: revalidation-failure
terminals land client-side only via reconcile re-mint (requires
started/Uncertain record; never-started exhausted records are the
I6.1 dead-evidence residual), resume-to-capable lands only when
application follows and status shows `Applied`. Remedy and
abandonment signals for this class travel on a claim-independent
host channel (never via frozen attempt claim). Binding values are
enumerated in the I8.4(b) blob (R4-11)."*

### R5-9. Round-4-propagated misstatements: blob/tuple/§11/§12 — fails

Verification failures (§1) compose into spec-internal falsehoods
introduced or left by round 4:

1. **§12 overclaims.** "reviewers accept or amend: … trusted-time
   independence (I8.4/R4-10); blob field completeness
   (I8.4(b)/R4-11); correlation-token placement and atomicity scope
   (I8.4(a)/R4-12/R4-13)" (:1808-1810) — none treated in body.
   A reviewer accepting §12 accepts text that does not exist.
2. **Dangling blob cross-references (created by round-4 landings
   without R4-11).** I2.5 UA answer carries remedy class "inside
   the I8.4(b) blob" (:304-306); I6.2(f) future-gen "binding values
   carried in the UA blob/status answer (I8.4(b))" (:899-900);
   I10.3(d) "tier/bit in the I8.4(b) blob" (:1691-1692); I6.2(d)
   signal binding values implied blob-carried. The blob list
   (:1170-1180) enumerates none of remedy class, fence/challenge,
   alg id, key-id/time-proof, distinct tier marker,
   minimal-Terminal catch-up ref, or provenance class — each is
   spliceable unauthenticated under a literal (b), and hosts
   cannot mint epoch-bound signals from unauthenticated values.
3. **I10.2 stale signal sentence.** "(Abandonment signals obey
   I6.2(d) epoch binding per D3-F3.)" (:1567-1568) points capable
   abandonment at the suspension-instance binding (d) explicitly
   forbids requiring of capable records (:855-857). Also missing
   ART exemption at this site (present in I2.3/I1.5 only).
4. **Tuple/row staleness.** Minimal tuple lacks incarnation +
   alg-id (R5-1/R5-7); U1 row omits I10.3(d) from collision
   inheritance (:1767 vs body :384-385); U6 row retains D3-P4
   examples (:1772); U13 row pre-dates quiesce/fence-recovery
   (:1779); I9.1 restore set lacks incarnation allocator +
   snapshot-regeneration state (:1332-1335, audit-4 M3 note,
   still unlanded). U10/U11/U12/U4 verified landed — the §11
   failures are specific, not wholesale.
5. **R4-14 arithmetic.** Global cap = bound × declared-principal-
   universe (:450-452): with an open/unbounded universe the cap is
   vacuous; the declaration must state a finite universe cardinality
   or the cap value directly.

**Correction R5-9.** (i) Land R4-11 verbatim into I8.4(b) —
*"for UA answers: UA remedy class and suspension binding values
(capability_fence at suspension and/or server challenge nonce);
fingerprint algorithm identifier wherever a digest appears;
signing-key id and trusted-time proof digest; for `Applied`: tier
∈ {full, reduced, projection-unavailable} distinct from catch-up
reference; for minimal-tier Terminal: catch-up reference; for
Terminal: asserted provenance class from which the bit derives —
bit/provenance disagreement is no-evidence"* — and the R4-12/R4-13
sentences into I8.4(a)/I8.3 (token outside fingerprint-scoped
bytes on request side; single-use at successful presentation;
reissue on re-query with fresh per-issuance `evidence_ref`,
injective tuple incl. issuance instance; verbatim binds outcome
fields not blob bytes; atomicity scoped to host-internal
eviction/reclaim/currency-check, no server-side claim).
(ii) Replace I10.2's parenthetical with the (d) capable binding +
ART exemption. (iii) Add `incarnation`, fingerprint alg-id to the
minimal tuple; add allocator + snapshot-regeneration state to
I9.1 restore set. (iv) Amend U1 (add I10.3(d)), U6 (independence
invariant decided per R5-4; mechanism deferred), U13 (quiesce +
fence recovery + ART-timeout-abort per R5-3). (v) Global cap
declaration states finite universe cardinality or direct cap value.

## 4. Final recommendation

**Not stable for implementation design.** Audit-4's prediction is
falsified: round-4 did not land faithfully (R4-9..R4-13 missing;
§12 overclaims them), and the landed additions compose unsoundly
in R5-1..R5-9 above. The settled core (I6.1, dedupe precedence,
downgrade atomicity, lane truth, no-record-free UA) again survives
— what remains is completion of round-4 plus one binding round,
in dependency order:

1. **Land the missing five:** R4-9 (R5-5), R4-10 (R5-4), R4-11 +
   R4-12 + R4-13 (R5-9(i)) — verbatim, with U6/U13/U1 rows and the
   minimal tuple (R5-9(iii)–(iv)).
2. **Fence/provenance derivations:** R5-1 (allocator, tuple,
   restore, predicate operand, universe), R5-7 (precedence,
   successor, strong-class in flag), R5-2 (apply-terminal
   derivation + I2.3 enumeration + ART incident surface/duty).
3. **Rotation/ART composition:** R5-3 (durable quiesce predicate,
   fence-shape abort gate, unavailable discoverability + I9.1).
4. **Domain mechanics:** R5-6 (watermark-at-issuance, abort
   signal, lease/joint bound), R5-8 (claim-burn accounting,
   reconcile preconditions, claim-independent signals).

Each R5 correction is clause-level text stated above; none
reopens frozen M4/M7 semantics — the frozen-code facts in §0
(attempt shape, token fencing, claim counting) are what several
corrections consist in respecting. If items 1–4 land, a sixth
pass should finally be confined to verification.
