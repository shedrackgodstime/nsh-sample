//! Development diagnostics: shared session, evidence, and sink
//! contracts (Module 9, docs/module9-diagnostics-contract.md).
//!
//! Diagnostics are observational only: producing evidence never
//! changes application behaviour, decisions, or outcomes, at any
//! level, with any sink — including a failing one. Producers build
//! unstamped drafts; the shared `DiagnosticsHandle` stamps the
//! session group (`session_id`, `seq`, `elapsed_ms`) at `record()`
//! time, so sequence is acceptance order for one session, never
//! causal order and never comparable across sessions. Evidence
//! carries stable reason codes and typed module-owned detail; no
//! raw errors, payloads, or secrets. There is no persistence and
//! no reset in this layer: retention beyond the bounded in-memory
//! [`BoundedFeedSink`] is a host choice behind the
//! `DiagnosticSink` port.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::command::{CommandPhase, DeliveryState};
use crate::delivery::{ExternalCertainty, RecordScope, TerminalKind};
use crate::fetch_orchestration::admission::AdmissionDenial;
use crate::fetch_orchestration::{CancelReason, FetchClass};
use crate::lifecycle::{AttemptOutcome, FailureAction, RecoveryDecision, WaitingReason, WorkState};
use crate::query::{Activity, Availability, DataOrigin, Freshness, Problem, Recovery};
use crate::server_truth::ConflictClass;

pub mod analysis;

mod feed;

pub use feed::{BoundedFeedSink, FeedSnapshot};

/// Richness level of one session, fixed at composition (§8.1).
/// `Off` constructs and stamps nothing; `Light` is envelope
/// evidence; `Full` adds typed decision detail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Off,
    Light,
    Full,
}

/// Owning module of an evidence record. Cross-module filtering
/// language; precise semantics live in the typed detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Query,
    Command,
    Delivery,
    Lifecycle,
    Readiness,
    Composition,
    Fetch,
    ServerTruth,
    Host,
}

impl Module {
    pub fn code(self) -> &'static str {
        match self {
            Module::Query => "query",
            Module::Command => "command",
            Module::Delivery => "delivery",
            Module::Lifecycle => "lifecycle",
            Module::Readiness => "readiness",
            Module::Composition => "composition",
            Module::Fetch => "fetch",
            Module::ServerTruth => "server_truth",
            Module::Host => "host",
        }
    }
}

/// What kind of fact a record is. Distinct from `Outcome`: a
/// start/claim transition is not a success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceKind {
    Transition,
    Decision,
    GateRejected,
    Outcome,
    IoOutcome,
    FaultInjected,
}

impl EvidenceKind {
    pub fn code(self) -> &'static str {
        match self {
            EvidenceKind::Transition => "transition",
            EvidenceKind::Decision => "decision",
            EvidenceKind::GateRejected => "gate_rejected",
            EvidenceKind::Outcome => "outcome",
            EvidenceKind::IoOutcome => "io_outcome",
            EvidenceKind::FaultInjected => "fault_injected",
        }
    }
}

/// Broad outcome grouping for filtering. Precise terminal
/// semantics stay in module detail (e.g. delivery terminal kinds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Rejected,
    Failed,
    Deferred,
    Suppressed,
    StaleIgnored,
}

impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Outcome::Succeeded => "succeeded",
            Outcome::Rejected => "rejected",
            Outcome::Failed => "failed",
            Outcome::Deferred => "deferred",
            Outcome::Suppressed => "suppressed",
            Outcome::StaleIgnored => "stale_ignored",
        }
    }
}

/// Declared honesty kind of a session (§8.5). Host-declared; the
/// core cannot verify it and never upgrades it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    Live,
    Test,
    Simulation,
}

/// Kind of clock backing a stamp source (§8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockKind {
    RealMonotonic,
    Virtual,
    Fixed,
}

/// Injectable monotonic millisecond source for stamping.
pub trait StampSource: Send + Sync {
    fn monotonic_ms(&self) -> u64;
    fn kind(&self) -> ClockKind;
}

/// Real monotonic source: milliseconds since this source was created.
#[derive(Debug)]
pub struct RealStampSource {
    started: Instant,
}

impl RealStampSource {
    pub fn new() -> Self {
        RealStampSource {
            started: Instant::now(),
        }
    }
}

impl StampSource for RealStampSource {
    fn monotonic_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn kind(&self) -> ClockKind {
        ClockKind::RealMonotonic
    }
}

impl Default for RealStampSource {
    fn default() -> Self {
        Self::new()
    }
}

/// Deterministic manual source for tests and simulation: time
/// moves only when the holder advances it.
#[derive(Debug)]
pub struct ManualStampSource {
    now_ms: AtomicU64,
    kind: ClockKind,
}

impl ManualStampSource {
    /// Manual source declared `Virtual` (simulation timebase).
    pub fn new(start_ms: u64) -> Self {
        ManualStampSource {
            now_ms: AtomicU64::new(start_ms),
            kind: ClockKind::Virtual,
        }
    }

