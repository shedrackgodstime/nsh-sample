//! Module 9 §9 H3: public replay/determinism proofs and an
//! independent second host adapter for the simulation harness.
//!
//! The weather host below is deliberately independent of the
//! sample application and of the S1 greeting world: its own
//! source/query types, built only from public `app-model`
//! simulation and diagnostics APIs. It proves deterministic
//! environment construction, handle+feed integration, scenario
//! execution with typed captures, analysis assembly through
//! the public `analyze()`, and deterministic comparison of
//! repeated runs. The sole normalization exercised anywhere
//! here is the approved revised-G3 field: query instances by
//! first appearance (plus session-role stamp replacement
//! inside `compare`/`fingerprint`); capture compare/render
//! closures exclude exactly that field and nothing else.

#![cfg(feature = "simulation")]

use app_model::diagnostics::analysis::{
    AnalysisInput, AnalysisInspections, Certainty, Finding, RULE_VERSION, TemporalScope, analyze,
};
use app_model::diagnostics::{
    BuildIdentity, ClockKind, EvidenceDetail, EvidenceKind, EvidenceRecord, HostEvidence,
    InspectionResult, Level, LossCounters, Module, Outcome, SessionHeader, SessionKind, Stamp,
};
use app_model::query::{
    ChangeBus, ObservableQuery, Problem, Query, QueryInspection, QueryManager, Recovery,
};
use app_model::simulation::{
    ClockFidelity, Divergence, FaultKind, FaultPlan, FaultSpec, FidelityReport, IdentityFidelity,
    InputFidelity, Occurrence, Scenario, ScenarioOutput, SchedulingFidelity, SimEnv, StateFidelity,
    Step, compare, fingerprint, run,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// --- Independent weather host (second adapter) ---

struct WeatherSource {
    temps: Mutex<HashMap<&'static str, i64>>,
}

struct WeatherQuery(&'static str);

impl Query<WeatherSource, &'static str> for WeatherQuery {
    type Output = i64;

    fn dependencies(&self) -> Vec<&'static str> {
        vec![self.0]
    }

    fn identity(&self) -> Option<&'static str> {
        Some(self.0)
    }

    fn execute(&self, source: &WeatherSource) -> Result<Option<i64>, String> {
        Ok(source.temps.lock().unwrap().get(self.0).copied())
    }
}

struct WeatherWorld {
    manager: QueryManager<WeatherSource, &'static str>,
    queries: Vec<ObservableQuery<i64>>,
}

fn weather_build(version: &str) -> BuildIdentity {
    BuildIdentity {
        app_version: Some(version.to_string()),
        source_revision: None,
        target: Some("second-adapter".to_string()),
    }
}

/// One-query weather scenario; parameters are the scenario
/// identity knobs the divergence tests vary one at a time.
fn weather_scenario(
    seed: u64,
    version: &str,
    advance_ms: i64,
    defer: bool,
    with_data: bool,
) -> Scenario<WeatherWorld, InspectionResult<QueryInspection>> {
    let build = weather_build(version);
    let mut scenario = Scenario::new(
        seed,
        Box::new(move |env: &mut SimEnv| {
            let temps = if with_data {
                HashMap::from([("temp-a", 21)])
            } else {
                HashMap::new()
            };
            let source = Arc::new(WeatherSource {
                temps: Mutex::new(temps),
            });
            let manager = QueryManager::new(source, ChangeBus::new());
            manager.set_diagnostics(env.handle.clone());
            let query = manager.observe(WeatherQuery("temp-a"));
            WeatherWorld {
                manager,
                queries: vec![query],
            }
        }),
    );
    scenario.build = build;
    scenario.steps = vec![
        Step::Do {
            name: "load-initial",
            run: Box::new(|world: &mut WeatherWorld| world.manager.load_initial()),
        },
        Step::AdvanceTime {
            delta_ms: advance_ms,
        },
    ];
    if defer {
        scenario.steps.push(Step::Do {
            name: "defer-refresh",
            run: Box::new(|world: &mut WeatherWorld| {
                let token = world.queries[0].begin_refresh();
                world.queries[0].defer_refresh(
                    token,
                    Problem::RefreshDeferred,
                    Recovery::AutoWhenOnline,
                );
            }),
        });
    }
    scenario.steps.push(Step::Capture {
        label: "query",
        run: Box::new(|world: &mut WeatherWorld| world.queries[0].inspect()),
    });
    scenario.analyze_with = Some(Box::new(|_world: &WeatherWorld, captures| {
        AnalysisInspections {
            query: captures.first().map(|capture| capture.value.clone()),
            ..Default::default()
        }
    }));
    scenario
}

