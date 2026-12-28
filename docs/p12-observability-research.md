# P-12 Research: Blind Testing / Low Development Observability

Status: research note (no solution chosen). Scope: reusable Rust apps built on `app-model` (not app-specific).
M9 consolidation (embedded-library investigation, provisional): [`module9-diagnostics-contract.md`](module9-diagnostics-contract.md).

Problem (from `docs/PROBLEMS.md` P-12): behavior changes are hard to understand/reproduce/localize without guess-run-rebuild loops. Needed properties: observable execution, inspectable state, deterministic reproduction, failure localization, fast feedback, runtime "why" introspection.

## 1) What professional / enterprise teams do

### A. Deterministic Simulation Testing (DST) / controlled execution
- Run the system under a single controlled scheduler with simulated time, seeded randomness, and simulated I/O/faults so failures are reproducible from a seed/scenario.
- Used in high-reliability systems (FoundationDB-style). Core idea: control **execution, entropy, time, I/O**.
- Scenarios are explicit scripts (interleavings/fault points), not accidental timing. Failures carry a seed/schedule for replay; shrinking/minimization reduces to a minimal reproducer.
- Property/invariant oracles run inside simulation (safety/liveness/local checks), not only end-to-end assertions.

### B. Structured telemetry as data (not ad-hoc logs)
- Emit structured events/spans with typed fields (ids, operation, outcome, reason, duration, state transition). Spans model causality/temporality; events mark facts.
- "Why" requires decision records (e.g. rejected because stale claim / budget exhausted / policy gate) — a debugger cannot recover decisions never recorded.
- Stable/redacted fields; deterministic ordering where possible; avoid noisy string-only logs.

### C. Inspectable state / explainability
- Expose state snapshots and decision evidence for tests/tools (queues, claims/generations, attempts, budgets, reconciliation outcomes, policy decisions).
- Runtime introspection answers "why/not": why not claimed, why uncertain, who owns, why rejected, which transition happened.

### D. Test strategy for fast feedback
- Test pyramid: many fast deterministic unit/property tests at module boundary; fewer integration/device/end-to-end runs.
- Property-based tests for invariants over many inputs/sequences. Snapshot/golden tests for large structured outputs.
- Concurrency permutation/model tests for lock/atomic interleavings (small critical primitives).
- Fault injection (timeout, disconnect, reorder, partial failure) under control.
- Keep expensive runs (device/full integration) for confidence, not first feedback.

### E. Engineering workflow practices
- Reproduce first (seed/scenario), then fix, then keep regression as deterministic test.
- Assertions/invariants close to state transitions (fail loud, localize early).
- Separate concerns: production observability (safe/redacted/stable) vs dev/test diagnostics (rich but controlled).

## 2) Rust ecosystem (libs / guides / docs) relevant to P-12

> Not decisions; options to evaluate against app-model constraints.

