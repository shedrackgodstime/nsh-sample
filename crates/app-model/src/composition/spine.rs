//! The composition spine (docs/composition-contract.md rev. 3.1,
//! audit-repaired round 3). Sealed joining of the four frozen
//! boundaries. Transitions swap all queries before any listener
//! dispatch and release the gate before dispatching (the
//! transitioning flag still rejects nested/concurrent transitions);
//! a durable owner epoch fences superseded instances. See
//! docs/module5-repair2-audit.md + module5-repair3-dispositions.md.

use std::sync::{Arc, Condvar, Mutex};

use super::store::{ComposedTx, CompositionStore, GuardOutcome, Receipt, ScopeHead};
use crate::command::{
    Command, CommandFailure, CommandOutcome, Mutation, MutationError, Rejection, RejectionKind,
};
use crate::delivery::{
    AttemptOutcome, Claim, DeliveryCoordinator, DeliveryIntent, DeliveryPolicy, DeliveryStore,
    RecordScope, StoredRecord, TransportOutcome,
};
use crate::diagnostics::{
    CompositionEvidence, CompositionPhase, Consistency, DiagnosticsHandle, EntityRef,
    EvidenceDetail, EvidenceKind, EvidenceRecord, InspectionError, InspectionResult, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, ScopeEntity,
};
use crate::query::{ChangeBus, QueryManager};
use crate::readiness::{DataAvailability, ReadinessCoordinator, ScopeToken};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Blocking reentrant gate (audit B-1): same-thread re-entry bumps
/// depth; other threads block on a Condvar (no spin). Panic-safe:
/// the guard's Drop always runs, restoring waiters.
struct Gate {
    state: Mutex<(Option<std::thread::ThreadId>, u32)>,
    released: Condvar,
}

impl Gate {
    fn new() -> Self {
        Gate {
            state: Mutex::new((None, 0)),
            released: Condvar::new(),
        }
    }
    fn lock(&self) -> GateGuard<'_> {
        let me = std::thread::current().id();
        let mut g = lock(&self.state);
        loop {
            match g.0 {
                Some(owner) if owner == me => {
                    g.1 += 1;
                    return GateGuard { gate: self };
                }
                Some(_) => {
                    g = self.released.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                None => {
                    *g = (Some(me), 1);
                    return GateGuard { gate: self };
                }
            }
        }
    }
    /// Try-lock for transition entry: `None` if another thread (or a
    /// nested call on this thread — depth > 0) holds it. Used to
    /// reject nested transitions instead of corrupting them (B-1).
    fn try_transition(&self) -> Option<GateGuard<'_>> {
        let me = std::thread::current().id();
        let mut g = lock(&self.state);
        match g.0 {
            None => {
                *g = (Some(me), 1);
                Some(GateGuard { gate: self })
            }
            _ => None,
        }
    }
}

struct GateGuard<'a> {
    gate: &'a Gate,
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        let mut g = lock(&self.gate.state);
        g.1 = g.1.saturating_sub(1);
        if g.1 == 0 {
            g.0 = None;
            self.gate.released.notify_all();
        }
    }
}

/// Transition ownership (repair R2-B1): the `transitioning` flag is
/// held for the whole transition — durable advance, readiness
/// re-seed, swap-all, mirror-all, AND listener dispatch — while the
/// reentrant gate is released before dispatch. Nested/concurrent
/// `begin_scope`/`clear_scope` therefore reject with
/// `TransitionInProgress` even from listeners during dispatch,
/// whereas gated reads on other threads proceed (the durable head
/// and query stamps already describe the completed transition, so
/// they evaluate correctly and cannot deadlock the transition).
/// Exception (host obligation, contract §6.5/M2): a listener must
/// not synchronously republish/reload its *own* query — Query
/// dispatch holds that query's delivery lock across callbacks.
struct TransitionGuard<'a, S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    comp: &'a Composition<S, Q, K>,
    gate: Option<GateGuard<'a>>,
}

impl<S, Q, K> TransitionGuard<'_, S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    fn release_gate(&mut self) {
        self.gate.take();
    }
}

impl<S, Q, K> Drop for TransitionGuard<'_, S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    fn drop(&mut self) {
        *lock(&self.comp.transitioning) = false;
    }
}

/// Spine-issued scope identity. **Opaque** (audit M-3): fields are
/// private; only the spine constructs handles. `durable_generation`
/// is the sole generation used for guards, records, stamps, and
/// publication, and equals the readiness token's generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeHandle {
    namespace: String,
    durable_generation: u64,
    /// Durable owner epoch of the issuing instance (repair R2-B2);
    /// always ≥ 1 for spine-issued handles (M3: no unfenced mode).
    owner_epoch: u64,
    readiness_token: ScopeToken,
}

