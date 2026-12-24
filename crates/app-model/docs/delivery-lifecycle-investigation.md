# Delivery lifecycle investigation

Foundation: `delivery-investigation.md` and the existing Command contract.
This note establishes ownership and invariants only. It deliberately
defines no public APIs and no lifecycle state machine.

## Current boundary

Command ownership ends at one atomic local transaction: domain mutation
plus `OutboxRecord { operation_id, command, payload, created_at_ms }`.
The executor scope-namespaces `operation_id` as text
(`ns:<namespace>:gen:<generation>:…` or `bg:<lane>:…`). After commit,
nothing in app-model lists, claims, attempts, acknowledges, retries, or
retires that record.

Therefore the missing boundary is not “send this payload.” It is
post-commit ownership of a durable intent until completion is known.

## 1. Ownership: when it begins and ends

| Moment | Owner | Responsibility |
| --- | --- | --- |
| Intent creation | Command + host storage transaction | Atomically commit domain change and immutable intent; assign stable scoped identity. |
| After commit, before an attempt | Delivery lifecycle (missing today) | Own the durable record: eligibility, claim safety, scope, ordering declaration, attempt history. |
| During an attempt | Claiming worker, under delivery lifecycle | Send only; produce outcome evidence. It does not own or mutate the payload/domain record. |
| Completion | Delivery lifecycle + storage | Durably record valid acknowledgement/terminal outcome before ownership is released. |
| After completion | Host retention policy | Retire record or retain a tombstone/dedupe horizon; delivery no longer acts on it. |

Ownership is released by durable completion/terminal recording, never
by a send call returning locally. Scheduling (when a worker wakes) is
host-owned and is not ownership of the record.

**Test:** crash/drop the worker at every boundary; the record must be
recoverable from storage alone, with no in-memory worker state required
to know whether it is finished.

## 2. Attempt safety and staleness

Concurrent attempts are prevented only by an atomic claim transition in
storage: two workers racing one record require compare-and-set/unique
claim semantics, not read-then-send. A single-process host may
incidentally serialize this, but the generic guarantee must state the
storage concurrency it assumes.

An attempt becomes stale when any of these is true:

- its claim has expired and the record was reclaimed;
- its claim token no longer matches the record's current claim;
- its scope was not current at claim time;
- a declared ordering predecessor is unfinished;
- the process/host lost the ability to record the outcome (crash).

Attempt outcome writes must be fenced by claim identity. An expired
worker's late outcome must not overwrite a newer attempt's history.
There is one nuance: completion evidence for the same immutable scoped
operation may safely retire that operation even if it arrives from an
expired claim, provided scope and operation identity match exactly.

**Test:** barrier-synchronized competing claims; reclaim after expiry;
then complete from the expired worker and assert the newer attempt's
recorded outcome is not overwritten.

## 3. Crash recovery

| Crash window | Required result |
| --- | --- |
| After command commit, before claim | Intent survives and remains eligible (subject to scope/due rules). |
| After claim, before send | Claim expires; another attempt may claim. No payload effect has happened. |
| During send, no evidence | Outcome unknown. After expiry, retry with the same identity/payload. |
| After send, before durable ack | Outcome unknown. Redelivery must be safe (see idempotency). |
| After durable ack, before retirement | Recovery must converge to finished without resending if possible; otherwise redelivery is safe. Atomic ack+retire removes this window. |
| During failure recording | Either the outcome is recorded durably with the next eligibility, or the attempt remains recoverable after claim expiry. It must never silently vanish. |

The core invariant is: losing an acknowledgement may cause a duplicate
attempt, never loss of the intent or a false completion.

**Test:** fault-injection adapter that snapshots storage at each window
and restarts with a fresh worker; assert eventual completion or visible
terminal outcome, never a stuck invisible record.

## 4. Acknowledgement

Valid completion evidence is explicit evidence, supplied and interpreted
by the host transport adapter, that the intended receiver accepted that
exact operation. Depending on transport this may be an HTTP response
classified by the app, a vocabulary acknowledgement, upload completion,
or another protocol receipt. Local send success, socket closure, and
timeout are not completion.

Acknowledgement handling must be idempotent:

- recording the same scoped operation's completion twice is a no-op
  second time;
- a replayed/late ack for an already-finished operation is tolerated;
- an ack naming a different operation/scope is rejected;
- ack for an expired claim may retire the same operation (above) but
  must not rewrite another attempt's outcome history.

**Test:** duplicate ack, wrong-scope ack, ack after reclaim, and crash
between ack and retirement, using a fake transport that emits scripted
evidence.

## 5. Idempotency and stable identity

Owner of identity: Command. The executor already derives the stable
scoped `operation_id` at enqueue; the delivery lifecycle must preserve
it byte-for-byte across every attempt and must never regenerate it.
Current record text-scoping is enough for uniqueness today, but not for
structured scope checks (see §7).

Guarantees split by owner:

- **Command/storage:** exactly-once enqueue per scoped operation id.
- **Delivery lifecycle:** at-least-once attempt; same id and immutable
  payload every attempt.
- **Transport/receiver:** safe handling of duplicates. Exactly-once
  *effect* additionally requires receiver dedupe/application keyed by
  the scoped id inside the receiver's own transaction. Generic delivery
  alone cannot promise exactly-once effect.
