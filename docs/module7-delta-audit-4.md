# Module 7 (Client Lifecycle) — Delta Re-Audit Round 4

**Verdict: CONDITIONAL PASS — core tier only.**

**Freeze recommendation: CONDITIONAL FREEZE (core tier).** The round-3
residuals S1, S2 and S5 are genuinely fixed in source and probe clean
through the public API; S4 is now explicitly documented as a safe-side
limitation; R1/R2/R4, B1/B2, delegation no-override against real M4,
source-event dedupe, and the concurrent single-winner paths all still
hold. One new minor of the same class as the fixed S1 was found: the
S3 runtime guard in `claim_delegated` is a pre-check only — a runtime
suspended/terminated *during* `executor.claim()` is not rechecked in
the final transaction and the work is still force-committed
`InProgress` (T1). Freeze is recommended **for the core tier only**,
conditional on T1 being fixed (a few-line recheck in the final tx,
mirroring the S1 anchor/dep rechecks) or formally de-scoped/tracked,
and on the previously recorded de-scopes remaining explicit. No
implementation code was modified by this audit (temporary probe tests
were appended, run, and deleted; `lifecycle/tests.rs` restored
byte-for-byte, md5 `e0a283bd…`, 1,278 lines).

Date: 2026-12-24. Scope: source in
`crates/app-model/src/lifecycle/mod.rs` (2,707 lines; `mod.rs:N`),
`crates/app-model/src/lifecycle/tests.rs` (1,278 lines; `tests.rs:N`),
`crates/app-model/tests/lifecycle_sqlite.rs` (5 tests), against
`docs/client-lifecycle-contract.md` rev. 5 and the findings of
`docs/module7-delta-audit-3.md` (R1–R10, residuals S1–S5). Repair
reports not relied upon; shipped S1/S2/S3/S5 regression tests
(`tests.rs:1208-1278`) were read and probed independently.

## 1. Evidence runs

All in `nsh-sample/` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — all suites green (124 lifecycle lib tests, 5 SQLite) |
| `cargo test -p app-model --features tokio-watch` | PASS — 126 lib tests, 11 suites ok |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary probes (public API, appended to `tests.rs`, deleted after run) | 11 probes: 8 confirm correct behaviour, 2 demonstrate T1, 1 confirms the documented S4 limitation (§4) |

## 2. Per-finding disposition (S1–S5)

**S1 `claim_delegated` final-tx anchor/dep recheck: FIXED.**
The committing transaction now rechecks `is_periodic_anchor`
(`mod.rs:1450-1452`) and dependency eligibility via `dep_eval`
against current works with the current definition
(`mod.rs:1458-1466`), in addition to the previously present
state/wait/validity/scope rechecks (`mod.rs:1439-1449`,
`1453-1457`, `1467-1482`). Shipped `tests.rs:1208-1221`
(`s1_anchorized_during_delegated_claim_rejected_in_final_tx`)
genuine. Probes PASS:
`probe_s1_dep_eligibility_changes_during_claim` (executor.claim
flips ANY→ALL with one of two deps satisfied →
`Err(ClaimConflict)`, work not `InProgress`);
`probe_s1_anchorize_leaves_module_claim_side_effect`
(anchorize mid-claim → `Err(ClaimConflict)`, anchor set, state not
`InProgress`; the executor's own claim side effect remains stamped
— see T1 note / documented leak class in §3).
Dep-change is otherwise unreachable via satisfied-dep regression
(completed deps are terminal), so the definition-mode flip probe is
the honest public-API demonstration of the recheck executing.

**S2 `register_periodic_scoped` repair path scopes/stamp: FIXED**
(for pre-existing ordinary work). The repair branch now applies
execution scope, obligation owner, validity scope and the
transaction validity stamp together with the anchor flag and first
due (`mod.rs:2074-2088`), matching the fresh-anchor path
(`mod.rs:2106-2124`). Shipped `tests.rs:1240-1254` genuine
(repaired anchor: `exec2`/`owner2`/`scope-a`, generation 2 after
two advances). Probe PASS:
`probe_s2_repair_then_materialize_inherits_scopes_and_stamp` —
repaired anchor materializes an occurrence inheriting
exec2/owner2/scope-a stamped with the tx generation at materialize
time (gen 3 after a further advance, `mod.rs:2210-2216`), and the
occurrence is claimable. Residual misuse-path observations are
recorded as T2/T3, not S2 regressions.

