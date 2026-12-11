//! One observable query: current snapshot + subscribers + the
//! prepare/activate/notify steps the manager drives.
//!
//! Delivery contract (stress-tested in `tests/stress.rs`):
//! - Listeners are invoked synchronously on the publishing thread,
//!   in publication-sequence order; a superseded notification never
//!   reaches listeners after a newer one (under concurrent writers
//!   intermediate states may be coalesced away, watch-style).
//! - Registration and its replay run inside the same delivery section
//!   as publication, so a concurrent write can never deliver a newer
//!   state before an older replay, and a local subscription cannot
//!   miss an update between replay and registration.
//! - The state is already swapped in when a listener runs, so
//!   `snapshot()` inside a listener returns the notified state.
//! - A panicking listener is isolated: remaining listeners still
//!   run and the writer's call still succeeds (the commit stands).
//! - Listeners may read snapshots and write *other* queries
//!   synchronously, but must not synchronously write the same query
//!   (its delivery lock is held while they run) — defer such writes.
//!   Subscribing to the same query from its listener is allowed.

use super::state::{QueryState, Status};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) type Listener<T> = Arc<dyn Fn(&QueryState<T>) + Send + Sync>;
/// A swapped-in state plus the listeners to notify, captured at swap
/// time so the manager can activate every affected query before
/// notifying any of them (no torn cross-section reads).
pub(crate) type Notification<T> = (u64, QueryState<T>, Vec<Listener<T>>);

/// Lock recovering from poisoning: a panicked holder must not cascade
/// panics into every later reader/writer of this query.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Human-readable payload of a caught panic, for error reporting.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// A named, reusable data read. Defined once, executed two ways:
/// `QueryManager::execute` (one-off result, for services/runtime
/// validation and internal logic) and `QueryManager::observe`
/// (maintained snapshot with automatic reloads, for UI reads).
/// `dependencies()` lists the change keys that invalidate it.
pub trait Query<R, K>: Send + Sync {
    type Output: Clone + PartialEq + Send + Sync + 'static;

    fn dependencies(&self) -> Vec<K>;

    /// Explanation shown when the read authoritatively finds
    /// nothing. Owned by the query definition, next to the loader.
    fn empty_message(&self) -> Option<String> {
        None
    }

    /// Explanation shown alongside ready data (e.g. a count line).
    /// Presentation renders core text verbatim — never formats
    /// data into sentences itself.
    fn ready_message(&self, _data: &Self::Output) -> Option<String> {
        None
    }

    /// Run the read against the repository.
    /// `Ok(Some(v))` = data, `Ok(None)` = authoritatively empty.
    fn execute(&self, repo: &R) -> Result<Option<Self::Output>, String>;
}

static NEXT_QUERY_ID: AtomicU64 = AtomicU64::new(1);

// Engine-local listeners, for consumers whose callbacks cannot be
// `Send + Sync` (e.g. NSH's Rc-based JS callbacks, which may only
// be invoked on the engine thread). Keyed by query id, erased to
// `dyn Any` (ids are unique per query, so downcasts cannot miss).
// Contract: subscribe and drop on the same thread — dropping on
// another thread leaves the entry registered on the owning thread.
thread_local! {
    static LOCAL_LISTENERS: RefCell<HashMap<u64, Vec<(u64, Rc<dyn Fn(&dyn std::any::Any)>)>>> =
        RefCell::new(HashMap::new());
    /// Query ids whose delivery section this thread currently holds. Kept
    /// separate from the `delivery` mutex so same-thread re-entry is legal: a
    /// listener may subscribe to the query it is observing. Cross-thread
    /// delivery is still serialized by the mutex.
    static DELIVERY_DEPTH: RefCell<HashMap<u64, usize>> = RefCell::new(HashMap::new());
}

// Test-only pause point between registering a listener and replaying to it,
// so the regression test can force the publish-window interleaving exactly.
#[cfg(test)]
thread_local! {
    static SUBSCRIBE_REPLAY_HOOK: RefCell<Option<Rc<dyn Fn()>>> = RefCell::new(None);
}

