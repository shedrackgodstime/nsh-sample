use crate::queries::ObservableQuery;
use crate::repository::DataKey;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DIAGNOSTIC_EVENT_LIMIT: usize = 200;

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticCategory {
    Query,
    Repository,
    Runtime,
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticOutcome {
    Started,
    Succeeded,
    Failed,
}

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticEvent {
    pub sequence: u64,
    pub elapsed_ms: u64,
    pub category: DiagnosticCategory,
    pub operation: String,
    pub outcome: DiagnosticOutcome,
    pub duration_ms: Option<u64>,
    pub changed_keys: Vec<DataKey>,
}

struct FeedState {
    next_sequence: u64,
    events: VecDeque<DiagnosticEvent>,
}

#[derive(Clone)]
pub struct DiagnosticFeed {
    state: Arc<Mutex<FeedState>>,
    publish_lock: Arc<Mutex<()>>,
    events: ObservableQuery<Vec<DiagnosticEvent>>,
    started_at: Arc<Instant>,
    capacity: usize,
}

impl DiagnosticFeed {
    pub fn new() -> Self {
        Self::with_capacity(DIAGNOSTIC_EVENT_LIMIT)
    }

    fn with_capacity(capacity: usize) -> Self {
        // Born Unresolved, like every other query: the first
        // recorded event publishes Ready. Seeding Ready(empty)
        // would make "no events yet" indistinguishable from
        // "feed not started" (and TS null branches dead).
        let events = ObservableQuery::new();
        DiagnosticFeed {
            state: Arc::new(Mutex::new(FeedState {
                next_sequence: 0,
                events: VecDeque::new(),
            })),
            publish_lock: Arc::new(Mutex::new(())),
            events,
            started_at: Arc::new(Instant::now()),
            capacity: capacity.max(1),
        }
    }

    pub fn observe(&self) -> ObservableQuery<Vec<DiagnosticEvent>> {
        self.events.clone()
    }

    pub(crate) fn record(
        &self,
        category: DiagnosticCategory,
        operation: &str,
        outcome: DiagnosticOutcome,
        changed_keys: Vec<DataKey>,
        duration: Option<Duration>,
    ) {
        // Recording is unconditional (bounded at capacity); the
        // debug-build gate lives in ext presentation enablement,
        // the one place that decides visibility.
        let notification = {
            let _publish = self
                .publish_lock
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let snapshot = {
                let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                let event = DiagnosticEvent {
                    sequence: state.next_sequence,
                    elapsed_ms: self.started_at.elapsed().as_millis() as u64,
                    category,
                    operation: operation.to_string(),
                    outcome,
                    duration_ms: duration.map(|value| value.as_millis() as u64),
                    changed_keys,
                };
                state.next_sequence += 1;
                state.events.push_back(event);
                while state.events.len() > self.capacity {
                    state.events.pop_front();
                }
                state.events.iter().cloned().collect()
            };
            self.events.compute_next(Ok(Some(snapshot)), None);
            self.events.activate_pending()
        };

        if let Some(notification) = notification {
            self.events.dispatch(notification);
        }
    }
}

impl Default for DiagnosticFeed {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_only_the_newest_events_and_publishes_the_snapshot() {
        let feed = DiagnosticFeed::with_capacity(2);
        for operation in ["first", "second", "third"] {
            feed.record(
                DiagnosticCategory::Runtime,
                operation,
                DiagnosticOutcome::Succeeded,
                Vec::new(),
                Some(Duration::from_millis(1)),
            );
        }

        let snapshot = feed.observe().snapshot();
        let events = snapshot.data.expect("diagnostics data is initialized");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].operation, "second");
        assert_eq!(events[1].operation, "third");
        assert_eq!(events[1].sequence, events[0].sequence + 1);
        assert_eq!(events[1].duration_ms, Some(1));
    }

    #[test]
    fn records_failure_without_storing_error_text_or_payloads() {
        let feed = DiagnosticFeed::new();
        feed.record(
            DiagnosticCategory::Repository,
            "save_profile",
            DiagnosticOutcome::Failed,
            vec![DataKey::Profile],
            None,
        );

        let event = feed.observe().snapshot().data.unwrap().remove(0);
        assert_eq!(event.outcome, DiagnosticOutcome::Failed);
        assert_eq!(event.changed_keys, vec![DataKey::Profile]);
    }
}
