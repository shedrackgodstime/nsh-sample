//! Diagnostic analysis rules (Module 9 §6): pure derivations of
//! findings from supplied evidence + inspection results.
//!
//! Analysis never reads stores, never mutates, never remediates,
//! and never claims more than its inputs support: missing or
//! evicted evidence becomes structured unknowns, torn captures
//! downgrade certainty, and cross-session inputs are excluded
//! and reported. Rule ownership note (§6.6 deviation, recorded):
//! rules live here grouped by owning module rather than inside
//! each producing module — they are pure consumers of the
//! shared evidence/inspection types, and cross-module rules
//! (claim staleness) need one composition point. Modules never
//! depend on this module.

use super::{
    Consistency, EntityRef, EvidenceDetail, EvidenceKind, EvidenceRecord, InspectionResult,
    LossCounters, Module, Outcome,
};
use crate::composition::ScopeHead;
use crate::delivery::DeliveryInspection;
use crate::lifecycle::LifecycleWorkInspection;
use crate::query::QueryInspection;
use crate::readiness::ReadinessSnapshot;

/// Rule-set version carried by every finding.
pub const RULE_VERSION: u32 = 1;

/// Epistemic status of a finding (§6.2) — never severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Certainty {
    Confirmed,
    Inferred,
    Possible,
    Unknown,
}

impl Certainty {
    pub fn code(self) -> &'static str {
        match self {
            Certainty::Confirmed => "confirmed",
            Certainty::Inferred => "inferred",
            Certainty::Possible => "possible",
            Certainty::Unknown => "unknown",
        }
    }
}

/// Whether a conclusion is about a recorded decision then, or
/// current state now (§6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalScope {
    RecordedDecision,
    CurrentState,
}

impl TemporalScope {
    pub fn code(self) -> &'static str {
        match self {
            TemporalScope::RecordedDecision => "recorded_decision",
            TemporalScope::CurrentState => "current_state",
        }
    }
}

/// Whether a referenced evidence record can still be inspected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceAvailability {
    Available,
    /// Proven gone: sequence predates the retained window and
    /// the feed reports evictions.
    Evicted,
    /// Not in the supplied window; the reason (rejected at
    /// arrival vs never produced) cannot be established.
    UnavailableUnknown,
}

impl EvidenceAvailability {
    pub fn code(self) -> &'static str {
        match self {
            EvidenceAvailability::Available => "available",
            EvidenceAvailability::Evicted => "evicted",
            EvidenceAvailability::UnavailableUnknown => "unavailable_unknown",
        }
    }
}

/// Why a required input could not be established (§6.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownReason {
    EvidenceEvicted,
    EvidenceUnavailable,
    InspectionUnavailable,
    WatermarkUnavailable,
    SessionMismatch,
    InconsistentBundle,
}

impl UnknownReason {
    pub fn code(self) -> &'static str {
        match self {
            UnknownReason::EvidenceEvicted => "evidence_evicted",
            UnknownReason::EvidenceUnavailable => "evidence_unavailable",
            UnknownReason::InspectionUnavailable => "inspection_unavailable",
            UnknownReason::WatermarkUnavailable => "watermark_unavailable",
            UnknownReason::SessionMismatch => "session_mismatch",
            UnknownReason::InconsistentBundle => "inconsistent_bundle",
        }
    }
}

/// One thing analysis could not establish, first-class (§6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    pub missing: &'static str,
    pub reason: UnknownReason,
}

/// Typed support reference (§6.3): evidence records by session +
/// sequence, inspection facts by module + field. The connecting
/// rule is named by the finding’s `code` + `rule_version`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportRef {
    Evidence {
        session_id: String,
        seq: u64,
        module: Module,
        kind: EvidenceKind,
        reason_code: &'static str,
        availability: EvidenceAvailability,
    },
    Inspection {
        module: Module,
        field: &'static str,
        consistency: Consistency,
        at_seq: Option<u64>,
    },
}

/// An alternative explanation, with its own certainty/support.
/// Never ranked or probabilised (§6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    pub conclusion: &'static str,
    pub certainty: Certainty,
    pub support: Vec<SupportRef>,
}