- **Host adapter:** transport idempotency keys/headers, if any, must use
  the same scoped id, not a per-attempt random id.

**Test:** deliver the same record twice to a fake receiver with a dedupe
set; assert one applied effect and identical identity on both attempts.

## 6. Retry: classification vs timing

These must not be conflated:

| Concern | Owner | Generic? |
| --- | --- | --- |
| Meaning of a transport result (accepted, retryable, terminal, user-actionable, unknown) | Host transport adapter / app policy | No — protocol and server semantics |
| Whether an attempt may be made now (due time, attempt count/budget, claim expiry) | Delivery lifecycle mechanism; host/app policy values | Mechanism generic, values app-specific |
| When workers wake (timers, connectivity, foreground) | Host scheduler | No |
| Exhaustion visibility | Delivery lifecycle records it; host decides surfacing | Mostly generic recording, app surfacing |

Unknown transport outcomes after a possible send are not ordinary
“failures”: they are unknown-completion attempts and are retryable only
because redelivery is idempotent. Connectivity is a wakeup signal, not
retry eligibility. A retryable failure in a declared ordering lane may
hold later records in that lane; with no ordering declaration it must
not create global head-of-line blocking.

**Test:** fake clock + scripted classifications; assert due/not-due,
budget exhaustion to visible terminal retention, and no retry is
triggered by connectivity alone for a not-yet-due record.

## 7. Scope changes

The current record has no structured scope, only scope embedded in the
operation-id string. Delivery must not parse that string. The scope at
enqueue is a required fact for any delivery guarantee; supplying it is a
future Command-record contract question, not a delivery invention.

Possible dispositions to decide explicitly:

| Record situation | Possible dispositions | Safety constraint |
| --- | --- | --- |
| Not yet claimed when scope switches/clears | Retain paused for that scope; deliver later only under that scope's context; discard only by explicit app retention policy | Never send under the new scope's credentials/context; never silently drop |
| Claimed/sending when scope switches | Let the physical send conclude; record outcome only against the matching scope/operation; or abandon locally with unknown outcome | Network effects cannot be recalled; ack must not mutate new-scope state |
| Scope cleared entirely | Same as switch, plus host purge policy may remove local pending records | Server may still have accepted an in-flight send; local discard ≠ remote non-delivery |
| Same namespace, new generation | Treat as a different scope generation unless app policy explicitly declares namespace-level continuity | Generation must not be silently normalized away |
| Background-lane record | Unaffected by namespace switch | Lane identity remains structured |

Recommended default to validate: **retain paused, never re-scope**.
Discarding pending intent is data loss unless the app explicitly
defines those records as disposable.

**Test:** switch/clear between enqueue→claim, claim→send, and
send→ack; switch back with a new generation; assert no cross-scope
send, ack, or record mutation.

## 8. Storage contract required from an adapter

Generic lifecycle rules are enforceable only if the host store provides:

1. **Atomic enqueue** with the command transaction (already required).
2. **Atomic conditional claim** across all workers/processes that may
   run concurrently (compare-and-set or equivalent uniqueness).
3. **Atomic ack+retire**, or an idempotent recovery reconciliation if
   split. Completion must be durable before it is treated as finished.
4. **Atomic attempt-outcome recording** (fenced by claim identity,
   including next eligibility and attempt count).
5. **Durable uniqueness** of scoped operation id, plus a retention/
   tombstone horizon for finished ids used in dedupe decisions.
6. **Crash durability** of committed records at the store's stated
   durability level; visibility only after commit.
7. **Clock handling** for expiry/due times across restarts. Wall-clock
   skew must be treated as a host-environment risk, not silently
   assumed away.
8. **Selection by scope/due/lane** sufficient for the declared ordering
   and scope rules; index/performance choices are storage-owned.

Single-process in-memory adapters can prove logic, not multi-process
atomic claim or durability. Those words must not be claimed from such
tests.

## Interactions with existing boundaries

- **Command:** owns intent creation, stable scoped identity, atomic
  enqueue, and any ordering declaration. Delivery failures never change
  a returned command outcome. Current gaps for a future contract
  decision: structured scope, ordering declaration, and delivery
  metadata retention.
- **Readiness:** owns whether a scope token is current and aggregate
  data availability. Delivery may consult token currency at claim
  time, but must not use readiness phase as permission to function,
  and delivery completion must not mark reconciliation `Ready`.
- **Query:** delivery does not own query state. Hosts may publish
  aggregate operational status separately; a delivery-driven local
  follow-up change is a new command/sync operation, not an ack side
  effect.
- **Diagnostics:** attempt evidence is observational. Durable delivery
  records are the source of truth; logs must never be the only place an
  outcome survives.

## Provisional conclusion

A narrow, reusable delivery lifecycle is justified: it owns post-commit
claim safety, attempt fencing, crash recovery, durable acknowledgement,
retry eligibility recording, and scope disposition. Transport meaning,
scheduling triggers, server dedupe/application, conflict semantics, and
retention policy remain host/app-owned. A broader synchronization
system remains unjustified.

Open policy decisions before any API/state design: ack evidence per
transport, claim-expiry responsibility/values, scope disposition
(retained-paused default assumed above), retry classification and
budgets, ordering declarations, and finished-record retention horizon.
