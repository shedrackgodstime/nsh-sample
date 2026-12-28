//! Shared test adapters + LifecycleStore conformance suite.
//! Included via `mod common;` by lifecycle_sqlite.rs and
//! lifecycle_conformance.rs so both adapters run identical
//! conformance scenarios against the abstraction.

#![allow(dead_code)]

use app_model::lifecycle::*;
use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Barrier, Mutex};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn definition() -> WorkDefinition {
    WorkDefinition {
        definition_id: "task".to_string(),
        version: 1,
        durability: Durability::DurableObligation,
        dependencies: vec![],
        on_attempt_failed: FailureAction::StayWaiting,
        require_completion_evidence: false,
        delegated_module: None,
        recovery_by_module: false,
        started_reclaim: None,
        on_dependency_failed: DependencyFailure::Block,
        version_mismatch: VersionMismatchPolicy::RequireIntervention,
        dependency_mode: DependencyMode::All,
        max_concurrent_attempts: None,
        periodic: None,
        data_mode: DataMode::Latest,
        uncertain_outcome: UncertainOutcomePolicy::SafeRetry,
        retry_delay_ms: 0,
        serialization_authority: Some("test-authority".to_string()),
    }
}

pub fn coordinator<S: LifecycleStore>(store: Arc<S>) -> Arc<LifecycleCoordinator<S>> {
    let c = Arc::new(LifecycleCoordinator::new(store));
    c.register_definition(definition());
    c
}

pub fn temp_db(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "app-model-lifecycle-{name}-{}.db",
        std::process::id()
    ));
    cleanup(&path);
    path
}

pub fn cleanup(path: &PathBuf) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

// ================= in-memory adapter =================

