# Module 5 — Composition / Bootstrap Contract

**Status: implemented (rev. 3.1, audit-repaired rounds 1–3) —
`crates/app-model/src/composition/` + `tests/composition_sqlite.rs`
(29 probes, durable SQLite adapter). Audit dispositions in
`docs/module5-audit-superseded.md`, `docs/module5-repair2-dispositions.md`,
and `docs/module5-repair3-dispositions.md`; independent audits in
`docs/module5-audit.md`, `docs/module5-post-repair-audit.md`, and
`docs/module5-repair2-audit.md` (all preserved as evidence).
Deviations from the frozen four, each demonstrated necessary and
minimal: Delivery gains in-transaction typed `guard_scope`
(default no-op for standalone adapters) + post-initiation attempt
entry + owner-epoch claim conjunct; Query gains scoped runs with
atomic stamp/suppress, three-phase scoped reset batch
(swap→mirror→dispatch), and run-lock load epochs deriving
outcomes; Readiness gains `rehydrate_scope` (`pub(crate)`) and
issuer-bound tokens. Frozen lifecycles otherwise unchanged; all
pre-existing suites pass unmodified. Round-3 clarifications are
marked inline (owner epoch §4.2/§8, atomic invalidation §6.5,
spine-derived epoch outcomes §6.3/§6.4).**

Rev. 3 changes, in response to review: §5.6 defines the
send-initiation linearization point (successful guard commit *is*
initiation; later switch treats it as in-flight); new §6.5 adds
scope-aware publication — every publication carries its captured
token, superseded publications are suppressed, switch invalidates
snapshots before new-scope exposure (probes 15–16 cover both
races); §5.4 binds receipts to a canonical request fingerprint
with typed `idempotency_key_reuse` rejection, and duplicates
reproduce the original committed outcome (probes 13b/13c).

Rev. 2 changes, in response to review: §5.1 splits structural vs
transactional validation; §5.3 replaces "recheck inside the
transaction" with an atomicity requirement (conditional-write
guard / serializable / strict-2PL — a read is not sufficient under
MVCC) with the failing interleaving spelled out; §5.4 separates
command-receipt retention from delivery-record retention;
§5.6 gives Delivery claim/initiation/outcome the same atomic
ordering against scope switches; §6.2 confines snapshot coherence
to what the server contract can actually guarantee; §6.4 requires
one consistent local read snapshot for the baseline; §10 probes
extended to 14 (MVCC scope race, idempotency-after-purge,
claim/send races, baseline consistency).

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
| Bootstrap sequence: baseline load → availability derivation → reconcile → atomic apply → publish → readiness events (§6) | Snapshot contents, transport, availability *mapping policy* (host-declared mapper over spine-derived outcomes, §6.3) | Local query registration, remote snapshot fetch, availability mapper |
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
- **Owner epoch (round-3 clarification, R2-B2):** the head also
  carries a durable `owner_epoch`. Each `Composition` construction
  claims the next epoch in one transaction; every §5.3 guard (command,
  claim, initiation, bootstrap apply) additionally matches the
  epoch captured in the handle/instance. Constructing a new instance
  therefore fences every earlier live instance over the same store:
  its handles become stale (typed `stale_scope`/`ScopeStale`/
  dropped bootstrap) even while namespace+generation still match,
  while the new owner adopts the same generation without advancing
  it (records stay claimable). A genuine switch/clear transaction
  also sets the head epoch to the switching instance. Epoch
  support is **required**: `claim_owner_epoch` has no default and
  construction fails loudly if the claim cannot commit — there is
  no unfenced spine mode (final precision repair, M3). Claimed
  epochs start at 1; epoch `0` survives only as a don't-care input
  to `guard_scope` when driven outside the spine. Consequences
  and the multi-instance model are in §8.

### 4.3 Switch barrier

Switching or clearing scope, before any new-scope data is exposed:

1. advance durable generation (transaction);
2. invalidate volatile readiness (new token / `Unscoped`);
3. invalidate query snapshots under the new scope as ONE atomic
   batch (§6.5 rule 2: swap all → mirror all → dispatch all) —
   old-scope snapshots must not be observable as new-scope truth,
   and no listener may observe a partially switched query set;
