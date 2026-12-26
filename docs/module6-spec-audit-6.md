# Module 6 Invariant Specification — Sixth Adversarial Audit (Round-5 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 5
(working tree, "revision round 5 applied"), against
`docs/module6-spec-audit-5.md` (R5-1..R5-9 — the corrections just
applied in round 5, including the previously missing R4-9..R4-13
landings), `docs/module6-spec-audit-4.md` (R4-* prescribed texts),
`docs/module6-spec-audit-3.md` (D3-*), `docs/module6-spec-audit-2.md`
(C-*), `docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md`.

Method: (1) every R5 correction — and the previously missing
R4-9..R4-13 — treated as a claim to verify against the round-5 text:
landed clause quoted, missing / partial / weaker-than-required
flagged, with propagation into companion clauses checked (minimal
tuple, restore set, blob cross-references, I10.3(d) derivation list,
§11 rows U1/U6/U12/U13, §12 list); (2) round-5 additions and their
compositions falsified with fresh concrete interleavings. Settled
core criteria are **not** re-litigated (per brief): I6.1 provability,
dedupe precedence, downgrade atomicity, D3-LANE lane truth,
no-record-free UA — verified as surviving and excluded from §3 attacks.
Verdicts: **holds** / **holds-with-missing-condition** / **fails**.
Corrections labelled R6-* give exact clause-level text required.

