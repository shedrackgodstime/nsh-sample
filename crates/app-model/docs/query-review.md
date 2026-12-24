# Query adversarial review

Scope: `app-model::query` generic extraction. No new features were added;
one concrete writer-path panic gap was corrected.

## Concrete defect found and corrected

**Message-hook panics escaped into the publisher.** `ready_message` /
`empty_message` were called uncaught during manager prepare, which runs
on the committing/publishing thread. A panicking message hook could
panic the writer and lose an otherwise successful load. Both hooks are
now panic-isolated to `None`, preserving the loaded data/status.
Proof: `panicking_message_hooks_do_not_break_publish_or_lose_data`.

## Attacks that survived

| Scenario | Result |
| --- | --- |
| Subscribe racing concurrent publishes | Registration+replay inside delivery section; observed data strictly increasing, ending at the final value (`concurrent_subscribe_and_publish_observe_monotonic_states`). |
| Subscribe to same query from its own listener | Allowed via thread-local delivery re-entry; replay gets current state, then follows updates (`subscribe_during_dispatch_replays_current_then_follows`). |
| Listener publishes/loads another query | Works: notify runs outside the manager run lock (`listener_may_publish_other_query`). |
| Listener synchronously reloads/publishes same query | Deadlock by design constraint (delivery lock held). Documented host restriction; defer such writes. Inherited from sample contract. |
| Late `fail_refresh` after a superseding reload | Dropped by generation token (`superseded_refresh_failure_is_dropped`). |
| Failed reload after Ready | Data/status preserved, error recorded, `can_retry=false`. |
| Panicking loader / listener / bus listener | Isolated into Error state or skipped; publisher and other listeners continue. |
| Cross-section publish (two queries, one key) | All activate before any notify; first listener already observes second query's new snapshot. |
| Identical reload | Deduped at swap-in; no notification. |
| Dropped subscription | Removed for future swaps. A notification already captured at swap may still deliver in that in-flight round (documented). |
| Unregister during an in-flight run | In-flight cloned registrations may complete that round; later changes no longer reload it. Host must not rely on instantaneous cancellation. |

## Host obligations (explicit, not generic guarantees)

- `Query::execute` is a pure source read: no commits, publishes, or
  manager callbacks from inside loaders (loaders run serialized under
  the manager prepare phase on the publisher thread).
- `Output` equality must be reflexive/stable for dedupe (e.g. NaN
  outputs will republish).
- Offline gating around `refresh` is host-owned: known-offline attempts
  should use `begin_refresh` + `fail_refresh_no_retry`, not offer retry.
- `refresh` commit closures must actually persist through the source
  and publish its change keys; the manager's settling reload assumes it.
- `ChangeSource` guards must unsubscribe on drop; manager keeps its
  subscription guard for its lifetime.
- Empty `dependencies()` means manual load only.

## Completeness corrections (post-review)

- **Local subscriptions implemented generically** (`subscribe_local`):
  std-only thread-local registry, replay/panic isolation preserved,
  shared-before-local ordering, per-listener last-seen sequence prevents
  duplicate delivery when subscribing during shared dispatch.
  `LocalSubscription` is non-`Send` and drop verifies the owning thread.
  NSH JS posting remains in the NSH adapter, not app-model.
- **Tokio watch implemented as optional feature** `tokio-watch`:
  mirrors every successful swap at swap-in, before listener dispatch.
  Default build stays dependency-free.
- **`fail_refresh_no_retry` is public intentionally** in app-model:
  generic hosts own connectivity gating outside this crate (sample
  keeps it crate-internal because only its runtime calls it).
- Sample diagnostics recording and sample query definitions/AppCore
  composition remain app-owned; no generic diagnostics sink was added.

See `query-completeness-investigation.md` § Final decisions.

## Boundary confirmation

Query owns per-section snapshots and reload lifecycle only. It does not
own Command outcomes, Readiness availability/scope, Delivery, DataSlot
presentation, sync/reconciliation policy, or retry scheduling beyond
the snapshot `can_retry` fact (with offline suppression).

## Verdict

**Provisionally freeze** `app-model::query` with the documented host
contract above, as amended by the completeness corrections. Evidence:
26 unit tests in `src/query/tests.rs` (18 review tests + 6 local-subscription
tests + 2 handle-drop-order tests; +2 Tokio tests under the feature)
plus the independent custom-source adapter in
`tests/query_second_adapter.rs`. Full `cargo test -p app-model` passes
(69 unit + 17 integration + 1 compile-fail doctest);
`--features tokio-watch` passes (71 unit + 17 integration + 1 doctest).
Default-feature `cargo tree` shows no Tokio dependency.

Marker verification: `LocalSubscription` uses
`PhantomData<(Rc<()>, T)>` (a `fn()` pointer marker would remain
`Send + Sync`); the compile-fail doctest on `subscribe_local` proves
moving the handle to another thread is rejected.
