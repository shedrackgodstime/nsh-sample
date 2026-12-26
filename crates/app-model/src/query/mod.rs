//! Generic observable query infrastructure.
//!
//! This is the read-side counterpart to `command`: one frozen snapshot
//! contract (`QueryState`), one query-definition shape, and one manager
//! that maintains snapshots for observers. It knows nothing about any
//! application's repository, keys, store, diagnostics, or presentation.
//! Hosts supply a source value (`S`), a change-key type (`K`), and a
//! change source (usually `ChangeBus`, or their own commit notifications
//! via `ChangeSource`).
//!
//! Snapshot contract (only path):
//! - `data` + `availability` (`None|Empty|Partial|Full`)
//! - `freshness` (`Fresh|Stale|Unknown`)
//! - `activity` (`Idle|LoadingInitial|Refreshing|Warming|SyncingLocal`)
//! - `problem` (`None|OfflineNoLocalData|RefreshDeferred|LoadDeferred|...`)
//! - `recovery` (`None|AutoWhenOnline|ConnectivityRequired|UserActionSafe`)
//!
//! Invariants: no raw error strings in snapshots, no retry-button affordance,
//! usable data is never blanked by refresh failure, offline is a normal state.
//!
//! Host contract:
//! - `Query::execute` is a pure read of the source. It must not commit,
//!   publish changes, or call back into the manager: loaders run under
//!   the manager's serialized prepare phase on the publisher's thread.
//! - Listeners run synchronously on the publishing thread. A listener
//!   may read snapshots, subscribe to the same query, and load/publish
//!   *other* queries, but must not synchronously reload/publish the
//!   same query (its delivery lock is held; defer such writes).
//! - Refresh/fetch orchestration is owned by M8; query exposes state
//!   primitives only (`begin_refresh`, typed `defer_refresh`, load/activate).
//! - Local subscriptions (`subscribe_local`) own their subscribing
//!   thread: subscribe, delivery, and drop must happen there. The
//!   returned handle is intentionally non-`Send` to enforce this.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// User-safe availability. No raw error strings. No retry affordance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    None,
    Empty,
    Partial,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Stale,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    LoadingInitial,
    Refreshing,
    Warming,
    SyncingLocal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    None,
    OfflineNoLocalData,
    RefreshDeferred,
    LoadDeferred,
    ContentUnavailable,
    ActionNeedsConnectivity,
    SyncNeedsAttention,
    UnknownRecoverable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    None,
    AutoWhenOnline,
    ConnectivityRequired,
    UserActionSafe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataOrigin {
    Unknown,
    Seed,
    LocalCache,
    RemoteApplied,
}

/// Complete, internally consistent snapshot of one query.
/// This is the ONLY query snapshot shape (no legacy/error-string path).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct QueryState<T> {
    pub data: Option<T>,
    pub availability: Availability,
    pub freshness: Freshness,
    pub activity: Activity,
    pub problem: Problem,
    pub recovery: Recovery,
    pub last_success_at_ms: Option<i64>,
    pub origin: DataOrigin,
    pub message_key: Option<String>,
}

impl<T> QueryState<T> {
    pub fn initial() -> Self {
        Self {
            data: None,
            availability: Availability::None,
            freshness: Freshness::Unknown,
            activity: Activity::Idle,
            problem: Problem::None,
            recovery: Recovery::None,
            last_success_at_ms: None,
            origin: DataOrigin::Unknown,
            message_key: None,
        }
    }

    pub fn has_usable_data(&self) -> bool {
        matches!(self.availability, Availability::Full | Availability::Partial) && self.data.is_some()
    }
}


/// A named, reusable data read. The same definition runs one-off via
/// `QueryManager::execute` and maintained via `QueryManager::observe`.
pub trait Query<S, K>: Send + Sync {
    type Output: Clone + PartialEq + Send + Sync + 'static;

    fn dependencies(&self) -> Vec<K>;

    fn empty_message(&self) -> Option<String> {
        None
    }

    fn ready_message(&self, _data: &Self::Output) -> Option<String> {
        None
    }

    /// `Ok(Some(v))` = data, `Ok(None)` = authoritatively empty.
    fn execute(&self, source: &S) -> Result<Option<Self::Output>, String>;
}

pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------
// Change notification (keys only, never payloads to trust)
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ChangeSet<K> {
    pub revision: u64,
    pub keys: Vec<K>,
}

type ChangeListener<K> = Arc<dyn Fn(&ChangeSet<K>) + Send + Sync>;

struct BusInner<K> {
    next_id: u64,
    revision: u64,
    listeners: Vec<(u64, ChangeListener<K>)>,
}

/// Synchronous change bus. Delivery happens on the publisher's call
/// stack, so when a publish/commit returns, dependent queries already
/// hold the new value.
pub struct ChangeBus<K> {
    inner: Arc<Mutex<BusInner<K>>>,
}

impl<K> Clone for ChangeBus<K> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<K> Default for ChangeBus<K> {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(BusInner {
                next_id: 0,
                revision: 0,
                listeners: Vec::new(),
            })),
        }
    }
}

pub struct ChangeSubscription<K> {
    bus: ChangeBus<K>,
    id: u64,
}

impl<K> Drop for ChangeSubscription<K> {
    fn drop(&mut self) {
        let mut inner = lock(&self.bus.inner);
        inner.listeners.retain(|(id, _)| *id != self.id);
    }
}

/// A host's existing commit-notification source adapted to the manager.
/// The returned guard must keep the source alive and unsubscribe on drop.
pub trait ChangeSource<K> {
    type Subscription: Send + 'static;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> Self::Subscription;
}

impl<K> ChangeBus<K> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> ChangeSubscription<K> {
        let mut inner = lock(&self.inner);
        let id = inner.next_id;
        inner.next_id += 1;
        inner.listeners.push((id, Arc::new(listener)));
        ChangeSubscription {
            bus: self.clone(),
            id,
        }
    }

    pub fn publish(&self, keys: Vec<K>) {
        let (change, listeners) = {
            let mut inner = lock(&self.inner);
            inner.revision += 1;
            let change = ChangeSet {
                revision: inner.revision,
                keys,
            };
            let listeners = inner
                .listeners
                .iter()
                .map(|(_, l)| l.clone())
                .collect::<Vec<_>>();
            (change, listeners)
        };
        for listener in listeners {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&change);
            }));
        }
    }
}

