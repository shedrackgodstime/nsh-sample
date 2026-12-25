# Module 7 Delta Re-Audit (audit-5) — Repairs to Final Audit (FAIL)

**Verdict: CONDITIONAL PASS (core tier), freeze withheld.**

**Freeze recommendation: DO NOT FREEZE yet.** Every final-audit
finding B1, B2, M1–M3 and minors m1–m3, m5, m6 verify genuinely
fixed in source (probes below), and M4's headline scenario is
fixed. One residual Major (N1) remains in the exact M4 invariant:
the *map-hit* branch of the real executor's `abandon` still
returns `true` unconditionally when `release_claim` reports
`ClaimLost`, so retire by a stale-map executor clears the intent
while another worker's reclaimed claim is live. One Minor (N2):
NotApplied reconcile leaves `user_actionable_code` provenance.
Both are small, well-localized fixes; with N1 fixed (and N2
fixed or dispositioned) this tree is freeze-ready for the core
tier subject to the standing non-claims in §11. No implementation
code was modified; all probes were temporary public-API tests,
appended, run, deleted, and the four touched test files restored
byte-for-byte (md5 §12).

Date: 2026-12-25. Scope: actual source only; the dispositions doc
was used solely as a checklist of claims to falsify.

Files/lines cited post-restore: `delivery/mod.rs` (`delivery:N`),
`lifecycle/mod.rs` (`lifecycle:N`), `composition/spine.rs`
(`spine.rs:N`), durable adapter `tests/durable_command_delivery.rs`
(`durable:N`), composition adapter `tests/composition_sqlite.rs`
(`composition:N`).

## 1. Evidence runs (clean tree, probes removed)

| Command | Result |
|---|---|
| `cargo test -p app-model` | PASS — 147 lib + all integration suites |
| `cargo test -p app-model --features tokio-watch` | PASS — 149 lib + all suites |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary delta probes (public API) | 23 probes: 21 pass, 2 fail-as-defect (N1, N2) |

Env: `CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`.

## 2. Per-finding dispositions

| ID | Disposition |
|---|---|
| B1 | **Verified fixed** (both adapters, all write paths) |
| B2 | **Verified fixed** |
| M1 | **Verified fixed** except UA provenance (→ N2, Minor) |
| M2 | **Verified fixed** for present-but-bogus values; NULL-`terminal_kind` legacy fallback remains by design (Minor note N3) |
| M3 | **Verified fixed** incl. ALTER path probed on both adapters |
| M4 | **Mostly fixed; residual Major N1** in map-hit stale-claim branch |
| m1 | **Verified fixed** for started/Uncertain; never-started live-claim lease semantics remain (documented below) |
| m2 | **Verified fixed** (shipped wrong-worker assertion is non-discriminating; probe fills it) |
| m3 | **Verified documented non-claim** |
| m4 | **Verified documented non-claim**, fail-closed probed via spine |
| m5 | **Verified fixed** (intent-tx revalidation probed deterministically) |
| m6 | **Verified fixed** (doc + enqueue error mapping probed) |

### B1 — persistence of the certainty axis. VERIFIED.

Both `replace` UPDATEs now bind all 27 columns incl.
`claim_started=?21 … terminal_kind=?26, last_claim_worker=?27`:
durable `DelivTx::replace` (`durable:544-561`, SQL at `:553`) and
composition `replace_record` (`composition:719-735`, SQL at
`:727`), the single helper behind both call sites
`SqlTx::delivery_replace` (`composition:293-295`, spine tx path)
and `SqlDelivTx::replace` (`composition:492-494`). INSERTs share
`record_params` (27 params, `durable:325-333`,
`composition:709-717`). Exhaustive write-path check: `grep
delivery_records` in `crates/app-model/src` hits only spine reads;
in both adapters the only `UPDATE/INSERT/DELETE delivery_records`
outside migration/test-corruption are `insert_record`,
the two replaces above, and scope-guarded whole-row `remove`
(`durable:563-574`, `composition:737-747`) — delete+insert purge
semantics, no partial-column path. Migration is the only other
writer (§M3).

