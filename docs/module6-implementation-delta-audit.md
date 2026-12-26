# Module 6 Implementation Delta Audit — `server_truth` repairs (§13a/§13c)

**Verdict: FAIL for the M6 reference-implementation freeze scope**
(freeze withheld pending the blocking residuals N1–N2 below, plus the
N3 decision). The large majority of the §13(a) repairs genuinely
landed and are sound; the failures are localized, not structural.
**M4/M7 frozen scope: PASS, untouched** (see §3).

Method: adversarial source trace of the repaired
`crates/app-model/src/server_truth/mod.rs` (1745 lines) + unit
(`server_truth/tests.rs`, 462) + integration (`tests/server_truth.rs`,
274) suites against `docs/module6-implementation-audit.md` §13 and
`docs/module6-invariant-specification.md`; 23 temporary public-API
probes (D01–D23 incl. D04b; probes file `probe_delta_scratch.rs`,
run with `--nocapture`, then deleted; §4). Repair summaries were
treated as claims, not evidence. No implementation code modified.

Runs (post-probe-deletion, clean tree): `cargo test -p app-model` —
169 lib + all integration suites incl. 4 `server_truth`, all pass;
`--features tokio-watch` — 171 lib, all pass;
`bash scripts/check-boundaries.sh` — exit 0 (`boundaries ok`;
pre-existing `App.tsx` banner unchanged).

---

## 1. Per-item verification (§13a 1–12 + minors)

Line refs are to current `server_truth/mod.rs` unless stated.

### 1. Payload fidelity — VERIFIED
Side-table now stores `(Envelope, command, payload)` (376), frozen
only at generation-admissible presentation (782–784, after the
generation check 760–777). `execute` (935–940), `resume`
(1100–1116) and rotation drain (1260–1273, 1293) revalidate against
the stored original payload; no `Debug(kind)` substitution remains
(grep-clean). Probes: D01 — validator `Invalid` iff payload starts
`"Put"`: capture `"p1"` → `Accepted`, execute → `Applied` (would
have terminalized on the Debug string); D02 — payload made invalid
between capture and execute (armed static) → execute
`Terminal{now_bad, definitive:true}`, entity absent; D03 — resume
(all remedy-clean) → `Applied`, discriminating the same way;
D22 — rotation drain of an ART op with the `"Put"`-validator →
`rotate Ok`, entity applied.

### 2. `needs_remedy` handling — VERIFIED for non-ART; REJECTED for ART (N1)
`apply_captured` `ua:` branch (976–998): capable=false, fence++,
fresh challenge (`ua-…-{fence}-{seq}`), returns `Suspended`, never
`Terminal` — for non-ART records. `resume` still-remedy branch
(1119–1135) returns `StillSuspended`, record remains suspended,
challenge replaced with a fresh seq-suffixed one; the presented
nonce is consumed at 1112 (before revalidation, after the
`envelope_of`/class lookups at 1100–1108, so lookup failure does
not burn it — unbounded-by-API class deregistration does not
exist, so that sub-case is source-verified only). Probe D05:
execute→`Suspended`, resume→`StillSuspended`, replay of the old
signal → `InvalidSignal`, challenges differ (`…-1-3` → `…-1-4`),
disarmed resume with the new challenge → `Resumed` → `Applied`.
Probe D23: a failed resume (wrong fence) does not burn the nonce —
the same challenge then resumes successfully.
**But the `ua:` branch precedes the ART check (1000), so an
ART-issued record is suspended instead of quarantined** — see N1.

