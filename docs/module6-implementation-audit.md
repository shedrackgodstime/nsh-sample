# Module 6 Implementation Audit — Reference Server (`server_truth`)

**Verdict: FAIL for the M6 reference-implementation freeze scope**
(freeze withheld pending repair of the §13(a) defects). **M4/M7 frozen
scope: PASS, untouched** — no change to `delivery/mod.rs` or any frozen
client code was required or made; `lib.rs` only adds `pub mod
server_truth`. The defects below are all in the new receiver/bridge
code and its tests, not in frozen semantics.

Method: independent source-level trace of every mutation path in
`crates/app-model/src/server_truth/mod.rs` (1540 lines, single
`Mutex<Inner>` serialization domain, lines 313–398) against
`docs/module6-invariant-specification.md`, `docs/client-server-truth-contract.md`
rev. 3, and `docs/module6-boundary-investigation.md`; the dispositions
doc was treated as claims to verify, not evidence. 24 temporary
public-API probes (`probe_audit_scratch.rs`, P01–P24) were run and
deleted; see §12. No implementation code was modified (md5-verified,
§14).

Runs: `cargo test -p app-model` — 163 lib + all integration suites
incl. 4 `server_truth` tests + doc-test, all pass.
`--features tokio-watch` — 165 lib, all pass.
`bash scripts/check-boundaries.sh` — exit 0 (`boundaries ok`; script's
own known-violation banner for `App.tsx` is pre-existing).

---

## 1. Q1/Q2 acceptance atomicity

Structure is sound for the honest paths: one lock per public method
(e.g. `receive` 657), dedupe-check → classify → insert → (sync)
`commit_apply` all under it; `commit_apply` (595–610) assigns revision
inside the lock at commit. Terminal inserts consume **no** revision
(`insert_terminal` 612–631: touch, no `revision += 1`) — confirmed by
probe P24 (snapshot revision stayed 1 after a terminal). Only
`commit_apply` and rotation (1162) advance revision; the log therefore
has strictly increasing revisions and stays consistent with
`entity.version` (= revision of last apply, 597).

Every `receive` branch was traced: duplicate-canonical (662),
duplicate-minimal (692), mismatch (668/698), generation-stale
(724–727), unknown-class (736), contract (738–740), validator-invalid
(744–746), validator-remedy strong capture (751–772) / weak return
(748–749), sync apply (779→813), async capture (780–809) — each
distinctly distinguishable, dedupe inserted exactly once per creation
site (all under the lock, `entry`/insert after absence check).
Revision-free pausing/resuming holds (suspend/resume touch only).

`touch()` (commit_seq watermark, 380–382) discipline is **at-least-once
on the main mutation paths, but not uniform**:

- Exactly once: `insert_terminal`, mismatch-new-presentation (650),
  UA capture, async capture, sync apply, suspend-success,
  abandon-success, downgrade/expire, grant/revoke.
- Zero on mutating paths: `seed_generation_head` (1177–1179),
  `register_class` (409–419), `set_art_enabled` /
  `set_eligibility_enabled` (424–434), weak-UA return and
  future-generation return (both leave an **envelope** inserted at
  714 with no touch), resume's class-missing return burns the nonce
  (1013) with no touch. Probe P01: watermark unchanged across seed /
  register / both flag flips; grant advanced it. Spec I1.4 lists flag
  transitions among seq-advancing commits — a freshness consumer
  comparing watermarks across a flag flip or head seed is lied to.
- More than once: rotation abort touches twice (quarantine touch in
  `apply_captured` 922 + explicit 1138); rotation success touches
  once per dispositioned op plus once at the end (1173), while
  suspended-op terminalization inside the loop (1154–1156) has no
  per-op touch. Harmless for ≥-freshness, breaks any exactly-once
  watermark accounting.

## 2. Fingerprint / dedupe / presentations / incarnation

- Fingerprint (`Envelope::fingerprint`, 105–120) covers scope, op,
  fact class, entity, base, seq, contract, command, payload, kind —
  but as a `|`-joined string with plain-interpolated fields. It is
  **not injective**: probe P22 constructed two different envelopes
  (fc=`doc`, entity=`d1|None`) vs (fc=`doc|d1`, entity=`None`) with
  byte-identical fingerprints; the second presentation (unknown
  class, different entity) returned `Applied{duplicate:true}` instead
  of mismatch/terminal. I3.1's exact-bytes claim is false for crafted
  `|`-bearing ids; no length-prefix/escaping exists.
