# Module 7 (Client Lifecycle) — Delta Re-Audit of Implementation Repairs

**Verdict: FAIL — do not freeze.**

**Freeze recommendation: NO FREEZE.** The repairs genuinely fix B2, the
core of B1 (terminal claim/supersede), B3(a) on the normal recovery
path, and large parts of M1–M3/M6/M7/M9. They do **not** hold on the
paths the repairs themselves modified: `evaluate()` (and therefore
`request_scheduling()`) clears both `RetryDelay` and
`ExternalOutcome` waits, a second `recover()` pass blind-resumes a
`WaitForEvidence` obligation, and the version-migration branch of
`recover()` ignores the uncertain-outcome policy, the own-live-attempt
skip, and the dependency-failure policy. Those are demonstrable
through the public API today and violate rev. 5 §§7.5/12.4
(never blind-retry an uncertain side effect). `supersede()` still
resurrects `RequiresIntervention` work; Detach now unblocks closure
but blocks subsequent claims when the obligation owner is the closing
scope; `claim_delegated` still lacks obligation/validity-scope,
waiting-reason, and double-claim guards. This is the same class of
failure that failed the previous audit, narrowed but not eliminated.
No implementation code was modified by this audit (temporary probe
tests were used and deleted).

Date: 2026-12-24. Scope: repairs verified against actual source in
`crates/app-model/src/lifecycle/mod.rs` (2,259 lines; `mod.rs:N`),
`crates/app-model/src/lifecycle/tests.rs` (41 lifecycle unit tests;
`tests.rs:N`), and `crates/app-model/tests/lifecycle_sqlite.rs`
(5 tests; `lifecycle_sqlite.rs:N`), against rev. 5
(`docs/client-lifecycle-contract.md`). Repair reports/dispositions
were not relied upon as proof.

## 1. Evidence runs

All commands in `nsh-sample/` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — all suites green (41 lifecycle lib tests, 5 SQLite) |
| `cargo test -p app-model --features tokio-watch` | PASS — 112 lib tests, 10 suites ok |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary delta probes Q1–Q15 + delivery QD1–QD2 (public API, files deleted after run) | 18 probes executed; 5 confirm correct repaired behaviour, 13 demonstrate residual defects (§4) |

Passing suites prove tested invariants; the untested repaired paths
in §3 are broken as probed.

## 2. Per-finding disposition (B1–B3, M1–M10)

### Blocking

**B1 — Terminal/intervention resurrection: PARTIALLY FIXED.**
Fixed core: `claim_attempt` rejects every state outside
Registered/Waiting/Eligible/InProgress (`mod.rs:927-933`), so
`Resolved*` and `RequiresIntervention` cannot be re-claimed
(probe Q10 PASS); shipped probe `tests.rs:868-875` is genuine for
`ResolvedCompleted` claim+supersede. `claim_delegated` rejects
`Resolved*`+`RequiresIntervention` (`mod.rs:1254-1263`).
`supersede` rejects `Resolved*` (`mod.rs:1217-1225`, shipped probe
covered).
Residual (probe Q4 FAIL): `supersede` does **not** reject
`RequiresIntervention` — it resurrects such work to `Registered`
with a new payload (`mod.rs:1229-1234`). The previous audit's
remediation explicitly required the intervention guard on all three
APIs; `cancel_work` likewise converts `RequiresIntervention` to
`ResolvedCancelled` (`mod.rs:2017-2034`, code-inspected, not probed).
**NEW N4 (major).**

**B2 — Fabricated supervision on missing definition: FIXED.**
`definition_of` filters on exact version (`mod.rs:610-615`);
`current_definition` fail-closes with `UnknownDefinition`
(`mod.rs:620-622`). `finish_attempt` resolves the definition at
`mod.rs:1121` *before* recording the attempt outcome
(`mod.rs:1127-1129`) — nothing is recorded or resolved under
fabricated supervision. Shipped missing-definition probe is genuine
(`tests.rs:878-894`, asserts outcome still `None`); probe Q10 PASS
adds the mismatched-version case for finish+claim. This finding is
fixed.

