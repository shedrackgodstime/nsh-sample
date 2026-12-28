//! WP7: SQLite plan/blob store conformance (design §3/§4):
//! round-trip persistence, rollback on closure error, reopen,
//! owner-epoch monotonicity, malformed-row fail-loud, and a
//! planner registration surviving reopen.

mod common;
mod fetch_common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use app_model::composition::ScopeHandle;
use app_model::fetch_orchestration::*;
use app_model::lifecycle::{LifecycleCoordinator, LifecycleStore, WorkState};
use app_model::lifecycle::LifecycleTx as _;
use app_model::query::{ChangeBus, ObservableQuery, QueryManager};
use fetch_common::{SqliteBlobStore, SqlitePlanStore};

fn identity() -> FetchIdentity {
    FetchIdentity {
        scope: ScopeIdentity::Handle {
            namespace: "scope-a".to_string(),
        },
        data_key: "k1".to_string(),
        freshness: FreshnessClass("fresh".to_string()),
    }
}

fn registration(id: &FetchIdentity) -> RegistrationRecord {
    let mut definition = common::definition();
    definition.require_completion_evidence = true;
    RegistrationRecord {
        identity: id.clone(),
        shape: ExecutionShape::Ordinary,
        definition,
        triggers: vec![],
        depends_on: vec![],
        episode_nonce: 1,
        seq: 1,
        declared_class: FetchClass::Foreground,
        entitlement: EntitlementBinding::NoMappingDeclared,
        stamp_family: None,
        executor_id: None,
        restamp_on_rotate: false,
        finisher: FinisherKind::Planner,
        episode_policy: EpisodePolicy {
            max_attempts: 3,
            uncertain_disposition: UncertainDisposition::RecoverSafeRetry,
            redrive_b_on_failure: false,
            periodic_refire_episode: PeriodicEpisodeRule::NewEpisodePerRefire,
            backoff_initial_ms: 100,
            backoff_max_ms: 1000,
        },
        critical_deadline_ms: None,
        episode_terminal: false,
    }
}

#[test]
fn sqlite_plan_store_roundtrip_and_reopen() {
    let path = common::temp_db("fetch_plan_roundtrip");
    let id = identity();
    let reg = registration(&id);
    {
        let store = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
        store
            .transact(|tx| {
                tx.put_registration(&reg).map_err(|_| PlanError::Store)?;
                let mut counters = tx.counters();
                counters.slots_in_use[1] = 1;
                counters.episode_plan_count.push((
                    EpisodeKey {
                        identity: id.clone(),
                        nonce: 1,
                    },
                    2,
                ));
                tx.put_counters(&counters).map_err(|_| PlanError::Store)?;
                tx.put_tombstone(&Tombstone {
                    key: TombstoneKey::WorkId("w1".to_string()),
                    reason: CancelReason::Supersede,
                    recorded_at_virtual_ms: 42,
                })
                .map_err(|_| PlanError::Store)?;
                tx.put_violation(&ViolationRecord {
                    kind: ViolationKind::ForeignClaim,
                    identity: Some(id.clone()),
                    detail: "att-1".to_string(),
                    recorded_at_virtual_ms: 7,
                })
                .map_err(|_| PlanError::Store)?;
                tx.put_token_sample(&TokenSample {
                    identity: id.clone(),
                    token: 9,
                    sampled_at_virtual_ms: 3,
                })
                .map_err(|_| PlanError::Store)?;
                Ok::<(), PlanError>(())
            })
            .unwrap();
    }
    let store = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let (regs, counters, tombstones, violations, samples) = store
        .transact(|tx| {
            Ok((
                tx.registrations(),
                tx.counters(),
                tx.tombstones(),
                tx.violations(),
                tx.token_samples(),
            ))
        })
        .unwrap();
    assert_eq!(regs, vec![reg]);
    assert_eq!(counters.slots_in_use[1], 1);
    assert_eq!(counters.episode_plan_count.len(), 1);
    assert_eq!(tombstones.len(), 1);
    assert_eq!(violations.len(), 1);
    assert_eq!(samples[0].token, 9);
    common::cleanup(&path);
}

