# Module 6 Invariant Specification — Fourth Adversarial Audit (Round-3 Spec)

**Status: contract-level audit only. No API design, no code, no spec edits.**
Scope: `docs/module6-invariant-specification.md` at revision round 3
(working tree), against `docs/module6-spec-audit-2.md` (C-*),
`docs/module6-spec-audit-3.md` (D3-* — the corrections just applied),
`docs/module6-boundary-investigation.md`,
`docs/client-server-truth-contract.md` rev. 3, and frozen client
semantics in `crates/app-model/src/delivery/mod.rs` (cited as
`delivery/mod.rs:<line>`) plus
`crates/app-model/docs/delivery-invariants.md` (RETRY-5).

Method: (1) every D3 correction from audit-3 treated as a claim to
verify against the round-3 text — landed clause quoted, missing /
partial / weaker-than-required flagged; (2) round-3 machinery
(capability fence, closed-world ART capture, rotation disposition,
provenance flag, trusted-time issuance proof, per-principal
presentation bound, future-gen UA alternative, lock-order/abort
bound) attacked with fresh concrete interleavings concentrated on
compositions the round-3 additions created.
Verdicts: **holds** / **holds-with-missing-condition** / **fails**.
Corrections labelled R4-* give exact clause-level text required.

## 0. Frozen-code verification (newly checked this pass)

- Claim eligibility (`claim_next`, delivery/mod.rs:617-672):
  UA-paused records are skipped by both the exhausted-terminalize
  loop (`user_actionable_code.is_some()` continues, :619-624) and
  candidacy (:647). But once `resume_after_user_action` clears the
  code (:1339), the next claim terminalizes an exhausted record
  *without starting it* (`attempt_count >= max_attempts`, :660-670).
  This is load-bearing for §3 R4-F4/R4-16 below: a UA pause landed
  on the final claim cannot be re-claimed after local resume.