**S3 runtime consumption: FIXED except final-tx recheck (T1).**
`evaluate` rejects while `Suspended`/`Terminated`
(`mod.rs:930-932`), `recover` likewise (`mod.rs:2324-2326`), and
`claim_delegated` now checks before `executor.claim()`
(`mod.rs:1426-1429`), so a suspended delegated claim does not even
stamp the owning module. Probe PASS:
`probe_s3_suspended_precheck_does_not_invoke_executor_and_recover_after_resume`
(`claim_delegated`/`evaluate`/`recover` all
`Err(InvalidTransition)` while suspended, executor never invoked,
`recover()` succeeds again after `runtime_resumed()`).
`claim_attempt` guard unchanged (`mod.rs:1026-1028`); shipped
`tests.rs:1223-1238` genuine. FAIL: suspension/termination *during*
`executor.claim()` is not rechecked in the final transaction —
**T1** (§3). Note the guards cover `Suspended|Terminated` only;
`Created` (pre-start, used throughout the shipped suites) and
`Stopping` are admitted, consistent with pre-existing
`claim_attempt` behaviour.

**S4 fresh-instance purged record: CLOSED as documented
limitation.** The `DeliveryDelegatedExecutor` public doc comment
now states the limitation explicitly: a record purged before this
(in-memory) instance claimed it is indistinguishable from
never-existed and maps to `Pending` (safe-side, parks as
uncertain), while locally-claimed-then-purged maps to `Completed`
(`mod.rs:394-398`). Code unchanged (`mod.rs:479-480`). Probe
`probe_s4_fresh_instance_purged_record`: local instance PASS
(`Completed` after purge); fresh instance over the same store
still maps to `Pending` — now exactly as documented, safe-side
(`sync_delegated(Pending)` parks `InProgress` work in
`Waiting(UncertainOutcome)`, `mod.rs:1551-1558`). No falsely
completed work.

**S5 migration `Blocked` decision/state consistency: FIXED.**
The migration `Blocked` disposition preserves a pre-existing
`UncertainOutcome` reason in state and reports
`Wait(disposition.waiting_reason)`
(`mod.rs:2509-2521`). Shipped `tests.rs:1256-1278`
(`s5_migration_blocked_decision_matches_preserved_uncertain_state`:
SafeRetry + pre-existing `UncertainOutcome` + now-missing dep →
decision `Wait(UncertainOutcome)` matching state) genuine.
Additional probe PASS:
`probe_migration_interruptedSafeRetry_blocked_decision_matches_state`
(foreign live attempt interrupted by migration, SafeRetry falls
through, dep blocked → decision and state both
`Waiting(Dependency)`, attempt recorded `Interrupted` once).
Normal-path else-branch (`mod.rs:2685-2697`) is internally
consistent — decision always equals the persisted reason
(`UncertainOutcome` iff `interrupted_any`, else `Dependency`).
The residual overwrite class (normal-path `Blocked` overwriting a
pre-existing `UncertainOutcome` wait with `Dependency`) remains
code-only/unreachable via public API: an `UncertainOutcome` wait
requires a prior claim, which required dep `Proceed`, and
satisfied deps are terminal-completed and cannot regress; the
`Proceed`+pre-existing-uncertain case is handled by the policy
block at `mod.rs:2636-2664`. Recorded under de-scopes, not a
finding.