#[test]
fn sqlite_plan_store_rollback_on_error_no_writeback() {
    let path = common::temp_db("fetch_plan_rollback");
    let id = identity();
    let store = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let result: Result<(), PlanError> = store.transact(|tx| {
        tx.put_registration(&registration(&id))
            .map_err(|_| PlanError::Store)?;
        Err(PlanError::Store)
    });
    assert!(result.is_err());
    let reopened = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let regs = reopened.transact(|tx| Ok(tx.registrations())).unwrap();
    assert!(regs.is_empty(), "rolled-back write must not persist");
    common::cleanup(&path);
}

#[test]
fn sqlite_owner_epoch_mints_monotonically_across_reopen() {
    let path = common::temp_db("fetch_plan_owner");
    let first = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let (a, b) = first
        .transact(|tx| Ok((tx.claim_owner_epoch().map_err(|_| PlanError::Store)?, tx.claim_owner_epoch().map_err(|_| PlanError::Store)?)))
        .unwrap();
    assert_eq!((a, b), (1, 2));
    let reopened = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let c = reopened
        .transact(|tx| tx.claim_owner_epoch().map_err(|_| PlanError::Store))
        .unwrap();
    assert_eq!(c, 3, "owner epoch survives reopen, never re-mints");
    common::cleanup(&path);
}

#[test]
fn sqlite_malformed_row_fails_loud_no_writeback() {
    let path = common::temp_db("fetch_plan_malformed");
    {
        let store = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
        store
            .transact(|tx| {
                tx.put_registration(&registration(&identity()))
                    .map_err(|_| PlanError::Store)
            })
            .unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "INSERT INTO plan_records (kind, ord, key, value) VALUES ('reg', 99, 'garbage', X'DEADBEEF')",
            [],
        )
        .unwrap();
    }
    let opened = SqlitePlanStore::open(path.to_str().unwrap());
    assert!(
        opened.is_err(),
        "malformed persisted row must fail loud at open, never silently drop"
    );
    common::cleanup(&path);
}

#[test]
fn sqlite_blob_store_roundtrip_and_rollback() {
    let path = common::temp_db("fetch_blob_roundtrip");
    {
        let blob = SqliteBlobStore::open(path.to_str().unwrap()).unwrap();
        blob.transact(|tx| {
            tx.put_chunk("s1", "d1", b"abc").map_err(|_| PlanError::Store)?;
            Ok::<(), PlanError>(())
        })
        .unwrap();
        let rolled: Result<(), PlanError> = blob.transact(|tx| {
            tx.put_chunk("s1", "d2", b"xyz").map_err(|_| PlanError::Store)?;
            Err(PlanError::Store)
        });
        assert!(rolled.is_err());
    }
    let blob = SqliteBlobStore::open(path.to_str().unwrap()).unwrap();
    let (chunk, keys) = blob
        .transact(|tx| Ok((tx.get_chunk("s1", "d1"), tx.chunk_keys())))
        .unwrap();
    assert_eq!(chunk.as_deref(), Some(b"abc".as_slice()));
    assert_eq!(keys, vec![("s1".to_string(), "d1".to_string())], "rolled-back chunk absent");
    common::cleanup(&path);
}

struct FixedClock;
impl Clock for FixedClock {
    fn monotonic_ms(&self) -> i64 {
        0
    }
    fn wall_ms(&self) -> i64 {
        0
    }
}