    /// Manual source declared `Fixed` (test timebase).
    pub fn fixed(start_ms: u64) -> Self {
        ManualStampSource {
            now_ms: AtomicU64::new(start_ms),
            kind: ClockKind::Fixed,
        }
    }

    pub fn advance(&self, delta_ms: u64) {
        self.now_ms.fetch_add(delta_ms, Ordering::Relaxed);
    }

    pub fn set(&self, now_ms: u64) {
        self.now_ms.store(now_ms, Ordering::Relaxed);
    }
}

impl StampSource for ManualStampSource {
    fn monotonic_ms(&self) -> u64 {
        self.now_ms.load(Ordering::Relaxed)
    }

    fn kind(&self) -> ClockKind {
        self.kind
    }
}

/// Mints session identities. Opaque strings, never parsed.
pub trait SessionIdSource: Send + Sync {
    fn next_id(&self) -> String;
}

/// Live source following the instance-id precedent in
/// `lifecycle` (`pid:counter:nanos`). Never use for simulation.
/// The counter is process-global (like lifecycle's instance
/// sequence) so distinct sources in one process cannot collide
/// within one clock tick.
#[derive(Debug, Default)]
pub struct LiveSessionIdSource;

static NEXT_LIVE_SESSION: AtomicU64 = AtomicU64::new(0);

impl SessionIdSource for LiveSessionIdSource {
    fn next_id(&self) -> String {
        let seq = NEXT_LIVE_SESSION.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{}:{}:{}", std::process::id(), seq, nanos)
    }
}

/// Always mints the same id (deterministic tests).
#[derive(Debug, Clone)]
pub struct FixedSessionIdSource {
    id: String,
}

impl FixedSessionIdSource {
    pub fn new(id: impl Into<String>) -> Self {
        FixedSessionIdSource { id: id.into() }
    }
}

impl SessionIdSource for FixedSessionIdSource {
    fn next_id(&self) -> String {
        self.id.clone()
    }
}

/// Host-supplied build identity (§8.2). `None` fields mean the
/// host cannot supply them — stated unknown, never invented.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildIdentity {
    pub app_version: Option<String>,
    pub source_revision: Option<String>,
    pub target: Option<String>,
}

/// Creation-time facts of one session, retained independently of
/// evidence retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHeader {
    pub session_id: String,
    pub kind: SessionKind,
    pub clock_kind: ClockKind,
    pub level: Level,
    pub build: BuildIdentity,
}

/// Everything a session needs from its host at composition.
pub struct SessionConfig {
    pub kind: SessionKind,
    pub level: Level,
    pub stamp_source: Arc<dyn StampSource>,
    pub id_source: Arc<dyn SessionIdSource>,
    pub build: BuildIdentity,
}

impl SessionConfig {
    /// Live session: real monotonic clock + live ids.
    pub fn live(level: Level, build: BuildIdentity) -> Self {
        SessionConfig {
            kind: SessionKind::Live,
            level,
            stamp_source: Arc::new(RealStampSource::new()),
            id_source: Arc::new(LiveSessionIdSource::default()),
            build,
        }
    }

    /// Deterministic test session: fixed manual clock, fixed id,
    /// unknown build identity. Advance time by constructing a
    /// custom config around a retained `ManualStampSource`.
    pub fn test(level: Level) -> Self {
        SessionConfig {
            kind: SessionKind::Test,
            level,
            stamp_source: Arc::new(ManualStampSource::fixed(0)),
            id_source: Arc::new(FixedSessionIdSource::new("test-session")),
            build: BuildIdentity::default(),
        }
    }
}

/// Shared session state behind every handle clone: header,
/// sequence counter, and stamp source. Opaque by design.
pub struct SessionCore {
    header: SessionHeader,
    session_id: Arc<str>,
    stamp_source: Arc<dyn StampSource>,
    start_ms: u64,
    next_seq: AtomicU64,
}

impl SessionCore {
    pub(crate) fn new(config: SessionConfig) -> Self {
        let start_ms = config.stamp_source.monotonic_ms();
        let session_id_string = config.id_source.next_id();
        let header = SessionHeader {
            clock_kind: config.stamp_source.kind(),
            session_id: session_id_string.clone(),
            kind: config.kind,
            level: config.level,
            build: config.build,
        };
        SessionCore {
            session_id: Arc::from(session_id_string.as_str()),
            header,
            stamp_source: config.stamp_source,
            start_ms,
            next_seq: AtomicU64::new(0),
        }
    }

    pub fn header(&self) -> &SessionHeader {
        &self.header
    }

    pub fn id(&self) -> &str {
        &self.header.session_id
    }

    /// Number of records stamped so far in this session.
    pub fn current_seq(&self) -> u64 {
        self.next_seq.load(Ordering::Relaxed)
    }