4. delivery records of the old scope stay retained and paused
   (Delivery disposition rules unchanged).

Commands and delivery claims for the old scope are then stale by
construction, because their captured generation can never equal the
durable head again.

## 5. Atomic command execution (the sealed write path)

### 5.1 Two kinds of validation

Validation is split by *where its truth lives*. Confusing the two
is how TOCTOU bugs are born: a check performed against state that
can change before commit proves nothing about commit time.

| Kind | Examples | Where checked |
|---|---|---|
| **Structural** (stateless) | payload well-formed, enum ranges, text non-empty/length-bounded | Before the transaction (fast reject) |
| **Transactional** (state-dependent) | referenced resource exists, caller owns it, operation still permitted, inputs still valid against current state, scope current | Inside the transaction, against transactional reads — authoritative |

A structural check before the transaction is an optimisation; the
transactional check is the only authoritative one. A command that
validates state-dependently outside the transaction and trusts it
inside is non-conforming by construction (§5.5).

### 5.2 Sequence

```text
1. structural validation (stateless, before any transaction)
2. begin store transaction over the host's atomic domain
3. SCOPE GUARD — atomic conditional write on the durable scope head:
   UPDATE head SET generation = generation      -- no-op write, same value
   WHERE namespace = ? AND generation = ?
   zero rows matched -> reject stale_scope, roll back
   (see §5.3: this write takes the head row's write lock, so a
   concurrent switch either commits entirely before this guard —
   guard sees the new generation and rejects — or entirely after,
   committing behind a still-current scope. Never interleaved.)
4. idempotency check inside the transaction
   (command receipt, §5.4 — never the delivery record)
5. transactional validation + mutate domain state via the port
6. if the command declares a remote effect, insert THE canonical
   delivery record (operation_id, command, payload, created_at_ms,
   structured scope, ordering lane) in the same transaction
7. ALWAYS record the command receipt (operation_id, outcome-class)
   in the same transaction — with or without a delivery record
8. COMMIT (all of domain + receipt + record, or none)
9. publish the command's declared change keys   <-- only now, only on success
10. return typed CommandOutcome
```

A fast-path read outside the transaction (step 4 pre-check) is
permitted as an optimisation only; the in-transaction check in
step 4 is authoritative. The scope pre-check may likewise exist,
but the step-3 guard is the only authoritative one.

### 5.3 Why a recheck is not enough — the atomicity requirement

**A read inside a transaction does not order against a concurrent
writer.** Under MVCC/read-committed isolation, this interleaving
commits cleanly today:

```text
T_cmd   reads head = gen 12
T_sw    writes head = gen 13, commits
T_cmd   (still seeing gen 12) writes domain rows, commits   ✗ WRONG
```

Both transactions "succeeded" and the write landed in a scope that
no longer exists. The guard in step 3 closes this by making the
check a **write**, not a read: the conditional no-op UPDATE must
acquire the head row's write lock. Whichever transaction takes that
lock first wins; the other blocks until the first commits, then
either matches (switch goes after) or matches zero rows (switch
went first). The store-level mechanisms that satisfy the guard —
any one is sufficient, the host declares which:

- **Atomic conditional write** on the head row (as above): the
  canonical mechanism; works under read-committed.
- **Serializable isolation** with predicate/row conflict detection
  covering the head read: the loser's commit aborts.
- **Strict two-phase locking** where the guard read takes a write
  lock equivalent to the conditional update.

The same requirement applies symmetrically to delivery claims
(§5.6): claim, outcome-recording, and send-initiation must each be
ordered against scope advance by one of these mechanisms — a
point-in-time authority check before claiming is **not** sufficient,
for exactly the reason above.

Stores that cannot provide any of these (snapshot-swap in-memory
stores included) prove logic only. They must not be cited as proof
of scope safety — the same honesty rule Delivery already states.

### 5.4 Two retentions, never conflated

| Record | Responsibility | Lifetime |
|---|---|---|
| **Command receipt** | "this operation already applied" — the idempotency answer | Retained per the operation's dedupe horizon, independent of everything below; purging it re-opens duplicate execution |
| **Delivery record** | "this intent is still owed to the remote" | Purged at its retention horizon after completion; purge says nothing about idempotency |

Consequences:

- Step 4 checks the **receipt**, never the delivery record. The
  receipt is written at step 7 for *every* committed command —
  with-delivery and local-only alike (today's executor writes a
  receipt only when no delivery is enqueued; that asymmetry is
  removed: after purge, the receipt is the only thing standing
  between a retried command and double execution).
- Receipt retention must cover at least the client's maximum
  plausible re-submission window for that operation class, and
  should be aligned with the server dedupe horizon in the
  client↔server contract. Purging receipts is a declared host
  policy with a stated horizon — never an accident of delivery
  completion.
- `AlreadyApplied` therefore survives delivery completion + purge
  + restart. The conformance probes (§10) include this case
  explicitly.

#### Request binding (normative)

An operation id alone does **not** identify a request. The receipt
binds the id to the exact request it first applied:

```text
receipt = {
  operation_id,          -- scoped, stable
  command_id,            -- which command kind
  request_fingerprint,   -- canonical fingerprint of the request
  outcome_class,         -- the original committed outcome, stored verbatim:
                           --   Committed{ delivery: Enqueued }    (remote effect declared)
                           --   Committed{ delivery: NotNeeded }   (local-only)
                         -- frozen at commit time; see duplicate rule below
  created_at_ms,
}
```

The receipt is **self-contained**: everything needed to reproduce
the original outcome lives in the receipt row itself. Reconstructing
a duplicate's result from any other table — above all from the
delivery record, which purge may already have deleted — is
forbidden. `outcome_class` is written once, in the same
transaction as the commit it describes, and never updated: a later
delivery completion, retry, exhaustion, or purge must not rewrite
what the original caller was told.

Rules:

- **Same id + same fingerprint** → duplicate: return the original
  outcome (see duplicate-result rule below). No re-execution.
- **Same id + different fingerprint** (including same id with a
  different command kind) → typed rejection
  `idempotency_key_reuse` (`RejectionKind::Preconditions`): the
  transaction rolls back, nothing executes, nothing is
  overwritten. Silently treating two different requests as one
  operation is forbidden.
- **No receipt** → proceed with execution.

The fingerprint is computed over a **canonical request
representation defined by the command contract** (stable field
ordering, explicit inclusion/exclusion list, versioned encoding) —
never over incidental serialization details such as map iteration
order, whitespace, or allocation order. Two executions of the
*same logical request* must fingerprint identically across
processes and restarts; two different logical requests must not
collide under the declared hash/encoding. (Binary-equality of the
canonical representation is acceptable and preferred where the
payload is already canonical; a hash is required only where the
representation is large.)

#### Duplicate-result semantics (normative choice)

A duplicate (same id + same fingerprint) **reproduces the original
committed outcome** — `Committed` with the original delivery state
(`Enqueued` / `NotNeeded`), not merely `AlreadyApplied`: a caller
retrying after losing the first response learns the same result
the first caller got, which is the entire point of idempotent
retry. `AlreadyApplied` as a delivery-state value is retained
only for same-process fast paths; the receipt's `outcome_class`
is what a duplicate returns, however long ago the original ran
(within retention). Two adapters may not diverge here: the
adapter contract (§11 migration step 3) implements exactly this.

Reconstruction rule (normative): the duplicate result is
reconstructed **from the receipt alone** — `outcome_class` verbatim,
written at the original commit. It must never be derived from the
delivery record's current state: after delivery completes, that
record reads `Completed`, and a reconstruction from it would
report a result the original caller never received (and after
purge, no result at all). The receipt row is also the *only*
survivor of the original outcome across delivery-record purge —
which is precisely why its retention horizon is independent
(above).

### 5.5 Forbidden outside this path

- mutating scoped domain state outside the transaction port;
- publishing change keys before commit, or on rollback;
- enqueueing delivery outside the command transaction;
- deriving scope by parsing operation-id text;
- regenerating operation identity on retry (Delivery already
  forbids this; here it is also forbidden at creation sites);
- trusting pre-transaction state checks as authoritative
  (§5.1 — transactional validation is the only authoritative kind);
- looking up idempotency in the delivery record (§5.4);
- reusing an operation id for a different request fingerprint
  (§5.4 request binding) or returning a degraded duplicate result
  when the original committed outcome is retained;