#[test]
fn planner_registration_survives_sqlite_reopen() {
    let path = common::temp_db("fetch_planner_reopen");
    let id = identity();
    {
        let plan = Arc::new(SqlitePlanStore::open(path.to_str().unwrap()).unwrap());
        let life = Arc::new(common::MemStore::default());
        let coord = Arc::new(LifecycleCoordinator::new(life.clone()));
        coord.runtime_started();
        let config = PlannerConfig {
            engagement: EngagementConfig {
                expire_interval_ms: 50,
                min_arm_lease_ms: 100,
                token_poll_interval_ms: 100,
                anchor_enumeration_interval_ms: 100,
                orphan_scan_interval_ms: 100,
                finish_observation_interval_ms: 100,
                arm_lease_ms: [100; 4],
                arm_policy: ArmPolicy {
                    max_arms_per_turn: 4,
                    max_bytes_per_turn: 1 << 20,
                },
            },
            budget: BudgetDecl {
                global_cap: 10,
                per_class_caps: [None; 4],
                reserved_floors: ReservedFloors {
                    critical: 1,
                    foreground: 1,
                },
                bulk_floor: Floor::Slot(1),
                background_floor: Floor::ByteShare(1024),
                small_fetch_allowance: Allowance {
                    bytes_per_window: 4096,
                    window_ms: 1000,
                },
                buckets: [BucketParams {
                    capacity: 100,
                    refill_per_ms: 1.0,
                }; 4],
                bootstrap_b_charges: vec![],
                probe_cost_bound: ProbeCost {
                    max_probe_calls_per_turn: 0,
                    cost_units_per_call: 0,
                },
                max_wait_ms: [None; 4],
                max_attempts_by_class: [None; 4],
                backoff_ms_by_class: [100; 4],
                backoff_max_ms_by_class: [1000; 4],
            },
            clock: Arc::new(FixedClock),
            load_executor: None,
            transfer_executor: None,
            query_probes: vec![],
            entitlement_probe: None,
            handle_currency: None,
            signal_probe: None,
            declared_local_baseline: vec![],
            scope_invalidater: None,
            clock_decl: ClockDecl {
                initial_virtual_origin_ms: 0,
                elections: vec![],
            },
            blob_store: None,
            host_finisher: None,
            fetch_policy: None,
        };
        let planner = Planner::new(coord.clone(), plan.clone(), life.clone(), config).expect("planner");
        planner.register(registration(&id)).unwrap();
        planner.engage(None).unwrap();
        let _ = life.transact(|tx| Ok::<_, app_model::lifecycle::LifecycleError>(()));
    }
    let reopened = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let regs = reopened.transact(|tx| Ok(tx.registrations())).unwrap();
    assert_eq!(regs.len(), 1, "planner registration persisted in SQLite");
    assert_eq!(regs[0].identity, id);
    common::cleanup(&path);
}

// ---- planner end-to-end over the SQLite adapters (audit §11) ----
//
// The in-crate suite drives the planner over the in-memory
// stores; these legs drive the *same* planner (real
// `ObservableQueryProbe`, real query load, bulk chunk commits
// through a SQLite-backed `BlobStoreDyn`) over the SQLite plan
// and blob stores, and assert the durable records survive
// reopen. Limitation (stated, not hidden): the SQLite test
// adapters reload whole state at each transaction start and
// write back the whole snapshot under a per-object gate, so
// two-connection races across objects are last-writer-wins at
// the adapter level — the owner-epoch fence (durable check in
// the writing transaction) is what refuses the zombie planner,
// which the two-connection test below discriminates.