## 3. New findings (round-4)

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| T1 | Minor | `claim_delegated` final tx does not recheck runtime state: suspend/terminate *during* `executor.claim()` still force-commits `InProgress` (same class as fixed S1; pre-check at `mod.rs:1426-1429` only). Requires an executor side effect mid-claim or a host suspension racing the claim; no obligation is lost and `sync_delegated` can still disposition it | `probe_s3_runtime_suspend_during_delegated_claim` FAIL and `probe_s3_runtime_terminate_during_delegated_claim` FAIL (`Ok(InProgress)` while Suspended/Terminated); `mod.rs:1430-1489` (no runtime check) |
| T2 | Minor (misuse path) | `register_periodic_scoped` repair branch has no work-state guard: repairing a terminal (or in-flight) ordinary work mutates its anchor flag/scopes/owner in place. Terminal case is inert (`materialize_periodic` rejects terminal anchors, `mod.rs:2152-2161`); in-flight case additionally bypasses coordinator recovery, which skips anchors (`mod.rs:2349-2351`) — `expire_claims` still dispositions the attempt | `probe_s2_observed_repair_on_terminal_and_already_anchor`: completed work repaired → `anchor=true state=ResolvedCompleted owner=owner2 exec=Some("exec2")`, materialize `InvalidTransition`; `mod.rs:2073-2088` |

Observations, not counted as defects:

- **T3 (idempotence semantics):** re-registering an
  *already-anchor* series with different scoped params/first-due
  silently returns the existing anchor unchanged
  (`mod.rs:2073-2092`; probe observed `exec=e1scope owner=o1
  next_due=1000` after a second call with different params).
  First-wins matches source-event dedupe semantics
  (`Registration.created=false`); recorded so callers do not rely
  on re-registration to re-scope a series.
- **Module-claim leak on final-tx rejection (known class):**
  when the final tx rejects (anchor/dep/validity/scope — and T1
  once fixed), the owning module's claim already stamped during
  `executor.claim()` cannot be rolled back (the
  `DelegatedExecutor` trait has no release); probe observed
  `claimed=true` after `ClaimConflict`. This is the already
  documented Delivery-adapter leak (`mod.rs:400-408`: bounded by
  lease expiry, attempt budget consumed). The S3 pre-check now
  avoids stamping entirely for the suspended-at-entry case.
- **Pre-tx runtime guard TOCTOU (code-only):** `evaluate`/
  `recover` check runtime state before their transactions
  (`mod.rs:930`, `2324`); a concurrent suspension landing between
  check and commit is not re-validated. No deterministic
  public-API probe exists (no mid-call hook); same residual class
  as T1 for the delegated path.
- Repair with `validity_scope=None` leaves any prior
  `validity_generation` value on the record (`mod.rs:2083-2085`
  stamps only when scoped); inert — all validity checks gate on
  `validity_scope.is_some()` and occurrences stamp from the tx
  (`mod.rs:2213-2216`).

No Major or Critical findings in this round.

## 4. Regression verification (round-2/3 fixes)

- **R1 `RetryDelay` preservation: holds.** Normal
  (`mod.rs:2607-2613`) and migration (`mod.rs:2418-2426`) early-holds
  unchanged. Probe `probe_r1_cross_instance_retry_delay_preserved`
  PASS: fail-attempt at t=1000 with 6 s backoff → cross-instance
  `recover()` twice `Wait(RetryDelay)`, `retry_not_before_ms=Some(7000)`
  intact, claim rejected until `promote_retry_due(7000)`.
- **R2 migration pre-existing waits/stale validity: holds**
  (see S5 disposition; shipped `tests.rs:1117-1143` plus S5 probe).
- **WaitForEvidence persistence: holds.** Probe
  `probe_wait_for_evidence_persists_after_expire_and_recover_passes`
  PASS: lease expiry → `Waiting(UncertainOutcome)`; two recover
  passes (cross-instance, after `expire_claims`) both
  `Wait(UncertainOutcome)`; `evaluate` is a no-op `Ok(false)`;
  claim rejected `NotEligible(UncertainOutcome)`. Normal-path
  policy block `mod.rs:2636-2664`, migration `2427-2449`.
- **R4 terminal guards: hold.** `expire_claims` terminal/
  intervention skip (`mod.rs:1292-1301`), `runtime_suspended`
  identical guard (`mod.rs:626-635`), ephemeral foreign recovery
  terminates orphan attempts in the same pass
  (`mod.rs:2362-2377`); shipped `tests.rs:1146-1162` green.