/// Capture render/compare exclude ONLY the query instance
/// (revised G3 sole normalization field); every behavioral
/// field participates.
fn render_query_capture(capture: &InspectionResult<QueryInspection>) -> String {
    let q = &capture.value;
    format!(
        "{}|{:?}|{:?}|{:?}|{}|{}|{}",
        q.label.unwrap_or("-"),
        q.problem,
        q.availability,
        q.freshness,
        q.has_data,
        q.seq,
        capture.at_seq().map(|s| s.to_string()).unwrap_or_default(),
    )
}

fn compare_query_capture(
    a: &InspectionResult<QueryInspection>,
    b: &InspectionResult<QueryInspection>,
) -> Option<Vec<&'static str>> {
    (render_query_capture(a) != render_query_capture(b)).then(|| vec!["query"])
}

#[test]
fn replay_same_identity_twice_is_equivalent_after_query_instance_normalization() {
    let first = run(weather_scenario(77, "1.0.0", 50, true, true)).expect("first run");
    let second = run(weather_scenario(77, "1.0.0", 50, true, true)).expect("second run");

    for output in [&first, &second] {
        let seqs: Vec<u64> = output.evidence.iter().map(|r| r.stamp.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2], "evidence sequence is deterministic");
        let elapsed: Vec<u64> = output.evidence.iter().map(|r| r.stamp.elapsed_ms).collect();
        assert_eq!(elapsed, vec![0, 50, 50]);
        assert_eq!(output.counters.received, 3);
        assert_eq!(output.counters.evicted, 0);
        assert_eq!(output.counters.rejected, 0);
        assert_eq!(output.findings.len(), 1);
        assert_eq!(output.findings[0].code, "query_refresh_deferred");
        assert_eq!(output.findings[0].certainty, Certainty::Confirmed);
        assert_eq!(output.findings[0].conclusion, "refresh_deferred");
    }

    // Raw query instances genuinely differ across runs (the
    // process-global counter) — equivalence is normalization,
    // not bit-equality, exactly as §9.7 states.
    assert_ne!(
        first.captures[0].value.value.query_instance,
        second.captures[0].value.value.query_instance
    );
    assert_ne!(
        first.evidence[0].entity.query_instance,
        second.evidence[0].entity.query_instance
    );

    assert_eq!(
        compare(&first, &second, compare_query_capture),
        Ok(()),
        "normalized traces compare equal"
    );
    assert_eq!(
        fingerprint(&first, render_query_capture),
        fingerprint(&second, render_query_capture)
    );

    // Analysis assembly is recomputable host-side through the
    // public API and reproduces the runner's findings exactly
    // (same run, same raw instances).
    let input = AnalysisInput {
        evidence: first.evidence.clone(),
        session_id: Some(first.header.session_id.clone()),
        counters: first.counters,
        inspections: AnalysisInspections {
            query: Some(first.captures[0].value.clone()),
            ..Default::default()
        },
    };
    assert_eq!(analyze(&input), first.findings);

    // Repeated runs never upgrade fidelity: both runs carry the
    // same honest report (identity stays live-minted).
    assert_eq!(first.fidelity, second.fidelity);
    assert!(!first.fidelity.is_deterministic());
    assert_eq!(first.fidelity.weakest_dimension(), "identity:live_minted");
    assert_eq!(first.fidelity.clock, ClockFidelity::Virtual);
}