### 3. Rotation — VERIFIED (main claim); seed bypass residual (N4)
Quarantined ART blocks rotation: pre-check (1234–1245) and
drain-path quarantine abort (1273–1282). Abort counter keyed
`(namespace, old head)` (1238, 1276), cumulative across varying
targets, removed only on successful advancement (1321);
`unavailable` is per `(namespace, generation)` (1227–1229, 1241,
1279) and `rotation_unavailable(ns)` reflects the *current* head
only (1336–1340). Probe D06 (public-API ART ServerOrdered class,
validator armed post-capture): execute→`Quarantined`; rotates to
2, 3 error with `unavailable=false`; rotate to 4 errors →
`unavailable=true`; rotate to 5 → `rotation_unavailable`.
No lawful exit is required: the spec declares the consequence
permanent-for-generation (spec 1810–1812: "reset only on head
advancement, which the declaration itself bars"). Residual: the
deployment act `seed_generation_head` advances the head with no
unavailable/quarantine guard, providing an exit the declaration
bars — N4/D07.

### 4. Incarnation/envelope purge — VERIFIED
Minimal expiry (1390–1400) removes presentations, `incarnation_of`,
`envelopes`, and `suspended_challenges` for the key; rebirth
therefore allocates a fresh incarnation (`incarnation_for`
409–418 over the purged map) and stores the presented envelope.
Future-generation presentations return at 772–774 before the
envelope insert (782), leaving no residue. Probes: D08 — async
rebirth naming entity `d2` applies to `d2` (not stale-envelope
`d1`); incarnation via `minimal_tombstone_info` goes 1 → 2 across
expiry+rebirth+downgrade. D09 — gen-9 presentation while head=1
(`FutureGeneration`), head catches up to 9, re-presented naming
`d2`: execute applies to `d2`, `d1` absent.

### 5. Finish-seq purge predicate — VERIFIED
`finished_seq` (329) is set on every finish transition: apply
(971), non-ART terminal (1020), quarantine (1005), resume-terminal
(1146), abandon (1211), rotation-terminal (1304), plus creation
sites (`insert_terminal` 668–669, `apply_now` 889–890, captures).
Downgrade filters on it (1350); the minimal tombstone preserves it
as `created_seq` (1372); expiry filters on the preserved value
(1387). Probe D10: captured at seq *c*, applied after 5 intervening
captures at seq *f ≫ c*; `downgrade_before(c+1)` leaves it
`Applied{reduced:false, canonical:None}`; `downgrade_before(f+1)`
reduces it; `expire_minimal_before(c+1)` does not expire it;
`expire_minimal_before(f+1)` does (`Unknown`).

### 6. ART eligibility — VERIFIED
`validate()` (195–205) rejects `art_eligible` for
RejectOnConflict, ClientSequenceOrdered, and SyncApply. Probe D11:
all three rejected at registration; ServerOrdered+AsyncCapture
accepted; AppendOnlyUnion+AsyncCapture accepted (capture probe at
838–842 decides integrity synchronously, so this is within the
closed-world claim as coded). The quarantine incident path remains
exercisable — shipped unit test (`tests.rs:163–184`) registers the
barred shape by direct in-domain insertion (172) and drives
execute→`Quarantined` (182); D06/D04b exercise it via public API.

### 7. Bridge — VERIFIED for reduced/suspended; known-code leak fixed, unknown-code leak residual (N5)
`deliver_via_server`: `ReducedApplied→Progress{0}` (1570–1578),
never `Applied`. `status_evidence`: reduced → `None` (1638),
suspended → `None` (1641) — no `StillUncertain` construction for
UA (the remaining `StillUncertain` at 1642–1644 is for `Accepted`,
which is legitimate). Probe D12 confirms all three. `intern_code`
(1540–1557) maps known server codes to literals; unknown codes
still `Box::leak` **per call** (1555) — there is no cache despite
the comment at 1537–1539 claiming one. Probe D13: two bridges with
the same unknown validator code (`"integrity"`) return different
`&'static str` pointers. Known codes: fixed. Unknown: residual N5.

### 8. Fingerprint injectivity — VERIFIED (encoding/digest/bound); alg storage REJECTED in part (N7)
Length-prefixed encoding (105–127) is injective over separator-
bearing fields. Presentations are keyed by digest (682–683) and
store incarnation (332–336, 696–699); bound counting per scoped id
intact (690–694). Probe D16: the original P22 collision pair
(`doc`/`d1|None` vs `doc|d1`/`None`) now yields distinct
fingerprints → `fingerprint_mismatch` (definitive), never duplicate
`Applied`; presentations fill exactly 8 definitive slots (the
collision presentation is slot 1), the 9th distinct presentation
is plain `definitive:false`. Residuals: no alg-id is stored on
presentation records (minimal tombstones do store it, 341), and
the stored presentation `incarnation` is write-only — never read
(compiler dead-field warning; `status` lookup at 1449 ignores it),
so R6-1 re-derivation on incarnation still cannot be discharged.

### 9. Watermark — VERIFIED
`touch()` added: register (458), both flag flips (468, 474), seed
(1333 — unconditional, so even a lowering seed touches; harmless
under ≥-freshness), weak-UA return (802). Seed head is monotone
(1329–1332: lowering ignored for the head value). Probe D17:
register/seed/2 flips each advance by exactly 1; lowering seed
still touches (+1) but a gen-1 op still applies; weak-UA receive
advances the watermark. Future-generation return touches nothing
and now mutates nothing (early return at 772).

### 10. Validator panic containment — VERIFIED
Sole call boundary `call_validator` (139–149) `catch_unwind`s and
classifies as `Invalid("validator_panic")`; every validator call
site routes through it (545, 617, 794). Probe D15: panic armed
only at execute → `Terminal{validator_panic, definitive:true}`
(contained; the panic-hook print is noise), then a fresh op
captures and executes `Applied` — server usable, mutex not
poisoned. Shipped test covers the receive-time panicking case
(`tests.rs:433–446`).

### 11. Abandon definitive gating — VERIFIED
Definitive derived Strong+eligibility (1197–1203), never hardcoded
(§13a11); ART abandon refused before nonce burn (1190–1192).
Probe D14: Weak capable abandon → `Terminal{abandoned,
definitive:false}`; Strong → `definitive:true`; ART-issued →
`abandon` returns false and the record stays `Accepted{art:true}`.

### 12. Status surface — VERIFIED
`status` Applied carries `canonical: None` for both tiers
(1476–1484 full, `reduced:false`; 1494–1498 minimal,
`reduced:true`). `canonical_fingerprint` returns the digest form
(1523–1528). `Snapshot.contract` present (279; set at 1416).
Probe D18 confirms all three behaviorally. (Stale doc comment at
1521–1522 still says "returns stored fingerprint (full record)" —
code is correct, comment is not; trivial.)

### 13. Minors — PARTIAL
- Fence increments: abandon (1207–1209), rotation suspended-
  terminal (1300–1302), rotation drain-apply/terminal via
  `apply_captured` (968, 1017), collapsed resume via
  `apply_captured` (same sites), non-collapsed resume (1165). The
  resume still-suspended path (1119–1135) does not increment —
  no capability transition occurs there (already suspended), so
  this is defensible. VERIFIED in substance.
- `suspended_challenges` cleanup: removed **only** at minimal
  expiry (1399). Not removed on abandon (1204–1214) or on
  apply/resume (963–973). Probe D20: `suspension_challenge` still
  returns `Some("ua-ns:tenant-a:1-op1-1")` after abandon, and
  `Some("ua-ns:tenant-a:1-op2-1")` after resume+apply. Inert
  (state predicates in `check_signal` reject reuse) but publicly
  observable residue; claimed cleanup absent. REJECTED — N6.
- UA replay shipped test: dead code gone — `tests.rs:198–199`
  now presents the consumed signal and asserts `InvalidSignal`.
  VERIFIED.
- Trivia: abandon touches twice (1204 + 1213); drain-abort touches
  in `apply_captured` plus at 1281. ≥-freshness unaffected.

## 2. New / residual defects

- **N1 (blocking). ART record suspended by `needs_remedy`, then
  definitively terminalized.** In `apply_captured` the `ua:` branch
  (976) precedes the ART quarantine branch (1000), bypassing the
  refusal `suspend()` itself enforces for ART (1035) and violating
  the I1.5 composition ban ("ART-issued operation must not be
  UA-suspended", spec 256–257). Probe D04: ART ServerOrdered op,
  validator armed post-capture → execute returns
  `Suspended{need_input}`, status `Suspended`. Probe D04b
  follow-on: collapsed resume with the validator now `Invalid` →
  `Terminal{late_bad, definitive:true}` — a definitive terminal
  for an id the client already completed as `CertainApplied` via
  ART: exactly the frozen certainty lie I1.5 exists to prevent.
  Reachability requires the validator's answer to change between
  capture and execute (external-state validators — the shape the
  shipped tests themselves use, and the R4-2 revalidation window);
  under a strictly pure validator the branch is unreachable for
  ART. Disposition must still be quarantine (check ART before
  `ua:`), and `suspend()`'s own ART refusal shows the invariant
  was intended. **Fix before freeze.**
- **N2 (blocking). Delete does not clear facts — contradicts the
  new spec text.** Spec I7.1 now states "Deletion clears fields
  and facts (the tombstone carries the marker and version only)"
  (spec 1220–1221), but `classify_apply`'s Delete arm clears only
  fields (594–597). Probe D19: facts `[f1,f2]` survive both the
  delete (`tombstone=true, facts=["f1","f2"]`) and a resurrecting
  Put. Catch-up/snapshot state after delete+resurrect is wrong
  per the (now unambiguous) spec. One-line fix (`next.facts.clear()`),
  but as shipped spec and code disagree. **Fix before freeze.**
- **N3 (latent). Async-capture probe `ua:` becomes a definitive
  `Terminal("ua:<code>")`.** The capture probe at 844–848 tests
  `code == "needs_remedy"`, but `classify_apply`/`append_apply`
  encode remedy as `"ua:{code}"` (547, 619), so the check is dead;
  a remedy arising between the step-(4) validation (794) and the
  probe (838) is terminalized with the internal prefix as its
  code, definitively. Probe D21 (counter-flip validator):
  receive → `Terminal{ua:need_input, definitive:true}`. Requires
  the validator to flip within one `receive` (two calls); pure
  deterministic validators cannot trigger it, stateful ones (as
  shipped in tests) can in principle. Repair: strip/handle the
  `ua:` prefix in the probe branch like the other two sites.
  Must be decided and fixed or explicitly declared unreachable
  before freeze.
- **N4. `seed_generation_head` bypasses a standing
  rotation-unavailable declaration.** Seed advances the head
  (1329–1332) with no guard against `unavailable`/quarantined
  records under the old generation. Probe D07: after D06's
  unavailable state, `seed_generation_head(ns, 2)` →
  `rotation_unavailable=false`, `rotate_generation(ns,3)=Ok`
  with the quarantined ART record stranded, undispositioned, in
  gen 1. The spec bars head advancement while the declaration
  stands (1810–1812). Seed is a trusted deployment act, but the
  guard is one condition; as shipped the permanence guarantee is
  deployment-discipline only.
- **N5. `intern_code` unknown-code leak per call; false cache
  comment** (1555 vs 1537–1539; D13). Distinct-code count is
  bounded by validator literals, but repetitions leak unboundedly.
- **N6. `suspended_challenges` not cleaned on abandon/apply**
  (D20; §1.13). Inert but observable.
- **N7. Presentation alg-id not stored; presentation incarnation
  write-only** (§1.8). Single-alg reference makes this letter-of-
  spec only, but the repair claim "incarnation+alg stored" is
  half false, and the dead field draws a compiler warning.

## 3. Spec §13(c) fixes — all four landed as text; one impl lag

- ClientSequenceOrdered tie: table now "≥ … equal-sequence ties
  broken by server arrival" (spec 779), matching code (`seq < last`
  rejects, 570). VERIFIED.
- Weak-UA (b′) scope: "(b′) binds strong-class endpoints;
  weak-class UA is record-free by declaration" (spec 1109–1111),
  matching code (799–803). VERIFIED.
- Delete clears facts + unseen-delete tombstone: both sentences
  present (spec 1220–1223). Text VERIFIED; implementation of the
  facts half REJECTED (N2). Unseen-delete half is consistent by
  source trace (Delete arm commits tombstone; RejectOnConflict
  unseen+`None` branch 556–561) and audit-1 P03; the D19 probe
  aborted at the facts assert before exercising it.
- Empty-subset catch-up exception: present (spec 704–707),
  matching `catch_up` (1429–1441: `since==0 && revision>0 →
  NeedsSnapshot`, else empty `Ok`). VERIFIED.

## 4. Probe ledger & restoration

Probes re-deriving audit-1 scenarios: P01→D17 ✓fixed;
P06→D01/D02/D03(+D22) ✓fixed, ART sub-case N1; P08/P23→D06 ✓fixed
(+D07=N4); P09/P10→D08 ✓; P11→D09 ✓; P12→D10 ✓; P14→D12 ✓;
P15→D14 ✓; P17→D15 ✓; P22→D16 ✓. Plus D04/D04b (N1), D05/D23
(item 2), D11 (ART registration), D13 (N5), D18 (status), D19
(N2), D20 (N6), D21 (N3). 18 of 24 probe tests passed outright;
the 6 failures are exactly N1–N3, N5, N6 (+D07/N4) — each failure
is a defect above, not probe error (D16's first-draft bound
arithmetic was corrected in-probe: collision presentation is
slot 1 of 8).

Probes were a single scratch file
(`crates/app-model/tests/probe_delta_scratch.rs`), deleted after
use. Md5-verified byte-identical to pre-probe values:
`server_truth/mod.rs` `b6128fd5ef5b8e5209b1baa8cc331612`,
unit `tests.rs` `e68147e150511051f6fb040c40b0093d`, integration
`tests/server_truth.rs` `89a97be7f5e824323057d37dccc5c03a`,
`lib.rs` `d659cd663b04f792a23f228bdf5f3902`,
`module6-invariant-specification.md`
`ceaf0bd8b41ef094a896e234bc649f6d`. `git status` shows no probe
residue and no implementation changes. Nothing committed.

**Freeze check.** `git diff HEAD --stat` shows only `lib.rs` (+1:
`pub mod server_truth`) and the pre-existing
`docs/client-server-truth-contract.md` amendment; `server_truth/`,
its tests, and the M6 docs are untracked additions.
`git diff HEAD` over `delivery/ lifecycle/ composition/ query/
command/ readiness/` is empty (0 lines) — **no frozen-code changes;
M4/M7 untouched, confirmation stands** exactly as in audit-1.

## 5. Freeze recommendation

**M6 reference implementation: do not freeze yet.** Items 1, 3
(main), 4, 5, 6, 9, 10, 11, 12 and the §13(c) texts genuinely
landed and survived adversarial re-probing; item 2 is correct for
non-ART records, item 7 for reduced/suspended/known codes, item 8
for encoding/digest/bound. Blocking residuals are small and
localized: **N1** (check ART before the `ua:` branch in
`apply_captured` — quarantine, never suspend, an ART record),
**N2** (`facts.clear()` on Delete to match spec I7.1), and the
**N3** decision (handle `ua:` in the async-capture probe branch).
N4–N7 are cheap hardening (seed guard vs unavailable declaration;
real intern cache or correct the comment; challenge cleanup on
abandon/apply; store alg-id or drop the claim, read or drop the
dead incarnation field). Fix N1–N3, add the discriminating tests
(D04/D04b shape, D19, D21), and spot re-audit the delta-of-delta;
no structural rework is needed. **M4/M7 freeze stands** —
untouched, and nothing in the residuals implicates frozen code.
