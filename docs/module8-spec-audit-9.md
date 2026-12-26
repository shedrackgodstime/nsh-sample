# Module 8 Specification — Adversarial Audit 9

**Target:** `docs/module8-invariant-specification.md` (working tree, revision round 9,
spec-audit-1 … spec-audit-8 corrections folded in). **Method:** contract-level only, as in
audits 1–8: every audit-8 §4 required correction was quoted in its round-9 home clause and
checked for full-strength landing (§2); only round-9 additions and their compositions were
then falsified (§3), against
`crates/app-model/src/{lifecycle,query,readiness,composition/spine,server_truth,delivery}/mod.rs`
(line citations below are to those files unless prefixed `spec:` / `audit8:`; the spine file
is `composition/spine.rs` in the frozen tree), the frozen contracts
`docs/{client-lifecycle,composition,client-server-truth}-contract.md`, and
`docs/module8-{boundary-investigation,spec-audit-1,…,spec-audit-8}.md`. The settled core of
audits 1–8 is not re-litigated. Nothing was edited except this file; the specification was
not modified.

**Headline:** round 9 lands every audit-8 §4 correction in its home clause at full strength,
including the Q9/I9.1′ home propagation of the mixed-episode formula and the I10.1′ clock
contents replacement. **No question fails outright.** Three of the four round-9 compositions
put to this pass hold as written: the pre-entry (b) cancel window and its `BootstrapInFlight`
refusal (§3.1), mixed-episode accounting on the failure-then-re-drive-success path (§3.2),
and the durable stamp record including its snapshot-or-`R_c` disjunction (§3.3). One does
not discharge: the handle-less stream definition declares families but never states where
families are declared, and two registrations presenting the same scope-identity string
under different families collide on the single frozen `validity_scope` string, falsifying
cross-stream independence for that declaration (§3.4). **Not stable for implementation
design; one further text-only sentence (§5) closes the set without reopening any settled
election.**

## 1. Verdict table

| Q | Verdict | One-line reason |
|---|---|---|
| Q1 Placement | **holds** | No audit-8 §4 correction targeted Q1; no round-9 addition falsified. |
| Q2 Classes/ordering | **holds** | Unchanged; audit-8 required no Q2 correction. |
| Q3 Budgets | **holds** | No round-9 metering/validation change; (b)-episode consumption partitioning is a Q7/Q9 matter (§3.2). |
| Q4 Bulk sessions | **holds** | No round-9 Q4 addition. |
| Q5 Triggers/clock | **holds** | Durable stamp record landed verbatim; per-stamp virtual capture is owned by the planner-stamp creator, and snapshot-or-`R_c` are equivalent durable representations (§3.3). |
| Q6 Coalescing | **holds** | No round-9 Q6 addition. |
| Q7 Critical path | **holds** | Tombstone writer/window and mixed-episode partitioning landed verbatim; pre-entry window is bounded by named boot-order events and the in-flight refusal is the same entry point (§3.1, §3.2). |
| Q8 Cancellation | **holds** | M7-work mechanism unchanged; (b)-registration tombstone writer is elected in Q7 (§2.1, §3.1). |
| Q9 Failure/retry | **holds** | Mixed formula propagated to I9.1′ home verbatim; outcome filter still governs the history term on re-drive success (§3.2). |
| Q10 Durability | **holds-with-missing-condition** | Single-active streams, refusal-continuation, and clock-contents replacement all landed verbatim; family declaration locus and same-string/different-family collision are unstated (§3.4). |

## 2. Job 1 — Verification of audit-8 §4 corrections

"Full" = audit-8 §4 required text present verbatim or stronger, in its home clause.
Line citations are `spec:` = round-9 spec.

### 2.1 Per-correction landing (quoted from round-9 spec)

