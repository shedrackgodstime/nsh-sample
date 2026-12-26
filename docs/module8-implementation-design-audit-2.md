# Module 8 Implementation Design — Delta Audit 2 (revised design)

**Target:** `docs/module8-implementation-design.md` (2194 lines, working tree, revised).
**Authority:** `docs/module8-invariant-specification.md` (STABLE, spec-audit-11),
`docs/module8-implementation-design-audit-1.md` §§2–6 (corrections C1–C15 exact texts,
flags F13–F17, Job-1 rows), frozen code
`crates/app-model/src/{query,lifecycle,composition/spine,composition/mod,server_truth,delivery}/mod.rs`.
**Method:** contract/design level only. Job 1 verifies each C1–C15 landed at full strength
at its home clause (quoted). Job 2 falsifies only revision additions/compositions against
frozen code — settled design core from audit 1 is not relitigated. No code written; nothing
edited except this file.

**Headline: APPROVED WITH CORRECTIONS.** Every correction C1–C15 is present at its home
clause at full (audit-mandated) strength or stronger, and F13–F17 are added to §16 with
mechanisms at their homes. No correction weakens its source text; the C7 Home-5 placement
deviation and the C14/C15 trailing sentences are non-weakening (verified §2). The remaining
defects are composition gaps between landed clauses and frozen surfaces, each closable by
the exact replacement text in §4 — none reopens a spec election and none requires redesign.
WP0 may start once the C2 preservation list (§4.2) is folded into its gate; WP1/WP3 must
fold §§4.1/4.3/4.4/4.6(duty-9 logic)/4.9 first.

---

## 1. Verdict table

| Correction / area | Verdict | One-line reason |
|---|---|---|
| C1 §7.5 predicate | **holds-with-missing-condition** | Conjuncts (1)–(7) landed verbatim; sampling transaction/keying and the executor "Loaded ⇒ activated" contract are unstated (§4.1) |
| C2 §8 activation plumbing | **holds-with-missing-condition** | Same-lock recording landed verbatim and is performable (seq assigned inside `swap_in`, verified); take-on-mismatch and dispatch-outside-lock preservation unstated (§4.2) |
| C3 ledger-first / slots | **holds-with-missing-condition** | Landed verbatim in §13/§3/§5.1, but the sessionless reservation transaction is unnamed and never-claimed attempt-id accumulation/reuse is undefined (§4.3) |
| C4 wiring / identity | **holds-with-missing-condition** | Config, deterministic identity, waiter/eviction APIs landed; nonce mint transaction, terminality recording home, canonical-rendering escaping, and `open_scope` scope-set/Closed-reopen hazard missing (§4.4) |
| C5 record types | **holds-with-missing-condition** | All records landed; reviser's `EpisodePolicy` backoff fields are unsourced (`backoff_max_ms` has no declaration home) and unapplied (§4.5) |
| C6 §2 validation | **holds** | Landed verbatim (§2:389–412) incl. `class` deletion; `started_reclaim` sentence matches frozen cross-check (`lifecycle:1659-1671`) |
| C7 engage/duties/sessionless | **holds** | Homes 1–4 landed verbatim; Home-5 adoption paragraph relocated to the recovery paragraph with text intact — verified non-weakening (§2) |
| C8 identity/bootstrap | **holds-with-missing-condition** | All homes landed verbatim, but §5.1's normative host sequence omits the `begin_bootstrap_window()` call the guard depends on (§4.6) |
| C9 denial taxonomy/floors | **holds-with-missing-condition** | Table is exhaustive 15/15 over `lifecycle:337-353` and claim/finish `StaleValidity` limbs are correct; unreachable finish cells unmarked, §13 limb-(c) enumeration mismatches table, ByteShare sub-bucket has no persisted balance (§4.7) |
| C10 async driver | **holds** | Landed verbatim (§1:86–93) |
| C11 clocks | **holds-with-missing-condition** | Per-class elections, candidate set, epoch residual, floor decision landed; floor-invalid disposition ("affected classes") and first-engagement origin undefined (§4.8) |
| C12 tiers/sequence | **holds** | Milestone disclaimer, all 11 mandated test names, WP3/WP4 split, WP5/WP8 scopings landed; no overclaim found in §15/§17 (one §18 backoff overclaim assigned to C5) |
| C13 attribution/fence/executor | **holds-with-missing-condition** | Homes landed verbatim, but duty-9's "and" makes a bound-executor mismatch by another *configured* executor escape, and the configured-id set is never derived (§4.9) |
| C14 delegated adapter | **holds-with-missing-condition** | Landed verbatim; frozen `DelegatedExecutor` (7 methods, `lifecycle:393-418`) needs `worker_id`/`recover_claim`/`claimed_token` semantics the adapter text omits (§4.10) |
| C15 scope-close wiring | **holds-with-missing-condition** | Landed verbatim incl. `PlanTx` slot and `restamp_on_rotate`; `rotate_scope(...)` signature is elided (§4.11) |
| F13–F17 (§16) | **holds** | All five present with mechanism homes verified at §1/§8/§13/§10/§2; F16's invalidater needs the clear-if-current adapter contract (§3.9) |
| New field: `declared_local_baseline` | **holds-with-missing-condition** | Necessary (I1.4′), present in `PlannerConfig` (§1:109) + §2:444–448; duty-10 membership rule never stated (§3.9) |
| New field: `scope_invalidater` | **holds-with-missing-condition** | Necessary (F16), trait defined §10:1499–1501; frozen spine has no per-namespace invalidation — adapter semantics unstated (§3.9) |
| New types: `SessionState`/`SessionFinishView` | **holds** | `SessionState` matches spec I4.1′ 8-variant list; `SessionFinishView` is exactly C1's field. `Complete` transition producer unstated (minor, §4.5 note) |
| New fields: bucket accrual | **holds** | Arithmetic fully stated in §6:926–939 (see §3.9); sub-bucket balance assigned to C9 |
| §18/§17/§15 conformed claims | **holds-with-missing-condition** | No material overclaim except I9.1′ row claiming a backoff home (§4.5); freeze recommendation is correctly conditional (§2186–2194) |

---

## 2. Job 1 — Verification that C1–C15 landed at full strength

Quotes are landed design text (line refs to revised design). "Verbatim" = audit-1 exact
text reproduced without strength loss.

