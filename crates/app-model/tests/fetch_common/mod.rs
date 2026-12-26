//! WP7 SQLite test adapters for Module 8 (design §§3-4):
//! snapshot transactions mirroring the M7 test-adapter
//! precedent (`tests/common/mod.rs`): `BEGIN IMMEDIATE`, WAL +
//! `synchronous=FULL` + `busy_timeout`, fail-loud loading (any
//! decode error fails the open with no writeback). Test-only:
//! `rusqlite` is a dev-dependency (flag F8).

pub mod codec;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app_model::fetch_orchestration::*;
use app_model::lifecycle::ClosurePolicy;
use codec::*;
use rusqlite::{params, Connection};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn open_conn(path: &str) -> Result<Connection, PlanError> {
    let conn = Connection::open(path).map_err(|_| PlanError::Store)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=5000;",
    )
    .map_err(|_| PlanError::Store)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS plan_records (kind TEXT NOT NULL, ord INTEGER NOT NULL, key TEXT NOT NULL, value BLOB NOT NULL, PRIMARY KEY(kind, key));
         CREATE TABLE IF NOT EXISTS plan_singletons (key TEXT PRIMARY KEY, value BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS blob_chunks (session TEXT NOT NULL, digest TEXT NOT NULL, bytes BLOB NOT NULL, PRIMARY KEY(session, digest));",
    )
    .map_err(|_| PlanError::Store)?;
    Ok(conn)
}

fn identity_key(id: &FetchIdentity) -> String {
    id.registration_id(0).0
}

fn rows(kind: &str, conn: &Connection) -> Result<Vec<(String, Vec<u8>)>, PlanError> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM plan_records WHERE kind = ?1 ORDER BY ord")
        .map_err(|_| PlanError::Store)?;
    let mapped = stmt
        .query_map(params![kind], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|_| PlanError::Store)?;
    let mut out = Vec::new();
    for r in mapped {
        out.push(r.map_err(|_| PlanError::Store)?);
    }
    Ok(out)
}

fn singleton(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>, PlanError> {
    match conn.query_row(
        "SELECT value FROM plan_singletons WHERE key = ?1",
        params![key],
        |row| row.get::<_, Vec<u8>>(0),
    ) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(_) => Err(PlanError::Store),
    }
}

fn decode_all<T>(
    conn: &Connection,
    kind: &str,
    mut f: impl FnMut(&mut R) -> Result<T, ()>,
) -> Result<Vec<T>, PlanError> {
    let mut out = Vec::new();
    for (_key, bytes) in rows(kind, conn)? {
        let mut r = R::new(&bytes);
        let v = f(&mut r).map_err(|_| PlanError::Store)?;
        r.done().map_err(|_| PlanError::Store)?;
        out.push(v);
    }
    Ok(out)
}

