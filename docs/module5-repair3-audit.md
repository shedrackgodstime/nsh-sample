# Module 5 Repair-Iteration-3 Audit (independent verification)

**Verdict: CONDITIONAL PASS — continue repairing (documentation
precision + minor strengthening); do not freeze yet.**

Independent re-verification of round-3 repairs (working tree on
`259fa03`, uncommitted) by direct source inspection against
[`composition-contract.md`](composition-contract.md),
[`module5-repair2-audit.md`](module5-repair2-audit.md), and the
actual Composition/Query/Readiness/Delivery implementations. The
repair dispositions were treated as claims to test, not evidence.
No implementation code was modified; no commits made.

Evidence run this session: `cargo test -p app-model` (69 + 6 +
**29 composition** + 4 + 8 + 2 + 2 + 4 + 5 + 1 doctests, all pass);
`--features tokio-watch` identical (71 unit, 29 composition);
`scripts/check-boundaries.sh` ok. Passing is necessary, not
sufficient — §4 judges each probe by what it actually exercises.

---

## 1. Owner-epoch fencing — verified in source, with caveats (M3)

- **Atomic durable claim.** Port: `claim_owner_epoch` inside the
  adapter transaction (`store.rs:59-66`). Reference adapter:
  `UPDATE owner_epoch = owner_epoch + 1` + read-back inside
  `BEGIN IMMEDIATE` (tests `SqlTx::claim_owner_epoch`), WAL/FULL —
  serialized across connections/processes sharing the file, durable
  on commit. `Composition::new` claims exactly once, before seeding
  readiness from the head (`spine.rs:238-247`). Crash after claim
  commit but before manager use: epoch durable, generation
  untouched; next construction claims epoch+1 and adopts — verified
  by construction, and by the restart probes. Crash *during* claim:
  transaction atomicity, no partial epoch.
- **Every path checks the epoch.**
  - Execute: guard tuple `(ns, gen, handle.owner_epoch)` is the
    first in-tx step, before receipt lookup (`spine.rs:539-557`) —
    stale epoch → typed `stale_scope`, zero writes (probed,
    DB-verified: no row, no receipt).
  - Claim: spine entry fast-path check (`665-678`) plus in-tx typed
    guard with `with_owner_epoch` (`682-687`, `delivery/mod.rs:397`)
    as the claim transaction's first step; stale → `ScopeStale`,
    attempt_count stays 0 (probed).
  - Initiation: typed guard with `(ns, gen, self.owner_epoch)`
    before transport (`705-714`); `Stale` → `ScopeStale` outcome,
    transport never invoked (probed cross-instance).
  - Bootstrap: entry epoch check before load/fetch (`742-747`,
    fetch-not-called asserted), apply guard carries handle epoch
    (`777-791`), raced epoch theft between entry and apply is
    caught by the in-tx guard.
  - Adoption: `epoch_current` gates both `rehydrated_handle`
    (incl. re-read under transition, `352-358`) and the `begin_scope`
    adoption fast path (`405-429`); fenced same-namespace begin is a
    genuine switch that re-claims the epoch in the advance tx —
    the correct fencing behaviour, probed.
  - Publication: `head_is_handle` includes epoch (`474-483`).
  - Stale-vs-new-owner races: epoch theft between fast-path check
    and in-tx guard is caught by the guard on every path above;
    between adoption head-read and handle return the returned
    handle may already be epoch-stale, but every use site then
    refuses typed — safe, if surprising (minor m2).
- **Epoch-0 isolation is documentation-only (M3, §2).**

## 2. Findings

### Blocking

None found. All round-2 blocking mechanisms (dispatch-under-gate,
unfenced multi-instance adoption, closure-fed availability,
two-transaction claim description, misplaced probe-13c window,
forgeable tokens) are eliminated in source, subject to the major
wording/isolation caveats below.

### Major

