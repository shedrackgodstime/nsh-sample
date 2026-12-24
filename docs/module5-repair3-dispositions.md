# Module 5 Repair Dispositions (round 3 — repair2 audit)

Companion to [`module5-repair2-audit.md`](module5-repair2-audit.md)
(CONDITIONAL PASS; R2-B1/R2-B2 blocking, R2-M1..M5 major, m-1..m-5
minor). Previous audits and dispositions are preserved untouched as
evidence. **Not committed; Module 5 is not declared frozen by this
round.**

## Repairs

| Finding | Resolution | Evidence |
|---|---|---|
| R2-B1 dispatch under gate / partial sets | Three-phase atomic invalidation: swap ALL queries → mirror ALL watches (gate held) → release gate → dispatch ALL (transitioning flag held throughout, rejects nested/concurrent transitions typed; gated reads on other threads proceed against completed head+stamps, cannot deadlock). Manager API: `begin_scoped_reset` → `ScopedReset::{mirror_all,dispatch_all,finish}`; spine `apply_scoped_reset` inserts gate release between mirror and dispatch. Also fixes a round-2 regression: `reset_to_initial_scoped` now mirrors+dispatches again | `repair_r2b1_multi_query_atomic_invalidation` (listener on q1 reads q1+q2: both `Unresolved`, no data, nested → `TransitionInProgress`, old handle unpublishable); `repair_b1_nested…`, `repair_b1_gate_panic…` still pass |
| R2-B2 cross-instance authority | Durable **owner epoch** in the scope head (port: `ScopeHead.owner_epoch`, `claim_owner_epoch`, epoch conjunct in every §5.3 guard incl. claim typed guard). `Composition::new` claims next epoch (fences earlier instances); switch/clear re-claims in the advance tx; adoption requires epoch currency and stamps the adopting instance's manager (tracked `stamped_generation`, no redundant resets, `rehydrated_handle` stamps fresh managers). Fenced instance: execute `stale_scope`, claim/initiation typed `ScopeStale` (no transport), bootstrap dropped pre-fetch, adoption `None`, publication refused — zero writes. Contract §8 defines multi-instance consequences; epoch-0 adapters are single-instance-logic-only | `repair_r2b2_cross_instance_fencing` (independent instances/connections: all five fenced ops, owner adoption same-gen + claimable records, Degraded via stamped manager, clear+re-begin = gen+2), `repair_r2b2_concurrent_construction_race` (barrier construction+begin race: exactly one current authority, monotonic gen) |
| R2-M2/R2-M3 closure outcomes / torn composite | `bootstrap` drops the `query_outcomes` closure. Spine derives outcomes from `QueryManager::load_initial_scoped_epoch`: prepare+activate+outcome derivation under the run lock from activated snapshots, dispatch after. Names: sections positionally when counts match else `query#i`. §6.4 clarified: store-snapshot capability stays the host source obligation; manager-epoch coherence is the spine guarantee | All bootstrap probes on real outcomes (probe09 Degraded/Blocked, success→Ready); `repair_r2m2_bootstrap_epoch_coherent` (listener flips store + republishes other query during baseline dispatch; baseline outcomes remain `[false,false]` epoch truth — post-dispatch re-read would yield `[false,true]`) |
| R2-M5 ScopeToken forgery | Tokens issuer-bound: each `ReadinessCoordinator` gets a unique issuer id from a global counter; `is_current` equality now includes issuer, so an equal (namespace,generation) token from another coordinator is never current. `rehydrate_scope` narrowed `pub(crate)` (round-2, retained); `ScopeHandle::readiness_token()` accessor removed | `repair_r2m5_token_forgery_isolated` (foreign mint equal ns/gen differs, spine snapshot untouched) |
| R2-M1 claim docs | Delivery + spine claim docs now state the single-transaction ordering (typed guard first step inside the claim tx, epoch conjunct, `Stale`≠`Store`); orphaned/dedented doc comment in `DeliveryTx` fixed. Behaviour was already single-tx | code inspection; `repair_b3…` unchanged |
| R2-M4 probe 13c window | Rewritten around a test-adapter `InspectGate`: pauses inside the first delivery transaction AFTER the initiation guard commits (coordinator inspect), switch commits there, transport asserted not-yet-run, then released → exactly one send, `Completed`, new scope untouched. A post-guard recheck would abort (no transport) and fail | `probe13c_initiation_linearization` rewritten |
| m-1..m-5 (minor) | m-1: transitions contend with gated reads — now documented semantics (try-transition rejection incl. during brief gated reads; transitioning flag covers dispatch). m-2: legacy `reset_to_initial` retained `pub(crate)` for frozen standalone lifecycle, documented as such; spine never calls it. m-3: probe03 unchanged (accepted). m-4: probe14 header comment corrected in dispositions; store-batch proof stands, bootstrap coherence now separately probed (R2-M2). m-5: adoption reset skipped when manager already stamped at that generation | code + probes above |

