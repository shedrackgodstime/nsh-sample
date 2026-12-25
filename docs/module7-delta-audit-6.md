# Module 7 Delta Re-Audit (audit-6) — B2/m2 Contract Reconciliation + N1/N2 Residuals

**Verdict: PASS (targeted scope).**

**Freeze recommendation: FREEZE for this scope** — i.e. freeze approval
covers the M4/M7 implementation and its documented contracts only (the
2F authority model as reconciled below, plus the areas audit-5 verified
and this audit does not re-litigate). Downstream idempotency remains an
M6 integration responsibility (no server implementation/conformance
exists in this repo); it is a standing non-claim, not a blocker for
this scope (§7).

Every enumerated point verifies in source and under adversarial
temporary probes: B2 (a–f), m2 (a–d), N1, N2, N3. No implementation
code was modified; all probes were temporary tests appended to the two
existing test modules, run, deleted, and the files restored
byte-for-byte (md5 §8).

Date: 2026-12-25. Scope: actual source only; the dispositions doc was
not trusted — it was not used as evidence for any disposition below.
Areas audit-5 verified (B1 persistence, M1 terminal provenance, M2
fail-loud codecs, M3 migration/ALTER, m1, m3, m4, m5, m6) are
explicitly out of scope and are not re-claimed here; audit-5's B2/m2
"verified" notes are superseded by the reconciliations audited here.

Files/lines cited: `delivery/mod.rs` (`delivery:N`),
`lifecycle/mod.rs` (`lifecycle:N`), `delivery/tests.rs`
(`delivery/tests.rs:N`), `lifecycle/tests.rs`
(`lifecycle/tests.rs:N`), durable adapter
`tests/durable_command_delivery.rs` (`durable:N`), composition adapter
`tests/composition_sqlite.rs` (`composition:N`).

## 1. Evidence runs (clean tree, probes removed)

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — 150 lib + all integration suites + doc-test |
| `cargo test -p app-model --features tokio-watch` | PASS — 152 lib + all suites |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary audit-6 probes | 16 probes: 16 pass, 0 fail-as-defect |

Env: `CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`.

## 2. B2 — completion evidence unfenced by claim token. VERIFIED (a–f)

### B2a. Attempt completion after release / reclaim-by-other lands. VERIFIED.

`attempt_inner` post-transport tx computes `fenced` (token equality,
`delivery:1140-1143`) but the completion branch (`delivery:1144-1174`)
never consults it: the only guards are `record.completed`
(`:1153-1156`, see B2c) and the certainty contradiction
(`:1158-1164`, see B2b). It then unconditionally completes —
`completed=true, terminal=None, user_actionable_code=None,
claim=None, certainty=CertainApplied, last_outcome_code=outcome.code()`
— and syncs (`:1166-1174`, returns `Completed`). Clearing `claim`
exactly removes a newer claimant's claim.

Probes: shipped
`b2_completion_evidence_unfenced_after_release_inside_transport`
(delivery/tests.rs:683-707, release-mid-flight → `Completed`);
`b2_stale_completion_clears_newer_claim_and_displaced_writes_do_not_mutate`
(:889-937, release + reclaim gen2 `op1#2` mid-flight → `Completed`,
gen2 claim cleared); delta probe
`probe_audit6_b2a_completion_after_reclaim_clears_gen2_responsibility_variant`
PASS with the second completion variant
(`AcceptedResponsibilityTransferred` → `Completed`, `claim=None`,
`CertainApplied`, `last_outcome_code=accepted_responsibility_transferred`,
`attempt_count=2`).

### B2b. Certainty contradiction still enforced on every evidence path. VERIFIED.

