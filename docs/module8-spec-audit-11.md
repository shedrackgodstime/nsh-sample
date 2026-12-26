# Module 8 Specification — Adversarial Audit 11

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 11,
spec-audit-1 … spec-audit-10 corrections folded in). **Method:** contract-level only, as in
audits 1–10, and deliberately narrow per tasking: verify the single audit-10 §4/Q10 correction
(validity-key string uniqueness across presentation kinds: registration refusal both directions
+ switch-orchestration typed refusal) landed verbatim at full strength in its home clause
(I10.3′ stream paragraph, §2), then falsify only its three immediate compositions (§3):
switch-orchestration refusal against a live handle-less identity, registration refusal in
both orderings, and the clear path. Frozen facts were not re-opened beyond those audit-10
already cited (`spec:` = round-11 spec; `audit10:` = `module8-spec-audit-10.md`). The settled
core of audits 1–10 is not re-litigated. Nothing was edited except this file; the
specification was not modified.

**Headline: STABLE FOR IMPLEMENTATION DESIGN.** The audit-10 correction landed **verbatim**
in the I10.3′ stream paragraph (§2), and all three immediate compositions hold: "live" is
derivable by the elected derivation reader (durable plan + handed `LifecycleStore`), a refused
switch is not a dead end (the host can retire/replace the handle-less stream first, §3.1);
both registration orderings are refused at the registration surface over already-durable
contents (§3.2); and clear is correctly outside the new switch predicate because clear's
settled derived advance set already includes handle-less strings (§3.3). No correction.

## 1. Verdict table

Scope note: only the audit-10 §4/Q10 correction and its immediate compositions were put to
this pass. Rows marked "untouched" carry no round-11 addition and were not re-audited, per
tasking.

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds** | Untouched by round 11; not re-litigated. |
| Q2 Classes/ordering | **holds** | Untouched; not re-litigated. |
| Q3 Budgets | **holds** | Untouched; not re-litigated. |
| Q4 Bulk sessions | **holds** | Untouched; not re-litigated. |
| Q5 Triggers/clock | **holds** | Registration-surface composition only: the cross-kind refusal sits on the I5.3′ declared-at-registration surface (§3.2). |
| Q6 Coalescing | **holds** | Untouched; not re-litigated. |
| Q7 Critical path | **holds** | Untouched; not re-litigated. |
| Q8 Cancellation | **holds** | Untouched; not re-litigated (retire-first disposition in §3.1 uses the settled handle-less advance, not a new cancellation mechanism). |
| Q9 Failure/retry | **holds** | Untouched; not re-litigated. |
| Q10 Durability | **holds** | Audit-10 sentence landed verbatim in I10.3′ (§2); switch refusal derivable and performable, both registration directions refused over durable contents, clear correctly excluded (§3). |

## 2. Job 1 — Verification of the audit-10 §4/Q10 correction

Audit-10 prescribed exactly one correction block (§4/Q10):

> "**The same uniqueness covers the whole frozen `validity_scope` key space
> across presentation kinds: a handle-less scope-identity string equals no M5
> namespace bound as a handle-presented `validity_scope` in durable plan state, and a
> handle-presented registration whose namespace equals an already-registered handle-less
> scope-identity string is refused typed at registration (the I5.3′ registration
> surface), because both bindings write the same frozen generation key and a switch
> advance keyed by that namespace cannot be independent of the handle-less stream; the
> switch orchestration entry likewise typed-refuses advancing the outgoing namespace
> when its string equals a live handle-less scope-identity string (the I10.3′
> derivation-refusal surface), so a namespace begun after the handle-less registration
> cannot fence that stream silently at switch-away.**" (audit10 §4/Q10)

**Landed verbatim in its home clause (I10.3′ stream paragraph): Full.**
`spec:1217-1232` carries the sentence word-for-word, inserted inside the stream paragraph
immediately after the landed family sentence (`spec:1210-1217`) and before "Concurrent live
identities within one stream are not supported" (`spec:1232-1233`), with the round-9/10
remainder (single-active streams, presentation-as-replacement `spec:1204-1210`;
advance-failure refusal-before-acceptance, predecessor current, works continuing, latch
unconsumed `spec:1233-1238`) retained unchanged. All prescribed elements are present at full
strength: (i) whole-key-space uniqueness across presentation kinds; (ii) the
handle-presented direction refused typed at registration on the named I5.3′ surface
(`spec:1221-1224`); (iii) the frozen-key rationale restated (`spec:1224-1227`); and (iv) the
switch-orchestration typed refusal for an outgoing namespace equal to a live handle-less
string, on the named derivation-refusal surface (`spec:1227-1232`), covering the
namespace-begun-after-registration ordering audit-10 §3.3 constructed. No clause in the
paragraph weakens any element, and no second, divergent statement of the cross-kind rule
exists elsewhere in the spec.