**Q5 / I5.2′′(a) — durable stamp record ((virtual *m_c*, wall, *R_c*) atomic at stamp time;
refill snapshot at stamp time; prospective-only amendments): Full.**
Landed `spec:558-568` verbatim against audit-8 §4/Q5: "**The durable stamp record for an
electing-(i) stamp comprises, recorded atomically with the stamp in the plan store: the
stamp time in the pre-restart virtual domain (*m_c* at stamp time), the wall time at stamp
time, and *R_c* computed at stamp time (for refill stamps, from a snapshot of the bucket
parameters in force at stamp time; the snapshot or the computed *R_c* is the durable field,
not the live registration parameters). Bucket parameters are thereafter amendable only
prospectively: an amendment applies to stamps created after it and never rewrites *R_c* or
*m_c* of an outstanding stamp.**" Atomic record, both time fields, stamp-time `R_c`, the
snapshot alternative, and prospective-only amendment are all present. (Composition on
capture actor and the either/or disjunction falsified/tested in §3.3 — holds there.)

**Q7(α) / I7.1′(b)(iv) — tombstone writer election: Full.**
Landed `spec:842-863` verbatim against audit-8 §4/Q7 (first block): "**Writer elected: no
actor writes a (b) tombstone between `bootstrap()` entry and the host recording — the
planner loop has not run, the boot sequence is synchronous, and deadline expiry in that
window is presentation-only per I7.3′ and writes no tombstone. A (b) tombstone is written
only by the planner cancellation entry point invoked on the boot sequence before
`bootstrap()` entry (after engagement), and is checked by the host finisher at receipt as
above. A cancellation requested while `bootstrap()` is in flight is not accepted in that
window: the entry point returns typed `BootstrapInFlight` and the request is dispositioned
by the planner loop against the recorded outcome (completion/failure already recorded ⇒
cancellation is a no-op typed `AlreadyRecorded`; it never rewrites a recording).**"
No-writer window (entry→recording), sole pre-entry writer, in-flight typed refusal, loop
disposition, and never-rewrites are all stated. The pre-existing mechanism sentences
(tombstone checked at receipt, records `Cancelled`, hung-bootstrap charge/presentation
reservation, `spec:842-848`) are retained unchanged. (Composition with boot order
falsified/tested in §3.1 — holds there.)

**Q7(β) / I7.1′(b)(ii) — re-drive ledger entry atomic with pointer reuse; partitioned
counters; mixed formula; ordinary-only unchanged: Full.**
Landed `spec:825-836` verbatim against audit-8 §4/Q7 (second block): "**Re-driving the
fetch as ordinary work under the same episode creates that work's works-per-episode ledger
entry in the same plan-store transaction that reuses the episode pointer. Episode
consumption counters are partitioned durably: a (b) count (host-reported (b) failures,
incremented in the host recording transaction) and an ordinary-work plan count. Reconciled
consumption for an episode containing a (b) attempt is *(b) count + max(ordinary plan
count, M7 history over ledger works)*; the two counts are never combined by a single max.
For ordinary-only episodes I9.1′'s `max(plan count, history)` applies unchanged, and the
partitioned (b) count is zero by construction.**" Atomic ledger entry, both partitioned
counters with the (b) increment locus, the mixed formula with the never-single-max rule,
and the ordinary-only carve-out are all present, inside (ii) immediately after the
failure-consumes-one / crash-before-recording sentences they compose with
(`spec:815-824`). (Composition on failure-then-re-drive-success falsified/tested in §3.2 —
holds there.)

