# Module 5 Repair-Iteration-2 Audit (independent verification)

**Verdict: CONDITIONAL PASS — continue repairing; do not freeze yet.**

This audit independently re-verifies the round-2 repairs (working
tree on `259fa03`, uncommitted) against
[`composition-contract.md`](composition-contract.md),
[`module5-audit.md`](module5-audit.md),
[`module5-audit-superseded.md`](module5-audit-superseded.md), and
[`module5-post-repair-audit.md`](module5-post-repair-audit.md) by
direct source inspection. It assumes nothing in the repair report
is correct. No implementation code was modified; no commits made.

Evidence run this session: `cargo test -p app-model` (69 + 6 +
**24 composition** + 4 + 8 + 2 + 2 + 4 + 5 + 1 doctest, all pass);
`--features tokio-watch` identical (71 unit); `check-boundaries.sh`
ok. Passing is necessary, not sufficient — §4 judges each probe by
what it actually exercises.

---

## 1. Findings

### Blocking

**R2-B1 (A1 residue, narrowed). The gate is now Condvar-backed and
reentrant — but `begin_scope`/`clear_scope` still dispatch to
listeners while holding it.**
Both transition paths call `reset_all_scoped` **inside** the gate
(spine.rs:272 adoption path, :292 switch path, :309 clear path),
and each reset dispatches synchronously to query listeners
(`reset_to_initial_scoped` → `dispatch`). A listener that calls
`begin_scope` now gets a clean typed rejection — the deadlock is
gone and the nested-transition semantics are correct in isolation.
What remains: a listener calling `publication_allowed`,
`publish_scoped`, `claim_next_guarded`, or `attempt_guarded`
re-enters the gate (depth++) and proceeds — safe from deadlock,
but the transition barrier's "invalidate before exposure" window
now contains arbitrary listener re-entry into spine operations
against a half-switched state (durable head already advanced,
readiness already re-seeded, some queries not yet reset). The
contract's §6.5 rule 2 ("invalidates … before any new-scope state
becomes observable") is violated in the small: during the reset
loop of query 1, query 2 still shows old-scope data while query 1
already shows `Unresolved` under the new token. No probe
constructs multi-query reset ordering. **Repair direction:** drop
the gate before reset dispatch (stamps already suppress stale
publication; the barrier needs the durable advance + stamp, not a
held lock), or document the per-query visibility window as
accepted semantics with a probe. Neither is done today.

**R2-B2 (B-2 residue). Rehydration is idempotent only per-instance;
adoption can still erase progress across instances, and
`begin_scope` adoption requires a seeded instance.**
`rehydrated_handle()` correctly preserves progress when readiness
is already seeded at that token. But `Composition::new` seeds
readiness *unconditionally* from the head — a second `Composition`
over the same store (e.g. a rebuilt host) starts at
`Starting/Unknown` regardless of the first instance's `Degraded`
progress, and its `begin_scope(same_namespace)` adoption path
requires `seeded == true`, which a *fresh* instance satisfies only
because `new()` seeded it — two racing instances can each adopt,
each believe it owns the scope, and interleave commands under the
same generation with no fencing between them. The contract's
one-spine assumption (§8, one composition domain) is unstated as
a host obligation: exactly one live `Composition` per store.
**Repair direction:** state single-instance-per-store as a binding
host obligation in README/contract, or fence adoption with a
store-level owner epoch. Probe must assert the second-instance
behaviour explicitly either way.

### Major

**R2-M1 (B-3 residue). Typed guard outcome is correct in the claim
path; the spine's pre-guard was removed, but the initiation guard
still conflates.** `attempt_guarded` maps `guard_scope` Err → 
`DeliveryError::Store` and false → `ScopeStale` outcome — correct
split there. But `claim_next_guarded`'s doc still claims a
"spine guard transaction → claim transaction" ordering that the
code no longer performs (single claim tx now). Stale text, not
stale behaviour — fix the doc or the claim will be re-litigated
from the comment.

**R2-M2 (M-1 residue). Availability now derives from query
outcomes — but the outcomes closure is host-supplied fiction in
tests and unaudited in production shape.** Bootstrap takes
`query_outcomes: &dyn Fn() -> Vec<(String,bool)>` from the caller;
nothing ties its result to actual query snapshots. A host can pass
arbitrary booleans and `Ready` follows. The spine should derive
outcomes itself from the manager's scoped snapshots (it owns the
manager) — the closure seam reintroduces exactly the
host-convention weakness B4 was meant to close. In tests,
`query_outcomes(false)` returns present=true unconditionally,
which is why the success probe passes regardless of store state.

**R2-M3 (M-2 residue). Composite baseline still reads twice — now
the two reads are load + closure.** Step 2 does
`load_initial_scoped` (query snapshot state) and then invokes the
host closure for outcomes; a writer committing between the load
and the closure call makes availability describe a different
instant than the loaded queries. Probe 14 proves the *store batch*
cannot tear; it does not prove bootstrap's composite read cannot.
The end-to-end torn-baseline test required by the task does not
exist against `bootstrap` itself.

