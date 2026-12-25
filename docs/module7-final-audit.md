# Module 7 (M4 delivery claim contract + M7 lifecycle) — Final Source-Level Audit

**Verdict: FAIL.**

**Freeze recommendation: DO NOT FREEZE (core tier withheld).** The
in-memory coordinator logic is largely sound and most Review-2F
mechanisms verified clean in source and by probe. But the only two
durable (SQLite) adapters in the repository silently drop the entire
certainty axis on every `replace`: `claim_started`,
`external_certainty`, `uncertain_since_ms`,
`last_reconcile_evidence_ref`, `started_reclaim` and `terminal_kind`
are written by `INSERT` and never updated by `UPDATE`. After any
started attempt on either durable adapter, the stored row reads
`started=false, certainty=NotStarted`, so the Retain-uncertain gate —
the central guarantee of this module — is bypassed on the next claim
after lease expiry, and a `DefinitivelyNotApplied` outcome decodes a
restart later as plain `TransportTerminal`/`NotStarted`. This was
proven by temporary public-API probes on both adapters (Section 9),
not inferred. A secondary Major: the completion branch of
`attempt_inner` ignores claim fencing and the
`CertainNotApplied` contradiction rule that both other evidence
paths enforce. No implementation code was modified by this audit;
all probes were appended, run, and deleted, and the four touched
test files were restored byte-for-byte (md5 in Section 11).

Date: 2026-12-25. Scope: actual source only — repair reports and
prior dispositions were not relied upon.

- `crates/app-model/src/delivery/mod.rs` (1,309 lines; `delivery/mod.rs:N`)
- `crates/app-model/src/lifecycle/mod.rs` (3,238 lines; `lifecycle/mod.rs:N`)
- `crates/app-model/src/composition/spine.rs` (876 lines; `spine.rs:N`)
- Durable adapters: `crates/app-model/tests/durable_command_delivery.rs`
  (`durable:N`), `crates/app-model/tests/composition_sqlite.rs` (`composition:N`)
- Normative: `docs/client-lifecycle-contract.md` rev. 5,
  `docs/client-server-truth-contract.md` (M6),
  `docs/composition-contract.md` (M5 boundaries)

## 1. Evidence runs

All in `nsh-sample/` with
`CARGO_TARGET_DIR=/data/data/com.termux/files/usr/tmp/opencode/ln-target RUSTC_WRAPPER=`:

| Command | Result (clean tree, probes removed) |
|---|---|
| `cargo test -p app-model` | PASS — 140 lib tests, all integration suites green |
| `cargo test -p app-model --features tokio-watch` | PASS — 142 lib tests, all suites green |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]`, unrelated) |
| Temporary probes (public API, appended then deleted) | 21 probes: 10 pass, 11 fail-as-defect/observation (Section 9) |

The shipped suite being green is itself part of the finding: no
shipped durable-adapter test asserts certainty/started/kind after a
`replace` or reopen, so the adapter defect in §3 is invisible to CI.

## 2. Summary of findings

| ID | Sev | Finding |
|---|---|---|
| B1 | **Blocking** | Both SQLite adapters' `replace` omits columns 21–26 (started/certainty/uncertain_since/evidence_ref/started_reclaim/terminal_kind). Started+uncertain state does not persist; Retain gate bypassed after expiry on durable adapters; definitive-non-application provenance lost. §3/§4 |
| B2 | Major | `attempt_inner` completion branch (`delivery/mod.rs:1101-1116`) ignores claim fencing and `CertainNotApplied`: released-claim and reconciled-not-applied in-flight `Applied` completions overwrite both. §6 |
| M1 | Major | `reconcile_started` terminal-contradiction keyed on `!terminal.exhausted` (`delivery/mod.rs:930-934`) — exhausted used as terminal-kind proxy; inconsistent with `record_completion`, which accepts `Applied` after transport-terminal. §6 |
| M2 | Major | Unknown enum values in both durable codecs do not fail loud: unknown certainty silently drops the row (`filter_map(Result::ok)`), unknown `terminal_kind` silently falls back via `exhausted`, malformed `idem:` policies silently downgrade/drop. §5 |
| M3 | Major | Migration: attempted user-actionable rows (and, by the same SQL, budget-terminal rows) migrate to `NotStarted`. Migration errors swallowed (`let _`). No `ALTER` path for pre-existing tables lacking the new columns. §5 |
| M4 | Major | `retire_delegation` by a rebuilt executor with a different worker silently no-ops the release yet clears the intent and unblocks `supersede` while the M4 claim is still live. §7 |
| m1 | Minor | `claim_specific` same-worker live-claim shortcut precedes the certainty/registry gate (`delivery/mod.rs:730-754`): a revoked declaration does not gate the return of a live claim (execution remains blocked by the started marker in `attempt`). §4 |
| m2 | Minor | `ExecutorReport` reconcile requires the *current* claim (`delivery/mod.rs:921-929`): after started-release or a recorded non-completion outcome (claim cleared), executor evidence always yields `SourceMismatch`. Fail-closed availability defect. §6 |
| m3 | Minor | `record_completion` has no generation/worker/evidence-ref binding (`delivery/mod.rs:1196-1247`): a stale pre-reclaim ack lands on a reclaimed claim. API-shape (host/M6 must bind freshness). §6 |
| m4 | Minor | Spine has no started-reclaim registry plumbing: `claim_next_guarded` builds a coordinator with an empty declaration set (`spine.rs:692-700`) and spine enqueue always writes `RetainUncertain` (`spine.rs:605`). Fail-closed (no bypass), but idempotent reclaim is unavailable via the spine. §4/§8 |
| m5 | Minor | `claim_delegated` stamps the durable intent without revalidating state in the intent tx (`lifecycle/mod.rs:1704-1720`), and abandon-on-final-failure passes the stale pre-intent `record` (`lifecycle/mod.rs:1822`). Bounded by final-tx rejection + adapter abandon. §7 |
| m6 | Minor | Stale doc: `DeliveryDelegatedExecutor` still describes `claim_next` earliest-eligible behaviour (`lifecycle/mod.rs:428-436`) although `claim` now uses `claim_specific` (`lifecycle/mod.rs:488`). `enqueue` maps any store error to `DuplicateOperation` (`delivery/mod.rs:519-543`). §7 |

Verified clean (details in §4–§8): every in-memory certainty
transition site; no `CertainNotApplied` setter except
`DefinitivelyNotApplied` transport outcome and DownstreamStatus
`NotApplied` reconcile; certainty gate on `claim_next`,
`claim_specific`, spine `claim_next_guarded`, lifecycle
`claim_attempt`/`claim_delegated`, and `DeliveryDelegatedExecutor::claim`;
T1 (final-tx runtime recheck, `lifecycle/mod.rs:1731-1736`) and T2
(periodic-repair terminal guard, `lifecycle/mod.rs:2435-2444`) fixes
present in source with genuine shipped tests; delegation
intent→claim→final-tx ordering, crash reattach in both windows,
policy cross-check in both directions, supersede blocking.

## 3. Area 3/4 first, because it gates everything: durable persistence (B1, M2, M3)

### B1 — `replace` drops the certainty axis in both adapters (BLOCKING)

INSERT writes all 26 columns via `record_params`
(`durable:N:294-302`, `composition:N:672-680`). The UPDATE used by
every subsequent coordinator mutation does not:

- `durable:N:509-526` (`DelivTx::replace`): `UPDATE … last_outcome_code=?20`
  — parameters 21–26 (claim_started, external_certainty,
  uncertain_since_ms, last_reconcile_evidence_ref, started_reclaim,
  terminal_kind) are computed by `record_params` and never bound.
- `composition:N:682-698` (`replace_record`, used by both the
  composition tx and `SqlDelivTx::replace` at `composition:N:468-470`):
  identical omission.

Every coordinator write after enqueue goes through `sync_records`
→ `replace` (`delivery/mod.rs:408-423`), including `mark_started`
(`delivery/mod.rs:1076-1081`), all attempt-outcome recording, and
all reconcile writes. Probe-proven consequences (Section 9):

- After a crash-started attempt, the row reads `started=false,
  certainty=NotStarted` on both adapters. Traced downstream effect:
  a second `attempt` on the same claim re-runs `mark_started`
  (sees `started=false`, `delivery/mod.rs:1073-1082`) and invokes
  transport a second time; after lease expiry `claim_next` /
  `claim_specific` no longer see `Uncertain`, so a Retain record is
  reclaimed and re-executed. The gate at `delivery/mod.rs:631-634`
  and `:750-754` is correct code operating on destroyed data.
- A `DefinitivelyNotApplied` attempt persists `terminal_kind=NULL`
  (insert-time value), so decode falls back by `exhausted`
  (`durable:N:182-195`, `composition:N:560-573`) to
  `TransportTerminal`, and certainty reads `NotStarted`. The
  certainty-keyed contradiction protection
  (`delivery/mod.rs:1219-1230`) is therefore inoperative on durable
  adapters: `record_completion(Applied)` after a definitive
  non-application would be accepted as `Recorded` (probe asserted
  the decode-side facts; the acceptance follows from the decoded
  `NotStarted`).
- `uncertain_since_ms` and `last_reconcile_evidence_ref` are
  likewise stale after reopen (reconcile stale-observation check at
  `delivery/mod.rs:938-942` skipped when `None`; replay identity
  lost). `started_reclaim` omission is benign in practice (intent
  policy is immutable after enqueue and INSERT wrote it).

The in-memory adapters (`delivery/tests.rs` FakeStore,
`tests/delivery_second_adapter.rs` VecStore,
`tests/command_delivery_integration.rs`) replace whole
`StoredRecord`s and are unaffected — which is why the coordinator
unit tests are genuine yet cannot see this defect.

### M2 — codecs do not fail loud on unknown values

- Certainty decode correctly rejects unknown strings
  (`durable:N:199-205`, `composition:N:577-583`), but both
  `records()` implementations then silently drop the row:
  `rows.filter_map(Result::ok).collect()` (`durable:N:501-502`,
  `composition:N:269` and `:463`). Probe: with
  `external_certainty='bogus'`, `inspect` returns `Ok(None)` —
  indistinguishable from absence; `claim_next` ignores the row;
  duplicate detection in `enqueue` misses it (the eventual PK
  error is mislabelled `DuplicateOperation`, §2 m6). This violates
  the truth contract's "no silent leniency" (`docs/client-server-truth-contract.md:209`).
  Note the trait shape (`DeliveryTx::records() -> Vec<StoredRecord>`,
  `delivery/mod.rs:165`) gives adapters no error channel; fail-loud
  must therefore abort the transact, not filter.
- `terminal_kind` decode accepts any unknown value via the
  exhausted fallback (`durable:N:184-194`, `composition:N:562-572`).
  Probe: `terminal_kind='bogus'` decodes to `TransportTerminal`
  with no error. After B1, this fallback is also the *normal* path
  for every terminal row, so `exhausted` is in fact the de-facto
  kind carrier on durable adapters — the exact proxy the
  `TerminalKind` redesign was meant to eliminate.
- `started_reclaim` decode: `"idem:<x>"` without `@version`
  silently becomes `RetainUncertain` (`durable:N:154-161`,
  `composition:N:532-539`) — conservative but silent; an
  unparseable version errors and the row is then dropped per above.

### M3 — migration backfill gaps

Both adapters run one batch when `user_version < 3`
(`durable:N:60-72`, `composition:N:71-84`); that is the entire
chain present in source (versions 0, 1, 2 all take the same path).
Statement order: completed→certain_applied; non-exhausted terminal
with attempts→uncertain; terminal_kind from exhausted;
live claim→started+uncertain; counted-no-outcome→uncertain.

Probe-verified correct for: live claim (→uncertain+started),
counted-no-outcome (→uncertain), transport-terminal
(→uncertain+transport), completed (→certain_applied),
never-claimed (→not_started), and the v2→v3 re-run row class
shipped at `composition:N:2187-2212` (a prior `certain_not_applied`
on a transport-terminal is overwritten to uncertain — genuine).

Gaps:

- **User-actionable attempted rows → `NotStarted`** (probe-proven):
  statement 2 requires a terminal code; the no-outcome statement
  requires `user_actionable_code IS NULL`. A row that was started,
  returned `UserActionable`, and crashed before any other outcome
  migrates as never-started and is claimable. Conservative value
  is `Uncertain`.
- Budget-terminal attempted rows → `NotStarted` by the same SQL
  (excluded from statement 2 by `exhausted=0`, excluded from the
  no-outcome statement by `terminal_code IS NOT NULL`). Traced,
  not probe-reached (probe assert order). Mostly inert while
  terminal blocks claiming, but the certainty value is false and
  `reconcile_started` requires `Uncertain` (`delivery/mod.rs:918-920`),
  so evidence can never land on such rows post-migration.
- The batch result is discarded (`let _ = conn.execute_batch(...)`):
  a failed migration is silent; the `PRAGMA user_version=3` is the
  last statement, so a mid-batch failure leaves the version low
  and the error still invisible.
- `CREATE TABLE IF NOT EXISTS` with the new columns does not add
  columns to a pre-existing table created by an older schema;
  there is no `ALTER` path in either adapter. Upgrading a real
  older file (as opposed to the fresh-file simulations in tests)
  would fail at the first `SELECT … DELIVERY_COLS` prepare
  (`.unwrap()`). Failed-load writeback: no codec writeback exists
  on decode failure (rows are dropped, not rewritten), so that
  specific property holds vacuously — at the cost of M2.

## 4. Areas 1/2: certainty transitions and claim entry points (coordinator)

### Certainty write sites — exhaustive trace (`delivery/mod.rs`)

| Site | Transition | Guard |
|---|---|---|
| enqueue `:538` | →`NotStarted` | fresh record |
| mark_started `:1079-1080` | →`Uncertain`, sets `uncertain_since` | token+lease current, not already started (`:1061-1083`) |
| attempt completion `:1107` | →`CertainApplied` | **none — see B2** |
| attempt `DefinitivelyNotApplied` `:1127-1130` | →`CertainNotApplied` | fenced token (`:1118-1124`) |
| attempt Progress/Retryable/Unknown/Terminal/UserActionable `:1131-1186` | unchanged | explicit comment `:1131-1134` is accurate |
| `record_completion` `:1235` | →`CertainApplied` | rejected if `CertainNotApplied` (`:1219-1230`) |
| `reconcile_started` Applied/Transferred `:954` | →`CertainApplied` | generation, staleness, source binding, contradiction checks `:907-942` |
| `reconcile_started` NotApplied `:966` | →`CertainNotApplied` | **DownstreamStatus only**, enforced before the tx (`:887-891`) |
| `release_claim` `:842-877` | unchanged (sticky) | started→no refund, unstarted→refund (`:866-872`) |
| claim terminalization `:598-620`, `:640-650`, `:763-773` | unchanged | budget only |

`CertainNotApplied` is set at exactly two sites, both authoritative
as required. No path clears `Uncertain` on a scheduling decision:
claim expiry/terminalization, release, retry scheduling and
user-actionable pause all preserve it (in-memory; durable B1
excepted). `exhausted` is not consulted for certainty anywhere in
the coordinator — except the reconcile terminal check, M1 (§6).

### Claim entry points — gate coverage

| Entry point | Gate |
|---|---|
| `claim_next` standalone (`delivery/mod.rs:564-687`) | filter `:631-634` (Uncertain + invalid declaration excluded); probe control PASS |
| `claim_specific` (`delivery/mod.rs:698-803`) | retained check `:750-754`; probe control PASS |
| spine `claim_next_guarded` (`spine.rs:678-701`) | delegates to `claim_next` (`:700`) — gate applies; registry empty (m4), adapter B1 nullifies on SQLite |
| lifecycle `claim_attempt` (`lifecycle/mod.rs:1116-1253`) | refuses delegated work (`:1129-1131`) and any persisted delegation intent (`:1177-1181`) — never stamps M4 |
| lifecycle `claim_delegated` (`lifecycle/mod.rs:1601-1825`) | policy cross-check `:1620-1638`, then M4 `claim_specific` via executor |
| `DeliveryDelegatedExecutor::claim` (`lifecycle/mod.rs:485-504`) | `claim_specific` (`:488`); wrong-op impossible by construction |
| `recover_claim` paths | `delivery/mod.rs:809-835` worker+lease bound, knowledge-only; `attempt` still refuses started claims (`:1073-1086`). Lifecycle `recover()` creates no claims and skips delegated work (`lifecycle/mod.rs:2739-2745`) |

Exceptions/qualifications:

- **m1**: `claim_specific`'s same-worker live-claim return
  (`delivery/mod.rs:730-744`) executes before the retained check.
  Probe: after registry revocation (coordinator rebuilt without
  the declaration), the same worker still gets its live started
  claim back (`Some(op1#1)`). No new stamp and no budget burn, and
  `attempt` refuses transport on started claims, so this is a
  revocation-semantics leak of the *return value*, not an
  execution bypass for started claims. For a never-started live
  claim, the revoked worker can still execute its first attempt
  under the pre-revocation lease — defensible lease semantics, but
  it contradicts the unqualified "fails closed" wording at
  `delivery/mod.rs:430-440`.
- Registry invalid-declaration handling is fail-closed at both
  enqueue (`delivery/mod.rs:510-518`) and claim time (probe PASS:
  idempotent intent claimed by a registry-less coordinator is
  blocked on both `claim_next` and `claim_specific`).

## 5. Area 3 (coordinator side): TerminalInfo provenance

Construction sites all carry correct kinds in memory:
BudgetExhausted at `delivery/mod.rs:611-617`, `:644-648`,
`:765-771`, `:1149-1153`; TransportTerminal at `:1162-1166`;
DefinitivelyNotApplied at `:1171-1175`. The three kinds are
distinguishable in memory and in INSERT. They are **not**
distinguishable after persistence+reopen on either durable adapter
(B1: `terminal_kind` never updated; decode falls back to
`exhausted`, collapsing DefinitivelyNotApplied into
TransportTerminal). `exhausted` is written faithfully
(`record_params`) and is consistent with kind for Budget vs
Transport (budget⇒true, others⇒false at every site), but it
cannot recover the definitive/transport distinction — and M1
shows coordinator code also using it as a kind proxy.

## 6. Area 5: record_completion / reconcile_started ordering and races

Sound parts (source + probe): reconcile generation check
(`delivery/mod.rs:935-937`, probe: gen-1 evidence after gen-2
reclaim → `StaleEvidence`); pre-uncertainty observation rejection
(`:938-942`, code-verified, no shipped/probe coverage — see §10);
replay idempotence by `evidence_ref` (`:907-909`, probe PASS);
`CertainNotApplied` vs later Applied → `ContradictoryEvidence`
(`:910-917`); NotApplied authority restriction (`:887-891`,
shipped test genuine); certainty-keyed `record_completion`
rejection (`:1219-1230`) with the legitimately-restarted-attempt
scenario working end-to-end (shipped test at
`delivery/tests.rs:637-678` is genuine for the scenario; note its
discriminating power for the *keying* claim is partial — after a
NotApplied reconcile the terminal is `None`, so a kind-keyed check
would also accept; the before-B-starts rejection assertion is
what discriminates, and it passes).

Defects:

- **B2**: the completion branch (`delivery/mod.rs:1101-1116`)
  returns before the fencing check (`:1118-1124`) that every
  non-completion outcome obeys. Probes (transport closure mutates
  the store mid-flight, the only deterministic public-API way to
  interleave): (a) release own started claim inside transport,
  return `Applied` → `Completed` instead of `StaleAttemptIgnored`;
  (b) reconcile `NotApplied` (DownstreamStatus) inside transport,
  return `Applied` → overwrites `CertainNotApplied` with
  `CertainApplied`, bypassing the contradiction rule enforced at
  `:910-917` and `:1219-1230`. Whether a transport's own `Applied`
  should outrank downstream status is a design decision the
  contracts do not grant silently: at minimum the two evidence
  paths must agree, and a contradiction this direct must surface
  as typed contradiction, not last-writer-wins.
- **M1**: reconcile rejects Applied-after-transport-terminal as
  `ContradictoryEvidence` via `!t.exhausted` (`:930-934`), while
  `record_completion` accepts the same evidence (`:1219-1230`
  only blocks `CertainNotApplied`; shipped test
  `delivery/tests.rs:566-584` asserts acceptance). Probe: same
  record shape, reconcile → `ContradictoryEvidence`,
  record_completion → `Recorded`. And budget-terminal (exhausted)
  reconcile → `ReconciledCompleted` (probe PASS). The decision is
  being made by the `exhausted` flag rather than `kind`/certainty.
  Related trace: reconcile `NotApplied` on a transport-terminal
  record leaves the stale `TransportTerminal` in place
  (`:964-972` sets claim/certainty only) — certainty and terminal
  provenance then disagree permanently.
- **m2**: `ExecutorReport` binding requires a current claim
  (`:921-929`). After `release_claim` on a started claim — the
  documented abandonment path into reconciliation — the claim is
  `None` and executor evidence always `SourceMismatch` (probe).
  Fail-closed, but it makes the executor's own report unusable in
  exactly the scenario `release_claim` doc-comments describe
  (`:837-841`).
- **m3**: `record_completion` carries no generation, worker or
  evidence reference (`delivery/mod.rs:1196-1247`,
  `CompletionEvidence` at `:287-290`): a stale ack arriving after
  reclaim is accepted and clears the new claim (probe observed
  `Recorded`). This is an API-shape limitation — freshness binding
  is necessarily host/M6 responsibility — but it must be named as
  such rather than implied safe by the idempotence comment at
  `:1193-1195`.
- `reconcile_started` ordering otherwise checks out: replay
  identity before state (`:907`), certainty contradiction before
  `NotUncertain` (`:910-920`), source binding before generation
  (`:921-937`) — all outcomes are typed and non-mutating on
  rejection paths (verified by reading; `StillUncertain` stores
  only the evidence ref, `:944-948`).

## 7. Area 6: M7 delegation persistence

Verified in source and by probe:

- **Ordering**: intent tx (operation/worker/declaration-generation,
  `lifecycle/mod.rs:1704-1720`) → recover-or-claim (`:1724-1727`) →
  final tx persisting token + `InProgress` with full recheck
  (state/anchor/wait/dep/validity/scope/generation, `:1742-1814`)
  → abandon on final-tx failure (`:1818-1823`). T1 runtime recheck
  present (`:1731-1736`).
- **Crash windows** (probes beyond shipped coverage): executor
  panicking after the M4 claim but before the final tx leaves
  intent persisted, token `None`, state not `InProgress`, M4
  `attempt_count=1`; same-worker rebuild reattaches via
  `recover_claim` with no extra budget (probe PASS; shipped
  `delegated_crash_reattach…` covers only the post-final-tx
  window). Executor `claim` returning Err leaves the intent,
  blocks supersede, and `retire_delegation` then unblocks it
  (probe PASS).
- **Executor drop after M4 claim, coordinator rebuild**:
  different-worker rebuild cannot reclaim a started claim
  (probe PASS — `claim_delegated` errors, `attempt_count` stays 1,
  no transport re-run). Same-worker rebuild reattaches (above).
- **Policy cross-check**: definition vs persisted M4 intent policy
  read from the M4 record (`lifecycle/mod.rs:1625-1637`), refused
  before intent tx and before any M4 stamp in both mismatch
  directions (shipped test one direction; probe the other).
  Cross-check precedes the intent tx, so a refusal leaves no
  intent residue (probe asserted).
- **Supersede blocking**: `supersede` refuses while
  `delegated_operation_id.is_some()` (`lifecycle/mod.rs:1558-1562`);
  `claim_attempt` likewise (`:1177-1181`). `retire_delegation`
  (`:1514-1542`) recover-or-abandons then clears all four intent
  fields in one tx; idempotent on re-run.

Defects/qualifications:

- **M4**: `retire_delegation` ignores `recover_claim` failure
  (`let _ =`, `:1523`) and `DeliveryDelegatedExecutor::abandon`
  releases only claims in its in-memory map (`:529-540`). Probe:
  executor dropped, rebuilt with a different worker_id →
  `retire_delegation` returns `Ok`, intent cleared, supersede
  succeeds, while the M4 record still carries the live claim
  (`worker-1`, token current) — a still-alive old executor could
  execute against that token. The doc comment (`:1509-1513`)
  claims recover-or-release unconditionally; that representation
  is inaccurate for the rebuilt-executor case shipped tests don't
  cover (the shipped retire test uses a stub `abandon` that
  always succeeds, `lifecycle/tests.rs:1952-1978`). Lease expiry +
  M4 gate bound the blast radius for *new* claims, but token-level
  fencing for the old holder is not revoked by retire.
- **m5**: intent tx (`:1705-1720`) does not recheck state/waits —
  a concurrent terminalization between prechecks (`:1606-1699`)
  and the intent tx stamps intent on a terminal work and calls
  `executor.claim` before the final tx rejects it; the real
  adapter's abandon refunds the unstarted claim, so impact is
  bounded. Abandon is passed the stale pre-intent `record`
  (`:1822`); the shipped adapter keys by `work_id` so it works
  here, generic executors keying on record contents may miss.
- **m6 (doc)**: `DeliveryDelegatedExecutor` docs (`:428-436`)
  still describe the pre-`claim_specific` `claim_next` leak; the
  code at `:485-504` is identity-bound. Update the doc or it will
  mislead the next auditor/repair.
- Recovery prologue: `recover()` skips delegated work entirely
  (`:2739-2745`) — reattach is solely via `claim_delegated`'s
  recover-or-claim or `retire_delegation`. A delegated work parked
  `Waiting(UncertainOutcome)` by `sync_delegated(Pending)`
  (`:1886-1894`, e.g. the documented purged-record case,
  `:422-426`) has no API exit except evidence arriving via
  `sync_delegated(Completed)`; `claim_delegated` refuses it
  (`:1654-1658`) and `recover()` skips it. Safe-side, previously
  accepted as documented limitation; still true, still nameless
  in code docs at the parking site.

## 8. Area 7: registry semantics

- Enqueue-time: idempotent declarations absent from the
  coordinator snapshot are rejected (`delivery/mod.rs:506-518`).
- Claim-time: both claim paths consult the claiming coordinator's
  snapshot (`:631-634`, `:750-754`); probe PASS for
  unregistered-declaration fail-closed on both, and for valid
  reclaim. Revocation = rebuild coordinators with a new snapshot;
  the per-coordinator limitation is accurately documented at
  `delivery/mod.rs:430-440` — with the m1 qualification that a
  live same-worker claim return ignores the snapshot.
- **m4**: the composition spine cannot participate: no registry
  field exists on `Composition`, `claim_next_guarded` constructs
  `DeliveryCoordinator::new(…)` with an empty set
  (`spine.rs:692-700`), and spine-created intents always carry
  `RetainUncertain` (`spine.rs:605`). No safety bypass (fail-closed),
  but "registered idempotent reclaim" is a standalone-coordinator
  feature only; spine hosts silently lose it. This should be an
  explicit composition-contract non-claim or plumbed through.

## 9. Probe mapping (21 temporary probes, all deleted after run)

Lib (`delivery/tests.rs`, `lifecycle/tests.rs` appended; filter `probe_`):

| Probe | Result |
|---|---|
| `probe_claim_gates_standalone_and_invalid_declaration_controls` | PASS (Retain blocks both claims; unregistered idem blocks both; valid registry reclaims) |
| `probe_reconcile_generation_after_reclaim_and_replay` | PASS (stale gen rejected; fresh gen reconciles; replay idempotent) |
| `probe_record_completion_has_no_generation_binding_after_reclaim` | PASS-as-observation (stale ack `Recorded` — m3) |
| `probe_reconcile_applied_after_budget_terminal_accepted` | PASS (and thereby proves M1 asymmetry) |
| `probe_completion_after_release_inside_transport_is_fenced` | **FAIL — `Completed` vs expected `StaleAttemptIgnored` (B2a)** |
| `probe_completion_does_not_overwrite_certain_not_applied_inside_transport` | **FAIL — `Completed` overwrites `CertainNotApplied` (B2b)** |
| `probe_reconcile_applied_after_transport_terminal_accepted_like_record_completion` | **FAIL — `ContradictoryEvidence` (M1)** |
| `probe_reconcile_executor_report_after_started_releaselands` | **FAIL — `SourceMismatch` (m2)** |
| `probe_same_worker_live_reclaim_bypasses_revoked_registry` | **FAIL — `Some(op1#1)` returned (m1)** |
| `probe_crash_between_m4_claim_and_final_tx_reattaches_same_worker` | PASS |
| `probe_executor_claim_error_leaves_intent_and_blocks_supersede` | PASS |
| `probe_retire_by_rebuilt_different_worker_executor_leaves_m4_claim` | PASS-as-observation (hazard exists — M4) |
| `probe_different_worker_rebuild_cannot_reclaim_started_claim` | PASS |
| `probe_policy_mismatch_reverse_direction_refused_before_intent` | PASS |

Durable (`tests/durable_command_delivery.rs` appended):

| Probe | Result |
|---|---|
| `probe_migration_core_rows_conservative` | PASS (live/counted/transport/completed/never) |
| `probe_durable_started_certainty_persists_and_gates_reclaim` | **FAIL — `started=false, certainty=NotStarted` after mark_started (B1)** |
| `probe_durable_definitive_kind_and_certainty_survive_reopen` | **FAIL — kind `TransportTerminal`, certainty `NotStarted` (B1)** |
| `probe_durable_unknown_certainty_fails_loud_not_dropped` | **FAIL — `inspect` = `Ok(None)` (M2)** |
| `probe_durable_unknown_terminal_kind_fails_loud` | **FAIL — silent `TransportTerminal` fallback (M2)** |
| `probe_migration_useract_and_budget_rows_conservative` | **FAIL — user-actionable row `NotStarted` (M3; budget assert unreached, SQL-traced)** |

Composition (`tests/composition_sqlite.rs` appended):

| Probe | Result |
|---|---|
| `probe_spine_started_certainty_gates_guarded_reclaim_after_crash` | **FAIL — spine adapter row `started=false, certainty=NotStarted` (B1 on spine path)** |

## 10. Area 8: shipped-test genuineness

Genuine (would fail if the invariant broke), verified by reading
assertions against source paths:

- `delivery/tests.rs`: `started_marker_gates_transport_and_second_attempt_is_uncertain`
  (transport-not-invoked flag — the strongest test in the suite),
  `release_refunds_unstarted_and_retains_uncertainty_when_started`,
  `reclaim_started_requires_idempotent_declaration_on_record`,
  `recover_claim_worker_bound_and_lease_live_only`,
  `reconcile_started_evidence_matrix` (NotApplied authority,
  stale generation, StillUncertain, replay),
  `terminal_outcome_does_not_prove_non_application`,
  `definitively_not_applied_contradiction_and_reconcile`,
  `budget_terminal_leaves_uncertainty_and_completion_can_land`,
  `expired_worker_outcome_is_fenced`, `crash_loop_claims_exhaust_budget`,
  `store_failure_during_ack_recording_does_not_complete`.
- `lifecycle/tests.rs`: `t1_runtime_suspension_during_delegated_claim_rejected_in_final_tx`,
  `t2_periodic_repair_rejects_terminal_work`,
  `s1_anchorized_during_delegated_claim_rejected_in_final_tx`,
  `s3_runtime_suspended_blocks_claim_evaluate_recover` (asserts
  Err only — weaker than audit-4's invocation probe, still
  discriminating for the guard), `s2_…`, `s5_…`,
  `delegated_crash_reattach_with_same_worker_no_extra_budget`
  (attempt_count discriminates), `p5_policy_mismatch_refuses_before_any_m4_claim`
  (attempt_count=0 + claim None discriminate),
  `p5_matching_declaration_claims_specific_operation_not_earliest`,
  `delegated_intent_persisted_supersede_blocked_then_retire`
  (intent fields + supersede Err/Ok discriminate — but against a
  stub `abandon`, see below).
- `composition_sqlite.rs:2187` legacy migration test: genuine for
  its single row class (direct SQL asserts on certainty+kind,
  v2→v3 re-run).

Weak / non-discriminating for the invariants they sit next to:

- **All durable-adapter tests w.r.t. certainty persistence.** e.g.
  `durable_restart_reopen_recovers_and_completes_intent`
  (`durable:N:751-786`) asserts payload + `Completed` only;
  completion writes columns 15–16 which `replace` does update, so
  it passes with B1 fully present. No shipped SQLite test asserts
  `started`, `certainty`, or `terminal.kind` after an attempt or
  reopen — this gap is precisely how B1 shipped green.
- `crash_after_claim_reclaims_after_expiry_with_same_identity`
  (`delivery/tests.rs:154-182`) and
  `claim_specific_only_claims_named_operation` (`:429-445`):
  genuine for identity/budget, but both exercise never-started
  claims — neither would notice a broken started gate.
- Shipped retire/T1/S1 tests use stub executors
  (`FakeExecutor.abandon = Ok(())`, `claimed_token = None`):
  they prove coordinator-side bookkeeping, not module-claim
  release. M4 lives in that gap.
- Reconcile matrix has no `ExecutorReport` success case, no
  `observed_at < uncertain_since` case, no terminal interaction —
  M1/m2 territory is untested upstream.
- `legacy_transport_terminal_migrates…` is 1 of 7 row classes;
  the other classes (live, counted, completed, never, useract,
  budget) had no shipped migration test (probe filled core;
  useract/budget found wanting).
- `later_attempt_completion_accepted_after_reconciled_not_applied`
  is genuine end-to-end but only partially discriminates
  certainty-keying vs kind-keying (see §6).

## 11. Remaining limitations, separated

### (a) M4/M7 defects (must fix or formally disposition before freeze)

B1 (durable replace drops certainty axis — both adapters),
B2 (completion-branch fencing/contradiction bypass),
M1 (exhausted-keyed reconcile contradiction + stale terminal kind
after NotApplied reconcile), M2 (silent unknown-enum handling),
M3 (useract/budget migration rows; swallowed migration errors;
no ALTER path), M4 (retire-by-rebuilt-executor silent no-release),
m1 (same-worker return ignores revocation), m2 (ExecutorReport
unusable after abandonment), m4 (no spine registry plumbing),
m5 (intent-tx state revalidation; stale record to abandon),
m6 (stale executor docs; enqueue error mislabel).

### (b) Documented deployment/host preconditions (acceptable if honoured; code docs mostly accurate)

- Registry revocation is per-coordinator: every live coordinator
  must be rebuilt/quiesced to revoke a declaration
  (`delivery/mod.rs:430-440`). Accurate as documented, subject to m1.
- Executor worker identity must be stable across rebuilds for
  reattach (`recover_claim` is worker-bound,
  `delivery/mod.rs:819`); retire/supersede must run with the
  claiming worker's executor or after quiescing the old holder
  until lease expiry (M4 shows code does not enforce this).
- Hosts must not drive `DeliveryDelegatedExecutor` directly
  bypassing `claim_delegated`'s intent protocol if they want
  supersede/claim fencing; M4's own gate still applies either way.
- Fresh-instance purged-record → `Pending` tombstone absence
  (`lifecycle/mod.rs:422-426`) and the resulting
  `Waiting(UncertainOutcome)` park with no API exit except later
  completion evidence via `sync_delegated`.
- Single-store transfer simulation, test-code-only production
  adapters (M10), M8/M9 deferrals — unchanged from audit-4 §6,
  not re-litigated, still must remain explicit non-claims.

### (c) External M6 dependencies (not M4/M7 defects, but load-bearing assumptions)

- Downstream dedupe/retention: idempotent reclaim safety rests
  entirely on the server's scoped dedupe transaction and status
  retention horizon (`docs/client-server-truth-contract.md` §7);
  M4 stores no dedupe state.
- Evidence authenticity/freshness: `CompletionEvidence` (m3),
  `evidence_ref` uniqueness, DownstreamStatus authority
  authentication, and operator assertions are host/M6-supplied;
  the coordinator can only bind them to (operation, scope,
  generation, worker) as traced in §6.
- Completion-evidence semantics (`Applied` vs
  `AcceptedResponsibilityTransferred`) are asserted by the
  adapter/transport classification, which lives outside this
  crate (`delivery/mod.rs:8-10`).

## 12. Freeze recommendation

**FAIL — no freeze for the core tier.** Required, in order:

1. **B1**: extend both adapters' `UPDATE` to all 26 columns (or
   delete+insert); add discriminating durable tests on *both*
   adapters: started+certainty survive crash/reopen, Retain gate
   blocks reclaim after expiry, definitive kind+certainty survive
   reopen and block `record_completion`. Re-run the §9 probes.