## Frozen-module changes this round (each a demonstrated gap)

1. **Query** (`query/mod.rs`): deferred reset split
   (`reset_to_initial_deferred` swap-only; mirror+dispatch only via
   batch/single paths), `ScopedReset` three-phase batch,
   `begin_scoped_reset`, run-lock `load_initial_scoped_epoch` with
   in-section outcome derivation, outcome semantics = data-presence
   (completed Empty reports `false` — counting Empty as present
   misreported absent data as KnownPresent, caught by the new
   epoch probe). Justification: R2-B1 atomicity has no construction
   without swap-all-before-dispatch; R2-M2 derivation coherence has
   none without outcomes inside the activation section.
2. **Readiness** (`readiness/mod.rs`): issuer-bound `ScopeToken`
   (new private field + coordinator id), `rehydrate_scope`
   `pub(crate)` (landed round 2, retained). Justification: R2-M5 —
   equal-valued foreign tokens must not be current.
3. **Delivery** (`delivery/mod.rs`): typed guard gains
   `owner_epoch: Option<u64>` parameter (default ignores epoch for
   standalone adapters), coordinator `with_owner_epoch`, claim
   passes it, doc corrections. Justification: R2-B2 fencing must
   reach the claim transaction, the one ordering point §5.6.1
   allows.
4. **Composition port** (not a frozen module): `ScopeHead.owner_epoch`,
   `claim_owner_epoch` (default `Err` = unfenced), guard tuple
   gains epoch, `advance_scope` claims epoch in-tx.

No frozen lifecycle semantics changed: standalone suites pass
unmodified in both configurations (Query 8, Command 4+2, Readiness
unit counts unchanged, Delivery suites unchanged).

## Contract clarifications (recorded, not silent)

- §4.2/§8: owner epoch + multi-instance fencing semantics and
  consequences; epoch-0 adapters single-instance-logic-only.
- §6.5 rule 2: three-phase atomic invalidation protocol replacing
  the per-query visibility window.
- §6.3/§6.4: spine-derived epoch outcomes (no closure), outcome
  naming, data-presence semantics, manager-vs-store coherence split.
- §5.6.1: single-transaction claim stated normatively.
- §10: probes 17–20 added (atomic invalidation, cross-instance
  fencing, bootstrap epoch coherence, token issuer binding).
- README host obligations updated to match (gate protocol, epoch,
  bootstrap derivation, 29 probes).

## Remaining host obligations / limitations (honest)

- Exactly one *owning* instance at a time in practice: constructing
  a replacement fences the old one by design (safe, typed), but
  two live instances are unsupported usage beyond that safety —
  volatile views are per-instance and a fenced instance's views
  are stale until it transitions again (§8).
- Frozen unscoped Query/Command/Readiness/Delivery paths remain
  public for standalone use; composition hosts route scoped work
  through spine entries. Sealing is by spine authority (opaque
  handle, durable guards, epoch), not by removing standalone surface.
- `attempt_after_initiation` remains public on the frozen
  coordinator (accepted convention since round 2, m-3).
- §6.4 store-level snapshot coherence remains a host source/store
  obligation (per-query fresh-connection sources must not claim it);
  the epoch probe proves manager-level derivation coherence and
  probe 14 proves the store batch mechanism separately.
- Outcome bool is data-presence only; KnownEmpty-vs-Unknown policy
  remains the host mapper's (mapper input carries no per-query
  status beyond presence+stamp).
- Listener callbacks that synchronously join a thread needing the
  spine gate during the brief swap/mirror phase can still block
  that thread until dispatch; dispatch itself holds no gate, and
  snapshot/phased reads during dispatch are safe. Hosts must not
  synchronously republish a query from its own listener (frozen
  Query delivery-section rule, unchanged).

## Test evidence

- `cargo test -p app-model`: 69 unit + 6 + **29 composition** +
  4 + 8 + 2 + 2 + 4 + 5 + 1 doctests — all pass.
- `--features tokio-watch`: 71 unit, same 29 composition — pass.
- `scripts/check-boundaries.sh`: ok.
- Composition suite 24 → 29: added atomic multi-query invalidation,
  cross-instance fencing, concurrent-construction race, bootstrap
  epoch coherence, token issuer binding; probe 13c rewritten to
  the true guard→invoke window.

## Freeze recommendation

**Do not freeze yet — recommend independent re-audit of this
round's deltas.** The three blocking items have structural fixes
with deterministic probes (swap-all-before-dispatch construction,
durable epoch fencing at every guard, epoch-derived outcomes).
Remaining risk concentrates in the new epoch port surface
(adapter must implement epoch conjuncts to claim fencing) and the
per-instance volatile-view semantics under multi-instance misuse,
both now documented rather than implicit. A focused re-audit
should verify: (1) no dispatch path remains inside the gate,
(2) every spine guard carries the epoch conjunct, (3) outcome
derivation cannot re-read post-activation state, (4) probe 13c's
pause point is genuinely post-guard/pre-transport.