/// One diagnostic finding (§6.1). `detail` carries the primary
/// supporting record’s typed detail when the rule is
/// evidence-triggered; inspection-triggered rules leave it
/// `None` and carry their facts in `conclusion` + support.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub subject: EntityRef,
    pub conclusion: &'static str,
    pub certainty: Certainty,
    pub temporal: TemporalScope,
    pub support: Vec<SupportRef>,
    pub unknowns: Vec<Unknown>,
    pub alternatives: Vec<Alternative>,
    pub rule_version: u32,
    pub detail: Option<EvidenceDetail>,
}

impl Finding {
    /// Deterministic subject key for identity/sorting: operation
    /// id when present, else query label/instance, else module.
    pub fn subject_key(&self) -> String {
        if let Some(operation_id) = &self.subject.operation_id {
            return operation_id.clone();
        }
        if let Some(label) = self.subject.query_label {
            return match self.subject.query_instance {
                Some(instance) => format!("{label}#{instance}"),
                None => label.to_string(),
            };
        }
        if let Some(attempt_id) = &self.subject.attempt_id {
            return attempt_id.clone();
        }
        "unknown".to_string()
    }

    /// Deterministic finding identity (§6.6): same conclusion
    /// about the same subject under the same rule version.
    pub fn finding_id(&self) -> String {
        format!(
            "{}:{}:v{}",
            self.code,
            self.subject_key(),
            self.rule_version
        )
    }

    fn new(
        code: &'static str,
        subject: EntityRef,
        conclusion: &'static str,
        certainty: Certainty,
        temporal: TemporalScope,
    ) -> Self {
        Finding {
            code,
            subject,
            conclusion,
            certainty,
            temporal,
            support: Vec::new(),
            unknowns: Vec::new(),
            alternatives: Vec::new(),
            rule_version: RULE_VERSION,
            detail: None,
        }
    }
}

/// Optional per-module inspection inputs. `None` = not supplied
/// (rules that need it degrade to Unknown findings or stay
/// inapplicable per their documented trigger conditions).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct AnalysisInspections {
    pub query: Option<InspectionResult<QueryInspection>>,
    pub delivery: Option<InspectionResult<Option<DeliveryInspection>>>,
    pub lifecycle_work: Option<InspectionResult<Option<LifecycleWorkInspection>>>,
    pub readiness: Option<InspectionResult<ReadinessSnapshot>>,
    pub composition_head: Option<InspectionResult<ScopeHead>>,
}

/// Explicit analysis inputs: a caller-supplied evidence window
/// (typically a bounded-feed snapshot clone), feed loss
/// counters, the expected session (if any), and inspections.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisInput {
    pub evidence: Vec<EvidenceRecord>,
    pub session_id: Option<String>,
    pub counters: LossCounters,
    pub inspections: AnalysisInspections,
}

fn evidence_ref(record: &EvidenceRecord) -> SupportRef {
    SupportRef::Evidence {
        session_id: record.stamp.session_id.to_string(),
        seq: record.stamp.seq,
        module: record.module,
        kind: record.kind,
        reason_code: record.reason_code,
        availability: EvidenceAvailability::Available,
    }
}

fn inspection_ref<T>(
    module: Module,
    field: &'static str,
    result: &InspectionResult<T>,
) -> SupportRef {
    SupportRef::Inspection {
        module,
        field,
        consistency: result.consistency,
        at_seq: result.at_seq(),
    }
}