**M1. §6.5 overclaims atomicity for non-listener observers.**
Contract lines 639–640: "There is no instant at which an old-scope
snapshot is presented under the new scope, nor a mixed-generation
query set." The swap-all phase (`begin_scoped_reset`, query/mod.rs
1175–1200) swaps queries one inner-lock at a time under the spine
gate, but `ObservableQuery::snapshot()` and tokio-watch `borrow()`
do not take the spine gate. A host thread polling snapshots during
`begin_scope` can observe q1=`Unresolved`@new-stamp alongside
q2=old-scope Ready, and during mirror-all a watch poller can see
mixed watch values. The *listener-dispatch* guarantee is real and
probed (dispatch starts only after all swaps+mirrors); the
unconditional instant claim is not achievable with per-query
snapshot handles and is not what the code provides. **Repair:**
scope §6.5 wording (and §4.3 step 3) to listener/watch *dispatch*
observation, and state the host obligation that synchronous
snapshot polling racing a transition may observe it in progress.
Notification-driven presentation (the intended consumer) is
unaffected.

**M2. "Listener callbacks cannot deadlock the transition" is
unconditional in the contract (§6.5 lines 631–632) and false.**
A listener that synchronously republishes/reloads *its own* query
deadlocks on that query's delivery lock, which `dispatch()` holds
across listener callbacks (query/mod.rs:721, 730–734). During
transition dispatch the `transitioning` flag is held, so the wedge
is permanent for the instance (all later transitions reject,
adoption fast-path may still answer). The restriction is
**necessary** under the frozen Query design — the delivery lock
serializes dispatch against subscribe/replay sections
(`in_delivery`, 623–631), and removing it is a frozen-semantics
change — and it *is* documented in the Query module docs
(lines 28–31, 542). But neither the composition contract nor the
README carries the obligation for spine listeners, while §6.5
claims non-deadlock blanketly. **Repair:** narrow the claim and
add the explicit host obligation (same-query synchronous
republish from a listener — including reset-dispatch listeners —
is forbidden; defer it).

**M3. Epoch-0 / partial fencing is silent, not structurally
isolated.** (a) `Composition::new` does `unwrap_or(0)` on claim
failure (`spine.rs:238-239`): an adapter whose `claim_owner_epoch`
returns the default `Err` yields an unfenced instance with no
signal at construction beyond the `owner_epoch()` accessor a host
must remember to check. (b) Worse, a Delivery adapter that
implements only `guard_scope` (generation) but not the typed
epoch override silently loses *claim* fencing while execute/
initiation fencing (CompositionStore guard) works — partial
fencing that looks complete. The trait docs do say spine adapters
MUST override (`delivery/mod.rs` typed-guard docs), and the
contract labels epoch-0 logic-only, so a doc-following host is
safe; but nothing structural separates the modes. **Repair
direction:** drop the default `Err` on `claim_owner_epoch`
(it is Module 5's own port, not a frozen module — required
method), and/or make the Delivery typed guard required for spine
use with the epoch parameter non-ignorable; at minimum state in
README host obligations: assert `owner_epoch() > 0` in production.

### Minor

- **m1. Probe quality gaps** (§4): concurrent-construction race
  never executes with the collected handles; token-forgery probe's
  isolation leg is trivially true (foreign coordinator is a
  different object); `repair_b1_gate_panic…` panic leg injects no
  panic; probes 15/16 remain gate-level constructions, not raced
  loader threads.
- **m2. Adoption can return an already-stale-by-epoch handle** if
  another instance claims between head-read and return (safe:
  all uses fence typed; surprising `Ok`).
- **m3. Attempt epoch semantics undocumented:** `attempt_guarded`
  guards with the *attempting instance's* epoch, not the claim's
  origin epoch — a current owner may complete a predecessor's
  claim (claim-token fencing still applies). Safe; should be
  stated.
- **m4. Reference fixture source is not §6.4-capable**
  (`ProfileSource` reads per-query fresh connections). Sequential
  probes are unaffected; adopters copying the pattern would not
  get store-snapshot coherence. README states the requirement;
  the fixture could carry a comment.
- **m5. `try_transition` also rejects on brief gated reads**
  (round-2 m-1, still present): a transition racing
  `publication_allowed`'s microsecond gate hold rejects
  spuriously. Documented semantics, typed, safe.