**R2-M4 (M-4 residue). Linearization probe proves post-initiation
completion, not the guard→invoke window.** The switch is
constructed *inside* transport. Between guard commit and transport
entry there is still an unconstructed window (guard tx commits →
switch commits → transport called): code inspection shows the
attempt proceeds (no recheck), which matches §5.6.2, but no probe
places the switch in that window deterministically (barrier
thread). The claim "constructs post-guard switch" in dispositions
is accurate only for the inside-transport construction.

**R2-M5 (M-3 residue). `ScopeHandle` is opaque for construction
but its accessors expose forgeable inputs elsewhere.**
`readiness_token()` returns `&ScopeToken`, and `ScopeToken` itself
is constructible via `ReadinessCoordinator` — a host holding a
coordinator can mint a token equal to a handle's and drive
readiness events directly, bypassing spine transitions entirely.
Opacity of the handle prevented the *reported* forgery; the token
remains a public currency. Either seal token construction
(crate-private fields already — check: `ScopeToken { namespace,
generation }` fields are private to readiness/mod.rs, but
`begin_scope`/`rehydrate_scope` are public constructors-in-effect)
or record readiness-token forgery as an accepted host convention.

### Minor

- **m-1.** `Gate::lock` cross-thread wait loop re-checks correctly
  under Condvar, but `try_transition` returning `None` also fires
  for *unrelated* gated sections (`publication_allowed` holds the
  same gate briefly) — a transition attempted during a microsecond
  publication check rejects spuriously. Acceptable semantics,
  but undocumented: transitions contend with reads, not only
  transitions.
- **m-2.** `reset_to_initial` (legacy, stamp 0) still exists
  `pub(crate)`; spine never calls it. Dead weight or trap —
  remove or document retention reason.
- **m-3.** Probe 3's replay now goes through bootstrap (better),
  but still asserts via raw snapshot of one query; full manager
  restart with listener observation remains unconstructed.
- **m-4.** `probe14` header comment still describes gate-fencing
  argument from the previous round; code now proves store-batch
  atomicity. Comment drift only.
- **m-5.** `begin_scope` adoption path calls `reset_all_scoped`
  even when adoption is a no-op for an already-seeded manager
  (extra dispatch round on every restart-path begin). Harmless;
  note cost.

### Informational

- Frozen diffs since `259fa03`: **Delivery only** (typed guard +
  post-initiation entry, +49/−12). Query/Readiness/Command
  untouched this round — scoped machinery from round 1 stands.
  Standalone suites green unmodified, both configurations.
- `ScopeHandle` opacity + typed `TransitionError` are genuine
  improvements: nested transitions can no longer silently advance
  the durable generation (probe proves generation +1 exactly).

## 2. Previous-finding verification

| ID | Verdict | Evidence |
|---|---|---|
| A1 gate deadlock | **Partial** (R2-B1) | Condvar + reentrancy eliminate deadlock; dispatch-under-gate window remains |
| A2 bootstrap Ready | **Mostly** (M-1/M-2) | Ready reached on post-apply outcomes; outcomes source is host closure |
| A3 MVCC interleaving | **Verified** | Deferred-tx snapshot → switch → guard refusal (specific errors only, M-5 from prev. round fixed) |
| B1 in-tx claim guard | **Verified** (R2-M1 doc only) | Hook inside claim tx; typed stale propagates; attempt_count probe asserts no consumption |
| B2 linearization | **Mostly** (R2-M4) | No post-guard recheck in code ✓; probe window misplaced by one step |
| B3 baseline snapshot | **Partial** (R2-M2) | Store batch atomic ✓ detector can fail ✓; bootstrap composite still two reads |
| B4 ungated paths | **Partial** | Reset narrowed ✓; handle opaque ✓; token forgery + unscoped public paths remain (M-3/R2-M5) |
| B5 rehydration | **Partial** (R2-B2) | Adoption idempotent per-instance ✓; single-instance assumption unstated |

## 3. Additional corrections verification

- **Empty fingerprint:** rejected pre-tx, typed ✓ probed ✓.
- **Key reuse:** typed rejection, original untouched ✓ probed ✓.
- **Duplicate fidelity:** receipt-only reconstruction incl.
  explicit purge case ✓ (strongest probe, unchanged).
- **Scoped publication:** atomic stamp-at-swap ✓ in code;
  suppression across swap/dispatch/mirror ✓ by construction;
  availability inheritance ✗ (R2-M2/M-1: outcomes are
  closure-supplied, not snapshot-derived).
- **`snapshot_sections`:** one real read tx ✓ inspected +
  detector probe ✓.
- **Host obligations vs adapter:** §5.3 mechanism declared ✓;
  §6.4 batch honoured by adapter ✓; single-instance obligation
  missing from docs (R2-B2); reset-under-gate behaviour
  undocumented (R2-B1).

