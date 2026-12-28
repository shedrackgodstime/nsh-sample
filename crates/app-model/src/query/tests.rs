use super::*;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    A,
    B,
}

thread_local! {
    static LOCAL_TEST_HANDLE: std::cell::RefCell<Option<LocalSubscription<String>>> =
        const { std::cell::RefCell::new(None) };
}

struct Source {
    values: Mutex<HashMap<&'static str, String>>,
    fail: Mutex<bool>,
}

impl Source {
    fn new() -> Self {
        Self {
            values: Mutex::new(HashMap::new()),
            fail: Mutex::new(false),
        }
    }
    fn set(&self, k: &'static str, v: &str) {
        self.values.lock().unwrap().insert(k, v.to_string());
    }
    fn set_fail(&self, v: bool) {
        *self.fail.lock().unwrap() = v;
    }
    fn get(&self, k: &str) -> Result<Option<String>, String> {
        if *self.fail.lock().unwrap() {
            return Err("source unavailable".to_string());
        }
        Ok(self.values.lock().unwrap().get(k).cloned())
    }
}

struct ValueQuery {
    key_name: &'static str,
    dep: Key,
}

impl Query<Source, Key> for ValueQuery {
    type Output = String;

    fn dependencies(&self) -> Vec<Key> {
        vec![self.dep]
    }
    fn empty_message(&self) -> Option<String> {
        Some("nothing here".to_string())
    }
    fn execute(&self, source: &Source) -> Result<Option<String>, String> {
        source.get(self.key_name)
    }
}

struct PanicQuery;
impl Query<Source, Key> for PanicQuery {
    type Output = String;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::A]
    }
    fn execute(&self, _source: &Source) -> Result<Option<String>, String> {
        panic!("boom loader");
    }
}

fn setup() -> (Arc<Source>, ChangeBus<Key>, QueryManager<Source, Key>) {
    let source = Arc::new(Source::new());
    let bus = ChangeBus::new();
    let manager = QueryManager::new(source.clone(), bus.clone());
    (source, bus, manager)
}

#[test]
fn initial_load_ready_empty_error_matrix() {
    let (source, _bus, manager) = setup();
    source.set("present", "hello");

    let ready = manager.observe(ValueQuery {
        key_name: "present",
        dep: Key::A,
    });
    let empty = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    assert!(matches!(ready.snapshot().availability, Availability::None));
    assert!(matches!(empty.snapshot().availability, Availability::None));

    manager.load_initial();
    assert!(matches!(ready.snapshot().availability, Availability::Full));
    assert_eq!(ready.snapshot().data.as_deref(), Some("hello"));
    assert!(matches!(empty.snapshot().availability, Availability::Empty));
    assert_eq!(
        empty.snapshot().message_key.as_deref(),
        Some("nothing here")
    );

    source.set_fail(true);
    let failing = manager.observe(ValueQuery {
        key_name: "present",
        dep: Key::A,
    });
    manager.load(&failing);
    let state = failing.snapshot();
    assert!(matches!(state.availability, Availability::None));
    assert!(!matches!(state.problem, Problem::None));
    assert!(state.data.is_none());
    assert!(matches!(state.recovery, Recovery::AutoWhenOnline));
    assert!(!matches!(state.problem, Problem::None));
}

#[test]
fn subscribe_replays_current_snapshot_immediately() {
    let (_source, _bus, manager) = setup();
    let q = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _sub = q.subscribe(move |s| sink.lock().unwrap().push(s.availability));
    assert_eq!(*seen.lock().unwrap(), vec![Availability::None]);
    manager.load_initial();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Availability::None, Availability::Empty]
    );
}

#[test]
fn identical_reload_publishes_nothing() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = calls.clone();
    let _sub = q.subscribe(move |_| {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    // Replay counts as one.
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    bus.publish(vec![Key::A]);
    bus.publish(vec![Key::A]);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn dependency_routing_only_reloads_matching_queries() {
    let (source, bus, manager) = setup();
    source.set("a", "A1");
    source.set("b", "B1");
    let qa = manager.observe(ValueQuery {
        key_name: "a",
        dep: Key::A,
    });
    let qb = manager.observe(ValueQuery {
        key_name: "b",
        dep: Key::B,
    });
    manager.load_initial();

    source.set("a", "A2");
    bus.publish(vec![Key::A]);
    assert_eq!(qa.snapshot().data.as_deref(), Some("A2"));
    assert_eq!(qb.snapshot().data.as_deref(), Some("B1"));
}

#[test]
fn failed_reload_preserves_ready_data_and_status() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    source.set_fail(true);
    bus.publish(vec![Key::A]);
    let state = q.snapshot();
    assert!(matches!(state.availability, Availability::Full));
    assert_eq!(state.data.as_deref(), Some("val1"));
    assert!(matches!(state.freshness, Freshness::Stale));
    assert!(matches!(state.problem, Problem::RefreshDeferred));
    assert!(matches!(state.recovery, Recovery::AutoWhenOnline)); // auto, no manual retry
}

#[test]
fn begin_refresh_preserves_ready_and_empty() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let ready = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    let empty = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    manager.load_initial();

    let _t = ready.begin_refresh();
    let s = ready.snapshot();
    assert!(matches!(s.availability, Availability::Full));
    assert!(matches!(s.activity, Activity::Refreshing));
    assert_eq!(s.data.as_deref(), Some("val1"));

    let _t = empty.begin_refresh();
    let s = empty.snapshot();
    assert!(matches!(s.availability, Availability::Empty));
    assert!(matches!(s.activity, Activity::Refreshing));
    assert_eq!(s.message_key.as_deref(), Some("nothing here"));
}