#[cfg(test)]
fn run_subscribe_replay_hook() {
    let hook = SUBSCRIBE_REPLAY_HOOK.with(|h| h.borrow().clone());
    if let Some(hook) = hook {
        hook();
    }
}

/// Marks one held delivery section for a query; drop releases the depth.
struct DeliverySection {
    id: u64,
}

impl DeliverySection {
    fn enter(id: u64) -> Self {
        DELIVERY_DEPTH.with(|m| *m.borrow_mut().entry(id).or_default() += 1);
        DeliverySection { id }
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
    /// Next state computed by `compute_next`, with its generation.
    pending: Option<(u64, QueryState<T>)>,
    /// Bumped by every reload computation and every `begin_refresh`.
    /// A refresh holding an older token is superseded and dropped.
    generation: u64,
    /// Publication sequence: assigned at swap-in, strictly increasing.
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
    /// Serializes listener invocation in sequence order.
    delivery: Arc<Mutex<()>>,
}

impl<T> Clone for ObservableQuery<T> {
    fn clone(&self) -> Self {
        ObservableQuery {
            id: self.id,
            inner: self.inner.clone(),
            delivery: self.delivery.clone(),
        }
    }
}

pub struct Subscription<T> {
    inner: Arc<Mutex<ObsInner<T>>>,
    id: u64,
    /// `Some(query_id)` for engine-local subscriptions.
    local_query: Option<u64>,
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        let mut inner = lock(&self.inner);
        inner.listeners.retain(|(id, _)| *id != self.id);
        drop(inner);
        if let Some(query_id) = self.local_query {
            let id = self.id;
            LOCAL_LISTENERS.with(|m| {
                if let Ok(mut m) = m.try_borrow_mut() {
                    if let Some(v) = m.get_mut(&query_id) {
                        v.retain(|(entry_id, _)| *entry_id != id);
                    }
                }
            });
        }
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
            // Transient labels (Loading/Refreshing) never leak into
            // settled states; only Empty keeps its explanation.
            message: if status_after_error(prev) == Status::Empty {
                prev.message.clone()
            } else {
                None
            },
            // Manual retry only plausibly helps when nothing usable
            // exists. (Offline-gated failures override this to false
            // at the runtime layer, where connectivity is known.)
            can_retry: prev.data.is_none() && status_after_error(prev) == Status::Error,
        },
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> ObservableQuery<T> {
    pub fn new() -> Self {
        ObservableQuery {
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

    /// Registers a listener and immediately replays the current
    /// snapshot to it. Dropping the handle unsubscribes.
    ///
    /// Registration and replay run inside the same delivery section as
    /// publication, so a concurrent write can never deliver a newer
    /// state before the replay of an older one. Calling this from a
    /// listener of the same query is allowed (same-thread re-entry).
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
            // Test-only: force the registration->replay window to stay open.
            #[cfg(test)]
            run_subscribe_replay_hook();
            // Replay is isolated like any delivery: a panicking listener
            // must not break subscribe() or other subscribers.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&current);
            }));
            Subscription {
                inner: self.inner.clone(),
                id,
                local_query: None,
            }
        })
    }

    /// Engine-local subscription for non-`Sync` callbacks (e.g. an
    /// NSH adapter's JS callbacks): replay + updates identical to
    /// `subscribe`, invoked after the shared listeners of the same
    /// notification. Must be subscribed and dropped on the same
    /// thread (the engine thread in NSH).
    pub fn subscribe_local(
        &self,
        listener: impl Fn(&QueryState<T>) + 'static,
    ) -> Subscription<T> {
        self.in_delivery(|| {
            let (id, current) = {
                let mut inner = lock(&self.inner);
                let id = inner.next_id;
                inner.next_id += 1;
                (id, inner.state.clone())
            };
            // Register first, then replay: registering first means an
            // update can never fall between replay and registration.
            let erased: Rc<dyn Fn(&dyn std::any::Any)> = Rc::new(move |any| {
                let state = any
                    .downcast_ref::<QueryState<T>>()
                    .expect("local listener for wrong query type");
                listener(state);
            });
            LOCAL_LISTENERS.with(|m| {
                m.borrow_mut()
                    .entry(self.id)
                    .or_default()
                    .push((id, erased.clone()));
            });
            // Replay (isolated like any delivery).
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                erased(&current as &dyn std::any::Any);
            }));
            Subscription {
                inner: self.inner.clone(),
                id,
                local_query: Some(self.id),
            }
        })
    }

    /// Run `f` inside this query's delivery section. Cross-thread delivery is
    /// serialized; a listener already inside delivery on this thread for the
    /// same query re-enters without blocking.
    fn in_delivery<R>(&self, f: impl FnOnce() -> R) -> R {
        let reentrant = DELIVERY_DEPTH.with(|m| {
            m.borrow().get(&self.id).copied().unwrap_or(0) > 0
        });
        if reentrant {
            return f();
        }
        let _serialized = lock(&self.delivery);
        let _section = DeliverySection::enter(self.id);
        f()
    }

    /// Manager phase 1: compute the next state from a fresh load,
    /// store it as pending, publish nothing yet. Bumps the generation
    /// (superseding any in-flight refresh token).
    pub(crate) fn compute_next(
        &self,
        result: Result<Option<T>, String>,
        empty_message: Option<String>,
    ) {
        let mut inner = lock(&self.inner);
        inner.generation += 1;
        let r#gen = inner.generation;
        let next = next_from(&inner.state, result, empty_message);
        inner.pending = Some((r#gen, next));
    }

    /// Manager phase 2: swap the pending state in (unless superseded
    /// or unchanged) and return who to notify. The manager activates
    /// every affected query before notifying any listener.
    pub(crate) fn activate_pending(&self) -> Option<Notification<T>> {
        let next = {
            let mut inner = lock(&self.inner);
            let (r#gen, next) = inner.pending.take()?;
            if r#gen != inner.generation {
                return None;
            }
            next
        };
        self.swap_in(next)
    }

    /// Swap a state in (deduped), assigning the next publication
    /// sequence, and capture the listeners to notify.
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
            let listeners: Vec<Listener<T>> =
                inner.listeners.iter().map(|(_, l)| l.clone()).collect();
            (seq, inner.state.clone(), listeners)
        };
        self.mirror_watch(&notification.1);
        Some(notification)
    }

    /// Deliver a notification: serialized by sequence so listeners
    /// never observe an older state after a newer one. A notification
    /// superseded by a newer swap before delivery is coalesced away
    /// (watch semantics). Panicking listeners are isolated.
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
        // Engine-local listeners for this query, after shared ones.
        // Cloned out first: callbacks may subscribe/unsubscribe.
        let locals: Vec<Rc<dyn Fn(&dyn std::any::Any)>> = LOCAL_LISTENERS.with(|m| {
            m.borrow()
                .get(&self.id)
                .map(|v| v.iter().map(|(_, l)| l.clone()).collect())
                .unwrap_or_default()
        });
        for listener in locals {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(&state as &dyn std::any::Any);
            }));
        }
    }

    fn swap_and_notify(&self, next: QueryState<T>) {
        if let Some(notification) = self.swap_in(next) {
            self.dispatch(notification);
        }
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
    /// every published change. Clone receivers freely.
    #[cfg(feature = "tokio-watch")]
    pub fn watch_receiver(&self) -> tokio::sync::watch::Receiver<QueryState<T>> {
        lock(&self.inner).watch
            .subscribe()
    }

    /// Begin a background refresh: keep current data visible, mark
    /// `refreshing`. Returns the generation token — pass it to
    /// `fail_refresh` if the refresh fails. If a local commit reloads
    /// this query meanwhile, the token is superseded and a late
    /// `fail_refresh` is dropped instead of clobbering newer state.
    pub fn begin_refresh(&self) -> u64 {
        let (token, next) = {
            let mut inner = lock(&self.inner);
            inner.generation += 1;
            let token = inner.generation;
            let prev = &inner.state;
            let next = QueryState {
                data: prev.data.clone(),
                // Prior outcome (Ready/Empty) is preserved while
                // refreshing; Unresolved/Error enter Loading.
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

    /// Report a failed refresh under `token`: data is kept, the exact
    /// message is recorded. Dropped silently if superseded.
    /// `can_retry` follows the default rule (nothing usable exists).
    pub fn fail_refresh(&self, token: u64, message: String) {
        self.fail_refresh_inner(token, message, None);
    }

    /// Like `fail_refresh`, but explicitly suppresses the manual
    /// retry offer — for failures that will auto-recover (offline:
    /// reconnect retries pending refreshes, so no button).
    pub(crate) fn fail_refresh_no_retry(&self, token: u64, message: String) {
        self.fail_refresh_inner(token, message, Some(false));
    }

    fn fail_refresh_inner(
        &self,
        token: u64,
        message: String,
        can_retry: Option<bool>,
    ) {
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
                can_retry: can_retry.unwrap_or(
                    prev.data.is_none() && status_after_error(prev) == Status::Error,
                ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn ready(value: usize) -> QueryState<usize> {
        QueryState {
            data: Some(value),
            status: Status::Ready,
            refreshing: false,
            error: None,
            message: None,
            can_retry: false,
        }
    }

    /// Regression proof for the replay race. Replay used to run outside the
    /// delivery section, so a publish landing between registration and replay
    /// delivered a newer state first and then replayed an older one: the
    /// subscriber observed time going backwards. Registration and replay now
    /// share the delivery section with publication.
    #[test]
    fn subscribe_replay_stays_ordered_against_a_concurrent_publish() {
        let query = ObservableQuery::<usize>::new();
        query.swap_and_notify(ready(0));

        let seen = Arc::new(Mutex::new(Vec::<usize>::new()));
        let (registered_tx, registered_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();

        let subscriber = {
            let query = query.clone();
            let seen = seen.clone();
            thread::spawn(move || {
                SUBSCRIBE_REPLAY_HOOK.with(|hook| {
                    *hook.borrow_mut() = Some(Rc::new(move || {
                        registered_tx.send(()).unwrap();
                        resume_rx
                            .recv_timeout(Duration::from_secs(10))
                            .expect("test never resumed the replay");
                    }));
                });
                let sink = seen.clone();
                let sub = query.subscribe(move |state| {
                    sink.lock().unwrap().push(*state.data.as_ref().unwrap());
                });
                SUBSCRIBE_REPLAY_HOOK.with(|hook| *hook.borrow_mut() = None);
                sub
            })
        };

        registered_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("subscriber never registered");

        // Publish a newer state while the replay is pending. With replay
        // inside the delivery section this blocks until the replay is done;
        // without it, the publish completes and the replay that follows is
        // stale.
        let (started_tx, started_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        let publisher = {
            let query = query.clone();
            thread::spawn(move || {
                started_tx.send(()).unwrap();
                query.swap_and_notify(ready(1));
                published_tx.send(()).unwrap();
            })
        };
        started_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("publisher never started");
        let published_while_replaying = published_rx
            .recv_timeout(Duration::from_millis(250))
            .is_ok();

        resume_tx.send(()).unwrap();
        let sub = subscriber.join().unwrap();
        if !published_while_replaying {
            published_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("publisher never finished");
        }
        publisher.join().unwrap();

        assert!(
            !published_while_replaying,
            "a publish completed while the subscribe replay was pending: \
             replay is not serialized with delivery"
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![0, 1],
            "subscriber observed an older state after a newer one"
        );
        drop(sub);
    }
}
