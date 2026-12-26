//! In-memory `PlanStore`/`BlobStore` adapters (design §3/§4,
//! WP2). Clone-state snapshot transactions mirroring the frozen
//! lifecycle in-memory adapter (`MemStore`/`MemTx` in
//! `lifecycle/tests.rs`): the closure runs against a cloned
//! state; on `Ok` the state is written back, on `Err` it is
//! dropped (rollback). `PlanTx` puts are unchecked upserts under
//! the single-writer owner-epoch precondition (§3) — exactly one
//! engaged planner writes.
//!
//! Placement deviation: the design sketches the in-memory
//! adapters under `#[cfg(test)]` in `tests.rs`; they are public
//! here so the WP2/WP7 conformance suites can drive them without
//! a cfg gate. SQLite adapters (WP7) implement the same traits.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::lifecycle::ClosurePolicy;

use super::blob::{BlobStore, BlobTx};
use super::plan_store::{PlanError, PlanStore, PlanTx};
use super::types::{
    AttemptLedgerEntry, BootstrapRecording, BootstrapRegistration, BudgetCounters, ClaimSample,
    EndpointDeclaration, FetchIdentity, NoMappingDecl, RegistrationRecord, RestartElection,
    SessionRecord, StampClass, StampRecord, TokenSample, Tombstone, TriggerState, ViolationRecord,
    WaiterId, WaiterRecord, WorksLedgerEntry,
};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn upsert<T>(entries: &mut Vec<T>, matches: impl Fn(&T) -> bool, entry: T) {
    if let Some(slot) = entries.iter_mut().find(|e| matches(e)) {
        *slot = entry;
    } else {
        entries.push(entry);
    }
}

#[derive(Clone, Default)]
struct PlanState {
    registrations: Vec<RegistrationRecord>,
    bootstrap_registrations: Vec<BootstrapRegistration>,
    trigger_states: Vec<TriggerState>,
    counters: BudgetCounters,
    endpoint_declaration: Option<EndpointDeclaration>,
    restart_elections: Vec<(StampClass, RestartElection)>,
    scope_close_policies: Vec<(String, ClosurePolicy)>,
    sessions: Vec<SessionRecord>,
    tombstones: Vec<Tombstone>,
    waiters: Vec<WaiterRecord>,
    works_ledger: Vec<WorksLedgerEntry>,
    clock_epoch_id: Option<String>,
    last_virtual_ms: i64,
    stamp_records: Vec<StampRecord>,
    claim_samples: Vec<ClaimSample>,
    no_mapping_declarations: Vec<NoMappingDecl>,
    violations: Vec<ViolationRecord>,
    bootstrap_recordings: Vec<BootstrapRecording>,
    token_samples: Vec<TokenSample>,
    attempt_ledger: Vec<AttemptLedgerEntry>,
    owner_epoch: u64,
}

pub struct InMemoryPlanTx {
    state: PlanState,
}

