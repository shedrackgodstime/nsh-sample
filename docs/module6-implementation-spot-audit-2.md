# Module 6 Implementation Spot Audit 2 — delta-of-delta confirmation (C1–C4)

**Verdict: CONDITIONAL PASS for the M6 reference-implementation freeze
scope.** Every C1–C3 behavior repair and the DD6 code repair genuinely
landed and holds under adversarial public-API re-probing; shipped tests
for DD1/DD2/N5/N7 are genuinely discriminating. The sole remainder is
test-only: the shipped N4 and N6 tests do not discriminate the guards /
exits they name (§2), so C4's "discriminating shipped tests" wording is
not yet fully met. No implementation change is needed. **M4/M7 frozen
scope: PASS, untouched** (§3).

Method: source trace of current `crates/app-model/src/server_truth/mod.rs`
(1886 lines) + unit `tests.rs` (610) against
`docs/module6-implementation-spot-audit.md` conditions C1–C4, then 13
temporary public-API probes (`probe_confirm_scratch.rs`, counter-flip
validators, incl. exits with no shipped coverage; all pass, then
deleted; §1). Runs (clean tree, post-deletion):
`CARGO_TARGET_DIR=…/ln-target RUSTC_WRAPPER= cargo test -p app-model` —
178 lib (172 previously + 6 new shipped) + all integration suites incl.
4 `server_truth`, all pass; `bash scripts/check-boundaries.sh` — exit 0
(`boundaries ok`; pre-existing `App.tsx` banner unchanged).

---

## 1. Per-condition verification

Line refs are to current `server_truth/mod.rs` unless stated.

### C1/DD1 — SyncApply `ua:` twin: VERIFIED

`apply_now` (906–968) now strips `ua:` (916): Weak → record-free
`UserActionable` (922–925); Strong → suspended capture with fence 1,
challenge `ua-{scope}-{op}-1`, `UserActionable{ua_code}` (926–947);
only non-`ua:` errors reach `insert_terminal(…, definitive:true)`
(949). Probes: Strong flip (Ok at step 4, remedy at apply classify) →
`UserActionable{need_input}`, status `Suspended{need_input, Strong}`,
challenge present, duplicate re-present → UA again (never
`Terminal{ua:…}`); Weak flip → UA with status `Unknown`, challenge
`None`. All four classify consumers now strip `ua:` (probe 851,
apply_now 916, apply_captured 1050, resume 1196).

### C1/DD2 — Weak async-probe remedy: VERIFIED

Probe branch honors `ua_guarantee`: Weak → record-free UA (856–862),
Strong → suspended capture (863–883). Probe: Weak flip at probe →
`UserActionable`, status `Unknown`, challenge `None`; Strong twin →
`Suspended` + challenge present.

### C2/DD3 — `suspended_challenges` cleanup on all exits: VERIFIED

`remove` sites now: apply_captured Ok (1045), quarantine (1082),
terminal (1098), resume-terminal (1230), non-collapsed resume (1252),
abandon (1278), rotation-drain terminal (1398), rotation-suspended
terminal (1412), minimal expiry (1519); inserts only on suspension
entry / still-suspended reissue, which correctly retain a challenge.
Probes assert `suspension_challenge() == None` after each of: abandon,
non-collapsed resume→`Resumed`, resume revalidation→`Terminal`,
collapsed resume→`Applied`, collapsed resume→`Terminal` via
`apply_captured` (reval Ok, classify flips Invalid — discriminates
the 1098 remove), execute→`Terminal` after resume, rotation
suspended→`Terminal{rotation}`. Exits not covered by shipped tests
(all but abandon) are probe-covered here.

### C3/DD4 — `StillSuspended` code update: VERIFIED

Reissue branch sets `suspended_code = Some(ua_code)` (1212–1216) and
mints a fresh challenge (1204–1211; fence unchanged, nonce differs via
commit seq); `check_signal` compares against `suspended_code` (1150).
Probe (code_a at capture → code_b at revalidation): `StillSuspended{
code_b}`, status `Suspended{code_b}`, fresh challenge ≠ old; old-code
signal + fresh nonce → `InvalidSignal`; new-code signal + fresh
challenge → `Resumed`, challenge then `None`.

### C3/DD5 — Rotation-drain `Suspended` disposition: VERIFIED

Capable non-ART drain now inspects `apply_captured`'s outcome
(1377–1399): on `Suspended`, terminalizes as `Terminal{code:"rotation",
definitive: Strong && eligible}` (1384–1395, mirroring the
already-suspended arm 1401–1412) and removes the challenge the drain
just inserted (1398); rotation proceeds and head advances (1416).
Probe: flip at drain classify (calls 0–1 Ok capture+probe, call 2
remedy) → `rotate_generation` Ok, status
`Terminal{rotation, definitive:true}`, challenge `None` — not left
`Suspended` under the old generation.

### C4/DD6 — Presentation incarnation read: VERIFIED (source-only by necessity)