- Presentations: keyed `(ScopedId, presented_fp)` with the **full
  fingerprint string** as key (319, 651) — spec I3.2 requires
  digest-only retention. No incarnation or alg-id is stored (value is
  a bare `bool` definitive flag), so I3.2/R6-1 re-derivation
  predicates on incarnation cannot be discharged; basis derivation
  itself (canonical-terminal flag copied 664–667, minimal-terminal
  flag / Applied→true 694–698, Accepted basis→true) matches the
  spec's derivation *values*.
- Coupling to canonical purge is correct where it exists: downgrade
  retains presentations (probe P19: still `Presentation` after
  downgrade); minimal expiry purges them with their basis (1237) —
  no orphan leak on those two paths. Bound counting is global per
  scoped id (645–649), plain beyond bound — acceptable only under the
  spec's unauthenticated-deployment declaration, which the code does
  not state (no principal exists anywhere in `receive`).
- Incarnation allocation: every dedupe creation site allocates
  (`insert_terminal` 619, UA capture 752, async capture 796,
  `apply_now` 825) and transitions preserve it. **But
  `incarnation_of` is never cleared** (369–378; expiry at 1235 only
  inserts `expired_ids`), so after minimal expiry + rebirth the new
  record reuses incarnation 1 — probe P09 (`minimal_tombstone_info`
  = `(1, "exact-v1")` before and after rebirth). Spec I6.2(b)
  requires expiry-and-rebirth to create a *new, never-reused*
  incarnation. The envelope side-table has the identical defect with
  worse effect: `envelopes.entry(...).or_insert` (714) runs *before*
  the generation check and is never purged, so (a) future-generation
  presentations leave residue (externally `Unknown`, internally
  stored), and (b) async rebirth / post-future-gen execute applies
  the **first** envelope's entity, not the presented one — probes
  P10/P11: redelivery naming entity `d2` applied to `d1`, `d2` stayed
  absent. Sync rebirth is unaffected (env passed directly).

## 3. Conflict classes

- `classify_apply` (494–566) is genuinely read-only w.r.t. committed
  state (only clones/reads; validator call is the only possible
  side-effect channel, via statics). The "pure-read probe" claim at
  788 is accurate for committed state; the probe result is then
  discarded and recomputed at execute — TOCTOU is handled *in
  structure* by apply-time revalidation (§4), but see the payload
  defect there.
- RejectOnConflict: the `version == 0 && !tombstone && fields/facts
  empty` branch (515) is equivalent to "unseen" in this code (every
  committed entity has version ≥ 1), so create requires base
  `None|Some(0)`, nonzero unseen base rejected (probe P03 ✓ I7.4),
  existing/tombstoned requires exact base — probe P03: stale
  pre-delete base rejected, base == tombstone version resurrects,
  delete of unseen entity with `None` creates a tombstone. All
  spec-consistent.
- ClientSequenceOrdered tie: `seq < last` rejects (529), so
  `seq == last` from a different op **applies** (probe P04). This
  matches the Q6 table's "ties broken by server arrival" rule; the
  table's "newer than" wording contradicts it — spec ambiguity, not
  an implementation deviation. `client_seq: None` silently defaults
  to 0 (527, 563).
- AppendOnly: validation-then-append under one lock via
  `append_apply` (568–593) is atomic; duplicate facts dedupe by
  scoped id at the `receive` layer. Delete → `delete_not_supported`
  ✓. Note `classify_apply`'s AppendOnly arm (534–536) is dead code
  (all callers route AppendOnly to `append_apply`).
- ServerOrdered delete/resurrect cycles work, but `Delete` clears
  fields only (553–556): **facts survive deletion and resurrection**
  (probe P05). Spec Q7 fixes tombstone state as deleted-marker; it
  does not explicitly state facts are cleared — flagged as a minor
  spec-conformance gap (§13c), observable in catch-up state.
- Deletion-policy check order: conflict rejection precedes
  `delete_not_supported` (521 before 539) — both are definitive
  terminals, only the code differs.