#[test]
fn changed_build_input_or_steps_are_not_treated_as_the_same_scenario() {
    let base = run(weather_scenario(77, "1.0.0", 50, true, true)).expect("base run");

    // Build identity is scenario identity (§9.2): incompatible,
    // and the fingerprint changes with it.
    let other_build = run(weather_scenario(77, "2.0.0", 50, true, true)).expect("other build run");
    assert_eq!(
        compare(&base, &other_build, compare_query_capture),
        Err(Divergence::IncompatibleSessionOrBuild)
    );
    assert_ne!(
        fingerprint(&base, render_query_capture),
        fingerprint(&other_build, render_query_capture)
    );

    // Changed initial input (no data behind the query): the
    // first evidence record diverges at index 0.
    let no_data = run(weather_scenario(77, "1.0.0", 50, true, false)).expect("no-data run");
    match compare(&base, &no_data, compare_query_capture) {
        Err(Divergence::ContentMismatch { index, fields }) => {
            assert_eq!(index, 0);
            assert!(fields.contains(&"reason_code"), "fields: {fields:?}");
        }
        other => panic!("expected earliest content mismatch, got {other:?}"),
    }

    // Changed step timing: elapsed stamps diverge at the first
    // post-advance record, nothing is hidden by normalization.
    let later = run(weather_scenario(77, "1.0.0", 99, true, true)).expect("later run");
    assert_eq!(
        compare(&base, &later, compare_query_capture),
        Err(Divergence::ContentMismatch {
            index: 1,
            fields: vec!["stamp.elapsed_ms"],
        })
    );

    // Dropped step: trailing evidence is missing, named by seq.
    let undeferred = run(weather_scenario(77, "1.0.0", 50, false, true)).expect("undeferred run");
    assert_eq!(
        compare(&base, &undeferred, compare_query_capture),
        Err(Divergence::MissingEvidence { seq: 1 })
    );
}

// --- Host-record ordering (real evidence, minimal world) ---

struct HandleWorld {
    handle: app_model::diagnostics::DiagnosticsHandle,
}

fn host_draft(reason_code: &'static str, operation: &'static str) -> EvidenceRecord {
    EvidenceRecord::new(
        Module::Host,
        EvidenceKind::Outcome,
        reason_code,
        EvidenceDetail::Host(HostEvidence {
            operation,
            category_code: "repository",
            changed_key_codes: vec![],
        }),
    )
    .with_outcome(Outcome::Succeeded)
}

fn host_scenario(
    seed: u64,
    records: &[(&'static str, &'static str)],
) -> Scenario<HandleWorld, String> {
    let steps = records
        .iter()
        .map(|&(name, reason)| Step::Do {
            name,
            run: Box::new(move |world: &mut HandleWorld| {
                world.handle.record(host_draft(reason, "op"));
            }),
        })
        .collect();
    let mut scenario = Scenario::new(
        seed,
        Box::new(|env: &mut SimEnv| HandleWorld {
            handle: env.handle.clone(),
        }),
    );
    scenario.steps = steps;
    scenario
}

#[test]
fn replay_distinguishes_order_missing_and_content_real_evidence() {
    let ordered = run(host_scenario(
        31,
        &[
            ("record-alpha", "alpha"),
            ("record-beta", "beta"),
            ("record-gamma", "gamma"),
        ],
    ))
    .expect("ordered");
    let reordered = run(host_scenario(
        31,
        &[
            ("record-beta", "beta"),
            ("record-alpha", "alpha"),
            ("record-gamma", "gamma"),
        ],
    ))
    .expect("reordered");
    assert_eq!(
        compare(&ordered, &reordered, |a: &String, b: &String| {
            (a != b).then(|| vec!["value"])
        }),
        Err(Divergence::OrderMismatch { index: 0 })
    );

    let short = run(host_scenario(
        31,
        &[("record-alpha", "alpha"), ("record-beta", "beta")],
    ))
    .expect("short");
    assert_eq!(
        compare(&ordered, &short, |a: &String, b: &String| {
            (a != b).then(|| vec!["value"])
        }),
        Err(Divergence::MissingEvidence { seq: 2 })
    );
    assert_ne!(
        fingerprint(&ordered, |value: &String| value.clone()),
        fingerprint(&short, |value: &String| value.clone())
    );
}

// --- Fabricated-output divergence matrix (category isolation) ---

fn fabricated_record(reason: &'static str) -> EvidenceRecord {
    let mut record = host_draft(reason, "op");
    record.stamp = Stamp {
        session_id: Arc::from("sim-77"),
        seq: 0,
        elapsed_ms: 0,
    };
    record
}

