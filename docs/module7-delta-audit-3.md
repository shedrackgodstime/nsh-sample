# Module 7 (Client Lifecycle) — Delta Re-Audit Round 3

**Verdict: CONDITIONAL PASS — core tier only.**

**Freeze recommendation: CONDITIONAL FREEZE (core tier).** The three
major falsifications from round 2 are genuinely fixed in source and
probe clean through the public API: `recover()` now preserves
`RetryDelay` on both paths (R1), the migration branch applies the
uncertain-outcome policy to pre-existing waits and handles stale
validity (R2), and `expire_claims`/`runtime_suspended`/ephemeral
recovery no longer resurrect terminal work (R4). B1/B2 core guards,
concurrent single-winner claim/recovery/supersede, source-event
dedupe, and delegation no-override against real M4 all still hold.
Residual defects found by this round's probes are minor except where
noted: `claim_delegated`'s final transaction still does not recheck
the periodic-anchor flag (S1), the anchor-repair path still ignores
scoped registration params (S2), and delegated claims are not
rejected while the runtime is `Suspended`/`Terminated` (S3). None
falsifies a rev. 5 core invariant through a non-adversarial API path.
Freeze is recommended **for the core tier only**, conditional on
S1–S3 being fixed or formally de-scoped/tracked, and on the
previously recorded de-scopes (M4 single-store transfer simulation,
M8 runtime consumption beyond suspension, M9 `reconcile`, M10 no
production durable adapter) remaining explicit. No implementation
code was modified by this audit (temporary probe tests were used and
deleted; `lifecycle/tests.rs` restored byte-for-byte, 1,190 lines).

Date: 2026-12-24. Scope: source in
`crates/app-model/src/lifecycle/mod.rs` (2,673 lines; `mod.rs:N`),
`crates/app-model/src/lifecycle/tests.rs` (1,190 lines; `tests.rs:N`),
`crates/app-model/tests/lifecycle_sqlite.rs` (5 tests), against
`docs/client-lifecycle-contract.md` rev. 5 and the findings of
`docs/module7-delta-audit-2.md` (R1–R10 + residuals). Repair reports
not relied upon.

## 1. Evidence runs

All in `nsh-sample/` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — all suites green (120 lifecycle lib tests, 5 SQLite) |
| `cargo test -p app-model --features tokio-watch` | PASS — 122 lib tests, 11 suites ok |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary probes (public API, appended to `tests.rs`, deleted after run) | 16 probes: 11 confirm correct behaviour, 5 demonstrate defects/residuals (§4) |

## 2. Per-finding disposition (R1–R10)

**R1 `recover()` clears `RetryDelay`: FIXED.**
Normal path: `!interrupted_any && Waiting(RetryDelay)` returns
`Wait(RetryDelay)` without mutation before any dep/validity
disposition (`mod.rs:2573-2579`); only `promote_retry_due` clears it.
Migration path: identical early-hold before stale/dep handling
(`mod.rs:2384-2392`), `retry_not_before_ms` preserved. Probe
`probe_r1_normal_cross_instance` PASS: fail-attempt at t=1000 with
6 s backoff → `evaluate` `Ok(false)`, `request_scheduling`
`NotEligible(RetryDelay)` (`mod.rs:944-953`, `mod.rs:1856-1861`),
cross-instance `recover()` → `Wait(RetryDelay)` twice (idempotent),
claim at t<7000 rejected, `retry_not_before_ms=Some(7000)` intact.
Probe `probe_r1_migration` PASS (same via v1→v2 `MigrateToCurrent`).
Shipped `tests.rs:1102-1114` (`r1_recover_preserves_retry_delay`)
genuine. Aggressive case "recover on `Waiting(RetryDelay)` claimed by
another instance": unreachable as a live attempt — the foreign claim
itself is rejected with `NotEligible(RetryDelay)`
(`mod.rs:1020-1022`); recovery hold verified cross-instance.