fn enc<T>(f: impl Fn(&mut W, &T), v: &T) -> Vec<u8> {
    let mut w = W::new();
    f(&mut w, v);
    w.0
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

fn upsert<T>(entries: &mut Vec<T>, matches: impl Fn(&T) -> bool, entry: T) {
    if let Some(slot) = entries.iter_mut().find(|e| matches(e)) {
        *slot = entry;
    } else {
        entries.push(entry);
    }
}

pub struct SqlitePlanTx {
    state: PlanState,
}

impl PlanTx for SqlitePlanTx {
    fn registrations(&self) -> Vec<RegistrationRecord> { self.state.registrations.clone() }
    fn bootstrap_registrations(&self) -> Vec<BootstrapRegistration> { self.state.bootstrap_registrations.clone() }
    fn graph_edges(&self) -> Vec<(FetchIdentity, FetchIdentity)> {
        self.state.registrations.iter().flat_map(|r| r.depends_on.iter().map(move |dep| (r.identity.clone(), dep.clone()))).collect()
    }
    fn put_registration(&mut self, r: &RegistrationRecord) -> Result<(), ()> { upsert(&mut self.state.registrations, |e| e.identity == r.identity && e.episode_nonce == r.episode_nonce, r.clone()); Ok(()) }
    fn put_bootstrap_registration(&mut self, r: &BootstrapRegistration) -> Result<(), ()> { upsert(&mut self.state.bootstrap_registrations, |e| e.identity == r.identity && e.episode_nonce == r.episode_nonce, r.clone()); Ok(()) }
    fn trigger_states(&self) -> Vec<TriggerState> { self.state.trigger_states.clone() }
    fn put_trigger_state(&mut self, s: &TriggerState) -> Result<(), ()> { upsert(&mut self.state.trigger_states, |e| e.identity == s.identity && e.spec_index == s.spec_index, s.clone()); Ok(()) }
    fn counters(&self) -> BudgetCounters { self.state.counters.clone() }
    fn put_counters(&mut self, c: &BudgetCounters) -> Result<(), ()> { self.state.counters = c.clone(); Ok(()) }
    fn endpoint_declaration(&self) -> Option<EndpointDeclaration> { self.state.endpoint_declaration.clone() }
    fn put_endpoint_declaration(&mut self, d: &EndpointDeclaration) -> Result<(), ()> { self.state.endpoint_declaration = Some(d.clone()); Ok(()) }
    fn restart_elections(&self) -> Vec<(StampClass, RestartElection)> { self.state.restart_elections.clone() }
    fn put_restart_election(&mut self, class: StampClass, e: RestartElection) -> Result<(), ()> { upsert(&mut self.state.restart_elections, |x| x.0 == class, (class, e)); Ok(()) }
    fn scope_close_policies(&self) -> Vec<(String, ClosurePolicy)> { self.state.scope_close_policies.clone() }
    fn put_scope_close_policy(&mut self, scope: &str, p: ClosurePolicy) -> Result<(), ()> { upsert(&mut self.state.scope_close_policies, |x| x.0 == scope, (scope.to_string(), p)); Ok(()) }
    fn sessions(&self) -> Vec<SessionRecord> { self.state.sessions.clone() }
    fn put_session(&mut self, s: &SessionRecord) -> Result<(), ()> { upsert(&mut self.state.sessions, |e| e.session_id == s.session_id, s.clone()); Ok(()) }
    fn tombstones(&self) -> Vec<Tombstone> { self.state.tombstones.clone() }
    fn put_tombstone(&mut self, t: &Tombstone) -> Result<(), ()> { upsert(&mut self.state.tombstones, |e| e.key == t.key, t.clone()); Ok(()) }
    fn remove_tombstone(&mut self, key: &TombstoneKey) -> Result<(), ()> { self.state.tombstones.retain(|e| &e.key != key); Ok(()) }
    fn waiters(&self) -> Vec<WaiterRecord> { self.state.waiters.clone() }
    fn put_waiter(&mut self, w: &WaiterRecord) -> Result<(), ()> { upsert(&mut self.state.waiters, |e| e.waiter_id == w.waiter_id, w.clone()); Ok(()) }
    fn remove_waiter(&mut self, id: &WaiterId) -> Result<(), ()> { self.state.waiters.retain(|e| &e.waiter_id != id); Ok(()) }
    fn works_ledger(&self) -> Vec<WorksLedgerEntry> { self.state.works_ledger.clone() }
    fn put_works_ledger(&mut self, e: &WorksLedgerEntry) -> Result<(), ()> { upsert(&mut self.state.works_ledger, |x| x.work_id == e.work_id, e.clone()); Ok(()) }
    fn clock_epoch_id(&self) -> Option<String> { self.state.clock_epoch_id.clone() }
    fn put_clock_epoch_id(&mut self, id: &str) -> Result<(), ()> { self.state.clock_epoch_id = Some(id.to_string()); Ok(()) }
    fn last_virtual_ms(&self) -> i64 { self.state.last_virtual_ms }
    fn put_last_virtual_ms(&mut self, v: i64) -> Result<(), ()> { self.state.last_virtual_ms = v; Ok(()) }
    fn stamp_records(&self) -> Vec<StampRecord> { self.state.stamp_records.clone() }
    fn put_stamp_record(&mut self, s: &StampRecord) -> Result<(), ()> { upsert(&mut self.state.stamp_records, |e| e.class == s.class && e.id == s.id, s.clone()); Ok(()) }
    fn claim_samples(&self) -> Vec<ClaimSample> { self.state.claim_samples.clone() }
    fn put_claim_sample(&mut self, s: &ClaimSample) -> Result<(), ()> { upsert(&mut self.state.claim_samples, |e| e.attempt_id == s.attempt_id && e.work_id == s.work_id, s.clone()); Ok(()) }
    fn no_mapping_declarations(&self) -> Vec<NoMappingDecl> { self.state.no_mapping_declarations.clone() }
    fn put_no_mapping(&mut self, d: &NoMappingDecl) -> Result<(), ()> { upsert(&mut self.state.no_mapping_declarations, |e| e.scope_string == d.scope_string && e.subset == d.subset, d.clone()); Ok(()) }
    fn violations(&self) -> Vec<ViolationRecord> { self.state.violations.clone() }
    fn put_violation(&mut self, v: &ViolationRecord) -> Result<(), ()> { self.state.violations.push(v.clone()); Ok(()) }
    fn bootstrap_recordings(&self) -> Vec<BootstrapRecording> { self.state.bootstrap_recordings.clone() }
    fn put_bootstrap_recording(&mut self, r: &BootstrapRecording) -> Result<(), ()> { upsert(&mut self.state.bootstrap_recordings, |e| e.registration_id == r.registration_id, r.clone()); Ok(()) }
    fn token_samples(&self) -> Vec<TokenSample> { self.state.token_samples.clone() }
    fn put_token_sample(&mut self, s: &TokenSample) -> Result<(), ()> { upsert(&mut self.state.token_samples, |e| e.identity == s.identity, s.clone()); Ok(()) }
    fn attempt_ledger(&self) -> Vec<AttemptLedgerEntry> { self.state.attempt_ledger.clone() }
    fn put_attempt_ledger(&mut self, e: &AttemptLedgerEntry) -> Result<(), ()> { upsert(&mut self.state.attempt_ledger, |x| x.attempt_id == e.attempt_id, e.clone()); Ok(()) }
    fn claim_owner_epoch(&mut self) -> Result<u64, ()> {
        self.state.owner_epoch = self.state.owner_epoch.checked_add(1).ok_or(())?;
        Ok(self.state.owner_epoch)
    }
    fn owner_epoch(&self) -> u64 { self.state.owner_epoch }
}

fn load_plan_state(conn: &Connection) -> Result<PlanState, PlanError> {
    let mut state = PlanState::default();
    state.registrations = decode_all(conn, "reg", dec_registration)?;
    state.bootstrap_registrations = decode_all(conn, "breg", dec_bootstrap_registration)?;
    state.trigger_states = decode_all(conn, "trigstate", dec_trigger_state)?;
    state.sessions = decode_all(conn, "session", dec_session)?;
    state.tombstones = decode_all(conn, "tombstone", dec_tombstone)?;
    state.waiters = decode_all(conn, "waiter", dec_waiter)?;
    state.works_ledger = decode_all(conn, "works", dec_works_ledger)?;
    state.stamp_records = decode_all(conn, "stamp", dec_stamp_record)?;
    state.claim_samples = decode_all(conn, "claim_sample", dec_claim_sample)?;
    state.no_mapping_declarations = decode_all(conn, "nomapping", dec_no_mapping)?;
    state.violations = decode_all(conn, "violation", dec_violation)?;
    state.bootstrap_recordings = decode_all(conn, "brecording", dec_bootstrap_recording)?;
    state.token_samples = decode_all(conn, "token_sample", dec_token_sample)?;
    state.attempt_ledger = decode_all(conn, "attempt_ledger", dec_attempt_ledger)?;
    state.restart_elections = decode_all(conn, "election", |r| {
        Ok((dec_stamp_class(r)?, dec_restart_election(r)?))
    })?;
    state.scope_close_policies = decode_all(conn, "scope_close", |r| {
        Ok((r.s()?, dec_closure(r)?))
    })?;
    if let Some(bytes) = singleton(conn, "counters")? {
        let mut r = R::new(&bytes);
        state.counters = dec_counters(&mut r).map_err(|_| PlanError::Store)?;
        r.done().map_err(|_| PlanError::Store)?;
    }
    if let Some(bytes) = singleton(conn, "endpoint")? {
        let mut r = R::new(&bytes);
        state.endpoint_declaration = Some(dec_endpoint(&mut r).map_err(|_| PlanError::Store)?);
        r.done().map_err(|_| PlanError::Store)?;
    }
    if let Some(bytes) = singleton(conn, "clock_epoch")? {
        state.clock_epoch_id = Some(String::from_utf8(bytes).map_err(|_| PlanError::Store)?);
    }
    if let Some(bytes) = singleton(conn, "last_virtual")? {
        let mut r = R::new(&bytes);
        state.last_virtual_ms = r.i64().map_err(|_| PlanError::Store)?;
    }
    if let Some(bytes) = singleton(conn, "owner_epoch")? {
        let mut r = R::new(&bytes);
        state.owner_epoch = r.u64().map_err(|_| PlanError::Store)?;
    }
    Ok(state)
}

pub struct SqlitePlanStore {
    conn: Mutex<Connection>,
    state: Arc<Mutex<PlanState>>,
    gate: Mutex<()>,
}

impl SqlitePlanStore {
    pub fn open(path: &str) -> Result<Self, PlanError> {
        let conn = open_conn(path)?;
        let mut state = PlanState::default();
        state.registrations = decode_all(&conn, "reg", dec_registration)?;
        state.bootstrap_registrations = decode_all(&conn, "breg", dec_bootstrap_registration)?;
        state.trigger_states = decode_all(&conn, "trigstate", dec_trigger_state)?;
        state.sessions = decode_all(&conn, "session", dec_session)?;
        state.tombstones = decode_all(&conn, "tombstone", dec_tombstone)?;
        state.waiters = decode_all(&conn, "waiter", dec_waiter)?;
        state.works_ledger = decode_all(&conn, "works", dec_works_ledger)?;
        state.stamp_records = decode_all(&conn, "stamp", dec_stamp_record)?;
        state.claim_samples = decode_all(&conn, "claim_sample", dec_claim_sample)?;
        state.no_mapping_declarations = decode_all(&conn, "nomapping", dec_no_mapping)?;
        state.violations = decode_all(&conn, "violation", dec_violation)?;
        state.bootstrap_recordings = decode_all(&conn, "brecording", dec_bootstrap_recording)?;
        state.token_samples = decode_all(&conn, "token_sample", dec_token_sample)?;
        state.attempt_ledger = decode_all(&conn, "attempt_ledger", dec_attempt_ledger)?;
        state.restart_elections = decode_all(&conn, "election", |r| {
            Ok((dec_stamp_class(r)?, dec_restart_election(r)?))
        })?;
        state.scope_close_policies = decode_all(&conn, "scope_close", |r| {
            Ok((r.s()?, dec_closure(r)?))
        })?;
        if let Some(bytes) = singleton(&conn, "counters")? {
            let mut r = R::new(&bytes);
            state.counters = dec_counters(&mut r).map_err(|_| PlanError::Store)?;
            r.done().map_err(|_| PlanError::Store)?;
        }
        if let Some(bytes) = singleton(&conn, "endpoint")? {
            let mut r = R::new(&bytes);
            state.endpoint_declaration = Some(dec_endpoint(&mut r).map_err(|_| PlanError::Store)?);
            r.done().map_err(|_| PlanError::Store)?;
        }
        if let Some(bytes) = singleton(&conn, "clock_epoch")? {
            state.clock_epoch_id = Some(String::from_utf8(bytes).map_err(|_| PlanError::Store)?);
        }
        if let Some(bytes) = singleton(&conn, "last_virtual")? {
            let mut r = R::new(&bytes);
            state.last_virtual_ms = r.i64().map_err(|_| PlanError::Store)?;
        }
        if let Some(bytes) = singleton(&conn, "owner_epoch")? {
            let mut r = R::new(&bytes);
            state.owner_epoch = r.u64().map_err(|_| PlanError::Store)?;
        }
        Ok(SqlitePlanStore {
            conn: Mutex::new(conn),
            state: Arc::new(Mutex::new(state)),
            gate: Mutex::new(()),
        })
    }

    fn writeback(&self, state: &PlanState) -> Result<(), PlanError> {
        let mut conn = lock(&self.conn);
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| PlanError::Store)?;
        tx.execute("DELETE FROM plan_records", [])
            .map_err(|_| PlanError::Store)?;
        let mut ord = 0i64;
        let mut put = |kind: &str, key: &str, bytes: Vec<u8>| -> Result<(), PlanError> {
            ord += 1;
            tx.execute(
                "INSERT INTO plan_records (kind, ord, key, value) VALUES (?1, ?2, ?3, ?4)",
                params![kind, ord, key, bytes],
            )
            .map_err(|_| PlanError::Store)?;
            Ok(())
        };
        for x in &state.registrations {
            put("reg", &x.identity.registration_id(x.episode_nonce).0, enc(enc_registration, x))?;
        }
        for x in &state.bootstrap_registrations {
            put("breg", &x.identity.registration_id(x.episode_nonce).0, enc(enc_bootstrap_registration, x))?;
        }
        for x in &state.trigger_states {
            put("trigstate", &format!("{}#{}", identity_key(&x.identity), x.spec_index), enc(enc_trigger_state, x))?;
        }
        for x in &state.sessions {
            put("session", &x.session_id, enc(enc_session, x))?;
        }
        for x in &state.tombstones {
            let key = match &x.key {
                TombstoneKey::RegistrationId(id) => format!("R:{}", id.0),
                TombstoneKey::WorkId(id) => format!("W:{id}"),
            };
            put("tombstone", &key, enc(enc_tombstone, x))?;
        }
        for x in &state.waiters {
            put("waiter", &x.waiter_id.0, enc(enc_waiter, x))?;
        }
        for x in &state.works_ledger {
            put("works", &x.work_id, enc(enc_works_ledger, x))?;
        }
        for x in &state.stamp_records {
            put("stamp", &format!("{:?}:{}", x.class, x.id), enc(enc_stamp_record, x))?;
        }
        for x in &state.claim_samples {
            put("claim_sample", &x.attempt_id, enc(enc_claim_sample, x))?;
        }
        for x in &state.no_mapping_declarations {
            put("nomapping", &format!("{}#{}", x.scope_string, x.subset), enc(enc_no_mapping, x))?;
        }
        for (i, x) in state.violations.iter().enumerate() {
            put("violation", &format!("v{i}"), enc(enc_violation, x))?;
        }
        for x in &state.bootstrap_recordings {
            put("brecording", &x.registration_id, enc(enc_bootstrap_recording, x))?;
        }
        for x in &state.token_samples {
            put("token_sample", &identity_key(&x.identity), enc(enc_token_sample, x))?;
        }
        for x in &state.attempt_ledger {
            put("attempt_ledger", &x.attempt_id, enc(enc_attempt_ledger, x))?;
        }
        for (c, e) in &state.restart_elections {
            let mut w = W::new();
            enc_stamp_class(&mut w, *c);
            enc_restart_election(&mut w, *e);
            put("election", &format!("{:?}", c), w.0)?;
        }
        for (scope, pol) in &state.scope_close_policies {
            let mut w = W::new();
            w.s(scope);
            enc_closure(&mut w, *pol);
            put("scope_close", scope, w.0)?;
        }
        tx.execute("DELETE FROM plan_singletons", [])
            .map_err(|_| PlanError::Store)?;
        let mut put_single = |key: &str, bytes: Vec<u8>| -> Result<(), PlanError> {
            tx.execute(
                "INSERT INTO plan_singletons (key, value) VALUES (?1, ?2)",
                params![key, bytes],
            )
            .map_err(|_| PlanError::Store)?;
            Ok(())
        };
        put_single("counters", enc(enc_counters, &state.counters))?;
        if let Some(e) = &state.endpoint_declaration {
            put_single("endpoint", enc(enc_endpoint, e))?;
        }
        if let Some(id) = &state.clock_epoch_id {
            put_single("clock_epoch", id.as_bytes().to_vec())?;
        }
        {
            let mut w = W::new();
            w.i64(state.last_virtual_ms);
            put_single("last_virtual", w.0)?;
        }
        {
            let mut w = W::new();
            w.u64(state.owner_epoch);
            put_single("owner_epoch", w.0)?;
        }
        tx.commit().map_err(|_| PlanError::Store)?;
        Ok(())
    }
}

