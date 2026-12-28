//! Diagnostics simulation harness (Module 9 §9, H1 core).
//!
//! Application-integrated (model A): the host constructs real
//! components with deterministic adapters and hands the assembled
//! world to the runner. The harness owns seed/time/steps/faults/
//! capture/analysis assembly; it never duplicates producer logic,
//! never reads application stores itself, and `AdvanceTime`
//! never executes application work. Everything is single-
//! threaded between steps. Behind the default-off `simulation`
//! feature — production builds do not compile this module.

use crate::diagnostics::analysis::{
    AnalysisInput, AnalysisInspections, Finding, SupportRef, analyze,
};
use crate::diagnostics::{
    BoundedFeedSink, BuildIdentity, ClockKind, DiagnosticsHandle, EvidenceRecord,
    FixedSessionIdSource, Level, LossCounters, ManualStampSource, SessionConfig, SessionHeader,
    SessionKind, StampSource,
};
use crate::fetch_orchestration::Clock;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------
// Deterministic environment
// ---------------------------------------------------------------------

/// SplitMix64 seeded RNG: deterministic sequential draws.
pub struct SimRng {
    state: AtomicU64,
}

impl SimRng {
    fn new(seed: u64) -> Self {
        SimRng {
            state: AtomicU64::new(seed),
        }
    }

    pub fn next_u64(&self) -> u64 {
        let mut z = self
            .state
            .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Draw in `[lo, hi)`; `hi <= lo` yields `lo`.
    pub fn next_i64_in(&self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u64;
        lo + (self.next_u64() % span) as i64
    }
}

/// Fetch `Clock` backed by the shared stamp source — one
/// timebase for evidence stamps and planner virtual time.
pub struct SimClock {
    stamp_source: Arc<ManualStampSource>,
}

impl SimClock {
    pub fn now_ms(&self) -> i64 {
        self.stamp_source.monotonic_ms() as i64
    }
}

impl Clock for SimClock {
    fn monotonic_ms(&self) -> i64 {
        self.now_ms()
    }

    fn wall_ms(&self) -> i64 {
        self.now_ms()
    }
}

/// Declarative fault kinds (application-level injection only;
/// infrastructure faults stay host/ecosystem, §9.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    Fail { code: &'static str },
    Timeout,
    Delay { duration_ms: i64 },
    Duplicate,
    Missing,
    Reject { code: &'static str },
}

/// Which matching calls a fault fires on (1-based occurrence
/// numbers, counted only while the fault is active).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occurrence {
    First,
    Nth(u64),
    /// Fires on every active call while occurrence <= limit.
    All {
        limit: u64,
    },
}

impl Occurrence {
    fn matches(self, occurrence: u64) -> bool {
        match self {
            Occurrence::First => occurrence == 1,
            Occurrence::Nth(n) => occurrence == n,
            Occurrence::All { limit } => occurrence <= limit,
        }
    }
}

/// One declarative fault: target label is host vocabulary
/// matched by wrappers around ports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaultSpec {
    pub target: &'static str,
    pub kind: FaultKind,
    pub occurrence: Occurrence,
    pub activate_from_step: Option<usize>,
    pub expected_effect: &'static str,
}

/// Deterministic fault counters. Host wrappers embedded in
/// ports call `before_call(target)`; the plan answers the
/// fault to apply (if any) for this call. Occurrence counting
/// advances only on calls made while the spec is active, in
/// declaration order, single-threaded by step construction.
pub struct FaultPlan {
    specs: Vec<FaultSpec>,
    counts: Mutex<Vec<u64>>,
    fired: Mutex<Vec<bool>>,
    current_step: AtomicUsize,
}

impl FaultPlan {
    pub fn new(specs: Vec<FaultSpec>) -> Self {
        let len = specs.len();
        FaultPlan {
            specs,
            counts: Mutex::new(vec![0; len]),
            fired: Mutex::new(vec![false; len]),
            current_step: AtomicUsize::new(0),
        }
    }

    pub fn specs(&self) -> &[FaultSpec] {
        &self.specs
    }

    pub fn bind_step(&self, step: usize) {
        self.current_step.store(step, Ordering::Relaxed);
    }

    /// Record one call to `target`; returns the fault to apply
    /// for this call, if any spec matches and fires.
    pub fn before_call(&self, target: &str) -> Option<FaultKind> {
        let step = self.current_step.load(Ordering::Relaxed);
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let mut fired = self.fired.lock().unwrap_or_else(|e| e.into_inner());
        for (index, spec) in self.specs.iter().enumerate() {
            if spec.target != target {
                continue;
            }
            if spec.activate_from_step.is_some_and(|from| step < from) {
                continue;
            }
            counts[index] += 1;
            if spec.occurrence.matches(counts[index]) {
                fired[index] = true;
                return Some(spec.kind);
            }
        }
        None
    }