Probes: durable shipped tests (`durable:989-1044`) assert
started+certainty+`uncertain_since_ms` through crash/reopen,
Retain gate after expiry, definitive kind+certainty surviving
reopen and blocking `record_completion`; composition shipped test
(`composition:2266-2301`) asserts raw `claim_started=1,
external_certainty='uncertain'` after replace+reopen. Delta
probe `probe_delta_b1_evidence_and_worker_survive_replace_and_reopen`
PASS: `last_reconcile_evidence_ref` (StillUncertain reconcile)
and `last_claim_worker` (after started release) survive
replace+reopen, and ExecutorReport reconcile then lands.
Caveat (pre-existing encoding, not B1): `claim_started` is encoded
from the live claim (`record_params`, `durable:300`), so it reads
0 once the claim is cleared; the certainty axis (Uncertain)
retains the guarantee in that state, as designed.

### B2 — attempt completion fencing. VERIFIED.

`attempt_inner` (`delivery:1125-1165`) computes one `fenced`
(token equality) and applies it uniformly: completion branch
checks `CertainNotApplied` contradiction (`:1130-1138`) and
`!fenced && !completed → StaleAttemptIgnored` (`:1139-1143`)
*before* recording; non-completion branch checks `!fenced`
(`:1160-1165`) before any disposition. Shipped tests
(`delivery/tests.rs:683-752`) cover release-mid-flight for
Applied and Retryable. Delta probes PASS:
`probe_delta_b2_terminal_and_useractionable_after_release_fenced`
(Terminal and UserActionable outcomes after mid-flight release →
`StaleAttemptIgnored`, no terminal/UA recorded),
`probe_delta_b2_stale_applied_after_reclaim_by_other_fenced`
(mid-flight reclaim to gen2 by w2, stale Applied fenced, gen2
claim intact), `probe_delta_b2_already_completed_idempotence`
(mid-flight `record_completion`, then stale Applied →
`AlreadyCompleted`; second attempt on completed record →
`AlreadyCompleted` with transport verifiably not invoked).
AlreadyCompleted idempotence is not broken by fencing.
Residual note: the completion-branch contradiction guard is
`certainty == CertainNotApplied && !completed`; a hypothetical
completed+CertainNotApplied row (unreachable via coordinator
writes, which always set certainty+completed together) would
rewrite `last_outcome_code`. Corruption-only, not reachable.

### M1 — one evidence hierarchy. VERIFIED (terminal provenance); N2 Minor (UA provenance).

`grep exhausted` in `delivery/mod.rs` decision paths: only
construction sites (`:627, :658, :794, :1191, :1204, :1213`); no
decision reads `.exhausted`. Reconcile contradiction is
certainty-keyed (`delivery:936-946`); `record_completion` keys on
certainty (`:1266-1277`) with the same semantics (transport-
terminal = Uncertain ⇒ evidence accepted on both paths).
NotApplied reconcile now clears terminal provenance
(`delivery:989`). Delta probe
`probe_delta_m1_budget_terminal_and_notapplied_clears_terminal`
PASS: budget-terminal reconcile Applied → `ReconciledCompleted`;
NotApplied on a transport-terminal record leaves `terminal=None,
certainty=CertainNotApplied`.

**N2 (Minor, probe-confirmed):** the same NotApplied branch does
not clear `user_actionable_code` (`delivery:987-993`; Applied
branch does, `:975`). Probe
`probe_delta_m1_notapplied_after_useractionable_clears_ua` FAIL:
record ends `certainty=CertainNotApplied,
user_actionable_code=Some("need")`. Consequences are bounded —
claim paths filter on UA, so the record stays unclaimable until
`resume_after_user_action` (which clears UA regardless of
certainty, `delivery:1297-1319`), and the delegated executor maps
it `UserActionable` — but certainty and UA provenance disagree,
the mirror of the stale-terminal defect M1 originally flagged.
Fix: clear `user_actionable_code` in the NotApplied branch.

### M2 — codecs fail loud. VERIFIED for present-but-bogus values.