fn fabricated_finding(conclusion: &'static str) -> Finding {
    Finding {
        code: "query_refresh_deferred",
        subject: Default::default(),
        conclusion,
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
    captures: Vec<(&'static str, String)>,
) -> ScenarioOutput<String> {
    ScenarioOutput {
        header: SessionHeader {
            session_id: "sim-77".to_string(),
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
        findings,
        captures: captures
            .into_iter()
            .map(|(label, value)| app_model::simulation::Capture { label, value })
            .collect(),
        fidelity: FidelityReport::default(),
        unused_faults: Vec::new(),
    }
}

fn string_capture_compare(a: &String, b: &String) -> Option<Vec<&'static str>> {
    (a != b).then(|| vec!["value"])
}

#[test]
fn compare_reports_earliest_divergence_in_category_stages() {
    let base = || {
        fabricated_output(
            vec![fabricated_record("succeeded")],
            vec![],
            vec![("state", "ok".to_string())],
        )
    };

    // Inspection mismatch carries the capture label.
    let mut capture_changed = base();
    capture_changed.captures[0].value = "broken".to_string();
    assert_eq!(
        compare(&base(), &capture_changed, string_capture_compare),
        Err(Divergence::InspectionMismatch {
            label: "state".to_string(),
            fields: vec!["value"],
        })
    );

    // A label change is reported at the earliest differing label.
    let two = fabricated_output(
        vec![fabricated_record("succeeded")],
        vec![],
        vec![("first", "ok".to_string()), ("second", "ok".to_string())],
    );
    let relabelled = fabricated_output(
        vec![fabricated_record("succeeded")],
        vec![],
        vec![("first", "ok".to_string()), ("renamed", "ok".to_string())],
    );
    assert_eq!(
        compare(&two, &relabelled, string_capture_compare),
        Err(Divergence::InspectionMismatch {
            label: "second".to_string(),
            fields: vec!["label"],
        })
    );

    // Missing capture is an inspection mismatch, not evidence loss.
    let missing_capture = fabricated_output(vec![fabricated_record("succeeded")], vec![], vec![]);
    assert_eq!(
        compare(&base(), &missing_capture, string_capture_compare),
        Err(Divergence::InspectionMismatch {
            label: "state".to_string(),
            fields: vec!["missing_capture"],
        })
    );

    // Evidence divergence precedes capture divergence (earliest stage).
    let mut both_changed = base();
    both_changed.evidence[0].reason_code = "exploded";
    both_changed.captures[0].value = "broken".to_string();
    assert_eq!(
        compare(&base(), &both_changed, string_capture_compare),
        Err(Divergence::ContentMismatch {
            index: 0,
            fields: vec!["reason_code"],
        })
    );

    // Findings-only divergence (analyze_with read uncaptured
    // world state) surfaces after captures, as content.
    let with_finding = fabricated_output(
        vec![fabricated_record("succeeded")],
        vec![fabricated_finding("refresh_deferred")],
        vec![("state", "ok".to_string())],
    );
    assert_eq!(
        compare(&base(), &with_finding, string_capture_compare),
        Err(Divergence::ContentMismatch {
            index: 0,
            fields: vec!["findings"],
        })
    );
}

// --- Query-instance identity relationships (two queries) ---

fn two_query_scenario(
    defer_first: bool,
) -> Scenario<WeatherWorld, InspectionResult<QueryInspection>> {
    let mut scenario = Scenario::new(
        55,
        Box::new(|env: &mut SimEnv| {
            let source = Arc::new(WeatherSource {
                temps: Mutex::new(HashMap::from([("temp-a", 21), ("temp-b", 18)])),
            });
            let manager = QueryManager::new(source, ChangeBus::new());
            manager.set_diagnostics(env.handle.clone());
            let first = manager.observe(WeatherQuery("temp-a"));
            let second = manager.observe(WeatherQuery("temp-b"));
            WeatherWorld {
                manager,
                queries: vec![first, second],
            }
        }),
    );
    scenario.steps = vec![
        Step::Do {
            name: "load-initial",
            run: Box::new(|world: &mut WeatherWorld| world.manager.load_initial()),
        },
        Step::Do {
            name: "defer-chosen",
            run: Box::new(move |world: &mut WeatherWorld| {
                let index = if defer_first { 0 } else { 1 };
                let token = world.queries[index].begin_refresh();
                world.queries[index].defer_refresh(
                    token,
                    Problem::RefreshDeferred,
                    Recovery::AutoWhenOnline,
                );
            }),
        },
        Step::Capture {
            label: "qa",
            run: Box::new(|world: &mut WeatherWorld| world.queries[0].inspect()),
        },
        Step::Capture {
            label: "qb",
            run: Box::new(|world: &mut WeatherWorld| world.queries[1].inspect()),
        },
    ];
    scenario
}

#[test]
fn query_instance_normalization_preserves_which_query_deferred() {
    let first_a = run(two_query_scenario(true)).expect("defer first, run A");
    let first_b = run(two_query_scenario(true)).expect("defer first, run B");
    assert_eq!(compare(&first_a, &first_b, compare_query_capture), Ok(()));
    assert_eq!(
        fingerprint(&first_a, render_query_capture),
        fingerprint(&first_b, render_query_capture)
    );

    // Deferring the OTHER query is a behavioral change:
    // normalization maps instances by first appearance (ready
    // records fix temp-a=1, temp-b=2 in both runs), so the
    // swap still diverges at the refreshing record.
    let second = run(two_query_scenario(false)).expect("defer second");
    match compare(&first_a, &second, compare_query_capture) {
        Err(Divergence::ContentMismatch { index, fields }) => {
            assert_eq!(index, 2, "refreshing record of the chosen query");
            assert!(
                fields.contains(&"entity.query_instance"),
                "fields: {fields:?}"
            );
        }
        other => panic!("expected identity content mismatch, got {other:?}"),
    }
    assert_ne!(
        fingerprint(&first_a, render_query_capture),
        fingerprint(&second, render_query_capture)
    );
}

// --- Fault plan is scenario identity; trace equality is not ---

struct CounterWorld {
    runs: i64,
    faults: Arc<FaultPlan>,
}

fn counter_scenario(faults: Vec<FaultSpec>) -> Scenario<CounterWorld, i64> {
    let mut scenario = Scenario::new(
        66,
        Box::new(|env: &mut SimEnv| CounterWorld {
            runs: 0,
            faults: Arc::clone(&env.faults),
        }),
    );
    scenario.faults = faults;
    scenario.steps = vec![
        Step::Do {
            name: "call-port",
            run: Box::new(|world: &mut CounterWorld| {
                world.runs += match world.faults.before_call("port") {
                    Some(FaultKind::Fail { .. }) => 1,
                    _ => 10,
                };
            }),
        },
        Step::Capture {
            label: "runs",
            run: Box::new(|world: &mut CounterWorld| world.runs),
        },
    ];
    scenario
}

fn i64_capture_compare(a: &i64, b: &i64) -> Option<Vec<&'static str>> {
    (a != b).then(|| vec!["value"])
}

#[test]
fn changed_fault_plan_that_fires_diverges_and_unfired_plan_stays_visible() {
    let plain = run(counter_scenario(vec![])).expect("no faults");
    let failing = run(counter_scenario(vec![FaultSpec {
        target: "port",
        kind: FaultKind::Fail { code: "boom" },
        occurrence: Occurrence::First,
        activate_from_step: None,
        expected_effect: "first call fails",
    }]))
    .expect("failing fault");
    assert_eq!(plain.captures[0].value, 10);
    assert_eq!(failing.captures[0].value, 1);
    assert_eq!(
        compare(&plain, &failing, i64_capture_compare),
        Err(Divergence::InspectionMismatch {
            label: "runs".to_string(),
            fields: vec!["value"],
        })
    );
    assert_ne!(
        fingerprint(&plain, |v: &i64| v.to_string()),
        fingerprint(&failing, |v: &i64| v.to_string())
    );

    // An unfired plan change leaves the TRACE equal (compare
    // and fingerprint agree) but is never silently absorbed:
    // unused_faults names the spec that never fired.
    let dormant = run(counter_scenario(vec![FaultSpec {
        target: "never",
        kind: FaultKind::Timeout,
        occurrence: Occurrence::First,
        activate_from_step: None,
        expected_effect: "nothing happens",
    }]))
    .expect("dormant fault");
    assert_eq!(compare(&plain, &dormant, i64_capture_compare), Ok(()));
    assert_eq!(
        fingerprint(&plain, |v: &i64| v.to_string()),
        fingerprint(&dormant, |v: &i64| v.to_string())
    );
    assert!(plain.unused_faults.is_empty());
    assert_eq!(dormant.unused_faults, vec!["never:nothing happens"]);
}

// --- Fidelity: weakest-dimension rule (§9.7) ---

#[test]
fn fidelity_never_exceeds_its_weakest_dimension() {
    let strong = FidelityReport {
        clock: ClockFidelity::Virtual,
        scheduling: SchedulingFidelity::Controlled,
        inputs: InputFidelity::FullyControlled,
        identity: IdentityFidelity::Seeded,
        faults: app_model::simulation::FaultFidelity::Deterministic,
        state: StateFidelity::Isolated,
    };
    assert!(strong.is_deterministic());
    assert_eq!(strong.weakest_dimension(), "deterministic");

    let weakened = [
        (
            FidelityReport {
                clock: ClockFidelity::Real,
                ..strong
            },
            "clock:real",
        ),
        (
            FidelityReport {
                scheduling: SchedulingFidelity::PartiallyControlled,
                ..strong
            },
            "scheduling:not_controlled",
        ),
        (
            FidelityReport {
                inputs: InputFidelity::External,
                ..strong
            },
            "inputs:not_fully_controlled",
        ),
        (
            FidelityReport {
                identity: IdentityFidelity::LiveMinted,
                ..strong
            },
            "identity:live_minted",
        ),
        (
            FidelityReport {
                faults: app_model::simulation::FaultFidelity::Uncontrolled,
                ..strong
            },
            "faults:not_deterministic",
        ),
        (
            FidelityReport {
                state: StateFidelity::Shared,
                ..strong
            },
            "state:not_isolated",
        ),
    ];
    for (report, weakest) in weakened {
        assert!(
            !report.is_deterministic(),
            "{weakest} must not claim deterministic"
        );
        assert_eq!(report.weakest_dimension(), weakest);
    }

    // Defaults are honest ceilings, not upgrades: identity
    // stays live-minted unless the host attests Seeded.
    let default = FidelityReport::default();
    assert!(!default.is_deterministic());
    assert_eq!(default.weakest_dimension(), "identity:live_minted");
}

#[test]
fn attested_weak_fidelity_is_preserved_and_clock_stays_derived() {
    let mut scenario = weather_scenario(88, "1.0.0", 10, false, true);
    scenario.fidelity.scheduling = SchedulingFidelity::Uncontrolled;
    scenario.fidelity.clock = ClockFidelity::Real;
    let output = run(scenario).expect("runs");
    // Runner-derived clock wins over attestation; attested
    // scheduling weakness is preserved verbatim and dominates.
    assert_eq!(output.fidelity.clock, ClockFidelity::Virtual);
    assert_eq!(output.fidelity.scheduling, SchedulingFidelity::Uncontrolled);
    assert!(!output.fidelity.is_deterministic());
    assert_eq!(
        output.fidelity.weakest_dimension(),
        "scheduling:not_controlled"
    );
}

// --- Deterministic environment construction (SimEnv public API) ---

#[test]
fn sim_env_construction_is_deterministic_with_one_shared_timebase() {
    let build = weather_build("2.0.0");
    let first = SimEnv::new(42, Level::Light, 8, build.clone(), vec![]);
    let second = SimEnv::new(42, Level::Light, 8, build.clone(), vec![]);

    assert_eq!(first.handle.header(), second.handle.header());
    assert_eq!(first.handle.header().session_id, "sim-42");
    assert_eq!(first.handle.header().kind, SessionKind::Simulation);
    assert_eq!(first.handle.header().clock_kind, ClockKind::Virtual);
    assert_eq!(first.feed.capacity(), 8);
    assert_eq!(first.feed.header(), first.handle.header());

    // One timebase: advancing the stamp source moves the
    // fetch clock and the env reads together.
    first.stamp_source.advance(50);
    assert_eq!(first.fetch_clock.now_ms(), 50);
    assert_eq!(first.now_ms(), 50);
    assert_eq!(second.now_ms(), 0);

    // Seeded RNG streams are reproducible per seed only.
    let draws_first: Vec<u64> = (0..3).map(|_| first.rng.next_u64()).collect();
    let draws_second: Vec<u64> = (0..3).map(|_| second.rng.next_u64()).collect();
    assert_eq!(draws_first, draws_second);
    let other = SimEnv::new(43, Level::Light, 8, build, vec![]);
    let draws_other: Vec<u64> = (0..3).map(|_| other.rng.next_u64()).collect();
    assert_ne!(draws_first, draws_other);

    // Handle + bounded feed integration through public APIs.
    first.handle.record(host_draft("succeeded", "deposit"));
    let snapshot = first.feed.snapshot();
    assert_eq!(snapshot.records.len(), 1);
    assert_eq!(snapshot.records[0].stamp.session_id.as_ref(), "sim-42");
    assert_eq!(snapshot.records[0].stamp.seq, 0);
    assert_eq!(snapshot.counters.received, 1);
}