- reconstructing a duplicate's outcome from delivery state
  (completed/purged/current) instead of the receipt's stored
  `outcome_class` (§5.4 reconstruction rule).

### 5.6 Delivery scope safety (same strength as Command)

Delivery has three moments where scope advance must be ordered
against it. Each uses the §5.3 mechanisms — never a bare
point-in-time check:

1. **Claim.** The claim transition is a conditional write in the
   delivery transaction that additionally **revalidates the
   durable head** (conditional write on the head, or serializable
   conflict on it) in the same transaction that stamps the claim.
   There is exactly ONE transaction here — guard first, claim
   stamp second, one commit (round-3 doc correction R2-M1); any
   separate pre-guard transaction is non-conforming. The guard's
   typed outcome distinguishes stale scope (incl. fenced owner
   epoch, §4.2) from storage failure. The Delivery adapter used
   under the spine MUST override the typed guard with the epoch
   conjunct: the trait default fails closed (`Err`) when an epoch
   is presented, so a `guard_scope`-only adapter can never
   silently claim unfenced under the spine — it fails as
   `DeliveryError::Store` instead (M3). Standalone coordinators
   present no epoch and keep the default delegation.
   the claim transaction either blocks it or makes it match zero;
   a claim never begins for a stale scope.
2. **Send initiation — with an explicit linearization point.**
   Between claim and physical send, the worker re-acquires the
   same guard: a conditional write on the head row in a short
   transaction (or an equivalent fencing token read under the
   §5.3 mechanism) immediately before invoking transport. A switch
   that landed after claim but before this guard aborts the send
   (`ScopeStale`); the claim is released without consuming the
   attempt as a transport outcome.

   **Linearization point (normative):** the successful commit of
   the initiation-guard transaction *is* the initiation. From that
   instant the attempt is in-flight by definition, even if the
   transport function has not physically been called yet. A scope
   switch committed after the guard but before the physical call
   therefore treats the attempt exactly like any other in-flight
   send: it cannot be recalled, its outcome is recorded against
   its captured scope only, and it can never mutate or acknowledge
   into the new scope's records. The contract promises ordering
   at the guard commit — nothing stronger, and nothing weaker:
   no send is ever initiated without a guard commit preceding it
   in the same scope generation. (Holding a lock across the guard
   *and* the transport call would promise more; it is rejected as
   unnecessary cost for a guarantee the linearization point
   already provides.)
3. **Outcome recording.** Already fenced by claim token (Delivery
   invariant CLAIM-2). Additionally, completion evidence arriving
   for a record whose scope analysis shows it was initiated after
   a switch is impossible by (2) — anything recorded is for a send
   genuinely initiated under its captured scope, recorded against
   that scope only, and can never mutate the new scope's records.

Sends already in flight when a switch lands cannot be recalled
(including the guard-committed-but-not-yet-called window above);
their outcomes are recorded against their own captured scope and
nothing else.

### 5.7 The canonical record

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

## 6. Bootstrap / reconciliation owner

Readiness today *records* events. This module *performs* them, in
one fixed order, for the current scope:

### 6.1 Sequence