## 4. Async / ART

- Capture-time probe (783–793) terminalizes stale/invalid async ops
  at capture (probe P24 ✓); applicable ops capture `Accepted`.
- Execute revalidates (901–905) — but with
  `payload = format!("{:?}", env.kind)` (900), **not the original
  intent payload**, because the side-table envelope never stored
  command/payload. Probe P06: a payload-sensitive validator
  (`Invalid` if payload starts with `"Put"`) accepted at capture
  (`"p1"`) and terminalized at execute (Debug string) — and
  symmetrically, a payload-invalidating condition present at capture
  is invisible at execute (capture catches it, but ART closed-check
  revalidation at execute is meaningless). Same substitution in
  `resume` (1020). This breaks R4-2 revalidation-against-operation.
- ART execute failure → `Quarantined` + `art_enabled=false` flip
  (916–923) ✓; flag flip verified working (probe P20: next capture
  `art_issued:false`). Non-ART failure → `Terminal` with
  `definitive = Strong && eligibility` (925–931) ✓ in shape.
- **ART issuance eligibility is not enforced**: `AuthorityRecord::
  validate` (169–177) accepts `art_eligible=true` for
  RejectOnConflict and ClientSequenceOrdered (probe P07), i.e. for
  classes whose apply-time condition (base/seq still current) is
  non-capture-decidable — exactly the I1.5 barred shape. The shipped
  unit test enshrines a RejectOnConflict ART capture that then
  quarantines; per spec that occurrence *is* the non-conforming-
  capture incident, but conforming capture must never issue such ART
  in the first place.
- `suspend()` on ART refuses (944) ✓ (probe P20). Collapsed resume
  hardcodes `art_issued=false` (1036) — safe: every path that can
  reach suspended state is non-ART (suspend refuses ART; capture-
  direct sets `art_issued:false` 764), and `check_signal` requires
  `!capable`. No ART record can reach collapsed resume (verified by
  state trace + P20/P21).
- Resume revalidation failure terminalizes (1026–1033) — **including
  when the failure is `needs_remedy`** (probe P06: kind-based
  `NeedsRemedy` validator → resume returns definitive
  `Terminal{needs_remedy}` instead of remaining UA-suspended).
  Likewise `apply_captured` terminalizes/quarantines on
  `needs_remedy` rather than suspending. A still-UAsituation is not
  an inapplicability proof.

## 5. UA

- Capture-direct fence=1 (763) and challenge
  `ua-{scope}-{op}-1` (770) are consistent; `suspend()` increments
  fence first then formats the challenge with the new fence value
  (946–950), so `check_signal` fence equality (977) holds on both
  paths. Probe P21: replay after resume rejected; replay of a prior
  suspension's signal after re-suspend rejected (fence 3 ≠ 1);
  nonces single-use via `used_nonces` on resume-success and abandon
  paths. (`resume` inserts the nonce *before* the class check, 1013
  vs 1018 — a nonce presented for a deregistered class is burned;
  classes cannot be deregistered via the API, so unreachable.)
- `suspended_code` equality is checked (982) ✓. `Signal.principal`
  is never compared to anything (grep: field 263 written by callers,
  read nowhere) — principal authentication is entirely host-side, as
  the module docstring (17–19) declares; within the in-process
  reference trust model this is the documented boundary, but the
  type invites believing a binding exists.
- Weak-class UA creates **no record** (748–749; probe P15: status
  `Unknown`, watermark unchanged, redelivery re-validates). Spec
  I6.2(b′) ("no record-free UA") sits inside the strong-class clause
  definition and I6.2(g) defines weak as "anything weaker", so this
  is defensible *only* as a declared weak-class endpoint; the weak
  discoverability/resume semantics then necessarily do not exist
  (no suspension to resume — `resume` will `InvalidSignal`). The
  code comment (74–75) declares this; the dispositions doc does not
  mention it. Tension recorded in §13(b/c).
- Abandon hardcodes `definitive:true` (1079) for both suspended and
  capable paths, **including Weak classes** (probe P15: Weak capable
  abandon → `Terminal{abandoned, definitive:true}`). I10.3(d)'s
  eligibility list includes abandonment only under strong-class +
  eligibility-flag conditions. Acceptance-time terminals
  (`insert_terminal` callers in `receive`) hardcoding `true` are
  defensible (tx-recorded canonical terminal is the I6.1 base case);
  abandonment is in the enumerated conditional list and is not.
