# Module 5 Final Delta Audit (independent verification)

**Verdict: PASS — Module 5 is ready to freeze.**

Independent delta audit of the final precision repair (working
tree on `259fa03`, uncommitted) against
[`module5-repair3-audit.md`](module5-repair3-audit.md) findings
M1–M3 and probe-quality minors, by direct source inspection plus
one temporary scratch exercise (M3, below; deleted after use, no
implementation changes). Repair dispositions were treated as
claims, not proof. No implementation code was modified; no commits
made; all previous audit/disposition documents preserved.

Evidence run this session: `cargo test -p app-model` (69 + 6 +
**30 composition** + 4 + 8 + 2 + 2 + 4 + 5 + 1 doctests, all pass);
`--features tokio-watch` identical (71 unit, 30 composition);
`scripts/check-boundaries.sh` ok.

---

## 1. M1 — Atomicity scope: CONFIRMED CLOSED

The previous unconditional claim ("no instant… nor a
mixed-generation query set") is gone. Contract §6.5 now states the
guarantee precisely: atomicity for observers reached *through
transition dispatch* (shared/local listeners; watch values at
dispatch, all mirrors preceding any dispatch), with independent
`snapshot()`/watch polling explicitly non-atomic during
swap/mirror and forbidden as a consistent multi-query read
(`docs/composition-contract.md:660-671`). Consistency verified
across every surface:

- Contract §4.3 step 3 was already listener-scoped ("no listener
  may observe a partially switched query set", line 184) ✓.
- Contract §10 probe 17 "(never a mixed set)" is scoped by its
  own text to listener reads during notification ✓.
- README: "atomic for *dispatch observers*" (line 75) ✓.
- API docs: `apply_scoped_reset` (spine.rs:294ff) now carries the
  M1 scope-limit paragraph; Query `reset_all_scoped` /
  `begin_scoped_reset` docs qualify "atomic batch" identically ✓.
- Remaining "atomic" uses (status header, §5.3, apply, epoch
  derivation) refer to transaction/stamp atomicity, not
  cross-query observer atomicity ✓.

No remaining unconditional mixed-generation claim found by grep
over contract, README, and source docs.

## 2. M2 — Synchronous republish restriction: CONFIRMED CLOSED

Obligation is explicit and consistent in contract §6.5 rule 2
(exception paragraph, lines 646–655), contract §12 (host-owned
list), and README host obligations ("Listeners must not republish
their own query synchronously"). Mechanism matches code exactly:
`dispatch()` holds the per-query `delivery` lock across both
listener loops (query/mod.rs:721, 730–753), so same-query
synchronous reload/republish re-enters `dispatch()`→`lock()`
on the same thread and deadlocks mid-transition; restriction is
necessary under frozen Query serialization (dispatch vs
subscribe/replay sharing that lock, `in_delivery` 623–631) —
no Query redesign attempted or needed. Safe alternatives stated
accurately: deferring until after callback delivery (lock
released when dispatch returns), publishing *other* queries
synchronously (distinct delivery locks; probed working in the
bootstrap-epoch probe's mid-dispatch cross-key publish), gated
spine reads and typed nested-transition attempts from listeners
are safe. No API doc promises arbitrary listener re-entry safety:
spine `TransitionGuard`/`apply_scoped_reset` docs now carry the
exception inline, and Query's module/subscribe docs already
stated the prohibition (verified lines 28–31, 542).

## 3. M3 — Epoch enforcement: CONFIRMED CLOSED (exercised)

- **Mandatory claim.** `claim_owner_epoch` has no default
  (store.rs:66, required trait method — compile-time enforced for
  every adapter). `Composition::new` expects the claim transaction
  to succeed (spine.rs:245–246): construction fails loudly, the
  previous `unwrap_or(0)` silent fallback is gone from source
  (grep-verified).
- **Positive handles.** All four `ScopeHandle` constructions in
  the spine set `owner_epoch: self.owner_epoch` (spine.rs:350,
  380, 432, 449), sourced solely from the successful claim
  (adapter contract: increments from 0, returns ≥1; reference
  adapter does). Verified exercised: cross-instance probe asserts
  strictly increasing epochs; race probe asserts distinct epochs;
  scratch exercise (below) asserted `handle.owner_epoch() >= 1`
  through the real spine.
- **Fail-closed typed guard.** Default `guard_scope_typed`
  returns `Err(())` whenever an epoch is presented
  (delivery/mod.rs, typed-guard docs + impl); standalone
  (`None`) delegates to `guard_scope` as before.
- **Exercised through the actual spine claim path** (temporary
  scratch test, in-memory store implementing `guard_scope` only
  on its DeliveryTx, run this session, then deleted — working
  tree contains no scratch file):
  `Composition::claim_next_guarded` with that adapter returned
  `Err(DeliveryError::Store)`, record attempt_count stayed 0 and
  claim stayed `None` (fail-closed, nothing silently claimed);
  the *same* adapter via standalone `DeliveryCoordinator`
  (epoch `None`) claimed successfully — compatibility preserved
  and demonstrably not leaking into the spine path (the spine
  always presents `Some(epoch)` when handle epoch > 0, and
  handles are now always > 0). A second scratch case confirmed a
  replacement instance fences its predecessor's adoption and
  publication on this adapter too.
- Standalone suites (delivery 2+2, command/delivery integration)
  pass unmodified in both configurations — epoch-`None`
  compatibility intact.

Residual observation (not a finding): the spine trusts the
adapter port contract that a successful claim returns ≥1 (as it
trusts every other port contract, e.g. transact atomicity); a
deliberately contract-violating adapter returning `Ok(0)` is host
code breaking its own port, same class as a guard that lies.

## 4. Strengthened probes — quality assessment

1. **Concurrent construction race — genuine.** Retains both
   `Arc<Composition>` instances and handles across a barrier-
   synchronized construction+begin race on independent
   connections; asserts distinct epochs, exactly one handle
   matching the durable head (generation+epoch), then *operates*
   through both: current instance executes (committed) and claims
   its record; fenced instance's execute rejects typed
   `stale_scope` with a DB-level zero-write assert and its claim
   returns `ScopeStale`. Would catch: non-durable/non-distinct
   epoch claims, advance not recording epoch, guards ignoring
   epoch (fenced execute would commit → DB assert fails).
2. **Token issuer isolation — genuine.** Equal
   (namespace, generation) tokens from two coordinators differ;
   presenting A's token to B (and vice versa) is rejected with
   the receiving snapshot byte-unchanged; own-issuer token still
   accepted; `clear_scope` invalidates even own former tokens.
   Would catch: removing issuer binding (ta == tb → B accepts →
   assert fails). The earlier spine-snapshot leg remains in the
   probe but the cross-manager legs now carry the proof.
3. **Gate panic recovery — genuine, with one nuance.** Listener
   really panics during transition reset dispatch (armed
   swap-once); outer `begin_scope` completes Ok with generation
   advanced exactly once (dispatch's per-listener
   `catch_unwind`), and a subsequent transition succeeds with
   gated reads working. Would catch: dispatch not isolating
   listener panics (outer call panics) and wedged
   transitioning/gate state (second transition rejects). Nuance:
   because `dispatch` catches the panic, the
   unwind-through-spine-frames path (Drop clearing
   `transitioning` on panic in swap/mirror phases) is verified by
   code inspection (TransitionGuard/GateGuard Drop impls, no
   early-return path bypasses them, stamped_generation only set
   post-mirror so recovery re-resets) rather than by this probe.
   The probe meets its stated condition (real panic injected,
   subsequent transition succeeds).

No probe was found that passes without exercising its claimed
condition among the three strengthened probes. Previously noted
weak spots elsewhere (probes 15/16 gate-level construction,
probe14 wrt bootstrap) are documented limitations in the
contract/dispositions, not misclaimed proofs, and are unchanged.

## 5. Regression results

- Default: 69 unit + 6 + **30 composition** + 4 + 8 + 2 + 2 + 4 +
  5 + 1 doctests — all pass.
- `tokio-watch`: 71 unit, identical suites — all pass.
- `scripts/check-boundaries.sh`: ok.
- Final-round frozen-module deltas inspected: Delivery typed-guard
  default (fail-closed) + docs; Query docs only (no behaviour
  change); Readiness untouched this round. Round-3 guarantees
  (three-phase invalidation, epoch derivation, single-tx claim,
  issuer tokens, probe-13c window) all still green via their
  probes in both configurations.
- Scratch M3 test removed; `git status` shows only the audited
  repair files and audit/disposition documents.

## 6. Remaining host obligations (final)

1. Epoch-capable store adapter (required claim) + epoch-aware
   typed Delivery guard override for spine use — now
   construction/claim enforced fail-loud/fail-closed (M3).
2. Listeners: no synchronous same-query republish/reload from
   callbacks (defer post-delivery); other-query publishes and
   gated reads safe.
3. Presentation keyed off notifications; cross-query snapshot
   polling mid-transition is non-atomic (M1).
4. §6.4 snapshot-capable source/store for store-level baseline
   coherence (spine guarantees manager-epoch derivation).
5. One owning instance at a time (construction supersedes);
   scoped work via spine entries; standalone epoch-`None`
   Delivery behaviour remains available outside the spine only.

## 7. Freeze recommendation

**PASS — freeze Module 5.** M1–M3 are closed with evidence:
wording now matches provable behaviour exactly, the republish
restriction is explicit and mechanism-accurate, epoch enforcement
is structural (compile-time required claim, loud construction,
fail-closed claim guard — exercised end-to-end through the real
spine this session), and all three strengthened probes genuinely
fail under their broken implementations. No unresolved
architectural or contract-accuracy findings remain; the residual
items in §6 are host obligations, stated in the contract, not
defects. Commit of the accumulated rounds is the user's call.