- **C1 (§7.5, :1224–1246) — verbatim.** "(1) `act.is_some()`; (2) `fs.state` is
  `Ready|Empty` with `refreshing == false`; (3) stamp equality — handle-presented:
  `fs.scope_generation` equals the current handle's M5 durable generation obtained from
  `HandleCurrencyProbe` at finish time; handle-less: … equals the durable
  `LatchStamp.stamp` … (never a value sampled at finish time …); (4) `act.seq == fs.seq`;
  (5) `act.seq >= cs.seq_at_claim`; (6) `act.token == fs.current_token` …; (7)
  `act.token != cs.token_at_claim` (excludes predecessor publication … `compute_next` +1,
  `refresh()` begin+compute +2 …)". `FinishCtx.session: Option<SessionFinishView>` (:1218),
  successor-foreign limitation paragraph, and "immediately before the `finish_attempt_at`
  call" all present. ✓
- **C2 (§8, :1302–1319; F9 :2028–2036) — verbatim.** "record the activation **in the same
  lock acquisition that performs the token check and the swap** … `seq` is the
  `seq_counter` value assigned by this swap, or the unchanged `latest_seq` when the swap
  is suppressed as equal-state. Scope-suppressed activations … must **not** record …
  `swap_and_notify` paths … must **not** record … `reset_to_initial_deferred` clears
  `last_activation`." WP0 gate tests enumerated. F9 amended as mandated. ✓
- **C3 (§13 :1758–1765; §3 :536–544; §5.1 :673–678) — verbatim at all three homes.**
  "reserved before the claim: the §7.1 step-(1) fence transaction also writes
  `(work_id, episode_pointer)` … a crash after reservation but before `claim_attempt`
  leaves a ledger entry with no attempts, which reconciliation counts as zero history".
  `attempt_ledger`/`put_attempt_ledger`/`claim_owner_epoch` in `PlanTx`; "never derived
  across stores"; engage step-6 recomputation appended. The old "derived-in-tx, no counter
  table" claims are gone. ✓ (sessionless home named nowhere — §4.3.)
- **C4 (§1 :100–131; §2 :414–448) — verbatim plus two additions.** `PlannerConfig` with
  complete `EngagementConfig` (all cadences, `arm_lease_ms [i64;4]`, `arm_policy`),
  `Planner::new` signature, same-store host duty, `open_scope` duty. Deterministic
  `work_id`/`source_event`, waiter API + recovery disposition, eviction API,
  local-baseline declarations all present. Additions beyond audit text: `scope_invalidater`
  field (§1:110, falsified §3.9) and `EvictOutcome` (:441) — both necessary completions,
  non-contradictory. ✓ Editorial defect found: §2:430 cites waiter disposition at "engage
  step (6b)" but §5.1 places it at 6c (:683) — cross-reference only.
- **C5 (§2 :303–387) — landed with additions.** Every mandated record present with
  normative fields; `PlanTx` gains `endpoint_declaration`/`restart_elections` (:497–500)
  and uniform `Result<(),()>` puts incl. `put_counters` (:496). Reviser additions checked
  individually in §3.9: `SessionState` enum (:317), `SessionFinishView` (:319), bucket
  fields (:329: `bucket_tokens: [f64;4]`, `bucket_last_credit_virtual_ms: [i64;4]`),
  `EpisodePolicy.backoff_initial_ms/backoff_max_ms` (:347–348). Closed-enum completions
  (`ViolationKind`, `SignalValue`, `UncertainDisposition`, `PeriodicEpisodeRule`, :379–387)
  are necessary and consistent. ✓ (backoff fields: §4.5.)
- **C6 (§2 :389–412) — verbatim.** All twelve refusals, budget revalidation on every
  `register()`, "`RegistrationRecord.class` is deleted; `declared_class` is the sole
  declared class." Trailing sentence (:410–412, delegated `started_reclaim` must be
  `Some`, ordinary intent not refused on that field alone) matches C14 and frozen
  `claim_delegated` cross-check (`lifecycle:1659-1671`): non-weakening. ✓