impl<K: 'static> ChangeSource<K> for ChangeBus<K> {
    type Subscription = ChangeSubscription<K>;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<K>) + Send + Sync + 'static,
    ) -> Self::Subscription {
        self.subscribe(listener)
    }
}

// ---------------------------------------------------------------------
// Observable query handle
// ---------------------------------------------------------------------

pub(crate) type Listener<T> = Arc<dyn Fn(&QueryState<T>) + Send + Sync>;
pub(crate) type Notification<T> = (u64, QueryState<T>, Vec<Listener<T>>);

static NEXT_QUERY_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static DELIVERY_DEPTH: RefCell<HashMap<u64, usize>> = RefCell::new(HashMap::new());
    /// Non-`Send` listeners keyed by query id, owned by the subscribing
    /// thread. Each entry tracks the last publication sequence it has
    /// seen (replay counts as seen) so subscribing during an in-flight
    /// dispatch cannot receive that same sequence twice.
    static LOCAL_LISTENERS: RefCell<
        HashMap<u64, Vec<(u64, Rc<Cell<u64>>, Rc<dyn Fn(&dyn Any)>)>>,
    > = RefCell::new(HashMap::new());
}

struct DeliverySection {
    id: u64,
}

impl DeliverySection {
    fn enter(id: u64) -> Self {
        DELIVERY_DEPTH.with(|m| *m.borrow_mut().entry(id).or_default() += 1);
        Self { id }
    }
}

impl Drop for DeliverySection {
    fn drop(&mut self) {
        DELIVERY_DEPTH.with(|m| {
            let mut map = m.borrow_mut();
            if let Some(depth) = map.get_mut(&self.id) {
                *depth -= 1;
                if *depth == 0 {
                    map.remove(&self.id);
                }
            }
        });
    }
}

struct ObsInner<T> {
    state: QueryState<T>,
    pending: Option<(u64, QueryState<T>)>,
    generation: u64,
    seq_counter: u64,
    latest_seq: u64,
    dispatched_seq: u64,
    next_id: u64,
    listeners: Vec<(u64, Listener<T>)>,
    /// Composition scope generation stamped on the current state
    /// (0 = unscoped/legacy). Stamped atomically with the swap in
    /// `swap_in_scoped`; read by `snapshot_scoped`.
    scope_generation: u64,
    /// Token-bound record of the last activation (pending swap) of
    /// this query (Module 8 §8). Written in the same lock
    /// acquisition as the token check and swap in
    /// `activate_pending*`; cleared by scoped resets. The
    /// `swap_and_notify` paths never write it.
    last_activation: Option<ActivationRecord>,
    #[cfg(feature = "tokio-watch")]
    watch: tokio::sync::watch::Sender<QueryState<T>>,
}

/// Cloneable handle; all clones observe the same query.
pub struct ObservableQuery<T> {
    id: u64,
    inner: Arc<Mutex<ObsInner<T>>>,
    delivery: Arc<Mutex<()>>,
}

impl<T> Clone for ObservableQuery<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            inner: self.inner.clone(),
            delivery: self.delivery.clone(),
        }
    }
}

pub struct Subscription<T> {
    inner: Arc<Mutex<ObsInner<T>>>,
    id: u64,
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        let mut inner = lock(&self.inner);
        inner.listeners.retain(|(id, _)| *id != self.id);
    }
}

/// Handle for a thread-local subscription. Intentionally non-`Send`
/// (via `PhantomData` over `Rc`) so a local subscription can only be
/// dropped on the thread that created it; drop also verifies this.
pub struct LocalSubscription<T> {
    query_id: u64,
    id: u64,
    owner: std::thread::ThreadId,
    _marker: PhantomData<(Rc<()>, T)>,
}

impl<T> Drop for LocalSubscription<T> {
    fn drop(&mut self) {
        assert_eq!(
            std::thread::current().id(),
            self.owner,
            "LocalSubscription must be dropped on its subscribing thread"
        );
        let _ = LOCAL_LISTENERS.try_with(|m| {
            if let Ok(mut map) = m.try_borrow_mut() {
                if let Some(entries) = map.get_mut(&self.query_id) {
                    entries.retain(|(id, _, _)| *id != self.id);
                }
            }
        });
    }
}

