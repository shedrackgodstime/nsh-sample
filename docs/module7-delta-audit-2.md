# Module 7 (Client Lifecycle) — Delta Re-Audit Round 2

**Verdict: FAIL — do not freeze.**

**Freeze recommendation: NO FREEZE.** Most round-1 delta findings
(N2 on `evaluate`, N4, N5, the core of N1/N3/N6/N7/N8/N9, B1/B2) are
genuinely fixed in source and probe clean through the public API.
But three repair paths still falsify core rev. 5 invariants:
`recover()` clears `RetryDelay` waits (the `evaluate` fix was not
carried into recovery), the migration branch of `recover()` still
blind-resumes *pre-existing* `UncertainOutcome`/`RetryDelay` waits
and stale-validity work, and `expire_claims()`/`runtime_suspended()`
unconditionally overwrite work state — resurrecting terminal
(`ResolvedCancelled`) work to `Waiting`. A periodic recovery pass
(§12.4) or a version upgrade with outstanding persisted work (§17)
therefore still reaches the "blind-retry an uncertain side effect"
outcome the previous audit failed. No implementation code was
modified by this audit (temporary probe tests were used and deleted;
`lifecycle/tests.rs` restored byte-for-byte, 1,097 lines).

Date: 2026-12-24. Scope: source in
`crates/app-model/src/lifecycle/mod.rs` (2,524 lines; `mod.rs:N`),
`crates/app-model/src/lifecycle/tests.rs` (46 tests; `tests.rs:N`),
`crates/app-model/tests/lifecycle_sqlite.rs` (5 tests), against
`docs/client-lifecycle-contract.md` rev. 5 and the findings of
`docs/module7-delta-audit.md` (N1–N9). Repair reports not relied upon.

## 1. Evidence runs

All in `nsh-sample/` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — all suites green (46 lifecycle lib tests, 5 SQLite) |
| `cargo test -p app-model --features tokio-watch` | PASS — 117 lib tests, 10 suites ok |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary probes (public API, appended to `tests.rs`, deleted after run) | 25 probes: 8 confirm correct behaviour, 17 demonstrate defects (§4) |

## 2. Per-finding disposition (N1–N9 + residuals)

**N1 / B3b WaitForEvidence persistence: PARTIALLY FIXED.**
Normal path is correct: a pre-existing `Waiting(UncertainOutcome)`
with no live attempt re-applies policy on every pass —
`WaitForEvidence` holds indefinitely, `RequireIntervention`
escalates, `SafeRetry` proceeds (`mod.rs:2453-2481`). Verified for
repeated `recover()` (shipped `tests.rs:1031-1052`, genuine) and
after lease expiry via `expire_claims` (probe P7 PASS: two passes
both `Wait(UncertainOutcome)`; `evaluate`/`request_scheduling`
also hold). Residual: the migration branch only applies the policy
when it interrupts a foreign attempt in the same pass
(`mod.rs:2283-2316`); pre-existing waits are ignored → **R2**.

**N2 `evaluate` clearing waits: FIXED on its named paths.**
`evaluate` returns `Ok(false)` without mutation for
`Waiting(RetryDelay|UncertainOutcome)` before any dependency
recompute (`mod.rs:934-943`); `request_scheduling` inherits the
hold and additionally rejects both reasons (`mod.rs:1792-1796`).
Probes P7/P20 PASS (incl. after `restamp_validity`); shipped
`tests.rs:1016-1028` genuine. Residual doors: `recover()` (R1),
migration branch (R2), `supersede` (R9).

**N3 migration branch dispositions: PARTIALLY FIXED.**
Fixed: own-live skip now sits above the migration branch
(`mod.rs:2235-2243`, probe P6 PASS — same-coordinator v1 claim →
register v2 → `recover()` leaves attempt `Claimed`, work
`InProgress`); same-pass foreign-interrupt uncertain policy
(`mod.rs:2294-2316`); `DepEval` FailWork/Intervene/Blocked map
identically to the normal path (`mod.rs:2317-2346`).
Residual (probes P3/P3b/P4/P5 FAIL): with no same-pass interrupt,
pre-existing `UncertainOutcome` → `Resume`/`Eligible`,
pre-existing `RetryDelay` → `Eligible`, `Blocked` overwrites
`UncertainOutcome` with `Dependency` (lost wait; a later
`evaluate` then goes `Eligible` when the dep completes), and
stale validity → `Eligible` limbo (claim then rejects). **R2 (major).**