```text
1. begin_scope (durable generation, §4)                token T
2. load_initial as ONE scoped load epoch (§6.4): every registered
   query prepares and activates under the manager run lock, and
   outcomes are derived from those activated snapshots in the same
   critical section (store-snapshot capability remains the host
   source's §6.4 obligation)
3. derive baseline availability via the host-declared mapper over
   the epoch outcomes (§6.3) -> readiness.baseline_loaded(T, availability)
4. readiness.reconcile_started(T)
5. fetch ONE coherent remote snapshot, tagged with
   (scope echo, server revision, schema version)
   [client↔server truth contract: authority + revision rules]
6. apply-or-drop decision:
   - snapshot scope != T.namespace            -> drop (account mismatch)
   - snapshot generation/revision stale for T -> drop (stale)
   - else open ONE store transaction:
       scope guard (§5.3 conditional write on the durable head == T)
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
revision. **The client cannot manufacture this guarantee** — it is
a server obligation (single-revision read or equivalent
snapshot-isolation read on the server), declared in the
client↔server truth contract (authority matrix + revision rules).
What the client *can* and must guarantee:

- it never merges half of one revision with half of another
  (apply is all-or-nothing, step 6);
- it drops snapshots whose scope/revision tag does not match the
  current token (step 6 pre-check), and re-verifies scope
  atomically inside the apply transaction (§5.3 guard);
- a snapshot that crossed a scope switch in flight is dropped
  twice over: tag mismatch if the namespace changed, guard
  failure if only the generation changed.

If the server cannot yet honour single-revision reads for an
endpoint, that endpoint is not a bootstrap source — partial
per-section refresh remains possible later, but bootstrap claims
coherence only over revision-tagged snapshots.

### 6.3 Availability mapping stays host policy — executed once, here

Whether, e.g., “some sections `Error`, others `Ready`” aggregates to
`KnownPresent` is application policy. The spine does not invent it;
it requires the host to declare **one** availability mapper and
executes it at exactly two points (baseline, after apply). No
feature code derives availability ad hoc.

**Clarification (rev. 3.1 audit round 2):** the mapper's input is
**query snapshot outcomes** for the current scope (post-load /
post-apply), never store-row presence. Availability describes
what queries can truthfully present; store internals are not
availability. §6.6's inheritance rule follows automatically:
suppressed publications contribute no outcomes to derive from.

**Clarification (round 3, R2-M2):** the spine derives those
outcomes itself — there is no host outcomes closure. The mapper
receives `(name, has_data)` per registered query from the load
epoch (§6.1 step 2/§6.4): names are the declared `sections`
names positionally when counts match, else `query#<index>` in
registration order. `has_data` is data-presence in the activated
snapshot at the epoch's stamp (a completed Empty load reports
`false`; KnownEmpty-vs-Unknown policy remains the mapper's).

### 6.4 Baseline consistency: one local read snapshot

`load_initial` (step 2) must read every registered query from **one
consistent local store snapshot**, not from whatever each loader
happens to see at its own moment. While other actors (commands,
delivery follow-ups) may be writing, a query-at-a-time read can
observe a torn baseline: section A pre-commit, section B
post-commit — and the availability derived from it describes a
store state that never existed.

Requirement, stated as a store capability the host declares:

- the local read phase runs inside **one read transaction /
  snapshot** over the composition domain, with all loaders
  executing against that snapshot; or, equivalently, writers are
  fenced for the duration of the read phase by the same §5.3
  mechanism family (any §5.3 mechanism applied to the baseline
  read suffices);
- availability is derived only from that snapshot's outcomes.

The spine guarantees the manager-level half of this (round 3):
prepare → activate → outcome derivation happen under the Query
manager's run lock as one epoch, so a listener-triggered reload
during dispatch cannot change the derived baseline. The
store-level half (all loaders reading one store snapshot) remains
the host source/store capability declared above — per-query
fresh-connection sources do not satisfy §6.4 by themselves and
must not claim baseline coherence (probe 14 covers the store
batch mechanism; the epoch probe proves derivation coherence).

Stores that offer neither (per-key reads with interleavable
writers) may still use Query standalone, but bootstrap over them
must not claim baseline coherence — §10 lists this as a probe
outcome distinction, not a silent degradation.

### 6.5 Scope-aware publication (the rule Query needs from the spine)

Commit-before-publish (§5.2 step 9) orders a *write* against its
publication. It does **not** order publication against a *scope
switch* — and both races below are real:

- **Bootstrap race.** `load_initial` captures token T (gen 12) and
  reads; a switch to gen 13 lands; the gen-12 load finishes and
  swaps its results in — now observable as if they were gen-13
  truth.
- **Command race.** A command commits validly under gen 12 (the
  §5.3 guard ordered it before the switch). Its post-commit
  publish runs *after* the switch to gen 13. The commit was legal;
  publishing its effects as current-scope state is not — the
  new scope's queries must never display the old scope's write
  as their own truth.

Rules (normative):

1. **Every publication carries its captured scope token.**
   Bootstrap loads, command publications, and refresh/manager
   runs are all stamped with the token (or background lane) they
   began under. A publication whose token is not the current
   durable head token **must not swap in, must not dispatch,
   and must not mirror** (no watch update) — it is dropped
   silently at the publication boundary. Dropped ≠ lost: the
   underlying commit, if any, is durable and will be read by the
   new scope's own load; only the *visibility act* is suppressed.