fn q_lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct ZeroCurrency;
impl HandleCurrencyProbe for ZeroCurrency {
    fn publication_allowed(&self, _handle: &ScopeHandle) -> bool {
        true
    }
    fn durable_generation(&self, _handle: &ScopeHandle) -> u64 {
        0
    }
    fn owner_epoch(&self, _handle: &ScopeHandle) -> u64 {
        1
    }
    fn namespace(&self, handle: &ScopeHandle) -> String {
        handle.namespace().to_string()
    }
    fn durable_generation_for(&self, _namespace: &str) -> Option<u64> {
        Some(0)
    }
    fn owner_epoch_for(&self, _namespace: &str) -> Option<u64> {
        Some(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RealKey {
    A,
}

struct MapSource {
    values: Mutex<HashMap<&'static str, String>>,
}

impl MapSource {
    fn new() -> Self {
        MapSource {
            values: Mutex::new(HashMap::new()),
        }
    }
}

struct StrQuery {
    key_name: &'static str,
}

impl app_model::query::Query<MapSource, RealKey> for StrQuery {
    type Output = String;
    fn dependencies(&self) -> Vec<RealKey> {
        vec![RealKey::A]
    }
    fn execute(&self, source: &MapSource) -> Result<Option<String>, String> {
        Ok(q_lock(&source.values).get(self.key_name).cloned())
    }
}

struct RealLoadExecutor {
    manager: Arc<QueryManager<MapSource, RealKey>>,
    query: Arc<ObservableQuery<String>>,
}

impl LoadExecutor for RealLoadExecutor {
    fn executor_id(&self) -> &str {
        "load-1"
    }
    fn run_load(&self, _ctx: &ArmContext) -> ExecutorOutcome {
        self.manager.load(self.query.as_ref());
        ExecutorOutcome::Loaded
    }
    fn request_cancel(&self, _arm: &ArmRef) {}
}

fn sqlite_planner_config(
    load: Option<Arc<dyn LoadExecutor>>,
    transfer: Option<Arc<dyn TransferExecutor>>,
    probes: Vec<(FetchIdentity, Arc<dyn QueryProbe>)>,
    blob: Option<Arc<dyn BlobStoreDyn>>,
) -> PlannerConfig {
    PlannerConfig {
        engagement: EngagementConfig {
            expire_interval_ms: 50,
            min_arm_lease_ms: 100,
            token_poll_interval_ms: 100,
            anchor_enumeration_interval_ms: 100,
            orphan_scan_interval_ms: 100,
            finish_observation_interval_ms: 100,
            arm_lease_ms: [100; 4],
            arm_policy: ArmPolicy {
                max_arms_per_turn: 4,
                max_bytes_per_turn: 1 << 20,
            },
        },
        budget: BudgetDecl {
            global_cap: 10,
            per_class_caps: [None; 4],
            reserved_floors: ReservedFloors {
                critical: 1,
                foreground: 1,
            },
            bulk_floor: Floor::Slot(1),
            background_floor: Floor::ByteShare(1024),
            small_fetch_allowance: Allowance {
                bytes_per_window: 4096,
                window_ms: 1000,
            },
            buckets: [BucketParams {
                capacity: 100,
                refill_per_ms: 1.0,
            }; 4],
            bootstrap_b_charges: vec![],
            probe_cost_bound: ProbeCost {
                max_probe_calls_per_turn: 0,
                cost_units_per_call: 0,
            },
            max_wait_ms: [None; 4],
            max_attempts_by_class: [None; 4],
            backoff_ms_by_class: [100; 4],
            backoff_max_ms_by_class: [1000; 4],
        },
        clock: Arc::new(FixedClock),
        load_executor: load,
        transfer_executor: transfer,
        query_probes: probes,
        entitlement_probe: None,
        handle_currency: Some(Arc::new(ZeroCurrency) as Arc<dyn HandleCurrencyProbe>),
        signal_probe: None,
        declared_local_baseline: vec![],
        scope_invalidater: None,
        clock_decl: ClockDecl {
            initial_virtual_origin_ms: 0,
            elections: vec![],
        },
        blob_store: blob,
        host_finisher: None,
        fetch_policy: None,
    }
}

fn manual_trigger() -> TriggerSpec {
    TriggerSpec {
        kind: TriggerKind::Manual,
        gates: vec![],
        ttl_ms: None,
        latch_once: false,
    }
}

#[test]
fn planner_end_to_end_over_sqlite_real_query() {
    let path = common::temp_db("fetch_planner_e2e");
    let blob_path = common::temp_db("fetch_planner_e2e_blob");
    let id = identity();
    let work_id;
    {
        let plan = Arc::new(SqlitePlanStore::open(path.to_str().unwrap()).unwrap());
        let blob = Arc::new(SqliteBlobStore::open(blob_path.to_str().unwrap()).unwrap());
        let life = Arc::new(common::MemStore::default());
        let coord = Arc::new(LifecycleCoordinator::new(life.clone()));
        coord.runtime_started();
        let source = Arc::new(MapSource::new());
        q_lock(&source.values).insert("present", "hello".to_string());
        let bus = ChangeBus::<RealKey>::new();
        let manager = Arc::new(QueryManager::new(source.clone(), bus));
        let query = Arc::new(manager.observe(StrQuery { key_name: "present" }));
        let probe: Arc<dyn QueryProbe> =
            Arc::new(ObservableQueryProbe::new((*query).clone()));
        let executor = Arc::new(RealLoadExecutor {
            manager: manager.clone(),
            query: query.clone(),
        });
        let blob_dyn: Arc<dyn BlobStoreDyn> = blob.clone();
        let config = sqlite_planner_config(
            Some(executor as Arc<dyn LoadExecutor>),
            None,
            vec![(id.clone(), probe)],
            Some(blob_dyn),
        );
        let planner = Planner::new(coord.clone(), plan.clone(), life.clone(), config).unwrap();
        let mut reg = registration(&id);
        reg.triggers = vec![manual_trigger()];
        planner.register(reg).unwrap();
        planner.engage(None).unwrap();
        let nonce = plan
            .transact(|tx| Ok(tx.registrations()[0].episode_nonce))
            .unwrap();
        work_id = deterministic_work_id(&id, nonce);
        assert!(planner.notify_trigger(&id, &TriggerKind::Manual).unwrap());
        planner.turn().unwrap();
        assert_eq!(
            coord.inspect_work(&work_id).unwrap().value.expect("work").state,
            WorkState::ResolvedCompleted,
            "real query load over SQLite plan store satisfies the finisher"
        );
        assert_eq!(query.snapshot().data.as_deref(), Some("hello"));
    }
    // Durable planner records survive reopen.
    let reopened = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let (regs, counters, works, attempts, samples) = reopened
        .transact(|tx| {
            Ok((
                tx.registrations(),
                tx.counters(),
                tx.works_ledger(),
                tx.attempt_ledger(),
                tx.claim_samples(),
            ))
        })
        .unwrap();
    assert_eq!(regs.len(), 1);
    assert!(regs[0].episode_terminal, "completion marked terminal durably");
    assert_eq!(counters.slots_in_use, [0; 4], "slot released at finish");
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].work_id, work_id);
    assert!(attempts.iter().any(|a| a.consumed), "attempt outcome ledgered");
    assert_eq!(samples.len(), 1, "claim sample durable");
    common::cleanup(&path);
    common::cleanup(&blob_path);
}

struct SqliteBulkExecutor {
    manifest: Manifest,
}

impl TransferExecutor for SqliteBulkExecutor {
    fn executor_id(&self) -> &str {
        "xfer-1"
    }
    fn fetch_manifest(&self, _endpoint: &str, _target: &TargetId) -> Result<Manifest, PlanError> {
        Ok(self.manifest.clone())
    }
    fn run_arm(&self, ctx: &ArmContext) -> ExecutorOutcome {
        let session_id = ctx.session_id.clone().expect("bulk session");
        let mut cumulative = 0u64;
        for chunk in &self.manifest.chunks {
            cumulative += chunk.len;
            let commit = ChunkCommit {
                session_id: session_id.clone(),
                attempt_gen: ctx.arm.ownership_generation,
                session_gen: ctx.session_generation,
                digest: chunk.digest.clone(),
                bytes: vec![7u8; chunk.len as usize],
                cumulative_bytes: cumulative,
                seq: chunk.index,
            };
            let _ = (ctx.commit)(commit.clone());
            let _ = (ctx.commit)(commit);
        }
        ExecutorOutcome::Loaded
    }
    fn request_cancel(&self, _arm: &ArmRef) {}
}

#[test]
fn planner_bulk_end_to_end_over_sqlite_blob() {
    use app_model::fetch_orchestration::blob::BlobTx as _;
    let path = common::temp_db("fetch_planner_bulk");
    let blob_path = common::temp_db("fetch_planner_bulk_blob");
    let id = identity();
    let session_id;
    {
        let plan = Arc::new(SqlitePlanStore::open(path.to_str().unwrap()).unwrap());
        let blob = Arc::new(SqliteBlobStore::open(blob_path.to_str().unwrap()).unwrap());
        let life = Arc::new(common::MemStore::default());
        let coord = Arc::new(LifecycleCoordinator::new(life.clone()));
        coord.runtime_started();
        let manifest = Manifest {
            chunks: vec![
                ChunkMeta {
                    index: 0,
                    digest: "d0".to_string(),
                    len: 3,
                },
                ChunkMeta {
                    index: 1,
                    digest: "d1".to_string(),
                    len: 4,
                },
            ],
            total_size: 7,
            target_id: TargetId("t1".to_string()),
            binding: ManifestBinding {
                scope_string: "scope-a".to_string(),
                revision: 1,
            },
        };
        let executor = Arc::new(SqliteBulkExecutor { manifest });
        let query = ObservableQuery::<String>::new();
        let probe: Arc<dyn QueryProbe> = Arc::new(ObservableQueryProbe::new(query));
        let blob_dyn: Arc<dyn BlobStoreDyn> = blob.clone();
        let config = sqlite_planner_config(
            None,
            Some(executor as Arc<dyn TransferExecutor>),
            vec![(id.clone(), probe)],
            Some(blob_dyn),
        );
        let planner = Planner::new(coord.clone(), plan.clone(), life.clone(), config).unwrap();
        let mut reg = registration(&id);
        reg.declared_class = FetchClass::Bulk;
        reg.triggers = vec![manual_trigger()];
        planner.register(reg).unwrap();
        planner.engage(None).unwrap();
        let nonce = plan
            .transact(|tx| Ok(tx.registrations()[0].episode_nonce))
            .unwrap();
        let reg_id = id.registration_id(nonce);
        session_id = planner.create_session(&reg_id, &TargetId("t1".to_string())).unwrap();
        assert!(planner.notify_trigger(&id, &TriggerKind::Manual).unwrap());
        planner.turn().unwrap();
        let sessions = plan.transact(|tx| Ok(tx.sessions())).unwrap();
        let session = sessions.iter().find(|s| s.session_id == session_id).unwrap();
        assert_eq!(session.state, SessionState::Complete);
        assert_eq!(session.committed_chunks.len(), 2);
        let keys = blob.transact(|tx| Ok(tx.chunk_keys())).unwrap();
        assert_eq!(keys.len(), 2, "chunks in the SQLite blob store (dup deduped)");
    }
    let reopened_plan = SqlitePlanStore::open(path.to_str().unwrap()).unwrap();
    let sessions = reopened_plan.transact(|tx| Ok(tx.sessions())).unwrap();
    let session = sessions.iter().find(|s| s.session_id == session_id).unwrap();
    assert_eq!(session.state, SessionState::Complete, "session survives reopen");
    let reopened_blob = SqliteBlobStore::open(blob_path.to_str().unwrap()).unwrap();
    let keys = reopened_blob.transact(|tx| Ok(tx.chunk_keys())).unwrap();
    assert_eq!(keys.len(), 2, "blob chunks survive reopen");
    common::cleanup(&path);
    common::cleanup(&blob_path);
}

#[test]
fn sqlite_two_connection_owner_epoch_fences_zombie_planner() {
    let path = common::temp_db("fetch_planner_twolconn");
    let id = identity();
    let plan1 = Arc::new(SqlitePlanStore::open(path.to_str().unwrap()).unwrap());
    let life1 = Arc::new(common::MemStore::default());
    let coord1 = Arc::new(LifecycleCoordinator::new(life1.clone()));
    coord1.runtime_started();
    let planner1 = Planner::new(
        coord1.clone(),
        plan1.clone(),
        life1.clone(),
        sqlite_planner_config(None, None, vec![], None),
    )
    .unwrap();
    planner1.engage(None).unwrap();
    // Second planner over a second connection to the same file
    // engages, advancing the durable owner epoch.
    let plan2 = Arc::new(SqlitePlanStore::open(path.to_str().unwrap()).unwrap());
    let life2 = Arc::new(common::MemStore::default());
    let coord2 = Arc::new(LifecycleCoordinator::new(life2.clone()));
    coord2.runtime_started();
    let planner2 = Planner::new(
        coord2.clone(),
        plan2.clone(),
        life2.clone(),
        sqlite_planner_config(None, None, vec![], None),
    )
    .unwrap();
    planner2.engage(None).unwrap();
    // The zombie's writes are refused typed, never applied.
    let mut reg = registration(&id);
    reg.triggers = vec![manual_trigger()];
    assert_eq!(planner1.register(reg), Err(PlanError::OwnerEpochFenced));
    assert_eq!(planner1.turn(), Err(PlanError::OwnerEpochFenced));
    // And the live planner proceeds.
    let mut reg = registration(&id);
    reg.triggers = vec![manual_trigger()];
    planner2.register(reg).unwrap();
    planner2.engage(None).unwrap();
    common::cleanup(&path);
}