impl PlanStore for SqlitePlanStore {
    type Tx = SqlitePlanTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>,
    {
        // Reload from the database at transaction start so two
        // store objects (two connections) on one file see each
        // other's committed writes (owner-epoch race leg); the
        // gate serializes this object's transactions.
        let _gate = lock(&self.gate);
        let loaded = load_plan_state(&lock(&self.conn))?;
        let mut tx = SqlitePlanTx { state: loaded };
        let result = f(&mut tx);
        match result {
            Ok(v) => {
                self.writeback(&tx.state)?;
                *lock(&self.state) = tx.state;
                Ok(v)
            }
            Err(e) => Err(e),
        }
    }
}

pub struct SqliteBlobTx {
    chunks: BTreeMap<(String, String), Vec<u8>>,
}

impl BlobTx for SqliteBlobTx {
    fn get_chunk(&self, session_id: &str, digest: &str) -> Option<Vec<u8>> {
        self.chunks.get(&(session_id.to_string(), digest.to_string())).cloned()
    }
    fn put_chunk(&mut self, session_id: &str, digest: &str, bytes: &[u8]) -> Result<(), ()> {
        self.chunks.insert((session_id.to_string(), digest.to_string()), bytes.to_vec());
        Ok(())
    }
    fn delete_chunk(&mut self, session_id: &str, digest: &str) -> Result<(), ()> {
        self.chunks.remove(&(session_id.to_string(), digest.to_string()));
        Ok(())
    }
    fn chunk_keys(&self) -> Vec<(String, String)> {
        self.chunks.keys().cloned().collect()
    }
}

