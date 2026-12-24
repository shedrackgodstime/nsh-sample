//! The composition spine (docs/composition-contract.md rev. 3.1,
//! audit-repaired). Sealed joining of the four frozen boundaries.
//!
//! Repairs applied (docs/module5-audit.md):
//! - Gate is reentrant (owner-tracked): bootstrap/listener re-entry
//!   into gated calls cannot deadlock (A1). Publication ordering
//!   itself comes from query scope stamps (§6.5), not from holding
//!   the gate across dispatch.
//! - Bootstrap re-derives availability **after** apply from fresh
//!   snapshot reads; success path is proven (A2).
//! - Claims are guarded inside the Delivery claim transaction
//!   (B1); attempts use the post-initiation entry point with no
//!   post-guard scope recheck (B2).
//! - Baselines read via one `snapshot_sections` call (§6.4, B3).
//! - Restart rehydrates readiness under the persisted durable
//!   generation without advancing it (B5).
//! - Empty fingerprints rejected; reset is spine-only (§5.4, B4).

use std::sync::{Arc, Mutex};

use super::store::{ComposedTx, CompositionStore, Receipt, ScopeHead};
use crate::command::{
    Command, CommandFailure, CommandOutcome, Mutation, MutationError, Rejection, RejectionKind,
};
use crate::delivery::{
    AttemptOutcome, Claim, DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore,
    RecordScope, StoredRecord, TransportOutcome,
};
use crate::query::{ChangeBus, QueryManager};
use crate::readiness::{DataAvailability, ReadinessCoordinator, ScopeToken};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reentrant gate: same-thread re-entry increments depth instead of
/// deadlocking. Cross-thread exclusion is unchanged.
struct ReentrantGate {
    state: Mutex<(Option<std::thread::ThreadId>, u32)>,
}

impl ReentrantGate {
    fn new() -> Self {
        ReentrantGate {
            state: Mutex::new((None, 0)),
        }
    }
    fn lock(&self) -> GateGuard<'_> {
        let me = std::thread::current().id();
        let mut g = lock(&self.state);
        match g.0 {
            Some(owner) if owner == me => {
                g.1 += 1;
            }
            Some(_) => {
                // Held by another thread: wait on a fresh lock cycle.
                // (Mutex has no condvar here; spin briefly then retry —
                // gate hold times are short and bounded.)
                drop(g);
                loop {
                    std::thread::yield_now();
                    let mut g2 = lock(&self.state);
                    if g2.0.is_none() {
                        *g2 = (Some(me), 1);
                        return GateGuard { gate: self };
                    }
                    if g2.0 == Some(me) {
                        g2.1 += 1;
                        return GateGuard { gate: self };
                    }
                }
            }
            None => {
                *g = (Some(me), 1);
            }
        }
        GateGuard { gate: self }
    }
}

struct GateGuard<'a> {
    gate: &'a ReentrantGate,
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        let mut g = lock(&self.gate.state);
        if let Some((_, depth)) = g.0.zip(Some(g.1)) {
            let _ = depth;
        }
        g.1 = g.1.saturating_sub(1);
        if g.1 == 0 {
            g.0 = None;
        }
    }
}

/// Spine-issued scope identity. `durable_generation` is the ONLY
/// generation used for guards, records, stamps, and publication.
/// It is also the readiness token's generation (rehydrated), so the
/// two counters can never diverge within the spine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeHandle {
    pub namespace: String,
    pub durable_generation: u64,
    pub readiness_token: ScopeToken,
}

impl ScopeHandle {
    pub fn record_scope(&self) -> RecordScope {
        RecordScope::namespace(self.namespace.clone(), self.durable_generation)
    }
}

/// One coherent remote bootstrap snapshot (§6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSnapshot {
    pub namespace: String,
    pub generation: u64,
    pub revision: i64,
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootstrapOutcome {
    Ready,
    Degraded,
    Blocked,
    DroppedStale,
    DroppedMismatch,
    Failed,
}

