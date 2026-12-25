# app-model

Reusable Rust application-state infrastructure: six boundaries —
four independently tested, provisionally frozen modules (`query`,
`command`, `readiness`, `delivery`) joined by the `composition`
spine (`docs/composition-contract.md`), plus the core-tier
`lifecycle` coordinator (`docs/client-lifecycle-contract.md`:
work registration/deduplication, eligibility, attempt fencing
with immutable outcomes, supervision, recovery classification —
coordinating declared obligations without replacing M1–M6).

The crate is intentionally storage-, transport-, and presentation-
agnostic. Host applications supply the source/store, change keys,
transport, and UI rendering; `app-model` owns the lifecycle contracts
that keep those pieces consistent.

## Boundaries

| Module | Owns | Host supplies |
| --- | --- | --- |
| `query` | Per-section snapshots (`QueryState`), reload/supersede lifecycle, shared and thread-local subscriptions | Source reads, dependency keys, change notifications after commit |
| `command` | Local-first mutation lifecycle, typed outcomes, atomic local commit + delivery-intent enqueue | Atomic store transaction, capability checks, scope authority |
| `readiness` | Current scope token/generation, aggregate phase, data availability (`Unknown` / `KnownEmpty` / `KnownPresent`) | Bootstrap events: local baseline loaded, reconcile succeeded/failed |
| `delivery` | Post-commit claim/fencing, acknowledgement closure, retry eligibility, exhaustion, scope disposition | Durable atomic store, transport outcome classification, scheduler, receiver dedupe |
| `composition` | Durable scope head, sealed command path (atomic guard + request-bound receipts + canonical record), scope-stamped publication, guarded claim/initiation, bootstrap sequence, switch invalidation | `CompositionStore` over the same transaction domain as `DeliveryStore` (declared §5.3 mechanism), snapshot-consistent baseline read, availability mapper, transport + scheduler |
| `lifecycle` | Declared-obligation coordination: source-event-deduplicated registration, dependency eligibility, attempt claiming/fencing with immutable outcomes, supervision + completion evidence, scope closure/transfer, recovery classification | `LifecycleStore` port (host persistence), work handlers, host scheduler wakeups; delegated modules keep their own execution lifecycles |

Query is the read-side counterpart to Command on the write side.
Readiness describes available data; it never gates work by phase.
Delivery begins only after Command commits durable intent, and a
delivery failure can never retroactively fail a committed command.

## Composition

The spine (`composition::Composition`) is the sanctioned way
to join the four modules for scoped work (frozen unscoped paths
remain for standalone use — see host obligations). Host wiring:

1. Construct the spine over one store domain + query manager;
   `begin_scope` advances the durable generation and invalidates
   snapshots before new-scope exposure.
2. `bootstrap(...)` performs baseline load (one scoped load epoch;
   availability outcomes are derived by the spine from the activated
   snapshots in the same run-lock section — no host outcomes
   closure), reconcile fetch/apply under the atomic guard,
   publish-once, and readiness events — in that order, nowhere else.
3. `execute(...)` runs the sealed command path: structural
   validation → transaction (guard → receipt check → transactional
   validation/mutation → canonical delivery record → receipt) →
   gated publication.
4. `claim_next_guarded` / `attempt_guarded` order delivery against
   scope switches; the initiation guard commit is the send
   linearization point.

See `docs/composition-contract.md` (repo root) for the normative
contract, ownership table, forbidden list, and conformance probes;
`docs/cross-boundary-review.md` for the four-module freeze record;
`tests/composition_sqlite.rs` for the durable-adapter proof and
`tests/durable_command_delivery.rs` /
`tests/command_delivery_integration.rs` for the earlier
shared-store composition proofs (SQLite and in-memory/Mutex).

### Host obligations (binding)

- **Store mechanism (§5.3):** declare conditional-write /
  serializable / strict-2PL. Adapters without one prove logic
  only — label them, never cite them for scope safety.
