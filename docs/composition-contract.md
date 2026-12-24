# Module 5 — Composition / Bootstrap Contract

**Status: design freeze candidate. Not implemented yet.**

This document defines the fifth boundary that joins the four
provisionally frozen `app-model` boundaries — `query`, `command`,
`readiness`, `delivery` — into one sealed composition. It is written
before any code, on purpose: the first four modules each prove their
own lifecycle in isolation, but today a host still glues them together
by hand (see `crates/app-model/docs/cross-boundary-review.md`). That
glue is exactly where the invariants leak:

- scope is checked *before* the command transaction, so a switch can
  race the commit;
- readiness generation is volatile, so a restart can reuse a
  generation that durable delivery records still carry;
- Command's `OutboxRecord` and Delivery's `DeliveryIntent` are two
  records joined today only by a test-adapter thread-local mapping;
- publishing change keys after commit is an adapter obligation, not
  an enforced step;
- bootstrap (baseline → reconcile → apply → publish) has no owner —
  readiness only *records* events a host chooses to report.

This contract closes those seams. Nothing here changes the internal
lifecycles of the four modules.

## 1. The general problem

> A stateful application must maintain one trustworthy truth while
> work happens locally, remotely, asynchronously, and across changing
> scopes — and no feature may bypass the rules that keep it coherent.

The four modules answer four questions:

| Question | Owner |
|---|---|
| What is true now? | `query` |
| What may change it? | `command` |
| For which scope, and how completely, is it valid? | `readiness` |
| How does a committed change reach its remote effect? | `delivery` |

Module 5 answers the joining question:

> **In what order, under which scope, and inside which atomic
> boundaries may those four act — and what is forbidden outside them?**

## 2. Principles

1. **One spine.** Scope establishment, bootstrap, command execution,
   publication, and delivery enqueue pass through this composition
   and nowhere else.
2. **Scope is durable fact, not volatile hope.** The current
   generation must survive restart monotonically (see §4).
3. **Commit before publish, always.** Change keys are published only
   after the transaction that produced them commits successfully.
   A crash between commit and publish loses nothing: queries rebuild
   from the store on restart (`load_initial`).
4. **Scope is captured at commit, in the record.** Delivery records
   carry structured scope written inside the command transaction.
   Scope is never parsed out of operation-id text.
5. **One canonical delivery record.** Command creates the delivery
   record directly. There is no second outbox shape, no mapping
   copy, no thread-local side channel.
6. **Readiness describes; it does not gate.** Phase never permits or
   forbids a current-scope command. Identity (current generation)
   is checked atomically at commit (§5).
7. **Bootstrap is one owner, one apply.** Baseline load and
   reconciliation are performed by this spine, applied atomically,
   published once (§6).
8. **Delivery outcomes never rewrite history.** Acknowledgement,
   retry, exhaustion, or terminal failure never changes a returned
   command outcome and never mutates domain state. A follow-up
   local change is a new command.
9. **Volatile vs durable is explicit.** Query snapshots and readiness
   phase are volatile and rebuilt on restart. Scope generations,
   command receipts, and delivery records are durable to the host
   store's stated level — and the contract says so out loud.

## 3. Ownership

| This module owns | Explicitly does **not** own | Host provides |
|---|---|---|
| Durable scope generation allocation and switch/clear serialization | What a namespace *means* (account, tenant, workspace…) | Scope-store transaction port (§4) |
| Bootstrap sequence: baseline load → availability derivation → reconcile → atomic apply → publish → readiness events (§6) | Snapshot contents, transport, availability *mapping policy* (host-declared input, §6.3) | Local query registration, remote snapshot fetch, availability mapper |
| Command execution framing: in-transaction scope recheck, idempotency, canonical delivery-record creation (§5) | Domain mutation logic, capability rules | Atomic transaction port over the same store domain |
| Publish-after-commit step and restart recovery publication (§7) | Query snapshot semantics, DataSlot/presentation | Change keys per command (declared by command) |
| Composition of the four modules into one facade with one serialization discipline (§8) | Transport, scheduling/wakeups, retention/purge policy values, diagnostics storage | Scheduler, clock, store durability |

## 4. Durable scope generation

### 4.1 The defect being closed

`ReadinessCoordinator` is `&mut`-owned in-memory state.
`begin_scope` issues generations `1, 2, 3…` from a volatile counter.
Delivery records persist those generations. After a restart the
counter resets to 1, so a new scope can be issued a generation that
durable records from the previous process still carry — stale-scope
protection silently stops meaning anything.

### 4.2 The rule

- The current scope head `{namespace, generation}` is a **durable
  record in the host store**, advanced only inside a store
  transaction (`allocate next generation` is atomic with reading the
  previous head).
- `begin_scope` = one store transaction that increments the durable
  generation and returns the token. `clear_scope` = one transaction
  that advances the generation and marks the head unscoped (so old
  tokens can never become current again — generations only move
  forward).
