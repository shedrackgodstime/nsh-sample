# Delivery lifecycle invariants (pre-design specification)

Status: consolidated invariants only. This document defines no public
API and no lifecycle state machine. It builds on
`delivery-investigation.md` and `delivery-lifecycle-investigation.md`.

## Acknowledgement resolution

There are two different remote facts, and they must not be conflated:

- **Acceptance evidence** — the remote transport/receiver accepted
  responsibility for the exact scoped operation.
- **Applied evidence** — the remote application confirms the operation's
  effect was applied. A guarantee that the effect *will* be applied
  exactly once under the receiver's deduplication transaction is
  responsibility-transfer acceptance (below), not observation of the
  effect itself.

**Closure rule:** a local delivery record may be released only by
*completion evidence sufficient for that operation's delivery promise* —
evidence after which no further local attempt is required for the
promised remote handling to occur.

Consequences:

- Applied evidence is always completion evidence for an
  “effect applied” promise.
- Acceptance evidence is completion evidence **only** when the
  receiving contract guarantees durable responsibility transfer:
  the exact scoped operation is captured, duplicates by that identity
  are safe, eventual handling is guaranteed, and terminal rejection is
  either impossible or surfaced through a separately owned, durable,
  observable channel the app accepts (not merely logs). Under that
  guarantee, responsibility — not merely a socket send — has moved.
- An HTTP `202`, a flush/send return, a timeout, or a disconnect is
  **not generic completion evidence**. `202` closes a record only if
  the endpoint contract above is actually provided.
- If the promise is “applied,” acceptance is progress evidence only;
  the record stays owned until applied evidence arrives.
- Unknown outcome (possible send, no completion evidence) is never
  completion and never ordinary failure.

The host transport adapter owns mapping raw transport results to
evidence kinds. The delivery lifecycle owns the rule that only
completion-class evidence releases ownership. This keeps the lifecycle
transport-independent without letting each adapter invent what
“acknowledged” means.

## Invariants

### Ownership and release

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| OWN-1 | Delivery ownership begins only after the intent is durably committed with the command; nothing is attemptable from an uncommitted transaction. | Command + storage | Durability level of host store | Crash/rollback the command tx; assert no deliverable record exists. |
| OWN-2 | Ownership is released only by durably recorded completion or terminal outcome. Send-return never releases it. | Delivery lifecycle | Adapter supplies completion evidence | Attempt returns locally but no evidence arrives; assert record still owned/eligible after claim expiry. |
| OWN-3 | Payload and committed domain state are immutable during delivery. Follow-up local change is a separate operation. | Delivery lifecycle | Payload semantics | Mutate attempt inputs between retries; assert identical payload/id are resent. |

### Atomic claims and fencing

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| CLAIM-1 | At most one active attempt owns a record at a time within the assumed worker concurrency domain; claiming is an atomic conditional transition, not read-then-send. | Delivery lifecycle + storage atomicity | Single-process vs multi-process domain | Barrier-race two workers on one record; exactly one claim succeeds. |
| CLAIM-2 | Attempt-outcome recording is fenced by claim identity. An expired/superseded attempt cannot overwrite a newer attempt's outcome. | Delivery lifecycle | Claim expiry value/duration policy | Expire+reclaim, then complete from old worker; assert newer history unchanged. |
| CLAIM-3 | An abandoned claim becomes reclaimable after expiry. Duplicate physical sends after reclaim are possible and must be safe. | Delivery lifecycle (expiry mechanism) | Expiry duration, clock source | Crash a worker after claim; advance clock past expiry; assert reclaim succeeds. |
| CLAIM-4 | Claim identity is unique per claim generation for a record (never reused across claims). Scope is re-checked at send initiation, not only at claim: a claim granted before a switch must not initiate a send after the switch. Sends already initiated before the switch are governed by SCOPE-3. | Delivery lifecycle + storage | Transport session binding to scope | Reclaim with reused worker id is fenced; switch between claim and send aborts initiation. |