2. **B2**: decide and implement one evidence hierarchy — fence the
   completion branch like other outcomes and surface
   `CertainNotApplied` contradictions as typed outcomes on every
   path — with tests for both interleavings probed here.
3. **M1/M2/M3**: key reconcile contradiction on `kind`/certainty,
   not `exhausted` (and clear/replace terminal provenance on
   NotApplied reconcile); make both codecs fail loud on unknown
   certainty/kind/policy (no `filter_map` row dropping — abort
   the transact); fix migration for user-actionable and
   budget-terminal rows, surface migration errors, and handle
   pre-existing tables without the new columns (`ALTER` or loud
   refusal).
4. **M4**: `retire_delegation` must not clear intent when the
   executor demonstrably did not release the module claim
   (recover-or-release must be verifiable: e.g. abandon returns
   whether a claim was held/released, and a rebuilt executor must
   reattach by persisted worker_id from the intent before
   abandoning), or the contract must state retire-by-rebuilt-
   executor as a non-guarantee with the quiescence precondition
   next to the API. Fix the stale executor doc (m6) either way.
5. Disposition m1–m5 explicitly (fix or documented non-claim).

Everything else verified above — in-memory certainty transitions,
claim gates on all entry points, generation/replay reconcile
rules, intent persistence ordering, both crash windows,
cross-check both directions, supersede blocking, T1/T2 — held
under source trace and probe. The coordinator core is close;
the durable proof layer is not. With B1/B2 fixed and §9's failing
probes turned into shipped regression tests, a re-audit could
reasonably reach CONDITIONAL PASS (core tier) with (b)/(c) as the
standing non-claims.

## 13. Restoration statement

Probes were appended to `tests/durable_command_delivery.rs`,
`tests/composition_sqlite.rs`, `crates/app-model/src/delivery/tests.rs`,
`crates/app-model/src/lifecycle/tests.rs`, run, and the files
restored from pre-probe copies; md5s match the pre-probe values
exactly (`bb3e73ec…`, `1338cfef…`, `79df4d98…`, `7c4938dc…`).
Temporary backup scratch was deleted. `git status` is identical
to audit start (the pre-existing remediation working tree,
uncommitted). No implementation code and no other docs were
modified; nothing was committed. This file is the sole addition.
