# Module 5 Audit — Dispositions (repairs applied)

Companion to [`module5-audit.md`](module5-audit.md) (the audit that
withheld freeze). This file records, per finding, what was repaired,
what was demonstrated as a genuine frozen-module gap, and what
remains honestly partial. Code: `crates/app-model/src/composition/`
(spine rev. repaired), `tests/composition_sqlite.rs` (18 probes).

## Repairs

| Finding | Repair | Evidence |
|---|---|---|
| A1 gate deadlock | Gate is reentrant (owner-tracked); bootstrap no longer holds it across dispatch; suppression is by scope stamp at swap time, not lock-held | Probes 15/16 + full suite green; listener re-entry constructed in probe14 writer thread |
| A2 stale availability / unproven Ready | Availability re-derived from **post-apply** snapshot reads; success path probed | `probe_bootstrap_success_reaches_ready` |
| A3 probe 1 sequential only | True interleaving: deferred read tx at gen N, switch commits N+1, stale guard write refused (0 rows or busy) | `probe01…` rewritten |
| B1 claim ordering | `DeliveryTx::guard_scope` hook executed **inside** the claim transaction; spine guard retained as fast path; initiation guard remains the send gate | `probe13_claim_race…` now through spine |
| B2 linearization contradiction | New `attempt_after_initiation` (no post-guard scope recheck); spine uses it; standalone `attempt` keeps entry check | `probe13c_initiation_linearization` constructs post-guard switch |
| B3 baseline snapshot | `snapshot_sections(&[…])` — one read transaction for the whole batch; torn-baseline detector (200 writer flips vs 200 reads, s1.gen ≡ s2.gen) | `probe14…` rewritten — can fail |
| B4 ungated paths | `reset_to_initial` narrowed to `pub(crate)` + scoped variant; spine owns reset via manager batch; frozen public Query paths documented as standalone-only (composition hosts must use scoped spine entries) | API review below |
| B5 rehydration stub | `rehydrate_scope(volatile := durable)`; `Composition::new` seeds readiness from head without advancing; `rehydrated_handle()` adopts persisted generation; pre-restart records claimable | `probe_rehydration_adopts_persisted_generation` |
| Empty fingerprint | `execute` rejects empty/blank `canonical_request` (`empty_request_fingerprint`) | `probe_empty_fingerprint_rejected` |
| Overclaims | README/contract status corrected; proof labelling below | — |

## Demonstrated frozen-module gaps (smallest justified changes)

Each was required because the capability was absent, not because
the spine preferred convenience. All pre-existing suites pass
unmodified in both feature configurations.

1. **Delivery** (`delivery/mod.rs`): `DeliveryTx::guard_scope`
   with a default no-op (standalone adapters untouched), invoked
   inside the frozen claim transaction; `attempt_after_initiation`
   sharing `attempt`'s body with the scope recheck factored by a
   flag. Justification: §5.6.1/§5.6.2 ordering cannot be expressed
   through the previous port shape at all.
2. **Query** (`query/mod.rs`): scope-generation stamp on
   `ObsInner`; `swap_in_scoped` (atomic check+stamp+swap);
   `activate_pending_scoped`; manager `load_initial_scoped`,
   `load_scoped`, `reset_all_scoped`; `reset_to_initial` narrowed
   to `pub(crate)` with a scoped variant. Justification: §6.5
   suppression has no window between check and swap without it;
   the previous public reset also violated B4.
3. **Readiness** (`readiness/mod.rs`): `rehydrate_scope` —
   adopt durable generation, advance volatile counter past it.
   Justification: §4.2/§7 cannot be honoured otherwise (B5).

No other frozen-module changes. `Mutation::new`/`take_delivery`
`pub(crate)` (from the original implementation) remains.

## What each adapter proves (labelled)

- **SQLite reference adapter** (`composition_sqlite.rs`, 18 tests):
  per-transaction connections, `BEGIN IMMEDIATE`, conditional-write
  guard, WAL/FULL. Proves: restart monotonicity + rehydration,
  cross-connection scope/claim races, MVCC guard refusal,
  initiation linearization, purge survival, torn-baseline
  impossibility under concurrent flips, publication suppression.
- **In-memory/Mutex adapters** (earlier composition tests): logic
  only. Never cited for probes 1, 6, 12–16.

## Remaining honest partials

- **B4 residual:** frozen public paths (`QueryManager::load`,
  `load_initial`, direct `CommandExecutor`) still exist for
  standalone use. Composition hosts must route scoped work through
  spine entries; the spine cannot structurally prevent a host from
  bypassing itself entirely. Recorded as host obligation, not
  claimed as sealed.
- **§6.4 cross-process:** single-transaction snapshot reads prove
  consistency for snapshot-capable stores (SQLite WAL proven).
  Stores without snapshot reads must fence writers — declared
  obligation, not proven here.
- **Probe 6 raced guard / probe 15–16 constructed races:** now
  constructed (stale-snapshot guard, post-guard switch); pre-check
  drops remain covered. Probe 3's rebuild is via store rows +
  receipt counts after reopen, not a full manager restart replay.

## Freeze recommendation

Re-audit against this disposition list. If accepted, freeze may
proceed with the partials above carried as explicit host
obligations.