Attempt path: `delivery:1158-1164` — `CertainNotApplied` → returns
`StaleAttemptIgnored` before any mutation/sync. Probe
`probe_audit6_b2b_certainty_contradiction_all_evidence_paths` PASS:
mid-flight DownstreamStatus NotApplied reconcile lands, transport
returns `Applied` → `StaleAttemptIgnored`, record stays
`CertainNotApplied`, `!completed`, `last_outcome_code` still
`reconciled_not_applied`, terminal/UA/claim none.
`record_completion` unchanged: `delivery:1287-1297` rejects
`CertainNotApplied` with `ContradictoryCertainty` before mutation
(`:1299`); same probe asserts rejection + no mutation.
`reconcile_started` unchanged: `delivery:944-950` returns
`ContradictoryEvidence` for Applied/ResponsibilityTransferred on
`CertainNotApplied` (checked before the `NotUncertain` gate at
`:952-954`; probes use fresh `evidence_ref`s so the replay return at
`:941-942` does not mask it); same probe asserts rejection for both
outcomes + no mutation. No last-writer-wins on any path.

### B2c. Already-completed returns without mutation. VERIFIED.

Three guards, all before mutation/sync: attempt completion branch
`delivery:1153-1156` (`AlreadyCompleted`), attempt pre-send precheck
`delivery:1083-1084` (subsequent attempts, before transport at
`:1130`), `record_completion` `delivery:1284-1285`. Probe
`probe_audit6_b2c_already_completed_no_mutation_all_paths` PASS,
constructed so a mutation would be visible:
(1) mid-flight `record_completion(Applied)` lands inside transport,
transport then returns `AcceptedResponsibilityTransferred` →
`AlreadyCompleted`, and `last_outcome_code` stays `applied` (not
overwritten by the second finisher's different code);
(2) duplicate `record_completion(ResponsibilityTransferred)` →
`AlreadyCompleted`, code still `applied`;
(3) subsequent stale `attempt` → `AlreadyCompleted`, transport
verifiably not invoked (`Cell` flag), code still `applied`,
certainty/terminal/UA/claim unchanged. Note the completion-branch
ordering (`completed` before certainty, `:1153` before `:1158`)
means a hypothetical completed+`CertainNotApplied` row (unreachable
via coordinator writers) also returns without mutation.

### B2d. Stale non-completion writes remain claim-token fenced. VERIFIED.

Non-completion branch: `delivery:1177-1186` — `!fenced` →
`StaleAttemptIgnored` before `last_outcome_code`/disposition
(`:1187+`); a completed record's claim was cleared by completion, so
`fenced` is false there by construction (comment `:1177-1184`).
Pre-send fencing is also intact: token+lease precheck
`delivery:1086-1089` and mark-started tx token check
`delivery:1109-1110`. Probes:

- `probe_audit6_b2d_stale_noncompletion_each_variant_after_release_fenced`
  PASS for **each** variant (Progress, Retryable, Unknown, Terminal,
  UserActionable, DefinitivelyNotApplied): mid-flight release →
  `StaleAttemptIgnored`; terminal `None`, UA `None`,
  `next_attempt_at_ms` still `i64::MIN`, certainty still `Uncertain`,
  `last_outcome_code` still `abandoned_after_start` (i.e. the stale
  outcome's code was not even recorded).
- `probe_audit6_b2d_stale_noncompletion_after_reclaim_keeps_gen2`
  PASS: release + reclaim to gen2 mid-flight, stale Terminal →
  `StaleAttemptIgnored`, gen2 claim token intact.
- `probe_audit6_b2d_displaced_claimant_midflight_disposition_no_mutation`
  PASS: displaced gen2 claimant B in-flight while a completion lands
  mid-flight; B returns Terminal → `StaleAttemptIgnored`, completed
  record unmutated (`last_outcome_code=applied`, terminal none);
  B's subsequent attempt → `AlreadyCompleted`, transport not
  invoked, record unchanged (incl. `next_attempt_at_ms`).

### B2e. Shipped B2 tests genuine, with stated limits. VERIFIED.

- `b2_completion_evidence_unfenced_after_release_inside_transport`
  (delivery/tests.rs:683-707): asserts `Completed` + `completed` +
  `CertainApplied`. **Discriminating** for the unfencing invariant —
  re-adding a token fence in the completion branch yields
  `StaleAttemptIgnored` and fails. Limit: no `last_outcome_code`/
  claim asserts (delta probe fills).
- `b2_completion_does_not_overwrite_reconciled_not_applied`
  (:710-736): asserts the in-transport reconcile lands, then
  `StaleAttemptIgnored`, `CertainNotApplied`, `!completed`.
  **Discriminating** — removing the contradiction guard yields
  `Completed`/`CertainApplied` and fails. Limit: does not assert
  `last_outcome_code` unchanged (probe B2b fills).
- `b2_noncompletion_after_release_inside_transport_is_fenced`
  (:739-757): Retryable only; asserts `StaleAttemptIgnored`,
  terminal none, `next_attempt_at_ms` unchanged, `Uncertain`.
  **Discriminating for Retryable** — unfencing Retryable yields
  `RetryScheduled` + reschedule and fails. Limit: other
  non-completion variants untested there (probe B2d fills all six).
- `b2_stale_completion_clears_newer_claim_and_displaced_writes_do_not_mutate`
  (:889-937): asserts gen2 token, `Completed`, claim cleared,
  `CertainApplied`, `last_outcome_code=applied`, and displaced B's
  subsequent attempt `AlreadyCompleted` with transport not invoked
  and record unmutated. **Discriminating** for both halves (fencing
  the completion leaves gen2 intact and fails; invoking/mutating
  via B fails). Limit: B's subsequent attempt exercises the pre-send
  `AlreadyCompleted` precheck (`delivery:1083`), not the mid-flight
  completion branch or a mid-flight displaced disposition (probes
  B2c/B2d fill those).

### B2f. `last_claim_worker` is provenance only — no authority reads. VERIFIED.

Exhaustive `grep last_claim_worker` over `crates/` (23 hits, all
accounted for): field definition + provenance doc
(`delivery:139-144`), init `None` at enqueue (`delivery:552`) and
spine (`spine.rs:623`), the two claim stamps (`delivery:683`
claim_next, `:819` claim_specific), the m2 comment (`delivery:961`),
SQL codec/schema/migration in the two test adapters
(`durable:45,69,86,242,251,327,559`; `composition:62,80,97,626,635,711,733`),
one test-fixture init (`command_delivery_integration.rs:179`), one
test comment (`delivery/tests.rs:789`). No comparison, branch, or
decision in `src/` reads it; the only claim-authority reads are
`record.claim` worker/token (`delivery:964-967`, `:1140-1143`).
`release_claim` clears only `claim` (`delivery:899`), leaving the
stamp in place as provenance — which is precisely what makes the
m2 after-release probe (below) discriminating. Its exposure via the
public `StoredRecord` field is the intended inspect surface.

## 3. m2 — ExecutorReport binds only under the live claim. VERIFIED (a–d)

Binding code (`delivery:955-970`): source `ExecutorReport` binds iff
`record.claim` is present and its `worker_id` equals the reporting
worker; otherwise `SourceMismatch` — checked **before** generation
(`delivery:972-973`, `StaleEvidence`) and observation-time
(`delivery:975-978`) checks. Only the `ExecutorReport` variant is
gated; other sources fall through (§m2c).

### m2a. Live / wrong-worker / after-release / after-reclaim matrix. VERIFIED.

Probes (all PASS):

- `probe_audit6_m2a_live_wrong_worker_and_wrong_generation_discriminating`:
  wrong worker while live → `SourceMismatch` with record inspected
  still `Uncertain`/`!completed` (explicitly discriminating); live
  holder with wrong generation → `StaleEvidence`, still `Uncertain`;
  live holder + correct generation → `ReconciledCompleted`.
- `probe_audit6_m2a_after_release_any_worker_source_mismatch`:
  after started-release, former holder **and** arbitrary workers
  (w1/w2/w9) → `SourceMismatch`, still `Uncertain`/`!completed`.
  This is the provenance-not-authority discriminator: the former
  holder's identity still sits in `last_claim_worker` (stamped at
  claim, `delivery:683`; release does not clear it, `:899`), yet
  the report cannot land.
- `probe_audit6_m2a_reclaim_old_holder_and_new_holder_stale_generation`:
  after reclaim-by-other (gen2, `attempt_count=2`): old holder with
  gen1 → `SourceMismatch`; old holder with gen2 (correct generation,
  wrong worker) → `SourceMismatch` (worker binding precedes
  generation); new holder with stale gen1 → `StaleEvidence`
  (generation binding intact after reclaim); new holder with gen2 →
  lands (positive control). Record inspected `Uncertain` + gen2
  claim intact after each rejection.

Terminology boundary (recorded, not a finding against the enumerated
contract): as implemented, "holds the live claim" means the claim
field is present for that worker (`delivery:964-967`). `reconcile_started`
takes no `now_ms` and performs no `expires_at_ms` comparison
(`observed_at_ms` is checked only against `uncertain_since_ms`,
`:975-978`), so expiry-without-release/replacement is treated as
still-held until released or reclaimed. Every enumerated scenario
(live within lease, release, reclaim) behaves as specified.

### m2b. DownstreamStatus usable after release; NotApplied authority restriction intact. VERIFIED.

No claim condition applies to `DownstreamStatus` (only the
`ExecutorReport` branch at `delivery:955` is gated). Probe
`probe_audit6_m2b_downstream_after_release_applied_and_notapplied`
PASS: crash-started → released → DownstreamStatus Applied →
`ReconciledCompleted`; separate record → DownstreamStatus
NotApplied → `ReconciledNotApplied`, `CertainNotApplied`, claim
none. Restriction intact in the same probe: NotApplied via
`ExecutorReport` (even from the live holder) and via
`OperatorAssertion` → `Err(InvalidEvidence)` per the top guard
(`delivery:921-924`), record still `Uncertain`.

### m2c. OperatorAssertion path unchanged (operator-trust boundary). VERIFIED.

The gate matches only `EvidenceSource::ExecutorReport`
(`delivery:955`); per the authority matrix doc (`delivery:913-917`),
Applied/ResponsibilityTransferred accept any source. Probe
`probe_audit6_m2c_operator_assertion_no_live_claim_requirement`
PASS: OperatorAssertion Applied lands with **no live claim** (after
release) and while a foreign claim is live — no live-claim
requirement was imposed on it, and none removed. Its pre-existing
restriction is also unchanged: OperatorAssertion NotApplied →
`Err(InvalidEvidence)` (probe m2b), i.e. the operator-trust boundary
is exactly {any source for Applied/RT; DownstreamStatus only for
NotApplied}, subject to the shared generation/observation checks
(`delivery:972-978`).

### m2d. Shipped m2 test genuine, with stated limits. VERIFIED.

`m2_executor_report_requires_live_claim_of_reporting_worker`
(delivery/tests.rs:786-843): (i) wrong-worker-while-live →
`SourceMismatch` (:810-814) — discriminating for the binding (an
unbound report would land and fail it; the following holder-lands
step at :815-820 also fails if the wrong report had mutated the
record, since the record would no longer be `Uncertain`); (ii)
holder-after-recover lands, with recovered token asserted equal to
the original (:815-816); (iii) after-release former holder →
`SourceMismatch` with explicit post-inspection `Uncertain` +
`!completed` (:835-842) — discriminating against any
`last_claim_worker`-authority regression. Limits: no explicit
inspect immediately after the wrong-worker assertion (its message
claims "record still Uncertain" but discrimination is indirect via
step ii — probe m2a makes it explicit); no any-worker-after-release,
wrong-generation, or reclaim cases (probes m2a fill all three). The
core live-vs-after-release invariant is genuinely pinned.

## 4. N1 — map-hit stale abandon inspects the record. VERIFIED.

Fix shape (`lifecycle:528-553`): `abandon` is now one unified rule
for both branches — remove the mapped claim if any; if present,
`release_claim` is called with its outcome ignored except store
errors (`ClaimLost` included, `:540-543`); then inspect the module
record: `Some(rec) → rec.claim.is_none()`, `None → true`, `Err →
Store` (`:545-552`). No unconditional-`true` branch remains; this
matches the trait contract (`lifecycle:398-404`). Coordinator
refusal spot-checked in current source: `retire_delegation`
(`lifecycle:1547-1557`) ignores `recover_claim`'s result, then
`!executor.abandon(&record)?` → `ClaimConflict` before the
intent-clearing tx (`:1559-1575`) — so refusal on `false` holds
regardless of executor implementation (audit-5's probe result still
stands in code).

Probes (all PASS):

- `probe_audit6_n1_maphit_stale_abandon_false_and_retire_refuses`:
  exec1 map holds gen1 (lease 150), worker-2 reclaims gen2 after
  expiry → direct `abandon` on exec1 = `Ok(false)`;
  `retire_delegation(exec1)` → `ClaimConflict`, intent preserved,
  `supersede` remains blocked, gen2 claim token untouched; retire
  by current holder (worker-2 executor) succeeds, intent cleared,
  claim released.
- `probe_audit6_n1_maphit_release_succeeds_true_and_claimlost_completed_true`:
  (i) map-hit where release succeeds → `Ok(true)`, claim gone, map
  entry removed; (ii) map-hit where release returns `ClaimLost`
  because `record_completion` already cleared the claim →
  `Ok(true)` (true iff no claim held — the ClaimLost-as-released
  half of the fix).
- `probe_audit6_n1_mapmiss_held_no_claim_purged`: map-miss with
  claim held by other → `Ok(false)` + retire `ClaimConflict` +
  intent preserved; map-miss with no claim (holder released
  directly in the module) → `Ok(true)` + retire succeeds;
  map-miss purged (completed + purged) → `Ok(true)` + retire
  succeeds.

Shipped test `n1_maphit_stale_retire_refuses_and_preserves_intent`
(lifecycle/tests.rs:2199-2265) is **genuine**: exec1 claims gen1
with a short lease and its map entry survives (:2226-2233), gen2
reclaim token asserted (:2237-2238), then retire-via-exec1
`ClaimConflict` + intent preserved + supersede blocked + gen2
untouched (:2241-2249), holder retire succeeds (:2253-2264). It
exercises the map-hit branch specifically and would fail (retire
`Ok`, intent cleared) under the audit-5 unconditional-true defect.
Limit: it asserts `abandon` only through its retire consequence;
the direct `abandon == Ok(false)` return is pinned by the probe
above.

## 5. N2 — NotApplied reconcile clears UA provenance. VERIFIED.

Source: NotApplied branch (`delivery:1001-1010`) clears `claim`
(`:1002`), `terminal` (`:1003`), and `user_actionable_code`
(`:1004`), sets `CertainNotApplied`. Applied branch already cleared
UA (`delivery:989`) — confirmed unchanged.

Probes: `probe_audit6_n2_notapplied_reconcile_clears_user_actionable_provenance`
PASS (UA outcome → NotApplied: UA `Some("need")` before → `None`
after, terminal/claim none, `CertainNotApplied`,
`last_outcome_code=reconciled_not_applied`; live-claim crash →
NotApplied: claim cleared; UA → Applied: UA cleared, completed,
`CertainApplied` — consistency with the Applied branch verified);
`probe_audit6_n2_terminal_then_notapplied_clears_terminal` PASS
(transport-Terminal → NotApplied: terminal `Some` before → `None`
after).

Shipped test `n2_notapplied_reconcile_clears_user_actionable_provenance`
(delivery/tests.rs:863-886) is **genuine** for the N2 invariant:
asserts UA present pre-reconcile (:870), `ReconciledNotApplied`
(:881), `CertainNotApplied` (:883), UA `None` (:884) — omitting the
`:1004` clear fails it. Limits: its terminal assertion (:885) is
non-discriminating (terminal already `None` after a UA outcome) and
claim was already cleared by the UA outcome; the two delta probes
above discriminate terminal-clearing and live-claim-clearing
separately (source `:1002-1004` covers all three in one branch).

## 6. N3 — migration backfill + NULL terminal_kind fallback. VERIFIED (quick, source only).

Backfill: both adapters carry the identical statement inside their
`user_version < 3` batch —
`UPDATE delivery_records SET last_claim_worker=claim_worker WHERE claim_worker IS NOT NULL AND last_claim_worker IS NULL`
(`durable:86`, batch `:80-89`; `composition:97`, batch `:91-100`) —
alongside the terminal_kind backfill from `terminal_exhausted`
(`durable:84`, `composition:95`).

NULL-only fallback: both decoders map present kinds (`budget`/
`transport`/`definitive`), return `Err(InvalidQuery)` on
`Some(_)` unknown (`durable:169`; `composition:553`), and apply the
`exhausted` fallback **only** in the `None` (NULL) arm
(`durable:170-187`; `composition:554-571`), with the legacy-only
comment at both sites (`durable:171-177`; `composition:555-561`).
Present-but-bogus still fails loud before the fallback can apply.
No exhaustive re-probe performed, per scope.

## 7. Agreement with the 2F authority model; freeze framing

The corrected implementation matches the agreed 2F authority model
on every element in scope:

| Element | Match | Evidence |
|---|---|---|
| Completion evidence unfenced by claim token; only certainty contradiction fences | YES | `delivery:1144-1174` (no `fenced` consult), `:1158-1164`; `record_completion` `:1284-1297` |
| Already-completed is idempotent, no mutation | YES | `delivery:1153-1156`, `:1083-1084`, `:1284-1285`; probe B2c |
| Non-completion dispositions remain claim-token fenced | YES | `delivery:1177-1186`; probe B2d (all variants) |
| ExecutorReport binds only while reporter holds the live claim; `last_claim_worker` provenance only | YES (under the implemented claim-present reading, §m2a note) | `delivery:955-970` + generation `:972-973`; grep §B2f |
| DownstreamStatus remains usable after release/expiration | YES | no claim gate on that source, `delivery:955` branch; probe m2b |
| OperatorAssertion unchanged operator-trust boundary (any source for Applied/RT; DownstreamStatus only for NotApplied) | YES | `delivery:913-924`, `:955`; probes m2b/m2c |

**Freeze recommendation: PASS — freeze the M4/M7 implementation and
its documented contracts for this targeted scope.** Audit-5's
withholding reasons (N1 Major, N2 Minor) are fixed and
probe-verified; the B2/m2 contract reconciliations are implemented
as agreed and their shipped regression tests are genuine for their
core invariants (limits above are coverage extensions the delta
probes fill, not defects). Optional follow-up (non-blocking): fold
the probe-only scenarios (all non-completion variants; m2 reclaim
matrix; direct `abandon` returns; terminal-claim clearing) into
shipped tests.

Standing non-claim (unchanged, non-blocking for this scope): this
freeze covers the M4/M7 implementation and its documented contracts
only. Downstream idempotency underpinning idempotent reclaim and
completion-evidence authenticity/freshness remains an **M6
integration responsibility** — no server implementation or
conformance harness exists in this repo, so no claim is made or
implied here about downstream deduplication/retention behaviour.
Areas outside this audit's scope (audit-5 §6(b)/(c) host/M6
preconditions) are likewise not re-verified or re-claimed.

## 8. Restoration statement

Probes (16) were appended to `crates/app-model/src/delivery/tests.rs`
(13) and `crates/app-model/src/lifecycle/tests.rs` (3), run (16/16
pass), and both files restored from pre-probe copies; md5s match
pre-probe values exactly (`7fc24e1255df55dd0afa8f6d79715b24`,
`e376be1f6136ea3245a495fe634f7f31`), `grep probe_audit6` over
`crates/app-model/src/` finds no residue, and temporary backups were
deleted. Implementation files were never touched (md5
`delivery/mod.rs` `1b8ca72e84c48d2ba8a259d4b049630e`, `lifecycle/mod.rs`
`2d292b3c93e815d0a124312063620915`, identical before/after probing).
No other docs were modified; nothing was committed. This file is the
sole addition.
