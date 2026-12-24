# Client ↔ Server Truth Contract

**Status: design freeze candidate. Not implemented yet.**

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
- conflict resolution for concurrently edited records — the
  authority matrix says who may *originate*, not how divergent
  edits merge; that stays application policy per aggregate,
  layered on top of this contract;
- transport choice, auth mechanics, rate limits, payload size
  bounds — declared per endpoint, versioned like everything else;
- retention/privacy policy beyond the horizon floor in §7.

Freeze rule: this contract is frozen when both sides pass the §8
conformance suite against the same fixtures. Changes require a
version bump and dual-side evidence, never a one-sided edit.