- `reconcile_started` Applied/RT is generation-gated
  (`attempted_generation != attempt_count` → `StaleEvidence`,
  :977-979) *before* the completion branch (:991-1004). Only the
  attempt-path completion branch (:1149-1179) and
  `record_completion` (:1269-1320) are unfenced. I9.4's attack
  paragraph ("an old attempt's genuine `Applied` landing after
  reclaim is *correct*") is therefore path-specific and does not
  say so (§3 R4-18).
- OperatorAssertion `Applied`/`ResponsibilityTransferred`
  completes a record as `CertainApplied` via reconcile
  (:991-1004; certainty `Uncertain` gate :952-954, replay slot
  :941-943, contradiction :944-951, generation :977-979, time
  :980-984). Q2's "Client `CertainApplied` is reachable only from
  `Applied` (or ART…)" (spec :298-300) omits this frozen path
  that I8.5 itself correctly acknowledges (§3 R4-18).

Round-3 core criteria that **survive** this pass (verified, not
re-litigated): I6.1 committed-Terminal provability + Attack-A
dedupe-wins race; I9.2(a) dedupe precedence within retention;
single-transaction downgrade atomicity; C-LANE-1/D3-LANE as now
stated (only `completed`, delivery/mod.rs:1369-1379, unblocks);
AppendOnly deletion decision; I6.2(b′) no record-free UA. What
fails or is under-conditioned is concentrated in bindings and
compositions of the round-3 additions themselves.

## 1. D3 landing verification (job 1)

Surface landing is extensive: nearly every D3 correction is present
near-verbatim. The recurring weakness is not absence but
**propagation**: a field/epoch/duty introduced in one clause is not
carried into the companion clause that must consume it (blob field
list, I2.3 transition list, lock-order vs dedupe precedence), and
three corrections landed as the *asserted outcome* audit-3
prescribed but whose own example mechanisms remain attackable
(D3-P4 trusted-time examples, R4-10; D3-M2 rotation-pending fence
parenthetical, R4-6; D3-G3 abort-bound alternative, R4-17).

| D3 | Landing verdict | Landed clause (spec lines, abridged quote) | Weakness |
|---|---|---|---|
| G1 read freshness | landed | "Status queries, snapshot reads, catch-up tail reads, and evidence issuance are reads inside the serialization domain or must carry a freshness proof (revision / head value / capability fence snapshot) checked by the issuer" (:84-88) | Freshness proof checked *by the (possibly lagging) issuer itself* proves nothing vs primary purge/rebirth — R4-1 note in §3 R4-17/G1 below |
| G2 predicate list | landed | "the presentation-record set for the scoped id incl. its bound count, the canonical row identity and retention tier read by a presentation transaction, the remedy/abandonment authorization state, and the snapshot revision boundary with its membership set" (:69-73) | — |
| G3 lock order + abort bound | landed-but-weaker | "declare a single global lock/predicate acquisition order across head, dedupe/canonical, entity, causal, presentation, and fence rows. Endpoints must declare a serialization-abort bound…; client attempt budgets… must be sized above that bound, or aborts must be answered in a way that does not consume the frozen budget endgame" (:95-102) | Sizing duty unassigned (endpoint cannot size client budget); alternative unnamed and, as stated, undischargable — R4-17 |
| H1 reservation | partial | "version/sequence 'reservation at capture' is **not** a conforming mechanism unless its complete state machine… is declared under this clause and shown to compose with I5.1/I5.2" (:119-124) | Missing the other half of audit-3's option (ii): executor performs *no check beyond capture* / capture decision *binding* at apply — R4-4 |
| H2 closed-world capture | landed | "the capture transaction must perform **every check the executor will ever perform**; the eligibility declaration enumerates that check list… Post-ART `Accepted → Terminal` is forbidden *because* conforming capture makes it unreachable, not by executor fiat" (:107-112) | Verbatim; completeness unverifiable as declared — R4-4/R4-5 |
| H3 ART composition bans | landed | "an ART-issued operation must not be UA-suspended (I6.2), rotation-terminalized (I9.2(c)), or abandoned (I6.2(f)/I10.2). Endpoints offering ART must drain pending ART operations before suspension-issuing classifications and before rotation" (:129-133) | Drain unquiesced = liveness contradiction — R4-5 |
| I1 verbatim scoping | landed | I9.2(a): "verbatim within full-record retention (reduced evidence per I10.3(d) within minimal-tombstone retention)" (:1220-1221); Q1 (:150-152) same | — |
| I2 minimal digest form | landed | "Minimal-tombstone and presentation fingerprints are digest-form regardless of the I3.1 full-record form choice (D3-I2)" (:336-338); minimal tuple (:1457-1459); echo (:253) | Downgrade-time digest computation under named algorithm only implied — minor, R4-8 |
| I3 query surface | partial | "status queries require scope-principal authentication or an explicit endpoint declaration accepting outcome disclosure… queries **never create presentation records**… UA-suspended answer carries the UA code, its remedy class (I6.2(f)), and guarantee class (I6.2(g)) inside the I8.4(b) blob" (:250-258) | Remedy class landed in I2.5 but **not** propagated into I8.4(b)'s field list — R4-11 |
| J1 digest agility | landed | "the digest algorithm identifier is stored with every fingerprint (full, presentation, minimal) and in evidence… Clauses resting on fingerprint equality (I3.2, I6.1, I8.2, I10.3(c)) **inherit** the… collision bound" (:327-336) | List omits I10.3(d), where the end-to-end definitive proof now lives — R4-8 |
| L1 conditional insert | landed | "must **conditionally insert against the canonical row identity and retention tier it read**, held to commit (I1.4/D3-G2)… the presentation transaction aborts and reclassifies against committed state. A presentation record must never commit after the canonical basis it cites has expired" (:353-361) | Reclassify-loop liveness unbounded — R4-15 |
| L2 bound starvation | landed-but-weaker | "must declare the bound, the presenter identity/partitions… counted per (per authenticated principal where available, not only per scoped id…)" (:380-384); "Eviction… is **forbidden**" (:386-391) | "where available" without a delivery-authentication precondition = Sybil partitions — R4-14 |
| N1 dead evidence | landed | "hosts must re-poll and **re-mint**… re-attempt is not always available — frozen claim eligibility excludes locally-terminal records, and never-started records terminalized by the claim path can neither start nor reconcile, so server-side definitive proof for them is permanently unlandable… (a **dead-evidence residual** endpoints/hosts must declare" (:646-655) | — |
| N2 bit in blob | landed | "The bit is itself an asserted field bound in the I8.4(b) single authenticated blob… **a missing or unverifiable bit is treated as not eligible**… derived at issuance from committed proof basis (I6.1/I10.3(c) provenance), never from code vocabulary" (:872-878) | — |
| N3 I6.4 licensing | landed | "Minting is licensed only when **(i)** the endpoint's declared catch-up proof method is sound for the operation's conflict class… **and (ii)** the A-REBIRTH presenter assumption (I10.3(e)) holds" (:813-820) | §11 U16/lane cross-ref present (:1589); class-soundness proof method itself is per-endpoint declared — acceptable |
| F1 fence epochs | partial | "`capability_fence`… **increments on every capability transition**: suspension, resume (including collapsed resume), abandonment, and rotation terminalization. Every apply, suspension, resume, and abandonment transaction must conditionally transition on **(state, capability_fence = value read in that transaction)**… Monotonicity: the fence never decreases or repeats a value for a scoped id" (:680-689) | Rotation-terminalize increments but is absent from the conditional-transition enumeration; no incarnation/row-identity binding across rebirth — R4-1 |
| F2 resume revalidation | partial | "the resume transaction must revalidate applicability (validation, base/causal checks, tombstone/deletion state)… resume must transition `UA-suspended → Terminal(code)` directly… Collapsed resume→Applied is legal only when this revalidation passes in the same transaction" (:718-728) | Non-collapsed `resume→capable` then executor applies later with no apply-time revalidation duty — R4-2. I2.3 transition list not amended — R4-3 |
| F3 signal epoch binding | partial | "Remedy and abandonment signals are single-use and bound to the suspension instance… `(scoped id, UA code, capability_fence at suspension, server-issued challenge/nonce…)`… **Both** signal kinds travel outside the fingerprint-scoped bytes, authenticated as the scope principal" (:741-751) | No binding defined for the two new abandon cases (capable ops, future-gen never-capable ops); fence/challenge absent from I8.4(b) list — R4-3/R4-11/R4-16 |
| F4 frozen UA landing | landed | "a status-query UA-suspended answer is host-side knowledge only (frozen `ExternalOutcome` has no UA variant…) It pauses the local record only via a subsequent attempt-path `UserActionable` landing: the host locally resumes any stale local UA code, claims, re-presents without a remedy signal, and receives UA again" (:757-766) | Each poll→retry cycle burns a frozen claim; at budget edge the cycle terminalizes the record (§0) — R4-16 |
| F5 guarantee class in blob | landed | "Every UA wire response and UA-suspended status answer carries the UA code and guarantee class inside the I8.4(b) blob (D3-F5); reliance on I10.3(a) is permitted only for strong-class answers" (:792-797) | Blob list carries guarantee class but not remedy class/fence (above) |
| M1 future-gen endgame | landed-but-contradictory | "re-mint under the same ordering lane is not a remedy while the BudgetExhausted predecessor stands… The UA-paused alternative requires the I6.2(b′) capture… must declare the suspension's exit when the head never arrives (principal abandonment per I6.2(f) is available; purge is not). A future-generation op must **never be captured capable**" (:1177-1187) | I6.2(f) abandonment is defined for *payload-changing* remedies; future-gen remedy is neither — exit asserted, not predicated — R4-16 |
| M2 rotation disposition | landed-but-weaker | "Rotation must **linearize disposition atomically with head advancement**: in the rotation transaction (or under a rotation-pending fence that makes apply/resume conditional on the pre-rotation epoch and is recovered before reopening), every pre-rotation `Accepted` operation transitions either by completed application (**drain**, with a declared bound and a declared timeout disposition) or to its declared terminal outcome… **ART-issued operations are exempt… must not rotate while it is non-empty**" (:1252-1269) | Fence-recovery branch is an asserted outcome with no predicate; ART timeout disposition contradicts the ban — R4-5/R4-6 |
| M3 head restore | landed | "unless the **entire serialization domain state** — dedupe, presentation records, minimal tombstones with provenance flags (I10.3(d)), capability fences and suspension states, entity versions, revision log — is restored atomically to the same point; partial restore voids I9.2/I10.3(b) and I6.2 guarantees wholesale" (:1190-1197) | Snapshot-regeneration state (D3-K2) absent from the restore set — minor, R4-9 |
| P1 I8.3 injective | landed | "**injective over (verified issuer identity per I8.4(b), scope, operation_id, outcome)** — or some injective equivalent… prefix must derive from the **verified** issuer identity, never the asserted `authority_id` string" (:974-984) | Tuple lacks issuance instance — reissues of one outcome collide — R4-12 |
| P2 blob field list | partial | "issuer identity… scope incl. scope generation, operation_id, outcome kind, terminal/UA code where present, definitive-eligibility bit (Q6), envelope digest, correlation token (a), `evidence_ref` (I8.3), guarantee class for UA answers, assigned revision and catch-up reference/tier for `Applied`…, canonical payload integrity for full Applied — must be bound in **one** authenticated blob" (:1045-1055) | Audit-3's list landed; round-3's own additions did not propagate: remedy class, fence/challenge, fingerprint algorithm id, key id + time-proof binding, projection-unavailable marker, catch-up ref for minimal Terminal — R4-11 |
| P3 correlation atomicity | partial | "Correlation tokens are **unguessable, single-use**, and minted per host attempt… The map check and the frozen presentation must be **atomic with respect to eviction and reclaim in the host**… evidence presented as current-attempt must satisfy both the live token entry *and* I9.4(ii) currency at presentation time" (:1020-1033) | Token placement vs fingerprint scope unstated (per-attempt token in envelope = poison); server-side reissue shape unstated — R4-12 |
| P4 trusted time | landed-but-weaker | "an **issuance proof bound to a declared trusted-time source** (e.g. issuer clock with declared maximum skew and backdating bound, trusted timestamping, or key-epoch sequence tracked by the host). Issuer-asserted wall-clock time alone does **not** establish the trust interval" (:1086-1094) | The three examples are all forgeable by the compromised-key holder if the proof is not independent of that key — attack moved, not removed — R4-10 |
| P5 operator wording | landed | "frozen reconcile accepts it for `Applied`/`ResponsibilityTransferred` subject to replay-slot, certainty-contradiction, generation, and time checks — no digest, liveness, or server-evidence binding exists in the struct" (:1107-1110) | (Certainty-`Uncertain` gate also applies, :952-954 — harmless omission) |
| K1 provenance flag | partial | "`definitive_provenance`** records whether the terminal was recorded with an **unbroken dedupe chain from first presentation (eligible)** or created after chain expiry (**plain forever**, through downgrade and all subsequent duplicate returns)… a committed Terminal licenses definitive only when its provenance is chain-unbroken (or it is a presentation record whose canonical/tombstone basis is chain-unbroken" (:1459-1470) | "Chain" break events undefined; downgrade-copy-vs-recompute unstated; combination case (pre-purge terminal, digest-collided basis) inherits collision only via I10.3(c)'s listing — R4-8 |
| K2 snapshot inequality | landed-but-weaker | "the endpoint must retain the ability to serve a snapshot ≥ its revision containing that entity's state (or its tombstone) to the tombstone's principal — snapshot-regeneration state for such entities is retained at least `H_dedupe-min`, an inequality **independent** of `H_entity-tomb` and of Q5 log compaction… declared projection-unavailable at issuance (tier/bit in the I8.4(b) blob)" (:1490-1500) | Issuance-time bit cannot cover fetch-time access loss; frozen completion can precede fetch — R4-9 |
| K3 presenter universe | landed | "must **enumerate the presenter universe** the horizons cover (client builds/coordinators, restore/backup behavior, manual re-enqueue paths, credentialed-replay stance) and name the party responsible for that enumeration… sizing to the union or declare per-population horizons (U7/U15)" (:1501-1510) | Universe does not name server-internal presenters (stale executor messages) — R4-1/R4-14 |
| K4 capable abandon / liveness | partial | "a **principal abandonment transition for `Accepted(capable)`** (serialized per I6.2(b) fencing, successor state `Terminal(abandoned)` with provenance per I10.3(d)) must be declared, **or** the endpoint must declare an executor-liveness bound covering non-ART capable records; the declaration joins U10/U12 in §11" (:1387-1393) | Transition absent from I2.3's legal list; signal binding undefined for capable ops; U10/U12 rows do not actually carry the item — R4-3/R4-19 |
| D3-LANE | landed | "frozen succession unblocks only on predecessor `completed` (Applied/ART evidence); Terminal (plain or definitive), UserActionable, and BudgetExhausted predecessors block same-lane successors indefinitely, and no declared policy can unblock, skip, or supersede a successor through the frozen coordinator" (:290-296) | — |
| D3-U §11/§12 | partial | U13 "Rotation-disposition atomicity + drain bound + ART pending-set precondition" (:1586); U14 signal binding (:1587); U15 presenter universe (:1588); U16 lane mechanism (:1589); U1/U4/U6/U9/U12 rows amended (:1574-1585). §12 lists "ART×UA/rotation composition… rotation-disposition atomicity and drain bounds (I9.2(c)); minimal-tombstone provenance and snapshot-availability inequality (I10.3(d)); presentation ordering/starvation (I3.2); capability-fence epoch discipline" (:1605-1610) | §12 omits most round-3 bindings (revalidation, signal binding, trusted-time independence, blob completeness, dead-evidence, algorithm agility, head-restore, query auth); U10/U12 do not carry K4 content; U11 does not carry L2 partition content — R4-19 |

**Verification summary:** 33 D3 items checked. Fully landed as
normative predicates: G1*, G2, H2, H3*, I1, I2, J1*, L1, N1, N2, N3,
F4*, F5, M3, P1, P5, K3, LANE (*landed text, falsified in §3 on
composition grounds). Partial or weaker: G3, H1, I3, L2, F1, F2,
F3, M1, M2, P2, P3, P4, K1, K2, K4, U. Nothing wholly missing.
The failures below are therefore *not* "correction not applied"
except where propagation into a companion clause was required and
did not happen (I2.3, I8.4(b), U10/U12 rows).

## 2. Verdict summary (round-3 clauses)

| Clause | Verdict | Headline (detail in §3) |
|---|---|---|
| I1.4 serializable predicates / lock order / abort bound | holds-with-missing-condition | Lock order contradicts dedupe-precedence acquisition as written; abort-bound sizing duty unassigned — R4-17 |
| I1.5 ART closed-world + drain | **fails** (drain/timeout) / holds-with-missing (capture rule) | Continuous ART arrivals + no quiesce; ART timeout disposition cannot lawfully exist — R4-4, R4-5 |
| I2.3 legal transitions | holds-with-missing-condition | Round-3 transitions (resume-revalidation terminal, rotation terminal, capable abandon) never added to the list — R4-3 |
| I3.2 conditional insert + bound | holds-with-missing-condition | Auth precondition for per-principal counting absent (Sybil); reclassify loop liveness unbounded — R4-14, R4-15 |
| I6.1 provability + path-conditional landing | holds | Criterion and D3-N1 dead-evidence text verified; provenance amendment needs R4-8 definitions to be decidable |
| I6.2(b) fence discipline | holds-with-missing-condition | Rotation conditional + incarnation binding missing; rebirth resets fence contradicting "never repeats for a scoped id" — R4-1 |
| I6.2(c) resume / collapsed resume | holds-with-missing-condition | Collapsed path holds (same-tx + I1.4); non-collapsed resume→executor-apply window unvalidated — R4-2 |
| I6.2(d) remedy/abandon signals | holds-with-missing-condition | Suspension-bound signals sound; capable/future-gen abandon bindings undefined; challenge surface missing — R4-3, R4-11, R4-16 |
| I6.2(e) discoverability | holds-with-missing-condition | Poll→retry landing burns frozen budget per cycle (§0) — R4-16 |
| I6.2(f) abandonment exit | **fails** for future-gen use | Payload-changing-only exit vs I9.1's "abandonment available" for generation pause — R4-16 |
| I6.2(g) guarantee class | holds-with-missing-condition | Class in blob landed; rotation-definitive eligibility does not consume class — R4-7 |
| I8.3 namespacing | holds-with-missing-condition | Injective tuple lacks issuance instance — R4-12 |
| I8.4(a) correlation | holds-with-missing-condition | Token placement outside fingerprint unstated; atomicity scope overbroad — R4-12, R4-13 |
| I8.4(b) single blob | holds-with-missing-condition | Round-3 fields (remedy class, fence/challenge, alg id, key/time proof, projection-unavailable) not enumerated — R4-11 |
| I8.4 validity window | holds-with-missing-condition (as predicate shape) / **fails** for two of its three examples | Proof independence from compromised key unstated — R4-10 |
| I8.4(c)/I9.4 freshness decomposition | holds | Host-minted correlation vs frozen attempt_count now distinguished; I9.4 attack paragraph path-imprecision is minor — R4-18 |
| I9.1 future-gen endgame | **fails** (UA alternative) | Abandon exit contradicts I6.2(f); budget-edge UA capture self-defeats — R4-16 |
| I9.2(c) rotation disposition | holds-with-missing-condition | Single-tx shape holds; fence-recovery branch + ART quiesce + weak-class eligibility missing — R4-5, R4-6, R4-7 |
| I10.2 never-purge + exits | holds-with-missing-condition | Capable-abandon transition/ signal/ART-exemption propagation missing — R4-3 |
| I10.3(d) provenance + reduced evidence | holds-with-missing-condition | "Chain-unbroken" undefined operationally; fetch-before-completion and fetch-time access not predicated — R4-8, R4-9 |
| I10.3(e) A-REBIRTH | holds | Enumeration duty landed; add server-internal presenters (R4-1) |
| §11/§12 completeness | holds-with-missing-condition | U13–U16 landed; round-3 binding items have no home — R4-19 |

## 3. Falsification of the round-3 text (job 2)

### R4-1. I6.2(b) fence: rotation conditional, incarnation binding, rebirth reset — holds-with-missing-condition

Three gaps in the landed fence discipline:

1. **Rotation-terminalize is named for increment, not for the
   conditional predicate.** (b) requires "every apply, suspension,
   resume, and abandonment transaction" to transition on
   `(state, fence=read)` (:684-686). I9.2(c) then makes definitive
   eligibility turn on whether "the disposition transaction won the
   capability conditional" (:1273-1275) — a conditional the fence
   clause never requires the rotation transaction to perform.
   Interleaving: rotation scan reads X `UA-suspended` fence f in
   snapshot; remedy-resume commits (fence f+1, capable); rotation
   blind-writes `Terminal(rotation)`; X's new executor later
   applies. Whether I1.4's predicate list saves this depends on
   the disposition tx conflict-detecting the fence row it merely
   read — exactly the state-only-predicate reading D3-F1 was
   written to exclude for the other four transition kinds.
2. **Rebirth resets the fence, contradicting monotonicity.**
   "the fence never decreases or repeats a value for a scoped id"
   (:688-689) is quantified over the scoped id, but after minimal
   expiry the same scoped id is reborn as a new canonical record
   (I10.3(e)) whose fence necessarily restarts. A stale executor
   message from incarnation 1 holding `(capable, fence=0)` matches
   incarnation 2's `(capable, fence=0)` predicate. If the executor
   applies *its queued payload* at the sink conditional only on
   (state, fence), incarnation-1 bytes land under incarnation-2's
   id. The A-REBIRTH presenter universe (I10.3(e)) enumerates
   client-side presenters; server-internal stale executor
   messages are presenters the spec never enumerates. (Restore is
   covered wholesale by I9.1/D3-M3; *normal* rebirth is not.)
3. **Initial fence for capture-suspended ops undefined** (see
   R4-16): `Unknown → Accepted(UA-suspended)` capture in one tx —
   is the fence 0 or 1? Signal binding to "fence at suspension"
   has two conforming readings.

**Correction R4-1.** Amend I6.2(b): *"Every capability transition —
apply, suspension (including capture-directly-to-suspended, whose
initial fence value is declared), resume (including collapsed),
abandonment (suspended or capable), rotation drain-apply, and
rotation terminalization — must conditionally transition on
**(canonical row identity including incarnation, state,
capability_fence = value read in that transaction, presented
fingerprint)**. The fence is scoped to a canonical incarnation:
expiry-and-rebirth creates a new incarnation value stored with
the record; monotonicity is claimed within an incarnation plus
the incarnation binding, never for the bare scoped id across
rebirth. A stale-executor message from a prior incarnation
satisfies no predicate in a later incarnation. The disposition
transaction of I9.2(c) is a capability transition under this
clause for every operation it drains or terminalizes."*

### R4-2. Resume revalidation: non-collapsed path races a third op — holds-with-missing-condition

Collapsed resume holds: revalidation "in the same transaction"
(:727-728) plus I1.4 entity-version predicate fencing excludes
the race. The non-collapsed path does not:

1. X suspended (RejectOnConflict, base v10). Remedy presented;
   resume tx revalidates (entity still v10), transitions
   `suspended → capable`, commits (fence f+2).
2. Third op Y commits against the entity (v10→v11) — or the
   entity is tombstoned.
3. Executor E applies X from `capable`. No clause requires E's
   apply transaction to revalidate base/causal/tombstone state;
   Q6 classification "reads entity version inside the acceptance
   transaction" — acceptance was the original capture, before
   the pause. E applies a stale-base overwrite (contract §10
   forbidden: "never silent overwrite"), or, reading its snapshot,
   applies after the tombstone (resurrection-by-resume, I7.2).

This is audit-3 F2's point 3, which the D3-F2 correction text did
not fully close: it predicates the *resume* tx, not the
*subsequent apply*. The same window exists for every
`Accepted(capable)` record (not only resumed ones): capture-time
classification is stale by apply time in general — which is
precisely why I1.5 restricts ART, but the spec never states the
non-ART executor's apply-time duty.

**Correction R4-2.** Add to I6.2(b)/(c) and Q6 concurrency: *"Every
apply transaction (from `Accepted(capable)`, including a newly
resumed record) must revalidate applicability — validation,
base/causal predicates, tombstone/deletion state, and generation
head — against committed state inside the apply transaction,
conditionally on the entity-version/causal/head predicates read
there (I1.4). If revalidation fails, the apply transaction must
transition the record directly to `Terminal(code)` (definitive
eligibility per I6.1 with provenance per I10.3(d)) and must not
apply; this transition is distinct from abandonment. For
ART-issued records this failure mode is non-capture-decidable by
definition and governed by I1.5 (see R4-4): conforming ART
capture has made it unreachable, and its occurrence is a
non-conforming capture, never a lawful executor terminalization."*

### R4-3. I2.3 transition list incomplete; capable-abandon signal unbound — holds-with-missing-condition

Round 3 added three writers/transitions and amended none of
I2.3's enumeration (:221-235): `UA-suspended → Terminal(code)` at
resume-revalidation (I6.2(c)), `Accepted(capable|UA-suspended) →
Terminal(code)` at rotation disposition (I9.2(c)), and
`Accepted(capable) → Terminal(abandoned)` (I10.2). The generic
`Unknown|Accepted → Terminal(code)` (:224-225) arguably covers
them, but the specific within-`Accepted` sentences then read as
exhaustive ("only via the I6.2 suspension transaction", "only as
the named collapsed…", "only via the principal abandonment
transaction") and an implementer building the state machine from
the specific list omits three transitions other clauses require.
Separately, I10.2's capable-abandon signal "obeys I6.2(d) epoch
binding" (:1392-1393) — but (d) binds signals to a *suspension
instance* `(UA code, fence at suspension, nonce)`; a capable op
has no UA code and no suspension. And I1.5's ban ("ART-issued…
must not be… abandoned") is not restated at the capable-abandon
site.

**Correction R4-3.** Amend I2.3 to enumerate, with their governing
clauses: *"UA-suspended → Terminal(code) by resume-revalidation
(I6.2(c)/R4-2); Accepted(capable) → Terminal(code) and
UA-suspended → Terminal(code) by rotation disposition (I9.2(c));
Accepted(capable) → Terminal(abandoned) by principal abandonment
(I10.2), exempting ART-issued records per I1.5."* Amend I6.2(d):
*"Abandonment of an `Accepted(capable)` record (I10.2) is bound
as `(scoped id, capability_fence at abandonment issuance,
single-use nonce)`, outside the fingerprint-scoped bytes,
authenticated as the scope principal; a suspension-instance
binding is undefined for capable records and must not be
required of them."*

### R4-4. I1.5 closed-world capture: who enumerates, sink-private checks, executor binding — holds-with-missing-condition

The rule ("capture must perform every check the executor will
ever perform", :107-109) is the right predicate shape, but three
completeness holes remain:

1. **Enumeration authority/versioning.** The eligibility
   declaration enumerates the list, but nothing binds the list to
   the executor/sink version that must conform to it. An executor
   upgrade adding a sink-side typed rejection (e.g. downstream
   shard validation using executor-private state — a check the
   capture tx, confined to the serialization domain, cannot
   perform at all) silently makes every prior capture
   non-conforming, with discovery only at the R4-5 immortal-record
   disposition. I6.2(b) scopes UA to in-domain executors; I1.5
   has no analogous domain scoping for ART, although I1.1 already
   requires the effect inside the acceptance domain — an
   external sink breaks both and neither clause says so for ART.
2. **Re-performance ambiguity.** "Perform every check" does not
   forbid the executor *re-performing* a capture-decidable check
   at apply time with a different result (authorization valid at
   capture, revoked before apply). Capture performed it; executor
   performing it again is exactly the async-poison shape of
   audit-3 H2, now dressed as conformance with the letter of the
   clause.
3. **Non-conforming disposition is an asserted outcome.**
   "the record remains `Accepted(capable)` and the ART claim for
   that endpoint/class is void" (:115-118) decrees server-side
   facts; it cannot un-complete client records already landed
   `CertainApplied` via frozen ART (delivery/mod.rs:1304-1315),
   and it leaves an immortal record (I10.2 forbids purge, I1.5
   forbids abandon/terminalize, I9.2(c) forbids rotation) with no
   declared retention bound. D3-H2 prescribed this text; round 4
   must add what the outcome needs to be operable.

**Correction R4-4.** Amend I1.5: *"The eligibility declaration
enumerates (i) the closed check list, (ii) the executor/sink
identity and version bound to that list — any executor or sink
change suspends ART issuance for the class until the list is
re-enumerated — and (iii) that executor and sink are inside the
I1.4 serialization domain; an outside-domain sink check is
non-capture-decidable and bars ART. The executor must apply the
capture decision without re-performing any listed check;
re-performance with fresh state (authorization, external
reference, expiry) is a non-capture-decidable condition and bars
ART for the class. A discovered non-decidable condition is a
non-conforming capture incident: ART issuance for the class
stops, already-landed client completions are uncorrectable (the
declaration must say so), and the quarantined record's retention
bound and rotation consequence are declared under U10; 'claim
void' has no retroactive effect on landed certainty."*

### R4-5. ART drain-before-rotation/suspension vs continuous arrivals — fails

1. **Rotation liveness.** I1.5/I9.2(c): ART pending set must
   drain; endpoint "must not rotate while it is non-empty"
   (:1267-1269). Nothing quiesces *new* ART issuance or new
   capable captures during drain. Interleaving: drain progresses
   through the pending set while new ART captures refill it
   (head still 4, endpoint still ART-capable); the set is
   continuously nonempty; rotation never linearizes; future-gen
   ops (I9.1) wait forever for a head that the drain rule
   indefinitely postpones. The declared "drain bound" (:1258)
   bounds a *set*, but the set is not frozen — I9.2(c) freezes
   the disposition set "at the rotation linearization point"
   (:1263-1264), which never occurs if linearization waits for
   an empty ART set that arrivals keep refilling.
2. **ART timeout disposition does not exist.** I9.2(c) requires
   drain "with a declared bound and a declared timeout
   disposition" (:1258-1259) and simultaneously forbids
   terminalizing ART ops. On timeout the only lawful
   dispositions are (a) abort the rotation (head unchanged) or
   (b) wait indefinitely. Neither is stated; an implementer
   following the timeout sentence literally terminalizes,
   violating the ban — the original audit-2 N1 lie, re-entered
   through the timeout door.
3. **Suspension drain is over-broad.** "drain pending ART
   operations before suspension-issuing classifications"
   (:131-133) reads globally: classifying op Z (non-ART) as
   UA-suspended waits for *unrelated* ART ops to drain. Under
   continuous ART load, suspension classification starves
   globally, not just for ART ops.

**Correction R4-5.** Amend I1.5/I9.2(c): *"Drain begins by
atomically quiescing, under the rotation-pending fence (or the
head lock), new ART issuance and new capable captures for the
draining class/generation; the pending set is frozen at
quiesce and the drain bound applies to that frozen set. For
ART operations the timeout disposition is abort-the-rotation
(head unchanged, fence lifted only if no disposition has
committed) or declared continued waiting — never
terminalization; an endpoint whose ART pending set repeatedly
times out declares rotation unavailable for that generation
rather than terminalizing. Suspension of an operation requires
drain only of that operation if it is ART-issued (which I1.5
already forbids suspending); unrelated ART pending sets do not
block suspension classification of other operations."*

### R4-6. I9.2(c) disposition cost, contention, and fence recovery — holds-with-missing-condition

The single-transaction shape holds (set frozen at linearization,
head-row conflict per I9.2(b)). Two residual shapes:

1. **Cost/contention.** Scanning "every pre-rotation `Accepted`"
   under the rotation tx holding the head row (:1252-1256,
   cost acknowledged :1264-1266) blocks all acceptances for the
   namespace for the scan+disposition duration. Each blocked
   acceptance aborts `Retryable` (I9.2(b)) and burns a frozen
   claim (R4-17). The pending set is unbounded by construction
   (I10.2 never purges `Accepted`; UA-suspended accumulates by
   principal inaction). Acknowledging cost as "an endpoint
   sizing obligation" (:1265-1266) does not predicate a bound:
   no maximum disposition duration, no requirement to choose
   the fence shape when the bound is exceeded.
2. **Fence recovery is an asserted outcome.** "(or under a
   rotation-pending fence… and is recovered before reopening)"
   (:1254-1256) — recovered how, by whom, against what durable
   set? Interleaving: fence tx commits; disposition worker
   terminalizes half the set (definitive terminals issuable);
   crash; recovery "reopens" by lifting the fence without
   completing disposition (the disposition-first crash window
   of audit-3 M2(i), reborn through the recovery branch);
   meanwhile-accepted gen-4 ops apply post-rotation. Or:
   recovery re-scans for pending ops after reopening, and ops
   accepted during the fence (if captures weren't blocked —
   the fence predicate covers "apply/resume", :1255, not
   capture) are missed.

**Correction R4-6.** Replace the parenthetical with: *"The
rotation-pending fence shape is permitted only when (i) the
fence transaction durably records the frozen pending set and
blocks new capable captures and new ART issuance for the
pre-rotation generation (apply/resume conditionality alone is
insufficient), (ii) head advancement occurs only after every
recorded operation is dispositioned, and (iii) crash recovery
completes disposition of the recorded set before any acceptance,
apply, or resume reopens; aborting the rotation (lifting the
fence) is lawful only if no disposition has committed. The
single-transaction shape is permitted only when the pending-set
size and disposition duration are within the declared bound;
disposition duration under the head lock is declared load for
the I1.4 abort bound (U12/U13)."*

### R4-7. Rotation-terminalized UA-suspended: eligibility vs class and frozen landing — holds-with-missing-condition

Eligibility is stated as "eligible iff the disposition
transaction won the capability conditional fencing all
executors (I6.2(b)), ineligible for ART-exempt or unfenced
dispositions" (:1272-1276). Two omissions:

1. **Weak-class / outside-domain executors.** A weak-class UA
   endpoint (I6.2(g)) by declaration may have executors the
   transaction domain cannot fence (queued capable messages).
   The disposition tx wins its conditional *in the database*;
   the outside executor applies *at the sink* afterwards.
   Definitive issued on the conditional-win alone is then a
   lie. Eligibility must consume the I6.2(g) class and the
   I6.2(b) domain scope, and the conditional-win fact must be
   *recorded* (provenance, I10.3(d)) at disposition — the wire
   bit is "derived from committed proof basis" (Q6 :877-878),
   but I9.2(c) never requires the basis to be committed.
2. **Frozen landing for a UA-paused local record** is nowhere
   cross-referenced: the client record is locally UA-paused
   (excluded from claiming, §0), so attempt-path definitive
   landing requires the poll→local-resume→claim→re-present
   cycle (budget-burning, R4-16) or reconcile re-mint at
   current `attempt_count` (I6.1/D3-N1 path). Eligibility at
   the server does not entail landability; I9.2(c) should say
   landing is governed by I6.1.

Also: the sentence covers only UA-suspended ops explicitly;
rotation-terminalized *capable* ops (timeout disposition) need
the same recorded-conditional predicate, and the ART-exempt
clause is vacuous (ART ops are completed client-side and, per
R4-5, are never terminalized at all — there is no ART
"disposition" whose eligibility could be ineligible).

**Correction R4-7.** Amend I9.2(c): *"A rotation terminal
(capable or UA-suspended) is definitive-eligible iff (i) the
endpoint is strong-class with all executors inside the I6.2(b)
domain, (ii) the disposition transaction won the (incarnation,
state, fence) conditional of R4-1 for that operation, and
(iii) that win is recorded in the record's provenance
(I10.3(d)) atomically with the terminal; the wire bit is
derived from (iii), never from the code. Landing on a
UA-paused or otherwise locally paused record follows I6.1's
path conditions (reconcile re-mint or attempt-path re-presentation);
eligibility asserts server-side provability only. ART-issued
operations receive no rotation terminal (I1.5/R4-5)."*

### R4-8. I10.3(d) provenance: chain definition, downgrade copy, digest-collided basis — holds-with-missing-condition

The flag exists (the tuple defect is fixed), but "unbroken
dedupe chain from first presentation" (:1460-1462) is not an
operational predicate:

1. **Break events undefined.** Does the chain break at full-record
   expiry, at minimal expiry, at downgrade, at rebirth? The
   dangerous case is a terminal *created* after minimal expiry
   (plain forever); but a terminal created during the minimal
   window against the minimal tombstone (e.g. presentation
   mismatch terminal, or a reclassification) — is its chain
   "unbroken"? It depends on the tombstone's flag, which the
   presentation sentence gestures at (:1469-1470) without
   defining derivation.
2. **Downgrade copy vs recompute.** "plain forever, through
   downgrade" (:1462) implies the flag is copied, but the
   downgrade sentence (:1474-1476) predicates atomicity, not
   flag preservation. An implementer deriving the flag at
   downgrade time ("chain unbroken at downgrade" — true of
   every continuously-existing record) flips post-expiry plain
   terminals to eligible at exactly audit-3 K1 step 3.
3. **Digest-collided basis.** A canonical Terminal created
   pre-purge with eligible flag, downgraded to a *digest-form*
   minimal fingerprint: J1's collision-inheritance list
   (I3.2, I6.1, I8.2, I10.3(c), :334-336) omits I10.3(d), the
   clause that now carries the end-to-end proof. For the
   collided-presenter case the definitive for the *other*
   bytes is in fact truthful (the id is absorbing-terminal);
   the false direction is collided-duplicate against minimal
   `Applied`. Either way the inheritance must be stated where
   the proof lives. Similarly, rotation/abandon/resume-revalidation
   terminals (R4-2/R4-3) derive eligibility from conditional
   wins, not from chain alone — the flag definition must say
   which terminals are flag-eligible by construction.

**Correction R4-8.** Amend I10.3(d): *"The dedupe chain for a
scoped id breaks exactly at minimal-tombstone expiry without a
successor record; downgrade full→minimal does not break it and
**copies `definitive_provenance` verbatim — the flag is computed
once, at terminal creation, and never recomputed at downgrade
or at duplicate return**. A terminal created while a canonical
record, minimal tombstone, or presentation record with an
eligible basis exists in the same incarnation carries the
basis's provenance; a terminal created with no such basis
(post-expiry rejection/reclassification) is plain forever.
Presentation-record eligibility derives from its basis record's
outcome and provenance in the same incarnation (R4-1). Rotation,
abandonment, and resume-revalidation terminals are eligible
only when their creating transaction won the R4-1 conditional
and I10.3(d) provenance records that win. All proofs in this
clause inherit the I3.1 digest collision bound (add I10.3(d)
to the J1 list); for a digest-collided presenter against a
minimal Terminal the definitive is truthful only because the
incarnation is absorbing-terminal, and against a minimal
Applied it is the declared collision residual."*

### R4-9. Reduced evidence: fetch-before-completion, fetch-time access, tombstone-after-purge — holds-with-missing-condition

K2's inequality is a real predicate, but servability at
*issuance* (`tier/bit`, :1497-1500) is not servability at
*fetch*, and completion can precede fetch:

1. **Frozen completion precedes harvest.** Reduced
   `Applied(revision, catch-up-ref)` presented via
   `record_completion`/attempt completion lands immediately
   (unfenced, delivery/mod.rs:1149-1179/1304-1315): ownership
   released, `CertainApplied`. The spec forbids *projecting*
   from the reduced form (:1488-1490) but not *completing* on
   it. If the fetch then fails — principal lost the subset
   between issuance and fetch (I5.4 typed removal), or the
   snapshot is servable to the tombstone's principal but not
   to *this* presenter (multi-principal scope) — the client
   has released ownership for canonical state it can never
   obtain. Certainty is truthful (effect applied); contract
   §4 convergence ("projection adopts the canonical result",
   truth-contract.md:121-126, evidence "**MUST** carry the
   canonical resulting state (or its versioned delta)")
   silently fails. The spec's claim that §4 "is satisfied by
   the catch-up reference + host obligation to fetch"
   (:1487-1489) asserts away the MUST: a reference is neither
   state nor delta.
2. **Tombstoned-entity snapshot.** The inequality requires a
   snapshot "containing that entity's state (or its
   tombstone)" (:1492-1493) retained ≥ `H_dedupe-min`
   "independent of `H_entity-tomb`". After the entity
   tombstone itself purges at `H_entity-tomb`, "snapshot
   regeneration state" must still contain the tombstone
   marker — i.e. the inequality *extends* entity-tombstone
   retention for referenced entities, which is lawful (I7.3
   is a floor) but is nowhere stated as the consequence; a
   reader implementing "independent" as "separate archive"
   duplicates retention the floor already permits extending,
   and a reader implementing purge-at-H_entity-tomb breaks
   the inequality. Snapshot semantics for purged tombstones
   (included as markers vs omitted as absent rows) decide
   whether the host can distinguish "deleted" from "never in
   subset" (I5.4) — unstated.

**Correction R4-9.** Amend I10.3(d): *"Reduced Applied evidence
must not be presented to any frozen completion path until the
host has obtained, at fetch time, canonical state via delta at
that revision or a snapshot ≥ revision that contains the entity
state or its tombstone marker for the presenter's principal and
subset; fetch and presentation are one host-obligation sequence
(tier/projection-unavailable in the blob, R4-11, gates it).
Servability is predicated at fetch time, per (principal,
subset), not only at issuance; loss of subset access between
issuance and fetch makes the fetch unsatisfiable and the host
must re-issue via status query rather than completing.
Satisfying the inequality requires retaining tombstone markers
for referenced entities in snapshot-regeneration state until
minimal expiry, extending beyond H_entity-tomb for those
entities (I7.3 is a floor). The reduced form is a declared
narrowing of contract §4 carriage, satisfied only by the
fetch-before-completion sequence above, not by the reference
alone."*

### R4-10. I8.4 trusted time: proof must be independent of the compromised key — holds-with-missing-condition (fails for two examples)

D3-P4 landed, but its example sources do not discharge the
attack it names (compromised K1 backdating):

1. **Issuer clock.** If the issuance proof is the issuer's own
   clock assertion authenticated under infrastructure the K1
   holder also controls, backdating bound is self-declared.
   The predicate needs the clock proof authenticated
   *independently of the evidence-signing key* and bound to
   the evidence digest; "bound to a declared trusted-time
   source" (:1087-1088) does not say independent or
   digest-bound.
2. **Host-tracked key-epoch sequence.** Epoch numbers are
   issuer-asserted integers signed by K1: forged evidence
   claiming "epoch 3" presented after revocation at epoch 7
   passes any check that trusts the claimed epoch. Host
   tracking helps only if epochs are anchored in authenticated
   rotation announcements the host received *before* the
   evidence, and evidence is accepted only if the host can
   place its receipt (or an independent timestamp) inside the
   epoch interval — receipt-time anchoring the clause never
   states. As written the host-clock attack is moved: host
   receipt time + skew (:1098-1100) accepts not-yet-valid
   evidence under a future-skewed host clock whose skew bound
   is likewise undeclared.
3. **Splice.** Key id + issuance proof are required to be
   "carried" (:1086-1088) but are not listed inside the
   single blob (:1045-1055); a proof from a genuinely-issued
   in-window blob can be spliced onto a backdated forgery
   unless the proof is digest-bound to this blob.

**Correction R4-10.** Amend the validity-window paragraph:
*"The issuance proof must be (i) authenticated by a source
independent of the evidence-signing key, (ii) bound to the
digest of the single I8.4(b) blob including signing-key id,
and (iii) verifiable against a trust interval the host can
establish without trusting issuer-asserted time: trusted
timestamping, or host receipt anchored before the revocation
announcement under a declared host-clock skew bound whose
source is declared. Issuer-clock assertions and key-epoch
numbers authenticated only by the signing key are issuer-
asserted time and do not satisfy this clause. Grace-window
forgery exposure must be declared per source."*

### R4-11. I8.4(b) blob completeness vs round-3 additions — holds-with-missing-condition

The splice attack (audit-2 D1) applies to every asserted field
not enumerated. Round 3 added asserted fields in other clauses
without extending the list at :1045-1055:

- **UA remedy class** (payload-invariant vs changing, I2.5
  :256-258, I6.2(f)): absent from the list. A relay flipping
  remedy class induces abandon-of-resumable (double intent) or
  resume-of-payload-changed (mismatch poison) on a genuine blob.
- **Capability fence at suspension / challenge nonce**
  (I6.2(d) signal binding): absent. The host cannot mint a
  bound remedy/abandon signal from a status answer that does
  not carry the binding values inside the blob; the values
  must come from somewhere authenticated.
- **Fingerprint/digest algorithm identifier** (D3-J1 "stored
  with every fingerprint… and in evidence", :328-329):
  absent from the list; envelope digest without algorithm id
  is ambiguous across the J1 migration boundary.
- **Signing-key id + trusted-time proof** (validity window):
  absent; see R4-10(3).
- **Projection-unavailable marker** (I10.3(d) :1498-1500
  "(tier/bit in the I8.4(b) blob)"): the list has "catch-up
  reference/tier" for Applied but not the unavailable marker
  as a distinct asserted value; and catch-up reference for
  *minimal Terminal* answers (I2.5 :260-261) is not in the
  list at all (list scopes it to Applied).
- **Definitive provenance class** for Terminal answers: the
  bit is listed, its derivation basis is not; including the
  asserted provenance (eligible/plain, R4-8) lets the host
  cross-check bit vs provenance inside one blob.

**Correction R4-11.** Extend the (b) list with: *"for UA
answers: UA remedy class (I6.2(f)) and the suspension binding
values (capability_fence at suspension and/or server challenge
nonce, I6.2(d)); fingerprint algorithm identifier wherever an
envelope/fingerprint digest appears; signing-key identifier
and the trusted-time issuance proof digest (validity window);
for Applied: tier ∈ {full, reduced, projection-unavailable}
as an asserted value distinct from the catch-up reference;
for minimal-tier Terminal answers: catch-up reference;
for Terminal answers: asserted definitive-provenance class
(chain-unbroken / plain, I10.3(d)) from which the eligibility
bit is derived — a blob whose bit and provenance class
disagree is unverifiable (no-evidence)."*

### R4-12. Correlation token: placement vs fingerprint, single-use vs reissue — holds-with-missing-condition

1. **Placement collision (new).** Tokens are "minted per host
   attempt" (:1020-1022) and carried "inside the channel-
   authenticated/signed response payload" (:1010-1013). The
   request-side placement is unstated. If the per-attempt
   token travels in the M6 envelope, the fingerprint — "over
   … the full M6 envelope exactly as first presented"
   (I3.1 :312-315) — changes on every retry: every legitimate
   retry becomes an I3.2 mismatch. The remedy-signal clause
   (I6.2(d)) learned this lesson for remedy flags; the
   correlation clause did not apply it to tokens. Token must
   be outside fingerprint-scoped bytes on the request side
   and echoed inside the authenticated response.
2. **Server reissue shape.** Single-use consumption means a
   retransmitted genuine ack (relay retry, server resend) has
   no live map entry and is discarded (:1016-1020) — safe but
   the liveness path (re-poll → server reissues evidence
   bound to a *new* token on a *duplicate* delivery, dedupe
   returning stored outcome) is unstated, and interacts with
   I8.3: reissued evidence for the same outcome must not
   reuse `evidence_ref` in a way the injective tuple
   (issuer, scope, id, outcome) collapses — server refs must
   be unique per issuance, or the host namespace must include
   an issuance instance.
3. **Dedupe interaction.** A duplicate delivery carrying a
   fresh token must be fingerprint-identical (token outside
   scope, point 1) and must return the stored outcome in a
   newly-minted blob; "verbatim" duplicate return (I2.2) is
   about outcome, not blob bytes — worth one sentence, since
   evidence_ref/token freshness contradict a literal
   stored-blob replay.

**Correction R4-12.** Amend I8.4(a)/I8.3: *"Correlation tokens
travel outside the fingerprint-scoped bytes on the request
side (transport/auth channel), are echoed inside the
authenticated response blob, and are ignored by server dedupe
and fingerprint comparison; a per-attempt value inside the
envelope would manufacture I3.2 mismatches on every retry.
Single-use consumption occurs at successful host presentation;
a discarded duplicate acknowledgement is recovered by
status re-query, on which the server reissues evidence bound
to the new attempt's token with a fresh per-issuance
`evidence_ref` (I8.3 namespacing is injective over verified
issuer, scope, operation_id, outcome, and issuance instance
or the server ref itself). Stored-outcome verbatim return
(I2.2) binds outcome fields, not blob bytes."*

### R4-13. Check-then-present atomicity: scope of the guarantee — holds-with-missing-condition

The prompt's residual window — verification passes, then
suspension/rotation lands server-side before frozen
presentation — decomposes by outcome:

- Genuine `Applied`: issued only post-commit (I1.3); `Applied`
  is absorbing (I2.2); no later server transition can falsify
  it. Window benign.
- Genuine ART: suspension/rotation-terminalization of ART ops
  is banned (I1.5); a conforming server cannot falsify it in
  the window. A non-conforming server can, but that is the
  R4-4 incident case, not an atomicity property host code can
  supply.
- Genuine definitive Terminal: absorbing; benign.
- Token-fenced landings (definitive/UA on the attempt path)
  are generation-checked by frozen code regardless of host
  atomicity.

So the composition holds *under I1.5/I9.2(c) conformance*, but
the clause's rationale — "only this host atomicity prevents
stale-attempt evidence from landing as current" (:1027-1029) —
overstates: for genuine `Applied`, stale-attempt landing is
*correct* by I9.4's own attack paragraph, and host atomicity
can only ever cover host-internal eviction/reclaim (map entry
vs coordinator claim in possibly different host threads/
processes), never server-side state. The normative content
needed is: the atomic step includes the frozen call under the
same host serialization that guards eviction/reclaim and the
I9.4(ii) currency check; and truth-at-presentation for
completion evidence rests on I1.1/I1.5/I9.2(c), not atomicity.

**Correction R4-13.** Amend I8.4(a): *"The atomic step covers
host-internal eviction, reclaim, and the I9.4(ii) currency
check explicitly, held across the frozen presentation call;
it makes no claim about server-side transitions after
issuance, whose safety for completion evidence follows from
I1.1 (Applied absorbing), I1.5 (ART non-transition), and
I9.2(c) (disposition bans), and for non-completion evidence
from frozen token fencing. Discarding genuine Applied
evidence for staleness is a liveness choice, not a safety
requirement (I9.4)."*

### R4-14. I3.2 bound per principal: authentication precondition, Sybil, same-principal flood — holds-with-missing-condition

D3-L2 landed the declaration ("per authenticated principal
where available", :382-384) but the precondition that makes
per-principal counting meaningful is nowhere in the spec:
**no clause requires presenter authentication for deliveries.**
Scope-principal authentication is required for remedy/
abandonment (I6.2(d)) and optionally for status queries
(I2.5) — not for the presentations that consume the bound.
Interleavings:

1. **Sybil.** Unauthenticated presenter asserts a fresh
   principal string per flood presentation. Per-principal
   bound × unbounded principals = unbounded presentation
   storage (the C-I3.2-3 flooding defect returns through the
   partition key).
2. **Same-principal multi-device flood.** The audit-3 L2
   scenario is a buggy *fleet of the same user's devices*
   filling the bound. Per-principal partitioning does not
   reserve space inside the principal's own partition; the
   legitimate device and the flood share the key.
3. **Endpoint-authenticated ≠ principal-authenticated.**
   I8.4 channel authentication authenticates the endpoint to
   the client; it gives the server no principal identity
   unless delivery authentication is separately declared.

**Correction R4-14.** Amend I3.2/U11: *"Per-principal bound
counting is valid only where presentation requires verified
scope-principal authentication (asserted principal strings do
not partition). Deployments without delivery authentication
count per scoped id globally and declare the starvation
residual without partition relief. Every deployment also
declares a global per-scoped-id storage cap bounding
bound × declared-principal-universe (I10.3(e)); within a
principal, the partition key may further subdivide by
presenter/device instance where the authentication establishes
it, and the declaration must state the key exactly. The
presenter universe enumeration (I10.3(e)) includes the
authentication basis for every partitioned presenter class."*

### R4-15. Presentation vs downgrade: abort–reclassify loop liveness — holds-with-missing-condition

D3-L1's conditional insert is safe; its liveness under churn
is unbounded. Interleaving: presentation tx T_P reads full
record, stalls; downgrade commits (tier flips); T_P aborts,
reclassifies against minimal; minimal expires and rebirth
commits (row identity flips); T_P aborts again; a third
downgrade cycle begins. Each abort answered `Retryable` burns
a frozen claim (R4-17), and nothing bounds reclassify
iterations for presentation transactions specifically (I1.4's
abort bound is endpoint-global and, per R4-17, unassigned).
Churn need not be adversarial: purge workers + rebirth +
multi-device divergent presenters under load suffice. Also
the predicate *form* — "conditionally insert against… held to
commit" (:354-355) — must be a predicate/key-range lock on the
canonical tier for I1.4 to conflict-detect a concurrent
downgrade; a value-check at insert commit under snapshot
isolation is the phantom shape §6/§9 audits keep killing.

**Correction R4-15.** Amend I3.2: *"The conditional insertion
is a predicate lock on (canonical row identity, retention
tier) held to commit (I1.4); downgrade and minimal-expiry
transactions acquire the same predicates in the declared lock
order (canonical → presentation). Presentation reclassify
iterations are bounded by a declared bound counted in the
I1.4 abort bound; on exhaustion the presentation receives a
non-recorded plain `Terminal` (never definitive) rather than
retrying indefinitely, and the consequence is the declared
L2 starvation residual for that presentation."*

### R4-16. Future-gen UA alternative: abandon contradiction, fence existence, budget edge — fails

The UA-paused alternative for future-gen ops (I9.1, D3-M1)
fails in three compounding ways:

1. **Exit contradiction.** I9.1: "principal abandonment per
   I6.2(f) is available" for the never-arriving head
   (:1185-1186). I6.2(f) defines abandonment exit for
   *payload-changing* remedies, successor
   `Terminal(UA_superseded)`. A future-gen pause's remedy is
   neither payload-changing (same bytes apply when head
   arrives) nor a principal-performed external fix. Read
   strictly, (f) gives no abandonment right for this code;
   read loosely, any suspended op is abandonable and (f)'s
   payload-invariant/changing distinction loses its meaning.
   The capability fence exists only implicitly: capture-to-
   suspended in one tx never had a capable epoch (R4-1(3)),
   and the abandon signal's binding values (code/fence/
   challenge) appear in no enumerated surface (R4-11).
2. **Budget edge (frozen-verified, §0).** UA capture consumes
   the claim that presented it (count incremented at claim,
   delivery/mod.rs:672). If future-gen presentations before
   the UA classification — or the F4 poll→retry re-landing
   cycle (I6.2(e): local resume → claim → re-present → UA) —
   consume the remaining budget, the record sits locally
   UA-paused at `attempt_count == max_attempts`. Local resume
   then makes it claim-eligible only to be terminalized
   unstarted at :660-670. The server record is
   `Accepted(UA-suspended)` forever; the client record is
   BudgetExhausted; no frozen path re-presents remedy, head
   arrival is undiscoverable by that client, and the
   successor lane is blocked by the dead predecessor
   (C-LANE-1). The alternative's raison d'être — avoiding the
   BudgetExhausted+Uncertain dead end of the Retryable
   endgame — is defeated at the budget edge by its own
   discovery mechanics.
3. **Head-arrival resume unnamed.** When the head does advance
   to the op's generation, resumption needs a trigger:
   server-side resume on head advance (no principal remedy),
   or principal remedy signal after the fact. I6.2(c)/(d)
   require an authenticated remedy signal bound to the
   suspension — head advance is neither. Unstated, endpoints
   will diverge on whether the op resumes at all.

**Correction R4-16.** Amend I9.1/I6.2(f): *"A future-generation
UA code is declared as its own remedy class: resume is
triggered by head advancement to the op's generation (server-
side, revalidated per I6.2(c) at that moment; no principal
remedy signal required) or by principal remedy signal;
principal abandonment is available for this code regardless
of the payload-invariant/changing classification, via the
R4-3 capable/suspended signal binding, successor
`Terminal(generation_abandoned)` with provenance. The
capture-suspended record is created with declared initial
fence and the binding values carried in the UA blob/status
answer (R4-11). Endpoints choosing the UA alternative must
issue it on first presentation (or declare reserved attempts):
the UA landing must not be reachable only on the final
budgeted claim. Remedy and head-arrival resume must be
presentable/discoverable without a frozen claim after a local
UA pause at budget exhaustion (server-side resume +
reconcile landing per I6.1), and the poll→retry cycle of
I6.2(e) must be budget-guarded (declared maximum cycles ≤
remaining budget, after which discovery is by remedy/status
reconcile only)."*

### R4-17. I1.4 lock order vs dedupe precedence; abort-bound sizing duty — holds-with-missing-condition

1. **Lock order vs logical precedence.** The declared order is
   head → dedupe/canonical → entity → causal → presentation →
   fence (:95-98). But I9.2(a) dedupe precedence resolves the
   canonical record *first*, generation check only "when no
   canonical record exists" (:1224-1225) — read as acquisition
   order, acceptance locks canonical then head, while rotation
   locks head then scans canonicals: the classic cycle.
   Deadlock is resolved by abort (safety holds), but a
   conforming implementation cannot follow both texts if
   precedence is read as acquisition order, and head-first
   acquisition for the duplicate fast path serializes reads
   the spec elsewhere treats as freshness reads (D3-G1).
   The reconciliation (acquisition order ≠ logical precedence;
   head lock acquired first held-to-commit whenever the tx
   will write, duplicate read-only path under freshness
   proof) is unstated. This also feeds R4-1/R4-6: rotation
   scan cost is held under the head lock that every
   acceptance must now take first.
2. **Who sizes the budget.** "Endpoints must declare a
   serialization-abort bound…; client attempt budgets… must
   be sized above that bound" (:98-101). The endpoint cannot
   size the client's frozen `max_attempts` (host/coordinator
   policy); the host sizes it, the endpoint declares the
   bound *and the load model* (including rotation-disposition
   windows R4-6 and presentation churn R4-15) under which the
   bound holds. As written the duty is assigned to a party
   that cannot discharge it.
3. **The alternative is undischargable as stated.** "or aborts
   must be answered in a way that does not consume the frozen
   budget endgame" (:101-102): every claim already incremented
   `attempt_count` (delivery/mod.rs:672); claim eligibility
   terminalizes at `>= max_attempts` regardless of the
   outcome recorded (Progress included — the Progress branch
   :1202-1206 does not terminalize, but the *next claim*
   does). The only discharge is retrying the abort *inside
   the single frozen attempt invocation* (transport loop
   returning one outcome), which the clause never names.
   Vague outcome assertion — the recurring failure shape.

**Correction R4-17.** Amend I1.4: *"Lock acquisition order is
independent of logical precedence: a writing acceptance
transaction acquires the head-row predicate first (held to
commit, I9.2(b)) and resolves dedupe precedence under it; a
read-only duplicate/status path that takes no head lock must
carry the D3-G1 freshness proof and write nothing. The abort-
bound declaration (U12) states: bound value, load model
including rotation disposition and purge/downgrade churn,
per-endpoint and per-class applicability, and reclassify
iteration bounds (R4-15). The **host** sizes frozen attempt
budgets above bound + declared normal attempts; the endpoint
declares, the host sizes. The alternative is discharged only
by within-invocation abort retry: the host transport retries
a serialization abort inside the single frozen attempt
without recording an outcome per abort, up to a declared
within-attempt bound, after which the abort is recorded once.
Answering aborts `Progress`/`Retryable` per attempt does not
satisfy the alternative."* (And D3-G1's freshness proof must
be bound to a domain watermark the *issuer* can check against
the primary/head — a replica-issued revision alone does not
prove freshness vs purge/rebirth on the primary.)