#[derive(Default)]
struct MemState {
    works: Vec<WorkRecord>,
    attempts: Vec<AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

#[derive(Clone, Default)]
pub struct MemStore {
    state: Arc<Mutex<MemState>>,
}

pub struct MemTx {
    works: Vec<WorkRecord>,
    attempts: Vec<AttemptRecord>,
    generations: HashMap<String, u64>,
    scopes: HashMap<String, ScopeLifecycle>,
    deadlines: HashMap<String, i64>,
    fallbacks: HashMap<String, ClosurePolicy>,
}

impl LifecycleTx for MemTx {
    fn works(&self) -> Vec<WorkRecord> {
        self.works.clone()
    }
    fn attempts(&self) -> Vec<AttemptRecord> {
        self.attempts.clone()
    }
    fn insert_work(&mut self, record: &WorkRecord) -> Result<(), ()> {
        if self.works.iter().any(|w| w.work_id == record.work_id) {
            return Err(());
        }
        if let Some(key) = &record.source_event {
            if self
                .works
                .iter()
                .any(|w| w.source_event.as_ref() == Some(key))
            {
                return Err(());
            }
        }
        self.works.push(record.clone());
        Ok(())
    }
    fn replace_work(&mut self, record: &WorkRecord, expected: u64) -> Result<(), ()> {
        let slot = self
            .works
            .iter_mut()
            .find(|w| w.work_id == record.work_id)
            .ok_or(())?;
        if slot.declaration_generation != expected {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn insert_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        if self
            .attempts
            .iter()
            .any(|a| a.attempt_id == record.attempt_id)
        {
            return Err(());
        }
        self.attempts.push(record.clone());
        Ok(())
    }
    fn replace_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        let slot = self
            .attempts
            .iter_mut()
            .find(|a| a.attempt_id == record.attempt_id)
            .ok_or(())?;
        if slot.outcome.is_some() {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn validity_generation(&self, scope: &str) -> u64 {
        self.generations.get(scope).copied().unwrap_or(0)
    }
    fn set_validity_generation(&mut self, scope: &str, generation: u64) {
        self.generations.insert(scope.to_string(), generation);
    }
    fn scope_lifecycle(&self, scope: &str) -> ScopeLifecycle {
        self.scopes
            .get(scope)
            .copied()
            .unwrap_or(ScopeLifecycle::Active)
    }
    fn set_scope_lifecycle(&mut self, scope: &str, state: ScopeLifecycle) {
        self.scopes.insert(scope.to_string(), state);
    }
    fn data_revision(&self) -> u64 {
        self.generations.get("__data__").copied().unwrap_or(0)
    }
    fn set_data_revision(&mut self, revision: u64) {
        self.generations.insert("__data__".to_string(), revision);
    }
    fn scope_deadline(&self, scope: &str) -> Option<i64> {
        self.deadlines.get(scope).copied()
    }
    fn set_scope_deadline(&mut self, scope: &str, deadline: Option<i64>) {
        match deadline {
            Some(d) => {
                self.deadlines.insert(scope.to_string(), d);
            }
            None => {
                self.deadlines.remove(scope);
            }
        }
    }
    fn scope_fallback(&self, scope: &str) -> Option<ClosurePolicy> {
        self.fallbacks.get(scope).copied()
    }
    fn set_scope_fallback(&mut self, scope: &str, fallback: Option<ClosurePolicy>) {
        match fallback {
            Some(f) => {
                self.fallbacks.insert(scope.to_string(), f);
            }
            None => {
                self.fallbacks.remove(scope);
            }
        }
    }
}

impl LifecycleStore for MemStore {
    type Tx = MemTx;
    fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>,
    {
        let mut st = lock(&self.state);
        let mut tx = MemTx {
            works: st.works.clone(),
            attempts: st.attempts.clone(),
            generations: st.generations.clone(),
            scopes: st.scopes.clone(),
            deadlines: st.deadlines.clone(),
            fallbacks: st.fallbacks.clone(),
        };
        let out = f(&mut tx)?;
        st.works = tx.works;
        st.attempts = tx.attempts;
        st.generations = tx.generations;
        st.scopes = tx.scopes;
        st.deadlines = tx.deadlines;
        st.fallbacks = tx.fallbacks;
        Ok(out)
    }
}

// ================= SQLite adapter =================

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS lifecycle_work (
  work_id TEXT PRIMARY KEY, definition_id TEXT NOT NULL, definition_version INTEGER NOT NULL,
  durability TEXT NOT NULL, state TEXT NOT NULL, waiting_reason TEXT,
  dependencies TEXT NOT NULL, source_key TEXT, payload_ref TEXT NOT NULL,
  declaration_generation INTEGER NOT NULL, ownership_generation INTEGER NOT NULL,
  execution_scope TEXT, obligation_owner TEXT NOT NULL,
  validity_scope TEXT, validity_generation INTEGER NOT NULL,
  delegated_module TEXT, transfer_successor TEXT, transfer_stage TEXT, detached INTEGER NOT NULL DEFAULT 0,
  scheduling_status TEXT NOT NULL DEFAULT 'not_requested', scheduling_request_id TEXT, scheduling_generation INTEGER NOT NULL DEFAULT 0,
  is_periodic_anchor INTEGER NOT NULL DEFAULT 0, next_due_ms INTEGER NOT NULL DEFAULT 0,
  retry_not_before_ms INTEGER, data_revision INTEGER NOT NULL DEFAULT 0, forwarded_from TEXT, delegated_operation_id TEXT, delegated_claim_token TEXT, delegated_worker_id TEXT, delegation_decl_gen INTEGER,
  transfer_generation INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS lifecycle_attempt (
  attempt_id TEXT PRIMARY KEY, work_id TEXT NOT NULL, executor_id TEXT NOT NULL,
  ownership_generation INTEGER NOT NULL, state TEXT NOT NULL, outcome TEXT,
  claim_expires_at_ms INTEGER NOT NULL, claim_instance TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS lifecycle_generations (scope TEXT PRIMARY KEY, generation INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS lifecycle_scopes (scope TEXT PRIMARY KEY, state TEXT NOT NULL, deadline INTEGER, fallback TEXT);
";

pub fn reopen(path: &PathBuf) -> Connection {
    let conn = Connection::open(path).expect("open sqlite db");
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "synchronous", "FULL").unwrap();
    conn.pragma_update(None, "busy_timeout", 10000).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    conn
}

#[derive(Clone)]
pub struct SqlStore {
    pub path: PathBuf,
}

impl SqlStore {
    pub fn open(path: &PathBuf) -> Self {
        let _ = reopen(path);
        SqlStore { path: path.clone() }
    }
}

fn dur_str(d: Durability) -> &'static str {
    match d {
        Durability::Ephemeral => "ephemeral",
        Durability::Recoverable => "recoverable",
        Durability::Persisted => "persisted",
        Durability::DurableObligation => "durable",
    }
}
fn dur_parse(s: &str) -> Result<Durability, rusqlite::Error> {
    Ok(match s {
        "ephemeral" => Durability::Ephemeral,
        "recoverable" => Durability::Recoverable,
        "persisted" => Durability::Persisted,
        "durable" => Durability::DurableObligation,
        other => return Err(unknown_enum("durability", other)),
    })
}

fn unknown_enum(kind: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unknown persisted {kind} value: {value:?}"),
        )),
    )
}
fn state_str(s: WorkState) -> &'static str {
    match s {
        WorkState::Registered => "registered",
        WorkState::Waiting => "waiting",
        WorkState::Eligible => "eligible",
        WorkState::InProgress => "inprogress",
        WorkState::ResolvedCompleted => "completed",
        WorkState::ResolvedFailed => "failed",
        WorkState::ResolvedCancelled => "cancelled",
        WorkState::ResolvedSuperseded => "superseded",
        WorkState::RequiresIntervention => "intervention",
    }
}
fn state_parse(s: &str) -> Result<WorkState, rusqlite::Error> {
    Ok(match s {
        "waiting" => WorkState::Waiting,
        "eligible" => WorkState::Eligible,
        "inprogress" => WorkState::InProgress,
        "completed" => WorkState::ResolvedCompleted,
        "failed" => WorkState::ResolvedFailed,
        "cancelled" => WorkState::ResolvedCancelled,
        "superseded" => WorkState::ResolvedSuperseded,
        "intervention" => WorkState::RequiresIntervention,
        "registered" => WorkState::Registered,
        other => return Err(unknown_enum("work state", other)),
    })
}
fn wait_str(w: Option<WaitingReason>) -> Option<&'static str> {
    w.map(|w| match w {
        WaitingReason::Dependency => "dependency",
        WaitingReason::UncertainOutcome => "external",
        WaitingReason::RetryDelay => "retry",
        WaitingReason::Intervention => "intervention",
    })
}
fn wait_parse(s: Option<String>) -> Result<Option<WaitingReason>, rusqlite::Error> {
    match s {
        None => Ok(None),
        Some(raw) => Ok(Some(match raw.as_str() {
            "dependency" => WaitingReason::Dependency,
            "external" => WaitingReason::UncertainOutcome,
            "retry" => WaitingReason::RetryDelay,
            "intervention" => WaitingReason::Intervention,
            other => return Err(unknown_enum("waiting reason", other)),
        })),
    }
}
fn att_state_str(s: AttemptState) -> &'static str {
    match s {
        AttemptState::Claimed => "claimed",
        AttemptState::Running => "running",
        AttemptState::CancellationRequested => "cancel_requested",
        AttemptState::CancellationAcknowledged => "cancel_ack",
        AttemptState::Terminated => "terminated",
    }
}
fn att_state_parse(s: &str) -> Result<AttemptState, rusqlite::Error> {
    Ok(match s {
        "running" => AttemptState::Running,
        "cancel_requested" => AttemptState::CancellationRequested,
        "cancel_ack" => AttemptState::CancellationAcknowledged,
        "terminated" => AttemptState::Terminated,
        "claimed" => AttemptState::Claimed,
        other => return Err(unknown_enum("attempt state", other)),
    })
}
fn outcome_str(o: AttemptOutcome) -> &'static str {
    match o {
        AttemptOutcome::Succeeded => "succeeded",
        AttemptOutcome::Failed => "failed",
        AttemptOutcome::Interrupted => "interrupted",
        AttemptOutcome::Abandoned => "abandoned",
    }
}
fn outcome_parse(s: &str) -> Result<AttemptOutcome, rusqlite::Error> {
    Ok(match s {
        "succeeded" => AttemptOutcome::Succeeded,
        "failed" => AttemptOutcome::Failed,
        "abandoned" => AttemptOutcome::Abandoned,
        "interrupted" => AttemptOutcome::Interrupted,
        other => return Err(unknown_enum("attempt outcome", other)),
    })
}