/// Run the v1 rule set. Pure and deterministic: evidence is
/// sorted by session sequence and deduplicated by
/// `(session, seq)` first; findings are sorted by
/// `(code, subject_key, conclusion)`; no clocks, stores, or
/// randomness are consulted.
pub fn analyze(input: &AnalysisInput) -> Vec<Finding> {
    let expected_session = input.session_id.as_deref();
    let mut mismatched = false;

    let mut evidence: Vec<EvidenceRecord> = Vec::new();
    for record in &input.evidence {
        if expected_session.is_some_and(|s| record.stamp.session_id.as_ref() != s) {
            mismatched = true;
            continue;
        }
        evidence.push(record.clone());
    }
    evidence.sort_by_key(|r| r.stamp.seq);
    evidence
        .dedup_by(|a, b| a.stamp.seq == b.stamp.seq && a.stamp.session_id == b.stamp.session_id);

    // Watermark session mismatches make an inspection unusable
    // for rules, without discarding the input silently.
    let session_ok = |watermark: &Option<crate::diagnostics::CaptureWatermark>| match (
        expected_session,
        watermark,
    ) {
        (Some(expected), Some(wm)) => wm.session_id.as_str() == expected,
        _ => true,
    };
    let query_inspection = input
        .inspections
        .query
        .as_ref()
        .filter(|r| session_ok(&r.watermark));
    let delivery_inspection = input
        .inspections
        .delivery
        .as_ref()
        .filter(|r| session_ok(&r.watermark));
    let lifecycle_inspection = input
        .inspections
        .lifecycle_work
        .as_ref()
        .filter(|r| session_ok(&r.watermark));
    let readiness_inspection = input
        .inspections
        .readiness
        .as_ref()
        .filter(|r| session_ok(&r.watermark));
    let watermark_mismatched = |watermark: &Option<crate::diagnostics::CaptureWatermark>| matches!((expected_session, watermark), (Some(expected), Some(wm)) if wm.session_id.as_str() != expected);
    if input
        .inspections
        .query
        .as_ref()
        .is_some_and(|r| watermark_mismatched(&r.watermark))
        || input
            .inspections
            .delivery
            .as_ref()
            .is_some_and(|r| watermark_mismatched(&r.watermark))
        || input
            .inspections
            .lifecycle_work
            .as_ref()
            .is_some_and(|r| watermark_mismatched(&r.watermark))
        || input
            .inspections
            .readiness
            .as_ref()
            .is_some_and(|r| watermark_mismatched(&r.watermark))
        || input
            .inspections
            .composition_head
            .as_ref()
            .is_some_and(|r| watermark_mismatched(&r.watermark))
    {
        mismatched = true;
    }

    let mut findings = Vec::new();
    rule_query_deferred(&evidence, input, query_inspection, &mut findings);
    rule_delivery_uncertain(delivery_inspection, &mut findings);
    rule_delivery_claim_stale(delivery_inspection, readiness_inspection, &mut findings);
    rule_delivery_contradiction(&evidence, delivery_inspection, &mut findings);
    rule_lifecycle_waiting(lifecycle_inspection, &mut findings);
    rule_recorded_outcomes(&evidence, &mut findings);

    if mismatched {
        findings.push(
            Finding::new(
                "session_mismatch",
                EntityRef::default(),
                "session_mismatch",
                Certainty::Unknown,
                TemporalScope::CurrentState,
            )
            .with_unknown(Unknown {
                missing: "matching_session_evidence",
                reason: UnknownReason::SessionMismatch,
            }),
        );
    }

    findings.sort_by(|a, b| {
        (a.code, a.subject_key(), a.conclusion).cmp(&(b.code, b.subject_key(), b.conclusion))
    });
    findings
}

impl Finding {
    fn with_unknown(mut self, unknown: Unknown) -> Self {
        self.unknowns.push(unknown);
        self
    }
}

fn missing_availability(
    input: &AnalysisInput,
    evidence: &[EvidenceRecord],
) -> EvidenceAvailability {
    let first_seq = evidence.first().map(|r| r.stamp.seq);
    if input.counters.evicted > 0 && first_seq.is_none_or(|seq| seq > 0) {
        EvidenceAvailability::Evicted
    } else {
        EvidenceAvailability::UnavailableUnknown
    }
}

/// R1: a recorded query deferral is a confirmed recorded
/// decision. If only inspection shows the deferred problem and
/// no matching evidence is in the window, the conclusion is
/// only Possible with an evicted/unavailable unknown.
fn rule_query_deferred(
    evidence: &[EvidenceRecord],
    input: &AnalysisInput,
    query_inspection: Option<&InspectionResult<QueryInspection>>,
    findings: &mut Vec<Finding>,
) {
    let mut matched_any = false;
    for record in evidence {
        if record.module != Module::Query {
            continue;
        }
        let (problem, _) = match &record.detail {
            EvidenceDetail::Query(detail) => (detail.problem, detail.availability),
            _ => continue,
        };
        if !matches!(
            problem,
            crate::query::Problem::RefreshDeferred | crate::query::Problem::LoadDeferred
        ) {
            continue;
        }
        matched_any = true;
        findings.push(
            Finding::new(
                "query_refresh_deferred",
                record.entity.clone(),
                problem.code(),
                Certainty::Confirmed,
                TemporalScope::RecordedDecision,
            )
            .with_support(vec![evidence_ref(record)])
            .with_detail(record.detail.clone()),
        );
    }
    if matched_any {
        return;
    }
    if let Some(inspection) = query_inspection {
        let problem = inspection.value.problem;
        if matches!(
            problem,
            crate::query::Problem::RefreshDeferred | crate::query::Problem::LoadDeferred
        ) {
            let availability = missing_availability(input, evidence);
            let reason = match availability {
                EvidenceAvailability::Evicted => UnknownReason::EvidenceEvicted,
                _ => UnknownReason::EvidenceUnavailable,
            };
            findings.push(
                Finding::new(
                    "query_refresh_deferred",
                    EntityRef {
                        query_label: inspection.value.label,
                        query_instance: Some(inspection.value.query_instance),
                        ..Default::default()
                    },
                    problem.code(),
                    Certainty::Possible,
                    TemporalScope::CurrentState,
                )
                .with_support(vec![inspection_ref(Module::Query, "problem", inspection)])
                .with_unknown(Unknown {
                    missing: "query_deferral_evidence",
                    reason,
                }),
            );
        }
    }
}

