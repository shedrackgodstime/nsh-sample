# Readiness review

## Principle applied

Readiness describes completed-data availability for the current scope.
It does not by itself permit/forbid offline work, schedule retries, load
data, sync, or present errors/copy.

## Valid transition model

Snapshot = `(phase, scope, availability)`.

| Current | Event | Result |
| --- | --- | --- |
| any | `begin_scope(ns)` | `Starting`, new token, `Unknown` |
| any | `clear_scope()` | `Unscoped`, no scope, `Unknown` |
| `Starting` | `baseline_loaded(a)` | `Reconciling`, availability `a` |
| `Reconciling` | `baseline_loaded(a)` | `Reconciling`, availability `a` (no implicit failure) |
| `Degraded` | `baseline_loaded(a)` | availability `a`; `Unknown` → `Blocked`, otherwise `Degraded` |
| `Blocked` | `baseline_loaded(a)` | availability `a`; available → `Degraded`, otherwise `Blocked` |
| `Ready` | `baseline_loaded(a)` | ignored (late historical report) |
| any scoped | `reconcile_started` | `Reconciling`, availability unchanged |
| any scoped | `reconcile_succeeded(a)` where `a != Unknown` | `Ready`, availability `a` |
| any scoped | `reconcile_succeeded(Unknown)` | ignored (contradictory success) |
| `Starting`/`Reconciling`/`Degraded`/`Blocked` | `reconcile_failed` | available data → `Degraded`; `Unknown` → `Blocked` |
| `Ready` | `reconcile_failed` | ignored; a new attempt must start first |

All events carrying a non-current token are ignored in every phase.

## Concrete defects found and corrected

1. **Known-empty conflated with unknown/no baseline.** The former
   `baseline_loaded(bool)` / `baseline_usable` could not distinguish a
   completed empty load from no available snapshot, and a later failure
   therefore misdescribed known-empty as blocked/no-data. Replaced with
   `DataAvailability::{Unknown, KnownEmpty, KnownPresent}`.
2. **Baseline report during reconciliation implied failure.** A second
   `baseline_loaded(usable=true)` while `Reconciling` flipped to
   `Degraded` before any failure. Now it updates availability only.
3. **Late failure could downgrade `Ready`.** Same-scope out-of-order
   events had no attempt boundary. `reconcile_failed` is now ignored in
   `Ready`; `reconcile_started` begins a new attempt.
4. **Success invented availability.** `reconcile_succeeded` forced
   usable=true without saying whether authoritative data was empty or
   present. It now requires `KnownEmpty`/`KnownPresent`.
5. **Control-oriented helpers.** `is_blocking` / `can_retry_silently`
   encoded permission/retry policy in readiness. Removed; consumers
   match descriptive phase/availability, while Query owns retry
   affordance and hosts/sync own retry scheduling.

## Ownership boundaries

- Readiness owns: current scope token, aggregate phase, data
  availability, stale-event rejection, token currency for commands.
- Query owns: per-section data/status/refreshing/error/message/retry.
- Host bootstrap owns: performing local load and reconciliation and
  feeding events.
- Sync/host owns: delivery/retry scheduling.
- Presentation owns: rendering phase/availability (read-only snapshot).

`ScopeAuthority` on the coordinator is intentional: commands need the
identity answer “is this token current?”, while readiness phase remains
descriptive and does not gate current-token commands.

## Concurrency requirements not provided by the coordinator

- The coordinator is `&mut`-owned and not internally synchronized; the
  host must serialize all calls from one owner/actor/lock.
- Authority checks are point-in-time. A scope switch after a command
  executor's check but before commit is not prevented by readiness:
  host must serialize switch-vs-command-commit or re-verify the token
  atomically in the command transaction.
- Same-scope event ordering is protected only at attempt level by the
  `Ready` failure guard; concurrent duplicate reconcile attempts under
  one token still require host serialization/attempt discipline.

## Evidence

- Unit tests in `src/readiness/mod.rs`: lifecycle, known-empty vs
  unknown, scoped degradation, stale switch/clear, duplicates,
  out-of-order failure/success/baseline events, authority in `Blocked`.
- Integration `tests/readiness.rs`: coordinator as command
  `ScopeAuthority` across a scope switch; background commands unaffected.
- Independent event-log host `tests/readiness_contract.rs`: replays
  ordered event scripts without sample types or command adapters and
  asserts every prefix snapshot.
