//! Independent host/event-log adapter for readiness.
//!
//! This intentionally does not use the command test adapters or any
//! sample application types. A tiny host driver owns the coordinator
//! and replays lifecycle events in order, mirroring how an app
//! bootstrap coordinator would feed readiness.

use app_model::readiness::{DataAvailability, ReadinessCoordinator, ReadinessPhase, ScopeToken};

enum HostEvent {
    Begin(&'static str),
    Baseline(DataAvailability),
    Start,
    Succeed(DataAvailability),
    Fail,
    Clear,
}

struct Host {
    coordinator: ReadinessCoordinator,
    current: Option<ScopeToken>,
    snapshots: Vec<(ReadinessPhase, DataAvailability)>,
}

impl Host {
    fn new() -> Self {
        Self {
            coordinator: ReadinessCoordinator::new(),
            current: None,
            snapshots: Vec::new(),
        }
    }

    fn apply(&mut self, event: HostEvent) {
        match event {
            HostEvent::Begin(namespace) => {
                self.current = self.coordinator.begin_scope(namespace);
            }
            HostEvent::Baseline(availability) => {
                if let Some(token) = &self.current {
                    self.coordinator.baseline_loaded(token, availability);
                }
            }
            HostEvent::Start => {
                if let Some(token) = &self.current {
                    self.coordinator.reconcile_started(token);
                }
            }
            HostEvent::Succeed(availability) => {
                if let Some(token) = &self.current {
                    self.coordinator.reconcile_succeeded(token, availability);
                }
            }
            HostEvent::Fail => {
                if let Some(token) = &self.current {
                    self.coordinator.reconcile_failed(token);
                }
            }
            HostEvent::Clear => {
                self.current = None;
                self.coordinator.clear_scope();
            }
        }
        self.snapshots.push((
            self.coordinator.snapshot().phase,
            self.coordinator.snapshot().availability,
        ));
    }

    fn replay(&mut self, events: Vec<HostEvent>) {
        for event in events {
            self.apply(event);
        }
    }
}

#[test]
fn event_log_distinguishes_known_empty_from_unknown() {
    let mut empty_host = Host::new();
    empty_host.replay(vec![
        HostEvent::Begin("ns-empty"),
        HostEvent::Baseline(DataAvailability::KnownEmpty),
        HostEvent::Fail,
    ]);
    assert_eq!(
        empty_host.snapshots,
        vec![
            (ReadinessPhase::Starting, DataAvailability::Unknown),
            (ReadinessPhase::Reconciling, DataAvailability::KnownEmpty),
            (ReadinessPhase::Degraded, DataAvailability::KnownEmpty),
        ]
    );
    assert!(empty_host.coordinator.snapshot().has_available_data());

    let mut unknown_host = Host::new();
    unknown_host.replay(vec![
        HostEvent::Begin("ns-unknown"),
        HostEvent::Baseline(DataAvailability::Unknown),
        HostEvent::Fail,
    ]);
    assert_eq!(
        unknown_host.snapshots,
        vec![
            (ReadinessPhase::Starting, DataAvailability::Unknown),
            (ReadinessPhase::Reconciling, DataAvailability::Unknown),
            (ReadinessPhase::Blocked, DataAvailability::Unknown),
        ]
    );
    assert!(!unknown_host.coordinator.snapshot().has_available_data());
}

#[test]
fn event_log_out_of_order_events_do_not_rewrite_ready_state() {
    let mut host = Host::new();
    host.replay(vec![
        HostEvent::Begin("ns-a"),
        HostEvent::Baseline(DataAvailability::KnownPresent),
        HostEvent::Start,
        // Late baseline report during reconciliation is availability-only.
        HostEvent::Baseline(DataAvailability::KnownEmpty),
        HostEvent::Succeed(DataAvailability::KnownPresent),
        // Late failure from an earlier attempt must not downgrade Ready.
        HostEvent::Fail,
    ]);
    assert_eq!(
        host.snapshots,
        vec![
            (ReadinessPhase::Starting, DataAvailability::Unknown),
            (ReadinessPhase::Reconciling, DataAvailability::KnownPresent),
            (ReadinessPhase::Reconciling, DataAvailability::KnownPresent),
            (ReadinessPhase::Reconciling, DataAvailability::KnownEmpty),
            (ReadinessPhase::Ready, DataAvailability::KnownPresent),
            (ReadinessPhase::Ready, DataAvailability::KnownPresent),
        ]
    );
}

#[test]
fn event_log_stale_scope_events_cannot_touch_current_scope() {
    let mut coordinator = ReadinessCoordinator::new();
    let old = coordinator.begin_scope("ns-old").unwrap();
    assert!(coordinator.baseline_loaded(&old, DataAvailability::KnownPresent));

    let current = coordinator.begin_scope("ns-new").unwrap();
    assert!(!coordinator.baseline_loaded(&old, DataAvailability::KnownEmpty));
    assert!(!coordinator.reconcile_started(&old));
    assert!(!coordinator.reconcile_succeeded(&old, DataAvailability::KnownPresent));
    assert!(!coordinator.reconcile_failed(&old));

    assert_eq!(coordinator.snapshot().phase, ReadinessPhase::Starting);
    assert_eq!(
        coordinator.snapshot().availability,
        DataAvailability::Unknown
    );
    assert_eq!(coordinator.current_scope(), Some(&current));

    coordinator.clear_scope();
    assert!(!coordinator.reconcile_succeeded(&current, DataAvailability::KnownPresent));
    assert_eq!(coordinator.snapshot().phase, ReadinessPhase::Unscoped);
}

#[test]
fn event_log_success_requires_known_availability() {
    let mut host = Host::new();
    host.replay(vec![
        HostEvent::Begin("ns-a"),
        HostEvent::Succeed(DataAvailability::Unknown),
        HostEvent::Succeed(DataAvailability::KnownEmpty),
        HostEvent::Clear,
    ]);
    assert_eq!(
        host.snapshots,
        vec![
            (ReadinessPhase::Starting, DataAvailability::Unknown),
            (ReadinessPhase::Starting, DataAvailability::Unknown),
            (ReadinessPhase::Ready, DataAvailability::KnownEmpty),
            (ReadinessPhase::Unscoped, DataAvailability::Unknown),
        ]
    );
}
