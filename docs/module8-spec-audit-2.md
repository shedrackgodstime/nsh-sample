# Module 8 Specification — Adversarial Audit 2

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 2,
spec-audit-1 corrections folded in). **Method:** contract-level falsification only, as
in audit 1: every load-bearing claim about frozen M1/M3/M5/M6/M7 was re-checked against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`,
`crates/app-model/docs/delivery-invariants.md`, and the frozen contracts
`docs/{client-lifecycle,composition,client-server-truth}-contract.md`. Line citations are
to those files unless prefixed `spec:` / `audit1:`. No APIs are proposed; where a
correction needs a surface the spec must say so at contract level ("a named surface
providing X"), not pretend frozen code provides it. Nothing was edited except this file.

**Headline:** audit 1's corrections *landed textually* — every required I′ election is
present, most verbatim (§2 below, with quotes). The round-2 failure shape is different:
the landed predicates are frequently **asserted outcomes without a normative actor,
sampling point, or atomicity point** — "host-enforced maximum duration" with nobody to
enforce it against a hung synchronous fetch closure; completion evidence over a load
sequence no frozen accessor exposes; chunk-commit fencing across two stores the spec
itself elected *not* to unify; a bootstrap exclusion nobody is assigned to perform; a
planner tombstone checked at a point `recover()` has already passed. §4 falsifies each
round-2 addition with a concrete interleaving. Five questions still fail; none of the
remaining defects requires reopening frozen M1/M3/M5/M6/M7 semantics, but several require
the spec to name new surface (a finisher sampling surface, an entitlement probe, a
bootstrap filter) instead of claiming frozen code provides it.

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **fails** | I1.2′ arm<lease and I1.2′′ evidence are predicates with no enforcing actor and, for the load sequence / scope stamp, no frozen sampling surface (§4.1, §4.2); the planner-enforced graph (I1.3′) is honest only because I1.1′ sole-claimer is now stated as a load-bearing precondition (§4.3). |
| Q2 Classes/ordering | **holds-with-missing-condition** | I2.2′–I2.5′ landed at full strength; the surviving Ownership paragraph still says demotion never happens, contradicting I2.5′ reclassification on waiter leave (§3). |
| Q3 Budgets | **holds-with-missing-condition** | I3.1′–I3.4′ landed; slot release on the `expire_claims` path and the metering store for non-bulk (non-session) fetches are unnamed (§4.1, §5). |
| Q4 Bulk sessions | **fails** | The (attempt ownership generation, session generation) fence cannot be checked atomically: the first lives in the M7 store, the second in the session store, and I10.2′ explicitly declines the single-domain election (§4.4); the entitlement predicate I4.2′ leans on is blocked by the same unbuilt U9 surface I5.1′ names (§4.5). |
| Q5 Triggers | **fails** | Election (b) names no probe operation frozen M6 can perform; U9 is scoped "triggers only" while Q4/Q8 consume the same surface; the single monotonic clock (I5.2′) has no cross-restart epoch, so durable TTLs/`retry_not_before_ms` become meaningless after reboot (§4.5, §4.11). |
| Q6 Coalescing | **holds-with-missing-condition** | I6.1′/I6.3′ landed; I6.2′'s per-class waiter-durability election is asserted ("both readings are stated, one is chosen") but never actually tabulated, and waiter sets/tombstones are absent from I10.1′'s durable-contents list (§3, §4.9). |
| Q7 Critical path | **fails** | Election (a) exclusion has no assigned filterer — frozen `bootstrap()` applies whatever sections the host closure returns and loads *all* queries in both epochs; planner claims during the bootstrap window race the second load epoch and can be satisfied by its sequence bump (§4.6, §4.7). |
| Q8 Cancellation | **holds-with-missing-condition** | The two-step + `fail_refresh_no_retry` core (I8.2′/I8.3′) is implementable; the tombstone fence as written cannot stop `recover()`'s internal SafeRetry resurrection, only a post-recovery planner reconciliation the spec never states (§4.8). |
| Q9 Failure/retry | **holds-with-missing-condition** | Planner episode budgets + `can_retry` coupling landed; episode *keying* across work re-registration, and the store that durably increments counters for sessionless query fetches, are unnamed, so crash-between-finish-and-increment resurrects budget (§4.9). |
| Q10 Durability | **fails** | I10.3′ orders the host to advance M7 validity "before new-scope exposure" on switch/clear/**adoption**, but `begin_scope` performs the scoped reset (listener dispatch included) before it returns the handle the host would act on, and adoption must *not* advance validity at all; durable monotonic stamps across restart are unhandled (§4.10, §4.11). |

**Recommendation: one more revision round. Not stable for implementation design.**
§6 lists the minimal remaining set (8 items). All are spec-text fixes; none reopens a
frozen contract.

## 2. Job 1 — Did each audit-1 required correction land at full strength?

Landed text is quoted from the revised spec (line numbers `spec:`). "Full" = verbatim or
stronger than audit 1's required correction text. "Partial" = text present but weaker in
the specific way §4 demonstrates: the predicate is stated as an outcome, with the actor /
sampling point / atomicity point that would make it a predicate left unnamed. Textual
landing is necessary; §4 is where partials are falsified.

### Q1

- **I1.1′ — Full.** `spec:32-37`: "The planner is the *sole claimer* for fetch work:
  hosts must not call `claim_attempt`/`claim_delegated` for a registered data key
  outside the planner. This is a **deployment precondition**, not an M7-enforced
  property — M7 claim accepts `Registered` work and consults no planner state."
  Matches audit1's required text exactly. (Its load-bearing consequences are §4.3.)
- **I1.2′ — Partial.** Landed `spec:38-54`, including the audit-1-required compromises
  ("`DelegationState` carries no progress, pause, or cancelled value…") and a new
  default election ("**Default election: ordinary arms**", `spec:50`) stronger than
  audit 1 required. Weaker at two points: "(host-enforced maximum duration strictly
  below the attempt lease…" (`spec:41-42`) names no enforcer or mechanism (§4.1), and
  "fenced by (attempt ownership generation, session generation)" (`spec:43-44`) asserts
  a cross-store fence (§4.4).
- **I1.2′′ — Partial.** Predicate landed verbatim `spec:55-64` ("owning query snapshot
  `Ready|Empty` with `refreshing=false`, scope stamp equal to the current M5 durable
  generation, and load sequence ≥ the sequence at attempt claim… `Ready` with
  `refreshing=true` is baseline-preservation, never completion evidence"). But the
  closing sentence — "this check is the finisher's obligation (frozen M1/M5 semantics
  provide the inputs)" (`spec:63-64`) — is false for two of the three inputs (§4.2).
- **I1.3′ — Full (election made).** `spec:65-75` elects the planner-enforced branch
  audit 1 offered as one alternative: "**Election: planner-enforced edges** — M7 work
  is registered dependency-free and the planner sequences admission; M7 `evaluate` is
  not consulted for ordering… Registrations and the graph are durable plan state (Q10);
  M7 definitions are volatile and re-registered verbatim at boot from the plan."
  The rejected branch is explicitly rejected with its cost stated. Vacuity consequences
  assessed in §4.3 — they do not contradict the election, but they make I1.1′ the only
  ordering guarantee in the system, which the spec should state as such in Q2/Q5 too.

### Q2

- **I2.2′ — Full.** `spec:101-109` verbatim, including FIFO by "(trigger-fire time,
  registration sequence)" and "that state is claimable by any other claimer, which is
  why I1.1′ is a precondition."
- **I2.3′ — Full.** `spec:110-119`: "Reserved slots… are **never borrowable**…
  reserved slots are free by construction when empty, so no yield wait exists for
  them." The audit-1 contradiction (borrowable *and* non-borrowable) is gone.
- **I2.4′ — Full.** `spec:121-128`: floors "`for **all four** classes`", "on expiry the
  planner must either admit it or terminalize it with a typed planner-visible outcome."
- **I2.5′ — Full.** `spec:129-138`: effective class = "max(declared class, classes of
  current waiters)… reclassify planner counters **in the same plan transaction** as
  the attach/leave… class never changes silently at claim time."

### Q3

- **I3.1′ — Full.** `spec:150-158`: validated arithmetic, typed rejection, "Planner
  slot release happens exactly at the `finish_attempt` outcome recording… pause keeps
  the slot until the arm finishes." (The `expire_claims` recording path is §4.1.)
- **I3.2′ — Full.** `spec:159-162`.
- **I3.3′ — Full.** `spec:163-176` verbatim, including the trust-assumption sentence
  and the aggregate allowance. ("a chunk is charged exactly once, at the transition
  where it becomes durable-and-counted in the session store" presupposes a session —
  see §5/Q3.)
- **I3.4′ — Full.** `spec:177-185`: denial taxonomy includes `ClaimConflict`,
  `ScopeClosing`, `StaleValidity` "and runtime-suspended errors: all release any
  planner slot/token reservation, record no attempt, consume no failure budget."

### Q4

- **I4.1′ — Full.** `spec:204-212`: state machine "lives in the planner session store,
  **not** in M7 work state"; delegated shape retained with compromises referenced.
- **I4.2′ — Full.** `spec:213-226`: manifest from a host/server endpoint "outside M6",
  entitlement predicate "revalidated at session create, at `Verifying`, and at first
  use — not merely at create", digest-before-count, bytes-durable-before-record.
  (Dependence on unbuilt U9 surface: §4.5.)
- **I4.3′ — Full textually, partial in force.** `spec:227-240` verbatim including
  "Detection latency is bounded only by the entitlement revalidation points above (Q5)
  — interim chunks between true revocation and detection are disposed on detection,
  and the spec must not claim otherwise." The same-store half of the fence is sound;
  the attempt-generation half is §4.4.
- **I4.4′ — Full.** `spec:241-248`: delete-time veto "in the chunk/session store
  transaction (host revalidates pin at deletion, fenced by session generation)."
- **I4.5** (`spec:249-252`) unchanged from round 1; audit 1's correction set did not
  require replacing it. Holds.

### Q5

- **I5.1′ — Full textually, partial.** `spec:268-282` verbatim: surface "does not exist
  in frozen M6 client code", election (a) new M6 view / (b) host polling "with a
  declared maximum staleness", "Until one is elected, entitlement triggers are
  **unavailable**". Election (b)'s probe operation is still unnamed (§4.5) and the
  §11 U9 row understates what else blocks (§3).
- **I5.2′ — Partial.** `spec:283-289` verbatim ("one host clock discipline… a monotonic
  source for TTLs, leases, refill, and deadlines, with wall-clock used only for
  reporting… Backward/forward wall steps do not affect eligibility"). No cross-restart
  epoch semantics (§4.11).
- **I5.3′ — Full, stronger than required.** `spec:290-298` adds the TTL sentences audit 1's
  attack text demanded ("an expired trigger does not fire later silently") on top of the
  required latching text, including adoption semantics.
- **I5.4′ — Full.** `spec:299-306` verbatim, including "The planner loop must call
  `promote_retry_due` (and recovery disposition for uncertain waits) — polling
  `evaluate` alone never promotes retries." (Note the asymmetry §4.1 exploits: the
  planner loop's *other* periodic duty, `expire_claims`, is mandated nowhere.)

### Q6

- **I6.1′ — Full.** `spec:318-328` verbatim, source-event namespacing and
  terminal-work-never-attach included.
- **I6.2′ — Partial.** `spec:329-336` lands the reclassification and recovery sentences
  verbatim, but its election sentence is meta-assertion, not an election: "The spec
  elects per class whether waiter state is durable — both readings are stated, one is
  chosen per registration class." Neither reading is actually stated per class anywhere
  in the spec, and I10.1′'s durable-contents list (`spec:482-486`) does not mention
  waiter sets at all. An implementation cannot conform to "chosen per class" without
  the table (§4.9).
- **I6.3′ — Full.** `spec:337-342` verbatim, including the generation-fence clause
  (whose cross-store weakness is §4.4, shared with I4.3′).

### Q7

- **I7.1′ — Partial.** The election text landed verbatim (`spec:353-369`, including the
  full `BootstrapOutcome` mapping and "Silent double-fetch and silent bootstrap-bypass
  are both forbidden"), plus two added sentences that create the new problem: "planner-
  registered keys are excluded from the bootstrap remote snapshot" (a) with no filterer
  named, and "the planner does not sequence inside it" (`spec:367-369`). §4.6.
- **I7.2′ — Full.** `spec:370-378`: presentation state, `Ready|Empty`-baseline with
  recorded refresh error, deadline path; invented M1 status deleted.
- **I7.3′ — Full.** `spec:379-386` verbatim: planner timers, no `reconcile_*`, no
  claim/finish at expiry, Q8′ path for the hung arm, scope drain deadlines distinguished.
  (Deadline *start* under bootstrap outcomes other than `Blocked` remains undefined —
  §4.7.)
- **I7.4′ — Full.** `spec:387-392` verbatim.

### Q8

- **I8.1′ — Full.** `spec:404-414` verbatim, five closure policies tabled with
  `Detach`/`Drain` explicitly not cancellation, zombie-attempt consequence stated.
  (It is also the spec's *only* mention of the `expire_claims` caller duty, buried as a
  consequence rather than stated as a planner-loop obligation — §4.1.)
- **I8.2′ — Partial.** Sequence landed verbatim (`spec:415-426`: finish `Abandoned` →
  "`cancel_work` in the same planner transaction domain, with recovery passes fenced
  from resurrecting it (planner tombstone checked before any re-claim after
  `recover()`)"). "Same planner transaction domain" is undefined across the elected
  two-store split, and the tombstone check point cannot do what the sentence claims
  (§4.8). Tombstones are also absent from I10.1′'s durable list.
- **I8.3′ — Full.** `spec:427-435` verbatim: `fail_refresh_no_retry`, `can_retry=false`,
  planner-declared message, budget release follows I3.1′.

### Q9

- **I9.1′ — Full textually, partial on keying.** `spec:446-456` verbatim ("planner-owned
  and durable per fetch *episode* (identity-scoped, surviving work re-registration)… the
  spec must not call this an M7 attempt budget… `finish_attempt_at`… the `now_ms=0`
  convenience entry is forbidden"). What "identity-scoped" keys an *episode* (vs a fetch
  identity, vs a work_id) across re-registration is never defined (§4.9).
- **I9.2′ — Full.** `spec:457-464` verbatim, including the `can_retry` suppression
  coupling and new-episode manual retry.
- **I9.3′ — Full.** `spec:465-474` verbatim four-way taxonomy.

### Q10

- **I10.1′ — Full textually, partial by omission.** `spec:482-493` verbatim (exact
  WorkDefinition contents, verbatim re-registration, `Ephemeral` forbidden). The list
  omits three things other invariants now depend on being durable: cancellation
  tombstones (I8.2′), waiter sets (I6.2′'s durable reading), and any clock epoch
  (I5.2′).
- **I10.2′ — Full (branch elected).** `spec:494-508` elects session-store-authoritative
  reconciliation, declares `SafeRetry` + idempotent re-drive, avoids the
  `WaitForEvidence` park "explicitly", keeps counters durable. The election's cost —
  no cross-store atomicity — is then not priced into I1.2′/I4.3′/I6.3′ fencing (§4.4)
  or I9.1′ counter increments (§4.9).
- **I10.3′ — Partial.** Text landed verbatim (`spec:509-519`), including two-planner
  prohibition. The bridge timing it asserts is not performable by the host as ordered
  (§4.10).

**Summary of Job 1:** 0 required corrections missing. 8 landed partial (I1.2′, I1.2′′,
I4.3′ in force, I5.1′/I5.2′, I6.2′, I7.1′, I8.2′, I10.1′/I10.3′ by omission) — in every
case because the correction text itself (audit 1's, faithfully adopted) asserted an
outcome whose actor/atomicity/sampling point neither document had pinned down. §4 pins
them down adversarially.

## 3. Job 1 (continued) — Stale companions contradicting the elections

Whole-spec greps (`generation`, `claim`, old I-numbers, "attempt budget", "lane",
"unblock", "demotion", "tombstone", `expire_claims`, `monotonic`):

**Clean:** no "M7 attempt budget" (I9.1′'s prohibition appears once, `spec:451-452`),
no "lane unblocks"-class remnants, no "waiter claim" except the negating definition
(`spec:325`), no "Error-with-baseline" except its deletion notice (`spec:375-378`),
no "no error written"/"prior state restored" except as deleted text (`spec:432-434`).
The round-1 invented surfaces are gone.

**Stale / contradicting:**

1. **Terminology self-contradiction.** `spec:12-14` forbids bare "generation" ("qualified
   everywhere"), but the body still contains bare uses: "reports with stale
   generation/sequence are ignored" (`spec:167`), "an in-flight executor commit with
   the old generation is rejected" (`spec:230`), "session/query commit checks the
   generation" (`spec:342`), "namespace + generation + owner_epoch" (`spec:513`,
   M5-implied only). Minor individually; collectively the terminology clause is false
   as a conformance statement.
2. **§11 table cites dead I-numbers.** U2 "(I3.1–I3.4)" (`spec:531`), U4 "(I7.3)"
   (`spec:533`), U5 "(I4.4)" (`spec:534`), U6 "(I6.3)" (`spec:535`) — all pre-prime
   numbers. U6 is worse than stale: I6.3′ is now *supersede*, while freshness vocabulary
   lives in I6.1′. U5's seed position ("framework fixes only no-evict-displayed rule")
   contradicts I4.4′'s delete-time veto, which is precisely a stronger rule than
   "no-evict-displayed".
3. **Bare "I10′" citations** at `spec:327` (waiter durability — intended target unclear:
   I10.1′ doesn't list waiters) and `spec:411` (validity re-stamp — intended I10.3′).
4. **Q2 Ownership paragraph vs I2.5′.** `spec:141-144`: hosts may request promotion;
   "demotion never happens implicitly." I2.5′ *requires* demotion-by-reclassification
   when a foreground waiter leaves ("at which point counters reclassify atomically",
   `spec:137-138`). The paragraph predates I2.5′ and contradicts it. It also describes
   promotion in admission terms ("promotes its fetch's effective class to Foreground
   for admission") without the I2.5′ in-flight restriction.
5. **U9 understates its blast radius.** `spec:538`: "[UNRESOLVED] — blocks
   `OnEntitlementGain/Loss` triggers only… all other triggers unaffected." But I4.2′'s
   predicate ("grant currently held for the bound scope"), I4.3′'s detection bound,
   I8.1′'s revocation source, and the Q5 counterexample's admission revalidation
   ("entitlement still held?", `spec:310`) all consume the same observation surface.
   If neither election (a) nor (b) is built, bulk sessions cannot be created legally
   either — the table says the opposite by omission.
6. **I5.4′ vs I1.3′/I2.2′ on `evaluate`.** Eligibility includes "M7 `evaluate`/claim
   gates" (`spec:301`) while I1.3′ says "M7 `evaluate` is not consulted for ordering"
   (`spec:70-71`) and I2.2′ says `evaluate` "must not be consulted for it" (`spec:104-105`).
   Not contradictory if "gates" means validity/suspension only, but the spec never says
   that, and with dependency-free registration `evaluate`'s ordering content is vacuous
   (§4.3) — a reader implementing I5.4′ literally will poll `evaluate` and believe order
   is enforced.
7. **Frozen-compatibility paragraph vs round-2 needs.** `spec:77-83` claims M7 is
   consumed "exactly as frozen" and "adds no M7 surface". True for M7; but the revision
   now needs (i) a finisher sampling surface for sequence+stamp that frozen M1 does not
   publicly expose (§4.2), (ii) a bootstrap snapshot filter frozen M5 does not perform
   (§4.6), and (iii) an entitlement probe frozen M6 does not offer (§4.5) — only (iii)
   is acknowledged as new work. The paragraph's "(frozen M1/M5 semantics provide the
   inputs)" (`spec:64`) is the same unacknowledged claim in miniature.
8. **I6.2′'s "both readings are stated"** (`spec:335`) — neither reading (durable vs
   ephemeral per class, with recovery consequence per class) is actually stated
   anywhere. See §2/Q6.
9. **Overloaded election labels.** "election (a)" means ordinary arms in I1.2′
   (`spec:39`), bootstrap-exclusion in I7.1′ (`spec:356`), and a new M6 view in
   I5.1′ (`spec:271`); `spec:81-83`'s "Q7 (election (a))" is only disambiguated by
   location. Cosmetic, but in a document whose failure mode is silent conflation, worth
   fixing.
10. **`expire_claims` appears exactly once** (`spec:413`, as a zombie consequence).
    Everywhere the spec's machinery needs expiries to actually happen (I1.2′ arm bound,
    I3.1′ slot release, I8.1′ Invalidate unblocking, Q7 hung-arm resource release), no
    clause assigns the caller. Grep-confirmed absence is the finding (§4.1).

## 4. Job 2 — Falsifying the round-2 additions

Frozen anchors used below (verified in source):
M7 `claim_attempt` accepts `Registered|Waiting|Eligible|InProgress` without prior
`evaluate` (`lifecycle/mod.rs:1148-1154`), re-evaluates dependencies internally
(`:1202-1215`), and `dep_eval` returns `Proceed` vacuously for empty dependencies
(`:1029-1031`). `finish_attempt_at` never checks `claim_expires_at_ms`
(`:1384-1436`); `expire_claims(now)` is the only lease enforcer (`:1479-1518`).
`Abandoned|Interrupted` finish → `Waiting(UncertainOutcome)` (`:1463-1466`);
`cancel_work` refuses live attempts (`:2764-2770`). `recover()` disposition is computed
and committed *inside* its transaction (`:2791-3301`); SafeRetry promotes to `Eligible`
(`:3278-3282`). M1: public `snapshot()` returns `QueryState` only (`query/mod.rs:427-429`);
`snapshot_scoped()` is `pub(crate)` (`:491-497`); `latest_seq`/`seq_counter` are private
(`ObsInner:286-288`) incremented only on an actual state-changing swap (`:685-690`,
`:519-522`); `begin_refresh` returns the load-*generation* token, not a sequence
(`:766-770`); `refresh()` runs the host fetch closure synchronously on the caller's
thread (`:1368-1396`). M5: `bootstrap()` = scoped epoch over *all* queries → host
`fetch_remote()` → apply all returned sections → `publish` → second scoped epoch
(`composition/spine.rs:758-846`); `RemoteSnapshot.sections` is a host-returned `Vec`
(`:181-186`); `begin_scope` adoption fast-path (`:411-437`) and genuine switch (`:441-455`)
both perform the scoped reset before returning. M6: `has_grant` is private
(`server_truth/mod.rs:517-519`); revoked access is observable only as
`AccessError::Revoked` from `snapshot`/`catch_up` calls (`:1525-1548`).

### 4.1 Ordinary-arm lease expiry mid-arm: nobody calls `expire_claims`, and the "host-enforced maximum" has no enforcer

I1.2′(a) requires each arm's duration to be "strictly below the attempt lease"
(`spec:41-42`); I2.3′ delegates stalled units to "Q8 cancellation" (`spec:118-119`);
I7.3′ triggers "the Q8′ cancellation path for the hung arm" (`spec:382-383`). Three
interleavings break the conjunction:

- **(i) Hung executor, nobody expires.** Planner claims bulk arm, lease = t+60s.
  Executor stalls inside the synchronous network fetch of its load/refresh closure —
  `refresh()` (`query/mod.rs:1369-1372`) runs that closure on the executor's thread,
  catchable only for panics; no timer in frozen M1/M7 can interrupt it. At t+61 nothing
  happens: `expire_claims` is caller-driven (`lifecycle/mod.rs:1479`), and no clause of
  the revised spec obliges the planner loop (or anyone) to call it periodically —
  contrast I5.4′'s explicit `promote_retry_due` duty (`spec:304-306`). The deadline
  fires (presentation only, correctly), Q8′ cancellation is requested, but Q8′'s
  in-flight sequence *begins* with "executor acknowledges and finishes `Abandoned`"
  (`spec:417-418`) — a stalled executor never acknowledges. Slot and definition-cap
  slot are held forever; I3.1′ slot release ("exactly at the `finish_attempt` outcome
  recording", `spec:155-156`) never triggers because no outcome is ever recorded.
  The shell is not held hostage in presentation (I7.3′ holds), but every resource
  consequence the audit-1 Q7.3 attack enumerated recurs verbatim, now through the
  planner's own arms.
- **(ii) Nobody expires, late finish succeeds anyway.** Same arm, executor merely slow:
  returns at t+70, finisher asserts evidence, calls `finish_attempt(Succeeded, true)`.
  `finish_attempt_at` checks executor/ownership (`:1411-1416`), validity (`:1417-1422`),
  data revision (`:1427-1431`) — **not the lease**. The finish succeeds; "duration
  strictly below lease" was decorative. The spec's invariant is thus neither enforced
  ex ante (no timeout mechanism named for a synchronous closure) nor checked ex post
  (M7 finish ignores expiry; the finisher's own deadline check is nowhere mandated).
- **(iii) Somebody expires mid-arm.** If a future implementer *does* call
  `expire_claims` (e.g. for the I8.1′ Invalidate-zombie path, the spec's sole mention),
  the attempt is terminalized `Interrupted`, ownership generation bumped
  (`lifecycle/mod.rs:1506-1508`), work parked in `Waiting(UncertainOutcome)` — from
  which `evaluate` returns false forever (`:1077-1086`), `claim_attempt` returns
  `NotEligible(UncertainOutcome)` (`:1166-1172`), and only a `recover()` pass under
  `SafeRetry` dispositions it (`:3242`, `:3278-3282`). The spec assigns no actor, no
  trigger, and no in-process recovery disposition for this state: I10.2′'s recovery
  protocol (`spec:497-505`) is written for process restart. I9.3′(c) says such fence
  rejections "consume one episode attempt" (`spec:468-470`) — consumed by whom, recorded
  where, when the finisher is the hung party? Asserted outcome, no predicate.

Net: the round-2 lease discipline is a *bound the spec wishes executors to respect*, not
a mechanism. The missing normative content is a planner-loop duty list: periodic
`expire_claims(now)` on the I5.2′ clock; disposition of expired arms (who records the
episode-attempt consumption, who drives SafeRetry recovery in-process vs restart);
slot release keyed to the expiry recording, not only to `finish_attempt`; and an
explicit statement that a synchronously-hung executor *cannot* be preempted by the
planner — only fenced (ownership bump) and abandoned, with its late commits rejected
by §4.4's fence (which must therefore actually work).

### 4.2 Completion evidence: the finisher cannot sample two of the three inputs, and may sample them non-atomically or early

I1.2′′ (`spec:55-64`) predicates completion on (snapshot status, scope stamp, load
sequence ≥ claim-time sequence) and asserts frozen M1/M5 "provide the inputs". Frozen
surface: `snapshot()` (`query/mod.rs:427-429`) returns `QueryState` — no stamp, no
sequence. `snapshot_scoped()` (`:494-497`) returns `(state, scope_generation)`
atomically but is `pub(crate)` and still carries **no sequence**; `latest_seq` is a
private field (`:287`) with no accessor at any visibility; the only sequence-adjacent
public value is `begin_refresh`'s generation token (`:766-770`), which is a different
counter (bumped by `begin_refresh`/`compute_next`, not by swaps). Concretely:

- **(i) Unsamplable sequence.** A finisher outside the crate cannot obtain "the sequence
  at attempt claim" or any later sequence, at any visibility a host executor has. Inside
  the crate it still cannot: no accessor exists. The predicate as written is
  unimplementable without new surface — which the spec must name as new (M8-internal or
  M1-additive), contradicting `spec:63-64`. (Audit 1's own correction text wrote this
  predicate; audit 2's job is to note the text outran the surface.)
- **(ii) Non-atomic sampling race.** Even using `snapshot()` + a separately obtained
  stamp, the two reads are not one observation. Interleaving: finisher reads
  `snapshot()` = `Ready, refreshing=false` (scope G) → M5 adoption/switch resets the
  query → finisher reads stamp = G+1 → correctly rejected. Reverse order (stamp first,
  then snapshot) passes with stale data. The spec mandates no atomic pair, though
  `snapshot_scoped` exists crate-internally for exactly this.
- **(iii) Adoption bumps the sequence for free.** `begin_scope` adoption returns the
  *same* durable generation (`spine.rs:415-435`) but, when the instance's stamped
  generation lags, applies a scoped reset (`:425-427` → `query/mod.rs:448-482`): state
  → `Unresolved` stamped G, seq incremented (`:474-476`). A subsequent local load
  (bootstrap epoch or listener reload) produces `Ready` stamped G at seq+2. A stale
  arm's finisher sampling now sees `Ready`, stamp = current G, seq ≥ claim seq — all
  three conjuncts true — although *its own* load was suppressed by
  `activate_pending_scoped` (`query/mod.rs:674-676`) and the data came from the adoption
  reload. The predicate binds evidence to *any* later publication on that query, not to
  this attempt's load. Worse under genuine switch G→G+1: finisher samples pre-switch
  (all conjuncts true at sample time), switch occurs, finisher calls `finish_attempt`
  — M7's validity check (`lifecycle/mod.rs:1417-1422`) saves it *only if* the I10.3′
  bridge advanced the M7 validity generation for that work's `validity_scope` (which
  may be `None`, §4.10). The spec never requires evidence to hold at the finish instant,
  re-sampled atomically with the fence inputs.
- **(iv) Claim-time baseline never sampled.** "Load sequence ≥ the sequence at attempt
  claim" presumes the sequence is sampled at claim. Claims happen in the planner
  (`claim_attempt`, `lifecycle/mod.rs:1129-1266`); loads happen in executors
  (`refresh`/`load_scoped`). No clause orders a sequence sample into the claim
  transaction domain or names who records it durably (it must survive crash if evidence
  is evaluated after restart, I10.2′ step (1)).

### 4.3 Planner-enforced graph vs M7 vacuity: the precondition is the whole proof

I1.3′ elects dependency-free M7 registration. Then `dep_eval` returns `Proceed` for
every node (`lifecycle/mod.rs:1029-1031`), `evaluate` returns true for every
registered node not in a wait state (`:1094-1122`), and `claim_attempt` itself
re-evaluates the same vacuous predicate (`:1202-1215`) while accepting `Registered`
work with no prior `evaluate` (`:1148-1154`). Consequences the spec half-states:

- **Out-of-order execution is M7-legal for any claimer.** A host listener, a UI retry
  path (§4.9), a second planner instance, or a post-`recover()` foreign claim can claim
  node B before predecessor A completes, and M7 will run it. I1.1′ (`spec:32-37`) and
  I2.2′ (`spec:107-109`) honestly call this a deployment precondition — but no clause
  requires *detection*: the planner cannot distinguish its own claim landscape from a
  foreign claim except by polling attempts with foreign `claim_instance`/ownership
  generations, a duty nowhere stated. An undetectable precondition violation is
  indistinguishable from conformance until the damage (bytes spent out of order) is done.
- **I5.4′'s formula oversells the conjunct.** "Eligibility = trigger-fired ∧
  gates-fresh ∧ budget-admitted ∧ M7 `evaluate`/claim gates" (`spec:299-301`): the
  fourth conjunct adds validity/suspension checks but *zero* ordering. A conforming
  reader can satisfy I5.4′ while violating the graph, provided they are the sole
  claimer — the formula should say M7 gates carry no ordering (as I2.2′ does) instead
  of listing them as an eligibility conjunct that looks like one.
- **Recovery reopens the window.** After `recover()`, every SafeRetry work is
  `Eligible` (`lifecycle/mod.rs:3278-3282`) regardless of planner graph state. Between
  `recover()` committing and the planner's post-recovery reconciliation (which I10.2′
  describes only for sessions/counters, `spec:497-505`), the whole graph is claimable
  by anyone. The sole-claimer precondition must therefore be extended temporally:
  *no* claims — planner or foreign — between `recover()` and planner reconciliation,
  with the planner detecting foreign claims in that window. Unstated.

Assessment: the I1.3′ election itself is sound and honestly stated; Q1 fails on §4.1/§4.2,
not here. But "planner-owned graph" currently means "planner-owned *discipline*": the
spec should stop presenting M7 `evaluate` as an eligibility conjunct and should add a
foreign-claim detection duty, or expressly accept silent bypass as a deployment risk.

### 4.4 Bulk arm fencing: the fence check itself is cross-store

I1.2′ fences chunk/arm progress by "(attempt ownership generation, session generation)"
(`spec:43-44`); I4.3′ bumps the session generation "in the same store that chunk
commits check" (`spec:228-230`); I6.3′ reuses the pattern for query commits
(`spec:341-342`); I3.3′ charges a chunk "exactly once, at the transition where it
becomes durable-and-counted in the session store" (`spec:168-169`). The session-store
half is genuinely atomic (one store, one transaction — revocation-vs-commit is sound
*within* the session store, and I4.3′'s purge ordering is correctly stated). The
attempt-ownership half is not:

- Attempt ownership generation lives on the M7 `WorkRecord`/`AttemptRecord`
  (`lifecycle/mod.rs:271`, `:1246`), mutated in the lifecycle store by `claim_attempt`
  (`:1241-1256`), `expire_claims` (`:1506`), and `recover()` (`:2979`, `:3163`) — none
  of which can write the session store. I10.2′ explicitly declines the single-domain
  election ("requires an M7 port extension this specification does not claim",
  `spec:506-508`). So a chunk-commit transaction in the session store **cannot**
  atomically read the current attempt ownership generation. Interleaving:
  t1 arm claimed, ownership gen 5, session gen 3. t2 lease expiry: M7 bumps ownership
  to 6, work → `Waiting(UncertainOutcome)`. t3 `recover()` SafeRetry → `Eligible`;
  t4 planner reclaims, ownership gen 7, new executor starts arm. t5 old executor
  commits chunk with (attempt gen 5, session gen 3). Session store check: session gen
  matches (3=3); attempt gen 5 matches *what the session store last recorded* — if the
  planner's fence-update tx into the session store hasn't committed (it is a separate
  transaction after t2/t4, order unspecified), the stale commit lands, is charged
  (I3.3′), and its bytes are digest-keyed "durable" — then the new arm re-delivers or
  worse, `Verifying` validates a payload assembled partly by a fenced executor.
  The spec asserts the pair is checked (`spec:165-167` report tuple) but provides no
  linearization protocol: who writes the attempt generation into the session store,
  in which transaction relative to claim/expire/reclaim, and what a commit does when
  the two stores disagree (fail-closed is nowhere stated).
- **Self-reported fence inputs.** I3.3′ reports carry generations *as reported by the
  executor* (`spec:165-167`). A buggy executor reporting current values (e.g. copied
  from a status poll) passes any check that trusts the report. The check must compare
  against store-side state at commit — for the session generation it can; for the
  attempt generation it cannot atomically (§4.4 first bullet). Spec must name the
  store-side authority for each half.
- **Bytes-before-record vs purge** (I4.2′ `spec:223-226`, I4.3′ `spec:231-233`): chunk
  *bytes* durable before the progress *record* — if blob storage is a different domain
  from the session record store (the spec never says they are one store; "chunk/session
  store" is used as if one), then a commit rejected on generation still leaves an
  orphan blob, and purge's "delete bytes then record `Revoked`" leaves the inverse
  orphan in the other crash order. I4.3′ names "re-purgeable orphans" as acceptable,
  but re-purge requires a scan duty over the blob domain keyed by session — unstated.
  This half is holds-with-missing-condition; the attempt-generation half is the fail.

### 4.5 Entitlement observation: election (b) has no probe, and U9 blocks more than triggers

I5.1′ offers (a) a new M6 client entitlement view or (b) "a host obligation to
poll/probe and feed the planner with a declared maximum staleness" (`spec:271-274`).
Election (b) is not implementable against frozen M6 as a *probe*, because no probe
operation exists: grants live server-side in a private map (`server_truth/mod.rs:370`),
`has_grant` is private (`:517-519`), and the only client-observable symptom of revocation
is `AccessError::Revoked` returned by `snapshot`/`catch_up` (`:1525-1548`) — calls that
fetch data and advance read positions, not entitlement reads. So (b) collapses into
"host periodically calls snapshot/catch_up and interprets `Revoked`", which the spec must
say — including what a poll *costs* (a full subset snapshot per poll is the stampede
Q3 exists to prevent) and which `RecordScope` a poll names: grant keys embed the scope
generation (`scope_key`, audit1 §2.5), while I5.1′ declares subset identity "distinct
from M5 scope generation and M6 `RecordScope` generation" (`spec:276-278`) without the
mapping from subset → RecordScope(s) a probe must use. Rotation of M5 generation then
reads as total entitlement loss (false revocation → purge under I4.3′) or masks a real
loss under the new key — unstated either way.

Staleness interaction with I4.3′: detection latency is claimed "bounded only by the
entitlement revalidation points above (Q5)" (`spec:237-240`), and I4.2′'s points are
"session create, at `Verifying`, and at first use" (`spec:219-221`). But election (b)'s
bound is the *poll interval*, and no clause obliges session revocation checks on the
planner loop during `Active` arms (as opposed to trigger polling). A long multi-arm
session whose grant is revoked just after `Verifying` of arm *n* keeps committing
chunks through arms *n+1…* until the next `Verifying`/`first use` — in a GB transfer
that is unbounded wall-time, and `first use` is undefined for a session whose bytes
are applied incrementally. Either I4.2′ must add per-arm revalidation (with the poll
bound as the detection bound, stated as `max(poll staleness, revalidation interval)`),
or I4.3′ must not claim a bound at all. Currently both texts claim different bounds.

Finally, U9's scope (`spec:538`, "blocks … triggers only") is false per §3.5: with
neither (a) nor (b) elected, I4.2′ sessions "must not be created" by the same logic
I5.1′ applies to triggers — the spec should state that consequence explicitly, since
Q4's ownership section (`spec:254-256`) presents the M6 predicate as available today.

### 4.6 Bootstrap election (a): nobody filters, and the spine cannot be made to without admitting a change

I7.1′(a): "planner-registered keys are excluded from the bootstrap remote snapshot and
bootstrap's local load epoch is the baseline" (`spec:356-359`). Frozen `bootstrap()`
(`composition/spine.rs:758-846`) has exactly one remote input: the host's
`fetch_remote: FnOnce() -> Option<RemoteSnapshot>` (`:763`), whose returned sections
are *all* applied (`:814-816`). There is no exclusion parameter, no planner-key input,
and no filtering step. The only frozen-compatible reading is: the *host closure* omits
planner sections before returning. The spec assigns this duty to no one. Consequences:

- **Who filters, and when must the planner know?** The host must construct `fetch_remote`
  already knowing the planner-registered key set (derived from durable plan state,
  I10.1′), i.e. planner registration must precede `bootstrap()` — an ordering duty
  stated nowhere. Register a LoginCritical key after bootstrap starts and its section
  is already in the snapshot: double-fetch — precisely what `spec:365-366` forbids —
  with no detection.
- **Excluded from the snapshot ≠ excluded from the wire.** If the host closure fetches
  the whole server snapshot and then drops planner sections, the *bytes* were spent —
  the stampede I7.1′ exists to prevent is only half-avoided (no apply, full transfer).
  True exclusion needs a server request shape the frozen spine/host closure contract
  does not express; the spec should either claim that as new surface or scope the
  election to "excluded from apply".
- **Local epochs load everything anyway.** Both load epochs run over *all* registered
  queries (`spine.rs:777-780`, `:835-838` → `query/mod.rs:1270-1292`). Election (a) is
  consistent with this (local epoch = baseline), but note election (b)'s cost: bootstrap
  sections *are* the fetch, so planner work for those keys completes on bootstrap
  outcome "with no second fetch" (`spec:363-365`) — yet the second epoch still reloads
  every query from the local store after apply. That reload is frozen spine behavior;
  fine — but then who finishes the planner work, with what evidence (§4.2), and when?
  Election (b) has no finisher. The spec presents (a)/(b) as symmetric alternatives;
  frozen M5 implements neither without host/planner duties the spec must enumerate.
- **The frozen-compat claim.** `spec:81-83` + `spec:367-369` ("the planner does not
  sequence inside it") together imply election (a) is available today by planner
  declaration alone. It is not: it needs either a spine change (admitted as such,
  reopening M5 surface) or the host-closure filter duty + pre-bootstrap registration
  ordering + wire-bytes caveat. The spec must elect one of those readings explicitly.

### 4.7 Critical deadlines vs the second load epoch: planner claims race bootstrap

Bootstrap's first epoch, remote fetch, apply, publish, and second epoch
(`spine.rs:777-845`) are one synchronous host-thread sequence — but planner executors
live on other threads, and I7.1′(a) *wants* planner fetches for excluded keys to proceed
promptly. Interleaving: t1 bootstrap first epoch done, `fetch_remote` in flight
(server slow). t2 planner (sole claimer, correctly) claims LoginCritical key K
(excluded from snapshot), executor `begin_refresh` on K (bumps M1 load generation,
`query/mod.rs:769-770`), fetch succeeds, commit to source. t3 bootstrap applies its
snapshot (other sections; K excluded) and runs the second epoch: `prepare()` for **all**
queries including K (`query/mod.rs:1275-1277`), then `activate_scoped` — K's pending
state from the epoch's prepare may be dropped if the planner's `begin_refresh`/reload
advanced the generation token (`:671-676`), and symmetrically the planner's own
`reload_one` activation can be dropped by the epoch's `compute_next` bumps. t4 planner
finisher samples K: `Ready|Empty`, stamp G, seq advanced (by the epoch's swap) →
I1.2′′ passes although the planner arm's commit was superseded by bootstrap's epoch
(§4.2(iii) in bootstrap clothing). Outcome derivation inside bootstrap similarly reads
post-epoch snapshots under the run lock (`:1283-1287`) while a planner `refresh` —
which does **not** take the run lock (`query/mod.rs:1357-1397` vs `load_scoped`'s
`:1322`) — commits concurrently; "has usable data" can be derived from planner-refreshed
state bootstrap never applied.

Deadline start is the second hole: I7.1′ defines critical deadlines starting "at
bootstrap return" only in the `Blocked` branch (`spec:360-361`). For `Ready|Degraded`
no start point is stated (bootstrap return? claim? registration?), and the hung
`fetch_remote` itself — a synchronous host closure that can take minutes
(`spine.rs:788`) — is inside no deadline's scope at all: the 5-minute useless app of
Q7's counterexample (`spec:394-397`) can be caused by bootstrap's own fetch, before
any planner timer starts. I7.3′'s "can never hold the shell hostage *in presentation*"
(`spec:385-386`) is true only once a timer exists.

Required normative content: an ordering invariant for planner claims on
bootstrap-covered scopes during the bootstrap window (either "no planner claim for a
key until its bootstrap outcome is known" — costing election (a)'s promptness — or
explicit acceptance that epoch swaps may supersede planner activations, with evidence
re-sampling after bootstrap return); and a deadline start rule for *every*
`BootstrapOutcome`, including whether bootstrap's own remote fetch is inside the
critical deadline budget.

### 4.8 Cancellation two-step: `recover()` resurrects inside M7 before any planner tombstone can be checked

I8.2′ (`spec:415-426`): finish `Abandoned` → "planner immediately `cancel_work` in the
same planner transaction domain, with recovery passes fenced from resurrecting it
(planner tombstone checked before any re-claim after `recover()`)".

- **The fence is at the wrong place.** `recover()` computes dispositions and commits
  them inside its own transaction (`lifecycle/mod.rs:2791-3301`), returning decisions
  afterwards (`:3298`). Under `SafeRetry` — which I10.2′ *mandates* for fetch work
  (`spec:500-502`) — a `Waiting(UncertainOutcome)` work (exactly what finish-`Abandoned`
  produces, `:1463-1466`) is promoted to `Eligible` (`:3278-3282`, `Resume`) *inside*
  that transaction. A planner tombstone in the plan store cannot be consulted by this
  pass at all (different store; recovery is M7-internal). The spec's clause therefore
  does not fence resurrection; at best it fences the planner's *next claim* — while the
  work sits `Eligible`, any other claimer may claim it (§4.3 window), and `evaluate`
  reports it ready. The sentence "recovery passes fenced from resurrecting it" is false
  as stated; what is achievable is post-recovery reconciliation: planner reads
  `recover()` decisions, finds tombstoned works now `Eligible`, and calls
  `cancel_work` before any claim. That step is missing from I10.2′'s recovery protocol.
- **Tombstone timing vs crash.** If the tombstone is written after finish-`Abandoned`
  commits, crash in the window loses the cancellation intent entirely (no record
  anywhere that cancellation was requested — I10.1′ doesn't even list tombstones).
  If written before requesting the arm cancel, crash → `recover()` → `Eligible` →
  planner reconciliation must then `cancel_work` (same missing step). Either way the
  ordering (tombstone-durable *before* executor is asked to finish) plus the
  reconciliation step are the normative content; "immediately… in the same planner
  transaction domain" (`spec:418-420`) names neither an actor (who observes the finish?
  the executor? a planner poll? with what bound?) nor a domain (M7 `cancel_work` is its
  own store transaction, `lifecycle/mod.rs:2738-2779`; the plan store is another).
- **Same-instance window.** Even without crash: between finish-`Abandoned` and
  `cancel_work`, any concurrent `recover()` call by the host (same instance:
  own-live-attempt skip `lifecycle/mod.rs:2816-2824` no longer applies — the attempt
  has an outcome) resurrects under SafeRetry. "Immediately" must be a planner-loop
  obligation with the same status as I5.4′'s `promote_retry_due` duty, or the window
  is unbounded by spec.

The core two-step is implementable (audit 1 was right that it exists); Q8 is
holds-with-missing-condition, the missing condition being tombstone ordering +
post-recovery reconciliation + observer duty.

### 4.9 Episode budgets across re-registration: keying and the counter store are unnamed

I9.1′: budgets are "planner-owned and durable per fetch *episode* (identity-scoped,
surviving work re-registration)" (`spec:446-449`); I6.1′ mints fresh work (new work_id,
new source-event key) whenever registration returns a terminal work (`spec:323-325`);
I9.2′ makes manual retry a "new episode" (`spec:462-464`); I10.2′ step (2) makes
"episode attempt counters… durable in the session store (not reset on restart)"
(`spec:503-505`).

- **Episode identity is undefined.** Three distinct keys are in play — fetch identity
  `(scope-identity, data_key, freshness-class)` (I6.1′), work_id (per registration),
  and *episode* (budget scope). The spec never defines the episode key (identity +
  episode nonce? identity + terminalization epoch?), who mints it, or where the
  "current episode for identity" pointer lives. Interleaving: attempt fails, work →
  `Waiting(RetryDelay)`; process crashes; restart re-registers (I10.1′ verbatim
  definitions) — same work, same episode, fine. But: attempt fails terminally
  (`FailWork`), planner terminalizes episode; user re-triggers same identity → I6.1′
  mints fresh work → new episode (fresh budget) — intended. Now the bad case: crash
  *between* M7 recording the terminal failure and the planner's session-store counter
  increment (two transactions, §4.4's split again): on restart the planner sees a
  terminal work and a counter one short; indistinguishable from "episode already
  terminalized, re-trigger is new episode". Budget is resurrectable by crash-loop —
  I10's counterexample (`spec:521-523`) claims durability "excludes" the crash-loop
  stampede; for episode budgets it currently does not.
- **Sessionless fetches have no session store.** Step (2) (`spec:503`) puts counters in
  "the session store" — but ordinary query fetches (the majority) have no bulk session.
  Is "session store" here the plan store (I10.1′ lists "budgets/episode counters"
  there, `spec:484`)? If so, say so once and consistently; if counters increment in the
  plan store while the attempt outcome records in the M7 store, the crash window above
  needs a reconciliation rule (e.g. counters re-derived as max(plan-store count,
  M7 attempt history count for the episode's works) — M7 attempts are durable and
  countable via the store port, audit1 §Q9). Unstated.
- **I6.2′ interaction.** Recovery with empty durable waiter set → pause/cancel
  (`spec:332-334`); with the per-class durability table missing (§2/Q6), an
  execution whose waiters are ephemeral-by-design looks identical to an abandoned one
  after restart and gets cancelled — then re-trigger mints a new episode with fresh
  budget, compounding the keying hole. The waiter table and episode keying must be
  specified together.

### 4.10 Scope bridge timing: `begin_scope` exposes before the host can advance anything

I10.3′: "On every M5 switch/clear/adoption the host advances the corresponding M7
validity generation (or closes with `Invalidate`) *before* new-scope exposure"
(`spec:510-512`).

- **Switch/clear: exposure precedes the host's turn.** `begin_scope` genuine switch
  (`spine.rs:441-455`) advancing the durable generation and applying the scoped reset
  (`apply_scoped_reset`, `:448`) happens *inside* the call; the reset dispatches to
  listeners (`query/mod.rs:448-452` — deferred dispatch after all swaps, but still
  inside `begin_scope`'s transition) before the host receives the `ScopeHandle` it
  would key the M7 advance on. A planner executor reacting to the reset notification
  can claim/commit under the old M7 validity generation in that window. The only
  frozen-compatible ordering is: host advances M7 validity *before calling*
  `begin_scope` (keyed by the namespace it is about to switch to) — which the spec must
  state, including the mapping from M5 namespace to the M7 `validity_scope` string
  (work registration takes `validity_scope: Option<String>`,
  `lifecycle/mod.rs:781,801-803`; nothing mandates fetch works carry `Some` bound to
  their M5 handle, and every M7 validity check is skipped when `None`
  — claim `:1216-1221`, finish `:1417-1422`, evaluate `:1088-1093`).
- **Adoption: advancing is wrong.** Adoption returns the *same* generation
  (`spine.rs:414-435`); I10.3′ lumps adoption into "advances… before exposure"
  (`spec:510`). Advancing M7 validity on adoption stales every live fetch of the
  *current* scope (finish → `StaleValidity`, records nothing, `:1417-1422`; attempt
  live-but-unfinishable until §4.1's missing expiry duty runs) — then `restamp_validity`
  (`:1975-2004`) would be needed to un-stale them, which the spec permits "only where
  re-establishment is declared" (`spec:515-516`) without declaring it for adoption.
  Adoption must be explicitly excluded from the advance duty (only the
  stamped-generation-lag reset sub-case might need planner re-checks, §4.2(iii)).
- **Clear** (`spine.rs:460-471`) has the same before-return exposure shape as switch.

So the bridge needs: advance-before-`begin_scope`/`clear_scope` ordering with the
namespace→validity-scope mapping mandated non-`None` for fetch work; adoption excluded;
and the zombie-attempt consequence of advancing while arms are live routed through
§4.1's expiry duty (currently only gestured at in I8.1′).

### 4.11 Clock discipline across restart: durable monotonic stamps are meaningless in a new epoch

I5.2′ (`spec:283-289`): monotonic source for "TTLs, leases, refill, and deadlines",
wall-clock only for reporting. Durable artifacts carry monotonic stamps: M7
`retry_not_before_ms` (`lifecycle/mod.rs:1451-1452`, persisted in the lifecycle store),
`claim_expires_at_ms` (`:1249`), planner trigger TTLs and token-refill timestamps
(durable per I10.1′/I10.2′). A monotonic clock's epoch is unspecified by the spec
(process-lifetime `Instant`? OS monotonic?). Both readings break:

- Process-scoped monotonic: restart resets the origin; a durable
  `retry_not_before_ms = 130_000` from the previous process compared against new-process
  `now = 5_000` in `promote_retry_due` (`lifecycle/mod.rs:2702-2710`) is either far-future
  (retry frozen) or, after enough uptime, mass-due (stampede) — depending on accident.
- OS monotonic: survives process restart, resets at reboot — same failure, rarer.

Delivery's own invariant set anticipated this: "Restart-safe expiry/due-time handling
despite wall-clock skew" (`delivery-invariants.md:128`), and RETRY-2 requires due-time
eligibility recorded atomically with outcomes (`:90`) — durability of the *stamp*
presupposes a clock whose epoch survives to be compared against. I5.2′ as written
satisfies the in-process wall-step attack (audit1 Q5.5) and fails the restart attack
(audit1 §5's own re-audit list included "clock step"; restart is its durable twin).

Fix shape (contract level): declare a clock *epoch* persisted with the plan (e.g. a
boot/process epoch id stored durably at engagement); on engagement under a new epoch,
durably-stamped monotonic deadlines are either (i) re-anchored via a wall-clock pair
recorded at stamp time (stamp carries both monotonic and wall readings; restart
converts with declared skew tolerance), or (ii) explicitly expired/restarted per class
(TTLs restart, retry delays restart from engagement, leases are dead by definition
post-crash). The spec must elect per artifact class; "monotonic only" is not an election
for durable stamps.

## 5. Per-question verdicts and exact corrections required

Anything not **holds** lists the exact replacement/additional invariant text required.
Texts are contract-level; "named surface" means the spec must name the missing surface
as new work, per I5.1′'s precedent — not design it.

### Q1 — fails

Required corrections:

> **I1.2′ (amended, replace (a))** (a) *ordinary work* — one short attempt per load or
> per transfer arm; chunk/arm progress goes to the M8 session store only and is fenced
> per I4.3′ (as amended). Arm duration bounds are enforced by the planner loop, not by
> executor goodwill: the planner loop must (i) call `expire_claims(now)` on the I5.2′
> clock at a declared maximum interval, (ii) record episode-attempt consumption and
> slot release for every expiry it observes (I3.1′, I9.3′(c) name the recording actor),
> and (iii) disposition `Waiting(UncertainOutcome)` works in-process (SafeRetry
> recovery or planner-terminalization per episode policy) without requiring process
> restart. The spec must state that a synchronously-hung executor cannot be preempted;
> its arms are fenced by ownership-generation bump on expiry and its late commits
> rejected per I4.3′. No clause may claim an arm-duration bound that M7 `finish_attempt`
> does not check unless the finisher is required to check it (I1.2′′).

> **I1.2′′ (amended)** Evidence is evaluated by the named finisher as: an *atomic*
> observation of (owning query snapshot, scope stamp) — via a single snapshot-scoped
> read, never two separate reads — taken *after* the attempt's load activation and
> re-checked at `finish_attempt_at` time; snapshot `Ready|Empty` with
> `refreshing=false`, scope stamp equal to the current M5 durable generation, and load
> sequence ≥ the sequence sampled and durably recorded at attempt claim (the sampling
> actor and store are named here). Publication by any other actor (bootstrap epochs,
> adoption reloads, listener reloads) does not satisfy this predicate for this attempt:
> the sequence advance must be attributable to this attempt's activation. The load-
> sequence and atomic stamp inputs are **not** provided by frozen M1's public surface
> (`snapshot()` carries neither; the scoped snapshot is crate-internal and carries no
> sequence); this specification names a finisher sampling surface as new M8/M1-additive
> work and does not claim frozen code provides it. Bulk alternative unchanged.

> **I5.4′ (amended clause)** … ∧ M7 validity/suspension claim gates (which carry **no**
> ordering content for dependency-free registrations, I1.3′). The planner loop duties
> are exhaustively: `promote_retry_due`, `expire_claims`, deadline timers (I7.3′),
> entitlement-session revalidation (I4.2′), and foreign-claim detection (I1.1′):
> attempts claimed by a non-planner executor/claim_instance are a precondition
> violation the planner must detect and terminalize/report, not silently accommodate.

### Q2 — holds-with-missing-condition

Required correction (Ownership paragraph only; I2.1′–I2.5′ stand):

> **Ownership (replacement)** Class declaration: application at registration.
> Enforcement: planner admission (Q3). Hosts may request promotion only per I2.5′
> (non-in-flight registrations, or in-flight reclassification in the attach/leave plan
> transaction). Effective class *decreases* exactly when I2.5′ reclassification says so
> (waiter leave, host demotion signal) — never by waiting, never silently at claim
> time. The earlier blanket "demotion never happens implicitly" is deleted as
> contradicting I2.5′.

### Q3 — holds-with-missing-condition

Required additions:

> **I3.1′ (amended)** … Planner slot release happens exactly at the `finish_attempt`
> outcome recording for ordinary work (or delegated terminal sync), **or at the
> planner loop's `expire_claims` recording for expired arms (the expiry-recording
> actor named in I1.2′)**; not at executor pause signals.
>
> **I3.3′ (amended)** … a chunk is charged exactly once, at the transition where it
> becomes durable-and-counted in the session store. For ordinary (non-session) fetches
> the same exactly-once rule applies at the plan-store counting transition, named here
> as the metering authority for sessionless fetches; "session store" in I3.3′/I10.2′
> means the plan/session store of I10.1′ for all fetch kinds. Refill uses the I5.2′
> clock *as amended for restart epochs* (I5.2′′).

### Q4 — fails

Required corrections:

> **I4.2′ (amended)** … M6 supplies only the entitlement predicate (grant currently
> held for the bound scope — a predicate **unavailable until the I5.1′ observation
> surface is elected and built**, including for session creation), revalidated at
> session create, at **every arm boundary**, at `Verifying`, and at first use.
> Detection latency is bounded by max(declared poll staleness under I5.1′ election
> (b), arm-boundary revalidation interval); the spec claims no tighter bound. The probe
> operation for election (b) is named (which frozen/new call returns revoked-access,
> naming the `RecordScope` a subset maps to, and its cost bound).
>
> **I4.3′ (amended)** Revocation fencing, session-store half unchanged. Attempt-
> ownership fencing is cross-store and is therefore a *protocol*, stated here: the
> planner writes the current attempt ownership generation into the session store in
> the plan transaction that *precedes* reclaim or arm start; a chunk commit whose
> reported attempt generation does not equal the session store's recorded generation
> is rejected (fail-closed on disagreement between stores); expiry (`expire_claims`)
> and recovery (`recover()`) invalidate the recorded generation at the next planner
> loop turn, and commits in that window are rejected by the session-generation bump
> that revocation/terminalization performs in the same store. The spec must not claim
> atomic checking of M7-store state from a session-store transaction. Blob storage
> vs session-record storage domains, and the orphan-scan/re-purge duty over the blob
> domain, are named here.
>
> **I4.1′ (amended)** … chunk reports go to the session store only, fenced per
> I4.3′ as amended.

### Q5 — fails

Required corrections:

> **I5.1′ (amended)** … election (b) names its probe: the exact operation by which the
> host learns grant-held/revoked for a subset identity (including the
> subset→`RecordScope` mapping under scope-generation rotation), its maximum staleness,
> and its cost bound. Until one election is built, entitlement triggers **and** the
> I4.2′ session predicate are unavailable. (U9 row corrected accordingly; §11.)
>
> **I5.2′′ (new, restart epochs)** The monotonic source's epoch is declared at
> engagement and a clock-epoch identifier is durable plan state (I10.1′). Durable
> monotonic stamps (trigger TTLs, `retry_not_before_ms`, refill timestamps) either
> (i) carry a wall-clock pair recorded at stamp time and are re-anchored at engagement
> under a new epoch with declared skew tolerance, or (ii) are explicitly restarted per
> artifact class at engagement (leases are void post-restart by definition). The
> election per class is stated here; bare monotonic stamps must not be compared across
> epochs. In-process wall steps still do not affect eligibility.

### Q6 — holds-with-missing-condition

Required correction:

> **I6.2′ (amended)** … Waiter-state durability is elected **per class in this table**
> (LoginCritical/Foreground: durable; Background/Bulk: ephemeral — or the spec's chosen
> table, stated numerically here, not by reference): durable classes persist the waiter
> set in the plan store (I10.1′ list amended to include waiter sets); ephemeral classes
> persist none, and recovery of an ephemeral-class execution with no durable waiters is
> *expected*, handled by the pause/cancel rule without consuming episode budget or
> counting as abandonment. The sentence "both readings are stated, one is chosen" is
> deleted; the table above *is* the election.

### Q7 — fails

Required corrections:

> **I7.1′ (amended, election (a) mechanics)** Election (a) is implemented by exactly one
> of: (i) the host `fetch_remote` closure omits planner-registered sections before
> returning the snapshot — in which case planner registration for a key must precede
> `bootstrap()` (ordering duty: host registers the critical set before calling
> `bootstrap`), "excluded" means excluded from apply (wire bytes already spent are
> acknowledged), and no spine change is claimed; or (ii) a named spine/bootstrap
> filter surface, admitted as an M5 change. Election (b) names its finisher: the host
> that receives `BootstrapOutcome` completes the planner work with I1.2′′ evidence
> (as amended) or the planner work is not created for bootstrap-covered keys. Silent
> double-fetch and silent bypass remain forbidden, and registration-after-bootstrap-
> start for a snapshot-covered key is a typed violation, not silent.
>
> **I7.1′ (amended, bootstrap window)** No planner claim for a bootstrap-covered key
> may *complete* (evidence-satisfy) during the bootstrap window on the strength of an
> epoch swap: evidence for claims begun before `bootstrap()` returns is re-sampled
> after return (I1.2′′ as amended). Alternatively the spec elects "no planner claims
> until bootstrap return" for covered keys and prices the delay into I7.3′ deadlines.
> One reading is chosen here.
>
> **I7.3′ (amended)** Critical deadlines start at a stated point for **every**
> `BootstrapOutcome` (default: `bootstrap()` entry for the remote-fetch-inclusive
> budget, so a hung `fetch_remote` is inside the deadline; the `Blocked` parenthetical
> in I7.1′ is subsumed). Expiry during bootstrap changes presentation only and must not
> cancel the bootstrap's own epochs (which are not planner arms); resource release for
> planner arms follows I1.2′/I3.1′ as amended.

### Q8 — holds-with-missing-condition

Required correction:

> **I8.2′ (amended)** Cancellation is a planner-side terminal disposition plus, for
> non-in-flight work, M7 `cancel_work`. Order is normative: (1) planner durably records
> the cancellation tombstone in the plan store **before** requesting arm cancellation
> (tombstones are I10.1′ durable contents); (2) executor finishes `Abandoned`;
> (3) the planner loop — the actor that observes the finish, with a declared maximum
> observation interval, same status as the I5.4′ `promote_retry_due` duty — immediately
> calls `cancel_work`. `recover()` (M7-internal) is **not** fenced by the tombstone and
> may resurrect the work to `Eligible` under SafeRetry; therefore I10.2′ recovery
> gains step (0): after any `recover()`, before any `evaluate`-driven claim, the
> planner reconciles tombstones — every tombstoned work found non-terminal is
> `cancel_work`ed (or confirmed terminal) before the planner loop resumes, and any
> foreign claim of a tombstoned work in the window is an I1.1′ violation to be
> detected per I5.4′ as amended. The phrases "same planner transaction domain" and
> "recovery passes fenced from resurrecting it" are deleted as unimplementable claims
> across the elected two-store split. Reason/delegated sentences unchanged.

### Q9 — holds-with-missing-condition

Required corrections:

> **I9.1′ (amended)** Retry budgets are planner-owned and durable per fetch *episode*.
> An episode key is defined here as (fetch identity per I6.1′, episode nonce minted at
> episode creation and recorded durably with the identity→episode pointer in the plan
> store); work re-registration for crash recovery reuses the episode (pointer unchanged,
> work_id may change); manual retry after terminalization mints a new nonce (fresh
> budget); re-trigger of a non-terminal identity never mints a nonce. Episode-attempt
> consumption is recorded in the plan/session store (I10.1′) and reconciled at recovery
> as max(plan count, M7 attempt-history count over the episode's works) so a crash
> between M7 outcome recording and plan increment cannot resurrect budget; the
> increment's actor is the planner loop observing the finish/expiry (I1.2′/I5.4′).
> Remainder unchanged.
>
> **I9.3′ (amended)** … (c) finish-time fence rejections *and planner-observed lease
> expiries* after execution began — consume one episode attempt… (actor per I9.1′).

### Q10 — fails

Required corrections:

> **I10.1′ (amended)** Durable contents additionally: cancellation tombstones (I8.2′),
> waiter sets for classes elected durable (I6.2′ table), episode keys/pointers and the
> clock-epoch identifier (I9.1′, I5.2′′), claim-time sequence samples (I1.2′′).
>
> **I10.2′ (amended)** Recovery steps gain step (0) tombstone reconciliation (I8.2′ as
> amended) before any claim, and step (3): clock-epoch re-anchoring/restart per
> I5.2′′ applied to all durable monotonic stamps before any `promote_retry_due`/
> `expire_claims` call. Steps (1)–(2) unchanged.
>
> **I10.3′ (amended)** Scope fencing bridge, as host/planner obligations with performable
> ordering: on every M5 **switch or clear** (not adoption — adoption returns the same
> generation and must not advance M7 validity), the host advances the corresponding M7
> validity generation **before calling** `begin_scope`/`clear_scope` (the reset and its
> listener dispatch inside those calls are the exposure; advancing after return is too
> late and is forbidden as the stated mechanism). Every fetch work is registered with
> `validity_scope = Some(...)` bound to its M5 handle's namespace (a `None` validity
> scope makes the bridge vacuous and is forbidden for planner-registered fetches), via
> the declared namespace→validity-scope mapping. Advancing while arms are live creates
> unfinishable attempts; their expiry/disposition follows I1.2′'s planner-loop duty.
> Remainder (handle checks at registration/claim/chunk/finish, `restamp_validity`
> only where declared, two-instance prohibition) unchanged — with adoption's
> stamped-generation-lag reset handled by I1.2′′ evidence re-sampling, not by validity
> advance.

## 6. Final recommendation

**Not stable for implementation design. One more revision round, minimal remaining set:**

1. **Planner-loop duty list** (I1.2′/I5.4′): `expire_claims` cadence, expiry recording
   actors, in-process UncertainOutcome disposition, foreign-claim detection, finish
   observation bound. (§4.1, §4.3, §4.8)
2. **Finisher sampling surface named as new** + atomicity/attribution/claim-time sample
   (I1.2′′). (§4.2)
3. **Cross-store fence protocol** for attempt ownership generation (planner-written
   session-store record, fail-closed disagreement), blob/record domains and orphan
   scan (I4.3′). (§4.4)
4. **Entitlement probe named** for election (b), subset→RecordScope mapping, per-arm
   revalidation + honest detection bound; U9 rescoped to include the I4.2′ predicate
   (I5.1′/I4.2′/§11). (§4.5)
5. **Bootstrap mechanics elected**: host-closure filter + pre-bootstrap registration
   ordering + wire-bytes caveat, *or* admitted spine change; election (b) finisher;
   bootstrap-window claim rule; deadline start for all outcomes incl. hung
   `fetch_remote` (I7.1′/I7.3′). (§4.6, §4.7)
6. **Tombstone ordering + post-`recover()` reconciliation step (0)**, tombstones and
   waiter sets and clock epoch added to I10.1′, waiter-durability table filled in
   (I8.2′/I10.2′/I6.2′). (§4.8, §2/Q6)
7. **Episode keying + counter reconciliation** (identity+nonce pointer;
   max(plan, M7 history) at recovery) (I9.1′). (§4.9)
8. **Clock restart epochs** per artifact class (I5.2′′) and **performable scope-bridge
   ordering** (advance before `begin_scope`/`clear_scope`, adoption excluded,
   non-`None` validity scope mandated) (I10.3′). (§4.10, §4.11)

Plus the §3 housekeeping: §11 dead I-numbers (U2/U4/U5/U6, U9 scope), Q2 Ownership
demotion sentence, bare-"generation" instances vs the terminology clause, election-(a)
label overloading, and the frozen-compatibility paragraph's unacknowledged new surfaces.

What *holds* and should not be reopened in round 3: the placement instinct and I1.1′
precondition framing; I1.3′ planner-owned graph election; all of Q2's arithmetic
(I2.2′–I2.5′ modulo the Ownership sentence); I3.1′–I3.4′ as amended in §5/Q3; the
M8-owned session state machine and same-store revocation fence (I4.1′/I4.3′ session
half, I4.4′ veto); planner TTLs + `promote_retry_due` duty (I5.3′/I5.4′); coalescing
identity + supersede-via-cancel (I6.1′/I6.3′); shell-interactive/deadline separation
(I7.2′–I7.4′); two-step cancellation + `fail_refresh_no_retry` core (I8.2′ order aside,
I8.3′); planner episode budgets + `can_retry` coupling (I9.2′/I9.3′ taxonomy); durable
definitions + SafeRetry session-authoritative reconciliation (I10.1′/I10.2′ cores).
Round 3 is a duty/actor/atomicity pass over text that is, for the first time, stating
the right invariants — it must not relitigate the elections.
