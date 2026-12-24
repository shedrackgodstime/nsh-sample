//! The composition spine (docs/composition-contract.md rev. 3.1).
//!
//! Sealed joining of the four frozen boundaries. This module owns:
//! durable scope head (§4), sealed command path (§5), guarded
//! delivery claiming + initiation (§5.6), canonical record (§5.7),
//! bootstrap sequence (§6), scope-stamped publication (§6.5),
//! restart rehydration (§7).
//!
//! Design note — volatile vs durable generation (§4.2): the durable
//! head is the authority. `ReadinessCoordinator` keeps its own
//! volatile generation counter for lifecycle events; the spine
//! never lets the two drift by construction:
//!
//! - `begin_scope` advances the durable head first, then begins the
//!   volatile readiness scope. The returned readiness token's
//!   generation is volatile-only and is used *solely* as the stamp
//!   for that readiness lifecycle.
//! - Every durability-facing decision (scope guard, delivery record
//!   scope, publication gate) uses the **durable generation read
//!   from the store**, captured by the spine at begin_scope time
//!   and carried on the spine's own scope handle ([`ScopeHandle`]).
//!
//! Hosts must not mix the two counters. This is stated, not hidden:
//! mixing them is the §4.1 defect this module exists to close.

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

/// Spine-issued scope identity: durable generation (authority) +
/// the readiness token for lifecycle events. All guards, records,
/// and publication stamps use the durable generation.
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
/// AND `DeliveryStore` over the same transaction domain (one
/// connection / one atomic domain — see tests for the reference
/// SQLite adapter). `Q`/`K` are the query source/key types.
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
    /// Serializes switch/publication/claim-gating (§6.5 rule 3,
    /// second mechanism; primary ordering is the §5.3 store guard).
    gate: Mutex<()>,
    delivery_policy: DeliveryPolicy,
}

