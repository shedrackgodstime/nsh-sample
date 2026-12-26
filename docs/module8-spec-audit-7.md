# Module 8 Specification — Adversarial Audit 7

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 7,
spec-audit-1 … spec-audit-6 corrections folded in). **Method:** contract-level only, as in
audits 1–6: every audit-6 §4 required correction was quoted in its round-7 home clause and
checked for full-strength landing and cross-clause propagation (§2); only round-7 additions
and their compositions were then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit6:`), the frozen
contracts `docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,…,spec-audit-6}.md`. The settled core of
audits 1–6 is not re-litigated. Nothing was edited except this file; the specification was
not modified.

**Headline:** round 7 lands every audit-6 §4 mechanism sentence in its home clause — most
verbatim, including the I5.4′ lead-sentence deletion and the I10.2′ numbering≠execution
order sentence audit-6 prescribed. **No question fails.** What remains is, again,
composition debt created by round 7's own additions, plus three propagation defects where a
round-7 sentence was landed in its home clause but a companion clause was not amended to
match: the frozen-compatibility enumeration still counts three new-work surfaces while
token polling names a fourth, distinct one (§3.2); election-(b) charge validation/release
is asserted in I7.1′ while its home clause I3.1′ still validates only floors and still
lists slot release as occurring "exactly at" two points that exclude the (b) host release
(§3.1); and I10.3′'s refusal/currency sentences after the new handle-less binding still
presuppose an M5 namespace/handle unconditionally (§3.7). The new falsifications are:
token-polling attribution that false-positives on every mandated scoped reset and cannot
observe per-bump causation from a token value (§3.2); an anchor enumeration duty with no
named surface and a disposition that cannot touch the anchor or a live-claimed occurrence
(§3.3); a continuity candidate whose "original remaining" is undefined for the refill
class, whose `m_c` domain equivalence to the virtual scale is unstated, and whose
"delay-only" parenthetical is falsified by its own floor for the minimum class (§3.4);
an election-(b) reading whose episode/waiter/cancellation presuppositions elsewhere in
the spec still assume an M7 work (§3.1); a no-mapping declaration with no stated trust
scope (§3.5); and a handle-less evidence stamp whose atomicity the M5-built sampling
surface cannot deliver as described (§3.6).
**Not stable for implementation design; one further text-only round (§5) closes the set
without reopening any settled election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds-with-missing-condition** | Token-polling and periodic governance landed verbatim in I1.1′/I5.4′; attributable-bump list omits scoped resets/local reloads and ignores delta-masking, frozen-compat still counts 3 surfaces not 4, anchor enumeration names no surface and its cancel disposition cannot reach anchors/live occurrences (§3.2, §3.3). |
| Q2 Classes/ordering | **holds** | Unchanged; audit-6 required no Q2 correction. |
| Q3 Budgets | **holds** | Metering/rollback stand (round 6). Election-(b) validation/release home-clause propagation is assigned to Q7 (§3.1), not Q3 metering — same cross-charge as audit-6. |
| Q4 Bulk sessions | **holds-with-missing-condition** | Declarer, prospective-only flip, no-poll-term, U9 exception, and `session_blob` all landed; the no-mapping declaration's trust scope (planner validates against nothing) is unstated (§3.5). |
| Q5 Triggers/clock | **holds-with-missing-condition** | TTL×latch composition, durable latch state, and handle-less latch landed verbatim; continuity candidate is undefined for refill stamps, its `m_c` domain is unstated, its floor falsifies its own "delay-only" claim for the minimum class, and the handle-less stamp's atomic sampling is uncomposed with the M5-built surface (§3.4, §3.6). |
| Q6 Coalescing | **holds** | Identity/waiter core unchanged (round 6). Waiter disposition for work-less (b) registrations is charged to Q7 (§3.1). |
| Q7 Critical path | **holds-with-missing-condition** | Not-created reading and charge/release actors landed in I7.1′; episode consumption, waiter attach, tombstone/cancellation for hung bootstrap, host-counter fencing/idempotency, the I1.2′′ carve-out, and I3.1′ home propagation are unstated (§3.1). |
| Q8 Cancellation | **holds** | Boot discharge, fallback, and delegated carve-out stand; step (0) citations are consistently aliased (§3.8). (b)-registration cancellation is Q7 (§3.1). |
| Q9 Failure/retry | **holds** | Episode taxonomy/accounting for M7 attempts unchanged. (b)-failure episode consumption is charged to Q7's correction text (§3.1), which amends I9.3′'s list by reference. |
| Q10 Durability | **holds-with-missing-condition** | Numbering≠order, (0)≡(0b) alias, and handle-less binding landed verbatim; no advance trigger exists for handle-less scopes, and the trailing refusal/currency sentences still presuppose M5 handles (§3.7). |

## 2. Job 1 — Verification of audit-6 §4 corrections

"Full" = audit-6 §4 required text present verbatim or stronger, in its home clause.
"Partial" = present in the home clause but a companion clause still states the old/unamended
rule (the specific weakening §3 demonstrates). Line citations are `spec:` = round-7 spec.

### 2.1 Per-correction landing (quoted from round-7 spec)

**Q1 — I1.1′ token-polling detection: Full in home clause.**
Landed `spec:63-73` verbatim against audit-6 §4/Q1: "a load-generation bump on a
registered query not attributable to a planner arm **— detection is a planner-loop duty
(I5.4′): token polling of all registered queries at a declared maximum interval via a
named polling surface (new M8/M1-additive work: current load-generation token per query,
distinct from the I1.2′′ finisher activation record), where attributable bumps are those
of claimed arms for that query and of bootstrap epochs inside the I7.1′ window; any other
bump is recorded as an I1.1′ violation, refuses evidence for any planner attempt on that
query until a planner fetch supersedes it (the foreign publication itself stands)**".
The audit-6 "fences per I1.2′′/I6.3′" overclaim for a completed foreign publication is
gone, replaced by exactly the evidence-refusal-plus-stands disposition audit-6 required.
(Falsified only on attribution composition and the frozen-compat companion: §3.2.)

**Q1 — I1.1′ periodic governance: Full.**
Landed `spec:74-84` verbatim against audit-6 §4/Q1: "Fetch works must not be registered
as M7 periodic anchors, **and fetch definitions must not carry a periodic spec (validated
at planner registration)**; host-called periodic materialization of a fetch series is an
I1.1′ violation, **detected by planner-loop enumeration of works for unplanned
anchors/occurrences (cadence and disposition — cancel occurrence works, record violation
— in I5.4′)** — periodic re-fetch is expressed as a planner trigger **re-emitted by the
planner loop at a declared interval as a fresh trigger instance (episode policy per
re-fire stated at registration)**, never as an anchor." All three prescribed horns
(`periodic = None` validation, enumeration duty, planner-loop re-emission with episode
policy) are present at full strength. (Falsified only on surface/disposition composition:
§3.3.)

**Q1/Q5 — I5.4′ duty-list additions: Full.**
Landed `spec:623-627` as the final two bullets of the "exhaustively" list (`spec:610`):
"token polling of registered queries (I1.1′; declared maximum interval, polling surface
named there, attributable bumps = claimed arms and bootstrap epochs in the I7.1′
window), and anchor/occurrence enumeration (I1.1′; declared cadence; disposition: cancel
occurrence works, record violation)." Both duties audit-6 §3.2/§3.3 found missing from
the exhaustive list are now in it, with cadence references back to I1.1′.

**Q5/Q10 — I5.4′ lead-sentence deletion ("ordered before step (0)'s claims"): Full.**
Zero hits for "step (0)'s claims" / "ordered before step (0)" in the round-7 spec. The
turn-order sentence that supersedes it stands alone at `spec:628-632`:
"`recover()` (where invoked) → tombstone reconciliation (I8.2′ step (0); at boot
discharged immediately after `recover()` per I8.2′) → clock re-anchoring (I10.2′ step
(0a)) → `expire_claims`/`promote_retry_due`". The reader trap audit-6 §3.1 identified is
cured.

**Q4 — I4.2′ no-mapping declarer / prospective-only flip / no poll term: Full.**
Landed `spec:359-365` verbatim against audit-6 §4/Q4: "**The no-mapping declaration is
made by the host at engagement, is durable plan state (I10.1′), and is immutable for any
session created under it: a mapping added later applies only to sessions created after
the amendment (predicate flip true→checked is prospective only; chunks committed under
the vacuous regime are not retroactively fenced). For no-mapping sessions the
detection-latency bound has no poll term.**" Declarer actor (host at engagement — the
first of audit-6's two bracketed readings, now elected), immutability per session,
prospective-only flip, and the absent poll term are all stated. (Falsified only on trust
scope: §3.5.)

**Q4 — §11 U9 exception: Full.**
Landed `spec:1083`: "blocks … the I4.2′ session predicate (including session creation,
**the I4.2′ no-mapping vacuous-true exception excepted**)". The stale-companion defect
audit-6 §2.2 item 2 is cured; U9 now matches I4.2′ (`spec:354-358`), I5.1′
(`spec:500-502`), and I10.1′ (`spec:967-968`).

**Q4 — I4.3′ blob concrete name: Full (audit-6 touch-up).**
Landed `spec:420-422`: "Blob storage (**the session blob store — the host store named
`session_blob` in the endpoint declaration, keyed by session**)". The role name is now
backed by a concrete store identifier fixed by the spec and carried in the endpoint
declaration — exactly audit-6 §4/Q4's touch-up prescription. (Whether `session_blob`
is itself a role or an identity is a deployment-declaration matter; the spec now fixes
the name the declaration must use, which is what audit-6 asked for.)

**Q5 — I5.2′′ continuity candidate formula: Full textually.**
Landed `spec:538-547` verbatim against audit-6 §4/Q5: "**For each electing-(i) class the
candidate is *m_c + clamp(elapsed wall since that class's most-recent stamp pair, 0, that
stamp's original remaining duration)*; virtual-now₀ is the minimum candidate, floored at
the durable last pre-restart virtual value (candidate disagreement is delay-only, never
early; if the floor itself cannot be validated the engagement restarts the affected
classes under (ii)). The "*last pre-restart virtual value plus clamped elapsed
downtime*" construction is deleted as inequivalent**". Per-class candidate, minimum,
last-virtual floor, disagreement clause, floor-validation restart, and deletion of the
inequivalent construction are all present (the deleted construction's name survives only
inside the deletion sentence itself, `spec:545-547`, not as an operative formula).
(Falsified on the formula's own terms: §3.4 — audit-6's prescription, landed verbatim,
carries audit-6's unexamined refill/domain/floor assumptions.)

**Q5 — I5.3′ TTL×latch composition + durable latch state: Full.**
Landed `spec:597-602` verbatim against audit-6 §4/Q5: "**Restart-(ii) TTL expiry at
engagement neither fires nor consumes the latch: a latched `OnScopeActivation` fetch
whose TTL expires at engagement remains pending until re-triggered or a new
handle/identity+stamp (stated as the fail-closed reading), and the fire-time handle (or
identity+stamp) is durable latch state (I10.1′).**" Durable home confirmed in I10.1′'s
contents list, `spec:968-969`: "latch fire-time handle/identity+stamp (I5.3′)" — present
in the exact list audit-6 §3.5 found it missing from.

**Q5 — I1.2′′ handle-less stamp alternative: Full.**
Landed `spec:124-127` verbatim against audit-6 §4/Q5: "scope stamp equal to **the current
M5 durable generation (handle-presented registrations) or the declared stamp source's
current value (handle-less registrations, I5.3′)**". (Falsified only on atomic-sampling
composition: §3.6.)

**Q7 — I7.1′ election-(b) not-created reading + charge/release actors: Full in home
clause, Partial propagation.**
Landed `spec:726-739` against audit-6 §4/Q7 (first reading taken, not deferred — and in
the stronger host-release form round 7 was tasked to land): "**Election-(b) mechanics
(one reading elected): the (b) work is not created as a claimable M7 obligation; its
registration is planner plan state whose trigger is bootstrap entry, its evidence is the
bootstrap epoch activation record sampled post-return per I7.1′′, and the host finisher
records completion (or failure) in the plan store at `BootstrapOutcome` receipt — no
claim, no `finish_attempt_at`, no second fetch. Budget charge/release for (b): charged by
the planner at engagement (validated against G at engagement, I3.1′), released by the
host finisher's outcome recording at bootstrap return (success or failure; the planner
loop reconciles on its first turn); a hung `bootstrap()` holds the charge (I7.3′ expiry
does not release it).**" Repeated consistently at `spec:750-755`. Two propagations are
weaker than the home clause: (i) the validation claim cites I3.1′, whose home text
(`spec:272-275`) still validates only "G ≥ sum of reserved floors" — no (b)-charge sum is
validated anywhere in I3.1′; (ii) the release claim is a third release point beside
I3.1′'s "exactly at" list (`spec:275-281`), which was not amended. (Falsified further:
§3.1.)

**Q10 — I10.2′ numbering ≠ execution boot order: Full.**
Landed `spec:989-995` verbatim against audit-6 §4/Q10: "Recovery steps: **numbering is
not execution order at boot. Normative boot execution order is: `recover()` → (0b)
tombstone discharge → (0a) clock re-anchoring → (1) expiry pass → (2) episode
reconciliation → (3) session state → (4) counters; (0a) is an engagement/boot step only
(in-process recovery runs (0b) in the same turn per I8.2′ with no (0a)). Planner claims
occur only after (0b)–(2).**" The (0a)-before-(0b) list order that follows
(`spec:995-1011`) is now explicitly subordinated to this sentence. "Planner claims occur
only after (0b)–(2)" is restated at `spec:1011-1012` in fuller form ("(`evaluate`-driven
or otherwise)") — a summary restatement inside the same clause, not a duplicate-sentence
defect (§2.2).

**Q10 — I10.2′ "step (0) ≡ (0b)" alias: Full.**
Landed `spec:988`: "**"step (0)" in I8.2′/I5.4′ ≡ step (0b) here.**" All remaining
"step (0)" citations are inside the two named clauses (I5.4′ `spec:618`, `629`; I8.2′
`spec:831`, `843`, `845`, `852-859`) except I10.1′'s own `spec:976-978`, which glosses
"(step (0b), I8.2′)" in the same sentence (`spec:975`) and is therefore locally
disambiguated. Consistency checked in full: §3.8. (Housekeeping only: extend the alias
enumeration to I10.1′.)

**Q10 — I10.3′ handle-less validity binding: Full in its paragraph, Partial propagation.**
Landed `spec:1028-1034` verbatim against audit-6 §4/Q10: "Every fetch work is registered
with `validity_scope = Some(...)` bound to its M5 handle's namespace **(handle-presented),
or to its I5.3′ declared scope-identity string with the declared stamp source substituted
for M5 handle currency at registration/claim/chunk/finish (handle-less) — one binding
rule per presentation kind, stated here; a `None` validity scope remains forbidden.**"
Two trailing sentences were not conformed: the refusal clause still reads "a registered
scope that does not equal its M5 namespace … is a typed refusal" unconditionally
(`spec:1046-1048`), and the currency check still reads "The planner checks M5 handle
currency … at registration, claim, each chunk commit, and finish" with no handle-less
substitution (`spec:1055-1057`). (Falsified: §3.7.)

**Summary of Job 1 (landing):** every audit-6 §4 correction is present in its home clause,
most verbatim. Zero missing. Three propagations are partial (frozen-compat enumeration,
I3.1′ validation/release home, I10.3′ trailing sentences — §2.2/§3). The remaining
failures are all §3 compositions of the new texts with each other and with frozen code.

### 2.2 Whole-spec greps — stale companions

**Clean:** R-labels — zero hits for `R\d-\d+` in the spec. Dead step numbers — no
"I10.2′ step (3)"-style stale citation survives: I10.2′ steps are cited correctly at
`spec:631` ("step (0a)"), `spec:913-914` (I9.1′ ordering with (0b)/(0a)/(1)/(2)), and
`spec:975` (I10.1′ boot order); the "step (1)/(2)/(3)" citations at `spec:396-441` are
I4.3′'s own two-write protocol steps, which are live, and `spec:104`/`299` cite I4.3′
step (3)'s expiry window correctly. Duplicated sentences — exact-duplicate scan over the
whole file (normalized sentences >70 chars) returns zero pairs; below that threshold the
only restatements are intra-clause summaries ("Planner claims occur only after
(0b)–(2)", `spec:995` vs `1011-1012`; the (b) mechanics paraphrased at `spec:750-755`
after `727-739`), both consistent paraphrases, neither contradictory. Bare generation —
audit-6's named instances remain cured; every normative predicate scanned carries a
qualifier ("M5 durable generation" `spec:125`, "M7 validity generation" `spec:1018`,
"session generation" `spec:377-419`, "attempt ownership generation" `spec:288-456`,
"load-generation token" `spec:136-141`) or is antecedent-bound in the same sentence
("the handed generation" / "the recorded generation", `spec:410-411`, antecedent = the
recorded attempt ownership generation of `spec:406-408`). One surviving minor instance,
pre-existing (not a round-7 addition): "scope-generation rotation is translated through
the map" (`spec:496-497`) does not say whether M5 scope generation or M6 `RecordScope`
generation is meant, in a sentence whose context is the M6 mapping — recommend qualifying
as "M6 RecordScope generation" in the next housekeeping pass; not verdict-changing.

**Stale / surviving (charged in §3):**

1. **Frozen-compatibility enumeration (§3.2).** `spec:187-192` still admits exactly three
   new-work exceptions and `spec:194-198` still enumerates "Three surfaces … (i) finisher
   sampling, (ii) bootstrap filter, (iii) entitlement probe", while I1.1′ now names the
   token-polling surface as new work "distinct from the I1.2′′ finisher activation
   record" (`spec:66-68`). `spec:191-192` ("M8 adds no query-manager API beyond the named
   sampling surface", singular) is likewise unamended. The exceptions count is now wrong:
   four, not three.
2. **I3.1′ home clause for (b) charge/release (§3.1).** Validation of (b) charges and the
   host-release point exist only in I7.1′ (`spec:734-737`); I3.1′ (`spec:272-281`) was not
   amended, so its "exactly at" release list now contradicts I7.1′.
3. **I10.3′ trailing unconditional sentences (§3.7).** Refusal clause and currency check
   (`spec:1046-1048`, `1055-1057`) still presuppose M5 namespaces/handles for all
   registrations, including handle-less ones the new binding paragraph admits.
4. **I1.2′′ has no (b) carve-out (§3.1).** The evidence predicate's claim-sampled-sequence
   and `finish_attempt_at` limbs (`spec:127-139`, `159-160`) are stated for ordinary work
   with no bootstrap exception, while I7.1′'s retained (b) sentence still promises
   completion "with I1.2′′ evidence (as amended)" (`spec:724-726`) — the amendment is
   asserted in I7.1′ but never made in I1.2′′'s home clause (compare the delegated
   exemption, which *is* made in I4.3′'s home clause, `spec:450-456`).

## 3. Job 2 — Falsifying the round-7 additions

Only compositions created or exposed by round-7 text are attacked here; rounds 1–6 settled
cores are cited only where a round-7 addition leans on them.

### 3.1 Election-(b) not-created reading: double-fetch prevented, but five presuppositions of an M7 work survive

Round-7 additions: `spec:726-739` (quoted §2.1/Q7), composed with I1.2′′
(`spec:117-160`), I3.1′ (`spec:270-281`), I6.1′/I6.2′ (`spec:654-678`), I7.3′
(`spec:779-792`), I7.4′ (`spec:793-798`), I8.2′ (`spec:821-868`), I9.1′/I9.3′
(`spec:888-948`), I10.1′ (`spec:956-984`).

The core election now holds cleanly: with no M7 work created, there is nothing for the
planner loop to claim, so the forbidden double-fetch (bootstrap fetch + planner fetch)
cannot occur for (b) keys, and the retained "(b) work is not created" disjunct that
contradicted round 6's registration reading is gone. What does not hold is everything
else in the spec that presupposes an M7 obligation for a fetch registration:

- **Episode budgets (Q9).** An episode is defined over works: "work re-registration for
  crash recovery reuses the episode (pointer unchanged, work_id may change)"
  (`spec:893-894`), consumption reconciled as "max(plan count, M7 attempt-history count
  over the episode's works)" from a "durable works-per-episode ledger" (`spec:898-901`),
  with the taxonomy in I9.3′ covering executor-reported failures (b) and fence/lease
  expiries (c) (`spec:935-945`). A (b) registration has no work_id, hence no ledger entry
  and a history count of zero by construction; and no clause states whether the host
  finisher's recorded *failure* at `BootstrapOutcome` receipt (`spec:731-732`) consumes
  one episode attempt, terminalizes the episode, or leaves the episode untouched for the
  planner to re-drive as an ordinary fetch (new work_id, same episode pointer? new
  nonce?). On crash between bootstrap return and host recording there is likewise no
  stated disposition (next boot's `bootstrap()` re-runs the whole boot sequence,
  `spec:971-978`, so the (b) trigger would re-fire — but consumption from a
  non-recorded outcome is unstated, and a re-issued `fetch_remote` is a second wire
  fetch by the spine's boot sequence, which "silent double-fetch" (`spec:739-740`) must
  be read to permit or forbid explicitly). Missing condition, §4/Q7.
- **Slot release (I3.1′).** I3.1′: "Planner slot release happens **exactly** at the
  `finish_attempt` outcome recording for ordinary work (or delegated terminal sync), or
  at the planner loop's `expire_claims` recording" (`spec:275-279`). Round 7 adds a third
  release point — host finisher's outcome recording (`spec:735-737`) — without amending
  the "exactly" list, and validates (b) charges only by assertion against an I3.1′ that
  validates floors only (§2.1/Q7). An implementer coding I3.1′ literally never releases
  (b) slots; coding I7.1′ literally violates I3.1′'s exclusivity. Missing condition,
  §4/Q7.
- **Waiter identity (Q6).** I6.1′ maps identity to "at most one *active* M7 work"
  (`spec:655-656`) — zero is permitted, so plan-only (b) registrations do not violate
  I6.1′. But I6.2′'s recovery rule ("an execution whose durable waiter set is empty is
  paused/cancelled per Q8, never silently resumed; an execution with waiters resumes",
  `spec:668-670`) and I2.5′'s in-flight reclassification presuppose an execution.
  Whether a waiter may attach to a (b) registration during bootstrap, what satisfies it
  on outcome success (the evidence record? a superseding ordinary fetch?), and what a
  waiter-attached Critical/Foreground (b) registration becomes on outcome failure or on
  crash mid-bootstrap, is nowhere stated. Missing condition, §4/Q7 (Q6 core holds).
- **Cancellation (Q8) for hung bootstrap.** I7.3′: expiry "must trigger the Q8′
  cancellation path for the hung arm (whose slot release follows I3.1′, not the
  deadline)" (`spec:787-789`). For (b) there is no arm and no work: `cancel_work`
  cannot be called on a non-existent work, and the Q8′ sequence (tombstone →
  executor `Abandoned` → planner-loop `cancel_work`, `spec:822-828`) has no executor
  and no loop running (`bootstrap()` precedes the loop, `spec:975-978`; frozen
  `fetch_remote` is a synchronous `FnOnce` inside `bootstrap()`,
  `spine.rs:763-788`). Round 7 correctly states the charge holds while hung
  (`spec:737-739`), but the tombstone-side disposition is unstated: if a deadline or
  planner decision cancels a (b) registration while bootstrap is hung, nothing specifies
  that the host finisher must check a plan-store tombstone at outcome receipt and record
  `Cancelled` rather than completion when bootstrap eventually returns. Missing
  condition, §4/Q7.
- **I7.4′ (spine sole reporter): no conflict — once stated.** I7.4′ reserves
  `baseline_loaded`/`reconcile_*` reporting to the spine (`spec:795-796`), and frozen
  code performs exactly those calls inside `bootstrap()` before any outcome exists
  (`spine.rs:783-845`; readiness transitions at `readiness/mod.rs:266-339`).
  The host finisher's plan-store completion recording at outcome receipt is a fetch-
  completion record, not a readiness report, so the two do not collide — but the spec
  never draws that distinction, and I7.1′'s "evidence is the bootstrap epoch activation
  record sampled post-return per I7.1′′" (`spec:729-731`) invites the reading that the
  host re-derives readiness evidence the spine already reported. One clarifying sentence
  (§4/Q7) closes it. This half of the tasking question holds.
- **I1.2′′ finisher definition: conflict stands.** I1.2′′ evidence requires a sequence
  "sampled and durably recorded at attempt claim" (`spec:127-131`), token-current at
  "`finish_attempt_at` time" (`spec:138-139`), evaluated by "the named finisher (planner
  or host executor, per registration)" (`spec:118-119`). A (b) host finisher has no
  attempt, no claim sample, and no `finish_attempt_at`; I1.2′′ contains no carve-out
  (§2.2 item 4), so the predicate literally cannot be evaluated for (b), and the
  retained sentence promising completion "with I1.2′′ evidence (as amended)"
  (`spec:724-726`) amends a clause that was never amended. Worse, outcome-vs-sampling
  precedence is unstated: on `Blocked` (remote fetch returned `None`,
  `spine.rs:788-794`) the local epoch may still sample `Ready` — sampling alone would
  record a (b) completion whose remote fetch is the very thing that failed. The elected
  reading must state that the `BootstrapOutcome` mapping decides completion/failure and
  every non-`Ready` outcome (`Blocked|Failed|Dropped*`) never completes on sampling
  alone. Missing condition, §4/Q7.
- **Host updates planner counters while planner is engaged: actors named, fencing not.**
  Round 7 names the actors (planner charges at engagement; host releases at outcome;
  planner loop reconciles first turn) but states no fencing: no transaction boundary for
  the host's counter write (plan-store transaction? keyed by what idempotency key?),
  no statement that the host write occurs on the boot sequence before the planner loop's
  first turn (the only window in which no concurrent planner writer exists —
  `bootstrap()` precedes the loop, `spec:975-978`), no owner-epoch/claim-instance fence
  of the kind I10.3′ requires for two live planner instances (`spec:1061-1064`), and no
  idempotency rule for "reconciles": if reconcile re-applies the release it double-
  releases; if the host recording is lost (crash between outcome receipt and recording)
  reconcile must release exactly once. As written, crash windows around the host write
  can lost-release or double-release planner counters. Missing condition, §4/Q7.

Holds-with-missing-condition on Q7 (agents, not creation, and hung-charge retention are
all stated at full strength; the five presuppositions above are unstated, not contradicted
in intent).

### 3.2 Token polling: attributable list false-positives on mandated resets; causation unobservable from a token; frozen-compat count stale

Round-7 additions: `spec:63-73`, `spec:623-625`. Frozen bump sites (the complete set of
`inner.generation += 1` writes in `query/mod.rs`): scoped reset
`reset_to_initial_deferred` (`query/mod.rs:467`, reached via `reset_all_scoped`/
`begin_scoped_reset` `:1167-1207` and the spine's `apply_scoped_reset`,
`spine.rs:304-310`, on every `begin_scope` switch, `clear_scope`, and adoption
rehydrate, `spine.rs:379`, `426`, `448`); load prepare `compute_next`
(`query/mod.rs:639`, invoked by every query prepare, local or remote); refresh begin
`begin_refresh` (`query/mod.rs:766-770`).

- **Resets during a claimed arm are neither attributable nor violations — the rule as
  written makes them violations.** The round-7 attributable list is closed: "claimed
  arms for that query and bootstrap epochs inside the I7.1′ window" (`spec:68-70`,
  repeated `spec:624-625`). A scoped reset is neither: it is the spine's
  scope-transition machinery, mandated on every switch/clear/adoption, and it bumps
  *every* query's generation unconditionally. Literal implementation therefore records
  an I1.1′ violation and refuses evidence on every registered query at every scope
  transition (and, unless the polling baseline is sampled after the boot-time adoption
  reset, at every boot). The same over-detection applies to local-baseline reloads:
  `compute_next` bumps on *any* prepare, including the local-only loads I1.1′ expressly
  permits ("local-store reads … are not fetches and stay in M1/M5", `spec:44-45`);
  token polling cannot distinguish a local prepare from a remote refresh, so the
  detection surface over-detects relative to the prohibited act (a *remote*
  load/refresh). Audit-6 §3.3 explicitly required naming expected-bump sources
  including adoption resets; round 7 named two of the four-plus sources. Missing
  condition, §4/Q1.
- **Causation is not observable from the polled value.** The named surface returns the
  current token integer per query. Polling observes *deltas between polls*, not bumps:
  a foreign refresh coalesced into the same polling interval as a claimed arm's bump
  (or a reset) is indistinguishable from the expected bump and is masked; a delta with
  no expected source in the interval is the only detectable case. The round-7 text
  states attribution per-bump ("attributable bumps are those of…") as if bumps were
  individually observable, and states no masking limitation and no re-baselining duty
  (planner re-samples tokens after transitions it performs or observes, which is the
  only performable way to keep mandated resets out of the violation set). The
  per-attempt backstop is sound — I1.2′′'s token-still-current check refuses evidence
  for a superseded attempt regardless of polling (`spec:138-145`) — but the
  *deployment-violation recording* rule as written is both over-inclusive (resets/local
  prepares) and under-inclusive (masked foreign bumps), with neither stated. Missing
  condition, §4/Q1.
- **Frozen-compatibility paragraph needs the fourth surface (§2.2 item 1).** The
  polling surface is new work "distinct from the I1.2′′ finisher activation record"
  (`spec:67-68`) — by round 7's own words a separate surface from exception (i). The
  frozen-compat paragraph admits three exceptions and enumerates three new-work surfaces
  (`spec:187-198`). Either fold the per-query current-token accessor into the finisher
  sampling surface exception by name, or admit it as the fourth exception and amend the
  enumeration and the singular "beyond the named sampling surface". Until one is done,
  the paragraph's "No other frozen surface is claimed" (`spec:190`) is false against
  I1.1′. Missing condition, §4/Q1.

### 3.3 Anchor enumeration duty: performable against occurrences in the common case; surface unnamed, anchor and live-occurrence dispositions missing

Round-7 additions: `spec:74-84`, `spec:626-627`. Frozen facts: the store port already
exposes full enumeration — `LifecycleTx::works()` alongside `attempts()`
(`lifecycle/mod.rs:602-604`) — and the planner is already handed that same store instance
inside `transact` for attempt reads (I9.1′, `spec:903-906`); the coordinator-level
`work(id)` (`lifecycle/mod.rs:905-909`) is a point lookup and cannot find foreign ids.
Occurrences are ordinary works: `state: Registered`, `is_periodic_anchor: false`,
deterministic ids `{series}@{due}` (`lifecycle/mod.rs:2637`, `2646-2676`), created only
by host-called `materialize_periodic` (`:2581-2692`) on an anchor whose definition
carries a periodic spec (`:2496-2498`, `:2609-2614`) — definitions the planner never
registered, in a volatile registry the coordinator does not expose for enumeration
(`definition_of` is private, `lifecycle/mod.rs:755-760`). `cancel_work`
(`lifecycle/mod.rs:2738-2779`) refuses anchors (`:2758-2760`), refused live-attempt
works (`:2764-2770`), and `RequiresIntervention` (`:2746-2748`); it otherwise cancels a
`Registered` work to `ResolvedCancelled` without consulting any definition.

- **Surface: available, unnamed.** Enumeration via the handed store's `works()` inside
  the elected `transact` read is performable today with no new surface — but neither
  I1.1′ nor I5.4′ names it (contrast foreign-claim detection, which names
  "the named attempt-enumeration surface of I9.1′", `spec:621-622`). The duty as written
  ("planner-loop enumeration of works") does not say enumeration *of what store, via
  what read*, nor against what baseline unplanned works are recognized (performably:
  works absent from durable plan registrations — stated nowhere). Missing condition,
  §4/Q1.
- **Disposition: performable for registered occurrences, impossible for anchors,
  unspecified for claimed occurrences.** `cancel_work` on a just-materialized
  `Registered` occurrence performs (no definition check, no planner-registration
  prerequisite) — that much of the tasking question holds. But: (i) the anchor itself
  can never be cancelled through any frozen surface (`InvalidTransition`,
  `:2758-2760`), so the series stands and re-materializes at the next host tick; the
  spec states neither this residue nor that detection is therefore a repeating
  per-cadence cancellation with lag bounded by the enumeration cadence, during which a
  host claim on a fresh occurrence is an ordinary foreign-claim window (backstopped
  only by token polling/evidence refusal); (ii) an occurrence already live-claimed by
  the host makes `cancel_work` refuse, and the stated disposition ("cancel occurrence
  works", `spec:626-627`) has no fallback — unlike I8.2′, which spells out exactly this
  fallback for tombstoned works (`spec:835-842`). Missing condition, §4/Q1.

### 3.4 Continuity candidate: floor is safe but falsifies "delay-only"; refill remaining and `m_c` domain undefined

Round-7 addition: `spec:538-547` (quoted §2.1/Q5), composed with the skew rule
(`spec:576-578`: re-anchored remaining clamped to [0, original remaining]) and the
restart-(ii) refill semantics (`spec:524-526`).

Analysis, carefully separated into the three tasking sub-questions:

- **Dimensions/domain.** `m_c` is a monotonic-clock value at the most-recent stamp time
  of class *c*; `clamp(elapsed wall, …)` is a duration; their sum is a value in the
  *pre-restart monotonic scale*. `virtual-now₀` is used as the initial value of the
  virtual clock against which pre-restart virtual stamps compare (`spec:547-552`), and
  the floor is `last_virtual` in that same scale. The formula is therefore dimensionally
  coherent **only if** the pre-restart virtual scale is the pre-restart monotonic scale
  (virtual ≡ monotonic 1:1 between engagements, same origin). The spec never states
  that equivalence or any offset conversion — I5.2′ makes monotonic the source for
  TTLs/leases/refill (`spec:511-512`) and I5.2′′ says the virtual domain is "re-anchored
  at engagement from the wall pairs of (a)" (`spec:531-532`), but the initial-engagement
  definition of the virtual scale (from what origin, advancing how) is nowhere stated.
  An implementer who initializes virtual from wall time, or advances virtual by a
  scaled/tick source, computes candidates in a different domain than the floor and
  stored M7 stamps. Missing condition, §4/Q5.
- **Refill class: "original remaining duration" undefined.** Electing-(i) classes are
  the planner-owned stamp classes of `spec:519-521`: trigger TTLs *and refill
  timestamps*. For a TTL stamp, original remaining (TTL minus age at stamp) is
  well-defined. For a refill stamp — a bucket timestamp (`spec:525`) — there is no
  remaining-duration quantity defined anywhere in the spec: bucket parameters
  (capacity, refill interval, time-to-next-token at stamp time) are not declared,
  durably recorded (I10.1′ lists counters, `spec:1009-1010`, not bucket parameters),
  or named in the candidate clause. The candidate for the refill class is therefore
  not computable as written for a deployment electing (i) for refill, and different
  implementer inventions (time-to-next-token, time-to-full, declared interval) give
  different minima. (Safety is partially protected — see floor below — but the
  formula's upper clamp, its only guard against a forward wall step inflating
  `virtual-now₀` for a sole electing-(i) class, is exactly the undefined term.)
  Missing condition, §4/Q5.
- **Floor vs minimum: never-early holds, "delay-only" does not.** Let `D_s` be a
  stamp's pre-restart virtual due time (stamp time + original remaining, in the virtual
  scale) and suppose the domain equivalence above. `candidate_c` for a TTL class is
  `min(elapsed, R_c)` added to the stamp's virtual time: when `elapsed < R_c` it is an
  estimate of *now*; when `elapsed ≥ R_c` it saturates at that stamp's due time `D_c`.
  The parenthetical claims disagreement is "delay-only". With the floor,
  `virtual-now₀ = max(min_c candidate_c, last_virtual)`: if the minimum candidate comes
  from class *c\** and `last_virtual > candidate_{c*}`, `now₀` is advanced *past*
  class *c\**'s candidate — that class's stamps are then treated as less remaining
  than its wall pair supports, i.e. they fire earlier than the candidate-derived
  schedule, contradicting "delay-only" for the minimum class. However, this is **not**
  early relative to any stamp's virtual due time: `last_virtual` is a value the
  pre-restart virtual clock actually reached (durable, updated at each advance,
  `spec:537-538`), so every stamp with `D_s ≤ last_virtual` was already due before the
  crash, and every stamp with `D_s > last_virtual` still fires only when virtual time
  reaches `D_s > now₀`. The floor can therefore never fire a stamp before its
  pre-restart virtual due time — *provided* `last_virtual` is validated (the
  floor-validation restart clause, `spec:543-545`, covers exactly this) and the domain
  equivalence holds. So: the safety claim survives under two unstated conditions, and
  the "delay-only…never early" parenthetical misstates the floor case (floor-dominated,
  not delay-only, for the minimum class — still not early vs `D_s`). Two smaller
  undefined cases ride along: a class with no stamp pair yet contributes no candidate
  (unstated — is the minimum over an empty set, and what is `now₀` if *no* class
  contributes? presumably the floor; unstated), and a sole electing-(i) refill class
  (above). Missing condition, §4/Q5.

### 3.5 No-mapping declarer: elected and landed; trust scope unstated

Round-7 addition: `spec:359-365`. The tasking question — planner validates against
what? — has no answer in the spec. Engagement validation is defined exactly once, for
slot arithmetic (I3.1′, `spec:272-275`); no clause states that the planner validates
no-mapping declarations against anything, and under U9's unresolved state
(`spec:1083`) there is in any case no entitlement surface to validate against: a
no-mapping declaration is by construction a negative assertion ("this payload class/
scope has no entitlement concept") that only the declaring host can vouch for. The
spec *does* state host-honesty scope in the two adjacent places — executor reporting
(I3.3′: "Host honesty … planner cannot detect under-reporting", `spec:302-304`) and
session fencing (I4.3′ trust scope, `spec:442-446`) — but the no-mapping declaration,
the one host assertion that disables a security predicate (vacuous-true) and is then
made immutable per session, carries no trust sentence. The consequence of a false
declaration (host declares no-mapping for an entitlement-bearing class; predicate
vacuous for every session created under it, prospectively until amended) is therefore
neither stated as accepted host trust nor fenced. This is a one-sentence omission, not a
design hole — host-as-declarer is the only performable reading — but a spec that states
trust scope for byte metering must state it for entitlement disabling. Missing
condition, §4/Q4. (Amendment actor rides along: "a mapping added later" (`spec:361`)
presupposes a mid-session amendment path — who records it, and that it is effective
for sessions created after its durable recording — unstated; the §4/Q4 sentence covers
both.)

### 3.6 Handle-less stamp: alternative landed; atomic sampling mismatch unnamed

Round-7 addition: `spec:124-127`. The finisher sampling surface is specified as an
*atomic* observation "(owning query snapshot, scope stamp) — via a single
snapshot-scoped read, never two separate reads" (`spec:119-122`), and frozen M1's only
scoped read returns exactly that pair with the stamp being the M5 scope generation
(`snapshot_scoped`, `query/mod.rs:494-496`: `(inner.state.clone(),
inner.scope_generation)`; the scoped machinery stamps every publication with the M5
handle's durable generation, `spine.rs:777-779`, `835-838`). For a handle-less
registration the equality target is now "the declared stamp source's current value"
(`spec:125-127`), where the declared source is a host-declared input of I5.3′
(`spec:591-592`) — an external value, not an M1 field. Two compositions are unnamed:
(i) *atomicity* — reading an external declared source is a second read outside the
snapshot-scoped read, so "never two separate reads" cannot hold for handle-less unless
the new sampling surface itself samples the declared source inside the same atomic
observation (performable as new work, but the obligation must be stated on the surface,
including what kind of source is admissible at registration: accessor? latched value?);
(ii) *mismatch disposition* — a surface built on `snapshot_scoped` returns the M5
stamp (0 for unscoped/legacy prep, `query/mod.rs:491-493`): if the declared source's
value and the M1 stamp disagree, which is authoritative, and is a registration whose
declared source the surface cannot sample atomically refused typed at registration (as
I5.3′ already refuses undeclared handle-less presentations, `spec:593-594`) or does it
simply never satisfy evidence (a liveness cliff identical in shape to §3.5's)? The
spec states neither. Safety is fail-closed either way (evidence refuses), so this is
missing-condition, not failure. §4/Q5.

### 3.7 Handle-less validity binding: derivation covers the scope set; no advance trigger exists, trailing sentences contradict

Round-7 addition: `spec:1028-1034`. Tasking sub-questions, in order:

- **Advance-time derivation covers handle-less scopes: yes.** The elected derivation
  reads "the registered `validity_scope`s of live planner fetch works" from durable
  plan state / the handed store read (`spec:1041-1045`), which includes handle-less
  scope-identity strings exactly as registered. Set membership is not the gap.
  *(The derivation sentence should say so explicitly — "including handle-less
  scope-identity strings" — one clause; §4/Q10.)*
- **When does validity advance for a handle-less scope? Nowhere stated — and the only
  stated triggers can never occur.** The bridge's advance triggers are M5 `switch`
  (advance outgoing before `begin_scope`) and M5 `clear` (advance every namespace
  before `clear_scope`) (`spec:1017-1024`). A handle-less scope-identity has, by
  construction, no `begin_scope`/`clear_scope` pair: its lifecycle event is the
  host-declared presentation/retirement of I5.3′ (new identity+stamp fires,
  `spec:593-594`). No clause interposes a planner advance of the outgoing
  handle-less `validity_scope` at that event, and the typed-refusal surface (the
  "switch/clear orchestration entry that interposes before
  `begin_scope`/`clear_scope`", `spec:1048-1050`) has no handle-less counterpart entry
  to return through. Partial backstop exists — the substituted stamp-source currency
  check at claim/chunk/finish (`spec:1030-1032`) can refuse stale-identity work — but
  M7's own `StaleValidity` claim gate never fires for the retired identity, validity
  generations for retired handle-less strings never advance, and the refusal clause
  ("a registered scope that does not equal its M5 namespace … typed refusal",
  `spec:1046-1047`) literally refuses the handle-less case it should govern. Missing
  condition, §4/Q10.
- **Trailing currency sentence (§2.2 item 3).** "The planner checks M5 handle currency
  (namespace + M5 durable generation + owner_epoch) at registration, claim, each chunk
  commit, and finish" (`spec:1055-1057`) must be conformed per presentation kind, or
  handle-less registrations fail the bridge at finish despite the binding paragraph.

### 3.8 Step (0) ≡ (0b) alias: consistent everywhere it is cited

Round-7 addition: `spec:988` (quoted §2.1/Q10). Remaining "step (0)" citations:
I5.4′ duties (`spec:618` "(I8.2′ step (0))") and turn order (`spec:629`); I8.2′
mechanism (`spec:831` "gains step (0)", `843` delegated carve-out, `845` non-blocking
sentence) and boot discharge (`spec:852-859`, including the quoted "(step (0) first)");
I10.1′ boot order (`spec:976-977`). The alias definition expressly scopes itself to
"I8.2′/I5.4′" — covering every citation in those two clauses — and I10.1′'s citations
sit in the same sentence as its own "(step (0b), I8.2′)" gloss (`spec:975`), so no
reader resolution is left ambiguous. The deleted lead sentence's "step (0)'s claims"
is gone (§2.1); I9.1′ and I10.2′ use (0b)/(0a) directly (`spec:913-914`, `990-994`).
**Holds.** Housekeeping only: extend the alias enumeration to I10.1′ so the definition
covers the discharge sentence in the boot clause that defines execution order.

### 3.9 New frozen-semantics misstatements in round-7 text

1. **"Validated against G at engagement, I3.1′"** (`spec:734-735`): I3.1′ validates
   floors against G only (`spec:272-275`); no (b)-charge validation exists in its home
   clause. Assertion without a rule — §3.1.
2. **Token polling "via a named polling surface" counted nowhere** (§3.2): the
   frozen-compat paragraph's closed enumeration (`spec:187-198`) is falsified by
   I1.1′'s own "distinct from the finisher activation record" (`spec:67-68`).
3. **Anchor enumeration "cancel occurrence works"** (`spec:626-627`) stated
   unconditionally against a frozen `cancel_work` that refuses anchors and
   live-attempt works (§3.3) — performable in the common case, mis-stated as total.
4. Everything else newly asserted about frozen code in round 7 verified accurate:
   bump sites (`query/mod.rs:467`, `639`, `766-770`), scoped-reset reachability
   (`spine.rs:304-310`, `379`, `426`, `448`), anchor never-claimed
   (`lifecycle/mod.rs:1145-1147`), occurrence shape (`:2637`, `2651`, `2676`),
   per-series materialization (`:2581-2692`), `works()`/`attempts()` enumeration
   (`:602-604`), `advance_validity_generation` on any string (`:924-932`, cited at
   `spec:1051-1052`), bootstrap epoch/synchronous `fetch_remote`/sole readiness
   reporting (`spine.rs:763-845`).

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds-with-missing-condition

> **I1.1′ (amended, attributable bumps)** … where attributable bumps are those of claimed
> arms for that query and of bootstrap epochs inside the I7.1′ window, **and expected
> bumps — scoped resets (scope switch/clear/adoption) and local-baseline reloads,
> which also bump the load generation — are not violations: the planner re-baselines
> its per-query token sample after any scope transition it performs or observes, and
> records a violation only for a token delta in a polling interval containing no
> attributable or expected source; a foreign bump coalesced into an interval with an
> attributable/expected source is masked by the delta observation (stated limitation;
> per-attempt evidence is still refused by I1.2′′'s token-current check)**; any other
> bump is recorded as an I1.1′ violation … Remainder unchanged.
>
> **Frozen compatibility (amended):** "Exceptions admitted as new work: the I1.2′′
> finisher sampling surface (M1-additive), **the I1.1′ per-query current-token polling
> surface (M1-additive, distinct from the finisher activation record)**, I7.1′ election
> (a)(ii) if elected (M5 change), and I5.1′ election (a) if elected (new M6 view)." …
> "**Four** surfaces this module needs do not exist in frozen code …: (i) the finisher
> sampling surface of I1.2′′, **(ii) the token-polling surface of I1.1′**, (iii) a
> bootstrap snapshot filter if I7.1′ election (a) is implemented spine-side (Q7), and
> **(iv)** an entitlement probe/observation surface (I5.1′)."

> **I5.4′/I1.1′ (amended, anchor enumeration surface and disposition)** … anchor/
> occurrence enumeration (**by `works()` enumeration via the handed `LifecycleStore`
> transact read (I9.1′), compared against durable plan registrations; cadence declared
> at engagement**; disposition: cancel occurrence works, record violation — **with
> this frozen limit stated: `cancel_work` performs on a `Registered` occurrence with
> no live attempt, refuses a live-claimed occurrence (fallback per I8.2′ steps
> (1)–(3) applies) and refuses the anchor itself, which therefore stands and may
> re-materialize; enumeration repeats at cadence and detection lag is bounded by that
> cadence**) … Remainder unchanged.

### Q2 — holds

No correction.

### Q3 — holds

No correction. ((b)-charge validation and the host-release point are added to I3.1′ by
the Q7 correction below; Q3 metering itself requires nothing.)

### Q4 — holds-with-missing-condition

> **I4.2′ (amended, no-mapping trust scope)** … **The planner validates a no-mapping
> declaration against nothing — no surface exists against which to validate it (U9) —
> and the declaration is therefore a trusted host assertion within the host-honesty
> scope (cf. I3.3′): a false declaration that disables the predicate for an
> entitlement-bearing class is a host/deployment fault, effective prospectively as
> above. A later mapping is recorded by the host in durable plan state and applies
> only to sessions created after that recording.** Remainder unchanged.

### Q5 — holds-with-missing-condition

> **I5.2′′ (amended, continuity candidate domain, refill remaining, floor claim)** …
> **For each electing-(i) class with at least one durable stamp pair, *m_c* is that
> class's most-recent stamp time expressed in the pre-restart virtual domain (the
> virtual clock advances 1:1 with the monotonic source between engagements; the
> initial-engagement virtual origin is declared with the clock discipline), and the
> candidate is *m_c + clamp(elapsed wall since that class's most-recent stamp pair, 0,
> R_c)*, where *R_c* is that stamp's original remaining duration at stamp time
> (trigger TTL: TTL minus age; refill timestamp: time from stamp to next token due
> under the declared bucket parameters, which are durable plan state with the
> registration). Classes with no stamp pair contribute no candidate; if no class
> contributes, virtual-now₀ is the floor. Virtual-now₀ is max(floor, minimum
> candidate): the floor is a virtual value actually reached pre-restart (validated as
> below), so floor-dominated now₀ cannot fire any stamp before its pre-restart virtual
> due time, although it may advance the minimum candidate's class past its candidate
> (disagreement is delay-only below the floor and floor-dominated above it, never
> early against virtual due times); if the floor itself cannot be validated the
> engagement restarts the affected classes under (ii).** Remainder unchanged.

> **I1.2′′ (amended, handle-less atomic sampling)** … **For handle-less registrations
> the finisher sampling surface must return the declared stamp source's current value
> atomically with the snapshot in the same single read (the declared source is
> admissible at registration only as a value the surface samples atomically); a surface
> returning only the M5 scope stamp does not discharge a handle-less registration,
> whose registration is refused typed unless its declared source is so sampleable.
> The predicate compares the declared source's value only; disagreement between the
> M1 scope stamp and the declared value is not itself evidence-equality.** Remainder
> unchanged.

### Q6 — holds

No correction. (Waiter attach/disposition for (b) plan registrations is stated in the
Q7 correction.)

### Q7 — holds-with-missing-condition

> **I7.1′ (amended, election-(b) compositions)** … Election (b) works are planner
> registrations whose trigger is bootstrap entry, declared at engagement with their
> budget charge (inside G accounting, outside loop admission); the (b) work is not
> created as a claimable M7 obligation; its registration is planner plan state whose
> trigger is bootstrap entry, its evidence is the bootstrap epoch activation record
> sampled post-return per I7.1′′, and the host finisher records completion (or failure)
> in the plan store at `BootstrapOutcome` receipt — no claim, no `finish_attempt_at`,
> no second fetch. **More precisely: (i) the `BootstrapOutcome` mapping decides
> completion/failure — every outcome other than `Ready` (`Blocked|Failed|DroppedStale|
> DroppedMismatch`, and `Degraded` for the remote section) never completes a (b)
> registration on sampling alone, a `Ready` local baseline notwithstanding; sampling
> is the evidence record for a `Ready` outcome only. This is the sole I1.2′′
> carve-out for (b) registrations (no claim-sampled sequence, no `finish_attempt_at`
> limb), stated here as the amendment I1.2′′ incorporates by reference; host plan-store
> completion recording is not `baseline_loaded`/`reconcile_*` reporting (I7.4′: the
> spine remains sole reporter of those, inside `bootstrap()`). (ii) Episode: the (b)
> registration owns an episode pointer with no works-per-episode ledger entry (no
> work); recovery reconciliation takes the plan count as authority for (b) attempts
> (M7 history count is zero by construction); a recorded (b) failure consumes one
> episode attempt (I9.3′(b), host-reported limb) and the planner re-drives the fetch
> as ordinary work under the same episode unless episode policy terminalizes; a crash
> before any durable outcome recording consumes nothing, and the next boot's
> `bootstrap()` re-entry (boot sequence, not a planner second fetch) re-fires the (b)
> trigger. (iii) Waiters may attach to a (b) plan registration per the I6.2′ durability
> table (effective-class accounting is plan-store only until bootstrap returns);
> success satisfies attached waiters via the evidence record, failure converts the
> execution to the ordinary re-drive in (ii) for those waiters; an empty durable waiter
> set pauses/cancels the plan registration itself per Q8. (iv) Cancellation/deadline
> for (b) is a plan-store tombstone on the registration (no work exists to
> `cancel_work`); the host finisher checks the tombstone at outcome receipt and
> records `Cancelled`, never completion, for a tombstoned registration; a hung
> synchronous `bootstrap()` cannot be cancelled before it returns (charge holds,
> presentation deadline per I7.3′), and the tombstone takes effect at that recording.
> Budget charge/release for (b): charged by the planner at engagement (validated
> against G at engagement, I3.1′), released by the host finisher's outcome recording
> at bootstrap return (success or failure; the planner loop reconciles on its first
> turn); a hung `bootstrap()` holds the charge (I7.3′ expiry does not release it).
> **The host recording is a single plan-store transaction keyed by the (b)
> registration id (idempotent; performed on the boot sequence before the planner
> loop's first turn, the only window with no concurrent planner writer; a second
> recording for the same key refused), and first-turn reconciliation reads the
> recording — it never re-applies a release the recording already made, and releases
> exactly once if the recording is absent.** Remainder unchanged.
>
> **I3.1′ (amended, home propagation)** … Planner engagement validates the declaration:
> G must be ≥ sum of non-borrowable reserved floors (I2.3′); **declared I7.1′(b)
> charges are validated at engagement: sum of (b) charges plus reserved floors ≤ G
> (and per-class caps where declared); a violating declaration is rejected typed** …
> Planner slot release happens exactly at the `finish_attempt` outcome recording for
> ordinary work (or delegated terminal sync), at the planner loop's `expire_claims`
> recording for expired arms …, **or, for I7.1′(b) plan registrations, at the host
> finisher's outcome recording (I7.1′ mechanics (iv) and charge/release paragraph;
> planner loop reconciles idempotently on its first turn)**; not at executor pause
> signals … Remainder unchanged.

### Q8 — holds

No correction. (Tombstone-on-plan-registration for (b) is stated in the Q7 correction;
Q8's mechanism for M7 works is complete, and step (0) citations are consistently
aliased per §3.8.)

### Q9 — holds

No correction. ((b)-failure episode consumption is elected in the Q7 correction,
item (ii), as an I9.3′(b) host-reported limb; Q9's taxonomy for M7 attempts stands.)

### Q10 — holds-with-missing-condition

> **I10.3′ (amended, handle-less advance trigger and conformed trailing sentences)** …
> Advance-time derivation: at advance time the advancing actor derives the scope set
> from durable plan state (the registered `validity_scope`s of live planner fetch
> works — **including handle-less scope-identity strings** — reader elected here: the
> planner performs the advance as an engagement duty, deriving liveness from the
> handed `LifecycleStore` read (I9.1′)); a registered scope that does not equal its
> M5 namespace **(handle-presented)**, or a namespace with registered works missing
> from the advance set, is a typed refusal returned by the switch/clear orchestration
> entry that interposes before `begin_scope`/`clear_scope` (error kind declared in
> the endpoint declaration)**, never a silent advance of an unregistered string …
> **For handle-less scopes there is no `begin_scope`/`clear_scope` pair: the planner
> advances a handle-less `validity_scope` when the host declares that scope-identity
> retired or replaced (new identity+stamp presented per I5.3′), before the new
> identity fires and before any claim under it; the typed refusal for a failed
> handle-less advance is returned by the activation-presentation entry (planner latch
> evaluation) before the new identity is accepted.** … The planner checks M5 handle
> currency (namespace + M5 durable generation + owner_epoch) at registration, claim,
> each chunk commit, and finish **(handle-presented registrations); for handle-less
> registrations it checks declared stamp-source currency in substitution, at the same
> points**; plan state for fenced handles is purged/retired per elected policy …
> Remainder unchanged.
>
> **Housekeeping:** extend the I10.2′ alias to read ""step (0)" in
> I8.2′/I5.4′**/I10.1′** ≡ step (0b) here"; qualify `spec:496` as "**M6
> RecordScope** generation rotation".

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision round; minimal
remaining set (5 items, no settled election reopened — every item names a surface,
defines a term, adds an expected-source list, or states a trust/fencing rule for a
round-7 addition; none redesigns anything):**

1. **Detection surfaces completed** — token-polling expected-bump sources (scoped
   resets, local reloads), re-baselining duty, and delta-masking limitation; frozen-
   compat enumeration corrected to four surfaces; anchor enumeration given its
   `works()` surface, baseline, and frozen-limit disposition (anchor stands,
   live-occurrence fallback). (§3.2, §3.3)
2. **Continuity candidate made computable** — virtual≡monotonic domain equivalence and
   initial origin stated; refill `R_c` defined (time-to-next-token under durable
   bucket parameters); no-stamp-pair and no-candidate cases defined; "delay-only"
   corrected to the floor-dominated reading with its never-early-vs-virtual-due-time
   basis. (§3.4)
3. **Handle-less completion finished** — finisher sampling surface must sample the
   declared stamp source atomically (typed refusal otherwise); planner advance
   trigger at host-declared handle-less retirement/replacement with its refusal entry;
   refusal/currency trailing sentences conformed per presentation kind. (§3.6, §3.7)
4. **Election-(b) presuppositions discharged** — outcome-decides-completion precedence
   and the I1.2′′ carve-out; episode-pointer-without-work accounting and (b)-failure
   consumption; waiter attach/disposition for plan registrations; plan-store tombstone
   cancellation checked at outcome receipt; host counter-write transaction,
   idempotency key, and exactly-once first-turn reconciliation; I3.1′ home propagation
   (charge validation sum, third release point). (§3.1)
5. **Trust scope stated where a predicate is disabled** — no-mapping declarations are
   trusted host assertions validated against nothing, with the amendment-recording
   rule. (§3.5)

**What holds and must not be reopened in round 8:** I1.1′ sole-claimer core, remote-
refresh prohibition, token-polling duty with evidence-refusal/foreign-publication-
stands disposition, and periodic governance incl. `periodic = None` validation and
planner-loop re-emission; I5.4′ exhaustive duty list now including both new duties and
the deleted lead sentence; I1.2′/I1.2′′ evidence core incl. the handle-less stamp
alternative as a rule; I1.3′ planner-owned graph; all of Q2; I3.1′–I3.4′ including
rollback metering (Q7's I3.1′ touch-up adds, never subtracts); I4.1′ session machine,
I4.2′ manifest/integrity/per-arm revalidation, vacuous-true rule with host declarer,
prospective-only flip and no-poll-term, I4.3′ purge order/two-write/sentinel-stranded/
scoped-adoption/delegated-exemption/`session_blob` naming, I4.4′ veto; I5.1′ probe/U9
core with the no-mapping exception now consistent in §11, I5.2′′ owner classing,
call-site translation, restart-(ii) per-type semantics, candidate/minimum/floor
construction as elected (item 2 defines its terms, does not change its shape),
minting/atomicity/restore-acts machinery, I5.3′ latch core, handle-less latch
presentation, and durable latch state in I10.1′; I6.1′–I6.3′; I7.1′ wire-bytes election,
residue disposition, election-(b) not-created reading with planner-charge/host-release/
hung-holds charge lifecycle, I7.1′′, I7.2′ empty-critical reading, I7.3′ uniform entry
start, I7.4′ sole-reporter rule; I8.2′ tombstone ordering/fallback/delegated carve-out/
boot discharge, I8.3′; I9.1′ episode keying/store-port election/handle-sharing/
outcome filter/ordering, I9.2′, I9.3′ taxonomy; I10.1′ durable contents (incl.
last-virtual, no-mapping declarations, latch state) and boot order, I10.2′ numbering≠
execution order with (0)≡(0b) alias and claims-after-(0b)–(2) gate, I10.3′
outgoing/clear direction, identity mapping, handle-less binding rule, planner-reader
election, typed refusal surface for M5-presented scopes. Round 7 landed every audit-6
sentence in its home clause; round 8 is a definitions-and-dispositions pass over five
seams, not a redesign.
