//! Bounded in-memory sink: fixed-capacity ring of accepted
//! evidence with a separately retained session header.
//!
//! Loss semantics (docs/module9-diagnostics-contract.md §8.4):
//! - `received` counts records accepted into the ring (under the
//!   ring lock). At any snapshot, `received == records.len() +
//!   evicted` exactly.
//! - `evicted` counts accepted records pushed out of the ring to
//!   make room for newer ones (under the ring lock).
//! - `rejected` counts records dropped on arrival because the
//!   ring lock was contended (atomic, outside the lock — recording
//!   never blocks indefinitely on diagnostics). Records presented
//!   to this sink therefore total `received + rejected`, with
//!   `rejected` read point-in-time at snapshot capture.
//! Records that were never constructed (level `Off`) are not
//! loss: the handle drops them before stamping and they consume
//! no sequence (§8.4), so they appear in no counter here.
//!
//! Ordering: the ring preserves sink-acceptance order; snapshots
//! return records sorted by stamp sequence, which is the
//! canonical session order (concurrent producers stamp before
//! contending for the ring lock, so acceptance order can differ
//! from stamp order — snapshot sorting makes the contract the
//! stamp order, not the race outcome).

use super::{DiagnosticSink, EvidenceRecord, LossCounters, SessionHeader};
use crate::query::ObservableQuery;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Point-in-time pull view of a `BoundedFeedSink`: session header
/// (retained regardless of eviction), retained records in stamp
/// sequence order, and loss counters. Cloning a snapshot never
/// mutates the feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedSnapshot {
    pub header: SessionHeader,
    pub records: Vec<EvidenceRecord>,
    pub counters: LossCounters,
}