- **C7 (§5.1 :645–653, :655–659, :679–687; §5.2 :730–759, :810–812; §7.1 :1008, :1028,
  :1056) — verbatim at Homes 1–4.** `register_definition` infallibility, suspended-engage
  refusal before steps 3–7, steps 6b/6c, `turn()` signature without wall time, duty-4 diff
  (plus reviser's correct global-`recover()` sentence :756–759 — frozen `recover()`
  dispositions every non-terminal work, `lifecycle:2795+`), duty 3b, spec-step labels
  inline. **Home-5 placement deviation verified harmless:** the sessionless paragraph is
  before the sequence (:1002–1006, verbatim); the adoption paragraph is appended to the
  "Claimed-but-unrecorded recovery" paragraph after the sequence (:1048–1050) with text
  intact ("additionally re-samples `ClaimSample` … records it in the step-(2)
  transaction"). Placement at the recovery site does not weaken it — the paragraph it
  extends is the operative adoption text. One composition note: for sessionless arms the
  design's own order (sample step 2 *before* claim step 3) makes claimed-but-unrecorded
  unreachable, so the adoption re-sample only bites for bulk arms; §4.1's correction
  covers both. Slot recomputation now appears at both step 6 and 6b (audit C3+C7 both
  mandated it) — idempotent double recompute in one engagement, harmless. ✓
- **C8 (§2 :234–245, :295–301; §11 :1586–1599, :1614–1618, :1651–1671; §5.1 :627–629) —
  verbatim at all homes.** Full-tuple `LatchStamp`, `record_namespace` (no frozen
  generation), `SpineFilter` variant with typed refusal, `bootstrap_sections`,
  `bridge_error_kind: String`, `record_bootstrap_outcome` signature, default-deny window,
  F7 host-side-detection rewrite (in both §11 and §16 F7), duty-13 window gating. ✓
  (§5.1 sequence omission: §4.6.)
- **C9 (§6 :866–870, :896–903, :954–994) — verbatim plus reviser's table.** Budget
  revalidation text, ByteShare sub-bucket paragraph, max-wait terminalization, and the
  `NotEligible`/`InvalidTransition`/delegated paragraphs all landed. The reviser added the
  full 15-row `LifecycleError` table (:978–994) and `AdmissionDenial` variants — required
  by C9's "exhaustive" sentence, falsified for reachability in §4.7. ✓
- **C10 (§1 :86–93) — verbatim.** std thread + condvar, no `time`/`rt` features, WP8 gate
  `--features tokio-watch`. ✓
- **C11 (§9 :1368–1387, :1399, :1429–1436, :1447–1451) — verbatim.** Per-class
  `elections`, `StampClass::CriticalDeadline` removed with rationale, `StampRecord.election`,
  most-recent rule, epoch VM-residual text, floor-validation decision promoted into §9. ✓
  (disposition precision: §4.8.)
- **C12 (§15 :1885–1889, matrix :1924–1934; §17 :2104–2112) — complete.** Tier disclaimer
  verbatim; all eleven mandated test names present (`finisher_rejects_predecessor_
  activation_token_at_claim` :1924, `malformed_planstore_row_fails_loud_no_writeback`
  :1927, `entitlement_gain_loss_fires_and_rotation_is_not_loss` :1928/:1929,
  `reanchor_candidate_min_clamp_and_floor_delay_only` + `vm_negative_elapsed_restarts_
  class` + `refill_snapshot_amendment_prospective` + `epoch_id_monotonic_within_store`
  :1929, `bootstrap_b_degraded_never_completes` + `window_claim_rule_wait_for_return_
  defers` :1931, `invalidate_scope_zombie_expire_before_unblock` :1932/:1934,
  `second_planner_engagement_fenced_by_owner_epoch` :1934). WP3/WP4 rows verbatim; WP5
  gate scoped; WP8 duty-7 ownership split; WP3 row carries the no-home items. Core-tier
  claim gated on WP7 at both §15 (:1891–1892) and §17 (:2111) — no tier/conformance
  conflation. ✓
- **C13 (§2 :278; §5.2 duty 9 :771–777; §13 limb (c) :1778; §14 :1872–1878; §7.1 :1062–1066;
  §8 :1333–1335) — verbatim at all homes.** `executor_id` field, finisher-caller limb (c),
  token-holding executor restriction, arm-bound wording all present. The duty-9 sentence
  reproduces audit-1's text including its logic flaw — falsified in §4.9, not a landing
  failure. ✓
- **C14 (§7.3 :1130–1144; §14 :1854–1860) — verbatim.** Adapter home (`executor.rs`, not
  M4), state map, tombstone-based consumption rule, delegated cancellation sequence with
  `Registered|Waiting|Eligible` restriction matching frozen `lifecycle:2761-2763`. ✓
  (trait completeness: §4.10.)
- **C15 (§14 :1817–1831; §3 :501–502; §2 :280) — verbatim plus `PlanTx` methods.**
  `close_scope`/`rotate_scope`, durable policy slot, `Transfer` typed refusal, zombie
  consequence, `restamp_on_rotate` gating. Trailing sentences are audit-mandated text, not
  reviser weakening. ✓ (signature elision: §4.11.)

**F13–F17 (§16 :2058–2094) — all present, mechanisms verified at homes:** F13→§1 config;
F14→§8 restructure + WP0 gate (§17:2104); F15→§13 reservation + §5.1:673–678; F16→§1:107/110,
§10 traits, §1 `open_scope`, §7.2 retraction, §11 evidence; F17→§2:414–425. Amendments to
F1 (WP0 scope note :1956), F2 (reentrancy :1967–1970 + §8:1290–1293), F4 (delegated limb
:1985–1989), F5 (diff predicate :1995–1997 + §5.3:836–840), F6 (planner-epoch residual
:2003–2007), F7 (rewrite :2015–2019), F9 (recorded-seq sentence :2032–2036) all landed.
No flag is silently designed around: spot-checked deviating surfaces (executor-id set,
invalidater) are declared in §1/§10 even where their contracts need §4 corrections.

**§18 conformance claims (§2142–2184):** every row's cited home exists in the body at the
strength claimed, with one exception — I9.1′ row claims "§6 per-class attempts/backoff"
as the backoff home while the application mechanism is absent (§4.5). The freeze
recommendation (:2186–2194) is correctly conditional ("once reviewers accept the revised
§§2–3 signatures"; core-*milestone* passing §15 as the bar, not a tier label). No other
§18 row overclaims vs body.

---

## 3. Job 2 — Falsification of revision additions/compositions

### 3.1 C1 conjunct (7): sampling point, bump counts, equal-seq cases, never-bumping loads

Frozen facts: `compute_next` bumps generation exactly once (`query:639`, sets pending
token); `begin_refresh` bumps once (`query:769`) and swaps via `swap_and_notify`
(`query:789`) — not an activation; `refresh()` success path reloads via `reload_one`
(`query:1368-1383`) → prepare (`compute_next`, +1) → `activate_pending`, so the recorded
token is the reload's compute token at **+2 total**. All QueryManager load paths
(`load` :1146, `load_initial` :1156, scoped variants :1235/:1302) go through prepare →
`compute_next` unconditionally (`query:1053`), even for source-cached data. Soundness of
(7) therefore rests on the executor actually invoking a load path — which the executor
contract (§7.4) never states.

Sampling point in the landed design: §7.1 step 2 (sample/record) precedes step 3
(`claim_attempt`), and precedes step 5 hand-off/load begin. So `token_at_claim` is sampled
in a plan transaction **before** the claim commits, not "at claim" — and for sessionless
arms that transaction is never named (C3's step-(1) fence tx exists only for bulk arms,
§7.1 header :1002–1006). Consequences, each needing the §4.1 correction:

1. *Bump between sample and load begin is absorbed.* Foreign/expected activation in the
   sample→claim→hand-off window raises the generation; the arm's own activation is still
   strictly greater, so (7) correctly passes — **unless the arm never activates**, in
   which case the foreign activation satisfies (1)–(7) (false positive). Frozen paths
   that return without activating exist: one-off `execute()` (`query:1336–1346`, "never
   publishes"), or a host executor short-circuiting on an already-`Ready` snapshot.
2. *Equal-state successor foreign reload:* a foreign reload after this attempt's
   activation bumps generation via `compute_next` and, under C2, records its token with
   unchanged seq on the suppressed equal-state swap. Then (4) `act.seq == fs.seq` ✓,
   (5) ✓, (6) `act.token == fs.current_token` ✓ (successor's token *is* current),
   (7) ✓ — the predicate **passes**. (For a non-equal successor, (6) fails because
   current_token has moved past `act.token` — covered.) The equal-state-successor case
   is covered only by sole-claimer + duty-10 refusal exactly as the landed limitation
   paragraph states; the race is that duty 10 polls at `token_poll_interval_ms`, so a
   finish inside the polling interval is accepted before detection. This is the spec's
   own stated limitation (I1.1′ masking clause), honestly restated — not a design hole
   beyond spec, and audit 2 does not escalate it.
3. *Predecessor with same seq, different token:* (4)/(5) pass, (7) excludes — verified
   for both shapes (direct predecessor token equals `token_at_claim` when nothing bumped
   since; a post-predecessor `begin_refresh` bump makes `act.token < token_at_claim`,
   excluded by (7) and independently by (6)). ✓
4. *Keying:* `ClaimSample` (§8:1353) carries only `{token_at_claim, seq_at_claim}` — no
   attempt/work key. §3 stores `Vec<ClaimSample>`. After restart/adoption the planner
   cannot reliably bind a durable sample to an attempt. Composition gap C1×C3.

### 3.2 C2 same-lock recording vs frozen activate paths

Verified against actual code: `seq_counter` assignment **is inside** `swap_in`
(`query:682-697`: lock block :684–694 contains `seq_counter += 1; latest_seq =
seq_counter; let seq = seq_counter` at :688–690) and inside `swap_in_scoped`
(:519–521). Carrying the pending token into the merged lock and reading the just-assigned
seq (or unchanged `latest_seq` on suppression) is therefore performable with no seq
semantics change. Audit 1's "no break" claim holds **provided** the restructure preserves
three frozen behaviours the landed text does not enumerate (§4.2):

- *Take-on-mismatch:* `activate_pending` (:648) and `activate_pending_scoped` (:670)
  `pending.take()` before token/scope checks — a mismatched pending is dropped, not left.
  The merged lock must keep take-first semantics on both mismatch paths (and the scoped
  pre-check at :674–676 in addition to `swap_in_scoped`'s own check at :513–515 — two
  scope-suppression sites, both must not record).
- *Dispatch/mirror outside the lock:* frozen `swap_in` releases the lock before
  `mirror_watch` (:695, which re-locks at :702) and returns the notification for
  post-lock dispatch (:654→ caller). Dispatching under the merged lock would deadlock
  on listener reload of the same query (non-reentrant std `Mutex`, §8/F2 already notes
  the class). The landed text says dispatch semantics unchanged but does not state the
  lock-boundary.
- *Record-before-suppressed-return:* equal-state suppression returns `None` from inside
  the lock block (`return None` :685–687/:516–518); recording must happen before that
  return or the suppressed activation is lost (the F9 fix itself).

With those preserved, notification/suppression semantics are untouched: suppressed swaps
still return `None`, `swap_and_notify` paths record nothing, `reset_to_initial_deferred`
(`query:460–482`, generation bump unconditional, seq bump only when state ≠ initial)
clears the record as landed. ✓ subject to §4.2.

### 3.3 C3 reservation-first: sessionless home, double reservations, accumulation

- *Sessionless arms* run steps 2–3–5–6 (§7.1:1002–1006); there is no step-(1) fence
  transaction. §13's reservation home sentence therefore names a transaction that does
  not exist for the majority shape. The only candidate is the step-2 sample/record plan
  transaction — unnamed as the reservation tx in the landed text.
- *Two reservations for the same work* (claim denied, planner retries): works-ledger put
  is an unchecked upsert (§3:457–462) keyed by `work_id` — idempotent, no accumulation.
  Attempt ledger is keyed by the per-attempt chosen `attempt_id`; a denied claim leaves a
  `consumed=false` entry for an attempt M7 never created. Reconciliation history counts
  `attempts()` outcomes over ledger works (§13:1784–1786), so never-claimed ids
  contribute zero ✓; and `plan_count` increments only at consumption recording (ledger
  `consumed` flip), so a reservation alone must not increment — landed text never states
  this exclusion, nor whether retry reuses the reserved `attempt_id` (bounded ledger) or
  mints anew each admission attempt (unbounded growth at one entry per denied turn).
  `attempt_id` minting itself (source, durability, uniqueness across restarts) is
  undefined anywhere.
- *Delegated arms:* frozen `claim_delegated` creates **no** `AttemptRecord`
  (`lifecycle:1634`: "No lifecycle attempt is created for delegated work"); there is no
  attempt id to reserve. Works-ledger reservation before `claim_delegated` is still
  needed for episode attribution; the attempt-ledger/claim-sample limbs must be carved
  out for delegated shape. Landed text is universal ("before the claim").

Crash-window claim in C3 ("counts as zero history") itself holds: history is derived from
handed-store `attempts()`, and an unclaimed reserved id has no attempt record. ✓

### 3.4 C4 deterministic identity: nonce mint, terminality home, rendering, `open_scope`

- *Nonce source/durability:* `episode_nonce` is a durable `RegistrationRecord` field and
  §13 says "nonce minted at episode creation", but no minting transaction or counter is
  named (no nonce counter field exists in `BudgetCounters` §2:325–329). If minting is
  in-memory/randomness-based and the registration tx crashes before commit, a re-mint
  could collide with an in-flight reservation from the crashed attempt (same work_id +
  source key → dedupe onto the wrong episode). Mint must be a persisted counter advanced
  in the same plan tx as the pointer/registration write (§4.4).
- *Boot terminality recording:* §2:421–422 / §5.1:652–653 say "the planner records
  terminality" on `created=false` + terminal, but no field or slot records it (no
  `episode_terminal` flag on `RegistrationRecord`; `BudgetCounters` episode counts don't
  encode it; a `ResolvedCompleted` work with count < max is not "exhausted" §13). Without
  a stated home, admission (duty 13) has no durable basis to skip the episode and will
  re-claim a terminal work each turn → `InvalidTransition` → violation loop. Derivable
  per-boot from `works()` state, but the landed text asserts recording, not derivation.
- *Canonical rendering:* `work_id = "fetch:{scope}:{data}:{nonce}"` and source key with
  `|` separators (:415–416) are ambiguous when host strings contain the separators
  (`scope_key` is a verbatim namespace/identity string; `FreshnessClass(pub String)` is
  unconstrained). Frozen dedupe is by exact source-event equality (`lifecycle:826–836`),
  so an ambiguous rendering can collide two distinct identities. Escaping/length-prefix
  or a separator-forbidden validation is missing. `RegistrationId` "rendered canonically"
  (:423–425) has the same gap.
- *`open_scope` scope-set and Closed hazard (new composition finding):* §1:129–131 limits
  the engage duty to "every handle-presented namespace", but §2 sets
  `obligation_owner = validity_scope()` for **all** identities and frozen `claim_attempt`
  checks `ScopeLifecycle::Active` for execution/obligation/validity scopes
  (`lifecycle:1179–1189`) — handle-less validity strings therefore also need opening on
  any adapter not defaulting Active. Worse, frozen `open_scope` on a `Closed` scope
  **reopens and bumps the validity generation** (`lifecycle:2016–2021`): an unconditional
  engage-time `open_scope` after a completed scope-close silently resurrects the scope
  and orphans every deduped existing work (their stamped `validity_generation` is stale;
  `register_work` dedupe returns the existing record un-restamped, `lifecycle:826–836`)
  into permanent `StaleValidity` denials. The landed duty needs the Closed guard in §4.4.
  Also: `open_scope` appears in no numbered engage step (§5.1 steps 1–7 omit it).

### 3.5 C8 bootstrap recording: existence, clock point, sequence omission

Planner-before-bootstrap confirmed: host constructs `Planner` (`Planner::new`, §1),
engages (§5.1 diagram :626), then `spine.bootstrap` (:627), then records (:628–629).
Virtual now at `begin_bootstrap_window`: engage step 4 (0a re-anchoring, §5.1:667–668)
sets `virtual_now₀` before bootstrap, so stamps written by `begin` use the re-anchored
domain ✓ — *if* `begin` is called after engage. Two defects:

1. **§5.1's "exact order" host sequence (:620–631) never lists `begin_bootstrap_window()`**.
   As written, the normative boot sequence always runs with the window never begun, so
   the default-deny guard's in-window semantics (`BootstrapInFlight`) never engage and
   every cancellation takes the pre-bootstrap tombstone path — including a reentrant
   cancel from inside the host's `fetch_remote` closure during synchronous `bootstrap()`,
   which the spec's writer election forbids. The guard is host-cooperative by design
   (audit C8), but the design's own sequence must include the call.
2. `begin_bootstrap_window` has no signature, no `NotEngaged` precondition stated (called
   before engage → no virtual now exists), and the absolute deadline it stamps has no
   named home (`RegistrationRecord.critical_deadline_ms` :287 does not say absolute vs
   duration; no duration declaration home exists). `record_bootstrap_outcome` likewise
   never states the typed refusal when `outcome == Ready && evidence.is_none()`
   ("required iff" :1662), nor a window-state guard on recording itself.

### 3.6 C9 exhaustive table vs frozen enum and I3.4′

Frozen enum (`lifecycle:337–353`) has 15 variants: `Store, DuplicateWorkId, NotFound,
NotEligible(Option<WaitingReason>), ClaimConflict, StaleExecutor, StaleGeneration,
StaleValidity, OutcomeAlreadyRecorded, InvalidTransition, UnknownDefinition, Delegated,
DelegatedOutcomeConflict, ScopeClosing, StaleData`. The §6 table (:980–994) maps all 15
at claim and/or finish — exhaustiveness ✓. Denial/failure limbs vs I3.4′: `StaleValidity`
at claim → `StaleValidityDenied` (denial, no budget ✓ spec row); at finish → limb (c)
failure ✓ ("finish-time rejections after bytes spent are failures"). `NotEligible`
claim ✓ denial. `InvalidTransition` gated recheck ✓ (both outcomes are denials, so the
recheck race is benign).

Reachability defects in the reviser's table (frozen-code check):

- `finish_attempt_at` (`lifecycle:1375–1473`) can return only `NotFound,
  OutcomeAlreadyRecorded, InvalidTransition, StaleExecutor, StaleValidity, StaleData,
  UnknownDefinition, Store`. Table finish cells for `ScopeClosing` (:993) and
  `StaleGeneration` (:986) are **unreachable** (`StaleGeneration` arises only in
  CAS paths — supersede `lifecycle:1590/1625`, cancel paths :2343+; claim-time cells for
  `StaleExecutor`/`StaleGeneration`/`StaleData` are likewise unreachable from
  `claim_attempt` :1129–1266). Unmarked dead cells in a table claimed "exhaustive" invite
  an implementer to handle outcomes that cannot occur and to miss that §13 limb (c)'s
  enumeration (`StaleValidity|StaleData|StaleExecutor`, :1778) is the *complete* finish
  set — the table and §13 contradict each other on `ScopeClosing`/`StaleGeneration`.
- Delegated nuance: the landed text (§6:960–964) says scope/validity/suspension failures
  "surface as `ClaimConflict`" in `claim_delegated`. True only for the final committing
  tx (`lifecycle:1791–1870`); the pre-module-claim checks return typed `StaleValidity`
  (:1708), `ScopeClosing` (:1724), `InvalidTransition` for suspension (:1732) and
  intent-policy mismatch (:1670), `NotEligible` (:1686–1700). The planner pre-check +
  `ClaimConflictDenied`-only-when-prechecks-pass rule is sound, but the surface statement
  is overbroad and the `InvalidTransition` intent-mismatch case lands in
  `ClaimDeniedInvalidTransition` ("terminal/anchor") — a misclassification the table
  should name.
- ByteShare floors (§6:896–898): "reserved byte-token sub-bucket of `b` bytes/window …
  may spend reserved sub-bucket bytes even when the shared bucket is empty" — but
  `BudgetCounters` (§2:329) persists only `bucket_tokens[4]`; no sub-bucket balance,
  cap, or refill rate for the reserved bytes exists, so "spend when shared is empty" is
  unaccountable as written. (Bucket accrual for the main buckets is complete — §3.9.)

### 3.7 C11 floor validation: disposition precision

Landed decision (§9:1429–1436): floor valid iff record exists and `floor ≥ max m_c`;
"If unvalidatable, affected classes restart under (ii)." Prompt question — restart
*which* classes, exactly — is unanswered: with stamps of class A newer than floor and
class B all ≤ floor, does B re-anchor (against the now-suspect floor as `virtual_now₀`
lower bound) or restart too? Spec I5.2′′ says "the engagement restarts the affected
classes", and the design inherits the ambiguity. Two further composition gaps:

- *First engagement:* `PlanTx::last_virtual_ms(&self) -> i64` (§3:519) has no `Option`, so
  "a `last_virtual_ms` record exists" is unrepresentable through the port as typed; on a
  blank store `virtual_now₀` is undefined by the landed text (`ClockDecl` declares
  `initial_virtual_origin_ms` §9:1369 but §9 never routes to it).
- *Floor/stamps co-residence:* floor and stamps live in the same plan store and
  `last_virtual_ms` is updated at each stamp write (§9:1413–1414), so `floor ≥ max m_c`
  holds by construction in every untorn snapshot; the check only fires on non-atomic
  restore — worth stating so WP4 doesn't treat it as a per-engagement common path.
  Negative-elapsed interplay is correctly ordered in landed text (selected-stamp
  `wall_now < stamp.wall_ms` ⇒ restart (ii) wins over the clamp-to-0 candidate,
  :1432–1434/:1454–1456) ✓. Refill restart (§9:1440–1442) must also rewrite
  `bucket_tokens`/`bucket_last_credit_virtual_ms` in the (0a) tx — unstated.

### 3.8 C13 duty-9 attribution: logic flaw and undefined set surface

Landed duty 9 (§5.2:773–775): "attempt `executor_id` ≠ the registration's `executor_id`
(when bound) **and** not in the planner-configured executor id set for that shape →
violation". With a bound registration (`executor_id = B`) claimed by a *different
configured* executor A ∈ set: first conjunct true, second false → **no violation** —
exactly the misattribution duty 9 exists to catch escapes. The required form is a
disjunction ((bound ∧ ≠) ∨ ∉set). This reproduces audit-1 C13's own wording verbatim
(reviser faithful; the flaw is inherited, found now by composition).

Set surface: `PlannerConfig` (§1:103–104) holds at most one `Option<Arc<dyn
LoadExecutor>>` and one `TransferExecutor`, each trait exposing `executor_id()`
(§7.4:1153/1165). The "set" is therefore derivable as a singleton-or-empty per shape —
performable, but the design never states the derivation, and the empty case
(unbound registration + no configured executor for the shape) leaves §7.1 step 3's claim
`executor_id` source undefined (""? refusal?). For delegated shape there is no
`AttemptRecord` at all; duty 9 attribution via `attempts()` cannot see delegated claims
(`worker_id` lives on the work record, `lifecycle:397`) — unstated.

### 3.9 New fields beyond audit blocks

- **`declared_local_baseline`** (§1:109, §2:444–448): necessary for I1.4′ (audit C4
  mandated it). Engage step 6b (§5.1:679–683) re-baselines *every* registered query at
  engage, which covers declared identities at boot regardless of the declaration. The
  declaration only matters post-engage, and duty 10 (:778–786) never states the membership
  rule — "expected bumps (scoped resets, local-baseline reloads — planner re-baselines
  after any scope transition it performs or observes)" does not say *which* reloads count
  as local-baseline-expected. Without the rule an implementer either re-baselines any
  unattributable bump (defeating duty 10) or flags declared reloads as violations. Also
  unstated: the field is meaningful only for identities that are planner-registered
  (unregistered reads have no `TokenSample`); non-durable host redeclaration per boot
  (fail-closed if omitted) should be stated like `BudgetDecl`.
- **`scope_invalidater`** (§1:110, §10:1499–1501, §7.2:1100–1104): necessary (F16 —
  revocation retraction needs an entry point; audit C4's config block lacked it, reviser
  correctly completed it). Frozen spine surface check: `composition/spine.rs` exposes
  **no** `invalidate_scope(namespace)` — pub methods are `begin_scope` :404,
  `clear_scope` :460, `publication_allowed` :495, `publish_scoped`, `execute`,
  `bootstrap`, handle getters. A host adapter can honour the trait only as:
  *current-head ⇒ `clear_scope()` (advance + reset batch, `spine:460–471`); not-current
  ⇒ no-op Ok* (content already reset by the successor's `begin_scope`). Performable, but
  §10 presents it as a generic per-namespace invalidation with no such contract, and
  `Err` cases (transition in progress during `clear_scope`) are unmapped. §7.2's
  `None`-fallback (host must invalidate before rendering) is honestly stated ✓.
- **`SessionState` / `SessionFinishView`** (§2:317–319): necessary and exact. Minor:
  nothing states where `Complete` is set (must be planner-side at manifest fulfilment in
  the commit tx, else the finisher reading `Complete` is circular) — one sentence in §4.5.
- **Bucket accrual fields** (`bucket_tokens`, `bucket_last_credit_virtual_ms`): necessary
  for exact persistence, and the arithmetic **is** fully stated in §6 (:926–939):
  `elapsed = max(0, now − last)`, `credited = elapsed × refill_per_ms`,
  `bucket_tokens = min(capacity, bucket_tokens + credited)`, f64 carry never truncated,
  last-credit persisted in the spend tx, spend never below zero, cap discards overflow.
  ✓ (sub-bucket balance missing — §3.6/C9; `last_credit = now` regression on torn clocks
  — §3.7.)
- **`EpisodePolicy` backoff fields** (:347–348): `backoff_initial_ms` snapshots
  `BudgetDecl.backoff_ms_by_class` (§6:858) — sourced ✓; `backoff_max_ms` has **no**
  declaration home (no max field in `BudgetDecl`) and no application mechanism anywhere:
  frozen retry timing is `definition.retry_delay_ms` stamped at `finish_attempt_at`
  (`lifecycle:1451–1452`), so planner backoff can only act via the definition — never
  stated. §18's I9.1′ row accordingly overclaims a backoff home. §4.5 correction.
- Reviser additions spot-checked clean: `EvictOutcome` (§2:441), closed enums (§2:379–387),
  `shell_interactive()` API (§11:1702–1709, performable via §1 probe registry + durable
  registrations), `validate_first_use` (§7.2:1090–1093), engagement-precondition paragraph
  (§5.1:706–714 — "records the declaration" has no field/slot; harmless as constructor
  precondition prose, noted only).

### 3.10 C14 delegated adapter vs frozen trait

Frozen `DelegatedExecutor` (`lifecycle:393–418`) has seven methods: `claim`, `state`,
`worker_id`, `abandon -> Result<bool>`, `recover_claim`, `claimed_token`,
`intent_policy`. Landed §7.3 specifies four. `claim_delegated` correctness depends on
the omitted three: `recover_claim` gates re-claim after restart (:1784), `claimed_token`
enables the idempotent-reattach final-tx path (:1804–1807), `worker_id` binds the claim
identity (:1679). `abandon`'s bool contract (:399–405) is gestured at ("releases …
honestly") without the return-value rule. `intent_policy` "read from the session record"
— `SessionRecord` (§2:307–315) has no policy field; the durable source is
`RegistrationRecord.definition.started_reclaim` via plan-store lookup. All inherited
from audit C14's text; WP8 cannot implement the adapter from §7.3 alone. §4.10.

### 3.11 C15 `rotate_scope` signature

`close_scope` is fully signatured (§14:1817); `rotate_scope(... )` (:1827) elides all
parameters/returns. Performable inference (scope string; works derived from durable
registrations like `clear_scope` derivation §10) is not stated. Frozen callees exist:
`restamp_validity` (`lifecycle:1975`, pub), `begin_drain` (:2429),
`enforce_drain_deadline` (:2450). §4.11.

---

## 4. Exact correction texts (required where verdict ≠ holds)

### 4.1 C1 — sampling home, keying, executor activation contract (insert §7.1 step 2 / §7.4 / §8)

> Step 2 is the **reservation transaction** for every ordinary arm (sessionless and bulk
> alike): one plan-store transaction, before `claim_attempt`, writing the works-ledger
> entry, the attempt-ledger entry (attempt id chosen here, §13), and the durable
> `ClaimSample`. The durable claim-sample record is keyed `(attempt_id, work_id)`; the
> probe returns the bare `(token_at_claim, seq_at_claim)` pair and the planner wraps it
> with the key. `token_at_claim` is sampled in this transaction, before claim and before
> hand-off. Executor contract (§7.4): `run_load`/`run_arm` returning `Loaded` must have
> driven this arm through a load path that activates (`load`/`load_scoped`/`refresh()`
> success reload — `compute_next` + activation), never `execute()`-only or a cache-hit
> short-circuit; a load that does not activate cannot return `Loaded`. Adoption
> re-sampling overwrites the same `(attempt_id, work_id)` key.

### 4.2 C2 — WP0 preservation list (append §8)

> The merged activate paths preserve frozen behaviours exactly: pending is taken (and
> dropped) on token mismatch and on scoped expected-generation mismatch (both the
> activate-time check and `swap_in_scoped`'s check record nothing); the recorded
> activation is written before the equal-state suppressed return; `mirror_watch` and
> listener dispatch remain outside the query lock, on the notification returned exactly
> as frozen `swap_in`/`swap_in_scoped` do today.

### 4.3 C3 — sessionless reservation, attempt-id reuse, delegated carve-out (replace §13:1758–1760 opening; append §13)

> **Reserved before the claim:** for bulk arms in the §7.1 step-(1) fence transaction,
> for sessionless ordinary arms in the §7.1 step-(2) reservation transaction (§7.1/C1),
> and for delegated arms (works-ledger entry only — delegated claims create no M7
> attempt, so no attempt-ledger entry and no claim sample) in a plan transaction before
> `claim_delegated`. The attempt id is minted here from a persisted counter, unique
> across restarts. A reservation alone never increments any episode counter. If
> `claim_attempt` is denied, the next admission attempt for the same work **reuses** the
> reserved attempt id and re-samples under the same key (overwriting, never
> accumulating); works-ledger puts are idempotent upserts by `work_id`.

### 4.4 C4 — nonce mint, terminality home, rendering, `open_scope` (append §2 identity block; amend §1 duty)

> **Nonce minting:** `episode_nonce` is allocated from a persisted monotonic counter in
> `BudgetCounters`, incremented in the same plan transaction that writes the
> registration/pointer using it; a crashed mint consumes the value (gaps are harmless,
> reuse is forbidden). **Rendering:** every component of `work_id`, the source-event key
> and `RegistrationId` is length-prefixed (`{len}:{component}` joined by `:`); a
> component containing the separator is therefore unambiguous. **Terminality:** engage
> step 1, in the same plan transaction that observes `created=false` for a terminal work,
> sets `RegistrationRecord.episode_terminal = true` (new field); duty 13 never admits a
> terminal episode; a fresh fetch requires a new registration with a newly minted nonce.
> **`open_scope`:** at engage (new step 1a, before re-registration), for every distinct
> `validity_scope()` among durable registrations — handle-presented and handle-less
> alike — the planner reads `scope_lifecycle` via the handed store: `Active` ⇒ no-op;
> otherwise `coordinator.open_scope(scope)`. If the scope is `Closed`, the planner does
> **not** reopen it (reopen would bump validity generation and orphan deduped works);
> engage refuses typed `PlanError::ScopeClosing` for that scope's registrations.

(§2:430 cross-reference "(6b)" → "(6c)" editorial, same edit.)

### 4.5 C5 — backoff application; `Complete` producer (amend §2:347–348, §6:858, §7.2)

> Backoff applies only through the M7 definition: at registration and at boot
> re-registration the planner sets `definition.retry_delay_ms` from the episode's
> snapshot (`backoff_initial_ms`, grown as `min(initial × 2^(consumed−1), backoff_max_ms)`
> using the durable episode count), and `BudgetDecl` gains `backoff_max_ms_by_class:
> [i64; 4]` as the declaration home for the snapshot. No other backoff mechanism exists;
> frozen `retry_not_before_ms` stamping governs per attempt.
> Session state `Complete` is set planner-side in the commit transaction that fulfils the
> manifest (`committed_chunks` covers all manifest chunks), never by the finisher; the
> finisher only reads it.

### 4.6 C8 — boot sequence and window entry (amend §5.1 diagram :626–629; §11)

Insert in the §5.1 host sequence between `planner.engage(handle)` and `spine.bootstrap`:
`host/planner.begin_bootstrap_window() // REQUIRED: deadline stamps, window opens`.
Append §11: "`begin_bootstrap_window(&self) -> Result<(), PlanError>` refuses
`NotEngaged` before engage completes; it writes absolute critical deadlines
(`virtual_now + declared duration`, persisted on the registration) in one plan
transaction and opens the window for this engagement. `record_bootstrap_outcome` with
`outcome == Ready` and `evidence.is_none()` refuses typed (no recording written)."

### 4.7 C9 — table reachability, delegated surface, sub-bucket balance (amend §6 table + floors)

Table finish/claim cells: mark `ScopeClosing` finish cell and `StaleGeneration` (both
cells), `StaleExecutor`/`StaleData` claim cells: "`—` (unreachable from
`claim_attempt`/`finish_attempt_at`; `StaleGeneration` arises only on CAS paths)".
Append §6: "Delegated pre-checks before the module claim return typed errors
(`StaleValidity`/`ScopeClosing`/`NotEligible`, suspension and intent-policy mismatch as
`InvalidTransition`); only races inside the final committing transaction surface as
`ClaimConflict`. An intent-policy `InvalidTransition` is recorded as a violation against
the adapter, never as terminal/anchor." Floors: "`BudgetCounters` gains
`reserved_tokens: [u64; 4]` persisted beside `bucket_tokens`, capped at the class's
`ByteShare(b)`, refilled at `b/window_ms` under the same accrual rule, spent before the
shared bucket; the sub-bucket is restored to its declared restart state whenever the
Refill class restarts (§9)."

### 4.8 C11 — floor-invalid disposition and first engagement (replace §9:1434–1436 sentence)

> Floor validation (design decision): `floor` is valid iff a `last_virtual_ms` record
> exists (on first engagement, when `clock_epoch_id` is `None`, there is no floor and
> `virtual_now₀ = initial_virtual_origin_ms`) and `floor ≥ max m_c` over all durable
> stamps. If invalid, exactly the classes owning a stamp with `virtual_ms > floor`
> restart under (ii); classes with all stamps `≤ floor` re-anchor normally, and
> `virtual_now₀ = max(floor, min(candidate))` over surviving classes (no surviving
> candidate ⇒ `floor`). A Refill restart resets `bucket_tokens` and
> `bucket_last_credit_virtual_ms` in the same (0a) transaction. (Floor and stamps are
> co-resident in the plan store, so this check fires only on non-atomic restore.)

### 4.9 C13 — duty-9 logic and set derivation (replace §5.2 duty-9 clause :773–775; §7.1 step 3)

> Foreign-claim detection (I1.1′): … executor attribution: a violation iff
> (registration `executor_id` is bound **and** attempt `executor_id` ≠ bound) **or**
> attempt `executor_id` ∉ configured set for that shape, where the configured set is
> `{load_executor.executor_id()}` / `{transfer_executor.executor_id()}` per shape (empty
> when that executor is `None`; such a claim is impossible in-process — admission with
> an unbound registration and empty set refuses typed `PlanError::ExecutorUnconfigured`).
> Delegated claims have no attempt record: attribution there compares the work record's
> `delegated_worker_id` against the same set.

### 4.10 C14 — delegated adapter completeness (append §7.3)

> The adapter implements the full frozen trait: `worker_id()` returns the registration's
> bound `executor_id` or the configured delegated executor id (stable across restarts);
> `recover_claim(&record)` returns true iff a session for this work is `Active` under
> the same claim token in the plan store; `claimed_token(&record)` returns
> `Some("{session_id}:{session_generation}")` for that session (stable across restart);
> `abandon(&record)` returns `true` iff after the call no module claim is held by this
> executor and none by another for this operation (frozen `lifecycle:399-405`).
> `intent_policy` reads `started_reclaim` from the durable `RegistrationRecord.definition`
> (plan-store lookup by identity), never from the caller or the session record.

### 4.11 C15 — `rotate_scope` signature (amend §14:1827)

> "`Planner::rotate_scope(&self, scope: &str) -> Result<usize, PlanError>` (returns works
> restamped) runs bridge advance for `scope`, then `coordinator.restamp_validity(work_id)`
> (`lifecycle:1975`) per live work of that scope derived from durable registrations —
> **only** where `restamp_on_rotate` is declared; adoption never restamps."

### 4.12 New-field contracts (insert §10 trait doc; §5.2 duty 10; §1 field notes)

> `ScopeInvalidater` adapter contract (host over `Composition`): `invalidate_scope(ns)`
> calls `clear_scope()` iff `ns` is the current durable head namespace, else returns
> `Ok` as a no-op (already superseded); a `TransitionInProgress` from the spine surfaces
> typed. No deeper per-namespace invalidation exists in frozen M5.
> Duty 10 expected-bump rule: a token delta on a registered query is expected iff
> (a) attributable to a claimed arm/bootstrap epoch, (b) the polling interval contains a
> scope transition the planner performed (bridge entries) or observed (engage/boot), or
> (c) the identity is in `declared_local_baseline` (host-declared local reload; the set
> is host-redeclared each engagement like `BudgetDecl` and applies to registered
> identities). On (b)/(c) the `TokenSample` is updated without violation; all other
> deltas are violations. Engage step 6b re-baselines all registered queries at boot only.

---

## 5. Overall disposition

**Design approved for implementation with corrections** (§4). No correction reopens a
settled spec election; §§4.1–4.12 are completeness/precision fixes at composition seams
introduced or exposed by the revision, each with exact replacement text above. Landing
verification (Job 1) is clean: C1–C15 and F13–F17 are all present at full strength, the
C7 Home-5 placement deviation and C14/C15 trailing sentences do not weaken their sources,
and §15/§17/§18 conformed claims do not overclaim beyond the single backoff row (§4.5).
Gate order: WP0 waits on §4.2 (fold into WP0 gate); WP1 on §§4.4–4.5, 4.7; WP3 on
§§4.1, 4.3, 4.4, 4.8; WP6 on §4.6; WP8 on §§4.9–4.10. With §4 applied, the §18 freeze
recommendation's condition ("reviewers accept the revised §§2–3 signatures") can be met
on the corrected text. Nothing else in the design requires change before WP0.