impl PlanTx for InMemoryPlanTx {
    fn registrations(&self) -> Vec<RegistrationRecord> {
        self.state.registrations.clone()
    }
    fn bootstrap_registrations(&self) -> Vec<BootstrapRegistration> {
        self.state.bootstrap_registrations.clone()
    }
    fn graph_edges(&self) -> Vec<(FetchIdentity, FetchIdentity)> {
        // Derived from durable registrations (the port has no
        // edge putter), in registration order.
        self.state
            .registrations
            .iter()
            .flat_map(|r| {
                r.depends_on
                    .iter()
                    .map(move |dep| (r.identity.clone(), dep.clone()))
            })
            .collect()
    }
    fn put_registration(&mut self, r: &RegistrationRecord) -> Result<(), ()> {
        upsert(
            &mut self.state.registrations,
            |e| e.identity == r.identity && e.episode_nonce == r.episode_nonce,
            r.clone(),
        );
        Ok(())
    }
    fn put_bootstrap_registration(&mut self, r: &BootstrapRegistration) -> Result<(), ()> {
        upsert(
            &mut self.state.bootstrap_registrations,
            |e| e.identity == r.identity && e.episode_nonce == r.episode_nonce,
            r.clone(),
        );
        Ok(())
    }
    fn trigger_states(&self) -> Vec<TriggerState> {
        self.state.trigger_states.clone()
    }
    fn put_trigger_state(&mut self, s: &TriggerState) -> Result<(), ()> {
        upsert(
            &mut self.state.trigger_states,
            |e| e.identity == s.identity && e.spec_index == s.spec_index,
            s.clone(),
        );
        Ok(())
    }
    fn counters(&self) -> BudgetCounters {
        self.state.counters.clone()
    }
    fn put_counters(&mut self, c: &BudgetCounters) -> Result<(), ()> {
        self.state.counters = c.clone();
        Ok(())
    }
    fn endpoint_declaration(&self) -> Option<EndpointDeclaration> {
        self.state.endpoint_declaration.clone()
    }
    fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()> {
        self.state.endpoint_declaration = Some(d.clone());
        Ok(())
    }
    fn restart_elections(&self) -> Vec<(StampClass, RestartElection)> {
        self.state.restart_elections.clone()
    }
    fn put_restart_election(&mut self, class: StampClass, e: RestartElection) -> Result<(), ()> {
        upsert(
            &mut self.state.restart_elections,
            |x| x.0 == class,
            (class, e),
        );
        Ok(())
    }
    fn scope_close_policies(&self) -> Vec<(String, ClosurePolicy)> {
        self.state.scope_close_policies.clone()
    }
    fn put_scope_close_policy(&mut self, scope: &str, p: ClosurePolicy) -> Result<(), ()> {
        upsert(
            &mut self.state.scope_close_policies,
            |x| x.0 == scope,
            (scope.to_string(), p),
        );
        Ok(())
    }
    fn sessions(&self) -> Vec<SessionRecord> {
        self.state.sessions.clone()
    }
    fn put_session(&mut self, s: &SessionRecord) -> Result<(), ()> {
        upsert(
            &mut self.state.sessions,
            |e| e.session_id == s.session_id,
            s.clone(),
        );
        Ok(())
    }
    fn tombstones(&self) -> Vec<Tombstone> {
        self.state.tombstones.clone()
    }
    fn put_tombstone(&mut self, t: &Tombstone) -> Result<(), ()> {
        upsert(&mut self.state.tombstones, |e| e.key == t.key, t.clone());
        Ok(())
    }
    fn remove_tombstone(&mut self, key: &super::types::TombstoneKey) -> Result<(), ()> {
        self.state.tombstones.retain(|e| &e.key != key);
        Ok(())
    }
    fn waiters(&self) -> Vec<WaiterRecord> {
        self.state.waiters.clone()
    }
    fn put_waiter(&mut self, w: &WaiterRecord) -> Result<(), ()> {
        upsert(
            &mut self.state.waiters,
            |e| e.waiter_id == w.waiter_id,
            w.clone(),
        );
        Ok(())
    }
    fn remove_waiter(&mut self, id: &WaiterId) -> Result<(), ()> {
        self.state.waiters.retain(|e| &e.waiter_id != id);
        Ok(())
    }
    fn works_ledger(&self) -> Vec<WorksLedgerEntry> {
        self.state.works_ledger.clone()
    }
    fn put_works_ledger(&mut self, e: &WorksLedgerEntry) -> Result<(), ()> {
        upsert(
            &mut self.state.works_ledger,
            |x| x.work_id == e.work_id,
            e.clone(),
        );
        Ok(())
    }
    fn clock_epoch_id(&self) -> Option<String> {
        self.state.clock_epoch_id.clone()
    }
    fn put_clock_epoch_id(&mut self, id: &str) -> Result<(), ()> {
        self.state.clock_epoch_id = Some(id.to_string());
        Ok(())
    }
    fn last_virtual_ms(&self) -> i64 {
        self.state.last_virtual_ms
    }
    fn put_last_virtual_ms(&mut self, v: i64) -> Result<(), ()> {
        self.state.last_virtual_ms = v;
        Ok(())
    }
    fn stamp_records(&self) -> Vec<StampRecord> {
        self.state.stamp_records.clone()
    }
    fn put_stamp_record(&mut self, s: &StampRecord) -> Result<(), ()> {
        upsert(
            &mut self.state.stamp_records,
            |e| e.class == s.class && e.id == s.id,
            s.clone(),
        );
        Ok(())
    }
    fn claim_samples(&self) -> Vec<ClaimSample> {
        self.state.claim_samples.clone()
    }
    fn put_claim_sample(&mut self, s: &ClaimSample) -> Result<(), ()> {
        upsert(
            &mut self.state.claim_samples,
            |e| e.attempt_id == s.attempt_id && e.work_id == s.work_id,
            s.clone(),
        );
        Ok(())
    }
    fn no_mapping_declarations(&self) -> Vec<NoMappingDecl> {
        self.state.no_mapping_declarations.clone()
    }
    fn put_no_mapping(&mut self, d: &NoMappingDecl) -> Result<(), ()> {
        upsert(
            &mut self.state.no_mapping_declarations,
            |e| e.scope_string == d.scope_string && e.subset == d.subset,
            d.clone(),
        );
        Ok(())
    }
    fn violations(&self) -> Vec<ViolationRecord> {
        self.state.violations.clone()
    }
    fn put_violation(&mut self, v: &ViolationRecord) -> Result<(), ()> {
        // Violation records carry no key; append-only ledger.
        self.state.violations.push(v.clone());
        Ok(())
    }
    fn bootstrap_recordings(&self) -> Vec<BootstrapRecording> {
        self.state.bootstrap_recordings.clone()
    }
    fn put_bootstrap_recording(&mut self, r: &BootstrapRecording) -> Result<(), ()> {
        upsert(
            &mut self.state.bootstrap_recordings,
            |e| e.registration_id == r.registration_id,
            r.clone(),
        );
        Ok(())
    }
    fn token_samples(&self) -> Vec<TokenSample> {
        self.state.token_samples.clone()
    }
    fn put_token_sample(&mut self, s: &TokenSample) -> Result<(), ()> {
        upsert(
            &mut self.state.token_samples,
            |e| e.identity == s.identity,
            s.clone(),
        );
        Ok(())
    }
    fn attempt_ledger(&self) -> Vec<AttemptLedgerEntry> {
        self.state.attempt_ledger.clone()
    }
    fn put_attempt_ledger(&mut self, e: &AttemptLedgerEntry) -> Result<(), ()> {
        upsert(
            &mut self.state.attempt_ledger,
            |x| x.attempt_id == e.attempt_id,
            e.clone(),
        );
        Ok(())
    }
    fn claim_owner_epoch(&mut self) -> Result<u64, ()> {
        self.state.owner_epoch = self.state.owner_epoch.checked_add(1).ok_or(())?;
        Ok(self.state.owner_epoch)
    }
    fn owner_epoch(&self) -> u64 {
        self.state.owner_epoch
    }
}