/// R3: inspected delivery certainty `Uncertain` — the outcome
/// is genuinely not established locally.
fn rule_delivery_uncertain(
    delivery_inspection: Option<&InspectionResult<Option<DeliveryInspection>>>,
    findings: &mut Vec<Finding>,
) {
    let Some(inspection) = delivery_inspection else {
        return;
    };
    let Some(view) = &inspection.value else {
        return;
    };
    if view.certainty != crate::delivery::ExternalCertainty::Uncertain {
        return;
    }
    let support = vec![inspection_ref(Module::Delivery, "certainty", inspection)];
    findings.push(
        Finding::new(
            "delivery_outcome_uncertain",
            EntityRef {
                operation_id: Some(view.operation_id.clone()),
                scope: match &view.scope {
                    crate::delivery::RecordScope::Namespace {
                        namespace,
                        generation,
                    } => Some(crate::diagnostics::ScopeEntity {
                        namespace: namespace.clone(),
                        generation: *generation,
                    }),
                    crate::delivery::RecordScope::Background { .. } => None,
                },
                ..Default::default()
            },
            "outcome_uncertain",
            Certainty::Inferred,
            TemporalScope::CurrentState,
        )
        .with_support(support.clone())
        .with_alternative(Alternative {
            conclusion: "effect_may_have_applied_unrecorded",
            certainty: Certainty::Possible,
            support,
        }),
    );
}

/// R2: claim generation vs current readiness generation.
/// Aligned watermarks (same session, same `at_seq`) → Inferred;
/// differing watermarks → Possible (torn reads possible);
/// missing watermarks → Possible. Equal generations → no finding.
fn rule_delivery_claim_stale(
    delivery_inspection: Option<&InspectionResult<Option<DeliveryInspection>>>,
    readiness_inspection: Option<&InspectionResult<ReadinessSnapshot>>,
    findings: &mut Vec<Finding>,
) {
    let (Some(delivery), Some(readiness)) = (delivery_inspection, readiness_inspection) else {
        return;
    };
    let (Some(view), Some(token)) = (&delivery.value, &readiness.value.scope) else {
        return;
    };
    let claim_generation = match &view.scope {
        crate::delivery::RecordScope::Namespace { generation, .. } => *generation,
        crate::delivery::RecordScope::Background { .. } => return,
    };
    if claim_generation == token.generation() {
        return;
    }
    let tier = match (&delivery.watermark, &readiness.watermark) {
        (Some(a), Some(b)) if a.session_id == b.session_id && a.at_seq == b.at_seq => {
            (Certainty::Inferred, Vec::new())
        }
        (Some(_), Some(_)) => (
            Certainty::Possible,
            vec![Unknown {
                missing: "consistent_capture",
                reason: UnknownReason::InconsistentBundle,
            }],
        ),
        _ => (
            Certainty::Possible,
            vec![Unknown {
                missing: "capture_watermark",
                reason: UnknownReason::WatermarkUnavailable,
            }],
        ),
    };
    let mut finding = Finding::new(
        "delivery_claim_stale",
        EntityRef {
            operation_id: Some(view.operation_id.clone()),
            scope: Some(crate::diagnostics::ScopeEntity {
                namespace: token.namespace().to_string(),
                generation: token.generation(),
            }),
            claim: view
                .claim
                .as_ref()
                .map(|claim| crate::diagnostics::ClaimEntity {
                    token: claim.claim_token.clone(),
                    generation: claim_generation,
                }),
            worker_id: view.claim.as_ref().map(|claim| claim.worker_id.clone()),
            ..Default::default()
        },
        "claim_stale",
        tier.0,
        TemporalScope::CurrentState,
    );
    finding.support = vec![
        inspection_ref(Module::Delivery, "scope", delivery),
        inspection_ref(Module::Readiness, "scope", readiness),
    ];
    finding.unknowns = tier.1;
    findings.push(finding);
}

