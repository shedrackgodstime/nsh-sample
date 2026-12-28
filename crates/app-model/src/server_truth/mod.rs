//! Server-side truth authority (Module 6, implementation of
//! `docs/client-server-truth-contract.md` rev. 3 operationalized by
//! `docs/module6-invariant-specification.md`).
//!
//! This is the receiver half the frozen delivery lifecycle assumes:
//! one atomic acceptance transaction (dedupe + effect + revision),
//! scoped deduplication with fingerprint reuse detection, per-entity
//! versions with base-version conflict classification, server
//! per-operation states (Accepted(capable|UA-suspended) / Applied /
//! Terminal / Quarantined), scope-generation rotation with disposition,
//! revision-ordered catch-up with per-subset grants, and minimal
//! dedupe tombstones with definitive-provenance after purge.
//!
//! Scope limits (spec §11/§12): single declared serialization domain
//! (one `Mutex`); in-memory reference store (durability is a host
//! adapter obligation, as in sibling modules' test adapters);
//! evidence authenticity is the host adapter's verification duty at
//! classification time (I8.4) — this module issues bound outcomes,
//! it does not authenticate callers; catch-up applicator checkpoint
//! rules live in [`ClientProjection`].
//!
//! Frozen `DeliveryIntent` is unchanged: everything M6 needs beyond
//! it travels in [`Envelope`], built by the host/command layer at
//! local commit and carried beside the intent (spec Q4).

use crate::delivery::{
    DeliveryIntent, ExternalOutcome, RecordScope, StartedEvidence, TransportOutcome,
};
use crate::diagnostics::{
    Consistency, DiagnosticsHandle, EntityRef, EvidenceDetail, EvidenceKind, EvidenceRecord,
    InspectionError, InspectionResult, Level, Module as DiagnosticModule,
    Outcome as DiagnosticOutcome, ScopeEntity, ServerTruthEvidence, ServerTruthPhase,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

// ---------------------------------------------------------------- types

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContractVersion {
    pub major: u32,
    pub minor: u32,
}

impl ContractVersion {
    pub const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }
}