**No I10.1′ change was prescribed by audit-10 §4/Q10, and none is missing (§3.2 verifies the
sufficiency claim).**

## 3. Job 2 — Immediate compositions of the landed correction

### 3.1 Switch-orchestration refusal vs a live handle-less identity — holds

Composed clauses: the landed refusal (`spec:1227-1232`), the advance-time derivation
(`spec:1182-1188`: derived from durable plan state, "the registered `validity_scope`s of
live planner fetch works — **including handle-less scope-identity strings**", "reader
elected here: the planner performs the advance as an engagement duty, deriving liveness
from the handed `LifecycleStore` read (I9.1′)"), the derivation-refusal surface it names
(`spec:1189-1196`: typed refusal "returned by the switch/clear orchestration entry that
interposes before `begin_scope`/`clear_scope`"), the switch ordering (`spec:1159-1162`:
advance outgoing **before** `begin_scope`), and the handle-less retirement advance
(`spec:1197-1204`).

- **"Live" is derived, by the elected reader, from the named sources.** The refusal
  predicate — outgoing namespace string equals a *live* handle-less scope-identity string —
  inherits the derivation paragraph's definition: a handle-less string is live exactly when
  it is among the registered `validity_scope`s of live planner fetch works, liveness read
  from the handed `LifecycleStore`, performed by the planner as an engagement duty
  (`spec:1184-1188`). The switch orchestration entry is that same planner duty interposing
  before `begin_scope` (`spec:1192-1194`), so at switch time the entry can evaluate the
  predicate from durable plan state + handed store before any advance is issued. If the
  handle-less registration has no live works, the string is not in the derived set and the
  switch advance fences nothing — no refusal is needed and none is stated; if any live work
  carries the string, the refusal fires before the fence. There is no third reading in
  which a live fenced-to-be work exists but the string is underivable.
- **A refused switch does not strand the host.** The refusal returns before `begin_scope`
  (`spec:1192-1194`), so the outgoing scope remains current and its works continue — the
  same before-acceptance posture the paragraph states for handle-less advance failures
  (`spec:1234-1238`). The performable disposition is stated in the adjacent handle-less
  paragraph: the host declares the scope-identity retired or replaced, the planner advances
  the handle-less `validity_scope` (via the activation-presentation entry,
  `spec:1197-1204`), and the predecessor's now-unfinishable arms are disposed by the
  planner-loop expiry duty (`spec:1239-1240`, I1.2′/I5.4′), after which the derived live
  set no longer contains the string and the switch can be re-driven. Every step has a named
  actor (host declares, planner advances/derives), a named entry, and a bounded lag (the
  declared maximum `expire_claims` interval, `spec:704-706`). The host is delayed by the
  retirement disposition, not stuck on the outgoing scope.

### 3.2 Registration refusal in both orderings; durable contents suffice — holds

Composed clauses: the landed sentence (`spec:1219-1224`), the handle-less admission locus
(I5.3′: identity + stamp source "declared at registration … or the registration is refused
typed", `spec:651-655`; family declared at registration together with the source,
`spec:1210-1212`), the handle-presented mapping validation (`spec:1179-1182`), and the
durable contents (I10.1′: "registrations … and the *exact* WorkDefinition contents"
`spec:1097-1101`; "latch fire-time handle/identity+stamp, and stamp-source family"
`spec:1110-1111`; boot reload `spec:1111-1116`).

- **Handle-less first, then handle-presented collision:** explicit. "A handle-presented
  registration whose namespace equals an already-registered handle-less scope-identity
  string is refused typed at registration (the I5.3′ registration surface)"
  (`spec:1221-1224`) — before any `validity_scope` binding for that namespace exists, so
  the registration-time mapping validation (`spec:1181-1182`) never admits the colliding
  binding.
- **Handle-presented first, then handle-less string equal:** stated by the uniqueness
  clause that opens the sentence — "a handle-less scope-identity string equals no M5
  namespace bound as a handle-presented `validity_scope` in durable plan state"
  (`spec:1219-1221`). A handle-less string enters durable plan state only through the
  registration that declares it (with its source and family, `spec:651-655`,
  `spec:1210-1212`); the clause forbids the resulting durable state, so the registration
  presenting the equal string is refused at that same declared-at-registration admission —
  the typed-refusal surface class of the I5.3′/I1.2′′ registration refusals it sits beside
  (`spec:137-144`, `spec:655`). No alternative conforming reading exists: the binding rule
  forbids re-keying (`spec:1170-1175`), so refusal at registration is the only performable
  discharge, in this ordering as in the other. Both directions are therefore named on the
  registration surface; neither direction needs the switch surface (which exists for the
  no-registration-ever ordering, §3.1).
- **Audit-10's "no I10.1′ change needed" verified.** Both sides of the equality are already
  durable registration contents: the handle-presented side as the registration's bound
  `validity_scope` within the exact WorkDefinition contents (`spec:1100-1101`,
  `spec:1170-1171`), the handle-less side as the registered string with its family and
  latch identity (`spec:1110-1111`). The derivation reader already reads exactly those
  contents from durable plan state (`spec:1183-1188`), and boot reload restores them
  verbatim before any new registration or advance (`spec:1113-1116`). The check therefore
  survives restart with no new durable field — refusal, not re-keying, as audit-9/10
  elected.

### 3.3 Clear path — holds (correctly outside the new switch predicate)

Composed clauses: the clear ordering (`spec:1162-1166`: on **clear**, advance the validity
generation of "**every namespace with planner-registered fetch works**" before
`clear_scope`), the derivation incl. handle-less strings (`spec:1184-1186`), the
switch/clear derivation-refusal surface (`spec:1191-1194`), and the landed sentence's
switch-only predicate (`spec:1227-1232`).

The new refusal is predicated on "advancing the **outgoing** namespace" by "the switch
orchestration entry" — an act only switch performs (`spec:1159-1162`). Clear has no single
outgoing namespace (`spec:1164-1165`); its elected advance set is *every* namespace with
registered works, derived including handle-less scope-identity strings
(`spec:1162-1164`, `spec:1184-1186`). On clear, therefore, an advance keyed by a string
that is also a live handle-less identity is not a silent cross-kind fence: it is the same
key entered once in clear's advance-everything set, by settled derivation (audit-10 §3.3:
"Clear is not the falsifier here: its derived advance set already includes handle-less
strings by settled derivation"). The parenthetical "(the I10.3′ derivation-refusal
surface)" identifies the entry *type*; it does not import the switch predicate into clear,
and importing it would contradict the clear derivation that deliberately includes the
handle-less string. The pre-existing switch/clear derivation refusal (`spec:1191-1194`,
mismatch/missing-from-set) is unaffected. Clear is covered by its own settled clauses, and
the switch-only wording of the landed sentence is precise, not a gap. No correction.

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level). Nothing
qualifies.

