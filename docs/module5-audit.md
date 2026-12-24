> **SUPERSEDED by repairs — see [`module5-audit-superseded.md`](module5-audit-superseded.md) for dispositions. Original findings below, unedited.**

# Module 5 Implementation Audit (rev. 3.1 vs `1af12ab`)

**Status: AUDIT — freeze withheld. Implementation present and
test-green; contract conformance not established.**

Scope: every contract requirement in
[`composition-contract.md`](composition-contract.md) traced to its
implementation location; every §10 probe traced to its test and
result; every public API change judged for necessity; every host
obligation checked against the reference adapter; every known
limitation named. Method: direct code inspection of
`crates/app-model/src/composition/{spine,store,mod}.rs`,
`tests/composition_sqlite.rs`, the two frozen-module diffs, and the
README/contract status text — not test names.

Headline: **architecture direction sound; three blocking defects,
four major gaps, several partials. Do not declare Module 5
implemented/frozen on this evidence.**

---

## A. Blocking defects (must fix before any freeze discussion)

### A1. Reentrant gate deadlock on the normal path

`Composition::bootstrap` holds `self.gate` for its entire body
(`spine.rs:410`, guard `_gate` lives to end of fn) and calls
`self.queries.load_initial()` at `spine.rs:412`. Query listeners run
synchronously on the publishing thread; a listener (or a query
loader) that calls any gated spine method — `begin_scope`,
`clear_scope`, `publish_scoped`, `publication_allowed`,
`claim_next_guarded`, `attempt_guarded` — deadlocks on the
non-reentrant `Mutex<()>`.

This is not exotic: the frozen Query contract explicitly permits
listeners to load/publish *other* queries and tosubscribe during
dispatch. The spine's gate makes the composition's most common
entry point (bootstrap) a hang risk for exactly the documented
listener patterns. **Fix direction:** reentrancy-aware gate
(owner-tracked), or narrow gate scope so bootstrap's load phase is
not held across listener dispatch (publication suppression must
come from the durable-head check §6.5, not from a held lock).

### A2. Bootstrap success path is unproven — and availability is stale

`bootstrap()` derives `auth = mapper(&outcomes)` from the
**pre-apply** baseline outcomes (`spine.rs:471`), not from
post-apply state. Two consequences:

- `BootstrapOutcome::Ready` is never asserted by any test (the
  success path — fetch → apply → publish → `Ready` — has zero
  coverage; probes 6/7/8/9 cover only drops/failures/offline).
- The mapper is executed on stale data, so `Ready` can be reported
  with availability that does not describe the applied snapshot —
  contradicting §6.3 ("executed at exactly two points" implies
  baseline and post-apply derivations of *current* state).

**Fix direction:** re-derive outcomes after apply (fresh snapshot
reads), and add a success-path probe asserting `Ready`, applied
rows visible, exactly one publish.

### A3. Probe 1 does not prove the MVCC interleaving it names