#[test]
fn superseded_refresh_failure_is_dropped() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let token = q.begin_refresh();
    // A commit-driven reload supersedes the refresh token.
    manager.load(&q);
    assert!(matches!(q.snapshot().availability, Availability::Full));
    assert!(!matches!(q.snapshot().activity, Activity::Refreshing));
    q.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);
    let state = q.snapshot();
    assert!(matches!(state.availability, Availability::Full));
    assert!(matches!(state.problem, Problem::None));
}

#[test]
fn deferred_refresh_without_data_is_calm_and_typed() {
    let (_source, _bus, manager) = setup();
    let q = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    let token = q.begin_refresh();
    assert!(matches!(q.snapshot().activity, Activity::LoadingInitial));
    q.defer_refresh(token, Problem::OfflineNoLocalData, Recovery::AutoWhenOnline);
    let state = q.snapshot();
    assert!(matches!(state.availability, Availability::None));
    assert!(matches!(state.problem, Problem::OfflineNoLocalData));
    assert!(matches!(state.recovery, Recovery::AutoWhenOnline));
    assert!(matches!(state.activity, Activity::Idle));
}

#[test]
fn panicking_loader_becomes_error_state_not_writer_panic() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let good = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    let bad = manager.observe(PanicQuery);
    manager.load_initial();
    assert!(matches!(good.snapshot().availability, Availability::Full));
    let state = bad.snapshot();
    assert!(matches!(state.availability, Availability::None));
    assert!(matches!(state.problem, Problem::LoadDeferred));
    assert!(matches!(state.recovery, Recovery::AutoWhenOnline));

    // Publishing (the writer path) must not panic either.
    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(good.snapshot().data.as_deref(), Some("val2"));
    assert!(matches!(bad.snapshot().availability, Availability::None));
}

#[test]
fn panicking_listener_is_isolated() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    let _bad = q.subscribe(|_| panic!("listener boom"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _good = q.subscribe(move |s| {
        if let Some(d) = &s.data {
            sink.lock().unwrap().push(d.clone());
        }
    });
    manager.load_initial();
    assert_eq!(*seen.lock().unwrap(), vec!["val1".to_string()]);
}

#[test]
fn execute_one_off_does_not_subscribe_or_publish() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let result = manager
        .execute(ValueQuery {
            key_name: "k",
            dep: Key::A,
        })
        .unwrap();
    assert_eq!(result.as_deref(), Some("val1"));
}

#[test]
fn refresh_primitives_no_raw_error_no_retry_surface() {
    // M8 owns fetch scheduling; query exposes typed primitives only.
    let (source, _bus, manager) = setup();
    source.set("present", "seed");
    let q = manager.observe(ValueQuery {
        key_name: "present",
        dep: Key::A,
    });
    manager.load_initial();
    let token = q.begin_refresh();
    assert!(matches!(q.snapshot().activity, Activity::Refreshing));
    q.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);
    let s = q.snapshot();
    assert_eq!(s.data.as_deref(), Some("seed"));
    assert!(matches!(s.availability, Availability::Full));
    assert!(matches!(s.freshness, Freshness::Stale));
    assert!(matches!(s.problem, Problem::RefreshDeferred));
    assert!(matches!(s.recovery, Recovery::AutoWhenOnline));
    assert!(matches!(s.activity, Activity::Idle));
}

#[test]
fn publish_activates_all_before_notifying_any() {
    // A listener on the first query must observe the second query
    // already activated with new data (no torn cross-section reads).
    let (source, bus, manager) = setup();
    source.set("a", "A1");
    source.set("b", "B1");
    let qa = manager.observe(ValueQuery {
        key_name: "a",
        dep: Key::A,
    });
    let qb = manager.observe(ValueQuery {
        key_name: "b",
        dep: Key::A,
    });
    manager.load_initial();

    let observed_b = Arc::new(Mutex::new(Vec::new()));
    let sink = observed_b.clone();
    let qb_snapshot = qb.clone();
    let _sub = qa.subscribe(move |s| {
        if s.data.is_some() {
            sink.lock()
                .unwrap()
                .push(qb_snapshot.snapshot().data.clone());
        }
    });

    source.set("a", "A2");
    source.set("b", "B2");
    bus.publish(vec![Key::A]);

    let seen = observed_b.lock().unwrap().clone();
    // Replay at subscribe time saw B1; publish notification must see B2.
    assert!(seen.contains(&Some("B2".to_string())), "{seen:?}");
    assert_eq!(seen.last().unwrap(), &Some("B2".to_string()));
}