    /// Specs that never fired — reported, never silent (§9.4).
    pub fn unused(&self) -> Vec<&FaultSpec> {
        let fired = self.fired.lock().unwrap_or_else(|e| e.into_inner());
        self.specs
            .iter()
            .zip(fired.iter())
            .filter(|(_, did_fire)| !**did_fire)
            .map(|(spec, _)| spec)
            .collect()
    }

    pub fn fired_count(&self, index: usize) -> bool {
        self.fired
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(index)
            .copied()
            .unwrap_or(false)
    }
}

/// Deterministic simulation environment handed to the host’s
/// initial builder: one shared timebase, one diagnostic
/// session (`sim-<seed>`), one bounded feed, seeded RNG, and
/// the scenario-local fault plan.
pub struct SimEnv {
    pub stamp_source: Arc<ManualStampSource>,
    pub fetch_clock: Arc<SimClock>,
    pub handle: DiagnosticsHandle,
    pub feed: Arc<BoundedFeedSink>,
    pub faults: Arc<FaultPlan>,
    pub rng: SimRng,
}

impl SimEnv {
    pub fn new(
        seed: u64,
        level: Level,
        feed_capacity: usize,
        build: BuildIdentity,
        faults: Vec<FaultSpec>,
    ) -> Self {
        let stamp_source = Arc::new(ManualStampSource::new(0));
        let fetch_clock = Arc::new(SimClock {
            stamp_source: Arc::clone(&stamp_source),
        });
        let session_id = format!("sim-{seed}");
        let header = SessionHeader {
            session_id: session_id.clone(),
            kind: SessionKind::Simulation,
            clock_kind: stamp_source.kind(),
            level,
            build: build.clone(),
        };
        let feed = Arc::new(BoundedFeedSink::new(header, feed_capacity));
        let config = SessionConfig {
            kind: SessionKind::Simulation,
            level,
            stamp_source: Arc::clone(&stamp_source) as Arc<dyn StampSource>,
            id_source: Arc::new(FixedSessionIdSource::new(session_id)),
            build,
        };
        let handle = DiagnosticsHandle::new(config, feed.clone());
        SimEnv {
            stamp_source,
            fetch_clock,
            handle,
            feed,
            faults: Arc::new(FaultPlan::new(faults)),
            rng: SimRng::new(seed),
        }
    }

    pub fn now_ms(&self) -> i64 {
        self.stamp_source.monotonic_ms() as i64
    }

    fn bind_step(&self, step: usize) {
        self.faults.bind_step(step);
    }

    fn advance_time(&self, delta_ms: i64) {
        if delta_ms >= 0 {
            self.stamp_source.advance(delta_ms as u64);
        } else {
            let target = self
                .stamp_source
                .monotonic_ms()
                .saturating_sub(delta_ms.unsigned_abs());
            self.stamp_source.set(target);
        }
    }
}

// ---------------------------------------------------------------------
// Scenario, steps, captures
// ---------------------------------------------------------------------

/// One typed capture: host-defined `C`, labelled for reporting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture<C> {
    pub label: &'static str,
    pub value: C,
}

/// Ordered scenario steps. `AdvanceTime` moves only the shared
/// timebase; execution happens only in `Do`/`RunUntil` steps.
pub enum Step<W, C> {
    AdvanceTime {
        delta_ms: i64,
    },
    Do {
        name: &'static str,
        run: Box<dyn FnOnce(&mut W)>,
    },
    RunUntil {
        name: &'static str,
        step: Box<dyn FnMut(&mut W)>,
        condition: Box<dyn Fn(&W) -> bool>,
        max_steps: usize,
    },
    Capture {
        label: &'static str,
        run: Box<dyn FnOnce(&mut W) -> C>,
    },
}

/// A complete deterministic scenario. Re-runnable: `initial`
/// must be a pure deterministic builder (no external reads).
pub struct Scenario<W, C> {
    pub seed: u64,
    pub build: BuildIdentity,
    pub level: Level,
    pub feed_capacity: usize,
    pub initial: Box<dyn FnOnce(&mut SimEnv) -> W>,
    pub steps: Vec<Step<W, C>>,
    pub faults: Vec<FaultSpec>,
    /// Final-capture assembly: called once at the quiescent
    /// end with the world and typed captures; `None` analyzes
    /// the evidence window alone.
    pub analyze_with: Option<Box<dyn Fn(&W, &[Capture<C>]) -> AnalysisInspections>>,
    /// Host attestation for fidelity dimensions the harness
    /// cannot derive (scheduling/inputs/state/identity).
    pub fidelity: FidelityReport,
}

impl<W, C> Scenario<W, C> {
    pub fn new(seed: u64, initial: Box<dyn FnOnce(&mut SimEnv) -> W>) -> Self {
        Scenario {
            seed,
            build: BuildIdentity::default(),
            level: Level::Light,
            feed_capacity: 1024,
            initial,
            steps: Vec::new(),
            faults: Vec::new(),
            analyze_with: None,
            fidelity: FidelityReport::default(),
        }
    }
}

