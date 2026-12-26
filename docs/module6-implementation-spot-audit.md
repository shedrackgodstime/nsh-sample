# Module 6 Implementation Spot Audit — delta-of-delta (`server_truth` N1–N7 repairs)

**Verdict: CONDITIONAL PASS for the M6 reference-implementation freeze
scope** — the blocking residuals N1–N2 and the scoped N3/N4/N5 repairs
genuinely landed and survived adversarial re-probing; **freeze is
withheld until conditions C1–C4 (§5) are met** (one latent sibling of
N3 on the SyncApply path, the remaining `suspended_challenges` exits,
and presentation-incarnation completion). No structural rework is
needed. **M4/M7 frozen scope: PASS, untouched** (§4).

Method: source trace of the repaired `crates/app-model/src/server_truth/mod.rs`
(1808 lines) + unit `tests.rs` (526) against
`docs/module6-implementation-delta-audit.md` (N1–N7), then 22 temporary
public-API probes (`probe_spot_scratch.rs`, S01–S15 incl. variants;
`--nocapture`, then deleted; §3). Repair claims treated as claims, not
evidence. No implementation code modified.

Runs (clean tree, post-probe-deletion): `CARGO_TARGET_DIR=…/ln-target
RUSTC_WRAPPER= cargo test -p app-model` — 172 lib + all integration
suites incl. 4 `server_truth`, all pass (lib +3 vs delta audit: the
three new shipped tests §2); `--features tokio-watch` — 174 lib, all
pass; `bash scripts/check-boundaries.sh` — exit 0 (`boundaries ok`;
pre-existing `App.tsx` banner unchanged).

---

## 1. Per-residual verification

Line refs are to current `server_truth/mod.rs` unless stated.

### N1 — ART record hitting `needs_remedy` at execute: VERIFIED

`apply_captured` Err arm (1006–1056): the `ua:` suspension branch is
now reached only under `!art_issued` (1007–1031); an ART record falls
through to quarantine (1033–1042: state `Quarantined`, incident flag
`art_enabled[fc]=false`, `ExecuteOutcome::Quarantined`). Suspension
entry points enumerated — capture-direct UA (821–826, `art_issued:false`),
async-probe UA (864–868, `art_issued:false`), `apply_captured` UA
(`!art_issued` only), and `suspend()` (1068, refuses `art_issued`) —
so no ART record can be in suspended state. Collapsed resume passes
`art_issued=false` hardcoded (1184), but `resume` is gated by
`check_signal(expect_suspended=true)` requiring `!capable` (1104–1107):
unreachable for ART, so it cannot terminalize one.

Probe S01 (public API, `ServerOrdered`+`AsyncCapture`+ART class,
counter-flip validator Ok×2 then `NeedsRemedy`): capture
`Accepted{art_issued:true}` → `suspend()==false` → execute
`Quarantined`, status `Quarantined`, next capture `art_issued:false`
(flag flipped, publicly observable). Probe S02: `resume(collapse=true)`
with a fabricated signal on the ART record → `InvalidSignal`, status
still `Accepted{art:true}`, subsequent execute `Quarantined` (never
`Suspended`, never `Terminal`). Rotation drain likewise: S11 — ART op
remedy-flipping at drain → rotate `Err("art_pending_quarantined")`,
status `Quarantined` (1307–1317; the `Suspended` alternative in the
1308 match is now dead defensive code for ART).

### N2 — Delete clears facts: VERIFIED

Delete arm (595–599) now `facts.clear()` (598) alongside
`fields.clear()`. Probe S03 (fully public: Put → Append f1 → Append f2
on a `ServerOrdered` class → facts `["f1","f2"]` → Delete →
`tombstone=true, facts=[], fields={}` → resurrecting Put → `facts=[]`,
new fields present). Matches spec I7.1 as amended in §13(c).

### N3 — Async-capture probe remedy: VERIFIED as scoped (twin defect DD1, §3)

Probe branch (850–878) strips `ua:` (851) and captures suspended
exactly like the step-(4) strong path (fence 1, challenge
`ua-{scope}-{op}-1`, returns `UserActionable{ua_code}`) — never
`Terminal{ua:…}`. Probe S04 (counter-flip: Ok at step 4, remedy at
probe): `UserActionable{need_input}`, status `Suspended`, challenge
present. The three `ua:`-strip sites are now 851 (probe), 1008
(`apply_captured`), 1152 (resume revalidation) — see DD1 for the
fourth classify consumer that was missed.

