# Module 8 Implementation Design — Verification Audit 3 (§§4.1–4.12 landing check)

**Target:** `docs/module8-implementation-design.md` (revised working tree, post audit-2 §4 application).
**Authority:** `docs/module8-implementation-design-audit-2.md` §4 exact texts (§§4.1–4.12),
`docs/module8-invariant-specification.md` (STABLE, spec-audit-11), and frozen code where a
§4 correction cites it (`crates/app-model/src/lifecycle/mod.rs`, `query/mod.rs`, `composition/spine.rs`).
**Scope:** contract/design level only. Each §4.1–§4.12 correction is verified at full strength
at its home clause (landed text quoted, line refs to the revised design); the reviser's stated
deviations (split blocks, condensed WP0 paraphrase in §17 with verbatim in §8, length-prefixed
format rewrite in the §2 pre-block, §4.8 preceding-bullet adaptation, §4.9 ellipsis expansion,
§4.11 label retention) are checked for weakening; only immediate compositions of these
corrections are falsified. Settled audit-1/audit-2 items are not relitigated. No code written;
nothing edited except this file.

**DESIGN APPROVED FOR IMPLEMENTATION.**

---

## 1. Verdict table — §§4.1–4.12 at their homes

| Item | Verdict | Home(s) verified |
|---|---|---|
| §4.1 sampling home / keying / executor contract | **holds** | §7.1 step 2 (:1089–1095); §7.4 (:1284–1287); §8 (:1456–1460); adoption (:1129–1132) |
| §4.2 WP0 preservation list | **holds** | §8 (:1466–1472); §17 WP0 gate (:2240) |
| §4.3 sessionless reservation / reuse / delegated carve-out | **holds** | §13 (:1888–1896); `BudgetCounters.attempt_id_counter` (§2 :347) |
| §4.4 nonce mint / terminality / rendering / `open_scope` | **holds** | §2 identity block (:455–469) + field (:303); §1 duty (:129–136); §5.1 steps 1a/1 (:685–691, :707–710); (6b)→(6c) fix (:474) |
| §4.5 backoff application / `Complete` producer | **holds** | §2 (:390–395); §6 `BudgetDecl` (:924); §7.2 (:1197–1199) |
| §4.6 boot sequence / window entry | **holds** | §5.1 diagram (:674); §11 signature (:1797–1801) |
| §4.7 table reachability / delegated surface / sub-bucket | **holds** | §6 table (:1060–1069); §6 delegated (:1035–1039); §6 floors (:965–968); field (§2 :346) |
| §4.8 floor-invalid disposition / first engagement | **holds** | §9 (:1545–1553), preceding bullet (:1542–1544) |
| §4.9 duty-9 logic / set derivation | **holds** | §5.2 duty 9 (:827–837); §7.1 step 3 (:1103–1106) |
| §4.10 delegated adapter completeness | **holds** | §7.3 (:1233–1241) |
| §4.11 `rotate_scope` signature | **holds** | §14 (:1963–1966) |
| §4.12 new-field contracts | **holds** | §10 (:1623–1626); §5.2 duty 10 (:840–846); §1 field notes (:145–151) |

### §4.1 — holds

§7.1 step 2 (:1089–1095): "Step 2 is the **reservation transaction** for every ordinary arm
(sessionless and bulk alike): one plan-store transaction, before `claim_attempt`, writing the
works-ledger entry, the attempt-ledger entry (attempt id chosen here, §13), and the durable
`ClaimSample`. The durable claim-sample record is keyed `(attempt_id, work_id)`; the probe
returns the bare `(token_at_claim, seq_at_claim)` pair and the planner wraps it with the key.
`token_at_claim` is sampled in this transaction, before claim and before hand-off. Adoption
re-sampling overwrites the same `(attempt_id, work_id)` key." Executor contract §7.4
(:1284–1287): "`run_load`/`run_arm` returning `Loaded` must have driven this arm through a load
path that activates (`load`/`load_scoped`/`refresh()` success reload — `compute_next` +
activation), never `execute()`-only or a cache-hit short-circuit; a load that does not activate
cannot return `Loaded`." §8 (:1459–1460) defines the durable record:
"`ClaimSample { attempt_id: String, work_id: String, token_at_claim: u64, seq_at_claim: u64 }`".
Audit-2 §4.1 text landed verbatim at all three homes; the adoption paragraph (:1129–1132)
carries the same key-overwrite sentence. ✓