- Fence increments exist only in `suspend` (946) and non-collapsed
  `resume` (1048). Spec I6.2(b) requires increments on *every*
  capability transition: abandonment, rotation drain-apply,
  rotation terminalization, collapsed resume — none increment
  (grep-confirmed). In-process this is unobservable (state predicates
  gate everything), so it is a letter-of-spec gap, not a live hole
  in the reference.

## 6. Rotation

- `rotate_generation` (1089–1175): non-advancing target rejected
  (1092–1094) ✓; pending = `Accepted` under old-head scope only
  (1099–1107); capable non-ART drain via `apply_captured` may land
  Applied or Terminal-by-revalidation ✓; suspended terminalized
  `rotation` with Strong&&eligibility definitive (1152–1156) ✓
  (fence/touch caveats in §1/§5); head+epoch+revision+log commit
  together (1160–1171) ✓-shaped.
- **Quarantined ART does not block later rotation.** The doc comment
  (1085–1088) claims it does; the code's `art_blocked` computation
  (1109–1113) is dead (`is_some_and(|_| false)`), the drain loop only
  sees `Accepted` records, and once an ART op is quarantined it is
  invisible to rotation. Probe P08: rotate 1→2 aborted (a2
  quarantined), rotate 1→3 aborted (a3), rotate 1→4 then **succeeded**
  with a2/a3 `Quarantined` in the old generation, undispositioned.
  Spec I1.5/I9.2(c): the record blocks rotation until dispositioned
  under its declared consequence.
- **Abort counter is keyed `(namespace, new_generation)`** (1133),
  incremented per abort, removed on success under the same key
  (1172 — that part is consistent). But spec requires a *cumulative
  per-generation* (old-generation) counter: varying the target
  resets the count (probe P08: aborts against targets 2, 3 never
  accumulated; `rotation_unavailable` stayed false). With a fixed
  target the bound is reachable (probe P23: 3 aborts →
  `unavailable=true`), but `unavailable` is a per-**namespace** set
  (330, 1095) that is never cleared — after the bound, *every* future
  rotation for that namespace returns `rotation_unavailable`
  forever, and any still-`Accepted` ART op (probe P23: a5) is
  stranded permanently. Spec: declaration is per generation, and a
  clearing rule (or its permanent consequence) must be declared.
- Head adoption: unseeded namespaces adopt the first presented
  generation as head (720–723; documented in-code and in
  dispositions). `seed_generation_head` (1177–1179) has no
  monotonicity guard and no touch — probe P18: seeding 5 then 2
  lowered the head (gen-3 op became future). I9.1 head monotonicity
  is thus deployment-discipline only.

## 7. Purge / minimal / rebirth

- `downgrade_before` (1187–1222) and `expire_minimal_before`
  (1225–1241) have the right shape: only Applied/Terminal downgrade
  (`Accepted` never purged, I10.2 ✓), minimal tuple carries
  incarnation + alg + definitive (1208–1217), epoch bumps, expiry
  inserts `expired_ids` and purges presentations (1235–1237).
  Post-expiry stale-gen definitive=false (725) ✓ probe-tested by
  shipped test; post-expiry `gen == head` redelivery re-applies —
  the documented A-REBIRTH assumption (I10.3(e)), implemented
  literally, with the incarnation/envelope reuse defects of §2
  making rebirth *incorrect* rather than merely assumed-away.
- **`created_seq` is record-creation seq, never updated on
  finish.** Sites: `insert_terminal` (627, after touch ✓),
  `apply_now` (833 ✓ = apply seq), async capture (805), UA capture
  (767) — but `apply_captured` (910), resume-terminal (1030),
  abandon (1079), rotation terminal (1155) mutate state without
  refreshing `created_seq`. Downgrade/expire filter on it
  (1192–1195, 1230), so a long-captured, just-applied record is
  downgraded by a watermark from before it finished. Probe P12:
  captured at seq 1, applied at seq ~12, `downgrade_before(2)`
  immediately reduced it. The purge predicate must be finish time.

## 8. Catch-up / projection