/// R8: inspected `CertainApplied` contradicted by a failed
/// terminal evidence record for the same operation.
fn rule_delivery_contradiction(
    evidence: &[EvidenceRecord],
    delivery_inspection: Option<&InspectionResult<Option<DeliveryInspection>>>,
    findings: &mut Vec<Finding>,
) {
    let Some(inspection) = delivery_inspection else {
        return;
    };
    let Some(view) = &inspection.value else {
        return;
    };
    if view.certainty != crate::delivery::ExternalCertainty::CertainApplied {
        return;
    }
    let Some(record) = evidence.iter().find(|r| {
        r.module == Module::Delivery
            && r.entity.operation_id.as_deref() == Some(view.operation_id.as_str())
            && r.outcome == Some(Outcome::Failed)
    }) else {
        return;
    };
    findings.push(
        Finding::new(
            "delivery_contradiction",
            record.entity.clone(),
            "contradictory_certainty",
            Certainty::Unknown,
            TemporalScope::CurrentState,
        )
        .with_support(vec![
            inspection_ref(Module::Delivery, "certainty", inspection),
            evidence_ref(record),
        ])
        .with_unknown(Unknown {
            missing: "consistent_authoritative_state",
            reason: UnknownReason::InconsistentBundle,
        }),
    );
}

/// R4: inspected lifecycle waiting reason, stated verbatim.
fn rule_lifecycle_waiting(
    lifecycle_inspection: Option<&InspectionResult<Option<LifecycleWorkInspection>>>,
    findings: &mut Vec<Finding>,
) {
    let Some(inspection) = lifecycle_inspection else {
        return;
    };
    let Some(view) = &inspection.value else {
        return;
    };
    let Some(waiting) = view.waiting_reason else {
        return;
    };
    findings.push(
        Finding::new(
            "lifecycle_waiting",
            EntityRef {
                operation_id: Some(view.work_id.clone()),
                ..Default::default()
            },
            waiting.code(),
            Certainty::Confirmed,
            TemporalScope::CurrentState,
        )
        .with_support(vec![inspection_ref(
            Module::Lifecycle,
            "waiting_reason",
            inspection,
        )]),
    );
}

/// R5–R7: authoritative recorded outcomes (server-truth
/// terminal, fetch admission denial, command rejection/failure).
fn rule_recorded_outcomes(evidence: &[EvidenceRecord], findings: &mut Vec<Finding>) {
    for record in evidence {
        match record.module {
            Module::ServerTruth
                if matches!(record.detail, EvidenceDetail::ServerTruth(_))
                    && record.outcome == Some(Outcome::Failed) =>
            {
                findings.push(
                    Finding::new(
                        "server_truth_terminal",
                        record.entity.clone(),
                        "terminal",
                        Certainty::Confirmed,
                        TemporalScope::RecordedDecision,
                    )
                    .with_support(vec![evidence_ref(record)])
                    .with_detail(record.detail.clone()),
                );
            }
            Module::Fetch if record.kind == EvidenceKind::GateRejected => {
                if let EvidenceDetail::Fetch(detail) = &record.detail {
                    if detail.denial.is_some() {
                        findings.push(
                            Finding::new(
                                "fetch_admission_denied",
                                record.entity.clone(),
                                record.reason_code,
                                Certainty::Confirmed,
                                TemporalScope::RecordedDecision,
                            )
                            .with_support(vec![evidence_ref(record)])
                            .with_detail(record.detail.clone()),
                        );
                    }
                }
            }
            Module::Command
                if matches!(
                    record.outcome,
                    Some(Outcome::Rejected) | Some(Outcome::Failed)
                ) =>
            {
                let code = if record.outcome == Some(Outcome::Rejected) {
                    "command_rejected"
                } else {
                    "command_failed"
                };
                findings.push(
                    Finding::new(
                        code,
                        record.entity.clone(),
                        record.reason_code,
                        Certainty::Confirmed,
                        TemporalScope::RecordedDecision,
                    )
                    .with_support(vec![evidence_ref(record)])
                    .with_detail(record.detail.clone()),
                );
            }
            _ => {}
        }
    }
}