2. **Invalidation precedes exposure — atomically across queries
   (round-3 protocol, R2-B1).** A scope switch, before any
   new-scope snapshot becomes observable:
   - advances the durable head (§4.3);
   - re-seeds readiness under the new token;
   - invalidates **every** scoped query snapshot to `Unresolved`
     (the Query initial state) under the new token as one batch:
     all swaps first, then all watch mirrors, then listener
     dispatch — no listener (shared, local, or watch) runs while
     the set is partially switched, and the spine's reentrant gate
     is released before dispatch so gated reads from listener
     callbacks (including on other threads they may join) cannot
     deadlock the transition (a `transitioning` flag held across
     dispatch still rejects nested/concurrent transitions with
     typed `TransitionInProgress` and never advances the
     generation). **Exception — same-query synchronous republish
     (final precision repair, M2):** a listener must not
     synchronously reload/republish its *own* query from inside
     its callback. Query dispatch holds that query's delivery lock
     across callbacks (frozen Query serialization of dispatch
     against subscribe/replay), so same-query re-entry deadlocks
     the dispatching thread mid-transition. This restriction is
     necessary under the frozen Query design; the safe alternative
     is to defer the republish until after callback delivery
     (queue it, or publish other queries only). See §12.
   - only then may new-scope loads publish.
   Listeners therefore observe: old-scope states … → invalidation
   to `Unresolved` (new token, all queries) → new-scope states.

   **Observer scope of this guarantee (final precision repair,
   M1):** atomicity is guaranteed to observers reached *through
   transition dispatch* — shared/local listeners invoked by the
   invalidation, and watch values at the moment their notification
   is dispatched (all mirrors complete before any dispatch).
   Independently polling `snapshot()` handles or watch `borrow()`
   values from another thread does **not** acquire the spine gate
   and may observe per-query intermediate states while the
   swap/mirror phases run; cross-query snapshot polling during
   `begin_scope` is therefore not atomic and must not be treated
   as a consistent multi-query read. No old-scope snapshot is
   ever *dispatched* under the new scope.
   Concurrent transitions on other threads likewise reject typed
   rather than interleaving generations; gated reads during
   dispatch evaluate against the already-advanced head and the
   fully swapped stamps.
3. **Publication is serialized with switch by the same mechanism
   family as §5.3.** Concretely, one of:
   - the publication check is itself the §5.3 conditional write
     pattern against the durable head (publish only if the
     conditional write matches zero-or-one as specified), or
   - publication runs inside the spine's single serialization
     domain (§8) where switch-and-invalidate is one critical
     section that publication also enters.
   Either way, "switch committed, then stale publish swaps in" is
   unrepresentable — not merely unlikely.
4. **Background lanes** publish under their lane identity and are
   unaffected by namespace switches (unchanged).

Implementation note (for §11 migration): Query's existing
generation/supersede tokens are *per-query load generations*, a
different counter from scope generation. The spine's publication
stamp is the scope token; per-query supersede continues to order
loads *within* a scope. Both checks apply; neither substitutes
for the other.

### 6.6 Availability derivation inherits publication suppression

Step 3/8 availability derivation (§6.3) consumes only snapshots
that passed §6.5. A baseline load whose publication was suppressed
as stale contributes nothing — readiness events for a superseded
token are already ignored by Readiness itself, and this rule
keeps the two layers consistent: no stale publication, no stale
availability.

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
| commit done, publication raced by a switch | commit is durable; publication is suppressed (§6.5); new scope reads the data through its own load, never as stale-scope visibility |

## 8. Concurrency discipline

The spine defines one **composition domain**: one store, one
serialization discipline. Within it, scope switch vs command commit
is safe by construction (the §5.3 atomic guard), so no global lock
ordering needs to be assumed between modules' internal locks.
Across processes, safety comes only from the host store's atomic
conditional transitions — in-memory adapters prove logic, never
multi-process atomicity (same honesty rule as Delivery).