pub struct SqlTx {
    works: Vec<WorkRecord>,
    attempts: Vec<AttemptRecord>,
    generations: std::collections::HashMap<String, u64>,
    scopes: std::collections::HashMap<String, ScopeLifecycle>,
    deadlines: std::collections::HashMap<String, i64>,
    fallbacks: std::collections::HashMap<String, ClosurePolicy>,
}

impl LifecycleTx for SqlTx {
    fn works(&self) -> Vec<WorkRecord> {
        self.works.clone()
    }
    fn attempts(&self) -> Vec<AttemptRecord> {
        self.attempts.clone()
    }
    fn insert_work(&mut self, record: &WorkRecord) -> Result<(), ()> {
        if self.works.iter().any(|w| w.work_id == record.work_id) {
            return Err(());
        }
        if let Some(key) = &record.source_event {
            if self
                .works
                .iter()
                .any(|w| w.source_event.as_ref() == Some(key))
            {
                return Err(());
            }
        }
        self.works.push(record.clone());
        Ok(())
    }
    fn replace_work(&mut self, record: &WorkRecord, expected: u64) -> Result<(), ()> {
        let slot = self
            .works
            .iter_mut()
            .find(|w| w.work_id == record.work_id)
            .ok_or(())?;
        if slot.declaration_generation != expected {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn insert_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        if self
            .attempts
            .iter()
            .any(|a| a.attempt_id == record.attempt_id)
        {
            return Err(());
        }
        self.attempts.push(record.clone());
        Ok(())
    }
    fn replace_attempt(&mut self, record: &AttemptRecord) -> Result<(), ()> {
        let slot = self
            .attempts
            .iter_mut()
            .find(|a| a.attempt_id == record.attempt_id)
            .ok_or(())?;
        if slot.outcome.is_some() {
            return Err(());
        }
        *slot = record.clone();
        Ok(())
    }
    fn validity_generation(&self, scope: &str) -> u64 {
        self.generations.get(scope).copied().unwrap_or(0)
    }
    fn set_validity_generation(&mut self, scope: &str, generation: u64) {
        self.generations.insert(scope.to_string(), generation);
    }
    fn scope_lifecycle(&self, scope: &str) -> ScopeLifecycle {
        self.scopes
            .get(scope)
            .copied()
            .unwrap_or(ScopeLifecycle::Active)
    }
    fn set_scope_lifecycle(&mut self, scope: &str, state: ScopeLifecycle) {
        self.scopes.insert(scope.to_string(), state);
    }
    fn scope_deadline(&self, scope: &str) -> Option<i64> {
        self.deadlines.get(scope).copied()
    }
    fn set_scope_deadline(&mut self, scope: &str, deadline: Option<i64>) {
        match deadline {
            Some(d) => {
                self.deadlines.insert(scope.to_string(), d);
            }
            None => {
                self.deadlines.remove(scope);
            }
        }
    }
    fn data_revision(&self) -> u64 {
        self.generations.get("__data__").copied().unwrap_or(0)
    }
    fn set_data_revision(&mut self, revision: u64) {
        self.generations.insert("__data__".to_string(), revision);
    }
    fn scope_fallback(&self, scope: &str) -> Option<ClosurePolicy> {
        self.fallbacks.get(scope).copied()
    }
    fn set_scope_fallback(&mut self, scope: &str, fallback: Option<ClosurePolicy>) {
        match fallback {
            Some(f) => {
                self.fallbacks.insert(scope.to_string(), f);
            }
            None => {
                self.fallbacks.remove(scope);
            }
        }
    }
}

fn load_tx(conn: &Connection) -> Result<SqlTx, LifecycleError> {
    // Fail-loud load (persistence remediation): any undecodable
    // row aborts the whole transaction before writeback — no
    // silent row dropping, no unknown-enum defaulting.
    let mut stmt = conn
        .prepare(
            "SELECT work_id, definition_id, definition_version, durability, state, waiting_reason,\
             dependencies, source_key, payload_ref, declaration_generation, ownership_generation,\
             execution_scope, obligation_owner, validity_scope, validity_generation,\
             delegated_module, transfer_successor, transfer_stage, transfer_generation, detached,\
             scheduling_status, scheduling_request_id, scheduling_generation, is_periodic_anchor, next_due_ms,\
             retry_not_before_ms, data_revision, forwarded_from, delegated_operation_id, delegated_claim_token, delegated_worker_id, delegation_decl_gen \
             FROM lifecycle_work",
        )
        .unwrap();
    let works = stmt
        .query_map([], |r| {
            let source_raw: Option<String> = r.get(7)?;
            let source_event = source_raw.map(|raw| {
                let mut parts = raw.splitn(2, '\u{1f}');
                SourceEventKey {
                    source: parts.next().unwrap_or_default().to_string(),
                    event_id: parts.next().unwrap_or_default().to_string(),
                }
            });
            let deps_raw: String = r.get(6)?;
            Ok(WorkRecord {
                work_id: r.get(0)?,
                definition_id: r.get(1)?,
                definition_version: r.get::<_, i64>(2)? as u32,
                durability: dur_parse(&r.get::<_, String>(3)?)?,
                state: state_parse(&r.get::<_, String>(4)?)?,
                waiting_reason: wait_parse(r.get(5)?)?,
                dependencies: if deps_raw.is_empty() {
                    vec![]
                } else {
                    deps_raw.split(',').map(str::to_string).collect()
                },
                source_event,
                payload_ref: r.get(8)?,
                declaration_generation: r.get::<_, i64>(9)? as u64,
                ownership_generation: r.get::<_, i64>(10)? as u64,
                execution_scope: r.get(11)?,
                obligation_owner: r.get(12)?,
                validity_scope: r.get(13)?,
                validity_generation: r.get::<_, i64>(14)? as u64,
                delegated_module: r.get(15)?,
                transfer: {
                    let successor: Option<String> = r.get(16)?;
                    let stage: Option<String> = r.get(17)?;
                    let tgen = r.get::<_, i64>(18)? as u64;
                    successor.map(|owner| TransferRecord {
                        successor_owner: owner,
                        stage: if stage.as_deref() == Some("accepted") {
                            TransferStage::Accepted
                        } else {
                            TransferStage::Prepared
                        },
                        generation: tgen,
                    })
                },
                detached: r.get::<_, i64>(19)? != 0,
                scheduling_status: match r.get::<_, String>(20)?.as_str() {
                    "requested" => SchedulingStatus::Requested,
                    "accepted" => SchedulingStatus::Accepted,
                    "rejected" => SchedulingStatus::Rejected,
                    "unknown" => SchedulingStatus::Unknown,
                    "expired" => SchedulingStatus::Expired,
                    _ => SchedulingStatus::NotRequested,
                },
                scheduling_request_id: r.get(21)?,
                scheduling_generation: r.get::<_, i64>(22)? as u64,
                is_periodic_anchor: r.get::<_, i64>(23)? != 0,
                next_due_ms: r.get(24)?,
                retry_not_before_ms: r.get::<_, Option<i64>>(25)?,
                data_revision: r.get::<_, i64>(26)? as u64,
                forwarded_from: r.get(27)?,
                delegated_operation_id: r.get(28)?,
                delegated_claim_token: r.get(29)?,
                delegated_worker_id: r.get(30)?,
                delegation_declaration_generation: r.get::<_, Option<i64>>(31)?.map(|v| v as u64),
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| LifecycleError::Store)?;
    drop(stmt);
    let mut stmt = conn
        .prepare(
            "SELECT attempt_id, work_id, executor_id, ownership_generation, state, outcome,\
             claim_expires_at_ms, claim_instance FROM lifecycle_attempt",
        )
        .unwrap();
    let attempts = stmt
        .query_map([], |r| {
            Ok(AttemptRecord {
                attempt_id: r.get(0)?,
                work_id: r.get(1)?,
                executor_id: r.get(2)?,
                ownership_generation: r.get::<_, i64>(3)? as u64,
                state: att_state_parse(&r.get::<_, String>(4)?)?,
                outcome: r
                    .get::<_, Option<String>>(5)?
                    .map(|s| outcome_parse(&s))
                    .transpose()?,
                claim_expires_at_ms: r.get(6)?,
                claim_instance: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| LifecycleError::Store)?;
    drop(stmt);
    let mut stmt = conn
        .prepare("SELECT scope, generation FROM lifecycle_generations")
        .unwrap();
    let generations: std::collections::HashMap<String, u64> = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
        })
        .unwrap()
        .collect::<Result<std::collections::HashMap<String, u64>, _>>()
        .map_err(|_| LifecycleError::Store)?;
    let mut stmt = conn
        .prepare("SELECT scope, state, deadline, fallback FROM lifecycle_scopes")
        .unwrap();
    let scope_rows: Vec<(String, ScopeLifecycle, Option<i64>, Option<String>)> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                match r.get::<_, String>(1)?.as_str() {
                    "closing" => ScopeLifecycle::Closing,
                    "closed" => ScopeLifecycle::Closed,
                    "active" => ScopeLifecycle::Active,
                    other => return Err(unknown_enum("scope state", other)),
                },
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| LifecycleError::Store)?;
    drop(stmt);
    let scopes: std::collections::HashMap<String, ScopeLifecycle> = scope_rows
        .iter()
        .map(|(s, st, _, _)| (s.clone(), *st))
        .collect();
    let deadlines: std::collections::HashMap<String, i64> = scope_rows
        .iter()
        .filter_map(|(s, _, d, _)| d.map(|d| (s.clone(), d)))
        .collect();
    let mut fallbacks: std::collections::HashMap<String, ClosurePolicy> =
        std::collections::HashMap::new();
    for (scope_name, _, _, fallback) in &scope_rows {
        if let Some(f) = fallback {
            let policy = match f.as_str() {
                "cancel" => ClosurePolicy::Cancel,
                "detach" => ClosurePolicy::Detach,
                "transfer" => ClosurePolicy::Transfer,
                "invalidate" => ClosurePolicy::Invalidate,
                "drain" => ClosurePolicy::Drain,
                _other => return Err(LifecycleError::Store),
            };
            fallbacks.insert(scope_name.clone(), policy);
        }
    }
    Ok(SqlTx {
        works,
        attempts,
        generations,
        scopes,
        deadlines,
        fallbacks,
    })
}

fn writeback(conn: &Connection, tx: &SqlTx) -> Result<(), LifecycleError> {
    conn.execute_batch("DELETE FROM lifecycle_work; DELETE FROM lifecycle_attempt; DELETE FROM lifecycle_generations; DELETE FROM lifecycle_scopes")
        .map_err(|_| LifecycleError::Store)?;
    for w in &tx.works {
        let source_key = w
            .source_event
            .as_ref()
            .map(|k| format!("{}\u{1f}{}", k.source, k.event_id));
        conn.execute(
            "INSERT INTO lifecycle_work (work_id, definition_id, definition_version, durability, state,\
             waiting_reason, dependencies, source_key, payload_ref, declaration_generation,\
             ownership_generation, execution_scope, obligation_owner, validity_scope, validity_generation,\
             delegated_module, transfer_successor, transfer_stage, transfer_generation, detached,\
             scheduling_status, scheduling_request_id, scheduling_generation, is_periodic_anchor, next_due_ms,\
             retry_not_before_ms, data_revision, forwarded_from, delegated_operation_id, delegated_claim_token, delegated_worker_id, delegation_decl_gen)\
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32)",
            params![
                w.work_id,
                w.definition_id,
                w.definition_version as i64,
                dur_str(w.durability),
                state_str(w.state),
                wait_str(w.waiting_reason),
                w.dependencies.join(","),
                source_key,
                w.payload_ref,
                w.declaration_generation as i64,
                w.ownership_generation as i64,
                w.execution_scope,
                w.obligation_owner,
                w.validity_scope,
                w.validity_generation as i64,
                w.delegated_module,
                w.transfer.as_ref().map(|t| t.successor_owner.clone()),
                w.transfer.as_ref().map(|t| match t.stage {
                    TransferStage::Prepared => "prepared",
                    TransferStage::Accepted => "accepted",
                }),
                w.transfer.as_ref().map(|t| t.generation as i64).unwrap_or(0),
                w.detached as i64,
                match w.scheduling_status {
                    SchedulingStatus::NotRequested => "not_requested",
                    SchedulingStatus::Requested => "requested",
                    SchedulingStatus::Accepted => "accepted",
                    SchedulingStatus::Rejected => "rejected",
                    SchedulingStatus::Unknown => "unknown",
                    SchedulingStatus::Expired => "expired",
                },
                w.scheduling_request_id,
                w.scheduling_generation as i64,
                w.is_periodic_anchor as i64,
                w.next_due_ms,
                w.retry_not_before_ms,
                w.data_revision as i64,
                w.forwarded_from,
                w.delegated_operation_id,
                w.delegated_claim_token,
                w.delegated_worker_id,
                w.delegation_declaration_generation.map(|g| g as i64),
            ],
        )
        .map_err(|_| LifecycleError::Store)?;
    }
    for a in &tx.attempts {
        conn.execute(
            "INSERT INTO lifecycle_attempt (attempt_id, work_id, executor_id, ownership_generation,\
             state, outcome, claim_expires_at_ms, claim_instance) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                a.attempt_id,
                a.work_id,
                a.executor_id,
                a.ownership_generation as i64,
                att_state_str(a.state),
                a.outcome.map(outcome_str),
                a.claim_expires_at_ms,
                a.claim_instance,
            ],
        )
        .map_err(|_| LifecycleError::Store)?;
    }
    for (scope, generation) in &tx.generations {
        conn.execute(
            "INSERT INTO lifecycle_generations (scope, generation) VALUES (?1,?2)",
            params![scope, *generation as i64],
        )
        .map_err(|_| LifecycleError::Store)?;
    }
    for (scope, state) in &tx.scopes {
        conn.execute(
            "INSERT INTO lifecycle_scopes (scope, state, deadline, fallback) VALUES (?1,?2,?3,?4)",
            params![
                scope,
                match state {
                    ScopeLifecycle::Active => "active",
                    ScopeLifecycle::Closing => "closing",
                    ScopeLifecycle::Closed => "closed",
                },
                tx.deadlines.get(scope).copied(),
                tx.fallbacks.get(scope).map(|f| match f {
                    ClosurePolicy::Cancel => "cancel",
                    ClosurePolicy::Drain => "drain",
                    ClosurePolicy::Detach => "detach",
                    ClosurePolicy::Transfer => "transfer",
                    ClosurePolicy::Invalidate => "invalidate",
                })
            ],
        )
        .map_err(|_| LifecycleError::Store)?;
    }
    Ok(())
}

impl LifecycleStore for SqlStore {
    type Tx = SqlTx;
    fn transact<T, F>(&self, f: F) -> Result<T, LifecycleError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, LifecycleError>,
    {
        let conn = reopen(&self.path);
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|_| LifecycleError::Store)?;
        let mut tx = match load_tx(&conn) {
            Ok(tx) => tx,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        };
        match f(&mut tx) {
            Ok(v) => match writeback(&conn, &tx) {
                Ok(()) => {
                    conn.execute_batch("COMMIT")
                        .map_err(|_| LifecycleError::Store)?;
                    Ok(v)
                }
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    Err(e)
                }
            },
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

// ================= adapter conformance suite =================
//
// One scenario set, run against every LifecycleStore adapter
// (in-memory here via lifecycle_conformance.rs, SQLite via
// lifecycle_sqlite.rs). `fresh_template` must return a handle to a
// NEW isolated backing store per call; coordinators built from
// clones of the returned Arc share that backing store.

fn sample_work(id: &str) -> WorkRecord {
    WorkRecord {
        work_id: id.to_string(),
        definition_id: "task".to_string(),
        definition_version: 1,
        durability: Durability::DurableObligation,
        state: WorkState::Registered,
        waiting_reason: None,
        dependencies: vec![],
        source_event: None,
        payload_ref: "p".to_string(),
        declaration_generation: 0,
        ownership_generation: 0,
        execution_scope: None,
        obligation_owner: "local".to_string(),
        validity_scope: None,
        validity_generation: 0,
        delegated_module: None,
        transfer: None,
        forwarded_from: None,
        detached: false,
        delegated_operation_id: None,
        delegated_claim_token: None,
        delegated_worker_id: None,
        delegation_declaration_generation: None,
        scheduling_status: SchedulingStatus::NotRequested,
        scheduling_request_id: None,
        scheduling_generation: 0,
        is_periodic_anchor: false,
        next_due_ms: 0,
        retry_not_before_ms: None,
        data_revision: 0,
    }
}

pub fn run_conformance_suite<S>(fresh_template: impl Fn() -> Arc<S>)
where
    S: LifecycleStore + Send + Sync + 'static,
{
    // Atomic rollback on closure error + read-your-writes in tx.
    {
        let store = fresh_template();
        let c = coordinator(store.clone());
        let r: Result<(), LifecycleError> = store.transact(|tx| {
            tx.insert_work(&sample_work("ghost"))
                .map_err(|_| LifecycleError::Store)?;
            assert!(
                tx.works().iter().any(|w| w.work_id == "ghost"),
                "read-your-writes inside tx"
            );
            Err(LifecycleError::UnknownDefinition)
        });
        assert!(r.is_err());
        assert!(
            c.inspect_work("ghost").unwrap().value.is_none(),
            "closure error rolled back insert"
        );
    }
    // Generation-checked transitions + work uniqueness.
    {
        let c = coordinator(fresh_template());
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
        assert_eq!(
            c.register_work("task", "w1", None, "p2", None, "local", None),
            Err(LifecycleError::DuplicateWorkId)
        );
        assert!(c.supersede("w1", 0, "p2").is_ok());
        assert_eq!(
            c.supersede("w1", 0, "p3"),
            Err(LifecycleError::StaleGeneration),
            "stale declaration generation rejected"
        );
    }
    // Source-event dedupe (same source) + non-collision (other source).
    {
        let c = coordinator(fresh_template());
        let k = SourceEventKey::new("inbox", "e1");
        let a = c
            .register_work("task", "w1", Some(k.clone()), "p", None, "local", None)
            .unwrap();
        let b = c
            .register_work("task", "w-other", Some(k), "p", None, "local", None)
            .unwrap();
        assert!(a.created && !b.created && a.work_id == b.work_id);
        let other = c
            .register_work(
                "task",
                "w2",
                Some(SourceEventKey::new("other-src", "e1")),
                "p",
                None,
                "local",
                None,
            )
            .unwrap();
        assert!(other.created);
    }
    // Attempt outcome immutability.
    {
        let c = coordinator(fresh_template());
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
        let a = c.claim_attempt("w1", "e1", "att-1", 10_000).unwrap();
        c.finish_attempt(
            "att-1",
            "e1",
            a.ownership_generation,
            AttemptOutcome::Succeeded,
            true,
        )
        .unwrap();
        assert_eq!(
            c.finish_attempt(
                "att-1",
                "e1",
                a.ownership_generation,
                AttemptOutcome::Failed,
                false
            ),
            Err(LifecycleError::OutcomeAlreadyRecorded)
        );
        assert_eq!(
            c.inspect_attempt("att-1").unwrap().value.unwrap().outcome,
            Some(AttemptOutcome::Succeeded)
        );
    }
    // Scope lifecycle + deadline/fallback persistence across coordinators.
    {
        let store = fresh_template();
        let c = coordinator(store.clone());
        c.open_scope("s1").unwrap();
        c.begin_drain("s1", 1234, ClosurePolicy::Cancel).unwrap();
        let c2 = coordinator(store.clone());
        assert_eq!(c2.scope_state("s1").unwrap(), ScopeLifecycle::Closing);
        let (deadline, fallback) = store
            .transact(|tx| Ok((tx.scope_deadline("s1"), tx.scope_fallback("s1"))))
            .unwrap();
        assert_eq!(deadline, Some(1234));
        assert_eq!(fallback, Some(ClosurePolicy::Cancel));
    }
    // Data revision persistence (store level).
    {
        let store = fresh_template();
        store
            .transact(|tx| {
                tx.set_data_revision(7);
                Ok(())
            })
            .unwrap();
        let v: u64 = store.transact(|tx| Ok(tx.data_revision())).unwrap();
        assert_eq!(v, 7);
    }
    // Concurrent claims: exactly one winner (shared coordinator).
    {
        let c = coordinator(fresh_template());
        c.register_work("task", "w1", None, "p", None, "local", None)
            .unwrap();
        let start = Arc::new(Barrier::new(3));
        let results: Vec<Result<AttemptRecord, LifecycleError>> = std::thread::scope(|s| {
            let mut hs = Vec::new();
            for i in 0..2 {
                let c2 = c.clone();
                let start2 = start.clone();
                hs.push(s.spawn(move || {
                    start2.wait();
                    c2.claim_attempt("w1", &format!("exec-{i}"), &format!("att-{i}"), 10_000)
                }));
            }
            start.wait();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
    }
    // Concurrent registration of identical source event: one obligation.
    {
        let store = fresh_template();
        let start = Arc::new(Barrier::new(3));
        let key = SourceEventKey::new("inbox", "race-1");
        let results: Vec<Result<Registration, LifecycleError>> = std::thread::scope(|s| {
            let mut hs = Vec::new();
            for id in ["w-a", "w-b"] {
                let start2 = start.clone();
                let key2 = key.clone();
                let c = coordinator(store.clone());
                hs.push(s.spawn(move || {
                    start2.wait();
                    c.register_work("task", id, Some(key2), "p", None, "local", None)
                }));
            }
            start.wait();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let created = results
            .iter()
            .filter(|r| r.as_ref().map(|x| x.created).unwrap_or(false))
            .count();
        let ids: Vec<String> = results
            .iter()
            .filter_map(|r| r.as_ref().ok().map(|x| x.work_id.clone()))
            .collect();
        assert_eq!(created, 1, "{results:?}");
        assert!(ids.iter().all(|i| i == &ids[0]), "{ids:?}");
    }
}