**N4 supersede/cancel `RequiresIntervention`: FIXED.**
`supersede` rejects it (`mod.rs:1300-1309`); `cancel_work` rejects
it (`mod.rs:2181-2183`). Probe P12 PASS for both. (Separate
`cancel_work` defects on delegated/anchor work: **R5/R6**.)

**N5 detached claimable: FIXED (core case).**
Claim guard substitutes `owner_scope = None` when `detached`
(`mod.rs:1014-1021`); shipped `tests.rs:1055-1064` genuine
(owner = closed scope, validity `None` → claim succeeds).
Caveat (code-only): if validity scope is the same closed scope,
the validity-lifecycle check still blocks — defensible under
§6.1 Detach (validity unchanged), noted not counted.

**N6 `claim_delegated` guards: PARTIALLY FIXED.**
Fixed: terminal/InProgress state (`mod.rs:1338-1361`), periodic
anchor (`mod.rs:1350-1352`), `RetryDelay`/`UncertainOutcome`
waiting reasons (`mod.rs:1356-1361`), dep-eval, validity
generation, and all three scope lifecycles with detached-owner
exception (`mod.rs:1374-1387`) — probes P11 PASS, shipped
double-claim `tests.rs:1067-1076` genuine. Final transaction
rechecks state incl. terminal/InProgress (`mod.rs:1398-1408`).
Residual (probe P10 FAIL): final tx rechecks *only* state — a
validity generation advancing (or scope closing / wait arising)
during `executor.claim()` (`mod.rs:1388`, before the tx) is not
rechecked; coordinator forced stale work to `InProgress`. **R3.**

**N7 ephemeral own-live + finish terminal guard: PARTIALLY FIXED.**
Own-live skip precedes the ephemeral branch (`mod.rs:2235-2252`,
probe P13 PASS); `finish_attempt` rejects `Resolved*` work before
recording (`mod.rs:1180-1188`, P13 PASS — foreign-cancelled
ephemeral work stays `ResolvedCancelled`, no resurrection via
finish). Residual: foreign ephemeral recovery leaves the attempt
live (`outcome=None`, `mod.rs:2245-2252` never terminates it),
and `expire_claims`/`runtime_suspended` then resurrect the
terminal work (**R4**). `finish_attempt` guard still excludes
`RequiresIntervention` (`mod.rs:1180-1188`) — judged unreachable
via public API today (no construction yields live attempt +
RequiresIntervention; `OutcomeAlreadyRecorded` fires first), code-only minor.

**N8 stale-validity limbo / close guards: PARTIALLY FIXED.**
Normal path: stale validity on `Proceed` → `Waiting` +
`Wait(UncertainOutcome)`, never `Eligible` (`mod.rs:2482-2496`,
probe P14 PASS). `complete_close` requires `Closing`
(`mod.rs:1610-1612`, P14 PASS). `begin_drain` from `Closed`
rejected (`mod.rs:1921-1923`, P14 PASS). Residual: stale check
absent in migration branch (**R2**).

**N9 Delivery leak docs + purged mapping: PARTIALLY FIXED.**
Documentation fixed as required: mismatch leak, consumed attempt
budget, lease-bounded reclaim explicitly stated
(`mod.rs:394-402`). Behaviour confirmed unchanged by probe Q2
(`claim=Some(op-1#1)`, `attempt_count=1` after `ClaimConflict`) —
now a disclosed limitation, not a silent defect. Purged mapping:
locally-claimed + purged → `Completed` (`mod.rs:470-474`, probe
P18 first half PASS). Residual: purged record seen by a fresh
executor instance (restart, empty claims map) still maps to
`Pending` (P18 second half FAIL) — minor, same tombstone gap.

**B1/B2 regression: PASS (core).** Terminal claim/supersede
rejected (`mod.rs:1000-1006`, `mod.rs:1300-1309`); `finish_attempt`
terminal guard (above); `UnknownDefinition` fail-closed on claim
(`mod.rs:1013`), finish (`mod.rs:1121`-equivalent `mod.rs:1204`,
nothing recorded), evaluate (`mod.rs:944`); shipped probes
`tests.rs:868-894` genuine. `evaluate` on terminal work returns
`Ok(false)` before the definition check (`mod.rs:920-929`) — safe
no-op, acceptable.