- `catch_up` (1257–1280): grant-checked (`Revoked`), `since==0 &&
  revision>0 → NeedsSnapshot` (1267), `since>revision →
  FutureRevision` (1270, never clamped ✓ probe P24), entries
  scope-filtered with `revision > since`. Empty server `since==0`
  returns empty `Ok` (probe P16) — no rows exist to miss, so this is
  the safe direction; note `revision` here is the *global* revision,
  so any other scope's commit forces a snapshot for a fresh subset
  (conservative, spec-compatible).
- Snapshot (1243–1255) is lock-atomic at global revision, but the
  `Snapshot` struct (247–250) carries **no contract version** —
  spec I5.3/I9.x bootstrap shape is `(contract version, revision,
  entities)`.
- `ClientProjection::apply_checkpoint` (1485–1521): clone-swap
  atomicity ✓ (work on clone 1504, swap 1519; hold-fn runs pre-swap),
  duplicate/≤cursor detection ✓. But there is **no contiguity
  check**: completeness is the caller's `complete` bool, cursor is
  set to caller-supplied `to_revision` (1518). Probe P16: rev-10
  entry applied from cursor 0, and empty entries jumped cursor to 7
  — both accepted. A gap is jumped whenever the host asserts
  completeness wrongly; the applicator itself is not the guard the
  spec's checkpoint atomicity describes. Hold defers entries yet
  advances the cursor past them (deferred queue retains them) —
  outcome-equivalent to hold only if `resolve_pending` is called;
  `resolve_pending` with no deferred entries is a correct no-op
  (probe P16). Projection state is a single global cursor with
  entities keyed `(fact_class, entity_id)` sans scope (1450–1454) —
  no per-subset cursors (I5.4) and cross-scope entity collision.

## 9. Bridge (`deliver_via_server` / `status_evidence`)

- Mappings otherwise track frozen semantics: ART→
  `AcceptedResponsibilityTransferred` only on `art_issued` (1382–1385),
  non-ART accepted→`Progress{0}` (1386), definitive terminal→
  `DefinitivelyNotApplied` / plain→`Terminal` keyed on the server's
  definitive bit, never the code string (1389–1395) ✓ I6.1 shape,
  future-gen→`Retryable` (1401–1404), UA→`UserActionable` (1397–1400).
- **`ReducedApplied → TransportOutcome::Applied` unconditionally**
  (1379): the frozen attempt then completes `CertainApplied` with no
  canonical fetch. Spec I10.3(d) fetch-before-completion forbids
  presenting reduced evidence to any frozen completion path before
  the host fetches canonical state; `deliver_via_server` neither
  fetches nor documents this obligation (its doc 1369–1372 mentions
  only authenticity). Probe P14 confirmed. Same defect in
  `status_evidence`: reduced `Applied` (canonical `None`) maps to
  `ExternalOutcome::Applied` evidence (1436) — its doc comment does
  name the host fetch duty (1412–1413), but the function constructs
  the evidence itself.
- **`status_evidence` maps `Suspended → StillUncertain`** (1437–1439;
  probe P14). Spec I6.2(e) is explicit: the UA-suspended status
  answer "cannot be constructed into `StartedEvidence`" (frozen
  `ExternalOutcome` has no UA variant). No certainty lie results
  (`StillUncertain` moves nothing), but it burns the frozen
  `evidence_ref` replay slot and asserts poll-result semantics the
  spec forbids. Direct spec violation, low safety impact.
- `Quarantined → Unknown{0}` (1405–1408): acceptable against I1.5's
  "never Applied-adjacent Progress" — `Unknown` retains ownership and
  certainty; the cost is frozen budget burn per redelivery, which is
  the honest endgame for a quarantined record. Noted, not counted a
  defect.
- Both bridge functions leak the terminal/UA code string per call
  (`Box::leak`, 1390, 1398) — unbounded growth in a long-lived host.
- `status_evidence` binds `attempted_generation` from the caller
  (1419) without (and, server-side, without any ability to) checking
  it against the client record — that check lives in frozen
  `reconcile_started` (`attempted_generation != attempt_count →
  StaleEvidence`, delivery 977), so misuse fails safe. `evidence_ref`
  pass-through with no issuer namespacing (I8.3) is host duty per
  §11 non-claims. `receive` never cross-checks
  `intent.operation_id/scope` against `env` (658–659 reads only
  env + intent command/payload): an incoherent (intent, envelope)
  pair is silently accepted — host construction discipline, undocumented
  at the bridge.