Both decoders: unknown certainty → `Err(InvalidQuery)`
(`durable:227-233`, `composition:611-617`); present-but-unknown
`terminal_kind` → `Err` (`durable:164-168`, `composition:552`);
malformed `idem:` (missing `@version`, unparseable version) and
unknown `started_reclaim` strings → `Err` (`durable:194-206`,
`composition:578-590`). Both `records()` collect with `expect`
— no `filter_map(Result::ok)` remains on any delivery read
(`durable:526-538`; `composition:476-488` and `:279-291`).
Remaining `filter_map(Result::ok)` sites are non-delivery tables
(sections snapshot `composition:384`, test-fixture kv reads,
lifecycle_sqlite work-id listing) — other-table behavior
unchanged, as required. Delta probes PASS on both adapters:
unknown certainty / bogus `terminal_kind` / malformed
`started_reclaim` panic on `inspect`; corrupt-row `claim_next`
and `enqueue` (duplicate detection) panic on durable and the
row is afterwards verified raw-unchanged (count 1,
`external_certainty='bogus'`) — not dropped, not rewritten
(`probe_delta_m2_corrupt_row_panics_claim_and_enqueue_and_not_rewritten`,
composition twin). Note: on the composition adapter a
namespace-scope `claim_next` surfaces typed `ScopeStale` from the
in-tx guard before rows are read — fail-closed (typed Err, no
claim, no write), observed during probing; with the guard
satisfied (background scope) the decode panic fires.

**N3 (Minor, code-verified):** `terminal_kind IS NULL` with a
terminal code still decodes via the `exhausted` fallback
(`durable:169-182`, `composition:553-566`). Present-but-bogus
fails loud as specified; NULL only arises from pre-v3 rows
(migration backfills kinds at open, §M3) or hand corruption of a
v3 row. Acceptable as the documented legacy path, but the
fallback means the "no exhausted proxy" property is now
load-bearing on migration having run — worth a comment-level
acknowledgment at both decode sites (partially present).

### M3 — migration. VERIFIED incl. ALTER probe on both adapters.

Ordering in both opens: `SCHEMA` (`CREATE TABLE IF NOT EXISTS`)
→ ALTER loop → `user_version<3` batch with loud `expect` (no
`let _`): durable `SharedSqlStore::open` (`durable:59-90`, ALTER
`:62-76`, batch `:80-88`); composition `reopen()`
(`composition:65-103`, ALTER `:73-87`, batch `:91-99`), and
`SqlStore::open` routes through `reopen()` (`composition:131-138`)
as does every transact (`:339, :409`) — so the ALTER/migration
runs on the connection actually used, in the right order.
ALTER errors other than duplicate-column panic loud
(`durable:74`, `composition:85`).

Backfill SQL (identical both adapters): completed→
certain_applied; non-exhausted terminal attempted→uncertain;
attempted with UA-or-terminal→uncertain (covers user-actionable
and budget-terminal attempted rows); kind backfill from
exhausted where NULL; live claim→started+uncertain;
counted-no-outcome (no claim, no terminal, no UA, attempted)→
uncertain. Probe `probe_delta_m3_old_schema_alter_upgrades`
(durable) and twin (composition) PASS: hand-created 20-column
pre-certainty tables (user_version 2 / 1) with live-claim,
counted, UA, and never-claimed rows upgrade via ALTER+migration
correctly; shipped tests cover UA+budget on both adapters
(`durable:1085-1111`, `composition:2321-2351`) and the legacy
transport-terminal re-run (`composition:2224-2249`). Classes
checked: live claim ✓, counted-no-outcome ✓, transport-terminal
✓, budget-terminal ✓, user-actionable ✓, completed ✓,
never-claimed ✓. Edge: budget-terminal with `attempt_count=0`
stays NotStarted — semantically accurate (never started).

### M4 — retire_delegation honesty. MOSTLY FIXED; residual Major N1.

