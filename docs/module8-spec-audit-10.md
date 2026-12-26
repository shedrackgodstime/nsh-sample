# Module 8 Specification — Adversarial Audit 10

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 10,
spec-audit-1 … spec-audit-9 corrections folded in). **Method:** contract-level only, as in
audits 1–9, and deliberately narrow per tasking: verify the single audit-9 §4/Q10 correction
(family declared at registration + durable in I10.1′; scope-identity string stream-unique,
conflicting registration refused typed) landed at full strength in its home clauses (§2),
then falsify only its three immediate compositions (§3): latch identity+stamp comparability
across families, registration-refusal surface against I5.3′, and handle-presented namespace
strings versus handle-less scope-identity strings in the shared `validity_scope` key space.
Frozen facts checked against
`crates/app-model/src/{lifecycle/mod.rs,composition/spine.rs}` (line citations below are to
those files unless prefixed `spec:` / `audit9:`). The settled core of audits 1–9 is not
re-litigated. Nothing was edited except this file; the specification was not modified.

**Headline:** the audit-9 correction landed **verbatim** in both prescribed loci —
I10.3′ stream paragraph and I10.1′ durable contents (§2) — and two of its three immediate
compositions hold: cross-family latch comparison is now impossible for a given string
(§3.1), and the new registration refusal sits on exactly the I5.3′ typed-at-registration
surface (§3.2). The third does not discharge: the landed uniqueness covers the string
across handle-less *families*, but nothing covers the same string across *presentation
kinds* — an M5 namespace bound handle-presented and a handle-less scope-identity string
write the identical frozen `validity_scope` key (`spec:1170-1174`), both namespace and
identity strings are arbitrary host-supplied text (frozen `begin_scope` accepts any
non-blank namespace, `spine.rs:404-406`), and no clause refuses the equality in either
direction, so a switch-away advance or a handle-less replacement advance fences the other
kind's still-current works (§3.3). **Not stable for implementation design; one further
text-only sentence-block (§4) closes the set without reopening any settled election.**

## 1. Verdict table

Scope note: only Q5 (latch composition) and Q10 were put to this pass. Rows marked
"untouched" carry no round-10 addition and were not re-audited, per tasking.

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds** | Untouched by round 10; not re-litigated. |
| Q2 Classes/ordering | **holds** | Untouched; not re-litigated. |
| Q3 Budgets | **holds** | Untouched; not re-litigated. |
| Q4 Bulk sessions | **holds** | Untouched; not re-litigated. |
| Q5 Triggers/clock | **holds** | Latch probe only: same-string cross-family latch comparison is impossible by stream-uniqueness + durable family (§3.1). |
| Q6 Coalescing | **holds** | Untouched; not re-litigated. |
| Q7 Critical path | **holds** | Untouched; not re-litigated. |
| Q8 Cancellation | **holds** | Untouched; not re-litigated. |
| Q9 Failure/retry | **holds** | Untouched; not re-litigated. |
| Q10 Durability | **holds-with-missing-condition** | Audit-9 sentence landed verbatim in I10.3′ and I10.1′ (§2); cross-kind (namespace vs handle-less string) validity-key collision unstated (§3.3). |

## 2. Job 1 — Verification of the audit-9 §4/Q10 correction

Audit-9 prescribed exactly one correction block (§4/Q10):

> "**The stamp-source family is declared at registration together with the stamp source
> (I5.3′) and is durable registration contents (I10.1′); a scope-identity string belongs
> to exactly one family (stream): a registration presenting a scope-identity string
> already registered under a different family is refused typed, because the handle-less
> `validity_scope` is that string in frozen M7 and an advance keyed by it cannot be
> stream-independent.**" (audit9 §4/Q10)