**Q9 / I9.1′ — home propagation of the mixed formula: Full.**
Landed `spec:1035-1039` verbatim against audit-8 §4/Q9: "reconciled at recovery as
max(plan count, M7 attempt-history count over the episode's works) **for ordinary-only
episodes; for an episode containing an I7.1′(b) attempt, as (b) count + max(ordinary plan
count, history over the ledger works) per I7.1′(ii), the counters being durable and
disjoint (I10.1′)**". Both branches are now stated in the home clause an implementer codes
the reconciliation from, with the durable/disjoint citation; the two statements of the
formula (`spec:831-834`, `spec:1037-1039`) are identical in content.

**Q10(α) / I10.3′ — handle-less streams single-active; refusal leaves predecessor
current/works continuing/latch unconsumed: Full textually.**
Landed `spec:1204-1216` verbatim against audit-8 §4/Q10 (first block): "**Presentation
streams are single-active: presenting a new handle-less identity+stamp in a stream (same
declared stamp-source family) is the replacement declaration for that stream's predecessor,
whose validity the planner advances before the new identity fires; identities in distinct
streams are independent and no advance crosses streams. Concurrent live identities within
one stream are not supported. If the advance or its derivation fails, the typed refusal is
returned before the new identity is accepted, the predecessor remains the current
presentation with its validity unadvanced and its works continuing, and the latch is not
consumed (no durable latch write on refusal).**" Single-active rule, within-stream
presentation-as-replacement, cross-stream independence, no-concurrent-within-stream, and
all three refusal consequences are present. (Falsified on the family definition's
declaration locus and string collision: §3.4.)

**Q10(β) / I10.1′ — clock contents conformed ("wall pairs" replaced): Full.**
Landed `spec:1107-1109` against audit-8 §4/Q10 (second block): "per-stamp (virtual time,
wall time, *R_c*) records for electing-(i) planner-owned stamps (I5.2′′) and the last
pre-restart virtual-clock value (I5.2′′)". The unqualified "wall pairs for planner-owned
stamps" contents entry is gone from I10.1′; the per-stamp triple replaces it and the
last-virtual entry is unchanged, exactly as prescribed. This is also the landing locus for
the Q5 correction's I10.1′ half (audit-8 §4/Q5, final sentence).

**Summary of Job 1 (landing):** all six audit-8 §4 correction blocks (Q5 stamp record,
Q7(iv) writer, Q7(ii) mixed reconciliation, Q9 home propagation, Q10(α) streams,
Q10(β) clock contents) are present at full strength in their home clauses — verbatim in
each case. The §5 four-item set maps cleanly: item 1 (tombstone writer/window) → Q7(α)
above; item 2 (mixed-episode partitioning, propagated to I9.1′/I10.1′) → Q7(β)/Q9/Q10(β)
above (the partitioned counters are declared durable in I7.1′(ii) and cited as durable
and disjoint in I9.1′ under the standing I10.1′ "budgets/episode counters" entry,
`spec:1099`); item 3 (stamp record durable, contents conformed) → Q5/Q10(β) above;
item 4 (handle-less overlap/refusal) → Q10(α) above. The one remaining defect is a
composition inside the newly landed Q10(α) text itself (§3.4), not a missing landing.

### 2.2 Whole-spec greps — stale companions