`status()` derives `current_incarnation` from the dedupe record, else
the minimal tombstone (1569–1573), and the presentation lookup filters
`r.alg_id == FINGERPRINT_ALG && Some(r.incarnation) ==
current_incarnation` (1577): a stale-incarnation (or stale-alg)
presentation falls through to the canonical/minimal axis, i.e. is
ignored as a presentation. The `incarnation` field is now read (the
previous dead-field warning is gone; remaining build warnings are
pre-existing in other modules). The stale case is **not constructible
via public API**: the sole presentation writer stores the basis
record's incarnation (702, from 722/752), `downgrade_before` preserves
it into the minimal tier (1490), and `expire_minimal_before` purges
presentations and `incarnation_of` together (1516–1517), so no public
sequence pairs a surviving presentation with a newer incarnation.
This is the same accepted status as the alg-id half in the previous
audit: filter verified by source inspection; correctly defensive.

## 2. Shipped tests — discriminating?

- `dd1_syncapply_remedy_flip_captures_suspended_not_terminal`
  (`tests.rs:529–543`): **genuinely discriminating.** Call 0 Ok (step
  4), call 1 remedy (apply_now classify). Pre-fix: `Terminal{ua:
  need_input, definitive:true}` — both asserts (541–542) fail. No
  challenge assert (probe covers it).
- `dd2_weak_probe_remedy_is_record_free` (`tests.rs:546–562`):
  **genuinely discriminating** for record creation. Call 0 Ok, call 1
  remedy (probe). Pre-guard: `Suspended` record exists, `Unknown`
  assert (561) fails. No challenge-absence assert (probe covers it).
- `n4_seed_blocked_by_quarantine_and_unavailable` (`tests.rs:565–581`):
  **NOT discriminating for the guards it names.** The body never
  quarantines an op nor drives a generation unavailable (its own
  comment, 571–574, concedes the setup is omitted); it asserts only
  clean-path seed monotonicity (seed 5, then 2; gen-1 stale), which
  the pre-guard code also passes. The guards themselves hold —
  publicly probed: ART quarantine at gen 1 → `seed(…,9)` leaves head
  1 (gen-2 op → `FutureGeneration`); three varying-target rotation
  aborts → `rotation_unavailable` → `seed(…,5)` still blocked
  (`rotate(…,5)` → `Err("rotation_unavailable")`) — but a regression
  deleting the blocked check (1439–1447) would pass this test.
- `n5_intern_code_pointer_stable` (`tests.rs:584–588`):
  **discriminating, narrow.** `ptr::eq` on two calls with the same
  unknown code fails under leak-per-call. No distinct-code assert
  shipped (prior spot probe S07 covered that publicly).
- `n6_challenge_absent_after_abandon_and_apply` (`tests.rs:591–599`):
  **NOT discriminating for DD3.** It asserts absence only after
  abandon (598 — the file's sole `== None` assert) — the one exit
  already cleaned up before DD3 — and never applies an op despite its
  name. Non-collapsed resume, resume-terminal, collapsed-resume
  apply/terminal, apply_captured terminal, and rotation exits (§1,
  probe-verified) have no shipped asserts; a regression reintroducing
  residue (e.g. deleting 1252) would pass this test.
- `n7_canonical_fingerprint_is_digest_form` (`tests.rs:602–610`):
  **genuinely discriminating.** Asserts digest form and `≠` full
  bytes; pre-fix full-bytes return fails both.

## 3. Whole-spec sanity, restoration & freeze check

No new frozen-semantics misstatement found: the DD1/DD5 comments
(917–921, 1382–1383) accurately describe the implemented dispositions
(terminalize-as-rotation with Strong+eligibility definitiveness,
consistent with the pre-existing suspended arm), and
`canonical_fingerprint`'s digest-form doc (1650–1652) is correct.
Trivia only: "uas:" typo in a comment at 855. `git diff HEAD` over
`delivery/ lifecycle/ composition/ query/ command/ readiness/` is
empty (0 lines) — **M4/M7 untouched, confirmation stands.**

Probes were a single scratch file
(`crates/app-model/tests/probe_confirm_scratch.rs`, 13 tests), deleted
after use. Md5-verified byte-identical to pre-probe values:
`server_truth/mod.rs` `119c12e50c0bec88d8100c2bf53b9e92`, unit
`tests.rs` `dc7c6dd55ba9261d5012d5613aac7ce7`, integration
`tests/server_truth.rs` `89a97be7f5e824323057d37dccc5c03a` (unchanged
since the previous audit), `lib.rs` `d659cd663b04f792a23f228bdf5f3902`.
`git status` shows no probe residue and no implementation changes
(only the pre-existing `lib.rs` +1, contract-doc amendment, and
untracked M6 additions). Nothing committed.

## 4. Freeze recommendation

**M6 reference implementation: CONDITIONAL PASS — behavior is
freeze-ready; formal freeze withheld only for one test-only remainder
(C4, second half):** strengthen `n4_seed_blocked_by_quarantine_and_
unavailable` to actually quarantine + drive unavailable before seeding
(§2 probe shape), and extend `n6_…` to assert challenge absence on the
non-collapsed-resume, resume-terminal, collapsed-resume, and rotation
exits (§1 probe-verified exits). No `mod.rs` change is implicated.
C1 (DD1+DD2), C2 (DD3), C3 (DD4+DD5), and the DD6 code half of C4 are
confirmed landed. Then freeze without further audit rounds.
**M4/M7 freeze stands** — untouched, and nothing above implicates
frozen code.
