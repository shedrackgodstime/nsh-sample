# Module 7 Final-Audit Repair Dispositions

Repairs for [`module7-final-audit.md`](module7-final-audit.md)
(verdict FAIL, core tier withheld). Original audit preserved
unchanged; dispositions recorded here. Uncommitted pending
re-audit and explicit commit instruction.

Verification (this tree): `cargo test -p app-model` PASS —
150 lib + 34 composition + 13 durable-delivery + 10
lifecycle-SQLite + 1 conformance + all standalone suites;
`--features tokio-watch` PASS (152 lib); `check-boundaries.sh` ok.
Delta re-audit: `module7-delta-audit-5.md` CONDITIONAL PASS
(core tier) with N1/N2 residuals, since fixed below. Targeted
re-audit `module7-delta-audit-6.md`: **PASS** (B2/m2 contract
reconciliation, N1, N2 verified; N3 source-verified).

| ID | Disposition |
|---|---|
| B1 (Blocking) | **Fixed.** Both SQLite adapters' `replace` UPDATE now binds all 27 columns (`claim_started`, `external_certainty`, `uncertain_since_ms`, `last_reconcile_evidence_ref`, `started_reclaim`, `terminal_kind`, `last_claim_worker`). Regression tests on BOTH adapters: started+certainty survive crash/reopen, Retain gate blocks reclaim after expiry, definitive kind+certainty survive reopen and block `record_completion` (`durable_started_certainty_persists…`, `durable_definitive_…`, `comp_adapter_started_certainty_persists…`). |
| B2 (Major) | **Fixed as reconciled with the 2F agreed rule** (post-delta review): completion evidence is **unfenced by claim token** on both paths (`attempt` Applied outcome and `record_completion`) — it may complete the record and clear a newer claim; what fences completions is the `CertainNotApplied` certainty contradiction (rejected `StaleAttemptIgnored`/`ContradictoryCertainty`/`ContradictoryEvidence` on every path). Already-completed records return early with no mutation. Non-completion outcomes (Progress/Retryable/Unknown/Terminal/UserActionable/DefinitivelyNotApplied) remain claim-token fenced. Tests: `b2_completion_evidence_unfenced_after_release_inside_transport`, `b2_completion_does_not_overwrite_reconciled_not_applied`, `b2_noncompletion_after_release_inside_transport_is_fenced`, `b2_stale_completion_clears_newer_claim_and_displaced_writes_do_not_mutate` (mid-flight mutation via transport closure). |
| M1 (Major) | **Fixed.** Reconcile terminal-contradiction keyed on `!exhausted` removed; both evidence paths now key on certainty only (transport-Terminal leaves `Uncertain`, so authoritative Applied evidence is accepted on either path — uniform hierarchy). NotApplied reconcile clears stale terminal provenance. Tests: `m1_reconcile_applied_after_transport_terminal_accepted_like_record_completion` + existing certainty tests. |
| M2 (Major) | **Fixed.** Both codecs: unknown `external_certainty` already errored at decode and now aborts the transact instead of silently dropping the row (collect with `expect` — test adapters only, no error channel in `DeliveryTx::records`); unknown `terminal_kind` (present but unrecognized) errors loud — `None` keeps the legacy exhausted fallback for pre-v3 rows only (migration backfills kinds); malformed `idem:` policies (missing `@version`) error instead of silently downgrading. Tests: `durable_unknown_certainty_fails_loud_not_dropped`, `durable_unknown_terminal_kind_fails_loud`, `comp_adapter_unknown_certainty_fails_loud_not_dropped`. |
| M3 (Major) | **Fixed.** Migration v3 backfill now maps attempted user-actionable and budget-terminal rows to `Uncertain`; batch errors are loud (`expect`, no `let _`); `ALTER TABLE … ADD COLUMN` path handles pre-existing tables lacking the new columns (loud on any non-duplicate error). Tests: `durable_migration_useract_and_budget_rows_conservative`, `comp_migration_useract_and_budget_rows_conservative` (+ shipped legacy transport-terminal test). |
| M4 (Major) | **Fixed.** `DelegatedExecutor::abandon` now returns `Result<bool>` — `true` iff no module claim remains held. The real adapter reports `false` when its map is empty but the module record still holds a claim (any worker). `retire_delegation` refuses with `ClaimConflict` and preserves the intent (supersede stays blocked) when abandon reports a held claim. Test: `m4_retire_by_rebuilt_different_worker_refuses_and_preserves_intent`. |
| m1 (Minor) | **Fixed.** `claim_specific` same-worker live-claim return now applies the retained-uncertain gate under the calling coordinator's snapshot. Test: `m1_revoked_declaration_gates_same_worker_live_claim_return`. |
| m2 (Minor) | **Dispositioned to the 2F agreed rule** (post-delta review): `ExecutorReport` binds only while the reporting worker holds the **live claim** — the intermediate `last_claim_worker`-after-release binding was reverted as a contract relaxation. `last_claim_worker` remains stamped/persisted (column 27) as provenance only, never authority; after release the authoritative path is DownstreamStatus evidence. Test: `m2_executor_report_requires_live_claim_of_reporting_worker` (wrong-worker-while-live refused discriminatingly; after-release former-holder report refused; live-holder-after-recover lands). |
| m3 (Minor) | **Documented non-claim.** `record_completion` doc now states freshness binding (generation/worker/evidence-ref) is the host/M6 obligation; the entry point must only be fed attempt-current evidence. No signature change. |
| m4 (Minor) | **Documented non-claim.** Spine has no started-reclaim registry: spine enqueues always `RetainUncertain` and `claim_next_guarded` claims fail-closed. Stated at both spine sites. Declared-idempotent reclaim remains a standalone-coordinator feature. |
| m5 (Minor) | **Fixed.** Intent tx revalidates state (terminal/periodic/waiting/declaration-generation/existing-intent) before stamping; abandon-on-final-failure passes the freshest record, not the pre-intent snapshot. Bounded by existing final-tx rejection (shipped tests green). |
| m6 (Minor) | **Fixed.** Stale `DeliveryDelegatedExecutor` doc rewritten (identity-bound `claim_specific`, no earliest-eligible leak); `enqueue` distinguishes duplicate vs store failure via a typed tx outcome instead of mapping every store error to `DuplicateOperation`. |

