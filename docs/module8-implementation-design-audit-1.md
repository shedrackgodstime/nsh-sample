# Module 8 Implementation Design — Adversarial Audit 1

**Target:** `docs/module8-implementation-design.md` (1511 lines, working tree).
**Authority:** `docs/module8-invariant-specification.md` (STABLE, spec-audit-11 — settled
elections not relitigated; only fidelity audited), frozen contracts
`docs/{client-lifecycle,composition,client-server-truth}-contract.md`, frozen code
`crates/app-model/src/{lib,query,lifecycle,readiness,composition/spine,server_truth,delivery}/mod.rs`
(+ `composition/{mod,store}.rs`, `tests/common/mod.rs`, `tests/lifecycle_sqlite.rs`).
**Method:** contract/design level only. Every frozen-code claim in design §§5–11 verified
against cited code (line refs `query:494` etc. below). No code written; nothing edited
except this file.

**Headline: REDESIGN REQUIRED (scoped).** Placement, elections, store-port shape, bridge
and bootstrap-election structure survive. But the design as written mis-specifies its own
core mechanisms — the I1.2′′ evidence predicate (§7.5 drops the claim-sample comparisons
that give it attribution), the §8 activation-record plumbing (the token is not available
where the design says to record it), and the §13 works-ledger/slot accounting (a
cross-store "same transaction" that cannot exist under the elected two-store split, and a
"derived, no counter table" claim contradicted by §3). An implementation following
§§5–9 literally would build a non-conforming finisher and lose episodes/slots across
crash windows. §§0–4 and §§10–12 need completion corrections; §§5–9 need mechanism
redesign in text before WP0. Per-area verdicts in §1; blocking corrections C1–C15 in §6.

---

## 1. Verdict table

| Area | Verdict | One-line reason |
|---|---|---|
| 1. Traceability (§18 vs spec) | **fails** | 9 invariants missing/partial at full strength; 6 asserted-outcome-weakened (§2) |
| 2. Fidelity falsification (§§1–17) | **fails** | §7.5 predicate, §8 activation hook, §13 ledger timing, §5.1 version surfacing, §11/F7 apply-check are unperformable or false as written; §16 F1–F12 mostly real, F7 mitigation fictional, 5 needed flags absent (§3) |
| 3. Internal consistency | **holds-with-missing-condition** | Boot/turn/fence/clock-formula cores hold; error taxonomy incomplete (NotEligible, delegated), (b) first-turn duty missing from the "exhaustive" list, StampClass deviation (§4) |
| 4. Architecture rules | **holds-with-missing-condition** | crates/ext/facade/sync-core and M7 port mirroring verified true; async driver needs unadmitted tokio features; delegated adapter and RecordScope generation unwired (§5) |
| 5. Sequence (WP0–WP8, §15 tiers) | **fails** | WP3's gate needs WP4's clocks/episodes; cadence/lease/waiter/signal homes have no WP; tiers optionalize normative spec clauses without a spec-owner decision (§5) |

## 2. Job 1 — Traceability completeness (spec → §18 → design body)

Verdict key: **full** = normative text present at full strength; **partial** = home exists,
sub-clause missing; **weakened** = design asserts an outcome its mechanism cannot deliver
(recurring shape); **missing** = no home. §18 rows are not repeated where the body already
fails — the claim in §18 is itself part of the evidence.