### R4-18. Residual frozen misstatements and outcome assertions — holds-with-missing-condition

Inventory of clauses still asserting outcomes without (complete)
predicates, plus two minor frozen imprecisions found in §0:

1. **Q2 frozen compatibility** (:298-300): add "*or OperatorAssertion
   Applied/RT evidence admitted by host policy (I8.5)*" to the
   `CertainApplied` reachability sentence, or scope the
   sentence to server evidence explicitly.
2. **I9.4 attack paragraph** (:1307-1313): qualify "genuine
   `Applied` landing after reclaim" as *on the unfenced paths
   (attempt completion, `record_completion`)*; reconcile-path
   Applied is generation-gated (:977-979) and lands only via
   current-generation re-mint (I8.4(c)).
3. **I1.5 non-conforming disposition** (:115-118): "ART claim
   void" — see R4-4(3); replace with incident predicate.
4. **I10.2 ART liveness consequence** (:1380-1382): "stuck-
   executor accumulation beyond a declared bound voids the
   endpoint's ART claim (clients retain ownership via
   `Progress` instead)" — retroactively inoperable for
   already-landed ART completions; predicate needed:
   bound-exceedance stops *new* ART issuance, existing
   records follow the R4-4 quarantine disposition, rotation
   consequence per R4-5.
