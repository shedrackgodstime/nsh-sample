# Module 8 Implementation Audit #1 — Fetch Orchestration (`fetch_orchestration`)

**Verdict: FAIL — do not freeze.** **Core-milestone claim (§15): NOT
ESTABLISHED.** The skeleton is substantial and several seams are genuinely
right (WP0 same-lock activation recording, the pure C1 finisher predicate,
ledger-first reservation, engage order skeleton, no `evaluate` ordering),
but multiple normative duties are wrong on inspection of the code — duty-10
token attribution, the never-closing bootstrap window and the absent (b)
re-drive, tombstoned/cancelled registrations being re-driven or stuck,
slot/floor arithmetic, and an unfenced owner epoch — and roughly half the
§15 discriminating tests do not exist, while several existing tests pass
for the wrong reason (scripted probe echoes the expected stamp; fake modes
defined but never exercised; a second planner constructed and discarded).

No implementation code was modified by this audit (§8). This document is
the only file created.

## 0. Evidence runs and scope

Scope audited: `crates/app-model/src/fetch_orchestration/{mod,types,plan_store,blob,admission,mem,clocks,planner,executor,async_driver,tests}.rs`
(planner 4,388 lines, tests 2,753), the additive query surfaces in
`crates/app-model/src/query/mod.rs` + `query/tests.rs`, `crates/app-model/tests/fetch_common/{mod,codec}.rs`,
`crates/app-model/tests/fetch_sqlite.rs`, against
`docs/module8-invariant-specification.md` (stable),
`docs/module8-implementation-design.md` (approved audit-3, incl. §18
traceability — treated as claims, verified against code), and the frozen
contracts/code (`client-lifecycle`, `composition`, `client-server-truth`;
M1 query, M5 composition spine, M7 lifecycle).

| Command | Result |
|---|---|
| `CARGO_TARGET_DIR=… RUSTC_WRAPPER= cargo test -p app-model` | PASS — 243 lib tests, all integration suites incl. `fetch_sqlite` (6), all green |
| `… cargo test -p app-model --features tokio-watch --lib` | PASS — 246 lib tests |
| `bash scripts/check-boundaries.sh` | PASS — `boundaries ok` (pre-existing classified `KNOWN VIOLATION [P-04]` in `App.tsx`, unrelated) |
| `git status/diff` | Modified: `lib.rs` (+1), `query/mod.rs`, `query/tests.rs`. Untracked: `fetch_orchestration/`, `tests/fetch_common/`, `tests/fetch_sqlite.rs`. No `ext/`, composition, lifecycle, or other frozen-file changes (§7) |

Passing suites prove the tested paths; §5 shows several tested paths are
discriminating and several are not. Line refs are `planner.rs:N` unless
named otherwise.

---

## 1. Spec fidelity, invariant by invariant

Status key: **PASS** enforced as written · **PARTIAL** mechanism present,
material deviation · **FAIL** missing or contradicted by code. Verbatim
code quotes are shortened; line refs are exact.

### Q1 — sole claimer, shapes, evidence, graph

| Inv. | Verdict | Evidence |
|---|---|---|
| I1.1′ | **FAIL** | Duty 10 attribution is live-attempt-only (`planner.rs:1948-1950`: `a.outcome.is_none()`), so a planner arm that bumped the token and *finished* inside the interval is reclassified foreign next poll — spurious `ForeignTokenBump` + refusal after the planner's own successful fetch. No bootstrap-epoch attribution term exists at all (`1947-1957` checks live attempt / switch-clear timestamp / `declared_local_baseline` only), although I1.1′ names bootstrap epochs in the window attributable. Refusal set is in-memory (`PlannerState.evidence_refused`, `185`), cleared at claim (`3590-3595`) rather than at evidence-superseding finish. Duty 9 sees only live attempts (`1860-1862`). Periodic refire fires once (§2.6). |
| I1.2′(a) | **PARTIAL** | Loop duties exist (expire diff `3875-3880`, uncertain disposition `3806-3848`), but the synchronous executor runs *inside* the drive on the turn thread: an arm cannot outlive its lease within a drive, and `finish_arm` never compares `now` to the lease it issued (`3578-3580` lease computed, then only passed to `claim_attempt`). A late-returning executor is finished in the same drive without any expiry pass intervening, so "fenced by generation bump on expiry" never engages for planner-driven arms; only externally-seeded live attempts expire (the expiry test seeds one by hand, `tests.rs:1853`). |
| I1.2′(b) | **PARTIAL** | Delegated shape wired (§2.9), two-write exemption honoured for sessions, but delegated cancellation counting is keyed wrong (`3321-3323` looks up `TombstoneKey::WorkId`, while every tombstone write uses `RegistrationId`, `2076-2078`). |
| I1.2′′ | **PARTIAL** | Pure predicate is exactly design C1 (1)–(7) (`74-116`). Plumbing deviations in §2.1/§2.2. |
| I1.3′ | **PASS** | `depends_on` planner-side only; admission gate `4037-4049`; definitions dependency-free validated (`admission.rs:340-342`); `evaluate` never called (grep: no `coordinator.evaluate` in `fetch_orchestration/`); re-registration at engage `682-728` (retry-delay growth is the design §2-sanctioned exception to "verbatim"). |
| I1.4′ | **PARTIAL** | `declared_local_baseline` plumbing exists (`PlannerConfig`, `mod.rs:100`) and duty-10 branch (c) implements design §5.2's reading — which is broader than the spec's interval-local expected bumps (identity permanently exempt, `1953-1956`). No in-crate migration of pre-existing fetch sites (host duty, as spec states); the broken duty-10 attribution above defeats the detection half. |

### Q2/Q3 — classes, budgets