fn next_from<T: Clone>(
    prev: &QueryState<T>,
    result: Result<Option<T>, String>,
    state_message: Option<String>,
) -> QueryState<T> {
    match result {
        Ok(Some(v)) => QueryState {
            data: Some(v),
            availability: Availability::Full,
            freshness: Freshness::Fresh,
            activity: Activity::Idle,
            problem: Problem::None,
            recovery: Recovery::None,
            last_success_at_ms: None,
            origin: DataOrigin::Unknown,
            message_key: state_message,
        },
        Ok(None) => QueryState {
            data: None,
            availability: Availability::Empty,
            freshness: Freshness::Unknown,
            activity: Activity::Idle,
            problem: Problem::None,
            recovery: Recovery::None,
            last_success_at_ms: None,
            origin: DataOrigin::Unknown,
            message_key: state_message,
        },
        Err(_raw) => {
            // Raw error is intentionally dropped (no dev-facing leak).
            if prev.has_usable_data() {
                QueryState {
                    data: prev.data.clone(),
                    availability: prev.availability,
                    freshness: Freshness::Stale,
                    activity: Activity::Idle,
                    problem: Problem::RefreshDeferred,
                    recovery: Recovery::AutoWhenOnline,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else if matches!(prev.availability, Availability::Empty) {
                QueryState {
                    data: None,
                    availability: Availability::Empty,
                    freshness: Freshness::Unknown,
                    activity: Activity::Idle,
                    problem: Problem::None,
                    recovery: Recovery::None,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else {
                QueryState {
                    data: None,
                    availability: Availability::None,
                    freshness: Freshness::Unknown,
                    activity: Activity::Idle,
                    problem: Problem::LoadDeferred,
                    recovery: Recovery::AutoWhenOnline,
                    last_success_at_ms: None,
                    origin: DataOrigin::Unknown,
                    message_key: None,
                }
            }
        }
    }
}

/// Swap under an already-held lock (frozen `swap_in` semantics).
/// When `activation_token` is `Some` (the pending-activation path),
/// records `last_activation` in this same lock acquisition: with
/// the sequence assigned by this swap, or with the unchanged
/// `latest_seq` when the swap is suppressed as equal-state. The
/// `swap_and_notify` paths pass `None` and record nothing.
fn swap_locked<T>(
    inner: &mut ObsInner<T>,
    next: QueryState<T>,
    activation_token: Option<u64>,
) -> Option<Notification<T>>
where
    T: Clone + PartialEq,
{
    if next == inner.state {
        if let Some(token) = activation_token {
            inner.last_activation = Some(ActivationRecord {
                token,
                seq: inner.latest_seq,
                scope_generation: inner.scope_generation,
            });
        }
        return None;
    }
    inner.seq_counter += 1;
    inner.latest_seq = inner.seq_counter;
    let seq = inner.seq_counter;
    inner.state = next;
    if let Some(token) = activation_token {
        inner.last_activation = Some(ActivationRecord {
            token,
            seq,
            scope_generation: inner.scope_generation,
        });
    }
    let listeners = inner.listeners.iter().map(|(_, l)| l.clone()).collect();
    Some((seq, inner.state.clone(), listeners))
}

/// Scoped swap under an already-held lock (frozen
/// `swap_in_scoped` semantics): scope-expected mismatch suppresses
/// and records nothing; equal-state with the stamp already current
/// suppresses but (on the activation path) still records with the
/// unchanged `latest_seq`.
fn swap_scoped_locked<T>(
    inner: &mut ObsInner<T>,
    next: QueryState<T>,
    expected: u64,
    stamp: u64,
    activation_token: Option<u64>,
) -> Option<Notification<T>>
where
    T: Clone + PartialEq,
{
    if inner.scope_generation != expected {
        return None;
    }
    if next == inner.state && inner.scope_generation == stamp {
        if let Some(token) = activation_token {
            inner.last_activation = Some(ActivationRecord {
                token,
                seq: inner.latest_seq,
                scope_generation: stamp,
            });
        }
        return None;
    }
    inner.seq_counter += 1;
    inner.latest_seq = inner.seq_counter;
    let seq = inner.seq_counter;
    inner.state = next;
    inner.scope_generation = stamp;
    if let Some(token) = activation_token {
        inner.last_activation = Some(ActivationRecord {
            token,
            seq,
            scope_generation: stamp,
        });
    }
    let listeners = inner.listeners.iter().map(|(_, l)| l.clone()).collect();
    Some((seq, inner.state.clone(), listeners))
}

/// Token-bound record of the last activation (swap) of a query:
/// the pending generation token that activation consumed, the
/// load sequence it published, and its scope stamp. `None` before
/// the first activation / after a scoped reset (Module 8 §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivationRecord {
    pub token: u64,
    pub seq: u64,
    pub scope_generation: u64,
}

/// Atomic finisher sample of a query (Module 8 §8): state, scope
/// stamp, load sequence, current load token, and the last
/// activation record, all read under one lock acquisition.
#[derive(Clone, Debug, PartialEq)]
pub struct FinisherSample<T> {
    pub state: QueryState<T>,
    pub scope_generation: u64,
    pub seq: u64,
    pub current_token: u64,
    pub activation: Option<ActivationRecord>,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> ObservableQuery<T> {
    pub fn new() -> Self {
        Self {
            id: NEXT_QUERY_ID.fetch_add(1, Ordering::Relaxed),
            inner: Arc::new(Mutex::new(ObsInner {
                state: QueryState::initial(),
                pending: None,
                generation: 0,
                seq_counter: 0,
                latest_seq: 0,
                dispatched_seq: 0,
                next_id: 0,
                listeners: Vec::new(),
                scope_generation: 0,
                last_activation: None,
                #[cfg(feature = "tokio-watch")]
                watch: tokio::sync::watch::Sender::new(QueryState::initial()),
            })),
            delivery: Arc::new(Mutex::new(())),
        }
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub fn snapshot(&self) -> QueryState<T> {
        lock(&self.inner).state.clone()
    }

    /// Scope-invalidation reset (composition contract §6.5): return
    /// this query to the initial no-data state (`Availability::None`), stamped with
    /// `stamp_generation` (the new scope), and notify listeners.
    /// Bumps the load generation and clears the pending slot, so any
    /// in-flight prepare from the old scope is superseded and will
    /// be rejected by `swap_in_scoped`. This is the initial state
    /// every query already starts in — no lifecycle semantics
    /// change; it exists so a scope switch can
    /// invalidate-before-exposure (§6.5 rule 2) without hosts
    /// reaching into Query internals.
    ///
    /// Visibility: `pub(crate)` — reset is a composition-spine
    /// operation only. Public reachability would let any caller
    /// erase scoped truth outside the switch barrier (audit B4).
    /// Deviation from the frozen four documented in
    /// composition-contract §11: additive method, no frozen
    /// semantics changed.
    pub(crate) fn reset_to_initial_scoped(&self, stamp_generation: u64) {
        if let Some(notification) = self.reset_to_initial_deferred(stamp_generation) {
            self.mirror_watch(&notification.1);
            self.dispatch(notification);
        }
    }

    /// Reset without dispatching or mirroring: returns the
    /// notification to mirror/dispatch later (composition §6.5
    /// atomic invalidation: all queries are swapped first, then
    /// mirrored, then dispatched — no observer of any kind can see
    /// a partially switched set).
    pub(crate) fn reset_to_initial_deferred(
        &self,
        stamp_generation: u64,
    ) -> Option<Notification<T>> {
        let initial = QueryState::initial();
        let notification = {
            let mut inner = lock(&self.inner);
            inner.generation += 1;
            inner.pending = None;
            inner.last_activation = None;
            inner.scope_generation = stamp_generation;
            if inner.state == initial {
                None
            } else {
                inner.state = initial.clone();
                inner.seq_counter += 1;
                inner.latest_seq = inner.seq_counter;
                let seq = inner.seq_counter;
                let listeners = inner.listeners.iter().map(|(_, l)| l.clone()).collect();
                Some((seq, inner.state.clone(), listeners))
            }
        };
        notification
    }

    /// Legacy unscoped reset (generation 0 stamp). Retained for the
    /// frozen standalone lifecycle; composition hosts must use
    /// `reset_to_initial_scoped` with the durable generation.
    pub(crate) fn reset_to_initial(&self) {
        self.reset_to_initial_scoped(0);
    }

    /// Current snapshot together with the composition scope
    /// generation it was published under (0 = unscoped/legacy prep
    /// before any scoped run). Read atomically with the state.
    pub(crate) fn snapshot_scoped(&self) -> (QueryState<T>, u64) {
        let inner = lock(&self.inner);
        (inner.state.clone(), inner.scope_generation)
    }

    /// Finisher sampling surface (Module 8 §8): one lock
    /// acquisition reads state + scope stamp + load sequence +
    /// current load token + last activation record.
    pub fn finisher_sample(&self) -> FinisherSample<T> {
        let inner = lock(&self.inner);
        FinisherSample {
            state: inner.state.clone(),
            scope_generation: inner.scope_generation,
            seq: inner.latest_seq,
            current_token: inner.generation,
            activation: inner.last_activation,
        }
    }

    /// Handle-less variant (Module 8 §8): `declared` is invoked
    /// while the query lock is held, so the returned stamp is
    /// atomic with the snapshot w.r.t. query swaps. Precondition:
    /// `declared` must not touch this same query (the lock is a
    /// non-reentrant std `Mutex`; a sampler re-reading the query
    /// deadlocks) — it may only read the independent declared
    /// source.
    pub fn finisher_sample_with_declared(
        &self,
        declared: &dyn Fn() -> u64,
    ) -> (FinisherSample<T>, u64) {
        let inner = lock(&self.inner);
        let stamp = declared();
        let sample = FinisherSample {
            state: inner.state.clone(),
            scope_generation: inner.scope_generation,
            seq: inner.latest_seq,
            current_token: inner.generation,
            activation: inner.last_activation,
        };
        (sample, stamp)
    }

    /// Current-token polling surface (Module 8 §8): the current
    /// load generation. Distinct from the activation record.
    pub fn current_load_generation(&self) -> u64 {
        lock(&self.inner).generation
    }

    /// Scoped swap (composition §6.5): install `next` only if the
    /// query's current scope generation still equals `expected`;
    /// stamp the new state with `stamp`. Returns the notification
    /// to dispatch, or `None` if suppressed (stale scope) or
    /// unchanged. The check, stamp, and swap happen under one lock
    /// acquisition — there is no check-then-swap window.
    // Retained crate-internal swap primitive. The activation path
    // (`activate_pending_scoped`) uses `swap_scoped_locked` directly
    // under its token-check lock so check+swap+record are atomic;
    // this wrapper locks separately and records nothing.
    #[allow(dead_code)]
    pub(crate) fn swap_in_scoped(
        &self,
        next: QueryState<T>,
        expected: u64,
        stamp: u64,
    ) -> Option<Notification<T>> {
        let notification = {
            let mut inner = lock(&self.inner);
            swap_scoped_locked(&mut inner, next, expected, stamp, None)?
        };
        self.mirror_watch(&notification.1);
        Some(notification)
    }

    /// Stamp the query's scope generation without changing state
    /// (used when a scoped run begins: subsequent unscoped swaps
    /// from stale prepares are then rejected by `swap_in_scoped`).
    pub(crate) fn set_scope_generation(&self, generation: u64) {
        lock(&self.inner).scope_generation = generation;
    }

    /// Register a listener and immediately replay the current snapshot.
    /// Registration+replay share the delivery section with publication,
    /// so a concurrent publish can never overtake the replay. A listener
    /// may subscribe to this same query from within its own callback,
    /// but must not synchronously reload/publish this same query.
    /// Dropping the returned handle unsubscribes for future swaps; a
    /// notification already captured for dispatch may still be delivered
    /// to the removed listener in that in-flight round.
    pub fn subscribe(
        &self,
        listener: impl Fn(&QueryState<T>) + Send + Sync + 'static,
    ) -> Subscription<T> {
        self.in_delivery(|| {
            let (id, current, listener) = {
                let mut inner = lock(&self.inner);
                let id = inner.next_id;
                inner.next_id += 1;
                let listener: Listener<T> = Arc::new(listener);
                inner.listeners.push((id, listener.clone()));
                (id, inner.state.clone(), listener)
            };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&current);
            }));
            Subscription {
                inner: self.inner.clone(),
                id,
            }
        })
    }

    /// Thread-local subscription for non-`Send` callbacks (e.g. an
    /// embedded host's UI callbacks that may only run on one thread).
    ///
    /// Semantics mirror `subscribe` (replay, then updates in sequence
    /// order, panic-isolated), with these ownership rules:
    /// - the callback runs only when dispatch happens on *this* thread;
    /// - shared listeners for a publication run before local listeners;
    /// - the returned handle is non-`Send` and must be dropped on this
    ///   same thread;
    /// - subscribing during an in-flight dispatch replays the current
    ///   state once and does not redeliver that same sequence again.
    ///
    /// ```compile_fail
    /// use app_model::query::ObservableQuery;
    /// let query = ObservableQuery::<u64>::new();
    /// let sub = query.subscribe_local(|_| {});
    /// std::thread::spawn(move || drop(sub));
    /// ```
    pub fn subscribe_local(
        &self,
        listener: impl Fn(&QueryState<T>) + 'static,
    ) -> LocalSubscription<T> {
        self.in_delivery(|| {
            let (id, current, current_seq) = {
                let mut inner = lock(&self.inner);
                let id = inner.next_id;
                inner.next_id += 1;
                (id, inner.state.clone(), inner.latest_seq)
            };
            let last_seen = Rc::new(Cell::new(current_seq));
            let erased: Rc<dyn Fn(&dyn Any)> = Rc::new(move |any| {
                let state = any
                    .downcast_ref::<QueryState<T>>()
                    .expect("local listener for wrong query type");
                listener(state);
            });
            LOCAL_LISTENERS.with(|m| {
                m.borrow_mut()
                    .entry(self.id)
                    .or_default()
                    .push((id, last_seen, erased.clone()));
            });
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                erased(&current as &dyn Any);
            }));
            LocalSubscription {
                query_id: self.id,
                id,
                owner: std::thread::current().id(),
                _marker: PhantomData,
            }
        })
    }

    fn in_delivery<R>(&self, f: impl FnOnce() -> R) -> R {
        let reentrant = DELIVERY_DEPTH.with(|m| m.borrow().get(&self.id).copied().unwrap_or(0) > 0);
        if reentrant {
            return f();
        }
        let _serialized = lock(&self.delivery);
        let _section = DeliverySection::enter(self.id);
        f()
    }

    /// Publish a result to a standalone observable (one not owned by
    /// a `QueryManager`, e.g. a host-reported fact). Computes,
    /// activates, and dispatches as one sanctioned operation. No-op
    /// when the resulting state is unchanged or superseded.
    pub fn publish(&self, result: Result<Option<T>, String>, message: Option<String>) {
        self.compute_next(result, message);
        if let Some(notification) = self.activate_pending() {
            self.dispatch(notification);
        }
    }

    pub(crate) fn compute_next(
        &self,
        result: Result<Option<T>, String>,
        state_message: Option<String>,
    ) {
        let mut inner = lock(&self.inner);
        inner.generation += 1;
        let generation_token = inner.generation;
        let next = next_from(&inner.state, result, state_message);
        inner.pending = Some((generation_token, next));
    }

    pub(crate) fn activate_pending(&self) -> Option<Notification<T>> {
        // Token check, swap, and activation record in one lock
        // acquisition (Module 8 §8/C2). Pending is taken (and
        // dropped) on token mismatch; an equal-state suppression
        // records the activation before returning `None`.
        // `mirror_watch` stays outside the lock, as frozen.
        let notification = {
            let mut inner = lock(&self.inner);
            let (generation_token, next) = inner.pending.take()?;
            if generation_token != inner.generation {
                return None;
            }
            swap_locked(&mut inner, next, Some(generation_token))?
        };
        self.mirror_watch(&notification.1);
        Some(notification)
    }

    /// Scoped activation (composition §6.5): like `activate_pending`,
    /// but the swap is stamped with `stamp_generation` and happens
    /// only if the query's current scope generation still equals
    /// `expected_generation` — check, stamp, and swap under one lock
    /// acquisition. A superseded scope's pending state is dropped
    /// (taken, not left behind).
    pub(crate) fn activate_pending_scoped(
        &self,
        expected_generation: u64,
        stamp_generation: u64,
    ) -> Option<Notification<T>> {
        // Token check, scope check, swap, and activation record in
        // one lock acquisition (Module 8 §8/C2). Pending is taken
        // (and dropped, recording nothing) on token or scoped
        // expected-generation mismatch; an equal-state suppression
        // records before returning `None`. `mirror_watch` stays
        // outside the lock, as frozen.
        let notification = {
            let mut inner = lock(&self.inner);
            let (generation_token, next) = inner.pending.take()?;
            if generation_token != inner.generation {
                return None;
            }
            if inner.scope_generation != expected_generation {
                return None;
            }
            swap_scoped_locked(
                &mut inner,
                next,
                expected_generation,
                stamp_generation,
                Some(generation_token),
            )?
        };
        self.mirror_watch(&notification.1);
        Some(notification)
    }

    fn swap_in(&self, next: QueryState<T>) -> Option<Notification<T>> {
        let notification = {
            let mut inner = lock(&self.inner);
            swap_locked(&mut inner, next, None)?
        };
        self.mirror_watch(&notification.1);
        Some(notification)
    }

    fn mirror_watch(&self, state: &QueryState<T>) {
        #[cfg(feature = "tokio-watch")]
        {
            let inner = lock(&self.inner);
            let _ = inner.watch.send_replace(state.clone());
        }
        #[cfg(not(feature = "tokio-watch"))]
        {
            let _ = state;
        }
    }

    /// Tokio mirror of this query's state for async consumers.
    /// `borrow()` is the current snapshot; `changed().await` wakes on
    /// every published swap. Clone receivers freely.
    #[cfg(feature = "tokio-watch")]
    pub fn watch_receiver(&self) -> tokio::sync::watch::Receiver<QueryState<T>> {
        lock(&self.inner).watch.subscribe()
    }

    pub(crate) fn dispatch(&self, notification: Notification<T>) {
        let (seq, state, listeners) = notification;
        let _serialized = lock(&self.delivery);
        let _section = DeliverySection::enter(self.id);
        {
            let mut inner = lock(&self.inner);
            if seq <= inner.dispatched_seq || seq != inner.latest_seq {
                return;
            }
            inner.dispatched_seq = seq;
        }
        for listener in listeners {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&state);
            }));
        }
        // Local listeners for this query on this thread, after shared
        // ones. Cloned out first: callbacks may subscribe/unsubscribe.
        // Entries already seen this sequence (e.g. replayed when they
        // subscribed during the shared phase above) are skipped.
        let locals: Vec<(u64, Rc<Cell<u64>>, Rc<dyn Fn(&dyn Any)>)> = LOCAL_LISTENERS.with(|m| {
            m.borrow()
                .get(&self.id)
                .map(|v| v.clone())
                .unwrap_or_default()
        });
        for (_id, last_seen, listener) in locals {
            if last_seen.get() >= seq {
                continue;
            }
            last_seen.set(seq);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&state as &dyn Any);
            }));
        }
    }

    fn swap_and_notify(&self, next: QueryState<T>) {
        if let Some(notification) = self.swap_in(next) {
            self.dispatch(notification);
        }
    }

    /// Begin a background refresh. Preserves usable data and marks
    /// activity as refreshing/loading. Returns a generation token.
    /// On failure call `defer_refresh`; on success commit through the
    /// repository so change publication supersedes the token.
    pub fn begin_refresh(&self) -> u64 {
        let (token, next) = {
            let mut inner = lock(&self.inner);
            inner.generation += 1;
            let token = inner.generation;
            let prev = &inner.state;
            let next = if prev.has_usable_data() {
                QueryState {
                    data: prev.data.clone(),
                    availability: prev.availability,
                    freshness: Freshness::Stale,
                    activity: Activity::Refreshing,
                    problem: Problem::None,
                    recovery: Recovery::None,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else if matches!(prev.availability, Availability::Empty) {
                QueryState {
                    data: None,
                    availability: Availability::Empty,
                    freshness: Freshness::Unknown,
                    activity: Activity::Refreshing,
                    problem: Problem::None,
                    recovery: Recovery::None,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else {
                QueryState {
                    data: None,
                    availability: Availability::None,
                    freshness: Freshness::Unknown,
                    activity: Activity::LoadingInitial,
                    problem: Problem::None,
                    recovery: Recovery::None,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: None,
                }
            };
            (token, next)
        };
        self.swap_and_notify(next);
        token
    }

    /// Typed, non-bypass refresh failure. No raw error string.
    /// Keeps usable data; degrades calmly. Dropped if `token` was
    /// superseded by a commit-driven reload meanwhile.
    pub fn defer_refresh(&self, token: u64, problem: Problem, recovery: Recovery) {
        let notification = {
            let mut inner = lock(&self.inner);
            if token != inner.generation {
                return;
            }
            let prev = inner.state.clone();
            let next = if prev.has_usable_data() {
                QueryState {
                    data: prev.data.clone(),
                    availability: prev.availability,
                    freshness: Freshness::Stale,
                    activity: Activity::Idle,
                    problem,
                    recovery,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else if matches!(prev.availability, Availability::Empty) {
                QueryState {
                    data: None,
                    availability: Availability::Empty,
                    freshness: Freshness::Unknown,
                    activity: Activity::Idle,
                    problem: Problem::None,
                    recovery: Recovery::None,
                    last_success_at_ms: prev.last_success_at_ms,
                    origin: prev.origin,
                    message_key: prev.message_key.clone(),
                }
            } else {
                QueryState {
                    data: None,
                    availability: Availability::None,
                    freshness: Freshness::Unknown,
                    activity: Activity::Idle,
                    problem,
                    recovery,
                    last_success_at_ms: None,
                    origin: prev.origin,
                    message_key: None,
                }
            };
            swap_locked(&mut inner, next, None)
        };
        if let Some(notification) = notification {
            self.mirror_watch(&notification.1);
            self.dispatch(notification);
        }
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Default for ObservableQuery<T> {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------

type Prepare = Arc<dyn Fn() + Send + Sync>;
type Activate = Arc<dyn Fn() -> Option<Box<dyn Any + Send>> + Send + Sync>;
type Notify = Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>;

struct Registered<K> {
    id: u64,
    keys: Vec<K>,
    prepare: Prepare,
    activate: Activate,
    activate_scoped: Arc<dyn Fn(u64, u64) -> Option<Box<dyn Any + Send>> + Send + Sync>,
    reset_scoped: Arc<dyn Fn(u64) + Send + Sync>,
    reset_deferred: Arc<dyn Fn(u64) -> Option<Box<dyn Any + Send>> + Send + Sync>,
    mirror_deferred: Arc<dyn Fn(&dyn Any) + Send + Sync>,
    dispatch_deferred: Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>,
    snapshot_scoped: Arc<dyn Fn() -> (bool, u64) + Send + Sync>,
    notify: Notify,
}

/// A begun scoped reset (repair R2-B1): all swaps already applied;
/// mirror and dispatch are separate steps so the caller controls
/// exactly when locks are released relative to listener dispatch.
pub(crate) struct ScopedReset {
    pending: Vec<(
        Arc<dyn Fn(&dyn Any) + Send + Sync>,
        Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>,
        Box<dyn Any + Send>,
    )>,
}

impl ScopedReset {
    /// Mirror every swapped state to watch receivers. After this,
    /// snapshots and watch values agree for every query.
    pub fn mirror_all(&self) {
        for (mirror, _, notification) in &self.pending {
            mirror(notification.as_ref());
        }
    }

    /// Dispatch every listener notification. Listeners observe the
    /// fully switched set: every query already reads initial/no-data
    /// under the new stamp via `snapshot()`.
    pub fn dispatch_all(self) {
        for (_, dispatch, notification) in self.pending {
            dispatch(notification);
        }
    }

    /// Mirror then dispatch (standalone convenience).
    pub fn finish(self) {
        self.mirror_all();
        self.dispatch_all();
    }
}

struct ManagerInner<S, K> {
    source: Arc<S>,
    queries: Mutex<Vec<Registered<K>>>,
    run_lock: Mutex<()>,
    _bus_sub: Mutex<Option<Box<dyn Any + Send>>>,
}

/// Owns the source handle, change subscription, and registered queries.
pub struct QueryManager<S, K> {
    inner: Arc<ManagerInner<S, K>>,
}

impl<S, K> QueryManager<S, K>
where
    S: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    pub fn new(source: Arc<S>, bus: ChangeBus<K>) -> Self {
        Self::new_with_source(source, &bus)
    }

    /// Subscribe to a host's existing commit notifications instead of
    /// `ChangeBus`.
    pub fn new_with_source<C>(source: Arc<S>, changes: &C) -> Self
    where
        C: ChangeSource<K>,
    {
        let inner = Arc::new(ManagerInner {
            source,
            queries: Mutex::new(Vec::new()),
            run_lock: Mutex::new(()),
            _bus_sub: Mutex::new(None),
        });
        let weak: Weak<ManagerInner<S, K>> = Arc::downgrade(&inner);
        let sub = changes.subscribe_changes(move |change: &ChangeSet<K>| {
            if let Some(inner) = weak.upgrade() {
                let mgr = QueryManager { inner };
                let regs = mgr.matching(Some(&change.keys));
                mgr.run(&regs);
            }
        });
        *lock(&inner._bus_sub) = Some(Box::new(sub) as Box<dyn Any + Send>);
        Self { inner }
    }

    fn matching(&self, keys: Option<&[K]>) -> Vec<(Prepare, Activate, Notify)> {
        let queries = lock(&self.inner.queries);
        queries
            .iter()
            .filter(|r| match keys {
                None => true,
                Some(keys) => r.keys.iter().any(|k| keys.contains(k)),
            })
            .map(|r| (r.prepare.clone(), r.activate.clone(), r.notify.clone()))
            .collect()
    }

    fn matching_full(
        &self,
        keys: Option<&[K]>,
    ) -> Vec<(
        Prepare,
        Activate,
        Arc<dyn Fn(u64, u64) -> Option<Box<dyn Any + Send>> + Send + Sync>,
        Arc<dyn Fn(u64) + Send + Sync>,
        Arc<dyn Fn(u64) -> Option<Box<dyn Any + Send>> + Send + Sync>,
        Arc<dyn Fn(&dyn Any) + Send + Sync>,
        Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>,
        Arc<dyn Fn() -> (bool, u64) + Send + Sync>,
        Notify,
    )> {
        let queries = lock(&self.inner.queries);
        queries
            .iter()
            .filter(|r| match keys {
                None => true,
                Some(keys) => r.keys.iter().any(|k| keys.contains(k)),
            })
            .map(|r| {
                (
                    r.prepare.clone(),
                    r.activate.clone(),
                    r.activate_scoped.clone(),
                    r.reset_scoped.clone(),
                    r.reset_deferred.clone(),
                    r.mirror_deferred.clone(),
                    r.dispatch_deferred.clone(),
                    r.snapshot_scoped.clone(),
                    r.notify.clone(),
                )
            })
            .collect()
    }

    fn run(&self, regs: &[(Prepare, Activate, Notify)]) {
        let mut pending = Vec::new();
        {
            let _run = lock(&self.inner.run_lock);
            for (prepare, _, _) in regs {
                prepare();
            }
            for (_, activate, notify) in regs {
                if let Some(notification) = activate() {
                    pending.push((notify.clone(), notification));
                }
            }
        }
        for (notify, notification) in pending {
            notify(notification);
        }
    }

    fn reload_one(&self, id: u64) {
        let reg = {
            let queries = lock(&self.inner.queries);
            queries
                .iter()
                .find(|r| r.id == id)
                .map(|r| (r.prepare.clone(), r.activate.clone(), r.notify.clone()))
        };
        if let Some(reg) = reg {
            self.run(std::slice::from_ref(&reg));
        }
    }

    /// Observe a query definition as a maintained snapshot.
    pub fn observe<Q>(&self, query: Q) -> ObservableQuery<Q::Output>
    where
        Q: Query<S, K> + 'static,
    {
        let handle = ObservableQuery::<Q::Output>::new();
        let definition = Arc::new(query);

        let prepare = {
            let handle = handle.clone();
            let source = self.inner.source.clone();
            let definition = definition.clone();
            Arc::new(move || {
                let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    definition.execute(&source)
                })) {
                    Ok(r) => r,
                    Err(p) => Err(format!("query panicked: {}", panic_message(&p))),
                };
                let state_message = match &result {
                    Ok(Some(data)) => {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            definition.ready_message(data)
                        }))
                        .unwrap_or(None)
                    }
                    Ok(None) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        definition.empty_message()
                    }))
                    .unwrap_or(None),
                    Err(_) => None,
                };
                handle.compute_next(result, state_message);
            }) as Prepare
        };
        let activate = {
            let handle = handle.clone();
            Arc::new(move || {
                handle
                    .activate_pending()
                    .map(|n| Box::new(n) as Box<dyn Any + Send>)
            }) as Activate
        };
        let activate_scoped = {
            let handle = handle.clone();
            Arc::new(move |expected: u64, stamp: u64| {
                handle
                    .activate_pending_scoped(expected, stamp)
                    .map(|n| Box::new(n) as Box<dyn Any + Send>)
            })
        };
        let reset_scoped = {
            let handle = handle.clone();
            Arc::new(move |stamp: u64| handle.reset_to_initial_scoped(stamp))
        };
        let reset_deferred = {
            let handle = handle.clone();
            Arc::new(move |stamp: u64| {
                handle
                    .reset_to_initial_deferred(stamp)
                    .map(|n| Box::new(n) as Box<dyn Any + Send>)
            })
        };
        let mirror_deferred = {
            let handle = handle.clone();
            Arc::new(move |boxed: &dyn Any| {
                if let Some(notification) = boxed.downcast_ref::<Notification<Q::Output>>() {
                    handle.mirror_watch(&notification.1);
                }
            })
        };
        let dispatch_deferred = {
            let handle = handle.clone();
            Arc::new(move |boxed: Box<dyn Any + Send>| {
                let notification = *boxed
                    .downcast::<Notification<Q::Output>>()
                    .expect("manager notification type mismatch");
                handle.dispatch(notification);
            })
        };
        let snapshot_scoped = {
            let handle = handle.clone();
            Arc::new(move || {
                let (state, generation) = handle.snapshot_scoped();
                // Outcome = data present. A completed Empty load
                // reports false (mapper decides KnownEmpty vs
                // Unknown policy); counting Empty as present would
                // misreport absent data as KnownPresent.
                let has_data = state.data.is_some();
                (has_data, generation)
            })
        };
        let notify: Notify = {
            let handle = handle.clone();
            Arc::new(move |boxed: Box<dyn Any + Send>| {
                let notification = *boxed
                    .downcast::<Notification<Q::Output>>()
                    .expect("manager notification type mismatch");
                handle.dispatch(notification);
            })
        };

        lock(&self.inner.queries).push(Registered {
            id: handle.id(),
            keys: definition.dependencies(),
            prepare,
            activate,
            activate_scoped,
            reset_scoped,
            reset_deferred,
            mirror_deferred,
            dispatch_deferred,
            snapshot_scoped,
            notify,
        });
        handle
    }

    pub fn unregister<T>(&self, query: &ObservableQuery<T>)
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        lock(&self.inner.queries).retain(|r| r.id != query.id());
    }

    pub fn load<T>(&self, query: &ObservableQuery<T>)
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        self.reload_one(query.id());
    }

    /// Store-first initial load of every registered query, published
    /// as one consistent update (all prepare, then all activate,
    /// then notify).
    pub fn load_initial(&self) {
        let regs = self.matching(None);
        self.run(&regs);
    }

    /// Scoped reset batch (composition §6.5): reset every registered
    /// query to the initial no-data state, stamped with `stamp_generation`, as one
    /// batch (swap all → mirror all → dispatch all). Atomicity is
    /// scoped to dispatch observers: listeners run only after all
    /// swaps/mirrors; independent `snapshot()` pollers racing the
    /// batch may observe per-query intermediate states (M1).
    pub fn reset_all_scoped(&self, stamp_generation: u64) {
        self.begin_scoped_reset(stamp_generation).finish();
    }

    /// Begin an atomic scoped reset (repair R2-B1): swaps EVERY
    /// registered query to initial/no-data + stamp immediately, collecting
    /// notifications without mirroring or dispatching. The returned
    /// batch must then be `mirror_all()`ed and `dispatch_all()`ed —
    /// the composition spine inserts its gate release between the
    /// two, so no dispatch listener runs while the transition lock
    /// is held or the set is partially switched. (Non-dispatch
    /// `snapshot()` pollers may still observe intermediate swaps;
    /// see `reset_all_scoped`.)
    pub(crate) fn begin_scoped_reset(&self, stamp_generation: u64) -> ScopedReset {
        let regs: Vec<(
            Arc<dyn Fn(u64) -> Option<Box<dyn Any + Send>> + Send + Sync>,
            Arc<dyn Fn(&dyn Any) + Send + Sync>,
            Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>,
        )> = {
            let queries = lock(&self.inner.queries);
            queries
                .iter()
                .map(|r| {
                    (
                        r.reset_deferred.clone(),
                        r.mirror_deferred.clone(),
                        r.dispatch_deferred.clone(),
                    )
                })
                .collect()
        };
        let mut pending = Vec::new();
        for (reset, mirror, dispatch) in &regs {
            if let Some(n) = reset(stamp_generation) {
                pending.push((mirror.clone(), dispatch.clone(), n));
            }
        }
        ScopedReset { pending }
    }

    /// Snapshot outcomes stamped with `generation` (repair R2-M2):
    /// `(has_usable_data, stamp)` per registered query, read from
    /// live snapshots. Queries stamped with another generation
    /// report `has_usable_data = false` (their state is not current
    /// scope truth).
    pub fn scoped_outcomes(&self, generation: u64) -> Vec<(bool, u64)> {
        let snaps: Vec<Arc<dyn Fn() -> (bool, u64) + Send + Sync>> = {
            let queries = lock(&self.inner.queries);
            queries.iter().map(|r| r.snapshot_scoped.clone()).collect()
        };
        snaps
            .iter()
            .map(|s| {
                let (has, stamp) = s();
                (has && stamp == generation, stamp)
            })
            .collect()
    }

    /// Scoped initial load (composition contract §6.5): prepare all,
    /// then activate each pending state **only if** the query's
    /// current scope generation still equals `expected_generation`
    /// (check+stamp+swap atomically per query), stamping publication
    /// with `stamp_generation`. A load that began under a superseded
    /// scope is suppressed query-by-query at activation — never
    /// swapped, never dispatched, never mirrored. Notification runs
    /// outside the run lock (frozen semantics preserved: listeners
    /// may load/publish other queries without deadlock).
    pub fn load_initial_scoped(&self, expected_generation: u64, stamp_generation: u64) {
        let regs = self.matching_full(None);
        let mut pending = Vec::new();
        {
            let _run = lock(&self.inner.run_lock);
            for (prepare, _, _, _, _, _, _, _, _) in &regs {
                prepare();
            }
            for (_, _, activate_scoped, _, _, _, _, _, notify) in &regs {
                if let Some(notification) = activate_scoped(expected_generation, stamp_generation)
                {
                    pending.push((notify.clone(), notification));
                }
            }
        }
        for (notify, notification) in pending {
            notify(notification);
        }
    }

    /// Scoped load epoch (repair R2-M2): prepare all and activate
    /// scoped **under the run lock**, deriving availability outcomes
    /// from the activation results themselves in the same critical
    /// section — no manager reload, listener dispatch, or reload
    /// triggered by a listener can interleave between activation
    /// and outcome derivation. Dispatch happens afterwards, outside
    /// the lock; outcomes describe the activated epoch even if a
    /// listener immediately triggers a newer reload. Returns
    /// `(has_usable, stamp)` per query in registration order; a
    /// suppressed (stale-scope) query reports `has_usable = false`.
    pub fn load_initial_scoped_epoch(
        &self,
        expected_generation: u64,
        stamp_generation: u64,
    ) -> Vec<(bool, u64)> {
        let regs = self.matching_full(None);
        let mut pending = Vec::new();
        let mut outcomes = Vec::with_capacity(regs.len());
        {
            let _run = lock(&self.inner.run_lock);
            for (prepare, _, _, _, _, _, _, _, _) in &regs {
                prepare();
            }
            for reg in &regs {
                let activate_scoped = &reg.2;
                let snapshot_scoped = &reg.7;
                let notify = &reg.8;
                let notification = activate_scoped(expected_generation, stamp_generation);
                // Still under the run lock: this snapshot is exactly
                // the activated state (or the suppressed prior state,
                // whose stamp then mismatches and reports false).
                let (has, stamp) = snapshot_scoped();
                outcomes.push((has && stamp == stamp_generation, stamp));
                if let Some(notification) = notification {
                    pending.push((notify.clone(), notification));
                }
            }
        }
        for (notify, notification) in pending {
            notify(notification);
        }
        outcomes
    }


    /// Scoped reload of one query (composition §6.5): like
    /// `load_initial_scoped` for a single registered query.
    pub fn load_scoped<T>(&self, query: &ObservableQuery<T>, generation: u64)
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let reg = {
            let queries = lock(&self.inner.queries);
            queries
                .iter()
                .find(|r| r.id == query.id())
                .map(|r| {
                    (
                        r.prepare.clone(),
                        r.activate_scoped.clone(),
                        r.notify.clone(),
                    )
                })
        };
        if let Some((prepare, activate_scoped, notify)) = reg {
            let mut pending = Vec::new();
            {
                let _run = lock(&self.inner.run_lock);
                prepare();
                if let Some(notification) = activate_scoped(generation, generation) {
                    pending.push((notify.clone(), notification));
                }
            }
            for (notify, notification) in pending {
                notify(notification);
            }
        }
    }

    /// One-off execution of a query definition. Never subscribes,
    /// never publishes.
    pub fn execute<Q>(&self, query: Q) -> Result<Option<Q::Output>, String>
    where
        Q: Query<S, K>,
    {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            query.execute(&self.inner.source)
        })) {
            Ok(r) => r,
            Err(p) => Err(format!("query panicked: {}", panic_message(&p))),
        }
    }

}

#[cfg(test)]
mod tests;