5. **I9.2(c) fence parenthetical** (:1254-1256): "is recovered
   before reopening" — replaced by R4-6 predicates.
6. **I1.4 abort alternative** (:101-102): replaced by R4-17.
7. **I10.3(d) §4 satisfaction** (:1487-1489): replaced by R4-9.

**Correction R4-18.** Apply the seven textual amendments above;
no new machinery beyond R4-4/R4-6/R4-9/R4-17 cross-references.

### R4-19. §11/§12 completeness for round-3 items — holds-with-missing-condition

Audit-3's D3-U landed structurally (U13–U16 exist; U1/U4/U6/U9/U12
amended). Content completeness for round-3 bindings:

- **U10** (:1583) carries ART declaration format only; I10.2
  promises the capable-abandon/executor-liveness declaration
  "joins U10/U12" (:1392-1393) — neither row mentions it.
- **U11** (:1584) carries bound value only; the L2 partition
  declaration and R4-14 authentication basis have no home.
- **U12** (:1585) carries freshness stance + lock order +
  abort bound; R4-17's load-model/host-sizing content and
  R4-6's disposition-duration-as-load are absent.
- **No item** carries: trusted-time source independence
  (U6 row says "trusted-time source per endpoint declaration"
  :1579 — the *independence predicate* R4-10 is invariant-level
  and belongs in I8.4, with U6 noting mechanism deferral only);
  blob field completeness for round-3 fields (R4-11);
  future-gen UA exit/budget (R4-16); provenance chain-break
  definition (U4 row mentions provenance admission :1577 but
  not the R4-8 definition/copy predicates); snapshot
  servability vs access loss (R4-9).