**Multi-instance semantics (round 3, R2-B2).** More than one live
`Composition` over the same store is *safe but fenced*, via the
durable owner epoch (§4.2): construction claims the next epoch, so
the newest instance owns the scope and every earlier instance's
handles are stale — its executes reject `stale_scope`, claims and
initiations return typed `ScopeStale` (transport never invoked),
bootstrap drops before fetching, `rehydrated_handle()` returns
`None`, and publication is refused, all with zero writes from the
fenced instance. The owning instance adopts the persisted
generation without advancing it (pre-restart records claimable),
stamps its own query manager on adoption, and a switch/clear from
any instance re-claims the epoch for the switcher in the same
transaction. Two instances therefore never interleave writes under
one authority, and a zombie pre-restart instance is fenced by the
restarted owner's epoch. Running two live instances concurrently
is still unsupported host usage beyond this safety: volatile views
(readiness phase, query snapshots) are per-instance, and the
fenced instance's views are stale until it transitions again —
hosts must treat construction of a replacement instance as
superseding the old one. A store adapter cannot opt out of
fencing: construction claims the epoch or fails (M3).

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
adapters (in-memory logic adapter + one durable store adapter with
a declared §5.3 mechanism), mirroring the existing modules'
evidence bar. Logic-only adapters must be labelled as such; probes
1, 6, 12–16 are only meaningful against an adapter that actually
implements the declared mechanism:

1. **Scope race (MVCC form):** command transaction reads head at
   gen N; switch commits gen N+1 concurrently → command's guard
   matches zero rows (or its commit aborts) and **zero** domain
   writes become visible. The read-only-recheck interleaving of
   §5.3 must fail this probe.
2. **Restart monotonicity:** kill and restart; new generations never
   reuse a generation carried by a durable delivery record.
3. **Crash after commit, before publish:** restart; query rebuild
   shows the committed data; delivery record present exactly once.
4. **Rollback publishes nothing:** injected commit failure →
   no domain change, no delivery record, no receipt, no query
   notification.
5. **Duplicate command:** same operation id + same request
   fingerprint executed twice → one domain effect, one delivery
   record, second outcome reproduces the original committed
   outcome (§5.4 duplicate-result rule).
6. **Stale bootstrap:** response for a superseded generation is
   dropped pre-apply and (raced) by the in-transaction guard.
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
12. **Idempotency survives purge:** execute → deliver → purge
    delivery record → re-execute same operation id + same
    fingerprint → original committed outcome reproduced, no second
    domain effect (§5.4).
13. **Claim/send scope races:** switch committed (a) between claim
    transaction start and commit → claim matches zero / aborts;
    (b) after claim, before the initiation guard commits →
    initiation aborts with `ScopeStale`, no transport call
    observed; (c) after the initiation guard commits but before
    the transport function is invoked → the attempt is in-flight
    by the §5.6 linearization rule: exactly one physical send
    occurs under the old scope, its ack retires only its own
    record, the new scope is untouched (§5.6).
13b. **Idempotency-key reuse:** same operation id, different
     request fingerprint (or different command kind) → typed
     `idempotency_key_reuse` rejection, transaction rolled back,
     original receipt and domain state untouched (§5.4).
13c. **Duplicate result fidelity:** retry after losing the first
     response returns the original outcome class
     (`Committed` + original delivery state), across restarts and
     after delivery purge — never a degraded `AlreadyApplied`
     substitute (§5.4). **Explicit purge case (normative):**
     execute (outcome `Committed{Enqueued}`) → deliver to
     completion → purge the delivery record → re-execute same id +
     same fingerprint → result is still `Committed{Enqueued}`,
     reconstructed from the receipt's stored `outcome_class`
     alone, with the delivery table empty. A reconstruction that
     reads delivery state must fail this probe (it would report
     `Completed`-derived or missing results).
14. **Baseline consistency:** concurrent writer commits while
    `load_initial` runs → derived baseline describes exactly one
    store snapshot (all sections pre- or all post-commit), never
    a torn mix (§6.4). Stores without the §6.4 capability must
    fail this probe loudly, not pass it silently.
15. **Bootstrap publication race (§6.5):** `load_initial` under
    gen N is in flight; switch to N+1 commits and invalidates;
    the gen-N load finishes → its snapshots never swap in, never
    dispatch, never mirror; listeners observe `Unresolved` under
    N+1, then N+1's own load.
16. **Command publication race (§6.5):** command commits validly
    under gen N; switch to N+1 lands before its publish step →
    commit stands (durable, receipt + record intact), publication
    is suppressed; N+1's queries never display the gen-N write as
    current-scope truth.