### Deterministic simulation / concurrency / async
- **`madsim`** (https://github.com/madsim-rs/madsim) — deterministic tokio-like simulation; intercepts time/net/fs/rand primitives; used by RisingWave etc. Good when async runtime is tokio-shaped.
- **`turmoil`** (https://github.com/tokio-rs/turmoil) — deterministic simulation of hosts/network/time for async Rust; good for networked/distributed scenarios.
- **`loom`** (https://docs.rs/loom, https://github.com/tokio-rs/loom) — exhaustive permutation testing for concurrent Rust primitives under C11 memory model; best for small sync/atomic/state-machine primitives, not whole app.
- **`shuttle`** (https://github.com/awslabs/shuttle) — randomized/concurrency testing for Rust; explores schedules (less exhaustive than loom, often more scalable).
- **`proptest`** (https://docs.rs/proptest) — property-based testing / shrinking; good for invariant+input-sequence generation.
- **`tokio` test util / `tokio::time::pause`** — deterministic time in async tests (when using tokio).
- DST guides: https://s2.dev/blog/dst, https://risingwave.com/blog/deterministic-simulation-a-new-era-of-distributed-system-testing (and part 2), https://sled.rs/simulation.html (simulation guide).

### Tracing / structured diagnostics
- **`tracing`** (https://docs.rs/tracing) — structured spans/events; ecosystem standard. Can emit typed fields and span trees.
- **`tracing-subscriber`** — fmt/json/layered subscribers; test capture.
- **`tracing-test`** / test subscribers — capture spans/events in tests for assertions.
- **OpenTelemetry (`opentelemetry`, `tracing-opentelemetry`)** — export traces/metrics when needed (prod/dev tooling); heavier than needed for unit determinism.
- Guidance: https://oneuptime.com/blog/post/2026-01-07-rust-tracing-structured-logs/view, https://docs.rs/tracing/latest/tracing/

### Snapshot / assertion / fast feedback
- **`insta`** (https://insta.rs) — snapshot/golden tests for structured outputs; good for state/trace snapshots.
- **`cargo-nextest`** (https://nexte.st) — faster/clearer test runner, per-test process isolation.
- **`pretty_assertions`** / `assert_matches` — readable failures.
- **`criterion`** — benchmarks/regression (perf feedback, separate concern).

### Fault injection / scenario harness patterns
- Seeded RNG + explicit fault plan (drop/delay/reorder/timeout/partial write) injected at boundaries.
- In-memory fakes for clock/network/storage with deterministic control (app-model already uses fake-clock style in tests; generalize as reusable harness).
- "Record/replay" trace: log typed events; replay schedule/inputs where feasible.

## 3) What this means for `app-model` (research implication, not decision)

- P-12 fits as an `app-model`-level reusable capability (module/crate candidate) because fetch/lifecycle/command/delivery/recovery problems recur across apps.
- The core need is a **deterministic scenario harness + typed decision/transition records + inspectable state snapshots** at app-model boundaries.
- External tools (`tracing`, nextest, proptest, loom/shuttle, madsim/turmoil) can help, but app-model must expose/record the *right facts* (decisions, state transitions, reasons) or tools have nothing meaningful to observe.
- Design tension to resolve during next research: production-safe diagnostics vs rich dev trace; runtime overhead; deterministic model vs real runtime.

## 4) Next research steps
1. Collect concrete "why" questions per app-model module (fetch/lifecycle/command/delivery/query/recovery).
2. Evaluate DST fit for app-model's execution model (clock/async/IO boundaries) and compare madsim/turmoil/custom harness.
3. Define minimal typed trace/inspection schema (events + state snapshots) that answers those questions.
4. Prototype one scenario harness on a known race/decision path (deterministic, replayable, localized failure).
5. Measure feedback loop (targeted test time vs full build/integration) and set a fast path.

## 5) Pass 2 — app-model "why" questions (per module boundary)

These are the questions a dev/test/harness must answer without rerunning blindly. They define what must be observable/inspectable.

### Fetch orchestration (`fetch_orchestration`)
- Why was work admitted / deferred / rejected / preempted?
- Which policy gate blocked it (budget, scope, freshness, host policy, entitlement/session)?
- Which waiter/registration/episode/trigger owned the decision? what was the effective class/priority?
- Why was a result stale/ignored (scope/stamp/episode mismatch)?
- Why did retry/backoff happen (or not)? what budget was charged?
- State to inspect: registrations, waiters, episodes/sessions, budgets/counters, trigger/latch state, pending admissions, preemption/cancel records.

### Lifecycle (`lifecycle`)
- Why did work start / wait / block / fail dependency evaluation?
- Which dependency was missing/failed/uncertain? what was the evaluation result?
- Which concurrency/scope limit applied? who owns the slot?
- Why was missed periodic occurrence handled as it was?
- State to inspect: work definitions/states, dependency graph outcomes, scope lifecycle, transfer records, waiting reasons.

### Delivery (`delivery`)
- Why was an attempt claimed/not claimed? who owns claim (id/generation)?
- Why was evidence accepted/rejected as stale/duplicate/conflicting?
- What was external certainty before/after reconciliation?
- Why was outcome terminal/retryable/uncertain?
- State to inspect: stored records, claim info/generation, intent payload metadata, attempt outcomes, reconcile outcomes.

### Command (`command`)
- Why accepted/rejected/failed? which validation/precondition gate?
- Was local commit applied? was delivery enqueued? was it deduped/already applied?
- Which scope/operation id was used? what was the outcome category?
- State to inspect: command context/scope, outbox record presence, commit/delivery result, rejection/failure code+typed problem.

### Query (`query`)
- Why is snapshot in this state (availability/freshness/activity/problem/recovery)?
- What triggered load/refresh/defer? what source/epoch won?
- Why was stale data kept or cleared (never cleared on refresh failure)?
- State to inspect: current snapshot, last success, active epoch/request, deferred reason.

### Composition / server truth / readiness
- Which fact source won (local/server/bootstrap)?
- Why is system/app/readiness in this state?
- Which composition step produced which snapshot/transition?

## 6) Pass 2 — DST fit for app-model

### What fits well
- `app-model` has explicit state machines and decision boundaries (admission, claim, reconcile, defer, preempt, commit) — good for deterministic simulation.
- Many bugs are interleaving/timing/budget/epoch/staleness bugs: DST is a strong fit.
- Existing fake-clock style tests indicate feasibility.

### Boundaries to control (simulated)
- **Time/clock**: single controlled clock for deadlines, backoff, freshness, timeouts.
- **Scheduling/interleaving**: deterministic executor for concurrent actors (workers, fetch completion, command dispatch, reconnect events).
- **I/O/faults**: storage results, transport outcomes, network availability, partial failures, duplicates, reordering.
- **Randomness/ids**: seeded ids/nonces where relevant.

### Practical fit options (to evaluate later)
- **Custom app-model harness (likely core)**: deterministic event queue + fake clock + scripted faults over pure/state-machine boundaries; no tokio dependency required for core logic.
- **Loom/Shuttle**: only for small concurrency primitives if introduced.
- **Madsim/Turmoil**: only if/where app-model/runtime uses tokio/network abstractions directly; may be too heavy for pure model logic.

### Constraint
App-model core should remain deterministic/testable without real network/runtime; simulation harness should drive it as a model.

## 7) Pass 2 — minimal typed trace / inspection schema (candidate shape)

No decision; candidate fields to answer the "why" questions.

### Trace event (typed)
- `ts_logical` / `tick` (deterministic)
- `module` (`fetch|lifecycle|delivery|command|query|composition`)
- `entity` (operation_id / registration_id / episode_key / query_id / scope)
- `event_kind` (state_transition | decision | gate_reject | claim | reconcile | io | fault_injected)
- `from` / `to` (for transitions)
- `decision` + `reason_code` (typed)
- `evidence` (small typed payload: claim_id/generation, budget, scope, epoch, problem, dependency outcome)
- `correlation_id` / `scenario_id` / `seed`

### Inspection snapshot (typed, test-facing)
- per module: current records + derived "why not eligible" / "why blocked" view
- fetch: registrations/waiters/episodes/budgets/trigger state/pending decisions
- lifecycle: work states/wait reasons/dependency eval/slots
- delivery: record + claim + certainty + last evidence/outcome
- command: outcome + commit/delivery/dedupe info
- query: snapshot + active load epoch + last trigger/deferral reason

### Scenario harness (candidate)
- given: initial state + seed + clock
- when: scripted events (`tick`, `complete_fetch`, `deliver_result`, `reconnect`, `crash_worker`, `duplicate_evidence`, etc.)
- then: assertions on state + trace contains expected decision reasons; replay same seed => same trace/outcome

### Design rules
- typed enums/fields, not free-form strings
- stable reason codes (testable)
- redaction-safe (no secrets/raw payloads)
- opt-in / low overhead in prod; rich in tests
- deterministic ordering

## 8) Pass 3 — app-model execution boundaries (verified in code)

Key fact: `app-model` core is **synchronous and port-based**, not tokio/async-native.
`Cargo.toml`: only optional `tokio` (feature `tokio-watch`, sync watch mirrors only).
Fetch doc: "The synchronous `turn()` is the semantics; the `tokio-watch` async driver is additive."

| Boundary (trait/port) | Where | Shape | Determinism lever |
|---|---|---|---|
| `Clock` (monotonic/wall) | `fetch_orchestration/types.rs` | sync trait | fake/virtual clock |
| `PlanStore` / `BlobStore` (tx closures) | `fetch_orchestration/plan_store.rs`, `blob.rs` | sync, atomic tx | in-memory clone-tx (`mem.rs`) |
| `LoadExecutor` / `TransferExecutor` | `fetch_orchestration/types.rs` | sync `fn run_*(&ArmContext)`, commit callback | scripted executor outcomes |
| `QueryProbe` | `fetch_orchestration/types.rs` | sync token/sample | scripted probe |
| `DeliveryStore` / `DeliveryTx` | `delivery/mod.rs` | sync atomic tx | in-memory fake |
| `LifecycleStore` / `DelegatedExecutor` | `lifecycle/mod.rs` | sync atomic tx / sync executor | in-memory fake |
| `CompositionStore`, `CommandRuntime` | `composition/store.rs`, `command/executor.rs` | sync tx ports | in-memory fake |
| `Planner::turn()` | `fetch_orchestration/planner.rs` | sync decision loop | call directly, step-by-step |
| Query observation | `query/mod.rs` | sync callbacks; owner-thread checks; optional `tokio-watch` mirror | direct snapshot reads |

### Existing deterministic assets (already reusable)
- `fetch_orchestration/mem.rs`: public in-memory `PlanStore`/`BlobStore` (clone-state tx, rollback on Err). Not `#[cfg(test)]`-gated.
- `fetch_orchestration/clocks.rs`: pure virtual clock domain / re-anchor computation (pure functions).
- Planner emits typed reports (`TurnReport`, `CancelReason`, tombstones, violations) — partial decision evidence already exists, but scattered.
- Tests already use fake clocks/executors and thread-scope concurrency probes.

### Nondeterminism hazards inside core (must quarantine for simulation)
- `SystemTime::now()` in id minting (`lifecycle` instance_id, `planner` epoch ids) — needs injected/seeded id source for replay.
- `HashMap`/`HashSet` iteration (server_truth, query delivery registry, admission graph) — iteration order can vary; simulation must sort, or core must prefer `BTreeMap`/sorted iteration on decision paths.
- Real threads in tests + `async_driver` thread/`Condvar`/`wait_timeout` — keep driver outside deterministic core; harness drives `turn()` directly.
- Owner-thread assertions in query/composition spine — harness must run on one thread (acceptable: DST is single-threaded by design, FoundationDB/TigerBeetle style).

## 9) Pass 3 — harness option evaluation (against verified boundaries)

| Option | Fit for app-model core | Verdict (research) |
|---|---|---|
| **Custom deterministic harness over ports** (virtual clock + in-memory stores + scripted executors/faults + event queue, driving `turn()`/coordinators synchronously) | Excellent — matches sync/port shape; no runtime needed; reuses `mem.rs` + fake clocks | Primary candidate |
| `madsim` / `turmoil` | Poor as core harness: assume tokio/net runtime interception; app-model core has none. Could fit only a future tokio-based host layer | Defer / host-level only |
| `loom` | Narrow: fits only if/when small atomic/lock primitives are extracted; core concurrency is logical (claims/epochs), not OS threads | Optional, primitive-level |
| `shuttle` | Randomized schedule exploration for async/multithreaded code; core is sync | Optional, host-level |
| `proptest` | Good complement: generate registration/claim/evidence sequences, shrink failures; keep saved regression cases | Complement |
| `insta` snapshots | Good complement: snap `TurnReport` + trace + inspection dump | Complement |
| `tracing` (+ test capture) | Good for host/prod telemetry; **not sufficient alone** — needs app-model to emit typed decision facts at ports | Complement (host sink), core needs typed sink port |
| `cargo-nextest` | Dev-workflow accelerator (isolation/speed), orthogonal to determinism | Adopt in dev loop independently |

### Enterprise reference patterns (FoundationDB / TigerBeetle VOPR)
- Single-threaded deterministic simulation of the *real* logic; all nondeterminism (clock, network, disk, RNG) stubbed.
- Seed + protocol-aware invariants (safety *and* liveness modes).
- Fault injection: drops, reorders, partitions, corrupt reads/writes, crashes, clock jumps.
- Virtual time dilation (minutes of sim = days real). Replay by seed; add instrumentation after the fact because replay is exact.
- Lesson: determinism must be designed in (id/clock/iteration discipline); retrofitting onto wall-clock/threads/HashMap order is the hard part.

## 10) Pass 3 — concrete module layout candidate (`app-model::observability` / `simulation`)

Proposed placement: one module under `app-model` (no new crate yet), split prod-safe vs test-only.

```
app-model/src/observability/
  mod.rs        // public: TraceSink port, TraceEvent, DecisionRecord, Inspection trait, ScenarioResult
  trace.rs      // typed event schema (module, entity, kind, from/to, reason_code, evidence, tick)
  sink.rs       // sinks: NullSink (prod default), VecSink (test), TracingSink (host, feature-gated)
  inspect.rs    // per-module inspection snapshots (fetch/lifecycle/delivery/command/query)
  sim/          // #[cfg(feature="simulation")] or dev-only: deterministic harness
    clock.rs    // VirtualClock impl of fetch Clock + lifecycle ticks
    ids.rs      // seeded id/nonce source (replaces SystemTime minting under sim)
    stores.rs   // reuse mem.rs in-memory stores + fault-injecting wrappers
    executor.rs // scripted Load/Transfer/Delegated executors (outcome sequences, delays, duplicates)
    faults.rs   // fault plan: drop, delay, reorder, duplicate, corrupt, crash, clock-jump
    scenario.rs // Scenario { seed, steps: Vec<Step> }, run() -> ScenarioResult { trace, final_state, violations }
```

### Port design (key decision for next pass)
- Add an **opt-in synchronous `TraceSink` port** threaded through planner/coordinators (default null sink, zero behaviour change).
- Emit at decision points only: admission accept/defer/reject/preempt, claim/conflict, reconcile accept/reject, commit/dedupe, defer (problem/recovery), budget charge, gate reject — each with typed `reason_code` + entity + evidence.
- Hosts may bridge `TraceSink -> tracing/OTel`; tests use `VecSink` + snapshot assertions. Core never depends on `tracing`.

### Determinism rules (for sim mode)
1. All time via `VirtualClock`; no `SystemTime::now()` on decision paths (ids included).
2. All ids/nonces via seeded `IdSource`; seed recorded in `ScenarioResult`.
3. Decision-path collections sorted (`BTreeMap`) or explicitly sorted before iteration.
4. Single-threaded step execution; concurrency expressed as interleaved steps, not OS threads.
5. Faults only via explicit fault plan; executor outcomes scripted/seeded.
6. Replay: same seed + steps => same trace hash + same final inspection state (assert in test).

### Fast feedback loop (independent, do anytime)
- `cargo test -p app-model --lib <filter>` + shared `CARGO_TARGET_DIR` (already the local practice) / `cargo-nextest` if adopted.
- Module-level scenario tests first; SQLite/integration tests second; device/full-stack last.

## 11) Pass 3 — remaining open questions
1. TraceSink granularity: emit inside planner/coordinator (needs plumbing) vs wrap ports (stores/executors observe calls only)? Port-wrapping misses *rejected* decisions (no port call occurs) — likely needs both, decisions inside.
2. Overhead budget in prod: null-sink + event construction cost; gate behind feature or runtime flag?
3. `HashMap` iteration on decision paths: audit and fix to sorted iteration, or normalize in harness?
4. Id minting (`SystemTime`): inject `IdSource` port, or sim-only override?
5. Graph scenarios across modules (fetch turn -> lifecycle -> delivery) in one scenario, or per-module first?
