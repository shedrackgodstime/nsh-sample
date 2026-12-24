# Query completeness investigation

Question: is `app-model::query` behaviorally complete enough to freeze,
compared with the full sample-core Query contract? This note compares
behavior, not just missing type names. No implementation is proposed.

## Behavioral comparison

| Area | Sample-core | app-model | Difference |
| --- | --- | --- | --- |
| Snapshot state machine | Frozen `Unresolved/Loading/Ready/Empty/Error` matrix, `refreshing` separate, prior outcome preserved on refresh/failure | Same | None known. |
| Manager lifecycle | Prepare all → activate all → notify all under `run_lock`; identical swaps deduped; sequence coalescing on dispatch | Same | None known. |
| Refresh supersede | Generation token; commit reload supersedes; late `fail_refresh` dropped | Same | None known. |
| Shared subscriptions | Replay + registration in delivery section; same-query subscribe re-entry allowed; observed already-swapped state | Same | None known. |
| Local subscriptions | Thread-local non-`Send` listeners, replay/updates/drop | Absent | **Material gap for embedded/single-thread hosts.** See below. |
| Tokio watch mirror | Optional feature; sender updated in `swap_in` before dispatch | Absent | Async consumers cannot observe every swap or rely on `changed()` wakeups. |
| Diagnostics | Bounded observable `DiagnosticFeed`; repo records commits, query definitions record loads, runtime records refresh attempts | Absent from Query | No retained event history; only current snapshot error is observable. |
| Message-hook panics | `ready_message`/`empty_message` called uncaught on writer path | Panic-isolated to `None` (review fix) | app-model is intentionally more robust than sample here. |
| `fail_refresh_no_retry` visibility | `pub(crate)` | `pub` | app-model is broader; freeze decision should confirm this is wanted. |
| Sample definitions/composition | Session/Profile/Lessons/Bookmarks queries, AppCore registration, facade pending-refresh/connectivity | None (generic source only) | Correctly app-owned; not a Query-core gap. |

## `subscribe_local` behavioral contract (sample)

Mechanism: a global thread-local registry keyed by query id holds
`Rc<dyn Fn(&dyn Any)>` listeners. The callback is erased to `dyn Any`
and downcast to `QueryState<T>` (ids are unique, so it cannot miss).
ObservableQuery handles remain `Send + Sync` because the non-`Send`
callbacks live outside `ObsInner`.

Lifecycle details that matter:

1. **Registration/replay:** `subscribe_local` runs in the delivery
   section (same re-entry rule as shared subscribe), allocates an id
   from the shared `ObsInner.next_id` space, registers in the subscribing
   thread's local registry, then replays the current snapshot with
   panic isolation. Register-before-replay prevents a miss window.
2. **Ordering:** shared listeners run first (captured at swap), then
   local listeners are cloned from the *dispatching thread's* registry
   and run. Ordering across kinds is by kind, not subscription time.
3. **Thread affinity:** locals are only invoked when `dispatch` runs on
   the thread that subscribed them, because the registry is
   thread-local. Sample/NSH assumes writes dispatch on the engine
   thread. A publish dispatched from another thread silently does not
   reach locals (and sequence coalescing may skip past their turn).
4. **Drop:** dropping the subscription on a different thread than the
   subscribing thread leaves the entry registered on the owning thread.
   Correct use requires subscribe/drop on the same thread; misuse leaks
   a live callback rather than failing visibly.
5. **Re-entrancy asymmetry (potential duplicate):** dispatch clones
   locals *after* shared callbacks. If a shared listener subscribes a
   local listener during dispatch of sequence N, the local gets the
   replay of N immediately, then the already-in-progress dispatch clones
   locals and invokes it again with N. A local subscribing during the
   local phase only gets the replay (list already cloned). This
   asymmetry is observable sample behavior that a generic contract must
   either preserve deliberately or fix/document.
6. **In-flight capture:** locals are cloned out before invocation, so
   subscribe/unsubscribe during local callbacks affects later rounds,
   mirroring shared-listener capture semantics.
7. **Panic isolation:** replay and dispatch catch listener panics; the
   erased downcast `expect` panic is also isolated by the dispatch catch.
8. **Lifetime:** entries live in thread-local storage until dropped on
   that thread or the thread exits, independent of ObservableQuery clones.

## Is local observation generic?

Yes as a capability: single-threaded embedded hosts commonly have
non-`Send` UI callbacks (NSH JS `Rc` callbacks are one instance). The
generic part is std-only thread-local registration keyed by query id;
no NSH types are required. The NSH-specific part is only the ext
adapter posting converted snapshots to JS.