#[test]
fn bus_panicking_listener_does_not_stop_publisher() {
    let bus = ChangeBus::<Key>::new();
    let _bad = bus.subscribe(|_| panic!("bus listener boom"));
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = calls.clone();
    let _good = bus.subscribe(move |_| {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    bus.publish(vec![Key::A]);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

struct PanicReadyMessageQuery;
impl Query<Source, Key> for PanicReadyMessageQuery {
    type Output = String;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::A]
    }
    fn ready_message(&self, _data: &String) -> Option<String> {
        panic!("boom ready_message");
    }
    fn execute(&self, source: &Source) -> Result<Option<String>, String> {
        source.get("k")
    }
}

struct PanicEmptyMessageQuery;
impl Query<Source, Key> for PanicEmptyMessageQuery {
    type Output = String;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::A]
    }
    fn empty_message(&self) -> Option<String> {
        panic!("boom empty_message");
    }
    fn execute(&self, _source: &Source) -> Result<Option<String>, String> {
        Ok(None)
    }
}

#[test]
fn panicking_message_hooks_do_not_break_publish_or_lose_data() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let ready = manager.observe(PanicReadyMessageQuery);
    let empty = manager.observe(PanicEmptyMessageQuery);
    manager.load_initial();
    assert!(matches!(ready.snapshot().availability, Availability::Full));
    assert_eq!(ready.snapshot().data.as_deref(), Some("val1"));
    // message_key may be None or preserved
    assert!(matches!(empty.snapshot().availability, Availability::Empty));

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(ready.snapshot().data.as_deref(), Some("val2"));
}

#[test]
fn subscribe_during_dispatch_replays_current_then_follows() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let second_seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let second_slot: Arc<Mutex<Option<Subscription<String>>>> = Arc::new(Mutex::new(None));
    let first_seen = Arc::new(Mutex::new(Vec::<String>::new()));

    let q_for_listener = q.clone();
    let second_seen_clone = second_seen.clone();
    let second_slot_clone = second_slot.clone();
    let first_seen_clone = first_seen.clone();
    let _first_sub = q.subscribe(move |s| {
        let Some(data) = &s.data else { return };
        first_seen_clone.lock().unwrap().push(data.clone());
        if data == "val2" {
            let mut slot = second_slot_clone.lock().unwrap();
            if slot.is_none() {
                let sink = second_seen_clone.clone();
                *slot = Some(q_for_listener.subscribe(move |s2| {
                    if let Some(d) = &s2.data {
                        sink.lock().unwrap().push(d.clone());
                    }
                }));
            }
        }
    });

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(*second_seen.lock().unwrap(), vec!["val2".to_string()]);

    source.set("k", "val3");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *second_seen.lock().unwrap(),
        vec!["val2".to_string(), "val3".to_string()]
    );
    assert_eq!(
        *first_seen.lock().unwrap(),
        vec!["val1".to_string(), "val2".to_string(), "val3".to_string()]
    );
}

#[test]
fn listener_may_publish_other_query() {
    let (source, bus, manager) = setup();
    source.set("a", "A1");
    source.set("b", "B1");
    let qa = manager.observe(ValueQuery {
        key_name: "a",
        dep: Key::A,
    });
    let qb = manager.observe(ValueQuery {
        key_name: "b",
        dep: Key::B,
    });
    manager.load_initial();

    let source_in_listener = source.clone();
    let bus_in_listener = bus.clone();
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fired_clone = fired.clone();
    let _sub = qa.subscribe(move |s| {
        if s.data.as_deref() == Some("A2")
            && !fired_clone.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            source_in_listener.set("b", "B2");
            bus_in_listener.publish(vec![Key::B]);
        }
    });

    source.set("a", "A2");
    bus.publish(vec![Key::A]);
    assert_eq!(qb.snapshot().data.as_deref(), Some("B2"));
}

struct CounterSource {
    n: std::sync::atomic::AtomicUsize,
}

struct CounterQuery;
impl Query<CounterSource, Key> for CounterQuery {
    type Output = u64;
    fn dependencies(&self) -> Vec<Key> {
        vec![Key::A]
    }
    fn execute(&self, source: &CounterSource) -> Result<Option<u64>, String> {
        let n = source.n.load(std::sync::atomic::Ordering::SeqCst);
        Ok((n > 0).then_some(n as u64))
    }
}

#[test]
fn concurrent_subscribe_and_publish_observe_monotonic_states() {
    let source = Arc::new(CounterSource {
        n: std::sync::atomic::AtomicUsize::new(0),
    });
    let bus = ChangeBus::<Key>::new();
    let manager = Arc::new(QueryManager::new(source.clone(), bus.clone()));
    let q = manager.observe(CounterQuery);

    let seen = Arc::new(Mutex::new(Vec::<u64>::new()));
    let seen_clone = seen.clone();
    let q_for_sub = q.clone();
    let subscriber = std::thread::spawn(move || {
        let _sub = q_for_sub.subscribe(move |s| {
            if let Some(v) = s.data {
                seen_clone.lock().unwrap().push(v);
            }
        });
        // Keep the subscription alive until publishing finishes.
        std::thread::sleep(std::time::Duration::from_millis(50));
        _sub
    });

    let publisher = {
        let source = source.clone();
        let bus = bus.clone();
        std::thread::spawn(move || {
            for i in 1..=100usize {
                source.n.store(i, std::sync::atomic::Ordering::SeqCst);
                bus.publish(vec![Key::A]);
            }
        })
    };
    publisher.join().unwrap();
    let _sub = subscriber.join().unwrap();

    let values = seen.lock().unwrap().clone();
    assert!(!values.is_empty());
    assert!(
        values.windows(2).all(|w| w[0] < w[1]),
        "observed states must be strictly increasing, got {values:?}"
    );
    assert_eq!(values.last().copied(), Some(100));
}