/// The contract version this server speaks.
pub const SERVER_CONTRACT: ContractVersion = ContractVersion::new(1, 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityKind {
    Client,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictClass {
    ServerOrdered,
    AppendOnlyUnion,
    ClientSequenceOrdered,
    RejectOnConflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyMode {
    /// Validation, classification, and effect in the receive
    /// transaction (`Unknown → Applied`).
    SyncApply,
    /// Capture `Accepted` at receive; effect in `execute`.
    AsyncCapture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UaGuarantee {
    /// Full I6.2 fencing: suspension atomically withdraws capability.
    Strong,
    /// UA issuable without capture/suspension guarantees (weak;
    /// retention arguments do not apply).
    Weak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MutationKind {
    Put { fields: BTreeMap<String, String> },
    Delete,
    Append { fact: String },
}

/// The M6 envelope beside the frozen intent (spec Q4). All fields are
/// frozen at local commit and byte-stable across retries (I4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub scope: RecordScope,
    pub operation_id: String,
    pub fact_class: String,
    pub entity_id: String,
    /// Per-entity version the originator had seen (`None` = unseen/create).
    pub base_version: Option<u64>,
    /// Originator causal sequence (ClientSequenceOrdered classes).
    pub client_seq: Option<u64>,
    pub contract: ContractVersion,
    pub kind: MutationKind,
}

impl Envelope {
    /// Canonical fingerprint over the immutable operation bytes
    /// (I3.1 exact-bytes form for the reference implementation).
    pub fn fingerprint(&self, command: &str, payload: &str) -> String {
        // Length-prefixed canonical encoding (injective over fields
        // that may themselves contain separators, spec I3.1).
        fn f(out: &mut String, v: &str) {
            out.push_str(&v.len().to_string());
            out.push(':');
            out.push_str(v);
            out.push('|');
        }
        let mut out = String::from("fp1|");
        f(&mut out, &scope_key(&self.scope));
        f(&mut out, &self.operation_id);
        f(&mut out, &self.fact_class);
        f(&mut out, &self.entity_id);
        f(&mut out, &format!("{:?}", self.base_version));
        f(&mut out, &format!("{:?}", self.client_seq));
        f(&mut out, &self.contract.major.to_string());
        f(&mut out, &self.contract.minor.to_string());
        f(&mut out, command);
        f(&mut out, payload);
        f(&mut out, &format!("{:?}", self.kind));
        out
    }
}

/// Digest form of a fingerprint (minimal tombstones, presentation
/// records, echoes — never the presented bytes themselves).
pub fn fingerprint_digest(fingerprint: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fingerprint.hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn call_validator(vf: Validator, kind: &MutationKind, payload: &str) -> Validation {
    // A panicking validator must not poison the server mutex: the
    // panic is contained at the sole call boundary and classified
    // as a deterministic integrity failure. Validators are pure
    // functions of (kind, payload) with no access to server state,
    // so containment cannot discard a partial mutation.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vf(kind, payload))) {
        Ok(v) => v,
        Err(_) => Validation::Invalid("validator_panic"),
    }
}

fn scope_key(scope: &RecordScope) -> String {
    match scope {
        RecordScope::Namespace {
            namespace,
            generation,
        } => format!("ns:{namespace}:{generation}"),
        RecordScope::Background { lane } => format!("bg:{lane}"),
    }
}

/// Deterministic fact-class validation outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Validation {
    Ok,
    /// Deterministic integrity failure → tx-recorded Terminal(Invalid).
    Invalid(&'static str),
    /// Named user remedy required → UA (suspension semantics, I6.2).
    NeedsRemedy(&'static str),
}

pub type Validator = fn(&MutationKind, &str) -> Validation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorityRecord {
    pub fact_class: String,
    pub origination: AuthorityKind,
    pub acceptance: AuthorityKind,
    pub versioning: AuthorityKind,
    pub conflict_class: ConflictClass,
    /// `true` = deletions are tombstone mutations; `false` = typed
    /// rejection (`delete_not_supported`, I7.4 decided default).
    pub deletion_allowed: bool,
    pub apply_mode: ApplyMode,
    /// ART may be issued at capture (I1.5 closed-world eligibility).
    pub art_eligible: bool,
    pub ua_guarantee: UaGuarantee,
}

impl AuthorityRecord {
    /// A synchronized class must be accepted and versioned by the server (§3).
    pub fn validate(&self) -> Result<(), String> {
        if self.acceptance == AuthorityKind::Server && self.versioning != AuthorityKind::Server {
            return Err("synchronized class must be server-versioned".into());
        }
        if self.conflict_class == ConflictClass::AppendOnlyUnion && self.deletion_allowed {
            return Err("AppendOnlyUnion deletion semantics must be none (I7.4)".into());
        }
        if self.art_eligible
            && matches!(
                self.conflict_class,
                ConflictClass::RejectOnConflict | ConflictClass::ClientSequenceOrdered
            )
        {
            return Err("ART barred for non-capture-decidable conflict classes (I1.5)".into());
        }
        if self.art_eligible && self.apply_mode == ApplyMode::SyncApply {
            return Err("ART requires AsyncCapture (capture is the issuance point)".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityState {
    pub fields: BTreeMap<String, String>,
    pub facts: Vec<String>,
    pub tombstone: bool,
    /// Per-entity version: global revision of last accepted mutation (I5.2).
    pub version: u64,
    pub last_seq: Option<u64>,
}

/// Coarse server operation state for redacted inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerOpStateKind {
    Accepted,
    Suspended,
    Applied,
    Terminal,
    Quarantined,
}

/// Redacted per-operation authority projection (Module 9 §7):
/// binding/class/state facts only — never envelope payloads,
/// fingerprints, challenges, or nonces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerTruthOperationInspection {
    pub operation_id: String,
    pub scope: RecordScope,
    pub fact_class: Option<String>,
    pub conflict_class: Option<ConflictClass>,
    pub state: ServerOpStateKind,
    pub capable: Option<bool>,
    pub art_issued: Option<bool>,
    pub revision: Option<u64>,
    pub reduced: bool,
    pub definitive: Option<bool>,
    pub server_code: Option<String>,
}

/// Redacted per-entity projection: version/tombstone facts
/// only — domain `fields`/`facts` never project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerTruthEntityInspection {
    pub fact_class: String,
    pub entity_id: String,
    pub version: u64,
    pub tombstone: bool,
    pub last_seq: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiveOutcome {
    Applied {
        canonical: EntityState,
        revision: u64,
        duplicate: bool,
    },
    /// Minimal-tombstone tier: canonical payload purged; host must
    /// fetch canonical state before presenting (fetch-before-completion).
    ReducedApplied {
        revision: u64,
    },
    Accepted {
        art_issued: bool,
    },
    Terminal {
        code: String,
        definitive: bool,
    },
    UserActionable {
        code: String,
    },
    FutureGeneration,
    Quarantined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecuteOutcome {
    Applied {
        canonical: EntityState,
        revision: u64,
    },
    Terminal {
        code: String,
        definitive: bool,
    },
    Suspended {
        code: String,
    },
    Quarantined,
    NotFound,
    NotCapable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusOutcome {
    Unknown,
    Accepted {
        art_issued: bool,
    },
    Suspended {
        code: String,
        guarantee: UaGuarantee,
    },
    Applied {
        canonical: Option<EntityState>,
        revision: u64,
        reduced: bool,
    },
    Terminal {
        code: String,
        definitive: bool,
    },
    Presentation {
        code: String,
        definitive: bool,
    },
    Quarantined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandshakeError {
    MajorMismatch {
        server: ContractVersion,
        client: ContractVersion,
    },
    UnsupportedMinor {
        server: ContractVersion,
        client: ContractVersion,
    },
}

impl HandshakeError {
    /// Stable machine code for diagnostics (compatibility contract).
    pub fn code(&self) -> &'static str {
        match self {
            HandshakeError::MajorMismatch { .. } => "major_mismatch",
            HandshakeError::UnsupportedMinor { .. } => "unsupported_minor",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessError {
    Revoked,
    NeedsSnapshot,
    FutureRevision,
}

impl AccessError {
    pub fn code(&self) -> &'static str {
        match self {
            AccessError::Revoked => "revoked",
            AccessError::NeedsSnapshot => "needs_snapshot",
            AccessError::FutureRevision => "future_revision",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub revision: u64,
    pub scope: RecordScope,
    pub fact_class: String,
    pub entity_id: String,
    pub state: Option<EntityState>,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub contract: ContractVersion,
    pub revision: u64,
    pub entities: Vec<(String, String, EntityState)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatchUp {
    pub entries: Vec<LogEntry>,
    pub to_revision: u64,
}

/// Single-use remedy/abandonment signal, bound to the suspension
/// instance (scoped id, UA code, capability fence at suspension,
/// server-issued challenge). See spec I6.2(d).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub principal: String,
    pub code: String,
    pub fence: u64,
    pub nonce: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeOutcome {
    Resumed,
    StillSuspended {
        code: String,
    },
    Applied {
        canonical: EntityState,
        revision: u64,
    },
    Terminal {
        code: String,
        definitive: bool,
    },
    InvalidSignal,
    NotSuspended,
}

// ---------------------------------------------------------------- store

type ScopedId = (String, String); // (scope_key, operation_id)

#[derive(Clone, Debug)]
enum OpState {
    Accepted {
        capable: bool,
        fence: u64,
        art_issued: bool,
        suspended_code: Option<String>,
    },
    Applied {
        canonical: EntityState,
        revision: u64,
    },
    Terminal {
        code: String,
        definitive: bool,
    },
    Quarantined,
}

#[derive(Clone, Debug)]
struct DedupeRecord {
    fingerprint: String,
    incarnation: u64,
    state: OpState,
    created_seq: u64,
    finished_seq: u64,
}

#[derive(Clone, Debug)]
struct PresentationRecord {
    definitive: bool,
    incarnation: u64,
    alg_id: String,
}

#[derive(Clone, Debug)]
struct MinimalTombstone {
    fingerprint_digest: String,
    alg_id: String,
    incarnation: u64,
    outcome: MinimalOutcome,
    created_seq: u64,
}

#[derive(Clone, Debug)]
enum MinimalOutcome {
    Applied { revision: u64 },
    Terminal { code: String, definitive: bool },
}

struct Inner {
    authority_id: String,
    contract: ContractVersion,
    classes: BTreeMap<String, (AuthorityRecord, Option<Validator>)>,
    entities: BTreeMap<(String, String, String), EntityState>,
    dedupe: BTreeMap<ScopedId, DedupeRecord>,
    presentations: BTreeMap<(ScopedId, String), PresentationRecord>,
    minimal: BTreeMap<ScopedId, MinimalTombstone>,
    expired_ids: HashSet<ScopedId>,
    incarnation_of: BTreeMap<ScopedId, u64>,
    next_incarnation: u64,
    log: Vec<LogEntry>,
    revision: u64,
    commit_seq: u64,
    boundary_epoch: u64,
    gen_head: BTreeMap<String, u64>,
    grants: BTreeMap<String, HashSet<String>>,
    unavailable: HashSet<(String, u64)>,
    abort_counts: BTreeMap<(String, u64), u32>,
    art_enabled: HashMap<String, bool>,
    eligibility_enabled: HashMap<String, bool>,
    used_nonces: HashSet<String>,
    suspended_challenges: BTreeMap<ScopedId, String>,
    envelopes: BTreeMap<ScopedId, (Envelope, String, String)>,
}

impl Inner {
    fn new(authority_id: String) -> Self {
        Self {
            authority_id,
            contract: SERVER_CONTRACT,
            classes: BTreeMap::new(),
            entities: BTreeMap::new(),
            dedupe: BTreeMap::new(),
            presentations: BTreeMap::new(),
            minimal: BTreeMap::new(),
            expired_ids: HashSet::new(),
            incarnation_of: BTreeMap::new(),
            next_incarnation: 1,
            log: Vec::new(),
            revision: 0,
            commit_seq: 0,
            boundary_epoch: 0,
            gen_head: BTreeMap::new(),
            grants: BTreeMap::new(),
            unavailable: HashSet::new(),
            abort_counts: BTreeMap::new(),
            art_enabled: HashMap::new(),
            eligibility_enabled: HashMap::new(),
            used_nonces: HashSet::new(),
            suspended_challenges: BTreeMap::new(),
            envelopes: BTreeMap::new(),
        }
    }

    fn incarnation_for(g: &mut Inner, key: &ScopedId) -> u64 {
        if let Some(v) = g.incarnation_of.get(key) {
            *v
        } else {
            let v = g.next_incarnation;
            g.next_incarnation += 1;
            g.incarnation_of.insert(key.clone(), v);
            v
        }
    }

    fn touch(&mut self) {
        self.commit_seq += 1;
    }

    fn head_of(&self, namespace: &str) -> u64 {
        *self.gen_head.get(namespace).unwrap_or(&0)
    }
}

/// Bounds declared per endpoint in a real deployment; reference values here.
pub const PRESENTATION_BOUND: usize = 8;
pub const ROTATION_ABORT_BOUND: u32 = 3;
pub const FINGERPRINT_ALG: &str = "exact-v1";

/// The authoritative receiver. One declared serialization domain:
/// every public method is one serialised transaction (spec I1.4).
pub struct ServerTruth {
    inner: Mutex<Inner>,
    diagnostics: Mutex<Option<DiagnosticsHandle>>,
}

impl ServerTruth {
    pub fn new(authority_id: &str) -> Self {
        Self {
            inner: Mutex::new(Inner::new(authority_id.to_string())),
            diagnostics: Mutex::new(None),
        }
    }

    /// Attach the shared Module 9 diagnostic handle (additive).
    /// Wrappers emit only after the inner transaction method has
    /// returned and released the serialization lock; sink
    /// failures are isolated by the handle.
    pub fn set_diagnostics(&self, handle: DiagnosticsHandle) {
        *self.diagnostics.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
    }

    fn diagnostic_handle(&self) -> Option<DiagnosticsHandle> {
        self.diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn diagnostic_enabled(&self) -> bool {
        self.diagnostic_handle()
            .is_some_and(|handle| handle.enabled_for(Level::Light))
    }

    fn emit_record(&self, record: EvidenceRecord) {
        if let Some(handle) = self.diagnostic_handle() {
            if handle.enabled_for(Level::Light) {
                handle.record(record);
            }
        }
    }

    fn emit_server_truth(
        &self,
        kind: EvidenceKind,
        reason_code: &'static str,
        outcome: Option<DiagnosticOutcome>,
        evidence: ServerTruthEvidence,
        entity: EntityRef,
    ) {
        let mut record = EvidenceRecord::new(
            DiagnosticModule::ServerTruth,
            kind,
            reason_code,
            EvidenceDetail::ServerTruth(evidence),
        )
        .with_entity(entity);
        if let Some(outcome) = outcome {
            record = record.with_outcome(outcome);
        }
        self.emit_record(record);
    }

    fn scope_entity(scope: &RecordScope) -> Option<ScopeEntity> {
        match scope {
            RecordScope::Namespace {
                namespace,
                generation,
            } => Some(ScopeEntity {
                namespace: namespace.clone(),
                generation: *generation,
            }),
            RecordScope::Background { .. } => None,
        }
    }

    fn scope_generation(scope: &RecordScope) -> Option<u64> {
        match scope {
            RecordScope::Namespace { generation, .. } => Some(*generation),
            RecordScope::Background { .. } => None,
        }
    }

    fn conflict_class_of(&self, fact_class: &str) -> Option<ConflictClass> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.classes
            .get(fact_class)
            .map(|(record, _)| record.conflict_class)
    }

    pub fn authority_id(&self) -> String {
        self.inner.lock().unwrap().authority_id.clone()
    }

    pub fn register_class(
        &self,
        record: AuthorityRecord,
        validator: Option<Validator>,
    ) -> Result<(), String> {
        record.validate()?;
        let fc = record.fact_class.clone();
        let mut g = self.inner.lock().unwrap();
        g.classes.insert(fc, (record, validator));
        g.touch();
        Ok(())
    }

    /// Deployment-act flag flips (test/deployment surface): the
    /// deployment procedure gates traffic on these committing first
    /// (spec I1.5/R9-2).
    pub fn set_art_enabled(&self, fact_class: &str, enabled: bool) {
        let mut g = self.inner.lock().unwrap();
        g.art_enabled.insert(fact_class.to_string(), enabled);
        g.touch();
    }

    pub fn set_eligibility_enabled(&self, fact_class: &str, enabled: bool) {
        let mut g = self.inner.lock().unwrap();
        g.eligibility_enabled
            .insert(fact_class.to_string(), enabled);
        g.touch();
    }

    fn class_art_enabled(g: &Inner, fc: &str) -> bool {
        *g.art_enabled.get(fc).unwrap_or(&true)
    }

    fn class_eligibility(g: &Inner, fc: &str) -> bool {
        *g.eligibility_enabled.get(fc).unwrap_or(&true)
    }

    /// (boundary_epoch, commit_seq) freshness watermark (spec I1.4).
    pub fn watermark(&self) -> (u64, u64) {
        let g = self.inner.lock().unwrap();
        (g.boundary_epoch, g.commit_seq)
    }

    pub fn handshake(&self, client: ContractVersion) -> Result<ContractVersion, HandshakeError> {
        let result = self.handshake_inner(client);
        if self.diagnostic_enabled() {
            match &result {
                Ok(_) => self.emit_server_truth(
                    EvidenceKind::Transition,
                    "handshake",
                    Some(DiagnosticOutcome::Succeeded),
                    ServerTruthEvidence::new(ServerTruthPhase::Handshake),
                    EntityRef::default(),
                ),
                Err(error) => self.emit_server_truth(
                    EvidenceKind::GateRejected,
                    error.code(),
                    Some(DiagnosticOutcome::Rejected),
                    ServerTruthEvidence::new(ServerTruthPhase::Handshake),
                    EntityRef::default(),
                ),
            }
        }
        result
    }

    fn handshake_inner(&self, client: ContractVersion) -> Result<ContractVersion, HandshakeError> {
        let server = self.inner.lock().unwrap().contract;
        if client.major != server.major {
            return Err(HandshakeError::MajorMismatch { server, client });
        }
        if client.minor > server.minor {
            return Err(HandshakeError::UnsupportedMinor { server, client });
        }
        Ok(client)
    }

    pub fn grant(&self, principal: &str, scope: RecordScope) {
        let mut g = self.inner.lock().unwrap();
        g.grants
            .entry(principal.to_string())
            .or_default()
            .insert(scope_key(&scope));
        g.touch();
    }

    pub fn revoke(&self, principal: &str, scope: RecordScope) {
        let mut g = self.inner.lock().unwrap();
        if let Some(set) = g.grants.get_mut(principal) {
            set.remove(&scope_key(&scope));
        }
        g.touch();
    }

    fn has_grant(g: &Inner, principal: &str, scope: &RecordScope) -> bool {
        g.grants
            .get(principal)
            .is_some_and(|s| s.contains(&scope_key(scope)))
    }

    pub fn entity(
        &self,
        scope: &RecordScope,
        fact_class: &str,
        entity_id: &str,
    ) -> Option<EntityState> {
        self.inner
            .lock()
            .unwrap()
            .entities
            .get(&(
                scope_key(scope),
                fact_class.to_string(),
                entity_id.to_string(),
            ))
            .cloned()
    }

    /// Redacted per-operation inspection (Module 9 §7): the
    /// caller must hold a grant for `scope` — ungranted reads
    /// are typed `revoked` errors, never empty successes, and
    /// no state is projected. One inner-lock read
    /// (`PerModuleAtomic`); watermark captured before it.
    /// Missing operations are successful `Ok(None)`.
    pub fn inspect_operation(
        &self,
        principal: &str,
        scope: &RecordScope,
        operation_id: &str,
    ) -> Result<InspectionResult<Option<ServerTruthOperationInspection>>, InspectionError> {
        let watermark = self.diagnostic_handle().map(|h| h.watermark());
        let value = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !Self::has_grant(&g, principal, scope) {
                return Err(InspectionError::new(
                    DiagnosticModule::ServerTruth,
                    AccessError::Revoked.code(),
                ));
            }
            let key: ScopedId = (scope_key(scope), operation_id.to_string());
            let fact_class = g
                .envelopes
                .get(&key)
                .map(|(env, _, _)| env.fact_class.clone());
            let conflict_class = fact_class
                .as_deref()
                .and_then(|fc| g.classes.get(fc))
                .map(|(record, _)| record.conflict_class);
            let base = ServerTruthOperationInspection {
                operation_id: operation_id.to_string(),
                scope: scope.clone(),
                fact_class,
                conflict_class,
                state: ServerOpStateKind::Accepted,
                capable: None,
                art_issued: None,
                revision: None,
                reduced: false,
                definitive: None,
                server_code: None,
            };
            if let Some(rec) = g.dedupe.get(&key) {
                Some(match &rec.state {
                    OpState::Accepted {
                        capable,
                        art_issued,
                        suspended_code,
                        ..
                    } => ServerTruthOperationInspection {
                        state: if *capable {
                            ServerOpStateKind::Accepted
                        } else {
                            ServerOpStateKind::Suspended
                        },
                        capable: Some(*capable),
                        art_issued: Some(*art_issued),
                        server_code: suspended_code.clone(),
                        ..base
                    },
                    OpState::Applied { revision, .. } => ServerTruthOperationInspection {
                        state: ServerOpStateKind::Applied,
                        revision: Some(*revision),
                        definitive: Some(true),
                        ..base
                    },
                    OpState::Terminal {
                        code, definitive, ..
                    } => ServerTruthOperationInspection {
                        state: ServerOpStateKind::Terminal,
                        definitive: Some(*definitive),
                        server_code: Some(code.clone()),
                        ..base
                    },
                    OpState::Quarantined => ServerTruthOperationInspection {
                        state: ServerOpStateKind::Quarantined,
                        ..base
                    },
                })
            } else if let Some(min) = g.minimal.get(&key) {
                Some(match &min.outcome {
                    MinimalOutcome::Applied { revision } => ServerTruthOperationInspection {
                        state: ServerOpStateKind::Applied,
                        revision: Some(*revision),
                        reduced: true,
                        definitive: Some(true),
                        ..base
                    },
                    MinimalOutcome::Terminal { code, definitive } => {
                        ServerTruthOperationInspection {
                            state: ServerOpStateKind::Terminal,
                            definitive: Some(*definitive),
                            server_code: Some(code.clone()),
                            ..base
                        }
                    }
                })
            } else {
                None
            }
        };
        Ok(InspectionResult::new(
            value,
            Consistency::PerModuleAtomic,
            watermark,
        ))
    }

    /// Redacted per-entity inspection: version/tombstone facts
    /// only, behind the same grant check as `inspect_operation`.
    /// Domain fields/facts never project.
    pub fn inspect_entity(
        &self,
        principal: &str,
        scope: &RecordScope,
        fact_class: &str,
        entity_id: &str,
    ) -> Result<InspectionResult<Option<ServerTruthEntityInspection>>, InspectionError> {
        let watermark = self.diagnostic_handle().map(|h| h.watermark());
        let value = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !Self::has_grant(&g, principal, scope) {
                return Err(InspectionError::new(
                    DiagnosticModule::ServerTruth,
                    AccessError::Revoked.code(),
                ));
            }
            g.entities
                .get(&(
                    scope_key(scope),
                    fact_class.to_string(),
                    entity_id.to_string(),
                ))
                .map(|state| ServerTruthEntityInspection {
                    fact_class: fact_class.to_string(),
                    entity_id: entity_id.to_string(),
                    version: state.version,
                    tombstone: state.tombstone,
                    last_seq: state.last_seq,
                })
        };
        Ok(InspectionResult::new(
            value,
            Consistency::PerModuleAtomic,
            watermark,
        ))
    }

    fn current_entity(g: &Inner, key: &(String, String, String)) -> EntityState {
        g.entities.get(key).cloned().unwrap_or_default()
    }

    /// Classify + apply a mutation against committed entity state.
    /// Returns Err(terminal_code) for deterministic rejections.
    fn classify_apply(g: &mut Inner, env: &Envelope, payload: &str) -> Result<EntityState, String> {
        let (record, validator) = match g.classes.get(&env.fact_class) {
            Some(v) => v.clone(),
            None => return Err("unknown_fact_class".into()),
        };
        if let Some(vf) = validator {
            match call_validator(vf, &env.kind, payload) {
                Validation::Invalid(code) => return Err(code.to_string()),
                Validation::NeedsRemedy(code) => return Err(format!("ua:{code}")),
                Validation::Ok => {}
            }
        }
        let ekey = (
            scope_key(&env.scope),
            env.fact_class.clone(),
            env.entity_id.clone(),
        );
        let current = Self::current_entity(g, &ekey);
        match record.conflict_class {
            ConflictClass::ServerOrdered => {}
            ConflictClass::RejectOnConflict => {
                let expected = if current.version == 0
                    && !current.tombstone
                    && current.fields.is_empty()
                    && current.facts.is_empty()
                {
                    // Entity never existed in this incarnation of the log.
                    match env.base_version {
                        None | Some(0) => {}
                        Some(_) => return Err("conflict_rejected".into()),
                    }
                } else if env.base_version != Some(current.version) {
                    return Err("conflict_rejected".into());
                };
                let _ = expected;
            }
            ConflictClass::ClientSequenceOrdered => {
                let seq = env.client_seq.unwrap_or(0);
                if let Some(last) = current.last_seq {
                    if seq < last {
                        return Err("conflict_rejected".into());
                    }
                }
            }
            ConflictClass::AppendOnlyUnion => {
                return Err("internal_use_append".into());
            }
        }
        // Deletion semantics.
        if matches!(env.kind, MutationKind::Delete) && !record.deletion_allowed {
            return Err("delete_not_supported".into());
        }
        if record.conflict_class == ConflictClass::AppendOnlyUnion
            && !matches!(env.kind, MutationKind::Append { .. })
        {
            return Err("append_only".into());
        }
        let mut next = current.clone();
        match &env.kind {
            MutationKind::Put { fields } => {
                next.fields = fields.clone();
                next.tombstone = false;
            }
            MutationKind::Delete => {
                next.tombstone = true;
                next.fields.clear();
                next.facts.clear();
            }
            MutationKind::Append { fact } => {
                next.facts.push(fact.clone());
                next.tombstone = false;
            }
        }
        if record.conflict_class == ConflictClass::ClientSequenceOrdered {
            next.last_seq = Some(env.client_seq.unwrap_or(0));
        }
        Ok(next)
    }

    fn append_apply(g: &mut Inner, env: &Envelope, payload: &str) -> Result<EntityState, String> {
        // AppendOnlyUnion path: integrity validation, then append.
        let (record, validator) = match g.classes.get(&env.fact_class) {
            Some(v) => v.clone(),
            None => return Err("unknown_fact_class".into()),
        };
        let _ = record;
        if let Some(vf) = validator {
            match call_validator(vf, &env.kind, payload) {
                Validation::Invalid(code) => return Err(code.to_string()),
                Validation::NeedsRemedy(code) => return Err(format!("ua:{code}")),
                Validation::Ok => {}
            }
        }
        match &env.kind {
            MutationKind::Append { fact } => {
                let ekey = (
                    scope_key(&env.scope),
                    env.fact_class.clone(),
                    env.entity_id.clone(),
                );
                let mut next = Self::current_entity(g, &ekey);
                next.facts.push(fact.clone());
                next.tombstone = false;
                Ok(next)
            }
            MutationKind::Delete => Err("delete_not_supported".into()),
            MutationKind::Put { .. } => Err("append_only".into()),
        }
    }

    fn commit_apply(g: &mut Inner, env: &Envelope, mut next: EntityState) -> (EntityState, u64) {
        g.revision += 1;
        next.version = g.revision;
        let ekey = (
            scope_key(&env.scope),
            env.fact_class.clone(),
            env.entity_id.clone(),
        );
        let deleted = next.tombstone;
        g.entities.insert(ekey, next.clone());
        g.log.push(LogEntry {
            revision: g.revision,
            scope: env.scope.clone(),
            fact_class: env.fact_class.clone(),
            entity_id: env.entity_id.clone(),
            state: Some(next.clone()),
            deleted,
        });
        (next, g.revision)
    }

    fn insert_terminal(
        g: &mut Inner,
        key: &ScopedId,
        fingerprint: String,
        code: &str,
        definitive: bool,
    ) -> ReceiveOutcome {
        let incarnation = Inner::incarnation_for(&mut *g, &key);
        g.touch();
        g.dedupe.insert(
            key.clone(),
            DedupeRecord {
                fingerprint,
                incarnation,
                state: OpState::Terminal {
                    code: code.to_string(),
                    definitive,
                },
                created_seq: g.commit_seq,
                finished_seq: g.commit_seq,
            },
        );
        ReceiveOutcome::Terminal {
            code: code.to_string(),
            definitive,
        }
    }

    fn mismatch_outcome(
        g: &mut Inner,
        key: &ScopedId,
        presented_fp: &str,
        basis_definitive: bool,
        basis_incarnation: u64,
    ) -> ReceiveOutcome {
        let digest = fingerprint_digest(presented_fp);
        let pkey = (key.clone(), digest);
        if let Some(rec) = g.presentations.get(&pkey) {
            return ReceiveOutcome::Terminal {
                code: "fingerprint_mismatch".into(),
                definitive: rec.definitive,
            };
        }
        let count = g.presentations.keys().filter(|(k, _)| k == key).count();
        if count >= PRESENTATION_BOUND {
            // Beyond bound: non-recorded plain terminal (never definitive).
            return ReceiveOutcome::Terminal {
                code: "fingerprint_mismatch".into(),
                definitive: false,
            };
        }
        g.touch();
        g.presentations.insert(
            pkey,
            PresentationRecord {
                definitive: basis_definitive,
                incarnation: basis_incarnation,
                alg_id: FINGERPRINT_ALG.to_string(),
            },
        );
        ReceiveOutcome::Terminal {
            code: "fingerprint_mismatch".into(),
            definitive: basis_definitive,
        }
    }

    /// The acceptance transaction (spec Q1/Q2/Q6/Q9).
    pub fn receive(&self, intent: &DeliveryIntent, env: &Envelope) -> ReceiveOutcome {
        let outcome = self.receive_inner(intent, env);
        if self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::Received);
            evidence.conflict_class = self.conflict_class_of(&env.fact_class);
            evidence.generation = Self::scope_generation(&env.scope);
            let (reason_code, kind, diag_outcome) = match &outcome {
                ReceiveOutcome::Applied {
                    revision,
                    duplicate,
                    ..
                } => {
                    evidence.duplicate = *duplicate;
                    evidence.revision = Some(*revision);
                    evidence.definitive = Some(true);
                    (
                        if *duplicate { "duplicate" } else { "applied" },
                        EvidenceKind::Outcome,
                        DiagnosticOutcome::Succeeded,
                    )
                }
                ReceiveOutcome::ReducedApplied { revision } => {
                    evidence.revision = Some(*revision);
                    evidence.definitive = Some(true);
                    (
                        "reduced_applied",
                        EvidenceKind::Outcome,
                        DiagnosticOutcome::Succeeded,
                    )
                }
                ReceiveOutcome::Accepted { .. } => (
                    "accepted",
                    EvidenceKind::Decision,
                    DiagnosticOutcome::Deferred,
                ),
                ReceiveOutcome::Terminal { code, definitive } => {
                    evidence.server_code = Some(code.clone());
                    evidence.definitive = Some(*definitive);
                    ("terminal", EvidenceKind::Outcome, DiagnosticOutcome::Failed)
                }
                ReceiveOutcome::UserActionable { code } => {
                    evidence.server_code = Some(code.clone());
                    (
                        "user_actionable",
                        EvidenceKind::Decision,
                        DiagnosticOutcome::Deferred,
                    )
                }
                ReceiveOutcome::FutureGeneration => (
                    "future_generation",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
                ReceiveOutcome::Quarantined => (
                    "quarantined",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
            };
            self.emit_server_truth(
                kind,
                reason_code,
                Some(diag_outcome),
                evidence,
                EntityRef {
                    operation_id: Some(env.operation_id.clone()),
                    scope: Self::scope_entity(&env.scope),
                    ..Default::default()
                },
            );
        }
        outcome
    }

    fn receive_inner(&self, intent: &DeliveryIntent, env: &Envelope) -> ReceiveOutcome {
        let mut g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(&env.scope), env.operation_id.clone());
        let fp = env.fingerprint(&intent.command, &intent.payload);

        // (1) Canonical record exists: dedupe precedence (I9.2a).
        if let Some(rec) = g.dedupe.get(&key).cloned() {
            if rec.fingerprint != fp {
                let basis_def = match &rec.state {
                    OpState::Terminal { definitive, .. } => *definitive,
                    _ => true,
                };
                return Self::mismatch_outcome(&mut g, &key, &fp, basis_def, rec.incarnation);
            }
            return match &rec.state {
                OpState::Applied {
                    canonical,
                    revision,
                } => ReceiveOutcome::Applied {
                    canonical: canonical.clone(),
                    revision: *revision,
                    duplicate: true,
                },
                OpState::Terminal {
                    code, definitive, ..
                } => ReceiveOutcome::Terminal {
                    code: code.clone(),
                    definitive: *definitive,
                },
                OpState::Accepted {
                    capable,
                    art_issued,
                    suspended_code,
                    ..
                } => {
                    if !*capable {
                        if let Some(code) = suspended_code {
                            return ReceiveOutcome::UserActionable { code: code.clone() };
                        }
                    }
                    ReceiveOutcome::Accepted {
                        art_issued: *art_issued,
                    }
                }
                OpState::Quarantined => ReceiveOutcome::Quarantined,
            };
        }
        // (2) Minimal tombstone exists.
        if let Some(min) = g.minimal.get(&key).cloned() {
            if fingerprint_digest(&fp) != min.fingerprint_digest {
                let basis_def = match &min.outcome {
                    MinimalOutcome::Terminal { definitive, .. } => *definitive,
                    MinimalOutcome::Applied { .. } => true,
                };
                return Self::mismatch_outcome(&mut g, &key, &fp, basis_def, min.incarnation);
            }
            return match &min.outcome {
                MinimalOutcome::Applied { revision } => ReceiveOutcome::ReducedApplied {
                    revision: *revision,
                },
                MinimalOutcome::Terminal { code, definitive } => ReceiveOutcome::Terminal {
                    code: code.clone(),
                    definitive: *definitive,
                },
            };
        }

        // (3) New operation: generation validation (I9.1/I9.2).
        if let RecordScope::Namespace {
            namespace,
            generation,
        } = &env.scope
        {
            // Unseeded namespaces adopt the first presented generation as
            // head (deployments seed authoritative heads via
            // `seed_generation_head`); thereafter I9.1/I9.2 apply.
            match g.gen_head.get(namespace) {
                None => {
                    g.gen_head.insert(namespace.clone(), *generation);
                }
                Some(&head) if *generation < head => {
                    let definitive = !g.expired_ids.contains(&key);
                    return Self::insert_terminal(&mut g, &key, fp, "generation_stale", definitive);
                }
                Some(&head) if *generation > head => {
                    return ReceiveOutcome::FutureGeneration;
                }
                _ => {}
            }
        }
        // Freeze the envelope (with command/payload for faithful
        // execute/resume revalidation) only once the presentation is
        // generation-admissible; future-generation presentations
        // leave no residue. Mismatch presentations never overwrite.
        g.envelopes
            .entry(key.clone())
            .or_insert_with(|| (env.clone(), intent.command.clone(), intent.payload.clone()));
        let (record, validator) = match g.classes.get(&env.fact_class) {
            Some(v) => v.clone(),
            None => return Self::insert_terminal(&mut g, &key, fp, "unknown_fact_class", true),
        };
        if env.contract.major != g.contract.major || env.contract.minor > g.contract.minor {
            return Self::insert_terminal(&mut g, &key, fp, "contract_version", true);
        }
        // (4) Validation / UA classification.
        if let Some(vf) = validator {
            match call_validator(vf, &env.kind, &intent.payload) {
                Validation::Invalid(code) => {
                    return Self::insert_terminal(&mut g, &key, fp, code, true);
                }
                Validation::NeedsRemedy(code) => {
                    if record.ua_guarantee == UaGuarantee::Weak {
                        // Envelope side-table was written above: a domain
                        // commit for watermark purposes.
                        g.touch();
                        return ReceiveOutcome::UserActionable {
                            code: code.to_string(),
                        };
                    }
                    // Strong: capture directly to UA-suspended (declared initial fence = 1).
                    let incarnation = Inner::incarnation_for(&mut *g, &key);
                    let _ = incarnation;
                    g.touch();
                    let seq = g.commit_seq;
                    g.dedupe.insert(
                        key.clone(),
                        DedupeRecord {
                            fingerprint: fp.clone(),
                            incarnation,
                            state: OpState::Accepted {
                                capable: false,
                                fence: 1,
                                art_issued: false,
                                suspended_code: Some(code.to_string()),
                            },
                            created_seq: seq,
                            finished_seq: seq,
                        },
                    );
                    let challenge = format!("ua-{}-{}-1", scope_key(&env.scope), env.operation_id);
                    g.suspended_challenges.insert(key.clone(), challenge);
                    return ReceiveOutcome::UserActionable {
                        code: code.to_string(),
                    };
                }
                Validation::Ok => {}
            }
        }
        // (5) Apply per mode.
        match record.apply_mode {
            ApplyMode::SyncApply => self.apply_now(&mut g, intent, env, fp),
            ApplyMode::AsyncCapture => {
                // Capture-time classification binding (I1.5): stale/invalid
                // classes terminalize at capture, never capture-then-fail.
                let probe = if record.conflict_class == ConflictClass::AppendOnlyUnion {
                    Self::append_apply(&mut g, env, &intent.payload)
                } else {
                    Self::classify_apply(&mut g, env, &intent.payload)
                };
                // classify_apply is pure w.r.t. committed state (reads only).
                if let Err(code) = probe {
                    if let Some(ua_code) = code.strip_prefix("ua:") {
                        // Remedy arising between step-(4) validation and this
                        // probe (stateful validator flip): capture suspended
                        // exactly like the step-(4) strong path — never a
                        // terminal carrying the internal uas: prefix.
                        if record.ua_guarantee == UaGuarantee::Weak {
                            // Weak class: record-free UA exactly like the
                            // step-(4) weak path (envelope side-table was
                            // already written: a domain commit).
                            g.touch();
                            return ReceiveOutcome::UserActionable {
                                code: ua_code.to_string(),
                            };
                        }
                        let incarnation = Inner::incarnation_for(&mut *g, &key);
                        g.touch();
                        let seq = g.commit_seq;
                        g.dedupe.insert(
                            key.clone(),
                            DedupeRecord {
                                fingerprint: fp.clone(),
                                incarnation,
                                state: OpState::Accepted {
                                    capable: false,
                                    fence: 1,
                                    art_issued: false,
                                    suspended_code: Some(ua_code.to_string()),
                                },
                                created_seq: seq,
                                finished_seq: seq,
                            },
                        );
                        let challenge =
                            format!("ua-{}-{}-1", scope_key(&env.scope), env.operation_id);
                        g.suspended_challenges.insert(key.clone(), challenge);
                        return ReceiveOutcome::UserActionable {
                            code: ua_code.to_string(),
                        };
                    }
                    return Self::insert_terminal(&mut g, &key, fp, &code, true);
                }
                let art_issued =
                    record.art_eligible && Self::class_art_enabled(&g, &env.fact_class);
                let incarnation = Inner::incarnation_for(&mut *g, &key);
                g.touch();
                let seq = g.commit_seq;
                g.dedupe.insert(
                    key.clone(),
                    DedupeRecord {
                        fingerprint: fp,
                        incarnation,
                        state: OpState::Accepted {
                            capable: true,
                            fence: 0,
                            art_issued,
                            suspended_code: None,
                        },
                        created_seq: seq,
                        finished_seq: seq,
                    },
                );
                ReceiveOutcome::Accepted { art_issued }
            }
        }
    }

    fn apply_now(
        &self,
        g: &mut Inner,
        intent: &DeliveryIntent,
        env: &Envelope,
        fp: String,
    ) -> ReceiveOutcome {
        let record = g.classes.get(&env.fact_class).unwrap().0.clone();
        let next_res = if record.conflict_class == ConflictClass::AppendOnlyUnion {
            Self::append_apply(g, env, &intent.payload)
        } else {
            Self::classify_apply(g, env, &intent.payload)
        };
        let key: ScopedId = (scope_key(&env.scope), env.operation_id.clone());
        match next_res {
            Err(code) => {
                if let Some(ua_code) = code.strip_prefix("ua:") {
                    // Remedy arising at apply time (validator flip between
                    // step-(4) validation and classify): Strong captures
                    // suspended exactly like the step-(4) path; Weak is
                    // record-free. Never a definitive terminal carrying
                    // the internal prefix (C1/DD1).
                    if record.ua_guarantee == UaGuarantee::Weak {
                        g.touch();
                        return ReceiveOutcome::UserActionable {
                            code: ua_code.to_string(),
                        };
                    }
                    let incarnation = Inner::incarnation_for(&mut *g, &key);
                    g.touch();
                    let seq = g.commit_seq;
                    g.dedupe.insert(
                        key.clone(),
                        DedupeRecord {
                            fingerprint: fp.clone(),
                            incarnation,
                            state: OpState::Accepted {
                                capable: false,
                                fence: 1,
                                art_issued: false,
                                suspended_code: Some(ua_code.to_string()),
                            },
                            created_seq: seq,
                            finished_seq: seq,
                        },
                    );
                    let challenge = format!("ua-{}-{}-1", scope_key(&env.scope), env.operation_id);
                    g.suspended_challenges.insert(key.clone(), challenge);
                    return ReceiveOutcome::UserActionable {
                        code: ua_code.to_string(),
                    };
                }
                Self::insert_terminal(g, &key, fp, &code, true)
            }
            Ok(next) => {
                let (canonical, revision) = Self::commit_apply(g, env, next);
                let incarnation = Inner::incarnation_for(&mut *g, &key);
                g.touch();
                g.dedupe.insert(
                    key.clone(),
                    DedupeRecord {
                        fingerprint: fp,
                        incarnation,
                        state: OpState::Applied {
                            canonical: canonical.clone(),
                            revision,
                        },
                        created_seq: g.commit_seq,
                        finished_seq: g.commit_seq,
                    },
                );
                ReceiveOutcome::Applied {
                    canonical,
                    revision,
                    duplicate: false,
                }
            }
        }
    }

    /// Apply a captured operation (async endpoints). Apply-time
    /// revalidation (R4-2): failure terminalizes (non-ART) or
    /// quarantines + incident flag (ART).
    pub fn execute(&self, scope: &RecordScope, operation_id: &str) -> ExecuteOutcome {
        let outcome = self.execute_inner(scope, operation_id);
        if self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::Executed);
            evidence.generation = Self::scope_generation(scope);
            let (reason_code, kind, diag_outcome) = match &outcome {
                ExecuteOutcome::Applied { revision, .. } => {
                    evidence.revision = Some(*revision);
                    evidence.definitive = Some(true);
                    (
                        "applied",
                        EvidenceKind::Outcome,
                        DiagnosticOutcome::Succeeded,
                    )
                }
                ExecuteOutcome::Terminal { code, definitive } => {
                    evidence.server_code = Some(code.clone());
                    evidence.definitive = Some(*definitive);
                    ("terminal", EvidenceKind::Outcome, DiagnosticOutcome::Failed)
                }
                ExecuteOutcome::Suspended { code } => {
                    evidence.server_code = Some(code.clone());
                    (
                        "suspended",
                        EvidenceKind::Decision,
                        DiagnosticOutcome::Deferred,
                    )
                }
                ExecuteOutcome::Quarantined => (
                    "quarantined",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
                ExecuteOutcome::NotFound => (
                    "not_found",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
                ExecuteOutcome::NotCapable => (
                    "not_capable",
                    EvidenceKind::Decision,
                    DiagnosticOutcome::Deferred,
                ),
            };
            self.emit_server_truth(
                kind,
                reason_code,
                Some(diag_outcome),
                evidence,
                EntityRef {
                    operation_id: Some(operation_id.to_string()),
                    scope: Self::scope_entity(scope),
                    ..Default::default()
                },
            );
        }
        outcome
    }

    fn execute_inner(&self, scope: &RecordScope, operation_id: &str) -> ExecuteOutcome {
        let mut g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(scope), operation_id.to_string());
        let (state, fp, env_hint) = match g.dedupe.get(&key) {
            Some(rec) => (rec.state.clone(), rec.fingerprint.clone(), rec.created_seq),
            None => {
                // Minimal tier: already applied/terminal.
                return match g.minimal.get(&key) {
                    Some(min) => match &min.outcome {
                        MinimalOutcome::Applied { .. } => ExecuteOutcome::NotCapable,
                        MinimalOutcome::Terminal { code, definitive } => ExecuteOutcome::Terminal {
                            code: code.clone(),
                            definitive: *definitive,
                        },
                    },
                    None => ExecuteOutcome::NotFound,
                };
            }
        };
        let _ = env_hint;
        let (capable, art_issued) = match &state {
            OpState::Accepted {
                capable,
                art_issued,
                ..
            } => (*capable, *art_issued),
            OpState::Applied { .. } => return ExecuteOutcome::NotCapable,
            OpState::Terminal {
                code, definitive, ..
            } => {
                return ExecuteOutcome::Terminal {
                    code: code.clone(),
                    definitive: *definitive,
                };
            }
            OpState::Quarantined => return ExecuteOutcome::Quarantined,
        };
        if !capable {
            return ExecuteOutcome::NotCapable;
        }
        // Envelope + original command/payload were frozen at first
        // presentation (side table); revalidation runs against the
        // operation's actual payload, never a Debug rendering.
        let (env, _cmd, payload) = match g.envelope_of(&key) {
            Some(e) => e.clone(),
            None => return ExecuteOutcome::NotFound,
        };
        let _ = fp;
        self.apply_captured(&mut g, &key, &env, &payload, art_issued)
    }

    fn apply_captured(
        &self,
        g: &mut Inner,
        key: &ScopedId,
        env: &Envelope,
        payload: &str,
        art_issued: bool,
    ) -> ExecuteOutcome {
        let record = g.classes.get(&env.fact_class).map(|v| v.0.clone());
        let record = match record {
            Some(r) => r,
            None => return ExecuteOutcome::NotFound,
        };
        let next_res = if record.conflict_class == ConflictClass::AppendOnlyUnion {
            Self::append_apply(g, env, payload)
        } else {
            Self::classify_apply(g, env, payload)
        };
        match next_res {
            Ok(next) => {
                let (canonical, revision) = Self::commit_apply(g, env, next);
                g.touch();
                let seq = g.commit_seq;
                if let Some(rec) = g.dedupe.get_mut(key) {
                    if let OpState::Accepted { fence, .. } = &mut rec.state {
                        *fence += 1;
                    }
                    rec.state = OpState::Applied {
                        canonical: canonical.clone(),
                        revision,
                    };
                    rec.finished_seq = seq;
                }
                g.suspended_challenges.remove(key);
                ExecuteOutcome::Applied {
                    canonical,
                    revision,
                }
            }
            Err(code) => {
                if !art_issued {
                    if let Some(ua_code) = code.strip_prefix("ua:") {
                        // Still needs remedy: suspend (capability withdrawn),
                        // never terminalize a still-UA situation.
                        let mut new_fence = 0u64;
                        if let Some(rec) = g.dedupe.get_mut(key) {
                            if let OpState::Accepted {
                                capable,
                                fence,
                                suspended_code,
                                ..
                            } = &mut rec.state
                            {
                                *capable = false;
                                *fence += 1;
                                new_fence = *fence;
                                *suspended_code = Some(ua_code.to_string());
                            }
                        }
                        g.touch();
                        let seq = g.commit_seq;
                        let challenge = format!(
                            "ua-{}-{}-{}-{}",
                            scope_key(&env.scope),
                            env.operation_id,
                            new_fence,
                            seq
                        );
                        g.suspended_challenges.insert(key.clone(), challenge);
                        return ExecuteOutcome::Suspended {
                            code: ua_code.to_string(),
                        };
                    }
                }
                if art_issued {
                    // Non-conforming capture incident: quarantine + flag flip.
                    let seq = g.commit_seq;
                    if let Some(rec) = g.dedupe.get_mut(key) {
                        rec.state = OpState::Quarantined;
                        rec.finished_seq = seq;
                    }
                    g.suspended_challenges.remove(key);
                    g.art_enabled.insert(env.fact_class.clone(), false);
                    g.touch();
                    ExecuteOutcome::Quarantined
                } else {
                    let definitive = record.ua_guarantee == UaGuarantee::Strong
                        && Self::class_eligibility(g, &env.fact_class);
                    g.touch();
                    let seq = g.commit_seq;
                    if let Some(rec) = g.dedupe.get_mut(key) {
                        if let OpState::Accepted { fence, .. } = &mut rec.state {
                            *fence += 1;
                        }
                        rec.state = OpState::Terminal {
                            code: code.clone(),
                            definitive,
                        };
                        rec.finished_seq = seq;
                    }
                    g.suspended_challenges.remove(key);
                    ExecuteOutcome::Terminal { code, definitive }
                }
            }
        }
    }

    /// Suspend a capable captured operation (UA issuance path for
    /// async endpoints). ART-issued operations cannot be suspended (I1.5).
    pub fn suspend(&self, scope: &RecordScope, operation_id: &str, code: &str) -> bool {
        let suspended = self.suspend_inner(scope, operation_id, code);
        if suspended && self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::Suspended);
            evidence.generation = Self::scope_generation(scope);
            evidence.server_code = Some(code.to_string());
            self.emit_server_truth(
                EvidenceKind::Transition,
                "suspended",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                EntityRef {
                    operation_id: Some(operation_id.to_string()),
                    scope: Self::scope_entity(scope),
                    ..Default::default()
                },
            );
        }
        suspended
    }

    fn suspend_inner(&self, scope: &RecordScope, operation_id: &str, code: &str) -> bool {
        let mut g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(scope), operation_id.to_string());
        if let Some(rec) = g.dedupe.get_mut(&key) {
            if let OpState::Accepted {
                capable,
                fence,
                art_issued,
                suspended_code,
            } = &mut rec.state
            {
                if *capable && !*art_issued {
                    *capable = false;
                    *fence += 1;
                    *suspended_code = Some(code.to_string());
                    let challenge = format!("ua-{}-{}-{}", scope_key(scope), operation_id, *fence);
                    g.suspended_challenges.insert(key.clone(), challenge);
                    g.touch();
                    return true;
                }
            }
        }
        false
    }

    /// Challenge bound to the current suspension instance (host mints
    /// remedy signals against it; single-use nonce tracked server-side).
    pub fn suspension_challenge(&self, scope: &RecordScope, operation_id: &str) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .suspended_challenges
            .get(&(scope_key(scope), operation_id.to_string()))
            .cloned()
    }

    fn check_signal(g: &Inner, key: &ScopedId, sig: &Signal, expect_suspended: bool) -> bool {
        if g.used_nonces.contains(&sig.nonce) {
            return false;
        }
        let Some(rec) = g.dedupe.get(key) else {
            return false;
        };
        match &rec.state {
            OpState::Accepted {
                capable,
                fence,
                suspended_code,
                ..
            } => {
                if *fence != sig.fence {
                    return false;
                }
                if expect_suspended {
                    !*capable
                        && suspended_code.as_deref() == Some(sig.code.as_str())
                        && g.suspended_challenges
                            .get(key)
                            .is_some_and(|c| c == &sig.nonce)
                } else {
                    // Capable abandon: fence + nonce only.
                    *capable
                }
            }
            _ => false,
        }
    }

    /// Resume a UA-suspended operation with an authenticated remedy
    /// signal (single-use, epoch-bound). Revalidates applicability (R4-2);
    /// collapsed resume applies in the same transaction for SyncApply
    /// classes or when `collapse` is set by the endpoint shape.
    pub fn resume(
        &self,
        scope: &RecordScope,
        operation_id: &str,
        sig: &Signal,
        collapse: bool,
    ) -> Result<ResumeOutcome, String> {
        let result = self.resume_inner(scope, operation_id, sig, collapse);
        if self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::Resumed);
            evidence.generation = Self::scope_generation(scope);
            let (reason_code, kind, diag_outcome) = match &result {
                Ok(ResumeOutcome::Resumed) => (
                    "resumed",
                    EvidenceKind::Transition,
                    DiagnosticOutcome::Succeeded,
                ),
                Ok(ResumeOutcome::StillSuspended { code }) => {
                    evidence.server_code = Some(code.clone());
                    (
                        "still_suspended",
                        EvidenceKind::Decision,
                        DiagnosticOutcome::Deferred,
                    )
                }
                Ok(ResumeOutcome::Applied { revision, .. }) => {
                    evidence.revision = Some(*revision);
                    evidence.definitive = Some(true);
                    (
                        "applied",
                        EvidenceKind::Outcome,
                        DiagnosticOutcome::Succeeded,
                    )
                }
                Ok(ResumeOutcome::Terminal { code, definitive }) => {
                    evidence.server_code = Some(code.clone());
                    evidence.definitive = Some(*definitive);
                    ("terminal", EvidenceKind::Outcome, DiagnosticOutcome::Failed)
                }
                Ok(ResumeOutcome::InvalidSignal) => (
                    "invalid_signal",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
                Ok(ResumeOutcome::NotSuspended) => (
                    "not_suspended",
                    EvidenceKind::GateRejected,
                    DiagnosticOutcome::Rejected,
                ),
                Err(_) => (
                    "resume_failed",
                    EvidenceKind::Outcome,
                    DiagnosticOutcome::Failed,
                ),
            };
            self.emit_server_truth(
                kind,
                reason_code,
                Some(diag_outcome),
                evidence,
                EntityRef {
                    operation_id: Some(operation_id.to_string()),
                    scope: Self::scope_entity(scope),
                    ..Default::default()
                },
            );
        }
        result
    }

    fn resume_inner(
        &self,
        scope: &RecordScope,
        operation_id: &str,
        sig: &Signal,
        collapse: bool,
    ) -> Result<ResumeOutcome, String> {
        let mut g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(scope), operation_id.to_string());
        if !Self::check_signal(&g, &key, sig, true) {
            return Ok(ResumeOutcome::InvalidSignal);
        }
        let (env, _cmd, payload) = match g.envelope_of(&key) {
            Some(e) => e.clone(),
            None => return Ok(ResumeOutcome::InvalidSignal),
        };
        // Revalidation failure at resume -> Terminal (distinct from abandon).
        let record = g.classes.get(&env.fact_class).map(|v| v.0.clone());
        let record = match record {
            Some(r) => r,
            None => return Ok(ResumeOutcome::InvalidSignal),
        };
        // Nonce is consumed only once the signal has validated and the
        // class exists (no burn on lookup failure).
        g.used_nonces.insert(sig.nonce.clone());
        let reval = if record.conflict_class == ConflictClass::AppendOnlyUnion {
            Self::append_apply(&mut g, &env, &payload)
        } else {
            Self::classify_apply(&mut g, &env, &payload)
        };
        if let Err(code) = reval {
            if let Some(ua_code) = code.strip_prefix("ua:") {
                // Still needs remedy: remain suspended, fresh challenge.
                g.touch();
                let seq = g.commit_seq;
                let fence_now = match g.dedupe.get(&key).map(|r| &r.state) {
                    Some(OpState::Accepted { fence, .. }) => *fence,
                    _ => sig.fence,
                };
                let challenge = format!(
                    "ua-{}-{}-{}-{}",
                    scope_key(&env.scope),
                    env.operation_id,
                    fence_now,
                    seq
                );
                g.suspended_challenges.insert(key.clone(), challenge);
                if let Some(rec) = g.dedupe.get_mut(&key) {
                    if let OpState::Accepted { suspended_code, .. } = &mut rec.state {
                        *suspended_code = Some(ua_code.to_string());
                    }
                }
                return Ok(ResumeOutcome::StillSuspended {
                    code: ua_code.to_string(),
                });
            }
            let definitive = record.ua_guarantee == UaGuarantee::Strong
                && Self::class_eligibility(&g, &env.fact_class);
            g.touch();
            let seq = g.commit_seq;
            if let Some(rec) = g.dedupe.get_mut(&key) {
                if let OpState::Accepted { fence, .. } = &mut rec.state {
                    *fence += 1;
                }
                rec.state = OpState::Terminal {
                    code: code.clone(),
                    definitive,
                };
                rec.finished_seq = seq;
            }
            g.suspended_challenges.remove(&key);
            return Ok(ResumeOutcome::Terminal { code, definitive });
        }
        if collapse || record.apply_mode == ApplyMode::SyncApply {
            return Ok(
                match self.apply_captured(&mut g, &key, &env, &payload, false) {
                    ExecuteOutcome::Applied {
                        canonical,
                        revision,
                    } => ResumeOutcome::Applied {
                        canonical,
                        revision,
                    },
                    ExecuteOutcome::Terminal { code, definitive } => {
                        ResumeOutcome::Terminal { code, definitive }
                    }
                    ExecuteOutcome::Suspended { code } => ResumeOutcome::StillSuspended { code },
                    _ => ResumeOutcome::Resumed,
                },
            );
        }
        if let Some(rec) = g.dedupe.get_mut(&key) {
            if let OpState::Accepted {
                capable,
                fence,
                suspended_code,
                ..
            } = &mut rec.state
            {
                *capable = true;
                *fence += 1;
                *suspended_code = None;
            }
        }
        g.suspended_challenges.remove(&key);
        g.touch();
        Ok(ResumeOutcome::Resumed)
    }

    /// Principal abandonment of a UA-suspended operation
    /// (payload-changing remedy exit, I6.2(f)) or of a capable
    /// operation (I10.2). ART-issued operations cannot be abandoned.
    pub fn abandon(&self, scope: &RecordScope, operation_id: &str, sig: &Signal) -> bool {
        let abandoned = self.abandon_inner(scope, operation_id, sig);
        if abandoned && self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::Abandoned);
            evidence.generation = Self::scope_generation(scope);
            self.emit_server_truth(
                EvidenceKind::Transition,
                "abandoned",
                Some(DiagnosticOutcome::Succeeded),
                evidence,
                EntityRef {
                    operation_id: Some(operation_id.to_string()),
                    scope: Self::scope_entity(scope),
                    ..Default::default()
                },
            );
        }
        abandoned
    }

    fn abandon_inner(&self, scope: &RecordScope, operation_id: &str, sig: &Signal) -> bool {
        let mut g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(scope), operation_id.to_string());
        let suspended = matches!(
            g.dedupe.get(&key).map(|r| &r.state),
            Some(OpState::Accepted { capable: false, .. })
        );
        if suspended {
            if !Self::check_signal(&g, &key, sig, true) {
                return false;
            }
        } else if !Self::check_signal(&g, &key, sig, false) {
            return false;
        }
        if matches!(
            g.dedupe.get(&key).map(|r| &r.state),
            Some(OpState::Accepted {
                art_issued: true,
                ..
            })
        ) {
            return false;
        }
        g.used_nonces.insert(sig.nonce.clone());
        g.suspended_challenges.remove(&key);
        let code = if suspended {
            "UA_superseded"
        } else {
            "abandoned"
        };
        // Definitive only under strong-class + eligibility (I10.3(d)
        // derivation list) — never hardcoded true.
        let definitive = g
            .envelope_of(&key)
            .and_then(|(e, _, _)| g.classes.get(&e.fact_class).map(|v| v.0.clone()))
            .is_some_and(|r| {
                r.ua_guarantee == UaGuarantee::Strong && Self::class_eligibility(&g, &r.fact_class)
            });
        g.touch();
        let seq = g.commit_seq;
        if let Some(rec) = g.dedupe.get_mut(&key) {
            if let OpState::Accepted { fence, .. } = &mut rec.state {
                *fence += 1;
            }
            rec.state = OpState::Terminal {
                code: code.to_string(),
                definitive,
            };
            rec.finished_seq = seq;
        }
        g.touch();
        true
    }

    /// Scope-generation rotation with disposition of pending
    /// `Accepted` operations (I9.2(c)): ART-issued pending ops drain
    /// (apply); a quarantined ART op blocks rotation
    /// (`Err("art_pending")`, abort counted — head unchanged).
    pub fn rotate_generation(&self, namespace: &str, new_generation: u64) -> Result<u64, String> {
        let result = self.rotate_generation_inner(namespace, new_generation);
        if self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::GenerationRotated);
            match &result {
                Ok(revision) => {
                    // rotate_generation returns the new revision;
                    // the rotated-to generation is the parameter.
                    evidence.generation = Some(new_generation);
                    evidence.revision = Some(*revision);
                    self.emit_server_truth(
                        EvidenceKind::Transition,
                        "generation_rotated",
                        Some(DiagnosticOutcome::Succeeded),
                        evidence,
                        EntityRef {
                            scope: Some(ScopeEntity {
                                namespace: namespace.to_string(),
                                generation: new_generation,
                            }),
                            ..Default::default()
                        },
                    );
                }
                Err(_) => {
                    evidence.generation = Some(new_generation);
                    self.emit_server_truth(
                        EvidenceKind::Outcome,
                        "rotation_failed",
                        Some(DiagnosticOutcome::Failed),
                        evidence,
                        EntityRef {
                            scope: Some(ScopeEntity {
                                namespace: namespace.to_string(),
                                generation: new_generation,
                            }),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        result
    }

    fn rotate_generation_inner(&self, namespace: &str, new_generation: u64) -> Result<u64, String> {
        let mut g = self.inner.lock().unwrap();
        let head = g.head_of(namespace);
        if new_generation <= head {
            return Err("generation_not_advancing".into());
        }
        if g.unavailable.contains(&(namespace.to_string(), head)) {
            return Err("rotation_unavailable".into());
        }
        let old_scope_key = scope_key(&RecordScope::namespace(namespace, head));
        // Quarantined ART records under the old generation block rotation
        // until dispositioned (I1.5 incident consequence) — abort counted
        // cumulatively per old generation.
        let quarantined = g
            .dedupe
            .iter()
            .any(|((sk, _), r)| sk == &old_scope_key && matches!(r.state, OpState::Quarantined));
        if quarantined {
            let count = g
                .abort_counts
                .entry((namespace.to_string(), head))
                .or_insert(0);
            *count += 1;
            if *count >= ROTATION_ABORT_BOUND {
                g.unavailable.insert((namespace.to_string(), head));
            }
            g.touch();
            return Err("art_pending_quarantined".into());
        }
        // Collect pending Accepted under old generation.
        let pending: Vec<ScopedId> = g
            .dedupe
            .iter()
            .filter(|((scope_k, _), rec)| {
                scope_k == &old_scope_key && matches!(rec.state, OpState::Accepted { .. })
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in &pending {
            let art = matches!(
                g.dedupe.get(key).map(|r| &r.state),
                Some(OpState::Accepted {
                    art_issued: true,
                    ..
                })
            );
            let (env, _cmd, payload) = match g.envelope_of(key) {
                Some(e) => e.clone(),
                None => continue,
            };
            let class = g.classes.get(&env.fact_class).map(|v| v.0.clone());
            let class = match class {
                Some(c) => c,
                None => continue,
            };
            if art {
                // Must drain: apply now; revalidation failure quarantines
                // and blocks rotation. Abort counted per old generation;
                // bound reached flips this generation unavailable.
                let out = self.apply_captured(&mut g, key, &env, &payload, true);
                if matches!(
                    out,
                    ExecuteOutcome::Quarantined | ExecuteOutcome::Suspended { .. }
                ) {
                    let count = g
                        .abort_counts
                        .entry((namespace.to_string(), head))
                        .or_insert(0);
                    *count += 1;
                    if *count >= ROTATION_ABORT_BOUND {
                        g.unavailable.insert((namespace.to_string(), head));
                    }
                    g.touch();
                    return Err("art_pending_quarantined".into());
                }
            } else {
                // Force revalidation/apply or terminalize (capable), or
                // terminalize suspended (rotation code, eligibility per
                // strong-class + conditional win — single lock here).
                let capable = matches!(
                    g.dedupe.get(key).map(|r| &r.state),
                    Some(OpState::Accepted { capable: true, .. })
                );
                if capable {
                    if matches!(
                        self.apply_captured(&mut g, key, &env, &payload, false),
                        ExecuteOutcome::Suspended { .. }
                    ) {
                        // Drain hit a remedy condition: disposition owns it —
                        // terminalize as rotation (DD5 decision).
                        let definitive = class.ua_guarantee == UaGuarantee::Strong
                            && Self::class_eligibility(&g, &env.fact_class);
                        g.touch();
                        let seq = g.commit_seq;
                        if let Some(rec) = g.dedupe.get_mut(key) {
                            if let OpState::Accepted { fence, .. } = &mut rec.state {
                                *fence += 1;
                            }
                            rec.state = OpState::Terminal {
                                code: "rotation".into(),
                                definitive,
                            };
                            rec.finished_seq = seq;
                        }
                        g.suspended_challenges.remove(key);
                    }
                } else {
                    let definitive = class.ua_guarantee == UaGuarantee::Strong
                        && Self::class_eligibility(&g, &env.fact_class);
                    g.touch();
                    let seq = g.commit_seq;
                    if let Some(rec) = g.dedupe.get_mut(key) {
                        if let OpState::Accepted { fence, .. } = &mut rec.state {
                            *fence += 1;
                        }
                        rec.state = OpState::Terminal {
                            code: "rotation".into(),
                            definitive,
                        };
                        rec.finished_seq = seq;
                    }
                    g.suspended_challenges.remove(key);
                }
            }
        }
        g.gen_head.insert(namespace.to_string(), new_generation);
        g.boundary_epoch += 1;
        g.revision += 1;
        let rev = g.revision;
        g.log.push(LogEntry {
            revision: rev,
            scope: RecordScope::namespace(namespace, new_generation),
            fact_class: String::new(),
            entity_id: String::new(),
            state: None,
            deleted: false,
        });
        g.abort_counts.remove(&(namespace.to_string(), head));
        g.touch();
        Ok(rev)
    }

    pub fn seed_generation_head(&self, namespace: &str, generation: u64) {
        let mut g = self.inner.lock().unwrap();
        let cur_head = g.gen_head.get(namespace).copied().unwrap_or(generation);
        // Seeding must not bypass a standing rotation-unavailable
        // declaration or strand quarantined records under the current
        // head (N4): seeding past those is a no-op for the head value.
        let blocked = g.unavailable.contains(&(namespace.to_string(), cur_head))
            || g.dedupe.iter().any(|((sk, _), r)| {
                sk == &scope_key(&RecordScope::namespace(namespace, cur_head))
                    && matches!(r.state, OpState::Quarantined)
            });
        if blocked && generation > cur_head {
            g.touch();
            return;
        }
        // Monotone deployment act: never lowers the head.
        let cur = g
            .gen_head
            .entry(namespace.to_string())
            .or_insert(generation);
        if generation > *cur {
            *cur = generation;
        }
        g.touch();
    }

    pub fn rotation_unavailable(&self, namespace: &str) -> bool {
        let g = self.inner.lock().unwrap();
        let head = g.gen_head.get(namespace).copied().unwrap_or(0);
        g.unavailable.contains(&(namespace.to_string(), head))
    }

    /// Full purge of finished records to minimal tombstones (single
    /// transaction per record on its dedupe key — here one lock).
    pub fn downgrade_before(&self, before_seq: u64) {
        let mut g = self.inner.lock().unwrap();
        let keys: Vec<ScopedId> = g
            .dedupe
            .iter()
            .filter(|(_, r)| {
                r.finished_seq < before_seq
                    && matches!(r.state, OpState::Applied { .. } | OpState::Terminal { .. })
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            if let Some(rec) = g.dedupe.remove(&key) {
                let outcome = match &rec.state {
                    OpState::Applied { revision, .. } => MinimalOutcome::Applied {
                        revision: *revision,
                    },
                    OpState::Terminal {
                        code, definitive, ..
                    } => MinimalOutcome::Terminal {
                        code: code.clone(),
                        definitive: *definitive,
                    },
                    _ => continue,
                };
                g.minimal.insert(
                    key,
                    MinimalTombstone {
                        fingerprint_digest: fingerprint_digest(&rec.fingerprint),
                        alg_id: FINGERPRINT_ALG.to_string(),
                        incarnation: rec.incarnation,
                        outcome,
                        created_seq: rec.finished_seq,
                    },
                );
            }
        }
        g.boundary_epoch += 1;
        g.touch();
    }

    /// Minimal-tombstone expiry: marks ids expired (chain break).
    pub fn expire_minimal_before(&self, before_seq: u64) {
        let mut g = self.inner.lock().unwrap();
        let keys: Vec<ScopedId> = g
            .minimal
            .iter()
            .filter(|(_, t)| t.created_seq < before_seq)
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            g.minimal.remove(&key);
            g.expired_ids.insert(key.clone());
            // Coupled presentation records purge with their basis;
            // incarnation/envelope/challenge residue purges too, so
            // rebirth allocates a fresh incarnation (I6.2(b)).
            g.presentations.retain(|(k, _), _| k != &key);
            g.incarnation_of.remove(&key);
            g.envelopes.remove(&key);
            g.suspended_challenges.remove(&key);
        }
        g.boundary_epoch += 1;
        g.touch();
    }

    pub fn snapshot(&self, principal: &str, scope: &RecordScope) -> Result<Snapshot, AccessError> {
        let g = self.inner.lock().unwrap();
        if !Self::has_grant(&g, principal, scope) {
            return Err(AccessError::Revoked);
        }
        let entities = g
            .entities
            .iter()
            .filter(|((sc, _, _), _)| sc == &scope_key(scope))
            .map(|((_, fc, eid), st)| (fc.clone(), eid.clone(), st.clone()))
            .collect();
        Ok(Snapshot {
            contract: g.contract,
            revision: g.revision,
            entities,
        })
    }

    pub fn catch_up(
        &self,
        principal: &str,
        scope: &RecordScope,
        since: u64,
    ) -> Result<CatchUp, AccessError> {
        let result = self.catch_up_inner(principal, scope, since);
        if self.diagnostic_enabled() {
            let mut evidence = ServerTruthEvidence::new(ServerTruthPhase::CatchUp);
            evidence.generation = Self::scope_generation(scope);
            match &result {
                Ok(catch_up) if !catch_up.entries.is_empty() => {
                    evidence.entry_count = catch_up.entries.len();
                    evidence.revision = Some(catch_up.to_revision);
                    self.emit_server_truth(
                        EvidenceKind::Decision,
                        "catch_up",
                        Some(DiagnosticOutcome::Succeeded),
                        evidence,
                        EntityRef {
                            scope: Self::scope_entity(scope),
                            ..Default::default()
                        },
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    self.emit_server_truth(
                        EvidenceKind::GateRejected,
                        error.code(),
                        Some(DiagnosticOutcome::Rejected),
                        evidence,
                        EntityRef {
                            scope: Self::scope_entity(scope),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        result
    }

    fn catch_up_inner(
        &self,
        principal: &str,
        scope: &RecordScope,
        since: u64,
    ) -> Result<CatchUp, AccessError> {
        let g = self.inner.lock().unwrap();
        if !Self::has_grant(&g, principal, scope) {
            return Err(AccessError::Revoked);
        }
        if since == 0 && g.revision > 0 {
            return Err(AccessError::NeedsSnapshot);
        }
        if since > g.revision {
            return Err(AccessError::FutureRevision);
        }
        let entries: Vec<LogEntry> = g
            .log
            .iter()
            .filter(|e| &e.scope == scope && e.revision > since)
            .cloned()
            .collect();
        Ok(CatchUp {
            entries,
            to_revision: g.revision,
        })
    }

    /// Status query (T4 / I2.5): presentation axis first, then canonical.
    /// Non-recording: queries never create presentation records.
    pub fn status(
        &self,
        scope: &RecordScope,
        operation_id: &str,
        presented_fp: &str,
    ) -> StatusOutcome {
        let g = self.inner.lock().unwrap();
        let key: ScopedId = (scope_key(scope), operation_id.to_string());
        let current_incarnation = g
            .dedupe
            .get(&key)
            .map(|r| r.incarnation)
            .or_else(|| g.minimal.get(&key).map(|t| t.incarnation));
        if let Some(rec) = g
            .presentations
            .get(&(key.clone(), fingerprint_digest(presented_fp)))
            .filter(|r| r.alg_id == FINGERPRINT_ALG && Some(r.incarnation) == current_incarnation)
        {
            return StatusOutcome::Presentation {
                code: "fingerprint_mismatch".into(),
                definitive: rec.definitive,
            };
        }
        if let Some(rec) = g.dedupe.get(&key) {
            return match &rec.state {
                OpState::Accepted {
                    capable,
                    art_issued,
                    suspended_code,
                    ..
                } => {
                    if *capable {
                        StatusOutcome::Accepted {
                            art_issued: *art_issued,
                        }
                    } else {
                        let fc = g
                            .envelope_of(&key)
                            .map(|e| e.0.fact_class.clone())
                            .unwrap_or_default();
                        let guarantee = g
                            .classes
                            .get(&fc)
                            .map(|v| v.0.ua_guarantee)
                            .unwrap_or(UaGuarantee::Strong);
                        StatusOutcome::Suspended {
                            code: suspended_code.clone().unwrap_or_default(),
                            guarantee,
                        }
                    }
                }
                OpState::Applied { revision, .. } => StatusOutcome::Applied {
                    // Status answers never carry canonical payload (I2.5
                    // digest-form surface); hosts fetch via snapshot/
                    // catch-up under grant. `canonical: None` here means
                    // "not carried in this answer", for both tiers.
                    canonical: None,
                    revision: *revision,
                    reduced: false,
                },
                OpState::Terminal {
                    code, definitive, ..
                } => StatusOutcome::Terminal {
                    code: code.clone(),
                    definitive: *definitive,
                },
                OpState::Quarantined => StatusOutcome::Quarantined,
            };
        }
        if let Some(min) = g.minimal.get(&key) {
            return match &min.outcome {
                MinimalOutcome::Applied { revision } => StatusOutcome::Applied {
                    canonical: None,
                    revision: *revision,
                    reduced: true,
                },
                MinimalOutcome::Terminal { code, definitive } => StatusOutcome::Terminal {
                    code: code.clone(),
                    definitive: *definitive,
                },
            };
        }
        StatusOutcome::Unknown
    }

    /// Minimal-tombstone metadata (incarnation, fingerprint algorithm)
    /// for hosts composing status answers at the minimal tier.
    pub fn minimal_tombstone_info(
        &self,
        scope: &RecordScope,
        operation_id: &str,
    ) -> Option<(u64, String)> {
        let g = self.inner.lock().unwrap();
        g.minimal
            .get(&(scope_key(scope), operation_id.to_string()))
            .map(|t| (t.incarnation, t.alg_id.clone()))
    }

    /// Canonical fingerprint echo for host digest comparison (I2.5):
    /// returns the digest form of the stored fingerprint — hosts
    /// compare digests, never exact bytes.
    pub fn canonical_fingerprint(&self, scope: &RecordScope, operation_id: &str) -> Option<String> {
        let g = self.inner.lock().unwrap();
        g.dedupe
            .get(&(scope_key(scope), operation_id.to_string()))
            .map(|r| fingerprint_digest(&r.fingerprint))
    }
}

impl Inner {
    fn envelope_of(&self, key: &ScopedId) -> Option<&(Envelope, String, String)> {
        self.envelopes.get(key)
    }
}

/// Intern a server code string to a `&'static str` without leaking
/// per call: known server codes map to literals; unknown (host
/// validator) codes leak once per distinct code via the cache.
fn intern_code(code: &str) -> &'static str {
    match code {
        "conflict_rejected" => "conflict_rejected",
        "generation_stale" => "generation_stale",
        "fingerprint_mismatch" => "fingerprint_mismatch",
        "unknown_fact_class" => "unknown_fact_class",
        "contract_version" => "contract_version",
        "delete_not_supported" => "delete_not_supported",
        "append_only" => "append_only",
        "needs_remedy" => "needs_remedy",
        "rotation" => "rotation",
        "abandoned" => "abandoned",
        "UA_superseded" => "UA_superseded",
        "generation_abandoned" => "generation_abandoned",
        "validator_panic" => "validator_panic",
        _ => {
            static CACHE: std::sync::OnceLock<
                std::sync::Mutex<std::collections::HashMap<String, &'static str>>,
            > = std::sync::OnceLock::new();
            let cache =
                CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
            let mut guard = cache.lock().unwrap();
            if let Some(p) = guard.get(code) {
                return *p;
            }
            let leaked: &'static str = Box::leak(code.to_string().into_boxed_str());
            guard.insert(code.to_string(), leaked);
            leaked
        }
    }
}

/// Host bridge: classify a server response into frozen delivery
/// outcomes. Authenticity/correlation verification is the host
/// adapter's duty at this boundary (spec I8.4); this mapping is the
/// conforming-classification reference.
pub fn deliver_via_server(
    server: &ServerTruth,
    intent: &DeliveryIntent,
    env: &Envelope,
) -> TransportOutcome {
    match server.receive(intent, env) {
        ReceiveOutcome::Applied { .. } => TransportOutcome::Applied,
        ReceiveOutcome::ReducedApplied { .. } => {
            // Fetch-before-completion (I10.3(d)): reduced evidence must
            // not be presented to a frozen completion path until the
            // host fetched canonical state. The bridge cannot fetch
            // (no principal/grant context), so it withholds completion
            // as Progress; the host fetches, then presents via
            // record_completion/reconcile.
            TransportOutcome::Progress {
                next_attempt_at_ms: 0,
            }
        }
        ReceiveOutcome::Accepted { art_issued } => {
            if art_issued {
                TransportOutcome::AcceptedResponsibilityTransferred
            } else {
                TransportOutcome::Progress {
                    next_attempt_at_ms: 0,
                }
            }
        }
        ReceiveOutcome::Terminal { code, definitive } => {
            let leaked: &'static str = intern_code(&code);
            if definitive {
                TransportOutcome::DefinitivelyNotApplied { code: leaked }
            } else {
                TransportOutcome::Terminal { code: leaked }
            }
        }
        ReceiveOutcome::UserActionable { code } => {
            let leaked: &'static str = intern_code(&code);
            TransportOutcome::UserActionable { code: leaked }
        }
        ReceiveOutcome::FutureGeneration => TransportOutcome::Retryable {
            code: "future_generation",
            next_attempt_at_ms: 0,
        },
        ReceiveOutcome::Quarantined => TransportOutcome::Unknown {
            code: "quarantined",
            next_attempt_at_ms: 0,
        },
    }
}

/// Map a server status answer to reconcile evidence (host duty:
/// fetch canonical state before presenting reduced `Applied`).
pub fn status_evidence(
    server: &ServerTruth,
    scope: &RecordScope,
    operation_id: &str,
    presented_fp: &str,
    attempted_generation: u64,
    observed_at_ms: i64,
    evidence_ref: &str,
) -> Option<StartedEvidence> {
    let mk = |outcome: ExternalOutcome, source| StartedEvidence {
        operation_id: operation_id.to_string(),
        scope: scope.clone(),
        attempted_generation,
        outcome,
        source,
        observed_at_ms,
        evidence_ref: evidence_ref.to_string(),
    };
    let downstream = || crate::delivery::EvidenceSource::DownstreamStatus {
        authority_id: server.authority_id(),
    };
    match server.status(scope, operation_id, presented_fp) {
        StatusOutcome::Applied { reduced: false, .. } => {
            Some(mk(ExternalOutcome::Applied, downstream()))
        }
        // Reduced Applied: host must fetch canonical state first
        // (fetch-before-completion) — never construct evidence here.
        StatusOutcome::Applied { reduced: true, .. } => None,
        // Suspended has no frozen landing (I6.2(e): never construct
        // UA answers into StartedEvidence).
        StatusOutcome::Suspended { .. } => None,
        StatusOutcome::Accepted { .. } => Some(mk(ExternalOutcome::StillUncertain, downstream())),
        StatusOutcome::Terminal {
            definitive: true, ..
        }
        | StatusOutcome::Presentation {
            definitive: true, ..
        } => Some(mk(ExternalOutcome::NotApplied, downstream())),
        _ => None,
    }
}

/// Client-side catch-up applicator (spec I5.5): checkpoint-atomic
/// application in revision order, per-entity pending hold/rebase.
#[derive(Clone, Debug, Default)]
pub struct ClientProjection {
    pub cursor: u64,
    entities: BTreeMap<(String, String), EntityState>,
    pending: HashSet<(String, String)>,
    deferred: BTreeMap<(String, String), Vec<LogEntry>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckpointError {
    Gap,
    OutOfOrder,
}

impl ClientProjection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entity(&self, fact_class: &str, entity_id: &str) -> Option<&EntityState> {
        self.entities
            .get(&(fact_class.to_string(), entity_id.to_string()))
    }

    pub fn is_pending(&self, fact_class: &str, entity_id: &str) -> bool {
        self.pending
            .contains(&(fact_class.to_string(), entity_id.to_string()))
    }

    pub fn mark_pending(&mut self, fact_class: &str, entity_id: &str) {
        self.pending
            .insert((fact_class.to_string(), entity_id.to_string()));
    }

    /// Apply a whole checkpoint atomically. `hold` decides per entity
    /// whether server state is deferred (Hold) or applied while the
    /// pending marker remains (Rebase — host policy chooses by
    /// returning false and keeping the marker via `mark_pending`
    /// semantics in the host; here `hold == true` defers).
    pub fn apply_checkpoint(
        &mut self,
        entries: &[LogEntry],
        to_revision: u64,
        complete: bool,
        hold: &dyn Fn(&str, &str) -> bool,
    ) -> Result<(), CheckpointError> {
        if !complete {
            return Err(CheckpointError::Gap);
        }
        let mut sorted = entries.to_vec();
        sorted.sort_by_key(|e| e.revision);
        if sorted.windows(2).any(|w| w[0].revision >= w[1].revision) {
            return Err(CheckpointError::OutOfOrder);
        }
        if sorted.iter().any(|e| e.revision <= self.cursor) {
            return Err(CheckpointError::OutOfOrder);
        }
        // Atomic: work on a clone, swap on success.
        let mut next = self.clone();
        for e in &sorted {
            if e.entity_id.is_empty() {
                continue; // membership/rotation entries: cursor only
            }
            let key = (e.fact_class.clone(), e.entity_id.clone());
            if next.pending.contains(&key) && hold(&e.fact_class, &e.entity_id) {
                next.deferred.entry(key).or_default().push(e.clone());
                continue;
            }
            if let Some(st) = &e.state {
                next.entities.insert(key, st.clone());
            }
        }
        next.cursor = to_revision;
        *self = next;
        Ok(())
    }

    /// Resolve a pending entity: apply deferred entries in revision
    /// order and clear the marker.
    pub fn resolve_pending(&mut self, fact_class: &str, entity_id: &str) {
        let key = (fact_class.to_string(), entity_id.to_string());
        self.pending.remove(&key);
        if let Some(mut entries) = self.deferred.remove(&key) {
            entries.sort_by_key(|e| e.revision);
            for e in entries {
                if let Some(st) = e.state {
                    self.entities.insert(key.clone(), st);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