/// The sealed composition. `S` must implement `CompositionStore`
/// AND `DeliveryStore` over the same transaction domain.
pub struct Composition<S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    store: Arc<S>,
    queries: Arc<QueryManager<Q, K>>,
    bus: ChangeBus<K>,
    readiness: Mutex<ReadinessCoordinator>,
    gate: ReentrantGate,
    delivery_policy: DeliveryPolicy,
}

impl<S, Q, K> Composition<S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    /// Construct + rehydrate (§7): if a durable head exists, seed
    /// volatile readiness under its exact generation (`Starting`)
    /// **without advancing it**. No new generation is issued here.
    pub fn new(
        store: Arc<S>,
        queries: Arc<QueryManager<Q, K>>,
        bus: ChangeBus<K>,
        delivery_policy: DeliveryPolicy,
    ) -> Self {
        let mut readiness = ReadinessCoordinator::new();
        if let Ok(head) = store.scope_head() {
            if let (Some(ns), generation) = (&head.namespace, head.generation) {
                if generation > 0 {
                    let _ = readiness.rehydrate_scope(ns.clone(), generation);
                }
            }
        }
        Composition {
            store,
            queries,
            bus,
            readiness: Mutex::new(readiness),
            gate: ReentrantGate::new(),
            delivery_policy,
        }
    }

    pub fn readiness_snapshot(&self) -> crate::readiness::ReadinessSnapshot {
        lock(&self.readiness).snapshot().clone()
    }

    pub fn durable_head(&self) -> Result<ScopeHead, ()> {
        self.store.scope_head()
    }

    /// Rehydrated handle for the persisted head, if any (§7).
    /// Does not advance the generation.
    pub fn rehydrated_handle(&self) -> Option<ScopeHandle> {
        let head = self.store.scope_head().ok()?;
        let ns = head.namespace.clone()?;
        if head.generation == 0 {
            return None;
        }
        let token = lock(&self.readiness)
            .rehydrate_scope(ns.clone(), head.generation)?;
        Some(ScopeHandle {
            namespace: ns,
            durable_generation: head.generation,
            readiness_token: token,
        })
    }

    /// §4.2/§4.3 + §6.5: advance durable generation, begin volatile
    /// readiness **at that same generation** (rehydrate path — one
    /// counter, no drift), stamp-reset scoped snapshots, all inside
    /// the gate before new-scope exposure.
    pub fn begin_scope(&self, namespace: &str) -> Option<ScopeHandle> {
        if namespace.trim().is_empty() {
            return None;
        }
        let _gate = self.gate.lock();
        let generation = CompositionStore::transact(&*self.store, |tx| {
            tx.advance_scope(Some(namespace.to_string()))
        })
        .ok()?;
        let readiness_token =
            lock(&self.readiness).rehydrate_scope(namespace.to_string(), generation)?;
        self.queries.reset_all_scoped(generation);
        Some(ScopeHandle {
            namespace: namespace.to_string(),
            durable_generation: generation,
            readiness_token,
        })
    }

    /// §4 clear: generation advances, head unscoped, reset stamped
    /// with the new generation (old-scope publications then fail
    /// the stamp check even before the head check).
    pub fn clear_scope(&self) {
        let _gate = self.gate.lock();
        let generation = CompositionStore::transact(&*self.store, |tx| tx.advance_scope(None))
            .unwrap_or(0);
        lock(&self.readiness).clear_scope();
        self.queries.reset_all_scoped(generation);
    }

    fn head_is(&self, namespace: &str, generation: u64) -> bool {
        match self.store.scope_head() {
            Ok(h) => h.namespace.as_deref() == Some(namespace) && h.generation == generation,
            Err(()) => false,
        }
    }

    /// §6.5 gate for a handle (durable head equality).
    pub fn publication_allowed(&self, handle: &ScopeHandle) -> bool {
        let _gate = self.gate.lock();
        self.head_is(&handle.namespace, handle.durable_generation)
    }

    /// Publish iff still current (§6.5). The gate is dropped before
    /// bus dispatch so listeners re-entering spine methods cannot
    /// deadlock (A1); scope suppression for query *state* is atomic
    /// at swap time via stamps, not lock-held across dispatch.
    pub fn publish_scoped(&self, handle: &ScopeHandle, keys: Vec<K>) -> bool {
        let allowed = {
            let _gate = self.gate.lock();
            self.head_is(&handle.namespace, handle.durable_generation)
        };
        if !allowed {
            return false;
        }
        self.bus.publish(keys);
        true
    }

    /// §5 sealed command execution (see contract §5.1–§5.4).
    pub fn execute<C>(
        &self,
        command: &C,
        input: &C::Input,
        canonical_request: &str,
        handle: &ScopeHandle,
        now_ms: i64,
        publish_keys: Vec<K>,
        ordering_lane: Option<String>,
    ) -> CommandOutcome
    where
        C: Command<Tx = <S as CompositionStore>::Tx, Key = K>,
    {
        let id = command.id();
        // §5.4: empty fingerprint rejected (collides distinct requests).
        if canonical_request.trim().is_empty() {
            return CommandOutcome::Rejected(Rejection {
                command: id,
                kind: RejectionKind::Preconditions,
                code: "empty_request_fingerprint",
            });
        }
        // §5.1 structural validation (pre-transaction).
        if let Err(rejection) = command.validate(input) {
            return CommandOutcome::Rejected(rejection);
        }
        let operation_id = command.operation_id(input);
        if operation_id.trim().is_empty() {
            return CommandOutcome::Failed(CommandFailure::internal(id, "missing_operation_id"));
        }
        let scoped_id = format!(
            "ns:{}:gen:{}:{}",
            handle.namespace, handle.durable_generation, operation_id
        );
        let fingerprint = canonical_request.to_string();
        let scope_pair = (handle.namespace.clone(), handle.durable_generation);

        enum TxOutcome {
            Applied { enqueued: bool },
            Duplicate { enqueued: bool },
            Reuse,
            StaleScope,
        }

        let mut captured_rejection: Option<Rejection> = None;
        let tx_result = CompositionStore::transact(&*self.store, |tx| {
            if !tx.guard_scope(Some(&scope_pair))? {
                return Ok(TxOutcome::StaleScope);
            }
            if let Some(receipt) = tx.receipt(&scoped_id) {
                let same = receipt.command == id.0
                    && receipt.request_fingerprint == fingerprint;
                return Ok(if same {
                    TxOutcome::Duplicate {
                        enqueued: receipt.outcome_enqueued,
                    }
                } else {
                    TxOutcome::Reuse
                });
            }
            let mut mutation = Mutation::new(tx, &scoped_id, id, now_ms);
            match command.mutate(input, &mut mutation) {
                Ok(()) => {}
                Err(MutationError::Rejected(r)) => {
                    captured_rejection = Some(r);
                    return Err(());
                }
                Err(MutationError::Failed(_)) => return Err(()),
            }
            let delivery = mutation.take_delivery();
            let enqueued = delivery.is_some();
            if let Some(record) = delivery {
                let sequence = tx
                    .delivery_records()
                    .iter()
                    .map(|r| r.sequence)
                    .max()
                    .unwrap_or(0)
                    + 1;
                tx.insert_delivery(StoredRecord {
                    intent: DeliveryIntent {
                        operation_id: record.operation_id.clone(),
                        command: record.command.clone(),
                        payload: record.payload.clone(),
                        created_at_ms: record.created_at_ms,
                        scope: handle.record_scope(),
                        ordering_lane: ordering_lane.clone(),
                    },
                    sequence,
                    claim: None,
                    attempt_count: 0,
                    next_attempt_at_ms: i64::MIN,
                    completed: false,
                    terminal: None,
                    user_actionable_code: None,
                    last_outcome_code: None,
                })?;
            }
            tx.put_receipt(Receipt {
                operation_id: scoped_id.clone(),
                command: id.0.to_string(),
                request_fingerprint: fingerprint.clone(),
                outcome_enqueued: enqueued,
                created_at_ms: now_ms,
            })?;
            Ok(TxOutcome::Applied { enqueued })
        });

        match tx_result {
            Ok(TxOutcome::Applied { enqueued }) => {
                let _ = self.publish_scoped(handle, publish_keys);
                CommandOutcome::Committed {
                    command: id,
                    commit: crate::command::LocalCommit::Committed,
                    delivery: if enqueued {
                        crate::command::DeliveryState::Enqueued
                    } else {
                        crate::command::DeliveryState::NotNeeded
                    },
                }
            }
            Ok(TxOutcome::Duplicate { enqueued }) => CommandOutcome::Committed {
                command: id,
                commit: crate::command::LocalCommit::Committed,
                delivery: if enqueued {
                    crate::command::DeliveryState::Enqueued
                } else {
                    crate::command::DeliveryState::NotNeeded
                },
            },
            Ok(TxOutcome::Reuse) => CommandOutcome::Rejected(Rejection {
                command: id,
                kind: RejectionKind::Preconditions,
                code: "idempotency_key_reuse",
            }),
            Ok(TxOutcome::StaleScope) => {
                CommandOutcome::Rejected(Rejection::precondition(id, "stale_scope"))
            }
            Err(()) => {
                if let Some(r) = captured_rejection {
                    CommandOutcome::Rejected(r)
                } else {
                    CommandOutcome::Failed(CommandFailure::local_commit(id, "local_commit_failed"))
                }
            }
        }
    }

    /// §5.6.1 guarded claim. Ordering: spine guard transaction →
    /// Delivery claim transaction (its own in-tx `guard_scope` via
    /// the DeliveryTx override; §5.6.1). A switch committed between
    /// the two is caught by the in-claim guard; a switch after
    /// claim is caught by the initiation guard (§5.6.2).
    pub fn claim_next_guarded(
        &self,
        handle: &ScopeHandle,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, crate::delivery::DeliveryError> {
        {
            let _gate = self.gate.lock();
            let pair = (handle.namespace.clone(), handle.durable_generation);
            let ok = CompositionStore::transact(&*self.store, |tx| tx.guard_scope(Some(&pair)))
                .map_err(|_| crate::delivery::DeliveryError::Store)?;
            if !ok {
                return Err(crate::delivery::DeliveryError::ScopeStale);
            }
        }
        let authority = AllowCurrentHead { inner: self };
        let coord = DeliveryCoordinator::new(&*self.store, self.delivery_policy)
            .with_scope_authority(&authority);
        coord.claim_next(&handle.record_scope(), worker_id, now_ms, lease_expires_at_ms)
    }

    /// §5.6.2 attempt: initiation guard = linearization point, then
    /// the post-initiation entry (no scope recheck afterwards).
    pub fn attempt_guarded<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, crate::delivery::DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        match &claim.scope {
            RecordScope::Namespace { namespace, generation } => {
                let _gate = self.gate.lock();
                let pair = (namespace.clone(), *generation);
                let ok = CompositionStore::transact(&*self.store, |tx| {
                    tx.guard_scope(Some(&pair))
                })
                .map_err(|_| crate::delivery::DeliveryError::Store)?;
                if !ok {
                    return Ok(AttemptOutcome::ScopeStale);
                }
            }
            RecordScope::Background { .. } => {}
        }
        // Linearization point passed: attempt is in-flight by
        // definition. No scope recheck from here on (§5.6.2).
        let authority = AllowCurrentHead { inner: self };
        let coord = DeliveryCoordinator::new(&*self.store, self.delivery_policy)
            .with_scope_authority(&authority);
        coord.attempt_after_initiation(claim, now_ms, transport)
    }

    /// §6 bootstrap. Gate is NOT held across load/publish dispatch
    /// (A1); suppression is by scope stamp + durable-head checks.
    pub fn bootstrap(
        &self,
        handle: &ScopeHandle,
        sections: &[&str],
        mapper: &dyn Fn(&[(String, bool)]) -> DataAvailability,
        fetch_remote: impl FnOnce() -> Option<RemoteSnapshot>,
        publish: impl FnOnce(&RemoteSnapshot),
    ) -> BootstrapOutcome {
        // Step 2 (§6.4): scoped initial load + ONE snapshot read.
        self.queries
            .load_initial_scoped(handle.durable_generation, handle.durable_generation);
        let snap = self.store.snapshot_sections(sections);
        let outcomes: Vec<(String, bool)> = snap
            .iter()
            .map(|(name, rows)| (name.clone(), !rows.is_empty()))
            .collect();
        let baseline = mapper(&outcomes);
        if !lock(&self.readiness).baseline_loaded(&handle.readiness_token, baseline) {
            return BootstrapOutcome::DroppedStale;
        }
        lock(&self.readiness).reconcile_started(&handle.readiness_token);

        let Some(snapshot) = fetch_remote() else {
            lock(&self.readiness).reconcile_failed(&handle.readiness_token);
            return if baseline.has_available_data() {
                BootstrapOutcome::Degraded
            } else {
                BootstrapOutcome::Blocked
            };
        };
        if snapshot.namespace != handle.namespace {
            return BootstrapOutcome::DroppedMismatch;
        }
        if snapshot.generation != handle.durable_generation {
            lock(&self.readiness).reconcile_failed(&handle.readiness_token);
            return BootstrapOutcome::DroppedStale;
        }
        let pair = (handle.namespace.clone(), handle.durable_generation);
        let applied = CompositionStore::transact(&*self.store, |tx| {
            if !tx.guard_scope(Some(&pair))? {
                return Ok(false);
            }
            for (section, rows) in &snapshot.sections {
                tx.apply_section(section, rows)?;
            }
            Ok(true)
        });
        match applied {
            Ok(true) => {}
            Ok(false) => {
                lock(&self.readiness).reconcile_failed(&handle.readiness_token);
                return BootstrapOutcome::DroppedStale;
            }
            Err(()) => {
                lock(&self.readiness).reconcile_failed(&handle.readiness_token);
                return BootstrapOutcome::Failed;
            }
        }
        // Publish-once, gated by durable head (no gate held).
        if self.head_is(&handle.namespace, handle.durable_generation) {
            publish(&snapshot);
            // Scoped reload so queries observe applied state under
            // the current stamp (suppressed automatically if a
            // switch intervened).
            self.queries
                .load_initial_scoped(handle.durable_generation, handle.durable_generation);
        }
        // Step 8 (A2): re-derive from POST-APPLY snapshot reads.
        let post = self.store.snapshot_sections(sections);
        let post_outcomes: Vec<(String, bool)> = post
            .iter()
            .map(|(name, rows)| (name.clone(), !rows.is_empty()))
            .collect();
        let auth = mapper(&post_outcomes);
        if lock(&self.readiness).reconcile_succeeded(&handle.readiness_token, auth) {
            BootstrapOutcome::Ready
        } else {
            BootstrapOutcome::DroppedStale
        }
    }
}

/// ScopeAuthority adapter: currency = durable head equality.
struct AllowCurrentHead<'a, S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    inner: &'a Composition<S, Q, K>,
}

impl<S, Q, K> crate::command::ScopeAuthority for AllowCurrentHead<'_, S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    fn is_active_generation(&self, namespace: &str, generation: u64) -> bool {
        self.inner.head_is(namespace, generation)
    }
}