#[test]
fn local_subscription_replays_updates_and_unsubscribes() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen: Rc<RefCell<Vec<Option<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let sub = q.subscribe_local(move |s| {
        sink.borrow_mut().push(s.data.clone());
    });
    assert_eq!(*seen.borrow(), vec![Some("val1".to_string())]);

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *seen.borrow(),
        vec![Some("val1".to_string()), Some("val2".to_string())]
    );

    drop(sub);
    source.set("k", "val3");
    bus.publish(vec![Key::A]);
    assert_eq!(seen.borrow().len(), 2, "dropped local subscription is gone");
}

#[test]
fn local_listener_panic_is_isolated() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let _bad = q.subscribe_local(|_| panic!("local boom"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _good = q.subscribe_local(move |s| {
        if let Some(d) = &s.data {
            sink.lock().unwrap().push(d.clone());
        }
    });
    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["val1".to_string(), "val2".to_string()]
    );
}

#[test]
fn local_subscribe_during_shared_dispatch_delivers_once() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let local_seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let q_for_shared = q.clone();
    let local_seen_clone = local_seen.clone();
    let shared_fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fired_clone = shared_fired.clone();
    let _shared = q.subscribe(move |s| {
        if s.data.as_deref() == Some("val2")
            && !fired_clone.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            let sink = local_seen_clone.clone();
            // The non-Send handle lives in thread-local storage: the
            // shared listener itself must stay Send + Sync.
            LOCAL_TEST_HANDLE.with(|slot| {
                *slot.borrow_mut() = Some(q_for_shared.subscribe_local(move |s2| {
                    if let Some(d) = &s2.data {
                        sink.lock().unwrap().push(d.clone());
                    }
                }));
            });
        }
    });

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *local_seen.lock().unwrap(),
        vec!["val2".to_string()],
        "replay during dispatch must not be followed by duplicate delivery of same sequence"
    );

    source.set("k", "val3");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *local_seen.lock().unwrap(),
        vec!["val2".to_string(), "val3".to_string()]
    );

    LOCAL_TEST_HANDLE.with(|slot| {
        let _ = slot.borrow_mut().take();
    });
}

#[test]
fn local_unsubscribe_during_local_dispatch_affects_future_rounds_only() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen_a: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_b: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let slot_b: Rc<RefCell<Option<LocalSubscription<String>>>> = Rc::new(RefCell::new(None));

    // A subscribes first so it runs before B in the local phase.
    let seen_a_clone = seen_a.clone();
    let slot_b_clone = slot_b.clone();
    let _sub_a = q.subscribe_local(move |s| {
        if let Some(d) = &s.data {
            seen_a_clone.borrow_mut().push(d.clone());
            if d == "val2" {
                // Drop B mid-dispatch: B was captured for this round.
                let _ = slot_b_clone.borrow_mut().take();
            }
        }
    });
    let seen_b_clone = seen_b.clone();
    *slot_b.borrow_mut() = Some(q.subscribe_local(move |s| {
        if let Some(d) = &s.data {
            seen_b_clone.borrow_mut().push(d.clone());
        }
    }));

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *seen_b.borrow(),
        vec!["val1".to_string(), "val2".to_string()],
        "in-flight captured round still delivers to B"
    );

    source.set("k", "val3");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *seen_b.borrow(),
        vec!["val1".to_string(), "val2".to_string()],
        "no future rounds after drop"
    );
    assert_eq!(
        *seen_a.borrow(),
        vec!["val1".to_string(), "val2".to_string(), "val3".to_string()]
    );
}

#[test]
fn local_subscription_is_thread_affine() {
    use std::sync::mpsc;

    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let seen_in_thread = seen.clone();
    let thread = std::thread::spawn(move || {
        let sink = seen_in_thread.clone();
        let sub = q.subscribe_local(move |s| {
            sink.lock().unwrap().push(s.data.clone());
        });
        ready_tx.send(()).unwrap();
        let _ = release_rx.recv();
        drop(sub); // same-thread drop succeeds
    });

    ready_rx.recv().unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![Some("val1".to_string())]);

    // Publishing from this (different) thread does not reach the
    // other thread's local listeners.
    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(*seen.lock().unwrap(), vec![Some("val1".to_string())]);

    release_tx.send(()).unwrap();
    thread.join().unwrap();

    // After the owning thread dropped its subscription and exited,
    // further publishes are harmless and still do not reach it.
    source.set("k", "val3");
    bus.publish(vec![Key::A]);
    assert_eq!(*seen.lock().unwrap(), vec![Some("val1".to_string())]);
}

#[test]
fn thread_exit_with_live_local_subscription_does_not_break_later_publish() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let seen_in_thread = seen.clone();
    let q_in_thread = q.clone();
    let handle = std::thread::spawn(move || {
        let sink = seen_in_thread.clone();
        let sub = q_in_thread.subscribe_local(move |s| {
            sink.lock().unwrap().push(s.data.clone());
        });
        // Thread exits with the handle still in scope: it drops here,
        // on its owning thread, before thread-local storage teardown.
        drop(sub);
    });
    handle.join().unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![Some("val1".to_string())]);

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(q.snapshot().data.as_deref(), Some("val2"));
}