- **B1/B2 core guards: hold.** Terminal claim/supersede rejected
  (`mod.rs:1019-1025`, `1333-1342`), finish terminal guard
  (`mod.rs:1202-1211`), fail-closed `UnknownDefinition` on claim
  (`1035`), finish (`1227`, nothing recorded), evaluate (`963`);
  shipped `tests.rs:868-894` green.
- **Delegation no-override vs real M4: holds.** Shipped
  `tests.rs:656-712`: terminal failure binds, later completed-flip
  rejected `DelegatedOutcomeConflict`; fake-executor suite
  `tests.rs:398-428` green.
- **Source-event dedupe: holds** (`tests.rs:177-196`, SQLite
  `lifecycle_sqlite.rs:562-593`, cross-source non-collision).
- **Concurrent single-winner: holds** (lib claim
  `tests.rs:211-229`, supersede CAS `tests.rs:339-357`, SQLite
  cross-connection claim/recovery `lifecycle_sqlite.rs:596-660`).

## 5. Probe summary

PASS (8): `probe_s1_dep_eligibility_changes_during_claim`,
`probe_s1_anchorize_leaves_module_claim_side_effect` (rejection
correct; leak observed, documented class),
`probe_s2_repair_then_materialize_inherits_scopes_and_stamp`,
`probe_s2_observed_repair_on_terminal_and_already_anchor`
(observed behaviour as recorded in T2/T3),
`probe_s3_suspended_precheck_does_not_invoke_executor_and_recover_after_resume`,
`probe_wait_for_evidence_persists_after_expire_and_recover_passes`,
`probe_r1_cross_instance_retry_delay_preserved`,
`probe_migration_interruptedSafeRetry_blocked_decision_matches_state`.

FAIL-as-defect (2, one finding T1):
`probe_s3_runtime_suspend_during_delegated_claim`,
`probe_s3_runtime_terminate_during_delegated_claim`.

FAIL-as-documented-limitation (1): `probe_s4_fresh_instance_purged_record`
fresh-instance half (`Pending`, local half `Completed`) — S4-blessed
behaviour, now stated in the public doc comment.

## 6. Remaining de-scoped limitations (unchanged, not re-litigated)

M4 transfer remains a single-store simulation (no successor store,
no caller authentication; `serialization_authority` presence-checked
only, `mod.rs:1736-1739`); M9 contract `reconcile` missed-policy
absent; M10 SQLite adapter remains test-code (no production durable
adapter); Delivery adapter claim leak on mismatched/final-tx-rejected
claims (documented, `mod.rs:400-408`) and fresh-instance purged→
`Pending` tombstone absence (documented, `mod.rs:394-398`);
normal-path `Blocked` else-branch `UncertainOutcome` overwrite
(unreachable via public API, §2/S5); runtime consumption beyond the
four guarded entry points (e.g. `sync_delegated` has no runtime
guard) and the pre-tx TOCTOU note; T2/T3 registration misuse-path
semantics.

## 7. Freeze recommendation

**CONDITIONAL PASS — freeze Module 7 at core tier (§16), subject
to:** T1 fixed (recheck `Suspended|Terminated` in the
`claim_delegated` final transaction, mirroring the S1 anchor/dep
rechecks) or formally de-scoped with tracked follow-up; T2 recorded
as a known misuse-path limitation (guard the repair branch by state,
or document register-on-existing-work as registration-only). S4
stands as a documented limitation. The previously de-scoped items
(real multi-store transfer, full M8 runtime consumption beyond the
guarded entry points, M9 `reconcile`, production durable adapter
M10, documented Delivery leak/tombstone limits) must remain explicit
non-claims. With S1/S2/S5 verified fixed in source and by
public-API probe, S3/S4 closed to the extent their round-3 findings
specified, and R1/R2/R4/B1/B2 plus the §17 core scenarios holding,
rev. 5 as written contradicts no remaining probe-reachable core-tier
behaviour except the narrow adversarial mid-claim suspension of T1.
As before: **no freeze claim beyond core tier.**