impl Finding {
    fn with_support(mut self, support: Vec<SupportRef>) -> Self {
        self.support = support;
        self
    }

    fn with_alternative(mut self, alternative: Alternative) -> Self {
        self.alternatives.push(alternative);
        self
    }

    fn with_detail(mut self, detail: EvidenceDetail) -> Self {
        self.detail = Some(detail);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{
        CaptureWatermark, Consistency, EvidenceDetail, EvidenceKind, EvidenceRecord,
        InspectionResult, Module, Outcome, Stamp,
    };
    use crate::lifecycle::{WaitingReason, WorkState};
    use crate::query::{Availability, Freshness, Problem, QueryInspection, Recovery};
    use crate::readiness::{ReadinessCoordinator, ReadinessPhase};
    use std::sync::Arc;

    fn record(
        seq: u64,
        module: Module,
        kind: EvidenceKind,
        reason: &'static str,
        outcome: Option<Outcome>,
        entity: EntityRef,
        detail: EvidenceDetail,
    ) -> EvidenceRecord {
        let mut record = EvidenceRecord::new(module, kind, reason, detail).with_entity(entity);
        if let Some(outcome) = outcome {
            record = record.with_outcome(outcome);
        }
        record.stamp = Stamp {
            session_id: Arc::from("s1"),
            seq,
            elapsed_ms: seq * 10,
        };
        record
    }

    fn input(evidence: Vec<EvidenceRecord>) -> AnalysisInput {
        AnalysisInput {
            evidence,
            session_id: Some("s1".to_string()),
            counters: LossCounters::default(),
            inspections: AnalysisInspections::default(),
        }
    }

    fn query_record(seq: u64) -> EvidenceRecord {
        record(
            seq,
            Module::Query,
            EvidenceKind::Outcome,
            "refresh_deferred",
            Some(Outcome::Deferred),
            EntityRef {
                query_label: Some("lessons"),
                query_instance: Some(7),
                ..Default::default()
            },
            EvidenceDetail::Query(crate::diagnostics::QueryEvidence {
                availability: Availability::Full,
                freshness: Freshness::Stale,
                activity: crate::query::Activity::Idle,
                problem: Problem::RefreshDeferred,
                recovery: Recovery::AutoWhenOnline,
                origin: crate::query::DataOrigin::LocalCache,
            }),
        )
    }

    #[test]
    fn query_deferred_confirmed_from_evidence() {
        let findings = analyze(&input(vec![query_record(0)]));
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.code, "query_refresh_deferred");
        assert_eq!(finding.certainty, Certainty::Confirmed);
        assert_eq!(finding.temporal, TemporalScope::RecordedDecision);
        assert_eq!(finding.finding_id(), "query_refresh_deferred:lessons#7:v1");
        match &finding.support[0] {
            SupportRef::Evidence {
                seq, availability, ..
            } => {
                assert_eq!(*seq, 0);
                assert_eq!(*availability, EvidenceAvailability::Available);
            }
            other => panic!("expected evidence support, got {other:?}"),
        }
    }