**M4 transfer: PARTIALLY FIXED (unchanged disposition).**
Declaration generation bumps at prepare (`mod.rs:1659-1660`),
accept (`mod.rs:1687`), linearize (`mod.rs:1715`), Accepted-recovery
(`mod.rs:1765`); `accept_transfer` matches successor
(`mod.rs:1679`); `forwarded_from` set at linearize/recovery
(`mod.rs:1712`, `mod.rs:1762`) and cleared by `confirm_transfer`
(`mod.rs:1727-1744`) — probe P15 (generation/forwarding half) PASS.
Residuals: still a single-store simulation (all stages mutate the
transferor record; no successor store, no caller authentication —
anyone may call accept-as-successor/linearize/confirm;
`serialization_authority` presence-checked only, `mod.rs:1650-1653`);
no state guard on prepare (**R6**); Prepared-abort recovery does
not bump declaration generation (probe Q1 FAIL, `mod.rs:1760-1769`);
`confirm_transfer` bumps nothing and checks nothing (code-only).

**M8 runtime: PARTIALLY FIXED.** `runtime_suspended` interrupts
own-instance live attempts, records `Interrupted` once, fences via
ownership bump, parks work in `UncertainOutcome`
(`mod.rs:603-630`; shipped `tests.rs:1079-1097` genuine). Residuals:
unconditional overwrite resurrects terminal work (**R4**); other
transitions are bare setters (`mod.rs:599-642`) and no
claim/evaluate/recover path consults runtime state (e.g. claims
succeed while `Suspended`/`Terminated`) — code-inspected minor.

**M9 periodic: PARTIALLY FIXED.** `register_periodic_scoped`
stores all three scopes (`mod.rs:2011-2013`, `mod.rs:1967-2034`);
occurrences inherit dependencies (`mod.rs:2097`), scopes
(`mod.rs:2102-2104`) and current validity generation
(`mod.rs:2105-2108`) — probe P17 occurrence half PASS;
`materialize_periodic` uses exact-version `current_definition`
(`mod.rs:2054`) — probe P17b PASS (mismatch → `UnknownDefinition`).
Residuals: anchor `validity_generation` hardcoded `0` instead of
tx stamp (`mod.rs:2014`, P17 FAIL — anchor permanently stale,
occurrences unaffected); scoped params silently ignored on the
existing-anchor repair path (`mod.rs:1985-1997`, code-only);
contract `reconcile` missed policy still absent (`mod.rs:115-124`).

## 3. New findings (round-2 residuals)

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| R1 | **Major** | `recover()` clears `RetryDelay`: `Proceed` → `Eligible` with no retry check (normal + migration). Periodic recovery ≤ backoff blind-promotes; retained `retry_not_before_ms` is not consulted by claim when reason is gone | P1/P5 FAIL: `Resume`/`Eligible`, claim succeeds at t<6000. `mod.rs:2497-2501`, `mod.rs:2318-2323` |
| R2 | **Major** | Migration branch ignores pre-existing waits + stale validity when no same-pass interrupt: `UncertainOutcome`→`Resume`, `RetryDelay`→`Eligible`, `Blocked` overwrites `UncertainOutcome`→`Dependency` (wait lost), stale→`Eligible` limbo | P3/P3b/P4/P5 FAIL. `mod.rs:2283-2346` |
| R3 | Moderate | `claim_delegated` final tx rechecks only state, not validity/scope/waiting/deps changed during `executor.claim()` | P10 FAIL (validity advanced inside claim → forced `InProgress`). `mod.rs:1388-1415` |
| R4 | **Major** | `expire_claims` (`mod.rs:1268-1275`) and `runtime_suspended` (`mod.rs:619-624`) unconditionally set `Waiting(UncertainOutcome)` on any work with a live attempt, resurrecting `Resolved*` work. Reachable: foreign recover cancels ephemeral work leaving attempt live (`mod.rs:2245-2252`) | P16/P16b FAIL: `ResolvedCancelled` → `Waiting` |
| R5 | Moderate | `cancel_work` cancels delegated `InProgress` work (no lifecycle attempt exists to trip `mod.rs:2193`); subsequent `sync_delegated(Completed)` then resurrects it, because sync's terminal map excludes `Cancelled` (`mod.rs:1441-1445`) | P9/Q3 FAIL |
| R6 | Minor | `cancel_work` cancels a periodic anchor and `materialize_periodic` still materializes from it (checks flag only, `mod.rs:2051`); `prepare_transfer` accepts terminal work (`mod.rs:1647` only checks `transfer.is_some()`); Prepared-abort recovery no generation bump; `confirm_transfer` unauthenticated/no bump | P-cancel/P15/Q1 FAIL; `mod.rs:2173-2204`, `mod.rs:2051-2054`, `mod.rs:1640-1666`, `mod.rs:1760-1769`, `mod.rs:1727-1744` |
| R7 | Minor | `register_periodic_scoped` anchor validity generation hardcoded `0` (not tx-stamped, unlike `register_work`/`materialize`) | P17 FAIL (anchor 0 vs scope 2; occurrence correct 2). `mod.rs:2014` |
| R8 | Minor (documented) | Delivery mismatch leak persists (now explicitly documented, `mod.rs:397-402`); purged record under a fresh executor still → `Pending` | Q2 (leak reproduced, documented), P18b FAIL. `mod.rs:459`, `mod.rs:470-474` |
| R9 | Minor | `supersede` silently discards `RetryDelay`/`UncertainOutcome` waits (→ `Registered`, reason `None`); success-without-evidence work becomes immediately claimable after supersede. If fresh-declaration semantics are intended, contract should say so | Q4 FAIL. `mod.rs:1313-1317` |
| R10 | Minor (code-only) | `finish_attempt` terminal guard excludes `RequiresIntervention` (unreachable today); runtime state unconsumed by claim/evaluate/recover; `confirm_transfer` checks nothing | `mod.rs:1180-1188`, `mod.rs:599-642` |

