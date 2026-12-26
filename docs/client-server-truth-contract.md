# Client ↔ Server Truth Contract

**Status: design freeze candidate (rev. 3). Reference
implementation in `crates/app-model/src/server_truth/` (in-process
receiver + client projection applicator + delivery bridge), with
invariant specification in `docs/module6-invariant-specification.md`
(stable per `docs/module6-spec-audit-12.md`). The §10 freeze rule
(both sides pass the §8 conformance suite against the same
fixtures) remains the condition for full bilateral freeze:
external server implementations have not yet run the suite.**

**Rev. 3 (sync-engine research amendments):** §6 revision is
commit-ordered; §10 gains checkpoint atomicity, the
hold-vs-rebase policy for catch-up over pending intents,
per-subset cursors with access-change handling, per-entity
pending markers, and poison-operation quarantine.

**Rev. 2 (domain-authority investigation):** §3 gains the
three-authority split (origination / acceptance / versioning)
and the authority-record fields; §4 gains the canonical-result
requirement; §6 gains per-entity versions; new §10 enumerates
conflict classes, tombstones, rejection visibility, and
revision-ordered convergence. No rev. 1 clause is removed;
§9's deferral of conflict resolution is narrowed accordingly.

Companion to [`composition-contract.md`](composition-contract.md)
(module 5). That document freezes how the client spine composes
locally. This one freezes what the client and server may each claim
about truth when they talk — so that "the client derived it
differently" and "the server assumed the client acked" become
impossible by construction, not by careful coding on both sides.

Both sides live in different repositories and release
independently. A frozen contract is the only thing that can keep
them consistent.

## 1. The general problem

> Two programs, one truth. Every fact must have exactly one
> authority, every transfer exactly one completion meaning, and
> every version exactly one compatibility rule — or the two sides
> will quietly diverge while each believes itself correct.

## 2. Principles

1. **Authority is per fact-class, declared once** (§3). Neither side
   guesses.
2. **Completion means the same thing on both sides** (§4). The
   client never releases a delivery record on weaker evidence than
   the server's promise, and the server never assumes receipt the
   client did not durably record.
3. **Identity is stable and scoped** (§5). Retries resend the same
   operation; nothing is ever re-keyed.
4. **Versions are explicit** (§6). Incompatible change is a new
   version, never a silent edit.
5. **Unknown is a first-class outcome** (§7). Timeout/disconnect is
   neither success nor failure on either side.
6. **The contract is checkable** (§8): golden fixtures and a
   conformance suite both sides run, so drift fails loudly in CI
   instead of in production.

## 3. Authority matrix

Declared per fact-class. The declaration lives in this document
(and in machine-readable form once implemented); code on both sides
references it, never re-decides it.

| Fact class | Authority | Client may | Server may |
|---|---|---|---|
| Account/session existence & credentials | Server | present, cache | issue, revoke |
| Entitlement/subscription state | Server | cache + display | decide, change |
| User-authored records (declared per aggregate) | Client origin, server acceptance | create/edit locally, deliver | accept/reject, store |
| Reference/catalog content | Server | cache, serve offline | publish revisions |
| Delivery operation records | Client (intent) → Server (acceptance/application) | enqueue, claim, retry | dedupe by scoped id, evidence |
| Each side's own diagnostics | That side | record | record |

Rule: **the non-authoritative side never invents the authoritative
fact.** Unknown authority ⇒ `Unknown` state on the client (never
empty, never entitled, never unentitled).

**Three-authority clarification (rev. 2):** the matrix's
"Authority" column conflates three separable questions, which
every fact-class declaration must answer independently:
*origination* (who may create a mutation), *acceptance* (who
validates/commits/rejects into shared truth — the server, for
every synchronized class, even client-originated facts), and
*versioning* (who assigns versions/sequences — always the
server for synchronized classes; client wall-clocks are never
ordering evidence). The authority record per fact-class is
therefore: `{ origination, acceptance, versioning,
conflict_class (§10), offline_semantics, deletion_semantics }`.
Classes with no synchronization (device-local drafts, caches)
have device authority and no server record, and must never be
presented as shared state. Illustrative assignments:
reference content and entitlements are server-originated;
learner facts (attempts, progress events) are client-originated
but server-accepted and append-only; learner-owned mutable
fields are client-originated, server-accepted, and
sequence-ordered (§10).

## 4. Completion semantics (the ack contract)

Evidence kinds, identical names on both sides:

| Evidence | Meaning | Releases client ownership? |
|---|---|---|
| `Applied` | server applied the operation's effect | Yes — always |
| `AcceptedResponsibilityTransferred` | server durably captured the exact scoped operation, guarantees eventual handling under its dedupe transaction, and surfaces terminal rejection through a durable channel the client can poll | Yes — only under that guarantee |
| `Progress` | accepted for processing, not finished | No |
| `Retryable` / `Unknown` | try again later, same identity | No |
| `Terminal` | will never be applied; reason code stable | Releases to terminal state (retained, visible) |
| `UserActionable` | blocked on a named user remedy | Pauses; never consumes retry budget as failure |

Hard rules:

- A bare `202`/send-return/timeout is **`Progress` at best**, never
  completion, unless the endpoint contract grants
  responsibility-transfer — and that grant is per-endpoint,
  declared, and versioned (§6).
- Completion evidence binds `(operation scope, operation id)`.
  Evidence for any other operation releases nothing.
- Recording completion is idempotent on the client; applying an
  operation is idempotent on the server keyed by the same scoped
  id. Duplicate delivery (at-least-once) is expected; duplicate
  *effect* is the server's dedupe obligation, never the client's
  hope.
- Acceptance may transform: the server may normalize, assign ids,
  or compute derived values. `Applied` evidence MUST carry the
  canonical resulting state (or its versioned delta) for affected
  entities plus the assigned server revision (§6); the client's
  projection adopts the canonical result for accepted fields.
  Pending intent never wins by resubmission, and the client must
  not re-derive the server's meaning from its submitted payload.
- A poison operation (deterministically failing validation no
  retry can fix — including a fingerprint/reuse mismatch
  (§5)) MUST be quarantined to a terminal/user-actionable
  outcome rather than blocking its lane forever; quarantine is
  surfaced, never silent drop-and-forget.
- The server must be able to answer, for any scoped id it has seen:
  `unknown | accepted | applied | terminal(code)` — this query is
  how the client reconciles after ambiguity (crash mid-send, lost
  ack). No evidence ⇒ no release, ever.

## 5. Operation identity

- Every client-originated operation carries a **stable scoped id**
  assigned once, at local commit: `(namespace, generation,
  operation_id)` or `(background lane, operation_id)`.
- The id is preserved byte-for-byte on every retry, in every
  transport header/payload field, and in server dedupe keys.
- The server echoes the scoped id in every response concerning
  that operation. Mismatched echo = no effect.
- Ids are never reused for a different payload. A changed payload
  is a new operation (new command → new id), even under the same
  user intent.

## 6. Versioning and compatibility

- The wire contract carries an explicit **contract version**
  (major for breaking, minor for additive).
- Additive fields: receivers must ignore unknown fields.
- Removed/renamed fields, changed evidence meanings, changed
  dedupe guarantees: **major version**, dual-support window
  declared in the release notes of both sides.
- Each deployment declares `min_client_contract` /
  `max_client_contract` it accepts; handshake mismatch is a typed,
  diagnosable outcome — never a silent downgrade, never a parse
  failure presented as user error.
- Accepted mutations carry a **global server revision** (total
  order over accepted mutations, the same revision bootstrap
  snapshots carry), **assigned at commit in commit order** —
  never from pre-commit sequences or timestamps, under which a
  late-committing transaction can slip past a client's cursor
  and never be delivered. Each entity also carries a **per-entity version**
  (revision at which it was last modified). A mutation carries
  the per-entity **base version** its originator had seen;
  acceptance compares base vs current to detect staleness (§10)
  — never silent overwrite.
- Bootstrap snapshots carry `(contract version, server revision)`
  so the client spine can apply-or-drop before touching the store
  (composition contract §6).

## 7. Unknown outcomes

- Client: possible-send + no completion evidence ⇒ record stays
  owned, retry scheduled with same identity. Never assumed
  delivered, never assumed failed.
- Server: request received but response lost ⇒ operation state is
  whatever the dedupe transaction committed; the status query
  (§4) is the only way the client learns it. The server never
  treats "client never asked" as licence to forget within the
  retention horizon.
- Retention horizon for finished ids is declared per endpoint and
  must exceed the client's maximum retry+reconcile window;
  completion evidence arriving after purge is ignored without
  resurrecting the record (already a Delivery invariant).
- The client's **command-receipt retention** (composition contract
  §5.4) is a separate, independent horizon on the client side: it
  must cover at least the maximum plausible re-submission window
  for that operation class, and should be aligned with — never
  shorter than — the window in which the server's dedupe record
  for the same scoped id is still authoritative. Purging delivery
  records never shortens receipt retention, and vice versa.

## 8. Conformance (how drift fails loudly)

1. **Golden fixtures**: recorded request/response pairs (including
   every evidence kind, version handshake, and error code) checked
   into both repositories; each side's CI replays them.
