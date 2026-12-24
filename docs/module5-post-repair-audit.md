# Module 5 Post-Repair Audit (independent verification)

**Verdict: CONDITIONAL PASS — continue repairing; do not freeze yet.**

This audit independently re-verifies the repairs in `259fa03`
against [`composition-contract.md`](composition-contract.md)
(rev. 3.1), the original findings in
[`module5-audit.md`](module5-audit.md), and the repair dispositions
in [`module5-audit-superseded.md`](module5-audit-superseded.md), by
direct source inspection. It assumes nothing in the repair report
is correct. Implementation code was not modified during this
audit; no commits were made.

Test evidence (this session, `CARGO_TARGET_DIR` isolated):
`cargo test -p app-model` — 69 unit + 6 + **18 composition** + 4 + 8
+ 2 + 2 + 4 + 5 + 1 doctests, all pass; `--features tokio-watch`
identical counts (71 unit). `scripts/check-boundaries.sh` passes.
Passing is necessary, not sufficient — §4 judges each probe by
what it actually exercises.

---

## 1. Findings

### Blocking

**B-1 (A1 residue). The reentrant gate spins; nested `begin_scope`
from a listener can still deadlock by lock ordering.**
`ReentrantGate::lock` (spine.rs:48–78) busy-yields while another
thread holds the gate. That is liveness-critical code with no
backoff cap and no panic safety discussion: if the holding thread
panics while holding, `GateGuard::drop` does run (unwind) — good —
but if the holder blocks on a store transaction (`BEGIN IMMEDIATE`,
up to `busy_timeout=10000` in the reference adapter) while a
listener thread spins on the gate and that listener's thread is
the one that must commit/rollback for the holder to proceed, the
system wedges until timeout. More importantly the disposition
claim "bootstrap no longer holds it across dispatch" is only
partly true: `begin_scope` holds the gate across
`reset_all_scoped`, whose resets **dispatch to listeners**
(query/mod.rs reset path) — a listener calling any gated spine
method re-enters (now safe), but a listener calling
`Composition::execute` (ungated) racing a concurrent switch is
ordered only by the store guard, which is correct — yet a listener
calling `begin_scope` recursively advances the durable generation
mid-switch-barrier, leaving the outer begin's returned handle
stale-by-construction with no error. No probe constructs listener
re-entry into gated methods at all (A1's stated verification task
"nested calls" is unimplemented as evidence). **Repair:** replace
spin-wait with a `Condvar`-backed gate or a real `Mutex` +
explicit non-holding design (gate only around head-check, never
held across dispatch — including resets), and add nested/reentrant
+ cross-thread probes.