#[cfg(feature = "tokio-watch")]
#[test]
fn tokio_watch_mirror_tracks_swaps_before_dispatch() {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc as StdArc;
    use std::task::{Context, Poll, Wake};

    fn poll_once<F: Future>(f: &mut Pin<Box<F>>) -> Poll<F::Output> {
        struct Nop;
        impl Wake for Nop {
            fn wake(self: StdArc<Self>) {}
        }
        let waker = std::task::Waker::from(StdArc::new(Nop));
        f.as_mut().poll(&mut Context::from_waker(&waker))
    }

    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    // A panicking shared listener must not prevent the watch mirror:
    // mirroring happens at swap-in, before dispatch.
    let _bad = q.subscribe(|_| panic!("listener boom"));
    manager.load_initial();

    let mut rx = q.watch_receiver();
    assert_eq!(rx.borrow().data.as_deref(), Some("val1"));

    let mut changed = Box::pin(rx.changed());
    assert!(matches!(poll_once(&mut changed), Poll::Pending));

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert!(matches!(poll_once(&mut changed), Poll::Ready(Ok(()))));
    drop(changed);
    assert_eq!(rx.borrow().data.as_deref(), Some("val2"));
    assert!(matches!(rx.borrow().availability, Availability::Full));
}

#[test]
fn local_subscription_survives_external_query_handle_drop() {
    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let sink = seen.clone();
    let _sub = q.subscribe_local(move |s| sink.lock().unwrap().push(s.data.clone()));
    drop(q);

    source.set("k", "val2");
    bus.publish(vec![Key::A]);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("val1".to_string()), Some("val2".to_string())],
        "manager-held query clone keeps delivering after external handle drop"
    );
}

#[test]
fn local_subscription_drop_after_manager_drop_is_clean() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let sink = seen.clone();
    let sub = q.subscribe_local(move |s| sink.lock().unwrap().push(s.data.clone()));

    drop(manager);
    assert!(matches!(q.snapshot().availability, Availability::Full));

    drop(sub);
    let _token = q.begin_refresh();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("val1".to_string())],
        "no delivery after subscription drop, regardless of manager lifetime"
    );
}

#[cfg(feature = "tokio-watch")]
#[test]
fn tokio_watch_rapid_swaps_coalesce_to_latest_for_receiver() {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc as StdArc;
    use std::task::{Context, Poll, Wake};

    fn poll_once<F: Future>(f: &mut Pin<Box<F>>) -> Poll<F::Output> {
        struct Nop;
        impl Wake for Nop {
            fn wake(self: StdArc<Self>) {}
        }
        let waker = std::task::Waker::from(StdArc::new(Nop));
        f.as_mut().poll(&mut Context::from_waker(&waker))
    }

    let (source, bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();

    let mut rx = q.watch_receiver();
    let mut changed = Box::pin(rx.changed());
    assert!(matches!(poll_once(&mut changed), Poll::Pending));

    for value in ["val2", "val3", "val4"] {
        source.set("k", value);
        bus.publish(vec![Key::A]);
    }
    // One wakeup for the burst; borrow() observes the latest swap.
    assert!(matches!(poll_once(&mut changed), Poll::Ready(Ok(()))));
    drop(changed);
    assert_eq!(rx.borrow().data.as_deref(), Some("val4"));
    let mut changed_again = Box::pin(rx.changed());
    assert!(matches!(poll_once(&mut changed_again), Poll::Pending));
}

// Module 8 WP0 gate (design §8): finisher sampling surface,
// current-token polling, and same-lock activation recording.

#[test]
fn finisher_sample_equal_state_activation_records_token_with_unchanged_seq() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let first = q.finisher_sample();
    assert_eq!(first.state.data.as_deref(), Some("val1"));
    assert_eq!(first.seq, 1);
    assert_eq!(first.current_token, 1);
    assert_eq!(
        first.activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        })
    );

    // Identical reload: swap suppressed as equal-state (no seq
    // bump, no notification), but the activation is recorded with
    // the reload's compute token and the unchanged seq.
    manager.load(&q);
    let second = q.finisher_sample();
    assert_eq!(second.state.data.as_deref(), Some("val1"));
    assert_eq!(second.seq, 1);
    assert_eq!(second.current_token, 2);
    assert_eq!(
        second.activation,
        Some(ActivationRecord {
            token: 2,
            seq: 1,
            scope_generation: 0
        })
    );
}

#[test]
fn finisher_sample_scope_suppressed_activation_records_nothing() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    q.set_scope_generation(5);
    q.compute_next(Ok(Some("val2".to_string())), None);
    // Expected-generation mismatch: pending taken and dropped,
    // nothing recorded, state untouched.
    assert!(q.activate_pending_scoped(0, 0).is_none());
    let sample = q.finisher_sample();
    assert_eq!(sample.state.data.as_deref(), Some("val1"));
    assert_eq!(sample.scope_generation, 5);
    assert_eq!(sample.current_token, 2);
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        })
    );
    // Pending was dropped, not left behind.
    assert!(q.activate_pending().is_none());
}