    pub(crate) fn stamp_next(&self) -> Stamp {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let elapsed_ms = self
            .stamp_source
            .monotonic_ms()
            .saturating_sub(self.start_ms);
        Stamp {
            session_id: Arc::clone(&self.session_id),
            seq,
            elapsed_ms,
        }
    }
}

/// Handle-assigned stamp group. Producers leave the default
/// (zeroed) stamp on drafts; the handle overwrites it at
/// `record()` time when the level is enabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub session_id: Arc<str>,
    pub seq: u64,
    pub elapsed_ms: u64,
}

/// A claim identity as recorded in evidence (token + generation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimEntity {
    pub token: String,
    pub generation: u64,
}

/// A scope identity as recorded in evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeEntity {
    pub namespace: String,
    pub generation: u64,
}

/// A source-event identity as recorded in evidence (own shape;
/// diagnostics stays a leaf contract).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEventEntity {
    pub source: String,
    pub event_id: String,
}

/// Structured entity references for one record. Only the roles
/// relevant to the producing module are filled; operation,
/// attempt, and claim are never conflated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityRef {
    pub operation_id: Option<String>,
    pub attempt_id: Option<String>,
    pub claim: Option<ClaimEntity>,
    pub scope: Option<ScopeEntity>,
    pub source_event: Option<SourceEventEntity>,
    /// Static query definition label (host/module supplied, no
    /// parameters). See `Query::identity` when producers land.
    pub query_label: Option<&'static str>,
    /// Ephemeral per-instance query id (process-local only).
    pub query_instance: Option<u64>,
    pub worker_id: Option<String>,
}

/// Command evidence detail: typed phase/delivery, stable codes
/// for rejection/failure/problems travel in the envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEvidence {
    pub command: &'static str,
    pub phase: CommandPhase,
    pub delivery: Option<DeliveryState>,
}

/// Query evidence detail: the typed snapshot classifications at
/// publication time (data itself never travels in evidence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryEvidence {
    pub availability: Availability,
    pub freshness: Freshness,
    pub activity: Activity,
    pub problem: Problem,
    pub recovery: Recovery,
    pub origin: DataOrigin,
}

/// Host evidence detail for producers outside `app-model`
/// (repository writes, refreshes, host-reported facts): the
/// host’s own operation/category vocabularies, as stable codes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEvidence {
    pub operation: &'static str,
    pub category_code: &'static str,
    pub changed_key_codes: Vec<&'static str>,
}

/// Lifecycle phase a delivery record describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryPhase {
    Enqueued,
    Claimed,
    Started,
    Finished,
    Reconciled,
    Released,
    Resumed,
    Purged,
}

impl DeliveryPhase {
    pub fn code(self) -> &'static str {
        match self {
            DeliveryPhase::Enqueued => "enqueued",
            DeliveryPhase::Claimed => "claimed",
            DeliveryPhase::Started => "started",
            DeliveryPhase::Finished => "finished",
            DeliveryPhase::Reconciled => "reconciled",
            DeliveryPhase::Released => "released",
            DeliveryPhase::Resumed => "resumed",
            DeliveryPhase::Purged => "purged",
        }
    }
}

/// Delivery evidence detail: typed phase/scope/certainty/terminal
/// facts. Claim token+generation and worker travel in `EntityRef`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryEvidence {
    pub phase: DeliveryPhase,
    pub scope: RecordScope,
    pub certainty: Option<ExternalCertainty>,
    pub terminal_kind: Option<TerminalKind>,
}

/// Lifecycle phase a record describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecyclePhase {
    Registered,
    Evaluated,
    Claimed,
    Running,
    Finished,
    Recovered,
}

impl LifecyclePhase {
    pub fn code(self) -> &'static str {
        match self {
            LifecyclePhase::Registered => "registered",
            LifecyclePhase::Evaluated => "evaluated",
            LifecyclePhase::Claimed => "claimed",
            LifecyclePhase::Running => "running",
            LifecyclePhase::Finished => "finished",
            LifecyclePhase::Recovered => "recovered",
        }
    }
}

/// Lifecycle evidence detail: resulting work state/waiting reason
/// and, where the boundary produced them, supervision action,
/// attempt outcome, and recovery classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleEvidence {
    pub phase: LifecyclePhase,
    pub work_state: Option<WorkState>,
    pub waiting_reason: Option<WaitingReason>,
    pub supervision: Option<FailureAction>,
    pub attempt_outcome: Option<AttemptOutcome>,
    pub recovery: Option<RecoveryDecision>,
}

/// Fetch planner phase a record describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchPhase {
    Engaged,
    Registered,
    Admitted,
    Deferred,
    Denied,
    Terminalized,
    Cancelled,
    TurnFinished,
}

