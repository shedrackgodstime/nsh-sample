# Module 8 Specification — Adversarial Audit 4

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 4,
spec-audit-1 + spec-audit-2 + spec-audit-3 corrections folded in). **Method:**
contract-level only, as in audits 1–3: every audit-3 §4 required correction was quoted in
its round-4 home clause and checked for full-strength landing and cross-clause propagation
(§2); only round-4 additions and their compositions were then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit3:`), the frozen
contracts `docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,spec-audit-2,spec-audit-3}.md`. The
settled core of audits 1–3 (placement election, planner-owned graph, class arithmetic,
session state machine, two-step cancellation core, episode-budget ownership, SafeRetry
reconciliation core) is not re-litigated. Nothing was edited except this file; the
specification was not modified.

**Premise discrepancy (evidence first, because it changes Job 1's labelling).** The
tasking for this pass names audit-3 §4's corrections "R7-1 … R7-9" with glosses
(allocator re-seed, ART flag triggers, single abort gate, skew declarer/stranding, fetch
inequality principal/joint pool/`record_completion`, commit-seq space/RYW/pacing,
successor form/evidence-at-creation/downgrade predicate, noun fix, citations). Those
labels and glosses belong to the **Module 6** audit lineage (`docs/module6-spec-audit-7.md`
§3, R7-1–R7-9). Module 8's audit-3 §4 contains no R7-* corrections: it contains per-question
exact texts for Q1, Q3, Q4, Q5, Q7, Q8, Q9, Q10 (Q2/Q6 hold). The round-4 spec itself
contains exactly two stray R-labels — "(R8-3/I4.3′ amended)" (`spec:340`) and
"Boot order (R7-3)" (`spec:763`) — neither defined anywhere in the Module 8 lineage, and
the Module 6 gloss terms (`allocator`, `abort gate`, `watermark`, `commit-seq`,
`record_completion`, `successor form`, joint pool, RYW) do not occur in the Module 8 spec
at all (whole-file grep: zero hits). §2 therefore does both jobs: §2.1 maps each
tasking R7 label to its nearest actual audit-3 §4 correction (or records "no referent in
Module 8"), and §2.2 verifies the actual audit-3 §4 texts. Two Job-2 items likewise have
no literal Module 8 referent (VM-snapshot fence clock / I9.1 domain restore; watermark
commit-seq) — §3.4 falsifies their literal form (no such clause exists to land) and the
genuine Module 8 analogue (clock-epoch re-anchoring under I5.2′′, restore acts, load
sequence) that round 4 actually added.

**Headline:** round 4 lands audit-3 §4 *almost verbatim everywhere it was required to* —
including the two-write fence that was audit-3's sole `fails` (Q4), the token-bound
attribution sentence, the owner-classed clock election, the store-port episode surface,
and the outgoing-scope bridge. **No question still fails on its core mechanism.** What
remains is the recurring round-3→4 shape in milder form: (a) one required election still
not made — bootstrap wire bytes under I7.1′(a)(i) are still merely "acknowledged"
(`spec:550-551`), where audit-3 §4/Q7 required exactly one disposition; (b) three
ordering compositions the landed sentences create but do not close — `recover()` has no
placed position relative to re-anchoring/step (0)/first `expire_claims` (§3.1), call-site
clock translation does not by itself stop one `promote_retry_due` scan mixing pre- and
post-epoch stored stamps (§3.4), and episode reconciliation's "after the recovery expiry
pass" is not a numbered step in I10.2′ (§3.5); and (c) stale companions survive in clauses
the corrections were supposed to withdraw from — I6.3′'s "I4.3′ pattern" (`spec:527-528`)
and I1.2′'s "late commits rejected per I4.3′" (`spec:78-79`) both contradict the landed
fence text they cite. **Not stable for implementation design; one further text-only round
(§5) closes the set without reopening any settled election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds-with-missing-condition** | Token-bound attribution and frozen-paragraph exceptions landed verbatim; a second claim's intervening load-generation bump after this attempt's swap is not in the enumerated superseding events (§3.2), and I1.2′'s "late commits rejected" companion contradicts the expiry-window rule (§2.3). |
| Q2 Classes/ordering | **holds** | Unchanged from round 3; audit-3 §4 required no Q2 correction and none was needed. |
| Q3 Budgets | **holds-with-missing-condition** | I3.3′ refill citation landed (`spec:269-270`); metering disposition for interim chunks committed in the fence expiry window and then rolled back is unstated (§3.3). |
| Q4 Bulk sessions | **holds-with-missing-condition** | Two-write fence landed at full strength and the audit-3 `fails` mechanism is cured in the asked windows; claimed-but-unrecorded crash adoption, sentinel/bump "and/or", and self-report trust scope remain (§3.3). |
| Q5 Triggers/clock | **holds-with-missing-condition** | Owner-classed epochs, adopted call-site translation, never-early clamp, fresh instance landed; `recover()` placement, suspension fallback, cadence↔lease relation, and virtual-domain continuity for stored stamps are not stated (§3.1, §3.4). |
| Q6 Coalescing | **holds-with-missing-condition** | Identity/waiter table stand; I6.3′ still claims the withdrawn session-store "pattern" fence for query swaps (`spec:527-528`) against I4.3′'s withdrawal (`spec:365-368`). |
| Q7 Critical path | **holds-with-missing-condition** | Deadline start moved to I7.3′ home clause and boot order landed verbatim; wire-bytes election (a)(i) was not made — "acknowledged" survives (§2.2, §3.6). |
| Q8 Cancellation | **holds-with-missing-condition** | Step (0) live/completed fallback and delegated carve-out landed; the explicit "step (0) does not block foreign claims" sentence audit-3 required is absent, which matters now that in-process disposition creates the window routinely (§3.1). |
| Q9 Failure/retry | **holds-with-missing-condition** | Surface election (`LifecycleTx::attempts()` — verified to exist, §3.5), outcome filter, actor, and I9.3′(c) split landed; planner handle-sharing and reconciliation's position in I10.2′ ordering are unstated. |
| Q10 Durability | **holds-with-missing-condition** | Outgoing/clear direction, identity mapping, boot order, durable ledgers landed; advance-time mismatch discovery and `recover()`'s place in boot order are missing (§3.1, §3.7). |

## 2. Job 1 — Verification of audit-3 §4 corrections

### 2.1 Tasking R7-1…R7-9 labels mapped to actual audit-3 §4 corrections

"Full" = audit-3 §4 required text present verbatim or stronger, in its home clause.
"Partial" = present but weaker in the specific way §3 demonstrates.

| Tasking label | Nearest actual audit-3 §4 correction | Landing in round 4 |
|---|---|---|
| R7-1 allocator re-seed / freshness | None in Module 8 (no allocator). Nearest: Q5 clock-epoch re-seed (I5.2′′/I10.2′ step (3)) + Q9 reconciliation freshness | **Partial (analogue).** Epoch id durable, step (3) ordered, clamp stated (`spec:428-452`, `spec:785-787`); epoch-minting-on-restore and mid-reanchor atomicity unstated — §3.4. Literal allocator clause: **no referent**. |
| R7-2 flag triggers | None (no flags). Nearest: Q8 tombstone step (0) trigger + Q5 duty-list triggers | **Partial.** Step (0) fallback landed (`spec:640-656`); the required explicit non-blocking sentence is absent — §3.1. |
| R7-3 single abort gate + durable counter + unavailable lifecycle/enumeration | Q4 single fail-closed fence protocol + Q9 durable counters + Q9 enumeration surface + Q5 unavailable entitlement (settled round 3). Note the spec's own "(R7-3)" tag at `spec:763` denotes the **boot order**, not an abort gate — label collision. | **Full for fence/counters/enumeration** (§2.2/Q4, Q9); boot order landed verbatim under the colliding label. |
| R7-4 skew declarer + stranding | Q5 skew rule (audit-3 §4/Q5: clamp [0, original]) | **Full as a rule, partial in composition.** Clamp landed (`spec:447-452`) and dissolves the declarer question; stranding of stored retry stamps under call-site translation is §3.4. |
| R7-5 fetch inequality principal + joint pool + `record_completion` precondition | None literally. Nearest: Q1 evidence inequality (finisher principal, I1.2′′) + Q3 slot pool (I3.1′) | **Partial (analogue).** Finisher/sample binding landed (`spec:92-126`); second-claim interposition gap §3.2. Literal inequality-principal/`record_completion` clause: **no referent**. |
| R7-6 commit-seq space + closed bump set + RYW derivation + pacing + I2.5 degradation | None literally (no commit-seq, no RYW; Module 8 I2.5′ is effective class). Nearest: I1.2′′ load-sequence space, I1.2′ cadence/pacing | **Partial (analogue).** Load sequence is sampled-at-claim and token-bound (`spec:100-116`); a closed bump set for load sequence and any pacing relation cadence↔lease are unstated — §3.1. Literal clause: **no referent**. |
| R7-7 successor form + evidence-at-creation + downgrade predicate | Nearest: Q1 evidence-at-claim/finish, Q9 new-episode successor works (I9.1′/I9.2′, settled), Q2 demotion predicate (settled) | **Full for evidence-at-creation** (sampled at claim, re-checked at finish, `spec:98-111`); successor/downgrade cores unchanged from rounds 2–3 and hold. |
| R7-8 noun fix | Audit-3 §2.3/§5 housekeeping (bare "generation", "owner generation" conflation, U5 noun) | **Partial.** Most bare-generation instances cured (§2.3); `namespace + generation` (`spec:812`) and U5 "no-evict-displayed" (`spec:836`) remain. |
| R7-9 citations | Audit-3 §5 housekeeping (clock citations, §11 primes, bare `I10′`) | **Partial.** §11 primes and bare `I10′` cured; two I5.2′ pre-epoch citations remain (`spec:420`, `spec:713`), plus undefined stray labels R8-3/R7-3 (§2.3). |

### 2.2 Per-correction landing (quoted from round-4 spec)

**Q1 — I1.2′′ attribution sentence: Full.**
Landed `spec:107-116`: "the sampled load sequence must be the sequence **of the swap
activated under this attempt's load-generation token — the token still current at that
swap, with no intervening reset, epoch swap, or scope transition superseding it**. Mere
issuance of a token for this attempt, or a latest-sequence comparison, does not satisfy
this predicate. Where the elected load path does not return a token to the finisher …
the finisher sampling surface must return the token-bound activation record". Verbatim
against audit-3 §4/Q1, including the `refresh()`-discards-token case. (Falsified only in
composition: §3.2.)

**Q1 — Frozen compatibility exceptions: Full.**
Landed `spec:153-156`: "**Exceptions admitted as new work**: the I1.2′′ finisher sampling
surface (M1-additive), I7.1′ election (a)(ii) if elected (M5 change), and I5.1′ election
(a) if elected (new M6 view). No other frozen surface is claimed." Plus the three-surface
list at `spec:161-164`. Stronger than audit-3 §4/Q1 required.

**Q1/Q5 — I5.4′ formula narrowing: Full.**
Landed `spec:462-466`: "Eligibility = trigger-fired (planner) ∧ gates-fresh (planner) ∧
budget-admitted (planner, I3.4′) ∧ M7 validity/suspension claim gates (which carry **no**
ordering content for dependency-free registrations, I1.3′)". Verbatim.

**Q3 — I3.3′ refill citation: Full.**
Landed `spec:269-270`: "Token refill uses the I5.2′ clock discipline **as amended for
restart epochs (I5.2′′)**". Verbatim against audit-3 §4/Q3.

**Q4 — I4.3′ two-write fence protocol: Full textually.**
Landed `spec:340-368` against audit-3 §4/Q4: "(1) **before** reclaim/claim, the planner
invalidates the session record … (recorded attempt generation set to a sentinel no live
attempt can report, and/or session generation bumped); a commit in this state is rejected.
(2) **After** `claim_attempt` returns (only then is the new ownership generation known)
and **before** the arm is handed to its executor, the planner records the new attempt
ownership generation … rejected (fail-closed on disagreement between stores); a report is
evidence of the handed generation, not a credential — the recorded generation is the
authority. (3) **Expiry window:** planner-loop invalidation at the next turn does **not**
reject commits between lease expiry and that turn; chunks committed in that window are
interim chunks, disposed (progress rolled back, bytes orphaned for re-purge) on detection
… the spec claims rejection only outside the window." Blob/record domains: landed as
"distinct domains named here, with the orphan-scan/re-purge duty over the blob domain …
assigned to the planner loop at declared cadence" (`spec:360-364`) — actor and cadence
now stated, but the domains themselves are still not named (audit-3's `[domains]`
placeholder replaced by the assertion that they are named `here`). Query-load withdrawal
landed in I4.3′ (`spec:365-368`: "no session-store commit check is claimed for query
swaps") but not propagated to I6.3′ (§2.3). Recorded generations made durable
(`spec:756-757`, I10.1′). Falsified only in composition: §3.3.

**Q5 — I5.2′′ owner-classed clock: Full textually.**
Landed `spec:431-452` verbatim against audit-3 §4/Q5: "(a) **Planner-owned stamps**
(trigger TTLs, refill timestamps): election (i) wall-pair re-anchoring or (ii) restart per
class, recorded atomically with the stamp in the plan store. (b) **M7-owned stamps**
(`retry_not_before_ms`, `claim_expires_at_ms`): elect exactly one mechanism here —
**call-site translation** (adopted): all planner-supplied `now_ms` arguments (claim lease,
`finish_attempt_at`, `promote_retry_due`, `expire_claims`) are expressed in one virtual
clock domain re-anchored at engagement from the wall pairs of (a), and stamps are never
mixed across domains in one M7 call." Leases: "post-restart leases are void only via
`recover()` under a **fresh coordinator claim_instance per process epoch** (instance-id
reuse across epochs is forbidden); `expire_claims` must not be called on pre-recovery live
attempts" (`spec:443-447`). Skew: "re-anchored remaining duration is clamped to [0, original
remaining duration] — never-early, never-frozen" (`spec:447-452`). (Falsified in
composition: §3.1 ordering, §3.4 stamp mixing/continuity.)

**Q5 — I5.4′ duty list: Full textually.**
Landed `spec:469-486`: "The planner loop duties are exhaustively: `promote_retry_due`,
`expire_claims` (I1.2′; observation by polling the planner's known work/attempt ids, the
observation surface named here), finish observation (slot release and episode recording,
I3.1′/I9.1′), `Waiting(UncertainOutcome)` disposition (I1.2′(iii)), including consumption
recording for `recover()`-interrupted attempts (actor: decisions returned by `recover()`),
tombstone reconciliation after any `recover()` (I8.2′ step (0)), deadline timers (I7.3′),
entitlement-session revalidation (I4.2′), blob orphan scan (I4.3′), and foreign-claim
detection (I1.1′; detection by work-record ownership/state polling, executor attribution
via the named attempt-enumeration surface of I9.1′ or report-only). Clock-epoch
re-anchoring is an engagement duty ordered before step (0)'s claims and before any
`promote_retry_due`/`expire_claims` (I10.2′ step (3))." Every audit-3 §4/Q5 duty present,
including the three audit-3 §2.2 found missing in round 3. (Falsified only on ordering
*within* the list: §3.1.)

**Q7 — Deadline start (home clause + deletion): Full.**
The self-contradictory parenthetical is gone; `Blocked` now reads "`Blocked` →
no-baseline (deadline start per I7.3′)" (`spec:555-556`) and `Failed`→`Blocked` inherits
it. Home clause landed `spec:588-601`: "Critical deadlines are planner timers on the
I5.2′′ clock. **Start rule (uniform, all `BootstrapOutcome`s including `Blocked`/`Failed`):
deadlines start at `bootstrap()` entry**, so a hung `fetch_remote` is inside the budget …
Expiry during bootstrap changes presentation only and must not cancel bootstrap's own load
epochs (which are not planner arms); it must not call M3 `reconcile_*`, must not claim or
finish M7 work, and must trigger the Q8′ cancellation path for the hung arm (whose slot
release follows I3.1′, not the deadline)." Verbatim against audit-3 §4/Q7, including the
two sentences round 3 lacked.

**Q7 — Boot order: Full.**
Landed `spec:763-767`: "**Boot order (R7-3):** advance validity (I10.3′) → `begin_scope` →
planner engagement and critical-set registration/reload from durable plan state →
`bootstrap()` → planner loop (step (0) first). The before-evaluate/claim duty is in
addition to, not instead of, registration-before-bootstrap". Verbatim against audit-3
§4/Q7 (the `(R7-3)` tag is undefined in this lineage — §2.3). Note `recover()` still has
no place in this sequence (§3.1).

**Q7 — Wire-bytes disposition: Partial (election not made).**
Audit-3 §4/Q7 required exactly one of: omission at request construction (whole-snapshot
behind the closure forbidden under (a)(i)), **or** bootstrap wire cost declared
local-baseline mechanics outside Q3/G with a host-declared bound. Landed `spec:545-552`
retains round 3's text: "(i) the host `fetch_remote` closure omits planner-registered
sections before returning the snapshot … "excluded" means excluded from apply (wire bytes
already spent are acknowledged), and no spine change is claimed". "Acknowledged" elects
neither reading — audit-3 §4/Q7 expressly stated "'Acknowledged' without this election
is not conformance", and the sentence is still the whole disposition. §3.6.

**Q8 — I8.2′ step (0) fallback + delegated carve-out: Full except one sentence.**
Landed `spec:644-654`: "if the work is live-claimed in the window (by any claimer),
`cancel_work` will refuse it; the planner then re-applies steps (1)–(3) (tombstone already
durable → request arm cancellation → executor finishes `Abandoned` → planner loop
`cancel_work`), and records the foreign claim as an I1.1′ violation (I5.4′). If the work
already completed in the window, cancellation is impossible; the planner records the
violation and disposes the data consequence per I6.3′/I10.3′. Delegated tombstoned works
are carved out: step (0) applies the planner-terminal-only rule of this clause, never
`cancel_work` on an in-flight delegated work." Frozen anchor confirmed: `cancel_work`
refuses live attempts (`lifecycle/mod.rs:2764-2770`) and returns terminal records
unchanged (`:2749-2757`). Missing vs audit-3 §4/Q8: the sentence "Step (0) does not block
foreign claims — `recover()` commits resurrection inside M7 before any planner check can
run; prevention rests solely on the I1.1′ precondition, and the window's damage is bounded
only by the detection duties of I5.4′." The fallback implies it; the spec should state it,
because §3.1 shows the in-process disposition duty now creates this window routinely.
Partial.

**Q9 — I9.1′ reconciliation surface + filter: Full textually.**
Landed `spec:694-709`: surfaces elected — "from exactly one named surface elected here:
the planner's direct read of the M7 store port (`LifecycleTx::attempts()`)" — works ledger
named, filter landed ("includes only outcomes `Failed` and `Interrupted` … `Abandoned`
(cancellation) and `Succeeded` never count"), fence-rejected limb landed ("count only when
planner-observed expiry/recovery records them (I9.3′(c) actor: planner loop, per
I1.2′/I5.4′), and reconciliation runs after the recovery expiry pass"). Signature verified
against frozen code in §3.5. (Falsified only on handle-sharing/ordering: §3.5.)

**Q9 — I9.3′(c) split: Full.**
Landed `spec:728-736`: "finish-time fence rejections (`StaleValidity`, `StaleData`,
`StaleExecutor`) **and planner-observed lease expiries** after execution began — consume
one episode attempt *and* the bytes already reported (I3.3′), terminalizing per episode
policy (actor: planner loop per I9.1′); finish-time fence rejections record no M7 outcome,
while planner-observed lease expiries record `Interrupted` — the two limbs are distinguished
in history counting per I9.1′". The false round-3 "never recorded" sentence is gone for
both limbs (`Interrupted` at `lifecycle/mod.rs:1488`).

**Q10 — I10.3′ direction/mapping: Full textually.**
Landed `spec:792-809`: switch advances "**outgoing** scope's M7 validity generation (the
namespace of the handle held before the call) **before calling** `begin_scope`"; clear
advances "**every namespace with planner-registered fetch works** before calling
`clear_scope`"; adoption excluded; incoming register only after `begin_scope` returns;
"**Mapping source of truth (elected):** static host configuration — the identity mapping
(`validity_scope` string == M5 namespace), identical at registration and at advance,
planner-validated at registration." Both of audit-3 §4/Q10's bracketed electives are taken
(static config + identity), which is stronger than required. (Falsified only on
advance-time discovery: §3.7.)

**Q10 — I10.1′ durable additions: Full, with a duplication defect.**
Landed `spec:752-757`: "cancellation tombstones (I8.2′), waiter sets for classes elected
durable (I6.2′ table), episode keys/pointers (I9.1′), the clock-epoch identifier (I5.2′′),
claim-time sequence samples (I1.2′′), works-per-episode and attempt-id ledgers (I9.1′),
recorded attempt ownership generations (I4.3′), and wall pairs for planner-owned stamps
(I5.2′′)". Then `spec:757-761` repeats five of the same items verbatim ("Durable contents
additionally include: cancellation tombstones … claim-time sequence samples") — a
round-4 copy-paste companion, harmless semantically, listed in §2.3.

**Summary of Job 1 (landing):** 1 correction elected-nowhere (Q7 wire bytes), 1 sentence
missing (Q8 non-blocking), all other audit-3 §4 texts landed verbatim or stronger.
§3 falsifies the round-4 additions behind each remaining partial; §4 gives exact text.

### 2.3 Whole-spec greps — stale companions

**Clean:** bare `I10′` citations — none remain (audit-3's `spec:448` and `spec:564`
instances now read "(I6.2′ table; durable contents I10.1′)" `spec:507` and "(I10.3′)"
`spec:626`). §11 primes: U1–U9 all cite primed numbers correctly except U5's seed noun
(below). "Demotion never" survives only as its deletion notice (`spec:229-230`); "M7
attempt budget" only as I9.1′'s prohibition (`spec:710-712`); "waiter claim" only as the
negating definition (`spec:505`). I2.1 (`spec:177`) and I4.5 (`spec:378`) are unprimed but
are live original numbers, not dead citations. Clock citations cured at I1.2′ (`spec:70`,
now I5.2′′), I3.3′ (`spec:269`), I7.3′ (`spec:589`). Audit-3's specific bare-generation
instances cured: stale *session* generation (`spec:256`), old *session* generation
(`spec:329`), same *M5 durable* generation (`spec:800`), and the "owner generation"
conflation renamed to owner epoch (`spec:819-821`).

**Stale / contradicting:**

1. **I6.3′ "pattern" sentence contradicts I4.3′'s withdrawal.** `spec:527-528`: "the stale
   arm's executor must not commit after its ownership generation is fenced (session/query
   commit checks the session generation, I4.3′ pattern)". I4.3′ now expressly withdraws
   any session-store commit check for query swaps (`spec:365-368`). The ancestor audit-3
   §4/Q4 correction required the withdrawal in *both* places; it landed in one.
2. **I1.2′ "late commits rejected per I4.3′" contradicts the expiry window.** `spec:77-79`:
   hung-executor arms "fenced by ownership-generation bump on expiry and its late commits
   rejected per I4.3′". I4.3′ step (3) now states the opposite for the window between
   lease expiry and the next planner turn: commits there are interim chunks, disposed on
   detection, "the spec claims rejection only outside the window" (`spec:352-358`).
3. **Wire-bytes "acknowledged"** (`spec:550-551`) — see §2.2/Q7. The only audit-3 §4
   election still unmade.
4. **Two pre-epoch clock citations remain.** `spec:420` (metering/storage gates "(I5.2′)")
   and `spec:713` ("`finish_attempt_at` with the planner clock (I5.2′)"). I9.1′'s home
   clause is the one citation audit-3 §2.2 listed that round 4 did not amend (I1.2′,
   I3.3′, I7.3′ were).
5. **Undefined stray labels.** "(R8-3/I4.3′ amended)" (`spec:340`) and "Boot order (R7-3)"
   (`spec:763`) cite correction numbers that exist nowhere in the Module 8 lineage
   (they are Module 6 audit labels). In a document whose failure mode is silent conflation
   by citation, undefined labels are defects, not decoration.
6. **U5 seed noun has no referent.** `spec:836`: "framework fixes the delete-time veto and
   no-evict-displayed rule". I4.4′ (`spec:370-377`) contains no no-evict-displayed rule —
   the round-1 remnant audit-3 §2.3 flagged survives round 4.
7. **Terminology clause still overstated.** `spec:13-14` forbids bare
   "generation"/"claim"/"session" ("qualified everywhere"). Remaining bare/shorthand
   instances: "namespace + generation + owner_epoch" (`spec:812`, M5-implied only),
   "a new handle/generation" (`spec:461`), and shorthand "recorded/handed generation"
   (`spec:348-352`, contextually attempt ownership). Much improved; the absolute claim
   is still false as a conformance statement.
8. **Duplicated durable-contents sentence** in I10.1′ (`spec:757-761` repeats
   `spec:752-757` items). Housekeeping only.

## 3. Job 2 — Falsifying the round-4 additions

Only compositions created or exposed by round-4 text are attacked here; rounds 1–3 settled
cores are cited only where a round-4 addition leans on them.

### 3.1 Planner-loop expiry duty: `recover()` placement, session fallback, cadence↔lease

Round-4 additions: I5.4′ exhaustive duty list + re-anchoring ordering sentence
(`spec:469-486`), I10.2′ step (3) (settled text, now composed), boot order
(`spec:763-767`), I1.2′(iii) in-process disposition (`spec:73-76`, round-3 text now
composed with the duty list).

- **`recover()` has no placed position, and three clauses presuppose different ones.**
  I5.2′′: leases void "only via `recover()`", "`expire_claims` must not be called on
  pre-recovery live attempts" (`spec:443-447`). I10.2′ step (0): tombstone reconciliation
  "after any `recover()`" (`spec:776-777`, I8.2′). I5.4′: re-anchoring "ordered before
  step (0)'s claims and before any `promote_retry_due`/`expire_claims`"
  (`spec:482-484`). Boot order: "… → `bootstrap()` → planner loop (step (0) first)"
  (`spec:763-766`) — `recover()` appears nowhere in the sequence. Frozen facts:
  `recover()` takes no clock argument (`lifecycle/mod.rs:2784`) and orphans foreign live
  attempts regardless of lease (`:3150-3161`, ownership bump `:3163`) while never
  orphaning own-instance attempts (`:2816-2824`, `:3142-3148`); `expire_claims` compares
  `claim_expires_at_ms <= now_ms` (`:1485`) in caller-supplied domain. Compose the landed
  sentences literally: first planner-loop turn runs the I5.4′ duties in listed order —
  `expire_claims` is second, `Waiting(UncertainOutcome)` disposition (the only listed
  duty that can call `recover()`) is fourth. On a restart boot where the host has not
  called `recover()` before the loop starts (nothing in boot order tells it to), that
  first `expire_claims(new_virtual_now)` runs on pre-recovery live attempts — exactly
  what I5.2′′ forbids — comparing new-domain `now` against old-domain lease stamps (§3.4).
  Conversely if the host calls `recover()` before engagement (the only other reading),
  SafeRetry resurrection to `Eligible` (`:3278-3282`) commits before step (0) can run.
  The landed ordering sentence governs re-anchoring vs claims/promote/expire but is
  silent on re-anchoring vs `recover()` and on `recover()` vs step (0) *claims* (it says
  "before step (0)'s claims", step (0) itself being a cancellation pass). Missing:
  one normative sequence recover → step (0) tombstones → re-anchoring → first
  promote/expire, with "`recover()` runs after verbatim re-registration and before any
  `expire_claims` call" stated in I10.1′'s boot order (definitions must exist first —
  `recover()` dispositions by definition policy, `:3166-3191`).
- **In-process SafeRetry disposition creates the foreign-claim window every turn, and
  step (0) is not stated to follow it in the same turn.** I1.2′(iii) elects in-process
  disposition without restart; I5.4′ makes it a loop duty and adds "tombstone
  reconciliation after any `recover()`" to the same list — but the list's order is not
  stated normative, and I8.2′ step (0) is framed as a *recovery* step ("before the planner
  loop resumes", `spec:642-644`). Interleaving: turn *t* disposition calls `recover()`;
  a tombstoned work resurrects to `Eligible` inside M7's transaction (`:3278-3282`);
  before turn *t*'s reconciliation runs, a foreign claimer claims it — `claim_attempt`
  accepts `Eligible` with no prior `evaluate` (`:1148-1154`). The landed I8.2′ fallback
  bounds the damage after the fact (re-apply steps (1)–(3), record violation), which is
  why Q8 holds-with-missing-condition rather than fails; but the missing non-blocking
  sentence (§2.2/Q8) is precisely what tells an implementer the planner's own claims are
  the only ones step (0) gates. Prevention rests solely on I1.1′; the spec must say so in
  I8.2′, not leave it implied by a fallback.
- **Suspension fallback still unstated.** `recover()` returns `InvalidTransition` while
  Suspended/Terminated (`:2785-2790`); `expire_claims` has no runtime check (`:1479`).
  During suspension the disposition duty cannot run via `recover()`, expiry recording
  proceeds, and `Waiting(UncertainOutcome)` works accumulate with no stated disposition
  (defer-to-resume vs planner-terminalize per episode policy is left to an election
  I1.2′(iii) does not make for the suspended case). Audit-3 §3.1 flagged this; round 4
  added the duty-list sentence ("including consumption recording for `recover()`-
  interrupted attempts") without the suspension limb. Missing condition, §4/Q5.
- **Cadence↔lease relation still absent.** "Declared maximum interval" (`spec:70-71`)
  has no stated relation to the minimum arm lease it supervises, so the recording lag
  (slot release + consumption under I3.1′/I9.1′) and the §3.3 expiry window are bounded
  by an undeclared quantity. One sentence fixes it (§4/Q5).

### 3.2 Token-bound attribution: the second claim interposing after this attempt's swap

Round-4 addition: the token-bound sentence in I1.2′′ (`spec:107-116`, landed verbatim,
§2.2/Q1). Frozen anchors: `begin_refresh` bumps the load generation and returns the token
(`query/mod.rs:766-770`); `activate_pending_scoped` drops a pending whose token is no
longer current (`:670-672`); `swap_in` increments the sequence only on an actual state
change (`:685-690`).

The landed predicate binds the sampled sequence to "the swap activated under this
attempt's load-generation token — the token still current **at that swap**, with no
intervening reset, epoch swap, or scope transition superseding it". Two interpositions
by a second claim for the same query (a different identity/freshness class mapping to
the same query, a foreign claim, or a listener reload — same-work second claims are
already excluded by the live-attempt conflict at `lifecycle/mod.rs:1195-1201`):

- **Interposition before this attempt's swap:** second claim's `begin_refresh` bumps the
  generation; this attempt's pending is dropped at activation (`:671-672`); the boundary
  sequence is the second claim's swap. Predicate correctly fails — the sampled sequence
  is not the sequence of a swap under this token. This direction holds.
- **Interposition after this attempt's swap, before finish:** this attempt's load swaps
  under its token T at seq S1 (token current *at that swap* ✓). Second claim then bumps
  the generation, loads, and swaps at seq S2. The finisher's atomic observation
  (`spec:95-99`) now samples the *current* snapshot at S2 — Ready, stamp G — and holds
  T's activation record. Every landed conjunct is satisfiable: seq ≥ claim seq ✓; sampled
  sequence is arguably "the sequence of the swap activated under T" only if the finisher
  compares against T's record seq S1 — but the predicate as written never requires the
  sampled (current) sequence to *equal* the token-bound sequence, and "token still
  current at that swap" is a past-tense condition T satisfies. The enumerated intervening
  events ("reset, epoch swap, or scope transition") do not include a second attempt's
  load-generation bump — the commonest supersession on a query. Data finishing the arm
  is then the second claim's publication, attributed to this attempt: exactly the
  audit-2 §4.2(iii) interleaving, one step later than the landed sentence guards.
  Missing: token-current-at-finish (not only at swap) and equality of sampled sequence
  with the token-bound activation record's sequence, with intervening load-generation
  bump by any other activation named as superseding. §4/Q1 gives exact text.

### 3.3 Cross-store two-write fence: windows the landed protocol does and does not close

Round-4 addition: I4.3′ protocol steps (1)–(3) (`spec:340-360`, landed §2.2/Q4). Frozen
anchors: claim increments ownership generation and returns it in the `AttemptRecord`
(`lifecycle/mod.rs:1241-1251`); chunk commits are planner/session-store transactions the
executor reports into (I3.3′ tuple, `spec:253-256`).

- **Sentinel-before-claim window: safety holds, liveness disposition unstated.**
  Step (1) invalidates before reclaim/claim; if the claim then fails (`ClaimConflict`
  from a zombie live attempt `:1195-1201`, `ScopeClosing`, `StaleValidity`, suspension)
  or the planner crashes between step (1) commit and `claim_attempt`, the session record
  sits at sentinel/bumped session generation. Any commit reporting the old generation is
  rejected fail-closed ✓ — including by the legitimate previous arm if the planner
  invalidated prematurely, which is the safe direction. But no clause states the
  recovery disposition: re-running step (1) is idempotent, yet I10.2′ step (1) speaks
  only of re-driving `Complete` sessions to evidence-finish (`spec:777-782`); a session
  left sentinel-invalidated by a crashed claim is indistinguishable in I10.2′ from one
  awaiting its first arm. The next successful claim's step (2) repairs it — provided the
  work can be claimed at all (a zombie live attempt must first expire/recover, §3.1).
  Holds for safety; missing recovery sentence, §4/Q4.
- **Claim→record crash window (the symmetric gap).** `claim_attempt` commits in M7
  (new generation N+1, live attempt) and returns; step (2) has not yet recorded N+1 in
  the session store when the planner crashes. Restart state: session record at sentinel,
  M7 work `InProgress` with a live attempt whose executor was never handed off (step (2)
  precedes handoff, so by construction no legitimate executor holds N+1) — yet the live
  attempt blocks re-claim (`ClaimConflict`, `:1195-1201`) until lease expiry +
  planner-loop recording (§3.1), consuming episode budget under I9.3′(c) for an arm that
  never ran. The performable disposition — adopt N+1 from the M7 `AttemptRecord`
  (planner-readable via `attempt(id)`, `:911-920`, or the I9.1′ store-port surface) and
  record it before handoff, or finish-cancel the unhanded attempt — is nowhere stated.
  Missing condition, §4/Q4.
- **Record-before-handoff vs executor already dispatched outside the planner.** Step (2)
  orders record-before-handoff, and a speculatively pre-dispatched executor (host starts
  the fetch before the planner claims — an I1.1′ violation, or a host that hands off on
  claim return before its own step-(2) commit completes) commits with a generation that
  mismatches the recorded one and is rejected fail-closed ✓. Safety holds in both
  readings. What is unstated: that such commits are *rejected and the arm re-driven after
  step (2)*, not retried into acceptance — and that "handoff" means the planner's dispatch
  to the named executor, so an executor running before handoff is by definition outside
  the fence's protection. One clarifying sentence (§4/Q4); without it "before the arm is
  handed to its executor" reads as if handoff timing were the executor's choice.
- **Sentinel + "and/or" + self-report trust.** "(recorded attempt generation set to a
  sentinel no live attempt can report, **and/or** session generation bumped)" elects
  neither disjunct; the two readings differ in what the new arm's executor must report
  (session generation bumped vs not) at handoff. And the landed "report is evidence … not
  a credential" (`spec:350-352`) sits beside a check that still compares the
  executor-supplied reported generation against the record (`spec:348-349`): a buggy
  executor that reads the recorded generation (status poll) and reports it passes
  regardless of the generation it was handed. Round 4 states host honesty for *metering*
  (I3.3′, `spec:263-265`) but never scopes the fence to correct-but-stale executors.
  Either scope it ("the fence assumes a correct-but-stale executor; it is not a Byzantine
  credential") or state the recorded generation is reported *by the planner's commit
  path*, not the executor. §4/Q4.
- **Metering of disposed interim chunks (Q3 composition).** Chunks committed in the
  expiry window are "durable-and-counted" at commit (charged exactly once, I3.3′) and
  later disposed with "progress rolled back" (`spec:355-356`). Whether the byte bucket is
  debited back, or the charge stands conservatively despite rollback, is unstated —
  I3.3′'s exactly-once rule has no rollback limb. §4/Q3.

### 3.4 Fence clock across recovery (VM snapshot) and the watermark/commit-seq analogue

**Literal items: no referent.** The Module 8 spec contains no fence clock, no I9.1 domain
restore, no watermark, no commit-seq space (grep: zero hits for all). There is nothing
here to have landed in round 4, and §2.1 records the R7 glosses accordingly. The genuine
round-4 additions in this territory are I5.2′′'s epoch discipline (`spec:428-452`) and
step (3) re-anchoring (`spec:785-787`). Falsified as analogues:

- **Snapshot restore restores the epoch identifier with the stores.** I5.2′′ makes the
  clock-epoch identifier durable plan state (`spec:429-430`) and re-anchoring run "at
  engagement" (`spec:431-441`). A VM snapshot restore that rolls back process, plan
  store, M7 store, and wall clock together restores the *same* epoch id and the same wall
  pairs; engagement then finds a self-consistent (but discarded-timeline) epoch — the
  "bare stamps must not be compared across epochs" rule (`spec:450-451`) is unenforceable
  because the restored id says same-epoch. If instead stores are external (not rolled
  back) while clock/process roll back, restored wall pairs are in the discarded
  timeline's future/past relative to stored stamps; the clamp saturates (never-early
  holds) but virtual `now` at engagement can sit *below* stored M7 stamps, freezing
  `promote_retry_due`/`expire_claims` comparisons (`t <= now_ms`, `lifecycle/mod.rs:2710`,
  `:1485`) until virtual time catches up. No landed sentence requires (a) minting a fresh
  epoch id at every engagement regardless of the durable id, or (b) a virtual-now floor
  at/above the maximum stored stamp it will be compared against, or (c) declaring VM
  snapshot restore a restore act that restarts per class (election (ii)) when wall pairs
  and stores were not restored atomically together. This is the R7-1/R7-4 shape in
  Module 8 dress: re-seed freshness asserted, minting discipline unnamed.
- **The re-seed act itself is not atomic as a set, and freshness pairs cross it.**
  "(i) … recorded atomically with the stamp in the plan store" (`spec:432-434`) is
  per-stamp atomicity. Re-anchoring rewrites many stamps plus the epoch id; a crash
  mid-reanchor leaves a mixed set under a single epoch identifier (either the old id
  naming new-domain stamps, or the new id naming unwritten old-domain stamps) — the
  crossing-pairs failure. No landed sentence makes the re-anchoring set one plan
  transaction, or states the crash-mid-reanchor disposition (restart per class).
- **Call-site translation does not stop one scan mixing stored stamps.** Adopted
  mechanism: planner-supplied `now_ms` arguments in one virtual domain, "stamps are never
  mixed across domains in one M7 call" (`spec:437-441`). But `promote_retry_due` scans
  *all* works in one transaction comparing stored `retry_not_before_ms <= now_ms`
  (`:2702-2733`, esp. `:2710`): after engagement the store legitimately contains
  pre-restart stamps (written by pre-restart `finish_attempt_at` in the old domain,
  retained across `recover()` for `RetryDelay` waits, `:3193-3200`) alongside post-
  engagement stamps written in the new virtual domain. One call compares both scales
  numerically. This is sound **only if** the virtual domain is numerically continuous
  with the pre-restart scale (engagement sets virtual-now₀ = last pre-restart virtual
  value + clamped downtime, derived from the (a) wall pairs) — a construction the landed
  text never states; "re-anchored at engagement from the wall pairs of (a)" is compatible
  with a fresh wall-epoch numeric domain, under which every pre-restart retry stamp is
  immediately due (early promotion, violating the never-early clamp's intent for M7
  stamps) — or, with a small fresh domain, frozen. `expire_claims` mixing is the lesser
  limb (post-`recover()` pre-restart live attempts are balance-orphaned, §3.1, *if*
  recover runs first). Missing: numeric-continuity construction or an explicit
  partition rule (no promote/expire call until pre-restart M7 stamps are dispositioned
  under election (ii) for that class). §4/Q5.

### 3.5 Episode reconciliation: store-port surface verified; handle-sharing and ordering open

Round-4 addition: the elected surface in I9.1′ (`spec:698-700`).

**Verification (the tasking asks for signature-level proof):** `LifecycleTx::attempts()`
exists exactly as cited — `pub trait LifecycleTx { fn attempts(&self) -> Vec<AttemptRecord>; … }`
at `lifecycle/mod.rs:602-604`, reachable via `LifecycleStore::transact`
(`fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError> where F: FnOnce(&mut Self::Tx) -> …`,
`:635-643`). `AttemptRecord` carries `work_id`, `outcome: Option<AttemptOutcome>` with
`Failed`/`Interrupted`/`Abandoned` variants, `executor_id`, `claim_instance`
(`:315-334`). The coordinator's public surface has only point lookup `attempt(id)`/
`work(id)` (`:905-920`) and no store accessor (field is private, `:649-654`; no `pub fn
store` exists). So the elected reading is performable **iff the host hands the planner the
same `Arc<S: LifecycleStore>` instance the coordinator wraps** — engagement wiring the spec
nowhere states. I9.1′ says "the planner's direct read of the M7 store port" as if the
planner already holds the port; frozen compatibility (`spec:151-156`) lists exceptions for
*new* surfaces and does not mention this consumption of an existing surface bypassing the
coordinator. A read-only `tx.attempts()` inside `transact` is snapshot-consistent and
mutation-free, so the bypass is safe — but it must be *stated* as an engagement input
(same store instance), or an implementer wiring the planner to the coordinator alone
cannot perform the count. §4/Q9.

**Ordering circularity in I10.2′.** I9.1′: "reconciliation runs after the recovery expiry
pass" (`spec:707-708`). I10.2′'s numbered steps are (0) tombstones, (1) sessions,
(2) counters durable, (3) re-anchoring before promote/expire (`spec:776-787`) — episode
reconciliation is not a numbered step, and the expiry pass it must follow is gated by
step (3) and by §3.1's unplaced `recover()`. As composed: recover → re-anchor → expire →
reconcile episodes → step (0) claims is the only consistent order, but step (0) is
numbered *first*. One ordering sentence in I10.2′ fixes it (§4/Q9/Q10). The count itself
holds: history is immutable (`replace_attempt` refuses recorded outcomes, `:616-618`),
filter landed, works ledger durable, fence-rejected limb correctly gated on
planner-observed recording.

### 3.6 Bootstrap filterer: omission representable at return, inexpressible at request; wire election unmade

Round-4 text: I7.1′(a)(i) (`spec:545-552`, landed partial §2.2/Q7).

**Representability — verified.** `RemoteSnapshot { namespace, generation, revision,
sections: Vec<(String, Vec<(String, String)>)> }` (`composition/spine.rs:181-186`) is
host-returned; `bootstrap()` applies *all* returned sections (`:814-816`) after namespace/
generation checks (`:796-803`). A host closure that omits planner sections from the
returned `Vec` is fully representable against frozen code ✓, and registration-before-
`bootstrap()` (landed) plus boot order (landed) give the closure its filter set from
durable plan state. The tasking's "✓" is correct at the return-value level.

**Request-construction omission is not expressible in the frozen signature — and the
landed text does not require it.** `fetch_remote: impl FnOnce() -> Option<RemoteSnapshot>`
(`:763`) takes no request-shape parameter at all. "Omission at request construction" can
only mean a discipline inside the host's own fetch implementation behind that closure —
the frozen spine can neither express nor check it. Audit-3 §4/Q7 offered exactly this
reading as one horn of the election (whole-snapshot behind the closure *forbidden* under
(a)(i)); round 4 landed neither horn. Under the landed text a conforming closure may
fetch the whole snapshot (including bulk sections the planner deferred — the stampede in
wire terms, §audit-3 3.4), drop planner sections, and return: conforms to (a)(i) literally,
spends bytes outside I2.2′ admission / I3.1′ slots / I3.3′ metering, and no clause charges
or bounds them. I1.4′'s "no other module retains a network-fetch decision after migration"
(`spec:145-146`) is then false for the closure. This is the one audit-3 §4 election round 4
simply did not make. §4/Q7 restates it; either horn is a one-sentence fix.

**Election (b) companion (settled core, one new composition).** I7.1′(b)'s finisher is the
host receiving `BootstrapOutcome` completing work "with I1.2′′ evidence (as amended)"
(`spec:560-562`) — inherits §3.2's interposition gap in bootstrap clothing (second epoch
swap at `spine.rs:835-838` interposing between the arm's load and the host finisher's
sample is exactly a reset/epoch-swap supersession, which the landed enumeration *does*
name — this direction holds).

### 3.7 Scope bridge identity mapping: validated at registration, undiscoverable at advance

Round-4 addition: elected static identity mapping + planner validation at registration
(`spec:806-809`, landed §2.2/Q10).

Mismatch discovery timing falsifies "planner-validated at registration" as the only
validation point. Registration validation checks the planner's chosen `validity_scope`
string against the M5 handle namespace at registration time. The *advance* side runs
later, in host code, at switch/clear: `advance_validity_generation(scope)` never fails on
a wrong string — it reads `validity_generation(scope) + 1` and writes it, creating a
generation-1 entry for a scope nobody registered (`lifecycle/mod.rs:924-932`). Divergence
sources the landed text does not exclude: host config copy drift between registration and
advance (app update, second config source), clear-time enumeration missing a namespace
whose works were registered after the host's static list was built (the list is "static
host configuration" (`spec:807`); planner registrations are durable plan state that can
grow at runtime). In every case discovery happens only afterwards — when an outgoing
work's finish hits evidence/handle-currency failure (`spec:812-814` planner-side checks;
M7 validity checks at `lifecycle/mod.rs:1216-1221`, `:1417-1422` pass because the
*registered* scope was never advanced) — i.e. after `begin_scope` has already exposed
the new scope (`spine.rs:441-455`). The bridge's one job (fence outgoing works *before*
exposure) has silently not happened, and the claim/finish checks that catch it are
planner-cooperation checks a foreign claimer does not perform (I1.1′). Missing: an
advance-time derivation rule — the advancing actor derives the exact scope set from
durable plan state (registered `validity_scope`s) at switch/clear time, mismatch is a
typed refusal *before* `begin_scope`/`clear_scope`, and the reader is named. §4/Q10.

### 3.8 New frozen-semantics misstatements in round-4 text

1. **"Fresh coordinator claim_instance per process epoch" mislocates the actor.**
   `spec:444-446` states this as a deployment duty ("instance-id reuse across epochs is
   forbidden"). Frozen code mints `instance_id` inside `LifecycleCoordinator::new` as
   `"{pid}:{seq}:{nanos}"` (`lifecycle/mod.rs:670-679`) — no host-supplied value, no
   setter, and `claim_instance` is a field on *attempts* copied from it (`:1250`), not on
   the coordinator. The invariant is thus automatic in-process (stronger than stated),
   but the spec's framing invites an implementer to build a host duty that cannot exist —
   and misses the real hazard: **VM snapshot restore resets the atomic `seq`, restores
   pid and wall `nanos`, so two timelines can mint identical instance ids** against an
   external M7 store, and `recover()` then treats the other timeline's live attempts as
   its own (`:3142-3148` skip). State the guarantee where frozen code puts it (constructor
   minting per coordinator construction) plus the snapshot-restore exception (§3.4).
2. **I1.2′ "late commits rejected per I4.3′"** (`spec:78-79`) — false for the expiry
   window under the landed fence (§2.3.2). Round-4 misstatement by stale companion.
3. **I6.3′ session-store fence for query swaps** (`spec:527-528`) — claims a check
   I4.3′ withdrew (§2.3.1). Round-4 misstatement by stale companion.
4. **Undefined R-labels** (`spec:340`, `spec:763`) — citations to corrections that do not
   exist in this lineage (§2.3.5). Not frozen-code misstatements, but the same
   silent-conflation shape.
5. Everything else newly asserted about frozen code in round 4 verified accurate:
   `LifecycleTx::attempts()` signature (§3.5), claim return carrying the new ownership
   generation (§3.3), `RemoteSnapshot` shape (§3.6), `cancel_work` live refusal (§2.2/Q8),
   `recover()` suspension refusal and SafeRetry promotion (`:2785-2790`, `:3278-3282`),
   planner-supplied `now_ms` on all four named M7 entries (`claim_attempt`
   `lease_expires_at_ms` `:1134`, `finish_attempt_at` `:1382`, `promote_retry_due` `:2702`,
   `expire_claims` `:1479`).

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds-with-missing-condition

> **I1.2′′ (amended, token currency)** … the sampled load sequence must be the sequence
> of the swap activated under this attempt's load-generation token, **equal to** the
> token-bound activation record's sequence, with that token **still current at the
> finish-time re-check**, and with no intervening event superseding it — intervening
> reset, epoch swap, scope transition, **or load-generation bump / activation by any
> other attempt or reload for the same query**. A token that was current at its own swap
> but has since been superseded does not satisfy this predicate, even if the current
> snapshot is Ready/stamped correctly. Remainder unchanged.

> **I1.2′ (amended, stale companion)** … its arms are fenced by ownership-generation bump
> on expiry; late commits **outside the I4.3′ expiry window** are rejected per I4.3′,
> commits inside the window are interim chunks disposed per I4.3′ step (3).

### Q2 — holds

No correction.

### Q3 — holds-with-missing-condition

> **I3.3′ (amended, rollback metering)** … a chunk charged at its durable-and-counted
> transition **remains charged when later disposed as an expiry-window interim chunk
> (I4.3′ step (3)): progress rolls back, the byte charge does not** — or, if the
> declaration elects debit-back, the rollback transition is named here as the metering
> authority's second charged transition. One reading is stated; silent double-counting
> in either direction is non-conforming.

### Q4 — holds-with-missing-condition

> **I4.3′ (amended, protocol paragraph, additions)** … Step (1) elects **both** writes:
> sentinel **and** session-generation bump (the "and/or" is deleted); the new arm's
> executor reports the bumped session generation handed to it at step (2). **Claimed-
> but-unrecorded recovery:** if the planner crashes between `claim_attempt` commit and
> step (2), recovery either (i) adopts the attempt's ownership generation from the M7
> attempt record (I9.1′ surface or `attempt(id)`), records it per step (2), and only then
> hands off, or (ii) finishes the unhanded attempt `Abandoned` and re-runs step (1);
> no chunk commit is accepted in this state (sentinel fails closed). **Pre-handoff
> dispatch:** an executor that begins before handoff (itself handed nothing) commits
> against the sentinel and is rejected; the arm is re-driven after step (2), never
> retro-accepted. **Trust scope:** the fence assumes a correct-but-stale executor — a
> report is compared against the recorded generation, and an executor that reports a
> generation it was not handed is outside the fence's guarantee, exactly as under-reporting
> is outside metering's (I3.3′). Blob/record domains are named here as [the two concrete
> stores]; the orphan-scan duty sentence is unchanged.

### Q5 — holds-with-missing-condition

> **I5.2′′ (amended, virtual-domain continuity)** … call-site translation (adopted) is
> numerically continuous with the pre-restart domain: at engagement the planner sets the
> virtual clock's initial value from the (a) wall pairs as *last pre-restart virtual
> value plus clamped elapsed downtime*, so stored pre-restart M7 stamps compare correctly
> against post-engagement `now_ms` arguments in `promote_retry_due`/`expire_claims`
> scans, and new stamps are written in the same continuous scale. A fresh numeric domain
> unrelated to the stored scale is non-conforming. **Epoch minting:** engagement always
> mints a new clock-epoch identifier (the durable id is never reused across process or
> VM-snapshot restore); **re-anchoring atomicity:** the re-anchoring of all planner-owned
> stamps plus the new epoch id is one plan-store transaction, and a crash before it
> commits restarts the affected classes under election (ii). **Restore acts:** a VM
> snapshot restore in which stores and clock baseline were not restored atomically
> together is a restore act under this clause — classes whose wall pairs cannot be
> validated against the restored planner-owned stamps restart per class (never-early
> clamp alone does not validate them).

> **I5.4′ (amended, ordering + cadence + suspension)** … (add to the duty list) **Order
> within a turn is normative:** `recover()` (where invoked) → tombstone reconciliation
> (I8.2′ step (0)) → `expire_claims`/`promote_retry_due`; no `expire_claims` call precedes
> the first post-restart `recover()`. The declared maximum `expire_claims` interval is
> declared **relative to the minimum arm lease it supervises** and bounds the recording
> lag for slot release and episode consumption. During runtime suspension `recover()`
> is refused by frozen M7: disposition of `Waiting(UncertainOutcome)` works is deferred
> to resume (episode policy may instead planner-terminalize; one reading is stated per
> registration), while expiry recording continues. Remainder unchanged.

### Q6 — holds-with-missing-condition

> **I6.3′ (amended, stale companion deleted)** … the stale arm's executor must not commit
> after its ownership generation is fenced **(M7 finish fence plus the cancel→await-
> finish→register sequence; no session-store commit check is claimed for query swaps,
> per I4.3′)**.

### Q7 — holds-with-missing-condition

> **I7.1′ (amended, wire-bytes election — make the election audit-3 required)** …
> "excluded" means excluded from apply. Wire bytes behind the closure are disposed
> exactly one way, elected here: either omission occurs at request construction (the
> server request the closure issues excludes planner-registered sections; a
> whole-snapshot fetch behind the closure is forbidden under (a)(i) — noting the frozen
> `fetch_remote` signature carries no request shape, this discipline binds the host's
> fetch implementation behind the closure and is declared in the endpoint declaration),
> or the bootstrap wire cost under (a)(i) is declared local-baseline mechanics outside
> Q3 budgets and the global cap G, with a host-declared bound at engagement.
> "Acknowledged" without this election is not conformance. Remainder unchanged.

### Q8 — holds-with-missing-condition

> **I8.2′ (amended, non-blocking sentence restored)** … Step (0) does not block foreign
> claims — `recover()` commits resurrection inside M7 before any planner check can run,
> in-process disposition (I1.2′(iii)/I5.4′) included; prevention rests solely on the
> I1.1′ precondition, the window's damage is bounded only by the detection duties of
> I5.4′ and the fallback above, and every foreign claim in the window is recorded as an
> I1.1′ violation. Remainder unchanged.

### Q9 — holds-with-missing-condition

> **I9.1′ (amended, handle-sharing + ordering)** … Engagement hands the planner the
> **same `LifecycleStore` instance** the coordinator wraps (host wiring duty, stated
> here); the direct store-port read is read-only inside `transact`. Reconciliation order
> at recovery is normative: `recover()` → clock-epoch re-anchoring (I10.2′ step (3)) →
> recovery expiry pass → episode reconciliation → step (0) claims; I10.2′ steps are
> renumbered or annotated so step (0) is not read as preceding the expiry pass it
> presupposes. Remainder unchanged.

### Q10 — holds-with-missing-condition

> **I10.3′ (amended, advance-time derivation)** … Mapping source of truth (elected):
> static host configuration — identity mapping (`validity_scope` string == M5 namespace),
> identical at registration and at advance, planner-validated at registration. **At
> advance time** the advancing actor derives the scope set from durable plan state (the
> registered `validity_scope`s of live planner fetch works — reader: host reads the plan
> store / planner performs the advance as an engagement duty, one reading named here);
> a registered scope that does not equal its M5 namespace, or a namespace with registered
> works missing from the advance set, is a **typed refusal before `begin_scope`/
> `clear_scope` is called**, never a silent advance of an unregistered string (frozen
> `advance_validity_generation` succeeds on any string). Remainder unchanged.

> **I10.1′ (amended, boot order + housekeeping)** Boot order gains `recover()`: advance
> validity (I10.3′) → `begin_scope` → planner engagement and critical-set
> registration/reload from durable plan state → verbatim definition re-registration →
> `recover()` → clock re-anchoring (step (3)) → `bootstrap()` → planner loop (step (0)
> first). Delete the duplicated durable-contents sentence (`spec:758-761`); delete or
> define the stray "(R7-3)"/"(R8-3)" labels; qualify remaining bare "generation" in
> `spec:812` as M5 durable generation; amend `spec:420` and `spec:713` to I5.2′′; delete
> U5's "no-evict-displayed rule" (`spec:836`) or add the rule to I4.4′.

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision round; minimal
remaining set (6 items, no settled election reopened — item 1 makes the election audit-3
already required):**

1. **Bootstrap wire-bytes election** — request-omission (whole-snapshot-behind-closure
   forbidden) or declared outside-Q3 with host bound; delete bare "acknowledged"
   (I7.1′(a)(i)). (§2.2/Q7, §3.6)
2. **Recovery ordering** — one normative sequence with `recover()` placed: re-register →
   `recover()` → tombstone step (0) → re-anchoring → first promote/expire → episode
   reconciliation; in-process disposition followed by step (0) in the same turn;
   suspension fallback; cadence declared relative to minimum lease (I5.4′/I10.1′/I10.2′).
   (§3.1, §3.5)
3. **Clock continuity and restore minting** — virtual domain numerically continuous with
   stored stamps (or an explicit partition rule), fresh epoch id minted at every
   engagement, re-anchoring set atomic, VM-restore-without-atomic-stores restart rule;
   correct the fresh-instance actor to the frozen constructor + snapshot exception
   (I5.2′′). (§3.4, §3.8.1)
4. **Fence completion** — claimed-but-unrecorded adoption/abandon, sentinel+bump both
   elected (delete "and/or"), pre-handoff dispatch disposition, correct-but-stale trust
   scope, interim-chunk metering rollback reading; delete I6.3′ "pattern" and I1.2′
   "late commits rejected" companions (I4.3′/I6.3′/I1.2′/I3.3′). (§3.3, §2.3)
5. **Evidence interposition** — token current at finish re-check, sampled sequence equal
   to token-bound record's sequence, second-claim bump named as superseding (I1.2′′).
   (§3.2)
6. **Handle-sharing, advance-time derivation, and citation hygiene** — planner handed the
   coordinator's `LifecycleStore` instance (I9.1′); advance set derived from durable plan
   at switch/clear with typed pre-`begin_scope` refusal (I10.3′); I8.2′ non-blocking
   sentence restored; two I5.2′ citations, U5 noun, bare generation (`spec:812`), stray
   R-labels, duplicated I10.1′ sentence (§2.3, §3.5, §3.7).

**What holds and must not be reopened in round 5:** I1.1′ precondition framing, I1.3′
planner-owned graph, the I1.2′′ atomic-sample / sampled-at-claim / re-checked-at-finish
core and frozen-paragraph exceptions; all of Q2; I3.1′–I3.4′ arithmetic and taxonomy as
amended; I4.1′ session machine, same-store revocation fence and purge order, I4.3′
two-write ordering (invalidate-before-claim, record-after-claim-before-handoff,
honest expiry window), I4.4′ veto, per-arm entitlement bound; I5.1′ probe naming + U9
rescope, I5.3′ TTL/latch, I5.2′′ owner classing + adopted call-site translation +
never-early clamp, I5.4′ exhaustive duty list and narrowed formula; I6.1′–I6.2′ identity
and waiter table; I7.1′ filterer elections (mechanism), election-(b) finisher, I7.1′′, I7.2′,
I7.3′ uniform entry start in its home clause, I7.4′, composed boot order; I8.2′
tombstone-before-request ordering, observer duty, step (0) fallback and delegated
carve-out, I8.3′ `fail_refresh_no_retry`; I9.1′ episode keying, store-port surface
election and outcome filter, I9.2′ `can_retry` coupling, I9.3′(c) limb split; I10.1′
durable contents incl. ledgers, I10.2′ SafeRetry session-authoritative core, I10.3′
outgoing/clear direction, adoption exclusion, non-`None` validity mandate, and the
elected identity mapping. Round 4 stated the right protocols in the right homes with the
right actors; round 5 is an ordering-and-composition pass over six items, not a redesign.