**B3 — `recover()` instance discrimination + uncertain outcomes:
PARTIALLY FIXED (residual is blocking-class).** Fixed: attempts carry
`claim_instance` (`mod.rs:318`, stamped `mod.rs:994` from a unique
per-coordinator id `mod.rs:561-576`); the normal path skips works
with an own live attempt (`mod.rs:2165-2171`, shipped probe
`tests.rs:897-907` genuine) and only orphan-interrupts foreign
attempts (`mod.rs:2173-2183`), then applies the declared
`UncertainOutcomePolicy` (`mod.rs:2189-2207`): `RequireIntervention`
(probed, `tests.rs:956-971` genuine), `WaitForEvidence` (first
pass only), `SafeRetry` (fall-through to deps, `tests.rs:303-321`
genuine). No evidence/status-query input exists (`recover()` takes
none, `mod.rs:2042`) — dispositions are declaration-only.
Residuals, all probed FAIL:
- **WaitForEvidence evaporates on the next pass (Q2).** Pass 1
  correctly waits; pass 2 finds no live attempt, `interrupted_any`
  is false, deps proceed → `Eligible`/`Resume`
  (`mod.rs:2231-2236`). A periodic recovery pass (§12.4 trigger)
  therefore blind-resumes exactly what the policy said to hold.
  **NEW N1 (major, B3b residual).**
- **Migration branch ignores all three protections (Q3, Q3b, Q8).**
  The `MigrateToCurrent` disposition (`mod.rs:2109-2132`)
  orphan-interrupts but never applies `uncertain_outcome`
  (RequireIntervention → `Resume`/`Eligible`), never skips own live
  attempts (same-coordinator v1-claim → register v2 → `recover()`
  yields `Eligible` with the attempt still `Claimed`), and maps
  dep-eval `FailWork`/`Intervene` to plain `Wait(Dependency)`
  instead of the normal path's ResolveFailed/Intervene
  (`mod.rs:2215-2230`). **NEW N3 (major).**
- Ephemeral branch runs before the own-live skip
  (`mod.rs:2071-2078`): same-coordinator `recover()` cancels
  ephemeral work under its own live attempt (Q9). **NEW N7.**

### Majors