impl FetchPhase {
    pub fn code(self) -> &'static str {
        match self {
            FetchPhase::Engaged => "engaged",
            FetchPhase::Registered => "registered",
            FetchPhase::Admitted => "admitted",
            FetchPhase::Deferred => "deferred",
            FetchPhase::Denied => "denied",
            FetchPhase::Terminalized => "terminalized",
            FetchPhase::Cancelled => "cancelled",
            FetchPhase::TurnFinished => "turn_finished",
        }
    }
}

/// Fetch evidence detail: effective class, typed admission
/// denial / cancel reason where the boundary produced them, and
/// turn counters (zero outside turn records).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchEvidence {
    pub phase: FetchPhase,
    pub effective_class: Option<FetchClass>,
    pub denial: Option<AdmissionDenial>,
    pub cancel_reason: Option<CancelReason>,
    pub terminalized_count: usize,
    pub violations_count: usize,
    pub preemptions_count: usize,
}

impl FetchEvidence {
    pub fn new(phase: FetchPhase) -> Self {
        FetchEvidence {
            phase,
            effective_class: None,
            denial: None,
            cancel_reason: None,
            terminalized_count: 0,
            violations_count: 0,
            preemptions_count: 0,
        }
    }
}

/// Composition spine phase a record describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositionPhase {
    ScopeBegun,
    ScopeAdopted,
    ScopeCleared,
    Guarded,
    Executed,
    Published,
    BootstrapBegun,
    BootstrapFinished,
}

impl CompositionPhase {
    pub fn code(self) -> &'static str {
        match self {
            CompositionPhase::ScopeBegun => "scope_begun",
            CompositionPhase::ScopeAdopted => "scope_adopted",
            CompositionPhase::ScopeCleared => "scope_cleared",
            CompositionPhase::Guarded => "guarded",
            CompositionPhase::Executed => "executed",
            CompositionPhase::Published => "published",
            CompositionPhase::BootstrapBegun => "bootstrap_begun",
            CompositionPhase::BootstrapFinished => "bootstrap_finished",
        }
    }
}

/// Composition evidence detail: durable generation involved,
/// bootstrap baseline fact, and receipt outcome of a sealed
/// command execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompositionEvidence {
    pub phase: CompositionPhase,
    pub generation: Option<u64>,
    pub baseline_has_data: Option<bool>,
    pub duplicate: bool,
    pub enqueued: Option<bool>,
}

impl CompositionEvidence {
    pub fn new(phase: CompositionPhase) -> Self {
        CompositionEvidence {
            phase,
            generation: None,
            baseline_has_data: None,
            duplicate: false,
            enqueued: None,
        }
    }
}

/// Server-truth authority phase a record describes. These are
/// authoritative receiver decisions, never local observations:
/// `server_code` carries the exact server terminal/remedy code
/// when the envelope reason is a coarse grouping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerTruthPhase {
    Received,
    Executed,
    Suspended,
    Resumed,
    Abandoned,
    CatchUp,
    GenerationRotated,
    Handshake,
}

impl ServerTruthPhase {
    pub fn code(self) -> &'static str {
        match self {
            ServerTruthPhase::Received => "received",
            ServerTruthPhase::Executed => "executed",
            ServerTruthPhase::Suspended => "suspended",
            ServerTruthPhase::Resumed => "resumed",
            ServerTruthPhase::Abandoned => "abandoned",
            ServerTruthPhase::CatchUp => "catch_up",
            ServerTruthPhase::GenerationRotated => "generation_rotated",
            ServerTruthPhase::Handshake => "handshake",
        }
    }
}

/// Server-truth evidence detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerTruthEvidence {
    pub phase: ServerTruthPhase,
    pub conflict_class: Option<ConflictClass>,
    pub definitive: Option<bool>,
    pub duplicate: bool,
    pub revision: Option<u64>,
    pub generation: Option<u64>,
    pub entry_count: usize,
    pub server_code: Option<String>,
}

impl ServerTruthEvidence {
    pub fn new(phase: ServerTruthPhase) -> Self {
        ServerTruthEvidence {
            phase,
            conflict_class: None,
            definitive: None,
            duplicate: false,
            revision: None,
            generation: None,
            entry_count: 0,
            server_code: None,
        }
    }
}

/// Module-owned typed payload. Additive: new modules add
/// variants; consumers must tolerate unknown variants.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EvidenceDetail {
    Command(CommandEvidence),
    Query(QueryEvidence),
    Delivery(DeliveryEvidence),
    Lifecycle(LifecycleEvidence),
    Fetch(FetchEvidence),
    Composition(CompositionEvidence),
    ServerTruth(ServerTruthEvidence),
    Host(HostEvidence),
}

/// One diagnostic fact. Construct as a draft via `EvidenceRecord::new`
/// (stamp zeroed), then hand to `DiagnosticsHandle::record`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceRecord {
    pub stamp: Stamp,
    pub module: Module,
    pub kind: EvidenceKind,
    pub outcome: Option<Outcome>,
    /// Stable machine code (compatibility contract, §4.3).
    pub reason_code: &'static str,
    pub entity: EntityRef,
    pub from: Option<&'static str>,
    pub to: Option<&'static str>,
    pub duration_ms: Option<u64>,
    pub detail: EvidenceDetail,
}