#[test]
fn scoped_equal_state_new_stamp_activation_records_new_seq_and_stamp() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial_scoped(0, 1);
    assert_eq!(
        q.finisher_sample().activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 1
        })
    );
    // Same value, new stamp: not suppressed — seq bumps and the
    // activation records the new stamp.
    q.compute_next(Ok(Some("val1".to_string())), None);
    assert!(q.activate_pending_scoped(1, 2).is_some());
    let sample = q.finisher_sample();
    assert_eq!(sample.scope_generation, 2);
    assert_eq!(sample.seq, 2);
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 2,
            seq: 2,
            scope_generation: 2
        })
    );
}

#[test]
fn begin_refresh_then_load_records_activation_token() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let refresh_token = q.begin_refresh();
    assert_eq!(refresh_token, 2);
    source.set("k", "val2");
    manager.load(&q); // success limb: new compute token
    let sample = q.finisher_sample();
    assert_eq!(sample.state.data.as_deref(), Some("val2"));
    assert!(matches!(sample.state.activity, Activity::Idle));
    assert!(matches!(sample.state.freshness, Freshness::Fresh));
    assert_eq!(sample.current_token, 3);
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 3,
            seq: sample.seq,
            scope_generation: 0
        })
    );
    assert_eq!(
        sample.activation.unwrap().token,
        q.current_load_generation()
    );
}

#[test]
fn begin_and_fail_refresh_do_not_record_activation() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let token = q.begin_refresh();
    assert_eq!(
        q.finisher_sample().activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        }),
        "swap_and_notify (begin_refresh) records no activation"
    );
    q.defer_refresh(token, Problem::OfflineNoLocalData, Recovery::AutoWhenOnline);
    let sample = q.finisher_sample();
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        }),
        "swap_and_notify (defer_refresh) records no activation"
    );
    assert!(matches!(sample.state.problem, Problem::OfflineNoLocalData));
    assert!(matches!(sample.state.recovery, Recovery::AutoWhenOnline));
}

#[test]
fn activate_pending_token_mismatch_drops_pending_and_records_nothing() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    q.compute_next(Ok(Some("val2".to_string())), None); // pending token 2
    let _refresh_token = q.begin_refresh(); // generation now 3
    assert!(q.activate_pending().is_none());
    let sample = q.finisher_sample();
    assert_eq!(sample.current_token, 3);
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        })
    );
    assert!(q.activate_pending().is_none(), "pending was dropped");
}

#[test]
fn reset_to_initial_deferred_clears_activation_record() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    assert!(q.finisher_sample().activation.is_some());
    let _notification = q.reset_to_initial_deferred(9);
    let sample = q.finisher_sample();
    assert_eq!(sample.activation, None);
    assert_eq!(sample.scope_generation, 9);
    assert!(matches!(sample.state.availability, Availability::None));
    assert!(matches!(sample.state.activity, Activity::Idle));
}

#[test]
fn current_load_generation_polling_returns_current_token() {
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    assert_eq!(q.current_load_generation(), 0);
    assert_eq!(q.finisher_sample().current_token, 0);
    assert_eq!(q.finisher_sample().activation, None);
    manager.load(&q);
    assert_eq!(q.current_load_generation(), 1);
    assert_eq!(q.finisher_sample().current_token, 1);
    manager.load(&q);
    assert_eq!(q.current_load_generation(), 2);
    assert_eq!(q.finisher_sample().current_token, 2);
}

#[test]
fn finisher_sample_with_declared_returns_atomic_stamp_and_sample() {
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    let (source, _bus, manager) = setup();
    source.set("k", "val1");
    let q = manager.observe(ValueQuery {
        key_name: "k",
        dep: Key::A,
    });
    manager.load_initial();
    let declared = Arc::new(AtomicU64::new(42));
    let source_cell = declared.clone();
    let (sample, stamp) =
        q.finisher_sample_with_declared(&move || source_cell.load(AtomicOrdering::SeqCst));
    assert_eq!(stamp, 42);
    assert_eq!(sample.state.data.as_deref(), Some("val1"));
    assert_eq!(sample.seq, 1);
    assert_eq!(sample.current_token, q.current_load_generation());
    assert_eq!(
        sample.activation,
        Some(ActivationRecord {
            token: 1,
            seq: 1,
            scope_generation: 0
        })
    );
    declared.store(43, AtomicOrdering::SeqCst);
    let source_cell = declared.clone();
    let (sample2, stamp2) =
        q.finisher_sample_with_declared(&move || source_cell.load(AtomicOrdering::SeqCst));
    assert_eq!(stamp2, 43);
    assert_eq!(sample2.seq, sample.seq);
    assert_eq!(sample2.activation, sample.activation);
}

// --- Module 9 Phase 4: query diagnostic producer ---

use crate::diagnostics::{
    DiagnosticSink, DiagnosticsHandle, EvidenceDetail, EvidenceRecord, Level, QueryEvidence,
    SessionConfig,
};

#[derive(Default)]
struct CaptureSink {
    records: Mutex<Vec<EvidenceRecord>>,
}

impl CaptureSink {
    fn take(&self) -> Vec<EvidenceRecord> {
        self.records.lock().unwrap().clone()
    }
}

impl DiagnosticSink for CaptureSink {
    fn record(&self, record: EvidenceRecord) {
        self.records.lock().unwrap().push(record);
    }
}

struct PanicSink;

impl DiagnosticSink for PanicSink {
    fn record(&self, _record: EvidenceRecord) {
        panic!("sink exploded");
    }
}

