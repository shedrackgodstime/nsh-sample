# Module 7 (Client Lifecycle) — Independent Implementation Audit

**Verdict: FAIL — do not freeze.**

**Freeze recommendation: NO FREEZE.** The implementation is a substantial,
mostly-faithful core-tier coordinator (31 unit probes + 5 SQLite probes pass),
but three defects are demonstrable through the public API today and break
normative contract rev. 5 guarantees: terminal/intervention work can be
re-claimed and re-executed (B1), attempt completion can resolve work under
fabricated permissive supervision when no definition is registered (B2), and
`recover()` on a live coordinator interrupts healthy in-flight attempts and
then blind-resumes them without external-outcome reconciliation (B3). Freeze
therefore fails the §19 rule. After B1–B3 (and the majors in §3) are fixed and
re-audited, a *core-tier subset* freeze (§16) is plausible; rev. 5 as written
additionally requires the missing runtime/data-dependency/transfer machinery
noted as majors/limitations below. No implementation code was modified by this
audit (temporary probe tests were used for verification and deleted).

Date: 2026-12-24. Auditor scope: `docs/client-lifecycle-contract.md` (rev. 5,
normative) verified against actual source only. Boundary context:
`docs/client-server-truth-contract.md`, `docs/composition-contract.md`, and
M1–M6 code only where lifecycle interacts (M4 delivery delegation, M5 scope).
`docs/module7-implementation-dispositions.md` and any repair report were **not**
relied upon as proof.

Files audited:

- `crates/app-model/src/lifecycle/mod.rs` (1,761 lines; line refs below as `mod.rs:N`)
- `crates/app-model/src/lifecycle/tests.rs` (31 tests; `tests.rs:N`)
- `crates/app-model/tests/lifecycle_sqlite.rs` (5 tests; `lifecycle_sqlite.rs:N`)
- `crates/app-model/src/delivery/mod.rs` (M4 interaction), `crates/app-model/src/lib.rs`

## 1. Evidence runs

All commands run in `/storage/emulated/0/Projects/nsh/nsh-sample` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — all suites green, incl. lifecycle lib tests (31/31) and `lifecycle_sqlite` (5/5) |
| `cargo test -p app-model --features tokio-watch` | PASS — 10 suites ok (102 lib tests) |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (one pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated to M7) |
| Temporary audit probes P1–P11 (public-API sequences, file deleted after run) | 11/11 executed; results in §5 |

Passing suites prove the tested invariants hold; they do **not** prove the
un-tested paths in §3/§4, several of which the probes below show are broken.

## 2. What genuinely conforms (verified in source, with tests)

These are implemented correctly enough that the named tests would fail if the
invariant were broken (see §6 for per-test analysis):

- **Four subjects, work vs attempt separation (§3, §7).** `WorkRecord` /
  `AttemptRecord` are distinct types with distinct generations
  (`mod.rs:204-266`); attempt failure under `StayWaiting` leaves work
  `Waiting(RetryDelay)` (`mod.rs:956-960`); attempt success without required
  evidence leaves work `Waiting(ExternalOutcome)` (`mod.rs:947-954`). Attempt
  outcome axis (`AttemptOutcome`) is separate from attempt state axis
  (`AttemptState`, `mod.rs:236-253`).
- **Attempt outcome immutability (§7.2).** `finish_attempt` rejects a second
  outcome with `OutcomeAlreadyRecorded` before fencing checks
  (`mod.rs:906-908`); `expire_claims`/`recover` only touch `outcome.is_none()`
  attempts (`mod.rs:992`, `mod.rs:1709`); the tx port documents immutability
  enforcement at the adapter (`mod.rs:436-438`).
- **Cancellation three-event semantics (§7.2, §11).** `Claimed → Running →
  CancellationRequested → CancellationAcknowledged`, acknowledgement records
  no outcome, and success after acknowledgement is reachable
  (`mod.rs:869-887`, `mod.rs:924-926`). Tested genuinely (`tests.rs:273`).
- **Fencing at commit (§11).** `finish_attempt` checks executor id, attempt
  ownership generation, and work ownership generation
  (`mod.rs:912-917`) before recording anything; lease expiry and recovery bump
  the generation (`mod.rs:1000`, `mod.rs:1717`). SQLite cross-connection claim
  race passes (`lifecycle_sqlite.rs:575`).
- **Scheduling orthogonality + correlation (§10), happy path.** Scheduling
  fields are separate (`mod.rs:228-230`); rejection/expiry change only
  `scheduling_status` (`mod.rs:1381-1435`); callbacks match the stored
  request id (`mod.rs:1394`, `mod.rs:1425`). Tested genuinely
  (`tests.rs:483`, `tests.rs:740`).