## 4. Probe-to-test traceability (24 tests)

Adapter for all rows: durable SQLite reference adapter unless noted.

| # | Test | Genuinely proves | Caveat |
|---|---|---|---|
| 1 | `probe01…` | Stale-snapshot guard refusal (specific errors); stale handle rejected, zero writes | ✓ now faithful |
| 2 | `probe02…` | Adoption (not advance) + genuine switch advances once | Updated to repaired semantics ✓ |
| 3 | `probe03_restart_replay…` | Fresh manager + bootstrap surfaces committed row | Single-query observation |
| 4 | `probe04…` (a) | Injected commit failure → nothing lands | Publication absence via counts |
| 5 | `probe04…` (b) | Duplicate reproduces `Enqueued` | ✓ |
| 6 | `probe06_08…` | Mismatch + stale-generation drops | Raced guard conjunct still sequential |
| 7 | `probe07…` | Apply failure rolls back all | Fail-flag injection |
| 8 | `probe06_08…` | Namespace mismatch drop | ✓ (now also transitions readiness, m-1 fixed) |
| 9 | `probe09…` | Blocked vs Degraded | ✓ |
| 10 | `probe10_13…` | Retention paused; new scope claims none | ✓ |
| 11 | `probe11…` | Canonical identity across reopen | ✓ |
| 12 | `probe12_13c…` | Receipt survives purge; fidelity from receipt | ✓ |
| 13a | `probe13_claim_race…` | Spine-guarded claim: exactly one winner | Between-guard window via B-3 probe instead |
| 13b | `probe13c_initiation…` | Post-guard switch does not abort; transport once | Window = inside transport (R2-M4) |
| 13b′ | `probe13b…` | Key-reuse rejection | ✓ |
| 13c′ | `probe12_13c…` | Explicit purge fidelity | ✓ |
| 14 | `probe14…` | Store batch cannot tear (detector can fail) | Not bootstrap composite (R2-M2) |
| 15 | `probe15_16…` | Invalidation + stale publish refused | Gate-level, not raced load |
| 16 | `probe15_16…` (constructed) | Commit-then-switch-then-publish suppressed | Sequential construction |
| A2 | `probe_bootstrap_success…` | Ready reachable, rows applied, phase Ready | Outcomes via closure (R2-M2) |
| B5 | `probe_rehydration…` | Adoption w/o advance; old record claimable | Per-instance (R2-B2) |
| §5.4 | `probe_empty_fingerprint…` | Empty fingerprint rejected | ✓ |
| B-1 | `repair_b1_nested…` | Nested transition typed rejection; gen +1 exactly | Listener armed during reset ✓ |
| B-1 | `repair_b1_gate_panic…` | 8-thread transition race resolves, ≥1 win | Panic leg is nominal (no panic injected) |
| B-2 | `repair_b2…` | Idempotent adoption; progress preserved; records claimable | Single-instance only (R2-B2) |
| B-3 | `repair_b3…` | Typed `ScopeStale`; no attempt consumed | Deterministic ordering, not barrier race |

Tests passing without exercising claimed condition: probe14 wrt
bootstrap (R2-M2), probe15/16 wrt raced publication (gate-level),
probe13c wrt guard→invoke window (R2-M4), B-1 panic leg nominal.

## 5. Remaining host obligations and limitations

1. Exactly one live `Composition` per store (R2-B2) — must become
   a stated obligation or be fenced in-store.
2. Composition hosts route scoped work through spine entries;
   frozen unscoped paths remain public (standalone use preserved).
3. `query_outcomes` closure must be snapshot-derived by the host
   until the spine derives it itself (R2-M2); drop the closure
   seam when the spine owns outcome derivation.
4. Snapshot-capable store required for §6.4 batch consistency;
   per-section adapters must fence writers.
5. Mid-barrier listener re-entry into gated reads is permitted by
   reentrancy but its semantics (observing half-switched query
   set) need a documented rule (R2-B1).

## 6. Recommendation

**CONTINUE REPAIRING — do not freeze.** Round 2 eliminated the
spin gate, the stale-availability derivation, the sequential-only
probe 1, the untyped claim failure, and the rehydration stub —
real progress, all verified in source. What remains is narrower
and sharper: dispatch-under-gate during transitions (R2-B1),
single-instance assumption (R2-B2), misreported stale claims in
one doc path (R2-M1, behaviour correct), closure-fed availability
(R2-M2), forgeable readiness tokens (R2-M5), and three probes
that prove adjacent statements rather than their named windows
(R2-M4, probe14-bootstrap, probe15/16 races).

Smallest sufficient next iteration: drop gate before reset
dispatch + multi-query invalidation probe (R2-B1); single-instance
obligation or owner epoch + second-instance probe (R2-B2);
spine-derived query outcomes (R2-M2); barrier-constructed
guard→switch→invoke and bootstrap torn-baseline probes
(R2-M4/M-2). Then re-audit only those deltas.