fn diag_handle(sink: Arc<dyn DiagnosticSink>, level: Level) -> DiagnosticsHandle {
    DiagnosticsHandle::new(SessionConfig::test(level), sink)
}

fn query_detail(record: &EvidenceRecord) -> QueryEvidence {
    match &record.detail {
        EvidenceDetail::Query(detail) => detail.clone(),
        other => panic!("expected query detail, got {other:?}"),
    }
}

struct LabelledQuery {
    key_name: &'static str,
}

impl Query<Source, Key> for LabelledQuery {
    type Output = String;

    fn dependencies(&self) -> Vec<Key> {
        vec![Key::A]
    }

    fn identity(&self) -> Option<&'static str> {
        Some("labelled")
    }

    fn execute(&self, source: &Source) -> Result<Option<String>, String> {
        source.get(self.key_name)
    }
}

#[test]
fn manager_publish_emits_ready_and_empty_with_identity_labels() {
    let (source, _bus, manager) = setup();
    source.set("present", "hello");
    let sink = Arc::new(CaptureSink::default());
    manager.set_diagnostics(diag_handle(sink.clone(), Level::Light));

    let labelled = manager.observe(LabelledQuery {
        key_name: "present",
    });
    let unlabelled = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    manager.load_initial();

    let records = sink.take();
    assert_eq!(records.len(), 2);
    let labelled_rec = records
        .iter()
        .find(|r| r.entity.query_label == Some("labelled"))
        .expect("labelled evidence");
    assert_eq!(labelled_rec.module.code(), "query");
    assert_eq!(labelled_rec.reason_code, "ready");
    assert_eq!(
        labelled_rec.outcome,
        Some(crate::diagnostics::Outcome::Succeeded)
    );
    assert_eq!(labelled_rec.entity.query_instance, Some(labelled.id()));
    assert_eq!(query_detail(labelled_rec).availability, Availability::Full);

    let unlabelled_rec = records
        .iter()
        .find(|r| r.entity.query_label.is_none())
        .expect("unlabelled evidence");
    assert_eq!(unlabelled_rec.reason_code, "empty");
    assert_eq!(unlabelled_rec.entity.query_instance, Some(unlabelled.id()));
    assert_eq!(
        query_detail(unlabelled_rec).availability,
        Availability::Empty
    );
}

#[test]
fn handle_propagates_retroactively_to_registered_queries() {
    let (source, bus, manager) = setup();
    source.set("present", "hello");
    let q = manager.observe(LabelledQuery {
        key_name: "present",
    });
    manager.load_initial();
    assert_eq!(q.snapshot().data.as_deref(), Some("hello"));

    let sink = Arc::new(CaptureSink::default());
    manager.set_diagnostics(diag_handle(sink.clone(), Level::Light));
    assert!(sink.take().is_empty());

    source.set("present", "changed");
    bus.publish(vec![Key::A]);
    let records = sink.take();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].reason_code, "ready");
    assert_eq!(records[0].entity.query_label, Some("labelled"));
    assert_eq!(q.snapshot().data.as_deref(), Some("changed"));
}

#[test]
fn begin_and_defer_emit_on_standalone_query() {
    let sink = Arc::new(CaptureSink::default());
    let q = ObservableQuery::<String>::new();
    q.set_diagnostics(diag_handle(sink.clone(), Level::Light));

    q.publish(Ok(Some("v".to_string())), None);
    let token = q.begin_refresh();
    q.defer_refresh(token, Problem::RefreshDeferred, Recovery::AutoWhenOnline);

    let records = sink.take();
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].reason_code, "ready");
    assert_eq!(records[1].reason_code, "refreshing");
    assert_eq!(query_detail(&records[1]).activity, Activity::Refreshing);
    assert_eq!(records[2].reason_code, "refresh_deferred");
    assert_eq!(
        records[2].outcome,
        Some(crate::diagnostics::Outcome::Deferred)
    );
    assert_eq!(query_detail(&records[2]).problem, Problem::RefreshDeferred);
    assert_eq!(q.snapshot().data.as_deref(), Some("v"));
    assert!(records.windows(2).all(|w| w[0].stamp.seq < w[1].stamp.seq));
}

#[test]
fn equal_state_republish_and_scoped_suppression_emit_nothing() {
    let sink = Arc::new(CaptureSink::default());
    let q = ObservableQuery::<String>::new();
    q.set_diagnostics(diag_handle(sink.clone(), Level::Light));
    q.publish(Ok(Some("x".to_string())), None);
    q.publish(Ok(Some("x".to_string())), None);
    assert_eq!(sink.take().len(), 1);

    let (source, _bus, manager) = setup();
    source.set("present", "hello");
    manager.set_diagnostics(diag_handle(sink.clone(), Level::Light));
    let _q = manager.observe(LabelledQuery {
        key_name: "present",
    });
    manager.load_initial_scoped(999, 999);
    assert_eq!(sink.take().len(), 1);
    assert!(matches!(_q.snapshot().availability, Availability::None));
}

#[test]
fn stale_dispatch_is_rejected_by_the_acceptance_contract() {
    let q = ObservableQuery::<String>::new();
    q.publish(Ok(Some("v1".to_string())), None);
    let stale: Notification<String> = (0, q.snapshot(), Vec::new());
    assert!(!q.dispatch(stale));
}