Audit-5's prediction — *a sixth pass should finally be confined to
verification if round 5 lands faithfully* — is tested honestly in §1:
**round 5 did land faithfully** (unlike round 4: no correction is
wholly missing, §12 no longer overclaims, §11 rows were updated).
The prediction nonetheless **fails in its strict form**: §3 finds two
soundness failures and six missing-condition gaps, all in
compositions of the round-5 additions themselves. The decisive
difference from round 4 is provenance: most residual defects are
*inherited from audit-5's own prescribed correction texts*, folded in
near-verbatim — the watermark inequality `seq ≥ read seq` (R5-6's
prescription), the "lease expiry makes non-completion stale"
sentence (R5-5's prescription), and the disposition gate's undefined
"disposition" (R5-3's prescription) were insufficient as prescribed.
Faithful landing of an imperfect prescription is still a spec
defect; the fix set in §4 is correspondingly smaller than round 4's.

## 0. Frozen-code verification (newly checked this pass)

- Token fencing is **token-equality only** (`attempt_inner`
  delivery/mod.rs:1145-1148): lease *expiry* without reclaim does not
  stale a landing — only a token *change* (reclaim) does. Every
  non-completion outcome (`Progress`/`Retryable`/`Unknown`/`Terminal`/
  `DefinitivelyNotApplied`/`UserActionable`) is fenced (:1182-1191);
  completions (`Applied`/`AcceptedResponsibilityTransferred`) land
  unfenced except certainty-contradiction (:1149-1179). Round-5 text
  stating expiry itself stales/ strands landings is therefore
  imprecise (§3 R6-5/R6-6).
- Claim terminalization edges (relevant to R6-8): `claim_next`/
  `claim_specific` terminalize exhausted *unstarted* records at
  claim time **without incrementing** `attempt_count` (:660-670,
  :796-807) and terminalize expired-claim exhausted records in the
  scan loop (:617-640, including records other than the claim
  target). `Retryable` landing at `attempt_count >= max_attempts`
  terminalizes BudgetExhausted (:1214-1224); `Progress` landing does
  not (:1202-1205 — the next claim terminalizes instead). Never-started
  claim release *refunds* the count (:904); started release does not
  (:900-906).
- Started-claim reclaim is policy-gated: an `Uncertain`
  (started) record without a valid idempotency declaration is not
  reclaimable (`claim_specific` :783-787; `claim_next` filter
  :651-654) — so a token goes stale only where reclaim is permitted
  *and* occurs. `ExternalOutcome` (:352-357) has no UA variant;
  `TransportOutcome` (:237-270) has **no abort/serialization variant**
  — the wire-distinguishable abort signal (R5-6) can only ever be a
  host-closure-internal wire distinction, never a frozen outcome (§3
  R6-6).
- Reconcile preconditions re-verified: `NotApplied` requires
  `DownstreamStatus` (:921-925), certainty `Uncertain` (:952-954),
  `attempted_generation == attempt_count` (:977-979),
  `observed_at >= uncertain_since` (:980-984). Claim increment
  precedes transport (:672, :808); started marker precedes the single
  `FnOnce` call (:1105-1135).

## 1. R5 (and missing-R4) landing verification (job 1)

Surface landing this round is **faithful**: every R5 correction and
every previously missing R4-9..R4-13 landed near-verbatim in its home
clause (§12's acceptance list is now true for all of them). The
residual weaknesses are (a) two propagations still partial
(presentation-record incarnation field, downgrade predicate),
(b) companion-clause tensions the landed text creates but does not
reconcile (tombstone-principal vs presenter servability; I9.2(c)
3-tuple eligibility shorthand vs I10.3(d) 4-tuple), and (c) defects
in the prescriptions themselves — §3.

| Item | Landing verdict | Landed clause (spec lines, abridged) | Weakness |
|---|---|---|---|
| R5-1 fence incarnation | partial | I6.2(b): "**never-reused allocator output** (monotone or random); reused values across rebirth or restore void this clause" (:802-804); "**presented fingerprint = stored fingerprint** for signal-only presentations… otherwise [bytes'] fingerprint" (:805-808); drain-apply decay: "consumed by the sink-side dispatch check…; if no such check exists the endpoint must not claim drain-apply as a fencing transition" (:809-812); tuple "`(scoped_id, incarnation, fingerprint_digest, fingerprint_alg_id, …)`" (:1750-1752); restore set "…**the incarnation allocator state**… **and snapshot-regeneration state**" (:1437-1439); universe "…or **server-internal stale executor/dispatch messages**" (:1863-1865) | Presentation records carrying "the incarnation they were minted against" **not landed as a field** (only basis-derivation "in the same incarnation" :1775-1777); no-sink-check exemption's scope vs the (b) conditional unstated — R6-1 |
| R5-2 apply / ART incident | landed | I6.2(b): "definitive-eligible **iff** (i) strong-class… (ii) won the R4-1 (…fingerprint) conditional, and (iii)… recorded in provenance atomically" (:835-841); derivation list incl. apply-revalidation (:1777-1782); I2.3 enumeration (:299-300); I1.5: "**must** halt apply…, quarantine…, signal the declared… incident surface by which ART issuance… stops; status/redelivery answers… declared (never `Applied`-adjacent `Progress`);… must name the rotation-unavailable outcome" (:169-176) | Incident "stops" is asserted outcome — no in-domain flag predicate bound into capture txs — R6-2 |
| R5-3 quiesce / abort | landed (verbatim) | I9.2(c): "quiesce is a **durable marker transaction**; every capture/ART-issuance transaction… must conditionally transition on the quiesce/fence predicate (head epoch + fence value read in that transaction, held to commit)" (:1521-1526); "**Fence-shape abort gate:** no irreversible disposition (terminalization) may commit until… abort… only before the first disposition commits, after which… completion of drain or continued waiting under a declared maximum fence-held duration" (:1530-1536); unavailable "carried in **versioned endpoint metadata and surfaced in future-generation answers**; [I9.1] endgames must state their disposition" (:1542-1547) | Predicate's parenthesized values are quiesce-invariant (phantom refill); "disposition" undefined for the gate; no exit at max duration; current-gen discoverability absent — R6-3 (**fails**) |
| R5-4 trusted time (= missing R4-10) | landed | I8.4 validity window (:1288-1316): "(i) authenticated **independently of the evidence-signing key**, (ii) bound to the digest of the single I8.4(b) blob **including signing-key id**, and (iii) verifiable against a trust interval… trusted timestamping, or host receipt anchored before the revocation announcement"; "**enrollment-pinned authenticated channel** (trust root declared at enrollment in endpoint metadata)" (:1296-1299); "`receipt_time + skew_bound < revocation_effective` (conservative)… undiscovered skew exceedance is a named residual" (:1301-1305); "Host-tracked epoch maxima must be **durable**" (:1306); "Each time source's compromise exposure is declared per source (a single-TSA endpoint must say so)" (:1306-1308); blob carries "signing-key identifier and trusted-time issuance-proof digest" (:1246-1247) | Enrollment bootstrap (pinning moment/authenticity), receipt-anchor durability, host-restore interaction unstated — R6-4 |
| R5-5 fetch-before-completion (= missing R4-9) | landed | I10.3(d): "must not be presented to any frozen completion path (attempt return, `record_completion`, reconcile construction) until the host has obtained canonical state **at fetch time** via delta at that revision or a snapshot ≥ revision… **for the presenter's (principal, subset)**; servability is predicated at fetch time per (principal, subset)" (:1813-1820); "On fetch-unsatisfiable… attempt-path transports return `Progress`/`Retryable`, async/reconcile hosts withhold presentation and re-issue via status query" (:1820-1824); tombstone extension "beyond `H_entity-tomb`… (I7.3 is a floor)" (:1830-1834); "declared narrowing of contract §4 carriage, satisfied only by this fetch-before-completion sequence" (:1834-1837); asymmetry sentence (:1827-1830) | Fetch-failure budget loop undeclared; inequality still predicated on *tombstone's* principal (:1840-1841) vs presenter's; lease-expiry sentence imprecise vs frozen token-equality — R6-5 |
| R5-6 watermark / abort retry | landed (verbatim) | I1.4: "requires a primary-domain watermark with `seq ≥ read seq`, obtained **at issuance**, of age ≤ declared bound; a stale or absent watermark permits only non-definitive answers (…definitive answers may require a fresh primary round-trip per query; that consequence is declared, not hidden)" (:123-130); "abort signal must be **wire-distinguishable** from `Retryable`/`Progress` outcomes; the loop is bounded by the claim lease and the declared within-attempt bound jointly with rotation-disposition duration in the U12 load model; a crash inside the loop converts the record to started-uncertain" (:130-139) | `seq ≥ read seq` does not exclude boundary crossings in (read, watermark] nor read-your-writes violations — R6-6 (**fails**). Abort signal vs I9.2(b) abort mapping unreconciled |
| R5-7 provenance | partial | I10.3(d): "**Precedence (R5-7):** the creation rule governs over the chain-break sentence — 'without a successor record' means no canonical/minimal/presentation record exists **at the expiry moment**; a record created after expiry never rejoins the chain, and terminals derived from a plain basis are plain forever" (:1758-1763); derivation "(i) strong-class in-domain…, (ii)… won the R4-1 (incarnation, state, fence, fingerprint) conditional, and (iii) provenance records that win atomically" for "Rotation, abandonment, resume-revalidation, and apply-revalidation terminals" (:1777-1782); presentations derive "from its basis record's outcome and provenance in the same incarnation" (:1775-1777) | Successor definition counts the expiring tombstone itself / coupled-lifetime presentations; strong-class (i) has no creation-time evidence in provenance; downgrade predicate on provenance-read **not landed** (only verbatim-copy :1767-1770 + single-tx :1799-1805); I9.2(c) eligibility still 3-tuple (:1556-1557) — R6-7 |
| R5-8 future-gen UA budget | landed | I9.1: "**Guard accounting (R5-8):** the budget guard counts **every claim-consuming discovery cycle** — poll→retry cycles, stale-claim UA non-landings (token-fenced UA lost to reclaim; first presentation itself can lose the fence), and re-presentations — maximum declared cycles ≤ remaining budget after first-presentation UA capture, host-sized per R4-17" (:1413-1418); "**Landing preconditions:**… via reconcile re-mint (requires a started/`Uncertain` record; never-started exhausted records are the I6.1 dead-evidence residual…), resume-to-capable lands only when application follows and status shows `Applied`" (:1419-1426); "claim-independent host channel (never via frozen attempt claim), with binding values enumerated in the I8.4(b) blob" (:1426-1429) | Terminalizing-claim edge (claim that terminalizes without incrementing) uncounted; first-presentation-is-final-claim configuration's endgame unstated as such — R6-8 |
| R5-9 blob / tuple / §11 / §12 (= missing R4-11/12/13) | landed | Blob (:1243-1255): "**UA remedy class (I6.2(f)) and suspension binding values (`capability_fence` at suspension and/or server challenge nonce…), fingerprint algorithm identifier wherever a digest appears, signing-key identifier and trusted-time issuance-proof digest**… tier ∈ {full, reduced, projection-unavailable}… distinct from the catch-up reference, catch-up reference for minimal-tier Terminal answers, and asserted definitive-provenance class… — a blob whose bit and provenance class disagree is unverifiable (no-evidence)**"; token (:1194-1205): "travel **outside the fingerprint-scoped bytes on the request side**… ignored by server dedupe and fingerprint comparison… Single-use consumption occurs at successful host presentation; a discarded duplicate acknowledgement is recovered by status re-query, on which the server reissues evidence bound to the new attempt's token with a fresh per-issuance `evidence_ref`… verbatim return… binds outcome fields, not blob bytes"; I8.3 injective tuple incl. "**issuance instance**" (:1145-1147); atomicity (:1211-1220): "**Scope (R4-13):** the atomic step covers host-internal eviction, reclaim, and the I9.4(ii) currency check explicitly, held across the frozen presentation call; it makes no claim about server-side transitions after issuance…"; I10.2 capable binding + ART exemption (:1688-1691); finite-cap ("must state a **finite universe cardinality or the cap value directly**" :479-481); U1 incl. I10.3(d) (:1923), U6 independence (:1928), U13 quiesce/gate/unavailable (:1935); §12 now truthful (:1964-1966) | Minor: U12 row cites watermark only as (D3-G1/R4-17) (:1934) — R5-6's at-issuance predicate not referenced; §12 names R4 labels, R5 amendments ride along. Non-blocking — §3 R6-9 (**holds**) |

**Verification summary:** 9 R5 items + 5 missing-R4 items checked.
Fully landed and propagating: R5-2/R5-3/R5-4/R5-5/R5-6/R5-8/R5-9
(incl. R4-9, R4-10, R4-11, R4-12, R4-13 — all five now present in
their home clauses with normative predicates, not asserted outcomes:
fetch-before-completion is a "must not be presented… until" gate
per path; trusted-time is a three-part predicate with conservative
acceptance inequality; blob completeness is enumerated field by
field; token placement is request-side-outside-fingerprint with a
reissue shape; atomicity scope is an explicit sentence). Partial:
R5-1 (presentation incarnation field), R5-7 (downgrade predicate,
successor form). §12 overclaim from round 4 is cured; U1/U6/U13 rows
verified updated (U12 citation staleness minor, R6-9).

## 2. Verdict summary (round-5 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I6.2(b) incarnation allocator / signal predicate / drain-apply | holds-with-missing-condition | Presentation incarnation field absent; no-sink-check exemption scope ambiguous — R6-1 |
| I6.2(b)+I1.5 apply terminals / ART incident | holds-with-missing-condition | Incident stop is asserted, not a capture-tx predicate — R6-2 |
| I9.2(c) quiesce / abort gate / unavailable | **fails** | Quiesce-invariant predicate values; gate counts undefined "disposition"; no lawful exit after gate closes; abort-cycle starvation unbounded — R6-3 |
| I8.4 validity window (trusted time) | holds-with-missing-condition | Core predicate sound; enrollment bootstrap, receipt durability, host restore unstated — R6-4 |
| I10.3(d) fetch-before-completion | holds-with-missing-condition | Gating landed per path; budget loop + presenter-universe tension + expiry misstatement — R6-5 |
| I1.4 watermark / within-attempt retry | **fails** | `seq ≥ read seq` admits boundary crossings and stale own-write reads — R6-6 |
| I10.3(d) provenance chain / derivation | holds-with-missing-condition | Precedence sentence fixes priority; successor form, (i)-evidence, downgrade predicate missing — R6-7 |
| I9.1 future-gen UA budget / landing | holds-with-missing-condition | Enumeration misses terminalizing-claim edge; final-claim-first-presentation endgame implicit only — R6-8 |
| I8.4(b) blob / I8.3 / I8.4(a) / §11 / §12 | holds | All fields, token shape, atomicity scope, rows verified; U12 citation refresh only — R6-9 |

## 3. Falsification of the round-5 additions (job 2)

### R6-1. Fence incarnation: presentation field and the no-sink-check exemption — holds-with-missing-condition

Landing verified (§1): allocator never-reuse predicate (:802-804 —
note this correctly covers the restore sub-case: restored-then-reissued
values *void the clause*, so a conforming deployment must re-seed/fresh-
allocate across restore of client-observed values), presented=stored
for signal-only (:805-808 — the comparison-form worry dissolves: no
presenter-supplied value exists to cross algorithm forms; the real
binder for signal txs is (d)'s fence+nonce+principal, and stored-vs-
stored self-equality in stored form is the correct reading), tuple
(:1750-1752), restore set incl. allocator (:1437-1439) verified landed.

Residuals:

1. **Presentation records carry no incarnation field.** R5-1's
   correction required it ("presentation records carry the incarnation
   they were minted against"); landed text has only basis-derivation
   "in the same incarnation" (:1776-1777) and I3.2's predicate lock on
   "(canonical row identity, retention tier)". Row identity arguably
   includes incarnation (I6.2(b) :790-792) — but that is stated for
   capability transitions, while I3.2's presentation transaction
   cites row identity + tier only. A presentation record minted
   against incarnation *i* of a canonical that then expires and is
   reborn as *i+1*: a presenter re-deriving eligibility post-rebirth
   cannot tell which incarnation the record cites except by re-reading
   a basis that no longer exists.
2. **No-sink-check exemption scope.** "if no such check exists the
   endpoint must not claim drain-apply as a fencing transition"
   (:811-812) does not state what remains obligatory. Read broadly
   (exempt from the (b) conditional too), a no-sink-check endpoint's
   drain-apply could blind-write `Applied` over a concurrently
   UA-suspended record — the exact race (b) exists to exclude, since
   drain-apply *is* in the increment list (:788-789) and "every such
   transaction must conditionally transition" (:789-792). The
   eligibility consequence is nil for drain-apply itself (it mints no
   definitive), but the exemption must not bleed into the conditional.

**Correction R6-1.** Amend I3.2/I6.2(b): *"Presentation records carry
the incarnation of the canonical record they were minted against;
presentation re-derivation and reclassification predicate on that
incarnation. An endpoint without a sink-side dispatch check must not
claim drain-apply's fence increment as a fencing transition, but the
(incarnation, state, fence, fingerprint) conditional and the
state predicate remain mandatory for drain-apply transactions on such
endpoints; only the increment-as-fence claim is waived."*

### R6-2. ART incident: asserted stop, no capture predicate — holds-with-missing-condition

Landing verified (§1). The incident surface sentence — executor
"must… signal the declared non-conforming-capture incident surface
**by which ART issuance for the class stops**" (:170-172) — asserts
the outcome ("stops") without the predicate that produces it. Nothing
requires the stop to be an in-domain state a capture transaction
conditionally reads (the R6-3 quiesce lesson, unapplied here): a
"signal" delivered as a log line, ticket, or out-of-band page is
conforming to the letter while capture transactions keep issuing ART
indefinitely — each race-window capture is another `CertainApplied`
client completion engrafted on a class already known non-conforming
(uncorrectable per :177-179, but *more* uncorrectable completions are
manufactured after discovery). Likewise the executor/sink-version
binding (I1.5 :144-146) suspends ART on version change with the same
asserted-mechanism shape.

**Correction R6-2.** Amend I1.5: *"The incident signal flips a
declared in-domain ART-enabled flag for the class; every ART capture
transaction conditionally reads that flag in its transaction (held
to commit — the R5-3 quiesce predicate form). Captures committing
before the flag flip are the declared race-window residual; captures
after it are non-conforming. The same flag predicate governs the
executor/sink-version suspension."*

### R6-3. Quiesce predicate, abort gate, unavailable declaration — fails

1. **The parenthesized predicate is quiesce-invariant (phantom
   refill).** Capture transactions must predicate on "head epoch +
   fence value read in that transaction" (:1524-1525). But during a
   fence-shape drain the head epoch is *unchanged by definition*
   (head advances only after disposition, :1512-1513) and no clause
   makes the quiesce transaction change any fence *value* a capture
   reads — it records a marker/pending set. Interleaving: capture C
   reads head=g, fence=f, no marker; quiesce Q inserts the marker and
   commits; C commits its conditional transition — every value it
   predicated on is unchanged, so the conditional passes and a capable
   capture lands *after* quiesce, refilling the "frozen" set the drain
   bound was computed over. I1.4's predicate list (:68-74) does not
   include the quiesce marker/range, so the general serializable-
   predicates clause does not rescue the reading. Same hole *during*
   Q's own transaction: C reads absence uncontended. The main clause
   ("conditionally transition on the quiesce/**fence** predicate")
   *could* be read as a marker-range read — but the parenthetical
   gloss defines the predicate as two quiesce-invariant values, and
   two conforming implementers will pick different readings.
2. **The abort gate counts an undefined "disposition".** The gate
   sentence bans "irreversible disposition (**terminalization**)"
   before ART drains (:1530-1532); the abort sentence then bars abort
   after "the first **disposition** commits" (:1533-1534), and :1540-1541
   repeats the broad term. Within the same clause "dispositioned"
   (:1513) means drain-applied *or* terminalized. Concrete divergence:
   ART set stuck; 100 non-ART pending ops drain-apply (irreversible,
   absorbing `Applied`, client completions land) over the drain
   window; ART times out. Implementer A (drain-apply counts): abort
   barred, terminalizing ART banned — and after the declared maximum
   fence-held duration expires, the "only lawful dispositions are
   completion of drain or continued waiting under a declared maximum"
   (:1534-1536) offers *no lawful exit at all*: waiting past the
   maximum is the violation, abort is barred, terminalization is
   banned. Deadlock conforming to every landed sentence. Implementer B
   (only terminalization counts): aborts lawfully — the drain-applied
   ops stand `Applied` under the still-current head (harmless, they're
   lawful old-gen applications), remaining ops thaw capable. A and B
   disagree on lawfulness of the same history; A deadlocks.
3. **Rotation-unavailable is discoverable only by future-gen
   presenters.** The declaration rides "versioned endpoint metadata
   and… future-generation answers" (:1544-1546) — but I9.1's own text
   never states the unavailable case (the obligation is asserted in
   I9.2(c) *about* I9.1, :1546-1547, without I9.1 carrying it), and
   presenters of the *current* generation (`== head` — the population
   actually capturing during/after a fence) get only capture-tx aborts
   answered `Retryable`/`Unknown` (I9.2(b) abort mapping): they burn
   frozen budget against a fence whose reason (rotation unavailable
   for their generation) no answer carries, with no metadata-freshness
   obligation on hosts (contrast the class-skew rule for UA reliance,
   :960-962). Only future-gen (`> head`) folded into the UA class —
   which existed precisely to be told — learn it.
4. **Repeated abort cycles starve rotation without limit.** After an
   abort, captures reopen and refill the pending set; the next attempt
   can quiesce, time out on ART again, and abort again — each cycle
   fully conforming. "Repeatedly times out" (:1542-1543) names no
   threshold: no bound on consecutive abort cycles, no obligation
   that attempts pause/stop after the unavailable declaration, so
   continuous ART arrivals livelock rotation forever while every
   cycle is lawful and the declaration that was supposed to end the
   cycle is optional in effect.

The single-transaction shape is fine (abort = rollback, trivially
atomic; captures conflict on the held head row) — the failure is
fence-shape only, but that is the shape the round-5 text regulates.

**Correction R6-3.** Amend I9.2(c) (and I1.4's predicate list, I9.1):
*"The capture predicate includes the quiesce marker itself: the
capture transaction revalidates under a predicate/key-range lock on
the marker (added to I1.4's enumerated predicates), held to commit;
a capture racing the quiesce transaction aborts and reclassifies.
'Disposition' for the abort gate means a terminalization commit;
drain-apply (`Applied`) commits do not bar abort — aborted rotations
leave drain-applied records standing under the unchanged head. Abort
remains lawful until the first terminalization commits; thereafter
the only lawful exits are drain completion or abort-with-standing-
drain-applies, and the declared maximum fence-held duration, on
expiry without drain completion, compels abort (not continued
waiting). After a declared bound of consecutive abort cycles for a
generation (bound declared in the endpoint declaration), the
endpoint must declare rotation unavailable for that generation and
must not re-attempt rotation for it while the declaration stands.
The unavailable declaration is additionally surfaced in answers to
current-generation (`== head`) presentations and carries its
metadata version; hosts must not rely on a stale cached declaration.
I9.1's endgame text states the unavailable case explicitly for both
the Retryable and UA alternatives."*

### R6-4. Trusted time: bootstrap, receipt durability, host restore — holds-with-missing-condition

Landing verified (§1) — this is the round's cleanest predicate
(e.g. "`receipt_time + skew_bound < revocation_effective`
(conservative)" :1303-1304). Three compositions remain:

1. **Enrollment bootstrap.** Trust root is "declared at enrollment in
   endpoint metadata" (:1298-1299), but nothing states *when* pinning
   completes relative to the first announcement, nor how the
   enrollment-time metadata itself is authenticated. Race: host
   enrolls (fetches metadata, establishes the pinned channel) while a
   K1-holder's forged "K2 introduced, K1 valid" announcement is in
   flight — an announcement accepted before pinning completes, or
   pinning established to the first channel presenter, anchors falsely
   in exactly the way "authenticated only by a signing key whose
   validity they assert do not anchor" (:1300-1301) was meant to
   exclude. Enrollment is a host configuration act; its authenticity
   must be a named precondition, not discovered in the metadata it
   produces.
2. **Receipt anchors are not required durable.** "Host-tracked epoch
   maxima must be durable" (:1306) covers maxima, not the receipt
   record the second validity branch stands on. A receipt later
   reconstructed (log loss, co-tenant rewrite within host trust) from
   a manipulable clock value is indistinguishable from a genuine
   pre-announcement anchoring. The co-tenant clock-manipulation case
   is *mostly* covered (conservative `+skew_bound`, residual named
   :1304-1305), but only for clock error — not for non-durable or
   rewritable receipt evidence.
3. **Host restore reopens windows; I9.1 does not cover the host
   domain.** I9.1's restore set (:1435-1439) is the *server*
   serialization domain. A host restored from backup rolls back its
   epoch maxima and receipt log: evidence forged under revoked K1,
   consumed post-restore, verifies against a host that has forgotten
   both the revocation and its own pre-revocation receipts — the
   window R5-4 closed reopens through the client side. No clause
   declares host trust-state restore a reinitialization event.

**Correction R6-4.** Amend I8.4 validity window: *"Enrollment pinning
is a host configuration act authenticated out-of-band (or via a
pre-existing trust root), completed before any announcement is
accepted as anchoring; announcements received before pinning
completes anchor nothing, and endpoint metadata is trusted only as
retrieved over the pinned channel after pinning. Receipt anchors are
recorded durably (append-only under the declared host trust
assumption) at receipt time; a receipt value reconstructed after the
fact anchors nothing. Host restore of epoch maxima, receipt anchors,
or the pinned channel is a domain-reinitialization event: maxima and
anchors are restored atomically together or the store is re-enrolled
fail-closed (stored evidence is no-evidence until maxima are
re-established over the pinned channel) — the I9.1 restore discipline
extends to host trust state."*

### R6-5. Fetch-before-completion: budget loop, presenter universe, expiry misstatement — holds-with-missing-condition

Landing verified (§1): per-path gating is a normative predicate, not
an asserted outcome — attempt closure, `record_completion` timing,
and reconcile construction are all named as pre-gated (:1824-1827),
and the dischargeability question answers *yes* on each path. Three
compositions:

1. **Fetch-failure `Progress` loop burns frozen budget to a dead end
   the clause never declares.** Attempt-path fetch-unsatisfiable →
   return `Progress`/`Retryable` (:1822-1823). Each such return is a
   claim-consuming cycle (claim counted at :672 before transport);
   `Retryable` at budget end terminalizes (:1214-1224), `Progress`
   terminalizes at the next claim (:660-670). A fetch that becomes
   satisfiable only after the record locally terminalizes
   BudgetExhausted can no longer use the attempt path (locally
   terminal records are claim-excluded) — rescue exists only via
   `record_completion`/reconcile (certainty still `Uncertain` for a
   started record), which landed text never names as the fetch-loop
   endgame. Interaction with R5-6 undeclared: nothing states whether
   fetch retry belongs *inside* the closure (within-attempt abort-
   retry loop, lease-bounded) or as returned `Progress` cycles — the
   two readings differ by orders of magnitude in budget burn.
   R5-8's guard accounting (I9.1) counts cycles only for the
   future-gen UA class.
2. **Presenter ≠ tombstone principal (multi-principal scope).** The
   fetch predicate is per *presenter* (:1818-1819) but the
   availability inequality obliges servability only "to the
   tombstone's principal" (:1840-1841). A legitimate presenter ≠
   tombstone principal — same scoped id presented by a second
   principal/device-population in the I10.3(e) universe, or the same
   principal under a subset from which the entity was removed
   (I5.4) — faces permanent fetch-unsatisfiable → `Progress` loop →
   BudgetExhausted, while the endpoint conforms to the inequality by
   serving the tombstone's principal. (Delivery presentations carry
   no scope-principal authentication requirement — I3.2:474-476
   contemplates unauthenticated deployments — so "presenter" is a
   host-local fact the predicate silently assumes.) Safe (no false
   completion) but an undeclared permanent-`Uncertain` residual for a
   conforming endpoint.
3. **Expiry misstatement (frozen-semantics, inherited from R5-5's
   prescription).** "lease expiry during fetch makes a fetch-failure
   non-completion stale while a fetch-success completion still lands
   unfenced" (:1827-1829): the asymmetry is real but the trigger is
   misstated — expiry alone stales nothing (token-equality fencing,
   delivery/mod.rs:1145-1148; §0); only reclaim (token change during
   fetch) stales the non-completion.

**Correction R6-5.** Amend I10.3(d): *"Fetch-failure cycles are
claim-consuming cycles: either fetch retry is closure-internal within
the R5-6 lease/within-attempt bounds, or returned `Progress`/
`Retryable` cycles are counted in a budget guard (reserved attempts
or the I9.1-pattern guard) and the endgame is declared — after local
BudgetExhausted terminalization, fetch-gated completion proceeds only
via `record_completion`/reconcile on a started/`Uncertain` record.
The availability inequality binds servability to every presenter in
the enumerated universe entitled to duplicate-complete (or, if
presenter ≡ scope principal is required for that entitlement, the
declaration says so and other presenters' permanent-Uncertain
residual is named). Lease expiry during fetch stales a non-completion
only via reclaim/token change; a fetch-success completion lands
unfenced (asymmetry restated in token terms)."*

### R6-6. Watermark predicate and abort signal — fails

1. **The watermark inequality is insufficient — twice over.** Landed
   predicate: primary watermark `seq ≥ read seq`, obtained at
   issuance, age ≤ bound (:123-130). (a) *Boundary crossing in the
   gap:* replica read at seq 100 returns a definitive basis; primary
   purges the minimal tombstone and rebirths the scoped id (new
   incarnation, same bytes applied) by seq 110; issuer obtains
   watermark 110 at issuance — `110 ≥ 100` ✓, age fresh ✓ — and issues
   definitive from the seq-100 read. The purge/rebirth inside
   (read_seq, watermark_seq] is exactly audit-3 G1's lie, now passing
   the strengthened predicate: `≥` is satisfied *because* the primary
   moved on. Freshness needs the boundary epoch at read to equal the
   boundary epoch at issuance (or read_seq == watermark_seq), not an
   inequality that the attack maximizes. (b) *Read-your-writes:* presenter's
   own write committed at primary seq 105; replica read at seq 100
   (pre-write entity state) + watermark 110 ≥ 100 licenses a
   definitive classification against pre-write state (e.g. stale-base
   Terminal for an op whose base is the seq-105 version — certainty
   lie). Watermark-vs-primary-head comparison proves the read is not
   *ahead* of the primary; it never proves the read is current. Note
   this defect is inherited: audit-5's R5-6 prescription stated the
   same `≥` form; round 5 folded it faithfully. The audit-5 §3
   attack ("replica reads pre-purge Terminal at seq 100 holding
   watermark W100; primary purges + rebirths by seq 110; replica
   answers… 'bound to' W100") is *not* excluded by the landed text —
   only the stale-cached-watermark variant is.
2. **Primary-round-trip consequence declared but not propagated.**
   I1.4 honestly declares definitive answers may require a fresh
   primary round-trip (:128-130) — but I2.5's query axis still states
   unconditionally that the query "returns the presentation outcome…
   otherwise… canonical status" (:316-318), with no degradation rule
   when the freshness proof is unobtainable (primary unreachable).
   During a primary partition, a replica confidently answering
   non-definitive per I1.4 strands definitives while hosts burn
   budget polling (I6.1 dead-evidence covers never-started records;
   started records exhaust into the same residual uncross-referenced
   here). Completeness fix is a cross-reference + degradation
   sentence, not new machinery.
3. **Abort signal: compatible with frozen vocabulary, unreconciled
   with I9.2(b).** `TransportOutcome` has no abort variant (§0), and
   that is *fine*: the signal is wire-level, consumed inside the host
   closure, and only the loop's final outcome crosses into the frozen
   return — no frozen type changes. But landed I1.4 requires the
   signal "wire-distinguishable from `Retryable`/`Progress` outcomes"
   (:132-133) while I9.2(b) mandates a serialization-aborted
   acceptance "must be answered `Retryable`/`Unknown`" (:1493-1494).
   Unreconciled, an implementer following I9.2(b) plainly (generic
   Retryable, no distinct code) violates R5-6; one following R5-6
   plainly (a non-Retryable wire abort) violates I9.2(b). The joint
   bound is also mushy: "bounded by the claim lease and the declared
   within-attempt bound jointly with rotation-disposition duration"
   (:133-135) states no inequality — the load-bearing form is
   disposition_duration ≤ within_attempt_bound × lease (else each
   rotation attempt burns a recorded claim), which only the U12
   sizing duty would catch if stated.

**Correction R6-6.** Amend I1.4/I2.5/I9.2(b): *"A definitive answer
requires a freshness proof of the form: the read's boundary epoch
(purge/rebirth/rotation/downgrade epoch at read_seq) equals the
primary boundary epoch at issuance, with watermark_seq ≥ read_seq
obtained after the read and at issuance, age ≤ declared bound — or,
stronger and simpler, watermark_seq == read_seq at issuance. The
`≥` inequality alone does not satisfy this clause. Read-your-writes
is implied: read_seq ≥ the presenter's last committed write seq in
the domain, failing which only non-definitive answers issue. I2.5
answers degrade to non-definitive when the proof is unobtainable
(primary unreachable), with the I6.1 budget/dead-evidence endgame
cross-referenced. The abort signal is a distinct wire error code
within the Retryable/Unknown-class answer (amending I9.2(b)'s mapping
for this code only); it is consumed inside the host closure and
converted to a frozen outcome only when the within-attempt bound is
exhausted; loop resends are byte-stable with the correlation token
outside the fingerprint (I8.4(a)). The U12 declaration states the
sizing inequality: rotation-disposition duration ≤ within-attempt
bound × claim lease (or hosts size budgets to cover recorded-once
aborts per rotation attempt, declared)."*

### R6-7. Provenance: successor form, strong-class evidence, downgrade predicate — holds-with-missing-condition

Landing verified (§1): the precedence sentence ("the creation rule
governs over the chain-break sentence" :1758-1759) genuinely resolves
audit-5 R5-7(1)'s two-sentence priority ambiguity, and derivations
for all four terminal kinds now carry (i) strong-class. Residuals:

1. **Successor-at-expiry still counts the wrong records.** "no
   canonical/minimal/presentation record exists **at the expiry
   moment**" (:1759-1761): the expiring minimal tombstone is itself a
   minimal record existing at that moment — read literally the chain
   never breaks. And a *presentation* record created pre-expiry by a
   mismatched presenter exists at the moment but is purged *with* its
   basis (coupled lifetime, :453-456; "a presentation record alone
   after tombstone expiry proves nothing", :1729-1730): it cannot be
   the successor that carries eligibility *past* expiry, yet the
   landed definition counts its existence at the moment as chain-
   preserving. Basis derivation for such presentations is correctly
   inherited at creation (:1775-1777, flag computed once, copied
   verbatim :1768-1770) — the gap is only the successor *counting*:
   successor must mean a record other than the expiring tombstone,
   existing at the moment *and retained beyond it*, in the same
   incarnation. The unqualified chain-break sentence at :1766-1767
   ("without a successor record") should carry the same qualifier;
   precedence resolves the conflict legally, but the operational
   sentence is the one implementers copy.
2. **Strong-class (i) is declaration, not creation-time evidence.**
   Derivation now requires (i) for rotation/abandon/resume/apply
   alike (:1779-1780) — but provenance records only the conditional
   win (iii). Nothing records *which* executor/sink identity+version
   and *which* guarantee-class declaration version held at creation
   (contrast I1.5's binding for ART, :144-146 — the only identity-
   bound executor clause). Scenario: endpoint declares strong;
   executor fleet changes (new outside-domain worker version) without
   declaration update — no clause suspends definitive eligibility on
   executor/declaration change for non-ART terminals (I6.2(g)'s skew
   rule voids *UA reliance* on stale declarations, :960-962, not flag
   derivation). Apply/abandon terminals then mint chain-unbroken
   flags while a capable outside executor exists — false definitives
   from a conforming-to-the-letter derivation. This is the recurring
   asserted-outcome shape inside the (i) conjunct.
3. **Downgrade predicate landed only in part.** R5-7 required
   downgrade transactions to predicate on "(incarnation,
   state=finished, provenance value read), held to commit." Landed:
   verbatim copy (:1767-1770), single-tx on the dedupe key
   (:1799-1805), predicate-lock acquisition in canonical→presentation
   order (:439-441) — but no explicit (incarnation, finished,
   provenance-read) predicate sentence; "finished" appears only
   descriptively (:1748). Risk is low (terminal flags are immutable
   post-creation; finished records are absorbing) — hence
   missing-condition, not fail.
4. **I9.2(c) eligibility shorthand drops the fingerprint.**
   "won the (incarnation, state, fence) conditional" (:1556-1557) vs
   I10.3(d)'s four-tuple (:1780-1781) and I6.2(b)'s four-tuple.
   Rotation dispositions are capability transitions under (b) and
   must conditional on four; the shorthand invites a three-tuple
   eligibility reading for the wire bit.

**Correction R6-7.** Amend I10.3(d)/I9.2(c): *"'Successor record'
means a record other than the expiring minimal tombstone, in the
same incarnation, existing at the expiry moment and retained beyond
it; presentation records (coupled lifetime) are never successors.
The chain-break sentence carries this definition. Provenance for
(i)–(iii) terminals additionally records executor/sink identity+
version and guarantee-class declaration version at creation; a
change in either suspends definitive eligibility (flags mint plain)
until re-declared — the I6.2(g) skew rule extended to derivation.
Downgrade transactions predicate on (incarnation, state=finished,
provenance value read), held to commit. I9.2(c) eligibility (ii)
reads the four-tuple conditional."*

### R6-8. Budget-guard accounting: terminalizing edge, final-claim first presentation — holds-with-missing-condition

Landing verified (§1) against frozen code (§0): stale-claim UA
non-landing, first-presentation fence loss, started/Uncertain
reconcile precondition, dead-evidence cross-reference, claim-free
signal channel, blob binding — all accurate. The head-advance-resume
vs principal-remedy race **holds**: both are (b)-conditional
capability transitions on (incarnation, state, fence, fingerprint);
whichever commits second aborts/reclassifies (fence incremented,
suspension-instance signal stale per (d)), and resume-revalidation-
failure vs remedy-success serialize identically. No correction needed
there beyond the (b) rule already landed.

Two enumeration gaps against the frozen edges (§0):

1. **The terminalizing claim attempt consumes a cycle without
   incrementing.** A poll→retry cycle that reaches `claim_next` with
   `attempt_count == max_attempts` terminalizes the record unstarted
   (:660-670) — no claim, no transport, record dead. The guard counts
   "claim-consuming" cycles (:1414); the terminalizing attempt is
   cycle-consuming but not claim-consuming, so a host guarding exactly
   as written can spend its last cycle terminalizing the record it
   meant to rescue, then discover via status poll only the
   dead-evidence residual. (Scan-loop side effect: that same claim
   call terminalizes *other* exhausted records, :617-640 — minor,
   covered by I6.1's per-record residual.)
2. **"Issue on first presentation" when the first presentation is
   also the final claim.** Claimed at `attempt_count == max` (budget
   1, or prior Retryable burns), UA lands paused at exhaustion;
   guard permits `remaining == 0` cycles (:1417-1418) — coherent, but
   the endgame then rests entirely on claim-free paths (server-side
   resume + reconcile `Applied` re-mint at `attempt_count`, requiring
   started/`Uncertain` — true for attempt-captured UA, since the
   started marker precedes transport). Landed text nowhere states
   that the `remaining == 0` configuration is lawful *only* with the
   claim-free endgame declared, nor that `resume_after_user_action`
   followed by a claim attempt in that configuration terminalizes
   unstarted. The budget-edge sentence (:1403-1408) acknowledges the
   shape ("a UA landing reachable only on the final budgeted claim is
   self-defeating") but R5-8's guard does not close it.

**Correction R6-8.** Amend I9.1 guard accounting: *"The guard counts
every discovery cycle that reaches a claim attempt, including the
attempt that terminalizes an exhausted unstarted record without
incrementing (claim_next/claim_specific terminalization edges).
Where remaining budget after first-presentation UA capture is zero,
the declared endgame must be the claim-free one (server-side resume
+ reconcile landing on the started/Uncertain record); a local
resume followed by a claim attempt in that configuration is declared
to terminalize unstarted and must not be the discovery path."*

### R6-9. Blob / token / atomicity / §11 / §12 — holds

Verification (§1) is complete: every R4-11 field is enumerated in the
blob (:1243-1255) including remedy class, suspension binding values,
fingerprint alg-id, signing-key id + issuance-proof digest, the
three-valued tier distinct from the catch-up reference, minimal-
Terminal catch-up reference, and provenance class with the
bit-disagreement no-evidence rule; token placement is
request-side-outside-fingerprint with dedupe-ignore, single-use at
successful presentation, and the status-re-query reissue shape with
fresh `evidence_ref` (:1194-1205; I8.3 tuple incl. issuance instance
:1145-1147); atomicity scope is the explicit host-internal sentence
(:1211-1220). No splicing surface remains among enumerated sibling
clauses (I2.5/I6.2(f)/I6.2(g) blob citations all resolve now). §11:
U1 verified incl. I10.3(d) + collision inheritance (:1923); U6
verified — independence invariant decided, mechanism deferred
(:1928); U13 verified — quiesce predicate, abort gate, unavailable
surfacing (:1935). §12 no longer overclaims (:1964-1966 against now-
present body text).

Two non-blocking stalenesses, recorded for the round-7 touch-up and
not rising to a correction: U12's seed cites the watermark only as
"(D3-G1/R4-17)" (:1934) without R5-6's at-issuance predicate or the
abort signal — body text governs, citation should catch up (folded
into R6-6's correction); §12 lists items by R4 label, with R5
amendments (fetch-before-completion, guard accounting) riding under
their parent items namelessly. Neither creates a conforming-but-
unsafe reading.

## 4. Final recommendation

**Not stable for implementation design — but close, and the residue
is now small and enumerable.** Audit-5's prediction is half-vindicated:
round 5 landed faithfully (the round-4 failure mode — missing
corrections under a false §12 — is cured; verification in §1 passes
for 7 of 9 items outright), yet falsification was *not* confined to
verification, because several audit-5 prescriptions were themselves
insufficient as written (watermark direction, disposition definition,
lease-expiry trigger). The settled core (I6.1, dedupe precedence,
downgrade atomicity, lane truth, no-record-free UA) again survives
untouched.

Minimal remaining set, in dependency order:

1. **Soundness predicates (design-blocking):** R6-6 (watermark form:
   boundary-epoch equality or seq equality) and R6-3 (quiesce marker
   in the capture predicate domain; gate counts terminalization only;
   compelled-abort exit; abort-cycle bound + current-gen
   discoverability).
2. **Evidence-at-creation (flags and stops):** R6-7 (successor form,
   executor/class-version in provenance, downgrade predicate,
   four-tuple in I9.2(c)) and R6-2 (in-domain ART-enabled flag
   predicate for the incident stop).
3. **Lifecycle accounting:** R6-5 (fetch-loop budget/endgame,
   presenter-universe servability, token-terms asymmetry), R6-8
   (terminalizing-cycle counting, zero-remaining endgame), R6-4
   (enrollment bootstrap, durable receipts, host-restore
   reinitialization), R6-1 (presentation incarnation field,
   drain-apply exemption scope).

Each R6 correction is clause-level text stated above; none reopens
frozen M4/M7 semantics — the frozen facts in §0 (token-equality
fencing, claim terminalization edges, no abort variant in
`TransportOutcome`) are what several corrections consist in
respecting. If items 1–3 land, a seventh pass should be confined to
verification — with the caveat, learned this round, that the
*prescriptions* must be verified for sufficiency, not merely their
landings for fidelity.
