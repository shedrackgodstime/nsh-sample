# Module 5 Final Precision Repair — Dispositions

Companion to [`module5-repair3-audit.md`](module5-repair3-audit.md)
(CONDITIONAL PASS; M1/M2/M3 major, probe-quality minors, no blocking
findings). All previous audits/dispositions preserved untouched.
**Not committed.** This round closes the round-3 audit's majors by
documentation precision + two small structural closures; no
gate/readiness/query semantics were redesigned.

## Dispositions

| Finding | Resolution | Exact changes |
|---|---|---|
| **M1 — atomicity overclaim** | Guarantee re-scoped to *dispatch observers* (shared/local listeners at dispatch; watch values when their notification dispatches, mirrors complete first). Independent `snapshot()`/watch polling during swap/mirror phases explicitly non-atomic (per-query locks, no spine gate) — stated in contract §6.5 (new "Observer scope" paragraph replacing "no instant… nor a mixed-generation query set"), README Transitions bullet, `apply_scoped_reset` doc, `reset_all_scoped`/`begin_scoped_reset` docs. §4.3 already listener-scoped, unchanged | `docs/composition-contract.md`, `crates/app-model/README.md`, `crates/app-model/src/composition/spine.rs` (docs), `crates/app-model/src/query/mod.rs` (docs) |
| **M2 — synchronous same-query republish** | Restriction documented as binding host obligation (contract §6.5 rule 2 exception paragraph + §12 bullet; README bullet): listener must not synchronously reload/republish its own query — Query dispatch holds the per-query delivery lock across callbacks (frozen serialization vs subscribe/replay), so same-query re-entry deadlocks the dispatching thread mid-transition and wedges the transitioning flag. Safe alternatives: defer republish until after callback delivery; publish *other* queries synchronously; snapshot reads/gated reads/nested-transition attempts (typed) are safe. Blanket "cannot deadlock" wording qualified accordingly. **No Query redesign**: removing the restriction needs a frozen-semantics change (delivery-lock serialization), disproportionate to a documented host rule that Query's own docs already stated (query/mod.rs:28–31, 542) | contract §6.5/§12, README, spine `TransitionGuard`/`apply_scoped_reset` docs |
| **M3a — silent epoch 0** | Structural: `ComposedTx::claim_owner_epoch` default removed (required method, Module 5's own port); `Composition::new` now `.expect(...)`s the claim — construction fails loudly, never degrades to unfenced. Epoch-0 remains only as a don't-care `guard_scope` input outside the spine; spine handles are always ≥1. ScopeHead/spine/contract §4.2/§8/README wording updated | `composition/store.rs`, `composition/spine.rs`, contract, README |
| **M3b — silent claim non-fencing** | Fail-closed default: `DeliveryTx::guard_scope_typed` with `owner_epoch.is_some()` returns `Err(())` unless overridden — spine claims through a `guard_scope`-only adapter surface as `DeliveryError::Store` with nothing claimed, never silently unfenced. Standalone coordinators (epoch `None`) keep default delegation unchanged. Contract §5.6.1 + trait docs state spine adapters MUST override the typed guard | `delivery/mod.rs`, contract §5.6.1 |

## Probe strengthening (audit §4 weak spots)

| Probe | Strengthening | Broken implementation it now catches |
|---|---|---|
| `repair_r2b2_concurrent_construction_race` | Retains both `Arc<Composition>` instances + handles; asserts distinct epochs, exactly one matches durable head, then exercises both: current executes + claims its record; fenced execute rejects `stale_scope` (zero rows in DB) and claim returns `ScopeStale`. Old version only counted handles | Epoch claim not durable/distinct, advance not recording epoch, or guards ignoring epoch — fenced execute would commit (DB assert fails) |
| `repair_r2m5_token_forgery_isolated` | Adds true cross-manager rejection: coordinator B presented coordinator A's token with equal (namespace, generation) → `baseline_loaded` false, B snapshot unchanged (and vice versa); own-issuer token still works; `clear_scope` invalidates even own former token | Removing issuer binding makes ta == tb, so B would accept A's token → assert fails |
| `repair_gate_panic_recovers_transitioning` (new) | Listener actually panics during transition reset dispatch (armed once). Asserts: poisoned transition still completes Ok with gen+1 (dispatch isolates listener panics), then a subsequent `begin_scope` succeeds (gen+2) and gated reads work | Transitioning flag/gate cleared only on happy path → second transition rejects `TransitionInProgress` forever; dispatch not isolating panics → outer call panics |

Suite size: 29 → **30 composition tests** (panic probe added; two
rewritten in place). Pre-existing nominal panic leg in
`repair_b1_gate_panic_and_concurrent_transitions` left as-is
(concurrency behaviour still probed there; panic now covered
genuinely by the new probe).

## Verification

- `cargo test -p app-model`: 69 unit + 6 + **30 composition** +
  4 + 8 + 2 + 2 + 4 + 5 + 1 doctests — all pass.
- `--features tokio-watch`: 71 unit, same composition/standalone
  suites — all pass. (Standalone Delivery suites unaffected by the
  fail-closed default: they present no epoch.)
- `scripts/check-boundaries.sh`: ok.

## Remaining host obligations (consolidated)

1. Epoch-capable store + epoch-aware Delivery typed guard are now
   compile/construction-enforced (M3); hosts must still supply a
   §5.3-mechanism adapter and declare it.
2. Listeners: no synchronous same-query republish/reload from
   callbacks (defer; other-query publishes and gated reads safe) — M2.
3. Presentation keys off notifications; cross-query `snapshot()`/
   watch polling during a transition is non-atomic — M1.
4. §6.4 snapshot-capable source/store (one read tx or writer
   fencing) for baseline store coherence; spine guarantees
   manager-epoch derivation only.
5. One owning instance at a time by design (construction
   supersedes/fences predecessors); scoped work via spine entries;
   frozen unscoped paths remain standalone surface, including
   epoch-`None` standalone Delivery coordinators (deliberate
   compatibility path: epoch distinction does not exist outside
   the spine, and the spine can never silently inherit it).

## Intentionally weaker standalone behaviour (explicit)

- Standalone `DeliveryCoordinator` (no spine): epoch `None` →
  default typed guard delegates to `guard_scope`; adapters may
  even use the default-`true` guard. Logic-only guarantees,
  unchanged frozen semantics. The fail-closed default applies
  *only* when an epoch is presented (spine path).
- `guard_scope` expected-epoch `0` = don't-care remains available
  for adapters driven outside the spine; the spine never issues
  epoch-0 handles.

## Freeze recommendation

**Ready for final independent delta audit.** M1/M2 are closed by
wording that now matches provable behaviour; M3 is closed
structurally (required epoch claim with loud construction
failure; fail-closed typed-guard default). The three weak probes
now fail under their respective broken implementations (stated
above). Remaining known limitations are the long-standing,
documented ones (standalone ungated surface, §6.4 source duty,
per-instance volatile views under multi-instance misuse) — none
reopened. Recommend a delta-only audit of M1–M3 + the three
probes, then freeze if confirmed.