**R2 migration branch pre-existing waits/stale: FIXED** (one reporting
residual, S5). Order in the migration branch is now: interrupt foreign
attempts (`mod.rs:2376-2382`) → pre-existing `RetryDelay` hold
(`2384-2392`) → pre-existing `UncertainOutcome` policy for
`WaitForEvidence`/`RequireIntervention` (`2393-2415`, `SafeRetry`
falls through) → stale-validity → `Waiting(UncertainOutcome)`
(`2416-2426`) → interrupted-any uncertain policy (`2430-2452`) →
dep-eval dispositions (`2453-2488`) with `Blocked` preserving a
pre-existing `UncertainOutcome` reason in state (`2477-2483`).
Probes PASS: `probe_r2_migration_blocked_preserves_uncertain`
(`WaitForEvidence` + missing dep via migration → state
`Waiting(UncertainOutcome)`, claim rejected `NotEligible(Uncertain)`;
decision also `Wait(UncertainOutcome)` via the early branch),
`probe_r2_migration_stale_validity` (stale → `Waiting(UncertainOutcome)`,
never `Eligible` limbo), `probe_migration_own_live_untouched`
(own-live skip `mod.rs:2318-2326` precedes migration: same-coordinator
v1 claim → register v2 → `recover()` leaves attempt `Claimed`, work
`InProgress` v1). Shipped `tests.rs:1117-1143` genuine.
Residual: `SafeRetry` + pre-existing `UncertainOutcome` + now-blocked
dep → state correctly `Waiting(UncertainOutcome)` but the returned
decision hardcodes `Wait(Dependency)` (`mod.rs:2486`) — **S5** (probe
`probe_r2_safe_retry_blocked_migration_decision`).

**R3 `claim_delegated` TOCTOU: FIXED for validity/scopes/waits/state;
anchor + dep recheck missing (S1).**
Final transaction rechecks terminal/`InProgress` state
(`mod.rs:1427-1437`), `RetryDelay`/`UncertainOutcome` waits
(`1438-1442`), validity generation (`1443-1448`), and all three scope
lifecycles with detached-owner exception (`1449-1458`) before
committing `InProgress`. Probes PASS:
`probe_r3_validity_advances_in_claim` (executor.claim advances
validity → `Err(ClaimConflict)`, work not `InProgress`),
`probe_r3_scope_closes_in_claim` (executor.claim begins `Drain` close
→ `Err(ClaimConflict)`). FAIL: `probe_r3_anchorized_in_claim` —
executor.claim marks the work a periodic anchor via the repair path;
final tx does not recheck `is_periodic_anchor` and force-commits
`InProgress` on an anchor (`mod.rs:1418-1464`, no anchor check).
Dep-eval is likewise not rechecked in the final tx (code-only: a
completed dependency is terminal, so dep TOCTOU is unreachable via
public API — see S1).

**R4 terminal resurrection via expire/suspend/ephemeral: FIXED.**
`expire_claims` skips terminal/`RequiresIntervention` work after
recording the attempt outcome (`mod.rs:1283-1292`);
`runtime_suspended` has the identical guard (`mod.rs:620-629`);
ephemeral foreign recovery now terminates orphaned attempts with
`Interrupted` in the same pass (`mod.rs:2332-2337`) before cancelling
the work. Probe `probe_r4_terminal_expire_and_suspend` PASS:
ephemeral claim → foreign `recover()` = `Invalidate`, attempt
`Interrupted`, subsequent `expire_claims(10_000)=0`,
`runtime_suspended()` leaves work `ResolvedCancelled`. Shipped
`tests.rs:1146-1162` genuine. Direct `expire_claims` on
`ResolvedFailed`-with-live-attempt is unreachable via public API
(terminal transition always terminates the attempt first; cancel/
supersede reject live attempts) — guard present regardless.

**R5 delegated cancel + sync resurrection: FIXED.**
`cancel_work` rejects delegated `InProgress` work
(`mod.rs:2273-2275`; defence in depth with the live-attempt trip);
`sync_delegated` binds `ResolvedCancelled`/`ResolvedSuperseded` as
terminal via the `TerminalFailed` sentinel (`mod.rs:1491-1496`) and
conflicts any later `Completed`/`Pending`/`InProgress`/`UserActionable`
report (`1500-1536`). Probe `probe_r5_delegated_cancel_and_sync_binding`
PASS: delegated claim → cancel `Err(InvalidTransition)`, stays
`InProgress`; pre-claim cancel → `ResolvedCancelled`; sync `Completed`
and sync `Pending` both `Err(DelegatedOutcomeConflict)`, state stays
`ResolvedCancelled`.