- **m6. Cross-instance listener re-entry:** a listener during
  instance A's dispatch calling instance B's `begin_scope`
  succeeds (B's flag is separate) and advances the durable head;
  A's remaining dispatches still deliver N+1 `Unresolved`
  notifications while the head is N+2. Fencing makes subsequent
  A operations stale; the notifications themselves are per-query
  coherent. Host misuse (two live instances), noted for the
  record.

## 3. Previous-finding verification

| ID | Verdict | Source evidence |
|---|---|---|
| R2-B1 atomic invalidation | **Verified for dispatch observers** (M1 for pollers) | Swap-all→mirror-all→gate-release→dispatch-all: `begin_scoped_reset` (query 1175), `apply_scoped_reset` (`spine.rs:295-301`), gate released before `dispatch_all`; `transitioning` held across dispatch, cleared by `TransitionGuard::drop` (124–133) on every return/panic path; listener panics caught in `dispatch` (731–753) |
| R2-B2 cross-instance | **Verified** (M3 caveat) | Epoch claim `spine.rs:238`, guards at execute 554 / claim delivery 397 / initiation 708–714 / apply 783, adoption checks 328/407, `head_is_handle` 474 |
| R2-M2/R2-M3 bootstrap | **Verified** (manager level) | `load_initial_scoped_epoch` (query 1260–1292): prepare+activate+outcome-read under `run_lock`, dispatch after release; spine has no outcomes closure (731–755, 808–813). Scope transitions during epoch suppress activation + token gate drops bootstrap; epoch theft caught at apply guard |
| R2-M4 probe 13c | **Verified genuine** | Adapter pauses in first DeliveryStore tx (coordinator inspect, after spine guard tx) pre-BEGIN; switch commits while transport asserted not-yet-run; completion + exactly-one-send asserted |
| R2-M5 token forgery | **Verified in source** (probe partial, m1) | `issuer` field in derived equality (readiness 47–53), `is_current` uses `==` (354–359), fields private, `rehydrate_scope` `pub(crate)`. `matches()` (64–66) is ns/gen-only by design (authority checks are string-based, not token-based) — no bypass found |
| R2-M1 claim docs | **Verified** | Single tx in code (delivery 385–399) and docs (claim_next doc, §5.6.1, spine 657–664) agree |
| §6.4 store snapshot | **Sufficient as stated, delegated correctly** | Requirement (one read tx or writer fencing) is sufficient; spine guarantees manager-epoch derivation coherence, source snapshot is the declared host capability (contract §6.4 round-3 text accurate on this split) |

Panic/early-return audit of the transitioning flag: every exit
from `begin_scope`/`clear_scope`/`rehydrated_handle` drops
`TransitionGuard` (flag cleared) and, if not yet released,
`GateGuard` (Condvar notify). Panic during swap/mirror unwinds
through both Drops; `stamped_generation` is set only after
mirror-all, so a panic there leaves stamp stale → next adoption
re-resets (recoverable, not wedged). Panic in listeners is caught
per-listener in `dispatch`. The only permanent-wedge path is the
M2 self-deadlock, which is a host contract violation, not a panic.

Run-lock scope: epoch derivation holds `run_lock` across prepare
(source `execute` — host contract forbids manager re-entry from
loaders, query docs 25–27, unchanged frozen semantics), activate,
and outcome snapshot reads. Direct-handle writers (refresh APIs)
bypass `run_lock` by frozen design; under composition hosts those
are ungated standalone paths (accepted limitation, §5).

## 4. Probe-to-guarantee mapping (29 composition tests)

| Test | Genuinely proves | Caveat |
|---|---|---|
| probe01 MVCC race | Stale-snapshot guard refusal, zero writes | ✓ |
| probe02 restart monotonicity | Adoption (no advance) + switch advances once | ✓ |
| probe03 crash-after-commit | Committed row+record durable across reopen | Store-level only |
| probe03_restart_replay | Fresh manager+bootstrap surfaces row | ✓ |
| probe04/05 rollback+duplicate | Failed commit lands nothing; dup reproduces outcome | ✓ |
| probe06_08 mismatch/stale | Drops applied nothing | Raced-guard half sequential |
| probe07 torn apply | Rollback all sections | ✓ |
| probe09 offline | Blocked vs Degraded on real outcomes | ✓ (now spine-derived) |
| probe10_13 retention/guards | Paused old records; new scope claims none | ✓ |
| probe11 canonical record | Byte-identical identity across restart | ✓ |
| probe12_13c purge fidelity | Receipt-alone reconstruction, empty delivery table | ✓ strongest probe |
| probe13 claim race | Exactly one winner, real connections | ✓ |
| probe13b key reuse | Typed rejection, original intact | ✓ |
| probe13c initiation | Post-guard/pre-invoke switch: one send, Completed | ✓ rewritten, genuine |
| probe14 baseline | Store batch cannot tear | Not bootstrap (by design, §3) |
| probe15_16 ×2 | Invalidation + stale publish refused | Sequential/gate-level; raced-loader half unconstructed |
| bootstrap_success | Ready reachable, rows applied | Post-apply outcomes are KnownEmpty (kv≠sections) — Ready path exercised, data-present derivation not |
| rehydration | Adoption w/o advance; record claimable | ✓ |
| empty fingerprint | Pre-tx typed rejection | ✓ |
| repair_b1_nested | Nested typed rejection, gen +1 exactly | ✓ |
| repair_b1_gate_panic | 8-thread race resolves ≥1 win | Panic leg nominal (no panic injected) |
| repair_b2 adoption | Idempotent; progress preserved; claimable | ✓ real outcomes now |
| repair_b3 typed stale | ScopeStale typed; attempt_count 0 | Sequential ordering, not barrier race |
| repair_r2b1_atomic | Listener sees fully switched set; nested reject; gated read ok | ✓ fails on sequential reset |
| repair_r2b2_cross_instance | All five fenced ops refuse typed; owner adopts+claims; clear+re-begin gen+2 | ✓ comprehensive |
| repair_r2b2_race | Monotonic gen; exactly one current handle | Does not execute with handles (m1) |
| repair_r2m2_epoch | Baseline = activated epoch despite mid-dispatch flip+republish | ✓ fails on post-dispatch re-read ([false,true]) |
| repair_r2m5_token | Foreign token ≠ genuine (issuer) | Isolation leg trivial (m1) |

Tests that would still pass if the guarantee were broken:
`repair_r2b2_race` (execute-level fencing), `repair_r2m5`
(isolation leg), `repair_b1_gate_panic` (panic leg), probes
15/16 (raced-load half) — and probe14 *wrt bootstrap* by design.

## 5. Remaining host obligations

1. Epoch-capable adapter in production: assert
   `owner_epoch() > 0`; Delivery adapter must override the typed
   guard (epoch conjunct) — see M3.
2. Listeners must not synchronously republish/reload their own
   query (frozen Query rule; composition contract to state it) — M2.
3. Snapshot polling racing a transition may observe it in
   progress; presentation should key off notifications — M1.
4. Snapshot-capable source/store for §6.4 (one read tx or writer
   fencing); per-query fresh-connection sources must not claim
   baseline coherence.
5. One owning instance at a time: constructing a replacement
   supersedes (fences) the old by design; two live instances are
   safe-but-stale, not supported usage.
6. Scoped work through spine entries; frozen unscoped paths
   remain standalone surface. `attempt_after_initiation` public
   (accepted convention).
7. Loaders (`Query::execute`) must not call back into the manager
   (frozen Query host rule; run-lock sections assume it).

## 6. Recommendation

**CONDITIONAL PASS — do not freeze yet.** Round 3's mechanisms are
sound in source: epoch fencing reaches every guard, invalidation
is dispatch-atomic, bootstrap outcomes are epoch-derived, tokens
are issuer-bound, and probe 13c finally constructs its named
window. What remains is precision, not mechanism: narrow §6.5's
atomicity/non-deadlock claims to what the code provides (M1, M2),
close the silent epoch-0/partial-fence modes (M3), and strengthen
the three weak probes (m1). That is a small documented delta —
fix M1–M3 wording/obligations (code change only if M3 is taken
structurally), then a delta-only re-audit. Freeze after that.