impl<S, Q, K> Composition<S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    pub fn new(
        store: Arc<S>,
        queries: Arc<QueryManager<Q, K>>,
        bus: ChangeBus<K>,
        delivery_policy: DeliveryPolicy,
    ) -> Self {
        // §7 rehydration step 1: durable head is read, never invented.
        let _ = store.scope_head();
        Composition {
            store,
            queries,
            bus,
            readiness: Mutex::new(ReadinessCoordinator::new()),
            gate: Mutex::new(()),
            delivery_policy,
        }
    }

    pub fn readiness_snapshot(&self) -> crate::readiness::ReadinessSnapshot {
        lock(&self.readiness).snapshot().clone()
    }

    pub fn durable_head(&self) -> Result<ScopeHead, ()> {
        self.store.scope_head()
    }

    /// §4.2/§4.3 + §6.5: advance durable generation, begin volatile
    /// readiness, reset scoped snapshots to `Unresolved` — inside
    /// the gate, before any new-scope state is observable.
    pub fn begin_scope(
        &self,
        namespace: &str,
        reset_scoped: &dyn Fn(),
    ) -> Option<ScopeHandle> {
        if namespace.trim().is_empty() {
            return None;
        }
        let _gate = lock(&self.gate);
        let generation = CompositionStore::transact(&*self.store, |tx| {
            tx.advance_scope(Some(namespace.to_string()))
        })
            .ok()?;
        let readiness_token = lock(&self.readiness).begin_scope(namespace.to_string())?;
        reset_scoped();
        Some(ScopeHandle {
            namespace: namespace.to_string(),
            durable_generation: generation,
            readiness_token,
        })
    }

    /// §4 clear: generation advances, head unscoped, reset.
    pub fn clear_scope(&self, reset_scoped: &dyn Fn()) {
        let _gate = lock(&self.gate);
        let _ = CompositionStore::transact(&*self.store, |tx| tx.advance_scope(None));
        lock(&self.readiness).clear_scope();
        reset_scoped();
    }

    fn head_is(&self, namespace: &str, generation: u64) -> bool {
        match self.store.scope_head() {
            Ok(h) => h.namespace.as_deref() == Some(namespace) && h.generation == generation,
            Err(()) => false,
        }
    }

    /// §6.5 publication gate for a handle begun under a scope.
    pub fn publication_allowed(&self, handle: &ScopeHandle) -> bool {
        let _gate = lock(&self.gate);
        self.head_is(&handle.namespace, handle.durable_generation)
    }

    /// Publish iff still current (§6.5). Returns whether it published.
    pub fn publish_scoped(&self, handle: &ScopeHandle, keys: Vec<K>) -> bool {
        let _gate = lock(&self.gate);
        if !self.head_is(&handle.namespace, handle.durable_generation) {
            return false;
        }
        self.bus.publish(keys);
        true
    }

    /// §5 sealed command execution. See contract §5.1–§5.4.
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
            // §5.3 atomic scope guard.
            if !tx.guard_scope(Some(&scope_pair))? {
                return Ok(TxOutcome::StaleScope);
            }
            // §5.4 receipt lookup — never the delivery record.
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
            // §5.1 transactional validation + mutation.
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
            // §5.4 receipt always, self-contained.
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

    /// §5.6.1 guarded claim: durable-head guard transaction first,
    /// then Delivery's fenced claim lifecycle. A switch committed
    /// between guard and claim transaction is caught by the
    /// initiation guard (§5.6.2) before any physical send.
    pub fn claim_next_guarded(
        &self,
        handle: &ScopeHandle,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, crate::delivery::DeliveryError> {
        {
            let _gate = lock(&self.gate);
            let pair = (handle.namespace.clone(), handle.durable_generation);
            let ok = CompositionStore::transact(&*self.store, |tx| {
                tx.guard_scope(Some(&pair))
            })
                .map_err(|_| crate::delivery::DeliveryError::Store)?;
            if !ok {
                return Err(crate::delivery::DeliveryError::ScopeStale);
            }
        }
        let authority = AllowCurrentHead { inner: self };
        let coord =
            DeliveryCoordinator::new(&*self.store, self.delivery_policy)
                .with_scope_authority(&authority);
        coord.claim_next(&handle.record_scope(), worker_id, now_ms, lease_expires_at_ms)
    }

    /// Attempt a claimed record through transport, gated by the
    /// initiation guard (§5.6.2 linearization point). Returns
    /// `ScopeStale` outcome semantics via `AttemptOutcome::ScopeStale`
    /// when the guard fails before initiation; once the guard
    /// commits, the attempt is in-flight by definition.
    pub fn attempt_guarded<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, crate::delivery::DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        // Initiation guard (linearization point).
        match &claim.scope {
            RecordScope::Namespace { namespace, generation } => {
                let _gate = lock(&self.gate);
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
        let authority = AllowCurrentHead { inner: self };
        let coord =
            DeliveryCoordinator::new(&*self.store, self.delivery_policy)
                .with_scope_authority(&authority);
        coord.attempt(claim, now_ms, transport)
    }

    /// §6 bootstrap sequence for `handle`.
    ///
    /// `fetch_remote`: host fetch; `None` = offline/failed.
    /// `mapper`: host availability mapping (host policy, §6.3).
    /// `publish`: host key publication, invoked once after commit
    ///   iff still current scope (§6.5 gate inside).
    pub fn bootstrap(
        &self,
        handle: &ScopeHandle,
        sections: &[&str],
        mapper: &dyn Fn(&[(String, bool)]) -> DataAvailability,
        fetch_remote: impl FnOnce() -> Option<RemoteSnapshot>,
        publish: impl FnOnce(&RemoteSnapshot),
    ) -> BootstrapOutcome {
        let _gate = lock(&self.gate);
        // Step 2 (§6.4): one consistent local read pass.
        self.queries.load_initial();
        let outcomes: Vec<(String, bool)> = sections
            .iter()
            .map(|name| {
                let has = !self.store.snapshot_section(name).is_empty();
                ((*name).to_string(), has)
            })
            .collect();
        let baseline = mapper(&outcomes);
        if !lock(&self.readiness).baseline_loaded(&handle.readiness_token, baseline) {
            return BootstrapOutcome::DroppedStale;
        }
        lock(&self.readiness).reconcile_started(&handle.readiness_token);

        // Step 5: fetch (host-owned transport).
        let Some(snapshot) = fetch_remote() else {
            lock(&self.readiness).reconcile_failed(&handle.readiness_token);
            return if baseline.has_available_data() {
                BootstrapOutcome::Degraded
            } else {
                BootstrapOutcome::Blocked
            };
        };
        // Step 6 pre-checks.
        if snapshot.namespace != handle.namespace {
            return BootstrapOutcome::DroppedMismatch;
        }
        if snapshot.generation != handle.durable_generation {
            lock(&self.readiness).reconcile_failed(&handle.readiness_token);
            return BootstrapOutcome::DroppedStale;
        }
        // Atomic apply under the guard.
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
        // Step 7: publish once, gated (§6.5). Host maps snapshot
        // sections to typed keys; the gate decides visibility.
        if self.head_is(&handle.namespace, handle.durable_generation) {
            publish(&snapshot);
        }
        // Step 8: authoritative availability.
        let auth = mapper(&outcomes);
        if lock(&self.readiness).reconcile_succeeded(&handle.readiness_token, auth) {
            BootstrapOutcome::Ready
        } else {
            BootstrapOutcome::DroppedStale
        }
    }
}

/// ScopeAuthority adapter: currency = durable head equality.
/// Used for Delivery's internal checks; the spine's own guards are
/// the authoritative ordering (§5.6) — this adapter exists so the
/// frozen Delivery coordinator's point-in-time checks agree with
/// the durable head rather than the volatile readiness counter.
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