/// Why a scenario run stopped early.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScenarioFailure {
    StepPanicked { name: String, message: String },
    RunUntilBudgetExceeded { name: String, max_steps: usize },
}

/// Structured scenario result: evidence window as retained by
/// the bounded feed, typed captures in step order, analysis
/// findings, and the fidelity report actually realized.
#[derive(Debug)]
pub struct ScenarioOutput<C> {
    pub header: SessionHeader,
    pub evidence: Vec<EvidenceRecord>,
    pub counters: LossCounters,
    pub captures: Vec<Capture<C>>,
    pub findings: Vec<Finding>,
    pub fidelity: FidelityReport,
    pub unused_faults: Vec<String>,
}

/// Fidelity dimensions (§9.7). Clock is derived by the runner
/// from the stamp source; the rest default to the strongest
/// claim *except* identity (live-minted by default — hosts
/// attest `Seeded` only when every surfaced identifier is
/// injected/deterministic, e.g. H0 instance injection).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FidelityReport {
    pub clock: ClockFidelity,
    pub scheduling: SchedulingFidelity,
    pub inputs: InputFidelity,
    pub identity: IdentityFidelity,
    pub faults: FaultFidelity,
    pub state: StateFidelity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockFidelity {
    Virtual,
    Fixed,
    Real,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedulingFidelity {
    Controlled,
    PartiallyControlled,
    Uncontrolled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFidelity {
    FullyControlled,
    PartiallyControlled,
    External,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityFidelity {
    Seeded,
    LiveMinted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultFidelity {
    Deterministic,
    PartiallyDeterministic,
    Uncontrolled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFidelity {
    Isolated,
    Shared,
    ExternallyMutable,
}

impl Default for FidelityReport {
    fn default() -> Self {
        FidelityReport {
            clock: ClockFidelity::Virtual,
            scheduling: SchedulingFidelity::Controlled,
            inputs: InputFidelity::FullyControlled,
            identity: IdentityFidelity::LiveMinted,
            faults: FaultFidelity::Deterministic,
            state: StateFidelity::Isolated,
        }
    }
}

impl FidelityReport {
    /// Weakest-dimension claim: deterministic only when every
    /// dimension is at its strongest.
    pub fn is_deterministic(&self) -> bool {
        self.clock != ClockFidelity::Real
            && self.scheduling == SchedulingFidelity::Controlled
            && self.inputs == InputFidelity::FullyControlled
            && self.identity == IdentityFidelity::Seeded
            && self.faults == FaultFidelity::Deterministic
            && self.state == StateFidelity::Isolated
    }

    pub fn weakest_dimension(&self) -> &'static str {
        if self.clock == ClockFidelity::Real {
            return "clock:real";
        }
        if self.scheduling != SchedulingFidelity::Controlled {
            return "scheduling:not_controlled";
        }
        if self.inputs != InputFidelity::FullyControlled {
            return "inputs:not_fully_controlled";
        }
        if self.identity != IdentityFidelity::Seeded {
            return "identity:live_minted";
        }
        if self.faults != FaultFidelity::Deterministic {
            return "faults:not_deterministic";
        }
        if self.state != StateFidelity::Isolated {
            return "state:not_isolated";
        }
        "deterministic"
    }
}

// Takes the boxed payload directly: coercing `&Box<dyn Any>`
// to `&(dyn Any)` first would lose the concrete type id and
// every downcast below would miss.
fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Run one scenario to completion (or a named failure).
/// Step panics are contained and reported by step name. The
/// world and any `FnMut` step closure are moved into each
/// `catch_unwind` call and back out on success; on panic the
/// run fails immediately and the world is dropped, never
/// reused in a possibly inconsistent state.
pub fn run<W, C>(scenario: Scenario<W, C>) -> Result<ScenarioOutput<C>, ScenarioFailure> {
    let Scenario {
        seed,
        build,
        level,
        feed_capacity,
        initial,
        steps,
        faults,
        analyze_with,
        fidelity,
    } = scenario;
    let env = SimEnv::new(seed, level, feed_capacity, build, faults);

    let (mut world, env) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut env = env;
        let world = initial(&mut env);
        (world, env)
    })) {
        Ok(pair) => pair,
        Err(payload) => {
            return Err(ScenarioFailure::StepPanicked {
                name: "<initial>".to_string(),
                message: panic_message(&payload),
            });
        }
    };

    let mut captures: Vec<Capture<C>> = Vec::new();
    for (index, step) in steps.into_iter().enumerate() {
        env.bind_step(index);
        match step {
            Step::AdvanceTime { delta_ms } => env.advance_time(delta_ms),
            Step::Do { name, run } => {
                let mut stage = Some(world);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let mut world = stage.take().unwrap();
                    run(&mut world);
                    world
                }));
                match result {
                    Ok(returned) => world = returned,
                    Err(payload) => {
                        return Err(ScenarioFailure::StepPanicked {
                            name: name.to_string(),
                            message: panic_message(&payload),
                        });
                    }
                }
            }
            Step::Capture { label, run } => {
                let mut stage = Some(world);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let mut world = stage.take().unwrap();
                    let value = run(&mut world);
                    (world, value)
                }));
                match result {
                    Ok((returned, value)) => {
                        world = returned;
                        captures.push(Capture { label, value });
                    }
                    Err(payload) => {
                        return Err(ScenarioFailure::StepPanicked {
                            name: label.to_string(),
                            message: panic_message(&payload),
                        });
                    }
                }
            }
            Step::RunUntil {
                name,
                step: step_fn,
                condition,
                max_steps,
            } => {
                let mut step_fn = step_fn;
                let mut iterations = 0usize;
                loop {
                    if condition(&world) {
                        break;
                    }
                    if iterations >= max_steps {
                        return Err(ScenarioFailure::RunUntilBudgetExceeded {
                            name: name.to_string(),
                            max_steps,
                        });
                    }
                    let mut stage_world = Some(world);
                    let mut stage_fn = Some(step_fn);
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                            let mut world = stage_world.take().unwrap();
                            let mut step_fn = stage_fn.take().unwrap();
                            step_fn(&mut world);
                            (world, step_fn)
                        }));
                    match result {
                        Ok((returned, returned_fn)) => {
                            world = returned;
                            step_fn = returned_fn;
                            iterations += 1;
                        }
                        Err(payload) => {
                            return Err(ScenarioFailure::StepPanicked {
                                name: name.to_string(),
                                message: panic_message(&payload),
                            });
                        }
                    }
                }
            }
        }
    }

    let snapshot = env.feed.snapshot();
    let inspections = match &analyze_with {
        Some(assemble) => assemble(&world, &captures),
        None => AnalysisInspections::default(),
    };
    let input = AnalysisInput {
        evidence: snapshot.records.clone(),
        session_id: Some(snapshot.header.session_id.clone()),
        counters: snapshot.counters,
        inspections,
    };
    let findings = analyze(&input);
    let unused_faults = env
        .faults
        .unused()
        .iter()
        .map(|spec| format!("{}:{}", spec.target, spec.expected_effect))
        .collect();
    let mut fidelity = fidelity;
    // Clock fidelity is derived, never attested (§9.7): the
    // runner wired the stamp source, so it states its kind.
    fidelity.clock = match env.stamp_source.kind() {
        ClockKind::Virtual => ClockFidelity::Virtual,
        ClockKind::Fixed => ClockFidelity::Fixed,
        ClockKind::RealMonotonic => ClockFidelity::Real,
    };
    Ok(ScenarioOutput {
        header: snapshot.header,
        evidence: snapshot.records,
        counters: snapshot.counters,
        captures,
        findings,
        fidelity,
        unused_faults,
    })
}