Reasons to include it in app-model before freeze:

- Without it, embedded hosts cannot use Query publicly at all via
  callbacks; polling/`snapshot()` changes delivery semantics (misses
  replay/coalescing guarantees and synchronous-on-writer delivery).
- A Send-bridge adapter cannot hold an `Rc` callback at all, so this is
  not merely convenience API surface.
- The sample's ext boundary script enforces exactly one
  `subscribe_local` call site, showing it is core infrastructure used
  through an adapter, not app policy.

Reasons to design carefully before including:

- Thread affinity and wrong-thread drop are silent-failure hazards.
- The shared→local subscribe duplicate (above) needs a decided rule.
- Global thread-local registries accumulate by query id; long-lived
  handles/subscriptions need drop discipline.
- Ordering kind-before-kind (shared, then local) should be explicit.

## Tokio watch behavior (sample)

With feature `tokio-watch`, `ObsInner` owns a `watch::Sender` initialized
to `Unresolved`. `swap_in` calls `send_replace` before dispatch, after
dedupe. Therefore:

- `borrow()` reflects the latest swapped state even before/independent
  of listener dispatch;
- `changed().await` wakes on every successful swap, including states
  shared-listener dispatch may coalesce away;
- panicking listeners cannot prevent async consumers seeing the state.

Without it, an async consumer must bridge via `subscribe`, losing
per-swap wakeups and racing dispatch coalescing. That is an integration
difference, not a snapshot-semantics difference.

## Diagnostics behavior (sample)

`DiagnosticFeed` is itself an `ObservableQuery<Vec<DiagnosticEvent>>`
(bounded history, `Unresolved` until first event). Producers are
outside QueryManager: Repository records commit success/failure with
changed keys/duration, query definitions call `record_query` during
execute, and the async facade records refresh Started/Finished.
QueryManager's own contribution is only loader-panic-to-Error-state.

app-model Query therefore differs in observability history, not in
snapshot truth. A generic diagnostics port (sink trait) would be
observational only, like Command diagnostics; the sample feed,
categories, and `DataKey` changed-keys remain app composition.

## Freeze decision

**Do not freeze Query yet.** Freeze is justified only after:

1. **Local subscription decision implemented or explicitly deferred with
   a narrowed completeness claim.** Recommended: include the generic
   thread-local mechanism in app-model (std-only), with decided rules
   for thread affinity, wrong-thread drop, and subscribe-during-dispatch
   duplicate prevention. Keep JS posting in the NSH adapter.
2. **Tokio watch:** decide optional feature in app-model (depends on
   tokio `sync` only, mirroring at swap-in) vs documented downstream
   bridge. Either is defensible; silence is not.
3. **Diagnostics:** keep outside Query core; optionally define a generic
   observational sink later only if a cross-module consumer emerges.
4. Confirm `fail_refresh_no_retry` public visibility is intended for
   generic hosts (vs sample crate-internal).

With local subscriptions decided and tested, app-model Query can credibly
claim behavioral completeness for both shared (`Send + Sync`) and local
(non-`Send`) observers, with Tokio/diagnostics as optional integrations.

## Final decisions (implemented)

1. **`subscribe_local` — included generically.** Std-only thread-local
   registry keyed by query id; replay, panic isolation, and captured
   listener rounds mirror shared subscriptions. Shared listeners run
   before locals. Each local entry tracks its last-seen publication
   sequence (replay marks the current sequence), so subscribing during
   shared dispatch delivers that sequence exactly once. Delivery only
   reaches listeners registered on the dispatching thread.
2. **Same-thread ownership enforced.** `LocalSubscription` is
   non-`Send` via `PhantomData<(Rc<()>, T)>` (a `fn()` pointer marker
   would incorrectly stay `Send + Sync`; a compile-fail doctest proves
   rejection) and its drop asserts it runs on the subscribing thread.
   Thread-exit with a live handle drops on that thread before registry
   teardown.
3. **Tokio watch — optional feature.** `tokio-watch` (tokio `sync` only)
   mirrors every successful swap in `swap_in`, before listener dispatch;
   default build remains dependency-free.
4. **Diagnostics — outside Query.** No generic sink added. Snapshot
   errors remain Query truth; hosts record their own operational events.
5. **`fail_refresh_no_retry` — public.** Generic hosts own connectivity
   gating outside the crate and need the suppression path (sample keeps
   it crate-internal for its own runtime only).

Freeze status: provisional, with both independent adapters and the
Tokio-feature suite passing. NSH JS callback posting remains in the
NSH adapter; app-model contains no NSH dependency.