struct FeedState {
    records: VecDeque<EvidenceRecord>,
    received: u64,
    evicted: u64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// First concrete `DiagnosticSink`: bounded ring + retained
/// header. `capacity` is coerced to at least 1 (a zero-capacity
/// feed would silently reject everything stamped for it).
pub struct BoundedFeedSink {
    header: SessionHeader,
    capacity: usize,
    state: Mutex<FeedState>,
    rejected: AtomicU64,
    events: ObservableQuery<Vec<EvidenceRecord>>,
    publish_lock: Arc<Mutex<()>>,
}

impl BoundedFeedSink {
    pub fn new(header: SessionHeader, capacity: usize) -> Self {
        BoundedFeedSink {
            header,
            capacity: capacity.max(1),
            state: Mutex::new(FeedState {
                records: VecDeque::new(),
                received: 0,
                evicted: 0,
            }),
            rejected: AtomicU64::new(0),
            events: ObservableQuery::new(),
            publish_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Live observable of the retained window (born with no data,
    /// like every query; first accepted record publishes).
    /// Publication is serialized by the sink’s publish lock, so
    /// observers never see a regressed window under concurrent
    /// producers; `snapshot()` remains the pull API.
    pub fn observe(&self) -> ObservableQuery<Vec<EvidenceRecord>> {
        self.events.clone()
    }

    pub fn header(&self) -> &SessionHeader {
        &self.header
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Pull-only snapshot: clones the retained window (sorted by
    /// stamp sequence) and counters. Never mutates feed state;
    /// the only lock taken is the ring lock, held briefly to clone.
    pub fn snapshot(&self) -> FeedSnapshot {
        let (mut records, received, evicted) = {
            let state = lock(&self.state);
            (
                state.records.iter().cloned().collect::<Vec<_>>(),
                state.received,
                state.evicted,
            )
        };
        records.sort_by_key(|r| r.stamp.seq);
        FeedSnapshot {
            header: self.header.clone(),
            records,
            counters: LossCounters {
                received,
                rejected: self.rejected.load(Ordering::Relaxed),
                evicted,
            },
        }
    }
}

impl DiagnosticSink for BoundedFeedSink {
    /// One `try_lock` attempt on the ring: on contention the
    /// record is rejected and counted, never queued. A poisoned
    /// ring lock is recovered via `into_inner` and acceptance
    /// resumes, matching `snapshot()`. Accepted records then
    /// publish through `observe()` under the publish lock
    /// (serializing snapshot+publish so concurrent producers
    /// cannot regress the observable window); that lock is held
    /// only for the bounded snapshot clone + listener dispatch,
    /// exactly as the sample feed behaved pre-migration.
    fn record(&self, record: EvidenceRecord) {
        use std::sync::TryLockError;
        let _publish_guard = lock(&self.publish_lock);
        let accepted = {
            let mut state = match self.state.try_lock() {
                Ok(guard) => guard,
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => {
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            };
            state.received += 1;
            if state.records.len() >= self.capacity {
                state.records.pop_front();
                state.evicted += 1;
            }
            state.records.push_back(record);
            true
        };
        if accepted {
            let records = self.snapshot().records;
            self.events.publish(Ok(Some(records)), None);
        }
    }
}

impl std::fmt::Debug for BoundedFeedSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = lock(&self.state);
        f.debug_struct("BoundedFeedSink")
            .field("session_id", &self.header.session_id)
            .field("capacity", &self.capacity)
            .field("stored", &state.records.len())
            .field("received", &state.received)
            .field("evicted", &state.evicted)
            .field("rejected", &self.rejected.load(Ordering::Relaxed))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{
        DiagnosticsHandle, EvidenceDetail, EvidenceKind, HostEvidence, Level, Module, SessionConfig,
    };
    use std::sync::Arc;

    fn header() -> SessionHeader {
        DiagnosticsHandle::new(
            SessionConfig::test(Level::Light),
            Arc::new(crate::diagnostics::NoopSink),
        )
        .header()
        .clone()
    }

    fn draft(operation: &'static str) -> EvidenceRecord {
        EvidenceRecord::new(
            Module::Host,
            EvidenceKind::Outcome,
            "succeeded",
            EvidenceDetail::Host(HostEvidence {
                operation,
                category_code: "repository",
                changed_key_codes: Vec::new(),
            }),
        )
    }

    #[test]
    fn rejection_is_counted_separately_from_eviction() {
        let sink = BoundedFeedSink::new(header(), 2);
        // Hold the ring lock: arrival must reject, never block,
        // and must not touch received/evicted.
        let _guard = sink.state.lock().unwrap();
        sink.record(draft("a"));
        sink.record(draft("b"));
        assert_eq!(sink.rejected.load(Ordering::Relaxed), 2);
        assert_eq!(_guard.received, 0);
        assert_eq!(_guard.evicted, 0);
        drop(_guard);

        // After release, normal acceptance resumes; eviction is
        // a distinct counter from the earlier rejections.
        sink.record(draft("c"));
        sink.record(draft("d"));
        sink.record(draft("e"));
        let snap = sink.snapshot();
        assert_eq!(snap.counters.received, 3);
        assert_eq!(snap.counters.rejected, 2);
        assert_eq!(snap.counters.evicted, 1);
        assert_eq!(snap.records.len(), 2);
    }

    #[test]
    fn poisoned_ring_lock_recovers_instead_of_failing() {
        let sink = Arc::new(BoundedFeedSink::new(header(), 4));
        let poisoner = Arc::clone(&sink);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.state.lock().unwrap();
            panic!("poison the ring lock");
        })
        .join();
        // Recording after poisoning must still work (poison-tolerant
        // lock), not panic or silently drop everything.
        sink.record(draft("after-poison"));
        let snap = sink.snapshot();
        assert_eq!(snap.records.len(), 1);
        assert_eq!(snap.counters.received, 1);
    }

    #[test]
    fn observe_publishes_accepted_windows_and_stays_sorted() {
        let sink = Arc::new(BoundedFeedSink::new(header(), 2));
        let observed = sink.observe();
        assert!(observed.snapshot().data.is_none());

        let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink.clone());
        for _ in 0..3 {
            handle.record(draft("op"));
        }
        let published = observed.snapshot().data.expect("feed publishes");
        let seqs: Vec<u64> = published.iter().map(|r| r.stamp.seq).collect();
        assert_eq!(seqs, vec![1, 2]);
    }

    #[test]
    fn handle_and_feed_together_preserve_stamped_order() {
        let sink = Arc::new(BoundedFeedSink::new(header(), 8));
        let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink.clone());
        for _ in 0..3 {
            handle.record(draft("op"));
        }
        let snap = sink.snapshot();
        let seqs: Vec<u64> = snap.records.iter().map(|r| r.stamp.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2]);
    }
}