Fixed core: trait contract now `abandon -> Result<bool>`
(`lifecycle:398-405`); map-miss branch inspects the module
record and returns `rec.claim.is_none()` for any worker
(`lifecycle:536-551`); coordinator refuses and preserves intent
on `false` regardless of executor implementation
(`lifecycle:1543-1553`) — delta probe
`probe_delta_m4_coordinator_refuses_when_abandon_false` PASS
(custom executor returning `false` ⇒ `ClaimConflict`, intent
preserved), so shipped `FakeExecutor` stubs returning `Ok(true)`
(`lifecycle/tests.rs:519`) no longer mask a coordinator-side
hole. Shipped real-executor test
`m4_retire_by_rebuilt_different_worker_refuses_and_preserves_intent`
(`lifecycle/tests.rs:2138-2196`) is genuine against the real
adapter. Delta probes PASS: same-worker rebuilt retire succeeds
(recover reattaches, release refunds, intent clears);
expired-claim retire (rebuilt executor after lease expiry)
refuses with intent preserved — safe, though undocumented as an
expiry semantic at the retire site (the original holder's
map-hit executor can still release: `release_claim` is
token-bound, not lease-bound, `delivery:887`); purged-record
retire succeeds.

**N1 (Major, probe-confirmed): map-hit stale retire.** The
map-hit branch ignores the release outcome:
`release_claim(...).map(|_| true)` (`lifecycle:530-535`). When
the claim in the executor's map is stale — reclaimed by another
worker after lease expiry — `release_claim` returns `ClaimLost`
(token mismatch) and the branch still reports `true`; retire
then clears the intent and unblocks `supersede` while worker-2's
live claim stands. Probe
`probe_delta_m4_maphit_stale_claim_retire_must_not_clear` FAIL:
exec1 (map holds gen1) → w2 reclaims gen2 → `retire(exec1)`
returns Ok and clears intent (asserted Err/preserved). This
violates the trait's own contract (`lifecycle:399-404`: false
when a claim remains held by another) in the branch the repair
left untouched, and reopens the original M4 consequence class
(intent cleared + supersede unblocked under a live foreign
claim) through a narrower interleaving (stale *surviving*
executor + post-expiry reclaim, instead of a rebuilt executor).
Fix: in the map-hit branch, after release, inspect the record
(`claim.is_none()` ⇒ true, mirroring map-miss) — `ClaimLost`
from completion/terminal then still reports true, `ClaimLost`
with a foreign live claim reports false.

### m1 — same-worker claim return gate. VERIFIED with documented lease semantics.

`claim_specific` now gates the same-worker live return on
retained-uncertain under the caller's snapshot
(`delivery:747-756`); shipped test covers started+revoked
(`delivery/tests.rs:817-831`). Delta probe
`probe_delta_m1_never_started_live_claim_after_revocation`
PASS-as-observation: a *never-started* live claim
(`certainty=NotStarted`) is still returned to the same worker
after revocation — the gate keys on Uncertain, so pre-revocation
lease possession completes its first attempt under lease
semantics. This matches the repaired code's intent (no certainty
risk yet: nothing has been sent), but the coordinator doc at
`delivery:437-442` ("fails closed" per-coordinator) should carry
the qualification explicitly. Minor documentation residue only.

### m2 — ExecutorReport binding. VERIFIED.

Binding is current-claim OR (`claim.is_none()` AND
`last_claim_worker` match) (`delivery:947-956`);
`last_claim_worker` is stamped at every claim (`:675, :811`) and
persisted as column 27 (`durable:553`, `composition:727`).
Shipped test (`delivery/tests.rs:781-814`) proves the
after-release success path but its wrong-worker assertion runs
post-resolution (`NotUncertain` precedes source binding — the
test comment admits this), so it does not discriminate the
wrong-worker refusal. Delta probe
`probe_delta_m2_executor_report_wrong_worker_and_generation_binding`
PASS and discriminating: wrong worker after release →
`SourceMismatch`; old gen1/w1 report after reclaim-by-w2 (gen2)
→ `SourceMismatch`; current worker w2 with stale gen1 →
`StaleEvidence` (generation binding intact after reclaim).
Released-then-reclaimed-by-other generation binding holds.
Availability note (Minor, code-verified): legacy rows migrated
from pre-column-27 schemas have `last_claim_worker=NULL`; after
their claim is released, ExecutorReport is `SourceMismatch`
(fail-closed, safe-side). Migration does not backfill it from
`claim_worker` (`durable:81-86`) — acceptable fail-closed
residue, worth noting beside N3.