impl EvidenceRecord {
    pub fn new(
        module: Module,
        kind: EvidenceKind,
        reason_code: &'static str,
        detail: EvidenceDetail,
    ) -> Self {
        EvidenceRecord {
            stamp: Stamp::default(),
            module,
            kind,
            outcome: None,
            reason_code,
            entity: EntityRef::default(),
            from: None,
            to: None,
            duration_ms: None,
            detail,
        }
    }

    pub fn with_outcome(mut self, outcome: Outcome) -> Self {
        self.outcome = Some(outcome);
        self
    }

    pub fn with_entity(mut self, entity: EntityRef) -> Self {
        self.entity = entity;
        self
    }

    pub fn with_transition(mut self, from: &'static str, to: &'static str) -> Self {
        self.from = Some(from);
        self.to = Some(to);
        self
    }

    pub fn with_duration_ms(mut self, duration_ms: u64) -> Self {
        self.duration_ms = Some(duration_ms);
        self
    }
}

/// How strongly an inspection result’s value is known to be a
/// coherent snapshot (§7.2.4). Pinned guarantees — no class
/// implies any other class’s guarantee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consistency {
    /// Captured inside one store transaction: internally
    /// consistent exactly as far as that adapter’s transaction
    /// semantics provide — nothing stronger is claimed.
    WithinTx,
    /// Captured under one module’s atomic snapshot mechanism
    /// (one lock-held clone/read): the value is one coherent
    /// module-local view, nothing cross-module.
    PerModuleAtomic,
    /// Several modules captured sequentially: torn reads are
    /// possible; no cross-module atomicity is implied (see
    /// `bundle_coherence` for the stamp check).
    BundleSequential,
    /// Captured between deterministic simulation steps, when
    /// no concurrently running actor can mutate state: the
    /// only class that may claim a truly consistent bundle.
    /// No live producer emits this class yet.
    QuiescentStep,
}

impl Consistency {
    pub fn code(self) -> &'static str {
        match self {
            Consistency::WithinTx => "within_tx",
            Consistency::PerModuleAtomic => "per_module_atomic",
            Consistency::BundleSequential => "bundle_sequential",
            Consistency::QuiescentStep => "quiescent_step",
        }
    }
}

/// Three-state bundle coherence over shared scope stamps
/// (§7.2.4): matching stamps never prove global consistency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BundleCoherence {
    /// At least two present stamps, all equal, none missing.
    ConsistentPerStamps,
    /// Two present stamps disagree (dominates missing stamps).
    Incoherent,
    /// Fewer than two present stamps, or some stamp missing.
    Unknown,
}

impl BundleCoherence {
    pub fn code(self) -> &'static str {
        match self {
            BundleCoherence::ConsistentPerStamps => "consistent_per_stamps",
            BundleCoherence::Incoherent => "incoherent",
            BundleCoherence::Unknown => "unknown",
        }
    }
}

/// Evaluate bundle coherence from per-part scope stamps
/// (`None` = stamp unavailable for that part).
pub fn bundle_coherence(stamps: &[Option<u64>]) -> BundleCoherence {
    let mut present = stamps.iter().copied().flatten();
    let Some(first) = present.next() else {
        return BundleCoherence::Unknown;
    };
    let mut count = 1usize;
    for stamp in present {
        if stamp != first {
            return BundleCoherence::Incoherent;
        }
        count += 1;
    }
    if count >= 2 && stamps.iter().all(|s| s.is_some()) {
        BundleCoherence::ConsistentPerStamps
    } else {
        BundleCoherence::Unknown
    }
}

/// Capture-start watermark (§7.2.5): the session sequence count
/// at the moment inspection began. `at_seq` is exclusive-end:
/// records with `seq < at_seq` were stamped before capture
/// began; records at or after it may or may not be reflected in
/// the captured value. It is a correlation watermark, never a
/// snapshot revision, and never implies independently captured
/// modules shared one atomic instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureWatermark {
    pub session_id: String,
    pub at_seq: u64,
}

/// One successful inspection: value plus its pinned consistency
/// and capture metadata. Empty collections are successful
/// results with empty values — never errors, and errors are
/// never successful empty results (see `InspectionError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionResult<T> {
    pub value: T,
    pub consistency: Consistency,
    pub watermark: Option<CaptureWatermark>,
    /// Collection bound applied, when the value is a collection
    /// read under a limit. `None` = whole-snapshot read whose
    /// type is inherently bounded (no collection to truncate).
    pub limit: Option<usize>,
    pub truncated: bool,
}

impl<T> InspectionResult<T> {
    pub fn new(value: T, consistency: Consistency, watermark: Option<CaptureWatermark>) -> Self {
        InspectionResult {
            value,
            consistency,
            watermark,
            limit: None,
            truncated: false,
        }
    }

