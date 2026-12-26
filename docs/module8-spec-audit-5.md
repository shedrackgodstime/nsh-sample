# Module 8 Specification — Adversarial Audit 5

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 5,
spec-audit-1 + spec-audit-2 + spec-audit-3 + spec-audit-4 corrections folded in, plus the
two new header principles: auth-agnosticism and single fetch-decision authority).
**Method:** contract-level only, as in audits 1–4: every audit-4 §4/§5 required correction
was quoted in its round-5 home clause and checked for full-strength landing and
cross-clause propagation (§2); only round-5 additions and their compositions were then
falsified (§3), against `crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit4:`), the frozen
contracts `docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,spec-audit-2,spec-audit-3,spec-audit-4}.md`.
The settled core of audits 1–4 is not re-litigated. Nothing was edited except this file;
the specification was not modified.

**Premise discrepancies (evidence first, because they change labelling).**
(1) The tasking's "commit-seq distance measure … bound declared in seq terms but wall max
mandatory … either-exceedance with seq frozen during fence" has **no literal referent** in
Module 8: whole-file grep for `commit-seq`, `either-exceedance`, `distance measure` is zero
hits (same finding as audit-4 §3.4). §3.2 falsifies the literal form (nothing exists to
land) and the genuine Module 8 analogues round 5 actually added (load-sequence equality in
I1.2′′, virtual-clock continuity in I5.2′′).
(2) "Session" in the round-5 spec is overwhelmingly the M8 *transfer* session, not an auth
session; the auth-agnostic grep in §3.6 therefore separates transfer-session vocabulary
(legitimate, defined) from the few places where auth-session assumptions actually enter a
predicate (lines 552–553, 402, and the operative M5-handle/entitlement presuppositions).

**Headline:** round 5 lands most audit-4 §4 texts verbatim — token currency at finish,
both-writes fence, claimed-but-unrecorded adoption, continuity/epoch-minting/atomicity,
wire-bytes election, step (0) non-blocking sentence, handle-sharing, boot-order
`recover()`. **No question fails on its core mechanism.** What remains is narrower and is
again the recurring shape — *asserted outcome in place of a normative predicate in the home
clause*: (a) three audit-4 corrections did not land in their home clauses at all (I3.3′
rollback metering, I6.3′ "pattern" deletion, concrete blob/record store names), and the
I10.2′ step renumbering audit-4 required is replaced by I9.1′'s assertion that the steps
"are ordered accordingly" while I10.2′ still numbers tombstones (0) first and omits episode
reconciliation entirely; (b) the landed boot order inserts `bootstrap()` between
`recover()` and step (0), putting an unbounded-duration call inside the foreign-claim
window §3.3; (c) the two new header principles are stated at full strength but their
operative clauses are narrower than the principles — I1.1′ forbids claims, not direct
remote refreshes, for registered keys; periodic-anchor materialization has no planner duty
and no trigger kind; bootstrap elections (a)-residue and (b) retain a network-fetch
decision outside the planner without the header's "re-expressed or declared local-baseline"
disposition; and every activation is still presented to the predicates as an M5 handle
with an entitlement predicate, with no stated presentation rule for handle-less
(device-local/background) activations or entitlement-less scopes.
**Not stable for implementation design; one further text-only round (§5) closes the set
without reopening any settled election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds-with-missing-condition** | Token-at-finish and I1.2′ companion landed verbatim; header single-authority is narrowed operatively by I1.1′ (claims only, §3.7) and bootstrap election (b) retains an undeclared outside-planner decision (§3.7). |
| Q2 Classes/ordering | **holds** | Unchanged from round 4; audit-4 required no Q2 correction and none was needed. Shell/user wording is app-declared vocabulary, not a predicate dependency (§3.6). |
| Q3 Budgets | **holds-with-missing-condition** | I3.3′ clock citation stands; the audit-4 rollback-metering sentence never landed — interim chunks rolled back in progress keep an unstated byte charge (§2.2, §3.1). |
| Q4 Bulk sessions | **holds-with-missing-condition** | Both-writes, claimed-but-unrecorded, pre-handoff, trust scope landed verbatim; sentinel-claim-failure liveness, adoption-vs-`recover()` live condition, delegated-shape exemption, and concrete store names are missing (§3.1). |
| Q5 Triggers/clock | **holds-with-missing-condition** | Continuity, epoch minting, atomic re-anchoring, restore acts, turn order, cadence, suspension all landed verbatim; mixed (i)/(ii) election semantics and the continuity downtime source are undefined, and `OnScopeActivation` latching presupposes an M5 handle for every activation (§3.2, §3.6). |
| Q6 Coalescing | **holds-with-missing-condition** | Identity/waiter table stand; I6.3′ still claims the withdrawn "I4.3′ pattern" session-store fence for query swaps, contradicting I4.3′'s own withdrawal in the same round (§2.2). |
| Q7 Critical path | **holds-with-missing-condition** | Wire-bytes election landed at full strength (request omission); election (b) finisher and (a)'s non-planner residue are outside-planner fetch decisions the header principle does not dispose, and shell-interactive has no stated inapplicable/empty-critical reading (§3.6, §3.7). |
| Q8 Cancellation | **holds-with-missing-condition** | Non-blocking sentence restored verbatim; boot order nevertheless leaves the foreign-claim window open across `bootstrap()`, whose return no clause bounds (§3.3). |
| Q9 Failure/retry | **holds-with-missing-condition** | Handle-sharing landed; ordering is asserted in I9.1′ instead of normatively renumbered/annotated in I10.2′, where step (0) still reads first and episode reconciliation is absent (§3.5). |
| Q10 Durability | **holds-with-missing-condition** | Boot-order `recover()` landed verbatim; advance-time derivation leaves both reader readings to the endpoint declaration with no refusal surface named, and stray R-labels plus residual bare "generation" survive (§2.2, §2.3, §3.4). |

## 2. Job 1 — Verification of audit-4 §4/§5 corrections

"Full" = audit-4 §4 required text present verbatim or stronger, in its home clause.
"Partial" = present but weaker in the specific way shown. "Missing" = absent from the home
clause (presence in a citing clause does not cure the home clause).

### 2.1 Per-correction landing (quoted from round-5 spec)

**Q1 — I1.2′′ token currency at finish: Full.**
Landed `spec:109-116`: "the sampled load sequence must be the sequence **of the swap
activated under this attempt's load-generation token, **equal to** the token-bound
activation record's sequence, with that token **still current at the finish-time
re-check**, and with no intervening event superseding it — intervening reset, epoch swap,
scope transition, **or load-generation bump / activation by any other attempt or reload
for the same query**. A token that was current at its own swap but has since been
superseded does not satisfy this predicate". Verbatim against audit-4 §4/Q1.