#[test]
fn snapshots_are_identical_with_and_without_diagnostics() {
    let run = |with_diagnostics: bool| {
        let (source, bus, manager) = setup();
        source.set("present", "hello");
        if with_diagnostics {
            manager.set_diagnostics(diag_handle(Arc::new(CaptureSink::default()), Level::Full));
        }
        let q = manager.observe(ValueQuery {
            key_name: "present",
            dep: Key::A,
        });
        manager.load_initial();
        source.set("present", "changed");
        bus.publish(vec![Key::A]);
        q.snapshot()
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn panicking_sink_does_not_block_publication() {
    let (source, _bus, manager) = setup();
    source.set("present", "hello");
    manager.set_diagnostics(diag_handle(Arc::new(PanicSink), Level::Full));
    let q = manager.observe(LabelledQuery {
        key_name: "present",
    });
    manager.load_initial();
    assert_eq!(q.snapshot().data.as_deref(), Some("hello"));
}

#[test]
fn problem_and_recovery_codes_are_pinned() {
    assert_eq!(Problem::RefreshDeferred.code(), "refresh_deferred");
    assert_eq!(Problem::LoadDeferred.code(), "load_deferred");
    assert_eq!(Problem::OfflineNoLocalData.code(), "offline_no_local_data");
    assert_eq!(Problem::UnknownRecoverable.code(), "unknown_recoverable");
    assert_eq!(Recovery::AutoWhenOnline.code(), "auto_when_online");
    assert_eq!(Recovery::UserActionSafe.code(), "user_action_safe");
    assert_eq!(Availability::Empty.code(), "empty");
    assert_eq!(Activity::LoadingInitial.code(), "loading_initial");
    assert_eq!(Freshness::Stale.code(), "stale");
    assert_eq!(DataOrigin::RemoteApplied.code(), "remote_applied");
}

// --- Module 9 Phase 12e: query inspection enumeration ---

#[test]
fn inspect_queries_enumerates_with_bounds_labels_and_states() {
    let (source, _bus, manager) = setup();
    source.set("present", "hello");
    let sink = Arc::new(CaptureSink::default());
    manager.set_diagnostics(diag_handle(sink.clone(), Level::Light));

    let labelled = manager.observe(LabelledQuery {
        key_name: "present",
    });
    let _unlabelled = manager.observe(ValueQuery {
        key_name: "missing",
        dep: Key::A,
    });
    manager.load_initial();

    let stamped_before = sink.take().len() as u64;
    let inspected = manager.inspect_queries(10);
    assert_eq!(
        inspected.consistency,
        crate::diagnostics::Consistency::BundleSequential
    );
    assert_eq!(inspected.limit, Some(10));
    assert!(!inspected.truncated);
    assert_eq!(inspected.session_id(), Some("test-session"));
    assert_eq!(inspected.at_seq(), Some(stamped_before));
    assert_eq!(inspected.value.total_count, 2);
    assert_eq!(inspected.value.queries.len(), 2);
    let first = &inspected.value.queries[0];
    assert_eq!(first.query_instance, labelled.id());
    assert_eq!(first.label, Some("labelled"));
    assert_eq!(first.availability, Availability::Full);
    assert!(first.has_data);
    assert_eq!(inspected.value.queries[1].availability, Availability::Empty);
    assert_eq!(inspected.value.queries[1].label, None);
    // Inspection emitted nothing.
    assert_eq!(sink.take().len(), stamped_before as usize);

    let limited = manager.inspect_queries(1);
    assert!(limited.truncated);
    assert_eq!(limited.value.total_count, 2);
    assert_eq!(limited.value.queries.len(), 1);
    assert_eq!(limited.value.queries[0].label, Some("labelled"));
}

#[test]
fn inspect_queries_distinguishes_unresolved_from_empty() {
    let (_source, _bus, manager) = setup();
    let _q = manager.observe(LabelledQuery {
        key_name: "missing",
    });
    let inspected = manager.inspect_queries(10);
    assert_eq!(inspected.value.total_count, 1);
    let view = &inspected.value.queries[0];
    assert_eq!(
        view.availability,
        Availability::None,
        "never loaded is unresolved, not authoritative empty"
    );
    assert_eq!(view.seq, 0);
    assert!(!view.has_data);
    assert_eq!(
        inspected.watermark, None,
        "unwired manager invents no watermark"
    );
}

#[test]
fn standalone_inspect_redacts_result_payload() {
    let sink = Arc::new(CaptureSink::default());
    let q = ObservableQuery::<String>::new();
    q.set_diagnostics(diag_handle(sink.clone(), Level::Light));

    let before = q.inspect();
    assert_eq!(
        before.consistency,
        crate::diagnostics::Consistency::PerModuleAtomic
    );
    assert_eq!(before.at_seq(), Some(0));
    assert_eq!(before.value.availability, Availability::None);

    q.publish(Ok(Some("payload-secret".to_string())), None);
    let after = q.inspect();
    assert!(after.value.has_data);
    assert_eq!(after.value.availability, Availability::Full);
    assert!(
        !format!("{:?}", after.value).contains("payload-secret"),
        "query result data must never project"
    );
    // Only the publish itself emitted; inspections emitted nothing.
    assert_eq!(sink.take().len(), 1);
}