## Delta-audit-5 residuals (N1–N3)

| ID | Disposition |
|---|---|
| N1 (Major) | **Fixed.** Map-hit `abandon` no longer returns unconditional `true` on `ClaimLost`: release outcome is ignored, then the module record is inspected — `true` iff no claim remains held (mirrors map-miss). Test: `n1_maphit_stale_retire_refuses_and_preserves_intent` (stale-map retire refuses, intent/supersede preserved; current-holder retire succeeds). |
| N2 (Minor) | **Fixed.** `NotApplied` reconcile clears `user_actionable_code` alongside terminal provenance. Test: `n2_notapplied_reconcile_clears_user_actionable_provenance`. |
| N3 (Minor) | **Fixed/documented.** Migration backfills `last_claim_worker` from `claim_worker` for legacy rows; the NULL-`terminal_kind` exhausted fallback is commented at both decode sites as a legacy-only residue (present-but-bogus still fails loud). |

## Freeze disposition (delta-audit-6)

Freeze recommended for the **M4/M7 implementation and its
documented contracts only**. Downstream idempotency remains an
M6 integration responsibility — no server implementation or
conformance evidence exists in this repo; the registry
declaration is a host assertion until then (standing non-claim,
not a blocker for this freeze). Terminology note from audit-6:
for `ExecutorReport` binding, "live claim" means the claim is
present on the record for that worker (no lease-expiry comparison
in `reconcile_started`; reclaim + generation binding provide the
protection) — now stated at the binding site in code.

Standing non-claims unchanged (audit §11b/§11c): per-coordinator
registry revocation (deployment boundary), stable worker identity
for reattach, M6 downstream dedupe/retention and evidence
authenticity, test-code-only SQLite adapters, single-store
transfer simulation.
