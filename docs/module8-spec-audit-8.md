# Module 8 Specification — Adversarial Audit 8

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 8,
spec-audit-1 … spec-audit-7 corrections folded in). **Method:** contract-level only, as in
audits 1–7: every audit-7 §4 required correction was quoted in its round-8 home clause and
checked for full-strength landing and cross-clause propagation (§2); only round-8 additions
and their compositions were then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit7:`; the spine file
is `composition/spine.rs` in the frozen tree), the frozen contracts
`docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,…,spec-audit-7}.md`. The settled core of
audits 1–7 is not re-litigated. Nothing was edited except this file; the specification was
not modified.

**Headline:** round 8 lands every audit-7 §4 correction in its home clause — most verbatim,
including the frozen-compatibility renumbering to four surfaces, the I10.3′ trailing-sentence
conformance, and the two housekeeping items (alias extended to I10.1′, `M6 RecordScope`
qualified). **No question fails outright.** Three of the seven round-8 compositions put to
this pass hold as written: crash-before-recording re-fire (stated disposition, §3.3), anchor
first-enumeration lag (bounded by the stated cadence, §3.6), and token-polling re-baselining
across the boot-time adoption reset (expected/attributable interval rule plus boot order,
§3.7). Four do not discharge: the (b) tombstone has no named writer in the only window that
matters (§3.1); the mixed (b)+ordinary episode breaks I9.1′'s `max(plan, history)`
reconciliation in the crash window it was built to close, and re-drive ledger entry creation
is unstated (§3.2); the continuity candidate's inputs (`m_c` in the virtual domain, refill
`R_c` under bucket parameters) are not durably recorded in a form that survives a parameter
amendment or an epoch change (§3.4); and handle-less replacement does not state overlap
semantics or that a refused presentation leaves the predecessor's works running (§3.5).
**Not stable for implementation design; one further text-only round (§5) closes the set
without reopening any settled election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds** | Expected-bump sources, re-baselining, delta-masking, four-surface frozen-compat, and anchor enumeration surface/baseline/frozen-limit all landed at full strength; boot-order token composition and first-enumeration lag hold (§3.6, §3.7). |
| Q2 Classes/ordering | **holds** | Unchanged; audit-7 required no Q2 correction. |
| Q3 Budgets | **holds** | (b)-charge validation sum and third release point landed in I3.1′ home. Mixed-episode consumption is charged to Q7/Q9 (§3.2), not Q3 metering. |
| Q4 Bulk sessions | **holds** | No-mapping trust scope landed verbatim; no round-8 Q4 addition falsified. |
| Q5 Triggers/clock | **holds-with-missing-condition** | Continuity domain/`R_c`/floor text landed verbatim; per-stamp virtual value and at-stamp-time `R_c`/bucket snapshot are not in the durable record, so an amended parameter set retroactively rewrites an outstanding refill stamp's clamp (§3.4). |
| Q6 Coalescing | **holds** | (b) waiter attach/disposition landed in I7.1′(iii); core unchanged. |
| Q7 Critical path | **holds-with-missing-condition** | (b) compositions (i)–(iv), host recording transaction, and re-fire disposition all landed; the (iv) tombstone's writer in the bootstrap window is unnamed and contradicts the sole-writer rationale (§3.1), and (ii) re-drive composition breaks episode reconciliation (§3.2). |
| Q8 Cancellation | **holds** | M7-work mechanism (tombstone order, boot discharge, fallback) unchanged and complete. (b)-registration tombstone writing is charged to Q7 (§3.1), as in audit-7. |
| Q9 Failure/retry | **holds-with-missing-condition** | Ordinary-episode accounting unchanged. For a mixed (b)+re-drive episode, `max(plan, history)` counts disjoint sets and resurrects one budget unit in the M7-finish/plan-increment crash window; ledger entry creation at re-drive is unstated (§3.2). |
| Q10 Durability | **holds-with-missing-condition** | Handle-less derivation/advance/refusal/currency all landed verbatim. Overlap of two live handle-less identities and refusal-continuation for the predecessor are unstated (§3.5); stamp-record contents for §3.4 also land here (I10.1′ list). |

## 2. Job 1 — Verification of audit-7 §4 corrections

"Full" = audit-7 §4 required text present verbatim or stronger, in its home clause.
Line citations are `spec:` = round-8 spec.

### 2.1 Per-correction landing (quoted from round-8 spec)

**Q1 — I1.1′ expected-bump sources, re-baselining, delta-masking limitation: Full.**
Landed `spec:70-80` verbatim against audit-7 §4/Q1 (first block): "**and expected
bumps — scoped resets (scope switch/clear/adoption) and local-baseline reloads, which
also bump the load generation — are not violations: the planner re-baselines its
per-query token sample after any scope transition it performs or observes, and records
a violation only for a token delta in a polling interval containing no attributable or
expected source; a foreign bump coalesced into an interval with an
attributable/expected source is masked by the delta observation (stated limitation;
per-attempt evidence is still refused by I1.2′′'s token-current check)**". Scoped
resets, local reloads, re-baselining duty, delta-only recording rule, and masking
limitation with the I1.2′′ backstop are all present. (Composition across boot order
falsified/tested in §3.7 — holds there.)

**Q1 — Frozen compatibility, four surfaces (polling surface admitted, enumeration
renumbered): Full.**
Landed `spec:206-213`: "**Exceptions admitted as new work**: the I1.2′′ finisher
sampling surface (M1-additive), **the I1.1′ per-query current-token polling surface
(M1-additive, distinct from the finisher activation record)**, I7.1′ election (a)(ii)
if elected (M5 change), and I5.1′ election (a) if elected (new M6 view)." And
`spec:215-220`: "**Four** surfaces this module needs do not exist in frozen code and
are named as new work, not consumption: (i) the finisher sampling surface of I1.2′′,
**(ii) the token-polling surface of I1.1′**, (iii) a bootstrap snapshot filter if I7.1′
election (a) is implemented spine-side (Q7), and **(iv)** an entitlement
probe/observation surface (I5.1′)." The singular "beyond the named sampling surface"
of round 7 is gone (`spec:212-213` now reads "beyond the named sampling/polling
surfaces"). Polling admitted as a distinct exception, count corrected three→four,
enumeration renumbered (ii)/(iv) exactly as prescribed.

**Q1/Q5 — I5.4′ anchor enumeration (works() via handed store, baseline = durable plan
registrations, frozen-limit disposition incl. anchor stands + live-occurrence I8.2′
fallback): Full.**
Landed `spec:677-687` verbatim against audit-7 §4/Q1: "anchor/occurrence enumeration
(I1.1′; **by `works()` enumeration via the handed `LifecycleStore` transact read
(I9.1′), compared against durable plan registrations; cadence declared at engagement**;
disposition: cancel occurrence works, record violation — **with this frozen limit
stated: `cancel_work` performs on a `Registered` occurrence with no live attempt,
refuses a live-claimed occurrence (fallback per I8.2′ steps (1)–(3) applies) and
refuses the anchor itself, which therefore stands and may re-materialize; enumeration
repeats at cadence and detection lag is bounded by that cadence**)". Surface, baseline,
cadence locus, frozen limit, anchor residue, fallback citation, and lag bound all
present. Frozen facts re-verified: `works()`/`attempts()` on the store port
(`lifecycle/mod.rs:603-604`); `cancel_work` refuses anchors (`:2758-2760`) and
live-attempt works (`:2764-2770`), performs on `Registered` no-attempt works.
(Falsified/tested only on first-enumeration timing: §3.6 — holds.)

**Q4 — I4.2′ no-mapping trust scope + amendment recording: Full.**
Landed `spec:392-400` verbatim against audit-7 §4/Q4: "**The planner validates a
no-mapping declaration against nothing — no surface exists against which to validate
it (U9) — and the declaration is therefore a trusted host assertion within the
host-honesty scope (cf. I3.3′): a false declaration that disables the predicate for an
entitlement-bearing class is a host/deployment fault, effective prospectively as
above. A later mapping is recorded by the host in durable plan state and applies only
to sessions created after that recording.**" Validates-against-nothing, trusted-host
scope with the I3.3′ cross-reference, false-declaration consequence, and the recording
actor for later mappings are all stated.

**Q5 — I5.2′′ continuity (m_c virtual domain + 1:1 + initial origin declared, R_c per
class incl. refill time-to-next-token under durable bucket params, no-pair/no-candidate
cases, floor-dominated never-early-vs-virtual-due-time claim): Full textually.**
Landed `spec:571-596` verbatim against audit-7 §4/Q5: "**For each electing-(i) class
with at least one durable stamp pair, *m_c* is that class's most-recent stamp time
expressed in the pre-restart virtual domain (the virtual clock advances 1:1 with the
monotonic source between engagements; the initial-engagement virtual origin is
declared with the clock discipline), and the candidate is *m_c + clamp(elapsed wall
since that class's most-recent stamp pair, 0, R_c)*, where *R_c* is that stamp's
original remaining duration at stamp time (trigger TTL: TTL minus age; refill
timestamp: time from stamp to next token due under the declared bucket parameters,
which are durable plan state with the registration). Classes with no stamp pair
contribute no candidate; if no class contributes, virtual-now₀ is the floor.
Virtual-now₀ is max(floor, minimum candidate): the floor is a virtual value actually
reached pre-restart (validated as below), so floor-dominated now₀ cannot fire any
stamp before its pre-restart virtual due time, although it may advance the minimum
candidate's class past its candidate (disagreement is delay-only below the floor and
floor-dominated above it, never early against virtual due times); if the floor itself
cannot be validated the engagement restarts the affected classes under (ii).**"
Domain equivalence, initial origin, both `R_c` definitions, no-pair and
no-candidate cases, and the corrected floor claim are all present.
(Falsified on the formula's inputs, not its shape: §3.4 — audit-7's prescription,
landed verbatim, presupposes a durable stamp record the round-8 text never lists.)

**Q5 — I1.2′′ handle-less atomic sampling: Full.**
Landed `spec:137-146` verbatim against audit-7 §4/Q5: "**For handle-less registrations
the finisher sampling surface must return the declared stamp source's current value
atomically with the snapshot in the same single read (the declared source is admissible
at registration only as a value the surface samples atomically); a surface returning
only the M5 scope stamp does not discharge a handle-less registration, whose
registration is refused typed unless its declared source is so sampleable. The
predicate compares the declared source's value only; disagreement between the M1
scope stamp and the declared value is not itself evidence-equality.**" Atomicity
obligation on the surface, admissibility condition at registration, typed refusal,
sole-authority for the declared value, and the non-equality of M1-stamp disagreement
are all stated.

**Q7 — I7.1′(b)(i) outcome-decides + sole I1.2′′ carve-out + I7.4′ distinction: Full.**
Landed `spec:793-804` verbatim against audit-7 §4/Q7(i): "(i) the `BootstrapOutcome`
mapping decides completion/failure — every outcome other than `Ready`
(`Blocked|Failed|DroppedStale|DroppedMismatch`, and `Degraded` for the remote
section) never completes a (b) registration on sampling alone, a `Ready` local
baseline notwithstanding; sampling is the evidence record for a `Ready` outcome only.
This is the sole I1.2′′ carve-out for (b) registrations (no claim-sampled sequence, no
`finish_attempt_at` limb), stated here as the amendment I1.2′′ incorporates by
reference; host plan-store completion recording is not
`baseline_loaded`/`reconcile_*` reporting (I7.4′: the spine remains sole reporter of
those, inside `bootstrap()`)." Frozen check: the spine performs exactly those
readiness reports inside `bootstrap()` before any outcome exists (`spine.rs:783-845`),
so the distinction is accurate. (Falsified further only via (ii)/(iv) compositions:
§3.1, §3.2.)

**Q7 — I7.1′(b)(ii) episode pointer without work + plan-count authority + failure
consumption + re-drive + crash-before-recording: Full in home clause.**
Landed `spec:805-815` verbatim against audit-7 §4/Q7(ii): "(ii) Episode: the (b)
registration owns an episode pointer with no works-per-episode ledger entry (no work);
recovery reconciliation takes the plan count as authority for (b) attempts (M7 history
count is zero by construction); a recorded (b) failure consumes one episode attempt
(I9.3′(b), host-reported limb) and the planner re-drives the fetch as ordinary work
under the same episode unless episode policy terminalizes; a crash before any durable
outcome recording consumes nothing, and the next boot's `bootstrap()` re-entry (boot
sequence, not a planner second fetch) re-fires the (b) trigger." Pointer-without-work,
plan-count authority, host-reported consumption, same-episode re-drive, and the
crash-before-recording disposition are all stated. (Falsified on the re-drive
composition with I9.1′: §3.2. The re-fire half holds: §3.3.)

**Q7 — I7.1′(b)(iii) waiters on plan registrations: Full.**
Landed `spec:815-821` verbatim against audit-7 §4/Q7(iii): "(iii) Waiters may attach
to a (b) plan registration per the I6.2′ durability table (effective-class accounting
is plan-store only until bootstrap returns); success satisfies attached waiters via
the evidence record, failure converts the execution to the ordinary re-drive in (ii)
for those waiters; an empty durable waiter set pauses/cancels the plan registration
itself per Q8." Attachability during bootstrap, plan-store-only accounting, success
and failure dispositions for waiters, and the empty-set rule are all stated.

**Q7 — I7.1′(b)(iv) tombstone checked at outcome receipt: Full textually.**
Landed `spec:821-828` verbatim against audit-7 §4/Q7(iv): "(iv)
Cancellation/deadline for (b) is a plan-store tombstone on the registration (no work
exists to `cancel_work`); the host finisher checks the tombstone at outcome receipt
and records `Cancelled`, never completion, for a tombstoned registration; a hung
synchronous `bootstrap()` cannot be cancelled before it returns (charge holds,
presentation deadline per I7.3′), and the tombstone takes effect at that recording."
Mechanism, check point, and hung-bootstrap reservation are present.
(Falsified on writer/window: §3.1.)

**Q7 — Host recording transaction/idempotency/exactly-once reconciliation: Full.**
Landed `spec:834-841` verbatim against audit-7 §4/Q7 (closing paragraph): "**The host
recording is a single plan-store transaction keyed by the (b) registration id
(idempotent; performed on the boot sequence before the planner loop's first turn, the
only window with no concurrent planner writer; a second recording for the same key
refused), and first-turn reconciliation reads the recording — it never re-applies a
release the recording already made, and releases exactly once if the recording is
absent.**" Transaction boundary, idempotency key, window, second-recording refusal,
and exactly-once reconciliation are all stated. (The window rationale is falsified
only as composed with §3.1's tombstone writer.)

**Q7/Q3 — I3.1′ charge validation sum + third release point: Full.**
Landed `spec:296-306` against audit-7 §4/Q7 (I3.1′ block): "**declared I7.1′(b)
charges are validated at engagement: sum of (b) charges plus reserved floors ≤ G (and
per-class caps where declared); a violating declaration is rejected typed**" … "Planner
slot release happens exactly at the `finish_attempt` outcome recording for ordinary
work (or delegated terminal sync), **or at the planner loop's `expire_claims` recording
for expired arms (the expiry-recording actor named in I1.2′), or, for I7.1′(b) plan
registrations, at the host finisher's outcome recording (I7.1′ mechanics (iv) and
charge/release paragraph; planner loop reconciles idempotently on its first turn)**".
Audit-7's two propagation defects (validation asserted only in I7.1′; "exactly at"
list excluding host release) are both cured in the home clause.

**Q10 — I10.3′ handle-less derivation coverage: Full.**
Landed `spec:1142-1148` against audit-7 §4/Q10: "at advance time the advancing actor
derives the scope set from durable plan state (the registered `validity_scope`s of
live planner fetch works — **including handle-less scope-identity strings** — **reader
elected here: the planner performs the advance as an engagement duty, deriving
liveness from the handed `LifecycleStore` read (I9.1′)**)". Coverage clause and reader
election both present.

**Q10 — I10.3′ advance trigger at retirement/replacement + refusal via
activation-presentation entry: Full textually.**
Landed `spec:1157-1164` verbatim against audit-7 §4/Q10: "**For handle-less scopes
there is no `begin_scope`/`clear_scope` pair: the planner advances a handle-less
`validity_scope` when the host declares that scope-identity retired or replaced (new
identity+stamp presented per I5.3′), before the new identity fires and before any
claim under it; the typed refusal for a failed handle-less advance is returned by the
activation-presentation entry (planner latch evaluation) before the new identity is
accepted.**" Trigger, ordering, and refusal entry are stated. (Falsified/tested only
on overlap and refusal-continuation: §3.5.)

**Q10 — I10.3′ trailing currency conformed per presentation kind: Full.**
Landed `spec:1167-1171`: "The planner checks M5 handle currency (namespace + M5
durable generation + owner_epoch) at registration, claim, each chunk commit, and
finish **(handle-presented registrations); for handle-less registrations it checks
declared stamp-source currency in substitution, at the same points**". Both trailing
sentences (refusal clause `spec:1148-1156` now qualified "**(handle-presented)**";
currency sentence here) are conformed.

**Housekeeping — alias extended to I10.1′; RecordScope qualified: Full.**
Landed `spec:1090`: "**"step (0)" in I8.2′/I5.4′/I10.1′ ≡ step (0b) here.**" Landed
`spec:532`: "(declared mapping per subset; **M6 RecordScope** generation rotation is
translated through the map, never read as entitlement loss)". Both audit-7 housekeeping
items present.

**Summary of Job 1 (landing):** every audit-7 §4 correction is present in its home
clause at full strength — eleven mechanism blocks verbatim, the anchor-enumeration and
derivation blocks verbatim-or-stronger, zero missing, zero weaker-in-home-clause. The
§5 five-item set maps cleanly: item 1 (detection surfaces) → I1.1′/frozen-compat/I5.4′
above; item 2 (continuity computable) → I5.2′′ above; item 3 (handle-less completion)
→ I1.2′′/I10.3′ above; item 4 ((b) presuppositions) → I7.1′(i)–(iv)/host recording/
I3.1′ above; item 5 (trust scope) → I4.2′ above. The remaining defects are all §3
compositions of the new texts with each other — nowhere a stale companion clause
survives (§2.2).

### 2.2 Whole-spec greps — stale companions

**Clean:** R-labels — zero hits for `R\d-\d+` in the spec. "Three surfaces" / "three
exceptions" remnants — zero hits (the enumeration now reads four, `spec:215-220`).
Dead step numbers — every "step (1)/(2)/(3)" citation (`spec:114`, `326`, `432-477`)
is I4.3′'s own two-write protocol, which is live; I10.2′ steps are cited as
(0b)/(0a)/(1)/(2) throughout (`spec:1091-1114`, `1015-1017`); the "step (0)" alias now
expressly covers I10.1′ (`spec:1090`), the last citation audit-7 found locally
disambiguated-but-unenumerated; the deleted "ordered before step (0)" lead sentence
remains absent (zero hits). Duplicated sentences — exact-duplicate scan over the whole
file (normalized sentences >70 chars) returns zero pairs; below that threshold the only
restatements are the intra-clause summaries audit-7 already accepted ("Planner claims
occur only after (0b)–(2)", `spec:1097` vs `1113-1114`; the (b) mechanics paraphrased
at `spec:852-857` after `787-841`), both consistent. Bare generation — all 43 hits
carry a qualifier ("load-generation" `spec:63-72`, "M5 durable generation"
`spec:135-647`, "session generation" `spec:315-453`, "attempt ownership generation"
`spec:111-492`, "M7 validity generation" `spec:1120`) or are antecedent-bound in the
same or immediately preceding sentence ("the handed/recorded generation",
`spec:446-447`, antecedent `spec:442`; "validity generation of every namespace",
`spec:1123`, antecedent `spec:1120`; "durable-generation-lag", `spec:1174`,
antecedent-bound to the adoption clause it sits in, pre-existing and settled). The
audit-7 minor instance is cured (`spec:532`, qualified "M6 RecordScope generation").

**Stale / surviving:** none in the §2.2 sense. Every round-8 defect charged in §3 is a
composition *between two correctly-landed round-8 sentences*, not a companion clause
left unamended. That is the difference from rounds 6–7 and is why the remaining set in
§5 is four sentences, not a propagation sweep.

## 3. Job 2 — Falsifying the round-8 additions

Only compositions created or exposed by round-8 text are attacked here; rounds 1–7
settled cores are cited only where a round-8 addition leans on them. The seven tasking
probes are taken in order (§3.1–§3.7).

### 3.1 (b) tombstone at outcome receipt: mechanism landed, writer in the bootstrap window unnamed

Round-8 additions: `spec:821-828` (quoted §2.1/Q7(iv)), composed with I8.2′ step (1)
(`spec:924-926`: "planner durably records the cancellation tombstone … **before**
requesting arm cancellation"), I7.3′ (`spec:882-894`: deadlines start at
`bootstrap()` entry; "Expiry during bootstrap changes presentation only and must not
cancel bootstrap's own load epochs"), the boot order (`spec:1073-1079`:
… `bootstrap()` → planner loop), and the host-recording window rationale
(`spec:834-838`: recording "performed on the boot sequence before the planner loop's
first turn, the only window with no concurrent planner writer").

Tasking question: the planner loop does not run during bootstrap — who writes the
tombstone for a (b) registration, and can a user cancel during bootstrap?

The landed text presupposes a tombstone exists at outcome receipt ("the host finisher
**checks the tombstone**", `spec:823-825`) and simultaneously states a hung
`bootstrap()` "cannot be cancelled before it returns" (`spec:825-827`). Between those
two sentences the writer is never named, and the three candidate writers each
contradict a landed sentence:

- **The planner loop** cannot write it: the loop's first turn is after `bootstrap()`
  returns (boot order, `spec:1078-1079`), and frozen `fetch_remote` is a synchronous
  `FnOnce` inside `bootstrap()` (`spine.rs:758-788`) — control is on the boot-sequence
  stack for the entire window.
- **A concurrent planner cancellation entry** (UI thread calling a planner cancel API
  while bootstrap is hung on another thread) falsifies the recording paragraph's
  rationale: that window is fenced precisely because it is "the only window with no
  concurrent planner writer" (`spec:837-838`). If a concurrent writer exists during
  bootstrap, exactly-once rests on transaction serialization, not on the stated
  absence — and the race between a mid-bootstrap tombstone write and the host
  recording (committed at return, before the loop) is then unanalyzed: a tombstone
  transaction serializing *after* the completion recording records `Cancelled` on an
  already-completed registration.
- **The deadline mechanism** is double-hatted: (iv)'s first sentence makes
  "Cancellation/deadline" both tombstone-shaped, but I7.3′ says expiry during
  bootstrap "changes presentation only" (`spec:886-888`) and the (b) charge paragraph
  says expiry "does not release" it (`spec:832-834`). No clause states whether
  deadline expiry *writes* the tombstone (and by which actor, on which thread, given
  the loop is not running) or merely arms the finisher to record `Cancelled`.

What *is* performable as written: a tombstone written on the boot sequence between
engagement/critical-set registration (`spec:1074-1076`) and `bootstrap()` entry
(`spec:1078`) — i.e. pre-bootstrap cancellation, checked at receipt. That composition
holds. What is unstated is everything else: whether a user cancel *during* a hung
bootstrap is (a) impossible until return and then dispositioned by the loop against an
already-recorded outcome, (b) deferred-typed at the entry point, or (c) written
concurrently under a fencing rule the recording paragraph must then not contradict.
The spec must elect one; as written an implementer must guess, and two of the three
guessable readings break a landed sentence. Missing condition, §4/Q7.

### 3.2 (b) episode re-drive: ledger entry unstated; literal `max()` resurrects budget for mixed episodes

Round-8 additions: `spec:805-815` (quoted §2.1/Q7(ii)), composed with I9.1′
(`spec:998-1020`: consumption "reconciled at recovery as max(plan count, M7
attempt-history count over the episode's works), where the history count is taken over
exactly the episode's works (durable works-per-episode ledger, I10.1′)"; "a crash
between M7 outcome recording and plan increment cannot resurrect budget") and I10.1′
ledger contents (`spec:1066-1067`).

Tasking questions: does the re-drive work get a works-per-episode ledger entry, and is
`max(plan, history)` over episode works now consistent?

- **Ledger entry: unstated.** (ii) says the re-drive is "ordinary work under the same
  episode" (`spec:810-811`) and that the (b) registration itself has "no
  works-per-episode ledger entry (no work)" (`spec:806`). No clause states that
  creating the re-drive work adds its work_id to the episode's ledger. That entry is
  load-bearing: I9.1′'s history count is taken over "exactly the episode's works
  (durable works-per-episode ledger)" — a re-drive work absent from the ledger is
  invisible to history counting.
- **Worse, even with the entry, the formula is wrong for mixed episodes.** The
  (b) failure and the re-drive failure are counted in *disjoint* sets: the (b)
  failure exists only in the plan count (history is "zero by construction",
  `spec:807-808`); the re-drive failure exists in both (M7 outcome, then plan
  increment by the observing loop, I9.1′ `spec:1019-1020`). `max()` is correct only
  when plan and history count the *same* attempts (the ordinary-only case it was
  elected for). Crash window: (b) failure recorded (plan=1) → re-drive work W1
  claimed → W1 finishes `Failed` in M7 (`finish_attempt_at` commits) → crash before
  the loop's plan increment (plan still 1; history over ledger incl. W1 = 1) →
  reconciliation `max(1, 1) = 1`, but true consumption is 2. One budget unit is
  resurrected — falsifying I9.1′'s stated invariant ("cannot resurrect budget",
  `spec:1017-1018`) for exactly the mixed episode (ii) creates. Without the ledger
  entry the count is `max(1, 0) = 1`, the same wrong answer by a second route.

The intent is not in doubt — (ii) elects plan-count authority *for (b) attempts* —
but the normative formula an implementer must code (I9.1′) does not implement that
intent once ordinary work joins the episode, and the partitioned counters it needs
are not declared durable anywhere (I10.1′ lists one "budgets/episode counters"
entry, `spec:1060`). Missing condition, §4/Q7/Q9; the literal `max()` composition
fails in the stated window.

### 3.3 Crash after `Ready`, before recording: re-fire disposition stated — holds

Round-8 additions: `spec:812-815` (crash clause), `spec:834-841` (recording), composed
with frozen `bootstrap()` (`spine.rs:758-846`: one local epoch, one `fetch_remote()`
call at `:788`, apply, post-apply epoch) and the boot order (`spec:1073-1079`).

Tasking question: bootstrap returns `Ready`, crash before host recording; next boot
re-fires the (b) trigger and the remote fetch happens again via the new `bootstrap()`
— silent double-fetch, or the same fetch re-run after crash?

Holds on the landed text. (ii) elects the disposition explicitly: "a crash before any
durable outcome recording consumes nothing, and the next boot's `bootstrap()` re-entry
(boot sequence, not a planner second fetch) re-fires the (b) trigger" (`spec:812-815`).
The re-issued wire fetch is therefore *declared*, not silent — it is the boot
sequence re-running after a crash that lost the recording, which is the only reading
consistent with "Silent double-fetch … forbidden" (`spec:842`): the prohibition
targets an undeclared second fetch within a boot (the round-6 defect election (b) was
redesigned to kill), not crash recovery of an unrecorded outcome. Charge integrity
also holds: engagement on the next boot "reload[s] from durable plan state"
(`spec:1074-1075`) — reload, not re-charge; the (b) charge was durable budget state
(I10.1′ `spec:1060`) and its release is exactly-once via the keyed recording
(`spec:834-841`: second recording for the same key refused; first-turn reconciliation
"releases exactly once if the recording is absent"). A crash *during* the recording
transaction is all-or-nothing by the single-transaction election. No correction;
noted here because the tasking probe's "double-fetch?" framing is answered by the
landed parenthetical, at full strength.

### 3.4 Continuity: formula landed; its stamp-record inputs are not durably stored, and a parameter amendment rewrites `R_c`

Round-8 additions: `spec:571-596` (quoted §2.1/Q5), composed with I5.2′′(a)
(`spec:555-562`: planner-owned stamps elect wall-pair re-anchoring or restart,
"recorded atomically with the stamp in the plan store"), the skew rule
(`spec:627-632`), and I10.1′ durable contents (`spec:1068-1069`: "wall pairs for
planner-owned stamps and the last pre-restart virtual-clock value").

Tasking questions: (a) refill `R_c` = time-to-next-token at stamp time — what if bucket
parameters change mid-deployment? (b) `m_c` in the virtual domain — where is the
virtual-domain stamp value recorded at stamp time?

- **(b) `m_c` storage: nowhere listed.** The settled meaning of a wall pair
  (audit-2, carried through audits 3–7) is (monotonic reading, wall reading) at stamp
  time. `m_c` as landed is the stamp time "expressed in the pre-restart virtual
  domain" (`spec:576-577`). Expressing a stored monotonic reading in the virtual
  domain needs that epoch's monotonic→virtual offset. The landed text declares the
  *initial-engagement* origin (`spec:579-580`), which fixes the offset only for the
  first engagement epoch; at every later engagement virtual-now₀ is *set* by the
  planner (`spec:598-603`), minting a new implicit offset (virtual-now₀ minus the new
  epoch's monotonic reading) that no clause records durably. I10.1′ lists exactly two
  clock items — wall pairs and the last virtual value (`spec:1068-1069`) — neither of
  which is the per-stamp virtual value nor the epoch offset. (The last-virtual field
  cannot substitute: it is a single scalar updated "at each virtual-clock advance",
  with no monotonic counterpart recorded alongside it, so it cannot convert an arbitrary
  older stamp.) An implementer *can* perform the conversion if the stamp record itself
  carries the virtual-domain value captured at stamp time — the one moment both
  readings are in hand — but the spec never says the record carries it, and the
  contents list an implementer codes from omits it.
- **(a) Parameter amendment: `R_c` is defined at stamp time but stored nowhere.**
  Refill `R_c` is "time from stamp to next token due under the declared bucket
  parameters, which are durable plan state with the registration" (`spec:583-585`).
  `R_c` is "that stamp's original remaining duration **at stamp time**"
  (`spec:582-583`) — but the durable record holds the *current* registration
  parameters. A mid-deployment amendment of bucket parameters (new interval/capacity
  declared at a later engagement, updating the durable registration) silently changes
  the recomputed `R_c` for every outstanding pre-amendment refill stamp: a
  shortened interval shrinks the clamp (candidate earlier than the stamp-time
  schedule — the floor may mask it, but the candidate is then simply wrong where it
  is the minimum); a lengthened interval inflates it. The prospective-only election
  the spec already uses for the I4.2′ predicate flip (`spec:388-390`) has no analogue
  here for bucket parameters, and registration-amendment mechanics generally are
  nowhere stated (only `version_mismatch` policy at boot, `spec:1081-1083`).

Safety is not falsified — the validated floor still bounds virtual-now₀ below every
virtual due time (audit-7 §3.4, landed `spec:587-595`) — but the *minimum candidate*,
the formula's operative term whenever it exceeds the floor, is not computable as
specified after either an epoch change or a parameter amendment. Both defects cure
with the same one-sentence stamp record (§4/Q5). Missing condition.

### 3.5 Handle-less advance: trigger landed; overlap semantics and refusal-continuation unstated

Round-8 additions: `spec:1157-1164` (quoted §2.1/Q10), composed with I5.3′
(`spec:638-653`: new identity+stamp fires; same identity+stamp does not), the
live-arms sentence (`spec:1165-1166`: "Advancing while arms are live creates
unfinishable attempts"), and frozen `advance_validity_generation` semantics (succeeds
on any string, `lifecycle/mod.rs:924-932`; called out at `spec:1155-1156`).

Tasking questions: two identities concurrently live (overlap)? If latch evaluation
refuses the new presentation, do the old identity's works continue?

- **Refusal-continuation: derivable, unstated.** The refusal is "returned … before
  the new identity is accepted" (`spec:1163-1164`), and an advance that fails does so
  either at derivation (typed refusal before any advance call, `spec:1148-1156`) or
  in the M7 store transaction (atomic; validity generation unchanged on error). Either
  way the predecessor's `validity_scope` generation and declared stamp source are
  untouched, so its works remain claimable/finishable — but no clause *states* that
  the predecessor remains the current presentation and its works continue, or that the
  latch is not consumed by a refused presentation (I5.3′ latch state is durable,
  `spec:652-653`/`1070-1071`, so whether a refusal writes it matters). One clause.
- **Overlap: genuinely ambiguous.** The trigger is "host declares that
  scope-identity retired **or replaced** (new identity+stamp presented per I5.3′)"
  (`spec:1158-1161`). If the host presents identity B while identity A is still live
  and not retired (transition overlap, or two device-local identities for distinct
  registrations — the header expressly admits multiple scope kinds as inputs,
  `spec:29-31`), the parenthetical reads as equating B's presentation with A's
  replacement: the planner advances A before B fires, A-arms-live become
  unfinishable (`spec:1165-1166`), and B's registrations proceed. If instead advance
  keys only on an explicit retirement declaration for A, B fires alongside A and both
  identities' works proceed. The M5-presented analogue is unambiguous (switch has
  exactly one outgoing namespace, spine `:404-448`); the handle-less text does not say
  whether a presentation stream is single-active (new presentation = replacement of
  the predecessor in the same stream) or multi-active (advance only the declared-
  retired identity). An implementer must elect, and the two elections fence different
  works. Missing condition, §4/Q10. (Not a failure: the sequential replace case —
  retire A, present B — works exactly as landed.)

### 3.6 Anchor enumeration baseline and first enumeration: holds

Round-8 additions: `spec:677-687` (quoted §2.1/Q1), composed with boot order
(`spec:1073-1079`), volatile re-registration (`spec:188-190`, `1075-1076`), and frozen
materialization/occurrence shape (`lifecycle/mod.rs:2581-2692`: occurrences are
ordinary `Registered` works created only by host `materialize_periodic` on a
host-registered anchor).

Tasking questions: `works()` vs durable-plan baseline at boot (re-registration creates
plan-matching works; foreign anchors appear only after materialize); first enumeration
timing?

Holds. (i) Baseline: comparison is "against durable plan registrations"
(`spec:679-680`) — boot-time verbatim re-registration creates exactly the plan's
works, so they match by construction; a foreign anchor's occurrence
(`{series}@{due}`, never a plan work_id) cannot match under any reading of the
baseline join. (ii) Timing: enumeration is a planner-loop duty (I1.1′ loop detection,
`spec:88-90`; I5.4′ exhaustive list, `spec:677`), and the loop starts after
`bootstrap()` in boot order — so the first possible enumeration is the first loop
turn, and a host materialization interposed between re-registration and that turn is
caught there if still `Registered`. (iii) The residual timing gap (first enumeration
deferred a full cadence past engagement) is closed by the landed lag bound itself:
"enumeration repeats at cadence and detection lag is bounded by that cadence"
(`spec:685-687`) — any occurrence materialized at time *t* is detected within one
cadence of *t*, including the first interval, because the bound is stated on
detection lag, not on inter-enumeration spacing after a first run. An occurrence
claimed and completed inside its first detection window is the already-stated
foreign-claim window (token polling + evidence refusal backstop, I8.2′ fallback for
live-claimed in §3.2/I5.4′ text). No correction. (Housekeeping note only: whether the
standing anchor re-records a violation each cadence or once is unstated, but it is a
logging-policy detail inside an already-bounded disposition, not a correctness gap.)

### 3.7 Token polling re-baselining across boot-time adoption; first poll placement: holds

Round-8 additions: `spec:70-80` (quoted §2.1/Q1), composed with boot order
(`spec:1073-1079`: `begin_scope` → engagement/reload → re-registration → `recover()`
→ tombstone → clock → `bootstrap()` → planner loop), frozen reset sites
(`query/mod.rs:467` scoped reset, `:639` prepare, `:769` refresh-begin; reached via
`spine.rs:426` adoption-path reset, `:448` switch reset, `:379` rehydrate reset,
`:469` clear reset), and I5.4′ polling duty (`spec:674-676`).

Tasking question: adoption is "observed" via `begin_scope` return — baseline sampled
after the reset? Boot order places the first poll when?

Holds, and the boot order is what makes it hold. Sequence at boot: `begin_scope`
returns the handle *after* its scoped reset has bumped every query's load generation
(`spine.rs:426-437`, `:448-454`); engagement follows (`spec:1074-1075`); bootstrap's
local and post-apply epochs bump again inside the I7.1′ window (`spine.rs:777-780`,
`835-838`); the polling duty is a loop duty, first exercisable at the first loop turn
after `bootstrap()` (`spec:1078`). Every bump in the first polling interval therefore
has an attributable (bootstrap epoch, I5.4′ `spec:675-676`) or expected (adoption
reset, `spec:71-72`) source, so the delta-only recording rule (`spec:75-77`) cannot
false-positive regardless of whether the baseline sample was taken at engagement,
at first poll, or carried (volatile — correctly absent from I10.1′'s durable list,
`spec:1058-1071`) from a prior boot: a stale pre-boot baseline's first delta still
contains the adoption reset and the bootstrap epochs. Mid-life, the same rule covers
the observe-via-return path: a switch/clear reset lands inside some polling interval
as an expected source, and the mandated re-baseline after the observed transition
(`spec:73-75`) re-anchors the sample for subsequent intervals. The "performs or
observes" wording is discharged by the orchestration entry's return (`spec:1151-1154`
for M5-presented; engagement reload at boot). No correction.

### 3.8 New frozen-semantics misstatements in round-8 text

1. **"the only window with no concurrent planner writer"** (`spec:837-838`) — asserted
   as the fencing rationale for host recording while (iv) presupposes a tombstone
   writer active in the same window (§3.1). One of the two sentences must yield;
   charged there, not here.
2. **I9.1′ `max(plan, history)`** (`spec:1000-1003`) stated unconditionally over
   "the episode's works" while I7.1′(ii) creates mixed episodes in the same round —
   the formula misstates frozen-code-independent arithmetic for that composition
   (§3.2).
3. Everything else newly asserted about frozen code in round 8 verified accurate:
   bump sites and reset reachability (`query/mod.rs:467/639/769`;
   `spine.rs:304-310`, `379`, `426`, `448`, `469`); synchronous `FnOnce` `fetch_remote`
   and sole in-bootstrap readiness reporting (`spine.rs:758-845`; composition contract
   §5–§6 bootstrap sequence); `works()`/`attempts()` enumeration
   (`lifecycle/mod.rs:602-604`); `cancel_work` anchor/live-attempt refusals
   (`:2758-2770`); `advance_validity_generation` on any string (`:924-932`).

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds

No correction.

### Q2 — holds

No correction.

### Q3 — holds

No correction. ((b)-episode consumption partitioning is added by the Q7/Q9 correction
below; Q3 metering/validation itself requires nothing.)

### Q4 — holds

No correction.

### Q5 — holds-with-missing-condition

> **I5.2′′(a) / continuity paragraph (amended, durable stamp record)** … election (i)
> wall-pair re-anchoring … **The durable stamp record for an electing-(i) stamp
> comprises, recorded atomically with the stamp in the plan store: the stamp time in
> the pre-restart virtual domain (*m_c* at stamp time), the wall time at stamp time,
> and *R_c* computed at stamp time (for refill stamps, from a snapshot of the bucket
> parameters in force at stamp time; the snapshot or the computed *R_c* is the durable
> field, not the live registration parameters). Bucket parameters are thereafter
> amendable only prospectively: an amendment applies to stamps created after it and
> never rewrites *R_c* or *m_c* of an outstanding stamp. I10.1′'s clock contents are
> amended to list this per-stamp (virtual time, wall time, *R_c*) record in place of
> the unqualified "wall pairs" entry (the last pre-restart virtual value entry is
> unchanged).** Remainder unchanged — the candidate formula, floor claim, and
> restart-(ii) semantics stand as landed.

### Q6 — holds

No correction.

### Q7 — holds-with-missing-condition

> **I7.1′(b)(iv) (amended, tombstone writer and window)** … (iv) Cancellation/deadline
> for (b) is a plan-store tombstone on the registration (no work exists to
> `cancel_work`); the host finisher checks the tombstone at outcome receipt and
> records `Cancelled`, never completion, for a tombstoned registration; a hung
> synchronous `bootstrap()` cannot be cancelled before it returns (charge holds,
> presentation deadline per I7.3′), and the tombstone takes effect at that recording.
> **Writer elected: no actor writes a (b) tombstone between `bootstrap()` entry and
> the host recording — the planner loop has not run, the boot sequence is synchronous,
> and deadline expiry in that window is presentation-only per I7.3′ and writes no
> tombstone. A (b) tombstone is written only by the planner cancellation entry point
> invoked on the boot sequence before `bootstrap()` entry (after engagement), and is
> checked by the host finisher at receipt as above. A cancellation requested while
> `bootstrap()` is in flight is not accepted in that window: the entry point returns
> typed `BootstrapInFlight` and the request is dispositioned by the planner loop
> against the recorded outcome (completion/failure already recorded ⇒ cancellation
> is a no-op typed `AlreadyRecorded`; it never rewrites a recording).** Remainder
> unchanged. (This election preserves the recording paragraph's sole-writer window,
> `spec:837-838`, without amendment.)
>
> **I7.1′(b)(ii) + I9.1′ (amended, mixed-episode reconciliation)** … (ii) Episode: …
> **Re-driving the fetch as ordinary work under the same episode creates that work's
> works-per-episode ledger entry in the same plan-store transaction that reuses the
> episode pointer. Episode consumption counters are partitioned durably: a (b) count
> (host-reported (b) failures, incremented in the host recording transaction) and an
> ordinary-work plan count. Reconciled consumption for an episode containing a (b)
> attempt is *(b) count + max(ordinary plan count, M7 history over ledger works)*; the
> two counts are never combined by a single max. For ordinary-only episodes I9.1′'s
> `max(plan count, history)` applies unchanged, and the partitioned (b) count is zero
> by construction.** Remainder unchanged.

### Q8 — holds

No correction. (Tombstone-on-plan-registration writer/window for (b) is elected in the
Q7 correction above; Q8's mechanism for M7 works is complete.)

### Q9 — holds-with-missing-condition

> **I9.1′ (amended, mixed-episode formula — home propagation of the Q7 correction)**
> … reconciled at recovery as max(plan count, M7 attempt-history count over the
> episode's works) **for ordinary-only episodes; for an episode containing an
> I7.1′(b) attempt, as (b) count + max(ordinary plan count, history over the ledger
> works) per I7.1′(ii), the counters being durable and disjoint (I10.1′)** …
> Remainder unchanged.

### Q10 — holds-with-missing-condition

> **I10.3′ handle-less paragraph (amended, overlap and refusal-continuation)** …
> **Presentation streams are single-active: presenting a new handle-less
> identity+stamp in a stream (same declared stamp-source family) is the replacement
> declaration for that stream's predecessor, whose validity the planner advances
> before the new identity fires; identities in distinct streams are independent and
> no advance crosses streams. Concurrent live identities within one stream are not
> supported. If the advance or its derivation fails, the typed refusal is returned
> before the new identity is accepted, the predecessor remains the current
> presentation with its validity unadvanced and its works continuing, and the latch
> is not consumed (no durable latch write on refusal).** Remainder unchanged.
>
> **I10.1′ (amended, clock contents — propagation of the Q5 correction)** …
> "wall pairs for planner-owned stamps" **replaced by "per-stamp (virtual time, wall
> time, *R_c*) records for electing-(i) planner-owned stamps (I5.2′′)"** …
> Remainder unchanged.

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision round; minimal
remaining set (4 items, no settled election reopened — every item names a writer, a
ledger entry, a durable record field, or an overlap election for a round-8 addition;
none redesigns anything):**

1. **(b) tombstone writer/window elected** — no tombstone is written between
   `bootstrap()` entry and host recording; only the pre-entry boot-sequence cancel
   writes one; in-flight cancel requests are typed-deferred. (§3.1)
2. **Mixed-episode reconciliation partitioned** — re-drive creates its ledger entry
   atomically with pointer reuse; consumption = (b) count + max(ordinary plan count,
   history), counters durable and disjoint, propagated to I9.1′/I10.1′. (§3.2)
3. **Continuity stamp record made durable** — per-stamp (virtual time, wall time,
   `R_c`) recorded atomically at stamp time, bucket-parameter snapshot at stamp time,
   amendments prospective-only for outstanding stamps; I10.1′ clock contents conformed.
   (§3.4)
4. **Handle-less overlap/refusal stated** — presentation streams single-active
   (presentation = replacement within a stream, independence across streams);
   refusal leaves the predecessor current, its works continuing, latch unconsumed.
   (§3.5)

**What holds and must not be reopened in round 9:** I1.1′ sole-claimer core with
token-polling detection, expected-bump sources (scoped resets, local reloads),
re-baselining duty, delta-only recording, and the delta-masking limitation with its
I1.2′′ backstop; periodic governance; the four-surface frozen-compat enumeration with
polling admitted as distinct new work; I5.4′ duty list including anchor enumeration
via handed-store `works()` against durable plan registrations with its frozen-limit
disposition (anchor stands, live-occurrence I8.2′ fallback, cadence-bounded lag) and
the boot-order token composition (§3.6, §3.7 — both hold as written); I1.2′′ evidence
core including handle-less atomic sampling with typed refusal and declared-value-only
comparison; I1.3′ planner-owned graph; all of Q2; I3.1′ validation/release including
(b)-charge sum and the third (host) release point, I3.2′–I3.4′ including rollback
metering; I4.1′–I4.5′ including the I4.2′ no-mapping vacuous-true rule now with its
trust scope and amendment-recording rule landed verbatim; I5.1′ probe/U9, I5.2′′
owner classing, call-site translation, restart-(ii) semantics, candidate/minimum/
floor construction and its corrected never-early-vs-virtual-due-time claim as *text*
(item 3 records its inputs, does not change its shape), minting/atomicity/restore-acts,
I5.3′ latch core with durable latch state; I6.1′–I6.3′ including (b) waiter
attach/disposition as landed; I7.1′ wire-bytes election, residue disposition,
election-(b) not-created reading with outcome-decides precedence, the sole I1.2′′
carve-out, the I7.4′ sole-reporter distinction, episode-pointer-without-work,
failure-consumes-one, crash-before-recording re-fire disposition (§3.3 — holds as
written), hung-bootstrap charge retention, host recording transaction with keyed
idempotency and exactly-once first-turn reconciliation; I7.1′′, I7.2′ empty-critical
reading, I7.3′ uniform entry start, I7.4′; I8.2′ tombstone ordering/fallback/delegated
carve-out/boot discharge, I8.3′; I9.1′ episode keying, store-port election,
handle-sharing, outcome filter, and ordinary-episode `max()` reconciliation, I9.2′,
I9.3′ taxonomy; I10.1′ durable contents and boot order (item 3 amends one list entry,
adds nothing else), I10.2′ numbering≠execution order with (0)≡(0b) alias now extended
to I10.1′, I10.3′ outgoing/clear direction, identity mapping, handle-less binding and
derivation coverage, retirement/replacement advance trigger with
activation-presentation refusal, and conformed trailing currency sentences. Round 8
landed every audit-7 sentence in its home clause with zero stale companions surviving
in grep; round 9 is a four-sentence dispositions pass over the seams between round-8's
own additions, not a propagation sweep and not a redesign.