- **Source-event dedupe atomicity (§3), adapter-conditional.** Registration
  scan + insert are one `transact` closure (`mod.rs:551-579`); scoped key is
  `(source, event_id)` (`mod.rs:27-31`); redelivery after reopen dedupes
  durably (`lifecycle_sqlite.rs:542`). Different-source same-id non-collision
  tested (`tests.rs:180`).
- **Supersession CAS (§12.2)** for the sequential/concurrent same-generation
  case: generation-checked `replace_work` with increment
  (`mod.rs:1034-1039`), concurrent single-winner tested (`tests.rs:323`).
- **Delegation no-override core (§4/§15).** `claim_attempt` refuses delegated
  work (`mod.rs:775-777`); `sync_delegated` binds terminal module states and
  rejects contradictory later reports (`mod.rs:1098-1141`); coordinator
  recovery skips module-recovered work (`mod.rs:1619-1627`). Both the fake-
  executor probe (`tests.rs:382`) and the real-M4 probe (`tests.rs:641`) are
  genuine (see §6).
- **Scope validity at commit (§6.2).** Claim and finish both recheck the
  validity generation (`mod.rs:802-807`, `mod.rs:918-923`); the M5-wiring
  SQLite probe proves finish rejection after a scope switch, albeit via
  manual host mirroring (`lifecycle_sqlite.rs:850`).
- **Periodic materialization (§10, optional tier).** Deterministic occurrence
  ids, bounded catch-up, idempotent re-materialization
  (`mod.rs:1511-1598`); Skip/RunOnce/CatchUpAll/Coalesce all tested with exact
  expected vectors (`tests.rs:771-801`).

## 3. Findings

### Blocking

**B1 — Terminal and intervention work is re-claimable and re-executable
(public API).** `claim_attempt` never checks `record.state`
(`mod.rs:769-807` checks only delegated/anchor/scope-lifecycle/live-attempt/
deps/validity/concurrency). Verified by probe: claim → finish `Succeeded`
(`ResolvedCompleted`) → second `claim_attempt` returns `Ok`, bumps ownership
generation, sets work `InProgress`. Same for `RequiresIntervention`
(probe P9). `claim_delegated` likewise lacks any state/eligibility check
(`mod.rs:1049-1073`; probe P10 resurrects `ResolvedFailed`). `supersede`
also lacks a state check and resurrects `ResolvedCompleted` work to
`Registered` (probe P4, `mod.rs:1016-1041`). This violates §7.1 (terminal
outcomes), §12.2 ("superseded generations are unrepresentable as current"),
§12.4 ("Requires Intervention … never dropped" — here it is silently
bypassed), and makes duplicate external effects reachable by ordinary
correct-looking host code (claim on completion). **No existing test claims
terminal work, so the suite stays green while the invariant is broken.**

**B2 — `finish_attempt` fabricates permissive supervision when the
definition is absent, resolving work without evidence.** When the finishing
coordinator has no registered definition for the work,
`finish_attempt` substitutes defaults with `require_completion_evidence:
false` and `StayWaiting` (`mod.rs:927-944`). Verified by probe P5: definition
requiring evidence + `FailWork`, fresh coordinator with no definition,
`finish_attempt(Succeeded, evidence=false)` → `ResolvedCompleted`. Violates
§7.3 (silent reinterpretation forbidden — here it is silent *defaulting*)
and §7.5 (success resolves only when declared evidence is met). The
unknown-definition path is only safe if the host runs `recover()` before any
`finish_attempt`; nothing enforces that ordering.

**B3 — `recover()` interrupts live attempts and blind-resumes uncertain
outcomes.** (a) `recover()` terminates *every* `outcome.is_none()` attempt
(`mod.rs:1707-1715`) with no coordinator-instance/ownership discrimination
and no lease check. Verified by probe P3: on the *same live* coordinator,
an unexpired claimed attempt is interrupted by `recover()`. Contract §12.4
lists periodic passes as recovery triggers and requires recovery to be
interruptible/re-runnable without harming unrelated work; there is no
instance epoch distinguishing "my live attempt" from "previous process's
orphan" (contrast M5's owner epoch). (b) When interrupted, if dependencies
proceed, the work goes straight to `Eligible`/`Resume`
(`mod.rs:1733-1738`); the `ExternalOutcome` waiting reason is applied only
in the deps-blocked branch (`mod.rs:1741-1745`). There is no external
evidence/status-query input (`recover()` takes none, `mod.rs:1603-1604`)
and no per-definition "safe-idempotent retry vs intervention" declaration
(`WorkDefinition`, `mod.rs:134-159`, has no such field), so §12.4's
"never blind-retry an uncertain side effect" and §17's
termination-during-external-mutation scenario are not implemented — the
test at `tests.rs:287` enshrines `Resume` instead.