## 10. Frozen-compatibility claims

No frozen code changed; no claim in `server_truth` docs misquotes
frozen lane/`record_completion`/token semantics — grep finds no
lane-succession or `record_completion` claims in the module at all
(only `ordering_lane: None` fixtures). The integration tests (§11)
genuinely run claims, started-marking, retry scheduling, UA
pause/resume, and reconcile generation-binding through the real
frozen coordinator. Two doc-level misstatements in the *new* code:
the rotation doc comment (1085–1088, quarantined-blocks claim —
false, §6) and the dispositions Q9 row repeating it; and the unit
UA test's replay comment (tests.rs:192–194) asserting behavior the
test never invokes (§11).

## 11. Test genuineness

Server-truth suites pass, but coverage is thinner than the
dispositions doc implies. Per shipped test (unit `src/server_truth/tests.rs`,
integration `tests/server_truth.rs`):

**Discriminating (would fail if the invariant broke):**
`sync_apply_and_duplicate_dedupes` (revision/entity exact);
`fingerprint_mismatch_…` (exact terminal equality; status patterns
partial — `..` skips presentation *code* check);
`reject_on_conflict_…` (exact stale terminal; fresh-apply arm only
pattern-matched but entity field checked after);
`append_only_…` (exact facts vec, exact integrity/delete codes);
`async_capture_…_art_quarantine` (exact `Accepted{true}` and
`Quarantined`); `generation_rotation_…` (exact stale/future +
status `Unknown`); `purge_to_minimal_and_expiry_provenance`
(exact `ReducedApplied{1}`, exact `definitive:false`);
`catch_up_and_projection_…` (exact `Revoked`/`NeedsSnapshot`,
cursor/hold/resolve, incomplete-checkpoint cursor unchanged —
entity mutation under the rejected checkpoint unchecked);
`handshake_version_rules` (exact errors);
`presentation_bound_…` (exact per-index definitive flags — off-by-one
sensitive). Integration: `bridge_redelivery…` (real claim/attempt
counting, `CertainApplied`, server version==1),
`bridge_conflict…` (exact `CertainNotApplied` + terminal kind
through frozen token-fenced landing),
`status_evidence_reconciles_after_crash` (crash-after-apply via
`catch_unwind`, exact `Uncertain→CertainApplied` reconcile) — all
genuine.

**Weak / non-discriminating:**
`ua_suspend_resume_and_abandon` — the "replay rejected" comment
(192) is backed by **dead code**: `replay` is constructed and
dropped (`let _ = replay`, 194), never presented. Behavior is in
fact correct (probe P21) but the shipped test would not catch a
replay regression. `ua_capture_via_validator_and_resume_collapsed`
asserts only `ResumeOutcome::Applied{..}` (no revision/entity) and
passes *because* resume revalidation sees the Debug payload, not
`"needs-input"` — it cannot detect the §4 payload defect.
`bridge_ua_pause_resume_completes` ignores the bool from
`resume_after_user_action` (caught only indirectly by the next
claim), and its own comment (230–232) admits completion rides
dedupe precedence over the still-invalidating payload.
`client_sequence_ordered_…` checks only `Applied{..}` for the
applying arm. Several `matches!(…, Suspended{..})` arms skip
code/guarantee fields.

**Untested entirely:** watermark discipline; incarnation values
(`minimal_tombstone_info`/`canonical_fingerprint` used in zero
shipped tests); weak-class UA; receive-path unknown-class and
contract-version terminals; Create-base `Some(0)` vs tombstone
bases; ClientSeq tie; delete/resurrect of facts; ART flag-flip
effect on later captures; ART suspend/abandon refusal; rotation
ART-abort path and suspended rotation terminal; resume
revalidation failure; execute `NotFound`/`NotCapable`; abandon of
capable records; `FutureRevision`; reduced-tier bridge mapping;
suspended `status_evidence`; checkpoint gap contiguity; validator
panic; fingerprint canonical-encoding collisions; expiry rebirth
at `gen == head`; presentation coupling after downgrade.