### §4.2 — holds

§8 (:1466–1472): "The merged activate paths preserve frozen behaviours exactly: pending is taken
(and dropped) on token mismatch and on scoped expected-generation mismatch (both the
activate-time check and `swap_in_scoped`'s check record nothing); the recorded activation is
written before the equal-state suppressed return; `mirror_watch` and listener dispatch remain
outside the query lock, on the notification returned exactly as frozen `swap_in`/`swap_in_scoped`
do today. WP0 waits on audit-2 §4.2: this preservation list is part of WP0's gate (§17)." ✓

### §4.3 — holds

§13 (:1888–1896): "**Reserved before the claim:** for bulk arms in the §7.1 step-(1) fence
transaction, for sessionless ordinary arms in the §7.1 step-(2) reservation transaction
(§7.1/C1), and for delegated arms (works-ledger entry only — delegated claims create no M7
attempt, so no attempt-ledger entry and no claim sample) in a plan transaction before
`claim_delegated`. The attempt id is minted here from a persisted counter, unique across
restarts. A reservation alone never increments any episode counter. If `claim_attempt` is
denied, the next admission attempt for the same work **reuses** the reserved attempt id and
re-samples under the same key (overwriting, never accumulating); works-ledger puts are
idempotent upserts by `work_id`." The persisted counter has a field home: `BudgetCounters`
(§2 :346–347) `pub reserved_tokens: [u64; 4], pub episode_nonce_counter: u64, …
pub attempt_id_counter: u64`. ✓

### §4.4 — holds

§2 identity block (:455–469): "**Nonce minting:** `episode_nonce` is allocated from a persisted
monotonic counter in `BudgetCounters`, incremented in the same plan transaction that writes
the registration/pointer using it; a crashed mint consumes the value (gaps are harmless, reuse
is forbidden). **Rendering:** every component of `work_id`, the source-event key and
`RegistrationId` is length-prefixed (`{len}:{component}` joined by `:`); a component containing
the separator is therefore unambiguous. **Terminality:** engage step 1, in the same plan
transaction that observes `created=false` for a terminal work, sets
`RegistrationRecord.episode_terminal = true` (new field); duty 13 never admits a terminal
episode; a fresh fetch requires a new registration with a newly minted nonce. **`open_scope`:**
at engage (new step 1a, before re-registration), for every distinct `validity_scope()` among
durable registrations — handle-presented and handle-less alike — the planner reads
`scope_lifecycle` via the handed store: `Active` ⇒ no-op; otherwise
`coordinator.open_scope(scope)`. If the scope is `Closed`, the planner does **not** reopen it
(reopen would bump validity generation and orphan deduped works); engage refuses typed
`PlanError::ScopeClosing` for that scope's registrations." Field home §2 :303
(`pub episode_terminal: bool`); §1 duty (:129–136) and §5.1 step 1a (:685–691) repeat the
`open_scope` duty verbatim; §5.1 step 1 (:707–710) repeats the terminality write; the editorial
fix landed (:474 "at engage step (6c)"). ✓

### §4.5 — holds

§2 (:390–395): "Backoff applies only through the M7 definition: at registration and at boot
re-registration the planner sets `definition.retry_delay_ms` from the episode's snapshot
(`backoff_initial_ms`, grown as `min(initial × 2^(consumed−1), backoff_max_ms)` using the
durable episode count), and `BudgetDecl` gains `backoff_max_ms_by_class: [i64; 4]` as the
declaration home for the snapshot. No other backoff mechanism exists; frozen
`retry_not_before_ms` stamping governs per attempt." Declaration home §6 :924
(`pub backoff_max_ms_by_class: [i64; 4]`), snapshot field §2 :366, per-class home restated
§13 :1902–1906. `Complete` producer §7.2 (:1197–1199): "Session state `Complete` is set
planner-side in the commit transaction that fulfils the manifest (`committed_chunks` covers
all manifest chunks), never by the finisher; the finisher only reads it." ✓

### §4.6 — holds

§5.1 diagram (:674), between `planner.engage(handle)` (:673) and `spine.bootstrap` (:675):
"`host/planner.begin_bootstrap_window() // REQUIRED: deadline stamps, window opens`". §11
(:1797–1801): "`begin_bootstrap_window(&self) -> Result<(), PlanError>` refuses `NotEngaged`
before engage completes; it writes absolute critical deadlines (`virtual_now + declared
duration`, persisted on the registration) in one plan transaction and opens the window for
this engagement. `record_bootstrap_outcome` with `outcome == Ready` and `evidence.is_none()`
refuses typed (no recording written)." ✓

### §4.7 — holds

Table unreachable cells (:1060–1069) carry the mandated marking verbatim: "`—` (unreachable
from `claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths)" — on
`StaleExecutor` claim (:1060), `StaleGeneration` both cells (:1061), `ScopeClosing` finish
(:1068), and `StaleData` claim (:1069); reachable finish/claim cells are unchanged
(`StaleExecutor`/`StaleData` finish = "finish fence rejection, §13 limb (c)"). Delegated surface
(:1035–1039): "Delegated pre-checks before the module claim return typed errors
(`StaleValidity`/`ScopeClosing`/`NotEligible`, suspension and intent-policy mismatch as
`InvalidTransition`); only races inside the final committing transaction surface as
`ClaimConflict`. An intent-policy `InvalidTransition` is recorded as a violation against the
adapter, never as terminal/anchor." Floors (:965–968): "`BudgetCounters` gains
`reserved_tokens: [u64; 4]` persisted beside `bucket_tokens`, capped at the class's
`ByteShare(b)`, refilled at `b/window_ms` under the same accrual rule, spent before the shared
bucket; the sub-bucket is restored to its declared restart state whenever the Refill class
restarts (§9)." Field home §2 :346; spend-first restated §6 :1005–1006. Frozen check:
15-variant enum `lifecycle:337-353` matches the table's rows. ✓

### §4.8 — holds

§9 (:1545–1553): "Floor validation (design decision): `floor` is valid iff a `last_virtual_ms`
record exists (on first engagement, when `clock_epoch_id` is `None`, there is no floor and
`virtual_now₀ = initial_virtual_origin_ms`) and `floor ≥ max m_c` over all durable stamps. If
invalid, exactly the classes owning a stamp with `virtual_ms > floor` restart under (ii);
classes with all stamps `≤ floor` re-anchor normally, and `virtual_now₀ = max(floor,
min(candidate))` over surviving classes (no surviving candidate ⇒ `floor`). A Refill restart
resets `bucket_tokens` and `bucket_last_credit_virtual_ms` in the same (0a) transaction.
(Floor and stamps are co-resident in the plan store, so this check fires only on non-atomic
restore.)" ✓

### §4.9 — holds

Duty 9 (:827–835): "executor attribution: a violation iff (registration `executor_id` is bound
**and** attempt `executor_id` ≠ bound) **or** attempt `executor_id` ∉ configured set for that
shape, where the configured set is `{load_executor.executor_id()}` /
`{transfer_executor.executor_id()}` per shape (empty when that executor is `None`; such a claim
is impossible in-process — admission with an unbound registration and empty set refuses typed
`PlanError::ExecutorUnconfigured`). Delegated claims have no attempt record: attribution there
compares the work record's `delegated_worker_id` against the same set." §7.1 step 3 (:1103–1106)
carries the empty-set refusal at the claim site. Frozen check: `delegated_worker_id` is the
work-record field (`lifecycle:289`). ✓

### §4.10 — holds

§7.3 (:1233–1241): "The adapter implements the full frozen trait: `worker_id()` returns the
registration's bound `executor_id` or the configured delegated executor id (stable across
restarts); `recover_claim(&record)` returns true iff a session for this work is `Active` under
the same claim token in the plan store; `claimed_token(&record)` returns
`Some("{session_id}:{session_generation}")` for that session (stable across restart);
`abandon(&record)` returns `true` iff after the call no module claim is held by this executor
and none by another for this operation (frozen `lifecycle:399-405`). `intent_policy` reads
`started_reclaim` from the durable `RegistrationRecord.definition` (plan-store lookup by
identity), never from the caller or the session record." Frozen check: 7-method trait
`lifecycle:393-418`; abandon's true-iff contract at :399–405 matches. ✓

### §4.11 — holds

§14 (:1963–1966): "Rotation-by-`Invalidate`+restamp: `Planner::rotate_scope(&self, scope: &str)
-> Result<usize, PlanError>` (returns works restamped) runs bridge advance for `scope`, then
`coordinator.restamp_validity(work_id)` (`lifecycle:1975`) per live work of that scope derived
from durable registrations — **only** where `restamp_on_rotate` is declared; adoption never
restamps." Frozen check: `restamp_validity` at `lifecycle:1975`. ✓

### §4.12 — holds

§10 (:1623–1626): "`ScopeInvalidater` adapter contract (host over `Composition`):
`invalidate_scope(ns)` calls `clear_scope()` iff `ns` is the current durable head namespace,
else returns `Ok` as a no-op (already superseded); a `TransitionInProgress` from the spine
surfaces typed. No deeper per-namespace invalidation exists in frozen M5." Duty 10 (:840–846):
"a token delta on a registered query is expected iff (a) attributable to a claimed
arm/bootstrap epoch, (b) the polling interval contains a scope transition the planner performed
(bridge entries) or observed (engage/boot), or (c) the identity is in
`declared_local_baseline` (host-declared local reload; the set is host-redeclared each
engagement like `BudgetDecl` and applies to registered identities). On (b)/(c) the
`TokenSample` is updated without violation; all other deltas are violations. Engage step 6b
re-baselines all registered queries at boot only." §1 field notes (:145–151) restate both
contracts at the config home. ✓

---

## 2. Reviser's stated deviations — none weakens

- **Split blocks.** §4.4's block is split across §1 (:129–136 `open_scope` duty), §2
  (:455–469 full block), and §5.1 steps 1a/1 (:685–691, :707–710) — the §2 home carries the
  complete audit text and the other homes repeat their operative clauses verbatim; no clause
  is dropped. §4.5 is split §2 formula (:390–395) / §6 declaration field (:924) / §7.2
  `Complete` (:1197–1199); §4.7 is split table cells (:1060–1069) / delegated prose
  (:1035–1039) / floors prose + field (:965–968, §2 :346); §4.12 is split §10 contract /
  §5.2 duty 10 / §1 field notes. In each case the union of the landed pieces equals the audit
  text at full strength. ✓
- **Condensed WP0 paraphrase in §17 vs verbatim in §8.** §17 WP0 (:2240) condenses to "pending
  taken/dropped on token and scoped expected-generation mismatch (recording nothing), recorded
  activation written before the equal-state suppressed return, `mirror_watch` and listener
  dispatch outside the query lock as frozen `swap_in`/`swap_in_scoped`" and binds itself to
  the home text: "per §8 preservation list (audit-2 §4.2) … WP0 waits on audit-2 §4.2
  (preservation list folded into this gate)". The verbatim normative list is §8 :1466–1472.
  The paraphrase retains all three preservation items and defers to §8; non-weakening. ✓
- **Length-prefixed format rewrite in the §2 pre-block.** The deterministic-identity block
  preceding the §4.4 block states the format where `work_id`/`source_event` are minted
  (:440–445): "every component length-prefixed (`{len}:{component}` joined by `:`; see
  Rendering below)"; the §4.4 Rendering clause (:458–460) then applies the same format to
  `work_id`, the source-event key, **and** `RegistrationId` (the pre-block's `RegistrationId`
  sentence at :451–453 says only "rendered canonically", but the adjacent §4.4 block supplies
  the length-prefix rule for it). Format and unambiguity claim identical to audit text. ✓
- **§4.8 preceding-bullet adaptation.** The bullet before floor validation (:1542–1544) now
  reads "Classes with no pair contribute no candidate; no candidates ⇒ `virtual_now₀ = floor`
  (on first engagement, when `clock_epoch_id` is `None`, there is no floor and
  `virtual_now₀ = initial_virtual_origin_ms`)" — the first-engagement routing is added there
  and repeated in the floor bullet (:1546–1547). The adaptation routes the no-candidate case
  to the declared origin on first engagement instead of a nonexistent floor; the invalid-set
  rule in the floor bullet is untouched. Non-weakening. ✓
- **§4.9 ellipsis expansion.** Audit-2 §4.9's "…" is expanded in duty 9 (:827–828) to the
  polling surface lead-in ("work-record ownership/state polling over handed-store
  `attempts()`/`works()`; executor attribution: …"), and the pre-existing limitation sentence
  is retained after the attribution rule (:835–837 "Foreign use of the same executor id string
  by an unbound registration is undetectable — stated limitation…"). The disjunction, set
  derivation, empty-set refusal, and delegated clause all follow the expansion at full
  strength. Non-weakening. ✓
- **§4.11 label retention.** The retained label "Rotation-by-`Invalidate`+restamp:" (§14
  :1963) precedes the signature; everything after it — signature, returns-works-restamped,
  bridge advance, `restamp_validity` per live derived work, only-where-declared,
  adoption-never-restamps — is the audit text verbatim. The label adds context, removes
  nothing. Non-weakening. ✓

---

## 3. Immediate compositions falsified — all hold

- **§4.4 `episode_terminal` field × duty-13 terminal clause.** Field (§2 :303) ← setter in
  the observing transaction (§2 :462; §5.1 step 1 :708–709 "in the same plan transaction
  `RegistrationRecord.episode_terminal = true` is set") → consumer duty 13 (:871–873:
  "duty 13 never admits a terminal episode (`RegistrationRecord.episode_terminal`, §2)") →
  fresh-fetch escape (§2 :463: new registration, newly minted nonce). The chain is closed:
  the bool is durable in the registration record, set exactly where `created=false` on a
  terminal work is observed, and read by the only admission path. No re-claim loop remains. ✓
- **§4.3 attempt-id counter in `BudgetCounters` × reservation transaction.** Counter field
  (§2 :347) ← minting "here" in the reservation transaction (§13 :1892–1893; §7.1 step 2
  :1090–1092 "one plan-store transaction, before `claim_attempt`, writing … the attempt-ledger
  entry (attempt id chosen here, §13)") → reuse rule (§13 :1893–1896: denied claim reuses the
  reserved id, re-samples under the same key, never accumulates; "A reservation alone never
  increments any episode counter"). Minting is persisted, unique across restarts, bounded to
  one counter increment per reservation, and credit-free until consumption. Delegated arms
  mint nothing (works-ledger only, §13 :1890–1892), matching frozen `claim_delegated` creating
  no attempt. ✓ (Bulk-arm home naming follows audit-2's own two texts — §13's step-(1) fence
  transaction and §7.1 step 2's "bulk alike" one-transaction sequence are both pre-claim plan
  transactions in the same arm sequence, with idempotent upserts and the reuse rule above;
  either reading preserves reservation-before-claim and single-counting, so the dual naming
  cannot weaken §4.3.)
- **§4.6 `begin_bootstrap_window` in the §5.1 diagram × §11 signature.** Diagram placement
  (:674) is after `planner.engage(handle)` (:673) and before `spine.bootstrap` (:675);
  §11's precondition (:1797–1798 "`NotEngaged` before engage completes") is therefore
  satisfied by the normative host sequence, and the §11 default-deny text (:1790–1795) states
  the caller duty ("must be called by the host before `bootstrap()`") consistently with the
  diagram's "REQUIRED". Absolute-deadline write and window opening are in the one §11
  transaction. ✓
- **§4.8 floor-invalid restart set × §17.** §9 defines the set exactly (:1548–1551: exactly
  the classes owning a stamp with `virtual_ms > floor` restart; all-`≤ floor` classes
  re-anchor; `virtual_now₀` over surviving classes, no surviving candidate ⇒ `floor`).
  §17 contains no competing restatement of the restart set: WP3 (:2243) takes the §9 subset
  and WP4 (:2244) takes "Clocks remainder (§9: re-anchor/restart, epoch minting)" by reference
  to §9. The Refill-restart counter reset (§9 :1551–1552, same (0a) transaction) and the
  §4.7 sub-bucket restore rule (§6 :967–968 "whenever the Refill class restarts (§9)", §9
  restart-(ii) "bucket at its declared restart state" :1560–1561) compose without
  contradiction. ✓

No other immediate composition of §§4.1–4.12 falsifies: §4.5's planner-side `Complete`
producer (§7.2 :1197–1199) composes with the finisher's read-only bulk view (§7.5 :1340–1342);
§4.9's empty-set refusal (§5.2 :832–833) composes with §7.1 step 3's claim-site refusal
(:1105–1106); §4.10's `intent_policy` source (§7.3 :1240–1241) is the same durable-definition
lookup §2 validation requires (:436–438).

---

## 4. Disposition

Every §4.1–§4.12 correction from audit-2 landed at full strength at its home clause, quoted
above. Each stated reviser deviation (split blocks; §17 condensed WP0 paraphrase over the
verbatim §8 list; §2 pre-block length-prefix rewrite; §4.8 preceding-bullet adaptation; §4.9
ellipsis expansion; §4.11 label retention) is non-weakening. The four named immediate
compositions (`episode_terminal` × duty 13; attempt-id counter × reservation transaction;
`begin_bootstrap_window` diagram × §11 signature; floor-invalid restart set × §17) hold.

**DESIGN APPROVED FOR IMPLEMENTATION.**
