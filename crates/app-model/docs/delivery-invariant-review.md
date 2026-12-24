# Delivery invariant adversarial review

Method: attack `delivery-invariants.md` with concrete interleavings and
crash/scope/ack scenarios. No code, APIs, or lifecycle states designed.
Verdicts: **survives** (spec already covers), **amended** (wording gap
fixed in the invariant spec), **host obligation** (not generic).

## Scenario attacks

| # | Attack | Verdict |
| --- | --- | --- |
| 1 | Two workers read the same record, both send. | Survives CLAIM-1 only with atomic conditional claim in the real store; read-then-send adapters violate it. Multi-process atomicity is a storage precondition, not proven by in-memory tests. |
| 2 | Worker A claim expires, B reclaims and succeeds; A then reports failure. | Survives CLAIM-2 fencing: A's outcome write is stale and dropped. |
| 3 | Worker A claim expires, B reclaims; A then produces valid applied evidence (its send actually landed). | **Amended (ACK-4):** operation-level completion evidence may retire the same scoped operation, but must not rewrite B's attempt history. Acceptance-as-progress must not override a terminal outcome. |
| 4 | Same worker id reclaims after expiry and fencing token collides with its previous claim. | **Amended (CLAIM-4):** claim identity must be unique per claim generation, not per worker. |
| 5 | Crash after claim, before send, repeatedly (crash-looping payload/worker). | **Amended (RETRY-2):** budget counts claims, so crash-loops exhaust visibly instead of looping forever. |
| 6 | Crash after send, before ack is recorded. | Survives CRASH-2/IDEMP-2: unknown outcome, same-id redelivery; exactly-once effect needs receiver dedupe. |
| 7 | Crash after ack recorded, before release (split steps). | Survives CRASH-3 if ack+release atomic or recovery reconciles idempotently; otherwise host adapter violates precondition. |
| 8 | HTTP `202` treated as done, server later rejects asynchronously with no durable failure channel. | **Amended (ACK resolution):** acceptance closes only under responsibility-transfer guarantee with durable observable terminal-failure surfacing; otherwise progress only. |
| 9 | Applied ack arrives after retry exhaustion marked the record terminal. | **Amended (ACK-4):** valid completion evidence supersedes terminal outcome for the retained record; history preserved. |
| 10 | Duplicate ack after release; ack replayed after retention purge. | Survives within retention (ACK-3). **Amended (SCOPE-5):** after purge horizon, ack is ignored, never resurrects a record/new incarnation. |
| 11 | Scope switches between claim and send initiation. | **Amended (CLAIM-4):** scope re-checked at send initiation; a pre-switch claim must not initiate post-switch. Already-initiated sends fall under SCOPE-3. |
| 12 | Scope switches during send; ack arrives afterward. | Survives SCOPE-3: physical send cannot be recalled; ack retires only matching old-scope record, never new scope. |
| 13 | Pending old-scope records on a shared device after clear/sign-out. | Survives as explicit policy: retained paused by default; discard/purge is app retention/security policy, not lifecycle default. Local purge does not prove remote non-delivery for in-flight sends. |
| 14 | Re-login same namespace gets a new generation; old records strand paused. | Survives SCOPE-4 as safe default. Host obligation: declare namespace-level continuity explicitly if re-authenticated old-generation records must resume. |
| 15 | Ordering lane: predecessor exhausts terminally; successor behavior unspecified. | **Amended (RETRY-5):** lane must define terminal-predecessor disposition before enablement; never silent skip/block. |
| 16 | User-actionable failure (e.g. re-auth needed) counted as ordinary retry exhaustion. | **Amended (RETRY-4):** user-actionable pauses for host/user remedy, distinct from terminal exhaustion. |
| 17 | Unknown outcome retried against a receiver with no dedupe. | Host obligation: duplicate-safe receiver/transport contract is a precondition for safe redelivery (IDEMP-2). Generic delivery must not claim exactly-once effect. |
| 18 | Finished-id retention shorter than receiver dedupe/late-ack horizon; same id reused. | Survives only if retention horizons are coordinated host obligations (ACK-3/SCOPE-5/storage). Local deletion cannot resurrect or re-scope. |
| 19 | Host code edits delivery rows directly, bypassing claim/fence/ack transitions. | **Amended (storage section):** guarantees apply only through lifecycle transitions; raw bypass is adapter misuse, host must prevent it. |
| 20 | Connectivity returns; not-yet-due records attempted anyway. | Survives RETRY-2: connectivity is a wakeup, not eligibility. |
| 21 | Lease expiry by skewed wall clocks across processes attempts same record early. | Host/storage obligation: expiry clock discipline is a stated storage precondition; duplicate sends remain safe via IDEMP-2. |
| 22 | Delivery completion used to mark Readiness `Ready` or rewrite the original command outcome. | Survives interaction rules: completion is delivery evidence only; follow-up local change is a separate operation. |

## Amendments applied to the invariant spec

1. Applied vs guaranteed-apply terminology separated; responsibility
   transfer requires durable observable terminal-failure surfacing.
2. ACK-4 completion-evidence precedence over terminal outcomes.
3. CLAIM-4 unique claim generation + send-initiation scope recheck.
4. RETRY-2 budget counts claims (crash-loop bound).
5. RETRY-4 user-actionable distinct from exhaustion.
6. RETRY-5 ordering-lane terminal-predecessor policy required.
7. SCOPE-5 post-purge ack ignored without resurrection.
8. Storage section: direct-bypass edits are outside the contract.

## Residual host obligations (not generic guarantees)

- Atomic claim/fenced-outcome/ack transitions in the real store for the
  actual concurrency domain; crash durability and clock discipline.
- Per-endpoint ack contracts (including what `202` really guarantees),
  receiver dedupe transaction and horizons, retry classification,
  budgets/backoff values, scheduler wakeups, retention/purge and
  scope-continuity policies, ordering-lane declarations.
- Serializing scope switch/clear against delivery claim/send/ack
  recording where the host requires stronger-than-eventual scope cuts.

## Verdict

The invariant set survives the attacks after the wording amendments
above. Remaining risks are explicit adapter/storage preconditions and
app policy choices, not unspecified generic behavior. This supports
proceeding to a standalone delivery prototype — separately from any
broader synchronization design — while still not claiming production
concurrency/durability proof from in-memory adapters.