## 12. Probe results (temporary, deleted)

Scratch suite `probe_audit_scratch.rs` (24 public-API tests, run
with `--nocapture`, then deleted; §14). Confirmed behaviors cited
above: P01 watermark non-advance on seed/register/flags; P02/P22
fingerprint collision (P22 in Rust: duplicate-Applied for a
different fc/entity); P03 create/tombstone bases all spec-correct;
P04 seq tie applies, `None`→0 rejects after 5; P05 facts survive
delete+resurrect; P06 execute/resume Debug-payload substitution +
`needs_remedy` terminalized at resume; P07 ART allowed for
RejectOnConflict/ClientSeq; P08/P23 rotation past quarantined ART,
target-keyed abort counter, namespace-permanent unavailable;
P09 incarnation reuse `1→1` across rebirth; P10/P11 stale-envelope
execute after rebirth/future-gen; P12 premature downgrade by
creation-seq; P13 status returns full canonical to a wrong
fingerprint + full fingerprint echo; P14 reduced→`Applied` bridge,
reduced/suspended `status_evidence`; P15 weak UA record-free +
weak abandon definitive; P16 empty-server catch-up Ok, projection
gap-jump accepted, empty-checkpoint cursor jump; P17 validator
panic → `PoisonError` on every subsequent call (mod.rs:446);
P18 unknown-class/contract terminals definitive, seed-lowering
head; P19 presentation coupling correct across downgrade/expiry;
P20 ART suspend/abandon refused, flag flip works; P21 signal
replay actually rejected (shipped test just doesn't assert it);
P24 capture-time stale terminal, suspended redelivery→UA,
snapshot revision unconsumed by terminals.

## 13. Defect classification

### (a) Implementation defects vs spec (repair required)

1. **Revalidation payload substitution** (§4): execute/resume feed
   validators `format!("{:?}", kind)` instead of the operation's
   payload (900, 1020). Payload-sensitive validation is bypassed or
   spuriously triggered; envelope side-table must store
   command/payload (or execute/resume must take them).
2. **`needs_remedy` terminalized at resume/apply** (§4): revalidation
   failure mapping must re-suspend/re-issue UA, not Terminal.
3. **Rotation vs quarantined ART + abort counter** (§6): quarantined
   records must block rotation until dispositioned (dead
   `art_blocked` check 1109–1113 is not that check); counter must be
   cumulative per old generation; `unavailable` must be
   per-generation with a declared clearing rule or permanent
   consequence scoped to that generation.
4. **Incarnation reuse + stale envelope after expiry** (§2): purge
   `incarnation_of`/`envelopes`/challenges at expiry; allocate a
   fresh incarnation per rebirth; never freeze a future-generation
   presentation's envelope (move 714 after the generation check, or
   purge on FutureGeneration).
5. **Premature purge predicate** (§7): track finish-seq (update
   `created_seq` semantics on Applied/Terminal transitions in
   `apply_captured`/resume/abandon/rotation, or add `finished_seq`
   and filter on it).
6. **ART eligibility unenforced** (§4): `validate()` must reject
   `art_eligible` for non-capture-decidable classes (at minimum
   RejectOnConflict/ClientSequenceOrdered) or ART issuance must
   check the closed-world list; fix the enshrining unit test.
7. **Bridge fetch-before-completion + suspended evidence** (§9):
   `ReducedApplied`→`Applied` (1379) and reduced
   `status_evidence` (1436) must be gated on host canonical fetch
   (or refuse reduced); remove the `Suspended→StillUncertain`
   construction (1437) per I6.2(e).
8. **Fingerprint encoding not injective; presentations store full
   fingerprints without incarnation** (§2): length-prefixed/escaped
   canonical form; digest-only presentation keys carrying
   incarnation + alg-id.
9. **Watermark discipline** (§1): seed/register/flag flips must
   `touch()`; `seed_generation_head` must enforce monotonicity (or
   be explicitly deployment-precondition-only and named as such).
10. **Validator-panic poisoning** (§11 of task / mod.rs 446 et al.):
    every `lock().unwrap()` bricks the server permanently after any
    validator panic under lock (probe P17), with head/envelope
    mutations already applied pre-validator (714, 722) violating
    atomicity. Needs poison recovery (`into_inner` after
    rollback-invariant check) or panic containment at the validator
    call boundary, plus moving pre-validation mutations after
    validation.
