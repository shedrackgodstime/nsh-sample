# Delivery investigation (no design yet)

Scope: establish actual ownership/lifecycle after `Command` commits a
delivery intent. This note intentionally proposes no states or APIs.

## What exists today

### Outbound intent (app-model Command)

- `CommandExecutor` + the app `CommandRuntime::transact` atomically
  commit the local domain mutation and one `OutboxRecord` in the same
  transaction (`enqueue_delivery`, `tx_put_outbox`).
- The record carries only `operation_id` (scope-namespaced as text by
  the executor), `command`, opaque `payload`, and `created_at_ms`.
- After that transaction commits, executor ownership ends. There is no
  app-model port to list/claim/update/acknowledge/remove a record, and
  no delivery attempt is performed by the executor.
- The sample storage appends records and rejects duplicate operation
  ids. It has no removal, attempt, lease, scheduling, or status fields.
  The sample-core `Outbox::pending()` read port is unused by any worker.

Result: intent is durable (assuming the host store is durable), but
post-commit ownership is unowned. The next host code that reads the
store would have to invent the whole lifecycle.

### Inbound refresh (sample-core, distinct concern)

- `RemoteData` fetch → QueryManager refresh token → repository commit
  → Query publication. Offline-known fetches park an in-memory fetcher
  closure / `PendingRefresh` kind and re-issue on reconnect.
- This is pull/reconciliation of remote state into local queries. It
  says nothing about transporting locally-created outbox intents, and
  its parked work is not durable, per-record delivery work.

## Delivery lifecycle vs synchronization

These overlap in scheduling/connectivity, but their objects and
completion meanings differ:

- **Delivery lifecycle** concerns one already-committed outbound
  intent: who may attempt it, how attempts are made visible/recoverable,
  when completion is durably acknowledged, and when it may be attempted
  again. Transport (HTTP/WebSocket/other) should be irrelevant except
  for what evidence counts as accepted.
- **Synchronization** concerns convergence between local and remote
  state: ordering/versions, deletions, partial snapshots, and conflict
  resolution. Those semantics are domain/app policy; the sample only
  demonstrates whole-value refresh replacement plus Query supersede.

Evidence therefore points to investigating a narrow delivery
lifecycle, not a general synchronization system.

## Responsibilities that currently have no owner

1. **Claiming / single-attempt ownership.** Nothing prevents two
   readers/workers from attempting the same record concurrently.
2. **Attempt outcome recording.** Transport errors today have nowhere
   durable to go; command diagnostics cover only the original command.
3. **Acknowledgement.** No durable completion step exists, so “sent”
   and “finished” cannot be distinguished after a crash.
4. **Abandoned-attempt recovery.** If a future claimer crashes
   mid-attempt, no rule makes the record attemptable again.
5. **Retry timing/policy.** No owner decides retryable-vs-terminal,
   attempt limits/backoff, or earliest next attempt. Connectivity alone
   (as in pull refresh) is not a per-record retry policy.
6. **Scope disposition.** Operation ids embed scope as text, but the
   record has no structured scope. On namespace switch, pending records
   remain, in-flight sends continue, and no policy says retain-paused,
   deliver-to-old-scope, or discard. Readiness invalidates new command
   execution; it does not govern delivery.
7. **Ordering.** `created_at_ms` is present, but FIFO is not universally
   correct. Whether records need global, per-aggregate, or no ordering
   is payload/app semantics that must be decided before any lifecycle.

## Crash windows and invariants to preserve

- Crash after command commit: intent must survive; command outcome
  already returned must not change.
- Crash after transport send but before acknowledgement: outcome is
  unknown, so re-attempt must be safe. Exactly-once transport is not
  assumable; receiver/transport dedupe by scoped operation id is an
  explicit responsibility somewhere.
- Crash during an attempt: the record must become eligible again (or
  be visibly terminal), never silently stuck.
- Concurrent attempts: duplicate sends must be either prevented by a
  single-owner claim or explicitly tolerated by idempotent handling.
- Scope switch during an attempt: stale-scope completion must not
  mutate or acknowledge into the new scope's records.
- Acknowledgement must be durable before the record is considered
  finished; losing it may cause redelivery, not data loss.
- Delivery success must not rewrite the already-committed domain
  mutation; any follow-up local change is a separate operation.
- Failures are operational/diagnostic state, not retroactive command
  failures.

## Transport independence

The lifecycle can be transport-independent only if the host adapter
alone maps a transport result into the lifecycle's completion/failure
evidence. Anything about endpoints, auth, payload encoding, server
application, or conflict handling stays app/host-owned. Connectivity
facts may trigger scheduling, but they do not decide per-record retry
eligibility.

## Provisional conclusion

- **Reusable delivery lifecycle:** credible candidate. The recurring,
  cross-app problem is ownership of a durable intent after command
  commit: claim, attempt, acknowledgement, recovery, retry, and scope
  disposition.
- **Broader synchronization system:** not justified by current
  evidence. Pull refresh already composes Query + repository +
  Readiness; convergence/conflict semantics remain app-specific.
- **Neither:** rejected. Leaving post-commit ownership implicit forces
  every app to re-invent it differently, which is how divergent,
  crash-unsafe delivery behavior emerges.

## Decisions required before any state/API design

1. Who may claim/attempt a record, and what makes a claim expire?
2. What durable evidence counts as acknowledgement for each transport?
3. Pending/in-flight disposition on scope switch, per record scope.
4. Retryable vs terminal classification owner and retry timing owner.
5. Required ordering scope (none/global/per-aggregate) and who declares it.
6. Visibility surface: aggregate operational status/diagnostics only, or
   per-record inspection for hosts/support?