    pub fn bounded(
        value: T,
        consistency: Consistency,
        watermark: Option<CaptureWatermark>,
        limit: usize,
        truncated: bool,
    ) -> Self {
        InspectionResult {
            value,
            consistency,
            watermark,
            limit: Some(limit),
            truncated,
        }
    }

    pub fn at_seq(&self) -> Option<u64> {
        self.watermark.as_ref().map(|w| w.at_seq)
    }

    pub fn session_id(&self) -> Option<&str> {
        self.watermark.as_ref().map(|w| w.session_id.as_str())
    }
}

/// Inspection failure: deliberately small (module + stable code).
/// No raw store errors, payloads, or sensitive context cross
/// this boundary (§7.2.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionError {
    pub module: Module,
    pub code: &'static str,
}

impl InspectionError {
    pub fn new(module: Module, code: &'static str) -> Self {
        InspectionError { module, code }
    }
}

/// Loss accounting shape shared with feed implementations:
/// records presented, dropped on arrival, and evicted after
/// acceptance are three distinct counters (§8.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LossCounters {
    pub received: u64,
    pub rejected: u64,
    pub evicted: u64,
}

/// Host-chosen evidence destination. Implementations must never
/// call back into producers and must document their loss
/// behaviour; the handle additionally isolates panics.
pub trait DiagnosticSink: Send + Sync {
    fn record(&self, record: EvidenceRecord);
}

/// Sink that discards everything (the default posture).
#[derive(Debug, Default)]
pub struct NoopSink;

impl DiagnosticSink for NoopSink {
    fn record(&self, _record: EvidenceRecord) {}
}

/// Cloneable shared handle: one session core + one sink. Clone
/// it into every producer; clones share sequence and header.
pub struct DiagnosticsHandle {
    core: Arc<SessionCore>,
    sink: Arc<dyn DiagnosticSink>,
}

impl Clone for DiagnosticsHandle {
    fn clone(&self) -> Self {
        DiagnosticsHandle {
            core: Arc::clone(&self.core),
            sink: Arc::clone(&self.sink),
        }
    }
}

impl std::fmt::Debug for DiagnosticsHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagnosticsHandle")
            .field("session_id", &self.core.id())
            .field("level", &self.core.header.level)
            .field("kind", &self.core.header.kind)
            .field("current_seq", &self.core.current_seq())
            .finish()
    }
}

impl DiagnosticsHandle {
    pub fn new(config: SessionConfig, sink: Arc<dyn DiagnosticSink>) -> Self {
        DiagnosticsHandle {
            core: Arc::new(SessionCore::new(config)),
            sink,
        }
    }

    /// Disabled handle: level `Off`, discarding sink.
    pub fn noop() -> Self {
        Self::new(SessionConfig::test(Level::Off), Arc::new(NoopSink))
    }

    pub fn level(&self) -> Level {
        self.core.header.level
    }

    /// True when evidence at `required` richness should be built.
    /// `required == Off` is never enabled (nothing to build).
    pub fn enabled_for(&self, required: Level) -> bool {
        required != Level::Off && self.level() >= required
    }

    pub fn session_id(&self) -> &str {
        self.core.id()
    }

    pub fn header(&self) -> &SessionHeader {
        self.core.header()
    }

    pub fn current_seq(&self) -> u64 {
        self.core.current_seq()
    }

    /// Capture-start watermark for an inspection about to be read:
    /// call this **before** capturing state so `at_seq` bounds
    /// what the coming value may reflect (§7.2.5).
    pub fn watermark(&self) -> CaptureWatermark {
        CaptureWatermark {
            session_id: self.session_id().to_string(),
            at_seq: self.current_seq(),
        }
    }