**Landed verbatim in its home clause (I10.3′ stream paragraph): Full.**
`spec:1210-1217` carries the sentence word-for-word, inserted inside the stream paragraph
immediately after "no advance crosses streams" and before "Concurrent live identities
within one stream are not supported" (`spec:1217-1218`), with the round-9 remainder
(single-active streams, presentation-as-replacement `spec:1204-1209`; advance-failure
refusal-before-acceptance, predecessor current, works continuing, latch unconsumed
`spec:1218-1223`) retained unchanged. All three prescribed elements are present at full
strength: (i) declaration locus — family "declared at registration together with the
stamp source (I5.3′)", i.e. the same registration act that today admits the source under
`spec:137-144` / `spec:651-655`; (ii) durability — "durable registration contents
(I10.1′)", discharged in the list below; (iii) uniqueness + refusal — string belongs to
exactly one family, conflicting-family registration "refused typed", with audit-9's own
frozen-key rationale restated ("the handle-less `validity_scope` is that string in frozen
M7 and an advance keyed by it cannot be stream-independent", `spec:1215-1217`).

**Landed in I10.1′ durable contents: Full.**
`spec:1110-1111`: "latch fire-time handle/identity+stamp, and stamp-source family
(I5.3′/I10.3′)", appended to the "Durable contents additionally:" list (`spec:1101-1111`)
under the standing "registrations … Durable in the plan/session store" entry
(`spec:1097-1101`). Family is therefore restored verbatim at boot
(registration/reload, `spec:1113-1116`) and available to the registration-time uniqueness
check and to advance-time derivation (durable plan state, `spec:1183-1188`) — which is
what §3.1's reload composition relies on. No other durable-contents change was required
by audit-9 §4/Q10 and none is missing.

No partial landing, no stale companion: `family` occurs at `spec:1111, 1206, 1210, 1213,
1215` only, every occurrence inside the landed sentence, its durable entry, or the
round-9 stream definition it completes.

## 3. Job 2 — Immediate compositions of the landed correction

### 3.1 Latch identity+stamp comparability across families — holds

Composed clauses: the latch rule (`spec:648-655`: same identity+stamp no re-fire, new
identity/stamp fires; durable fire-time identity+stamp, `spec:662-663`, `spec:1110`),
the landed uniqueness + durable family (`spec:1210-1217`, `spec:1111`), and the
registration-admission rules (`spec:137-144`, `spec:651-655`).

Holds. The latch test is equality of (identity, stamp) against the registration's own
durable fire-time record — stamps are never ordered or subtracted across sources, so
"comparability" can only bite if one identity string could carry latch records produced
under two families. Round 10 forecloses exactly that: a string's family is fixed at its
first registration (declared with the source, durable), and a second registration of the
same string under a different family is refused typed before any work, latch record, or
`validity_scope` binding exists. Post-restart, reload restores the durable family +
string + latch triple together (`spec:1111`, `spec:1113-1116`), so the comparison resumes
against the same family — reload is restoration of already-validated durable state, not
a fresh presentation that could re-declare the family. Two registrations in *distinct*
families with *distinct* strings never compare stamps across families: each latch
evaluates its own declared source's stamp against its own fire-time record, and a
presentation in family F2 is not evaluated as a candidate stamp for an F1 registration.
The audit-9 §3.4 undefined-composition ("identity+stamp pairs whose stamps come from
incomparable families") is reachable only via the same string under two families, which
is now unregistrable. No correction.

### 3.2 Registration-refusal surface against I5.3′ typed refusals — holds

Composed clauses: I5.3′ (`spec:651-655`: handle-less activation must carry identity +
stamp source "declared at registration … or the registration is refused typed"), I1.2′′
(`spec:137-144`: non-atomically-sampleable source → "registration is refused typed"),
the landed sentence (`spec:1213-1215`: conflicting-family registration "refused typed"),
and the distinct advance-failure surface (`spec:1201-1203`, `spec:1218-1223`: typed
refusal returned by the activation-presentation entry before acceptance, latch
unconsumed).

Holds. The new refusal is on the same surface, at the same moment, with the same
consequence class as both existing registration refusals: typed, at registration, before
any durable registration/latch/work state is created for the refused presentation — so
no refused string ever enters the advance derivation set (derived from durable plan
registrations, `spec:1183-1188`) and no refused family's advance can key on it. It is
not conflated with the activation-presentation refusal, which governs a different act
(presenting an identity in an admitted stream) on a different entry with its own
continuation rule (`spec:1219-1223`); the landed sentence names "a registration
presenting … is refused typed", unambiguously the registration entry. As with the
I5.3′/I1.2′′ refusals it sits beside, "typed" names the refusal kind class at contract
level (error-variant naming is endpoint-declaration/API work, as the spec already does
for the switch/clear refusal, `spec:1192-1194`); surface consistency is what an
implementer codes against, and it is exact. No correction.

### 3.3 Handle-presented namespace vs handle-less identity string in the shared validity key — holds-with-missing-condition

Composed clauses: the single binding rule (`spec:1170-1174`: handle-presented works bind
`validity_scope = Some(...)` to the M5 handle's namespace; handle-less works bind it to
the declared scope-identity string — "**one binding rule per presentation kind**" into
the same frozen string key), the mapping validation (`spec:1179-1182`: `validity_scope`
string == M5 namespace, "planner-validated at registration" — stated only *within* a
handle-presented registration), advance-time derivation (`spec:1182-1196`), frozen M7
keying (`advance_validity_generation(scope: &str)`, `lifecycle/mod.rs:924-932`;
claim/finish compare the record's generation against the string-keyed generation and
return `StaleValidity`, `:1088-1092`, `:1216-1221`), frozen M5 namespace domain
(`begin_scope(namespace: &str)` refuses only blank text, `spine.rs:404-406`; handle
namespace is that arbitrary string, `spine.rs:143-154`), and the landed uniqueness
sentence (`spec:1210-1217`).

Tasking question: the landed sentence refuses a scope-identity string "already registered
under a different family". Does anything state the corresponding rule across presentation
kinds — a handle-less string equal to an M5 namespace, or a handle-presented namespace
equal to a registered handle-less string? It does not:

- The refusal's subject is a *family* conflict between handle-less registrations
  (`spec:1213-1215`). A handle-presented registration declares no family and presents no
  scope-identity string; it binds its namespace. Nothing in `spec:1179-1182` (validate
  `validity_scope` == namespace for that registration) or `spec:1189-1196` (refuse an
  advance-set derivation mismatch) compares the two kinds' strings, and no reserved
  prefix or disjointness convention for either string domain is stated anywhere in the
  spec. Both domains are host-supplied arbitrary non-blank text in frozen code.
- Counterexample, both directions admissible as written. (a) Handle-presented first:
  namespace `"local-1"` bound for R_H; then handle-less registration presenting string
  `"local-1"` under F1 — refused only if `"local-1"` is "already registered under a
  different family"; R_H has no family, so it registers. A later F1 replacement
  presentation advances `"local-1"` before the new identity fires (`spec:1207-1208`),
  and R_H's works — whose M5 handle currency (namespace + generation + owner_epoch) is
  unchanged — fail the frozen string-keyed check with `StaleValidity`. (b) Handle-less
  first: S = `"local-1"` registered under F1; then a handle-presented registration for
  namespace `"local-1"` passes its within-registration mapping validation. An M5 switch
  away from `"local-1"` advances the outgoing namespace before `begin_scope`
  (`spec:1159-1162`) and fences the still-current F1 stream's works identically. In
  both directions an advance of one kind silently fences the other kind — precisely the
  failure mode the landed sentence's own rationale names ("an advance keyed by it cannot
  be stream-independent", `spec:1215-1217`), now across kinds instead of across
  families. The I6.1′ fetch-identity key `(scope-identity, data_key, freshness-class)`
  shares the same textual scope-identity, so the equality additionally merges the two
  kinds' coalescing identity — but the validity-key fence alone falsifies the
  independence the stream paragraph asserts.
- The registration-time checks alone would still miss one ordering: a handle-less string
  S registered first (no handle-presented binding exists yet), then `begin_scope(S)`
  with no handle-presented planner registration ever made, then switch-away — the
  outgoing-namespace advance keys `S` and fences the F1 works although no registration
  in either direction ever presented the equality. (Clear is not the falsifier here:
  its derived advance set already includes handle-less strings by settled derivation,
  `spec:1162-1165`, `spec:1184-1188`; the switch outgoing advance is kind-specific.)
  The cure therefore needs the existing switch-orchestration typed-refusal surface
  (`spec:1191-1196`), not only the registration surface.

This is a missing condition, not a failure of the landed landing: the distinct-string
case works exactly as round 9/10 state it, and the audit-9 equal-string/different-family
case is closed. Only the cross-kind equality — the same frozen-key argument one step
over, created/exposed by putting the second binding rule into the same key space
(`spec:1170-1174`, round 7) and now made conspicuous by round 10's uniqueness sentence
and its rationale — is unstated. Missing condition, §4/Q10.

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q5 — holds

No correction. (Latch cross-family comparability discharged by stream-uniqueness +
durable family, §3.1; Q5 additions beyond the latch were settled in rounds 1–9 and are
untouched here.)

### Q10 — holds-with-missing-condition

> **I10.3′ stream paragraph (add immediately after the landed family sentence,
> `spec:1210-1217`)** … **The same uniqueness covers the whole frozen `validity_scope`
> key space across presentation kinds: a handle-less scope-identity string equals no M5
> namespace bound as a handle-presented `validity_scope` in durable plan state, and a
> handle-presented registration whose namespace equals an already-registered handle-less
> scope-identity string is refused typed at registration (the I5.3′ registration
> surface), because both bindings write the same frozen generation key and a switch
> advance keyed by that namespace cannot be independent of the handle-less stream; the
> switch orchestration entry likewise typed-refuses advancing the outgoing namespace
> when its string equals a live handle-less scope-identity string (the I10.3′
> derivation-refusal surface), so a namespace begun after the handle-less registration
> cannot fence that stream silently at switch-away.**

No I10.1′ change is needed: both sides of the equality (handle-presented
`validity_scope` bindings, handle-less strings + families) are already durable
registration contents (`spec:1097-1111`), and the derivation reader already reads them
from durable plan state (`spec:1183-1188`). The string binding itself is unchanged for
admitted registrations — refusal, not re-keying, exactly as audit-9 elected for the
cross-family case.

All other questions: **holds**, no correction (untouched by round 10; §1 scope note).

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision; minimal remaining
set (1 item, no settled election reopened — it extends round 10's own uniqueness sentence
and its stated frozen-key rationale across the two presentation kinds that share the key
space, and redesigns nothing):**

1. **Validity-key string uniqueness across presentation kinds.** A handle-less
   scope-identity string must differ from every handle-presented namespace (and vice
   versa), refused typed at registration in both directions; the switch orchestration
   entry typed-refuses an outgoing-namespace advance equal to a live handle-less string.
   (§3.3)

**What holds and must not be reopened in round 11:** the audit-9 correction as landed —
family declared at registration together with the stamp source (I5.3′ locus), family +
latch triple durable in I10.1′, scope-identity string unique to one family with
conflicting-family registration refused typed on the I5.3′ registration surface, frozen
string-key rationale stated in the home clause (§2); cross-family latch comparability
closed by that uniqueness + durability, including at boot reload (§3.1); the
registration-refusal surface itself, distinct from the activation-presentation
advance-refusal surface with its predecessor-continuation rule (§3.2); and, from round 9,
single-active streams with presentation-as-replacement and no advance crossing streams
for admitted distinct strings. Round 10 landed audit-9's sentence verbatim in both
prescribed loci with no stale companion; the remaining item is the same sentence's
rationale applied to the adjacent kind — one unstated equality in a shared key space,
not a propagation sweep and not a redesign.