### N4 — `seed_generation_head` bypass: VERIFIED

Seed (1360–1381): blocked when `unavailable` contains `(ns, cur_head)`
or any `Quarantined` record sits under the current head's scope key
(1366–1370); a blocked advancing seed is a no-op for the head value
(touches once, 1371–1374); otherwise monotone (1376–1379) + touch
(1380). Probe S06b: after ART quarantine at gen 1, `seed(…,9)` →
gen-2 presentation still `FutureGeneration` (head still 1), watermark
advanced; after 3 varying-target rotation aborts
(`rotation_unavailable=true`), `seed(…,2)` leaves head 1
(`rotation_unavailable` persists, rotate→5 `Err("rotation_unavailable")`);
clean-server seed is monotone (seed 3 then 1: gen-3 applies, gen-2
stale-terminal) and touches.

### N5 — `intern_code` per-call leak: VERIFIED

`intern_code` (1592–1620): known codes → literals; unknown codes go
through a `OnceLock<Mutex<HashMap>>` cache (1608–1617), leaking once
per distinct code; comment (1589–1591) now accurate. Probe S07: two
bridges with the same unknown validator code (`spot_unknown_code_aaa`,
different ops) return pointer-identical `&'static str`s
(`std::ptr::eq`); a different code gets a different pointer.

### N6 — `suspended_challenges` cleanup: PARTIALLY VERIFIED (DD3)

Cleanup landed at apply (`apply_captured` Ok arm, 1003) and abandon
(1227), plus pre-existing minimal expiry (1446). Probe S08 (specified
checks): after abandon `suspension_challenge()==None`; after collapsed
resume+apply `==None`. **Rejected for the remaining exits** — residue
persists after non-collapsed resume (DD3/S08b), resume-terminal
(S08d), collapsed-resume terminal via `apply_captured` (S15), and
rotation terminalization (S14). Inert (all `check_signal` paths gate
on `Accepted`+capable/code/nonce state), publicly observable only —
same severity class as the original N6, hence condition C2, not a
blocking failure on this item alone.

### N7 — Presentation alg-id / incarnation; canonical fingerprint: PARTIAL

Alg half **verified**: `PresentationRecord` stores `alg_id` (336;
written 703 from `FINGERPRINT_ALG`) and `status()` filters
`r.alg_id == FINGERPRINT_ALG` (1499) in the presentation lookup
(1496–1505) — a stale-alg presentation would fall through to the
canonical/minimal axis, i.e. be ignored as a presentation. The stale
case is **not constructible via public API** (the sole writer always
writes the current constant; single-alg reference), so this is
source-verified only. Incarnation half **rejected**: the presentation
`incarnation` field (335, written 702) is still never read anywhere —
`cargo` emits `field incarnation is never read` at mod.rs:335 —
so neither "read somewhere" nor a reader-retained field; the basis
incarnations read at 722/752 are the dedupe/minimal records', stored
into the presentation, never read back. Fingerprint half **verified**:
`canonical_fingerprint` (1575–1580) returns `fingerprint_digest(&stored)`
— probe S09: `Some("f7ff8d8b317d8be3") == Some(fingerprint_digest(full))`
and `!= Some(full)` (full length-prefixed string), presentation axis
still answering `Presentation{definitive:true}` (1808-line file's
stale doc comment at 1572–1574 is now correct).

## 2. Shipped new tests — discriminating?

- `n1_art_needs_remedy_at_execute_quarantines_never_suspends`
  (`tests.rs:464–491`): **genuinely discriminating.** Arithmetic:
  flip validator calls 0,1 = step-4 + capture probe (Ok → capture
  asserted 482), `suspend()` consumes no validator call, execute call
  2 = `NeedsRemedy` → `Err("ua:need_input")`. Pre-fix the `ua:` branch
  preceded the ART check, so execute would return `Suspended`, status
  `Suspended`, flag unflipped — all three asserts (486–490) fail
  pre-fix. The remedy (not `Invalid`) code is essential and present,
  so the test does reach the reordered branch.
