# Cross-boundary review (Query · Command · Readiness · Delivery)

Status: all four boundaries are **provisionally frozen** individually.
This review checks that they compose without stealing each other's
responsibilities. It adds no features and merges nothing.

## Frozen ownership

| Boundary | Owns | Explicitly does not own | Host provides |
| --- | --- | --- | --- |
| Query | Per-section snapshots, reload/supersede lifecycle, shared+local observation | Command outcomes, scope validity, delivery, presentation/DataSlot, diagnostics history | Source reads, change keys/source, commit-publication path |
| Command | Local-first mutation lifecycle, typed outcome, atomic local commit + delivery-intent enqueue | Delivery attempts, read snapshots, readiness phase, transport | `CommandRuntime` atomic store, capability enforcement, scope authority |
| Readiness | Current scope token/generation, aggregate phase, data availability | Query state, loading/sync work, retry/permission policy, delivery | Bootstrap events (baseline loaded, reconcile outcomes), serialization |
| Delivery | Post-commit claim/fencing/ack/retry lifecycle for durable intents | Command execution, domain mutation, synchronization/conflicts, transport semantics | `DeliveryStore` atomicity/durability, transport classification, scheduler, receiver dedupe |

## Composed lifecycle (host-wired)

1. Host builds store/source/change bus, registers queries, begins a
   readiness scope, loads initial queries.
2. Host translates completed local loads into readiness
   `baseline_loaded(...)`, and reconcile outcomes into
   `reconcile_succeeded/failed(...)`. Readiness availability semantics
   (`Unknown` vs `KnownEmpty` vs `KnownPresent`) are descriptive only.
3. Commands execute under the current readiness token via
   `ScopeAuthority`; the host repository publishes dependency keys only
   after a successful commit, so Query reloads observe the new state.
4. Delivery claims only records whose structured scope is current at
   claim/send initiation; completion/terminal outcomes are operational
   records, never retroactive command results.
5. Restart: Query snapshots and readiness are volatile
   (`Unresolved`/`Unscoped`, then re-begin + `load_initial`); command
   receipts and delivery records survive only as far as the host store
   is durable.

## Pairwise interactions

| Pair | Verdict |
| --- | --- |
| Query ↔ Readiness | Compatible, host-glued. Query owns per-section truth; Readiness aggregates availability. No generic rule maps mixed per-query outcomes (e.g. some `Error`, some `Ready`) to aggregate availability — that policy is the host bootstrap's, by design. |
| Query ↔ Command | Compatible via host repository: command commit must publish changed keys after success or queries go stale. app-model Command has no publish hook; publication is an adapter obligation (as in sample Repository). |
| Query ↔ Delivery | Compatible. Delivery ack/terminal outcomes do not publish query state; any local follow-up is a new command/sync operation. Aggregate delivery visibility is host-published, not Query-owned. |
| Readiness ↔ Command | Compatible via `ScopeAuthority`. Current-token checks are point-in-time; host must serialize scope switch vs command commit or re-verify in the transaction. Readiness phase never gates a current token. |
| Readiness ↔ Delivery | Compatible via structured record scope. Switch/clear pauses future claims for old scopes; in-flight sends cannot be recalled and ack only their matching scope. Readiness completion does not mark delivery done, and vice versa. |
| Command ↔ Delivery | **Main integration gap (below).** Intent lifecycle is sound, but the two records/ports are separate today. |

## Integration: Command → Delivery record mapping

Command persists `command::OutboxRecord { operation_id, command,
payload, created_at_ms }` through `CommandRuntime::tx_put_outbox`.
Delivery operates on `delivery::DeliveryIntent`, which additionally
requires structured `RecordScope` and an ordering-lane declaration.

**Proven pattern** (`tests/command_delivery_integration.rs`, host-boundary
adapter only; frozen modules unchanged): one shared `Db` backs both
`CommandRuntime` and `DeliveryStore`. Inside the command transaction,
`tx_put_outbox` maps the record to a delivery intent using a
thread-local intent context set by the composition facade from the
execution scope and lane — never by parsing operation-id text and never
by copying between stores. Tests prove: atomic commit of domain +
command outbox + delivery record, full rollback on injected commit
failure, duplicate execution creating one delivery record, restart
recovery with fresh coordinators, scope switch rejecting stale
command/claim while retaining the old record unstaged, and ordering
lanes captured at command time. Identity/payload/command/created_at
are preserved exactly.

Durable-store proof (`tests/durable_command_delivery.rs`, SQLite via
dev-only `rusqlite`): the same adapter shape against a real file with
WAL + `synchronous=FULL` + `BEGIN IMMEDIATE` transactions, reopen
restart recovery, and a two-connection claim race on one file
(exactly one winner). Production hosts still implement this pattern
against their chosen store; in-memory/Mutex stores alone prove logic,
not durability.

Related duplication to keep in sync at composition: three scope shapes
exist (`command::CommandScope`, `delivery::RecordScope`, readiness
`ScopeToken`). They are intentionally decoupled (no module imports
another's lifecycle), so the host mapper owns faithful conversion,
including background lanes and generation values.

## Cross-cutting consistency notes

- **Errors/copy:** Query carries host-owned error/message strings;
  Command/Delivery carry stable typed codes; Readiness carries none.
  Presentation mapping stays host/ext-owned. No global error boundary
  was found necessary for boundary correctness.
- **Diagnostics:** only Command has an observational port. Query,
  Readiness, and Delivery expose state/inspect surfaces; retained
  cross-module event history remains host composition, by design.
- **Serialization domains differ:** Query manager/delivery locks,
  Readiness `&mut` ownership, Command point-in-time authority checks,
  Delivery store-atomic claims. Host must not assume one lock covers
  scope-switch races across all of them.
- **Retention/privacy:** readiness clear does not purge delivery
  payloads or command receipts. Retention/purge on scope clear is host
  policy (security/privacy included); delivery defaults retain paused.
- **Ordering systems are distinct:** Query activation ordering (no torn
  reads) vs Delivery lanes (declared per-record). Neither substitutes
  for the other.

## Freeze rule and evidence

Freeze all four public contracts now. Reopen only for a concrete defect
or a missing requirement demonstrated by integration (starting with the
Command→Delivery mapping above), not for speculative completeness.

Evidence at freeze: full `app-model` suite passes in both feature
configurations — default (69 unit + 31 integration + 1 compile-fail
doctest) and `tokio-watch` (71 unit + 31 integration + 1 doctest) —
including both independent adapters for Command, Delivery, and Query,
the readiness event-log adapter, the Mutex shared-store composition
adapter, and the durable SQLite composition adapter. Default-feature
`cargo tree` shows no runtime dependencies (rusqlite is dev-only).