| Invariant | Verdict | Evidence (design quote / absence) |
|---|---|---|
| I1.1′ sole claimer | **weakened** | Duty 9: "attempt `executor_id` ≠ planner's executor id for a registered work → violation" (§5.2) — but no per-registration executor binding exists (`RegistrationRecord` §2 has no `executor_id` field) and "planner's executor id" is never defined for the two executor ports. Detection asserted, attribution undefined. → C4/C13. |
| I1.1′ token polling | **partial** | Duty 10 covers attributable/expected/masking well, but the re-baseline duty is wired nowhere: §5.1 `engage` steps 1–7 contain no re-baseline step, and scoped resets/local-baseline reloads happen in host-called `spine.begin_scope`/`bootstrap` before `engage`. Foreign-vs-expected indistinguishable until engage re-baselines. → C7. |
| I1.1′ periodic ban + re-fire | **partial** | `PeriodicForbidden` ready (§2). Re-fire: `PeriodicRefire { interval_ms }` + duty 12, but "episode policy per re-fire stated at registration" (§2 `episode_policy`) — `EpisodePolicy` has no fields anywhere in the doc. → C5. |
| I1.2′ arm bounds | **weakened** | "Arm bounds are planner-loop enforced (expire interval §5.3), never executor goodwill" (§7.1) vs the synchronous executor model (§7.4 `run_load` returns outcome): the turn thread is inside `run_arm` while an arm runs, so no tick can fire during the arm; the bound is detection lag ≥ arm duration for sync executors, exactly the hung-executor case the spec declines to claim. → C13. |
| I1.2′′ evidence | **fails (in body)** | §7.5 predicate: "the snapshot's load sequence **equal to** the token-bound activation record's sequence, that token **still current**" — the spec's "`≥` the sequence sampled and durably recorded at attempt claim" and "token still current" *of this attempt* comparisons are dropped. As written the predicate is near-tautological for the last activation (any successor foreign publication passes; a predecessor equal-state activation passes). "Predecessor publication … never satisfies … token-current at finish is the check that enforces it" (§7.5) is false without the token_at_claim relation. → C1. |
| I1.3′ graph | **partial** | `depends_on` stored planner-side ✓, but §2 validation paragraph refuses periodic/ephemeral/no-validity/collision/stamp/entitlement/cycle — it never refuses a definition with non-empty `dependencies` (comment at §2 says `dependencies=[]`), nor `uncertain_outcome != SafeRetry`, nor `require_completion_evidence == false` (frozen `finish_attempt_at` resolves Succeeded without evidence when false, `lifecycle:1439`), nor shape↔`delegated_module` mismatch, nor `Recoverable` durability (spec admits only `DurableObligation`/`Persisted`+step; `Ephemeral` forbidden). → C6. |
| I1.4′ single authority | **partial (acknowledged)** | §18 admits "(migration duty; detected via I1.1′ tests)". No declaration home exists for host `refresh`/reconnect sites re-expressed vs declared local-baseline, except bootstrap residue (§11). Duty 10 detection covers refresh bumps after the fact. → C4 (declaration registry or explicit host-duty flag). |
| I2.1–I2.2′ | **full** (I2.1 mislabelled I2.1′ in §18) | `FetchClass`; duty 13 strict order + FIFO, "evaluate is **never** consulted for ordering" ✓. F11 correctly notes frozen `claim_attempt` accepts `Registered` (`lifecycle:1148-1154`). |
| I2.3′ reserved slots | **full** | §6 reserved-first admission, borrowable = headroom above floor ✓. |
| I2.4′ floors/max-wait | **partial** | `WaitExpiredTerminalized` named (§6) but terminalization mechanism (tombstone+`cancel_work`? episode terminalize?) and byte-share floor enforcement (how a `ByteShare` floor admits when tokens are spent) are undefined. → C5/C9. |
| I2.5′ effective class | **partial** | Same-tx attach/leave ✓ (§6), but there is no waiter attach/leave API anywhere (no `attach_waiter` signature; `WaiterRecord`/`WaiterId` undefined), and `RegistrationRecord` carries both `class` (§2:198) and `declared_class` (§2:215) with no rule which is authoritative. → C4/C5. |
| I3.1′ slots | **weakened** | Release points ✓ (§6). But slot acquire is recorded only after `claim_attempt` returns, and §3 claims accounting is "derived-in-tx … no separate counter table to drift" while §3 also defines persisted `counters()`/`put_counters()`. Derivation across stores is impossible in one tx; engaged-step (6) reconciles episodes only, never live slots — a crash between claim and counter increment resurrects G headroom. → C3. |
| I3.2′ | **full** | Floors inside G ✓. |
| I3.3′ metering | **partial** | Report shape/stale/duplicate/rollback-keeps-charge ✓ (§6). Missing sub-clauses: "fetches of unknown/declared size are charged as-reported" (absent); signal snapshots "(value, monotonic stamp)" + stale→conservative defaults (spec Ownership) — no `SignalSnapshot` type or signal probe port exists; duty 12 asserts it. Bucket accrual arithmetic (when refill is credited, cap behaviour) undesigned. → C5. |
| I3.4′ denials | **partial** | §6 table covers the five spec rows + F4 pre-check. Omitted frozen outcomes with no mapping: `NotEligible(RetryDelay|UncertainOutcome|Dependency)`, `InvalidTransition` fallback when the runtime pre-check raced, and the entire delegated-claim denial surface (frozen final tx converts scope/validity failures to `ClaimConflict`, `lifecycle:1847-1866` — taxonomy differs per shape). §3's `From<LifecycleError>` "typed map" is never tabled. → C9. |
| I4.1′ sessions | **partial** | State machine named ✓. `SessionRecord` — the core durable record (binding snapshot, generations, manifest, progress) — is never defined; §3 returns `Vec<SessionRecord>` of an invented-later type. → C5. |
| I4.2′ manifest/no-mapping | **partial** | Binding/purge/no-mapping prospectivity ✓ (§§7.2/12). Missing homes: `TargetId` (`lifecycle`-side §7.4 `fetch_manifest(endpoint, target: &TargetId)`), `Manifest.binding` type, planner-side binding validation point; first-use revalidation entry point (who calls, what API) unstated. → C5. |
| I4.3′ fence/purge | **partial** | Two-write, sentinel, expiry window, adoption, pre-handoff, trust scope all present and faithful (§7.1). Missing sub-clause: "SafeRetry disposition does not bump session generation except via step (1) of the next reclaim" — nowhere stated. Sessionless ordinary loads: §7.1's sequence is written universally around "the session's recorded attempt generation", but spec gives query loads I6.3′ fencing with *no* session-store check; the design never separates the sessionless sequence (§15 core tier is exactly that sequence). → C7. |
| I4.4′ eviction veto | **partial** | Rule restated ✓ (§7.2). No eviction entry API, no pinned-set type, no veto-callback position in `PlanTx`/`BlobTx` — "rechecked inside the chunk/session transaction" has no callable surface (the executor could call `BlobTx::delete_chunk` directly, bypassing everything). → C4/C5. |
| I4.5 | **full** | "Cancellation preserves resumability except revocation and host-declared abandonment" ✓. (`CancelReason` values undefined → C5.) |
| I5.1′ triggers/entitlement | **partial** | Kinds/gates ✓; (b) probe ✓ (§12). `EntitlementBinding::Mapped { subset, record_scope }` freezes a full `delivery::RecordScope` (namespace+**generation**) at registration, contradicting §12's own "generation rotation is translated through the map" — after rotation the durable binding probes a stale generation. AND-gating: `TriggerSpec` has no AND/OR field; expressible only via gates vec, the restriction is never stated. → C8. |
| I5.2′ clock discipline | **partial** | §9 ✓ except signal-snapshot type missing (I3.3′ row) and `turn(wall_now_ms)` (§5.2) invites domain mixing the clause forbids — every duty needs virtual time, the signature supplies wall. → C7. |
| I5.2′′ restart epochs | **partial** | Candidate formula, clamp, floor, epoch minting, VM negative-elapsed restart all present and faithful (§9). Defects: `ClockDecl.restart_policy: RestartPolicy` vs the defined `RestartElection` — type mismatch, and a *single* field cannot hold a per-class election; no durable home for the per-class election (host could flip (i)→(ii) between boots under outstanding stamps); most-recent-stamp selection rule (max virtual? max wall?) unstated; `StampClass::CriticalDeadline` adds deadline stamps to the candidate `min()` set — spec (a) classes are TTL+refill only, deviation unflagged; "Never reused across process or VM restore" (§9) overclaimed for a persisted-counter scheme whose counter rolls back with the store under VM restore (residual is F6-class, should be flagged not asserted). → C11. |
| I5.3′ TTL/latch | **partial** | TTL/latch/restart-(ii)-consumes-no-latch ✓. But `LatchStamp { scope_string, stamp: u64 }` cannot hold what its own comment promises — "namespace + M5 durable generation + epoch" — there is no epoch field, and `ScopeIdentity::Handle { namespace }` (§2) likewise drops generation+epoch, so adoption-by-new-epoch at the same generation is indistinguishable (spec currency = namespace+generation+owner_epoch). "M7 `SchedulingStatus::Expired` is not trigger expiry" is never restated (enforced by omission only). → C8. |
| I5.4′ loop duties | **partial** | Duty list is genuinely near-exhaustive. Gaps: (a) in-process `recover()` in duty 4 has no consumption-recording step for attempts *it* interrupts (engage step 2 has the diff; duty 4 does not); (b) no (b)-recording first-turn reconciliation duty (see I7.1′); (c) fence-rejection consumption limb (I9.3′(c)) unobservable by the loop — a host-thread finisher's `StaleValidity` return leaves the attempt live (`outcome=None`), so duty 3 polling sees nothing until lease expiry; §13's actor table claims loop recording for both limbs without a mechanism. → C7/C13. |
| I6.1′ identity | **partial** | Identity type ✓. But work_id and source-event-key derivation are never defined ("planner-namespaced source-event key (§7)", §5.1 — §7 contains no such definition). Frozen `register_work` dedupes by source key and returns the existing work *even if terminal* (`lifecycle:826-836`); without deterministic `work_id = f(identity, nonce)` + stable key, boot re-registration is either duplicative or attaches terminal work. `RegistrationId` (used §§6/11/14) is never defined nor related to `FetchIdentity`. → C4. |
| I6.2′ waiters | **missing (recovery rule)** | Durability table slots ✓ (§3). The recovery rule — "an execution whose durable waiter set is empty is paused/cancelled per Q8, never silently resumed; ephemeral recovery consumes no budget and is not abandonment" — has no home: §5.1 engage steps, §5.2 duties, §13, §14 (ordinary) none contain it. §18 claims "§5.2 duty 3/13" — neither duty mentions waiter-set recovery. Asserted traceability. → C4/C7. |
| I6.3′ supersede | **partial** | Sequence named (§13) ✓; enforcement point for query loads missing with the sessionless sequence (I4.3′ row). → C7. |
| I7.1′ (a) | **partial** | Wire omission, outcome mapping, residue ✓ (§11). "Registration-after-bootstrap-start … typed violation" has no `PlanError` variant (list §3: none fits) and no "snapshot-covered key" determination (planner never sees `sections: &[&str]`; `EndpointDeclaration` has no sections field). Election enum closed at `{WireOmission, PlanRegistrations}` — electing (a)(ii) is undeclinable rather than refused-typed like entitlement. → C8. |
| I7.1′ (b) mechanics | **weakened** | (i)–(iv), partitioned counters, writer election, charge/release all restated faithfully (§11). Mechanism gaps: the recording transaction has no callable signature (`BootstrapFinisherHost::record_bootstrap_outcome` is host-implemented with no store access; "planner supplies tx helper" is a comment); "first loop turn reconciles" (§11) — §5.2's exhaustive list and §5.1 step 7 contain no such duty; the `begin/end_bootstrap_window` guard is host-cooperative with no default-deny if the host forgets to call it, and no statement that `begin` writes deadline stamps. → C7/C8. |
| I7.1′′ window claims | **partial** | `ClaimWindowRule` declared ✓. Enforcement: duty 13 never checks the window; WaitForReturn gating of concurrent `turn()` during synchronous `bootstrap()` undesigned. Test row in §18 ("bootstrap window tests (WP6)") names tests that do not exist in §15. → C8/C12. |
| I7.2′ shell-interactive | **partial** | Predicate restated ✓. No API/signature (planner method? host presentation fn? inputs per critical fetch via which probe). → C5. |
| I7.3′ deadlines | **partial** | Start/presentation-only/Q8′-path ✓ (§11, duty 6). Deadline stamp class deviation under I5.2′′ above; drain-vs-deadline naming only implicit (§14). → C11. |
| I7.4′ baseline | **full** | Spine sole reporter; verified in frozen `spine.rs:783-845` (`baseline_loaded`/`reconcile_*` inside `bootstrap()`) ✓. |
| I8.1′ sources | **partial** | Table ✓ (§14). Scope-close mechanism unwired: no entry calls frozen `begin_close(scope, policy)` (`lifecycle:2036`), `restamp_validity` has no API home ("used only where re-establishment is declared", §10), Transfer policy unaddressed. Invalidate-zombie stated ✓. → C15. |
| I8.2′ mechanics | **partial** | Steps (1)–(3), (0)/(0b), fallbacks, boot discharge all faithful (§14, §5.1). Delegated limb: "planner-terminal-only rule" has no sequence over frozen `DelegatedExecutor::abandon` + `sync_delegated` (frozen `cancel_work` refuses in-flight delegated only, `lifecycle:2761-2763`; a *non*-in-flight delegated `cancel_work` succeeds — design never distinguishes). Observation-interval cadence has no declared field (see §5). → C14/C15. |
| I8.3′ cancelled≠failed | **partial** | Contract restated ✓ (§14). Performability restriction (only `begin_refresh`-path executors hold the token `fail_refresh_no_retry` needs; `refresh()`-path executors cannot comply) is noted in §8 but never carried into the §14 executor contract. → C13. |
| I9.1′ episodes | **fails (in body)** | Pointer/nonce/reconciliation formula (incl. partitioned) ✓ (§13). Two load-bearing defects: (1) "Works-per-episode ledger entries are created in the same transaction that first claims a work" — impossible: the claim commits in the lifecycle store, the ledger in the plan store; U8's whole point is there is no such transaction. A crash between them leaves an unledgered claimed work whose history/episode the planner can no longer attribute. (2) Per-class attempts/backoff policy (spec: "Attempts and backoff per class are planner policy") has no declaration home — `EpisodePolicy` undefined, `BudgetDecl` has no attempt fields — so exhaustion threshold is unimplementable. Attempt-id ledger promised in §3 prose ("attempt-id ledgers", §3:335) has no `PlanTx` method. → C3/C5. |
| I9.2′ can_retry | **partial** | Coupling direction ✓ (§13; frozen `fail_refresh` computes `can_retry`, `fail_refresh_no_retry` forces false, `query:824-825`). `episode_state(&FetchIdentity)` has no unknown/no-episode return. Token precondition as I8.3′. → C13. |
| I9.3′ limbs | **partial** | Table ✓ (§13) except (c) observability (I5.4′ row) and no delegated-terminal consumption rule (cancelled conflated in `TerminalFailed` — which limb counts?). → C13/C14. |
| I10.1′ durable contents | **partial** | §3 slot list is thorough. Missing: `EndpointDeclaration` is declared "durable plan state" (§11) but has no `PlanTx` slot; per-class restart election (I5.2′′ row); attempt-id ledger method (I9.1′ row); budget *declaration* durability unstated (counters durable, declaration host-redeclared — acceptable only if stated). `bridge_error_kind: &'static str` (§11) cannot be a deserialized durable field. → C5/C11. |
| I10.2′ reconciliation | **partial** | Boot order recover→(0b)→(0a)→(1)→(2) ✓ structurally gated ("turn() refuses NotEngaged until engage() completes", §5.2) and engage steps 2–6 execute recover→(0b)→(0a)→expiry→reconciliation in spec order (§5.1). Partial defects: (1) step (3) session-state re-drive and step (4) counters are deferred to the first turn after `bootstrap()` (§5.1 step 7) — consistent with I10.1′ boot order, but the re-drive *attempt* choice (existing lost-finish attempt vs new claim) is never stated (§3 Job 2). (2) No slot reconciliation and no token re-baseline step (I3.1′/I1.1′ rows). (3) Suspended-`recover()` deferral undefined: step 2 says engagement "surfaces the typed refusal and defers, §5.3", but §5.3 contains no deferral text, and steps 3–7 presuppose success — whether `engage` returns `Err` before (0b)/(0a)/(1)/(2) is unstated. → C3/C7. |
| I10.3′ bridge | **partial** | Three refusal surfaces correctly distinguished in text: switch/clear orchestration (`BridgeError`, before `begin_scope`/`clear_scope`), registration (`PlanError::ScopeStringCollision`), activation-presentation (`present_activation`, predecessor preserved, latch unconsumed) ✓ (§10). performability verified: `advance_validity_generation(&self, scope) -> Result<u64, LifecycleError>` is `pub` on the coordinator (`lifecycle:924`) and succeeds on any string, so planner pre-checks are both necessary and possible; `publication_allowed` + handle getters are `pub` (`spine.rs:495`, `153-161`). Defects: (1) currency tuple unrepresentable — `ScopeIdentity::Handle { namespace }` and `LatchStamp.scope_string + stamp:u64` drop generation+owner_epoch that spec currency requires (I5.3′ row) → C8. (2) `HandleCurrencyProbe` is named (§10) but never defined as a trait, wired into `Planner` fields (§1 lists only coordinator + two stores), or assigned a WP home → C4. (3) derivation "liveness" predicate (which `WorkState`s count live) unstated. (4) `present_activation -> ActivationDecision` — return type undefined → C5. (5) switch and activation-presentation refusals share one `BridgeError` enum — surfaces distinguished by entry point in prose only; acceptable, but `BridgeError::code()` + `&'static str` kind (§§10–11) cannot deserialize from durable `EndpointDeclaration` (I10.1′ row) → C8. |
| Header: auth-agnosticism + terminology | **full** | "the module vocabulary contains scope activation, stamp sources, and classes — never login/auth/session concepts" (§0); no auth vocabulary in any type; "session" throughout is the spec's own transfer-session term. Terminology discipline (qualified generation/claim/session) inherited in §2/§7.1 prose ✓. |
| Header: frozen compatibility | **partial** | "adds no M7 surface" (§0/§1: only `lib.rs` one line + §8 query surfaces) is the right shape and matches spec's admitted exceptions (finisher surface, polling surface, (a)(ii) if elected, (a) if elected). But §8 understates WP0: activation recording requires restructuring `activate_pending*`→swap atomicity inside `query/mod.rs`, not merely "a widening of existing locked reads" (§8) — still M1-additive and spec-admitted, but the admitted-work scope in §1/§16 F1 is understated → C2. (a)(ii) is excluded from the election enum rather than refused-typed (I7.1′(a) row) → C8. |
| Header: host obligations | **partial** | Host duties stated for executor supply, same-store wiring (F3), bootstrap registration ordering, probe wiring ✓. Missing host-duty homes: foreign-claim prevention is restated as deployment precondition only inside F11/§14 prose, never as a numbered engagement precondition in §5.1; `open_scope` lifecycle-scope duty absent entirely (Job 2, F16). → C4. |
| Elections U1–U9 (spec §11) | **U1/U7/U8 full; U2–U6 full-as-declared; U9 partial** | U1 planner-above-M7 + dependency-free re-registration (§§0–2, subject to C6 validation gaps); U7 host-executor-only (§7.4 — but see C13 claimer/finisher conflation in §7.1 step 2); U8 session-authoritative two-store (§§0/3, subject to C3). U2 budget numbers, U3 chunk/manifest format, U4 deadline defaults, U5 eviction details correctly left host-declared (§17) with shapes fixed — except eviction has no callable surface (I4.4′ row). U6 freshness seed ✓ `FreshnessClass(String)`. U9: design builds only (b) behind a port and refuses typed until wired (§12) — faithful to the unresolved election; the (a) variant of `BootstrapElection`-style closedness does not arise because the probe port is the seam ✓. |

## 3. Job 2 — Fidelity falsification (§§1–17 vs frozen code and spec)

### 3.1 Frozen-code verification table

Every load-bearing frozen-code claim in design §§5–11 was checked by reading the cited
code. "✓" = claim true as written; "✗" = false/unperformable as written (detail in §3.2).