- **Baseline read (§6.4):** one read transaction/snapshot, or
  writer fencing during the read phase.
- **One transaction domain:** `CompositionStore` and
  `DeliveryStore` must be the same atomic domain (same connection
  pool semantics in tests; same store in production).
- **Durable vs volatile generations:** the spine uses one
  counter — `ScopeHandle` is opaque and carries the durable
  generation (equal to its readiness token's by construction:
  rehydration adopts, begin_scope advances exactly once;
  same-namespace begin after restart is adoption, not a switch).
- **Transitions:** nested/concurrent `begin_scope`/`clear_scope`
  reject with `TransitionInProgress` without advancing the
  durable generation. Invalidation is atomic for *dispatch
  observers*: all swaps and watch mirrors complete under the gate,
  the gate is released, then listeners dispatch (a transitioning
  flag still rejects nested transitions during dispatch); no
  dispatch listener can observe a partially switched set.
  Independent `snapshot()`/watch polling from other threads does
  not take the gate and may observe per-query intermediate states
  during the swap/mirror phases — key presentation off
  notifications, not cross-query polling mid-transition.
- **Listeners must not republish their own query synchronously:**
  Query dispatch holds the query's delivery lock across callbacks,
  so reloading/republishing the same query from inside its
  callback (including transition-reset dispatch) deadlocks the
  dispatching thread. Defer such republishes until after callback
  delivery; publishing *other* queries and gated spine reads from
  listeners are safe.
- **One owner at a time (owner epoch):** each `Composition`
  construction claims the next durable owner epoch; constructing a
  replacement instance fences earlier live instances (typed stale
  refusals, zero writes, no transport). The owner adopts the
  persisted generation without advancing it. Epoch support is
  required (construction fails loudly without it), and the
  Delivery adapter must implement the epoch-aware typed claim
  guard — the trait default fails closed when an epoch is
  presented, so spine claims never silently skip fencing.
- **Receipt retention** covers the re-submission window and is
  independent of delivery-record purge (§5.4).
- **Snapshot coherence** is a server obligation (see
  `docs/client-server-truth-contract.md`); the spine guarantees
  tagged drop + atomic apply only.

## Features

- Default: no runtime dependencies.
- `tokio-watch`: optional Tokio `watch` mirrors of query snapshots,
  updated at snapshot swap-in before listener dispatch.

```toml
[dependencies]
app-model = { path = "...", features = ["tokio-watch"] } # optional
```

## Non-goals

- No storage engine, transport, scheduler, or UI framework.
- No general synchronization/conflict-resolution system; convergence
  semantics remain app-owned. Delivery lifecycle (transporting durable
  intents) is deliberately separate from synchronization.
- No global error-sink: each boundary emits typed outcomes; hosts map
  them to presentation/diagnostics.

## Status

Public contracts are provisionally frozen. Changes should be driven
by a concrete defect or missing requirement demonstrated by host
integration, not speculative completeness.

Design and review records live in `docs/` (command runtime contract,
readiness review, delivery invariants/reviews, query review, and the
cross-boundary review).

## Testing

```sh
cargo test -p app-model
cargo test -p app-model --features tokio-watch
```

Proof labelling (contract §10): `tests/composition_sqlite.rs` runs
all 29 conformance probes against the durable SQLite adapter
(per-transaction connections, `BEGIN IMMEDIATE` + conditional-write
guard, WAL/FULL) — including reopen-restart and cross-connection
races. The in-memory/Mutex adapters in the earlier composition
tests prove lifecycle logic only and must not be cited for probes
1, 6, 12–16. Audit dispositions: `docs/module5-audit-superseded.md`,
`docs/module5-repair2-dispositions.md`, and
`docs/module5-repair3-dispositions.md` (repo root); audits preserved
alongside. Known partials: ungated frozen Query paths remain for
standalone use (composition hosts must use spine entries);
snapshot consistency requires a snapshot-capable source/store
(§6.4) — the spine guarantees manager-epoch derivation coherence,
not per-query source reads.