pub struct SqliteBlobStore {
    conn: Mutex<Connection>,
    chunks: Arc<Mutex<BTreeMap<(String, String), Vec<u8>>>>,
}

impl SqliteBlobStore {
    pub fn open(path: &str) -> Result<Self, PlanError> {
        let conn = open_conn(path)?;
        let mut chunks = BTreeMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT session, digest, bytes FROM blob_chunks ORDER BY session, digest")
                .map_err(|_| PlanError::Store)?;
            let mapped = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                    ))
                })
                .map_err(|_| PlanError::Store)?;
            for r in mapped {
                let (sid, digest, bytes) = r.map_err(|_| PlanError::Store)?;
                chunks.insert((sid, digest), bytes);
            }
        }
        Ok(SqliteBlobStore {
            conn: Mutex::new(conn),
            chunks: Arc::new(Mutex::new(chunks)),
        })
    }

    fn writeback(&self, chunks: &BTreeMap<(String, String), Vec<u8>>) -> Result<(), PlanError> {
        let mut conn = lock(&self.conn);
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| PlanError::Store)?;
        tx.execute("DELETE FROM blob_chunks", [])
            .map_err(|_| PlanError::Store)?;
        for ((sid, digest), bytes) in chunks {
            tx.execute(
                "INSERT INTO blob_chunks (session, digest, bytes) VALUES (?1, ?2, ?3)",
                params![sid, digest, bytes],
            )
            .map_err(|_| PlanError::Store)?;
        }
        tx.commit().map_err(|_| PlanError::Store)?;
        Ok(())
    }
}

impl BlobStore for SqliteBlobStore {
    type Tx = SqliteBlobTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>,
    {
        // Reload at start (two-connection visibility), as the
        // plan store above.
        let loaded = {
            let conn = lock(&self.conn);
            let mut stmt = conn
                .prepare("SELECT session, digest, bytes FROM blob_chunks ORDER BY session, digest")
                .map_err(|_| PlanError::Store)?;
            let mapped = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                    ))
                })
                .map_err(|_| PlanError::Store)?;
            let mut chunks = BTreeMap::new();
            for r in mapped {
                let (sid, digest, bytes) = r.map_err(|_| PlanError::Store)?;
                chunks.insert((sid, digest), bytes);
            }
            chunks
        };
        let mut tx = SqliteBlobTx { chunks: loaded };
        match f(&mut tx) {
            Ok(v) => {
                self.writeback(&tx.chunks)?;
                *lock(&self.chunks) = tx.chunks;
                Ok(v)
            }
            Err(e) => Err(e),
        }
    }
}