### m3 — record_completion freshness. VERIFIED documented non-claim.

Doc at `delivery:1237-1242` states the host/M6 freshness
obligation and the attempt-current-evidence requirement. No
signature change (accepted disposition). Stays in §11(c).

### m4 — spine registry non-claim. VERIFIED documented + probed fail-closed.

Both sites carry the non-claim: spine enqueue always
`RetainUncertain` (`spine.rs:605-612`) and `claim_next_guarded`
builds an empty-declaration coordinator (`spine.rs:701-708`);
`grep with_started_reclaim_declarations` in `composition/`
finds no plumbing. Delta probe
`probe_delta_m4_spine_fail_closed_no_registry` PASS via the
public spine: enqueue ⇒ raw `started_reclaim='retain'`;
claim+crash via `attempt_guarded`; after lease expiry
`claim_next_guarded` returns `None` — fail-closed confirmed,
no bypass. Stays a non-claim (§11b).

### m5 — intent-tx revalidation. VERIFIED.

Intent tx revalidates state/periodic/waiting/
declaration-generation/existing-intent before stamping
(`lifecycle:1741-1773`); abandon-on-final-failure passes the
freshest record (`lifecycle:1879-1884`). Delta probe
`probe_delta_m5_intent_tx_revalidates_terminal` PASS and
deterministic: a test executor terminalizes the work inside
`intent_policy` (between prechecks and intent tx) ⇒
`claim_delegated` returns `ClaimConflict`, no intent is stamped
(`delegated_operation_id` remains None), and `executor.claim`
is never invoked. Scope/validity/deps remain final-tx-only
rechecks (as dispositioned); bounded by final-tx rejection.

### m6 — stale doc + enqueue error mapping. VERIFIED.

Executor doc rewritten identity-bound (`lifecycle:433-435`).
Enqueue distinguishes typed tx outcomes (`delivery:522-555`):
duplicate → `DuplicateOperation`, store failure → `Store`.
Delta probe `probe_delta_m6_enqueue_duplicate_vs_store_failure`
PASS on FakeStore (duplicate vs `fail_next`).

## 3. New defects

- **N1 (Major)** — M4 map-hit stale retire clears intent under a
  foreign live claim. `lifecycle:530-535`. Probe-confirmed.
  §2.M4. This is the sole reason freeze is withheld.
- **N2 (Minor)** — NotApplied reconcile leaves
  `user_actionable_code`. `delivery:987-993`. Probe-confirmed.
- **N3 (Minor, code-verified)** — NULL `terminal_kind` fallback
  via `exhausted` survives for v3 rows (`durable:169-182`,
  `composition:553-566`); legacy `last_claim_worker` NULL after
  migration makes post-release ExecutorReport fail-closed
  unavailable. Both safe-side; document or backfill.

No other new defects surfaced. In particular: no remaining
`exhausted`-keyed decisions, no silent delivery-row dropping,
no un-migrated row class, no second write path bypassing the
27-column replace.

## 4. Shipped-test discrimination (spot-checked by assertion reading + probes)

Genuine for their invariants: durable B1 pair (`durable:989,
1020` — started/certainty/kind asserted pre- and post-reopen,
gate + contradiction), composition B1 raw-column assert
(`composition:2266`), durable M2 pair (`durable:1047, 1065`),
comp M2 (`composition:2304`), M3 UA/budget both adapters, legacy
transport migration (`composition:2224`), B2 trio
(`delivery/tests.rs:683-752`), M1 reconcile-after-terminal
(`:755-778`), m1 revoked-live-return (`:817-831`), real-adapter
M4 retire test (`lifecycle/tests.rs:2138`). Weak spots found:
m2 wrong-worker assertion is post-resolution `NotUncertain`
(non-discriminating — delta probe fills); migration shipped
tests cover UA/budget/transport but not the ALTER old-schema
path or live/counted/completed/never classes (delta probes
fill); no shipped test exercises map-hit stale retire (the gap
N1 lived in) or Terminal/UA mid-flight fencing (delta probes
fill). Mutation testing was not performed (per instructions);
discrimination argued from assertion paths and counter-probes
with opposite expectations held throughout.