11. **Abandon definitive hardcode** (§5): gate on Strong+eligibility
    like other I10.3(d) terminals.
12. **Status canonical leak** (§8/P13): `status` returns full
    canonical state to any presented fingerprint (1284–1337);
    `canonical_fingerprint` echoes full bytes (1354–1359). Spec
    I2.5 requires digest-form echo for host comparison and forbids
    exact-bytes echo to a mismatched presenter.
13. Minor: `Snapshot` lacks contract version (§8); fence not
    incremented on abandon/rotation/collapsed-resume (§5);
    `Box::leak` per bridge call (§9); `resume` fallback returns
    `Resumed` for non-Applied collapsed outcomes (1037–1043,
    unreachable under deterministic validators); stale
    `suspended_challenges` entries never cleaned (§5).

### (b) Documented limitations/deferrals consistent with dispositions

Single-lock in-memory domain; host-side evidence authenticity,
principal authentication, grant administration, and envelope
persistence (module docstring 14–20); head adoption for unseeded
namespaces (720–723, declared); synchronous rotation drain;
monotone `expired_ids` growth (dispositions acknowledge; envelope/
incarnation side-tables are the unacknowledged instances —
counted in (a)4 for their correctness effect, not their growth);
no restore procedure; `DefaultHasher` digest (stable within the
reference process — probe: repeated digests equal — but unspecified
across Rust versions for any future durable adapter); signal
`principal` unverified server-side (host duty, §5); per-subset
cursors claimed only as "per-subset grants" server-side — the
projection's single cursor (§8) exceeds the dispositions' claim
for `ClientProjection` only insofar as I5.4 is concerned.

### (c) Spec defects/ambiguities discovered

- ClientSequenceOrdered: "applicable iff newer" vs "ties broken by
  server arrival" — code follows the tie rule; spec should pick one
  wording (Q6 table).
- Weak-class UA vs I6.2(b′) record-free prohibition: whether (b′)
  binds weak endpoints must be stated explicitly (I6.2(g) implies
  exemptions only for retention arguments).
- Facts on tombstone/resurrect (P05): Q7 does not state whether
  append-only facts are cleared by a (non-AppendOnly) delete.
- Deletion of a never-seen entity with base `None` creates a
  tombstone (P03): I7.1/I7.4 address stale/nonzero bases; the
  `None` create-tombstone case is unstated.
- Catch-up `since==0` on an empty server returning `Ok(empty)`
  vs snapshot-on-gain literalism (P16): harmless, but I5.4's
  "gain requires fresh snapshot" has no empty-scope exception
  stated.

## 14. Restoration & freeze recommendation

Probes were a single scratch file, deleted after use. Md5 verified
byte-identical to pre-audit values captured before probing:
`server_truth/mod.rs` `1bb04320a66fa869a84caa94b002647e`,
`tests/server_truth.rs` `de73094e1fa105a0da5c8781cd081162`,
`lib.rs` `d659cd663b04f792a23f228bdf5f3902` (unit
`server_truth/tests.rs` `b39156a97847edb1045a992f7bceba06` read-only
throughout); `git status` shows the same pre-existing change set
as before the audit and no probe residue. No implementation code
or other docs were modified; nothing committed.

**Freeze recommendation.** **M4/M7: freeze stands** (untouched, and
the new bridge imposes no semantic change on them). **M6 reference
implementation: do not freeze.** Repair §13(a)1–12 (13 minor items
with them), add discriminating tests for the §11 untested list —
in particular rotation-abort/quarantine, rebirth incarnation +
envelope, finish-seq purge, execute/resume payload fidelity,
`needs_remedy` resume, reduced-tier bridge gating, suspended
`status_evidence` refusal, fingerprint injectivity, watermark
advance on deployment acts, and validator-panic recovery — then
re-audit the delta. The skeleton (single-lock acceptance
transaction, state machine, dedupe precedence, presentation axis,
minimal tier shape) is sound; the failures are localized defects
in revalidation bytes, rotation bookkeeping, retention keys, and
two bridge mappings, all repairable without touching frozen code.