| Inv. | Verdict | Evidence |
|---|---|---|
| I2.1 | **PASS** | Four classes (`types.rs:90-95`), declared per registration. |
| I2.2′ | **PARTIAL** | Strict order + FIFO sort (`4117-4123`) and a genuine order test (`tests.rs:1627`). Deviations: candidates snapshot trigger states/works once per pass (`3989-4007`); bootstrap-window gate is stuck on (§2.4). |
| I2.3′ | **FAIL** | `slot_available` (`admission.rs:106-126`): Critical/Foreground check only `total+1 ≤ G` — Foreground can consume Critical's reserved slot and vice versa (no per-class reserved count, no "class-cap headroom above floor"). Background/Bulk additionally need `non_reserved+1+reserved ≤ G`, so when `reserved == G` Bulk can *never* admit even with its declared slot floor — and `validate_budget` (`281-287`) accepts `Slot(n) ≤ G` per floor without checking `reserved + floors ≤ G`, making an unsatisfiable floor declaration legal. The reserved-slot test encodes Bulk starvation as expected (`tests.rs:1741-1745`). |
| I2.4′ | **FAIL** | Max-wait terminalization exists (`4157-4179`, typed via `TurnReport`), but (i) Slot floors for Background/Bulk are never reserved or force-admitted on max-wait (design §6: "Slot-floor classes admit on max-wait expiry by consuming the floor slot" — no such code); (ii) ByteShare floors are accrued/spent (`admission.rs:167-177, 226-230`) but admission never consults `bucket_available` (`admission.rs:200-213` is dead code — grep finds no caller), so byte floors do not bound waits. |
| I2.5′ | **PARTIAL** | Attach/leave derive effective class in the same plan tx (`1177-1218`, waiter write only; derivation is read-time via `effective_class_of`, `374-385`). But slot counters are **not** reclassified in those transactions, and `record_attempt_outcome` releases into the *current* effective class (`471-474`), which may differ from the class charged at claim (`3611`) if a waiter attached/left mid-arm — slot leaks in one class, saturating underflow in another. |
| I3.1′ | **PARTIAL** | `validate_budget` (`admission.rs:258-304`) checks `G ≥ reserved`, per-class caps vs reserved, `Σ(b)+reserved+probe ≤ G`. But `register_bootstrap_inner` never calls it and never checks `reg.charges` against `BudgetDecl.bootstrap_b_charges` (§2.4) — a (b) charge of 999 against `G=10` is accepted (`1552` checks only `charges != 0`). Release points otherwise match (finish recording `3047`, expiry diff, delegated terminal sync `3313-3340`, (b) recording `1642-1643`). |
| I3.2′ | **FAIL** | See I2.3′. |
| I3.3′ | **PARTIAL** | Session charge at blob-then-progress tx (`2775-2842`) correct ordering; rollback keeps `byte_spent` (no decrement anywhere on rollback `498-523`). Deviations: sessionless dedupe key is the in-memory `sessionless_seen` HashSet (`174, 2856-2861`), inserted *before* the counting tx (a failed tx permanently swallows the charge in-process; a restart re-charges); sessionless branch ignores `attempt_gen/session_gen/cumulative_bytes/seq`-monotonicity entirely (`2848-2881`) although I3.3′ requires stale reports ignored; session branch likewise never checks `seq` monotonicity or `cumulative_bytes` (`2753-2847`); re-commit after rollback re-adds to `session.charged_bytes` (`2809`) double-counting the chunk in the session field. Small-fetch allowance fields (`types.rs:347-348`) are never read or written by the planner. |
| I3.4′ | **PARTIAL** | Exhaustive `denial_for_claim_error` mapping (`admission.rs:47-84`) + suspended pre-check (`3367-3375`, design F4) are right. But a claim denial leaves the attempt-ledger reservation *and* claim sample written (`3535-3573` precede the claim) and, for bulk, the step-(1) sentinel+generation bump already committed (`3496-3513`) — slot was never taken and episode never counted (correct), but "releases any planner slot/token reservation" is only vacuously true; the reservation persists for reuse (design §13 sanctions reuse — acceptable, but the sentinel-stranded session also loses a session generation per denied retry). Integration test covers only the suspended limb (`tests.rs:1749-1800`). |

### Q4 — bulk sessions