#[derive(Clone, Default)]
pub struct InMemoryPlanStore {
    state: Arc<Mutex<PlanState>>,
}

impl InMemoryPlanStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PlanStore for InMemoryPlanStore {
    type Tx = InMemoryPlanTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>,
    {
        let mut state = lock(&self.state);
        let mut tx = InMemoryPlanTx {
            state: state.clone(),
        };
        let out = f(&mut tx)?;
        *state = tx.state;
        Ok(out)
    }
}

// ---------------------------------------------------------------------
// Blob adapter
// ---------------------------------------------------------------------

pub struct InMemoryBlobTx {
    chunks: BTreeMap<(String, String), Vec<u8>>,
}

impl BlobTx for InMemoryBlobTx {
    fn get_chunk(&self, session_id: &str, digest: &str) -> Option<Vec<u8>> {
        self.chunks
            .get(&(session_id.to_string(), digest.to_string()))
            .cloned()
    }
    fn put_chunk(&mut self, session_id: &str, digest: &str, bytes: &[u8]) -> Result<(), ()> {
        self.chunks
            .insert((session_id.to_string(), digest.to_string()), bytes.to_vec());
        Ok(())
    }
    fn delete_chunk(&mut self, session_id: &str, digest: &str) -> Result<(), ()> {
        self.chunks
            .remove(&(session_id.to_string(), digest.to_string()));
        Ok(())
    }
    fn chunk_keys(&self) -> Vec<(String, String)> {
        self.chunks.keys().cloned().collect()
    }
}

#[derive(Clone, Default)]
pub struct InMemoryBlobStore {
    chunks: Arc<Mutex<BTreeMap<(String, String), Vec<u8>>>>,
}

impl InMemoryBlobStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl BlobStore for InMemoryBlobStore {
    type Tx = InMemoryBlobTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>,
    {
        let mut chunks = lock(&self.chunks);
        let mut tx = InMemoryBlobTx {
            chunks: chunks.clone(),
        };
        let out = f(&mut tx)?;
        *chunks = tx.chunks;
        Ok(out)
    }
}
