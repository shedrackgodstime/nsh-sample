# Module 8 Specification — Adversarial Audit 6

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 6,
spec-audit-1 … spec-audit-5 corrections folded in). **Method:** contract-level only, as in
audits 1–5: every audit-5 §4 required correction was quoted in its round-6 home clause and
checked for full-strength landing and cross-clause propagation (§2); only round-6 additions
and their compositions were then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit5:`), the frozen
contracts `docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,…,spec-audit-5}.md`. The settled core of
audits 1–5 is not re-litigated. Nothing was edited except this file; the specification was
not modified.

**Headline:** round 6 is the strongest landing yet. Every audit-5 §4 mechanism sentence is
present in its home clause — most verbatim, including the three audit-5 found *missing*
(I3.3′ rollback metering, I6.3′ "pattern" deletion, I10.2′ renumbering with episode
reconciliation as a named step) — and the whole-spec greps audit-5 left open are now clean
(R-labels gone, duplicated sentences gone, U5 noun gone, auth remnants gone). **No question
fails.** What remains is exclusively composition debt created by round-6's own additions:
the renumbered I10.2′ lists (0a) before (0b) under the heading "in normative order" while
boot execution is (0b)-before-(0a) (§3.1); the periodic-anchor prohibition and remote-
refresh detection duties are stated in I1.1′ but have no detection actor/cadence in
I5.4′'s "exhaustive" list (§3.2, §3.3); the vacuous-true entitlement has no declaration
actor or mid-session flip rule (§3.4); restart-(ii) TTL expiry is not composed with
latch-once semantics (§3.5); the continuity "minimum consistent" formula is ambiguous
under class disagreement and sits beside a second, inequivalent construction in the same
sentence (§3.6); election (b)'s new registration reading contradicts its own finisher
disjunction on claim/finish mechanics and slot accounting (§3.7); and handle-less
presentations are defined for the latch (I5.3′) but not for the evidence stamp (I1.2′′)
or the validity bridge (I10.3′), which still presuppose an M5 handle (§3.8).
**Not stable for implementation design; one further text-only round (§5) closes the set
without reopening any settled election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds-with-missing-condition** | Remote-refresh extension and anchor prohibition landed in I1.1′; token-polling detection has no I5.4′ duty/cadence/surface, anchor-violation detection has no enumeration duty, and "fences per I6.3′" overclaims for an already-swapped foreign publication (§3.2, §3.3). |
| Q2 Classes/ordering | **holds** | Unchanged; audit-5 required no Q2 correction. Empty-critical-set reading is Q7 naming (audit-5 §3.6), not a Q2 break. |
| Q3 Budgets | **holds** | Rollback metering landed in its home clause verbatim (`spec:281-285`) — the audit-4/5 missing sentence. Election-(b) charge accounting is assigned to Q7 (§3.7), not Q3 metering. |
| Q4 Bulk sessions | **holds-with-missing-condition** | Sentinel-stranded exit, scoped adoption, delegated exemption, both-writes landed verbatim; vacuous-true declaration actor/flip/revocation semantics and U9's stale scope remain (§3.4). |
| Q5 Triggers/clock | **holds-with-missing-condition** | Restart-(ii) semantics, master-pair continuity, durable last-virtual, handle-less latch landed verbatim; TTL-expiry×latch interaction, minimum-consistency ambiguity, and handle-less evidence stamp are uncomposed (§3.5, §3.6, §3.8). |
| Q6 Coalescing | **holds** | "Pattern" sentence deleted in I6.3′ home clause verbatim (`spec:649-652`); identity/waiter table stand. The I1.1′ "fences per I6.3′" overclaim is charged to Q1 (§3.3). |
| Q7 Critical path | **holds-with-missing-condition** | Residue disposition and empty-critical reading landed verbatim; election (b) as registration contradicts the (b) finisher disjunction and leaves charge/release actors and pre-claim completion mechanics unstated (§3.7). |
| Q8 Cancellation | **holds** | Boot discharge landed verbatim (`spec:805-812`), duplicate sentence deleted (grep §2.2); step (0)/(0b) aliasing is defined by cross-reference (`spec:927`) and charged as numbering hygiene to Q10, not Q8 mechanism. |
| Q9 Failure/retry | **holds** | Handle-sharing stands (round 5); ordering now stated identically in I9.1′ and renumbered I10.2′ (`spec:864-868`, `spec:940-957`). The numbering/order tension inside I10.2′ is Q10 (§3.1). |
| Q10 Durability | **holds-with-missing-condition** | Renumbering, boot discharge, planner-reader election, typed refusal surface landed verbatim; I10.2′'s list order contradicts its own boot parenthetical, and the bridge still presupposes M5 handles for handle-less registrations (§3.1, §3.8). |

## 2. Job 1 — Verification of audit-5 §4 corrections

"Full" = audit-5 §4 required text present verbatim or stronger, in its home clause.
"Partial" = present but weaker in the specific way §3 demonstrates.

### 2.1 Per-correction landing (quoted from round-6 spec)

**Q1 — I1.1′ remote-refresh extension: Full in home clause.**
Landed `spec:58-66` verbatim against audit-5 §4/Q1: "hosts must not call
`claim_attempt`/`claim_delegated` for a registered data key outside the planner, **nor
issue a remote load/refresh for a registered key except as the planner-directed executor
of a claimed arm; a load-generation bump on a registered query not attributable to a
planner arm (detected via the I1.2′′ finisher sampling surface / token polling of
registered queries, I5.4′) is recorded as an I1.1′ violation and fences per I1.2′′/I6.3′**".
(Falsified only on detection composition: §3.3.)

**Q1 — I1.1′ periodic-anchor governance: Full as prohibition (audit-5 §5 item 6 first horn).**
Landed `spec:67-71`: "Fetch works must not be registered as M7 periodic anchors; host-called
periodic materialization of a fetch series is an I1.1′ violation — periodic re-fetch is
expressed as a planner trigger (e.g. `OnIdle`/`Manual` with a declared TTL re-fire), never
as an anchor". Frozen anchors: anchors are never claimed (`claim_attempt` refuses
`is_periodic_anchor`, `lifecycle/mod.rs:1145-1147`), occurrences are ordinary non-anchor
works (`:2676`), materialization is host-called per series (`:2581-2585`). (Falsified only
on detection/substitute-mechanics composition: §3.2.)

**Q3 — I3.3′ rollback metering: Full (was missing in round 5).**
Landed `spec:281-285` in I3.3′ itself: "**Rollback metering:** a chunk charged at its
durable-and-counted transition **remains charged when later disposed as an expiry-window
interim chunk (I4.3′ step (3)): progress rolls back, the byte charge does not** — silent
double-counting in either direction is non-conforming." The first of audit-5 §4/Q3's two
elected readings, verbatim, in the home clause.

**Q4 — I4.3′ sentinel-stranded: Full.**
Landed `spec:373-381` verbatim against audit-5 §4/Q4: "if step (1) commits and the claim
then fails … or the planner crashes before `claim_attempt`, re-running step (1) is
idempotent and precedes any retry; a session left sentinel-invalidated whose episode
terminalizes … exits by the purge order above …, never by a later step (2)".

**Q4 — I4.3′ adoption scope (single surface, live same-instance, post-restart disposition): Full.**
Landed `spec:403-416` verbatim: "adopts the attempt's ownership generation from the M7
attempt record **via the I9.1′ store-port surface (`attempts()`, by work_id), only while
the attempt is still live (`outcome = None`) under the same coordinator instance
(in-process planner recovery)** … **After a process restart, `recover()` (boot order)
dispositions the attempt first; adoption does not apply — the `Interrupted` recording
consumes episode budget per I9.3′(c) and step (1) re-runs for the next claim.**" The
`attempt(id)` disjunct audit-5 required deleting is gone.

**Q4 — I4.3′ delegated exemption: Full.**
Landed `spec:427-433` verbatim: "the two-write protocol and the pre-handoff rule apply to
ordinary arms only. Delegated works (I1.2′(b)) are exempt: their fence is the durable
delegation intent (`claim_delegated`) plus `sync_delegated`; an executor legitimately
started inside `claim_delegated` is not a pre-handoff dispatch, and no attempt-ownership
generation is recorded for it."

**Q4 — I4.3′ concrete domain names: Full per audit-5's prescribed text, one weakness.**
Landed `spec:397-400`: "Blob storage (**the session blob store, keyed by session**, named
in the endpoint declaration) and session-record storage (**the plan/session store of
I10.1′**) are distinct named domains". Record store is concrete (I10.1′); blob store is
named by role+keying with its concrete identity deferred to the endpoint declaration —
exactly audit-5 §4/Q4's bracketed prescription, so Full against audit-5, with the residual
noted: the blob domain's name is still a role, not a store identity (§4/Q4 touch-up only).

**Q4/Q5 — I4.2′ vacuous-true predicate: Full as a rule.**
Landed `spec:338-343` ("**except that a scope/subset with no entitlement mapping declared
at registration evaluates the predicate vacuously true** … the no-mapping declaration is
durable plan state, I10.1′"), exception propagated to I5.1′ (`spec:477-479`: "the I4.2′
no-mapping vacuous-true rule excepted"), and durable contents added (`spec:920-921`).
(Falsified only on declarer/flip composition: §3.4. U9 not updated: §2.2.)

**Q5 — I5.2′′ restart-(ii) per-type semantics: Full.**
Landed `spec:499-503` verbatim against audit-5 §4/Q5: "trigger TTLs **expire at
engagement (fail-closed; no fresh TTL is granted)**; refill timestamps **reset to
engagement time with the bucket at its declared restart state (conservative default on
any doubt)**". (Falsified only in latch composition: §3.5.)

**Q5 — I5.2′′ continuity master-pair / durable last-virtual: Full textually.**
Landed `spec:512-521`: "**the last pre-restart virtual value is durable plan state
(I10.1′) updated at each virtual-clock advance; elapsed downtime for continuity is
computed from the wall pair of the most recent stamp in each electing-(i) class, clamped
per stamp as below, and the engagement virtual-now₀ is the minimum value consistent with
all electing-(i) pairs**; at engagement the planner sets the virtual clock's initial
value from the (a) wall pairs as *last pre-restart virtual value plus clamped elapsed
downtime*". Durable home landed (`spec:919-920`). Verbatim against audit-5 §4/Q5 —
including, unfortunately, audit-5's own formula ambiguity, falsified in §3.6.

**Q5 — I5.3′ handle-less presentations: Full as prescribed.**
Landed `spec:561-570` verbatim against audit-5 §4/Q5: "for activations presented as M5
handles; a host-declared activation presented without an M5 handle must carry a planner
scope-identity and a stamp source declared at registration, against which the same latch
rule is evaluated (same identity+stamp: no re-fire; new identity/stamp: fires), or the
registration is refused typed". (Falsified only in evidence/bridge composition: §3.8.)

**Q6 — I6.3′ "pattern" deletion: Full (was missing in round 5).**
Landed `spec:649-652` in I6.3′ itself: "**(M7 finish fence plus the cancel→await-finish→
register sequence; no session-store commit check is claimed for query swaps, per I4.3′)**".
The session-generation "pattern" sentence is gone from its home clause.

**Q7 — I7.1′ residue + (b) disposition: Full textually.**
Landed `spec:698-708` verbatim against audit-5 §4/Q7: non-registered sections "either …
local-baseline mechanics (local load epoch only, no remote fetch outside the planner),
or … declared outside Q3/G with a host-declared bound — silent retention is
non-conforming. Election (b) works are planner registrations whose trigger is bootstrap
entry, declared at engagement with their budget charge (inside G accounting, outside loop
admission); the bootstrap fetch for (b) keys is the planner's fetch by this registration,
not a retained spine decision." Wire-bytes election (request omission) stands
(`spec:674-682`). (Falsified only in (b) mechanics composition: §3.7.)

**Q7 — I7.2′ empty critical set: Full.**
Landed `spec:726-728`: "**Shell-interactive is inapplicable where no shell is declared
(the critical set may be empty; an empty critical set reaches this state vacuously at
engagement).**"

**Q8 — I8.2′ boot discharge + duplicate deletion: Full.**
Landed `spec:805-812` verbatim against audit-5 §4/Q8 ("**At boot, step (0) is discharged
immediately after `recover()` — before clock re-anchoring and before `bootstrap()` — and
the planner loop's "(step (0) first)" is an idempotent re-check … In-process `recover()`
dispositions (I1.2′(iii)) are followed by step (0) in the same planner turn (I5.4′).**").
Duplicate foreign-claim sentence deleted: exactly one "every foreign claim … is recorded"
sentence remains (`spec:804`; whole-sentence duplicate scan in §2.2 is zero).

**Q9/Q10 — I10.2′ renumbering: Full.**
Landed `spec:940-957` against audit-5 §4/Q9: steps in normative order — "(0a) clock-epoch
re-anchoring/restart … before any `promote_retry_due`/`expire_claims` call; (0b) tombstone
reconciliation …; (1) recovery expiry pass; (2) episode reconciliation (I9.1′); (3)
reconcile session state …; (4) byte-bucket and episode attempt counters durable … Planner
claims … occur only after (0b)–(2)." Episode reconciliation is now a named home-clause
step. (Falsified only on list-order vs boot-execution order: §3.1.)

**Q10 — I10.1′ boot order with (0b)-before-(0a) exception: Full.**
Landed `spec:923-930`: "→ `recover()` → tombstone discharge (step (0b), I8.2′) → clock
re-anchoring (step (0a)) → `bootstrap()` → planner loop (step (0) re-check first; step (0)
discharged at boot immediately after `recover()`, before `bootstrap()`, per I8.2′)".

**Q10 — I10.3′ planner-reader election + typed refusal surface: Full.**
Landed `spec:979-991` against audit-5 §4/Q10 (first reading taken, not deferred): "reader
elected here: **the planner performs the advance as an engagement duty, deriving liveness
from the handed `LifecycleStore` read (I9.1′)** … is a **typed refusal returned by the
switch/clear orchestration entry that interposes before `begin_scope`/`clear_scope`
(error kind declared in the endpoint declaration)**". Actor, liveness source, timing, and
returning entry are all named. §3.8 charges only its M5-handle presupposition.

**Summary of Job 1 (landing):** every audit-5 §4 correction landed in its home clause, most
verbatim. Zero missing. The failures that remain are all §3 compositions of the new texts
with each other and with frozen code — precisely the round-6 surface.

### 2.2 Whole-spec greps — stale companions

**Clean:** R-labels — zero hits for `R\d-\d+` (audit-5's `(R8-3)/(R8-4)/(R8-5)` multiples
all deleted). Dead step numbers — no "I10.2′ step (3)" citation survives (the only
"step (3)" citations are I4.3′'s expiry window, `spec:91`, `spec:283`, which is live);
I10.2′'s renumbering is referenced correctly at `spec:593` ("steps (0a)/(0b)") and
`spec:597` ("step (0a)"). Duplicated sentences — exact-duplicate scan over the whole file
(normalized sentences >70 chars) returns zero pairs; the specific audit-5 instances are
cured: single unavailable-trigger sentence (`spec:476-479`), single foreign-claim
sentence (`spec:804`), single durable-contents list (`spec:909-921`). Bare generation —
audit-5's named instances cured ("same generation"/"handle/generation" → "same/new
handle/M5 durable generation", `spec:562-570`; "namespace + M5 durable generation",
`spec:994`), and the terminology clause itself softened to "qualified at normative
predicates" (`spec:13`) instead of the false absolute. U5 noun deleted (`spec:1018` now
"framework fixes the delete-time veto rule" only). Auth remnants deleted ("principal
abandonment" → "host-declared abandonment", `spec:444`; counterexample reworded,
`spec:611-613`). Pre-epoch clock citations cured at I5.1′ gates (`spec:485`, "(I5.2′′)")
and I9.1′ finish (`spec:875`, "(I5.2′′)").

**Stale / surviving:**

1. **Step (0) aliasing.** I8.2′ and I5.4′ still say "step (0)" (`spec:586`, `592`, `595`,
   `784`, `796`, `805-812`) while I10.2′ renumbered the step (0b) and I10.1′ mixes both
   names in one sentence (`spec:927-928`: "(step (0b), I8.2′) … (step (0) re-check first;
   step (0) discharged …"). The mapping is recoverable ("(0b), I8.2′"), so this is naming
   hygiene, charged to Q10/§3.1 — but a spec that renumbered in its home clause should not
   keep the old number as a second live name in four other clauses.
2. **U9 row not updated for the vacuous-true exception.** `spec:1022`: "[UNRESOLVED] —
   blocks … the I4.2′ session predicate (including session creation) …" with no
   no-mapping exception, while I4.2′ (`spec:338-343`), I5.1′ (`spec:477-479`) and I10.1′
   (`spec:920-921`) all carry the exception. §11 now understates what is unblocked.
3. **I5.4′ duty list does not contain the duties I1.1′ now imposes** (token polling of
   registered queries; anchor/materialization detection) — see §3.2/§3.3. Grep-confirmed:
   "token polling" and "materialize" occur only in I1.1′ (`spec:65`, `spec:68`), never in
   I5.4′. An "exhaustively" list (`spec:578`) that omits its own spec's newest duties is
   the audit-3 §2.2 defect recurring.

## 3. Job 2 — Falsifying the round-6 additions

Only compositions created or exposed by round-6 text are attacked here; rounds 1–5 settled
cores are cited only where a round-6 addition leans on them.

### 3.1 I10.2′ numbering vs boot discharge: list order contradicts execution order at boot

Round-6 additions: renumbered steps (`spec:940-957`), boot order (`spec:923-930`),
I5.4′ turn order (`spec:591-599`), I9.1′ ordering (`spec:864-868`), I8.2′ boot discharge
(`spec:805-812`).

The boot execution sequence is stated consistently everywhere it is *sequenced*:
I10.1′ `recover()` → (0b) → (0a) → `bootstrap()` → loop (`spec:926-930`); I5.4′ turn order
`recover()` → tombstone → re-anchoring (0a) → expire/promote (`spec:594-597`); I9.1′
`recover()` → (0b) → (0a) → expiry (1) → episode (2) → claims (`spec:866-868`); I8.2′
"before clock re-anchoring and before `bootstrap()`" (`spec:805-807`). The exception is
stated in all five places the tasking named. **The contradiction is inside I10.2′ itself:**
the clause opens "Recovery steps, **in normative order**: **(0a)** clock-epoch
re-anchoring …; **(0b)** tombstone reconciliation …" (`spec:940-946`) — list order (0a)
before (0b) under a heading that reads as execution order — and then (0b)'s own
parenthetical reverses it at boot ("discharged immediately after `recover()`, **before
(0a)** and before `bootstrap()`", `spec:944-946`). An implementer coding the list
literally re-anchors before the boot tombstone discharge; an implementer coding the
parenthetical gets boot right and the in-process case ambiguous (in-process there is no
re-anchoring, so (0a)-first is vacuous — but the clause never says (0a) is boot-only).
One further reader trap: I5.4′'s lead sentence "`recover()` … Clock-epoch re-anchoring is
an engagement duty ordered before step (0)'s claims" (`spec:591-593`) uses "step (0)'s
claims" as defined nowhere — if step (0)'s claims means the tombstone pass's own
`cancel_work` calls, the sentence orders re-anchoring *before* the pass the next sentence
orders after it. The turn-order sentence cures it; the lead sentence should be deleted or
rewritten to "before any planner claim". Holds-with-missing-condition on numbering-as-order
only; the mechanism (claims only after (0b)–(2), `spec:956-957`) is unambiguous and holds.
§4/Q10 gives the fix (state "numbering is not execution order at boot; normative boot
execution order is (0b) → (0a) → (1) → (2) …" in I10.2′, and align step (0)/(0b) naming).

### 3.2 Periodic-anchor prohibition (I1.1′): shared-coordinator safety holds; detection and substitute mechanics do not

Round-6 addition: `spec:67-71` (quoted §2.1/Q1).

- **Non-fetch periodic series sharing the coordinator: nothing breaks.** Frozen anchors
  are per-series (`materialize_periodic(series_id, now_ms)`, `lifecycle/mod.rs:2581-2585`),
  anchors are never claimed (`:1145-1147`), occurrences are ordinary works (`:2676`), and
  the prohibition binds only fetch works. A host-side non-fetch series (maintenance,
  sync anchors) coexists with the planner untouched; `recover()` already skips anchors
  (`:2813`). No planner election assumed anchors: the planner-enforced graph (I1.3′) never
  used them, and no trigger kind other than the new parenthetical relied on periodicity.
  This half of the tasking question holds cleanly.
- **Detection duty for anchor violation is named nowhere.** Detection surfaces available:
  `work(id)` point lookup (`:905`), store-port `works()`/`attempts()` enumeration
  (`:603-604`). A foreign anchor registration creates a work whose `is_periodic_anchor`
  flag (`:295`) and `series_id` are visible only by enumeration — the planner's known-id
  polling (I5.4′, `spec:579-581`) covers ids the planner minted, and a foreign anchor's id
  is by construction not among them. Materialized occurrences of a foreign fetch series
  appear as `Registered` works named `{series}@{due}` (`:2637`) — detectable only if the
  planner enumerates works or knows the series id. I5.4′'s foreign-claim detection
  (`spec:588-590`) is framed around claims/attempts (ownership/state polling, attempt
  enumeration for executor attribution); it never names anchor/occurrence enumeration,
  a cadence, or the disposition (cancel occurrence works? refuse series?). As with
  foreign claims, the prohibition is a precondition; unlike foreign claims, not even a
  detection sampling point is stated. Missing condition, §4/Q1.
- **Substitute mechanics ("planner trigger with declared TTL re-fire") is undefined.**
  I5.3′ TTL semantics are expiry-not-refire: "an expired trigger does not fire later
  silently — the fetch returns to pending until re-triggered" (`spec:558-561`). A periodic
  re-fetch expressed as `OnIdle`/`Manual` therefore needs a periodic *re-triggering* actor
  (planner timer emitting fresh trigger instances? host duty?) — I5.4′'s exhaustive list
  contains no periodic trigger emission, and I5.1′ has no periodic kind. "TTL re-fire" in
  I1.1′ names no mechanism that exists in the spec's own trigger model. Either add the
  re-arming duty (planner emits a new trigger instance at declared interval, episode
  policy stated — new episode per re-fire or same?) or delete the parenthetical and state
  periodic re-fetch is host-re-triggered. §4/Q1.
- **Definition-level hole:** anchor registration requires `definition.periodic.is_some()`
  (`:2496-2498`). Fetch definitions are re-registered verbatim from the plan (I10.1′,
  `spec:922-923`); nothing forbids a fetch definition carrying a `periodic` spec, which is
  what makes anchor registration of a fetch series possible at all. The planner validates
  slot arithmetic at engagement (I3.1′) but no clause validates `periodic = None` on fetch
  definitions at registration. One validation sentence closes it (§4/Q1).

### 3.3 Remote-refresh extension (I1.1′): detection duty has no actor, cadence, or surface in I5.4′

Round-6 addition: `spec:61-66` (quoted §2.1/Q1), citing "(detected via the I1.2′′ finisher
sampling surface / token polling of registered queries, I5.4′)".

- **I5.4′ does not contain the duty.** The "exhaustively" list (`spec:578-590`) ends at
  foreign-claim detection "by work-record ownership/state polling, executor attribution
  via the named attempt-enumeration surface of I9.1′ or report-only". A remote refresh
  outside a planner arm creates **no M7 claim, no attempt, and no work-record change** —
  work-record polling cannot see it. The only visible trace is the M1 load-generation
  bump (`begin_refresh` increments `inner.generation`, `query/mod.rs:766-770`; scoped
  resets also bump it, `:467`, `:639`). Token polling of registered queries is therefore
  a *new* duty with its own sampling point, and it is absent from the list that claims
  exhaustiveness. Audit-3's §2.2 lesson recurs verbatim.
- **No cadence, no attribution rule.** Every other periodic duty in this spec carries a
  declared bound (`expire_claims` maximum interval `spec:80-81`; cancellation observer
  interval `spec:779-781`); token polling carries none, so detection lag for a foreign
  remote refresh is unbounded as specified. Attribution is also unstated: a bump during a
  claimed arm's execution is the arm's own (legitimate); a bump with no live planner arm
  for that query is the violation — but scoped resets and bootstrap epochs also bump the
  generation, so the rule must name expected-bump sources (claimed arms, bootstrap epochs
  inside the I7.1′ window, adoption resets) or every reset false-positives. The finisher
  surface named in I1.2′′ returns a *token-bound activation record for an attempt*
  (`spec:131-135`); polling *all registered queries'* current tokens is a broader surface
  (current-token accessor per query) that round 6 neither names as new work nor finds in
  frozen M1 (`snapshot()` carries no token; `begin_refresh` returns it only to its caller).
- **"Fences per I1.2′′/I6.3′" overclaims for the already-swapped case.** A foreign remote
  refresh commits synchronously through M1 before any polling can run; I6.3′ superse
de
  fencing (cancel→await-finish→register) governs planner arms, not a completed foreign
  publication. What actually fences is refusal of that publication as evidence for any
  planner attempt (I1.2′′ token rule) plus violation recording — the data consequence
  (foreign data now current in the query) stands until a planner fetch supersedes it.
  The clause should say exactly that. Holds-with-missing-condition, §4/Q1.

### 3.4 Vacuous-true entitlement (I4.2′): no declarer, no mid-session flip rule, U9 stale

Round-6 additions: `spec:338-343`, `spec:477-479`, `spec:920-921` (quoted §2.1/Q4).

- **Who declares no-mapping?** "a scope/subset with no entitlement mapping **declared at
  registration**" (`spec:339-340`) — passive voice, no actor. Registrations are
  application-declared (classes, I2.1′) and subset identity is planner-declared (I5.1′),
  but the no-mapping *declaration* (a negative claim: "this payload class has no
  entitlement concept") is a host/deployment fact of the same kind as the manifest
  endpoint declaration (I4.2′, `spec:332-333`). The spec never says who may declare it,
  at which registration (fetch registration? session create? engagement?), or whether the
  planner validates it against anything. A durable negative declaration with no declarer
  is an asserted outcome.
- **Mid-session flip (true → checked) undefined.** The declaration is durable
  (`spec:920-921`); nothing states whether it can be amended, and if a mapping is added
  mid-session (entitlement concept introduced for a payload class that had none), the
  predicate flips at the next revalidation point (every arm boundary, `spec:343-345`):
  the session then stands or falls on a grant check that was vacuous at create, with
  interim chunks committed under the vacuous regime suddenly subject to revocation
  disposal (I4.3′) — or, on the other reading, the session is grandfathered. Both readings
  are implementable; neither is stated. Equally, adding a mapping for a *new* session of a
  previously no-mapping class must not retroactively fence the old session's chunks.
  Missing: amendment rule (declaration immutable per session; flips apply only to sessions
  created after the amendment) or the contrary election, stated once. §4/Q4.
- **Revocation of no-mapping sessions** is then well-defined only by composition:
  never detected (vacuous at every revalidation), detection-latency bound
  `max(poll staleness, arm interval)` (`spec:345-348`) has no poll term for unmapped
  scopes. That is consistent — but the bound sentence should say the poll term is absent
  for no-mapping sessions rather than implying a bound that presupposes a probe.
- **U9 stale:** §11 `spec:1022` still claims U9 blocks "the I4.2′ session predicate
  (including session creation)" without the no-mapping exception I4.2′/I5.1′ now carry.
  Housekeeping, §4/Q4. (Q4 holds-with-missing-condition on the declarer/flip items; the
  fence core added in round 6 is unaffected.)

### 3.5 Restart-(ii) TTL expiry × `OnScopeActivation` latch-once (I5.2′′ × I5.3′)

Round-6 additions: restart semantics (`spec:499-503`), composed with I5.3′
(`spec:556-570`).

Interleaving: pre-crash, scope S activated under handle H; `OnScopeActivation` fires;
fetch pending (budget/trigger conditions unmet). Crash. Restart under adoption (same
handle H, same M5 durable generation — adoption returns the same generation,
`spine.rs:411-437` in prior audits' citations). Engagement elects restart-(ii) for trigger
TTLs: the trigger instance **expires at engagement, no fresh TTL granted**
(`spec:500-501`). Now compose with the latch: "re-engagement under the same handle does
not re-fire" (`spec:569-570`). The pending fetch waits for re-trigger or a new handle —
forever, under a deployment that re-engages the same scope every boot. Is that the
intended fail-closed reading, or does latch-once class policy (`spec:560-561`: pending
"until re-triggered or its class policy declares latch-once semantics") mean the latch
itself re-fires the fetch at engagement? The two sentences pull opposite ways and no
clause composes them:
- If TTL expiry dominates: every restart-(ii) deployment with a latched activation loses
  its pending activation fetch until an exogenous re-trigger — safe, but a liveness
  cliff the spec should state (and the counterexample at `spec:611-613` should own it).
- If latch-once dominates: engagement under the same handle re-fires despite TTL expiry,
  contradicting "no fresh TTL is granted" — the re-fire is a new trigger instance with a
  new TTL, which is exactly a fresh TTL.
Latch state durability is also unstated: I10.1′ lists "triggers+TTLs" durable
(`spec:911`) but no latch record; latch evaluation is "against M5 handle currency"
(`spec:562-563`), a pure function of current handle vs the handle at fire time — which
handle was at fire time must itself be durable state for restart evaluation, and is not
named. Handle-less variant identical (identity+stamp at fire time). Missing: one
composition sentence (TTL-(ii) expiry does not fire, does not consume, and does not
reset the latch; pending activation fetch after restart-(ii) engagement waits for
re-trigger/new handle; fire-time handle/identity+stamp is durable latch state) or the
contrary election. §4/Q5. Safety holds either way (nothing fires stale); liveness
semantics are asserted by omission.

### 3.6 Continuity master-pair: "minimum consistent" is never-early-safe only under one reading

Round-6 addition: `spec:512-521` (quoted §2.1/Q5), composed with the skew rule
(`spec:550-552`: remaining clamped to [0, original remaining]).

Per electing-(i) class *c*, the most-recent stamp contributes a wall pair (mono *m_c*,
wall *w_c*); candidates are *last_virtual + clamp(W_eng − w_c)* under the first formula,
or *m_c + clamp(W_eng − w_c)* under the per-stamp re-anchoring the skew rule describes.
The landed sentence states **both constructions in one breath** ("virtual-now₀ is the
minimum value consistent with all electing-(i) pairs" *and* "sets the initial value …
as *last pre-restart virtual value plus clamped elapsed downtime*") and they are not
equivalent: the second double-counts pre-shutdown running time between *m_c* and
*last_virtual* whenever the class's most-recent stamp predates the last advance.

Tasking question — pairs disagree (wall step between recordings), is minimum safe?
- **Under the candidate-minimum reading:** virtual-now₀ = min_c candidate_c never
  *advances* any pre-restart M7 stamp past its candidate due time, so `promote_retry_due`
  (`t <= now_ms`, `lifecycle/mod.rs:2710`) cannot fire a stamp early *relative to its own
  candidate*. Never-early holds for M7 stamps. The cost is delay (downtime partially
  discarded), bounded by candidate spread — liveness, not safety.
- **Under the "minimum value consistent with all pairs" reading** where "consistent"
  means satisfying each pair's equality constraint, disagreeing pairs (a wall step
  between *w_c1* and *w_c2* recordings makes the equalities unsatisfiable) admit **no**
  value: behavior undefined exactly in the skew case the clause exists for.
- **Skew-clamp composition:** candidates are clamped per stamp to [0, original remaining]
  (`spec:550-552`) — for downtime computation the clamp's upper bound is itself undefined
  (original remaining of *what*, for an elapsed-downtime quantity?). If the most-recent
  stamp of a class is a trigger TTL with small remaining, its candidate saturates low
  and drags the minimum down — safe (never-early) but the resulting now₀ can sit below
  *last_virtual*, freezing M7 retry stamps until virtual time re-advances past them:
  never-early ✓, never-frozen ✗ for planner stamps whose per-stamp re-anchoring is
  independent, potentially frozen-long for M7 stamps. The clamp guarantees non-negative
  *remaining* per planner stamp; it does not guarantee now₀ ≥ last_virtual.
Missing: define candidate per class explicitly as one formula, define now₀ := min
candidate (not "minimum consistent"), state now₀ ≥ last_virtual floor (or election
(ii) restart for the engagement), and state disagreement disposition (minimum wins;
spread is delay-only). §4/Q5. This is audit-5's own prescribed formula landed verbatim —
the defect was prescribed in audit-5 §4/Q5 and is falsified here as a round-6 composition
with the skew rule, which audit-5 did not compose.

### 3.7 Election (b) as registration: finisher mechanics and slot accounting contradict the (b) disjunction

Round-6 additions: consolidation disposition (`spec:698-708`), composed with the (b)
paragraph (`spec:688-694`) and I7.3′ (`spec:737-745`).

Round 6 elects: "(b) works are planner registrations whose trigger is bootstrap entry,
declared at engagement with their budget charge (inside G accounting, outside loop
admission)" (`spec:704-707`). The settled (b) paragraph it must compose with says: "the
planner work completes on the bootstrap outcome with no second fetch — the finisher is
the host that receives `BootstrapOutcome`, completing planner work with I1.2′′ evidence
(as amended) **or the planner work is not created for bootstrap-covered keys**"
(`spec:689-693`) and "Silent double-fetch … forbidden" (`spec:693-694`).

- **Created-or-not contradiction.** If (b) works *are* registrations (round 6), the
  "or not created" disjunct is dead for elected-(b) keys; if they are not created, there
  is no work to carry the declared budget charge. The spec must elect one reading for
  (b) registrations specifically. This matters mechanically, next bullet.
- **Completion without claim/finish is unperformable as written.** A created M7 work
  completes only via `finish_attempt_at` on a live attempt (frozen: attempt must exist,
  executor/ownership must match — `lifecycle/mod.rs:1387-1416` in prior audits). Bootstrap
  is not an arm: `bootstrap()` runs its own scoped load epochs and applies the snapshot
  (`spine.rs:777`, `:814-816`, `:835`) with no `claim_attempt` and no load token issued to
  any finisher. So a created-(b) work needs either (i) a planner claim + host finish with
  evidence — but the claim can only happen after bootstrap returns (planner loop starts
  after `bootstrap()`, `spec:927-930`; I7.1′′ planner claims wait), at which point the
  token-bound predicate (I1.2′′, `spec:119-129`) demands a swap under *this attempt's*
  token with no intervening epoch swap — the bootstrap second epoch (`spine.rs:835-838`)
  is precisely an intervening epoch swap, and no token was ever issued for this attempt;
  or (ii) completion by outcome alone with no claim/finish — leaving the M7 work
  `Registered` forever, claimable by the first loop turn, producing the forbidden double
  fetch. The (b) evidence exception (bootstrap epoch activation record as the token-bound
  record, sampled post-return per I7.1′′) is never stated. §4/Q7.
- **Slot accounting during bootstrap (no loop runs).** "Inside G accounting, outside loop
  admission" (`spec:705-706`): charge at engagement (before `bootstrap()`, per boot
  order) occupies planner counters while no loop exists to admit, expire, or release.
  Release follows I3.1′ (finish recording / expiry recording, `spec:259-265`) — both
  planner-loop observations unavailable during bootstrap. If `fetch_remote` hangs,
  I7.3′ expiry is presentation-only (`spec:737-741`) and (b) slots are held for the
  duration; if `bootstrap()` returns `Blocked`, episode consumption/liveness of the held
  (b) slots until first loop turn is unstated. Whose transaction updates the counters at
  charge (engagement/planner) and release (host finisher? loop observation on first
  turn?) is unnamed, and I3.1′ validation (floors ≤ G) does not validate declared (b)
  charges against remaining G. Missing: charge/release points and actors for (b), plus
  (b)-charge validation at engagement. §4/Q7.

### 3.8 Handle-less presentations: latch defined, evidence stamp and validity bridge still M5-only

Round-6 additions: I5.3′ handle-less latch (`spec:563-568`), composed with I1.2′′
(`spec:110-112`) and I10.3′ (`spec:972-975`, `spec:994-996`).

I5.3′ now admits activations "presented without an M5 handle" carrying "a planner
scope-identity and a stamp source declared at registration". Two operative clauses still
presuppose the handle unconditionally:

- **Evidence stamp.** I1.2′′ requires "scope stamp equal to **the current M5 durable
  generation**" (`spec:111-112`) for *every* ordinary registration — no handle-less
  alternative ("or the declared stamp source's current value, for handle-less
  registrations"). A handle-less registration's finisher cannot evaluate the predicate
  as written: there is no M5 handle whose durable generation could be current, and the
  atomic sampling surface's stamp input (M1 scoped snapshot stamp) is the M5 scope
  generation by construction. Audit-5 §4/Q5 prescribed only the latch wording; the
  evidence composition is round-6 debt. The auth-agnostic header promise ("usable with
  no auth concept anywhere", `spec:32-33`; handle-less inputs listed `spec:29-31`) is
  therefore still false for evidence, not just latching.
- **Validity bridge.** "Every fetch work is registered with `validity_scope = Some(...)`
  bound to its M5 handle's namespace (a `None` validity scope … is forbidden)"
  (`spec:972-975`) and "The planner checks M5 handle currency … at registration, claim,
  each chunk commit, and finish" (`spec:994-996`). A handle-less registration has no M5
  handle namespace to bind and no handle currency to check — it is refused by the bridge
  even when I5.3′ admits its presentation. Either handle-less registrations are
  typed-refused at the bridge (making I5.3′'s handle-less path dead for fetch works —
  contradicting its purpose) or the bridge needs its handle-less binding (declared
  scope-identity string as validity_scope, stamp-source currency check substituted).
  One reading must be stated. §4/Q5/Q10 (wording assigned there; Q10 verdict below).
  Safety is not at risk — refusal is fail-closed — but the auth-agnostic operative claim
  remains narrower than the header, as audit-5 §3.6 found for the latch alone.

### 3.9 New frozen-semantics misstatements in round-6 text

1. **Token polling "via the I1.2′′ finisher sampling surface"** (`spec:64-65`): the surface
   as specified returns token-bound *activation records for attempts* (new M8/M1-additive
   work, `spec:131-140`); a per-query current-token polling accessor is a different,
   broader surface never named as new work. Cited as if it existed in the spec's own
   terms — §3.3.
2. **Election (b) completion mechanics** (`spec:690-693`, `704-708`): asserts completion
   "with I1.2′′ evidence" for works whose fetch involved no claim, no executor load
   activation, and no token — a predicate that cannot be evaluated as written for the
   bootstrap-epoch swaps (`spine.rs:777`, `:835`) that actually publish. §3.7.
3. **VM re-seed instruction** (`spec:543-549`): "must re-seed the coordinator instance
   (fresh construction epoch) before `recover()`" — frozen code offers no re-seed entry
   point; the only performable reading is constructing a new coordinator (auto-minted
   id, `lifecycle/mod.rs:670-679`, prior audits) *and* re-registering definitions into its
   empty volatile registry before `recover()` dispositions by definition policy. The
   sentence as written invites a search for a non-existent API. Wording-level; the
   twin-timeline risk declaration itself is correct and complete.
4. **"Fences per I1.2′′/I6.3′"** for a completed foreign remote refresh (`spec:65-66`):
   I6.3′ fencing sequences planner arms; it cannot fence a publication M1 has already
   swapped. Overclaim, mechanism elsewhere sound — §3.3.
5. Everything else newly asserted about frozen code in round 6 verified accurate:
   anchor never-claimed / occurrence shape (`:1145-1147`, `:2676`), per-series
   materialization (`:2581-2692`), load-generation bump sites (`query/mod.rs:467`, `:639`,
   `:766-770`), `RemoteSnapshot` sections and apply-all (`spine.rs:181-186`, `:814-816`,
   prior audits), planner-callable `advance_validity_generation` for the elected reader
   (`lifecycle/mod.rs:924-932`, prior audits).

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds-with-missing-condition

> **I1.1′ (amended, detection duties)** … a load-generation bump on a registered query not
> attributable to a planner arm **— detection is a planner-loop duty (I5.4′): token
> polling of all registered queries at a declared maximum interval via a named
> polling surface (new M8/M1-additive work: current load-generation token per query,
> distinct from the I1.2′′ finisher activation record), where attributable bumps are
> those of claimed arms for that query and of bootstrap epochs inside the I7.1′ window;
> any other bump is recorded as an I1.1′ violation, refuses evidence for any planner
> attempt on that query until a planner fetch supersedes it (the foreign publication
> itself stands) —** is recorded as an I1.1′ violation and fences per I1.2′′/I6.3′.
> **Periodic governance (amended):** … Fetch works must not be registered as M7 periodic
> anchors, **and fetch definitions must not carry a periodic spec (validated at planner
> registration)**; host-called periodic materialization of a fetch series is an I1.1′
> violation, **detected by planner-loop enumeration of works for unplanned anchors/
> occurrences (cadence and disposition — cancel occurrence works, record violation —
> stated in I5.4′)** — periodic re-fetch is expressed as a planner trigger **re-emitted
> by the planner loop at a declared interval as a fresh trigger instance (episode
> policy per re-fire stated at registration)**, never as an anchor. Remainder unchanged;
> add both bullets to the I5.4′ duty list.

### Q2 — holds

No correction.

### Q3 — holds

No correction. (Rollback metering landed verbatim; election-(b) charge mechanics are
corrected under Q7.)

### Q4 — holds-with-missing-condition

> **I4.2′ (amended, no-mapping declarer and flip)** … **The no-mapping declaration is made
> by [the host at engagement / the application at registration — one actor named here],
> is durable plan state (I10.1′), and is immutable for any session created under it: a
> mapping added later applies only to sessions created after the amendment (predicate
> flip true→checked is prospective only; chunks committed under the vacuous regime are
> not retroactively fenced). For no-mapping sessions the detection-latency bound has no
> poll term.** Remainder unchanged.
>
> **§11 U9 (amended):** … blocks … the I4.2′ session predicate (including session
> creation, **the I4.2′ no-mapping vacuous-true exception excepted**) …
>
> **I4.3′ (touch-up):** name the blob domain's concrete store in the endpoint declaration
> (role name alone does not discharge "named here" for the blob domain).

### Q5 — holds-with-missing-condition

> **I5.2′′ (amended, continuity candidate defined)** … **For each electing-(i) class the
> candidate is *m_c + clamp(elapsed wall since that class's most-recent stamp pair, 0,
> that stamp's original remaining duration)*; virtual-now₀ is the minimum candidate,
> floored at the durable last pre-restart virtual value (candidate disagreement is
> delay-only, never early; if the floor itself cannot be validated the engagement
> restarts the affected classes under (ii)). The "*last pre-restart virtual value plus
> clamped elapsed downtime*" construction is deleted as inequivalent.** Remainder
> unchanged.
>
> **I5.3′ (amended, TTL×latch composition)** … **Restart-(ii) TTL expiry at engagement
> neither fires nor consumes the latch: a latched `OnScopeActivation` fetch whose TTL
> expires at engagement remains pending until re-triggered or a new handle/identity+stamp
> (stated as the fail-closed reading), and the fire-time handle (or identity+stamp) is
> durable latch state (I10.1′).** Remainder unchanged.
>
> **I1.2′′ (amended, handle-less stamp)** … scope stamp equal to **the current M5 durable
> generation (handle-presented registrations) or the declared stamp source's current
> value (handle-less registrations, I5.3′)** … Remainder unchanged.

### Q6 — holds

No correction.

### Q7 — holds-with-missing-condition

> **I7.1′ (amended, election-(b) mechanics)** … Election (b) works are planner registrations
> whose trigger is bootstrap entry, declared at engagement with their budget charge
> (inside G accounting, outside loop admission); **the (b) work is not created as a
> claimable M7 obligation [or: is created and is completed by a planner claim immediately
> after bootstrap return whose evidence is the bootstrap epoch activation record sampled
> post-return per I7.1′′ — one reading stated here, deleting the other disjunct in the
> (b) paragraph]. Budget charge/release for (b): charged by the planner at engagement
> (validated against G at engagement, I3.1′), released at the finish recording by
> planner-loop observation on its first turn; a hung `bootstrap()` holds the charge
> (I7.3′ expiry does not release it).** Remainder unchanged.

### Q8 — holds

No correction. (Step (0)/(0b) aliasing is corrected under Q10 as numbering hygiene; the
Q8 mechanism — discharge timing, fallback, same-turn in-process discharge — is complete.)

### Q9 — holds

No correction.

### Q10 — holds-with-missing-condition

> **I10.2′ (amended, numbering ≠ boot execution order)** … Recovery steps: **numbering is
> not execution order at boot. Normative boot execution order is: `recover()` → (0b)
> tombstone discharge → (0a) clock re-anchoring → (1) expiry pass → (2) episode
> reconciliation → (3) session state → (4) counters; (0a) is an engagement/boot step only
> (in-process recovery runs (0b) in the same turn per I8.2′ with no (0a)). Planner claims
> occur only after (0b)–(2).** Remainder unchanged.
>
> **I10.3′ (amended, handle-less binding)** … Every fetch work is registered with
> `validity_scope = Some(...)` bound to its M5 handle's namespace **(handle-presented), or
> to its I5.3′ declared scope-identity string with the declared stamp source substituted
> for M5 handle currency at registration/claim/chunk/finish (handle-less) — one binding
> rule per presentation kind, stated here; a `None` validity scope remains forbidden.**
> Remainder unchanged.
>
> **Housekeeping:** rename I8.2′/I5.4′ "step (0)" to "(0b)" throughout (or define
> "step (0) ≡ (0b)" once in I10.2′); delete I5.4′'s "ordered before step (0)'s claims"
> lead sentence (`spec:591-593`) in favour of the turn-order sentence.

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision round; minimal
remaining set (5 items, no settled election reopened — every item composes two round-6
additions that currently contradict or omit each other):**

1. **Detection duties in I5.4′** — token polling of registered queries (named polling
   surface as new work, declared cadence, attributable-bump rule, data-consequence
   disposition) and anchor/occurrence enumeration (cadence, disposition), both added to
   the exhaustive duty list; fetch-definition `periodic = None` validated at registration;
   periodic re-fetch substitute mechanics defined (planner re-emission duty or delete
   "TTL re-fire"). (§3.2, §3.3)
2. **Clock composition** — continuity candidate defined as one formula (per-class
   candidate, minimum, last-virtual floor, disagreement = delay-only); restart-(ii)
   TTL-expiry × latch-once composition stated with durable latch state. (§3.5, §3.6)
3. **Entitlement vacuous-true lifecycle** — declarer named, mid-session flip prospective-only
   (or contrary election), no-poll-term in the latency bound; U9 row excepted. (§3.4)
4. **Election-(b) mechanics** — one reading (no M7 obligation, or post-bootstrap claim with
   bootstrap-epoch activation record as evidence); charge validation at engagement and
   charge/release actors during bootstrap stated. (§3.7)
5. **Handle-less completion of the auth-agnostic promise** — I1.2′′ stamp clause generalized
   to the declared stamp source; I10.3′ validity binding per presentation kind; I10.2′
   numbering-vs-execution-order sentence and step (0)/(0b) alias cleanup. (§3.8, §3.1)

**What holds and must not be reopened in round 7:** I1.1′ sole-claimer core and
remote-refresh/anchor prohibitions as statements; I1.2′ loop duties and I1.2′′
atomic/token-bound/current-at-finish evidence core; I1.3′ planner-owned graph; all of Q2;
I3.1′–I3.4′ including now-landed rollback metering; I4.1′ session machine, I4.2′ manifest/
integrity/per-arm revalidation and vacuous-true rule itself, I4.3′ purge order and
two-write protocol with sentinel-stranded exit, scoped adoption, delegated exemption,
pre-handoff and trust-scope sentences, I4.4′ veto; I5.1′ probe/U9 core, I5.2′′ owner
classing, adopted call-site translation, restart-(ii) per-type semantics, continuity/
minting/atomicity/restore-acts machinery, never-early clamp, I5.3′ latch core and
handle-less latch presentation, I5.4′ formula, duty list core, turn order, cadence and
suspension sentences; I6.1′–I6.3′ as amended (pattern deletion complete); I7.1′ wire-bytes
election and residue disposition, election-(b) finisher evidence intent, I7.1′′, I7.2′
empty-critical reading, I7.3′ uniform entry start, I7.4′; I8.2′ tombstone ordering,
fallback, delegated carve-out, non-blocking sentence, boot discharge, I8.3′; I9.1′ episode
keying, store-port election, handle-sharing, outcome filter, ordering sentence, I9.2′,
I9.3′(c) split; I10.1′ durable contents (incl. last-virtual and no-mapping declarations)
and boot order, I10.2′ renumbered steps and claims-after-(0b)–(2) gate, I10.3′
outgoing/clear direction, identity mapping, planner-reader election, typed refusal
surface. Round 6 landed every audit-5 sentence in its home clause; round 7 is a
composition pass over five seams, not a redesign.
