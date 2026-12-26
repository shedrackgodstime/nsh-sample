# Module 6 Implementation Dispositions (reference server core)

Implements the server-side half of
[`client-server-truth-contract.md`](client-server-truth-contract.md)
rev. 3 as operationalized by
[`module6-invariant-specification.md`](module6-invariant-specification.md)
(stable per `module6-spec-audit-12.md`, twelfth adversarial pass).
Code: `crates/app-model/src/server_truth/` (+ frozen `DeliveryIntent`
unchanged; envelope lives beside it, spec Q4). Uncommitted pending
implementation audit and explicit commit instruction.

## What exists

| Spec area | Implementation |
|---|---|
| Q1 dedupe atomicity | Single-lock acceptance transaction in `receive`: dedupe check/insert, effect (sync) or capture (async), revision assignment at commit, one serialization domain (I1.4) |
| Q2 state machine | `OpState::{Accepted{capable,fence,art_issued,suspended_code}, Applied, Terminal, Quarantined}`; absorbing Applied/Terminal; dedupe precedence (I9.2a) |
| Q3 fingerprint | Canonical-string fingerprint over immutable operation bytes; first-seen wins; per-presentation rejection records keyed `(scoped_id, fingerprint)` with declared bound (plain beyond bound) |
| Q4 envelope | `Envelope` beside frozen intent: entity, base version, causal seq, contract version; fingerprint excludes remedy/correlation channels |
| Q5 revision/catch-up | Commit-ordered global revision + per-entity version; log entries; snapshot/catch-up with per-subset grants (`NeedsSnapshot` on gain, `Revoked` on loss); `ClientProjection` checkpoint-atomic applicator with hold/rebase-via-policy-fn and per-entity pending markers |
| Q6 conflicts | Four classes at acceptance (base-version compare, causal-seq compare, append integrity); definitive mapping = tx-recorded Terminal with chain-unbroken provenance (I6.1) |
| Q7 tombstones | Delete as versioned mutation; tombstone entity state; AppendOnly delete → `delete_not_supported` (I7.4 decided) |
| Q8 evidence | `status()` answer axis incl. presentation axis; `status_evidence` mapping for frozen reconcile; authenticity/correlation/freshness binding is the host adapter's duty at `deliver_via_server` — module issues bound outcomes only |
| Q9 generations | Head adoption/seeded heads; future-gen unrecorded `FutureGeneration`; stale-gen tx-recorded terminal (definitive only when chain-unbroken); rotation drains/terminalizes pending `Accepted`, ART must drain or rotation aborts (`art_pending_quarantined`, abort counted toward unavailable) |
| Q10 retention | Full→minimal downgrade (single lock per record key set), minimal expiry with chain-break (`expired_ids`), post-purge stale terminals plain (provenance-gated), minimal tuple incl. incarnation + alg id + definitive flag |
| UA lifecycle | Strong-class capture-to-suspended (initial fence 1), `suspend`, epoch-bound single-use remedy signals (`resume`, collapsed or re-arm), principal abandonment (suspended → `UA_superseded`, capable → `abandoned`), ART-issued exempt from suspend/abandon |
| ART | Capture-time classification binding; apply-time revalidation failure on ART-issued → `Quarantined` + ART flag flip (incident), never terminal |
| Delivery bridge | `deliver_via_server` (Applied/ART/Progress/definitive-plain Terminal/UA/FutureGeneration/Quarantined→Unknown) and `status_evidence` for frozen reconcile |

## Evidence

- Unit: 28 `server_truth` tests (dedupe/duplicate, fingerprint
  mismatch + presentation axis + injectivity, RejectOnConflict,
  ClientSequenceOrdered, AppendOnly + delete rejection, async
  capture + ART quarantine, UA suspend/resume/abandon, UA capture
  via validator + collapsed resume, rotation dispositions +
  quarantined-ART blocking/cumulative counter, purge-to-minimal +
  expiry provenance + rebirth incarnation/envelope freshness,
  catch-up/projection hold + checkpoint atomicity, handshake,
  presentation bound, still-needs-remedy resume stays suspended,
  validator-panic containment, watermark deployment-act advance).