| Design claim | Frozen fact | Verdict |
|---|---|---|
| §8: `snapshot()` state-only; `snapshot_scoped()` `pub(crate)` returning `(QueryState<T>, u64)`, no seq/token | `query:427-429` snapshot state only; `query:494-497` `pub(crate) fn snapshot_scoped -> (QueryState<T>, u64)` ✓ | ✓ (F1 real) |
| §8: `ObsInner` carries `generation` (bumped in `compute_next`/`begin_refresh`/reset), `seq_counter`/`latest_seq`, `scope_generation`, one `Mutex` | `query:282-297` fields under one `Mutex<ObsInner<T>>`; generation bumps at exactly `query:467` (reset_deferred), `639` (compute_next), `769` (begin_refresh) ✓ | ✓ list correct — but see F-2: bump sites have different activation semantics the design homogenizes |
| §8: "`swap_in`/`swap_in_scoped` must record the consumed pending token into `ObsInner::last_activation` (pending already carries `(generation_token, next)`)" | `activate_pending` (`query:645-655`) takes pending, checks token, **drops it**, then calls `swap_in(next)` under a *second* lock acquisition; `swap_in` (`682-697`) never sees a token. Same shape scoped (`663-680` → `swap_in_scoped:505`). `swap_in` is also reached via `swap_and_notify` from `begin_refresh`/`fail_refresh_inner` — not pending activations at all | ✗ unperformable as written → C2 |
| §8/F9: equal-state swaps suppress (`next == state → None`, no seq bump) | Unscoped ✓ `query:685-687`. Scoped suppression is `next == state && inner.scope_generation == stamp` (`516-518`) — equal-state with a *new stamp* bumps seq and notifies. Scope-stale suppression (`513-515`) is a third kind the design never distinguishes | ✓/partial — F9 remedy overbroad → C2 |
| §8: `refresh()` discards its token; used only for `fail_refresh` on the error limb | `query:1368-1396`: `token = begin_refresh()`; success → `reload_one` (`1383`, token dropped); commit-Err and fetch-Err → `fail_refresh(token, …)` (`1387`, `1393`) ✓ | ✓ — but activation token on success is the *reload's* `compute_next` token (begin+compute = **+2** generations), never the `begin_refresh` token; §7.5 never states the expected token relation → C1 |
| §8: `reload_one` is unscoped (`activate_pending`); scoped hosts prefer `load_scoped` | `reload_one:1008-1019` uses `activate` (unscoped); `load_scoped:1302-1332` uses `activate_scoped(generation, generation)` ✓ | ✓ |
| §7.1: `claim_attempt(work_id, executor_id, attempt_id, lease_expires_at_virtual)`; `finish_attempt_at(..., virtual_now)`; `expire_claims` returns count only | `lifecycle:1129-1135` `claim_attempt(...) -> Result<AttemptRecord, LifecycleError>` ✓; `finish_attempt_at(attempt_id, executor_id, ownership_generation, outcome, evidence_met, now_ms) -> Result<WorkRecord>` (`1375-1383`) ✓; `expire_claims(now_ms) -> Result<usize>` (`1479`) ✓ (F5 real) | ✓ signatures; lease *value* source undefined → C4 |
| §7.1: `now_ms=0` convenience `finish_attempt` forbidden | `finish_attempt` hardcodes `now_ms = 0` (`1357-1373`) ✓ design correctly bans it | ✓ |
| §5.2: `promote_retry_due(virtual_now)` | `lifecycle:2702` `promote_retry_due(now_ms) -> Result<usize>` ✓; no runtime-state gate inside (promote during suspension performs — spec silent, design duty 1 unconditional ✓ consistent) | ✓ |
| §5.1/§13: attempts/works read via handed store `transact`, `LifecycleTx::attempts()` | `works()`/`attempts()` are `LifecycleTx` methods (`lifecycle:603-604`), reachable only inside `LifecycleStore::transact` (`635-643`) ✓ performable exactly as §13 states | ✓ |
| §7.3: `claim_delegated(work_id, executor)` / `sync_delegated(work_id, executor)` with frozen `lifecycle::DelegatedExecutor` | `lifecycle:1635-1639`, `1900-1904`, trait at `393-418` ✓. But frozen claim additionally cross-checks `executor.intent_policy(&record)` against `definition.started_reclaim` (`1659-1671`) — §7.3 never mentions this contract or who implements the trait over M8 sessions | ✓ signature / ✗ wiring → C14 |
| §5.1 step 1: "`register_definition(...)` … planner surfaces `LifecycleError` from re-registration typed" on version mismatch | `register_definition` returns `()` and silently overwrites (`751-753`, `HashMap::insert`). `register_work` dedupes by source key returning the *existing* record (`826-836`) with no version check. Version policy is applied later, inside `recover()` (`2852-3124`, incl. `MigrateToCurrent`) or as `UnknownDefinition` from `current_definition` (`765-768`) | ✗ no such error is surfaceable at re-registration → C7 |
| §5.1 step 2: `recover()` refused while suspended; host must `runtime_started` | `recover():2784` takes no clock ✓ (spec §9 claim correct); refuses `Suspended\|Terminated` with `InvalidTransition` (`2785-2790`); `Created` is *not* refused. `runtime_started()` is `pub` (`692`) ✓ | ✓ except deferral undefined → C7 |
| §9: leases void via `recover()` under fresh per-construction `claim_instance`; F6 no reseeding | Constructor mints `{pid}:{seq}:{nanos}` (`679`), `pub fn instance_id()` (`684`); no `with_instance_id`-style reseeding constructor exists in the file ✓ | ✓ (F6 real) |
| §10: `advance_validity_generation` planner-callable; succeeds on any string | `pub fn` on coordinator (`924-932`), increments tx map for the given string unconditionally ✓ | ✓ |
| §10: `publication_allowed(handle)` + handle getters frozen surface | `spine.rs:495-498` `pub`; getters `153-165` (`namespace`, `durable_generation`, `owner_epoch`, `record_scope`) ✓ — but `Planner<S,L>` (§1) has no `Composition` field/generic, so the probe is host-wiring the design never types | ✓ surface / ✗ wiring → C4 |
| §11: frozen `fetch_remote: FnOnce() -> Option<RemoteSnapshot>` carries no request shape | `spine.rs:763` in `bootstrap(&self, handle, sections: &[&str], mapper, fetch_remote, publish)` (`758-765`) ✓ | ✓ (F7 premise real; mitigation ✗ §3.2 F-5) |
| §11: (b) finisher "records outcome inside" `bootstrap()` (§5.1 sequence comment) | `bootstrap()` is frozen synchronous code: baseline epoch (`777`) → `fetch_remote()` (`788`) → apply tx (`809-818`) → `publish()` (`830-832`) → post epoch (`835`). No planner/host callback exists between apply and return except `publish`, which runs *after* apply commits | ✗ "inside" is false; recording is post-return host code (§11 body says this correctly — §5.1 comment contradicts it) → C8 |
| §6/F4: suspended claim surfaces as `InvalidTransition`; pre-check `runtime_state()` | `claim_attempt:1155-1160` ✓; `runtime_state()` `pub` (`688`) ✓. Omitted: delegated final tx maps suspension to `ClaimConflict` (`1791-1795`) | ✓/partial → C9 |
| §3: `PlanStore::transact` closure error rolls back, typed propagation; `Err(())` put channel | Mirrors `LifecycleStore::transact` (`640-643`) and tx `Err(())` inserts/replaces (`607-618`) ✓. Deviation: frozen `replace_work` is generation-CAS (`610-614`); design puts are unchecked upserts (Job 4) | ✓ with deviation noted |
| §5.1: plan-store `owner_epoch` "claimed in engage's first transaction (like M5's `claim_owner_epoch`)" | Frozen `claim_owner_epoch` exists on `ComposedTx` (`composition/store.rs:66`), but the design's own `PlanTx` (§3) defines **no** `owner_epoch`/`claim_owner_epoch` method — the prose assumes a trait method the trait listing omits | ✗ internally contradictory → C3/C5 |
| §7.1 step 3/§5.1: work registration args (`register_work(...)`, §7 source key, payload/scope values) | Frozen signature needs `definition_id, work_id, source_event, payload_ref, execution_scope, obligation_owner, validity_scope` (`773-782`); claim checks `scope_lifecycle == Active` for execution/obligation/validity scopes (`1184-1188`). Design specifies only `validity_scope` | ✗ underspecified; `open_scope` never called anywhere in the design → C4 |

### 3.2 Falsifications (design/spec contradictions and unperformable steps)

- **F-1 (§7.5 predicate drops attribution — see I1.2′′ row).** Counterexample against the
  written predicate: (a) *predecessor* — attempt claimed after a foreign publication, executor
  returns `Loaded` without activating anything; `activation` is the predecessor's,
  `activation.token == token_at_claim`, still current, seq equal — predicate passes.
  (b) *successor foreign* — foreign actor publishes after the arm's activation; its activation
  token is current and seq matches its own record — predicate passes. (c) *identical-data
  foreign reload* under the §8/F9 remedy — suppressed swap records the foreign token with
  unchanged seq; `seq ≥ seq_at_claim` (equal) and token-current both pass. Only the
  token-polling refusal (duty 10, WP8) backstops (b)/(c); the predicate text claims it
  enforces attribution itself. → **C1** (restore `activation.seq == sample.seq`,
  `sample.seq ≥ seq_at_claim`, `activation.token == current_token`,
  `activation.token != token_at_claim`, `expected_stamp` sourced from durable latch/handle —
  and say plainly that successor-foreign exclusion is duty-10 refusal + sole-claimer
  precondition, not the predicate alone).
- **F-2 (§8 activation plumbing).** Recording must happen in `activate_pending` /
  `activate_pending_scoped`, carrying the consumed token into the swap decision under one
  lock acquisition (today: token check and swap are two acquisitions, `query:647-654`), and
  must *not* record when `swap_in_scoped` scope-suppresses (`513-515`). §8's "widening of
  existing locked reads, no new locking domain" understates WP0. On a suppressed equal-state
  swap, recorded `activation.seq` is the unchanged `latest_seq` — §8 never says this, and
  without C1's `!= token_at_claim` it is actively harmful (F-1c). → **C2**.
- **F-3 (§7.5/§8 type erasure does not close).** §7.5 `FinishCtx.finish_sample: FinisherSample`
  (bare) vs §8 `FinisherSample<T>` generic vs §8 probe `sample_at_finish -> FinishSample`
  (erased, undefined). `FinishCtx` also has no session reference, so the bulk alternative
  ("session `Complete` after whole-payload verification", §7.5) is inexpressible in the
  struct that must evaluate it. `StampExpectation` origin undefined (if set from the
  finish-time declared sample itself, the handle-less equality check is vacuous). → **C1/C5**.
- **F-4 (§13 ledger timing + §3 slot derivation).** See I9.1′/I3.1′ rows. The "same
  transaction" sentence (§13) contradicts U8 (§0); the "derived-in-tx, no counter table"
  sentence (§3) contradicts §3's own `counters()` and is impossible across two stores.
  Correction is ledger-*first* (reserve `(work_id → episode)` in the §7.1 step-1 plan tx,
  before `claim_attempt`) plus engage-time slot recomputation from `attempts()` over ledger
  works. → **C3**.
- **F-5 (F7 mitigation fictional).** §16 F7: "detectable only by output inspection
  (planner-registered section present in the returned snapshot ⇒ typed violation at
  apply-check, design adds this check)". No such check exists in §11, and *at apply* is the
  one place it cannot live: frozen `bootstrap()` applies sections (`spine.rs:814-816`)
  before `publish()` (`830-832`). The only pre-apply inspection point is inside the host's
  own `fetch_remote` closure — i.e., host assertion again. → **C8** (relocate check text to
  closure-side host duty + post-apply violation disposition via scope invalidation, or drop
  the mitigation claim from F7).
- **F-6 (§5.1 step 2 `snapshot_scoped` visibility / step references).** No visibility error
  in the design (it correctly keeps `snapshot_scoped` crate-private and widens via handle
  methods) — verified ✓. But §5.1 step 2's "(host must have `runtime_started`; refused while
  suspended per frozen M7 — engagement surfaces the typed refusal and defers, §5.3)" points
  to §5.3 (expire-interval validation), which contains no deferral semantics. Broken
  cross-reference concealing an undefined state (Job 3). → **C7**.
- **F-7 (§7.1 step 2 claimer/finisher conflation).** "Sampling actor = claimer: planner for
  planner-claimed arms, host executor for host-claimed — per registration `finisher`
  election" (§7.1). The §7.1 sequence itself is planner-claims-then-hands-off (steps 3–5);
  a host-claimed ordinary arm contradicts it and has no sequence (who fence-steps, who
  records step 2?). Finisher election and claimer identity are independent axes in spec
  I1.2′′; the design merges them. → **C7** (separate sessionless sequence; state
  host-claimed ordinary arms do not exist in this design, or design them).
- **F-8 (claimed-but-unrecorded adoption loses the claim sample).** §7.1 adoption paragraph
  re-records ownership generation but never re-samples `ClaimSample`; if the crash landed
  between `claim_attempt` and the sample record, the finisher has no `seq_at_claim` — and
  with C1 restored, no valid evidence path exists. Adoption must re-sample (still pre-handoff,
  so token relation of C1 holds: sampled generation is post-claim/pre-activation). → **C7**.