| Inv. | Verdict | Evidence |
|---|---|---|
| I4.1′ | **PARTIAL** | Session state in plan store (`types.rs:254-281`); `Queued→Active→Complete` wired. `Failed` and `Verifying` are **never assigned** anywhere in `planner.rs`/`executor.rs` (grep: read-only) — a transfer failure finishes the attempt but leaves the session `Active`; there is no Verifying transition before Complete. |
| I4.2′ | **FAIL** | Create validates manifest binding scope-string + target only (`1279-1283`); `ManifestBinding.revision` is bound to nothing, chunk `len`/digest/total-size are never cross-checked (Complete = "all manifest digests present in committed list", `2812-2826`, trusting executor-reported digests — host-honesty covers digest *verification*, but planner-side manifest self-consistency and per-chunk length are unchecked). `validate_first_use_inner` (`1307-1326`) does **not** revalidate entitlement (spec: revalidated at first use). No-mapping prospectivity is not implemented: sessions snapshot `manifest.binding`, not the entitlement binding (`1288`), and arm-boundary checks read the *current* registration binding (`3400`), so a later mapping amendment retroactively fences sessions created under the vacuous regime. `Unknown` probe within staleness is treated as granted (`1783-1787`), contradicting design §12's conservative-degrade rule. |
| I4.3′ | **PARTIAL** | Two-write order for bulk is right in the synchronous drive: step (1) sentinel+generation bump (`3496-3513`) → reservation tx (`3535-3573`) → claim (`3581`) → slot tx → step (2) record generation (`3630-3642`) → hand-off (`3656`). Sentinel-stranded retry re-runs step (1) (idempotent) ✓. Claimed-but-unrecorded adoption ✓ in-process (§3). Deviations: (i) expiry-window disposition is defeated for synchronous arms (I1.2′ above) — chunks committed in-window fulfil the manifest and the same drive's finisher sees `Complete`; (ii) finish-fence-rejection limb (`3064-3077`) records consumption but does **not** roll back session progress (only the Interrupted diff does, `603`), so a fence-rejected arm's chunks can complete the session; (iii) step (1) is skipped on the adoption path entirely (correct per spec's adoption branch (i) — sentinel already in place — but the code also adopts any live own-instance attempt including one already handed off: no handed-off marker is consulted, `3437-3441`); (iv) purge order bytes-then-record ✓ (`2109-2138`), orphan scan ✓ (`2039-2068`). |
| I4.4′ | **PARTIAL** | Veto snapshot taken at entry (`1382`), but blob deletions happen in a separate blob tx *before* the generation check in the plan tx (`1386-1411`) — the delete-time veto is not checked inside the deleting transaction, and generation fencing guards only the record update after bytes are gone. Eviction does not pause/finish a live arm: an in-flight executor keeps the recorded generation and can re-commit progress after eviction cleared it. |
| I4.5 | **PARTIAL** | Cancel pauses sessions (`2304-2320`), abandonment sets `Abandoned` (`2321-2333`); Paused sessions are admission candidates (`4091-4098`). No test exercises resume. |
| I5.1′ | **FAIL** | `OnEntitlementGain/Loss` are declarable and validation refuses them without a probe (`admission.rs:368-377`), and a host may fire them manually via `notify_trigger` — but duty 7 (`duty_entitlement_revalidation`, `1796-1815`) only revokes sessions; it never translates probe transitions into trigger instances (design §12: "Loss events fire `OnEntitlementLoss`, gain fires `OnEntitlementGain`"). No per-subset previous-outcome tracking exists. Probe cost is validated once against G (`admission.rs:293-299`) but never counted/charged per turn; duty 7 probes every session every turn unbounded. U9/election (a) honestly absent (F10) ✓. |
| I5.2′ | **PARTIAL** | All M7 `now_ms` args are virtual (`3862` turn now → promote/expire/finish/claim lease). `gates_pass` freshness bound reuses `token_poll_interval_ms` as the signal-staleness bound (`2590-2592`, deviation self-noted). `advance_virtual` mishandles backward monotonic steps (`274`: delta clamped ≥0 but `last_mono` still lowered, so a later forward step double-counts). |
| I5.2′′ | **PARTIAL** | `compute_reanchor` (`clocks.rs:74-142`) *reads* correctly: per-class most-recent stamp, `m_c + clamp(wall−wall_c, 0, R_c)`, negative elapsed → class restart, floor-invalid classes restart, `now0 = max(floor, min candidate)`, no candidate → floor. But there is **not one test** of it (grep: `compute_reanchor`/`mint_epoch_id` used only in `planner.rs`/`clocks.rs`). Atomicity claim is weakened: `advance_virtual` persists `last_virtual_ms` in its own tx on every call and is invoked at engage step 3 (`751`) *before* the re-anchoring tx (`832-878`), splitting the "one plan-store transaction" of I5.2′′; errors are swallowed (`let _ =`, `298-301`). Restart-(ii) refill restart state is invented: shared buckets emptied, reserved sub-buckets restored *full* (`859-872`) — "declared restart state" has no field in `BucketParams`. Epoch mint (`clocks.rs:152-159`) parses the counter from the previous id's suffix — monotonic within a store lifetime if every id is minted by this fn, but `reanchor_clocks` reads `existing_epoch` in an earlier tx (`795-804`) than the minting tx, so concurrent engages can mint the same counter. |
| I5.3′ | **PARTIAL** | TTL expiry/latch in `evaluate_triggers` (`2615-2728`) largely matches design §5.2 duty 12 (TTL expiry sets `consumed`, preserves `latch` ✓; restart-(ii) preserves latch ✓ `843-853`). `spec.latch_once` is **never read** anywhere (grep) — latch-once vs re-fire-on-new-stamp semantics are indistinguishable in code. Handle-less latch derives from `sample_at_finish(DeclaredStamp(0))` (`2480-2491`) — correctness rests entirely on the host probe (see §2.2). |
| I5.4′ | **PARTIAL** | Duty list/order in `turn_inner` (`3853-3928`) matches design §5.2 (promote→expire→finish-observe→3b→uncertain→tombstone→deadline→entitlement→orphan→9→10→11→triggers→admission), and `SchedulingStatus::Expired` is never consulted ✓. Deviations are the individual duties (§2). `expire_interval_ms ≤ min_arm_lease_ms` validated at `new` (`admission.rs:239-244`) but no duty enforces the declared *maximum interval* — expire/promote run every turn (more frequent, benign) while `finish_observation_interval_ms` is validated nowhere and used nowhere. |

### Q6 — coalescing

| Inv. | Verdict | Evidence |
|---|---|---|
| I6.1′ | **PARTIAL** | Identity `(scope, data_key, freshness)` (`types.rs:18-22`); length-prefixed deterministic ids (`645-680`). But deterministic `work_id` excludes freshness (`655-662`, design-sanctioned) and `register_inner` honours a caller-supplied nonce (`1112-1119`) instead of always minting from the persisted counter — two freshness variants registered with the same explicit nonce collide on `work_id` (ledger upsert by `work_id` overwrites the episode mapping, `mem.rs:189-195`; `register_work` then dedupes/errors *after* plan state was written, `1155-1169`). Re-registering a completed identity with its old nonce resurrects it onto the terminal work (no created=false handling in `register_inner`, unlike engage `713-727`). |
| I6.2′ | **PARTIAL** | Durability normalization at attach is correct (`1190-1193`: Critical/Foreground durable, else ephemeral — and the test asserts Background normalization despite the caller passing `true`, `tests.rs:2090-2102`). Waiter recovery disposition (step 6c, `994-1056`) only considers works with *live attempts* at boot — but post-`recover()` under a fresh coordinator there are none (frozen recover interrupts foreign live attempts), so 6c is a near-no-op exactly in the restart case it exists for; executions in Waiting/Eligible with empty durable waiter sets fall through to normal admission and are silently resumed, contradicting I6.2′. Waiters cannot attach to (b) registrations at all (`attach_waiter_inner` resolves only ordinary registrations, `1182-1188`; I7.1′(b)(iii) unimplemented). |
| I6.3′ | **FAIL** | No supersede entry point exists (grep: `Supersede` appears only as a `WorkState`/`CancelReason` variant, never as a sequence). A freshness-different registration simply runs concurrently with the stale in-flight execution; the cancel→await-finish→register sequence is not implemented anywhere. |

### Q7 — critical path / bootstrap

| Inv. | Verdict | Evidence |
|---|---|---|
| I7.1′(a) | **PARTIAL** | Registration-after-bootstrap-start refusal exists (`admission.rs:378-385`) but its covered-key set comes from `EndpointDeclaration.bootstrap_sections`, and **no Planner API can write an endpoint declaration** (no `put_endpoint_declaration` call in `planner.rs`; host must transact on the store directly). With no declaration, sections = ∅ and the refusal, the claim-window rule, residue disposition, and `SpineFilter` refusal (`BootstrapSpineFilterUnavailable` is a dead variant) are all inert. Wire-omission (a)(i) is host-closure discipline (F7, correctly unenforceable in-crate) ✓. |
| I7.1′(b) | **FAIL** | Recording tx is single-transaction and idempotent (`1612-1665`) ✓, outcome mapping Ready-only ✓, tombstone-at-recording ✓ (`1627-1632`). But: (i) **failure re-drive does not exist** — `redrive_b_on_failure` is never read, no ordinary registration/work is created on recorded failure, and `BootstrapRegistration` carries no `WorkDefinition` with which to re-drive; §15's `bootstrap_b_failure_consumes_and_redrives_same_episode` test does not exist (the landed test asserts only `b_count`, `tests.rs:2394-2423`). (ii) **Cancelled (b) recordings consume episode budget**: `completed = !cancelled && Ready` (`1632`), then `if !completed { b_count += 1 }` (`1644-1656`) — a tombstoned recording is `RecordedFailed` and counts, violating I8.3′/I9.3′(d) and design §11 ("records Cancelled"). (iii) Ready completes on *any* `Some(FinishSample)` (`1608-1610` only checks presence; the sample's ready/refreshing/stamp/token are never examined — the (b) test passes `activation: None`, `tests.rs:2349-2359`). (iv) Charges unvalidated (I3.1′). (v) Waiters unsupported (I6.2′). |
| I7.1′′ | **PARTIAL** | `WaitForReturn` gate exists (`4022-4034`) but the window flag is **never cleared** in production code (§2.4). `ResampleAfterReturn` admits during the window with only the C1 finish-time re-check — a bootstrap epoch activation (token bumped past claim sample) satisfies conjuncts (5)–(7) if the executor returns `Loaded` without activating its own load, i.e. silent epoch satisfaction the invariant forbids. No test for either rule. |
| I7.2′ | **PARTIAL** | Predicate exists (`1737-1767`), empty-set vacuous ✓. But it ignores (b) Critical registrations entirely (iterates ordinary registrations only), handle-less expectation is hard-coded `DeclaredStamp(0)` (`1755-1757`), handle-presented expectation falls back to the M7 validity generation (§3), and `now` is the possibly-stale in-memory `virtual_now` (`1738`, never advanced by this call). |
| I7.3′ | **PARTIAL** | `begin_bootstrap_window_inner` stamps absolute deadlines at host-called bootstrap entry (`1575-1600`) — presentation-only expiry in duty 6 (`3958-3979`) never claims/finishes/cancels bootstrap epochs ✓. Deviations: calling begin twice re-adds `now` to already-absolute deadlines (double-shift, `1583-1595`); ordinary regs use `critical_deadline_ms` while (b) regs use the duplicate `deadline_ms` field (`types.rs:461-465`), and begin rewrites the former in place destroying the declared duration; if the host never calls begin, deadlines never start (design's default-deny election, stated). |
| I7.4′ | **PASS** | Planner never calls any M3 `reconcile_*`/baseline reporting (grep clean); M8 records are plan-store only. |

### Q8 — cancellation

| Inv. | Verdict | Evidence |
|---|---|---|
| I8.1′ | **PARTIAL** | Sources wired: waiter/scope close via `cancel`/`close_scope` (`2271-2376`), revocation purge, storage pause/evict. Supersede source absent (I6.3′). `close_scope`/`rotate_scope` have no tests. |
| I8.2′ | **PARTIAL** | Order (1) tombstone-before-request ✓ (`2079-2096`: tx commit precedes `request_arm_cancellation`); step (0b) discharge after `recover()` ✓ (`749-752`); live-claimed fallback with claim-instance attribution ✓ (`2209-2249`); delegated-InProgress skip ✓ (`2253-2257`). Deviations: tombstones are **never removed** (no `remove_tombstone` in the port), so every turn re-reconciles every historical tombstone, and a tombstoned work that completed in-window appends a fresh duplicate violation *every turn* via `record_violation` (not the deduped `record_violation_once`, `2197-2201` vs `1817-1841`). **Admission never checks tombstones** (§2.5) — a tombstoned execution with a live attempt is adopted and handed to the executor again next turn. |
| I8.3′ | **PARTIAL** | `Abandoned` consumes nothing and releases the slot at finish recording (`3005, 3046-3047`) ✓. The M1 exit (`fail_refresh_no_retry`) is host-executor duty: the planner only supplies `ArmContext.cancellation_message`, computed **at hand-off** from the tombstone reason (`3712-3715`) — for a tombstone written mid-arm the message is the stale `"cancelled"` and `request_cancel` carries only the `ArmRef`. No planner code path calls any `fail_refresh*` (grep clean). |

### Q9 — episodes

| Inv. | Verdict | Evidence |
|---|---|---|
| I9.1′ | **PARTIAL** | Ledger-first reservation before claim/register ✓ (`1141-1153`, `3535-3573`, reuse of denied reservations `3521-3549`); partitioned counters durable (`episode_plan_count`/`episode_b_count`); reconciliation `max(plan, history)` over ledger works with Failed/Interrupted only (`920-942`), b-partition preserved separately and summed in `episode_exhausted` (`431`) — the partitioned formula is effectively honoured despite the misleading comment at `938-941`. Deviations: reconciliation marks *every* outcome-bearing attempt ledger entry `consumed`, including `Succeeded`/`Abandoned` whose slot release then depends solely on the recompute (`943-956`); exhaustion terminalization when a live attempt remains sets `episode_terminal` but skips `cancel_work`, and can never re-run because the fencing-limb recording already consumed the ledger entry (`3064-3077` → `487-489` gates `maybe_terminalize…` on a fresh recording). |
| I9.2′ | **PARTIAL** | `episode_state` query with correct None semantics (`2409-2428`) ✓. The `can_retry` coupling itself is host-side with no plumbing: `LoadExecutor` receives no episode state or token, and no test drives a real query through `fail_refresh`/`fail_refresh_no_retry` selection (the `CancelRefresh` fake mode exists but is never used, `tests.rs:1198-1202`). |
| I9.3′ | **PARTIAL** | Limbs (b) executor failure (`3023, 3046`), (c) fence/expiry (`3076` / diff), (d) abandon-no-count are implemented and the fence-then-expire exactly-once behaviour matches design §13's actor table. Miscounts: (b)-cancelled counts as failure (§2.4); delegated tombstoned failure counts because the tombstone lookup uses the wrong key variant (`3321-3323`). |

### Q10 — durability / recovery / bridge

| Inv. | Verdict | Evidence |
|---|---|---|
| I10.1′ | **PARTIAL** | The `PlanTx` port carries nearly the full durable list (`plan_store.rs:96-157`). Gaps: endpoint declaration has no planner write path (above); `NoMappingDecl` records are never written by the planner (the binding lives only inside `RegistrationRecord`); boot re-registration happens (§3) but delegated registrations are **skipped** at engage (`683-685`) and at `register` (`1155`) — `ensure_work` lazily re-creates them at drive time, so "re-registers definitions verbatim before any evaluate/claim" holds only for ordinary works. In-memory-only state that spec durability implies: `evidence_refused`, `bootstrap_released`, `sessionless_seen`, `bootstrap_window_open`, cadence stamps (§4). |
| I10.2′ | **PARTIAL** | Boot skeleton order is right: recover (`734`) → (0b) (`752`) → (0a) re-anchor (`755`) → expiry pass (`758-763`) → reconciliation (`766`) → claims only in `turn`. Step (3) complete-session re-drive exists via session-candidate admission (`4084-4104`) → adoption/new claim, untested. Step (6) slot recompute is wrong for (b) charges and delegated slots (§2.4). `advance_virtual()` at step 3 (751) pre-dates re-anchoring (I5.2′′ atomicity, above). |
| I10.3′ | **PARTIAL** | Switch advances outgoing **before** the begin closure (`1492-1496`) ✓; clear advances all live scopes before the clear closure (`1503-1507`) ✓; adoption never advances (no code path) ✓; cross-kind registration refusal ✓ (`admission.rs:402-432`) + switch-time collision guard ✓ (`1484-1491`). Refusal completeness fails: switch advances *any* outgoing string without deriving/checking it against live registrations (frozen advance succeeds on any string — exactly what I10.3′'s derivation-refusal surface exists to prevent); clear advances scopes one-by-one so a mid-list failure leaves earlier scopes advanced with clear unrun; `present_activation_inner` **always returns `accepted: true`** (`1535-1543`), advances predecessors (including episode-terminal ones, `1519-1530`) with no check that the presented identity is registered, and returns a latch stamp that nothing persists. Handle-currency checks occur at finish only; registration/claim/chunk-commit perform no currency check (M7 validity generation is the de-facto proxy at claim). |

---

## 2. Seam defects (the load-bearing ones)

### 2.1 C1 finisher — predicate PASS, plumbing PARTIAL

The predicate itself (`planner.rs:74-116`) is a faithful transcription of
design §7.5 conjuncts (1)–(7) plus the bulk alternative, and its four unit
tests are discriminating (`tests.rs:1455-1540`). The seams around it are
not:

- **Expected-stamp domain conflation.** For handle-presented registrations
  `expected_stamp` falls back to `tx.validity_generation(namespace)`
  (`2960-2963`) — the frozen M7 *validity* generation — whenever the
  engaged handle is absent or for another namespace. The snapshot's
  `scope_generation` is the composition (M5) stamp. These are different
  counters that coincide only by accident. Same fallback in
  `current_latch` (`2450-2470`) and `shell_interactive_inner`
  (`1751-1753`). When `engage(None)` is used (every test harness does),
  conjunct (3) compares against the wrong domain; the tests pass only
  because of §2.2.
- **Missing claim sample fails closed** ✓ (MAX sentinel, `3125-3137`) — one
  of the few fully correct edge behaviours.
- **Host-finisher fallback.** `FinisherKind::HostExecutor` with no
  configured host finisher silently degrades to `TokenBoundFinisher` in
  `evaluate_evidence` (`3140-3143`); `drive_arm` refuses earlier
  (`3430-3432`), so this is reachable only via paths that skip that check —
  defence in depth inverted (fail-open to the wrong finisher).
- **Bulk alternative bypasses conjuncts (2)–(3) by construction**: the
  synthesized `FinishSample` is built *from* the expectation (`3149-3163`),
  so stamp/status checks are vacuous; evidence reduces to
  `session.state == Complete`, which the commit tx sets on digest
  presence (§1, I4.2′/I4.3′).

### 2.2 No shipped `QueryProbe` adapter; tests echo the expectation

`QueryProbe` is a trait (`types.rs:833-839`) with **no production
implementation in `crates/`** (grep: only the test `ScriptedProbe`). The
single test probe fabricates the very field under test:
`sample_at_finish` returns `scope_generation = *g` for
`HandleGeneration(g)` (`tests.rs:1071-1074`) — it echoes the expectation
back, making conjunct (3) vacuous in every end-to-end planner test.
`ordinary_load_end_to_end…` therefore proves claim→scripted-activation→
finish, not claim→real `ObservableQuery` load→`finisher_sample`→finish.
The real chain is tested only in halves (query surface tests, §5; pure
predicate tests). A host-written probe making the same echo mistake is
undetectable by anything in this crate.

### 2.3 C2 activation recording — PASS with one preservation note

`swap_locked`/`swap_scoped_locked` (`query/mod.rs:408-490`) perform
check+swap+record under one lock acquisition; pending is taken/dropped on
token and expected-generation mismatch recording nothing; equal-state
suppression records with unchanged `seq`; `mirror_watch`/dispatch stay
outside the lock; `swap_and_notify` paths pass `None`; all resets funnel
through `reset_to_initial_deferred` which clears (`582`). This matches
design §8/C2 and the preservation list, and its tests are discriminating
(`query/tests.rs:975-1246`). The retained `swap_in_scoped` wrapper now
delegates to the locked helper with token `None` and is `#[allow(dead_code)]`
— semantics preserved. Note the frozen two-lock window in
`activate_pending_scoped` (expected-check, then swap re-check) is now
atomic — an intentional, design-mandated tightening, not a regression.

### 2.4 Bootstrap (b) — recording tx PASS, lifecycle FAIL

Already tabled under I7.1′. Two further defects: **the bootstrap window
never closes** — `bootstrap_window_open` is set true at `1598` and cleared
only by the `#[cfg(test)]`-flavoured public seam `set_bootstrap_window_open`
(`4384-4386`, self-described "Test/host seam"); there is no production
close path. Consequences: `WaitForReturn` covered keys are deferred
forever within an engagement, and `cancel_bootstrap_registration` returns
`BootstrapInFlight` forever after `begin` until a recording exists
(`1686-1688`). **Duty 3b is not first-turn-only in effect**:
`reconcile_bootstrap_charges` runs every turn (`3885`), guarded only by the
in-memory `bootstrap_released` set (`180, 1719`); it does not check
`bootstrap_window_open`, so a `turn()` issued while `bootstrap()` is still
in flight releases the hung (b) charge (violating "hung bootstrap holds
the charge"), and after a restart the empty set re-releases (saturating
subtraction can then eat a *live ordinary attempt's* slot, since engage
step-6 recompute has already overwritten `slots_in_use` with live-attempt
counts, `898-912`, wiping (b) charges and delegated slots alike).

### 2.5 Admission drives tombstoned registrations; cancelled identities wedge

`admission_pass` candidate selection (`4016-4116`) never consults
tombstones. A registration cancelled while its attempt is live is adopted
and re-handed to the executor next turn (only the hand-off
`cancellation_message` differs, `3712-3715`). A registration cancelled
with no live attempt is `cancel_work`ed but its `RegistrationRecord` is
never marked `episode_terminal` (`cancel_inner` paths set it nowhere;
terminal marking exists only at `558, 720, 3052, 4171` for
exhaustion/boot-completed/completed/max-wait). The identity is then
wedged: admission keeps selecting it (trigger unconsumed), each drive
claims against the terminal work and is denied, and re-registration with a
minted nonce is refused because `validate_registration`'s
duplicate check runs *before* nonce minting and sees the caller/agent
nonce `0`/explicit value against the non-terminal old episode
(`admission.rs:386-393` vs `planner.rs:1112-1119`). Manual retry after
cancellation — a spec-required flow (I9.1′/I9.2′) — has no working path.

### 2.6 Dead policy fields

`TriggerSpec.latch_once`, `EpisodePolicy.periodic_refire_episode`, and
`EpisodePolicy.redrive_b_on_failure` are defined (`types.rs:155, 235, 234`)
and **never read** by `planner.rs`/`admission.rs` (grep). Consequences:
periodic refire fires exactly once (first turn: `fired_at=None ⇒ due`,
`2680-2683`; after completion `consume_triggers` sets `consumed=true` and
the periodic branch requires `!consumed`, `2688` — so neither
`NewEpisodePerRefire` nor `SameEpisodeUntilExhausted` can ever re-fire);
latch-once registrations re-fire on every new stamp; (b) failures never
re-drive (I7.1′). Registration-time validation also never requires these
policies to be stated, so the spec's "episode policy per re-fire stated at
registration" is unenforceable as built.

### 2.7 Duties 9–11

- **Duty 9** (`1845-1895`): live attempts only (finished foreign claims are
  invisible forever); configured set conflates load+transfer executor ids
  (design §5.2 splits per shape); delegated attribution compares
  `delegated_worker_id` against that same set with `identity: None`
  (`1883-1894`), so a registration bound to a distinct delegated worker id
  false-positives. The tombstone-window attribution in
  `reconcile_tombstones` (`2237-2240`, claim-instance comparison) is
  stronger code than duty 9 itself.
- **Duty 10**: I1.1′ table row. Additionally `declared_local_baseline`
  permanence deviates from the spec's interval-local rule, and no
  bootstrap-epoch attribution exists. Net effect in the common path:
  **every successful planner fetch generates a spurious
  `ForeignTokenBump` violation at the first poll ≥ interval after it
  finishes**, plus an evidence refusal that is then cleared by the next
  claim — i.e. the audit trail cries wolf on the happy path, which trains
  operators to ignore the real violations.
- **Duty 11** (`1986-2034`): *every* periodic anchor in the handed store
  is recorded `UnplannedAnchor` (the planner owns no anchor registry, so
  legitimate non-fetch periodic work in the same store is flagged), and
  occurrence cancellation targets any non-ledger work whose id contains
  `@` — frozen M7 occurrence ids are `{series}@{due}` (`lifecycle/mod.rs:2637`)
  for *all* series, not just fetch ones. `cancel_work` errors (live-claimed
  occurrence) are discarded (`2025`), with none of the I8.2′ fallback the
  spec promises for that case. Cadence gating itself is correct.

---

## 3. Frozen-code fidelity (M7/M1/M5 surfaces)

**What is right (verified against frozen `lifecycle/mod.rs` and
`composition`):**

- No `evaluate` call anywhere; ordering is planner-side (I1.3′). No
  `SchedulingStatus` consultation. `finish_attempt_at` (virtual now) only;
  the `now_ms=0` convenience `finish_attempt` is never used (grep).
- `expire_claims` never precedes `recover()`: engage runs recover
  (`734`) → (0b) → (0a) → expiry (`760`); `turn()` refuses `NotEngaged`
  before engage completes (`3857-3859`). Before/after `attempts()` diffs
  are computed from snapshots taken *outside* the expiring call, as F5
  requires (`733/746, 758/762, 3875/3879, 3840/3842`), and exactly-once is
  ledger-backed.
- `claim_attempt` is only called from `drive_arm` after the runtime
  pre-check (`3367-3375, 3581-3586`); denial mapping distinguishes
  suspension from other `InvalidTransition` by re-checking
  `runtime_state()` (F4) ✓. Claim is never relied on for ordering
  (planner gates first, cf. F11) ✓.
- `cancel_work` refusals (live claim / anchor / delegated-InProgress) are
  handled with the spec's fallback shape in `reconcile_tombstones`
  (`2251-2262`), and anchors are never cancelled by duty 11 ✓.
- `advance_validity_generation` is called before `begin_scope`/`clear_scope`
  closures and never on adoption (§1, I10.3′) ✓. `open_scope` is invoked
  at engage for `Closing` scopes with `Closed` refused typed
  (`669-676`), matching the frozen scope-lifecycle semantics
  (`claim_attempt` checks `ScopeLifecycle::Active` on
  execution/owner/validity scopes, `lifecycle/mod.rs:1179-1189`).
- `recover()` semantics are used correctly: own-instance live attempts
  are skipped by frozen recover (`lifecycle/mod.rs:2816-2823`) and the
  planner's adoption check requires the same `claim_instance`
  (`3440`); foreign attempts flipped to `Interrupted` are diff-recorded.
- Bootstrap spine untouched: `git diff` shows no composition changes;
  planner never calls `bootstrap()`/`reconcile_*`/`baseline_loaded`
  reporting (I7.4′) ✓.
- No lock is held across executor calls: `PlannerState` mutex guards are
  short-scoped everywhere (grep-verified pattern), plan txs close before
  `run_load`/`run_arm` hand-off (`3729-3743`), and the commit callback
  during hand-off re-enters cleanly. No nested same-store transact was
  found in planner code; the one cross-store nesting is the frozen
  delegated claim path (coordinator tx → adapter → plan tx,
  `executor.rs:65-77`), consistently ordered lifecycle→plan with no
  inverse path found.

**Misuse / incorrect claims about frozen surfaces:**

1. **Validity-generation domain conflation** (§2.1): `validity_generation`
   (M7) is substituted for the M5 durable generation in three places.
   Frozen semantics (`lifecycle/mod.rs:924-932`) make this a free-running
   per-string counter; it is not stamp currency.
2. **Worked state not gated**: admission never checks the M7 work state
   before claiming (Registered/Waiting/Eligible/InProgress accepted by
   frozen claim, `lifecycle/mod.rs:1148-1154`); planner relies on
   duty-1 promotion + claim denial. Works in `Waiting(ExternalOutcome)`
   or terminal states produce denial loops rather than candidate
   exclusion (see §2.5 wedging).
3. **`works()`/`attempts()` are separate transacts** at several sites
   (e.g. `live_registered_scopes`, `1431-1432`), so derivation sets are
   not one atomic snapshot; benign under single-writer, unsound under
   the concurrent-turn access the API permits (§4).
4. **Adoption without executor attribution**: the adoption branch checks
   only `claim_instance` (`3437-3441`), then finishes with the
   *configured* executor id (`3751-3760`) — an adopted attempt claimed by
   a different executor under the same coordinator instance is finished
   as `StaleExecutor` and counted as a fence-rejection failure
   (limb (c)) although the planner mis-attributed it.
5. `restamp_validity`/`begin_close` are called with results mostly
   discarded (`2383-2404`, `2356-2374`): a failed restamp is silently
   skipped (count only increments on success, no violation), and
   `close_scope` with `Drain` records policy but the frozen drain
   deadline/fallback arguments have no home (self-noted deviation,
   `2345-2347`).

**Area verdict: CONDITIONAL PASS** — frozen contracts are untouched and
the headline usages (no evaluate-ordering, no pre-recover expire,
claim/finish/promote discipline, advance-before-begin) are correct;
conditions are corrections 1–4 above.

---

## 4. Concurrency/crash windows

1. **Owner epoch is minted, never enforced (FAIL).** `claim_owner_epoch`
   increments the durable counter at engage (`639-643`) and the value is
   parked in `PlannerState.owner_epoch` (`646`) — grep finds no other
   read. `PlanTx` puts are explicitly unchecked upserts
   (`plan_store.rs:7-12`). Two live `Planner` instances over one plan
   store both engage (epochs 1 and 2) and both write; the zombie is
   never fenced. I10.3′ requires the epoch fence *or* prohibition
   enforcement; neither exists. The §15 test
   `second_planner_engagement_fenced_by_owner_epoch` does not exist
   (only counter monotonicity is tested, `fetch_sqlite.rs:138-151`).
2. **No turn-level single-writer serialization.** `turn()`,
   `record_bootstrap_outcome()`, `cancel()`, `commit_chunk()` (host-called
   form) may run concurrently (async driver thread + host thread is the
   shipped topology, `async_driver.rs:46-62`). Slot admission is
   check (`3539`, in reservation tx) → claim → increment (`3609-3615`) in
   three separate transactions: two concurrent turns can both pass
   `slot_available` and both claim past G. The (b) recording is safe only
   in the design's stated no-concurrent-writer window, but duty 3b and
   admission in a concurrent turn are not window-guarded (§2.4).
3. **In-memory-only safety state.** `evidence_refused` (185),
   `bootstrap_released` (180), `sessionless_seen` (174),
   `bootstrap_window_open` (172), cadence stamps — all lost on restart.
   Consequences: foreign-bump refusal evaporates across restart although
   the durable violation remains; (b) charge re-release (§2.4);
   sessionless duplicate re-charge after restart (I3.3′).
4. **Crash windows that do hold:** reservation-before-claim (ledger entry
   survives, attempt id reused `3521-3549`); claim-before-step-(2)
   adoption in-process and `recover()`-interruption after restart ✓;
   finish-before-plan-recording reconciled by `max(plan, history)` ✓;
   blob-before-progress commit ordering ✓. Crash between slot-increment
   tx and step (2) leaves slot undercount until next engage recompute
   (which itself is lossy, §2.4). Crash between `register_work` dedupe
   and terminal marking on the *register* path resurrects (§1, I6.1′).
5. **Same-store assumption unenforceable** (design F3, accepted):
   `Planner::new` cannot verify the handed `LifecycleStore` is the one
   the coordinator wraps; a mismatched pair silently splits
   works/attempts reads from claim writes. Stated in `mod.rs:119-121` —
   recorded here as an accepted-limit, not a defect, but combined with
   (1) the "single writer" story rests entirely on host discipline.
6. **SQLite test adapter is not transactional across threads/connections**
   (`tests/fetch_common/mod.rs:343-359`): transact clones state, drops the
   lock during the closure, then write-backs the whole snapshot —
   concurrent transacts lose updates; two store objects on one file each
   keep their open-time snapshot forever. No two-connection race test
   exists despite §15 promising one. (Test-only adapter; production has
   no SQLite `PlanStore` at all — §7.)
7. **VM-restore instance collision** (F6): correctly *not* claimed away;
   planner epoch ids share the exposure via counter rollback. Accepted
   deployment risk as designed ✓ (no silent pass found in code comments).

**Area verdict: FAIL** — items 1–3 are demonstrable from source; each
breaks a stated invariant (I10.3′ owner fencing, I3.1′ slot arithmetic
under concurrency, I1.1′ refusal durability, I7.1′(b) exactly-once release).

---

## 5. Tests — §15 fidelity

The design §15 matrix names ~55 discriminating tests and a shared
conformance suite (`run_fetch_conformance_suite` in
`tests/fetch_common/mod.rs`, driven by a `fetch_conformance.rs` mem
binary and `fetch_sqlite.rs`). **Neither the shared suite nor
`fetch_conformance.rs` exists.** What landed: 57 in-crate unit tests
(mem stores only, scripted probe) + 6 `fetch_sqlite.rs` adapter tests +
10 query WP0 tests. Inventory against §15 (present ⇒ discriminating /
present-but-weak / absent):

**Genuinely discriminating:** pure finisher conjunct tests
(`tests.rs:1455-1540`); query WP0 tests — equal-state recording,
scope-suppressed recording-nothing, refresh-path token, reset clearing,
token-mismatch pending drop, declared-atomic sample
(`query/tests.rs:975-1246`); validation refusals (periodic, ephemeral,
dependencies, uncertain-outcome, evidence, shape, stamp-source,
cross-kind, graph cycle, bootstrap-started, duplicate —
`tests.rs:157-400`); budget validation arithmetic (`402-444`); strict
class/FIFO order via execution log (`1627-1692`); TTL no-late-fire with
executor-log assertion (`1892-1931`); latch same/new stamp (`1934-1975`);
slot held during arm (`1568-1590`); arm expiry consumption exactly-once
(`1841-1889`, seeded claim); fence-rejection consumption
(`2550-2577` — asserts count + non-completion, but not "no M7 outcome
recorded", which is half the limb); SQLite rollback/malformed-row
fail-loud (`fetch_sqlite.rs:121-179`); mem store rollback/upsert/owner
counter (`tests.rs:632-831`).

**Passing for the wrong reason / weak:**
- All end-to-end evidence tests use `ScriptedProbe`, whose
  `sample_at_finish` echoes the expected handle stamp (§2.2) — conjunct
  (3) is never discriminated end-to-end; `finisher_handle_less_atomic_stamp`
  discriminates only the pure predicate.
- `boot_reregisters_definitions_verbatim` (`1978-2013`) constructs a
  second coordinator/planner, **discards it** (`let _ = planner2`),
  and re-engages the *same* planner — it proves neither cross-instance
  verbatim re-registration nor version-mismatch policy.
- `strict_class_order…` drives arms to failure (no evidence) — order is
  genuinely asserted, but FIFO tie-breaks only via same-`fired_at`
  seq because all triggers fire at virtual 0; trigger-fire-time FIFO
  across different fire times is asserted only implicitly.
- `reserved_slot_admits_immediately_no_yield` asserts Bulk is *never*
  admitted with `reserved == G` (contradicts the floor intent, §1 I2.3′).
- `denial_taxonomy…` integration limb exercises only suspension; the
  mapping table half is unit-tested against the function itself.
- `bootstrap_b_ready_…` completes with a sample that has no activation
  record and token 6 — proves only that *some* sample is accepted (§1).
- `foreign_token_bump_violation_and_evidence_refused` asserts only the
  violation record; the evidence refusal itself is never asserted (and
  cannot be: a following claim clears it, §2.7). Its companion
  `foreign_claim_detected_and_evidence_refused` likewise never asserts
  refusal.
- `claimed_but_unrecorded_adoption_…` asserts the re-sampled claim
  sample — i.e. it locks in the *overwrite* behaviour §1-I4.3′ flags —
  and covers only the in-process leg; the restart/no-adoption leg is absent.
- Dead harness modes: `FakeMode::Predecessor`, `SessionlessCommit`,
  `CancelRefresh` (and `cancel_seen_tombstone` recording) are defined
  (`tests.rs:1083-1261`) and **never exercised** — the §15 tests
  `finisher_rejects_other_actor_publication`,
  `chunk_charged_exactly_once…` (sessionless), and
  `cancelled_refresh_exits_fail_refresh_no_retry` were evidently intended
  to use them.
- `uncertain_outcome_dispositioned_in_process` passes via the global
  `recover()` but the SafeRetry work it recovers is the executor's own
  `Abandoned` finish — the PlannerTerminalize reading is never tested.

**Absent (§15 names with no counterpart):**
`hung_sync_executor_fenced_by_generation_bump`,
`finisher_rejects_other_actor_publication` (end-to-end),
`finisher_refresh_discarded_token_still_evidence` (planner-level),
`m7_definitions_dependency_free_edges_planner_side`,
`version_mismatch_follows_declared_policy`,
`floor_bounds_wait_no_promotion_by_waiting`,
`chunk_charged_exactly_once_durable_and_counted` (sessionless),
`rollback_keeps_charge`, `session_state_machine_planner_owned`,
`manifest_bound_and_digest_verified_before_counted`,
`revocation_bumps_generation_stale_commit_rejected`,
`purge_bytes_then_revoked_crash_orphans`,
`two_write_fence_step1_sentinel_step2_record` (no sentinel/pre-handoff
discrimination), `expiry_window_interim_disposed_charge_kept`,
`claimed_but_unrecorded_…_and_restart_no_adoption`,
`cancelled_session_resumes`,
`entitlement_gain_loss_fires_and_rotation_is_not_loss` (only
revoked-at-arm-boundary exists), `handle_less_latch_identity_plus_stamp`
(handle-less latch stamp test exists; the stamp-*source* identity leg via
real `finisher_sample_with_declared` does not),
`restart_ii_ttl_expiry_consumes_no_latch`, `turn_order_…`,
`suspended_recover_deferred_expiry_continues`,
`reanchor_candidate_min_clamp_and_floor_delay_only`, `vm_negative_elapsed_restarts_class`,
`refill_snapshot_amendment_prospective`, `epoch_id_monotonic_within_store`
(clock §9 has **zero** tests), `identity_includes_freshness_no_attach_when_unsatisfied`,
`terminal_work_never_attach_fresh_work_minted` (as a register-path test),
`waiter_durability_table_…` (attach normalization asserted;
recovery disposition not), `supersede_cancel_await_finish_register`,
`bootstrap_a_wire_omission_registration_before_bootstrap` (refusal unit
test exists; wire-omission is host-side by design F7),
`bootstrap_b_failure_consumes_and_redrives_same_episode` (re-drive leg),
`deadline_starts_at_bootstrap_entry_presentation_only`,
`shell_interactive_empty_critical_vacuous` ✓ present,
`bootstrap_b_degraded_never_completes` ✓ present-ish,
`window_claim_rule_wait_for_return_defers`,
`tombstone_before_cancel_request_ordering` (recording hook exists, never asserted),
`tombstone_step0_after_recover_resurrection`,
`foreign_claim_in_window_fallback_steps_1_to_3`,
`cancelled_refresh_exits_fail_refresh_no_retry`,
`delegated_cancel_planner_terminal_only`,
`invalidate_scope_zombie_expire_before_unblock`,
`episode_reconciliation_max_plan_history` (as an engage test),
`consumption_actors_per_limb`, `finish_fence_rejection_no_m7_outcome_expiry_interrupted` (second half),
`manual_retry_new_episode_fresh_budget`, `can_retry_suppressed_while_retries_remain`,
`durable_contents_survive_reopen_both_adapters` (mem has no reopen; SQLite
registration-only), `boot_order_…`, `recovery_steps_0b_0a_1_2_before_claims`,
`complete_session_lost_finish_redriven`, `switch_advances_outgoing_before_begin`
(only `clear_scope` is tested, `2271-2306`; `switch_scope`/`rotate_scope`/`close_scope` untested),
`adoption_never_advances`, `cross_kind_string_collision_refused` ✓ (validate-level;
switch-time guard untested), `handle_less_retirement_refusal_preserves_predecessor`
(present_activation refusal leg cannot pass — code always accepts),
`second_planner_engagement_fenced_by_owner_epoch`.

**Area verdict: FAIL.** The core-tier claim in design §15 requires WP7
"same suite, both adapters"; there is no same suite, the planner is never
driven end-to-end over the SQLite plan store (only registration survives
reopen, `fetch_sqlite.rs:217-292`), and the clock/episode-reconciliation/
tombstone-step-(0) legs are entirely untested.

---

## 6. Architecture

- **`crates/` NSH knowledge: PASS (one cosmetic note).** No `nsh_core`/
  `nsh_base` usage (grep clean); no login/auth/session vocabulary in
  production code — grep hits are `ExecutionShape` (substring false
  positives) and the words "authority" in frozen-adjacent comments.
  One test literal, `"fetch-auth"` as a `started_reclaim` authority id
  (`tests.rs:2695`), contains the substring `auth`; it names a reclaim
  *authority*, not login, but rename it to keep the grep gate boring.
- **`ext/` untouched: PASS.** `git status` shows no `ext/` modifications;
  no new ext surface; `check-boundaries.sh` green.
- **Feature gating: PASS.** `tokio-watch` remains the pre-existing
  optional `dep:tokio` (sync only); `async_driver` is
  `#[cfg(feature = "tokio-watch")]` (`mod.rs:21-22`) and is a std
  thread+condvar driver, adding no tokio runtime. Default-feature build
  compiles and tests green without tokio (243 tests). The async driver
  itself has one test under the feature (`tests.rs:2720-2753`) ✓.
- **Frozen-file diff discipline: CONDITIONAL.** `lib.rs` is exactly +1
  ✓. Outside `query/`, the diff is empty ✓. Inside `query/mod.rs` the
  changes are the additive surfaces *plus three pure-format hunks in
  frozen code* (the `activate_scoped` loop collapse ~1405, the
  `load_scoped` closure reflow ~1464, and a blank-line deletion ~1299 in
  the pre-change numbering) — fmt churn in a frozen file, contrary to
  the "additive only" claim. `query/tests.rs` (+276, additive tests) is
  appropriate WP0 material. Revert the three format hunks.
- **Durable blob impossible in production wiring: FAIL-adjacent.**
  `PlannerConfig.blob_store` is typed `Option<Arc<InMemoryBlobStore>>`
  (`mod.rs:110`, self-flagged deviation) — a production `Planner` cannot
  be given the SQLite (or any host) blob store, so bulk sessions are
  process-volatile in every shippable wiring, contradicting I4.1′/I10.1′
  durability for the blob domain. The SQLite adapters living in
  `tests/fetch_common/` (dev-dependency `rusqlite`, design F8) are
  acceptable as *test* adapters, but then no planner run in the test
  suite exercises them end-to-end (§5), and the core-tier "both adapters"
  claim cannot be made.
- **Layout deviation (noted, not penalised):** design §1's
  `bridge.rs`/`bootstrap.rs`/`episodes.rs`/`sessions.rs`/`entitlement.rs`
  files do not exist; all logic is in the 4,388-line `planner.rs`. Legal,
  but it is why several duty implementations are hard to audit in
  isolation. The 22-line `blob.rs` and `executor.rs` delegated adapter
  are as designed.

**Area verdict: CONDITIONAL PASS** — boundaries, feature gating, and
ext isolation are clean; conditions are the query fmt churn, the
`"fetch-auth"` literal, and making the blob store generic (or explicitly
scoping the freeze to "bulk sessions are mem-only" in the spec, which
would be a spec change, not a code claim).

---

## 7. Verdict summary

| Area | Verdict |
|---|---|
| 1. Spec fidelity (I1.1′–I10.3′) | **FAIL** — I1.1′, I2.3′, I2.4′, I3.2′, I4.2′, I5.1′, I6.3′, I7.1′(b) contradicted by code; most others partial (§1) |
| 2. Frozen-code fidelity | **CONDITIONAL PASS** — contracts untouched, headline usages right; domain conflation + adoption attribution + work-state gating to fix (§3) |
| 3. Concurrency/crash | **FAIL** — owner epoch unfenced; concurrent-turn slot race; in-memory safety sets (§4) |
| 4. Tests (§15) | **FAIL** — shared suite absent; ~half the matrix absent; key tests pass for wrong reasons (§5) |
| 5. Architecture | **CONDITIONAL PASS** — clean boundaries/ext/features; fmt churn + concrete blob type to fix (§6) |

**Overall: FAIL. Freeze withheld.** The WP0 query surfaces (§8) and the
pure finisher predicate may be frozen independently (their tests are
discriminating); the planner engine may not.

### Exact corrections required before re-audit

1. **Duty 10:** attribute deltas to arms *claimed within the sampled
   interval* (record claimed-arm token advances at claim/finish, or
   re-baseline the `TokenSample` at planner-arm activation), add the
   bootstrap-epoch attribution term (window-open interval), make
   `declared_local_baseline` interval-scoped, and persist
   `evidence_refused` durably, clearing it only when a planner
   activation supersedes (finish-time, on evidence success), not at claim.
2. **Bootstrap window:** close the window in `record_bootstrap_outcome`
   (and on recorded-failure paths); gate duty 3b on window-closed.
3. **(b) lifecycle:** implement failure re-drive (ordinary registration +
   works-ledger entry under the same episode in the recording/clone
   transaction, honouring `redrive_b_on_failure` and exhaustion);
   cancelled recordings must not increment `b_count`; Ready must require
   a sample satisfying ready/not-refreshing/stamp checks; validate
   `register_bootstrap` charges against `BudgetDecl` + G (call
   `validate_budget`); persist `bootstrap_released` (or derive release
   from the durable recording + a durable released marker); include (b)
   charges and delegated in-progress works in engage slot recompute.
4. **Tombstones/admission:** skip tombstoned registrations in admission;
   mark `episode_terminal` on cancellation terminalization; fix nonce
   minting to occur before duplicate validation with caller nonce
   ignored/refused; add a tombstone-removal (or discharged-marker)
   operation and dedupe the completed-in-window violation.
5. **Slots/floors:** per-class reserved counts in `slot_available`
   (Critical/Foreground cannot borrow each other's reserved slot);
   validate `reserved + Σ slot floors ≤ G`; enforce Slot floors and
   ByteShare floors at admission (`bucket_available` gate + max-wait
   floor force-admit); reclassify `slots_in_use` in the waiter
   attach/leave transactions; release slots into the class charged.
6. **Owner epoch:** fence every plan-store write by the engaged epoch
   (check-and-write in the same tx), or refuse `engage` when the store
   epoch has advanced past this planner's; serialize `turn()` (and the
   other mutating entries) with a turn mutex. Add the §15
   second-planner test asserting zombie writes are refused.
7. **Expected stamp:** remove the M7-validity-generation fallback;
   handle-presented expectation must come from the engaged handle /
   `HandleCurrencyProbe` or fail closed typed. Ship a production
   `QueryProbe` adapter over `ObservableQuery<T>` (incl. the declared
   variant) in-crate and re-run the end-to-end evidence tests through
   real queries; fix `ScriptedProbe` to not echo the expectation.
8. **Clocks:** add unit tests for `compute_reanchor` (min-candidate,
   floor delay-only, floor-invalid restart, negative-elapsed restart,
   refill snapshot prospective amendment) and epoch minting; fold
   `advance_virtual`'s persistence into the re-anchor transaction at
   engage (no step-3 pre-persist) and stop swallowing its errors;
   declare the refill restart state in `BucketParams` or adopt the
   spec's conservative default explicitly.
9. **Entitlement:** fire `OnEntitlementGain/Loss` from duty-7 probe
   transitions (per-subset previous outcome, cadence + probe-cost
   charging); treat `Unknown`/stale as not-granted at arm boundaries;
   revalidate entitlement in `validate_first_use`; snapshot the
   entitlement binding into `SessionRecord` at create for prospectivity.
10. **Dead policies & missing mechanisms:** implement `latch_once`,
    `PeriodicRefire` episode rules (re-fire after completion per
    `periodic_refire_episode`), (b) re-drive (item 3), the I6.3′
    supersede sequence, waiter recovery for non-live executions, (b)
    waiter attach, endpoint-declaration write API on `Planner`
    (and honour `SpineFilter` refusal), `present_activation` refusal
    semantics (unknown identity ⇒ typed refusal, predecessor preserved,
    latch persisted), and synchronous-arm lease enforcement
    (check lease at finish; dispose expiry-window sessions on fence
    rejection as on expiry).
11. **Tests:** land the §15 shared suite shape (mem + SQLite planner
    end-to-end, two-connection race), the absent tests enumerated in
    §5 (clocks, turn order, tombstone step (0), episode reconciliation
    at engage, manual retry, supersede, switch/rotate/close bridge,
    adoption-never-advances, handle-less retirement refusal, owner-epoch
    fencing, chunk/rollback metering, sentinel two-write legs), and
    exercise or delete the dead fake modes.
12. **Architecture:** revert the three fmt hunks in `query/mod.rs`;
    rename the `"fetch-auth"` test literal; generalize
    `PlannerConfig.blob_store` over `BlobStore` so a durable blob
    adapter can be wired in production.

## 8. Method note

Source-level trace of every mutation path in `planner.rs` against the
spec and design (§18 used as checklist, never as evidence); frozen M7
semantics verified in `lifecycle/mod.rs` and M1 behaviour in
`query/mod.rs`; `git diff` audited for frozen-file changes. No probes
were run and no code was modified: every defect above is demonstrable
from the cited lines, and the three mandated commands were run for the
record (§0). This audit created only this document.