`probe01_scope_race_guard_rejects_stale_command` rolls back its raw
transaction *before* switching ("end raw first, proving ordering
the other way"). It therefore proves only the sequential case —
stale handle after a completed switch — which any point-in-time
check also proves. The §5.3 interleaving (cmd tx reads gen N →
switch commits N+1 → cmd commits) is never constructed: with
`BEGIN IMMEDIATE` the raw tx holds the writer lock, so the switch
cannot commit underneath it at all. The probe as written would
pass against the read-only-recheck implementation §5.3 says must
fail it.

**Fix direction:** construct the true interleaving against a
deferred/read-committed transaction (or two-connection barrier
synchronization), or downgrade the probe's claim in §10 to what it
actually proves. Currently §10 and the test header overclaim.

## B. Major gaps

### B1. Delivery claim/send guards are two transactions, not one ordering

`claim_next_guarded` runs the scope guard in its own transaction,
drops the gate, then delegates to `DeliveryCoordinator::claim_next`
(another transaction). A switch committed in between is invisible
to the claim — the §5.6.1 requirement ("revalidates the durable
head … *in the same transaction* that stamps the claim") is not
met; the initiation guard is the only thing standing between a
stale claim and a physical send, and it works, but the contract
sentence is false as implemented. Same shape in `attempt_guarded`:
guard tx, then coordinator tx, then transport — the linearization
exists, but only because the guard is *re-checked* at initiation,
not because claim was ordered. Probe 13's claim-race test bypasses
the spine entirely (raw `DeliveryCoordinator`, pre-existing
coverage) and proves nothing about the guarded path.

### B2. Initiation linearization is contradicted by the coordinator

§5.6.2: guard commit = initiation = in-flight. But
`Coordinator::attempt` re-checks scope authority *after* the guard
(`spine.rs:389-393` via `AllowCurrentHead`) and returns
`ScopeStale` if a switch landed between guard commit and attempt.
So the implementation treats post-guard switch as abort-before-send,
while the contract says it must be treated as in-flight. Either
the coordinator's post-guard check must go (send proceeds once
guard commits), or the contract must be amended. Today they
disagree, and probe 13c tests only the pre-guard case
(`probe13c_initiation_linearization` switches *before* calling
`attempt_guarded`, i.e. before the guard — the opposite order
from its name).

### B3. Baseline "one snapshot" is gate-local, not store-atomic

The reference adapter's `snapshot_section` opens a fresh deferred
read transaction **per section** (test file lines 288–308, its own
comment admits it). Cross-section consistency comes only from the
spine's in-process gate — which does not fence writers on other
connections/processes, the exact §6.4 scenario (concurrent writer
committing during `load_initial`). Probe 14 concedes this in its
comment ("gate serializes") and asserts only a disjunction of
outcomes (`Degraded | Ready | Blocked`) — it cannot fail on a torn
baseline. §6.4 is therefore *honoured in-process by discipline*,
not *proven under its stated conditions*. The adapter comment
calls this a "documented deviation path" — it is not documented in
the contract or README host obligations.

### B4. Publication suppression is advisory, and ungated paths exist

- `begin_scope`/`clear_scope` accept a host-supplied
  `reset_scoped: &dyn Fn()` — invalidation depends on the host
  remembering to pass the right closure. Nothing structural
  prevents forgetting a query.
- `QueryManager::load` / `load_initial` remain public and ungated:
  any host code can trigger a load whose publication never passes
  through `publish_scoped`. §6.5's "every publication" is enforced
  only on paths that choose the spine.
- The gate lock is in-process only; a second process/thread
  bypassing the spine is restrained by nothing but the durable
  head check *inside* `publish_scoped` — which ungated paths skip.

### B5. Restart readiness rehydration is a stub

`Composition::new` reads the head and discards it (`let _ =`).
Volatile readiness starts `Unscoped`; the durable generation is
adopted only when the host calls `begin_scope` again, which
*increments* it. The §7 sequence "rehydrate `Starting` under the
persisted token" does not happen: after restart, pre-existing
delivery records' generation is stale-by-construction and their
claims are refused until/unless the host re-begins — at a *new*
generation, orphaning them permanently. Probe 2 asserts only
monotonicity; no probe asserts rehydration semantics. Either
implement rehydration (volatile token seeded from head without
advancing) or amend §7/§4.2 to say the host must re-begin and
accept orphaning — currently both texts claim the other behaviour.

## C. Partial conformance

| Contract clause | Implementation | Verdict |
|---|---|---|
| §4 durable generation | `advance_scope` in-tx; head persisted | ✓ (modulo B5) |
| §5.1 structural vs transactional | `validate` pre-tx; `mutate` in-tx | ✓ |
| §5.3 atomic guard | conditional UPDATE in `BEGIN IMMEDIATE` txs (command, bootstrap apply) | ✓ command/apply; claim/initiation see B1 |
| §5.4 receipts, request binding, reconstruction-from-receipt | receipt w/ fingerprint + `outcome_enqueued`, checked before mutate, written always | ✓ core; **empty fingerprint accepted** — `canonical_request: &str` unchecked, `""` binds trivially and collides across distinct requests with empty canonical form |
| §5.5 forbidden list | enforced on spine paths only | Partial (B4 ungated Query paths remain) |
| §5.6 delivery ordering | guard-then-claim, guard-then-attempt | Partial (B1, B2) |
| §5.7 canonical record | created in command tx, structured scope | ✓ |
| §6.1 bootstrap sequence | order correct; success path unproven (A2) | Partial |
| §6.2 coherent snapshot | client-side tagging/drop/apply ✓; server coherence delegated ✓ | ✓ as split |
| §6.4 baseline snapshot | gate-local only (B3) | Partial/deferred |
| §6.5 publication | gate + durable-head check on spine paths; ungated paths exist (B4) | Partial |
| §6.6 availability inherits suppression | bootstrap derives availability from pre-apply outcomes regardless of publication suppression (A2) | ✗ as implemented |
| §7 restart | head read discarded; no rehydration (B5) | ✗ |
| §8 one domain | one SQLite file ✓; gate is additional in-process discipline | ✓ (with B3 caveat) |
| §9 outcome routing | committed final; delivery never rewrites | ✓ |
| §11 migration | steps 1–6 present as code | ✓ except B5 (step 1 rehydration) |

## D. Probe-evidence matrix (§10 → test)

| # | Probe | Test | Result | Audit verdict |
|---|---|---|---|---|
| 1 | MVCC scope race | `probe01…` | pass | **Does not prove it** (A3) |
| 2 | Restart monotonicity | `probe02…` | pass | Proves monotonicity only; rehydration unproven (B5) |
| 3 | Crash after commit | `probe03…` | pass | Proves row+receipt+record survive; "query rebuild shows data" via manual bus publish, not spine restart path |
| 4 | Rollback publishes nothing | `probe04…` (first half) | pass | ✓ (injected commit failure; publication asserted by counts, not listener observation) |
| 5 | Duplicate command | `probe04…` (second half) | pass | ✓ |
| 6 | Stale bootstrap | `probe06_08…` | pass | Partial: pre-check proven; raced in-tx guard not raced |
| 7 | Torn bootstrap | `probe07…` | pass | ✓ (whole-tx rollback via fail flag; not mid-apply fault injection) |
| 8 | Account mismatch | `probe06_08…` | pass | ✓ |
| 9 | Offline bootstrap | `probe09…` | pass | ✓ (Blocked/Degraded) |
| 10 | Switch retention | `probe10_13…` | pass | ✓ retention; in-flight ack clause unproven |
| 11 | Canonical record | `probe11…` | pass | ✓ identity/payload/scope across reopen |
| 12 | Idempotency survives purge | `probe12_13c…` | pass | ✓ (with 13c) |
| 13a | Claim race | `probe13_claim_race…` | pass | **Bypasses spine** — raw coordinator (B1) |
| 13b | Initiation abort | `probe13c_initiation…` | pass | Proves pre-guard abort only (B2) |
| 13c | Linearization post-guard | — | — | **Not tested** (B2) |
| 13b′ | Idempotency-key reuse | `probe13b…` | pass | ✓ |
| 13c′ | Duplicate fidelity | `probe12_13c…` | pass | ✓ purge case explicit — strongest probe in the suite |
| 14 | Baseline consistency | `probe14…` | pass | **Cannot fail** (B3) |
| 15 | Bootstrap pub race | `probe15_16…` | pass | Partial: asserts invalidation + gate refusal; actual in-flight `load_initial` race not constructed |
| 16 | Command pub race | `probe15_16…` | pass | Partial: same — gate refusal proven, raced publish not constructed |

Count check: contract §10 lists 18 items (1–16 + 13b + 13c);
suite has 15 test fns (several probes share fns). Two probes
(13c linearization, 6-raced) have no faithful test.

## E. Public API changes to the frozen four — necessity verdicts

| Change | Location | Necessary? | Verdict |
|---|---|---|---|
| `Mutation::new`, `take_delivery` → `pub(crate)` | `command/executor.rs` | Yes — spine must construct/collect `Mutation` to run rev. 3.1 sequence | Acceptable; visibility-only, documented. Executor's own public sequence remains available and now *diverges* from the spine's (different idempotency semantics) — a host can still bypass the spine via `CommandExecutor`. Contract §2.1 "nowhere else" is therefore aspirational, not structural. |
| `ObservableQuery::reset_to_initial` → `pub` | `query/mod.rs` | Yes for §6.5 barrier | **Over-broad:** public means any code can reset any query at any time, bypassing scope discipline entirely. `pub(crate)` + spine-only exposure (or a spine-owned reset registry) would preserve the barrier. As public API it weakens the frozen Query contract's "one owner" story. |

Second_adapter compile-fail doctest unchanged; existing suites
green unmodified — that part of the claim is true.

## F. Host obligations vs reference adapter

| Obligation (README/contract) | Reference adapter satisfies? |
|---|---|
| Declared §5.3 mechanism | Yes — `BEGIN IMMEDIATE` + conditional UPDATE, stated in test header |
| Baseline read (§6.4): one snapshot or writer fencing | **No** — per-section read txs; gate-local fencing only (B3). README presents this as satisfied ("one read transaction/snapshot") — overclaim. |
| One transaction domain | Yes — same file, per-tx connections |
| Receipt retention independent | Yes — separate table, purge probe proves it |
| Snapshot coherence server-side | N/A (delegated) — correctly stated |
| Volatile/durable generation discipline | **No** — B5: rehydration stub; hosts must re-begin and orphan old records, undocumented |

## G. Known limitations (consolidated)

1. A1 gate reentrancy deadlock (bootstrap listener patterns).
2. A2 bootstrap success path untested; availability stale-derived.
3. A3/B1/B2 race probes prove weaker statements than §10 claims.
4. B3 baseline consistency is in-process discipline, not store
   atomicity; cross-process writers defeat it silently.
5. B4 ungated Query paths (`load`, `load_initial`, direct
   `CommandExecutor`, direct `reset_to_initial`) bypass spine
   publication/scope rules — "sealed" is currently convention on
   those paths, not structure.
6. B5 restart orphans pre-restart delivery records (generation
   advance on re-begin) — behaviour exists, is untested, and
   contradicts §7's rehydration text.
7. Empty canonical fingerprint accepted (collides distinct
   requests) — `execute` should reject empty `canonical_request`.
8. `scripts/check-boundaries.sh` has no rule over the new
   composition surface: nothing ratchets future bypasses back in.
9. README/contract status text ("implemented", "all 18 probes")
   overclaims relative to D above.

## H. Required before freeze (in order)

1. Fix A1 (reentrant/narrow gate) + add bootstrap-listener probe.
2. Fix A2 (post-apply re-derivation) + success-path probe.
3. Honest probes: true MVCC interleaving (A3), spine-path claim
   race (B1), post-guard linearization (B2), raced publication
   (15/16 as constructed races, not gate checks).
4. Decide B5: implement rehydration or amend §4.2/§7 + probe the
   orphaning behaviour explicitly.
5. Close or explicitly scope B4: gate or deprecate ungated paths
   for scoped data; narrow `reset_to_initial` visibility.
6. Reject empty fingerprints; correct §6.4/README fulfilment
   claims to match B3 reality (or implement single-read-tx).
7. Re-audit; only then revisit the freeze.

**Freeze verdict: WITHHOLD.** The design remains sound and the
core mechanisms (guard, receipts, canonical record, purge
survival) are genuinely proven on SQLite. What separates this from
"implemented" is that several headline guarantees are currently
held by discipline and assertion text rather than by construction
and faithful probes.