### Crash recovery

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| CRASH-1 | Crash after command commit but before claim preserves the intent unchanged. | Storage durability | Store durability/fsync semantics | Restart from committed snapshot; assert record present and unchanged. |
| CRASH-2 | Crash during/after send without completion evidence yields unknown outcome: retry later with same identity/payload, never assume failure or success. | Delivery lifecycle | Transport timeout evidence | Drop worker mid-send; assert retry uses identical id/payload. |
| CRASH-3 | Acknowledgement durability and release are atomic, or split steps are idempotently reconciled on recovery. Losing ack may resend; it must not lose intent or falsely finish it. | Delivery lifecycle + storage | Store transaction capability | Crash between ack-record and release; restart; assert converges to finished without unsafe duplicate effect. |

### Acknowledgement semantics

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| ACK-1 | Only completion evidence (per the closure rule above) releases ownership. Acceptance without responsibility-transfer guarantee does not. | Lifecycle closure rule; adapter classification | Endpoint/transport contract incl. `202` meaning | Fake adapter: `202` without transfer guarantee → assert still owned; with guarantee → assert released. |
| ACK-2 | Completion evidence binds the exact scoped operation and scope. Evidence for another operation/scope releases nothing. | Delivery lifecycle | Correlation fields in transport evidence | Present ack for wrong id/scope; assert no release/mutation. |
| ACK-3 | Acknowledgement recording is idempotent: repeated completion evidence for the same operation is a safe no-op after release. | Delivery lifecycle + storage | Retention/tombstone horizon for finished ids | Deliver ack twice (incl. after restart); assert single release, no error, no resurrection. |
| ACK-4 | Valid completion evidence for a retained record takes precedence over an earlier retry/terminal attempt outcome for the same scoped operation (attempt history is preserved). Acceptance-as-progress evidence does not override a terminal outcome. | Delivery lifecycle | Evidence kind per ACK-1 | Late applied ack after exhaustion supersedes terminal outcome; acceptance-only evidence does not. |

### Retry and exhaustion

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| RETRY-1 | Outcome classification (accepted / retryable / terminal / user-actionable / unknown) is owned by the transport adapter/app, never inferred generically from raw codes. | Host adapter | Protocol/server semantics | Scripted adapter classifications map unchanged through lifecycle. |
| RETRY-2 | Retry eligibility (due time, attempt count/budget) is recorded atomically with the fenced attempt outcome. Connectivity may wake a scheduler but does not make a not-yet-due record eligible. Attempt budget counts claims, so a worker crashing mid-send cannot loop forever without exhausting. | Lifecycle mechanism; host policy values | Backoff function, budgets, jitter, wakeup triggers | Fake clock: reject early attempts; assert eligibility only at/after due time. Crash-loop claims exhaust budget. |
| RETRY-3 | Unknown-completion attempts are retryable (subject to idempotent handling), not terminal by default. | Delivery lifecycle | Receiver dedupe (see IDEMP-2) | Timeout after possible send; assert scheduled retry, not terminal. |
| RETRY-4 | Exhaustion becomes a visible retained terminal outcome with last evidence preserved. It is never silent deletion and never a retroactive command failure. User-actionable blockage is distinct from exhaustion: it pauses for the named host/user remedy rather than consuming the retry budget as terminal failure. | Delivery lifecycle records; host surfaces | Surfacing/support policy, retention duration | Exhaust budget; assert record retained/visible and original command outcome unchanged. |
| RETRY-5 | A declared ordering lane must define the effect of a predecessor's terminal outcome (successors visibly held/skipped/superseded by app policy) before delivery in that lane is enabled. Terminal predecessors never silently unblock or silently strand a lane. | App declaration; lifecycle enforcement | Lane semantics | Terminal predecessor: assert successor disposition matches declared lane policy, never an accidental send. |