2. **Shared vocabulary**: evidence kinds, scope shape, and stable
   error codes are generated/mirrored from this declaration —
   hand-copied strings on either side are drift by definition.
3. **Negative probes**: mismatched scope echo, unknown contract
   version, ack for purged id, duplicate delivery — each must
   produce the specified safe outcome, tested on both sides.
4. **No silent leniency**: unknown evidence kinds and unknown
   contract versions are rejected (typed), never coerced.

## 9. What this contract deliberately does not decide

- payload schemas per aggregate (application-owned, versioned
  under §6);
- the choice of conflict class per aggregate — the classes
  themselves, tombstone rule, and convergence claim are
  contract-level (§10, rev. 2); picking among them, and any
  aggregate-specific merge within a class, stays application
  policy layered on top;
- transport choice, auth mechanics, rate limits, payload size
  bounds — declared per endpoint, versioned like everything else;
- retention/privacy policy beyond the horizon floor in §7.

## 10. Causality, conflicts, and convergence (rev. 2)

Authority (§3) says who may originate and accept; this section
says what happens when concurrent mutations collide. Conflict
handling is decided at acceptance by comparing the mutation's
base version (§6) with the entity's current version, under the
class's conflict class:

| Conflict class | Rule |
|---|---|
| Server-ordered | Later accepted value is truth; earlier pending intents reconcile to it (§7/§10 below) |
| Append-only union | Facts accumulate; integrity rejection is typed per fact, never a merge-away |
| Client-sequence-ordered | Per field/entity, the originator's causal sequence decides (deterministic tie-break by server arrival); the loser reconciles visibly |
| Reject-on-conflict | Stale base ⇒ typed rejection surfaced to the originator; no silent overwrite either direction |

Forbidden in all classes: last-write-wins by client wall-clock;
silent overwrite of a concurrent change; merge outcomes that
depend on client-side arrival order (responses may reorder —
application is revision-ordered); treating a duplicate (§5) as a
conflict or a new operation.

**Deletion** is a mutation with its own version (tombstone),
subject to the same base-version comparison and class rule.
Tombstones are retained at least for the §7 dedupe horizon plus
the maximum client offline window, so post-delete edits are
decided by rule, never resurrected by accident.

**Rejection visibility:** a terminal/user-actionable outcome
(§4) reconciles the local projection to server state for the
affected entities and surfaces typed — the user-visible local
commit is never silently rolled back, and a rejected operation
is never auto-resubmitted under a new id (that would forge a new
operation; §5 forbidden).

**Checkpoint atomicity and pending protection (rev. 3):**
catch-up applies in whole checkpoints: last-applied revision
advances only when a checkpoint's operations are complete —
never partially. While intents affecting an entity are pending,
catch-up over that entity follows the class's declared policy:

| Policy | Rule |
|---|---|
| **Hold** (default) | Checkpoint advance over entities with pending intents waits for their resolution; newer server state for untouched entities still applies |
| **Rebase** | Pending intents are replayed/re-derived on the new server state under the class's conflict rule before exposure; an intent whose effect changes produces its class-declared visible outcome |

Either policy must guarantee: a download never silently
overwrites an unuploaded local edit, and the projection never
flip-flops between server and pending values. The chosen policy
is part of the class's authority record (§3).

**Partial sync and access changes (rev. 3):** cursors are held
*per scope/subset*, not one global cursor. Gaining access to a
subset requires a full download of that subset (delta cursors
miss pre-existing rows); losing access requires explicit
server-driven removal (absence in deltas teaches nothing).
Membership changes in join/ACL tables are themselves versioned
changes that re-derive subsets.

**Pending presentation (rev. 3):** pending state is per-entity
metadata on the projection (this entity has unconfirmed local
intent), not only a global indicator — the client must be able
to show *which* records are unconfirmed, per §1's honesty rule.

**Convergence:** the client applies catch-up strictly in global
revision order (snapshot at revision R, then deltas > R;
responses at or below last-applied revision are dropped, never
merged backwards). Local projection = server state at
last-applied revision overlaid only with still-pending intents,
presented *as pending* (§1 of the module-6 investigation). If
both sides stop originating, projection and server state
converge to identical entity versions with every operation
accounted accepted, rejected-visible, or declared-pending —
that, and no stronger claim, is the contract's promise.
Multi-device note: device identity (§5 scoped id's origin) is
diagnostic/ordering input only; it never confers authority —
account scope and the authority matrix do.

Freeze rule: this contract is frozen when both sides pass the §8
conformance suite against the same fixtures. Changes require a
version bump and dual-side evidence, never a one-sided edit.