- `n2_delete_clears_facts` (`tests.rs:493–509`): **discriminating for
  the Delete arm, narrower than its name.** Facts are seeded in-domain
  (498–502) rather than via public Append; pre-fix they survive Delete
  and the `facts.is_empty()` assert (507) fails. No resurrecting-Put
  assert shipped (probe S03 supplies it publicly); delete outcome
  itself unasserted, state asserted exactly.
- `n3_async_capture_probe_remedy_captures_suspended_not_terminal`
  (`tests.rs:511–526`): **genuinely discriminating.** Call 0 Ok (step
  4), call 1 remedy (probe) → `Err("ua:need_input")`. Pre-fix the dead
  `code == "needs_remedy"` check terminalized `ua:need_input`
  definitively; asserts (524–525) fail pre-fix. Scope limited to
  Strong+Async — the Weak-probe and SyncApply twins (DD1/DD2) have no
  shipped coverage.
- **N4–N7 repairs have no shipped discriminating tests** (grep:
  `seed_generation_head` appears only in the watermark test,
  `tests.rs:449–462`, which exercises lowering only;
  `suspension_challenge` only read to mint signals, never asserted
  absent; no pointer-equality or alg assertions). Probes S06b/S07/S08/
  S09 above supply the missing evidence; condition C4 asks for them
  as shipped tests.

## 3. New / residual defects found by the probes

Probe ledger: 22 probes; 16 pass/observe-as-designed, 6 fail — each
failure is a defect below, not probe error. Failures assert the
correct behavior at the disputed site.

- **DD1 (condition C1; latent, N3 severity). SyncApply twin of N3.**
  `apply_now` (899–925) feeds `classify_apply`/`append_apply`'s
  `Err("ua:{code}")` straight to `insert_terminal(…, definitive:true)`
  (907–908) with no `ua:` strip — the fourth classify consumer,
  unlike the three strip sites (851, 1008, 1152). Probe S05
  (counter-flip, `RejectOnConflict`+`SyncApply`): receive →
  `Terminal{code:"ua:need_input", definitive:true}` (through the
  bridge: `DefinitivelyNotApplied{"ua:need_input"}`) for a still-
  remediable op. Reachability caveat identical to original N3:
  unreachable under a pure deterministic validator (step 4 catches
  it), reachable under the stateful validators the shipped tests
  themselves use. Fix: strip `ua:` in `apply_now` and capture
  suspended (Strong) / record-free UA (Weak), mirroring 804–833.
- **DD2 (condition C1; repair-introduced, minor). Weak async-probe
  remedy creates a record.** The new probe branch (851–876) ignores
  `ua_guarantee`: probe S04b (Weak class, flip at probe) →
  `UserActionable` **with** status `Suspended{guarantee:Weak}` and a
  challenge — contradicting the step-(4) Weak path (805–810,
  record-free; probe S13: same validator at step 4 → status
  `Unknown`). Fix: Weak guard in the probe branch mirroring 805.
- **DD3 (condition C2; N6 remainder, inert).** `suspended_challenges`
  not removed on: non-collapsed resume→`Resumed` (1195–1203; S08b:
  `Some("ua-…-op1-1")` after Resumed, cleared only at later execute);
  resume revalidation `Terminal` (1174–1181; S08d); collapsed-resume
  terminal via `apply_captured` Err arm (1048–1054; S15);
  rotation suspended-terminal (1333–1340; S14: challenge survives
  `Terminal{rotation}`). `grep` confirms removes exist only at 1003,
  1227, 1446.
- **DD4 (condition C3; pre-existing latent). `StillSuspended` with a
  changed remedy code strands the record.** Resume's reissue branch
  (1151–1168) mints a fresh challenge (nonce consumed correctly at
  1145 — probe S10 same-code: old signal replay `InvalidSignal`, new
  challenge resumes fine) but never updates `suspended_code`;
  `check_signal` compares against the stale code (1106). Probe S10b
  (code_a → code_b): resume with the server-issued new code →
  `InvalidSignal` permanently (abandon with old code + new nonce is
  the only exit). Fix: set `suspended_code = Some(ua_code)` at 1152ff.