- **F-9 (§7.4 `ArmContext` store handles).** "plus store handles for chunk commits" (§7.4)
  would let the executor call `BlobTx`/`PlanTx` directly, bypassing fencing/metering that
  §§4/6/7.1 place in a planner-side `commit_chunk` — a function whose signature is never
  defined. The recorded generation "remains the authority" only if commits pass through the
  planner check. → **C4/C5** (`ArmContext` carries ids/generations + a planner commit
  callback handle, never raw stores; define `commit_chunk` signature).
- **F-10 (§1 async driver feature impossibility).** `tokio::time::interval` needs tokio's
  `time` feature (and `spawn_blocking` needs `rt`); `crates/app-model/Cargo.toml` enables
  only `features = ["sync"]` under `dep:tokio`, and §1 promises "no new features and no new
  production dependencies". WP8's gate ("both features") cannot build as specified. → **C10**.

### 3.3 §16 flags F1–F12 — verification

| Flag | Real? | Correctly scoped? | Quietly designed around elsewhere? |
|---|---|---|---|
| F1 finisher+polling surfaces absent | ✓ verified §3.1 | ✓ | No — WP0 sequenced first. Scope understated per F-2 (atomic activate+record restructuring), → C2 |
| F2 handle-less atomicity half-surface | ✓ | Partial — misses reentrancy: `finisher_sample_with_declared` invokes a host closure *while holding the query `Mutex`* (§8); a sampler that reads the same query deadlocks (std `Mutex` non-reentrant). Add precondition "declared sampler must not touch the query" | No |
| F3 same-store/one-coordinator unverifiable | ✓ (no store accessor on `LifecycleCoordinator`, fields private `lifecycle:649-654`) | ✓ | No — stated as host duty §1/§5.1. Design §5.1 says reads go "only through `L::transact`, never through a second store" — true as discipline, unenforceable as stated ✓ honest |
| F4 suspended-at-claim `InvalidTransition` | ✓ `lifecycle:1155-1160` | Partial — delegated limb omitted (suspension → `ClaimConflict` in claim_delegated final tx, `1795`); pre-check race (suspend between check and claim) unflagged | §6 pre-check is the stated mitigation ✓ not silent |
| F5 `expire_claims` count-only | ✓ `lifecycle:1479` | ✓ diff over `attempts()` is spec-named surface | No. Diff predicate (newly-`Interrupted` transitions only) must be stated → C3 |
| F6 VM `claim_instance` collision, no remedy | ✓ `lifecycle:679` format; spec admits deployment duty | ✓ (design refuses to invent constructor, §17 amendment path) | No. But §9 epoch-minting claim ("Never reused across process or VM restore") reintroduces the same residual unflagged for the *planner* epoch → C11 |
| F7 (a)(i) wire omission unenforceable | ✓ premise (`spine.rs:763`) | ✗ mitigation fictional (F-5): "design adds this check" at apply — no such check in §11, impossible location | **Yes** — F7's own mitigation sentence designs around the flag with a check that does not exist → C8 |
| F8 SQLite test-only (M7 pattern) | ✓ `rusqlite` dev-dep only; precedent adapters in `tests/common` | ✓ | No — §17 open point stated |
| F9 equal-state suppression | ✓ `query:685-687` | Partial — scoped suppression kinds conflated (F-2); seq semantics on suppressed activation unstated | No |
| F10 entitlement (a) no client surface | ✓ `server_truth` grant state is server receiver state; `snapshot`/`catch_up` Revoked observation exists server-side (`server_truth:1525-1548`) | ✓ | No — (b)-only + typed refusal ✓ |
| F11 `claim_attempt` accepts `Registered\|Waiting\|Eligible\|InProgress` | ✓ `lifecycle:1148-1154` | ✓ | No — duty 9/13 gating stated |
| F12 `recover()` decisions don't name attempts | ✓ returns `Vec<(String, RecoveryDecision)>` (`2784`) — work_ids yes, attempt_ids/flips no | ✓ diff mechanism performable | No — but duty 4 (in-process recover) lacks the same diff step engage step 2 has → C7 |

### 3.4 Flags the design needed and does not have (F13–F17)

- **F13 — Planner wiring surfaces undefined.** `Planner::new` is invoked (§§5.1/5.3/6) but
  never signatured; §1 fields list omits executors, `QueryProbe` registry, entitlement
  probe, clock, handle-currency probe, and every cadence/lease config the duties consume
  (`EngagementConfig { expire_interval_ms, min_arm_lease_ms, … }`, §5.3 — the ellipsis is
  load-bearing: token-poll interval, anchor cadence, orphan-scan cadence, observation
  interval, arm bounds, per-arm lease duration all live there). §16's "none is silently
  designed around" (§16 preamble) is falsified by this omission. → **C4/C12**.