### Major

**M1 — Eligibility (`evaluate`) is wrong for in-progress and stale work;
definition-version is ignored outside recovery (§9, §7.3).** `evaluate`
skips only resolved/intervention states (`mod.rs:721-730`); on `InProgress`
work it rewrites state to `Eligible`/`Waiting` (probe P2:
`InProgress → evaluate → true/Eligible`). This also corrupts
`request_scheduling`, which calls `evaluate` first (`mod.rs:1355`), breaking
§10 orthogonality on that path. `evaluate` never checks validity generation
(probe P8: returns `true`/`Eligible` after the validity scope advanced;
the stale rejection only happens later at claim/finish), so its §9 answer
("valid scope instance/generation" is a correctness prerequisite) is false.
`evaluate`/`claim_attempt`/`finish_attempt` read the *current* definition by
id ignoring `version` (`mod.rs:731-734`, `mod.rs:789-792/808-810`,
`mod.rs:927-929`; contrast `definition_of` at `mod.rs:495-500`, used only by
`recover`). Registering v2 over v1 work therefore silently reinterprets v1
work in the three hottest paths before any recovery pass — exactly what
§7.3 forbids.

**M2 — Cancellation is incomplete (§6.1, §11).** `begin_close(Cancel)`
requests cancellation only from `Running` attempts (`mod.rs:1182`); a
`Claimed` attempt is untouched (probe P6) yet the scope is `Closing`.
There is no work-level cancellation API at all: `ResolvedCancelled` is set
only for ephemeral work during recovery (`mod.rs:1630`), so a
Waiting/Eligible obligation can never be cancelled to resolution.
`Waiting(RetryDelay)` is recorded but never enforced — `claim_attempt`
ignores `waiting_reason` entirely, so retry-delay and external-outcome
waits are immediately claimable whenever dependencies proceed (§7.1/§7.5
retry policy is supervisory text, not a gate).