**M1 — `evaluate` InProgress/validity/version: PARTIALLY FIXED.**
Fixed as asked: InProgress is a no-op returning `Ok(false)`
(`mod.rs:867-870`, probe Q10; `request_scheduling` then rejects
without mutating, `mod.rs:1639-1650` — the old scheduler-corruption
path is closed); validity rechecked (`mod.rs:872-877`), definition
currency via `current_definition` on evaluate/claim/finish
(`mod.rs:871`, `mod.rs:940`, `mod.rs:1121`; probes Q15 PASS on
Registered, Q10 PASS on claim/finish-mismatch). Note `evaluate` on
terminal/InProgress work returns `Ok(false)` *before* currency/
validity checks — safe (no mutation), but it is a no-op, not an
error; Q10 documents this.
New defect on the same function: `evaluate` recomputes deps and on
`Proceed` unconditionally sets `Eligible`/clears the waiting reason
(`mod.rs:879-883`) with no preservation of `RetryDelay` or
`ExternalOutcome`. Probes Q1a/Q1b FAIL: after a failed attempt
(`RetryDelay`, `retry_not_before` in the future) and after
success-without-evidence (`ExternalOutcome` per §7.5), plain
`evaluate()` — and hence `request_scheduling()` (`mod.rs:1640`) —
flips the work to `Eligible` and a claim then succeeds with no
promotion and no evidence. The claim-path gates the repair added
(`mod.rs:934-939`) are thereby bypassed by the ordinary
host-visible evaluate step. **NEW N2 (major; defeats M2's gate and
B3's WaitForEvidence through a second door).** `recover()` has the
same clearing behaviour (this is N1).

**M2 — Cancellation completeness: PARTIALLY FIXED.** Fixed:
Cancel policy now covers `Claimed` as well as `Running` attempts
(`mod.rs:1460`, shipped probe `tests.rs:924-942` genuine for this
half); work-level `cancel_work` exists for non-in-flight work
(`mod.rs:2009-2037`, rejects live attempts `mod.rs:2026-2028`);
`RetryDelay` is timestamped at finish (`mod.rs:1142-1146`, via
`finish_attempt_at`), claim-gated (`mod.rs:934-936`), and promoted
by `promote_retry_due` (`mod.rs:1977-2004`). Residuals: the gate is
defeated by `evaluate` (N2/Q1a); `finish_attempt` (non-`_at`)
passes `now_ms=0` (`mod.rs:1082`), so its retry timestamp is
epoch-relative — hosts using the plain API get a gate that
`promote_retry_due(real_now)` considers already elapsed;
`cancel_work` also cancels `RequiresIntervention` work (see B1).
Policy text is otherwise complete.

**M3 — Closure gating fields: PARTIALLY FIXED.** Fixed per field:
claim guard checks execution, obligation-owner **and** validity
scope lifecycles (`mod.rs:941-947`); `complete_close` blocks on
owner-or-execution attached non-resolved work (`mod.rs:1496-1506`),
which includes `RequiresIntervention` and pending-transfer works of
the transferor scope (shipped probe `tests.rs:945-953` genuine for
the Prepared-transfer half); Detach now clears execution link for
owner-attached works too and marks `detached` (`mod.rs:1471-1482`),
unblocking close; reopen of a `Closed` scope advances the validity
generation (`mod.rs:1424-1429`); `scope_state` getter exists
(`mod.rs:1414-1418`).
Residuals: (a) **Detach-then-claim regression (Q5 FAIL):** the
repaired claim guard consults the obligation-owner scope, Detach
leaves `obligation_owner` pointing at the closing scope and nothing
in the claim path consults `detached`, so detached work whose owner
is the closed scope can never be claimed again (`ScopeClosing`)
until reopen — contradicting §6.1 "work continues under its
obligation owner" and the repair's own `complete_close` exemption.
Introduced by the interaction of the two repair halves. **NEW N5
(major).** (b) Test named `…open_reopens_with_new_generation`
(`tests.rs:945`) never reopens or asserts any generation — that
half is unprobed by the suite (code-inspected only).
(c) `complete_close` does not require `Closing` first: Active →
Closed succeeds (Q13 FAIL, minor). (d) Detached-but-transfer-pending
works are exempt from close-blocking via `detached` (code-only).

**M4 — Transfer protocol: PARTIALLY FIXED (still a single-store
simulation).** Fixed pieces: `prepare_transfer` requires a named
`serialization_authority` in the definition (`mod.rs:1533-1536`);
declaration generation now bumps at prepare/accept/linearize and
on Accepted-recovery (`mod.rs:1543`, `mod.rs:1570`, `mod.rs:1597`,
`mod.rs:1624`), so the CAS token is no longer invariant;
`accept_transfer` takes and matches a successor identity
(`mod.rs:1553-1564`); direct `linearize_transfer` is now tested
(`tests.rs:1005-1013`, genuine). Still absent vs §6.1: successor
durably records in its **own** store, forwarding pointer +
post-linearization confirmation/release, any enforcement that the
named authority is the single serialization point. All stages
mutate the one transferor record (`mod.rs:1518-1632`); the main
`recover()` pass still does not resolve in-flight transfers
(manual `recover_transfer` per work). Prepare-recovery does not
bump the declaration generation on abort. As the previous audit
held: either implement the protocol or de-scope Transfer by
contract amendment; the simulation must not be frozen *as* the
protocol.

**M5 — Delegation gaps: PARTIALLY FIXED.** Fixed: `claim_delegated`
now checks state (B1), definition currency, dependency eligibility,
and validity generation before invoking the module
(`mod.rs:1254-1286`); `sync_delegated` terminal binding retained.
Residuals: (a) scope check covers only `execution_scope`
(`mod.rs:1278-1286`) — obligation-owner (and validity-scope)
`Closing` does not block dispatch (Q6 FAIL). (b) No
waiting-reason gate (RetryDelay/ExternalOutcome), no periodic-anchor
check, and no already-`InProgress` guard: a second
`claim_delegated` re-invokes the module (Q6b FAIL, module claim
count = 2). (c) All checks are outside the final transaction and
the final tx rechecks nothing before forcing `InProgress`
(`mod.rs:1287-1301`) — a TOCTOU window (code-inspected). (d)
Recovery authority is still one `recovery_by_module: bool`
(`mod.rs:184-186`), not per-transition (§4 no-override rule); with
`false`, coordinator `recover()` still rewrites a module-reported
`InProgress` obligation to `Eligible` with no module consultation
(Q12 FAIL). (e) Delivery adapter, probed: claim-mismatch still
leaks the M4 claim on the wrong operation — `claim=Some(op-1#1)`,
`attempt_count=1` after `Err(ClaimConflict)` (QD1;
`mod.rs:445-452` returns without release). The doc comment
(`mod.rs:390-393`) discloses the earliest-record ordering
limitation but does **not** state the leak or its attempt-budget
cost, as the previous audit required. (f) Purged M4 record still
maps to `Pending` (`mod.rs:461`; QD2 FAIL), so a
completed-then-purged operation syncs as
`Waiting(ExternalOutcome)` (`mod.rs:1361-1369`) instead of
completed. No tombstone/evidence distinguishes purged-completed
from never-existed.

**M6 — Definition-version migration: PARTIALLY FIXED.** Fixed: the
decision is correctly named `Supersede` (`mod.rs:359`, emitted
`mod.rs:2139`, shipped assert `tests.rs:579` genuine);
`MigrateToCurrent` now copies every definition-derived stored
field — version, dependencies, durability, delegated module
(`mod.rs:2088-2092`; shipped probe `tests.rs:985-1002` genuine for
dependencies, though its durability/delegated fixtures are
identical v1/v2 so only deps discriminate) — and dispositions
orphan attempts in the same pass (`mod.rs:2109-2114`).
Residuals: that same-pass disposition ignores uncertain-outcome
and dependency-failure policies and the own-live skip (N3/Q3/Q8);
`SupersedeSelf`/unknown-definition branches leave orphan attempts
live (finish is fail-closed by version mismatch today, but the
attempt is never dispositioned); `VersionMismatchPolicy` still has
3 of 5 contract policies (no continue-compatible/transform,
`mod.rs:138-142`); `RecoveryDecision` still lacks `Retry`, and
`ResolveCompleted` (`mod.rs:361`) is never emitted.

**M7 — Dependency model: PARTIALLY FIXED.** Fixed and genuinely
tested: `Threshold(0)` clamped (`mod.rs:822-827`, `tests.rs:974-982`
genuine); shortfall-inevitable detection engages failure policies
on mixed satisfied+failed+pending instead of waiting forever
(`mod.rs:835-843`; ALL-mixed regression `tests.rs:842-863`
genuine); `DependencyOutcome` now has all seven values and
`dependency_status` maps missing→`Unsatisfied`,
intervention→`Invalidated` (`mod.rs:772-784` — note: shipped tests
assert Failed/Satisfied/Pending only; Unsatisfied/Invalidated
mappings are code-inspected, not probe-covered);
`DependencyFailure` now has all six policies (`mod.rs:89-102`),
with Fallback/Ignore treated as proceed-degraded. Still absent vs
§§9.1–9.4: non-work dependency categories, conditional-path
selection/`Not Applicable` production (variant exists
`mod.rs:163`, never emitted), cycle detection at registration
(`register_definition` is a plain insert, `mod.rs:606-608`), and
data modes are stub-level (`DataMode` enum `mod.rs:67-74`; only
Latest restamp `mod.rs:1001-1003` and a Continuous revision
compare `mod.rs:1122-1126` have behaviour). Core-tier ALL/ANY/
Threshold is sound; rev. 5 text beyond that remains unimplemented
(de-scope or advanced-tier follow-up, as before).

**M8 — Runtime subject: NOMINALLY PRESENT, FUNCTIONALLY ABSENT.**
`RuntimeState` enum and transition setters exist
(`mod.rs:553-604`) but no internal code reads the state (grep:
only the setters and the accessor), suspension does not interrupt
in-flight attempts (§5), and no claim/recover path consults it.
This does not change the previous disposition.

**M9 — Periodic series: PARTIALLY FIXED.** Fixed: registration is
single-transaction with the anchor flag set in the inserted record
(or repaired in the same tx for a pre-existing ordinary work)
(`mod.rs:1818-1867`); occurrences inherit the anchor's dependencies
(`mod.rs:1934`; probe Q11 PASS — shipped tests do not cover it) and
execution/owner/validity scopes (`mod.rs:1939-1941`); anchors are
now skipped by `recover()` (`mod.rs:2067-2069`). Residuals: the
validity restamp (`mod.rs:1942-1945`) is unreachable through the
public API because `register_periodic` hardcodes
`validity_scope: None`, `execution_scope: None`,
`obligation_owner: "local"` (`mod.rs:1846-1849`) — scoped periodic
work remains impossible; `materialize_periodic` reads the current
definition by id ignoring version (`mod.rs:1888-1891`); the
contract's `reconcile` missed-occurrence policy is still absent
(`mod.rs:115-124`).

**M10 — Shipped durable adapter: NOT FIXED (unchanged limitation).**
`crates/app-model/src/lifecycle/` still contains only the port
trait and unit tests; the only durable adapter remains test code
(`lifecycle_sqlite.rs:41-516`). Guarantees remain conditional on
host adapters honouring the documented tx semantics.

### New findings introduced or exposed by the repairs

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| N1 | Major (B3b residual) | `WaitForEvidence` holds for exactly one `recover()` pass; the next pass/resume blind-retries the uncertain outcome | Q2 FAIL; `mod.rs:2198-2204` vs `mod.rs:2231-2236` |
| N2 | Major | `evaluate()` clears `RetryDelay`/`ExternalOutcome` waits (time-blind, evidence-blind); `request_scheduling()` inherits the bypass | Q1a/Q1b FAIL; `mod.rs:879-883`, `mod.rs:1640` |
| N3 | Major | Migration branch of `recover()` ignores uncertain-outcome policy, own-live skip, and dep FailWork/Intervene mapping | Q3/Q3b/Q8 FAIL; `mod.rs:2109-2132` |
| N4 | Major (B1 residual) | `supersede()` (and `cancel_work`) resurrect/cancel `RequiresIntervention` work | Q4 FAIL; `mod.rs:1217-1225`, `mod.rs:2017-2034` |
| N5 | Major (M3 regression) | Detached work with obligation-owner = closed scope can never be claimed (`detached` ignored by claim guard) | Q5 FAIL; `mod.rs:941-947` vs `mod.rs:1471-1482` |
| N6 | Major (M5 residual) | `claim_delegated` misses obligation/validity-scope lifecycle, waiting-reason, anchor, and double-claim guards; final tx rechecks nothing | Q6/Q6b FAIL; `mod.rs:1245-1302` |
| N7 | Moderate | Ephemeral `recover()` cancels work under own live attempt; `finish_attempt` has no work-state guard and resurrects it to Completed | Q9 FAIL; `mod.rs:2071-2078`, `mod.rs:1100-1161` |
| N8 | Minor | `recover()` resumes stale-validity work to `Eligible` (claim then rejects — limbo, no unsafe commit); `complete_close` from Active; `begin_drain` from Closed (`mod.rs:1772-1777`, code-only) | Q7/Q13 FAIL |
| N9 | Moderate | Delivery claim-mismatch leak persists and is not explicitly documented; purged record still maps to `Pending` | QD1/QD2 FAIL; `mod.rs:390-393`, `mod.rs:445-468` |

Positive repair-side changes also verified: fenced attempt drives
(item 11 below), scheduler duplicate-callback handling now
idempotent/typed (`mod.rs:1687-1692`, `mod.rs:1720-1725`),
`mark_scheduling_unknown` reachable (`mod.rs:1736-1761`),
registration validity stamp moved inside the tx
(`mod.rs:669-674`), `restamp_validity` API (`mod.rs:1383-1412`),
drain-fallback `Drain` no longer reports false progress
(`mod.rs:1793-1794`).

## 3. Item-by-item verification (task list 1–12)

1. **B1 guards:** claim — fixed (Q10); claim_delegated terminal —
   fixed (`mod.rs:1254-1263`); supersede terminal — fixed,
   supersede intervention — **not fixed (N4)**. `finish_attempt`
   also has no work-state guard (N7).
2. **B2 fail-closed finish:** fixed, incl. mismatched version
   (Q10/Q15, shipped `tests.rs:878-894`).
3. **B3 recover discrimination/dispositions:** own-live skip and
   orphan-only interruption fixed on the normal path; SafeRetry
   and RequireIntervention correct; **WaitForEvidence not durable
   (N1), migration branch fully bypasses the policy machinery
   (N3)**, ephemeral branch bypasses own-live (N7). No
   evidence-input API was added.
4. **M1 evaluate:** InProgress no-op fixed; validity +
   version currency on evaluate (non-InProgress)/claim/finish
   fixed. **But evaluate now clears waiting reasons (N2)** —
   the hot path is currency-correct and wait-incorrect.
5. **M2 Cancel/retry:** Claimed covered; `cancel_work` present;
   RetryDelay gate + `promote_retry_due` present and tested —
   **gate bypassable via evaluate (N2)**; plain `finish_attempt`
   timestamps from epoch 0.
6. **M3 closure gating:** execution/obligation/validity fields
   checked at claim; `complete_close` blocks on all attached
   non-resolved incl. pending transfer; Detach unblocks close —
   **but blocks later claims (N5)**; reopen advances generation
   (code `mod.rs:1424-1429`, suite half unprobed);
   `scope_state` present.
7. **Threshold/mixed/status:** Threshold(0) clamp, ALL-mixed
   shortfall, and Unsatisfied/Invalidated mapping verified in
   source (`mod.rs:793-847`, `mod.rs:762-789`) with genuine
   shipped probes for clamp/mixed; status mappings for
   Unsatisfied/Invalidated have no shipped probe (code-only).
8. **Migration:** copies all definition-derived stored fields;
   orphan disposition in same pass; `Supersede` decision correctly
   named. Disposition policy mapping incomplete (N3/Q8);
   SupersedeSelf/unknown branches do not disposition attempts.
9. **Periodic:** single-transaction register verified
   (`mod.rs:1818-1867`); occurrence dep inheritance verified by
   probe Q11; validity restamp code present but unreachable via
   anchor API (hardcoded `None`).
10. **Delegation:** eligibility/validity/execution-scope/state
    checks added to `claim_delegated`; obligation/validity-scope
    lifecycle, waiting-reason, double-claim, and final-tx recheck
    missing (N6). Delivery mismatch leak: behaviour unchanged,
    documentation does **not** explicitly disclose the leak/budget
    cost (N9). Purged-record mapping unchanged (`Pending`, N9).
11. **Fenced drives:** `mark_running`/`request_cancellation`/
    `acknowledge_cancellation` now require executor +
    ownership generation, checked against attempt **and** work
    (`mod.rs:1011-1045`); probe Q14 PASS (wrong executor/gen
    rejected on all three drives). Coordinator-internal Cancel
    (`mod.rs:1460-1463`) bypasses the fence by design.
12. **New defects:** N1–N9 above; the material ones (N1, N2, N3,
    N5) are direct interactions of the repaired code paths, not
    pre-existing untouched areas.

## 4. Probe genuineness

Shipped repair probes (10 new tests, `tests.rs:865-1013`):

- Genuine: `b1…` (for ResolvedCompleted), `b2…` (missing-def;
  mismatched-version branch unprobed — added by Q10),
  `b3…own_live`, `m1…` (each half separately),
  `m2…` (Claimed-cancel + claim-gate half; the suite never calls
  `evaluate` between finish and claim, which is exactly where the
  gate fails — Q1a), `uncertain_outcome_intervention…`
  (first-pass only — Q2), `threshold_zero…`,
  `migration_copies…` (dependencies half only),
  `direct_linearize…`.
- Weak/non-discriminating: `m3_prepared_transfer_blocks_close_
  and_open_reopens_with_new_generation` never reopens/asserts a
  generation (name overclaims); pre-existing
  `scope_detach_…` (`tests.rs:449-460`) finishes an existing
  attempt but never claims a new one after detach (Q5 gap);
  `scope_drain_…` (`tests.rs:431-446`) still conflates
  execution/obligation fixtures and never exercises the validity
  field; `concurrent_recovery_…` (`lifecycle_sqlite.rs:620-658`)
  remains serialized-passes evidence, unchanged; transfer
  "linearizes_once" (`lifecycle_sqlite.rs:661-685`) still asserts
  once-ness only via fencing outcome.

Temporary audit probes (deleted after run; each asserted
contract-correct behaviour): PASS — Q10 core B1/B2 guards, Q11
periodic dep inheritance, Q14 fenced drives, Q15 evaluate currency.
FAIL (defect demonstrated) — Q1a/Q1b evaluate bypass, Q2
WaitForEvidence second pass, Q3/Q3b/Q8 migration dispositions, Q4
supersede-intervention, Q5 detach-claim, Q6/Q6b claim_delegated,
Q7 stale-validity recover, Q9 ephemeral resurrect, Q12 delegated
recover override, Q13 complete_close-from-Active, QD1 delivery
leak (`claim=Some(op-1#1)`, `attempt_count=1`), QD2 purged→Pending.

## 5. Freeze recommendation

**Do not freeze Module 7.** B2 is fixed and B1's terminal core is
fixed, but B3's central promise — uncertain outcomes are never
blind-retried — is still falsifiable through `evaluate()`,
`request_scheduling()`, a repeated `recover()`, and the migration
branch of `recover()`. Minimum remediation before re-audit:

1. `evaluate()` must preserve `Waiting(RetryDelay)` and
   `Waiting(ExternalOutcome)` (return false, keep reason) —
   clearing requires `promote_retry_due` / an explicit
   evidence-resolution API. Same preservation in `recover()`:
   only the pass that orphans an attempt applies the uncertain
   policy; later passes must keep `Wait(ExternalOutcome)`
   (N1/N2).
2. Route the migration branch through the same disposition logic
   as the normal path (own-live skip, uncertain policy, dep
   FailWork/Intervene) — one shared helper, no parallel
   disposition code (N3).
3. Add `RequiresIntervention` to the `supersede` guard (and decide
   `cancel_work` explicitly) (N4); make the claim guard consult
   `detached` or clear the owner link on Detach so detached work
   can be claimed (N5).
4. Complete `claim_delegated` guards (owner/validity lifecycle,
   waiting reasons, anchor, double-claim) and recheck state in
   the final transaction (N6); add a work-state guard to
   `finish_attempt` and own-live handling to the ephemeral
   recovery branch (N7).
5. Delivery adapter: release the mismatched M4 claim (or document
   the leak and budget cost explicitly) and stop mapping
   purged/absent records to `Pending` without a tombstone
   distinction (N9).

With 1–4 fixed, this audit would expect a **CONDITIONAL PASS for
core tier (§16)** with M4 (transfer simulation), M7 (§§9.1–9.4
text), M8 (runtime semantics), and M10 (no production durable
adapter) recorded as de-scoped limitations requiring contract
amendment or follow-up tiers. As rev. 5 stands: **FAIL**.