- Readiness remains the volatile projection: on process start it is
  rehydrated from the durable head (`Unscoped`, or `Starting` under
  the persisted token) and then `load_initial` + bootstrap proceed.
  It never invents a generation of its own.
- Background lanes have no namespace head and are unaffected by
  namespace advance (as today).

### 4.3 Switch barrier

Switching or clearing scope, before any new-scope data is exposed:

1. advance durable generation (transaction);
2. invalidate volatile readiness (new token / `Unscoped`);
3. reset/reload query snapshots under the new scope — old-scope
   snapshots must not be observable as new-scope truth;
4. delivery records of the old scope stay retained and paused
   (Delivery disposition rules unchanged).

Commands and delivery claims for the old scope are then stale by
construction, because their captured generation can never equal the
durable head again.

## 5. Atomic command execution (the sealed write path)

### 5.1 Sequence

```text
1. validate input (command-local, before any transaction)
2. begin store transaction over the host's atomic domain
3. RECHECK scope inside the transaction:
   durable head == (namespace, generation) from the command context,
   else reject stale_scope and roll back      <-- closes the TOCTOU race
4. idempotency check inside the transaction
   (applied receipt or existing canonical delivery record)
5. mutate domain state via the transaction port
6. if the command declares a remote effect, insert THE canonical
   delivery record (operation_id, command, payload, created_at_ms,
   structured scope, ordering lane) in the same transaction
7. else record the applied receipt in the same transaction
8. COMMIT (all of domain + receipt/record, or none)
9. publish the command's declared change keys   <-- only now, only on success
10. return typed CommandOutcome
```

A fast-path read outside the transaction (step 4 pre-check) is
permitted as an optimisation only; the in-transaction check in
step 4 is authoritative. The scope pre-check may likewise exist,
but step 3 is the only authoritative one.

### 5.2 The canonical record

One record type serves Command and Delivery. Its identity fields
are written once, at step 6, and never regenerated:

```text
operation_id      stable, scope-namespaced by construction at creation
command           stable command kind
payload           opaque to app-model; immutable for the record's life
created_at_ms     informational only (never ordering)
scope             structured { namespace, generation } | { background lane }
ordering_lane     optional, declared by the command at execution time
```

Delivery's claim/fencing/ack/retry lifecycle then operates on this
record directly. The current two-shape mapping
(`command::OutboxRecord` → `delivery::DeliveryIntent`, today proven
only by a test adapter with thread-local context) is replaced by
this single creation point.

### 5.3 Forbidden outside this path

- mutating scoped domain state outside the transaction port;
- publishing change keys before commit, or on rollback;
- enqueueing delivery outside the command transaction;
- deriving scope by parsing operation-id text;
- regenerating operation identity on retry (Delivery already
  forbids this; here it is also forbidden at creation sites).

## 6. Bootstrap / reconciliation owner

Readiness today *records* events. This module *performs* them, in
one fixed order, for the current scope:

### 6.1 Sequence

```text
1. begin_scope (durable generation, §4)                toughness: token T
2. load_initial: every registered query loads from the local store
3. derive baseline availability via the host-declared mapper (§6.3)
   -> readiness.baseline_loaded(T, availability)
4. readiness.reconcile_started(T)
5. fetch ONE coherent remote snapshot, tagged with
   (scope echo, server revision, schema version)      [wire contract §9]
6. apply-or-drop decision:
   - snapshot scope != T.namespace            -> drop (account mismatch)
   - snapshot generation/revision stale for T -> drop (stale)
   - else open ONE store transaction:
       recheck durable head == T              (§4 recheck, as §5.3)
       apply ALL snapshot sections atomically (all or none)
       COMMIT
7. publish the changed keys once, after commit
8. derive authoritative availability via the mapper; 
   readiness.reconcile_succeeded(T, availability)
```

Failure handling is part of the sequence, not an escape hatch:

- fetch failure / offline → `reconcile_failed(T)` → `Degraded`
  (baseline known) or `Blocked` (unknown). Never a spinner with no
  exit, never “empty”.
- apply-transaction failure → nothing was applied, nothing was
  published; treat exactly as reconcile failure.
- a late response for a superseded scope is dropped at step 6
  twice over (pre-check and in-transaction recheck).

Retry scheduling of reconciliation belongs to the host scheduler
(wakeup triggers); the *sequence and its atomicity* belong here.

### 6.2 What “one coherent snapshot” means

All sections in one bootstrap response come from one server
revision (see the client↔server truth contract, §9 there). The
spine never merges half of one revision with half of another:
apply is all-or-nothing.

### 6.3 Availability mapping stays host policy — executed once, here

Whether, e.g., “some sections `Error`, others `Ready`” aggregates to
`KnownPresent` is application policy. The spine does not invent it;
it requires the host to declare **one** availability mapper and
executes it at exactly two points (baseline, after apply). No
feature code derives availability ad hoc.