- **DD5 (condition C3; pre-existing, disposition decision needed).
  Rotation drain swallows non-ART `Suspended`.** The capable-drain
  arm discards `apply_captured`'s outcome (`let _ =`, 1327): probe
  S11b (non-ART remedy flip at drain) → rotate `Ok(1)`, head
  advances, record left `Suspended` under the old generation scope —
  neither applied nor rotation-terminalized, unlike the
  already-suspended arm (1328–1340). The ART arm (1308) does treat
  `Quarantined|Suspended` as a block (verified S11). Decide:
  terminalize-as-rotation on drain-suspend, or abort rotation.
- **DD6 (condition C4; N7 remainder).** Presentation `incarnation`
  write-only (mod.rs:335 warning) — read it in `status()` (e.g.
  incarnation-bound presentation derivation) or drop the field and
  the claim.
- Trivia (no action needed): quarantine branch sets `finished_seq`
  pre-touch (1035) vs post-touch elsewhere — unobservable, since
  downgrade filters only `Applied|Terminal` (1396–1399) and
  quarantined records never reach the minimal tier.

Areas explicitly probed clean: `finished_seq` across
execute→Suspended→resume-apply (S12: suspended survives
`downgrade_before(cap+100)`; applied-after-resume survives
`downgrade_before(cap+1)`, reduces at current watermark — suspended
transitions correctly leave `finished_seq` untouched while
`Accepted`, set on finish); bridge mappings (no `ExecuteOutcome`
bridge exists; receive UA → `UserActionable` transport 1657–1660,
`suspended` status → `status_evidence == None` 1704, both intact);
rotation ART block (S11); borrow/order of the reordered
`apply_captured` branches (1007–1056) — logic compiles and traces
correctly for all four (ART×ua/invalid, non-ART×ua/invalid) cells.

## 4. Restoration & freeze check

Probes were a single scratch file
(`crates/app-model/tests/probe_spot_scratch.rs`, 22 tests), deleted
after use. Md5-verified byte-identical to pre-probe values:
`server_truth/mod.rs` `c2162ba4893d0ff123f6962e49803efe`,
unit `tests.rs` `8eb59f688a2d0fa139f91a9002b8e651`, integration
`tests/server_truth.rs` `89a97be7f5e824323057d37dccc5c03a`,
`lib.rs` `d659cd663b04f792a23f228bdf5f3902`,
`module6-invariant-specification.md`
`ceaf0bd8b41ef094a896e234bc649f6d`,
`module6-implementation-delta-audit.md`
`e173784c6c3306335a048916a328da9f`. `git status` shows no probe
residue and no implementation changes (only the pre-existing
`lib.rs` +1, contract-doc amendment, and untracked M6 additions).
Nothing committed. **Freeze check:** `git diff HEAD` over
`delivery/ lifecycle/ composition/ query/ command/ readiness/` is
empty (0 lines) — **M4/M7 untouched, confirmation stands.**

## 5. Freeze recommendation

**M6 reference implementation: CONDITIONAL PASS — do not freeze
until C1–C4 land** (all small, localized; no structural rework):

- **C1.** Handle `ua:` in `apply_now` (DD1) and add the Weak guard to
  the async-probe branch (DD2) — close the N3 mechanism at every
  classify consumer.
- **C2.** Remove `suspended_challenges` on every suspension exit:
  non-collapsed resume, resume-terminal, `apply_captured` terminal,
  rotation terminal (DD3).
- **C3.** Update `suspended_code` on `StillSuspended` reissue (DD4);
  decide and implement the rotation-drain `Suspended` disposition
  (DD5).
- **C4.** Read or drop the presentation `incarnation` field (DD6);
  ship discriminating tests for N4 (seed guards), N5 (pointer
  stability), N6 (challenge absence on all exits), N7 (digest form),
  and the DD1/DD2 twins — S03/S06b/S07/S08/S09/S05 shapes above.

Then a one-page delta-of-delta confirmation suffices. N1, N2, scoped
N3, N4, N5, the alg-id half of N7, and all previously verified §13(a)
items stand as repaired. **M4/M7 freeze stands** — untouched, and
nothing in the conditions implicates frozen code.