**R6 cancel anchor / transfer guards: FIXED.**
`cancel_work` rejects periodic anchors (`mod.rs:2270-2272`);
`materialize_periodic` additionally rejects any terminal anchor
(`mod.rs:2121-2130`), so a cancelled/terminal anchor cannot
materialize. `prepare_transfer` rejects terminal +
`RequiresIntervention` work (`mod.rs:1702-1711`). Prepared-abort
recovery bumps declaration generation unconditionally
(`mod.rs:1825`); `confirm_transfer` requires `forwarded_from` and
bumps (`mod.rs:1797-1802`). Probe `probe_r6_transfer_guards` PASS:
terminal (`ResolvedFailed`) prepare rejected; confirm without
forwarding pointer rejected; Prepared-abort gen +1 with transfer
cleared and transferor retained; linearize→confirm gen +1; second
confirm rejected. Shipped `tests.rs:1165-1174` genuine.

**R7 periodic anchor stamp + scoped params: PARTIALLY FIXED (S2).**
Fresh anchors are tx-stamped (`mod.rs:2091-2093`) and carry all three
scopes (`2075-2077`). Probe `probe_r7_anchor_stamp_and_repair_params`:
fresh anchor PASS (`validity_generation=2` after two advances,
exec/owner scopes honored). Repair path (`mod.rs:2050-2057`) still
only sets `is_periodic_anchor` + `next_due_ms`: probe FAIL — repaired
anchor kept `execution_scope=None, obligation_owner="local",
validity_scope=None, validity_generation=0` despite
`register_periodic_scoped(..., Some("exec2"), "owner2", Some("scope-a"))`.
Occurrences inherit anchor scopes + current validity
(`mod.rs:2179-2185`), so the error propagates to occurrences of a
repaired series.

**R8 Delivery leak docs + purged mapping: PARTIALLY FIXED (S4).**
Leak disclosed in the adapter's public doc comment: mismatched claim
returns `ClaimConflict`, the M4 claim leaks until lease expiry,
attempt budget consumed, bounded/reclaimable (`mod.rs:394-402`) —
unchanged behaviour, now documented (round-2 Q2 disposition stands).
Locally-claimed purged → `Completed` (`mod.rs:470-474`). Probe
`probe_r8_fresh_instance_purged`: local instance PASS (`Completed`);
fresh executor instance over the same store (empty claims map, e.g.
after restart) still maps absent record → `Pending` (`mod.rs:474`).
The fresh-instance limitation is only implied by the inline comment
(`mod.rs:470-472`), not stated in the public doc comment. Impact is
safe-side: `sync_delegated(Pending)` on `InProgress` work parks it in
`Waiting(UncertainOutcome)` (`mod.rs:1531-1534`) rather than falsely
completing it.

**R9 supersede preserves waits: FIXED.**
Supersession retains `waiting_reason` (hence `Waiting` state) and
`retry_not_before_ms` via the record clone (`mod.rs:1337-1346`).
Probes PASS: shipped `tests.rs:1177-1190` (`RetryDelay` survives,
claim still rejected) and `probe_r9_supersede_on_uncertain`
(waiting `UncertainOutcome` from success-without-evidence survives
supersede; `evaluate` `Ok(false)`; claim rejected
`NotEligible(UncertainOutcome)`).

**R10 finish guard + runtime consumption: PARTIALLY FIXED (S3).**
`finish_attempt` now rejects `RequiresIntervention` work before
recording (`mod.rs:1193-1202`), closing the code-only hole (still
unreachable via public API: every path to `RequiresIntervention`
terminates the attempt first — noted, not counted).
`claim_attempt` rejects while `Suspended`/`Terminated`
(`mod.rs:1017-1019`). Probe `probe_r10_runtime_consumption`:
`claim_attempt` while `Suspended`/`Terminated` → `InvalidTransition`
PASS; but `claim_delegated` while `Suspended` **succeeds** and forces
`InProgress` (no runtime check in `mod.rs:1358-1466`), and
`evaluate`/`recover` still mutate state while `Suspended`
(`evaluate→Ok(true)/Eligible`, `recover→Resume` observed) — runtime
state is consumed by exactly one of four mutating entry points.

**B1/B2 + §17 core regressions: PASS.** Terminal claim/supersede
rejected (`mod.rs:1010-1016`, `1324-1333`); finish terminal guard
incl. `RequiresIntervention` (`1193-1202`); `UnknownDefinition`
fail-closed on claim (`1026`), finish (`1218`, nothing recorded),
evaluate (`954`); shipped `tests.rs:868-894` genuine. Concurrent
claim exactly-one-winner (`tests.rs:211-229`), supersede CAS
single-winner (`tests.rs:339-357`), SQLite concurrent
claim/recovery (`lifecycle_sqlite.rs:596-660`), source-event dedupe
incl. cross-source non-collision (`tests.rs:177-196`,
`lifecycle_sqlite.rs:563-593`), and delegation no-override against
real M4 (`tests.rs:656-712`: terminal binds, later completed-flip
rejected `DelegatedOutcomeConflict`) all pass in the shipped suites.

