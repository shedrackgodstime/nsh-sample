# Module 8 Specification — Adversarial Audit 3

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 3,
spec-audit-1 + spec-audit-2 corrections folded in). **Method:** contract-level only, as in
audits 1–2: every audit-2 §5 required correction was quoted in its home clause and checked
for full-strength landing and cross-clause propagation (§2); only round-3 additions and
their compositions were then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit2:`), the frozen
contracts `docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,spec-audit-2}.md`. The settled core of
audits 1–2 (placement election, planner-owned graph, class arithmetic, session state
machine, two-step cancellation core, episode-budget ownership, SafeRetry reconciliation
core) is not re-litigated. Nothing was edited except this file; the specification was not
modified.

**Headline:** round 3 is the first revision in which audit 2's text landed *almost
verbatim everywhere* — including §5's exact replacement drafts for I1.2′/I1.2′′,
I8.2′, I9.1′, I10.3′. The remaining failures are therefore no longer missing elections.
They are (a) three places where the landed draft itself asserts a mechanism that does not
operate as stated in the window it claims to close — the cross-store attempt fence
(I4.3′, §3.3), token attribution in the evidence predicate (I1.2′′, §3.2), and clock
re-anchoring of M7-owned stamps (I5.2′′, §3.6); (b) two places where the landed text is
present in the wrong clause or contradicted inside its own sentence — the critical
deadline start (I7.1′ parenthetical vs I7.3′ silence, §2.2/§3.4) and the "exhaustive"
planner-loop duty list (I5.4′, missing three duties other clauses impose, §2.2/§3.1);
and (c) observation surfaces that exist only at store-port level, not on the coordinator
surface the spec says the planner consumes — episode-history counting (§3.5) being the
sharpest. One question (Q4) still fails. The rest are holds-with-missing-condition with
exact text in §4. **Not stable for implementation design; one further text-only round
(§5) closes the set without reopening any election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds-with-missing-condition** | I1.2′ planner-loop duties and I1.2′′ sampling-surface naming landed verbatim; token gloss does not bind the sampled sequence to this attempt's swap (§3.2), the frozen-compatibility paragraph still reads as a no-new-surface claim (§2.3), and I5.4′'s `evaluate` conjunct was not narrowed as audit2 §5 required (§2.1). |
| Q2 Classes/ordering | **holds** | I2.2′–I2.5′ stand from round 2; the Ownership replacement landed verbatim (spec:205-212) and "demotion never" survives only as its deletion notice. |
| Q3 Budgets | **holds-with-missing-condition** | I3.1′ expiry-recording slot release and I3.3′ sessionless metering authority landed; refill still cites only the pre-epoch clock (spec:251) and bare-"generation" instances remain against the terminology clause (§2.3). |
| Q4 Bulk sessions | **fails** | Entitlement half landed (I4.2′/I5.1′ probe, per-arm bound). The attempt-ownership fence protocol as ordered does not fail closed in the expiry→next-turn window, does not fence a stale executor after a pre-reclaim write, and defers blob/record domains to an unnamed declaration (§3.3). |
| Q5 Triggers/clock | **holds-with-missing-condition** | Probe named, U9 rescoped, restart epochs elected — but re-anchoring/restart is unperformable as stated for M7-owned stamps (`retry_not_before_ms`, `claim_expires_at_ms`: no restamp surface, no wall pair), and I5.4′'s "exhaustive" list omits duties I1.2′/I8.2′ impose (§2.2, §3.6). |
| Q6 Coalescing | **holds** | Waiter-durability table landed as a normative election (spec:455-463); identity/episode keying consistent with I9.1′/I10.1′. Bare `I10′` citation at spec:448 is housekeeping only (§2.3). |
| Q7 Critical path | **holds-with-missing-condition** | Filterer elected ((i) host closure / (ii) admitted spine surface), finisher and window rule named; but Blocked's deadline start contradicts the uniformity claim inside one parenthetical, I7.3′ (the home clause) states no start rule, and bootstrap wire bytes are acknowledged without a budget disposition (§3.4). |
| Q8 Cancellation | **holds-with-missing-condition** | Tombstone-before-request ordering, observer actor/interval, and step (0) landed verbatim; step (0) has no stated path when a foreign claim is already live in the window (`cancel_work` refuses live attempts), and delegated works are not carved out (§3.5). |
| Q9 Failure/retry | **holds-with-missing-condition** | Episode key (identity+nonce pointer) and max() reconciliation text landed; the history-count surface is unnamed (store-port `attempts()` exists, coordinator enumeration does not), the count as stated overcounts `Abandoned`/`Succeeded` outcomes, and I9.3′(c)'s "never recorded as M7 attempt outcomes" is false for expiries (§3.5). |
| Q10 Durability | **holds-with-missing-condition** | Step (0)/(3), durable-contents additions, and performable advance-before-`begin_scope` ordering landed; the bridge does not say *which* scope is advanced (outgoing vs incoming), names no source of truth for the namespace→validity-scope mapping, and `clear` has no namespace to key on (§3.7). |

## 2. Job 1 — Verification of audit-2 §5 corrections

### 2.1 Per-correction landing (quoted from round-3 spec)

"Full" = audit2 §5 required text present verbatim or stronger, in its home clause.
"Partial" = present but weaker in the specific way §3 demonstrates (asserted outcome
where the actor / sampling point / atomicity point / surface is still unnamed, deferred,
or contradicted by a companion clause).

**Q1 — I1.2′ (a): Full.**
Landed `spec:68-81`: "Arm bounds are enforced by the planner loop, not by executor
goodwill: the planner loop must (i) call `expire_claims(now)` on the I5.2′ clock at a
declared maximum interval, (ii) record episode-attempt consumption and slot release for
every expiry it observes (I3.1′/I9.3′ name the recording actor), and (iii) disposition
`Waiting(UncertainOutcome)` works in-process (SafeRetry recovery or
planner-terminalization per episode policy) without requiring process restart. A
synchronously-hung executor cannot be preempted; its arms are fenced by
ownership-generation bump on expiry and its late commits rejected per I4.3′." Verbatim
against audit2 §5/Q1. (Falsified only in composition: §3.1, §3.3.)

**Q1 — I1.2′′: Full textually, partial in force.**
Landed `spec:94-113`: "an **atomic** observation of (owning query snapshot, scope
stamp) — via a single snapshot-scoped read, never two separate reads — taken *after* the
attempt's load activation and **re-checked at `finish_attempt_at` time** … load sequence
≥ the sequence **sampled and durably recorded at attempt claim** (the sampling actor is
the claimer … and the sample is recorded in the plan store at claim). Publication by any
other actor (bootstrap epochs, adoption reloads, listener reloads) does not satisfy this
predicate … The load-sequence and atomic stamp inputs are **not** provided by frozen
M1's public surface … this specification names a **finisher sampling surface as new
M8/M1-additive work** and does not claim frozen code provides it." Every element of
audit2 §5/Q1 present. The one round-3 addition — "(the finisher's activation record:
load generation token issued for this attempt)", `spec:107-108` — is the weak point
falsified in §3.2.

**Q1/Q5 — I5.4′ amended clause: Partial (two defects).**
Landed duty list `spec:420-426`: "The planner loop duties are exhaustively:
`promote_retry_due`, `expire_claims` (I1.2′), deadline timers (I7.3′),
entitlement-session revalidation (I4.2′), and foreign-claim detection (I1.1′): attempts
claimed by a non-planner executor/claim_instance are a precondition violation the
planner must detect and terminalize/report, not silently accommodate." — present.
Missing: audit2 §5/Q1's narrowing of the eligibility formula. Landed formula
`spec:415-417` still reads "Eligibility = trigger-fired ∧ gates-fresh ∧ budget-admitted
∧ M7 `evaluate`/claim gates", with no "validity/suspension gates (which carry **no**
ordering content for dependency-free registrations, I1.3′)" qualifier. And "exhaustively"
is false against the spec's own other clauses (§2.2).

**Q2 — Ownership replacement: Full.** `spec:205-212` verbatim, including "Effective
class *decreases* exactly when I2.5′ reclassification says so (waiter leave, host
demotion signal) — never by waiting, never silently at claim time. The earlier blanket
"demotion never happens implicitly" is deleted as contradicting I2.5′."

**Q3 — I3.1′: Full.** `spec:223-228`: slot release "exactly at the `finish_attempt`
outcome recording … **or at the planner loop's `expire_claims` recording for expired
arms (the expiry-recording actor named in I1.2′)**; not at executor pause signals".

**Q3 — I3.3′: Partial (citation only).** Metering authority landed `spec:240-245`:
"For ordinary (non-session) fetches the same exactly-once rule applies at the plan-store
counting transition, named here as the metering authority for sessionless fetches;
"session store" in I3.3′/I10.2′ means the plan/session store of I10.1′ for all fetch
kinds." But refill landed as "Token refill uses the I5.2′ clock discipline"
(`spec:250-251`), where audit2 §5/Q3 required "the I5.2′ clock *as amended for restart
epochs* (I5.2′′)". Substantively I5.2′′ lists refill timestamps among durable stamps
(`spec:398`), so the invariant survives; the home-clause citation is weaker. §4/Q3.

**Q4 — I4.2′: Full.** `spec:294-301`: predicate "**unavailable until the I5.1′
observation surface is elected and built**, including for session creation),
revalidated at session create, at **every arm boundary**, at `Verifying`, and at first
use … bounded by max(declared poll staleness under I5.1′ election (b), arm-boundary
revalidation interval); the spec claims no tighter bound."

**Q4 — I4.3′ fence protocol: Full textually, fails in force (§3.3).**
Landed `spec:321-336` near-verbatim, including "(fail-closed on disagreement between
stores)" and "The spec must not claim atomic checking of M7-store state from a
session-store transaction." Two weakenings vs audit2 §5/Q4: (1) blob/record domains —
audit2 required they "are named here"; landed: "Blob storage vs session-record storage
domains, and the orphan-scan/re-purge duty over the blob domain (keyed by session), are
named in the session-store declaration" (`spec:333-336`) — i.e. named nowhere yet, actor
and cadence for the scan unstated. (2) The ordering sentences themselves do not close the
window they describe (§3.3).

**Q5 — I5.1′ probe: Full.** `spec:371-378`: "Election (b) names its **probe operation**
here: the host periodically calls the elected probe (snapshot/catch-up `Revoked`
observation on the frozen M6 client surface, or the new view's query call), naming the
`RecordScope` each planner subset identity maps to (declared mapping per subset;
scope-generation rotation is translated through the map, never read as entitlement
loss), with a declared cost bound (probe interval × payload) counted in Q3 budgets."
Blocker scope landed twice over (`spec:378-380`: "entitlement triggers **and** the
I4.2′ session predicate are unavailable. … entitlement triggers are **unavailable**") —
redundant but not contradictory. (Frozen anchors: `snapshot`/`catch_up` return
`AccessError::Revoked` at `server_truth/mod.rs:1525-1528`, `:1546-1547`; neither method
advances a cursor itself, `:1530-1561`.)

**Q5 — I5.2′′ clock epochs: Full textually, partial in force (§3.6).**
Landed `spec:395-405` verbatim: epoch identifier durable, "(i) carry a wall-clock pair …
re-anchored at engagement under a new epoch with declared skew tolerance, or (ii) are
explicitly restarted per artifact class at engagement (leases are void post-restart by
definition). The election per class is stated in the endpoint declaration; bare
monotonic stamps must not be compared across epochs."

**Q6 — I6.2′ waiter table: Full.** `spec:455-463`: "**Waiter-durability election
(table, normative):** Critical/Foreground waiters are **durable** … Background/Bulk
waiters are **ephemeral** (persisted none; recovery … handled by the pause/cancel rule
without consuming episode budget or counting as abandonment). The sentence "both
readings are stated, one is chosen per registration class" is deleted; this table *is*
the election."

**Q7 — I7.1′ election (a) mechanics + finisher: Full textually, partial in two
companions (§3.4).** Landed `spec:486-508`: "(i) the host `fetch_remote` closure omits
planner-registered sections before returning the snapshot — planner registration for a
key must precede `bootstrap()` … "excluded" means excluded from apply (wire bytes
already spent are acknowledged), and no spine change is claimed; or (ii) a named
spine/bootstrap filter surface, admitted as an M5 change. Registration-after-bootstrap-
start … is a typed violation" and "(b) … the finisher is the host that receives
`BootstrapOutcome`, completing planner work with I1.2′′ evidence (as amended) or the
planner work is not created for bootstrap-covered keys." Frozen anchor confirms the
mechanics problem precisely: `bootstrap()` applies *all* returned sections
(`composition/spine.rs:814-816`) and loads all queries in both epochs
(`:777-780`, `:835-838`).

**Q7 — I7.1′′ bootstrap window: Full (per-deployment election).**
`spec:512-522`: "No planner claim for a bootstrap-covered key may *complete*
(evidence-satisfy) during the bootstrap window on the strength of an epoch swap:
evidence for claims begun before `bootstrap()` returns is re-sampled after return …
**Election:** planner claims for covered keys wait for bootstrap return … alternatively
claims may proceed but their completions are re-sampled post-return … One reading is
chosen per deployment and stated in the endpoint declaration". Audit2 §5/Q7 allowed
either reading; round 3 elects per-deployment recording rather than one reading in the
spec — acceptable election point, flagged only as weaker than "chosen here".

**Q7 — I7.3′ deadline start: Partial (wrong clause, self-contradictory).**
Audit2 §5/Q7 required the start rule *in I7.3′* for every outcome. Landed I7.3′
(`spec:532-539`) states no start point at all. The rule sits in I7.1′'s outcome mapping
(`spec:496-501`): "`Blocked` → no-baseline (critical deadlines start at bootstrap
return; for `Ready|Degraded` deadlines likewise start at bootstrap entry so a hung
`fetch_remote` is inside the budget — the deadline-start rule is uniform across
outcomes, R8-3), `DroppedStale|DroppedMismatch` → scope superseded …, `Failed` → treat
as `Blocked` plus diagnostics". "Start at bootstrap return" (Blocked) and "uniform"
cannot both hold; a hung `fetch_remote` returning `None` yields `Blocked`
(`composition/spine.rs:788-794`) after return, so the worst case is the one outside the
budget. §3.4/§4/Q7.

**Q8 — I8.2′: Full textually, partial in composition (§3.5).** Landed `spec:568-592`
verbatim: tombstone "before requesting arm cancellation", planner-loop observer "with a
declared maximum observation interval, same status as the I5.4′ `promote_retry_due`
duty", "`recover()` (M7-internal) is **not** fenced by the tombstone and may resurrect
the work to `Eligible` under SafeRetry; therefore I10.2′ recovery gains step (0)".
Anchor: `cancel_work` refuses live attempts (`lifecycle/mod.rs:2764-2770`) — the
live-foreign-claim fallback gap in §3.5.

**Q9 — I9.1′ episode keying + reconciliation: Full textually, partial in force (§3.5).**
Landed `spec:614-626`: "An **episode key** is defined here as (fetch identity per
I6.1′, episode nonce minted at episode creation and recorded durably with the
identity→episode pointer in the plan store) … reconciled at recovery as max(plan count,
M7 attempt-history count over the episode's works) … the increment's actor is the
planner loop observing the finish/expiry (I1.2′/I5.4′)." Surface, outcome-filtering,
and works-per-episode ledger unnamed (§3.5).

**Q9 — I9.3′: Partial.** Landed `spec:646-650` adds "planner-observed lease expiries"
to (c) as required, but omits audit2's "(actor per I9.1′)" in this home clause (actor is
named in I9.1′, so propagation holds by reference), and retains "`never recorded as M7
attempt outcomes (they record none)`" — false for expiries, which record `Interrupted`
(`lifecycle/mod.rs:1488`). §2.2, §3.5.

**Q10 — I10.1′ additions: Full.** `spec:665-669`: "cancellation tombstones (I8.2′),
waiter sets for classes elected durable (I6.2′ table), episode keys/pointers (I9.1′),
the clock-epoch identifier (I5.2′′), and claim-time sequence samples (I1.2′′)".
Omissions that §3 shows are load-bearing: recorded attempt ownership generations
(I4.3′ protocol writes them into the session store), attempt-id / works-per-episode
ledgers (I9.1′ counting), wall pairs for planner-owned stamps (I5.2′′(i)).

**Q10 — I10.2′ steps (0)/(3): Full textually.** `spec:680-691`: "**(0) tombstone
reconciliation** (I8.2′ as amended) before any claim … **(3) clock-epoch
re-anchoring/restart per I5.2′′ applied to all durable monotonic stamps before any
`promote_retry_due`/`expire_claims` call**." Ordering vs `recover()` itself unstated —
§3.6.

**Q10 — I10.3′ bridge: Full textually, partial in force (§3.7).** Landed
`spec:695-715`: "on every M5 **switch or clear** (not adoption — adoption returns the
same generation and must not advance M7 validity), the host advances the corresponding
M7 validity generation **before calling** `begin_scope`/`clear_scope` … Every fetch work
is registered with `validity_scope = Some(...)` bound to its M5 handle's namespace …
via the declared namespace→validity-scope mapping."

**Summary of Job 1 (landing):** 0 corrections missing. Partials: I1.2′′ in force,
I3.3′ citation, I4.3′ domains deferred, I5.4′ formula + exhaustive list, I7.1′/I7.3′
deadline start, I9.3′ actor/sentence, I10.1′ ledger omissions, I10.3′ direction/mapping.
§3 falsifies the round-3 additions behind each partial; §4 gives one replacement text
per question.

### 2.2 Propagation checks

- **Planner-loop actors (I1.2′/I3.1′/I5.4′/I9.1′/I9.3′): agree on expiry, disagree on
  exhaustiveness.** I1.2′(ii) planner loop records consumption+slot; I3.1′ slot release
  "at the planner loop's `expire_claims` recording" (spec:226-227); I9.1′ increment actor
  "the planner loop observing the finish/expiry (I1.2′/I5.4′)" (spec:625-626); I10.3′
  live-arm expiry "follows I1.2′'s planner-loop duty" (spec:707-708). Consistent.
  But I5.4′'s "exhaustively" list (spec:420-423) omits three duties the spec itself
  imposes elsewhere: (a) finish observation (I3.1′ release at finish recording and
  I9.1′ "observing the finish" require it; I8.2′ step (3) states it for cancellation
  only); (b) `Waiting(UncertainOutcome)` disposition (I1.2′(iii)) — including
  consumption recording for attempts interrupted by `recover()` rather than
  `expire_claims`; (c) tombstone reconciliation after *any* `recover()` (I8.2′/
  I10.2′ step (0)), which the in-process SafeRetry duty (I1.2′(iii)) can itself trigger
  mid-loop. An "exhaustive" list that omits its own clauses' duties is worse than no
  list: an implementer conforming to I5.4′ alone stalls slot release on the finish path
  and resurrects tombstoned work on the first in-process `recover()`.
- **Finisher sampling surface named everywhere cited: holds by reference, with two
  qualifications.** Every citation is by reference to I1.2′′ "as amended"/"per":
  I1.2′ (spec:81), I7.1′(b) (spec:505-506), I7.1′′ (spec:516-517), I7.2′ (spec:526),
  I9.2′ (spec:636), I10.1′ (spec:669), I10.3′ (spec:714). No citation re-claims frozen
  provision. Qualifications: (i) the frozen-compatibility paragraph (spec:142-148)
  still says the planner "consumes registration/evaluate/claim/finish exactly as frozen
  and adds no M7 surface" and "**M8 adds no query-manager API**" with no exception
  clause — the finisher surface is M1-additive, so the sentence is defensible only if
  read as "M8 itself adds none", which is not what it says in a paragraph headed
  *Frozen compatibility*; audit2 §3.7's requirement to acknowledge the three new
  surfaces there landed in I1.2′′/I7.1′/I5.1′ but not in the paragraph that asserts
  compatibility. (ii) I7.2′ needs a (snapshot, stamp) atomic pair for *presentation*,
  not finisher evidence; "per I1.2′′" imports the surface by reference — sufficient,
  but the spec never says the presentation observer is a finisher-sampling consumer.
  §3.2 treats the substantive gap (attribution).
- **Cross-store fence stated once, referenced consistently: stated once, referenced
  unevenly.** Single home in I4.3′ (spec:321-336). References: I1.2′ "fenced per I4.3′
  as amended" (spec:67-68) and "rejected per I4.3′" (spec:79); I3.3′ report tuple
  without citation (spec:236-238); I6.3′ "session/query commit checks the generation,
  I4.3′ pattern" (spec:468-469) — for ordinary query loads there is no session store
  and no session generation in the query commit path, so "pattern" is doing unexamined
  work (§3.3); I10.3′ "zombie chunk commits rejected by I4.3′ fencing" (spec:717-718).
  Internal tension: I4.3′ paragraph 1 bumps session generation on *revocation*
  (spec:309-311); the protocol paragraph claims window commits are "rejected by the
  session-generation bump that revocation/terminalization performs" (spec:330-331) —
  expiry disposition under SafeRetry is neither. §3.3.
- **Bootstrap election mechanics (I7.1′/I7.3′/I10.3′): inconsistent on deadline start,
  uncomposed on boot order.** Deadline start: §2.1/Q7 above. Boot order: I7.1′(a)(i)
  requires registration before `bootstrap()` (spec:488-490); I10.1′ requires verbatim
  re-registration "before any `evaluate`/`claim`" at boot (spec:669-671) — not "before
  `bootstrap()`". On a restart boot where the host calls `bootstrap()` before planner
  engagement/reload, the closure filter set is whatever the host declares ad hoc, and
  I7.1′'s typed-violation rule (registration-after-bootstrap-start) fires against the
  planner's own recovery registration. I10.3′ adds a third ordering (advance before
  `begin_scope`, spec:698-700) that precedes both. No clause composes the three into
  one boot sequence: advance → `begin_scope` → register/reload critical set →
  `bootstrap` → planner loop. §4/Q7 states it.
- **Tombstone step (0) (I10.2′) vs I8.2′: matching text, missing live-claim path.**
  Quotes agree (spec:578-583, spec:680-681). Neither states what step (0) does when the
  tombstoned work is already claimed by a foreign executor in the window — see §3.5.
- **Episode keying (I9.1′/I6.1′/I10.1′): consistent, ledger incomplete.** I6.1′ identity
  (spec:441) → I9.1′ nonce+pointer (spec:614-617) → I10.1′ durable episode
  keys/pointers (spec:667-668). I6.1′ fresh-work minting (spec:444-446) and I9.1′
  "re-trigger of a non-terminal identity never mints a nonce" (spec:619-620) agree.
  Missing durable: works-per-episode set and attempt-id ledger needed by I9.1′'s own
  reconciliation (§3.5).
- **Clock epochs (I5.2′′/I10.2′ step (3)): consistent text, inconsistent citations,
  unowned stamps.** Step (3) orders re-anchoring before `promote_retry_due`/
  `expire_claims` (spec:690-691) — but I1.2′(i) says `expire_claims(now)` "on the I5.2′
  clock" (spec:70), I3.3′ refill "uses the I5.2′ clock discipline" (spec:251), I7.3′
  timers "on the I5.2′ clock" (spec:533), I9.1′ finish "with the planner clock
  (I5.2′)" (spec:630): every consumer cites the pre-epoch clause. And I5.2′′'s
  enumerated stamps (spec:397-399: "trigger TTLs, `retry_not_before_ms`, refill
  timestamps") omit `claim_expires_at_ms` from the list while its election (ii) invokes
  leases. §3.6.
- **Scope bridge (I10.3′) vs I1.2′′ evidence re-sampling: intent consistent,
  mechanism insufficient.** I10.3′: "adoption's stamped-generation-lag reset is handled
  by I1.2′′ evidence re-sampling, not by validity advance" (spec:713-715). I1.2′′
  excludes adoption-reload publications by attribution sentence (spec:103-108) whose
  token gloss does not implement the exclusion (§3.2). The cross-reference therefore
  points at a predicate that, as glossed, admits the adoption interleaving.

### 2.3 Whole-spec greps — stale companions

**Clean:** "demotion never" appears only in the deletion notice (spec:211-212). No
"lane unblocks"-class remnant; bare "unblock" once, in context (spec:567). No "M7
attempt budget" except I9.1′'s prohibition (spec:628-629). No "waiter claim" except the
negating definition (spec:446). §11 primes fixed: U2 "(I3.1′–I3.4′)" (spec:730), U4
"(I7.3′)" (spec:732), U6 "(I6.1′); supersede mechanics in I6.3′" (spec:734), U5 cite
"(I4.4′)" (spec:733), U9 rescoped to include I4.2′/I4.3′/I8.1′ (spec:737).

**Stale / contradicting:**

1. **Terminology clause still false as a conformance statement.** Spec:13-14 forbids
   bare "generation"/"claim"/"session" ("qualified everywhere"). Bare uses remain:
   "reports with stale generation/sequence are ignored" (spec:238); "an in-flight
   executor commit with the old generation is rejected" (spec:311); "session/query
   commit checks the generation" (spec:469); "adoption returns the same generation"
   (spec:697, M5-implied); "namespace + generation + owner_epoch" (spec:709-710);
   "stamped-generation-lag" (spec:713); "an owner generation fenced like M5's"
   (spec:717 — a *new* generation concept, planner-instance owner generation,
   conflated by name with M7 ownership generation and M5 owner_epoch).
2. **Bare `I10′` citations** at spec:448 (waiter durability; intended I6.2′ table +
   I10.1′) and spec:564 ("validity re-stamp rules (I10′)", intended I10.3′).
3. **U5 seed position** (spec:733): "framework fixes the delete-time veto and
   no-evict-displayed rule" — I4.4′ (spec:337-344) contains no no-evict-displayed rule;
   the phrase is a round-1 remnant now attached to a primed citation.
4. **Election-label overloading persists.** "(a)"/"(b)" denote: ordinary/delegated
   shapes (I1.2′, spec:65,81), new-view/poll probe (I5.1′, spec:367-370),
   bootstrap-exclusion/bootstrap-sections (I7.1′, spec:483,502), taxonomy limbs
   (I9.3′, spec:643-652). Spec:147 "in Q7 (election (a))" is disambiguated only by
   location. Cosmetic — but the document's failure mode is silent conflation, and
   round 3 added more elections without renaming any.
5. **Frozen-compatibility paragraph vs named new surfaces** (spec:142-148): see
   §2.2. The paragraph acknowledges none of the three surfaces round 3 now names
   (finisher sampling, bootstrap filter option (ii), entitlement probe options).
6. **I9.3′(c) "never recorded"** (spec:650-651) vs `expire_claims` recording
   `Interrupted` (`lifecycle/mod.rs:1488`) — see §2.1/Q9.

## 3. Job 2 — Falsifying the round-3 additions

Only compositions created or exposed by round-3 text are attacked here; round-2
settled cores are cited only where a round-3 addition leans on them.

### 3.1 Planner-loop expiry duty: liveness across restart and the observation surface

Round-3 addition: I1.2′(i)–(iii) + I5.4′ duty list + I3.1′/I9.1′ recording actors.

- **Observation surface is thinner than the duty.** `expire_claims` returns a count
  only (`lifecycle/mod.rs:1479`, `:1518`: `Result<usize, …>`). "Record episode-attempt
  consumption and slot release for *every expiry it observes*" (spec:71-73) is
  performable for planner-claimed arms only by polling `work(id)`/`attempt(id)`
  (`:905`, `:911`) for attempt ids the planner itself minted — ids that are *not* in
  I10.1′'s durable list (in-memory knowledge suffices intra-process, so this is not a
  fail; but the spec never names the polling surface, and for *foreign* claims the
  planner does not know attempt ids at all). Foreign-claim detection (I5.4′) by
  polling its known work_ids can detect an ownership-generation/state change without a
  planner claim record, but `executor_id`/`claim_instance` live on `AttemptRecord`
  (`:324`, `:333`), unreachable without enumerating attempts — store-port only (§3.5).
  The duty "detect and terminalize/report" (spec:423-426) therefore has no named
  sampling point for the claim_instance half it cites.
- **Cadence vs epoch (restarted leases).** Pre-restart claim stores
  `claim_expires_at_ms` in the M7 store (`:1249`, `:329`). Post-restart, election
  (ii) declares leases "void … by definition" (spec:402-403) — a definition does not
  void an M7 record. The actual voiding mechanism is `recover()`: foreign-instance
  live attempts are orphan-interrupted (`:3150-3161`, ownership bump `:3163`), but
  *own*-instance live attempts are never orphan-interrupted (`:3142-3148`). The
  coordinator's `instance_id` is host-supplied at construction (`:670` area,
  `instance_id` stored on the coordinator) and the spec nowhere mandates a fresh
  claim_instance per process epoch. Interleaving: host reuses a deterministic instance
  id across restart (nothing forbids it) → `recover()` skips the dead arm as "own" →
  step (3) re-anchoring runs → planner calls `expire_claims(new_epoch_now)` with
  new-epoch `now` < old-epoch `claim_expires_at_ms` → `<= now_ms` false forever
  (`:1485`) → live zombie attempt blocks `claim_attempt` (`ClaimConflict`, `:1195-1201`)
  and slot release indefinitely. Conversely with a fresh instance id, `recover()`
  orphans the attempt and records `Interrupted` — but consumption recording for
  recover-interrupted (not expire-observed) attempts is assigned to no duty (I1.2′(ii)
  covers "every expiry it observes"; I9.1′ actor observes "finish/expiry", spec:625-626;
  `recover()` decisions are returned (`:2784`, `:3298`) and *could* be the observation
  point — the spec does not say so). Step (3)'s ordering ("before any
  `promote_retry_due`/`expire_claims` call", spec:690-691) is also silent on ordering
  vs `recover()` itself, which step (0) presupposes already ran.
- **Cadence vs lease length is unrelat­ed.** "Declared maximum interval" (spec:70-71)
  has no stated relationship to arm lease durations: with cadence C and lease L, an
  arm's slot/episode recording can lag expiry by C, and arms with L < (arm duration + C)
  expire routinely. The fence window of §3.3 is exactly this lag. At minimum the spec
  should state the declared interval bounds the *recording* lag (it implicitly does)
  and must be declared relative to the minimum lease it supervises. Missing condition,
  not a fail on its own.
- **In-process SafeRetry disposition vs suspension.** I1.2′(iii) elects "SafeRetry
  recovery" in-process. `recover()` returns `InvalidTransition` while the coordinator
  runtime is Suspended/Terminated (`:2785-2790`), while `expire_claims` has no runtime
  check. During suspension the disposition duty silently cannot run via `recover()`;
  the spec's alternative "or planner-terminalization" covers it only if episode policy
  elects terminalization — unstated fallback. Missing condition.

### 3.2 Finisher sampling surface: naming is necessary, token attribution is not sufficient

Round-3 addition: naming the surface as new M8/M1-additive work (spec:112-113) + the
token parenthetical (spec:107-108).

Naming *does* propagate: every citation imports I1.2′′ by reference (§2.2), and none
re-claims frozen provision. I7.1′(b)'s host finisher "(as amended)" (spec:505-506)
inherits the naming. Two residual defects falsify the predicate as glossed:

- **Issuance ≠ attribution.** Frozen activation binds a pending state to a generation
  token and drops it if superseded: `activate_pending_scoped` takes the pending slot
  and returns `None` if `generation_token != inner.generation` (query/mod.rs:670-672)
  or scope mismatches (`:674-676`). `begin_refresh` bumps generation and returns the
  token (`:766-770`); `refresh()` keeps its token local, using it only for the failure
  path (`:1368`, `:1387`), then `reload_one` prepares a *new* pending generation
  (`:1383`). So for the ordinary `refresh()` load path the executor/finisher never
  receives a token at all, and for every path a token *record of issuance* survives
  supersession: interleaving (audit2 §4.2(iii), still live) — finisher's token T
  issued; adoption lag reset bumps generation (`:467`) and, if state was non-initial,
  sequence (`:474-476`); listener/bootstrap reload publishes `Ready` stamped G at
  seq+2; finisher samples (Ready, stamp G, seq ≥ claim seq) with issuance record T in
  hand — every conjunct and the parenthetical satisfied, although T's pending was
  dropped and the data came from another actor. The parenthetical defines attribution
  as the existence of an issuance record; the predicate needs the sampled sequence to
  be the sequence *of the swap activated under T* (T still current at its swap, no
  intervening reset/epoch supersession). Since the surface is new work, the spec can
  require exactly that binding at contract level ("a named surface providing
  token-bound sequence") without designing it — currently it requires only that inputs
  be sampled atomically, which a conforming surface returning (state, stamp,
  latest_seq, token_issued) would satisfy while failing the intent.
- **Frozen paragraph.** §2.2(i): spec:146 "M8 adds no query-manager API" sits in the
  frozen-compatibility paragraph that an implementer reads as "no M1 change needed".
  The surface is M1-additive; the paragraph must carry the exception or the naming in
  I1.2′′ is contradicted at the paragraph's level of generality.

### 3.3 Cross-store fence protocol: the stated ordering does not fail closed

Round-3 addition: I4.3′ protocol paragraph (spec:321-336), referenced by I1.2′/I6.3′/
I10.3′. Frozen anchors: ownership generation is bumped inside M7 transactions —
claim (`:1241-1256`), expiry (`:1506`), recovery (`:3163`) — none of which can write
the session store; I10.2′ declines the single-domain election (spec:692-694).

- **Pre-reclaim write fences nothing.** "The planner writes the current attempt
  ownership generation into the session store in the plan transaction that *precedes*
  reclaim or arm start" (spec:323-324). Before reclaim (claim), the current M7
  generation is the pre-claim value N — which is precisely the value the stale
  executor reports. After reclaim bumps M7 to N+1 (`:1241`), the session store still
  records N, so (a) stale commits reporting N *pass*, and (b) legitimate commits
  reporting N+1 *fail* — liveness inverted, safety absent — until some unstated second
  write. The only reading that works is write-after-claim-before-handoff (planner
  learns N+1 from the returned `AttemptRecord`, `:1242-1251`), which "precedes
  reclaim" contradicts and which leaves the claim→write gap in which stale commits
  (recorded N, reported N) still pass. A two-write protocol (invalidate *before*
  reclaim, record *after* claim before handoff) closes both; round 3 states one write
  at the wrong point.
- **Expiry window: the claimed rejection mechanism does not exist for SafeRetry.**
  "expiry (`expire_claims`) and recovery (`recover()`) invalidate the recorded
  generation at the next planner loop turn, and commits in that window are rejected by
  the session-generation bump that revocation/terminalization performs in the same
  store" (spec:328-331). During the window (bounded only by declared cadence, §3.1)
  the session store records the expired arm's generation and session generation is
  unbumped — expiry is not revocation, and SafeRetry disposition (I1.2′(iii)) is
  expressly *not* terminalization. A slow executor committing after lease expiry but
  before the next loop turn passes both checks; its chunk is "durable-and-counted"
  (spec:306-307) and charged (I3.3′). The sentence claims rejection by a bump that, on
  the spec's own dispositions, does not occur. This is the audit-2 §4.4 interleaving
  re-dressed: the protocol names actors and a fail-closed rule but at the wrong points
  in the ordering relative to the M7 bumps it cannot atomically observe. Honest
  alternatives exist (pre-expiry invalidation scheduled at the known
  `claim_expires_at_ms`; or interim-chunk disposal on detection, mirroring the
  revocation sentence at spec:318-321) — round 3 elects neither and claims rejection.
- **Self-reported fence input.** Commits are checked as "reported attempt generation
  does not equal the session store's recorded generation" (spec:324-326); the report
  tuple is executor-supplied (I3.3′, spec:236-238). The session-store half compares
  against store-side state (sound); the attempt half compares a self-report against a
  planner-written record — a buggy executor copying the recorded value from a status
  read passes. M7's finish check is store-side (`:1411-1416`) but covers finish, not
  chunk commits. The spec should state the recorded generation is the authority and a
  report is evidence of the *claimer's handed* generation, not a credential — or scope
  the fence to correct-but-stale executors explicitly (host-honesty trust is stated for
  metering, spec:245-247, not for fencing).
- **Ordinary (non-session) loads via I6.3′ "pattern".** I6.3′ (spec:467-469)
  supersede relies on "session/query commit checks the generation, I4.3′ pattern" —
  but a query load commits by swapping M1 state; there is no session-store transaction
  to check a recorded generation in, and the only generation check on that path is at
  `finish_attempt_at` (`:1411-1422`), after the swap. The supersede sequence itself
  (cancel → await finish → register fresh, spec:465-467) is the real fence for
  cooperative executors; the "pattern" sentence claims a second, nonexistent one.
  For hung executors the await-finish limb is the liveness rub (cf. §3.1), not the
  generation check.
- **Blob/record domains deferred.** Spec:333-336 names the domains only as future
  declaration content (see §2.1/Q4). Chunk bytes durable *before* progress record
  (spec:304-305) across two domains needs the orphan-scan actor/cadence here, not in a
  declaration the spec does not contain.

Verdict consequence: Q4 **fails** on the attempt-ownership half only; the session-
generation/revocation half (spec:308-320) holds as in round 2.

### 3.4 Bootstrap filterer: wire bytes acknowledged, budget disposition absent

Round-3 additions: election (a)(i)/(ii) mechanics (spec:486-493), deadline-start
parenthetical (spec:497-500), I7.1′′ window rule (spec:512-522).

- **Wire bytes vs Q3.** "(wire bytes already spent are acknowledged)" (spec:491-492)
  acknowledges existence, not disposition. Under (a)(i) the host closure may fetch the
  whole server snapshot and drop planner sections before returning
  (`composition/spine.rs:763`, `:788`, `:814-816`): those bytes are spent outside
  planner admission (I2.2′), outside slot/token accounting (I3.1′/I3.3′), and outside
  the byte buckets whose durability I10.2′ step (2) asserts (spec:687-689). Worse,
  they can include exactly the bulk/pre-fetch payloads the planner deferred — the
  stampede half-avoided in apply terms, fully incurred in wire terms. The spec must
  elect: either omission at *request* construction (sections requested exclude planner
  sections; whole-snapshot-behind-closure forbidden under (a)(i)), or an explicit
  declaration that bootstrap wire cost under (a)(i) is unmetered baseline mechanics
  outside Q3/G with a host-declared bound. "Acknowledged" elects neither, and I1.4′'s
  sole-authority clause (spec:129-139) claims no other module retains a network-fetch
  *decision* — a whole-snapshot fetch behind the closure is one.
- **Deadline start contradiction.** §2.1/Q7: spec:497-500 asserts Blocked starts "at
  bootstrap return", Ready|Degraded "likewise … at bootstrap entry", rule "uniform".
  Frozen `Blocked` is produced after `fetch_remote` returns `None`
  (`composition/spine.rs:788-794`); a uniform entry start would make the Blocked
  deadline already partly elapsed at return — apparently intended ("likewise") but
  contradicted by the main clause it modifies. `Failed` → "treat as `Blocked`"
  inherits the ambiguity. I7.3′, the home clause audit2 required the rule in, states
  only that expiry "changes presentation only" (spec:533-534) — and audit2's required
  "must not cancel the bootstrap's own epochs" sentence also did not land (I7.3′
  triggers "the Q8′ cancellation path for the hung arm", spec:534-536; bootstrap
  epochs are not planner arms, so the sentence is needed to keep a deadline firing
  *during* bootstrap from routing into arm cancellation against the epoch loads).
- **Boot-order composition** (§2.2): registration-before-bootstrap (I7.1′) vs
  re-register-before-evaluate/claim (I10.1′) vs advance-before-`begin_scope`
  (I10.3′) never composed. On restart the closure's filter set must come from durable
  plan state loaded before `bootstrap()`; neither I7.1′(i) ("host registers the
  critical set before calling `bootstrap`", spec:489-490) nor I10.1′ states that
  reload-then-bootstrap ordering for the restart path.

### 3.5 Tombstone step (0), in-process recover, and episode reconciliation

Round-3 additions: I8.2′ ordering + step (0) (spec:568-583), I9.1′ keying +
max() reconciliation (spec:614-626), I9.3′(c) expiry limb (spec:646-650).

**Tombstone window — who blocks foreign claims? Nobody; and step (0)'s remedy assumes
no live claim.** `recover()` commits SafeRetry resurrection to `Eligible` inside its
transaction (`:3278-3282`); step (0) runs after it returns. In between, a foreign
claimer can `claim_attempt` an `Eligible` work without any `evaluate`
(`:1148-1154` accepts `Eligible`; planner-side step (0) gates only honest planner
claims — "before any `evaluate`-driven claim" (spec:578-579) does not even describe the
foreign path, which needs no evaluate). I5.4′ detection (spec:423-426) covers
*detection/report*, not prevention — prevention rests entirely on the I1.1′ deployment
precondition, which I8.2′ half-states ("any foreign claim … in the window is an I1.1′
violation to be detected", spec:582-583) without stating the consequence: step (0)'s
remedy "every tombstoned work found non-terminal is `cancel_work`ed" (spec:580-581)
*fails* on a live foreign attempt (`InvalidTransition`, `:2764-2770`), and if the
foreign arm already finished `Succeeded`, `cancel_work` returns the terminal record
unchanged (`:2751-2756`) — the cancelled fetch completed anyway. Step (0) needs the
fallback: live → request arm cancellation → `Abandoned` → `cancel_work` (the I8.2′
two-step re-applied); completed → violation recorded, data consequence disposed per
I6.3′ supersede/scope rules. Also uncarved: delegated tombstoned works — `recover()`
skips delegated work (`:2806-2812`) and `cancel_work` refuses delegated `InProgress`
(`:2761-2763`), yet step (0) says "every tombstoned work". And in-process: planner-loop
SafeRetry disposition (I1.2′(iii)) itself calls `recover()`, resurrecting tombstoned
works mid-turn between I8.2′ steps (2) and (3) unless step (0) is a loop duty — I5.4′'s
exhaustive list omits it (§2.2). Who blocks foreign claims in the window is therefore:
no mechanism; the spec should say so and bound the damage, rather than implying step
(0) is a barrier.

**Episode reconciliation surface — verified, with a twist.** Store port:
`LifecycleTx::attempts()` exists (`:604`) returning `Vec<AttemptRecord>` (all attempts,
each with `work_id`/`outcome`, `:321-334`); attempt history for ordinary work is
recorded there (insert at claim `:1252`, outcome replaced at finish `:1434`, expiry
`Interrupted` `:1488`). But the coordinator's public surface has only point lookup
`attempt(id)` (`:911-920`) and `work(id)` (`:905`) — no enumeration or per-work count.
So "M7 attempt-history count over the episode's works" (spec:622-623) is countable
iff (a) the planner holds the `LifecycleStore` handle directly and transacts
`tx.attempts()` — a surface spec:143-144 ("consumes registration/evaluate/claim/finish
exactly as frozen") does not include and I10.1′ does not grant; or (b) attempt_ids are
ledgered durably at claim (planner mints them, `:1133`) and polled via `attempt(id)` —
the ledger is absent from I10.1′'s list, works-per-episode accumulation likewise
(work_id "may change" on re-registration, spec:618, old ids recorded nowhere).
Audit2 §4.9 asserted countability "via the store port" — true at port level, unlanded
as a planner surface.

**max() overcounts as stated.** History count over an episode's works includes
*every* outcome: `Failed` (consumes, I9.3′(b)), `Interrupted` (expiry/recover —
consumes, I9.3′(c)), but also `Abandoned` (cancellation — explicitly does *not*
consume, I9.3′(d)/I8.3′) and `Succeeded` (episode completes; consumption moot unless
miscounted into a subsequent manual-retry episode sharing works — it cannot share,
manual retry mints new works, spec:640-642, so Succeeded is harmless). The Abandoned
limb is not harmless: cancel arm → outcome `Abandoned` recorded in M7, planner
correctly increments nothing → crash → restart reconciliation max(plan, history)
counts the cancellation as consumption, eating budget and potentially terminalizing a
live episode. Filter required: count `Failed|Interrupted` only, from the episode's
works, with works ledger (above). Fence-rejected attempts (`StaleValidity` etc.,
finish returns Err before outcome recording, `:1411-1431`) have `outcome: None` in
history until expiry/recover records `Interrupted` — max() at a recovery that runs
before any expiry pass undercounts them; I10.2′ ordering (step (0) tombstones,
step (1) sessions, step (3) clock → first promote/expire) does not state an
expiry/recover pass before counter reconciliation. And I9.3′(c)'s retained "(they
record none)" (spec:650-651) is false for the expiry limb (`Interrupted`, `:1488`) —
the sentence conflates the two limbs whose history visibility differs, and max()'s
correctness depends on distinguishing them.

### 3.6 Clock epochs: M7-owned stamps have no re-anchor mechanism

Round-3 addition: I5.2′′ (spec:395-405) + I10.2′ step (3) (spec:689-691).

Frozen anchors: `retry_not_before_ms` is written inside `finish_attempt_at` as
`now_ms + retry_delay_ms` (`:1451-1452`) on the `WorkRecord` (`:297`), cleared only by
`promote_retry_due` comparing `t <= now_ms` (`:2710-2723`); `claim_expires_at_ms` is
written at claim from the caller-supplied lease (`:1249`) on `AttemptRecord` (`:329`),
compared in `expire_claims` (`:1485`). The coordinator exposes `restamp_validity`
(`:1975`) — and no restamp for either stamp. Wall pairs: the stamp writers are M7
transactions taking only a monotonic `now_ms`; a wall pair for a retry stamp could
only be recorded by the planner *after* finish returns (reconstructing
`retry_not_before_ms` from `work(id)`), with a crash window between M7 commit and plan
record in which the pair is lost and election (i) is unperformable for that stamp —
fallback unstated. For `claim_expires_at_ms` the planner knows the lease at claim
time and could pair it in the I4.3′ pre-arm plan transaction — but I10.1′ lists no such
contents and I5.2′′ never mentions lease stamps in its enumeration (spec:397-399)
while invoking them in election (ii) (spec:402-403).

Consequences per election, as written:
- (i) "are re-anchored": rewriting M7-store stamps needs a surface the spec elsewhere
  disclaims ("adds no M7 surface", spec:144) and does not name. The performable frozen
  alternative — translating the planner-supplied `now_ms` arguments (claim lease,
  finish, promote, expire are all caller-supplied i64s) into a single virtual clock
  domain — is never stated, and its mixed-epoch hazard (one `promote_retry_due` call
  comparing old-epoch and new-epoch stamps in one scan, `:2706-2728`) needs a
  partitioning rule the spec does not give.
- (ii) "explicitly restarted": for retry stamps, restart-from-engagement cannot be
  written either; the only frozen lever is synthetic-now promotion (due immediately),
  which discards the remaining backoff — possibly intended, never stated. For leases,
  "void by definition" needs the fresh-instance `recover()` mechanism of §3.1.
- **Skew tolerance semantics absent.** "Declared skew tolerance" (spec:400-401) with
  no clamp rule: wall stepped forward a year during downtime → re-anchored due
  millennia future → retries/TTLs frozen (liveness); stepped back a year → all due
  immediately (stampede, bounded only by planner admission). A tolerance that is a
  clamp on remaining duration ([0, original duration]) makes both safe; an acceptance
  window makes the first fatal. Delivery's own invariant anticipated this exact shape
  ("Restart-safe expiry/due-time handling despite wall-clock skew",
  `crates/app-model/docs/delivery-invariants.md:128`) and RETRY-2 requires due-time
  atomicity with outcomes — round 3 cites neither and specifies neither the formula
  nor the clamp. Also unstated: tolerance vs M7's fixed `retry_delay_ms` — re-anchored
  promotion up to tolerance *early* shortens the frozen fixed delay; the spec must
  state whether the tolerance is accepted weakening or clamped to never-early.

### 3.7 Scope bridge: direction, mapping source, and the clear case

Round-3 addition: I10.3′ ordering (spec:695-718). Frozen anchors: genuine switch
advances the durable head and applies the scoped reset inside `begin_scope`, returning
the handle afterwards (`composition/spine.rs:441-455`); adoption fast path may apply a
stamped-lag reset (`:425-427`); `clear_scope` takes no namespace (`:460-471`); M7
validity checks are skipped when `validity_scope` is `None` (claim `:1216-1221`,
finish `:1417-1422`, evaluate `:1088-1092`).

- **Which scope is advanced is never stated — and the two readings fence opposite
  sides.** "the host advances the corresponding M7 validity generation before calling
  `begin_scope`/`clear_scope`" (spec:698-700). Outgoing reading: advance the *current*
  scope's validity (host holds the current handle — performable, fences outgoing
  works; incoming works register only after the new handle exists per I10.3′'s own
  registration check, spec:709-711). Incoming reading (the prompt's "no handle yet"):
  advance the *target* scope's validity before its handle exists — this fences
  pre-registered target works (which shouldn't exist under the registration check)
  and leaves outgoing works validity-current after the switch, claimable/finishable
  by any claimer (`:1216`, `:1417` pass), fenced only by planner cooperation.
  Audit2 §4.10 gestured at the incoming reading ("keyed by the namespace it is about
  to switch to"); round 3 landed the sentence without the direction. A bridge whose
  direction is ambiguous between fencing the outgoing scope and staling the incoming
  one is not yet a protocol.
- **Mapping source of truth unnamed.** "via the declared namespace→validity-scope
  mapping" (spec:705-706): declared where, owned by whom, read by the advancing host
  at switch time from what store? If the mapping is planner plan state, the host needs
  a pre-switch read duty; if it is static host configuration, planner registration
  must be validated against the identical mapping (identity election
  namespace == validity_scope would dissolve the question — not elected). Same shape
  as §3.5's surface gap: asserted outcome, unnamed sampling point.
- **Clear has no key.** `clear_scope()` advances the head with `None`
  (`composition/spine.rs:464-466`). "Corresponding" validity generation for clear =
  every namespace with registered fetch works (or the outgoing handle's namespace —
  again the direction question). As written, singular, unperformable as stated for
  multi-namespace plans.
- **Adoption exclusion is correct; its companion evidence limb is §3.2.** Adoption
  returns the same generation (`:414-437`) and must not advance — landed. The
  stamped-lag sub-case (`:425-427` → reset at query/mod.rs:448-482) is assigned to
  "I1.2′′ evidence re-sampling" (spec:713-715), which §3.2 shows admits the reload
  publication under the token gloss. The exclusion holds; the evidence half needs the
  token-bound correction, after which the cross-reference becomes sound.

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level;
"named surface" = the spec names the missing surface as new work, per I5.1′ precedent).

### Q1 — holds-with-missing-condition

> **I1.2′′ (amended, attribution sentence)** … Publication by any other actor
> (bootstrap epochs, adoption reloads, listener reloads) does not satisfy this
> predicate for this attempt: the sampled load sequence must be the sequence of the
> swap activated under this attempt's load-generation token — the token still current
> at that swap, with no intervening reset, epoch swap, or scope transition
> superseding it. Mere issuance of a token for this attempt, or a latest-sequence
> comparison, does not satisfy this predicate. Where the elected load path does not
> return a token to the finisher (e.g. a `refresh()`-style call discarding it
> internally), the finisher sampling surface must return the token-bound activation
> record; the surface is new M8/M1-additive work (unchanged). Remainder unchanged.

> **Frozen compatibility (amended)** … consumes registration/evaluate/claim/finish
> exactly as frozen and adds no M7 surface. **Exceptions admitted as new work**:
> the I1.2′′ finisher sampling surface (M1-additive), I7.1′ election (a)(ii) if
> elected (M5 change), and I5.1′ election (a) if elected (new M6 view). No other
> frozen surface is claimed.

> **I5.4′ (amended formula)** Eligibility = trigger-fired (planner) ∧ gates-fresh
> (planner) ∧ budget-admitted (planner, I3.4′) ∧ M7 validity/suspension claim gates
> (which carry **no** ordering content for dependency-free registrations, I1.3′).
> And amend the duty list per §4/Q5 (finish observation, UncertainOutcome
> disposition incl. recover-decision consumption, tombstone reconciliation).

### Q2 — holds

No correction. (Ownership replacement landed; terminology/§11 housekeeping in §2.3
does not touch Q2.)

### Q3 — holds-with-missing-condition

> **I3.3′ (amended)** … Token refill uses the I5.2′ clock discipline **as amended for
> restart epochs (I5.2′′)**, with refill timestamps among the per-class elections
> there stated. Remainder unchanged.

### Q4 — fails

> **I4.3′ (amended, protocol paragraph)** Attempt-ownership fencing is a two-write
> protocol, stated here: (1) **before** reclaim/claim, the planner invalidates the
> session record in the plan/session-store transaction (recorded attempt generation
> set to a sentinel no live attempt can report, and/or session generation bumped);
> a commit in this state is rejected. (2) **After** `claim_attempt` returns (only
> then is the new ownership generation known) and **before** the arm is handed to
> its executor, the planner records the new attempt ownership generation in the
> session store. A chunk commit whose reported attempt generation does not equal
> the session store's recorded generation is rejected (fail-closed on disagreement
> between stores); a report is evidence of the handed generation, not a credential
> — the recorded generation is the authority. (3) Expiry window: planner loop
> invalidation at the next turn does **not** reject commits between lease expiry
> and that turn; chunks committed in that window are interim chunks, disposed
> (progress rolled back, bytes orphaned for re-purge) on detection, mirroring the
> revocation-interim rule above — the spec claims rejection only outside the
> window. The session-generation bump on revocation is unchanged; SafeRetry
> disposition does not bump session generation except via step (1) of the next
> reclaim. Blob storage and session-record storage are distinct domains named
> here: [domains]; the orphan-scan/re-purge duty over the blob domain is the
> planner loop's, at the declared cadence, keyed by session. Recorded attempt
> ownership generations are durable plan contents (I10.1′). For ordinary
> (non-session) query loads, I6.3′ supersede fencing is the cancel→await-finish→
> register sequence plus the M7 finish fence; no session-store commit check is
> claimed for query swaps.

### Q5 — holds-with-missing-condition

> **I5.2′′ (amended)** … Durable monotonic stamps are classified by owner. (a)
> Planner-owned stamps (trigger TTLs, refill timestamps): election (i) wall-pair
> re-anchoring or (ii) restart per class, recorded atomically with the stamp in the
> plan store. (b) M7-owned stamps (`retry_not_before_ms`, `claim_expires_at_ms`):
> elect exactly one mechanism here — either a named M7 restamp surface admitted as
> new M7-additive work (amending the frozen-compatibility paragraph), or
> call-site translation: all planner-supplied `now_ms` arguments (claim lease,
> `finish_attempt_at`, `promote_retry_due`, `expire_claims`) are expressed in one
> virtual clock domain re-anchored at engagement from the wall pairs of (a), and
> stamps are never mixed across domains in one M7 call. Leases: post-restart
> leases are void only via `recover()` under a **fresh coordinator claim_instance
> per process epoch** (instance-id reuse across epochs is forbidden); `expire_claims`
> must not be called on pre-recovery live attempts. Skew rule (either mechanism):
> re-anchored remaining duration is clamped to [0, original remaining duration] —
> never-early, never-frozen; wall steps during downtime beyond the clamp saturate.
> Bare monotonic stamps must not be compared across epochs. In-process wall steps
> still do not affect eligibility.

> **I5.4′ (amended duty list)** The planner loop duties are exhaustively:
> `promote_retry_due`, `expire_claims` (I1.2′; observation by polling the planner's
> known work/attempt ids, the observation surface named here), finish observation
> (slot release and episode recording, I3.1′/I9.1′), `Waiting(UncertainOutcome)`
> disposition including consumption recording for `recover()`-interrupted attempts
> (actor: decisions returned by `recover()`), tombstone reconciliation after any
> `recover()` (I8.2′ step (0)), deadline timers (I7.3′), entitlement-session
> revalidation (I4.2′), blob orphan scan (I4.3′), and foreign-claim detection
> (I1.1′; detection by work-record ownership/state polling, executor attribution
> via the named attempt-enumeration surface of §4/Q9 or report-only). Clock-epoch
> re-anchoring is an engagement duty ordered before step (0)'s claims and before
> any `promote_retry_due`/`expire_claims` (I10.2′ step (3)).

### Q6 — holds

No correction required for Q6 verdict. Housekeeping: spec:448 bare `I10′` →
"(I6.2′ table; durable contents I10.1′)".

### Q7 — holds-with-missing-condition

> **I7.1′ (amended, election (a)(i) budget disposition)** … "excluded" means
> excluded from apply. Wire bytes behind the closure are disposed exactly one way,
> elected here: either omission occurs at request construction (the server request
> excludes planner-registered sections; a whole-snapshot fetch behind the closure
> is forbidden under (a)(i)), or the bootstrap wire cost under (a)(i) is declared
> local-baseline mechanics outside Q3 budgets and the global cap G, with a
> host-declared bound at engagement. "Acknowledged" without this election is not
> conformance.

> **I7.1′ (amended, deadline start — delete from mapping parenthetical)** Remove
> "(critical deadlines start at bootstrap return; for `Ready|Degraded` deadlines
> likewise start at bootstrap entry … uniform …)" from the `Blocked` mapping;
> `Failed`→`Blocked` inherits I7.3′.

> **I7.3′ (amended)** Critical deadlines are planner timers on the I5.2′ clock **as
> amended by I5.2′′**. **Start rule (uniform, all `BootstrapOutcome`s including
> `Blocked`/`Failed`): deadlines start at `bootstrap()` entry**, so a hung
> `fetch_remote` is inside the budget; outcomes known only at return (Blocked/
> Failed) inherit the elapsed interval. Expiry during bootstrap changes
> presentation only, must not cancel bootstrap's own load epochs (which are not
> planner arms), must not call M3 `reconcile_*`, must not claim or finish M7 work;
> resource release for planner arms follows I3.1′. Remainder unchanged.

> **Boot order (new sentence, I10.1′ or I7.1′(a))** At every boot including restart:
> advance validity (I10.3′) → `begin_scope` → planner engagement and critical-set
> registration/reload from durable plan state → `bootstrap()` → planner loop
> (step (0) first). I10.1′'s "before any evaluate/claim" is in addition to, not
> instead of, registration-before-bootstrap.

### Q8 — holds-with-missing-condition

> **I8.2′ (amended, step (0) fallback)** … every tombstoned work found non-terminal
> is `cancel_work`ed (or confirmed terminal) before the planner loop resumes — with
> this fallback, stated here: if the work is live-claimed in the window (by any
> claimer), `cancel_work` will refuse it; the planner then re-applies steps (1)–(3)
> (tombstone already durable → request arm cancellation → executor finishes
> `Abandoned` → planner loop `cancel_work`), and records the foreign claim as an
> I1.1′ violation (I5.4′). If the work already completed in the window, cancellation
> is impossible; the planner records the violation and disposes the data consequence
> per I6.3′/I10.3′. Step (0) does not block foreign claims — `recover()` commits
> resurrection inside M7 before any planner check can run; prevention rests solely
> on the I1.1′ precondition, and the window's damage is bounded only by the
> detection duties of I5.4′. Delegated works are carved out: step (0) applies the
> planner-terminal-only rule of this clause, never `cancel_work` on a delegated
> in-flight work. Remainder unchanged.

### Q9 — holds-with-missing-condition

> **I9.1′ (amended, reconciliation surface and filter)** … reconciled at recovery
> as max(plan count, M7 attempt-history count over the episode's works), where the
> history count is taken over exactly the episode's works (durable
> works-per-episode ledger, I10.1′) from exactly one named surface elected here:
> either the planner's direct read of the M7 store port (`LifecycleTx::attempts()`),
> or a durable attempt-id ledger recorded at claim in the plan store with
> `attempt(id)` polling. The count includes only outcomes `Failed` and
> `Interrupted` (I9.3′(b)(c)); `Abandoned` (cancellation) and `Succeeded` never
> count as consumption. Fence-rejected attempts with no recorded outcome count
> only when planner-observed expiry/recovery records them (I9.3′(c) actor: planner
> loop, per I1.2′/I5.4′), and reconciliation runs after the recovery expiry pass.
> Remainder unchanged.

> **I9.3′ (amended)** … (c) finish-time fence rejections (which record no M7
> outcome) *and* planner-observed lease expiries (which record `Interrupted`)
> after execution began — consume one episode attempt *(actor: planner loop per
> I9.1′)* … Remainder unchanged.

### Q10 — holds-with-missing-condition (bridge direction/mapping; clock in Q5)

> **I10.3′ (amended)** … on every M5 switch, the host advances the **outgoing**
> scope's M7 validity generation (the namespace of the handle held before the call)
> **before calling** `begin_scope`; on clear, the host advances the validity
> generation of **every namespace with planner-registered fetch works** before
> calling `clear_scope`. Incoming-scope works register only after `begin_scope`
> returns the new handle. The namespace→validity-scope mapping's source of truth
> is elected here: either static host configuration (identical string used at
> registration and at advance, planner-validated) or durable plan state read by
> the host at switch time (reader named here); the identity election
> (validity_scope == namespace) is [taken/not taken — one reading stated].
> Adoption exclusion, handle-currency checks, `restamp_validity` restriction, and
> the two-instance prohibition unchanged; adoption's stamped-lag reset is handled
> by I1.2′′ **as amended in §4/Q1** (token-bound attribution), not by re-sampling
> alone.

> **I10.1′ (amended)** Durable contents additionally: works-per-episode and
> attempt-id ledgers (or the §4/Q9 store-port election), recorded attempt
> ownership generations (I4.3′), wall pairs for planner-owned stamps (I5.2′′).

## 5. Final recommendation

**Not stable for implementation design. One more text-only revision round; minimal
remaining set (7 items, no election reopened):**

1. **Cross-store fence ordering** — invalidate-before-claim + record-after-claim-
   before-handoff, interim-chunk disposal in the expiry window, blob/record domains
   named in-spec, query-load "pattern" claim withdrawn (I4.3′/I6.3′). (§3.3)
2. **Evidence attribution** — token-bound swap sequence in I1.2′′; frozen-paragraph
   exceptions; I5.4′ formula narrowing landed at last. (§3.2)
3. **Clock mechanism by stamp owner** — planner-owned vs M7-owned elections,
   call-site translation *or* named restamp surface, never-early clamp, fresh
   claim_instance per epoch, `claim_expires_at_ms` classed. (§3.6, §3.1)
4. **Planner-loop duty list made actually exhaustive** — finish observation,
   UncertainOutcome/recover-decision recording, tombstone reconciliation, orphan
   scan; observation surfaces named (known-id polling; enumeration election). (§2.2)
5. **Episode reconciliation performability** — surface election (store port vs
   ledger), outcome filter (`Failed|Interrupted` only), works ledger, I9.3′(c)
   sentence split. (§3.5)
6. **Bootstrap dispositions** — wire-bytes budget election, uniform deadline start
   in I7.3′ home clause (Blocked contradiction deleted), composed boot order.
   (§3.4)
7. **Scope-bridge direction and mapping** — outgoing-scope advance, clear =
   all live namespaces, mapping source of truth elected; tombstone step (0)
   live/completed-foreign fallback + delegated carve-out (I8.2′). (§3.7, §3.5)

Plus §2.3 housekeeping: bare-"generation" instances spec:238,311,469,697,709,713,717
(incl. the new "owner generation" conflation), bare `I10′` spec:448,564, U5
"no-evict-displayed" (spec:733), election-(a)/(b) label overloading, I1.2′/
I3.3′/I7.3′/I9.1′ clock citations `I5.2′` → `I5.2′′`.

**What holds and must not be reopened in round 4:** I1.1′ precondition framing and
I1.3′ planner-owned graph; all of Q2; I3.1′–I3.4′ arithmetic/taxonomy as amended in
§4/Q3 (citation only); I4.1′ session machine, same-store revocation fence and purge
order (spec:308-320), I4.4′ veto, per-arm entitlement revalidation bound; I5.1′ probe
naming + U9 rescope; I5.3′ TTL/latch; I6.1′–I6.3′ identity, waiter table, supersede
sequence; I7.1′ filterer elections (mechanism), election-(b) finisher, I7.1′′ window
rule, I7.2′/I7.4′; I8.2′ tombstone ordering core and I8.3′ `fail_refresh_no_retry`;
I9.1′ episode keying and I9.2′ `can_retry` coupling; I10.1′ verbatim definitions,
I10.2′ SafeRetry session-authoritative core with steps (0)/(3) present, I10.3′
adoption exclusion and non-`None` validity mandate. Round 3 stated the right
invariants in the right homes; round 4 is an ordering/surface pass over six
sentences-sections, not a redesign.