// ---------------------------------------------------------------------
// Normalization, fingerprint, divergence (§9.6)
// ---------------------------------------------------------------------

/// Earliest mismatch between two runs, categorized (§9.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Divergence {
    MissingEvidence {
        seq: u64,
    },
    OrderMismatch {
        index: usize,
    },
    ContentMismatch {
        index: usize,
        fields: Vec<&'static str>,
    },
    InspectionMismatch {
        label: String,
        fields: Vec<&'static str>,
    },
    IncompatibleSessionOrBuild,
}

/// First-appearance ordinal map for query instances (revised
/// G3: the sole documented normalization field). Scans evidence
/// in window order, then finding subjects in finding order.
fn query_instance_map(evidence: &[EvidenceRecord], findings: &[Finding]) -> HashMap<u64, u64> {
    let mut map = HashMap::new();
    let mut next = 1u64;
    let mut assign = |instance: Option<u64>| {
        if let Some(instance) = instance {
            if !map.contains_key(&instance) {
                map.insert(instance, next);
                next += 1;
            }
        }
    };
    for record in evidence {
        assign(record.entity.query_instance);
    }
    for finding in findings {
        assign(finding.subject.query_instance);
    }
    map
}

fn normalized_evidence(
    evidence: &[EvidenceRecord],
    map: &HashMap<u64, u64>,
) -> Vec<EvidenceRecord> {
    evidence
        .iter()
        .cloned()
        .map(|mut record| {
            record.stamp.session_id = Arc::from("<session>");
            if let Some(instance) = record.entity.query_instance {
                record.entity.query_instance = map.get(&instance).copied();
            }
            record
        })
        .collect()
}

fn normalized_findings(findings: &[Finding], map: &HashMap<u64, u64>) -> Vec<Finding> {
    findings
        .iter()
        .cloned()
        .map(|mut finding| {
            if let Some(instance) = finding.subject.query_instance {
                finding.subject.query_instance = map.get(&instance).copied();
            }
            for support in &mut finding.support {
                if let SupportRef::Evidence { session_id, .. } = support {
                    *session_id = "<session>".to_string();
                }
            }
            for alternative in &mut finding.alternatives {
                for support in &mut alternative.support {
                    if let SupportRef::Evidence { session_id, .. } = support {
                        *session_id = "<session>".to_string();
                    }
                }
            }
            finding
        })
        .collect()
}