**"Wall pairs" remnants: legitimate only.** Two hits remain, neither in durable-contents
form: `spec:578` ("re-anchored at engagement from the wall pairs of (a)" — the (b)
call-site-translation sentence naming (a)'s electing-(i) records as its input) and
`spec:623` ("classes whose wall pairs cannot be validated against the restored
planner-owned stamps" — the restore-acts validation clause). Both are generic references
to the electing-(i) stamp records whose contents (a) now defines as the (virtual, wall,
`R_c`) triple (`spec:558-568`); neither asserts that pairs are the durable contents, and
the contents list itself is conformed (`spec:1107-1109`). The election name "wall-pair
re-anchoring" (`spec:557`) likewise survives as the mechanism name audit-8 §4/Q5 left as
remainder. No contents-level remnant.

**Clean:** R-labels — zero hits for `\bR\d+-\d+\b` in the spec. "Three surfaces" /
"three exceptions" remnants — zero hits (enumeration reads four, `spec:215-220`). Dead
step numbers — none: every "step (0)" citation (`spec:679`, `699`, `968-996`, `1118`) is
covered by the alias at `spec:1130` ("**"step (0)" in I8.2′/I5.4′/I10.1′ ≡ step (0b)
here.**"); I10.2′ steps (0b)/(0a)/(1)/(2) are live throughout (`spec:1131-1153`); I4.3′
steps (1)/(2)/(3) are that clause's own live two-write protocol. Duplicated sentences —
exact-duplicate scan over the whole file (normalized sentences and lines >70/80 chars)
returns zero pairs; the mixed formula is stated twice by design (I7.1′(ii) election,
I9.1′ home) with identical content, which is the audit-8-prescribed propagation, not a
stale-companion duplicate.

**Stale / surviving:** none in the §2.2 sense. The §3.4 defect is an under-specification
inside a correctly landed round-9 sentence, not a companion clause left unamended.

## 3. Job 2 — Falsifying the round-9 additions

Only compositions created or exposed by round-9 text are attacked here; rounds 1–8
settled cores are cited only where a round-9 addition leans on them. The five tasking
probes are taken in order (§3.1–§3.5).

### 3.1 Pre-entry (b) cancel: window bounded by named boot-order events; `BootstrapInFlight` is the same entry point — holds

Round-9 additions: `spec:849-863` (quoted §2.1/Q7(α)), composed with the boot order
(`spec:1113-1120`: advance validity → `begin_scope` → **planner engagement and critical-set
registration/reload** → verbatim re-registration → `recover()` → tombstone discharge (0b)
→ clock re-anchoring (0a) → **`bootstrap()`** → planner loop), the host-recording window
(`spec:869-876`: recording on the boot sequence before the planner loop's first turn), and
frozen `bootstrap()` (synchronous, `fetch_remote: impl FnOnce` at `spine.rs:763`, called
once at `:788`).

Tasking questions: can the host invoke the cancel entry between engagement and
`bootstrap()`? Is a window named? Which entry returns `BootstrapInFlight`?

Holds on all three. (i) **Window named by its bounds.** The landed text bounds the
pre-entry window by two events the boot order names at `spec:1114-1118`: engagement
(after which the (b) registration exists as engaged plan state, freshly registered or
reloaded) and `bootstrap()` entry. The intervening named steps
(re-registration → `recover()` → (0b) → (0a)) are all host-sequenced boot-sequence steps
wrapping frozen calls; the host, which performs engagement as a boot duty, can invoke the
planner cancellation entry at any point in that interval — earliest immediately after
registration/reload, latest after (0a) — and every placement is performable because the
(b) tombstone's only writer is this entry, its only consumer is the host finisher's
receipt check, and no intervening step consumes it ((0b) discharge acts on tombstoned
*M7 works*, I8.2′; a (b) registration has no work to discharge). No competing placement
fences different works, so the contract need not pin a single step. (ii) **Actor
performable.** Engagement is a host boot-order duty, so a host-invoked planner entry on
the boot thread in that window requires no concurrent actor and contradicts no landed
sentence — audit-8 §3.1 already established this composition as the performable one; round
9 elects it normatively. (iii) **`BootstrapInFlight` entry.** The definite article
resolves within the same paragraph: "the entry point returns typed `BootstrapInFlight`"
(`spec:858-860`) is *the* planner cancellation entry point of the preceding sentence —
one entry, two temporal branches (pre-entry: writes the tombstone; entered-but-unrecorded:
typed refusal, no write). The loop disposition then composes uniquely: the host finisher
records completion/failure/`Cancelled` at receipt before the loop's first turn
(`spec:801-802`, `844-846`, `869-872`), so a loop-dispositioned in-flight request always
meets an existing recording in the same boot ⇒ `AlreadyRecorded` no-op, never a rewrite
(`spec:860-863`); a crash before recording leaves no loop to disposition it and the next
boot's `bootstrap()` re-entry governs (I7.1′(ii) crash clause, unchanged). The
entry→recording no-writer sentence (`spec:849-851`) is the window definition the
in-flight branch refuses within. No correction.

### 3.2 Mixed episode on failure-then-re-drive-success: (b) increments only on failure recording; history filter still governs — holds

Round-9 additions: `spec:825-836` (quoted §2.1/Q7(β)) and `spec:1037-1039` (quoted
§2.1/Q9), composed with the outcome filter (`spec:1047-1049`: "The count includes only
outcomes `Failed` and `Interrupted` (I9.3′(b)(c)); `Abandoned` (cancellation) and
`Succeeded` never count as consumption"), the (b) consumption sentence
(`spec:819-820`: "a recorded (b) failure consumes one episode attempt (I9.3′(b),
host-reported limb)"), and the host recording transaction (`spec:869-876`).

Tasking question: (b) count is incremented in the host recording transaction — does a
success recording consume? On failure-then-re-drive-success, is `(b) = 1` with the
succeeded re-drive correctly filtered out of the history term?

Holds. The (b) count is defined over *failures* at both mentions: "(b) count (host-reported
(b) failures, incremented in the host recording transaction)" (`spec:829-830`) and
consumption attaches to "a recorded (b) failure" (`spec:819`). A success recording is the
same single transaction (`spec:869-873`) recording a non-failure outcome, so it increments
nothing; a tombstoned recording is `Cancelled` (`spec:844-846`), which I8.3′/I9.3′(d)
exclude from consumption by the settled taxonomy. The increment and the recording commit
atomically, so there is no crash window between them. Arithmetic on the probe path:
(b) failure recorded ⇒ (b) count = 1 → re-drive work created with its ledger entry in the
pointer-reuse transaction (`spec:825-828`) → re-drive finishes `Succeeded` in M7. The
ordinary plan count records consumption only (the loop increments on observed
failure/expiry finishes, `spec:1057-1059`; success/exhaustion taxonomy I9.3′), and the
history term is taken over exactly the ledger works (`spec:1040-1044`) *filtered* by
`spec:1047-1049` — that filter sentence follows both formula branches, its subject is the
history count, and it carries no ordinary-only qualifier, so it governs the history term
inside the mixed formula: the succeeded re-drive contributes 0. Reconciled consumption =
`1 + max(0, 0) = 1` — exactly the one consumed (b) attempt. The complementary paths audit-8
§3.2 constructed also close: re-drive `Failed` with a crash before the loop's plan
increment ⇒ `1 + max(0, 1) = 2` (no resurrection); re-drive `Interrupted` at recovery ⇒
history includes `Interrupted` after the normative expiry-pass ordering
(`spec:1052-1055`) ⇒ 2. No correction.

### 3.3 Stamp record: capture actor is the planner-stamp creator by owner class; snapshot-or-`R_c` is an equivalent-representation election — holds

Round-9 additions: `spec:558-568` (quoted §2.1/Q5), composed with the owner classing
(`spec:555-557`: "(a) **Planner-owned stamps** (trigger TTLs, refill timestamps)"), the
virtual-clock continuity text (`spec:581-584`: last pre-restart virtual value durable,
"updated at each virtual-clock advance"; `spec:586-595`: `m_c`/`R_c` definitions), and
I10.1′ contents (`spec:1107-1109`).

Tasking questions: (a) is the actor capturing the per-stamp virtual value at stamp
creation stated? (b) "the snapshot or the computed `R_c` is the durable field" — one
reading elected, or two acceptable fields, and is that a problem?

Holds on both. (a) **Actor stated by ownership.** The record applies to "(a)
**Planner-owned stamps** (trigger TTLs, refill timestamps)" (`spec:555-556`), and the
value captured is the reading of the planner's virtual clock — the clock whose advances
the planner itself performs and durably updates (`spec:583-584`), and the only clock in
which planner-supplied `now_ms` stamps exist (call-site translation, `spec:574-579`).
Trigger instances are planner state (I5.3′) and refill timestamps are the planner's token
bucket (I3.3′/I5.2′′); the host declares bucket *parameters* but creates no stamps. There
is exactly one possible capturer — the planner code creating the stamp — and "recorded
atomically with the stamp … (*m_c* at stamp time)" (`spec:559-561`) fixes the capture
moment. No alternative actor reading is available to an implementer. (b) **Either/or is
representational, not semantic.** Audit-8 §4/Q5 prescribed this disjunction verbatim; the
two fields denote the same `R_c`: storing `R_c` directly stores the value; storing the
bucket-parameter snapshot stores its inputs, and `R_c` remains computable at recovery
from the snapshot plus the recorded stamp time under the landed definition ("time from
stamp to next token due under the declared bucket parameters", `spec:593-594`). Candidate
arithmetic, clamp, and prospective-only amendment (`spec:565-568`; an amendment "never
rewrites `R_c` or *m_c* of an outstanding stamp") are identical under either field. This
is a durable-representation choice inside one elected semantics — the same kind of
representation latitude the spec already grants elsewhere (e.g. slot-floor *or* byte-share,
I2.4′/I3.2′) — not two competing readings. No correction.

### 3.4 Handle-less streams: family locus unstated; same string under two families collides on the frozen validity key — holds-with-missing-condition

Round-9 additions: `spec:1204-1216` (quoted §2.1/Q10(α)), composed with the registration
locus for stamp sources (`spec:651-655`: a handle-less activation "must carry a planner
scope-identity and a stamp source declared at registration … or the registration is
refused typed"; `spec:137-144`: source admissible at registration only if atomically
sampleable), the validity binding (`spec:1170-1174`: handle-less works register with
`validity_scope` bound "to its I5.3′ declared scope-identity string"), and frozen M7
keying (`advance_validity_generation(scope: &str)` advances the generation *for that
string*, `lifecycle/mod.rs:924-932`; claim/finish compare the record's generation against
`tx.validity_generation(record.validity_scope)`, `:1088-1092`).

Tasking questions: who declares stamp-source families? Can two registrations carry the
same scope-identity string under different families without colliding?

The sequential core holds: distinct strings in distinct streams advance independently, and
within a stream presentation-as-replacement fences exactly the predecessor. Two sentences'
worth of the definition itself do not discharge:

- **Declaration locus unstated.** "Same declared stamp-source family" (`spec:1206`)
  introduces *family* as a grouping over declared stamp sources, but no clause states
  where a family is declared or what groups two source declarations into one family.
  Sources are declared at registration (`spec:652`); family is never named there, in
  I1.2′′'s admissibility rule, or in the I10.1′ contents list. An implementer must guess
  whether family is a registration field supplied by the host, derived from source
  identity (each distinct source its own family), or intrinsic to the sampling surface —
  and the guesses partition presentations differently (two surfaces over one underlying
  source: one stream or two?), fencing different works. Audit-8's prescribed phrase
  assumed "declared" inherited the registration locus from the source declaration; the
  landed text never says so for family.
- **Same-string collision falsifies independence.** The binding rule fixes
  `validity_scope` = the scope-identity *string* (`spec:1171-1174`). Two registrations
  presenting string `"local-1"` under families F1 and F2 are admissible as written — the
  only registration refusals stated are missing identity/source (`spec:655`) and
  non-sampleable source (`spec:143-144`); no uniqueness or family-consistency validation
  of the string is stated (the planner-validated identity mapping at `spec:1179-1182` is
  stated for the handle-presented `validity_scope == M5 namespace` mapping). In frozen M7
  both registrations' works then share one validity generation keyed by `"local-1"`:
  presenting a new identity in F1 and advancing `"local-1"` before it fires makes F2's
  stamped works `StaleValidity` — an advance crossing streams, contradicting
  "`spec:1209-1210`: no advance crosses streams" for this declaration. The latch
  composition is equally undefined (identity+stamp pairs whose stamps come from
  incomparable families, `spec:653-655`). Either the spec must refuse the contradictory
  declaration at registration, or the binding must key validity by (string, family) — the
  latter contradicts the elected string binding, so refusal is the minimal cure.

Missing condition, §4/Q10. (Not a failure: the distinct-string sequential case works
exactly as landed; only the family definition's locus and the same-string declaration are
unstated.)

### 3.5 New frozen-semantics misstatements in round-9 text: none

1. **Planner entry points are not claimed as frozen surfaces.** The "planner cancellation
   entry point" (`spec:854-855`), its typed `BootstrapInFlight`/`AlreadyRecorded` returns
   (`spec:859-863`), and the (pre-existing) activation-presentation entry are M8's own
   future API surface, stated as contract obligations on the planner/host boot sequence.
   Round-9 text nowhere asserts frozen code provides them; the frozen-compatibility
   enumeration (`spec:204-222`, four surfaces needed *from frozen modules*) is untouched
   and still accurate — planner-internal entry points are the module being specified, not
   consumption of frozen code. No misstatement.
2. **Everything newly asserted about frozen code verified accurate.** Boot-sequence
   synchrony and sole in-`bootstrap()` control (`spine.rs:758-846`, `FnOnce` at `:763`);
   `works()`/`attempts()` store-port reads (`lifecycle/mod.rs:602-604`); validity advance
   on any string (`:924-932`) and string-keyed generation comparison (`:1088-1092`) — the
   facts §3.4's collision rests on are the frozen code's, correctly used. The stamp record,
   partitioned counters, ledger entries, and streams are planner plan-store concepts,
   claimed against no frozen surface. No correction.

## 4. Per-question verdicts and exact corrections required

Anything not **holds** lists exact replacement/additional text (contract level).

### Q1 — holds

No correction.

### Q2 — holds

No correction.

### Q3 — holds

No correction. (Mixed-episode consumption partitioning is discharged in Q7/Q9, §3.2; Q3
slot metering/validation itself requires nothing.)

### Q4 — holds

No correction.

### Q5 — holds

No correction. (Stamp-record actor and snapshot-or-`R_c` disjunction hold as written,
§3.3; "wall pairs" remnants are legitimate mechanism references, §2.2.)

### Q6 — holds

No correction.

### Q7 — holds

No correction. (Writer election and mixed-episode partitioning landed verbatim and hold
in composition, §3.1–§3.2.)

### Q8 — holds

No correction. ((b)-registration tombstone writer/window elected in Q7; Q8's M7-work
mechanism is complete.)

### Q9 — holds

No correction. (Mixed formula propagated to home verbatim; outcome filter governs the
history term in both branches, §3.2.)

### Q10 — holds-with-missing-condition

> **I10.3′ handle-less stream paragraph (amended, family declaration locus + string
> uniqueness)** … **The stamp-source family is declared at registration together with the
> stamp source (I5.3′) and is durable registration contents (I10.1′); a scope-identity
> string belongs to exactly one family (stream): a registration presenting a
> scope-identity string already registered under a different family is refused typed,
> because the handle-less `validity_scope` is that string in frozen M7 and an advance
> keyed by it cannot be stream-independent.** Remainder (single-active streams,
> presentation-as-replacement, refusal-continuation, latch unconsumed) unchanged.

## 5. Final recommendation

**Not stable for implementation design. One further text-only revision; minimal remaining
set (1 item, no settled election reopened — it names the declaration locus and uniqueness
rule for a round-9 term, and redesigns nothing):**

1. **Handle-less family declared at registration; scope-identity string stream-unique.**
   Family is declared with the stamp source at registration (durable registration
   contents); a second registration of the same string under a different family is refused
   typed, since frozen M7 keys validity by the string alone. (§3.4)

**What holds and must not be reopened in round 10:** everything audit-8 §5 listed as
settled, plus the four round-9 landings themselves — the (b) tombstone writer election
with its entry→recording no-writer window, pre-entry-only writing, same-entry
`BootstrapInFlight` refusal, and loop-dispositioned `AlreadyRecorded` never-rewrite rule
(§3.1); the mixed-episode partitioning with atomic re-drive ledger entry, `(b) count +
max(ordinary plan count, history over ledger works)`, never-single-max, ordinary-only
`max()` unchanged, and the outcome filter governing the history term on re-drive success
(§3.2); the durable (virtual time, wall time, `R_c`) stamp record atomic at stamp time
with stamp-time bucket snapshot-or-`R_c` and prospective-only amendments, I10.1′ clock
contents conformed and "wall pairs" surviving only as mechanism references (§2.2, §3.3);
and single-active presentation streams with presentation-as-replacement within a stream,
independence of distinct strings across streams, refusal-before-acceptance leaving the
predecessor current with works continuing and latch unconsumed (§3.4 core). Round 9
landed every audit-8 sentence in its home clause with zero stale companions surviving in
grep; the remaining item is one under-specified definition inside a round-9 sentence, not
a propagation sweep and not a redesign.