### Scope retention and resumption

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| SCOPE-1 | Scope is a structured immutable fact captured at enqueue. Delivery never parses scope from `operation_id` and never re-scopes a record. | Command (capture) + delivery (enforce) | What namespace/generation means to the app | Switch scope; assert records keep original scope and no send uses new credentials/context. |
| SCOPE-2 | Records not yet attempted when their scope goes stale are retained paused by default. They resume only under their own scope (current again, or an explicit old-scope delivery policy). Discard requires explicit app retention policy. | Delivery lifecycle disposition; app retention policy | Retain vs discard policy; old-scope delivery permission | Switch, attempt claim, switch back with new generation; assert paused until policy allows. |
| SCOPE-3 | A physical send already in flight cannot be recalled. Its outcome may be recorded only against its matching scope/operation and must not mutate the new scope. Local discard after clear does not assert remote non-delivery. | Delivery lifecycle | Transport cancellation capability, purge policy | Switch mid-send; complete ack; assert only old-scope record retires, new scope untouched. |
| SCOPE-4 | Same-namespace/new-generation is a different scope unless the app explicitly declares continuity. Background-lane records are unaffected by namespace switches. | Readiness token + delivery enforcement | Continuity policy | Re-begin same namespace; assert old-generation records remain paused. |
| SCOPE-5 | Completion evidence arriving after a record's retention/purge horizon is ignored without resurrecting the record or affecting any successor record. | Delivery lifecycle + storage retention | Retention horizon vs receiver dedupe horizon | Purge finished record, replay its ack; assert no resurrection or cross-record effect. |

### Idempotency across attempts

| ID | Invariant | Owner | App/transport-specific | Probe |
| --- | --- | --- | --- | --- |
| IDEMP-1 | Command owns stable scoped identity creation; delivery preserves it byte-for-byte on every attempt and storage enforces its uniqueness at enqueue. | Command + storage | — | Retry path asserts id never regenerated. |
| IDEMP-2 | Delivery is at-least-once. Exactly-once *effect* requires receiver dedupe/application keyed by the same scoped id in the receiver's transaction; generic delivery must not claim it. | Receiver/app (effect); delivery (attempts) | Receiver dedupe horizon and transaction | Deliver twice to fake receiver; assert one applied effect. |
| IDEMP-3 | Any transport idempotency key/header uses the same scoped identity, never a per-attempt random value. | Host adapter | Transport header/protocol convention | Capture sends across retries; assert identical key. |

## Storage guarantees these invariants depend on

These guarantees hold only for record mutations performed through the
lifecycle's conditional transitions. Direct host/storage edits that
bypass claim/fencing/ack transitions are outside the contract and are
the host adapter's responsibility to prevent.



- Atomic conditional claim transition within the stated concurrency domain.
- Atomic fenced outcome+eligibility recording; atomic ack+release or
  idempotent recovery reconciliation.
- Durable uniqueness of scoped operation id and finished-id retention
  for the app's dedupe horizon.
- Commit visibility and crash durability at the host store's stated level.
- Restart-safe expiry/due-time handling despite wall-clock skew.

In-memory single-process adapters can prove lifecycle logic only; they
must not be cited as proof of multi-process claim atomicity or durability.

## Interactions preserved

- **Command** owns intent creation, stable identity, structured scope
  capture, and any ordering declaration. Delivery outcomes never alter
  returned command outcomes.
- **Readiness** owns scope currency and aggregate availability. Delivery
  consults currency at claim time; completion does not mark readiness
  `Ready`, and readiness phase does not by itself forbid delivery work.
- **Query** owns read state. Aggregate delivery visibility is a host
  publication, not delivery-owned query state.
- **Diagnostics** are observational only; durable delivery records are
  the source of truth.

## Open policy decisions (not invariant gaps)

Transport ack contracts per endpoint, claim-expiry values, scope
retention/resumption policy, retry classification/budgets, ordering
declarations, and finished-record retention horizons remain host/app
decisions. The invariants above must hold for every such choice.
