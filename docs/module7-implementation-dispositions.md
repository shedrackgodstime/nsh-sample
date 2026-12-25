# Module 7 Implementation Dispositions (core tier)

Implements [`client-lifecycle-contract.md`](client-lifecycle-contract.md)
rev. 5 core tier in `crates/app-model/src/lifecycle/` on top of the
frozen Modules 1–6 (pushed at `d1a1b3b`). Uncommitted pending review.

## What exists

| Contract area | Implementation |
|---|---|
| Work registration + identity (§3, §7.4) | `register_work` with atomic source-event dedupe (scoped `SourceEventKey`; redelivery returns existing obligation, cross-source ids never collide) |
| Eligibility (§9) | `evaluate` + `dependency_status`: ALL/ANY dependencies, outcomes Satisfied/Pending/Failed, failure policies Block/FailWork/ContinueDegraded; per-definition concurrency cap on active attempts |
| Scheduling status (§10) | Orthogonal `SchedulingStatus` with request-id correlation: request/response/expiry lifecycles never touch work state; stale callbacks rejected by generation |
| Attempt lifecycle (§7.2) | Claimed→Running→CancellationRequested→CancellationAcknowledged→Terminated; outcome axis Succeeded/Failed/Interrupted/Abandoned recorded exactly once, immutability enforced in the store tx (`OutcomeAlreadyRecorded`) |
| Fencing (§11) | Ownership generation per claim; stale executor/expiry rejected (`StaleExecutor`); validity-generation stale results rejected with nothing recorded |
| Supervision + evidence (§7.5) | Success resolves only with completion evidence met; failure actions StayWaiting/FailWork/RequireIntervention |
| Scheduling status (§10) | Orthogonal `SchedulingStatus` + request-identity correlation; stale callbacks `StaleGeneration`; scheduler rejection never touches work state |
| Scope closure (§6.1) | Cancel/Drain (deadline + fallback via `begin_drain`/`enforce_drain_deadline`)/Detach/Invalidate; `complete_close` gated on attached unresolved work |
| Transfer (§6.1) | Prepare → Accept → Linearize single-store handoff; `recover_transfer` derives owner from durable record (Prepared aborts, Accepted linearizes); linearization bumps ownership generation |
| Recovery (§12) | `recover()` classification: ephemeral→Invalidate, unknown/mismatched definition→version policy (RequireIntervention/MigrateToCurrent/SupersedeSelf), interrupted attempts→Interrupted outcome once + Resume/Wait; idempotent re-runs |
| Delegation (§4/§15) | `DelegatedExecutor` trait + production-shaped `DeliveryDelegatedExecutor` over M4's `DeliveryCoordinator`; lifecycle claim path refuses delegated work; module terminal outcomes bind (`sync_delegated`), conflicts rejected (`DelegatedOutcomeConflict`); `recovery_by_module` works skipped by coordinator recovery |

Persistence: `LifecycleStore` port (snapshot transactions with typed
errors), proven by two adapters sharing one conformance suite
(`tests/common/mod.rs`): in-memory (`src/lifecycle/tests.rs` unit
adapter + `tests/lifecycle_conformance.rs` suite run) and durable
SQLite (`tests/lifecycle_sqlite.rs`, BEGIN IMMEDIATE, snapshot tx
with fail-loud loading — no silent row dropping, unknown persisted
enum values are explicit errors, no writeback after failed load).
`LifecycleTx` has no defaults for core semantics (scope lifecycle,
deadlines, fallbacks, data revision are required methods).
M4 delivery and the M5 spine changed only for the Review-2F
certainty/claim contract and final-audit repairs (see
`module7-final-audit-dispositions.md`); other M1–M6 code untouched
except `lib.rs` export and README.

## Evidence

- Unit: 62 lifecycle tests (incl. audit-regression probes for B1/B2/B3, evaluate/validity, cancel-claimed, prepared-transfer close block, retry gate, uncertain-outcome policy incl. WaitForEvidence persistence across passes and lease expiry, migration field copy, detach-claim, delegated double-claim, runtime suspension, R1/R2/R4/R6/R9 regressions) (dedupe ×2, eligibility, concurrent claim,
  immutability+fencing, supervision, evidence, cancellation ack,
  recovery ×2, supersede CAS, validity, scheduling correlation/expiry,
  dependency policies + ANY mode, concurrency limits, periodic
  materialization (Skip/RunOnce/CatchUpAll/Coalesce, idempotent), version
  migration, drain deadline, Cancel closure, delegation ×2 incl.
  real M4-backed executor).
- Durable SQLite: 4 tests (dedupe+recovery across reopen, two-connection
  claim race one winner, concurrent recovery single transition,
  transfer linearization across reopen).
- Suites: default 150 unit + 34 composition + 13 durable-delivery
  + 10 lifecycle-SQLite + 1 conformance (both adapters) + all
  standalone pass; `tokio-watch` identical (152 unit);
  `check-boundaries.sh` ok.
  `cargo fmt --check` reports pre-existing drift in frozen
  M1-M6 files (untouched); new lifecycle files are rustfmt-clean.

## Deliberate limitations / deferred (contract tiers)

- Spine-path idempotent reclaim unavailable (audit m4 non-claim):
  spine enqueues always `RetainUncertain`; declared-idempotent
  reclaim is a standalone-`DeliveryCoordinator` feature.
- Transfer handoff is single-store instantiation of the protocol;
  cross-store successor serialization is defined in contract §6.1,
  not yet exercised.
- Optional tier mostly implemented: ANY + Threshold(u32)
  dependencies (threshold evaluation also fixed ALL-mode mixed
  satisfied/failed shortfall handling), per-definition concurrency
  limits, and periodic missed-occurrence policies
  (Skip/RunOnce/CatchUpAll/Coalesce, deterministic occurrence
  ids, bounded catch-up) done.
- Advanced tier not implemented: distributed fencing/leases,
  hierarchical scopes, durable-workflow replay, fairness aging,
  deadline scheduling.
- Scheduling status persistence representation is per-adapter;
  no host scheduler integration exists (by design — triggers are inputs).

## Freeze recommendation

Core tier is implemented and adversarially tested through five
audit rounds (implementation audit FAIL → delta FAIL → delta-2
FAIL → delta-3 CONDITIONAL PASS core tier → delta-4 CONDITIONAL
PASS core tier with T1/T2 since fixed → final audit FAIL on
durable-adapter defects, since repaired per
`module7-final-audit-dispositions.md`; targeted delta-audit-6
PASS on the B2/m2 reconciliation with N1/N2 confirmed). Freeze
scope: M4/M7 implementation and documented contracts only —
downstream idempotency remains an M6 integration responsibility
(no server implementation in-repo).
Optional/advanced tiers should stay deferred until a concrete
application need demonstrates them. Ready to commit on instruction.