- **F14 — Activation-record atomicity (vs F1's read-widening framing).** See F-2. WP0's
  true scope is an atomic check+swap+record restructure of `activate_pending*` preserving
  frozen dispatch semantics (suppressed-swap notification stays `None`). → **C2**.
- **F15 — Ledger-first ordering + slot reconciliation.** See F-4. Cross-store, the only
  sound order is reservation-before-claim in the plan store; slot occupancy must be
  recomputed from handed-store `attempts()` at engage step (6). Neither is flagged. → **C3**.
- **F16 — Composition/spine and M7 scope-lifecycle are not `Planner` dependencies.**
  `Planner<S, L>` (§1) cannot call `publication_allowed` (needs a `Composition`), cannot
  retract revoked content via M5 scope invalidation (§7.2 — no entry point), cannot sample
  per-query (b) activation records without host probe plumbing (§11), and nothing in the
  design calls frozen `open_scope` (`lifecycle:2013`) so `claim_attempt`'s
  `ScopeLifecycle::Active` check (`1184-1188`) rests on adapter defaults the port contract
  never specifies (precedent test adapters default `Active`, `tests/common:153-157` — a
  production adapter defaulting `Closed` would spuriously `ScopeClosing`-deny everything).
  → **C4**.
- **F17 — Deterministic work identity undefined.** `work_id`, source-event key format,
  `payload_ref`, `execution_scope`, `obligation_owner` values (§5.1 ellipsizes all of them)
  determine boot idempotence, dedupe, episode attribution, and scope-close matching.
  Frozen dedupe returns existing terminal works (`lifecycle:826-836`), so the choice is
  load-bearing and unflagged. → **C4**.

## 4. Job 3 — Internal consistency

Verdict: **holds-with-missing-condition.**

- **Boot order (§5.1 vs I10.1′/I10.2′): holds in core.** Host sequence advance→`begin_scope`→
  `engage` (re-register→`recover`→(0b)→(0a)→expiry→reconcile)→`bootstrap`→first `turn`
  matches spec boot order; claims structurally gated until `engage` completes ✓. Two
  deviations: (1) `register_critical_set` runs *after* `engage` (hence after `recover`)
  in §5.1's "exact order" host list, whereas I10.1′ lists critical-set registration/reload
  *before* re-registration→`recover` — benign for fresh `Registered` works, but the design
  claims exactness it does not have; (2) §5.2's closing paragraph states boot order
  "recover → (0b) → (0a) → expire/promote" while engage steps contain no `promote_retry_due`
  (first turn duty 1 does it) — harmless double-expire idempotence, sloppy text. → C7.
- **Turn order (§5.2 vs I5.4′): holds with one unstated side effect.** Spec fixes only the
  boot segment recover→(0)→(0a)→expire/promote; duty order promote→expire→finish→uncertain→
  tombstone→…→admission is compatible, and duty 4's in-turn `recover()` is correctly
  followed by tombstone re-check (duty 5) before claims (duty 13) ✓. Unstated: in-process
  `recover()` is *global* — it dispositions every non-terminal work (interrupting foreign
  live attempts, applying version policies, `lifecycle:2795-2824+`), not just the one
  `Waiting(UncertainOutcome)` work duty 4 names; consumption recording for attempts it
  interrupts in-loop is missing (engage step 2 has the diff; duty 4 does not). → C7.
- **Two-write fence numbering (§7.1 vs I4.3′): holds, confusingly.** Design steps 1–6 interleave
  sampling (2) and claim (3) between spec steps (1) fence and (2) record; the expiry-window
  paragraph is then labelled "(step 3)" after step 6. Text cross-labels are correct, but
  §18's "§7.1 steps 1–3" for I4.3′ invites misreading. Rename design steps 1a/1b… or label
  spec steps inline. → C7 (editorial).
- **Clock candidate formula (§9 vs I5.2′′): holds in core.** `candidate = m_c + clamp(wall_now
  − wall_of_that_stamp, 0, R_c)`; `virtual_now₀ = max(floor, min(candidate))`; floor-dominated
  = delay-only; deleted-construction avoidance ✓ all faithful. Deviations are the I5.2′′
  row's: `CriticalDeadline` in the candidate set, single-field election, unstated
  most-recent selection, invented floor check (`floor ≥ every stamp's m_c`) whose direction
  §17 admits is an open reading — the audit accepts the reading but it must be promoted from
  §17 open-point to a stated design decision with its VM-restore interaction (a torn restore
  with floor *older* than some `m_c` restarts classes ✓ catches one direction; floor newer
  than all stamps from a later timeline passes the check and only the negative-elapsed rule
  saves it). → C11.
- **(b) charge/release (§6/§11 vs I7.1′(b)/I3.1′): text holds, wiring fails.** Charging at
  engagement validated against G, release at host recording, exactly-once first-turn
  reconciliation — all restated correctly. But §5.2's "exhaustive duty list" contains no
  (b)-reconciliation duty, §5.1 step 7's first-turn list omits it, and the recording
  transaction has no signature (I7.1′(b) row). A duty list that is exhaustive except for the
  one duty this paragraph needs is an internal contradiction. → C7/C8.
- **Refusal surfaces (§10/§2): holds.** Registration refusal (`ScopeStringCollision`),
  switch-orchestration refusal (`BridgeError` before `begin_scope`, predecessor current),
  and activation-presentation refusal (predecessor preserved, latch unconsumed, no durable
  latch write) are three distinct surfaces with three distinct entry points, matching spec
  I10.3′'s three surfaces ✓ — the one place the design is *more* careful than a naive merge
  (same `BridgeError` enum reused across two entries is acceptable since entry points differ;
  the `&'static str` kind field is the only defect → C8).
- **Error taxonomy (§6 vs I3.4′): fails completeness.** Missing: `NotEligible` mapping,
  `InvalidTransition` fallback (terminal/anchor vs raced suspension must not both become
  `RuntimeSuspendedDenied`), delegated-shape mapping (frozen converts most delegated
  failures to `ClaimConflict`, `lifecycle:1699-1701,1847-1866`), and the promised
  `From<LifecycleError>` table (§3). Also §6 validation runs at `Planner::new` only —
  registrations added later via `register()` (incl. new (b) charges and probe costs) bypass
  G-revalidation, contradicting §6's own "validated at engagement" if engagement is meant
  to cover the declaration's lifetime. → C9.
- **Residual contradictions.** (i) §3 "no separate counter table to drift" vs §3 `counters()`
  (→ C3). (ii) §2 `class` vs `declared_class` duplication. (iii) §5.1 step 2 cross-ref to
  §5.3 for deferral that §5.3 does not contain (→ C7). (iv) §7.5 `FinisherSample` bare vs
  §8 `FinisherSample<T>` vs `FinishSample` (→ C1/C5). (v) §18 freeze recommendation ("Ready
  for implementation once reviewers accept §§2–3 signatures") overclaims: §§2–3 name types
  they do not define (Job 1). (vi) §9 `RestartPolicy` vs `RestartElection` naming (→ C11).

## 5. Jobs 4–5 — Architecture rules and sequence

### 5.1 Job 4: architecture rules — **holds-with-missing-condition**

- **crates/ carries no NSH knowledge: holds.** Types are generic vocabulary
  (`FetchIdentity`, `ScopeIdentity`, stamp sources); §15's grep gate ("`crates/` carries no
  NSH strings") mirrors M6/M7 evidence practice. No finding.
- **ext/ untouched: holds.** §1 + WP gates + `scripts/check-boundaries.sh` green condition.
  No finding.
- **Facade-only access: holds.** Every frozen surface the design consumes is `pub`:
  coordinator methods (`claim_attempt`, `finish_attempt_at`, `expire_claims`,
  `promote_retry_due`, `claim_delegated`, `sync_delegated`, `advance_validity_generation`,
  `restamp_validity`, `cancel_work`, `recover`, `runtime_state`), store-port `transact`
  reads, spine `publication_allowed`/getters, query handle methods. §8 correctly keeps
  `snapshot_scoped` crate-private and widens only through new handle methods (the planner
  is in-crate, so `pub(crate)` would technically be reachable — the design's refusal to use
  it for seq/token is correct since it carries neither). `validity_generation_of` is
  private (`lifecycle:2694`) and the design never assumes it ✓.
- **Feature gating / async necessity: holds-with-missing-condition.** Default-sync core is
  right and sufficient: frozen M1 loads are synchronous (`Query::execute` runs on the
  publisher thread, `query:25-27`), M7 is synchronous, so no async trait is needed anywhere
  in §§2–14 — the design correctly invents none. The single defect is §1's optional
  `async_driver.rs` (`tokio::time::interval` on a blocking thread): unbuildable under the
  admitted `tokio = { features = ["sync"] }` dependency (F-10). Either admit
  `time`+`rt` features (contradicting "no new production dependencies" — a spec-owner-visible
  change) or implement the driver as a std thread + condvar gated on `tokio-watch` (weird but
  dependency-free), or drop WP8's driver. → **C10**.
- **M7 store-port mirroring: holds, verified against precedent.** `LifecycleStore::transact`
  typed-closure rollback (`lifecycle:640-643`); `MemStore` clone-state tx under one lock
  (`tests/common:195-218`, mirrored by §3(i) `MemPlanTx`); SQLite adapter: per-transact
  connection, `BEGIN IMMEDIATE`, snapshot `load_tx` → closure → `writeback` → `COMMIT`,
  rollback on load failure with no writeback, fail-loud unknown-enum errors
  (`tests/common:782-816`, `279-373`), WAL + `synchronous=FULL` + `busy_timeout 10000`
  (`246-248`) — §3(ii) reproduces this faithfully, including the fail-loud contract.
  `rusqlite 0.32 bundled` dev-dependency-only matches `Cargo.toml` ✓ (F8). Two invented
  deviations, both minor: (a) `PlanTx` puts are unchecked upserts where frozen
  `replace_work` is generation-CAS (`lifecycle:610-614`) — safe only under the single-writer
  discipline §5.1 asserts but §3 cannot enforce (owner-epoch method missing, §3.1); state the
  single-writer precondition on the trait or add CAS to session/counter puts. (b) `BlobStore`
  (§4) has no M7 precedent — justified (spec names a distinct `session_blob` domain) but it
  is an invention to be owned as such, with the same snapshot-tx discipline applied in WP7.
  `put_counters` returning `()` while sibling puts return `Result<(),()>` (§3) is an
  inconsistency the WP1 implementer will trip on. → **C3/C5**.

### 5.2 Job 5: sequence WP0–WP8 and conformance tiers — **fails**

| WP | Independent-testability finding |
|---|---|
| WP0 (§8 surfaces) | Gate sound ("frozen query tests unchanged-green") but scope understated (F14): the atomic activate+record restructure can break frozen dispatch/seq semantics; gate must include the equal-state and scoped-suppression cases explicitly → C2 |
| WP1 (types/validation) | Blocked by undefined types (§2 Job 1: `SessionRecord`, `TriggerState`, `WaiterRecord`, `BudgetCounters`, `EpisodePolicy`, `RegistrationId`, `ArmContext`, erased `FinishSample`, `StampExpectation`, `CancelReason/Outcome`, `TurnReport`…). "Unit tests for every typed refusal" tests §2's incomplete refusal list → C5/C6 must land first |
| WP2 (mem adapters) | Independently testable ✓ (rollback/read-your-writes skeleton valid before planner exists) |
| WP3 (planner core) | **Gate unachievable as sequenced.** WP3 contents include turn duties 1–6/12–13 and §7.1 steps 1–6 with gate "core-tier suite (mem)" — but §15's core tier includes episodes+reconciliation and cancellation steps (1)–(3)+(0b), which are **WP4** contents, and every duty consumes virtual time from §9 clocks, also **WP4**. WP3 needs a clock trait + basic virtual advance and episode counters *before* its gate. Split WP4: clock trait/virtual-now + stamp writes + episode basic recording into WP1/WP3; re-anchoring/certain-election machinery stays WP4 → C12 |
| WP4 (clocks/episodes/cancel) | Contents right, position wrong (above). Cancellation (0b) is also needed by WP3 duty 5 |
| WP5 (sessions/blob) | Testable for no-mapping sessions ✓; mapped-session revalidation points belong to §12 probe (WP6) — WP5 gate "optional-tier session tests" must scope to no-mapping + fence legs, or probe stub port moves to WP1 types (it is a trait — it can) → C12 |
| WP6 (bridge/bootstrap/probe) | Contents right; missing the (b) recording-tx helper signature and first-turn duty wiring (C7/C8) — WP6 cannot implement §11 against §11 as written |
| WP7 (SQLite adapters) | Independently testable ✓. But §15 core tier claims "plan store in-memory + SQLite conformance (same suite, both adapters)" — core claim is therefore only *after* WP7, contradicting WP3's gate label. Relabel gates as milestone names, not tier claims → C12 |
| WP8 (duties 7–11, delegated, async driver) | Duty 7 (entitlement revalidation) duplicates WP6 "entitlement probe wiring" — split the ownership explicitly. Async driver unbuildable (F-10) → C10 |

**Spec items with no WP home** (each needs a named package): token re-baseline at engage
(WP3, with C7 step); slot reconciliation at engage (WP3/WP4, C3); (b) first-turn
reconciliation duty (WP6, C7); waiter attach/leave + recovery disposition (WP3, C4);
signal snapshots/gates-fresh probe (WP1 port + WP3 duty 12, C4); per-arm lease duration +
all cadence fields (WP1 config, C4); `open_scope` wiring (WP3 engage, C4/F16); claim-sample
re-sampling on adoption (WP3, C7); foreign-claim executor attribution binding (WP8 duty 9
needs the WP1 `executor_id` field, C13).

**Conformance tiers (§15) vs spec:** M7's contract defines core/optional/advanced tiers
(`client-lifecycle-contract.md` §16), but the M8 *spec* defines no tiers — every invariant
is normative. §15 silently converts bulk sessions, delegated shape, bootstrap (b),
handle-less streams, byte metering, token polling, anchor enumeration, entitlement (b),
periodic re-fire, and eviction veto into "Optional tier" and then freezes on "a core-tier
implementation passing §15" (§18). That is a scope decision the spec owner never took:
a core-tier claim must be labelled *delivery milestone, not spec conformance*, and §18
full-traceability remains the conformance bar. Test-matrix gaps even within the tiers:
no named tests for the re-anchor candidate/floor/clamp arithmetic, VM negative-elapsed
restart, refill-snapshot prospective amendment (I5.2′′); no malformed-SQLite fail-loud test
(M7 precedent has one, `lifecycle_sqlite.rs:233`); no two-planner owner-epoch test (the
mechanism §5.1 claims); no Invalidate-zombie test (I8.1′); no entitlement gain/loss or
rotation-not-loss test (I5.1′ — §18's "(probe tests §15 Q5/Q4 rows)" names tests that do
not exist, as with I7.1′′); no predecessor-publication test that would catch F-1;
`Degraded`-never-completes-(b) only implicitly covered. → **C12**.

## 6. Blocking corrections C1–C15 (exact replacement text)

Each correction names its home clause/section in `module8-implementation-design.md` and
gives replacement or additional text to insert verbatim (adapted only for §-reference
renumbering if the design edit shifts numbering). No correction reopens a settled spec
election; C1/C2/C3 restore spec mechanisms §7.5/§8/§13 dropped or misplaced. **No work
package starts until C1–C3, C6, C7 are applied; WP0 additionally waits on C2.**

### C1 — §7.5 evidence predicate: restore claim-sample attribution

**Home:** design §7.5, replace the paragraph beginning "Predicate (I1.2′′ exactly):" through
"…token-current at finish is the check that enforces it." with:

> Predicate (I1.2′′ exactly, all conjuncts required): let `cs` be the `ClaimSample` recorded
> durably at claim for this attempt, `fs` the finish-time atomic sample, `act` =
> `fs.activation`. Evidence holds iff: (1) `act.is_some()`; (2) `fs.state` is `Ready|Empty`
> with `refreshing == false`; (3) stamp equality — handle-presented: `fs.scope_generation`
> equals the current handle's M5 durable generation obtained from `HandleCurrencyProbe` at
> finish time; handle-less: the declared-source value sampled atomically in `fs` equals the
> durable `LatchStamp.stamp` for this registration (never a value sampled at finish time —
> an expectation derived from the finish sample itself is vacuous and forbidden);
> (4) `act.seq == fs.seq`; (5) `act.seq >= cs.seq_at_claim`; (6) `act.token == fs.current_token`
> (token still current at the finish-time re-check); (7) `act.token != cs.token_at_claim`
> (excludes predecessor publication: a predecessor activation's token is ≤ the generation
> sampled at claim, and equals it when nothing has bumped since; this attempt's own load
> bumps the generation at least once before activation — `compute_next` +1, `refresh()`
> begin+compute +2 — so its activation token is strictly greater).
> `FinishCtx` gains `pub session: Option<SessionFinishView>` (session id + state) for the
> bulk alternative: `session.state == Complete` after whole-payload verification,
> evaluated instead of conjuncts (1),(4)–(7) for bulk arms.
> Stated limitation (spec I1.1′): conjuncts (1)–(7) exclude predecessor publication and
> superseded activations; a *successor* foreign publication after this attempt's activation
> satisfies (1)–(7) and is excluded only by the sole-claimer precondition plus the duty-10
> violation refusal (evidence refused for that query until a planner fetch supersedes),
> not by this predicate alone. The finisher sample is taken by the finisher's caller
> immediately before the `finish_attempt_at` call with no intervening planner operation.

### C2 — §8 activation-record plumbing and F9 semantics

**Home:** design §8, replace the paragraph beginning "Internal change required:" with:

> Internal change required: `activate_pending` and `activate_pending_scoped` must record the
> activation **in the same lock acquisition that performs the token check and the swap**
> (today the token is checked under one lock and `swap_in` re-locks without it,
> `query:647-654`): carry the consumed pending token into the swap helper and, under that
> one lock, set `ObsInner::last_activation = Some(ActivationRecord { token, seq, scope_generation })`
> where `seq` is the `seq_counter` value assigned by this swap, or the unchanged
> `latest_seq` when the swap is suppressed as equal-state. Scope-suppressed activations
> (`swap_in_scoped` expected-generation mismatch) must **not** record an activation.
> `swap_and_notify` paths (`begin_refresh`, `fail_refresh_inner`) must **not** record
> activations — they are not pending activations. `reset_to_initial_deferred` clears
> `last_activation`. Frozen dispatch semantics are unchanged: suppressed swaps still return
> `None` and notify nobody; only the bookkeeping record moves. This is a restructuring of
> the activate paths, not a pure read-widening; WP0's gate must include tests for
> equal-state activation, scope-suppressed activation, refresh()-path activation
> (token = reload's compute token), and reset clearing.
> Note the interaction with C1 conjunct (7): an equal-state activation records the
> *activating actor's* token with an unchanged seq; sole-claimer + duty-10 refusal, not
> the record alone, exclude a foreign identical-data reload.

And amend F9 (§16) to: "…recorded on equal-state activation with `seq` = unchanged
`latest_seq` (see §8); scope-stale suppressions record nothing."

### C3 — §13 ledger-first ordering, §3 slot/attempt ledgers, engage slot reconciliation

**Home 1:** design §13, replace "Works-per-episode ledger entries are created in the same
transaction that first claims a work for the episode (including the (b)→ordinary re-drive,
§11)." with:

> Works-per-episode ledger entries are **reserved before the claim**: the §7.1 step-(1)
> fence transaction also writes `(work_id, episode_pointer)` for the work about to be
> claimed and the attempt id chosen for it. (No single transaction spans the two stores —
> U8 — so reservation-first is the only crash-safe order: a crash after reservation but
> before `claim_attempt` leaves a ledger entry with no attempts, which reconciliation
> counts as zero history; a crash after the claim always finds its ledger entry.) The
> (b)→ordinary re-drive (§11) likewise writes its ledger entry in the plan-store
> transaction that reuses the episode pointer, before `register_work` creates the work.

**Home 2:** design §3 — delete the comment "slot accounting is derived-in-tx from the above
at commit time (§6); no separate counter table to drift" and the claim in §3 prose that
slots need no table; add to `PlanTx`:

> ```rust
> fn attempt_ledger(&self) -> Vec<AttemptLedgerEntry>; // (attempt_id, work_id, consumed: bool)
> fn put_attempt_ledger(&mut self, e: &AttemptLedgerEntry) -> Result<(), ()>;
> fn claim_owner_epoch(&mut self) -> Result<u64, ()>; // §5.1: claimed in engage's first tx
> ```
> Slot/byte/episode counters are persisted (`counters()`/`put_counters()`) and reconciled,
> never derived across stores. `consumed` in the attempt ledger is the exactly-once record
> shared by duties 2/3/4 and §13 reconciliation.

**Home 3:** design §5.1 engage step 6, append: "Before episode reconciliation, recompute
live slot occupancy from handed-store `attempts()` (outcome `None`, over ledger works) and
rewrite `BudgetCounters` slot fields in one plan transaction; persisted counters that
disagree are corrected to the recomputed occupancy (a crash between slot increment and
claim/ledger reservation is the only divergence source, and reservation-first bounds it to
zero live attempts)."

### C4 — Planner wiring: constructor, config, waiter/eviction/register APIs, deterministic identity, scope opening

**Home:** design §1 (Generics paragraph) — replace it with:

> ```rust
> pub struct PlannerConfig {
>     pub engagement: EngagementConfig,           // §5.3 cadences, complete field list below
>     pub clock: Arc<dyn Clock>,                  // §9
>     pub load_executor: Option<Arc<dyn LoadExecutor>>,
>     pub transfer_executor: Option<Arc<dyn TransferExecutor>>,
>     pub query_probes: Vec<(FetchIdentity, Arc<dyn QueryProbe>)>, // §8, one per data identity
>     pub entitlement_probe: Option<Arc<dyn EntitlementProbe>>,   // §12; None => typed refusals
>     pub handle_currency: Option<Arc<dyn HandleCurrencyProbe>>, // §10, defined in bridge.rs
>     pub signal_probe: Option<Arc<dyn SignalProbe>>,             // gates-fresh snapshots (§6)
> }
> pub struct EngagementConfig {
>     pub expire_interval_ms: i64, pub min_arm_lease_ms: i64,
>     pub token_poll_interval_ms: i64,       // I1.1′ duty 10
>     pub anchor_enumeration_interval_ms: i64, // I1.1′ duty 11
>     pub orphan_scan_interval_ms: i64,      // I4.3′ duty 8
>     pub finish_observation_interval_ms: i64, // I8.2′ step (3) declared max interval
>     pub arm_lease_ms: [i64; 4],            // per FetchClass; claim lease = virtual_now + this
>     pub arm_policy: ArmPolicy,             // duty 14 per-turn bound (type in §7.2/§7.4)
> }
> impl<S: PlanStore, L: LifecycleStore> Planner<S, L> {
>     pub fn new(coordinator: Arc<LifecycleCoordinator<L>>, plan_store: Arc<S>,
>                lifecycle_store: Arc<L>, config: PlannerConfig)
>         -> Result<Self, PlanError>; // runs §6 budget validation incl. probe-cost bound
> }
> ```
> Host duties (stated, frozen code cannot check — F3): `lifecycle_store` is the *same*
> instance the coordinator wraps; executors/probes/clock are the deployment's single set.
> At `engage`, for every handle-presented namespace engaged, the planner calls
> `coordinator.open_scope(namespace)` before any claim (frozen `claim_attempt` rejects
> non-`Active` execution/obligation/validity scopes; adapter defaults are not relied on).

**Home:** design §2 (new subsections) — add:

> **Deterministic work identity.** For ordinary registrations the planner mints
> `work_id = format!("fetch:{}:{}:{}", scope_key, data_key, episode_nonce)` and
> `source_event = SourceEventKey::new("fetch_orchestration", format!("{scope_key}|{data_key}|{freshness}|{episode_nonce}"))`
> where `scope_key` is `identity.validity_scope()`. `payload_ref` = the same work_id;
> `execution_scope` = `None`; `obligation_owner` = `identity.validity_scope()` (so
> scope-close policies key on the validity string; `open_scope` duty above applies).
> Boot re-registration reuses both ids verbatim: frozen dedupe returns the existing work
> (created=false); if that work is terminal the episode is complete — the planner records
> terminality and does **not** attach (I6.1′); a fresh fetch mints a new episode nonce.
> `RegistrationId` is a newtype over `String` = the episode-scoped registration key
> `(FetchIdentity, episode_nonce)` rendered canonically; every API taking `RegistrationId`
> resolves through it, never through a bare work_id.
>
> **Waiter API.** `pub fn attach_waiter(&self, reg: &RegistrationId, waiter: WaiterRecord) -> Result<(), PlanError>`
> and `pub fn leave_waiter(&self, reg: &RegistrationId, waiter: &WaiterId) -> Result<(), PlanError>`,
> each performing the §6 same-transaction reclassification. Recovery disposition (I6.2′):
> at engage step (6b), for every non-terminal ordinary execution, if its durable waiter set
> is empty it is paused/cancelled via the §14 tombstone path (session → `Paused` where a
> session exists, else `cancel_work` after tombstone) **without** episode consumption and
> without recording abandonment; ephemeral-class executions follow the same rule treated
> as expected recovery. Executions with durable waiters resume normally.
>
> **Eviction API.** `pub fn evict(&self, session_id: &str, pinned: &dyn Fn() -> PinnedSet) -> Result<EvictOutcome, PlanError>`
> — the delete-time veto is `pinned()` invoked *inside* the eviction plan/blob transaction
> sequence (blob delete then session record update), fenced by `session_generation`;
> `PinnedSet` is a host-supplied snapshot type defined here (set of session ids). Raw
> `BlobTx` handles are never exposed to executors (see C5 `ArmContext`).
>
> **Local-baseline / migration declarations (I1.4′).** `PlannerConfig` gains
> `declared_local_baseline: Vec<FetchIdentity>` — host-declared local-store-only reads
> whose load-generation bumps are expected (duty 10 re-baselines them at engage and on
> scope transitions). Any other host remote refresh/reconnect site for a registered key is
> an I1.1′ violation by detection; there is no undeclared retained fetch decision.

### C5 — Define the record types §§2–3 name but never define

**Home:** design §2 (core types) — add the following definitions (fields are normative for
WP1; adapters persist exactly these):

> ```rust
> pub struct SessionRecord {
>     pub session_id: String, pub identity: FetchIdentity, pub target_id: TargetId,
>     pub binding: ManifestBinding,            // entitlement binding snapshot at create (I4.2′)
>     pub state: SessionState,                 // Queued/Active/Paused/Verifying/Complete/Failed/Abandoned/Revoked
>     pub session_generation: u64,             // bumped by step (1) and by revocation (I4.3′)
>     pub recorded_attempt_generation: u64,    // sentinel = u64::MAX between steps (1) and (2)
>     pub manifest: Option<Manifest>, pub committed_chunks: Vec<ChunkMeta>,
>     pub committed_bytes: u64, pub charged_bytes: u64,
> }
> pub struct TriggerState { pub identity: FetchIdentity, pub spec_index: usize,
>     pub fired_at_virtual_ms: Option<i64>, pub ttl_expires_virtual_ms: Option<i64>,
>     pub latch: Option<LatchStamp>, pub consumed: bool }
> pub struct WaiterRecord { pub waiter_id: WaiterId, pub identity: FetchIdentity,
>     pub class: FetchClass, pub durability_durable: bool /* per I6.2′ table by class */ }
> pub struct BudgetCounters { pub slots_in_use: [u32; 4], pub byte_spent: [u64; 4],
>     pub byte_refill_credit_ms: [i64; 4], pub episode_plan_count: Vec<(EpisodeKey, u64)>,
>     pub episode_b_count: Vec<(EpisodeKey, u64)>, pub small_fetch_spent_bytes: u64,
>     pub small_fetch_window_start_virtual_ms: i64 }
> pub struct Tombstone { pub key: TombstoneKey /* RegistrationId | WorkId(occurrence) */,
>     pub reason: CancelReason, pub recorded_at_virtual_ms: i64 }
> pub struct WorksLedgerEntry { pub work_id: String, pub episode: EpisodeKey }
> pub struct AttemptLedgerEntry { pub attempt_id: String, pub work_id: String, pub consumed: bool }
> pub struct NoMappingDecl { pub scope_string: String, pub subset: String, pub recorded_at_virtual_ms: i64 }
> pub struct ViolationRecord { pub kind: ViolationKind, pub identity: Option<FetchIdentity>,
>     pub detail: String, pub recorded_at_virtual_ms: i64 }
> pub struct BootstrapRecording { pub registration_id: String, pub outcome: BootstrapOutcome,
>     pub evidence_seq: Option<u64>, pub recorded_cancelled: bool }
> pub struct TokenSample { pub identity: FetchIdentity, pub token: u64, pub sampled_at_virtual_ms: i64 }
> pub struct BootstrapRegistration { /* RegistrationRecord fields minus definition/work_id,
>     plus: charges: u32, deadline_ms: Option<i64> — all fields listed in §2 by reuse */ }
> pub enum EpisodePolicy { /* per-registration, recorded durable */
>     pub max_attempts: u32,                    // per class ceiling applied by default if None at reg
>     pub uncertain_disposition: UncertainDisposition, // RecoverSafeRetry | PlannerTerminalize
>     pub redrive_b_on_failure: bool,           // I7.1′(b)(ii)
>     pub periodic_refire_episode: PeriodicEpisodeRule, // NewEpisodePerRefire | SameEpisodeUntilExhausted
> }
> pub struct TargetId(pub String); pub struct ManifestBinding { pub scope_string: String, pub revision: i64 }
> pub struct SignalSnapshot { pub value: SignalValue, pub monotonic_stamp_ms: i64 } // I5.2′; SignalValue = Unmetered | Metered | StorageFreeBytes(u64)
> pub trait SignalProbe: Send + Sync { fn snapshot(&self) -> SignalSnapshot; }
> pub enum Floor { Slot(u32), ByteShare(u64) }
> pub struct ReservedFloors { pub critical: u32, pub foreground: u32 }
> pub struct Allowance { pub bytes_per_window: u64, pub window_ms: i64 }
> pub struct ProbeCost { pub max_probe_calls_per_turn: u32, pub cost_units_per_call: u64 }
> pub enum FinisherKind { Planner, HostExecutor }
> pub enum CancelReason { WaiterClose, Supersede, ScopeClose, HostAbandonment, Revocation, PlannerTerminalize, WaitExpired }
> pub enum CancelOutcome { Tombstoned, AlreadyTerminal, BootstrapInFlight, AlreadyRecorded }
> pub struct TurnReport { pub terminalized_wait_expired: Vec<RegistrationId>, pub violations_recorded: usize }
> pub struct EngagementReport { pub reregistered: usize, pub tombstones_discharged: usize,
>     pub interrupted_consumed: usize, pub slots_recomputed: u32 }
> pub struct ActivationDecision { pub accepted: bool, pub latch_stamp: Option<LatchStamp> }
> pub struct ArmContext { pub arm: ArmRef, pub session_id: Option<String>, pub session_generation: u64,
>     pub virtual_now_ms: i64, pub cancellation_message: String,
>     pub commit: Arc<dyn Fn(ChunkCommit) -> Result<(), PlanError> + Send + Sync> } // planner-side §4 commit; never raw stores
> pub struct FinishSample { pub status_ready_or_empty: bool, pub refreshing: bool,
>     pub scope_generation: u64, pub declared_stamp: Option<u64>, pub seq: u64,
>     pub current_token: u64, pub activation: Option<ActivationRecord> } // erased FinisherSample<T> (§8)
> ```
> `EpisodeKey { identity: FetchIdentity, nonce: u64 }`. `PlanTx` gains
> `fn endpoint_declaration(&self) -> Option<EndpointDeclaration>` /
> `fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()>` and
> `fn restart_elections(&self) -> Vec<(StampClass, RestartElection)>` (C11); all `put_*`
> return `Result<(), ()>` uniformly (`put_counters` included).

### C6 — §2 registration validation: complete the refusal list

**Home:** design §2, replace the "Validation at `Planner::register`" paragraph with:

> Validation at `Planner::register` (typed `PlanError`, never silent): `definition.periodic.is_some()`
> → `PeriodicForbidden`; `definition.durability == Ephemeral` → `EphemeralForbidden`;
> `definition.durability == Recoverable` → `RecoverableForbidden` (spec admits only
> `DurableObligation`, or `Persisted` whose stated re-declaration step is §5.1 step 1);
> `!definition.dependencies.is_empty()` → `DependenciesForbidden` (planner graph lives in
> `depends_on` only, I1.3′); `definition.uncertain_outcome != SafeRetry` →
> `UncertainOutcomeForbidden` (I10.2′(3): WaitForEvidence park explicitly avoided);
> `!definition.require_completion_evidence` → `EvidenceNotRequired` (frozen finish would
> resolve Succeeded without I1.2′′ evidence, `lifecycle:1439`); shape/delegation consistency —
> `Ordinary` with `delegated_module.is_some()`, or `Delegated` with
> `delegated_module.is_none() || !recovery_by_module` → `ShapeDefinitionMismatch`;
> `validity_scope.is_none()` → `ValidityScopeRequired`; cross-kind string collision →
> `ScopeStringCollision`; handle-less with `!sampleable_atomically` →
> `StampSourceNotSampleable`; entitlement trigger or mapped binding with no probe wired →
> `EntitlementSurfaceUnavailable`; graph cycle over `depends_on` → `GraphCycle`;
> registration-after-bootstrap-start for a bootstrap-covered key → `BootstrapAlreadyStarted`
> (new variant; covered-key set from `EndpointDeclaration.bootstrap_sections`, C8);
> duplicate active identity under a different episode pointer while a non-terminal episode
> exists → `DuplicateRegistration`. Budget revalidation (G, per-class caps, (b) charges,
> probe-cost bound) re-runs on every `register()` that adds charges, not only at `new`.
> `RegistrationRecord.class` is deleted; `declared_class` is the sole declared class.

### C7 — §5.1 engage repairs, §7.1 sessionless sequence, duty-4/5.2 wiring

**Home 1:** design §5.1 step 1 — replace "A version mismatch follows the definition's
declared `version_mismatch` policy explicitly (I10.1′) — the planner surfaces
`LifecycleError` from re-registration typed, never silently migrates." with:

> `register_definition` is infallible (frozen, `lifecycle:751`); there is no error to
> surface here. Version currency is enforced by frozen code afterwards: works whose
> durable `definition_version` differs from the re-registered definition are dispositioned
> by `recover()` under the *current* definition's declared `version_mismatch` policy
> (explicit-policy migration under `MigrateToCurrent` is spec-sanctioned; planner-driven
> silent migration is not), and claim/finish against a never-re-registered definition
> fails typed `UnknownDefinition`, which the planner surfaces via `PlanError::from`.
> Boot re-registration returns `created=false` for existing works (incl. terminal ones):
> terminal ⇒ episode complete (C4), never an attach.

**Home 2:** design §5.1 step 2 — replace the parenthetical with:

> `recover()` is refused by frozen M7 while `Suspended|Terminated` (`lifecycle:2785`;
> `Created` is accepted, so `runtime_started` is a host precondition, not a frozen gate).
> If refused, `engage` returns `Err(PlanError::RuntimeSuspended)` (new variant, mapped per
> C9) **before** steps 3–7 and the host must not call `bootstrap()`; engagement is retried
> after resume. No partial discharge is claimed across a suspended boot.

**Home 3:** design §5.1 — insert new steps 6b/6c after step 6:

> 6b. **Slot + token re-baseline.** Recompute slot occupancy (C3) and re-baseline every
> registered query's `TokenSample` to `QueryProbe::current_token()` (scoped resets and
> local-baseline epochs inside host-called `begin_scope`/`bootstrap` are expected bumps,
> I1.1′ — re-baselining at engage is what makes them attributable-expected rather than
> violations). 6c. **Waiter-set recovery disposition** (C4).

**Home 4:** design §5.2 — (a) change signature to `pub fn turn(&self) -> Result<TurnReport, PlanError>`
reading virtual now from the §9 `Clock` (wall time enters only via the clock's pairs;
`turn(wall_now_ms)` is deleted to prevent domain mixing). (b) duty 4 gains: "…then record
episode consumption + slot release for every attempt this `recover()` flipped to
`Interrupted` (same before/after diff as engage step 2, recorded via the attempt ledger,
exactly once); terminalize-per-policy means: write tombstone (C15/§14 step 1) then
`cancel_work` in duty 5's reconciliation." (c) add duty 3b: "**(b) first-turn reconciliation:**
for each bootstrap registration with a recorded outcome, confirm charge released (never
re-apply); for each with no recording (crash before host recording consumed nothing —
release its engagement charge exactly once here)." (d) renumber design §7.1 steps with spec
step labels inline: "spec step (1)" at design step 1, "spec step (2)" at design step 4,
"spec step (3) expiry window" heading retained.

**Home 5:** design §7.1 — insert before the numbered sequence:

> **Sessionless ordinary arms** (query loads) run steps 2(sample/record)–3(claim)–5(hand-off)–6(finish)
> only, plus the C1 finisher gate: there is no session record, so spec steps (1)/(2) session
> writes do not apply; fencing is C1 token-current + M7 finish fence + I6.3′
> cancel→await-finish→register (no session-store commit check is claimed for query swaps).
> Design steps 1–2(session) apply to bulk arms only.
> **Claimed-but-unrecorded adoption** additionally re-samples `ClaimSample` via
> `QueryProbe` at adoption (still pre-handoff; the C1 `!= token_at_claim` relation holds
> because the arm's load has not activated) and records it in the step-(2) transaction.

### C8 — Identity/currency tuples, entitlement binding, bootstrap elections and guard

**Home 1:** design §2 — replace `ScopeIdentity::Handle` and `LatchStamp` with:

> ```rust
> pub enum ScopeIdentity {
>     Handle { namespace: String }, // generation+epoch are engagement state, not identity:
>                                  // captured from the ScopeHandle at engage() and stored
>                                  // in LatchStamp / HandleCurrencyProbe checks (below)
>     HandleLess { identity: String, family: String, stamp_source: StampSourceDecl },
> }
> pub struct LatchStamp {
>     pub scope_string: String,
>     /// Handle-presented: (durable_generation, owner_epoch) of the firing handle.
>     /// Handle-less: (declared stamp value, 0).
>     pub generation: u64, pub owner_epoch: u64,
>     pub stamp: u64, // atomic declared-source value for handle-less; == generation for handles
> }
> ```
> Latch equality is full-tuple equality (I5.3′: new handle = new generation **or** new
> owner_epoch at the same generation — adoption under a fresh `Composition` instance
> re-fires only if the tuple differs; same instance re-engagement never re-fires).

**Home 2:** design §2 `EntitlementBinding::Mapped` — replace `record_scope: RecordScope`
with `record_namespace: String` and add: "the `RecordScope` generation is resolved at probe
time from the current handle (`handle.record_scope()`); a durable binding never freezes a
generation (rotation is translated through the subset map, I5.1′)."

**Home 3:** design §11 — (a) `BootstrapElection` gains
`SpineFilter` variant: "`SpineFilter` — (a)(ii), admitted M5 change; until a spine filter
surface exists, registering a critical key under it is refused typed
`EntitlementSurfaceUnavailable`-style as `BootstrapSpineFilterUnavailable` (never silent
fallback to (a)(i))." (b) `EndpointDeclaration` gains `pub bootstrap_sections: Vec<String>`
(covered-key determination for C6's `BootstrapAlreadyStarted`) and `bridge_error_kind:
String` (not `&'static str`). (c) delete §5.1's "records outcome inside" comment; replace
with "host records outcome after `bootstrap()` returns, before first `turn()` (§11)".

**Home 4:** design §11 (b) — replace `BootstrapFinisherHost` trait block with:

> ```rust
> impl<S: PlanStore, L: LifecycleStore> Planner<S, L> {
>     /// Host finisher entry: ONE plan-store transaction keyed by registration id —
>     /// writes BootstrapRecording, increments b_count on failure, releases the (b)
>     /// slot charge, records Cancelled (never completion) if a tombstone exists.
>     /// Second call for the same id => AlreadyRecorded (never rewrites).
>     pub fn record_bootstrap_outcome(&self, reg_id: &RegistrationId,
>         outcome: BootstrapOutcome, evidence: Option<FinishSample>)
>         -> Result<BootstrapRecordOutcome, PlanError>;
> }
> ```
> `evidence` is the post-return `QueryProbe::sample_at_finish` for the registration's
> query (I7.1′′ epoch activation); required iff `outcome == Ready`, ignored otherwise.
> The boot sequence is the only writer window: host calls this between `bootstrap()`
> return and first `turn()`; `turn()` refuses `NotEngaged` until `engage()` completes and
> duty 3b (C7) reconciles afterwards. The window guard is **default-deny**: the planner
> starts each engagement in-window-closed=false; `begin_bootstrap_window()` must be called
> by the host before `bootstrap()` (it also writes critical-deadline stamps at the current
> virtual time, I7.3′) — `cancel_bootstrap_registration` outside a begun window and before
> recording writes the tombstone immediately; inside the window it returns
> `BootstrapInFlight`. A host that never calls `begin` gets pre-bootstrap cancellation
> semantics, which is the spec's writer election — never an in-flight tombstone.

**Home 5:** design §11 (a)(i) + F7 — replace F7's mitigation sentence in §16 with:
"Detection is host-side only: the host's `fetch_remote` closure inspects its snapshot
before returning it and a planner-registered section present there is a host-declared
violation it must drop before return (post-return it is already applied by the frozen
spine and cannot be un-applied in-crate; the planner's only recourse is the I6.3′/I10.3′
data disposition). No planner apply-check is claimed." And §5.2 duty 13 gains:
"claims for bootstrap-covered keys are gated by `ClaimWindowRule`: `WaitForReturn` defers
admission for covered keys while the §11 window is open; `ResampleAfterReturn` admits but
C1's finish-time re-check (conjuncts 4–7) is the post-return resample."

### C9 — §6 taxonomy completion, floor/max-wait mechanisms, budget revalidation

**Home 1:** design §6 — append to the denial table and text:

> Additional frozen outcomes, mapped in `From<LifecycleError>`: `NotEligible(_)` at claim
> → `ClaimDeniedNotEligible` (no reservation held, no budget — planner pre-gates in duties
> 1/4/12 make this unreachable in-process; if reached via foreign state change it is still
> a denial, never a failure); `InvalidTransition` at claim → classify by gated re-check:
> if `runtime_state()` is now `Suspended|Terminated` → `RuntimeSuspendedDenied`, else
> `ClaimDeniedInvalidTransition` (terminal/anchor — record violation, never budget).
> Delegated claims (`claim_delegated`): frozen final-tx conversions apply — scope/validity/
> suspension failures surface as `ClaimConflict` there, so the planner pre-checks
> `runtime_state()` + handle currency **before** `claim_delegated` and maps its
> `ClaimConflict` to `ClaimConflictDenied` only when those pre-checks pass; document that
> delegated denial classification is therefore coarser than ordinary (frozen surface).
> Full `LifecycleError -> AdmissionDenial` table lives in §6 and is exhaustive over the
> frozen enum (`lifecycle:337-353`).

**Home 2:** design §6 floors paragraph — append:

> Byte-share floors are enforced in tokens: a class with `ByteShare(b)` holds a reserved
> byte-token sub-bucket of `b` bytes/window inside the class bucket; admission for that
> class may spend reserved sub-bucket bytes even when the shared bucket is empty.
> Max-wait terminalization: tombstone (§14 step 1, reason `WaitExpired`) → `cancel_work`
> if no live attempt (the only max-wait case: waiting registrations are never in-flight)
> → episode terminalized, outcome surfaced in `TurnReport::terminalized_wait_expired`.
> Slot-floor classes admit on max-wait expiry by consuming the floor slot ahead of
> lower classes (floors, not aging, bound the wait — I2.4′).

**Home 3:** design §6 validation — replace "Evaluated at `Planner::new` (**engagement**)."
with: "Evaluated at `Planner::new` and re-run on every `register()`/`record_bootstrap_outcome`
that changes charges: `G ≥ reserved_critical + reserved_foreground`; `Σ(b) charges +
reserved ≤ G` and per-class caps where declared; `probe_cost_bound` counted against G as
`cost_units_per_call × max_probe_calls_per_turn × turns_per_window` (window = engagement
declaration). Violation → typed `BudgetInvalid`, registration refused, never degraded."

### C10 — §1 async driver feature correction

**Home:** design §1 feature-gating paragraph — replace the `async_driver.rs` sentences with:

> The existing `tokio-watch` feature (`dep:tokio`, `sync` only) gates one optional file,
> `async_driver.rs`: a `std::thread` + `std::sync::Condvar` driver (no tokio `time`/`rt`
> features are admitted — `tokio::time::interval` would require them and is **not** used)
> that waits on a planner wakeup channel and calls `Planner::turn` on that thread,
> forwarding `request_cancellation` wakeups. It is additive convenience, never required
> for conformance; the sync `turn()` is the semantics. WP8's gate is
> `--features tokio-watch` compiling with the dependency set as admitted in §1.

### C11 — §9 clocks: per-class election durability, candidate set, epoch claim

**Home:** design §9 — (a) replace `ClockDecl { restart_policy: RestartPolicy }` with:

> ```rust
> pub struct ClockDecl {
>     pub initial_virtual_origin_ms: i64,
>     /// Per-class election, persisted at first engagement (PlanTx.restart_elections, C5)
>     /// and immutable thereafter for outstanding stamps; a deployment changing an
>     /// election must do so only when no stamp of that class is outstanding.
>     pub elections: Vec<(StampClass, RestartElection)>, // TriggerTtl + Refill only
> }
> ```
> `StampClass::CriticalDeadline` is **removed**: critical deadlines (I7.3′) are planner
> timers over the virtual domain and are not electing-(i) stamp classes; they contribute
> no re-anchoring candidate (spec I5.2′′ (a) classes are trigger TTLs + refill only).
> Deadline expiry across restart is presentation recomputation from the re-anchored
> virtual now, stated in §11. `StampRecord` gains `pub election: RestartElection`.
> Most-recent stamp per class = max `virtual_ms`, tie-break max `wall_ms`; its
> `(virtual_ms, wall_ms, remaining_ms)` triple is taken atomically from that one record.

(b) replace "Never reused across process or VM restore." (epoch minting bullet) with:
"Within one plan-store lifetime the persisted counter prevents reuse even under repeated
pid/seq/nanos. Across a VM restore that rolls the store back together with the counter,
reuse is possible in exactly the F6 shape; deployments restoring VM snapshots must treat
clock-epoch identity as rolled back with the store (classes restart per the VM-restore
rule below) — this residual is flagged here rather than claimed away."

(c) promote the floor check from §17 open point into §9 text: "Floor validation (design
decision): `floor` is valid iff a `last_virtual_ms` record exists and
`floor ≥ max m_c` over all durable stamps. Torn-restore direction caught: stamps newer
than the floor. Opposite direction (floor newer than all stamps, from a later timeline)
is caught by the negative-elapsed rule: any class whose selected stamp has
`wall_now < stamp.wall_ms` restarts under (ii)."

### C12 — §15 tiers/tests and §17 resequencing

**Home 1:** design §15 — insert before the tier list:

> Tiers below are **delivery milestones**, not spec conformance: the M8 spec defines no
> tiers and every invariant in `module8-invariant-specification.md` is normative. A
> milestone claim ("core tier passing") must never be stated as spec conformance; full
> §18 traceability at full strength is the conformance bar. Milestone contents are
> re-scoped accordingly (core = WP0–WP4+WP7 mem/SQLite ordinary path only).

Add to the test matrix (names normative): Q5 `reanchor_candidate_min_clamp_and_floor_delay_only`,
`vm_negative_elapsed_restarts_class`, `refill_snapshot_amendment_prospective`,
`epoch_id_monotonic_within_store`; Q3 `malformed_planstore_row_fails_loud_no_writeback`
(SQLite, both adapters); Q10 `second_planner_engagement_fenced_by_owner_epoch`;
Q8/Q10 `invalidate_scope_zombie_expire_before_unblock`; Q5/Q4 `entitlement_gain_loss_fires_and_rotation_is_not_loss`;
Q1 `finisher_rejects_predecessor_activation_token_at_claim`;
Q7 `bootstrap_b_degraded_never_completes`; Q7 `window_claim_rule_wait_for_return_defers`.

**Home 2:** design §17 — replace WP3/WP4 rows with:

> | WP3 | Clock trait + virtual-now advance + stamp writes (§9 subset), planner core ordinary path (§5.1 engage incl. C3/C7 steps, §5.2 duties 1–6/12–13, §7.1 sessionless + session arms steps, finisher §7.5/C1) with fake executor/probe/clock | core-path suite (mem): ordinary loads, evidence, classes/budgets, episodes basic recording |
> | WP4 | Clocks remainder (§9: re-anchor/restart, epoch minting) + episodes reconciliation (§13/C3) + cancellation (§14 incl. (0b), C15) | clock/episode/cancel tests §15 |

And WP5 gate scoped to "no-mapping session tests + fence legs (mapped-session legs land WP6)";
WP8 duty 7 ownership noted as "WP6 wires the probe port; WP8 lands duty-7 revalidation
cadence"; WP3/WP6/WP8 rows gain the no-home items enumerated in audit §5.2 (token
re-baseline, slot reconciliation, waiter disposition, signal probe, open_scope, cadence
fields) as explicit contents.

### C13 — Attribution binding, fence-rejection observability, executor token contract, arm-bound wording

**Home 1:** design §2 `RegistrationRecord` — add field
`pub executor_id: Option<String>` (executor binding for duty-9 attribution; `None` = any
planner-configured executor of the matching shape). Design §5.2 duty 9 — replace
"attempt `executor_id` ≠ planner's executor id" with: "attempt `executor_id` ≠ the
registration's `executor_id` (when bound) and not in the planner-configured executor id set
for that shape → violation; an unbound registration claimed by a configured executor id is
attributable to the planner only via the executor's report channel, and foreign use of the
same executor id string is undetectable — stated limitation, same class as I3.3′ honesty."

**Home 2:** design §13 table limb (c) — replace actor cell with:

> Finish-time fence rejections: recorded **by the finisher's caller** in the plan-store tx
> immediately after `finish_attempt_at` returns `StaleValidity|StaleData|StaleExecutor`
> (attempt-ledger `consumed=true`, episode +1, bytes already charged stay charged);
> planner-observed lease expiries: planner loop duty 2 records `Interrupted` likewise.
> The two limbs are mutually exclusive per attempt (ledger flag), so a fence-rejected
> attempt later expiring is counted once, at the fence rejection. Anchor attribution:
> planner loop per I9.1′ for the expiry limb; finisher caller for the rejection limb
> (spec actor naming preserved in effect, mechanism stated).

**Home 3:** design §14 M1-boundary paragraph — append: "Executor contract restriction:
`fail_refresh_no_retry` requires the `begin_refresh` token. Executors using
`QueryManager::refresh()` do not hold it (discarded on success, §8) and therefore must
implement cancellation/failure exits via `begin_refresh` + commit + `load`/`load_scoped`
directly; a `refresh()`-path executor cannot satisfy this paragraph and must not be
registered. §8's mapping (`RetriesRemain → fail_refresh_no_retry`, `Exhausted →
fail_refresh`) applies only on the token-holding path."

**Home 4:** design §7.1 expiry paragraph — replace "Arm bounds are planner-loop enforced
(expire interval §5.3), never executor goodwill (I1.2′)." with: "Arm bounds are enforced
by the planner loop with detection lag bounded by the §5.3 expire interval **after the arm
returns**; a synchronously-hung executor cannot be preempted and its bound is therefore
fencing-on-return (ownership-generation bump at expiry observation), not interruption —
the spec's own hung-executor disposition, stated here without claiming more."

### C14 — §7.3 delegated adapter over M8 sessions and consumption rule

**Home:** design §7.3 — append after the compromises paragraph:

> The `DelegatedExecutor` for fetch work is an **M8 session-module adapter implemented in
> `executor.rs`** (not the M4 `DeliveryDelegatedExecutor`, whose `payload_ref` convention
> is delivery-operation ids): `claim(&record)` starts the session arm via
> `TransferExecutor` bookkeeping in the plan store; `state(&record)` maps session state
> (`Active→InProgress`, `Complete→Completed`, `Failed|Revoked→TerminalFailed`,
> `Paused→Pending`, else `Pending`); `abandon(&record)` marks the session `Abandoned` and
> releases the module claim honestly per the frozen trait contract (`lifecycle:399-405`);
> `intent_policy(&record)` returns the policy matching `definition.started_reclaim`
> (validated consistent at registration, C6) read from the session record, never from the
> caller. §2 validation requires delegated fetch definitions to declare `started_reclaim`.
> Consumption: `sync_delegated` terminal outcomes record episode consumption **only** when
> the planner-side tombstone reason is absent (genuine module failure, limb (b)); a
> tombstoned delegated work reaching `TerminalFailed` via `Abandoned`/revocation consumes
> nothing (limb (d)) — the `ResolvedFailed` conflation is thereby contained planner-side
> by the durable tombstone reason, stated as the reason this rule is sound.

**Home:** design §14 delegated sentence — replace with: "Delegated cancellation sequence:
(1) tombstone with reason; (2) `executor.abandon(&record)` releases the module claim
(sync executors: abandon returns honestly whether the claim is gone); (3) `sync_delegated`
observes the terminal state and the planner loop records it (consumption per §7.3 rule).
`cancel_work` is used only for delegated works in `Registered|Waiting|Eligible` (frozen
`lifecycle:2761-2763` refuses in-flight delegated); the loop never calls it on an
`InProgress` delegated work."

### C15 — §14/§10 scope-close wiring

**Home:** design §14 sources table, scope close/rotation row — replace mechanism text with:

> Scope close/rotation entry: `Planner::close_scope(&self, scope: &str, policy: ClosurePolicy) -> Result<(), PlanError>`
> calls frozen `coordinator.begin_close(scope, policy)` (`lifecycle:2036`) and records the
> elected policy durably per scope in the plan store (new `PlanTx` slot
> `scope_close_policies`). `Cancel` additionally tombstones affected registrations (§14
> steps 1–3); `Drain` uses frozen `begin_drain`/`enforce_drain_deadline` with the planner
> clock and is not cancellation; `Detach`/`Transfer` follow frozen semantics (`Transfer`
> for fetch works is refused typed `PlanError::ScopeTransferUnsupported` — M8 fetch works
> carry no `serialization_authority` declaration and transfer rehoming is out of this
> design; stated limitation); `Invalidate` advances validity ( §10 bridge machinery) and
> the zombie consequence applies (lease expiry + duty-2 `expire_claims` recording before
> cap/supersede unblock). Rotation-by-`Invalidate`+restamp: `Planner::rotate_scope(... )`
> runs bridge advance, then `coordinator.restamp_validity(work_id)` (`lifecycle:1975`) per
> work **only** for scopes whose §10 `restamp_validity` re-establishment is declared at
> registration (`RegistrationRecord.restamp_on_rotate: bool`, new field); adoption never
> restamps (C8 latch evidence re-sampling governs).

## 7. Overall disposition restated

**Redesign required (scoped) — do not start WP0 until C1–C3, C6, C7 are applied to the
design text; do not freeze §§2–3 until C4/C5 land.** What stands without redesign:
module placement and layout (§1, minus C10), the PlanStore/BlobStore port shapes and M7
adapter mirroring (§§3–4, minus C3/C5 additions), class/order/budget *rules* (§6 minus
C9), session/fence *rules* (§7.2/§4), bridge and bootstrap *elections* (§§10–11 minus
C8), entitlement (b) (§12), and the §16 flag discipline (F1–F12 verified real except F7's
mitigation). What must be redesigned in text: the evidence mechanism (§7.5/§8 → C1/C2),
the cross-store accounting (§§3/6/13 → C3), planner wiring (§§1/2/5 → C4/C5/C13), and the
WP3/WP4 sequence (§17 → C12). No settled spec election needs reopening for any of this —
every correction restores mechanism the spec already fixed and the design dropped.
