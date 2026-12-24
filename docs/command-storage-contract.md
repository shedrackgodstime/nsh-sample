# Command / Storage Contract (prototype)

## CommandExecutor guarantees (owns)
- Validates command and scope before mutation.
- Rejects stale/inactive namespace scope via `ScopeAuthority` (namespace scopes only).
- Executes local-first command in one repository transaction.
- Normalizes outcome to typed `CommandOutcome` (no raw store/transport error to caller).
- Uses one declared key set for both mutation permission and publication.
- Enqueues delivery intent / writes execution receipt only inside same tx.

## CoreStore/Repository guarantees required (storage owns)
- **Atomic commit/rollback:** all writes in tx commit together or none do.
- **Publish-after-commit only:** repository publishes changed keys only on successful commit.
- **Uniqueness:** `operation_id` uniqueness for outbox/applied-operation records is atomic under concurrency (unique index/constraint or equivalent). Duplicate insert must fail tx.
- **Isolation/conflict safety:** concurrent txns must not both commit same operation_id; conflicting writes need serializable/locked/optimistic-conflict behavior. Lost-update is unacceptable for command correctness.
- **Read-your-writes inside tx:** handler sees its own staged writes.
- **Rollback on error/panic:** no partial commit.

## MemoryStore status
MemoryStore provides atomic single-process snapshot commit/rollback and in-tx duplicate checks, but **does not prove production concurrent safety** (snapshot swap can lose updates under concurrent commit races). Production store must provide real uniqueness + conflict/serialization.

## Ordering semantics (scope vs commit)
- Executor checks `ScopeAuthority` before opening commit tx.
- A scope switch after check but before commit is a TOCTOU window unless authority/commit share serialization (e.g. generation stored/checked in same DB tx).
- Therefore stale-scope prevention is authoritative only when authority reflects committed scope state with compatible ordering.