**M3 — Scope closure gates key on the wrong scope field, and pending
transfers don't block (§6.1).** The drain claim guard checks only
`execution_scope` (`mod.rs:781-785`): obligation-owned work with
`execution_scope=None` stays claimable under a `Closing` scope.
`complete_close` blocks only on `obligation_owner == scope`
(`mod.rs:1218-1228`): execution-attached unresolved work owned elsewhere
does not block closure. It also exempts any work with `transfer.is_some()`
(`mod.rs:1221`), so a scope reaches `Closed` with a `Prepared` (not yet
accepted, transferor still authoritative) transfer outstanding (probe P7) —
contradicting "MUST NOT reach Closed while its declared policy still
requires unresolved scope-owned work to remain attached". `Detach` clears
only works whose `execution_scope == scope` (`mod.rs:1196`), leaving
owner-attached works blocking forever. `open_scope`/`begin_close` regress
`Closed → Active/Closing` unconditionally (`mod.rs:1151-1172`) with no
generation advance on reopen, contradicting §6.2. There is also no public
scope-state getter, so a deadline-less `Closing` (§6.1 "must be
observable/diagnosable") is observable only indirectly via claim errors.

**M4 — Transfer is a single-store simulation, not the §6.1 cross-store
protocol.** All three stages mutate the one `WorkRecord` in the transferor's
store (`mod.rs:1241-1347`); the successor never durably records anything in
its own store, no successor identity is authenticated (`accept_transfer`
takes no successor parameter, `mod.rs:1271`), there is no forwarding pointer
or post-linearization confirmation/release, and no "designated serialization
authority" is named in `WorkDefinition`. `TransferRecord.generation` is
computed at prepare (`mod.rs:1260`) but `declaration_generation` never
changes across prepare/accept/linearize, so the CAS token the contract
requires ("generation-checked compare-and-swap on that record, so exactly
one linearization can commit", §6.1) is invariant — single-winner behaviour
in the shipped adapters comes from whole-transaction serialization
(MemStore lock / SQLite `BEGIN IMMEDIATE`), not from the generation check.
`prepare_transfer` is callable on any work in any scope state (no
scope/policy/state guard). The main `recover()` pass does not resolve
in-flight transfers; recovery requires a separate manual
`recover_transfer` call per work. `linearize_transfer`'s direct success
path is never exercised by any test (only `recover_transfer` reaches the
successor in `tests.rs:460` / `lifecycle_sqlite.rs:642`).

**M5 — Delegation gaps (§4 rev. 5).** `claim_delegated` performs no
eligibility, validity, scope-lifecycle, or state check before invoking the
module (`mod.rs:1054-1058`), so M7 dispatch-coordination can send
dependency-blocked or closing-scope work to the module (terminal-state
resurrection is scored in B1). Recovery authority is a single
`recovery_by_module: bool` (`mod.rs:151-153`); rev. 5 §4 requires the
definition to identify the authority *per recovery transition type*
(discover, classify, resume/retry, resolve-terminal, intervene) — that
machinery does not exist. For delegated work with `recovery_by_module =
false`, `recover()` rewrites obligation state (`InProgress → Eligible`,
`mod.rs:1603-1757`) with no module consultation, blurring the split.
`sync_delegated` reads module state *outside* the transaction
(`mod.rs:1090`) and applies it inside without re-reading — safe only under
adapter serialization. `DeliveryDelegatedExecutor::claim` loses the M4
claim it just stamped when the earliest record is not the requested
operation (`mod.rs:386-393`: `Some(_) → ClaimConflict` with no release; the
claim and its attempt-budget consumption leak until lease expiry), and
`state()` maps a missing/purged M4 record to `Pending` (`mod.rs:401-402`),
so a completed-then-purged operation syncs as `Waiting(ExternalOutcome)`
instead of completed. The documented earliest-record ordering limitation
(`mod.rs:331-334`) is real but the mismatch-leak is undocumented.

**M6 — Definition-version migration is partial (§7.3).**
`VersionMismatchPolicy` has 3 of the contract's 5 policies
(`mod.rs:109-113`): no continue-compatible, no transform.
`MigrateToCurrent` changes only `definition_version` (and bumps the
declaration generation); dependencies, durability, and delegated module
remain the v1 values (`mod.rs:1645-1649`) — a silent partial
reinterpretation. The migrate branch also `continue`s before the
interrupted-attempt disposition (`mod.rs:1677` vs `mod.rs:1707`), leaving a
pre-restart live attempt `Claimed` after a `Resume` decision until a second
pass. `SupersedeSelf` reports decision `Invalidate` while setting
`ResolvedSuperseded` (`mod.rs:1680-1685`), misnaming the §12.4 class.
The §12.4 classes `Retry`, `Supersede`, `Resolve-completed` do not exist in
`RecoveryDecision` (`mod.rs:293-303`).

**M7 — Dependency/eligibility model is a work-id subset (§9).**
`WorkDefinition` ( `mod.rs:134-159`) can express only work-id dependencies:
no data/capability/condition/resource dependencies (§9.1), no
Snapshot/Latest(+pinned)/Continuous modes (§9.4 — the validity-generation
check is a scope-epoch analogue of Continuous only), no conditional-path
selection/`Not Applicable` recording (§9.3), and `DependencyOutcome` has
only `Satisfied/Pending/Failed` (`mod.rs:127-132`) vs the contract's seven
outcomes. `DependencyFailure` has 3 of 6 policies (`mod.rs:65-73`): no
Fallback, Require-intervention, or Ignore. `Threshold(0)` is vacuously
eligible with pending dependencies (probe P11, `mod.rs:697`) and
`Threshold(n > len)` is silently capped. Failure policies engage only when
*all* dependencies are terminal (`mod.rs:702`): a terminally failed
dependency with another still pending leaves the dependent `Waiting`
indefinitely even under `FailWork`/`ContinueDegraded`. No cycle check
exists at registration (§9.4 declaration errors). This exceeds core tier
(§16 requires only basic ALL) but falls short of rev. 5 §§9.1–9.4 as
written; ANY/Threshold are implemented and tested (advanced/optional tier)
on top of the subset.

**M8 — Runtime subject absent (§5).** There is no runtime type or lifecycle
(`Created → Running ⇄ Suspended → Stopping → Terminated`); `ScopeLifecycle`
has only Active/Closing/Closed (`mod.rs:196-201`). Suspension, stopping,
and termination semantics are approximated by process restart +
`recover()`/`expire_claims(now)`. §16 core claims "Four subjects"; the
runtime subject is implicit (coordinator instance lifetime) rather than
modelled. Relatedly, `InProgress` is a stored state, not the derived
condition §7.1 requires (mostly masked by the single-live-attempt claim
guard, `mod.rs:786-788`, but `evaluate`/`claim_delegated`/`sync_delegated`
can all desynchronise it — see B1/M1).

**M9 — Periodic series weaknesses (§10).** `register_periodic` marks the
anchor in a *second* transaction (`mod.rs:1485-1501`); a crash between
them leaves a claimable ordinary work, and re-registration
(`created == false`) never repairs the anchor flag. Occurrences inherit
**empty** dependencies (`mod.rs:1570`) — definition prerequisites silently
drop — and copy the anchor's `validity_generation` captured at registration
time (`mod.rs:1578`), so a later scope switch makes every future occurrence
permanently stale-invalid with no re-stamp API. Anchors are hardcoded
`obligation_owner="local"`, no execution/validity scope (`mod.rs:1485`), so
scoped periodic work is impossible. The contract's `reconcile`
missed-occurrence policy (§10) is absent from `MissedOccurrencePolicy`
(`mod.rs:86-95`).

**M10 — No shipped durable adapter (§8, §19).** `crates/app-model/src/lifecycle/`
contains only the `LifecycleStore`/`LifecycleTx` ports; atomicity, the
insert duplicate checks, the `replace_work` CAS, and attempt-immutability at
the tx layer are documented *adapter obligations* (`mod.rs:426-462`). The
only durable adapter is test code (`lifecycle_sqlite.rs:145-501`, snapshot →
full writeback under `BEGIN IMMEDIATE`). Core guarantees are therefore
conditional on every host adapter honouring the port contract exactly;
§19's "passes against a durable adapter" is satisfied by the test adapter
as evidence, but there is no production adapter to freeze against.

### Minor

- **Scheduling `Unknown` is unreachable**: enum variant exists
  (`mod.rs:123`) but no API sets it; duplicate callbacks for the *current*
  request re-apply (Accepted → Rejected flip; expire after Accepted), since
  `record_scheduler_response`/`expire_scheduling` check request id only,
  not status (`mod.rs:1381-1435`). §10 requires superseded callbacks
  ignored (done) but says implementations need not persist every value —
  scored minor.
- **`finish_attempt` skips `Running` and evidence is a bare bool**:
  Claimed → Terminated is accepted (`mod.rs:924-926`; every test relies on
  it), vs §7.2's Running/Acknowledged reachability; `completion_evidence_met`
  (`mod.rs:898`) is self-attested by the finisher with no evidence object.
  The trusted-executor API shape is defensible, but the evidence gate is
  exactly as strong as caller honesty.
- **Attempt lifecycle drives are unfenced**: `mark_running`/
  `request_cancellation`/`acknowledge_cancellation` take only an attempt id
  (`mod.rs:848-887`) — no executor/generation check, so a stale executor
  (e.g. after transfer linearization) can still mutate attempt state
  (though not record an outcome).
- **`register_work` validity stamp race**: validity generation is read in a
  separate transaction before the registration transaction
  (`mod.rs:519-525`); a concurrent switch yields a conservatively stale
  stamp (safe direction, but the obligation is then unclaimable with no
  restamp path).
- **No per-work revalidation**: after `Invalidate`/scope switch, nothing
  re-stamps a work's `validity_generation`; `recover()` then marks it
  `Eligible` (deps permitting) while every claim rejects `StaleValidity`
  — an eligible-but-unclaimable limbo (§6.2 re-establishment has no API).
- **`recover()` includes periodic anchors** in decisions and can flip an
  anchor to `Eligible` (`mod.rs:1608-1752` iterates all non-terminal work);
  harmless because anchors reject claims, but noisy and untested.
- **`enforce_drain_deadline`** reads deadline/fallback and applies the
  fallback in two transactions (`mod.rs:1458-1474`); fallback `Drain`
  re-applies `Closing` and reports `true` with no progress.
- **M5 interaction is host-wiring only**: `Composition` has no lifecycle
  integration; the test manually mirrors generations via
  `advance_validity_generation` (`lifecycle_sqlite.rs:863-880`, honestly
  labelled at `lifecycle_sqlite.rs:668-672`). Nothing in production code
  drives lifecycle validity from a composition switch.

## 4. Clause-by-clause verification summary

| Contract area | Implementation verdict |
|---|---|
| §3 identities, source-event dedupe | PASS (scoped key, atomic-in-tx scan/insert — conditional on adapter) |
| §4 ownership boundary | CONDITIONAL — delegated claim refusal + sync binding genuine; `claim_delegated`/`evaluate`/`recover` bypasses (B1/M1/M5); no guard stops a handler ignoring the coordinator entirely (out of API scope) |
| §5 runtime | FAIL — subject absent (M8) |
| §6.1 closure policies | CONDITIONAL — Drain/Detach/Invalidate/Cancel(Running)/Transfer state machine present; gating fields wrong (M3), Cancel incomplete (M2) |
| §6.1 transfer protocol | FAIL vs rev. 5 text — single-store simulation (M4) |
| §6.2 generations/validity | CONDITIONAL — claim/finish recheck works; evaluate wrong; no re-establishment path (M1/minor) |
| §7.1/7.2 work & attempt axes | CONDITIONAL — separation genuine; terminal resurrection (B1), stored-not-derived InProgress (M8) |
| §7.3 versioning | FAIL on hot paths (B2/M1/M6) |
| §7.5 supervision + evidence | CONDITIONAL — three failure actions + evidence gate present; missing-def default (B2), bool evidence (minor) |
| §8 durability levels | CONDITIONAL — Ephemeral special-cased in recovery; Recoverable/Persisted/DurableObligation treated identically; claimed durability is stored, survival depends entirely on host adapter (M10) |
| §9 eligibility/deps | CONDITIONAL for work-id ALL/ANY/Threshold; FAIL for §9.1 categories, §9.3 conditional/selection, §9.4 modes (M7) |
| §10 scheduling | CONDITIONAL — orthogonal + correlated happy path genuine; `evaluate` mutation path (M1), Unknown unreachable (minor) |
| §11 fencing/cancellation | CONDITIONAL — commit fencing genuine; lifecycle drives unfenced; work-level cancel absent (M2/minor) |
| §12 recovery/reconciliation | FAIL — no evidence inputs, blind resume, live-attempt interruption (B3); classification subset (M6) |
| §13 error boundary | PASS by construction — internal failures stay `Waiting`/typed errors; nothing surfaces lifecycle failure as a user-action failure (no presentation surface exists to violate it) |
| §14 host capabilities | NOT IMPLEMENTED — no capability model in `WorkDefinition` (part of M7) |
| §15 M1–M6 boundaries | CONDITIONAL — M4 delegation genuine at sync/claim-refusal; M5 host-wiring only; M3 not consumed as an eligibility input in code (`dependency_status` reads work states only); M1/M2/M6 semantics untouched (correctly), but also unintegrated |
| §16 tiers | Core: mostly present with B1–B3 defects. Optional: ANY, periodic, concurrency-limit present. Advanced: Threshold present; distributed fencing/durable-workflow/hierarchical scopes absent (correctly not claimed) |
| §17 scenarios | Partial — see §5 mapping; external-mutation reconciliation, forwarding-pointer boundaries, identical-inputs concurrency not genuinely exercised |

## 5. Probe-to-guarantee mapping

Existing tests (T) and temporary audit probes (P, public-API sequences run
during this audit, then deleted). "Genuine" = test fails if the invariant is
broken in the obvious way.

| Contract guarantee | Probe/test | Result |
|---|---|---|
| §3 source-event dedupe, redelivery returns existing | `tests.rs:167`, `lifecycle_sqlite.rs:542` | Genuine (sequential + reopen). Concurrent-registration race untested |
| §3 scoped source keys never merge | `tests.rs:180` | Genuine |
| §3 atomic registration under crash-between | `lifecycle_sqlite.rs:542` (drop coordinator = crash proxy) | Genuine for commit-then-redeliver; no mid-transaction crash injection (adapter tx atomicity assumed) |
| §9 ALL deps gate eligibility | `tests.rs:189` | Genuine for missing-dependency path only; present-but-pending path shares the branch but is untested there (covered indirectly by ANY/threshold tests) |
| §9.3 ANY / Threshold cardinality | `tests.rs:700`, `tests.rs:804` | Genuine (exact satisfied-count discrimination) |
| §9.3 failure policies | `tests.rs:503` (Block/FailWork/ContinueDegraded) | Genuine for all-terminal case; failed+pending timing untested (M7) |
| §9.3 `all_mode_mixed_satisfied_and_failed` | `tests.rs:827` | Genuine regression probe |
| §9.4 snapshot/latest/continuous | — | **No implementation, no test (M7)** |
| §7.5 attempt-fried ≠ work-failed | `tests.rs:249` | Genuine |
| §7.5 evidence gate | `tests.rs:259` | Genuine one direction; evidence=true+require=true resolving path only indirectly covered |
| §7.2 ack ≠ termination; success after cancel-request | `tests.rs:273` | Genuine |
| §7.2 outcome immutability under recovery/finish | `tests.rs:222`, `tests.rs:287`, `lifecycle_sqlite.rs:562` | Genuine |
| §11 single concurrent claim (in-process) | `tests.rs:201` | Genuine |
| §11 single claim cross-connection | `lifecycle_sqlite.rs:575` | Genuine |
| §11 stale executor rejected at commit | `tests.rs:222` (wrong-executor assert), `tests.rs:460` (post-transfer) | Genuine |
| §11 lease expiry fences old executor | `tests.rs:222` | Genuine |
| §10 scheduling orthogonality + stale callback ignored | `tests.rs:483`, `tests.rs:740` | Genuine; duplicate-current-request callback untested |
| §6.1 Drain blocks new claims / gates close | `tests.rs:415` | Genuine outcome, weak discrimination: fixtures set execution_scope **and** obligation_owner to the same scope, so either-field gating passes (M3 would survive this test) |
| §6.1 Detach unblocks close, work continues | `tests.rs:433` | Genuine |
| §6.1 Invalidate blocks stale finish | `tests.rs:447`, `tests.rs:344` | Genuine |
| §6.1 Cancel requests cancellation | `tests.rs:752` | **Weak**: Running only; Claimed-attempt cancellation broken and test still passes (probe P6 confirms) |
| §6.1 Drain deadline → fallback | `tests.rs:568` | Genuine |
| §6.1 transfer prepare-crash / accept-linearize | `tests.rs:460`, `lifecycle_sqlite.rs:642` | Genuine for recover paths; direct `linearize_transfer` untested; forwarding-pointer boundary does not exist (M4) |
| §4 delegated claim refusal | `tests.rs:382`, `tests.rs:641` | Genuine |
| §4 no-override (module terminal binds) | `tests.rs:382` (fake), `tests.rs:641` (real M4) | Genuine |
| §4 recovery_by_module skip | `tests.rs:382` (w2 untouched assert) | Genuine |
| §12.2 supersede single winner | `tests.rs:323` | Genuine |
| §12.2 concurrent recovery single transition | `lifecycle_sqlite.rs:601` | **Weak**: `BEGIN IMMEDIATE` serializes the passes; pass 2 derives from pass 1's committed state and re-applies `Eligible→Eligible`. Proves outcome-recorded-once + exactly-one-claim-afterwards, not identical-input derivation or CAS single-winner under true concurrent application |
| §12.4 recovery idempotence | `tests.rs:287` | Genuine for attempt outcome; decisions repeat `Resume` by design |
| §12.4 unknown definition → intervention | `tests.rs:308` | Genuine for *absent* definition; present-but-mismatched-version + `RequireIntervention` policy branch untested |
| §7.3 migrate / supersede-self policies | `tests.rs:535` | Genuine for version/state asserts; **weak**: v2 fixtures identical deps/durability, so stale-field migration (M6) passes |
| §10 periodic Skip/RunOnce/CatchUpAll/Coalesce | `tests.rs:771-801` | Genuine exact-vector probes; dependency/scope inheritance untested (M9) |
| §10 concurrency limit | `tests.rs:726` | Genuine |
| §6.2 M5 switch invalidates lifecycle validity | `lifecycle_sqlite.rs:850` | Genuine for finish rejection given manual host mirroring; does not prove automatic spine integration |
| §17 delegated-recovery conflict via a *recovery pass* | — (sync flip tested instead) | Gap: `recover()` contradicting a module `InProgress`/`UserActionable` view for coordinator-recovered delegated work is untested (M5) |
| §17 termination during external mutation | — | **Gap (B3)**: no evidence/status-query machinery exists to test |
| **P1** claim after `ResolvedCompleted` | audit probe | **FAIL — resurrects work (B1)** |
| **P2** `evaluate` on `InProgress` | audit probe | **FAIL — flips to Eligible (M1)** |
| **P3** `recover()` on live coordinator | audit probe | **FAIL — interrupts healthy attempt, blind Resume (B3)** |
| **P4** `supersede` on `ResolvedCompleted` | audit probe | **FAIL — resurrects to Registered (B1)** |
| **P5** finish with unregistered definition, no evidence | audit probe | **FAIL — ResolvedCompleted via fabricated defaults (B2)** |
| **P6** Cancel policy on `Claimed` attempt | audit probe | **FAIL — attempt untouched (M2)** |
| **P7** `complete_close` with Prepared transfer | audit probe | **FAIL — closes with transferor still owner (M3)** |
| **P8** `evaluate` after validity advance | audit probe | **FAIL — reports Eligible (M1)** |
| **P9** claim on `RequiresIntervention` | audit probe | **FAIL — claim succeeds (B1)** |
| **P10** `claim_delegated` on `ResolvedFailed` | audit probe | **FAIL — resurrects to InProgress (B1)** |
| **P11** `Threshold(0)` with pending dep | audit probe | **FAIL — vacuously eligible (M7)** |

## 6. Test genuineness notes (summary)

Of the 36 lifecycle tests (31 unit + 5 SQLite), 29 are genuine for their
claimed invariant in the wouldn't-pass-if-broken sense. Weak or
non-discriminating tests:

1. `scope_cancel_requests_cancellation_on_running_attempts` (`tests.rs:752`)
   — passes while Cancel-for-Claimed is broken (P6). Name is honest
   ("on_running_attempts"), but §6.1 Cancel covers associated attempts.
2. `scope_drain_blocks_new_claims_and_gates_close` (`tests.rs:415`) —
   fixtures conflate execution_scope and obligation_owner; cannot detect
   M3's wrong-field gating.
3. `concurrent_recovery_single_authoritative_transition`
   (`lifecycle_sqlite.rs:601`) — serialized passes, not a true concurrent
   application race; would pass under a purely idempotent-reapply
   implementation with no CAS (which is what exists for most transitions).
4. `version_migration_policies_in_recovery` (`tests.rs:535`) — identical
   v1/v2 fixtures; passes while migration drops v2 dependencies (M6).
5. `recovery_requires_intervention_for_unknown_definition_version`
   (`tests.rs:308`) — exercises absent-definition, not the named
   version-mismatch branch.
6. `transfer_survives_reopen_and_linearizes_once`
   (`lifecycle_sqlite.rs:642`) — "once" is asserted only via the fencing
   outcome; no second linearize/recover attempt is made.
7. `dependencies_gate_eligibility` (`tests.rs:189`) — missing-record path
   only (still genuine for that path).

Everything else genuinely discriminates its invariant, including both
delegation probes, the immutability/fencing probe, scheduling probes,
periodic exact-vector probes, and the cross-connection claim race.

## 7. Remaining limitations (whole-module)

- Guarantees are conditional on a host `LifecycleStore` adapter honouring
  the documented tx semantics; no production adapter ships (M10). Direct
  store manipulation by a host is out of scope for this audit, per tasking;
  at the *API level* the bypasses are B1/B2/M1/M5 above — declared work can
  escape coordinator ownership by being re-claimed after resolution, by
  being finished under fabricated supervision, or by being dispatched
  through `claim_delegated` without eligibility. A handler that simply
  never calls the coordinator is undetectable by construction (contract
  §4's boundary is declarational).
- No runtime subject, no host-capability model, no data-dependency modes,
  no conditional dependencies, no external-evidence reconciliation inputs,
  no retention/purge/discovery/diagnostics surface (work records and
  dedupe records live forever; `RequiresIntervention` retention is
  achieved by never deleting anything).
- Transfer is single-store only; cross-store successors, forwarding
  pointers, and a named serialization authority are absent (M4).
- `InProgress` is stored, not derived; `RetryDelay`/`ExternalOutcome`
  waits are labels, not gates (M2/M8).
- M5/M3/M1/M2/M6 integration is host-wiring only; lifecycle consumes none
  of their live state as eligibility inputs (work-state-only dependencies).

## 8. Freeze recommendation

**Do not freeze Module 7.** §19 requires a core-tier implementation passing
§17 against a durable adapter; B1–B3 are §17-relevant failures reachable
through the public API with the shipped test adapters, and §6.1/§9.4/§12.4
rev. 5 text is unimplemented in the areas listed. Minimum remediation before
re-audit:

1. Add terminal/intervention state guards to `claim_attempt`,
   `claim_delegated`, and `supersede` (B1); make `evaluate` a no-op for
   `InProgress` and check validity + definition-version currency (M1).
2. Make `finish_attempt` fail closed (`UnknownDefinition`) instead of
   fabricating supervision; apply version checks on all hot paths (B2/M1).
3. Give `recover()` an instance/epoch discrimination (or a restart-only
   contract enforced in API) and an uncertain-outcome disposition driven by
   a declared definition field — never unconditional deps-only `Resume`
   (B3).
4. Fix scope gating fields and pending-transfer close-blocking (M3);
   Cancel for `Claimed` attempts (M2).
5. Either implement the §6.1 transfer protocol faithfully (successor
   store participation, forwarding pointer, named serialization authority,
   generation-bumping CAS) or explicitly de-scope Transfer from the frozen
   core by contract amendment — the current simulation must not be frozen
   *as* the protocol (M4).

With B1–B3 + M1–M3 fixed, this audit would expect a **CONDITIONAL PASS for
core tier (§16)** with M4/M7/M8 recorded as de-scoped limitations requiring
contract amendment or advanced-tier follow-up. As rev. 5 stands: **FAIL**.