- Integration (`tests/server_truth.rs`, 4 tests): redelivery after
  Unknown dedupes at the real server; conflict rejection lands
  `CertainNotApplied`/`DefinitivelyNotApplied` through delivery;
  UA pause → remedy resume → completion; crash-after-apply →
  status-evidence reconcile to `CertainApplied`.
- Suites: default **178 lib** + 34 composition + 13 durable-delivery
  + 10 lifecycle-SQLite + 4 server-truth integration + all standalone;
  `tokio-watch` identical (180 lib); `check-boundaries.sh` ok.
- Implementation audit #1 (`module6-implementation-audit.md`): FAIL
  with 12 repair items (§13a) — all repaired (payload-faithful
  revalidation, needs-remedy re-suspension, rotation quarantine
  blocking + per-generation cumulative counter/unavailable,
  incarnation/envelope purge at expiry, finish-seq purge predicate,
  ART eligibility barred for non-capture-decidable classes,
  fetch-gated reduced bridge + suspended-evidence refusal,
  injective length-prefixed fingerprints + digest presentation
  records with incarnation, watermark touches + monotone seeding,
  validator-panic containment, abandon definitive gating, status
  digest-form surface); spec ambiguities §13c resolved in spec text
  (seq ties, weak-UA binding scope, delete clears facts +
  unseen-delete tombstone, empty-subset catch-up).
- Delta audit (`module6-implementation-delta-audit.md`): FAIL with
  blocking residuals N1 (ART suspended instead of quarantined on
  execute-time remedy — certainty lie), N2 (delete didn't clear
  facts vs new I7.1 text), N3 (dead `ua:` check in async-capture
  probe minting a definitive terminal), plus N4 (seed bypass of
  unavailable), N5 (per-call leak), N6 (challenge residue), N7
  (presentation alg-id/dead incarnation). All repaired: ART branch
  precedes `ua:` suspension (quarantine, never suspend ART);
  `facts.clear()` on Delete; probe `ua:` handled as suspended
  capture; seed blocked by unavailable/quarantine; real intern
  cache; challenge cleanup on abandon/apply; presentation alg-id
  stored and read at status lookup. New discriminating tests:
  ART remedy-at-execute quarantine, delete-clears-facts, capture-
  probe remedy capture, fingerprint injectivity, cumulative
  rotation counter, rebirth incarnation freshness, still-suspended
  resume, validator-panic containment, watermark deployment acts.
  Pending spot re-audit.
- Spot audit (`module6-implementation-spot-audit.md`): CONDITIONAL
  PASS — N1/N2/N3(scoped)/N4/N5 verified; conditions C1 (SyncApply
  `ua:` twin + Weak probe guard), C2 (challenge cleanup on all
  suspension exits), C3 (`StillSuspended` code update + rotation
  drain `Suspended` disposition), C4 (presentation incarnation
  read in `status()`, shipped tests for the untested list). All
  repaired with discriminating tests (SyncApply flip capture,
  Weak record-free probe, challenge absence, intern pointer
  stability, digest-form echo). Pending delta-of-delta
  confirmation.

## Deliberate limitations / deferred (spec §11)

- **Single-process in-memory domain only.** No `ServerStore` port or
  durable adapter yet — durability/serialization-domain deployment
  is the production-adapter follow-up (same pattern as M1–M5 test
  adapters, now at the receiver). U12 multi-replica stance unclaimed.
- **Evidence authenticity is host-side** (I8.4): `deliver_via_server`
  assumes the host verified the wire response (correlation token,
  blob binding, trusted time); the module issues bound outcomes but
  performs no crypto. Golden-fixture conformance (§8) for external
  servers is not yet run — bilateral freeze condition (§10) open.
- **Rotation drain is synchronous** in `rotate_generation` (no
  async drain worker/quiesce marker persistence across crashes —
  rotation is one lock-held operation in the reference impl);
  abort-cycle unavailable marking is implemented via the counter.
- **Envelope grammar** is the reference canonical-string form
  (exact-bytes fingerprint disjunct, U1); payload interpretation
  (validators) is host-supplied per fact class.
- **Provenance chain** in-memory: `expired_ids` grows monotonically
  in the reference impl (bounded by purge cadence in production).
- Restored-domain re-seeding (salt/epoch/seq) is specified
  (I6.2(b)) but not implemented as a restore procedure — no restore
  entry point exists yet.