- **§12** (:1593-1614) omits acceptance of: resume/apply-time
  revalidation (R4-2), I2.3 transition completeness (R4-3),
  ART quiesce/timeout (R4-5), fence recovery predicates
  (R4-6), weak-class rotation eligibility (R4-7), trusted-time
  independence (R4-10), token placement (R4-12), per-principal
  authentication (R4-14), presentation loop bound (R4-15),
  future-gen UA budget edge (R4-16), lock-order/precedence
  reconciliation and host budget sizing (R4-17). Named items
  (fence discipline, provenance, snapshot inequality,
  presentation ordering, lane) are present.

**Correction R4-19.** Amend U10 (executor-liveness +
capable-abandon declaration), U11 (partition key +
authentication basis + global cap, R4-14), U12 (abort-bound
load model + host sizing duty, R4-17), U13 (quiesce + fence
recovery + ART timeout = abort-rotation, R4-5/R4-6), U4
(chain-break definition + downgrade copy, R4-8), and U6
(independence invariant decided in I8.4 per R4-10; mechanism
deferred); add the §12 acceptance items listed above.

## 4. Final recommendation

**Minimal remaining revision set required; not yet stable for
implementation design.** Round 3 genuinely landed the D3 surface
(§1: no correction wholly missing) and the core criteria —
I6.1 provability, dedupe precedence, downgrade atomicity,
lane truth, no-record-free UA — survive fourth-pass attack.
What remains is one more binding/propagation round, smaller
than rounds 2–3, in dependency order:

1. **Composition contradictions:** R4-5 (ART drain quiesce +
   timeout) + R4-6 (rotation fence recovery) — taken together
   they are one problem (rotation vs ART pending set), as
   audit-3 warned for its predecessor pair.
2. **Exit/budget contradictions:** R4-16 (future-gen UA:
   abandon eligibility, fence/challenge surface, budget-edge
   discovery) + R4-3 (I2.3 transitions, capable-abandon signal).
3. **Proof-basis bindings:** R4-8 (provenance definitions) +
   R4-7 (rotation eligibility consumes class + recorded win)
   + R4-9 (fetch-before-completion, fetch-time servability).
4. **Evidence bindings:** R4-10 (trusted-time independence) +
   R4-11 (blob completeness) + R4-12 (token placement/reissue)
   + R4-13 (atomicity scope).
5. **Domain mechanics:** R4-1 (fence incarnation/rotation
   conditional) + R4-2 (apply-time revalidation) + R4-14/R4-15
   (presentation auth partition, loop bound) + R4-17 (lock
   order vs precedence, host budget sizing) + R4-4 (ART
   declaration binding) + R4-18/R4-19 (residual text, §11/§12).

Each R4 correction is clause-level text stated above; none
reopens frozen M4/M7 semantics — several consist precisely in
retracting round-3 claims that exceed what the frozen code
(§0) can discharge. If these land, a fifth pass should be
confined to verification.