impl ScopeHandle {
    pub fn namespace(&self) -> &str {
        &self.namespace
    }
    pub fn durable_generation(&self) -> u64 {
        self.durable_generation
    }
    pub fn owner_epoch(&self) -> u64 {
        self.owner_epoch
    }
    pub fn record_scope(&self) -> RecordScope {
        RecordScope::namespace(self.namespace.clone(), self.durable_generation)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionError {
    /// A scope transition is already in progress (nested call from a
    /// listener during dispatch, or a concurrent transition). The
    /// durable generation was NOT advanced.
    TransitionInProgress,
    /// Empty namespace.
    EmptyNamespace,
    /// Store failure during the transition transaction.
    Store,
}

impl TransitionError {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(self) -> &'static str {
        match self {
            TransitionError::TransitionInProgress => "transition_in_progress",
            TransitionError::EmptyNamespace => "empty_namespace",
            TransitionError::Store => "store",
        }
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

impl BootstrapOutcome {
    pub fn code(self) -> &'static str {
        match self {
            BootstrapOutcome::Ready => "ready",
            BootstrapOutcome::Degraded => "degraded",
            BootstrapOutcome::Blocked => "blocked",
            BootstrapOutcome::DroppedStale => "dropped_stale",
            BootstrapOutcome::DroppedMismatch => "dropped_mismatch",
            BootstrapOutcome::Failed => "failed",
        }
    }
}

/// Opaque token proving `begin_bootstrap` ran. Prevents skipping the
/// local-baseline/reconcile-start step. Not constructable outside.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BootstrapArm {
    pub(crate) handle: ScopeHandle,
    pub(crate) sections: Vec<String>,
    pub(crate) baseline_has_data: bool,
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
    gate: Gate,
    delivery_policy: DeliveryPolicy,
    /// Durable owner epoch claimed at construction (R2-B2), always
    /// ≥ 1: construction fails loudly if the claim cannot commit.
    owner_epoch: u64,
    /// Generation this instance's query manager was last stamped
    /// with by a transition/adoption reset (`0` = never).
    stamped_generation: Mutex<u64>,
    /// True for the whole duration of a transition incl. dispatch.
    transitioning: Mutex<bool>,
    diagnostics: Mutex<Option<DiagnosticsHandle>>,
}

impl<S, Q, K> Composition<S, Q, K>
where
    S: CompositionStore + DeliveryStore + Send + Sync,
    Q: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    /// Construct + rehydrate (§7): claims the next durable owner
    /// epoch (fencing any earlier live instance over this store —
    /// repair R2-B2), then seeds volatile readiness from the durable
    /// head **without advancing the generation**. Repeated
    /// construction is the restart flow: the new instance adopts the
    /// persisted generation (records stay claimable) and the old
    /// instance's handles become stale by epoch.
    pub fn new(
        store: Arc<S>,
        queries: Arc<QueryManager<Q, K>>,
        bus: ChangeBus<K>,
        delivery_policy: DeliveryPolicy,
    ) -> Self {
        // Epoch claim is required and loud (final precision repair,
        // M3): construction never silently degrades to unfenced
        // epoch 0. A store that cannot transact here cannot host a
        // spine — fail at construction, not at first command.
        let owner_epoch = CompositionStore::transact(&*store, |tx| tx.claim_owner_epoch()).expect(
            "composition owner-epoch claim failed: store must durably implement claim_owner_epoch",
        );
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
            gate: Gate::new(),
            delivery_policy,
            owner_epoch,
            stamped_generation: Mutex::new(0),
            transitioning: Mutex::new(false),
            diagnostics: Mutex::new(None),
        }
    }

    /// Attach the shared Module 9 diagnostic handle and propagate
    /// it to the query manager (one session for every producer;
    /// per-call delivery coordinators receive it from here too).
    /// Construction itself emits nothing: the handle can only be
    /// attached after construction.
    pub fn set_diagnostics(&self, handle: DiagnosticsHandle) {
        *lock(&self.diagnostics) = Some(handle.clone());
        self.queries.set_diagnostics(handle);
    }

    fn diagnostic_handle(&self) -> Option<DiagnosticsHandle> {
        lock(&self.diagnostics).clone()
    }

    fn diagnostic_enabled(&self) -> bool {
        self.diagnostic_handle()
            .is_some_and(|handle| handle.enabled_for(Level::Light))
    }

    fn emit_composition(
        &self,
        kind: EvidenceKind,
        reason_code: &'static str,
        outcome: Option<DiagnosticOutcome>,
        evidence: CompositionEvidence,
        entity: EntityRef,
    ) {
        if let Some(handle) = self.diagnostic_handle() {
            if !handle.enabled_for(Level::Light) {
                return;
            }
            let mut record = EvidenceRecord::new(
                DiagnosticModule::Composition,
                kind,
                reason_code,
                EvidenceDetail::Composition(evidence),
            )
            .with_entity(entity);
            if let Some(outcome) = outcome {
                record = record.with_outcome(outcome);
            }
            handle.record(record);
        }
    }

    fn handle_entity(handle: &ScopeHandle) -> EntityRef {
        EntityRef {
            scope: Some(ScopeEntity {
                namespace: handle.namespace.clone(),
                generation: handle.durable_generation,
            }),
            ..Default::default()
        }
    }

    /// The owner epoch this instance claimed at construction (≥ 1).
    pub fn owner_epoch(&self) -> u64 {
        self.owner_epoch
    }

    fn epoch_current(&self, head_epoch: u64) -> bool {
        self.owner_epoch == 0 || head_epoch == self.owner_epoch
    }

    /// Begin a transition if none is in progress (incl. its
    /// listener-dispatch phase). `None` → caller rejects typed.
    fn try_begin_transition(&self) -> Option<TransitionGuard<'_, S, Q, K>> {
        if *lock(&self.transitioning) {
            return None;
        }
        let gate = self.gate.try_transition()?;
        if *lock(&self.transitioning) {
            return None;
        }
        *lock(&self.transitioning) = true;
        Some(TransitionGuard {
            comp: self,
            gate: Some(gate),
        })
    }

    /// §6.5 atomic invalidation (repair R2-B1): swap every query and
    /// mirror every watch value while the gate is held; record the
    /// stamp; release the gate; only then dispatch listeners. Any
    /// *dispatch* listener therefore observes the fully switched
    /// set, nested transitions reject via the transitioning flag,
    /// and no listener runs under the gate. Scope limit (M1):
    /// independent `snapshot()`/watch pollers not reached through
    /// dispatch may observe per-query intermediate states during
    /// swap/mirror; listeners must not synchronously republish
    /// their own query (M2, delivery lock held across callbacks).
    fn apply_scoped_reset(&self, transition: &mut TransitionGuard<'_, S, Q, K>, generation: u64) {
        let batch = self.queries.begin_scoped_reset(generation);
        batch.mirror_all();
        *lock(&self.stamped_generation) = generation;
        transition.release_gate();
        batch.dispatch_all();
    }

    pub fn readiness_snapshot(&self) -> crate::readiness::ReadinessSnapshot {
        lock(&self.readiness).snapshot().clone()
    }

    /// Labelled readiness inspection (Module 9 §7): watermark is
    /// captured from the shared handle **before** the readiness
    /// locked read, so `at_seq` bounds what the value may
    /// reflect. Unwired compositions report `None`, never an
    /// invented sequence.
    pub fn inspect_readiness(&self) -> InspectionResult<crate::readiness::ReadinessSnapshot> {
        let watermark = self.diagnostic_handle().map(|h| h.watermark());
        let value = lock(&self.readiness).snapshot().clone();
        InspectionResult::new(value, Consistency::PerModuleAtomic, watermark)
    }

    /// Labelled durable-head inspection: the port’s
    /// `scope_head` is a direct single-row read outside a
    /// transaction, so the honest class is `PerModuleAtomic`
    /// (one coherent head row as read by the adapter), never
    /// `WithinTx`. Store failure is a typed `InspectionError`,
    /// never an empty/default head.
    pub fn inspect_head(&self) -> Result<InspectionResult<ScopeHead>, InspectionError> {
        let watermark = self.diagnostic_handle().map(|h| h.watermark());
        match self.store.scope_head() {
            Ok(head) => Ok(InspectionResult::new(
                head,
                Consistency::PerModuleAtomic,
                watermark,
            )),
            Err(()) => Err(InspectionError::new(DiagnosticModule::Composition, "store")),
        }
    }

    pub fn durable_head(&self) -> Result<ScopeHead, ()> {
        self.store.scope_head()
    }

    /// Idempotent adoption of the persisted head (B-2, R2-B2):
    /// returns a handle at the persisted generation, re-seeding
    /// volatile readiness **only if** not already seeded at that
    /// exact token, and stamping this instance's query manager with
    /// the adopted generation whenever it is not already stamped
    /// (a fresh manager after restart would otherwise suppress
    /// every scoped load forever). Never advances the generation,
    /// never erases lifecycle progress for the same token.
    ///
    /// Returns `None` when the head is empty/cleared, when another
    /// instance owns the durable epoch (this instance is fenced),
    /// or while a transition is in progress on this instance (the
    /// already-adopted fast path below still answers during
    /// dispatch, since swaps complete before dispatch begins).
    pub fn rehydrated_handle(&self) -> Option<ScopeHandle> {
        let head = self.store.scope_head().ok()?;
        let ns = head.namespace.clone()?;
        if head.generation == 0 || !self.epoch_current(head.owner_epoch) {
            return None;
        }
        let generation = head.generation;
        // Already adopted + stamped: idempotent, no dispatch round.
        {
            let seeded = {
                let r = lock(&self.readiness);
                r.current_scope()
                    .is_some_and(|t| t.namespace() == ns && t.generation() == generation)
            };
            if seeded && *lock(&self.stamped_generation) == generation {
                let token = lock(&self.readiness).current_scope()?.clone();
                return Some(ScopeHandle {
                    namespace: ns,
                    durable_generation: generation,
                    owner_epoch: self.owner_epoch,
                    readiness_token: token,
                });
            }
        }
        let mut transition = self.try_begin_transition()?;
        // Re-read under the transition: a racing switch on another
        // instance fences us (epoch) or moves the generation.
        let head2 = self.store.scope_head().ok()?;
        if head2.namespace.as_deref() != Some(ns.as_str())
            || head2.generation != generation
            || !self.epoch_current(head2.owner_epoch)
        {
            return None;
        }
        let token = {
            let mut r = lock(&self.readiness);
            match r.current_scope() {
                Some(existing)
                    if existing.namespace() == ns && existing.generation() == generation =>
                {
                    existing.clone()
                }
                _ => r.rehydrate_scope(ns.clone(), generation)?,
            }
        };
        self.apply_scoped_reset(&mut transition, generation);
        if self.diagnostic_enabled() {
            let mut evidence = CompositionEvidence::new(CompositionPhase::ScopeAdopted);
            evidence.generation = Some(generation);
            self.emit_composition(
                EvidenceKind::Transition,
                "scope_adopted",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                EntityRef {
                    scope: Some(ScopeEntity {
                        namespace: ns.clone(),
                        generation,
                    }),
                    ..Default::default()
                },
            );
        }
        Some(ScopeHandle {
            namespace: ns,
            durable_generation: generation,
            owner_epoch: self.owner_epoch,
            readiness_token: token,
        })
    }

    /// §4.2/§4.3 + §6.5 transition. Nested/concurrent transitions
    /// are rejected with `TransitionInProgress` (B-1) — the durable
    /// generation is never advanced by a rejected call, and no
    /// returned handle is silently stolen.
    ///
    /// Same-namespace begin after restart (B-2): if the durable
    /// head already is `{namespace, gen}` under this instance's
    /// owner epoch and readiness is seeded for it, this is an
    /// **adoption**, not a switch: returns the existing generation's
    /// handle without advancing (and without a redundant reset
    /// round if this manager is already stamped). Any other case —
    /// different namespace, cleared head, this instance fenced by
    /// a newer epoch, or unseeded readiness — is a genuine switch:
    /// advances exactly once and claims the epoch for this
    /// instance in the same transaction. Delivery records of an
    /// adopted scope therefore stay claimable.
    pub fn begin_scope(&self, namespace: &str) -> Result<ScopeHandle, TransitionError> {
        let enabled = self.diagnostic_enabled();
        if namespace.trim().is_empty() {
            if enabled {
                self.emit_composition(
                    EvidenceKind::GateRejected,
                    TransitionError::EmptyNamespace.code(),
                    Some(DiagnosticOutcome::Rejected),
                    CompositionEvidence::new(CompositionPhase::ScopeBegun),
                    EntityRef::default(),
                );
            }
            return Err(TransitionError::EmptyNamespace);
        }
        let mut transition = match self.try_begin_transition() {
            Some(transition) => transition,
            None => {
                if enabled {
                    self.emit_composition(
                        EvidenceKind::GateRejected,
                        TransitionError::TransitionInProgress.code(),
                        Some(DiagnosticOutcome::Rejected),
                        CompositionEvidence::new(CompositionPhase::ScopeBegun),
                        EntityRef::default(),
                    );
                }
                return Err(TransitionError::TransitionInProgress);
            }
        };
        // Adoption fast path: head already this namespace, this
        // instance owns the epoch, readiness seeded (restart flow).
        if let Ok(head) = self.store.scope_head() {
            if head.namespace.as_deref() == Some(namespace)
                && head.generation > 0
                && self.epoch_current(head.owner_epoch)
            {
                let seeded = {
                    let r = lock(&self.readiness);
                    r.current_scope()
                        .map(|t| t.namespace() == namespace && t.generation() == head.generation)
                        .unwrap_or(false)
                };
                if seeded {
                    let mut adopted_applied = false;
                    if *lock(&self.stamped_generation) != head.generation {
                        self.apply_scoped_reset(&mut transition, head.generation);
                        adopted_applied = true;
                    }
                    if adopted_applied && enabled {
                        let mut evidence = CompositionEvidence::new(CompositionPhase::ScopeAdopted);
                        evidence.generation = Some(head.generation);
                        self.emit_composition(
                            EvidenceKind::Transition,
                            "scope_adopted",
                            Some(DiagnosticOutcome::Succeeded),
                            evidence,
                            EntityRef {
                                scope: Some(ScopeEntity {
                                    namespace: namespace.to_string(),
                                    generation: head.generation,
                                }),
                                ..Default::default()
                            },
                        );
                    }
                    let token = lock(&self.readiness)
                        .current_scope()
                        .expect("seeded above")
                        .clone();
                    return Ok(ScopeHandle {
                        namespace: namespace.to_string(),
                        durable_generation: head.generation,
                        owner_epoch: self.owner_epoch,
                        readiness_token: token,
                    });
                }
            }
        }
        let generation = match CompositionStore::transact(&*self.store, |tx| {
            tx.advance_scope(Some(namespace.to_string()), self.owner_epoch)
        }) {
            Ok(generation) => generation,
            Err(()) => {
                if enabled {
                    self.emit_composition(
                        EvidenceKind::Outcome,
                        TransitionError::Store.code(),
                        Some(DiagnosticOutcome::Failed),
                        CompositionEvidence::new(CompositionPhase::ScopeBegun),
                        EntityRef::default(),
                    );
                }
                return Err(TransitionError::Store);
            }
        };
        let readiness_token =
            match lock(&self.readiness).rehydrate_scope(namespace.to_string(), generation) {
                Some(token) => token,
                None => {
                    if enabled {
                        self.emit_composition(
                            EvidenceKind::Outcome,
                            TransitionError::Store.code(),
                            Some(DiagnosticOutcome::Failed),
                            CompositionEvidence::new(CompositionPhase::ScopeBegun),
                            EntityRef::default(),
                        );
                    }
                    return Err(TransitionError::Store);
                }
            };
        self.apply_scoped_reset(&mut transition, generation);
        if enabled {
            let mut evidence = CompositionEvidence::new(CompositionPhase::ScopeBegun);
            evidence.generation = Some(generation);
            self.emit_composition(
                EvidenceKind::Transition,
                "scope_begun",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                EntityRef {
                    scope: Some(ScopeEntity {
                        namespace: namespace.to_string(),
                        generation,
                    }),
                    ..Default::default()
                },
            );
        }
        Ok(ScopeHandle {
            namespace: namespace.to_string(),
            durable_generation: generation,
            owner_epoch: self.owner_epoch,
            readiness_token,
        })
    }

    /// §4 clear. Same nested-rejection rule as `begin_scope`;
    /// claims the owner epoch for this instance in the advance
    /// transaction.
    pub fn clear_scope(&self) -> Result<(), TransitionError> {
        let enabled = self.diagnostic_enabled();
        let mut transition = match self.try_begin_transition() {
            Some(transition) => transition,
            None => {
                if enabled {
                    self.emit_composition(
                        EvidenceKind::GateRejected,
                        TransitionError::TransitionInProgress.code(),
                        Some(DiagnosticOutcome::Rejected),
                        CompositionEvidence::new(CompositionPhase::ScopeCleared),
                        EntityRef::default(),
                    );
                }
                return Err(TransitionError::TransitionInProgress);
            }
        };
        let generation = match CompositionStore::transact(&*self.store, |tx| {
            tx.advance_scope(None, self.owner_epoch)
        }) {
            Ok(generation) => generation,
            Err(()) => {
                if enabled {
                    self.emit_composition(
                        EvidenceKind::Outcome,
                        TransitionError::Store.code(),
                        Some(DiagnosticOutcome::Failed),
                        CompositionEvidence::new(CompositionPhase::ScopeCleared),
                        EntityRef::default(),
                    );
                }
                return Err(TransitionError::Store);
            }
        };
        lock(&self.readiness).clear_scope();
        self.apply_scoped_reset(&mut transition, generation);
        if enabled {
            let mut evidence = CompositionEvidence::new(CompositionPhase::ScopeCleared);
            evidence.generation = Some(generation);
            self.emit_composition(
                EvidenceKind::Transition,
                "scope_cleared",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                EntityRef::default(),
            );
        }
        Ok(())
    }

    fn head_is(&self, namespace: &str, generation: u64) -> bool {
        match self.store.scope_head() {
            Ok(h) => h.namespace.as_deref() == Some(namespace) && h.generation == generation,
            Err(()) => false,
        }
    }

    /// Handle currency: namespace+generation equal to the durable
    /// head AND (unfenced or epoch equal) — a fenced instance's
    /// handle is stale even at the current generation (R2-B2).
    fn head_is_handle(&self, handle: &ScopeHandle) -> bool {
        match self.store.scope_head() {
            Ok(h) => {
                h.namespace.as_deref() == Some(handle.namespace.as_str())
                    && h.generation == handle.durable_generation
                    && (handle.owner_epoch == 0 || h.owner_epoch == handle.owner_epoch)
            }
            Err(()) => false,
        }
    }

    /// §6.5 gate for a handle (durable head + epoch equality).
    pub fn publication_allowed(&self, handle: &ScopeHandle) -> bool {
        let _gate = self.gate.lock();
        self.head_is_handle(handle)
    }

    /// Publish iff still current (§6.5). Gate dropped before bus
    /// dispatch (A1); state suppression is atomic via stamps.
    pub fn publish_scoped(&self, handle: &ScopeHandle, keys: Vec<K>) -> bool {
        let allowed = {
            let _gate = self.gate.lock();
            self.head_is_handle(handle)
        };
        if !allowed {
            if self.diagnostic_enabled() {
                let mut evidence = CompositionEvidence::new(CompositionPhase::Published);
                evidence.generation = Some(handle.durable_generation);
                self.emit_composition(
                    EvidenceKind::GateRejected,
                    "suppressed_stale_scope",
                    Some(DiagnosticOutcome::Rejected),
                    evidence,
                    Self::handle_entity(handle),
                );
            }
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
        let enabled = self.diagnostic_enabled();
        if canonical_request.trim().is_empty() {
            if enabled {
                self.emit_composition(
                    EvidenceKind::GateRejected,
                    "empty_request_fingerprint",
                    Some(DiagnosticOutcome::Rejected),
                    CompositionEvidence::new(CompositionPhase::Executed),
                    Self::handle_entity(handle),
                );
            }
            return CommandOutcome::Rejected(Rejection {
                command: id,
                kind: RejectionKind::Preconditions,
                code: "empty_request_fingerprint",
            });
        }
        if let Err(rejection) = command.validate(input) {
            if enabled {
                self.emit_composition(
                    EvidenceKind::GateRejected,
                    rejection.code,
                    Some(DiagnosticOutcome::Rejected),
                    CompositionEvidence::new(CompositionPhase::Executed),
                    Self::handle_entity(handle),
                );
            }
            return CommandOutcome::Rejected(rejection);
        }
        let operation_id = command.operation_id(input);
        if operation_id.trim().is_empty() {
            if enabled {
                self.emit_composition(
                    EvidenceKind::Outcome,
                    "missing_operation_id",
                    Some(DiagnosticOutcome::Failed),
                    CompositionEvidence::new(CompositionPhase::Executed),
                    Self::handle_entity(handle),
                );
            }
            return CommandOutcome::Failed(CommandFailure::internal(id, "missing_operation_id"));
        }
        let scoped_id = format!(
            "ns:{}:gen:{}:{}",
            handle.namespace, handle.durable_generation, operation_id
        );
        let fingerprint = canonical_request.to_string();
        let scope_pair = (
            handle.namespace.clone(),
            handle.durable_generation,
            handle.owner_epoch,
        );

        enum TxOutcome {
            Applied { enqueued: bool },
            Duplicate { enqueued: bool },
            Reuse,
            StaleScope,
        }

        let mut captured_rejection: Option<Rejection> = None;
        let tx_result = CompositionStore::transact(&*self.store, |tx| {
            match tx.guard_scope_typed(Some(&scope_pair))? {
                GuardOutcome::Current => {}
                GuardOutcome::Stale => return Ok(TxOutcome::StaleScope),
            }
            if let Some(receipt) = tx.receipt(&scoped_id) {
                let same = receipt.command == id.0 && receipt.request_fingerprint == fingerprint;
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
                        // Spine-created intents always RetainUncertain
                        // (audit m4 non-claim): the spine has no
                        // started-reclaim declaration registry, so
                        // idempotent reclaim is unavailable on the
                        // spine path — fail-closed, never a bypass.
                        // Hosts needing declared-idempotent reclaim
                        // use a standalone DeliveryCoordinator.
                        started_reclaim: Default::default(),
                    },
                    sequence,
                    claim: None,
                    attempt_count: 0,
                    next_attempt_at_ms: i64::MIN,
                    completed: false,
                    terminal: None,
                    user_actionable_code: None,
                    last_outcome_code: None,
                    certainty: crate::delivery::ExternalCertainty::NotStarted,
                    last_claim_worker: None,
                    uncertain_since_ms: None,
                    last_reconcile_evidence_ref: None,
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

        let (reason_code, kind, diag_outcome, duplicate, enqueued_detail) = match &tx_result {
            Ok(TxOutcome::Applied { enqueued }) => (
                if *enqueued { "enqueued" } else { "not_needed" },
                EvidenceKind::Outcome,
                DiagnosticOutcome::Succeeded,
                false,
                Some(*enqueued),
            ),
            Ok(TxOutcome::Duplicate { enqueued }) => (
                "duplicate",
                EvidenceKind::Outcome,
                DiagnosticOutcome::Succeeded,
                true,
                Some(*enqueued),
            ),
            Ok(TxOutcome::Reuse) => (
                "idempotency_key_reuse",
                EvidenceKind::GateRejected,
                DiagnosticOutcome::Rejected,
                false,
                None,
            ),
            Ok(TxOutcome::StaleScope) => (
                "stale_scope",
                EvidenceKind::GateRejected,
                DiagnosticOutcome::Rejected,
                false,
                None,
            ),
            Err(()) => match &captured_rejection {
                Some(rejection) => (
                    rejection.code,
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                    false,
                    None,
                ),
                None => (
                    "local_commit_failed",
                    EvidenceKind::Outcome,
                    DiagnosticOutcome::Failed,
                    false,
                    None,
                ),
            },
        };
        let outcome = match tx_result {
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
        };
        if enabled {
            let mut evidence = CompositionEvidence::new(CompositionPhase::Executed);
            evidence.generation = Some(handle.durable_generation);
            evidence.duplicate = duplicate;
            evidence.enqueued = enqueued_detail;
            self.emit_composition(
                kind,
                reason_code,
                Some(diag_outcome),
                evidence,
                EntityRef {
                    operation_id: Some(scoped_id),
                    scope: Self::handle_entity(handle).scope,
                    ..Default::default()
                },
            );
        }
        outcome
    }

    /// §5.6.1 guarded claim — ONE transaction (repair R2-M1): the
    /// durable guard (namespace+generation+owner epoch) executes
    /// inside the claim transaction via the DeliveryTx typed hook
    /// as its first step and stamps the claim in the same commit.
    /// There is no separate pre-guard transaction; the epoch entry
    /// check below is only a fast path (the in-transaction guard is
    /// authoritative), and stale scope or a fenced epoch surfaces
    /// as typed `ScopeStale`, never `Store`.
    pub fn claim_next_guarded(
        &self,
        handle: &ScopeHandle,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, crate::delivery::DeliveryError> {
        // Fast-path epoch fence (in-tx guard remains authoritative).
        if handle.owner_epoch > 0 {
            match self.store.scope_head() {
                Ok(h) if h.owner_epoch == handle.owner_epoch => {}
                _ => {
                    if self.diagnostic_enabled() {
                        let mut evidence = CompositionEvidence::new(CompositionPhase::Guarded);
                        evidence.generation = Some(handle.durable_generation);
                        self.emit_composition(
                            EvidenceKind::GateRejected,
                            "scope_stale",
                            Some(DiagnosticOutcome::Rejected),
                            evidence,
                            Self::handle_entity(handle),
                        );
                    }
                    return Err(crate::delivery::DeliveryError::ScopeStale);
                }
            }
        }
        let authority = AllowCurrentHead { inner: self };
        // NOTE (audit m4): no started-reclaim declarations are
        // registered here (empty snapshot = fail-closed). Spine
        // enqueues always write RetainUncertain, so the certainty
        // gate in claim_next retains every started record — safe,
        // but declared-idempotent reclaim is a standalone-
        // coordinator feature only (documented non-claim).
        let coord = DeliveryCoordinator::new(&*self.store, self.delivery_policy)
            .with_scope_authority(&authority);
        let coord = if handle.owner_epoch > 0 {
            coord.with_owner_epoch(handle.owner_epoch)
        } else {
            coord
        };
        let coord = match self.diagnostic_handle() {
            Some(diagnostic_handle) => coord.with_diagnostic_handle(diagnostic_handle),
            None => coord,
        };
        coord.claim_next(
            &handle.record_scope(),
            worker_id,
            now_ms,
            lease_expires_at_ms,
        )
    }

    /// §5.6.2 attempt: initiation guard = linearization point, then
    /// the post-initiation entry (no scope recheck afterwards). The
    /// guard is the typed channel: `Stale` → `ScopeStale` outcome
    /// (transport never invoked), `Err` → `DeliveryError::Store`.
    /// The epoch in the guard is this instance's claimed epoch, so
    /// a fenced instance cannot initiate sends.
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
            RecordScope::Namespace {
                namespace,
                generation,
            } => {
                let pair = (namespace.clone(), *generation, self.owner_epoch);
                let guard = CompositionStore::transact(&*self.store, |tx| {
                    tx.guard_scope_typed(Some(&pair))
                });
                match guard {
                    Err(()) => {
                        if self.diagnostic_enabled() {
                            let mut evidence = CompositionEvidence::new(CompositionPhase::Guarded);
                            evidence.generation = Some(*generation);
                            self.emit_composition(
                                EvidenceKind::Outcome,
                                "store",
                                Some(DiagnosticOutcome::Failed),
                                evidence,
                                EntityRef {
                                    operation_id: Some(claim.operation_id.clone()),
                                    scope: Some(ScopeEntity {
                                        namespace: namespace.clone(),
                                        generation: *generation,
                                    }),
                                    ..Default::default()
                                },
                            );
                        }
                        return Err(crate::delivery::DeliveryError::Store);
                    }
                    Ok(GuardOutcome::Stale) => {
                        if self.diagnostic_enabled() {
                            let mut evidence = CompositionEvidence::new(CompositionPhase::Guarded);
                            evidence.generation = Some(*generation);
                            self.emit_composition(
                                EvidenceKind::GateRejected,
                                "scope_stale",
                                Some(DiagnosticOutcome::Rejected),
                                evidence,
                                EntityRef {
                                    operation_id: Some(claim.operation_id.clone()),
                                    scope: Some(ScopeEntity {
                                        namespace: namespace.clone(),
                                        generation: *generation,
                                    }),
                                    ..Default::default()
                                },
                            );
                        }
                        return Ok(AttemptOutcome::ScopeStale);
                    }
                    Ok(GuardOutcome::Current) => {}
                }
            }
            RecordScope::Background { .. } => {}
        }
        let authority = AllowCurrentHead { inner: self };
        let coord = DeliveryCoordinator::new(&*self.store, self.delivery_policy)
            .with_scope_authority(&authority);
        let coord = match self.diagnostic_handle() {
            Some(diagnostic_handle) => coord.with_diagnostic_handle(diagnostic_handle),
            None => coord,
        };
        coord.attempt_after_initiation(claim, now_ms, transport)
    }

    /// §6 bootstrap (repair R2-M2): availability is derived by the
    /// spine itself from the SAME scoped load epoch that loads the
    /// baseline queries — outcomes are read from the activated
    /// snapshots inside the manager's run lock, never from a host
    /// closure that could observe a different instant. Outcome
    /// names are the `sections` names positionally when counts
    /// match, else `query#<index>` in registration order.
    /// M8-owned bootstrap step 1: local baseline load + reconcile start.
    /// No fetch happens here. Returns an opaque arm token for step 2.
    pub fn begin_bootstrap(
        &self,
        handle: &ScopeHandle,
        sections: &[&str],
        mapper: &dyn Fn(&[(String, bool)]) -> DataAvailability,
    ) -> Result<BootstrapArm, BootstrapOutcome> {
        let enabled = self.diagnostic_enabled();
        if handle.owner_epoch > 0 {
            match self.store.scope_head() {
                Ok(h) if h.owner_epoch == handle.owner_epoch => {}
                _ => {
                    if enabled {
                        let mut evidence =
                            CompositionEvidence::new(CompositionPhase::BootstrapBegun);
                        evidence.generation = Some(handle.durable_generation);
                        self.emit_composition(
                            EvidenceKind::Outcome,
                            BootstrapOutcome::DroppedStale.code(),
                            Some(DiagnosticOutcome::StaleIgnored),
                            evidence,
                            Self::handle_entity(handle),
                        );
                    }
                    return Err(BootstrapOutcome::DroppedStale);
                }
            }
        }
        let epoch_outcomes = self
            .queries
            .load_initial_scoped_epoch(handle.durable_generation, handle.durable_generation);
        let outcomes = named_outcomes(&epoch_outcomes, sections, handle.durable_generation);
        let baseline = mapper(&outcomes);
        if !lock(&self.readiness).baseline_loaded(&handle.readiness_token, baseline) {
            if enabled {
                let mut evidence = CompositionEvidence::new(CompositionPhase::BootstrapBegun);
                evidence.generation = Some(handle.durable_generation);
                self.emit_composition(
                    EvidenceKind::Outcome,
                    BootstrapOutcome::DroppedStale.code(),
                    Some(DiagnosticOutcome::StaleIgnored),
                    evidence,
                    Self::handle_entity(handle),
                );
            }
            return Err(BootstrapOutcome::DroppedStale);
        }
        lock(&self.readiness).reconcile_started(&handle.readiness_token);
        if enabled {
            let mut evidence = CompositionEvidence::new(CompositionPhase::BootstrapBegun);
            evidence.generation = Some(handle.durable_generation);
            evidence.baseline_has_data = Some(baseline.has_available_data());
            self.emit_composition(
                EvidenceKind::Transition,
                "bootstrap_begun",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                Self::handle_entity(handle),
            );
        }
        Ok(BootstrapArm {
            handle: handle.clone(),
            sections: sections.iter().map(|s| s.to_string()).collect(),
            baseline_has_data: baseline.has_available_data(),
        })
    }

    /// M8-owned bootstrap step 2 (no remote snapshot): degrade/blocked.
    pub fn finish_bootstrap_without_remote(&self, arm: BootstrapArm) -> BootstrapOutcome {
        lock(&self.readiness).reconcile_failed(&arm.handle.readiness_token);
        let outcome = if arm.baseline_has_data {
            BootstrapOutcome::Degraded
        } else {
            BootstrapOutcome::Blocked
        };
        if self.diagnostic_enabled() {
            let mut evidence = CompositionEvidence::new(CompositionPhase::BootstrapFinished);
            evidence.generation = Some(arm.handle.durable_generation);
            evidence.baseline_has_data = Some(arm.baseline_has_data);
            self.emit_composition(
                EvidenceKind::Outcome,
                outcome.code(),
                Some(DiagnosticOutcome::Deferred),
                evidence,
                Self::handle_entity(&arm.handle),
            );
        }
        outcome
    }

    /// M8-owned bootstrap step 2 (remote snapshot obtained by M8): guarded apply.
    pub fn finish_bootstrap_with_remote(
        &self,
        arm: BootstrapArm,
        snapshot: RemoteSnapshot,
        mapper: &dyn Fn(&[(String, bool)]) -> DataAvailability,
        publish: impl FnOnce(&RemoteSnapshot),
    ) -> BootstrapOutcome {
        let enabled = self.diagnostic_enabled();
        let entity = if enabled {
            Self::handle_entity(&arm.handle)
        } else {
            EntityRef::default()
        };
        let generation = if enabled {
            Some(arm.handle.durable_generation)
        } else {
            None
        };
        let baseline_has_data = if enabled {
            Some(arm.baseline_has_data)
        } else {
            None
        };
        let outcome = self.finish_bootstrap_with_remote_inner(arm, snapshot, mapper, publish);
        if enabled {
            let diag_outcome = match outcome {
                BootstrapOutcome::Ready => DiagnosticOutcome::Succeeded,
                BootstrapOutcome::Degraded | BootstrapOutcome::Blocked => {
                    DiagnosticOutcome::Deferred
                }
                BootstrapOutcome::DroppedStale => DiagnosticOutcome::StaleIgnored,
                BootstrapOutcome::DroppedMismatch => DiagnosticOutcome::Rejected,
                BootstrapOutcome::Failed => DiagnosticOutcome::Failed,
            };
            let mut evidence = CompositionEvidence::new(CompositionPhase::BootstrapFinished);
            evidence.generation = generation;
            evidence.baseline_has_data = baseline_has_data;
            self.emit_composition(
                EvidenceKind::Outcome,
                outcome.code(),
                Some(diag_outcome),
                evidence,
                entity,
            );
        }
        outcome
    }

    fn finish_bootstrap_with_remote_inner(
        &self,
        arm: BootstrapArm,
        snapshot: RemoteSnapshot,
        mapper: &dyn Fn(&[(String, bool)]) -> DataAvailability,
        publish: impl FnOnce(&RemoteSnapshot),
    ) -> BootstrapOutcome {
        if snapshot.namespace != arm.handle.namespace {
            lock(&self.readiness).reconcile_failed(&arm.handle.readiness_token);
            return BootstrapOutcome::DroppedMismatch;
        }
        if snapshot.generation != arm.handle.durable_generation {
            lock(&self.readiness).reconcile_failed(&arm.handle.readiness_token);
            return BootstrapOutcome::DroppedStale;
        }
        let pair = (
            arm.handle.namespace.clone(),
            arm.handle.durable_generation,
            arm.handle.owner_epoch,
        );
        let applied = CompositionStore::transact(&*self.store, |tx| {
            match tx.guard_scope_typed(Some(&pair))? {
                GuardOutcome::Current => {}
                GuardOutcome::Stale => return Ok(false),
            }
            for (section, rows) in &snapshot.sections {
                tx.apply_section(section, rows)?;
            }
            Ok(true)
        });
        match applied {
            Ok(true) => {}
            Ok(false) => {
                lock(&self.readiness).reconcile_failed(&arm.handle.readiness_token);
                return BootstrapOutcome::DroppedStale;
            }
            Err(()) => {
                lock(&self.readiness).reconcile_failed(&arm.handle.readiness_token);
                return BootstrapOutcome::Failed;
            }
        }
        if self.head_is_handle(&arm.handle) {
            publish(&snapshot);
        }
        let section_refs: Vec<&str> = arm.sections.iter().map(|s| s.as_str()).collect();
        let post_epoch = self.queries.load_initial_scoped_epoch(
            arm.handle.durable_generation,
            arm.handle.durable_generation,
        );
        let post_outcomes =
            named_outcomes(&post_epoch, &section_refs, arm.handle.durable_generation);
        let auth = mapper(&post_outcomes);
        if lock(&self.readiness).reconcile_succeeded(&arm.handle.readiness_token, auth) {
            BootstrapOutcome::Ready
        } else {
            BootstrapOutcome::DroppedStale
        }
    }
}

/// Name epoch outcomes for the host mapper: section names
/// positionally when counts match, else `query#<index>`.
/// `has` is true only for queries stamped at `generation`.
fn named_outcomes(
    epoch: &[(bool, u64)],
    sections: &[&str],
    generation: u64,
) -> Vec<(String, bool)> {
    epoch
        .iter()
        .enumerate()
        .map(|(i, (has, stamp))| {
            let name = if epoch.len() == sections.len() {
                sections[i].to_string()
            } else {
                format!("query#{i}")
            };
            (name, *has && *stamp == generation)
        })
        .collect()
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
