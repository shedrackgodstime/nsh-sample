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
//! Frozen snapshot semantics (v1):
//!
//! | status      | data       | refreshing | error      | meaning                              |
//! |-------------|------------|------------|------------|--------------------------------------|
//! | `Unresolved`| none       | false      | none       | load never ran                       |
//! | `Loading`   | none       | true       | none       | load/refresh running, no outcome yet |
//! | `Ready`     | some       | either     | opt. msg   | usable value (empty list counts)     |
//! | `Empty`     | none       | either     | opt. msg   | load ran, authoritatively nothing    |
//! | `Error`     | none       | false      | some       | load failed, nothing usable exists   |
//!
//! `can_retry` is true only for `Error` outcomes with no usable data,
//! unless explicitly suppressed (offline-gated failures auto-recover).
//!
//! Host contract:
//! - `Query::execute` is a pure read of the source. It must not commit,
//!   publish changes, or call back into the manager: loaders run under
//!   the manager's serialized prepare phase on the publisher's thread.
//! - Listeners run synchronously on the publishing thread. A listener
//!   may read snapshots, subscribe to the same query, and load/publish
//!   *other* queries, but must not synchronously reload/publish the
//!   same query (its delivery lock is held; defer such writes).
//! - Offline gating is the host's responsibility around `refresh`:
//!   a known-offline attempt should use `begin_refresh` +
//!   `fail_refresh_no_retry` instead of offering manual retry.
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

/// Lifecycle of one section's display state. `refreshing` is a separate
/// flag: a section with a prior outcome keeps that status while a
/// refresh runs or fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unresolved,
    Loading,
    Ready,
    Empty,
    Error,
}

/// Complete, internally consistent snapshot of one query.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryState<T> {
    pub data: Option<T>,
    pub status: Status,
    pub refreshing: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub can_retry: bool,
}