## 7. Restart recovery

```text
1. read durable scope head (§4) -> rehydrate readiness (Unscoped, or
   Starting under the persisted token; generation is NOT reissued)
2. register queries; load_initial()
3. baseline_loaded + reconcile sequence (§6) as needed
4. delivery: expired claims become reclaimable by Delivery's own
   expiry rules; no special recovery path is invented here
5. command receipts / delivery records are exactly as durable as
   the host store promises — the spine adds no second copy
```

Crash windows and their outcomes:

| Crash point | Result |
|---|---|
| during scope-switch transaction | old head or new head, never torn (store atomicity) |
| after command commit, before publish | domain + record durable; queries rebuilt at step 2 on restart; publish loss is unobservable |
| during bootstrap apply transaction | nothing applied, nothing published; reconcile retries later |
| during/after a delivery send | Delivery's unknown-outcome rules (retry same identity) — unchanged |

## 8. Concurrency discipline

The spine defines one **composition domain**: one store, one
serialization discipline. Within it, scope switch vs command commit
is safe by construction (in-transaction recheck, §5.3), so no global
lock ordering needs to be assumed between modules' internal locks.
Across processes, safety comes only from the host store's atomic
conditional transitions — in-memory adapters prove logic, never
multi-process atomicity (same honesty rule as Delivery).

## 9. Outcome routing (no global error sink, one routing rule-set)

Each module keeps its typed outcomes. Module 5 owns only the
routing invariants between them:

- `CommandOutcome::Committed` is final. No later delivery outcome
  rewrites it, and the spine exposes no API that could.
- Delivery terminal/exhausted/user-actionable states are
  operational records, surfaced as delivery state — never as
  command failures, never as UI errors by themselves.
- Bootstrap failure surfaces **only** as readiness phase
  (`Degraded`/`Blocked`) plus diagnostics. There is no bootstrap
  error string for presentation to invent copy from.
- Presentation mapping of typed codes (including user-visible copy)
  remains host/ext-owned, as today.

## 10. Conformance probes (freeze evidence)

The spine is frozen only when all of these pass against **two**
adapters (in-memory logic adapter + one durable store adapter),
mirroring the existing modules' evidence bar:

1. **Scope race:** switch begins between command pre-check and
   commit → command rejects `stale_scope`, zero writes visible.
2. **Restart monotonicity:** kill and restart; new generations never
   reuse a generation carried by a durable delivery record.
3. **Crash after commit, before publish:** restart; query rebuild
   shows the committed data; delivery record present exactly once.
4. **Rollback publishes nothing:** injected commit failure →
   no domain change, no delivery record, no query notification.
5. **Duplicate command:** same operation id executed twice →
   one domain effect, one delivery record, second outcome
   `AlreadyApplied`.
6. **Stale bootstrap:** response for a superseded generation is
   dropped pre-apply and (raced) in-transaction.
7. **Torn bootstrap:** apply transaction fails midway → local
   store byte-identical to before, zero publications.
8. **Account mismatch:** snapshot for another namespace/scope is
   dropped even when gates pass locally.
9. **Offline bootstrap:** no baseline → `Blocked` (not empty);
   baseline present → `Degraded` and local work proceeds.
10. **Switch retention:** old-scope delivery records survive,
    paused; new scope claims none of them; in-flight send ack
    retires only its own record.
11. **Canonical record:** identity/payload/scope/lane captured at
    command time are byte-identical on every delivery attempt,
    across restarts.

## 11. Migration from today's four modules

1. Introduce the durable scope head port; rehydrate readiness from
   it (§4). Readiness' public lifecycle is unchanged.
2. Unify the record: Command's enqueue creates Delivery's intent
   directly (§5.2); delete the mapping adapter pattern and its
   thread-local context. The three scope shapes collapse to one
   structured scope created at the spine and consumed by both.
3. Move the scope check inside the command transaction (§5.3);
   keep the pre-check as an optimisation only.
4. Move publish-after-commit into the spine (§5.1 step 9);
   repositories stop publishing on ad-hoc paths for scoped data.
5. Implement the bootstrap sequence (§6) over the existing
   Query/Readiness APIs; availability mapper becomes a declared
   host input executed by the spine.

Internal lifecycles of Query, Command, Readiness, and Delivery do
not change in this migration. Only their joining changes.

## 12. Explicitly host-owned (not gaps)

- what a namespace means and who may begin one;
- bootstrap snapshot contents and availability mapping policy;
- transport, scheduler/wakeups, connectivity facts;
- retry budgets/backoff values, retention and purge horizons
  (bounded by the client↔server contract);
- synchronization/conflict semantics for replicated domain data;
- presentation, copy, and diagnostics storage.

## 13. Freeze rule

Freeze when every probe in §10 passes on both adapters and the
forbidden list (§5.3) has no remaining legal path in the public
API. Reopen only for a demonstrated defect, per the existing
freeze rule — not for speculative completeness.
