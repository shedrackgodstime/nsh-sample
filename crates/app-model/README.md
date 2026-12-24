# app-model

Reusable Rust application-state infrastructure: four independently
tested, provisionally frozen boundaries for observable reads,
local-first writes, scope readiness, and durable delivery.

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

Query is the read-side counterpart to Command on the write side.
Readiness describes available data; it never gates work by phase.
Delivery begins only after Command commits durable intent, and a
delivery failure can never retroactively fail a committed command.

## Composition

The intended host wiring is:

1. Begin a readiness scope; load queries from the local store.
2. Report baseline availability and reconciliation outcomes to
   readiness.
3. Execute commands under the current scope token; publish query
   change keys only after the local transaction commits.
4. Claim and attempt delivery records from the same transaction
   domain; record completion only on valid acknowledgement evidence.

See `docs/cross-boundary-review.md` for frozen ownership rules and
`tests/command_delivery_integration.rs` /
`tests/durable_command_delivery.rs` for shared-store composition
proofs (in-memory/Mutex and SQLite).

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