/// Deterministic fingerprint of the normalized trace: header
/// (build/session identity retained — cross-seed or cross-build
/// traces fingerprint differently), normalized evidence and
/// findings via `Debug` rendering in fixed order, loss
/// counters, and labelled captures rendered by the host closure
/// (the harness never inspects `C`). FNV-1a over the canonical
/// string: stable across processes and platforms.
pub fn fingerprint<C>(output: &ScenarioOutput<C>, capture_render: impl Fn(&C) -> String) -> String {
    let map = query_instance_map(&output.evidence, &output.findings);
    let mut canonical = String::new();
    canonical.push_str(&format!(
        "{:?}|{:?}|{:?}|{:?}|{}|{:?}|{:?}\n",
        output.header.kind,
        output.header.clock_kind,
        output.header.level,
        output.header.build,
        output.header.session_id,
        output.counters,
        output.fidelity.weakest_dimension(),
    ));
    for record in normalized_evidence(&output.evidence, &map) {
        canonical.push_str(&format!("{record:?}\n"));
    }
    for finding in normalized_findings(&output.findings, &map) {
        canonical.push_str(&format!("{finding:?}\n"));
    }
    for capture in &output.captures {
        canonical.push_str(&format!(
            "capture:{}:{}\n",
            capture.label,
            capture_render(&capture.value)
        ));
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn record_fields(expected: &EvidenceRecord, actual: &EvidenceRecord) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if expected.stamp.seq != actual.stamp.seq {
        fields.push("stamp.seq");
    }
    if expected.stamp.elapsed_ms != actual.stamp.elapsed_ms {
        fields.push("stamp.elapsed_ms");
    }
    if expected.module != actual.module {
        fields.push("module");
    }
    if expected.kind != actual.kind {
        fields.push("kind");
    }
    if expected.outcome != actual.outcome {
        fields.push("outcome");
    }
    if expected.reason_code != actual.reason_code {
        fields.push("reason_code");
    }
    if expected.entity.operation_id != actual.entity.operation_id {
        fields.push("entity.operation_id");
    }
    if expected.entity.attempt_id != actual.entity.attempt_id {
        fields.push("entity.attempt_id");
    }
    if expected.entity.claim != actual.entity.claim {
        fields.push("entity.claim");
    }
    if expected.entity.scope != actual.entity.scope {
        fields.push("entity.scope");
    }
    if expected.entity.source_event != actual.entity.source_event {
        fields.push("entity.source_event");
    }
    if expected.entity.query_label != actual.entity.query_label {
        fields.push("entity.query_label");
    }
    if expected.entity.query_instance != actual.entity.query_instance {
        fields.push("entity.query_instance");
    }
    if expected.entity.worker_id != actual.entity.worker_id {
        fields.push("entity.worker_id");
    }
    if expected.from != actual.from {
        fields.push("from");
    }
    if expected.to != actual.to {
        fields.push("to");
    }
    if expected.duration_ms != actual.duration_ms {
        fields.push("duration_ms");
    }
    if expected.detail != actual.detail {
        fields.push("detail");
    }
    fields
}

/// Compare a replay against the original run over normalized
/// traces, reporting the earliest mismatch (§9.6). Session or
/// build identity differences are `IncompatibleSessionOrBuild`
/// before any content comparison. Capture equality is the
/// host closure’s (`None` = equal, otherwise the differing
/// field names) — the harness never inspects `C`. Findings are
/// compared after captures (they are derived from both; a
/// findings-only divergence means `analyze_with` read world
/// state no capture recorded).
pub fn compare<C>(
    expected: &ScenarioOutput<C>,
    actual: &ScenarioOutput<C>,
    capture_compare: impl Fn(&C, &C) -> Option<Vec<&'static str>>,
) -> Result<(), Divergence> {
    if expected.header.session_id != actual.header.session_id
        || expected.header.kind != actual.header.kind
        || expected.header.clock_kind != actual.header.clock_kind
        || expected.header.level != actual.header.level
        || expected.header.build != actual.header.build
    {
        return Err(Divergence::IncompatibleSessionOrBuild);
    }

    let expected_map = query_instance_map(&expected.evidence, &expected.findings);
    let actual_map = query_instance_map(&actual.evidence, &actual.findings);
    let expected_evidence = normalized_evidence(&expected.evidence, &expected_map);
    let actual_evidence = normalized_evidence(&actual.evidence, &actual_map);

    if expected_evidence.len() == actual_evidence.len() && expected_evidence != actual_evidence {
        // Order detection compares records modulo positional
        // sequence: real recordings stamp seq by position, so
        // a pure permutation carries different seqs per record
        // and can never match a whole-record multiset. Elapsed
        // stays in the comparison — a reorder that also moved
        // virtual time is content divergence, not pure order.
        let bare = |record: &EvidenceRecord| {
            let mut record = record.clone();
            record.stamp.seq = 0;
            format!("{record:?}")
        };
        let expected_bare: Vec<String> = expected_evidence.iter().map(bare).collect();
        let actual_bare: Vec<String> = actual_evidence.iter().map(bare).collect();
        let mut expected_sorted = expected_bare.clone();
        let mut actual_sorted = actual_bare.clone();
        expected_sorted.sort();
        actual_sorted.sort();
        if expected_sorted == actual_sorted && expected_bare != actual_bare {
            let index = expected_bare
                .iter()
                .zip(actual_bare.iter())
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            return Err(Divergence::OrderMismatch { index });
        }
    }

    for (index, (exp, act)) in expected_evidence
        .iter()
        .zip(actual_evidence.iter())
        .enumerate()
    {
        if exp != act {
            let mut fields = record_fields(exp, act);
            if fields.is_empty() {
                fields.push("record");
            }
            return Err(Divergence::ContentMismatch { index, fields });
        }
    }
    if actual_evidence.len() < expected_evidence.len() {
        let missing = &expected_evidence[actual_evidence.len()];
        return Err(Divergence::MissingEvidence {
            seq: missing.stamp.seq,
        });
    }
    if actual_evidence.len() > expected_evidence.len() {
        return Err(Divergence::ContentMismatch {
            index: expected_evidence.len(),
            fields: vec!["unexpected_record"],
        });
    }

    for (exp, act) in expected.captures.iter().zip(actual.captures.iter()) {
        if exp.label != act.label {
            return Err(Divergence::InspectionMismatch {
                label: exp.label.to_string(),
                fields: vec!["label"],
            });
        }
        if let Some(fields) = capture_compare(&exp.value, &act.value) {
            return Err(Divergence::InspectionMismatch {
                label: exp.label.to_string(),
                fields,
            });
        }
    }
    if actual.captures.len() < expected.captures.len() {
        let missing = &expected.captures[actual.captures.len()];
        return Err(Divergence::InspectionMismatch {
            label: missing.label.to_string(),
            fields: vec!["missing_capture"],
        });
    }
    if actual.captures.len() > expected.captures.len() {
        let extra = &actual.captures[expected.captures.len()];
        return Err(Divergence::InspectionMismatch {
            label: extra.label.to_string(),
            fields: vec!["extra_capture"],
        });
    }

    let expected_findings = normalized_findings(&expected.findings, &expected_map);
    let actual_findings = normalized_findings(&actual.findings, &actual_map);
    for (index, (exp, act)) in expected_findings
        .iter()
        .zip(actual_findings.iter())
        .enumerate()
    {
        if exp != act {
            return Err(Divergence::ContentMismatch {
                index,
                fields: vec!["findings"],
            });
        }
    }
    if expected_findings.len() != actual_findings.len() {
        return Err(Divergence::ContentMismatch {
            index: expected_findings.len().min(actual_findings.len()),
            fields: vec!["findings"],
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::analysis::{Certainty, RULE_VERSION, TemporalScope};
    use crate::diagnostics::{
        EntityRef, EvidenceDetail, EvidenceKind, HostEvidence, Module, Stamp,
    };

    struct CounterWorld {
        runs: usize,
        clock: Arc<SimClock>,
        faults: Arc<FaultPlan>,
    }

    fn counter_scenario(
        steps: Vec<Step<CounterWorld, (i64, usize)>>,
    ) -> Scenario<CounterWorld, (i64, usize)> {
        let mut scenario = Scenario::new(
            7,
            Box::new(|env: &mut SimEnv| CounterWorld {
                runs: 0,
                clock: Arc::clone(&env.fetch_clock),
                faults: Arc::clone(&env.faults),
            }),
        );
        scenario.steps = steps;
        scenario
    }

    #[test]
    fn rng_draws_are_deterministic_per_seed() {
        let a = SimRng::new(42);
        let b = SimRng::new(42);
        let c = SimRng::new(43);
        let seq_a: Vec<u64> = (0..5).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..5).map(|_| b.next_u64()).collect();
        let seq_c: Vec<u64> = (0..5).map(|_| c.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a, seq_c);
        let ranged = SimRng::new(9);
        for _ in 0..20 {
            let value = ranged.next_i64_in(-5, 5);
            assert!((-5..5).contains(&value));
        }
        assert_eq!(SimRng::new(1).next_i64_in(3, 3), 3);
    }

    #[test]
    fn fault_plan_counts_occurrences_only_while_active() {
        let plan = FaultPlan::new(vec![FaultSpec {
            target: "port",
            kind: FaultKind::Fail { code: "boom" },
            occurrence: Occurrence::First,
            activate_from_step: Some(2),
            expected_effect: "call fails",
        }]);
        plan.bind_step(0);
        assert_eq!(plan.before_call("port"), None);
        plan.bind_step(1);
        assert_eq!(plan.before_call("other"), None);
        plan.bind_step(2);
        assert_eq!(
            plan.before_call("port"),
            Some(FaultKind::Fail { code: "boom" })
        );
        assert_eq!(plan.before_call("port"), None, "First fires once");
        assert!(plan.unused().is_empty());
        assert!(plan.fired_count(0));
    }

    #[test]
    fn advance_time_moves_only_the_clock_never_work() {
        let scenario = counter_scenario(vec![
            Step::AdvanceTime { delta_ms: 100 },
            Step::Capture {
                label: "after-advance",
                run: Box::new(|world: &mut CounterWorld| (world.clock.now_ms(), world.runs)),
            },
            Step::Do {
                name: "run-once",
                run: Box::new(|world: &mut CounterWorld| world.runs += 1),
            },
            Step::Capture {
                label: "after-do",
                run: Box::new(|world: &mut CounterWorld| (world.clock.now_ms(), world.runs)),
            },
        ]);
        let output = run(scenario).expect("scenario runs");
        assert_eq!(output.captures[0].value, (100, 0));
        assert_eq!(output.captures[1].value, (100, 1));
        assert_eq!(output.header.kind, SessionKind::Simulation);
        assert_eq!(output.header.session_id, "sim-7");
        assert!(output.evidence.is_empty());
        assert!(output.findings.is_empty());
        assert_eq!(output.fidelity.clock, ClockFidelity::Virtual);
    }

    #[test]
    fn run_until_repeats_until_condition_holds() {
        let scenario = counter_scenario(vec![
            Step::RunUntil {
                name: "spin-up",
                step: Box::new(|world: &mut CounterWorld| world.runs += 1),
                condition: Box::new(|world: &CounterWorld| world.runs >= 3),
                max_steps: 5,
            },
            Step::Capture {
                label: "final",
                run: Box::new(|world: &mut CounterWorld| (world.clock.now_ms(), world.runs)),
            },
        ]);
        let output = run(scenario).expect("condition reachable within budget");
        assert_eq!(output.captures[0].value.1, 3);
    }

    #[test]
    fn run_until_budget_exceeded_is_a_named_failure() {
        let scenario = counter_scenario(vec![Step::RunUntil {
            name: "never",
            step: Box::new(|world: &mut CounterWorld| world.runs += 1),
            condition: Box::new(|_: &CounterWorld| false),
            max_steps: 2,
        }]);
        assert_eq!(
            run(scenario).err(),
            Some(ScenarioFailure::RunUntilBudgetExceeded {
                name: "never".to_string(),
                max_steps: 2,
            })
        );
    }

    #[test]
    fn step_panic_is_contained_and_named() {
        let scenario = counter_scenario(vec![Step::Do {
            name: "explode",
            run: Box::new(|_: &mut CounterWorld| panic!("boom-step")),
        }]);
        match run(scenario) {
            Err(ScenarioFailure::StepPanicked { name, message }) => {
                assert_eq!(name, "explode");
                assert_eq!(message, "boom-step");
            }
            other => panic!("expected contained panic, got {other:?}"),
        }
    }

    #[test]
    fn fault_fires_through_host_wrapper_and_unused_is_reported() {
        fn port_call(world: &CounterWorld) -> usize {
            match world.faults.before_call("port") {
                Some(FaultKind::Fail { .. }) => 1,
                _ => 10,
            }
        }
        let mut scenario = counter_scenario(vec![
            Step::Do {
                name: "first-call",
                run: Box::new(move |world: &mut CounterWorld| {
                    world.runs += port_call(world);
                }),
            },
            Step::Do {
                name: "second-call",
                run: Box::new(move |world: &mut CounterWorld| {
                    world.runs += port_call(world);
                }),
            },
            Step::Capture {
                label: "calls",
                run: Box::new(|world: &mut CounterWorld| (world.clock.now_ms(), world.runs)),
            },
        ]);
        scenario.faults = vec![
            FaultSpec {
                target: "port",
                kind: FaultKind::Fail { code: "boom" },
                occurrence: Occurrence::First,
                activate_from_step: None,
                expected_effect: "first call fails",
            },
            FaultSpec {
                target: "never-called",
                kind: FaultKind::Timeout,
                occurrence: Occurrence::First,
                activate_from_step: None,
                expected_effect: "nothing happens",
            },
        ];
        let output = run(scenario).expect("scenario runs");
        assert_eq!(output.captures[0].value.1, 11, "fail(1) then pass(10)");
        assert_eq!(output.unused_faults.len(), 1);
        assert!(
            output.unused_faults[0].contains("never-called"),
            "{:?}",
            output.unused_faults
        );
    }

    #[test]
    fn fidelity_clock_is_derived_and_determinism_needs_every_dimension() {
        let default = FidelityReport::default();
        assert!(!default.is_deterministic());
        assert_eq!(default.weakest_dimension(), "identity:live_minted");

        let seeded = FidelityReport {
            identity: IdentityFidelity::Seeded,
            ..FidelityReport::default()
        };
        assert!(seeded.is_deterministic());
        assert_eq!(seeded.weakest_dimension(), "deterministic");

        // A host-attested Real clock is overridden by derivation.
        let mut scenario = counter_scenario(vec![]);
        scenario.fidelity = FidelityReport {
            clock: ClockFidelity::Real,
            ..FidelityReport::default()
        };
        let output = run(scenario).expect("scenario runs");
        assert_eq!(output.fidelity.clock, ClockFidelity::Virtual);
    }

    fn fabricated_record(
        seq: u64,
        reason: &'static str,
        query_instance: Option<u64>,
    ) -> EvidenceRecord {
        let mut record = EvidenceRecord::new(
            Module::Host,
            EvidenceKind::Outcome,
            reason,
            EvidenceDetail::Host(HostEvidence {
                operation: "op",
                category_code: "cat",
                changed_key_codes: vec![],
            }),
        );
        record.stamp = Stamp {
            session_id: Arc::from("sim-7"),
            seq,
            elapsed_ms: seq * 10,
        };
        record.entity = EntityRef {
            query_label: Some("greeting"),
            query_instance,
            ..Default::default()
        };
        record
    }

    fn fabricated_finding(query_instance: u64) -> Finding {
        Finding {
            code: "query_refresh_deferred",
            subject: EntityRef {
                query_label: Some("greeting"),
                query_instance: Some(query_instance),
                ..Default::default()
            },
            conclusion: "refresh_deferred",
            certainty: Certainty::Confirmed,
            temporal: TemporalScope::RecordedDecision,
            support: Vec::new(),
            unknowns: Vec::new(),
            alternatives: Vec::new(),
            rule_version: RULE_VERSION,
            detail: None,
        }
    }

    fn fabricated_output(
        evidence: Vec<EvidenceRecord>,
        findings: Vec<Finding>,
        captures: Vec<Capture<String>>,
    ) -> ScenarioOutput<String> {
        ScenarioOutput {
            header: SessionHeader {
                session_id: "sim-7".to_string(),
                kind: SessionKind::Simulation,
                clock_kind: ClockKind::Virtual,
                level: Level::Light,
                build: BuildIdentity::default(),
            },
            counters: LossCounters {
                received: evidence.len() as u64,
                rejected: 0,
                evicted: 0,
            },
            evidence,
            captures,
            findings,
            fidelity: FidelityReport::default(),
            unused_faults: Vec::new(),
        }
    }

    #[test]
    fn fingerprint_and_compare_normalize_query_instances_by_first_appearance() {
        let expected = fabricated_output(
            vec![fabricated_record(0, "ready", Some(41))],
            vec![fabricated_finding(41)],
            vec![Capture {
                label: "state",
                value: "ok".to_string(),
            }],
        );
        let actual = fabricated_output(
            vec![fabricated_record(0, "ready", Some(97))],
            vec![fabricated_finding(97)],
            vec![Capture {
                label: "state",
                value: "ok".to_string(),
            }],
        );
        assert_eq!(
            fingerprint(&expected, |value| value.clone()),
            fingerprint(&actual, |value| value.clone())
        );
        assert_eq!(
            compare(&expected, &actual, |a, b| {
                (a != b).then(|| vec!["value"])
            }),
            Ok(())
        );
    }

    #[test]
    fn compare_reports_earliest_mismatch_categories() {
        let base = || {
            fabricated_output(
                vec![
                    fabricated_record(0, "ready", None),
                    fabricated_record(1, "saved", None),
                ],
                vec![],
                vec![Capture {
                    label: "state",
                    value: "ok".to_string(),
                }],
            )
        };

        // Content mismatch names the differing field.
        let mut changed = base();
        changed.evidence[1].reason_code = "exploded";
        assert_eq!(
            compare(&base(), &changed, |_, _| None),
            Err(Divergence::ContentMismatch {
                index: 1,
                fields: vec!["reason_code"],
            })
        );

        // Missing trailing evidence names its sequence.
        let mut short = base();
        short.evidence.pop();
        assert_eq!(
            compare(&base(), &short, |_, _| None),
            Err(Divergence::MissingEvidence { seq: 1 })
        );

        // Pure reordering is an order mismatch, not content.
        let mut reordered = base();
        reordered.evidence.reverse();
        assert_eq!(
            compare(&base(), &reordered, |_, _| None),
            Err(Divergence::OrderMismatch { index: 0 })
        );

        // Capture divergence carries the label.
        let mut capture_changed = base();
        capture_changed.captures[0].value = "broken".to_string();
        assert_eq!(
            compare(&base(), &capture_changed, |a, b| {
                (a != b).then(|| vec!["value"])
            }),
            Err(Divergence::InspectionMismatch {
                label: "state".to_string(),
                fields: vec!["value"],
            })
        );

        // Build identity divergence dominates content.
        let mut other_build = base();
        other_build.header.build = BuildIdentity {
            app_version: Some("9.9.9".to_string()),
            source_revision: None,
            target: None,
        };
        assert_eq!(
            compare(&base(), &other_build, |_, _| None),
            Err(Divergence::IncompatibleSessionOrBuild)
        );
    }
}
