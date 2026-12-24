# Command Runtime Contract (app-model)

## Enforced by app-model (generic executor)
- Command category/validation/scope checks run before mutation.
- Stale/inactive namespace scope is rejected via `ScopeAuthority` (background scope bypasses namespace authority).
- Operation id is namespaced by scope (`ns:<namespace>:gen:<n>:<op>` / `bg:<lane>:<op>`).
- Idempotency fast path: existing applied/outbox operation => `Committed(AlreadyApplied)`.
- Transaction path: in-tx idempotency guard, then mutate, then enqueue outbox or applied receipt atomically.
- Data-dependent rejection (`MutationError::Rejected`) rolls back tx and returns `Rejected` (not internal failure).
- Local commit failure / runtime tx error => typed `Failed(local_commit_failed)`; raw runtime errors do not cross boundary.
- Delivery is never executed by executor; command success is local commit success.

## Required from application runtime adapter (`CommandRuntime`)
- `transact` is atomic: all staged tx writes commit together or none do.
- `tx_has_applied_operation` / `tx_put_applied_operation` / `tx_put_outbox` are consistent inside tx.
- `has_applied_operation` reflects committed state.
- On `transact` error, no staged writes are visible.
- Keys passed to `transact` are treated as the mutation/publication permission set (adapter may use them for enforcement/publish).

## Depends on underlying storage implementation
- Real concurrency safety for duplicate operation ids (atomic uniqueness / conflict detection / serialization).
- Durability of committed mutation+receipt/outbox.
- Isolation level across concurrent transactions.
- Lost-update prevention for overlapping non-idempotent writes.

## Permission enforcement (app responsibility, proven by adapter)
- `app-model` does not know DataKey/CoreStore/domain methods.
- The adapter supplies `Tx` (capability handle) and may deny writes outside granted keys/capabilities.
- A command that attempts an undeclared/denied capability fails and rolls back.

## Diagnostics port
- Optional `CommandDiagnostics` sink receives Started/Finished events with outcome kind.
- No logging dependency, no app error types, no presentation logic in `app-model`.