## 5. Probe inventory (23 temporary, all deleted)

Delivery (8): B2 Terminal/UA-after-release ✓, B2
stale-after-reclaim ✓, B2 AlreadyCompleted ✓, M1
budget+NotApplied-clears-terminal ✓, M1 UA-clears ✗=N2, m2
wrong-worker/generation ✓, m1 never-started observation ✓,
m6 enqueue mapping ✓. Lifecycle (6): M4 same-worker-rebuilt ✓,
M4 expired-refuses ✓, M4 map-hit-stale ✗=N1, M4 purged ✓, M4
abandon-false-coordinator ✓, m5 intent-tx-terminal ✓. Durable
(4): B1 evidence/worker ✓, M2 corrupt claim/enqueue ✓, M2
malformed-idem ✓, M3 old-schema ALTER ✓. Composition (5): M2
bogus-kind ✓, M2 malformed-reclaim ✓, M3 old-schema ALTER ✓,
M2 corrupt-not-rewritten ✓, m4 spine fail-closed ✓.
(Two composition probes initially used namespace scope and hit
the typed scope guard before decode — probe artifacts, corrected
to background scope and re-run PASS; the guard-first ordering
itself is recorded in §2.M2.)

## 6. Standing non-claims (unchanged from final audit §11, separated)

### (a) Defects to fix before freeze
N1 (Major, M4 residual), N2 (Minor). N3 document-or-backfill.

### (b) Documented deployment/host preconditions
Per-coordinator registry revocation (with the m1 never-started
lease qualification, §2.m1); stable worker identity for
reattach — retire must run with the claiming worker's executor
(or that executor still alive with a current map) or after the
module claim is released/resolved; hosts driving
`DeliveryDelegatedExecutor` directly bypass `claim_delegated`'s
intent protocol at their own risk (M4 gate still applies);
purged-record `Pending`/Waiting(UncertainOutcome) park with no
API exit except completion evidence via `sync_delegated`
(pre-existing, documented at `lifecycle:427-431`); spine has no
started-reclaim registry (m4 non-claim, probed fail-closed);
test-code-only SQLite adapters (M10), single-store transfer
simulation, M8/M9 deferrals.

### (c) External M6 dependencies
Downstream dedupe/retention underpinning idempotent reclaim;
evidence authenticity/freshness/evidence_ref uniqueness and
DownstreamStatus authority authentication (incl. m3
`record_completion` freshness non-claim); completion-evidence
semantics asserted by adapter/transport classification outside
this crate.

## 7. Freeze recommendation

**CONDITIONAL PASS (core tier) — DO NOT FREEZE until N1 is
fixed** (map-hit abandon must inspect the record after release,
mirroring map-miss) and N2 is fixed or formally dispositioned.
B1, B2, M1 (terminal), M2 (present-bogus), M3 (incl. ALTER),
m1/m2/m5/m6 are genuinely repaired in source and probe-verified;
the repairs are not cosmetic and the shipped regression tests
are largely discriminating. After the N1/N2 fixes plus one
shipped regression test each (map-hit stale retire; UA-clearing
NotApplied reconcile), a paperwork re-check — not a full
re-audit — should suffice for core-tier freeze, with §6(b)/(c)
carried as standing non-claims.

## 8. Restoration statement

Probes were appended to `crates/app-model/src/delivery/tests.rs`,
`crates/app-model/src/lifecycle/tests.rs`,
`crates/app-model/tests/durable_command_delivery.rs`,
`crates/app-model/tests/composition_sqlite.rs`, run, and the
files restored from pre-probe copies; md5s match pre-probe
values exactly (`025c7a08…`, `39acc15f…`, `f7b29355…`,
`f4e03f7d…`), and `grep probe_delta` finds no residue. Temporary
backups deleted. No implementation code and no other docs were
modified; nothing was committed. This file is the sole addition.