## 4. Probe summary

PASS (8): P6 migrated own-live skip; P7 expire→WaitForEvidence
persistence (+ scheduling hold); P11 claim_delegated owner/validity
scope guards; P12 supersede/cancel on `RequiresIntervention`;
P13 ephemeral own-live skip + finish terminal guard; P14 stale
normal recover + `complete_close`/`begin_drain` guards; P17b
materialize version fail-closed; P20 scheduler duplicate callbacks
(idempotent Accepted, conflicting duplicate rejected, stale id
rejected) + evaluate-after-restamp preserves `UncertainOutcome`.

FAIL-as-defect (17): P1 recover-RetryDelay (R1); P3/P3b/P4/P5
migration pre-existing waits/stale (R2); P9+Q3 delegated cancel +
sync resurrection (R5); P10 claim_delegated TOCTOU (R3);
P15-terminal/P-cancel/Q1 transfer+anchor guards (R6);
P16/P16b expire/suspend resurrection (R4); P17 anchor validity
stamp (R7); P18-cleanup purged cross-instance (R8); Q2 delivery
leak (R8, documented); Q4 supersede bypass (R9).

## 5. Freeze recommendation

**FAIL — do not freeze Module 7.** The named round-1 repairs are
mostly real (N2/N4/N5 fixed; N1/N3/N6/N7/N8/N9 narrowed to residual
paths), and B1/B2 hold. But R1+R2 mean the central §12.4 promise —
uncertain outcomes and declared waits survive recovery — is still
falsifiable through `recover()` itself and through the §17 upgrade
scenario, and R4 resurrects terminal work through the new
suspension/lease paths. Minimum remediation before re-audit:

1. `recover()` (both branches): preserve `Waiting(RetryDelay)`
   (clear only via `promote_retry_due`) and re-apply uncertain
   policy to *pre-existing* waits regardless of same-pass
   interruption; Blocked dispositions must not overwrite an
   `UncertainOutcome` wait (R1/R2 — ideally one shared disposition
   helper for normal + migration, incl. the stale-validity check).
2. Terminal-state guards in `expire_claims` and
   `runtime_suspended`; ephemeral recovery must terminate (or
   fence) the orphaned attempt it cancels under (R4).
3. `claim_delegated`: recheck validity generation, scope
   lifecycles, waiting reasons, anchor, and deps inside the final
   transaction (R3); `cancel_work`: exclude delegated
   `InProgress` and periodic anchors, and treat `ResolvedCancelled`
   (and `Superseded`) as binding terminal in `sync_delegated` (R5/R6).
4. Stamp anchor validity generation from the tx (R7); add state
   guards to `prepare_transfer`, bump generation on Prepared-abort
   (R6); decide/document `supersede` wait semantics (R9).

With 1–3 fixed, expected disposition would be **CONDITIONAL PASS
for core tier (§16)** with M4 (transfer simulation), M8 (runtime
consumption beyond suspension), M9-`reconcile`, M10 (no production
durable adapter — SQLite adapter remains test-code), and R8
(documented delivery limitations) recorded as de-scoped limitations
requiring contract amendment or follow-up tiers. As rev. 5 stands
with R1/R2/R4 open: **FAIL**.