17. **Atomic multi-query invalidation (§6.5 round-3 protocol):**
    a listener on the first invalidated query reads every affected
    query during notification → all read `Unresolved` under the new
    token (never a mixed set); nested transition from the listener
    rejects typed; gated reads proceed without deadlock.
18. **Cross-instance fencing (§4.2/§8):** independent instances
    over one store (separate connections/managers), sequentially
    and concurrently constructed → newest epoch owns; fenced
    instance's execute/claim/bootstrap/attempt/adoption refuse
    typed with zero writes and no transport invocation; owner
    adopts the same generation; clear+re-begin across instances
    advances monotonically. The concurrent-construction probe
    retains both instances and exercises execute+claim through
    each: exactly one commits/claims, the other refuses typed.
19. **Bootstrap epoch coherence (§6.3/§6.4):** store flipped and
    republished from a listener during baseline dispatch →
    baseline outcomes still describe the activated epoch exactly.
20. **Token issuer binding (§6.5/R2-M5):** a foreign coordinator's
    equal (namespace, generation) token differs from the genuine
    token, and presenting one coordinator's token to another
    coordinator is rejected (no event accepted, state unchanged)
    despite equal namespace+generation; clear invalidates even
    own-issuer former tokens.

## 11. Migration from today's four modules

1. Introduce the durable scope head port with a declared §5.3
   mechanism; rehydrate readiness from it (§4). Readiness' public
   lifecycle is unchanged.
2. Unify the record: Command's enqueue creates Delivery's intent
   directly (§5.7); delete the mapping adapter pattern and its
   thread-local context. The three scope shapes collapse to one
   structured scope created at the spine and consumed by both.
3. Replace the pre-transaction scope check with the §5.3 atomic
   guard; split validation into structural (§5.1) vs transactional;
   write the command receipt (with request fingerprint) for every
   committed command; duplicate lookup reproduces the original
   outcome (§5.4).
4. Add the §5.6 claim/initiation guards (with the initiation
   linearization point) to Delivery composition.
5. Move publish-after-commit into the spine (§5.2 step 9) and
   stamp every publication with its scope token (§6.5);
   repositories stop publishing on ad-hoc paths for scoped data;
   scope switch invalidates snapshots before new-scope exposure.
6. Implement the bootstrap sequence (§6) over the existing
   Query/Readiness APIs, including the §6.4 single-snapshot local
   read; availability mapper becomes a declared host input
   executed by the spine.

Internal lifecycles of Query, Command, Readiness, and Delivery do
not change in this migration. Only their joining changes.

## 12. Explicitly host-owned (not gaps)

- what a namespace means and who may begin one;
- bootstrap snapshot contents and availability mapping policy;
- transport, scheduling/wakeups, connectivity facts;
- canonical request representation per command (field order,
  inclusion list, encoding version) from which the §5.4
  fingerprint is computed;
- retry budgets/backoff values, delivery-record purge horizons,
  and command-receipt retention horizons (the latter two bounded
  below by the client↔server contract; receipts and delivery
  records purge independently, §5.4);
- synchronization/conflict semantics for replicated domain data;
- presentation, copy, and diagnostics storage;
- listener behaviour (M2): a listener must not synchronously
  reload/republish its own query from inside its callback —
  including during transition-reset dispatch — because Query
  dispatch holds that query's delivery lock across callbacks and
  same-query re-entry deadlocks the dispatching thread (wedging
  the transition in progress). Safe alternatives: defer the
  republish until after callback delivery, or publish *other*
  queries synchronously. Reading snapshots, gated spine reads,
  and nested-transition attempts (typed rejection) from listeners
  are safe;
- cross-query snapshot polling during a transition is not atomic
  (M1): presentation must key off notifications, not poll
  `snapshot()`/watch values across queries mid-`begin_scope`.

## 13. Freeze rule

Freeze when every probe in §10 passes on both adapters (with
logic-only adapters explicitly labelled, never cited for probes
1, 6, 12–16) and the forbidden list (§5.5) has no remaining legal
path in the public API. Reopen only for a demonstrated defect, per
the existing freeze rule — not for speculative completeness.