**Q1 — I1.2′ stale companion: Full.**
Landed `spec:78-81`: "late commits **outside the I4.3′ expiry window** are rejected per
I4.3′, commits inside the window are interim chunks disposed per I4.3′ step (3)".
Verbatim.

**Q3 — I3.3′ rollback metering: Missing.**
Audit-4 §4/Q3 required one elected reading (charge stands on rollback, or named debit-back
transition). I3.3′ (`spec:260-278`) contains neither: "a chunk is charged exactly once, at
the transition where it becomes durable-and-counted in the session store" (`spec:265-267`)
is the whole rule; grep for `remains charged|rollback|debit` in I3.3′ is zero hits (the only
"rolled back" in the spec is I4.3′ step (3) progress rollback, `spec:364-365`, which never
mentions the byte bucket). An implementer must guess whether disposal refunds the bucket.
This is the one audit-4 §4 mechanism sentence with no round-5 landing at all.

**Q4 — I4.3′ fence additions: Full textually except store names.**
Landed `spec:350-352`: "(recorded attempt generation set to a sentinel no live attempt can
report, **and** session generation bumped — both writes elected; the "and/or" is
deleted)"; `spec:373-380` claimed-but-unrecorded (i)/(ii) verbatim; `spec:380-383`
pre-handoff dispatch verbatim; `spec:383-387` trust scope verbatim. **Blob/record domains:
Partial.** Audit-4 §4/Q4 required the domains "named here as [the two concrete stores]".
Round 5 retains round 4's sentence `spec:369-372`: "Blob storage and session-record
storage are distinct domains named here" — no concrete store is named; the assertion that
they are named replaces the naming. (Audit-4 §2.2 flagged exactly this sentence in round 4;
round 5 did not change it.) Falsified only in composition: §3.1.

**Q5 — I5.2′′ continuity / minting / atomicity / restore acts: Full textually.**
Landed `spec:466-475` continuity verbatim ("*last pre-restart virtual value plus clamped
elapsed downtime* … A fresh numeric domain unrelated to the stored scale is
non-conforming"), `spec:475-477` epoch minting, `spec:478-481` re-anchoring atomicity,
`spec:481-486` restore acts — all verbatim against audit-4 §4/Q5. Fresh-instance actor
(audit-4 §3.8.1) also landed: `spec:487-497` ("the coordinator constructor mints a
per-construction instance id; no host duty exists to discharge", VM pid/seq/nanos exception,
re-seed duty, declared twin-timeline risk). Falsified only in composition: §3.2.

**Q5 — I5.4′ ordering / cadence / suspension: Full.**
Landed `spec:536-539` turn order verbatim, `spec:539-542` cadence-relative-to-minimum-lease,
`spec:542-546` suspension deferral with per-registration reading. Verbatim against audit-4
§4/Q5 (the suspension parenthetical's two readings are audit-4's own required text, elected
per registration; see §3.5 for the ordering composition this creates).

**Q6 — I6.3′ stale companion deletion: Missing in home clause.**
Audit-4 §4/Q6 required I6.3′ to read "(M7 finish fence plus the cancel→await-finish→register
sequence; no session-store commit check is claimed for query swaps, per I4.3′)". Round 5
landed that withdrawal only in I4.3′'s tail (`spec:388-391`: "I6.3′ supersede fencing is
the cancel→await-finish→register sequence plus the M7 finish fence; no session-store commit
check is claimed for query swaps") while I6.3′ itself still reads (`spec:590-591`): "the
stale arm's executor must not commit after its ownership generation is fenced
(session/query commit checks the session generation, I4.3′ pattern)". The home clause
contradicts the citing clause in the same revision. This is audit-4 §2.3 item 1, unhealed.

**Q7 — I7.1′ wire-bytes election: Full.**
Landed `spec:613-620`: "omission occurs at request construction — the server request the
host closure issues excludes planner-registered sections (a whole-snapshot fetch behind
the closure is forbidden under (a)(i); noting the frozen `fetch_remote` signature carries
no request shape, this discipline binds the host's fetch implementation behind the closure
and is declared in the endpoint declaration)". The audit-3 election audit-4 restated is now
made. Falsified only on consolidation residue: §3.7.