### Q1 — holds

No correction. (Untouched by round 11; not re-litigated.)

### Q2 — holds

No correction.

### Q3 — holds

No correction.

### Q4 — holds

No correction.

### Q5 — holds

No correction. (Cross-kind registration refusal sits on the I5.3′ declared-at-registration
surface in both orderings, §3.2; no latch composition beyond audit-10 §3.1's settled
discharge is reopened.)

### Q6 — holds

No correction.

### Q7 — holds

No correction.

### Q8 — holds

No correction. (The retire-first disposition for a refused switch, §3.1, is the settled
handle-less advance + planner-loop expiry, not a new cancellation mechanism.)

### Q9 — holds

No correction.

### Q10 — holds

No correction. (Audit-10 §4/Q10 sentence landed verbatim in I10.3′, §2; "live" derived by
the elected planner reader from durable plan + handed store, refused switch performable via
handle-less retirement, both registration orderings refused over already-durable contents,
clear correctly excluded by its settled advance-everything derivation, §3.)

## 5. Final recommendation

**STABLE FOR IMPLEMENTATION DESIGN.** Round 11 lands audit-10's sole correction verbatim in
its home clause, and its three immediate compositions discharge on clauses already in the
spec: the switch refusal's "live" is the derivation paragraph's own derived set (planner
reader, durable plan + handed `LifecycleStore`), with a stated, performable unblock
(host-declared retirement/replacement of the handle-less stream, then planner-loop expiry)
so no refused switch strands the host; registration refusal is named in both orderings on
the I5.3′ registration surface, over contents I10.1′ already makes durable (audit-10's
no-change claim verified); and clear, having no outgoing namespace, is correctly outside
the switch predicate — its settled derived advance set already includes handle-less
strings. The minimal remaining set is empty; no settled election from audits 1–10 is
reopened, and nothing in round 11's single-sentence landing propagates further.