impl<T> QueryState<T> {
    pub fn initial() -> Self {
        Self {
            data: None,
            status: Status::Unresolved,
            refreshing: false,
            error: None,
            message: None,
            can_retry: false,
        }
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

fn status_after_error<T>(prev: &QueryState<T>) -> Status {
    if prev.data.is_some() {
        Status::Ready
    } else if prev.status == Status::Empty {
        Status::Empty
    } else {
        Status::Error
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
            status: Status::Ready,
            refreshing: false,
            error: None,
            message: state_message,
            can_retry: false,
        },
        Ok(None) => QueryState {
            data: None,
            status: Status::Empty,
            refreshing: false,
            error: None,
            message: state_message,
            can_retry: false,
        },
        Err(msg) => QueryState {
            data: prev.data.clone(),
            status: status_after_error(prev),
            refreshing: false,
            error: Some(msg),
            message: if status_after_error(prev) == Status::Empty {
                prev.message.clone()
            } else {
                None
            },
            can_retry: prev.data.is_none() && status_after_error(prev) == Status::Error,
        },
    }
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
    /// this query to the initial `Unresolved` state and notify
    /// listeners. Bumps the load generation so any in-flight prepare
    /// from the old scope is superseded, and clears the pending slot
    /// for the same reason. This is the initial state every query
    /// already starts in — no lifecycle semantics change; it exists
    /// so a scope switch can invalidate-before-exposure (§6.5 rule 2)
    /// without hosts reaching into Query internals. Deviation from
    /// the frozen four documented in composition-contract §11.
    pub fn reset_to_initial(&self) {
        let initial = QueryState::initial();
        let notification = {
            let mut inner = lock(&self.inner);
            inner.generation += 1;
            inner.pending = None;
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
        if let Some(notification) = notification {
            self.mirror_watch(&notification.1);
            self.dispatch(notification);
        }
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
        let next = {
            let mut inner = lock(&self.inner);
            let (generation_token, next) = inner.pending.take()?;
            if generation_token != inner.generation {
                return None;
            }
            next
        };
        self.swap_in(next)
    }

    fn swap_in(&self, next: QueryState<T>) -> Option<Notification<T>> {
        let notification = {
            let mut inner = lock(&self.inner);
            if next == inner.state {
                return None;
            }
            inner.seq_counter += 1;
            inner.latest_seq = inner.seq_counter;
            let seq = inner.seq_counter;
            inner.state = next;
            let listeners = inner.listeners.iter().map(|(_, l)| l.clone()).collect();
            (seq, inner.state.clone(), listeners)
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

    /// Begin a background refresh. Prior `Ready`/`Empty` status (and
    /// data) is preserved; otherwise the query enters `Loading`.
    /// Returns the generation token for `fail_refresh`; a superseding
    /// reload makes a late failure from this token a no-op.
    pub fn begin_refresh(&self) -> u64 {
        let (token, next) = {
            let mut inner = lock(&self.inner);
            inner.generation += 1;
            let token = inner.generation;
            let prev = &inner.state;
            let next = QueryState {
                data: prev.data.clone(),
                status: match prev.status {
                    Status::Ready | Status::Empty => prev.status,
                    _ => Status::Loading,
                },
                refreshing: true,
                error: None,
                message: match prev.status {
                    Status::Empty => prev.message.clone(),
                    Status::Ready => Some("Refreshing".to_string()),
                    _ => Some("Loading".to_string()),
                },
                can_retry: false,
            };
            (token, next)
        };
        self.swap_and_notify(next);
        token
    }

    pub fn fail_refresh(&self, token: u64, message: String) {
        self.fail_refresh_inner(token, message, None);
    }

    /// As `fail_refresh`, but suppresses the manual-retry offer for
    /// failures that auto-recover (e.g. offline-gated refreshes).
    ///
    /// Intentionally public in app-model (sample-core keeps it
    /// crate-internal): generic hosts own connectivity gating outside
    /// this crate and need the same suppression path.
    pub fn fail_refresh_no_retry(&self, token: u64, message: String) {
        self.fail_refresh_inner(token, message, Some(false));
    }

    fn fail_refresh_inner(&self, token: u64, message: String, can_retry: Option<bool>) {
        let next = {
            let inner = lock(&self.inner);
            if token != inner.generation {
                return;
            }
            let prev = &inner.state;
            QueryState {
                data: prev.data.clone(),
                status: status_after_error(prev),
                refreshing: false,
                error: Some(message),
                message: if status_after_error(prev) == Status::Empty {
                    prev.message.clone()
                } else {
                    None
                },
                can_retry: can_retry
                    .unwrap_or(prev.data.is_none() && status_after_error(prev) == Status::Error),
            }
        };
        self.swap_and_notify(next);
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
    notify: Notify,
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

    /// Background refresh in full: mark refreshing, run `fetch`, on
    /// success commit through the source (host commit should publish
    /// change keys; this reloads once more regardless), on failure
    /// record the message on this query only. `Err` only when the
    /// commit failed; fetch failure is reported via the snapshot.
    ///
    /// Hosts that know they are offline should gate before calling
    /// this (or use `begin_refresh` + `fail_refresh_no_retry`), so an
    /// auto-recovered failure does not incorrectly offer manual retry.
    pub fn refresh<T, F, C>(
        &self,
        query: &ObservableQuery<T>,
        fetch: F,
        commit: C,
    ) -> Result<(), String>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
        F: FnOnce() -> Result<T, String>,
        C: FnOnce(&S, &T) -> Result<(), String>,
    {
        let token = query.begin_refresh();
        let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch)) {
            Ok(r) => r,
            Err(p) => Err(format!("refresh fetch panicked: {}", panic_message(&p))),
        };
        match fetched {
            Ok(value) => {
                let committed = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    commit(&self.inner.source, &value)
                })) {
                    Ok(r) => r,
                    Err(p) => Err(format!("commit panicked: {}", panic_message(&p))),
                };
                match committed {
                    Ok(()) => {
                        self.reload_one(query.id());
                        Ok(())
                    }
                    Err(message) => {
                        query.fail_refresh(token, message.clone());
                        Err(message)
                    }
                }
            }
            Err(message) => {
                query.fail_refresh(token, message);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