**Q8 — I8.2′ non-blocking sentence: Full (plus a duplicated companion).**
Landed `spec:723-730` verbatim against audit-4 §4/Q8 ("Step (0) does not block foreign
claims — `recover()` commits resurrection inside M7 before any planner check can run …
every foreign claim in the window is recorded as an I1.1′ violation"). Immediately after
it, `spec:730-732` repeats the same proposition: "And any foreign claim of a tombstoned
work in the window is an I1.1′ violation to be detected per I5.4′ as amended." Harmless
semantically, but it is a duplicated sentence introduced by the round-5 splice (§2.3).

**Q9 — I9.1′ handle-sharing: Full.**
Landed `spec:776-779`: "Engagement hands the planner the **same `LifecycleStore` instance**
the coordinator wraps (host wiring duty, stated here); the direct store-port read is
read-only inside `transact`". Signature re-verified: `LifecycleTx::attempts()`
(`lifecycle/mod.rs:602-604`) inside `LifecycleStore::transact` (`:635-643`).

**Q9 — I9.1′/I10.2′ ordering: Partial (asserted, not renumbered).**
Landed `spec:785-788`: "**Ordering (normative):** `recover()` → clock-epoch re-anchoring
(I10.2′ step (3)) → recovery expiry pass → episode reconciliation → step (0) claims;
I10.2′ steps are ordered accordingly". But I10.2′ (`spec:852-869`) is unchanged: step (0)
tombstones numbered first (`spec:855-856`), then (1) sessions, (2) counters, (3)
re-anchoring last — and episode reconciliation, the step the ordering exists to place, does
not appear in I10.2′ at all. Audit-4 §4/Q9 required "I10.2′ steps are renumbered or
annotated so step (0) is not read as preceding the expiry pass it presupposes"; round 5
instead asserts in I9.1′ that they are ordered accordingly. Asserted outcome in place of
the home-clause predicate — the recurring shape. §3.5.

**Q10 — I10.3′ advance-time derivation: Partial (reader deferred, surface unnamed).**
Landed `spec:888-898`: "at advance time the advancing actor derives the scope set from
durable plan state (the registered `validity_scope`s of live planner fetch works — reader:
host reads the plan store / planner performs the advance as an engagement duty, one
reading named in the endpoint declaration); a registered scope that does not equal its M5
namespace … is a **typed refusal before `begin_scope`/`clear_scope` is called**, never a
silent advance of an unregistered string (frozen `advance_validity_generation` succeeds on
any string)". Derivation source and refusal timing landed; the reader is *not* elected in
the spec (audit-4 §4/Q10: "one reading named here"; §3.7: "the reader is named") but deferred
to the endpoint declaration, and no refusal surface (which entry point returns the typed
refusal, in what error taxonomy, by which actor) is named. §3.4.

**Q10 — I10.1′ boot order: Full.**
Landed `spec:841-845`: "**Boot order:** advance validity (I10.3′) → `begin_scope` → planner
engagement and critical-set registration/reload from durable plan state → verbatim
definition re-registration → `recover()` → clock re-anchoring (step (3)) → `bootstrap()` →
planner loop (step (0) first)". Verbatim against audit-4 §4/Q10. Falsified only on what
this sequence does to the step-(0) window: §3.3.

**Header principles (round-5 additions, no audit-4 referent): Full as statements.**
Landed `spec:27-50` (auth-agnosticism: "scope activations and downgrades of every kind
(host-declared, M5 handles, device-local scopes, background-sync scopes)"; single
authority: every pre-existing trigger "is either re-expressed as a planner
registration/trigger, or explicitly declared local-baseline mechanics") and restated in
I1.4′ (`spec:146-157`). Whether the operative clauses discharge these statements is §3.6/§3.7.

**Summary of Job 1 (landing):** missing — Q3 rollback sentence, Q6 home-clause deletion,
concrete store names; partial — Q9/I10.2′ renumbering (asserted), Q10 reader election
(deferred); housekeeping mixed (§2.3). Everything else in audit-4 §4 landed verbatim.
Audit-4 §5 mapping: item 1 (wire election) **full**; item 2 (recovery ordering) **partial**
(recover placed, turn order/cadence/suspension landed; I10.2′ renumbering not done, boot
window §3.3); item 3 (clock continuity/restore) **full textually**, falsified in composition
§3.2; item 4 (fence completion) **partial** (protocol sentences full; store names, sentinel
liveness, I6.3′ deletion, rollback metering missing); item 5 (evidence interposition)
**full**; item 6 (handle-sharing/advance/citations) **partial** (handle-sharing full;
advance reader deferred; stray labels survive, §2.3).

### 2.2 Whole-spec greps — stale companions

**Clean:** "only if no disposition" — zero hits. "first terminalization commits" — zero
hits. Bare `I10′` citations — none. §11 dead I-numbers — none: U1 (`spec:921`) cites
I1.1′–I1.3′, U7 (`spec:927`) I1.1′/I1.2′, U9 (`spec:929`) I4.2′/I4.3′/I8.1′/I5.1′, all live
primed numbers (I2.1/I4.5 unprimed are live originals). Pre-epoch clock citations cured:
`spec:443` "(I5.2′′)" and `spec:795` "(I5.2′′)"; the sole remaining I5.2′ citation is the
audit-3 formula "as amended for restart epochs (I5.2′′)" (`spec:277`) plus the I5.2′ home
clause itself (`spec:444`) — not stale. U5 no-evict-displayed noun deleted (`spec:925` now
"framework fixes the delete-time veto rule"; grep zero). Duplicated I10.1′ durable-contents
sentence deleted (single list `spec:829-839`). Boot-order stray "(R7-3)" removed.

**Stale / surviving:**

1. **I6.3′ "pattern" sentence** (`spec:590-591`) — see §2.1/Q6. The round-4→5 iteration of
   audit-4 §2.3.1.
2. **Undefined R-labels multiplied, not deleted.** Audit-4 §4/Q10 required "delete or define
   the stray "(R7-3)"/"(R8-3)" labels". Round 5 deletes "(R7-3)" but retains "(R8-3/I4.3′
   amended)" (`spec:348`) and adds "(R8-4)" (`spec:373`), "(R8-5)" (`spec:466`), "(R8-6)"
   (`spec:888") — none defined anywhere in the Module 8 lineage. In a document whose failure
   mode is silent conflation by citation, undefined labels are defects.
3. **Terminology clause still overstated.** `spec:13-14` forbids bare
   "generation"/"claim"/"session" ("qualified everywhere"). Remaining bare/shorthand
   instances: "the same generation" (`spec:511`, M5-implied), "a new handle/generation"
   (`spec:512`), shorthand "recorded/handed generation" (`spec:358-361`, contextually
   attempt ownership). The one instance audit-4 named was cured ("namespace + M5 durable
   generation", `spec:901`), but the absolute conformance claim remains false.
4. **Duplicated foreign-claim sentence** in I8.2′ (`spec:723-732`, §2.1/Q8) and duplicated
   unavailable-trigger sentence in I5.1′ (`spec:434-437`: "Until one election is built,
   entitlement triggers **and** the I4.2′ session predicate are unavailable. Until one is
   elected, entitlement triggers are **unavailable**") — the latter predates round 5 but
   survives it; neither changes semantics.
5. **Auth-session remnant in a counterexample**: "from last month's session after the user
   changed role" (`spec:552-553`) uses bare "session" for an auth session and "role" for an
   entitlement change — exactly the vocabulary the header principle and terminology clause
   now forbid. Example-only, but it is the sentence a reader remembers.

## 3. Job 2 — Falsifying the round-5 additions

Only compositions created or exposed by round-5 text are attacked here; rounds 1–4 settled
cores are cited only where a round-5 addition leans on them.

### 3.1 Fence two-write protocol: sentinel liveness, adoption composition, delegated shape

Round-5 additions: I4.3′ steps (1)–(3) as amended (`spec:347-391`). Frozen anchors:
`claim_attempt` increments ownership generation and returns it in the `AttemptRecord`
(`lifecycle/mod.rs:1241-1251`); live-attempt conflict (:1195-1201); suspension refusal
(:1155-1160); stale-validity refusal (:1216-1221); point lookup `attempt(id)` (:911-920);
store-port enumeration `attempts()` (:602-604).

- **Sentinel-before-claim window: safety holds, liveness disposition still unstated.**
  Step (1) invalidates before claim. If the claim then fails (`ClaimConflict` from a zombie
  live attempt, `ScopeClosing`, `StaleValidity`, suspension) or the planner crashes between
  step (1) commit and `claim_attempt`, the session record sits at sentinel+bumped session
  generation. The legitimate previous arm's commits are rejected fail-closed ✓ — the safe
  direction, and now correctly so under both writes. But no clause states the liveness
  disposition on claim failure: I10.2′ step (1) (`spec:856-862`) speaks only of re-driving
  `Complete` sessions to evidence-finish; the claimed-but-unrecorded paragraph covers only
  the window *after* claim commit. A sentinel-stranded session whose work terminalizes
  (episode exhaustion, cancellation) has no stated exit — step (2) of a successful claim is
  the only stated repair, and exhaustion per I9.1′ means no successful claim is coming.
  Missing: one sentence (idempotent step-(1) re-run on retry; sentinel session of a
  terminalized episode is disposed per I4.4′ eviction / purge order, progress already
  rolled back). Safety holds; liveness is asserted by omission.
- **Claimed-but-unrecorded adoption (i) vs abandon (ii): unperformable as written after a
  process restart, because boot `recover()` runs first.** The paragraph (`spec:373-380`)
  elects (i) adopt from "the M7 attempt record (I9.1′ surface or `attempt(id)`)", record per
  step (2), then hand off; or (ii) finish `Abandoned` and re-run step (1). Compose with the
  landed boot order (`spec:844`: `recover()` before the planner loop): after a process
  restart the claimed-but-unrecorded attempt belongs to a previous `claim_instance`, so
  `recover()` orphans it (`:2816-2824` own-instance skip does not apply; foreign live
  attempts are dispositioned, SafeRetry resuming to `Eligible` at `:3278-3282`, others to
  `Waiting(UncertainOutcome)` with `Interrupted` recorded). By the time any adoption code
  runs, (i)'s adoptable live generation no longer exists (the work's ownership generation
  was bumped on orphaning) and (ii)'s `finish Abandoned` targets an already-terminated
  attempt. Adoption is performable only for *in-process* planner recovery under the same
  coordinator instance — a scope the paragraph never states ("if the planner crashes" is
  ambiguous between module crash and process crash, and the two have opposite
  dispositions: in-process adopt/no-count vs restart `Interrupted`/counts one episode
  attempt under I9.3′(c)). The paragraph also never states the attempt-id timing its second
  disjunct needs: `attempt(id)` point lookup requires the attempt id durably recorded
  *before* the claim that can crash before step (2); I10.1′ lists attempt-id ledgers
  (`spec:837`) without timing. Enumeration by work_id via `attempts()` needs no pre-record.
- **Surface consistency (i)'s parenthetical vs I9.1′.** I9.1′ elects "exactly one named
  surface" for history counting — the store-port `attempts()` read on the handed
  `LifecycleStore` instance. The adoption paragraph offers "(I9.1′ surface **or**
  `attempt(id)`)" with no election between them. Functionally both read the same store in
  one transaction and agree; normatively the spec reintroduces a disjunction it elsewhere
  forbids for exactly this reason (two surfaces, two snapshot disciplines, no stated
  agreement rule). Minor alone; combined with the timing point above, the performable
  disjunct is only enumeration, so the election should be made there.
- **Pre-handoff dispatch vs the delegated shape: the paragraph breaks the shape it does not
  exempt.** "An executor that begins before handoff (itself handed nothing) commits against
  the sentinel and is rejected; the arm is re-driven after step (2)" (`spec:380-383`) is
  correct for ordinary arms, where the planner claims first. In the delegated shape
  I1.2′(b) (`spec:83-88`), there is no `claim_attempt` and no returned ownership generation:
  `claim_delegated` (`lifecycle/mod.rs:1635` ff.) records durable intent, then invokes the
  executor's own `claim(&record)?` (`DelegatedExecutor::claim`, `:393-418`) *inside* the
  claim call — the session module legitimately starts before any planner "handoff", and
  `recover()` never dispositions delegated work (`:2806-2811`). If step (1)'s sentinel
  invalidation is applied before `claim_delegated`, the legitimately-started delegated
  executor's chunk commits hit the sentinel, and step (2) can never record a generation
  that does not exist — every delegated chunk is rejected and the "re-drive after step (2)"
  never occurs. I4.3′ exempts delegated work nowhere (contrast I8.2′'s explicit delegated
  carve-out, `spec:721-723`, and I4.3′'s own query-load withdrawal, `spec:388-391`). A
  deployment electing (b) for a fetch kind receives contradictory instructions. The
  paragraph is true for the default shape and false for the elected alternative — missing
  condition, §4/Q4.

### 3.2 Fence clock pair basis: mixed (i)/(ii) elections; the commit-seq analogue

Round-5 additions: I5.2′′ continuity/minting/atomicity (`spec:466-486`), composed with the
round-4 owner-classed election (`spec:454-466`).

- **Literal commit-seq item: no referent (see Premise).** There is no seq-termed fence bound,
  no either-exceedance rule, and no seq frozen during a fence in this spec. The nearest
  seq-distance rule is I1.2′′'s evidence predicate (sampled ≥ claim-sample **and** sampled
  equal to the token-bound record's sequence, token current at finish). That analogue
  **holds**: equality plus currency makes seq-unreachability during the fence fail-closed
  (a frozen seq with a superseded token still fails; an advanced seq without this attempt's
  token still fails) — no either-exceedance reading is available, and none is needed.
  Recorded so the item is not silently carried as an open question for a clause that does
  not exist.
- **Mixed elections within one engagement: defined per stamp class, undefined as semantics.**
  Election (a) is "(i) wall-pair re-anchoring or (ii) restart **per class**" (`spec:455-457`)
  over planner-owned stamps "(trigger TTLs, refill timestamps)". Nothing stops one
  engagement electing (i) for trigger TTLs and (ii) for refill timestamps. The composition
  questions the text does not answer: (1) *Restart semantics per stamp type* — for a TTL,
  does (ii) mean expire-now (fail-closed) or a fresh full TTL (extension)? The skew rule
  (`spec:498-501`: re-anchored remaining clamped [0, original]) governs (i) only; (ii)'s
  effect on remaining duration is never stated, and the two readings differ in safety
  (extension can fire a stale trigger the clamp exists to prevent). (2) *Continuity source
  under mixed elections* — continuity sets virtual-now₀ from "the (a) wall pairs as *last
  pre-restart virtual value plus clamped elapsed downtime*" (`spec:468-470`). Wall pairs are
  per-stamp; stamps were written at different pre-restart times, so "elapsed downtime" has
  no stated master pair, and the "last pre-restart virtual value" has no named durable home
  in I10.1′ (wall pairs and epoch id are listed, `spec:836-839`; a last-virtual-value field
  is not). Under a mixed election, classes electing (ii) have pairs that are recorded but
  discarded — which pairs define downtime is unspecified, and overshooting downtime
  promotes M7 retry stamps early in the very `promote_retry_due` scan (`lifecycle/mod.rs:2710`,
  `t <= now_ms`) continuity exists to protect. (3) *Scan mixing*: the feared form does **not**
  occur — M7-owned stamps are class (b) under the single adopted call-site translation, never
  under (a)'s per-class election, so one `promote_retry_due`/`expire_claims` scan never mixes
  (i)- and (ii)-dispositioned *M7* stamps. The mixing risk is confined to planner-owned
  stamps judged planner-side, where (1) applies. Atomicity itself holds: the all-stamps-plus-
  epoch single transaction (`spec:478-481`) makes mixed elections commit or crash together;
  "crash before it commits restarts the affected classes under election (ii)" then means the
  next engagement discards — subject to (1)'s undefined restart semantics. Holds-with-missing-
  condition, §4/Q5.

### 3.3 Boot order `recover()` placement: the foreign-claim window now spans `bootstrap()`

Round-5 additions: boot order with `recover()` (`spec:841-845`), I5.4′ turn order
(`spec:536-539`), I8.2′ non-blocking sentence (`spec:723-730`).

Frozen facts: `recover()` takes no clock and commits SafeRetry resurrection to `Eligible`
inside its transaction (`lifecycle/mod.rs:2784`, `:3278-3282`); `claim_attempt` accepts
`Eligible`/`Registered`/`Waiting` with no prior `evaluate` (`:1148-1154`).

The landed sequences place `recover()` correctly relative to re-registration, re-anchoring,
and first `expire_claims`. The remaining defect is *where step (0) sits relative to
`bootstrap()`*. Boot order: → `recover()` → re-anchoring → `bootstrap()` → planner loop
(step (0) first). I5.4′ turn order says `recover()` → tombstone reconciliation → expire/
promote. Composed literally at boot, tombstone reconciliation is deferred across the whole
of `bootstrap()` — a call whose remote fetch (`fetch_remote`, `spine.rs:763`) has **no
stated return bound**: I7.3′ deadline expiry during bootstrap "changes presentation only
and must not cancel bootstrap's own load epochs" (`spec:662-664`), and nothing cancels a
hung `fetch_remote`. So the window between `recover()` committing a tombstoned work to
`Eligible` and step (0)'s `cancel_work` is bounded only by (i) the I1.1′ deployment
precondition (prevention — no protocol bound at all), (ii) re-anchoring duration
(trivial), and (iii) `bootstrap()` duration (unbounded as specified). I8.2′ now honestly
states (i) plus detection/fallback (`spec:723-730`), but that sentence was written for the
in-process disposition window (next planner turn); the boot composition silently extends
the window by an unbounded call the turn order never mentions. I7.1′′'s "planner claims for
covered keys wait for bootstrap return" (`spec:642-644`) gates *planner* claims only — the
foreign claimer step (0) exists to defeat is precisely the one that does not wait.
Missing: step (0) discharged as a boot step immediately after `recover()` (it needs no
clock and no bootstrap), with the loop's "(step (0) first)" restated as an idempotent
re-check. §4/Q8/Q10.

### 3.4 Advance-time derivation (I10.3′): both readings left open, refusal surface unnamed

Round-5 addition: `spec:888-898` (quoted §2.1/Q10).

- **Reader is not elected.** The text offers "host reads the plan store / planner performs
  the advance as an engagement duty, one reading named in the endpoint declaration". This
  is the asserted-outcome shape in its purest form: the spec claims derivation-at-advance
  (the outcome) while deferring the actor (the predicate) to a deployment declaration.
  The per-deployment-election pattern is legitimate elsewhere in this spec (I7.1′′ wire
  reading, suspension reading) — but those elections are between two *fully wired* readings;
  here neither reading's wiring is stated: host-reads-plan-store needs the plan store handed
  *to the host* (engagement hands the store to the planner, I9.1′ — the reverse direction is
  never stated), and planner-performs needs the planner admitted into the spine transition
  sequence between host intent and `begin_scope`/`clear_scope` (no entry point named).
- **"Live" cannot be derived from the stated source alone.** The derivation source is "the
  registered `validity_scope`s of live planner fetch works" from durable plan state. Liveness
  (non-terminal) is M7 state, not plan state: the planner knows registrations durably but
  terminality only via the M7 store/coordinator read (the very surface I9.1′ hands the
  planner). A host reading only the plan store derives *registered*, not *live* — advancing a
  scope whose works all terminalized is harmless, but *missing* a live one is the failure the
  clause exists to prevent, and plan-only derivation cannot distinguish them. The planner-
  performs reading has both inputs; the host reading as stated does not. The derivation
  sentence thus silently presupposes the planner reading while presenting both.
- **Typed refusal has no surface.** "Typed refusal before `begin_scope`/`clear_scope` is
  called" names timing and effect but no returning entry point or error kind. Frozen
  `begin_scope`/`clear_scope` (`spine.rs:404`, `:460`) return `TransitionError`; a refusal
  raised *before* the call cannot be that return value — it must be returned by the host
  switch-orchestration or planner engagement entry that interposes. At contract level the
  spec elsewhere accepts "typed refusal/violation" without an error type (I3.1′, I7.1′), so
  this alone would be housekeeping; composed with the unelected reader, an implementer
  cannot tell whose API refuses. Holds-with-missing-condition, §4/Q10.

### 3.5 Episode reconciliation ordering: step (0) is both first and last

Round-5 additions: I9.1′ ordering sentence (`spec:785-788`), I5.4′ turn order
(`spec:536-539`), boot order (`spec:841-845`), I10.2′ steps (`spec:855-866`, unchanged).

Three normative sequences now coexist:
- I10.2′ numbers tombstone reconciliation **(0) first**, before sessions (1), counters (2),
  and re-anchoring (3) — listed order reads as execution order, and (0)'s own text says
  "before any claim".
- I5.4′ turn order: `recover()` → tombstone (step (0)) → `expire_claims`/`promote_retry_due`.
- I9.1′: `recover()` → re-anchoring → expiry pass → episode reconciliation → **step (0)
  claims** — with the assertion that I10.2′ steps "are ordered accordingly", which they are
  not (episode reconciliation is absent from I10.2′; re-anchoring is numbered last).

A consistent interleaving exists — recover → re-anchor → tombstone pass → expiry → episode
reconciliation → planner claims — if "step (0) claims" in I9.1′ means *claims gated by step
(0)* (a phrase I5.4′ uses at `spec:533-535`, "before step (0)'s claims") rather than the
step-(0) pass itself, and if the tombstone pass runs before the expiry pass because
`cancel_work` on a SafeRetry-`Eligible` tombstoned work needs no clock. But the spec never
states this split; "step (0) claims" is undefined, I10.2′'s numbering asserts the opposite
reading, and I9.1′'s "ordered accordingly" papers over it. This is audit-4 §3.5's circularity
surviving round 5 in milder form: the mechanism is right, the home-clause numbering is wrong.
§4/Q9/Q10 gives the renumbering.

### 3.6 Auth-agnosticism audit: the header is broader than the predicates

Round-5 additions: header principle (`spec:27-35`), I1.4′ republication (`spec:156-157`).
Grep evidence: `login` occurs only in the header's negation (`spec:28`, `:33`); `auth` only
in header/I1.4′ negations and unrelated "authority" uses. **No trigger, class, or predicate
is named for login/auth** — that part holds cleanly. The breaks are presuppositions, not
vocabulary:

- **Every activation is presented as an M5 handle.** `OnScopeActivation` latching is "defined
  against M5 handle currency (adoption returns the same generation): re-engagement under the
  same handle does not re-fire; a new handle/generation does" (`spec:509-512`); evidence
  requires "scope stamp equal to the current M5 durable generation" (`spec:101-102`); the
  planner "checks M5 handle currency … at registration, claim, each chunk commit, and
  finish" (`spec:901-903`); boot order begins with advance+`begin_scope` (`spec:841-843`).
  A ward that satisfies the header's promise — a device-local scope or background-sync scope
  activated by the host *without* an M5 handle (no spine in that worker) — has no defined
  latch predicate, no stamp source, and no currency check outcome. The spec never states the
  presentation rule that would save it ("every activation reaching the planner is presented
  as an M5 handle via `begin_scope`") nor a mapping for handle-less activations (planner
  scope-identity → stamp source). As written, "usable with no auth concept anywhere" (`spec:32`)
  is true only for deployments that still route every activation through M5 scope establishment
  — a narrower claim than the header makes. (M5 scopes are not auth scopes, so no-auth
  deployments that use M5 still work; the gap is handle-less activations, which the header
  explicitly lists as inputs.)
- **Entitlement predicate blocks entitlement-less sessions.** I4.2′: M6 "supplies only the
  entitlement predicate … **unavailable until the I5.1′ observation surface is elected and
  built, including for session creation**" (`spec:320-324`), revalidated at create/every arm/
  `Verifying`/first use. A bulk payload with no entitlement mapping (local content, unmetered
  device data) cannot create a session until an entitlement surface exists for a concept it
  does not have. No vacuous-true rule for scopes/subsets with no mapping is stated. This is a
  direct counterexample to `spec:32-33` ("usable with no auth concept anywhere in the stack")
  for the bulk shape.
- **Shell-interactive presupposes a shell.** I7.2′ (`spec:648-656`) defines the state as
  reached when Critical fetches are Ready or "its deadline (I7.3′) elapses". For a
  background-sync scope there is no shell to become interactive and (if the critical set is
  planner-declared per app, `spec:602-604`) possibly no critical set — the state is then
  reached vacuously or only by deadline expiry, neither of which the text states. Functionally
  harmless (presentation only, planner fetches proceed regardless), but "Critical (shell
  usability depends on it)" (`spec:187`) as the class definition means a no-shell deployment
  must know it may declare an empty critical set; the spec never says the set may be empty.
  Naming, not mechanism — holds-with-missing-condition at Q7, not a Q2 break (Q2 classes are
  per-fetch app declarations; an empty Critical class violates nothing stated).
- **Remnant vocabulary**: `spec:552-553` auth-session/role counterexample and `spec:402`
  "principal abandonment" (an auth-flavored actor noun for what is a host explicit signal).
  Neither enters a predicate; flagged for the terminology pass — the §4/Q5/Q7 corrections there are wording-only for this item.

### 3.7 Consolidation completeness (I1.4′): three surviving outside-planner decisions

Round-5 additions: header single-authority (`spec:37-50`), I1.4′ (`spec:146-157`): "each
must be re-expressed as a planner registration/trigger or explicitly declared local-baseline
mechanics … No other module retains a network-fetch decision after migration". Tested
against every surviving trigger surface the spec itself names:

- **Bootstrap election (b) finisher — decision retained by bootstrap, disposition unstated.**
  Under (b), "bootstrap sections *are* the fetch for listed keys and the planner work
  completes on the bootstrap outcome with no second fetch — the finisher is the host that
  receives `BootstrapOutcome`" (`spec:627-632`); "the planner does not sequence inside it"
  (`spec:634-636`). The *decision* to perform the remote fetch (which sections, when, at what
  size) is made by spine `bootstrap()` + host `fetch_remote` closure (`spine.rs:758-765`),
  before and outside planner admission, budgets, and metering. (b) is neither re-expressed as
  a planner registration/trigger (no trigger kind fires it; deadlines merely start at entry)
  nor declared local-baseline mechanics (it is a remote snapshot fetch, and the header defines
  local-baseline as local-store reads). I1.4′'s "no other module retains" is therefore false
  under a DECIDED election of this spec. The finisher evidence check itself holds (bootstrap
  epoch swap is a named superseding event in I1.2′′); the consolidation disposition is missing.
- **Election (a) residue — non-planner bootstrap sections fetched outside the planner.**
  Under (a)(i) as now elected, the closure omits planner sections at request construction
  (`spec:613-620`) — but the remaining sections are still fetched by the closure on bootstrap's
  schedule, outside I2.2′ admission, I3.1′ slots, and I3.3′ metering. Round 5 fixed the wire
  bytes *of planner sections*; the wire bytes and timing decision for non-planner sections
  retain the same undisposed status (a) always had. If those sections are declared
  local-baseline mechanics with a host bound (audit-3's second horn), the header's
  parenthetical "(local-store reads, which are not fetches)" does not cover a remote snapshot.
  Either horn needs stating for the residue, not only for the omitted sections.
- **M1 refresh entry points — I1.1′ forbids claims, not fetches.** I1.1′ (`spec:58-63`):
  "hosts must not call `claim_attempt`/`claim_delegated` for a registered data key outside
  the planner". A host remote `refresh` for a registered key that never claims (direct load
  invocation by the host executor outside a planner arm) spends the fetch and bumps the
  load generation without violating the letter of I1.1′; I1.2′′ then correctly refuses its
  publication as *this* attempt's evidence, and I6.3′ supersede fencing limits commit damage,
  but the network-fetch *decision* already happened outside the planner — precisely what the
  header principle forbids and I1.4′ claims is routed ("before migration the host obligation
  is routing through the planner (I1.1′)"). The frozen-compatibility paragraph compounds it:
  "M1 query loads remain host-invoked (the executor calls them)" (`spec:164-165`) with no
  qualifier that host invocation for registered keys must be planner-directed. Local loads via
  `begin_refresh` (`query/mod.rs:766-770`) are local-baseline by the header's own definition
  and stay in M1 — that part holds. Remote refreshes do not dispose so easily.
- **Lifecycle periodic fetches — no planner duty, no trigger kind, anchor registration
  unstated.** M7 periodic anchors materialize works on schedule (`materialize_periodic`,
  `lifecycle/mod.rs:2581` ff.; boundary investigation §2 lists "periodic materialization" as
  the primitive). The I5.4′ duty list is "exhaustively" stated (`spec:520-532`) and does not
  include `materialize_periodic`; I5.1′ trigger kinds (`spec:439-443`) contain no periodic
  kind; no clause forbids registering fetch works as periodic anchors or declares host-called
  materialization an I1.1′ violation. A periodic fetch series therefore remains performable
  entirely outside the planner (host registers anchor, host calls materialize, works become
  `Eligible`, any claimer claims) while I1.4′ lists "periodic fetch work" as a migration
  source with no migration stated. This is the clearest consolidation gap: the mechanism
  exists in frozen code, is named in the header, and is governed nowhere.
- **Entitlement probe (I5.1′ election (b)) — correctly disposed.** The host polling duty is
  named with its operation, mapping, and cost bound counted in Q3 (`spec:426-434`): a declared
  host input to planner triggers, not a retained fetch decision (the probe observes `Revoked`;
  grant-driven *fetches* still require planner registration/trigger per I5.1′/U9). Holds.
  `OnReconnect` catch-up similarly is a planner trigger kind (`spec:441`); only its
  *pre-planner* host implementations are migration sources, covered by the I1.1′ narrowing above.

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds-with-missing-condition

> **I1.1′ (amended, fetch-decision scope)** … hosts must not call
> `claim_attempt`/`claim_delegated` for a registered data key outside the planner, **nor
> issue a remote load/refresh for a registered key except as the planner-directed executor
> of a claimed arm; a load-generation bump on a registered query not attributable to a
> planner arm (detected via the I1.2′′ finisher sampling surface / token polling of
> registered queries, I5.4′) is recorded as an I1.1′ violation and fences per I1.2′′/I6.3′**.
> Remainder unchanged.

### Q2 — holds

No correction.

### Q3 — holds-with-missing-condition

> **I3.3′ (amended, rollback metering — audit-4 §4/Q3, still required)** … a chunk charged at
> its durable-and-counted transition **remains charged when later disposed as an
> expiry-window interim chunk (I4.3′ step (3)): progress rolls back, the byte charge does
> not** — or, if the declaration elects debit-back, the rollback transition is named here as
> the metering authority's second charged transition. One reading is stated; silent
> double-counting in either direction is non-conforming.

### Q4 — holds-with-missing-condition

> **I4.3′ (amended, sentinel liveness)** … **Sentinel-stranded sessions:** if step (1)
> commits and the claim then fails (claim conflict, scope closing, stale validity,
> suspension) or the planner crashes before `claim_attempt`, re-running step (1) is
> idempotent and precedes any retry; a session left sentinel-invalidated whose episode
> terminalizes (I9.1′ exhaustion, Q8′ cancellation) exits by the purge order above (bytes
> already orphaned for re-purge; progress rolled back), never by a later step (2).
>
> **I4.3′ (amended, adoption scope and surface)** … **Claimed-but-unrecorded recovery:**
> if the planner crashes between `claim_attempt` commit and step (2), recovery either
> (i) adopts the attempt's ownership generation from the M7 attempt record **via the
> I9.1′ store-port enumeration (`attempts()`, by work_id; the `attempt(id)` disjunct is
> deleted), only while the attempt is still live (`outcome = None`) under the same
> coordinator instance (in-process planner recovery)**, records it per step (2), and only
> then hands off, or (ii) finishes the unhanded attempt `Abandoned` and re-runs step (1);
> no chunk commit is accepted in this state (sentinel fails closed). **After a process
> restart, `recover()` (boot order) dispositions the attempt first; adoption does not
> apply — the `Interrupted` recording consumes episode budget per I9.3′(c) and step (1)
> re-runs for the next claim.**
>
> **I4.3′ (amended, delegated exemption)** … **The two-write protocol and the pre-handoff
> rule apply to ordinary arms. Delegated works (I1.2′(b)) are exempt: their fence is the
> durable delegation intent (`claim_delegated`) plus `sync_delegated`; an executor
> legitimately started inside `claim_delegated` is not a pre-handoff dispatch, and no
> attempt-ownership generation is recorded for it.**
>
> **I4.3′ (amended, domains named)** … Blob storage **[the blob store keyed by session,
> named in the endpoint declaration]** and session-record storage **[the plan/session store
> of I10.1′]** are distinct domains; the orphan-scan/re-purge duty sentence is unchanged.
> (Any two concrete names satisfying the keying discipline discharge this; the assertion
> "named here" without names does not.)

### Q5 — holds-with-missing-condition

> **I5.2′′ (amended, restart semantics and downtime source)** … election (ii) **restart**
> means, per stamp class: trigger TTLs **expire at engagement (fail-closed; no fresh TTL is
> granted)**; refill timestamps **reset to engagement time with the bucket at its declared
> restart state (conservative default on any doubt)**. **The last pre-restart virtual value
> is durable plan state (I10.1′) updated at each virtual-clock advance; elapsed downtime for
> continuity is computed from the wall pair of the most recent stamp in each electing-(i)
> class, clamped per stamp as below, and the engagement virtual-now₀ is the minimum value
> consistent with all electing-(i) pairs.** Remainder unchanged.
>
> **I5.3′ (amended, handle-less presentations — wording)** … `OnScopeActivation` latching is
> defined against M5 handle currency (adoption returns the same generation) **for activations
> presented as M5 handles; a host-declared activation presented without an M5 handle must
> carry a planner scope-identity and a stamp source declared at registration, against which
> the same latch rule is evaluated (same identity+stamp: no re-fire; new identity/stamp:
> fires), or the registration is refused typed**. Remainder unchanged.

### Q6 — holds-with-missing-condition

> **I6.3′ (amended, stale companion deleted in home clause — audit-4 §4/Q6, still required)**
> … the stale arm's executor must not commit after its ownership generation is fenced
> **(M7 finish fence plus the cancel→await-finish→register sequence; no session-store commit
> check is claimed for query swaps, per I4.3′)**.

### Q7 — holds-with-missing-condition

> **I7.1′ (amended, consolidation disposition for (a)-residue and (b))** … **Sections not
> planner-registered at engagement are disposed exactly one way, declared at engagement:
> either they are local-baseline mechanics (local load epoch only, no remote fetch outside
> the planner), or their bootstrap remote fetch is declared outside Q3/G with a host-declared
> bound (audit-3 second horn) — silent retention is non-conforming. Election (b) works are
> planner registrations whose trigger is bootstrap entry, declared at engagement with their
> budget charge (inside G accounting, outside loop admission); the bootstrap fetch for (b)
> keys is the planner's fetch by this registration, not a retained spine decision.**
> Remainder unchanged.
>
> **I7.2′ (amended, no-shell reading)** … **Shell-interactive is inapplicable where no shell
> is declared (the critical set may be empty; an empty critical set reaches this state
> vacuously at engagement).** Remainder unchanged.

### Q8 — holds-with-missing-condition

> **I8.2′ (amended, boot discharge of step (0))** … **At boot, step (0) is discharged
> immediately after `recover()` — before clock re-anchoring and before `bootstrap()` — and
> the planner loop's "(step (0) first)" is an idempotent re-check; the foreign-claim window
> at boot is thereby bounded by the boot sequence itself (re-registration → `recover()` →
> step (0)), with `bootstrap()` outside the window. In-process `recover()` dispositions
> (I1.2′(iii)) are followed by step (0) in the same planner turn (I5.4′).** Remainder
> unchanged; delete the duplicated foreign-claim sentence (`spec:730-732`).

### Q9 — holds-with-missing-condition

> **I10.2′ (amended, renumbered — audit-4 §4/Q9, still required)** Recovery steps, in
> normative order: **(0a) clock-epoch re-anchoring/restart per I5.2′′ (before any
> `promote_retry_due`/`expire_claims` call; `recover()` itself takes no clock and precedes
> this step at boot per I10.1′); (0b) tombstone reconciliation (I8.2′ as amended; at boot
> discharged immediately after `recover()`, §I8.2′); (1) recovery expiry pass; (2) episode
> reconciliation (I9.1′); (3) reconcile session state …; (4) byte-bucket and episode attempt
> counters durable …** — planner claims (`evaluate`-driven or otherwise) occur only after
> (0b)–(2). (Numbering may differ provided tombstone-before-claim, re-anchor-before-scan,
> expiry-before-reconciliation, and all-before-claims are stated in this clause, not only
> in I9.1′.)

### Q10 — holds-with-missing-condition

> **I10.3′ (amended, reader elected and surface named)** … **Advance-time derivation
> (R8-6 → delete label): at advance time the advancing actor derives the scope set from
> durable plan state (the registered `validity_scope`s of live planner fetch works —
> **reader elected here: the planner performs the advance as an engagement duty, deriving
> liveness from the handed `LifecycleStore` read (I9.1′) [or: the host reads the plan store
> **and** the M7 store read named here — one reading is stated in this clause, not deferred]**);
> a registered scope that does not equal its M5 namespace, or a namespace with registered
> works missing from the advance set, is a **typed refusal returned by the switch/clear
> orchestration entry that interposes before `begin_scope`/`clear_scope` (error kind declared
> in the endpoint declaration), never a silent advance of an unregistered string**. Remainder
> unchanged.
>
> **I10.1′ (amended, boot order annotation)** … planner loop (step (0) re-check first;
> **step (0) discharged at boot immediately after `recover()`, before `bootstrap()`, per
> I8.2′**). **Housekeeping:** delete or define the "(R8-3)"/"(R8-4)"/"(R8-5)"/"(R8-6)" labels
> (`spec:348`, `:373`, `:466`, `:888`); qualify `spec:511-512` bare "generation" as M5 durable
> generation or soften `spec:13-14` ("qualified everywhere" → the terminology list); delete
> the duplicated sentence at `spec:434-437` (keep one unavailable-trigger sentence).

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision round; minimal
remaining set (6 items, no settled election reopened — every item either makes an election
audits 3–4 already required or discharges a round-5 header principle operatively):**

1. **Recovery ordering in its home clause** — renumber/annotate I10.2′ (re-anchor →
   tombstone → expiry → episode reconciliation → claims; episode reconciliation as a named
   step); discharge step (0) at boot immediately after `recover()`, before `bootstrap()`,
   bounding the foreign-claim window by the boot sequence (I10.2′/I10.1′/I8.2′). (§2.1/Q9,
   §3.3, §3.5)
2. **Fence completion** — sentinel-stranded liveness exit; adoption scoped to live
   same-instance attempts via the single I9.1′ enumeration surface (post-restart disposition
   via `recover()` + I9.3′(c) stated); delegated-shape exemption from the two-write/
   pre-handoff protocol; concrete blob/record store names; **delete I6.3′ "pattern"
   sentence in its home clause**; **state I3.3′ rollback metering reading**.
   (§2.1/Q3/Q4/Q6, §3.1)
3. **Clock election semantics** — restart (ii) defined per stamp type (TTL expire-now;
   refill conservative reset); continuity downtime master-pair rule and durable
   last-virtual-value named (I5.2′′/I10.1′). Mixed elections then cannot extend a TTL or
   overshoot virtual-now₀ in the promote scan. (§3.2)
4. **Advance-time derivation made performable** — one reader elected in I10.3′ with its
   wiring (planner reads handed store for liveness, or host named with both reads); typed
   refusal returned by the named interposing entry before `begin_scope`/`clear_scope`.
   (§3.4)
5. **Auth-agnostic operative conditions** — presentation rule for handle-less activations
   (scope-identity + stamp source or typed refusal, evaluated by the I5.3′ latch rule);
   entitlement predicate vacuous-true for subsets/scopes with no mapping (I4.2′); empty
   critical set / inapplicable shell-interactive stated (I7.2′); auth-session remnant example
   (`spec:552-553`) reworded. (§3.6)
6. **Consolidation closures** — I1.1′ extended from claims to remote refresh/fetch decisions
   for registered keys with token-polling detection (I1.1′/I5.4′); periodic anchors governed
   (fetch works not anchor-registered, or `materialize_periodic` added as a planner-loop
   duty with a periodic trigger kind in I5.1′/I5.4′); bootstrap (a)-residue and election (b)
   disposed under I1.4′ (local-baseline declaration or outside-Q3-with-bound for residue;
   (b) as bootstrap-entry planner registration with declared charge). (§3.7)
   Plus housekeeping: R-labels deleted or defined, bare-generation instances cured or the
   terminology clause softened, duplicated sentences (`spec:434-437`, `:730-732`) deleted.
   (§2.2)

**What holds and must not be reopened in round 6:** I1.1′ precondition framing and I1.3′
planner-owned graph; the I1.2′′ atomic-sample / sampled-at-claim / token-bound /
current-at-finish evidence core (now complete against second-claim interposition) and the
frozen-paragraph exceptions; all of Q2; I3.1′–I3.4′ arithmetic and taxonomy as amended
except the one missing rollback sentence; I4.1′ session machine, same-store revocation
fence and purge order, I4.3′ two-write ordering (invalidate-before-claim with both writes,
record-after-claim-before-handoff, honest expiry window), claimed-but-unrecorded and
pre-handoff dispositions for ordinary arms, correct-but-stale trust scope, I4.4′ veto,
per-arm entitlement bound; I5.1′ probe naming + U9, I5.3′ TTL/latch core, I5.2′′ owner
classing + adopted call-site translation + never-early clamp + continuity/minting/
atomicity/restore-acts (landed verbatim), I5.4′ exhaustive duty list, narrowed formula,
turn order, cadence↔lease relation, suspension fallback; I6.1′–I6.2′ identity and waiter
table; I7.1′ filterer elections including the now-elected wire-bytes disposition
(request omission), election-(b) finisher evidence, I7.1′′, I7.2′ definition core, I7.3′
uniform entry start in its home clause, I7.4′, composed boot order with `recover()` placed;
I8.2′ tombstone-before-request ordering, observer duty, step (0) fallback, delegated
carve-out, and restored non-blocking sentence, I8.3′ `fail_refresh_no_retry`; I9.1′ episode
keying, store-port surface election, outcome filter, handle-sharing duty, I9.2′
`can_retry` coupling, I9.3′(c) limb split; I10.1′ durable contents incl. ledgers and
wall pairs, I10.2′ SafeRetry session-authoritative core, I10.3′ outgoing/clear direction,
adoption exclusion, non-`None` validity mandate, elected identity mapping, and the
advance-time derivation source/timing. Round 5 stated the right protocols in (mostly) the
right homes; round 6 is an ordering, exemption, and operative-principle pass over six items,
not a redesign.