    #[test]
    fn query_deferred_possible_from_inspection_when_evidence_evicted() {
        let mut input = input(vec![]);
        input.counters = LossCounters {
            received: 3,
            rejected: 0,
            evicted: 3,
        };
        input.inspections.query = Some(InspectionResult::new(
            QueryInspection {
                query_instance: 7,
                label: Some("lessons"),
                availability: Availability::Full,
                freshness: Freshness::Stale,
                activity: crate::query::Activity::Idle,
                problem: Problem::RefreshDeferred,
                recovery: Recovery::AutoWhenOnline,
                origin: crate::query::DataOrigin::LocalCache,
                has_data: true,
                message_key: None,
                scope_generation: 0,
                seq: 3,
                current_token: 3,
            },
            Consistency::PerModuleAtomic,
            None,
        ));
        let findings = analyze(&input);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].certainty, Certainty::Possible);
        assert_eq!(findings[0].temporal, TemporalScope::CurrentState);
        assert_eq!(
            findings[0].unknowns,
            vec![Unknown {
                missing: "query_deferral_evidence",
                reason: UnknownReason::EvidenceEvicted,
            }]
        );
    }

    fn delivery_view(
        certainty: crate::delivery::ExternalCertainty,
    ) -> crate::delivery::DeliveryInspection {
        crate::delivery::DeliveryInspection {
            operation_id: "op1".to_string(),
            scope: crate::delivery::RecordScope::namespace("tenant", 1),
            command: "save".to_string(),
            created_at_ms: 1,
            sequence: 1,
            attempt_count: 1,
            next_attempt_at_ms: 0,
            completed: certainty == crate::delivery::ExternalCertainty::CertainApplied,
            certainty,
            uncertain_since_ms: None,
            claim: Some(crate::delivery::DeliveryClaimInspection {
                claim_token: "op1#1".to_string(),
                worker_id: "w1".to_string(),
                expires_at_ms: 100,
                started: true,
            }),
            terminal: None,
            user_actionable_code: None,
            last_outcome_code: None,
            last_claim_worker: Some("w1".to_string()),
            reclaim_policy_code: "retain_uncertain",
        }
    }

    fn readiness_inspection(
        generation: u64,
        at_seq: Option<u64>,
    ) -> InspectionResult<ReadinessSnapshot> {
        let mut coordinator = ReadinessCoordinator::new();
        let _ = coordinator.rehydrate_scope("tenant", generation);
        // rehydrate is crate-private; fall back via begin+snapshot shape below if needed.
        let _ = &coordinator;
        let snapshot = coordinator.snapshot().clone();
        InspectionResult::new(
            snapshot,
            Consistency::PerModuleAtomic,
            at_seq.map(|seq| CaptureWatermark {
                session_id: "s1".to_string(),
                at_seq: seq,
            }),
        )
    }

    #[test]
    fn delivery_uncertain_inferred_with_alternative() {
        let mut input = input(vec![]);
        input.inspections.delivery = Some(InspectionResult::new(
            Some(delivery_view(crate::delivery::ExternalCertainty::Uncertain)),
            Consistency::WithinTx,
            None,
        ));
        let findings = analyze(&input);
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.code, "delivery_outcome_uncertain");
        assert_eq!(finding.certainty, Certainty::Inferred);
        assert_eq!(finding.alternatives.len(), 1);
        assert_eq!(finding.alternatives[0].certainty, Certainty::Possible);
    }

    #[test]
    fn delivery_contradiction_is_unknown_not_a_claim() {
        let mut input = input(vec![record(
            0,
            Module::Delivery,
            EvidenceKind::Outcome,
            "boom",
            Some(Outcome::Failed),
            EntityRef {
                operation_id: Some("op1".to_string()),
                ..Default::default()
            },
            EvidenceDetail::Delivery(crate::diagnostics::DeliveryEvidence {
                phase: crate::diagnostics::DeliveryPhase::Finished,
                scope: crate::delivery::RecordScope::namespace("tenant", 1),
                certainty: Some(crate::delivery::ExternalCertainty::Uncertain),
                terminal_kind: None,
            }),
        )]);
        input.inspections.delivery = Some(InspectionResult::new(
            Some(delivery_view(
                crate::delivery::ExternalCertainty::CertainApplied,
            )),
            Consistency::WithinTx,
            None,
        ));
        let findings = analyze(&input);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "delivery_contradiction");
        assert_eq!(findings[0].certainty, Certainty::Unknown);
        assert_eq!(
            findings[0].unknowns[0].reason,
            UnknownReason::InconsistentBundle
        );
    }

    #[test]
    fn lifecycle_waiting_is_confirmed_from_inspection() {
        let mut input = input(vec![]);
        let mut view = lifecycle_view();
        view.waiting_reason = Some(WaitingReason::Dependency);
        input.inspections.lifecycle_work = Some(InspectionResult::new(
            Some(view),
            Consistency::WithinTx,
            None,
        ));
        let findings = analyze(&input);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "lifecycle_waiting");
        assert_eq!(findings[0].conclusion, "dependency");
        assert_eq!(findings[0].certainty, Certainty::Confirmed);
    }

    fn lifecycle_view() -> crate::lifecycle::LifecycleWorkInspection {
        crate::lifecycle::LifecycleWorkInspection {
            work_id: "w1".to_string(),
            definition_id: "task".to_string(),
            definition_version: 1,
            durability: crate::lifecycle::Durability::DurableObligation,
            state: WorkState::Waiting,
            waiting_reason: None,
            dependencies: vec![],
            source_event: None,
            declaration_generation: 0,
            ownership_generation: 0,
            execution_scope: None,
            obligation_owner: "local".to_string(),
            validity_scope: None,
            validity_generation: 0,
            delegated_module: None,
            delegated_worker_id: None,
            delegation_declaration_generation: None,
            detached: false,
            transfer: None,
            scheduling_status: crate::lifecycle::SchedulingStatus::NotRequested,
            scheduling_generation: 0,
            is_periodic_anchor: false,
            next_due_ms: 0,
            retry_not_before_ms: None,
            data_revision: 0,
        }
    }

    #[test]
    fn session_mismatch_excludes_records_and_reports_unknown() {
        let mut foreign = query_record(0);
        foreign.stamp.session_id = Arc::from("other-session");
        let findings = analyze(&input(vec![foreign]));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "session_mismatch");
        assert_eq!(findings[0].certainty, Certainty::Unknown);
        assert_eq!(
            findings[0].unknowns[0].reason,
            UnknownReason::SessionMismatch
        );
    }

    #[test]
    fn analysis_is_deterministic_and_read_only() {
        let mut input = input(vec![query_record(1), query_record(0)]);
        let before = input.clone();
        let first = analyze(&input);
        let second = analyze(&input);
        assert_eq!(first, second);
        assert_eq!(input, before, "analysis must not mutate its input");
        // Shuffled input order still dedupes/sorts to the same findings.
        input.evidence.reverse();
        assert_eq!(analyze(&input), first);
    }

    #[test]
    fn delivery_claim_stale_tiers_by_watermark_alignment() {
        let delivery = |at_seq: Option<u64>| {
            InspectionResult::new(
                Some(delivery_view(crate::delivery::ExternalCertainty::Uncertain)),
                Consistency::WithinTx,
                at_seq.map(|seq| CaptureWatermark {
                    session_id: "s1".to_string(),
                    at_seq: seq,
                }),
            )
        };
        let run = |delivery_wm, readiness_gen, readiness_wm| {
            let mut input = input(vec![]);
            input.inspections.delivery = Some(delivery(delivery_wm));
            input.inspections.readiness = Some(readiness_inspection(readiness_gen, readiness_wm));
            analyze(&input)
        };

        // Aligned watermarks -> Inferred, no unknowns.
        let aligned = run(Some(5), 2, Some(5));
        let stale = aligned
            .iter()
            .find(|f| f.code == "delivery_claim_stale")
            .expect("aligned stale finding");
        assert_eq!(stale.certainty, Certainty::Inferred);
        assert!(stale.unknowns.is_empty());

        // Differing watermarks -> Possible + inconsistent bundle.
        let torn = run(Some(5), 2, Some(9));
        let stale = torn
            .iter()
            .find(|f| f.code == "delivery_claim_stale")
            .expect("torn stale finding");
        assert_eq!(stale.certainty, Certainty::Possible);
        assert_eq!(
            stale.unknowns,
            vec![Unknown {
                missing: "consistent_capture",
                reason: UnknownReason::InconsistentBundle,
            }]
        );

        // Missing watermarks -> Possible + watermark unavailable.
        let unwired = run(None, 2, None);
        let stale = unwired
            .iter()
            .find(|f| f.code == "delivery_claim_stale")
            .expect("unwired stale finding");
        assert_eq!(stale.certainty, Certainty::Possible);
        assert_eq!(
            stale.unknowns,
            vec![Unknown {
                missing: "capture_watermark",
                reason: UnknownReason::WatermarkUnavailable,
            }]
        );

        // Equal generations -> no stale finding at all.
        let current = run(Some(5), 1, Some(5));
        assert!(current.iter().all(|f| f.code != "delivery_claim_stale"));
    }

    #[test]
    fn readiness_helper_sanity() {
        let inspected = readiness_inspection(1, Some(2));
        assert_eq!(inspected.value.phase, ReadinessPhase::Starting);
        assert_eq!(inspected.at_seq(), Some(2));
    }
}