**Carried de-scopes (unchanged, not re-litigated):** M4 transfer is
still a single-store simulation (no successor store, no caller
authentication; `serialization_authority` presence-checked only,
`mod.rs:1713-1715`); M9 contract `reconcile` missed-policy absent;
M10 SQLite adapter remains test-code; normal-path `recover()`'s
`Blocked` else-branch (`mod.rs:2653-2657`) would overwrite a
pre-existing `UncertainOutcome` with `Dependency`, but that
combination is unreachable via public API (an `UncertainOutcome` wait
requires a prior claim, which required dep `Proceed`, and completed
deps are terminal) — code-only note under S5.

## 3. New findings (round-3 residuals)

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| S1 | Minor | `claim_delegated` final tx does not recheck `is_periodic_anchor` (or dep-eval): a work anchorized during `executor.claim()` is force-committed `InProgress` | `probe_r3_anchorized_in_claim` FAIL (`anchor=true state=InProgress`); `mod.rs:1418-1464`. Requires executor side-effect mid-claim |
| S2 | Minor | `register_periodic_scoped` repair path ignores execution/obligation/validity scopes and validity stamp | `probe_r7_anchor_stamp_and_repair_params` FAIL (repaired: `None/local/None/0`); `mod.rs:2050-2057` |
| S3 | Minor | Runtime state unconsumed by `claim_delegated` (succeeds while `Suspended`), `evaluate`, and `recover` (both mutate while `Suspended`) | `probe_r10_runtime_consumption` FAIL (`claim_delegated=Ok(InProgress)`, `eval=Ok(true)`, `recover=[Resume]`); `mod.rs:1358-1466`, `923-987`, `2292-2669` |
| S4 | Minor (documented-ish) | Fresh-instance purged record → `Pending` (safe-side: `sync` parks `InProgress` work in `UncertainOutcome` wait); limitation not stated in public doc comment | `probe_r8_fresh_instance_purged` FAIL (`local=Completed fresh=Pending`); `mod.rs:473-474`, `394-402` |
| S5 | Minor (reporting) | Migration `Blocked` disposition preserves pre-existing `UncertainOutcome` in state but reports `Wait(Dependency)`; same overwrite class latent in normal-path else-branch (unreachable via API) | `probe_r2_safe_retry_blocked_migration_decision` FAIL (decision `Wait(Dependency)` vs state `UncertainOutcome`); `mod.rs:2486`, cf. `2653-2657` |

## 4. Probe summary

PASS (11): `probe_r1_normal_cross_instance`,
`probe_r1_migration`, `probe_r2_migration_blocked_preserves_uncertain`,
`probe_r2_migration_stale_validity`, `probe_migration_own_live_untouched`,
`probe_r3_validity_advances_in_claim`, `probe_r3_scope_closes_in_claim`,
`probe_r4_terminal_expire_and_suspend`,
`probe_r5_delegated_cancel_and_sync_binding`,
`probe_r6_transfer_guards`, `probe_r9_supersede_on_uncertain`.

FAIL-as-defect (5): `probe_r3_anchorized_in_claim` (S1);
`probe_r7_anchor_stamp_and_repair_params` repair half (S2);
`probe_r10_runtime_consumption` delegated/evaluate/recover halves (S3);
`probe_r8_fresh_instance_purged` fresh half (S4);
`probe_r2_safe_retry_blocked_migration_decision` decision half (S5,
state correct).

## 5. Freeze recommendation

**CONDITIONAL PASS — freeze Module 7 at core tier (§16), subject to:**
S1–S3 fixed or formally de-scoped with tracked follow-up (each is a
few-line guard: anchor+dep recheck in the final tx, scope stamp on
the repair path, runtime check in `claim_delegated`); S4/S5 recorded
as known limitations. The previously de-scoped items (real
multi-store transfer, full M8 runtime consumption, M9 `reconcile`,
production durable adapter M10, documented R8 leak) must remain
explicit non-claims. With R1/R2/R4 — the round-2 majors that
falsified the §12.4 "uncertain outcomes survive recovery" promise —
verified fixed in source and by public-API probe, and B1/B2/§17 core
scenarios holding, rev. 5 as written contradicts no remaining
probe-reachable behaviour at core tier. As before: **no freeze claim
beyond core tier.**