    /// Stamp and forward one draft. At level `Off` the record is
    /// dropped before stamping (no sequence consumed). A panicking
    /// sink is isolated: diagnostics never break the producer.
    pub fn record(&self, mut record: EvidenceRecord) {
        if self.level() == Level::Off {
            return;
        }
        record.stamp = self.core.stamp_next();
        let sink = Arc::clone(&self.sink);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sink.record(record);
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct CaptureSink {
        records: Mutex<Vec<EvidenceRecord>>,
    }

    impl CaptureSink {
        fn take(&self) -> Vec<EvidenceRecord> {
            self.records.lock().unwrap().clone()
        }
    }

    impl DiagnosticSink for CaptureSink {
        fn record(&self, record: EvidenceRecord) {
            self.records.lock().unwrap().push(record);
        }
    }

    struct PanicSink;

    impl DiagnosticSink for PanicSink {
        fn record(&self, _record: EvidenceRecord) {
            panic!("sink exploded");
        }
    }

    fn host_draft(operation: &'static str) -> EvidenceRecord {
        EvidenceRecord::new(
            Module::Host,
            EvidenceKind::Outcome,
            "succeeded",
            EvidenceDetail::Host(HostEvidence {
                operation,
                category_code: "repository",
                changed_key_codes: vec!["profile"],
            }),
        )
        .with_outcome(Outcome::Succeeded)
    }

    fn manual_config(level: Level) -> (Arc<ManualStampSource>, SessionConfig) {
        let source = Arc::new(ManualStampSource::fixed(1_000));
        let config = SessionConfig {
            kind: SessionKind::Test,
            level,
            stamp_source: source.clone(),
            id_source: Arc::new(FixedSessionIdSource::new("sess-1")),
            build: BuildIdentity {
                app_version: Some("1.2.3".to_string()),
                source_revision: None,
                target: Some("test-target".to_string()),
            },
        };
        (source, config)
    }

    #[test]
    fn noop_handle_records_nothing_and_consumes_no_sequence() {
        let handle = DiagnosticsHandle::noop();
        assert_eq!(handle.level(), Level::Off);
        assert!(!handle.enabled_for(Level::Light));
        handle.record(host_draft("save_profile"));
        assert_eq!(handle.current_seq(), 0);
    }

    #[test]
    fn off_level_with_real_sink_still_consumes_no_sequence() {
        let sink = Arc::new(CaptureSink::default());
        let (_source, config) = manual_config(Level::Off);
        let handle = DiagnosticsHandle::new(config, sink.clone());
        handle.record(host_draft("save_profile"));
        assert_eq!(handle.current_seq(), 0);
        assert!(sink.take().is_empty());
    }

    #[test]
    fn enabled_handle_stamps_session_seq_and_elapsed() {
        let (source, config) = manual_config(Level::Light);
        let sink = Arc::new(CaptureSink::default());
        let handle = DiagnosticsHandle::new(config, sink.clone());
        assert!(handle.enabled_for(Level::Light));
        assert!(!handle.enabled_for(Level::Full));
        assert_eq!(handle.header().build.app_version.as_deref(), Some("1.2.3"));
        assert_eq!(handle.header().build.source_revision, None);

        handle.record(host_draft("save_profile"));
        source.advance(250);
        handle.record(host_draft("save_profile"));

        let records = sink.take();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].stamp.session_id.as_ref(), "sess-1");
        assert_eq!(records[0].stamp.seq, 0);
        assert_eq!(records[0].stamp.elapsed_ms, 0);
        assert_eq!(records[1].stamp.seq, 1);
        assert_eq!(records[1].stamp.elapsed_ms, 250);
        assert_eq!(handle.current_seq(), 2);
        assert_eq!(handle.session_id(), "sess-1");
    }

    #[test]
    fn handle_clones_share_one_session_sequence() {
        let (_source, config) = manual_config(Level::Full);
        let sink = Arc::new(CaptureSink::default());
        let handle = DiagnosticsHandle::new(config, sink.clone());
        let clone = handle.clone();
        handle.record(host_draft("a"));
        clone.record(host_draft("b"));
        let records = sink.take();
        assert_eq!(records[0].stamp.seq, 0);
        assert_eq!(records[1].stamp.seq, 1);
        assert_eq!(clone.current_seq(), 2);
    }

    #[test]
    fn panicking_sink_is_isolated_from_the_producer() {
        let (_source, config) = manual_config(Level::Light);
        let handle = DiagnosticsHandle::new(config, Arc::new(PanicSink));
        handle.record(host_draft("a"));
        handle.record(host_draft("b"));
        assert_eq!(handle.current_seq(), 2);
    }

    #[test]
    fn live_config_mints_distinct_sessions_with_real_clock() {
        let a = DiagnosticsHandle::new(
            SessionConfig::live(Level::Light, BuildIdentity::default()),
            Arc::new(NoopSink),
        );
        let b = DiagnosticsHandle::new(
            SessionConfig::live(Level::Light, BuildIdentity::default()),
            Arc::new(NoopSink),
        );
        assert_ne!(a.session_id(), b.session_id());
        assert_eq!(a.header().kind, SessionKind::Live);
        assert_eq!(a.header().clock_kind, ClockKind::RealMonotonic);
    }

    #[test]
    fn manual_stamp_source_advances_deterministically() {
        let source = ManualStampSource::new(100);
        assert_eq!(source.kind(), ClockKind::Virtual);
        assert_eq!(source.monotonic_ms(), 100);
        source.advance(23);
        assert_eq!(source.monotonic_ms(), 123);
        source.set(7);
        assert_eq!(source.monotonic_ms(), 7);
        assert_eq!(ManualStampSource::fixed(0).kind(), ClockKind::Fixed);
    }

    #[test]
    fn detail_variants_carry_typed_module_facts() {
        let command = EvidenceDetail::Command(CommandEvidence {
            command: "save_note",
            phase: CommandPhase::Finished,
            delivery: Some(DeliveryState::Enqueued),
        });
        let query = EvidenceDetail::Query(QueryEvidence {
            availability: Availability::Empty,
            freshness: Freshness::Unknown,
            activity: Activity::Idle,
            problem: Problem::LoadDeferred,
            recovery: Recovery::AutoWhenOnline,
            origin: DataOrigin::Unknown,
        });
        let record =
            EvidenceRecord::new(Module::Query, EvidenceKind::Transition, "deferred", query)
                .with_transition("refreshing", "idle")
                .with_entity(EntityRef {
                    operation_id: Some("op-1".to_string()),
                    claim: Some(ClaimEntity {
                        token: "tok".to_string(),
                        generation: 3,
                    }),
                    scope: Some(ScopeEntity {
                        namespace: "user".to_string(),
                        generation: 2,
                    }),
                    query_label: Some("lessons"),
                    query_instance: Some(9),
                    ..Default::default()
                });
        assert!(matches!(record.detail, EvidenceDetail::Query(_)));
        assert!(matches!(command, EvidenceDetail::Command(_)));
        assert_eq!(record.from, Some("refreshing"));
        assert_eq!(record.to, Some("idle"));
        assert_eq!(Outcome::StaleIgnored.code(), "stale_ignored");
        assert_eq!(Module::ServerTruth.code(), "server_truth");
        assert_eq!(LossCounters::default().rejected, 0);
    }

    #[test]
    fn consistency_and_bundle_coherence_codes_are_pinned() {
        assert_eq!(Consistency::WithinTx.code(), "within_tx");
        assert_eq!(Consistency::PerModuleAtomic.code(), "per_module_atomic");
        assert_eq!(Consistency::BundleSequential.code(), "bundle_sequential");
        assert_eq!(Consistency::QuiescentStep.code(), "quiescent_step");
        assert_eq!(
            BundleCoherence::ConsistentPerStamps.code(),
            "consistent_per_stamps"
        );
        assert_eq!(BundleCoherence::Incoherent.code(), "incoherent");
        assert_eq!(BundleCoherence::Unknown.code(), "unknown");
    }

    #[test]
    fn bundle_coherence_three_states() {
        use BundleCoherence::*;
        assert_eq!(bundle_coherence(&[]), Unknown);
        assert_eq!(bundle_coherence(&[None, None]), Unknown);
        assert_eq!(bundle_coherence(&[Some(1)]), Unknown);
        assert_eq!(bundle_coherence(&[Some(1), None]), Unknown);
        assert_eq!(bundle_coherence(&[Some(1), Some(1)]), ConsistentPerStamps);
        assert_eq!(
            bundle_coherence(&[Some(1), Some(1), None]),
            Unknown,
            "a missing stamp makes coherence unknown, never consistent"
        );
        assert_eq!(bundle_coherence(&[Some(1), Some(2)]), Incoherent);
        assert_eq!(
            bundle_coherence(&[Some(1), Some(2), None]),
            Incoherent,
            "disagreement among present stamps dominates missing ones"
        );
    }

    #[test]
    fn watermark_is_capture_start_and_exclusive_end() {
        let sink = Arc::new(CaptureSink::default());
        let handle = DiagnosticsHandle::new(SessionConfig::test(Level::Light), sink);
        handle.record(host_draft("before"));
        let watermark = handle.watermark();
        assert_eq!(watermark.at_seq, 1);
        assert_eq!(watermark.session_id, "test-session");
        handle.record(host_draft("after"));

        let result =
            InspectionResult::new(vec![1, 2, 3], Consistency::PerModuleAtomic, Some(watermark));
        assert_eq!(result.at_seq(), Some(1));
        assert_eq!(result.session_id(), Some("test-session"));
        assert_eq!(result.limit, None);
        assert!(!result.truncated);
    }

    #[test]
    fn empty_success_is_distinct_from_inspection_error() {
        let ok: Result<InspectionResult<Vec<i32>>, InspectionError> = Ok(
            InspectionResult::bounded(Vec::new(), Consistency::WithinTx, None, 10, false),
        );
        let result = ok.expect("empty collection is a successful inspection");
        assert!(result.value.is_empty());
        assert_eq!(result.limit, Some(10));
        assert_eq!(result.at_seq(), None);

        let err = InspectionError::new(Module::Composition, "store");
        assert_eq!(err.module, Module::Composition);
        assert_eq!(err.code, "store");
    }

    #[test]
    fn readiness_inspect_labels_snapshot_without_watermark() {
        use crate::readiness::{ReadinessCoordinator, ReadinessPhase};
        let mut coordinator = ReadinessCoordinator::new();
        coordinator.begin_scope("tenant");
        let inspected = coordinator.inspect();
        assert_eq!(inspected.value, coordinator.snapshot().clone());
        assert_eq!(inspected.value.phase, ReadinessPhase::Starting);
        assert_eq!(inspected.consistency, Consistency::PerModuleAtomic);
        assert_eq!(inspected.watermark, None);
        assert_eq!(inspected.limit, None);
        assert!(!inspected.truncated);
    }
}