**B-2 (B5 residue). Rehydration still advances nothing — but
`begin_scope` after restart orphans, and `new`+`rehydrated_handle`
double-advance volatile counter.**
`Composition::new` seeds readiness via `rehydrate_scope`, whose
`next_generation = max(current, durable+1)`. `rehydrated_handle()`
then calls `rehydrate_scope` **again** (spine.rs:199), resetting
the snapshot to `Starting/Unknown` — a handle obtained this way
silently erases any lifecycle progress made through the `new()`
seed. And the documented host flow ("adopt the handle, claim old
records") works only if the host calls `rehydrated_handle()` and
never `begin_scope`; nothing prevents the natural
`begin_scope(same_namespace)` after restart, which advances the
durable generation and permanently orphans every pre-restart
delivery record — the exact B5 defect, now one method-call away
with no warning in the API. Probe `probe_rehydration…` covers the
happy adoption path only. **Repair:** make `new()` not seed (or
make `rehydrated_handle` idempotent and document begin-after-restart
orphaning as a typed outcome), and probe the begin-after-restart
case explicitly.

**B-3 (B1 residue). Claim guard is in-tx, but failure mode is
misreported and the fast path can mask it.**
`claim_next` returns `Err(())` from the transaction when
`guard_scope` is false, which the coordinator maps to
`DeliveryError::Store` — a stale-scope claim is indistinguishable
from a store failure to callers. The spine's pre-guard usually
short-circuits this, but the race the guard exists for (switch
commits between spine guard and claim tx) surfaces as `Store`,
not `ScopeStale`. Contract §5.6.1 requires the stale outcome to
be the stale outcome. **Repair:** typed guard-failure channel
(e.g. tx returns a distinct enum), probe the between-guard-and-claim
window deterministically (barrier-synced switch).

### Major

**M-1 (A2 residue). Bootstrap `Ready` is proven; post-apply
availability is still derived from the wrong snapshot set.**
Step 8 re-reads `snapshot_sections(sections)` — the *declared*
section list — but authoritative availability should describe
queries' post-apply outcomes, and the mapper receives
`(name, has_rows)` pairs from the store, not query snapshot
existence. If a section exists in the store but its query errors,
`Ready` is still reported. The success probe passes because the
mapper is `mapper_present` over store rows. Contract §6.6 says
derivation inherits publication suppression; nothing in the
current code connects query publication outcomes to the mapper
input. **Repair:** derive post-apply outcomes from scoped query
snapshots (post-load), or amend §6.3/§6.6 to define availability
as store-row presence (host policy) and say so.

**M-2 (B3 residue). `snapshot_sections` is one tx — proven.
But `bootstrap`'s *baseline* is still two reads.**
Step 2 runs `load_initial_scoped` (query snapshot state) and then
`snapshot_sections` (availability) as separate reads; a writer
committing between them makes baseline availability describe a
different store instant than the queries just loaded — precisely
the torn-baseline class, relocated one level up. Probe 14 tests
the store batch in isolation, not bootstrap's composite read.

**M-3 (B4 residue). Ungated paths remain structurally available,
and the spine adds new ones.**
`publish_scoped` is public; `execute`, guarded claim/attempt are
public; nothing stops a host from calling `QueryManager::load`
(audit-acknowledged) — but additionally `ScopeHandle` fields are
public (`namespace`, `durable_generation` constructible by any
caller: `ScopeHandle { namespace: x, durable_generation: 999,
readiness_token: forged }` compiles externally), so guards,
publication gates, and record scopes can be forged without any
spine involvement. `reset_to_initial` is now `pub(crate)` ✓, but
`reset_all_scoped` is public on the manager. The disposition
records B4 as "host convention" — accurate, but then §2.1's
"pass through this composition and nowhere else" and the README's
"only sanctioned way" overclaim. **Repair:** make `ScopeHandle`
opaque (private fields + spine constructors), or downgrade the
claims.

**M-4 (13c residue). Initiation linearization probe proves the
mechanism, not the window.**
`probe13c` switches *inside* the transport closure. By then the
guard has committed and the send is in-flight — the probe proves
post-guard completion survives a switch (B2's core), which is
real. But it never constructs "guard commits → switch commits →
transport invoked" as separate steps (the switch happens after
transport entry, not between guard and invocation), and it
asserts `count("delivery_records") == 1` without asserting the
record completed under the old scope / new scope untouched beyond
that. The claim in the disposition ("constructs post-guard
switch") overstates by one step. Acceptable as evidence for the
coordinator-recheck removal; insufficient for §5.6.2's window.

**M-5 (A3 residue). Probe 1 accepts any error.**
`Err(_) => {}` for the stale guard write: a locking bug, a schema
error, or a genuinely wrong SQL statement all "prove ordering".
The probe's spine half (stale handle rejected, zero writes) is
the load-bearing assertion and is sound; the raw-tx half should
assert the specific refusal (0 rows, or SQLITE_BUSY_SNAPSHOT by
extended code), not discard the error.

### Minor

- **m-1.** `bootstrap` on `DroppedMismatch` does not call
  `reconcile_failed` (stale path does) — readiness is left in
  `Reconciling` forever after a mismatch. Either transition or
  document why leaving `Reconciling` is intended.
- **m-2.** `clear_scope` resets stamp to the *new* generation;
  `publication_allowed` for the cleared handle then checks head
  equality against a generation that no longer matches the
  unscoped head — correct outcome (false) via two mechanisms;
  fine, but the stamp-0 legacy path (`reset_to_initial`) is now
  dead code reachable only in-crate. Note it or remove it.
- **m-3.** `attempt_after_initiation` is public on the frozen
  coordinator: a standalone host can call it *without* any guard
  and silently skip the scope check `attempt` performs. The
  doc-comment warns; the type system doesn't. Consider
  `pub(crate)` + spine-only exposure (spine is in-crate).
- **m-4.** `volatile_to_durable_gen`/dual-counter remnants removed
  ✓, but `readiness_token` on `ScopeHandle` is public and forgeable
  (see M-3); `rehydrate_scope` also silently resets phase to
  `Starting` on every call (idempotence issue in B-2).
- **m-5.** Test hygiene: `Key::Profile` never constructed;
  `probe14` header comment still describes the old gate argument;
  `probe03` rebuilds via raw rows, not a restarted manager replay
  (disposition admits this — keep the admission).

### Informational

- Frozen-module diffs since `1af12ab^`: executor visibility (2
  hunks), query +247 lines (scoped machinery), delivery +68,
  readiness +29. All additive; no frozen lifecycle semantics
  changed; existing suites green unmodified in both configs.
  The "smallest justified change" bar is met for Delivery and
  Readiness; Query's scoped machinery is larger but each piece
  traces to §6.5 atomicity (no check-then-swap window exists
  without it).
- `boundaries ok` includes the new composition code; no boundary
  rule specifically ratchets composition bypasses (disposition
  §G8 from the original audit — still open, now tracked here).

## 2. Original-defect verification

| ID | Claim | Verified? | Evidence |
|---|---|---|---|
| A1 | No listener-dispatch deadlock | **Partial** | Reentrant gate exists; bootstrap doesn't hold it across dispatch. Nested begin_scope mid-barrier + cross-thread spin unproven (B-1) |
| A2 | Bootstrap reaches Ready on post-apply state | **Partial** | Ready reached and probed; availability input is store rows, not query outcomes (M-1) |
| A3 | True MVCC interleaving | **Mostly** | Deferred read tx + switch + guard refusal constructed; error arm too permissive (M-5) |
| B1 | Guard inside claim tx | **Partial** | Hook in-tx ✓; failure misreported as Store (B-3); probe goes through spine ✓ |
| B2 | Linearization point honoured | **Mostly** | Post-guard recheck removed ✓; probe switches inside transport, not in guard→invoke window (M-4) |
| B3 | One actual snapshot | **Partial** | Batch read is one tx ✓ and detector can fail ✓; bootstrap composite read still two reads (M-2) |
| B4 | Structurally enforced spine path | **No** | Ungated public paths + forgeable `ScopeHandle` (M-3); correctly downgraded to host convention in dispositions, but contract/README still claim "only sanctioned way" |
| B5 | Rehydration without advancing | **Partial** | Adoption works and is probed; double-seed reset + begin-after-restart orphaning unhandled (B-2) |

## 3. Additional corrections verification

- **Empty fingerprint:** rejected pre-tx with typed code ✓
  (`probe_empty_fingerprint_rejected`); whitespace-only also
  rejected via `trim()`.
- **Id reuse, different fingerprint:** typed rejection, original
  receipt/domain untouched ✓ (`probe13b…`, counts asserted).
- **Duplicate fidelity from receipt alone:** ✓ strongest evidence
  in suite — purge case with empty delivery table
  (`probe12_13c…`). Receipt `outcome_enqueued` frozen at commit,
  never updated ✓ (schema + single write site, spine.rs:370).
- **Scoped publication:** stamp+swap atomic under one lock ✓
  (`swap_in_scoped`); suppression on swap/dispatch/mirror ✓ by
  construction (no notification produced when suppressed).
  Availability derivation does **not** inherit suppression (M-1).
- **`snapshot_sections`:** one `BEGIN`…`COMMIT` batch ✓
  (adapter lines 288+; detector can fail ✓).
- **Host obligations vs adapter:** §5.3 mechanism declared ✓;
  §6.4 now genuinely honoured by the adapter for its batch read
  (B3's remaining gap is spine-level composition, M-2); receipt
  retention independence ✓; one-domain ✓.

## 4. Probe-to-test traceability (18 original + 3 repair probes)

Adapter for all rows: durable SQLite (`composition_sqlite.rs`),
per-tx connections, WAL/FULL — except where noted.

| # | Test | Genuinely proves | Caveat |
|---|---|---|---|
| 1 | `probe01…` | Stale snapshot cannot authorise guard; stale handle rejected, zero writes | Raw-tx error arm accepts any error (M-5) |
| 2 | `probe02…` | Generation monotonic across reopen | Does not test rehydration (B-2) |
| 3 | `probe03…` | Rows+receipt+record survive reopen | Rebuild via raw reads, not manager replay (admitted) |
| 4 | `probe04…` (1st half) | Injected commit failure → nothing lands | Publication absence asserted by counts, not listener log |
| 5 | `probe04…` (2nd half) | Duplicate reproduces `Enqueued` outcome | ✓ |
| 6 | `probe06_08…` | Mismatch + stale-generation drops pre-apply | Raced in-tx guard conjunct not constructed |
| 7 | `probe07…` | Commit failure → nothing applied | Whole-tx rollback via fail flag |
| 8 | `probe06_08…` | Namespace mismatch drop | ✓ |
| 9 | `probe09…` | Blocked (unknown) vs Degraded (baseline) | ✓ |
| 10 | `probe10_13…` | Retention paused; new scope claims none | In-flight ack clause unproven |
| 11 | `probe11…` | Canonical identity/payload/scope across reopen | ✓ |
| 12 | `probe12_13c…` | Idempotency survives purge | ✓ |
| 13a | `probe13_claim_race…` | Exactly one guarded-claim winner, cross-connection | Through spine ✓; between-guard window unconstructed (B-3) |
| 13b | `probe13c_initiation…` | Post-guard switch does not abort; transport once | Switch inside transport, not in guard→invoke window (M-4) |
| 13b′ | `probe13b…` | Key-reuse rejection, state untouched | ✓ |
| 13c′ | `probe12_13c…` | Explicit purge fidelity case | ✓ strongest probe |
| 14 | `probe14…` | Batch snapshot cannot tear (detector can fail) | Tests store batch, not bootstrap composite (M-2) |
| 15 | `probe15_16…` | Invalidation to Unresolved; stale publish refused | In-flight load race not constructed |
| 16 | `probe15_16…` | Same (shared fn) | Command-publish race not constructed as race |
| A2 | `probe_bootstrap_success…` | Ready reachable; rows applied; phase Ready | Availability input caveat (M-1) |
| B5 | `probe_rehydration…` | Adoption without advancing; old record claimable | Happy path only (B-2) |
| §5.4 | `probe_empty_fingerprint…` | Empty fingerprint rejected pre-tx | ✓ |

Tests passing without exercising their claimed condition:
probe 1's raw-tx arm (M-5), probe 14 wrt bootstrap (M-2),
probe 15/16 wrt raced publication (gate checks only),
probe 13c wrt the guard→invoke window (M-4).

## 5. Remaining host obligations and limitations

1. Composition hosts must route scoped work through spine entries;
   frozen unscoped paths remain available and ungated (B4/M-3) —
   contract §2.1 wording should be downgraded or the paths gated.
2. `ScopeHandle` is forgeable (M-3) — make opaque or accept as
   convention explicitly.
3. Snapshot-capable store required for §6.4; per-section adapters
   must fence writers for the batch (adapter obligation).
4. Restart flow must use `rehydrated_handle()` adoption, never
   `begin_scope` re-entry for the same namespace (B-2) — needs
   API-level enforcement or a loud typed outcome.
5. Mid-barrier listener re-entry into `begin_scope` (B-1) needs a
   defined rule (queue, reject, or serialize) — currently
   silent generation theft.
6. Boundary-script ratchet for composition bypasses still absent.

## 6. Recommendation

**CONTINUE REPAIRING — do not freeze.** The repairs are real and
substantial (A2, A3's interleaving, B2's entry point, B3's batch
read, receipt fidelity, and rehydration adoption all hold up under
inspection), but B-1/B-2/B-3 are live correctness defects in
exactly the concurrency/restart territory this contract exists to
govern, and M-1/M-2/M-3 leave headline guarantees (availability
derivation, baseline coherence of the composite read, sealed
publication) held by convention rather than construction.

Smallest sufficient next iteration: condvar gate with no
dispatch-held locks + nested-begin rule (B-1); typed guard-failure
channel + barrier-synced between-guard probe (B-3); idempotent
rehydration + begin-after-restart typed outcome (B-2);
opaque `ScopeHandle` (M-3); post-apply availability from query
snapshots (M-1/M-2). Then re-audit only those deltas.
