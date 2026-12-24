//! Case Executive Readiness & Release Gate Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies the caller's marking ceiling **first**, then optional
//! bi-temporal filtering, and evaluates every KPI, gate, and release-ceiling
//! simulation strictly on post-redaction visible records so hidden objects
//! never leak into the readiness certificate.
//!
//! The original SHA-256 audit chain is verified before redaction because
//! [`redact_investigation`] reseals surviving rows. Gate labels and sample ids
//! still come only from the caller-visible snapshot.

use std::collections::{BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::agent::ProposalStatus;
use super::assertion_conflicts::{AssertionConflictStudioSpec, build_assertion_conflict_studio};
use super::audit::verify_audit_chain;
use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::evidence_vault::{EvidenceVaultSpec, build_evidence_vault};
use super::finding::Finding;
use super::health_diagnostics::{HealthStudioSpec, build_health_studio};
use super::hypothesis::{HypothesisStatus, ach_matrix};
use super::marking::Marking;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::relationship::Relationship;
use super::resolution::suggest_resolutions;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Maximum sample ids / labels attached to one gate.
pub const MAX_RELEASE_GATE_SAMPLES: usize = 10;

/// Default simulated release ceiling when the caller omits one and has no clearance.
pub const DEFAULT_RELEASE_CEILING: Marking = Marking::TlpAmber;

const GENERIC_NOT_FOUND: &str = "investigation not found";

const WEIGHT_AUDIT: u32 = 16;
const WEIGHT_CONFLICTS: u32 = 14;
const WEIGHT_AI_LEAKAGE: u32 = 14;
const WEIGHT_PENDING_REVIEW: u32 = 10;
const WEIGHT_SOURCE_RELIABILITY: u32 = 12;
const WEIGHT_ONTOLOGY_HEALTH: u32 = 12;
const WEIGHT_ACH: u32 = 10;
const WEIGHT_MARKING_HYGIENE: u32 = 12;

const HEALTH_BLOCK_SCORE: u8 = 50;
const HEALTH_WARN_SCORE: u8 = 75;
const NATO_COVERAGE_BLOCK: f64 = 0.50;
const NATO_COVERAGE_WARN: f64 = 0.80;
const WEAK_NATO_BLOCK_SHARE: f64 = 0.40;

/// Unvalidated query parameters for `GET …/readiness/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ReleaseReadinessRequest {
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub strict: Option<String>,
    #[serde(default)]
    pub release_ceiling: Option<String>,
    #[serde(default)]
    pub target_marking: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated release-readiness specification.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseReadinessSpec {
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub strict: bool,
    pub marking_ceiling: Option<Marking>,
    pub release_ceiling: Marking,
}

impl Default for ReleaseReadinessSpec {
    fn default() -> Self {
        Self {
            as_of: None,
            known_at: None,
            strict: false,
            marking_ceiling: None,
            release_ceiling: DEFAULT_RELEASE_CEILING,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseReadinessError {
    BadRequest(String),
    NotFound(String),
}

impl ReleaseReadinessError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound(_))
    }
}

impl std::fmt::Display for ReleaseReadinessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ReleaseReadinessError {}

/// Gate outcome before and after strict-mode escalation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseGateStatus {
    Pass,
    Warn,
    Block,
}

impl ReleaseGateStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Block => "block",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Block => 0,
            Self::Warn => 1,
            Self::Pass => 2,
        }
    }
}

/// Executive release verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseVerdict {
    Ready,
    ReadyWithWarnings,
    Blocked,
}

impl ReleaseVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::ReadyWithWarnings => "ready_with_warnings",
            Self::Blocked => "blocked",
        }
    }
}

/// Included vs redacted counts for one object family.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRedactionBucket {
    pub included: u64,
    pub redacted: u64,
}

/// Target release-ceiling redaction preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseRedactionPreview {
    pub release_ceiling: Marking,
    pub entities: ReleaseRedactionBucket,
    pub relationships: ReleaseRedactionBucket,
    pub evidence: ReleaseRedactionBucket,
    pub assertions: ReleaseRedactionBucket,
    pub redaction_rate_pct: f64,
}

/// One deterministic pre-release governance gate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseGateResult {
    pub gate_id: String,
    pub title: String,
    pub category: String,
    pub status: ReleaseGateStatus,
    pub score_weight: u32,
    pub earned_points: u32,
    pub summary: String,
    pub metric_label: String,
    pub affected_count: u64,
    pub remediation_studio: String,
    pub remediation_hint: String,
    pub affected_ids: Vec<String>,
    pub affected_labels: Vec<String>,
}

/// Counts of gate statuses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseGateCounts {
    pub passed: u32,
    pub warned: u32,
    pub blocked: u32,
}

/// One remediation queue row, sorted by severity then gate id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRemediationItem {
    pub gate_id: String,
    pub status: ReleaseGateStatus,
    pub title: String,
    pub remediation_studio: String,
    pub remediation_hint: String,
    pub affected_count: u64,
}

/// Full read-only release-readiness payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseReadinessView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub release_ceiling: Marking,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub strict: bool,
    pub verdict: ReleaseVerdict,
    pub readiness_score: u32,
    pub gate_counts: ReleaseGateCounts,
    pub audit_chain_head_hash: String,
    pub audit_entry_count: u64,
    pub redaction_preview: ReleaseRedactionPreview,
    pub gates: Vec<ReleaseGateResult>,
    pub remediation_queue: Vec<ReleaseRemediationItem>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_release_readiness_spec(
    request: &ReleaseReadinessRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<ReleaseReadinessSpec, ReleaseReadinessError> {
    let marking_ceiling = parse_optional_marking(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
        "marking_ceiling",
    )?;
    let release_raw = request
        .release_ceiling
        .as_deref()
        .or(request.target_marking.as_deref());
    let release_ceiling = match release_raw {
        None => marking_ceiling.unwrap_or(DEFAULT_RELEASE_CEILING),
        Some(raw) if raw.trim().is_empty() => marking_ceiling.unwrap_or(DEFAULT_RELEASE_CEILING),
        Some(raw) => parse_required_marking(raw, "release_ceiling")?,
    };
    if marking_ceiling.is_some_and(|ceiling| release_ceiling.exceeds(ceiling)) {
        return Err(ReleaseReadinessError::bad_request(
            "release_ceiling exceeds caller marking_ceiling",
        ));
    }
    let strict = parse_strict(request.strict.as_deref())?;
    Ok(ReleaseReadinessSpec {
        as_of,
        known_at,
        strict,
        marking_ceiling,
        release_ceiling,
    })
}

/// Builds the read-only release-readiness studio view.
///
/// `reference_time` is the explicit clock for reused health / vault scoring so
/// unit tests stay deterministic. Callers pass `as_of` when present, otherwise
/// `Utc::now()`.
pub fn build_release_readiness(
    data: &InvestigationData,
    spec: &ReleaseReadinessSpec,
    reference_time: DateTime<Utc>,
) -> Result<ReleaseReadinessView, ReleaseReadinessError> {
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(ReleaseReadinessError::not_found(GENERIC_NOT_FOUND));
    }
    let original_audit = verify_audit_chain(&data.audit);
    let visible = prepare_visible_data(data, spec);
    let preview = simulate_release_preview(&visible, spec.release_ceiling);
    let released = redact_investigation(&visible, spec.release_ceiling).0;
    let mut gates = vec![
        evaluate_audit_gate(&original_audit),
        evaluate_conflict_gate(data, spec, reference_time),
        evaluate_ai_leakage_gate(&visible, &released),
        evaluate_pending_review_gate(&visible),
        evaluate_source_reliability_gate(data, spec, reference_time),
        evaluate_ontology_health_gate(data, spec, reference_time),
        evaluate_ach_gate(&visible),
        evaluate_marking_hygiene_gate(&visible, spec.release_ceiling),
    ];
    if spec.strict {
        escalate_warnings(&mut gates);
    }
    score_gates(&mut gates);
    let gate_counts = count_gate_statuses(&gates);
    let readiness_score = gates
        .iter()
        .map(|gate| gate.earned_points)
        .sum::<u32>()
        .min(100);
    let verdict = verdict_from_counts(&gate_counts);
    let remediation_queue = build_remediation_queue(&gates);
    Ok(ReleaseReadinessView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        release_ceiling: spec.release_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        strict: spec.strict,
        verdict,
        readiness_score,
        gate_counts,
        audit_chain_head_hash: original_audit.head_hash,
        audit_entry_count: visible.audit.len() as u64,
        redaction_preview: preview,
        gates,
        remediation_queue,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a readiness payload to JSON for leak tests. Never panics.
pub fn release_readiness_json_for_leak_check(view: &ReleaseReadinessView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_optional_marking(
    raw: Option<&str>,
    name: &str,
) -> Result<Option<Marking>, ReleaseReadinessError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => parse_required_marking(value, name).map(Some),
    }
}

fn parse_required_marking(raw: &str, name: &str) -> Result<Marking, ReleaseReadinessError> {
    Marking::parse(raw)
        .map_err(|error| ReleaseReadinessError::bad_request(format!("invalid {name}: {error}")))
}

fn parse_strict(raw: Option<&str>) -> Result<bool, ReleaseReadinessError> {
    let Some(raw) = raw else {
        return Ok(false);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(false),
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(ReleaseReadinessError::bad_request(format!(
            "invalid strict {other:?}; use true or false"
        ))),
    }
}

fn prepare_visible_data(
    data: &InvestigationData,
    spec: &ReleaseReadinessSpec,
) -> InvestigationData {
    let redacted = match spec.marking_ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    };
    let mut snapshot = match spec.as_of {
        Some(valid_at) => snapshot_as_of(&redacted, TemporalQuery::new(valid_at, spec.known_at)),
        None => redacted,
    };
    if let Some(ceiling) = spec.known_at.or(spec.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    snapshot
}

fn retain_records_known_at(data: &mut InvestigationData, ceiling: Timestamp) {
    data.sources.retain(|source| source.retrieved_at <= ceiling);
    data.entities.retain(|entity| entity.created_at <= ceiling);
    let kept_entities: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    let kept_sources: HashSet<Uuid> = data.sources.iter().map(|source| source.id).collect();
    data.relationships.retain(|relationship| {
        relationship.created_at <= ceiling
            && kept_entities.contains(&relationship.from_id)
            && kept_entities.contains(&relationship.to_id)
    });
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
    data.property_assertions
        .retain(|assertion| assertion.asserted_at <= ceiling);
    data.hypotheses
        .retain(|hypothesis| hypothesis.created_at <= ceiling);
    data.hypothesis_evidence
        .retain(|row| row.created_at <= ceiling);
    data.proposals
        .retain(|proposal| proposal.created_at <= ceiling);
    data.audit.retain(|entry| entry.occurred_at <= ceiling);
    for entity in &mut data.entities {
        entity
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
    for relationship in &mut data.relationships {
        relationship
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
    for finding in &mut data.findings {
        finding
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
}

fn simulate_release_preview(
    visible: &InvestigationData,
    release_ceiling: Marking,
) -> ReleaseRedactionPreview {
    let released = redact_investigation(visible, release_ceiling).0;
    let entities = bucket_counts(visible.entities.len(), released.entities.len());
    let relationships = bucket_counts(visible.relationships.len(), released.relationships.len());
    let evidence = bucket_counts(
        visible.sources.len() + visible.findings.len(),
        released.sources.len() + released.findings.len(),
    );
    let assertions = bucket_counts(
        visible.property_assertions.len(),
        released.property_assertions.len(),
    );
    let included =
        entities.included + relationships.included + evidence.included + assertions.included;
    let redacted =
        entities.redacted + relationships.redacted + evidence.redacted + assertions.redacted;
    let total = included + redacted;
    let redaction_rate_pct = if total == 0 {
        0.0
    } else {
        ((redacted as f64) * 1000.0 / (total as f64)).round() / 10.0
    };
    ReleaseRedactionPreview {
        release_ceiling,
        entities,
        relationships,
        evidence,
        assertions,
        redaction_rate_pct,
    }
}

fn bucket_counts(visible: usize, included: usize) -> ReleaseRedactionBucket {
    let included_u = included as u64;
    let visible_u = visible as u64;
    ReleaseRedactionBucket {
        included: included_u,
        redacted: visible_u.saturating_sub(included_u),
    }
}

fn evaluate_audit_gate(report: &super::audit::AuditVerifyReport) -> ReleaseGateResult {
    let (status, summary, metric_label, affected_count) = if !report.valid {
        (
            ReleaseGateStatus::Block,
            "Visible audit hash chain is broken and cannot support a release.".to_string(),
            "broken chain".to_string(),
            1,
        )
    } else if report.entry_count == 0 {
        (
            ReleaseGateStatus::Warn,
            "Audit chain is empty; custody history is missing for this case.".to_string(),
            "0 entries".to_string(),
            0,
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "SHA-256 audit hash chain verified on the original ledger.".to_string(),
            format!("{} entries", report.entry_count),
            0,
        )
    };
    let mut ids = Vec::new();
    let mut labels = Vec::new();
    if let Some(index) = report.first_broken_index {
        ids.push(index.to_string());
        labels.push(format!("broken index {index}"));
    }
    gate_result(ReleaseGateDraft {
        gate_id: "audit_chain_integrity",
        title: "Audit chain integrity",
        category: "custody",
        status,
        score_weight: WEIGHT_AUDIT,
        summary,
        metric_label,
        affected_count,
        remediation_studio: "auditChain",
        remediation_hint: "Open Audit Chain and repair or investigate the broken SHA-256 link.",
        affected_ids: ids,
        affected_labels: labels,
    })
}

fn evaluate_conflict_gate(
    data: &InvestigationData,
    spec: &ReleaseReadinessSpec,
    reference_time: DateTime<Utc>,
) -> ReleaseGateResult {
    let conflict_spec = AssertionConflictStudioSpec {
        as_of: spec.as_of,
        known_at: spec.known_at,
        marking_ceiling: spec.marking_ceiling,
        limit: super::assertion_conflicts::MAX_ASSERTION_CONFLICT_LIMIT,
        ..AssertionConflictStudioSpec::default()
    };
    let view = build_assertion_conflict_studio(data, &conflict_spec, reference_time);
    let (high, active, samples) = match view {
        Ok(view) => {
            let samples = sample_pairs(
                view.conflicts
                    .iter()
                    .map(|group| (group.entity_id.to_string(), group.key.clone())),
            );
            (
                view.summary.high_severity_conflicts,
                view.summary.active_conflicts,
                samples,
            )
        }
        Err(_) => (0, 0, (Vec::new(), Vec::new())),
    };
    let (status, summary, metric_label) = if high > 0 {
        (
            ReleaseGateStatus::Block,
            format!("{high} high-severity property assertion conflict(s) remain unresolved."),
            format!("{high} high"),
        )
    } else if active > 0 {
        (
            ReleaseGateStatus::Warn,
            format!("{active} medium/low property assertion conflict(s) remain unresolved."),
            format!("{active} conflicts"),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "No active property assertion conflicts on visible records.".to_string(),
            "0 conflicts".to_string(),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "assertion_conflicts",
        title: "Assertion conflicts",
        category: "assertions",
        status,
        score_weight: WEIGHT_CONFLICTS,
        summary,
        metric_label,
        affected_count: active as u64,
        remediation_studio: "assertionConflicts",
        remediation_hint: "Open Assertions and resolve conflicting property values with a rationale.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_ai_leakage_gate(
    visible: &InvestigationData,
    released: &InvestigationData,
) -> ReleaseGateResult {
    let visible_ai = collect_ai_only_items(visible);
    let released_ai = collect_ai_only_items(released);
    let samples = sample_pairs(
        visible_ai
            .iter()
            .map(|item| (item.0.clone(), item.1.clone())),
    );
    let (status, summary, metric_label, affected) = if !released_ai.is_empty() {
        (
            ReleaseGateStatus::Block,
            format!(
                "{} uncorroborated AI-only entity(ies) or claim(s) would survive the target release ceiling.",
                released_ai.len()
            ),
            format!("{} AI-only in release", released_ai.len()),
            released_ai.len() as u64,
        )
    } else if !visible_ai.is_empty() {
        (
            ReleaseGateStatus::Warn,
            format!(
                "{} uncorroborated AI-only item(s) are visible to the caller but stripped at the release ceiling.",
                visible_ai.len()
            ),
            format!("{} AI-only withheld", visible_ai.len()),
            visible_ai.len() as u64,
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "No uncorroborated AI-only entities or claims on the visible snapshot.".to_string(),
            "0 AI-only".to_string(),
            0,
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "ai_uncorroborated_leakage",
        title: "AI uncorroborated leakage",
        category: "provenance",
        status,
        score_weight: WEIGHT_AI_LEAKAGE,
        summary,
        metric_label,
        affected_count: affected,
        remediation_studio: "lineage",
        remediation_hint: "Open Lineage and corroborate AI-only claims with COL, EXT, or ANL evidence.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_pending_review_gate(visible: &InvestigationData) -> ReleaseGateResult {
    let pending_proposals: Vec<_> = visible
        .proposals
        .iter()
        .filter(|proposal| proposal.status == ProposalStatus::Pending)
        .collect();
    let candidates = suggest_resolutions(visible);
    let affected = (pending_proposals.len() + candidates.len()) as u64;
    let mut pairs = pending_proposals.iter().map(|proposal| {
        (
            proposal.id.to_string(),
            format!("proposal P-{}", proposal.seq),
        )
    });
    let candidate_pairs = candidates.iter().enumerate().map(|(index, suggestion)| {
        (
            suggestion
                .entity_ids
                .first()
                .map(Uuid::to_string)
                .unwrap_or_else(|| format!("candidate-{index}")),
            format!("merge candidate {}", index + 1),
        )
    });
    let samples = sample_pairs(pairs.by_ref().chain(candidate_pairs));
    let (status, summary, metric_label) = if affected > 0 {
        (
            ReleaseGateStatus::Warn,
            format!(
                "{} pending AI proposal(s) and {} unreviewed merge candidate(s) still need a human decision.",
                pending_proposals.len(),
                candidates.len()
            ),
            format!("{affected} pending"),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "No pending AI proposals or unreviewed merge candidates.".to_string(),
            "0 pending".to_string(),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "pending_human_review",
        title: "Pending human review",
        category: "review",
        status,
        score_weight: WEIGHT_PENDING_REVIEW,
        summary,
        metric_label,
        affected_count: affected,
        remediation_studio: "proposals",
        remediation_hint: "Open AI Review and decide pending proposals; review merge candidates in Resolution.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_source_reliability_gate(
    data: &InvestigationData,
    spec: &ReleaseReadinessSpec,
    reference_time: DateTime<Utc>,
) -> ReleaseGateResult {
    let vault_spec = EvidenceVaultSpec {
        as_of: spec.as_of,
        known_at: spec.known_at,
        marking_ceiling: spec.marking_ceiling,
        limit: super::evidence_vault::MAX_EVIDENCE_VAULT_LIMIT,
        ..EvidenceVaultSpec::default()
    };
    let view = build_evidence_vault(data, &vault_spec, reference_time);
    let (total, graded, weak, samples) = match view {
        Ok(view) => {
            let samples = sample_pairs(view.items.iter().filter_map(|item| {
                let ungraded = item.nato_code.is_none();
                let weak = item.flags.iter().any(|flag| flag == "weak_nato");
                if ungraded || weak {
                    Some((item.id.to_string(), item.title.clone()))
                } else {
                    None
                }
            }));
            (
                view.summary.total_evidence,
                view.summary.nato_graded_count,
                view.summary.weak_nato_count,
                samples,
            )
        }
        Err(_) => (0, 0, 0, (Vec::new(), Vec::new())),
    };
    let coverage = if total == 0 {
        0.0
    } else {
        graded as f64 / total as f64
    };
    let weak_share = if total == 0 {
        0.0
    } else {
        weak as f64 / total as f64
    };
    let (status, summary, metric_label) = if total == 0 {
        (
            ReleaseGateStatus::Warn,
            "No visible evidence items are available to grade for source reliability.".to_string(),
            "0 evidence".to_string(),
        )
    } else if coverage < NATO_COVERAGE_BLOCK || weak_share >= WEAK_NATO_BLOCK_SHARE {
        (
            ReleaseGateStatus::Block,
            format!(
                "NATO Admiralty coverage is {:.0}% with {:.0}% low-reliability (E/F/5/6) evidence.",
                coverage * 100.0,
                weak_share * 100.0
            ),
            format!("{:.0}% graded", coverage * 100.0),
        )
    } else if coverage < NATO_COVERAGE_WARN || weak > 0 {
        (
            ReleaseGateStatus::Warn,
            format!(
                "NATO Admiralty coverage is {:.0}%; {weak} item(s) carry E/F/5/6 grades.",
                coverage * 100.0
            ),
            format!("{:.0}% graded", coverage * 100.0),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "Visible evidence meets NATO Admiralty A1–F6 coverage and reliability floors."
                .to_string(),
            format!("{:.0}% graded", coverage * 100.0),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "source_reliability_coverage",
        title: "Source reliability coverage",
        category: "evidence",
        status,
        score_weight: WEIGHT_SOURCE_RELIABILITY,
        summary,
        metric_label,
        affected_count: (total.saturating_sub(graded) + weak) as u64,
        remediation_studio: "evidenceVault",
        remediation_hint: "Open Evidence Vault and grade unrated or low-reliability artifacts.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_ontology_health_gate(
    data: &InvestigationData,
    spec: &ReleaseReadinessSpec,
    reference_time: DateTime<Utc>,
) -> ReleaseGateResult {
    let health_spec = HealthStudioSpec {
        as_of: spec.as_of,
        known_at: spec.known_at,
        marking_ceiling: spec.marking_ceiling,
        ..HealthStudioSpec::default()
    };
    let view = build_health_studio(data, &health_spec, reference_time);
    let (score, orphaned, samples) = match view {
        Ok(view) => {
            let orphaned = view
                .scorecard
                .findings
                .iter()
                .filter(|finding| {
                    finding.category == super::health_diagnostics::HealthCategory::Topology
                })
                .count();
            let samples = sample_pairs(view.scorecard.findings.iter().filter_map(|finding| {
                if finding.category == super::health_diagnostics::HealthCategory::Topology {
                    Some((finding.subject_id.clone(), finding.subject_label.clone()))
                } else {
                    None
                }
            }));
            (view.scorecard.overall_score, orphaned, samples)
        }
        Err(_) => (0, 0, (Vec::new(), Vec::new())),
    };
    let (status, summary, metric_label) = if score < HEALTH_BLOCK_SCORE {
        (
            ReleaseGateStatus::Block,
            format!(
                "Ontology health score {score} is below the release floor of {HEALTH_BLOCK_SCORE}."
            ),
            format!("score {score}"),
        )
    } else if score < HEALTH_WARN_SCORE || orphaned > 0 {
        (
            ReleaseGateStatus::Warn,
            format!(
                "Ontology health score {score}; {orphaned} orphaned or incomplete topology finding(s)."
            ),
            format!("score {score}"),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            format!("Ontology health score {score} meets the release floor."),
            format!("score {score}"),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "ontology_health_score",
        title: "Ontology health score",
        category: "ontology",
        status,
        score_weight: WEIGHT_ONTOLOGY_HEALTH,
        summary,
        metric_label,
        affected_count: orphaned as u64,
        remediation_studio: "health",
        remediation_hint: "Open Ontology Health and remediate orphaned or incomplete entities.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_ach_gate(visible: &InvestigationData) -> ReleaseGateResult {
    let open: Vec<_> = visible
        .hypotheses
        .iter()
        .filter(|hypothesis| hypothesis.status != HypothesisStatus::Archived)
        .cloned()
        .collect();
    let unlinked: Vec<_> = open
        .iter()
        .filter(|hypothesis| {
            !visible
                .hypothesis_evidence
                .iter()
                .any(|row| row.hypothesis_id == hypothesis.id)
        })
        .collect();
    let matrix = ach_matrix(&open, &visible.hypothesis_evidence);
    let leading_tie = matrix.hypotheses.len() >= 2
        && matrix.hypotheses[0].inconsistency_score == matrix.hypotheses[1].inconsistency_score
        && matrix.hypotheses[0].support_score == matrix.hypotheses[1].support_score;
    let mut pairs: Vec<(String, String)> = unlinked
        .iter()
        .map(|hypothesis| (hypothesis.id.to_string(), hypothesis.title.clone()))
        .collect();
    if leading_tie {
        pairs.push((
            matrix.hypotheses[0].hypothesis_id.to_string(),
            format!("leading tie: {}", matrix.hypotheses[0].title),
        ));
        pairs.push((
            matrix.hypotheses[1].hypothesis_id.to_string(),
            format!("leading tie: {}", matrix.hypotheses[1].title),
        ));
    }
    let samples = sample_pairs(pairs);
    let affected = unlinked.len() as u64 + u64::from(leading_tie);
    let (status, summary, metric_label) = if open.is_empty() {
        (
            ReleaseGateStatus::Warn,
            "No competing ACH hypotheses are recorded for this case.".to_string(),
            "0 hypotheses".to_string(),
        )
    } else if !unlinked.is_empty() && unlinked.len() == open.len() {
        (
            ReleaseGateStatus::Block,
            format!(
                "All {} open ACH hypothesis(es) have zero linked evidence.",
                open.len()
            ),
            format!("{} unlinked", unlinked.len()),
        )
    } else if !unlinked.is_empty() || leading_tie {
        (
            ReleaseGateStatus::Warn,
            format!(
                "{} hypothesis(es) have zero linked evidence; leading ACH tie is {}.",
                unlinked.len(),
                if leading_tie { "unresolved" } else { "clear" }
            ),
            format!("{} ACH issues", affected),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            "ACH hypotheses have linked evidence and a unique leading rank.".to_string(),
            "ACH clear".to_string(),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "ach_hypothesis_rigor",
        title: "ACH hypothesis rigor",
        category: "hypotheses",
        status,
        score_weight: WEIGHT_ACH,
        summary,
        metric_label,
        affected_count: affected,
        remediation_studio: "ach",
        remediation_hint: "Open ACH Studio and link diagnostic evidence or break the leading tie.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn evaluate_marking_hygiene_gate(
    visible: &InvestigationData,
    release_ceiling: Marking,
) -> ReleaseGateResult {
    let case = visible.investigation.marking;
    let mut exceeding = Vec::new();
    let mut unmarked = Vec::new();
    for entity in &visible.entities {
        classify_marking_item(
            entity.id,
            entity.display_name(),
            entity.marking(),
            case,
            release_ceiling,
            &mut exceeding,
            &mut unmarked,
        );
    }
    for source in &visible.sources {
        classify_marking_item(
            source.id,
            &source.title,
            marking_from_fields(&source.fields),
            case,
            release_ceiling,
            &mut exceeding,
            &mut unmarked,
        );
    }
    for finding in &visible.findings {
        classify_marking_item(
            finding.id,
            &finding.title,
            finding.marking,
            case,
            release_ceiling,
            &mut exceeding,
            &mut unmarked,
        );
    }
    let public_release = matches!(
        release_ceiling,
        Marking::TlpClear | Marking::TlpGreen | Marking::Unmarked
    );
    let affected = (exceeding.len() + unmarked.len()) as u64;
    let samples = sample_pairs(exceeding.iter().chain(unmarked.iter()).cloned());
    let (status, summary, metric_label) = if public_release && !unmarked.is_empty() {
        (
            ReleaseGateStatus::Block,
            format!(
                "{} visible item(s) lack an explicit TLP marking for a {} release.",
                unmarked.len(),
                release_ceiling.label()
            ),
            format!("{} unmarked", unmarked.len()),
        )
    } else if !exceeding.is_empty() || !unmarked.is_empty() || case.exceeds(release_ceiling) {
        (
            ReleaseGateStatus::Warn,
            format!(
                "{} item(s) exceed {} and {} item(s) lack an explicit TLP marking.",
                exceeding.len(),
                release_ceiling.label(),
                unmarked.len()
            ),
            format!("{affected} hygiene"),
        )
    } else {
        (
            ReleaseGateStatus::Pass,
            format!(
                "Visible markings are explicit and within the {} release profile.",
                release_ceiling.label()
            ),
            "markings clean".to_string(),
        )
    };
    gate_result(ReleaseGateDraft {
        gate_id: "marking_ceiling_hygiene",
        title: "Marking ceiling hygiene",
        category: "release",
        status,
        score_weight: WEIGHT_MARKING_HYGIENE,
        summary,
        metric_label,
        affected_count: affected,
        remediation_studio: "custody",
        remediation_hint: "Open Custody & Release and apply explicit TLP markings before export.",
        affected_ids: samples.0,
        affected_labels: samples.1,
    })
}

fn classify_marking_item(
    id: Uuid,
    label: &str,
    object: Marking,
    case: Marking,
    release_ceiling: Marking,
    exceeding: &mut Vec<(String, String)>,
    unmarked: &mut Vec<(String, String)>,
) {
    if object == Marking::Unmarked {
        unmarked.push((id.to_string(), label.to_string()));
    }
    if effective_marking(case, object).exceeds(release_ceiling) {
        exceeding.push((id.to_string(), label.to_string()));
    }
}

fn collect_ai_only_items(data: &InvestigationData) -> Vec<(String, String)> {
    let mut items = Vec::new();
    for entity in &data.entities {
        if is_ai_only_entity(data, entity) {
            items.push((entity.id.to_string(), entity.display_name().to_string()));
        }
    }
    for finding in &data.findings {
        if is_ai_only_finding(data, finding) {
            items.push((finding.id.to_string(), finding.title.clone()));
        }
    }
    items.sort_by_key(|item| item.0.clone());
    items
}

fn is_ai_only_entity(data: &InvestigationData, entity: &Entity) -> bool {
    if entity.provenance != Provenance::Agent {
        return false;
    }
    !has_human_corroboration(data, entity)
}

fn is_ai_only_finding(data: &InvestigationData, finding: &Finding) -> bool {
    if finding.provenance != Provenance::Agent {
        return false;
    }
    !finding.source_ids.iter().any(|source_id| {
        data.sources
            .iter()
            .any(|source| source.id == *source_id && is_corroborating_provenance(source.provenance))
    })
}

fn has_human_corroboration(data: &InvestigationData, entity: &Entity) -> bool {
    if entity.source_ids.iter().any(|source_id| {
        data.sources
            .iter()
            .any(|source| source.id == *source_id && is_corroborating_provenance(source.provenance))
    }) {
        return true;
    }
    if data.property_assertions.iter().any(|assertion| {
        assertion.entity_id == entity.id
            && assertion.is_active()
            && is_corroborating_provenance(assertion.provenance)
    }) {
        return true;
    }
    data.relationships.iter().any(|relationship| {
        relationship_touches(relationship, entity.id)
            && is_corroborating_provenance(relationship.provenance)
    })
}

fn relationship_touches(relationship: &Relationship, entity_id: Uuid) -> bool {
    relationship.from_id == entity_id || relationship.to_id == entity_id
}

fn is_corroborating_provenance(provenance: Provenance) -> bool {
    matches!(
        provenance,
        Provenance::Collected | Provenance::External | Provenance::Analyst | Provenance::Analytical
    )
}

fn escalate_warnings(gates: &mut [ReleaseGateResult]) {
    for gate in gates {
        if gate.status == ReleaseGateStatus::Warn {
            gate.status = ReleaseGateStatus::Block;
            gate.summary = format!("Strict mode escalated warning: {}", gate.summary);
        }
    }
}

fn score_gates(gates: &mut [ReleaseGateResult]) {
    for gate in gates {
        gate.earned_points = match gate.status {
            ReleaseGateStatus::Pass => gate.score_weight,
            ReleaseGateStatus::Warn => gate.score_weight / 2,
            ReleaseGateStatus::Block => 0,
        };
    }
}

fn count_gate_statuses(gates: &[ReleaseGateResult]) -> ReleaseGateCounts {
    let mut counts = ReleaseGateCounts::default();
    for gate in gates {
        match gate.status {
            ReleaseGateStatus::Pass => counts.passed += 1,
            ReleaseGateStatus::Warn => counts.warned += 1,
            ReleaseGateStatus::Block => counts.blocked += 1,
        }
    }
    counts
}

fn verdict_from_counts(counts: &ReleaseGateCounts) -> ReleaseVerdict {
    if counts.blocked > 0 {
        ReleaseVerdict::Blocked
    } else if counts.warned > 0 {
        ReleaseVerdict::ReadyWithWarnings
    } else {
        ReleaseVerdict::Ready
    }
}

fn build_remediation_queue(gates: &[ReleaseGateResult]) -> Vec<ReleaseRemediationItem> {
    let mut queue: Vec<ReleaseRemediationItem> = gates
        .iter()
        .filter(|gate| gate.status != ReleaseGateStatus::Pass)
        .map(|gate| ReleaseRemediationItem {
            gate_id: gate.gate_id.clone(),
            status: gate.status,
            title: gate.title.clone(),
            remediation_studio: gate.remediation_studio.clone(),
            remediation_hint: gate.remediation_hint.clone(),
            affected_count: gate.affected_count,
        })
        .collect();
    queue.sort_by(|left, right| {
        left.status
            .rank()
            .cmp(&right.status.rank())
            .then_with(|| left.gate_id.cmp(&right.gate_id))
    });
    queue
}

fn sample_pairs<I>(items: I) -> (Vec<String>, Vec<String>)
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut ids = Vec::new();
    let mut labels = Vec::new();
    let mut seen = BTreeSet::new();
    for (id, label) in items {
        if ids.len() >= MAX_RELEASE_GATE_SAMPLES {
            break;
        }
        if !seen.insert(id.clone()) {
            continue;
        }
        ids.push(id);
        labels.push(label);
    }
    (ids, labels)
}

struct ReleaseGateDraft {
    gate_id: &'static str,
    title: &'static str,
    category: &'static str,
    status: ReleaseGateStatus,
    score_weight: u32,
    summary: String,
    metric_label: String,
    affected_count: u64,
    remediation_studio: &'static str,
    remediation_hint: &'static str,
    affected_ids: Vec<String>,
    affected_labels: Vec<String>,
}

fn gate_result(draft: ReleaseGateDraft) -> ReleaseGateResult {
    ReleaseGateResult {
        gate_id: draft.gate_id.to_string(),
        title: draft.title.to_string(),
        category: draft.category.to_string(),
        status: draft.status,
        score_weight: draft.score_weight,
        earned_points: 0,
        summary: draft.summary,
        metric_label: draft.metric_label,
        affected_count: draft.affected_count,
        remediation_studio: draft.remediation_studio.to_string(),
        remediation_hint: draft.remediation_hint.to_string(),
        affected_ids: draft.affected_ids,
        affected_labels: draft.affected_labels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::admiralty::AdmiraltyRating;
    use crate::model::agent::{AgentAction, Proposal};
    use crate::model::assertion::PropertyAssertion;
    use crate::model::audit::{AuditEntry, AuditKind};
    use crate::model::common::{Confidence, Fields};
    use crate::model::entity::EntityKind;
    use crate::model::hypothesis::{EvidenceKind, EvidenceStance, EvidenceWeight, Hypothesis};
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::{Source, SourceKind};
    use chrono::TimeZone;

    fn stamp(day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(2024, 4, day, 0, 0, 0)
            .single()
            .unwrap_or(DateTime::<Utc>::MIN_UTC)
    }

    fn reference() -> Timestamp {
        stamp(20)
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(1),
            updated_at: stamp(1),
        })
    }

    fn source(
        data: &InvestigationData,
        seq: u128,
        provenance: Provenance,
        admiralty: Option<&str>,
        marking: Option<&str>,
    ) -> Source {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Source {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            seq: seq as i64,
            kind: SourceKind::Dns,
            title: format!("source-{seq}"),
            url: None,
            retrieved_at: stamp(1),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: "observed".into(),
            fields,
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: admiralty.and_then(|value| AdmiraltyRating::parse(value).ok()),
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        provenance: Provenance,
        marking: Option<&str>,
        source_ids: Vec<Uuid>,
    ) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::from_u128(100 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance,
            fields,
            source_ids,
            created_at: stamp(1),
            updated_at: stamp(1),
        }
    }

    fn relate(
        data: &InvestigationData,
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        provenance: Provenance,
        source_ids: Vec<Uuid>,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id,
            to_id,
            kind: "resolves_to".into(),
            provenance,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids,
            created_at: stamp(2),
            valid_from: Some(stamp(2)),
            valid_to: None,
        }
    }

    fn assertion(
        data: &InvestigationData,
        seq: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        provenance: Provenance,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(400 + seq),
            investigation_id: data.investigation.id,
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: "analyst".into(),
            asserted_at: stamp(3),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    fn sealed_audit(data: &InvestigationData) -> AuditEntry {
        let mut entry = AuditEntry {
            id: Uuid::from_u128(900),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: AuditKind::InvestigationCreated,
            actor: "analyst".into(),
            machine: "lab".into(),
            occurred_at: stamp(1),
            summary: "created".into(),
            details: Fields::new(),
            target_ids: Vec::new(),
            prev_hash: String::new(),
            hash: String::new(),
        };
        entry.seal_with_prev("");
        entry
    }

    fn ready_case() -> InvestigationData {
        let mut data = empty_case(1, "ready-case", Marking::TlpAmber);
        data.sources.push(source(
            &data,
            10,
            Provenance::Collected,
            Some("B2"),
            Some("tlp:amber"),
        ));
        data.sources.push(source(
            &data,
            11,
            Provenance::Collected,
            Some("A1"),
            Some("tlp:amber"),
        ));
        let hub = entity(
            &data,
            1,
            "hub.example",
            Provenance::Collected,
            Some("tlp:amber"),
            vec![Uuid::from_u128(10)],
        );
        let leaf = entity(
            &data,
            2,
            "leaf.example",
            Provenance::Collected,
            Some("tlp:amber"),
            vec![Uuid::from_u128(11)],
        );
        data.relationships.push(relate(
            &data,
            1,
            hub.id,
            leaf.id,
            Provenance::Collected,
            vec![Uuid::from_u128(10)],
        ));
        data.entities.extend([hub, leaf]);
        data.findings.push(Finding {
            id: Uuid::from_u128(500),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "hub resolves".into(),
            details: "hub.example".into(),
            confidence: Confidence::High,
            provenance: Provenance::Collected,
            source_ids: vec![Uuid::from_u128(10)],
            marking: Marking::TlpAmber,
            admiralty: AdmiraltyRating::parse("B2").ok(),
            created_at: stamp(2),
            updated_at: stamp(2),
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(600),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "shared operator".into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpAmber,
            provenance: Provenance::Analyst,
            created_at: stamp(3),
            updated_at: stamp(3),
        });
        data.hypothesis_evidence
            .push(super::super::hypothesis::HypothesisEvidence {
                id: Uuid::from_u128(700),
                investigation_id: data.investigation.id,
                hypothesis_id: Uuid::from_u128(600),
                evidence_kind: EvidenceKind::Finding,
                evidence_id: Uuid::from_u128(500),
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::High,
                rationale: String::new(),
                provenance: Provenance::Analyst,
                created_at: stamp(3),
            });
        data.audit.push(sealed_audit(&data));
        data
    }

    fn default_spec() -> ReleaseReadinessSpec {
        ReleaseReadinessSpec {
            marking_ceiling: Some(Marking::TlpAmber),
            release_ceiling: Marking::TlpAmber,
            ..ReleaseReadinessSpec::default()
        }
    }

    #[test]
    fn release_readiness_is_deterministic_and_redacts_before_scoring() {
        let mut data = ready_case();
        data.investigation.marking = Marking::TlpGreen;
        data.entities.push(entity(
            &data,
            9,
            "secret-red.example",
            Provenance::Collected,
            Some("tlp:red"),
            vec![Uuid::from_u128(10)],
        ));
        let spec = ReleaseReadinessSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            release_ceiling: Marking::TlpGreen,
            ..ReleaseReadinessSpec::default()
        };
        let first = build_release_readiness(&data, &spec, reference()).expect("ready");
        let second = build_release_readiness(&data, &spec, reference()).expect("ready");
        assert_eq!(first, second);
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
        assert_eq!(first.gates.len(), 8);
        let json = release_readiness_json_for_leak_check(&first);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(109).to_string()));
    }

    #[test]
    fn hidden_investigation_returns_generic_not_found() {
        let data = empty_case(2, "red-case", Marking::TlpRed);
        let spec = ReleaseReadinessSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            release_ceiling: Marking::TlpGreen,
            ..ReleaseReadinessSpec::default()
        };
        let error = build_release_readiness(&data, &spec, reference()).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn invalid_release_ceiling_and_strict_are_rejected() {
        let request = ReleaseReadinessRequest {
            release_ceiling: Some("tlp:purple".into()),
            ..ReleaseReadinessRequest::default()
        };
        let error = validate_release_readiness_spec(&request, None, None).expect_err("tlp");
        assert!(!error.is_not_found());
        let request = ReleaseReadinessRequest {
            strict: Some("maybe".into()),
            ..ReleaseReadinessRequest::default()
        };
        let error = validate_release_readiness_spec(&request, None, None).expect_err("strict");
        assert!(error.to_string().contains("invalid strict"));
    }

    #[test]
    fn release_ceiling_cannot_exceed_caller_clearance() {
        let request = ReleaseReadinessRequest {
            marking_ceiling: Some("tlp:green".into()),
            release_ceiling: Some("tlp:red".into()),
            ..ReleaseReadinessRequest::default()
        };
        let error = validate_release_readiness_spec(&request, None, None).expect_err("ceiling");
        assert!(error.to_string().contains("exceeds caller"));
    }

    #[test]
    fn unspecified_release_ceiling_defaults_to_caller_or_amber() {
        let request = ReleaseReadinessRequest {
            marking_ceiling: Some("tlp:green".into()),
            ..ReleaseReadinessRequest::default()
        };
        let spec = validate_release_readiness_spec(&request, None, None).expect("spec");
        assert_eq!(spec.release_ceiling, Marking::TlpGreen);
        let spec = validate_release_readiness_spec(&ReleaseReadinessRequest::default(), None, None)
            .expect("default");
        assert_eq!(spec.release_ceiling, Marking::TlpAmber);
    }

    #[test]
    fn high_conflicts_and_ai_only_block_release() {
        let mut data = ready_case();
        let ai = entity(
            &data,
            4,
            "ai-only.example",
            Provenance::Agent,
            Some("tlp:amber"),
            Vec::new(),
        );
        data.property_assertions.push(assertion(
            &data,
            1,
            data.entities[0].id,
            "owner",
            "alice",
            Provenance::Collected,
        ));
        data.property_assertions.push(assertion(
            &data,
            2,
            data.entities[0].id,
            "owner",
            "bot",
            Provenance::Agent,
        ));
        data.entities.push(ai);
        let view = build_release_readiness(&data, &default_spec(), reference()).expect("view");
        let conflicts = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "assertion_conflicts")
            .expect("conflicts");
        let leakage = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "ai_uncorroborated_leakage")
            .expect("ai");
        assert_eq!(conflicts.status, ReleaseGateStatus::Block);
        assert_eq!(leakage.status, ReleaseGateStatus::Block);
        assert_eq!(view.verdict, ReleaseVerdict::Blocked);
    }

    #[test]
    fn empty_audit_warns_and_strict_escalates() {
        let mut data = ready_case();
        data.audit.clear();
        let view = build_release_readiness(&data, &default_spec(), reference()).expect("view");
        let audit = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "audit_chain_integrity")
            .expect("audit");
        assert_eq!(audit.status, ReleaseGateStatus::Warn);
        let strict = ReleaseReadinessSpec {
            strict: true,
            ..default_spec()
        };
        let strict_view = build_release_readiness(&data, &strict, reference()).expect("strict");
        let audit = strict_view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "audit_chain_integrity")
            .expect("audit");
        assert_eq!(audit.status, ReleaseGateStatus::Block);
        assert_eq!(strict_view.verdict, ReleaseVerdict::Blocked);
    }

    #[test]
    fn broken_audit_chain_blocks() {
        let mut data = ready_case();
        data.audit[0].hash = "deadbeef".into();
        let view = build_release_readiness(&data, &default_spec(), reference()).expect("view");
        let audit = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "audit_chain_integrity")
            .expect("audit");
        assert_eq!(audit.status, ReleaseGateStatus::Block);
    }

    #[test]
    fn pending_review_and_unlinked_hypotheses_warn() {
        let mut data = ready_case();
        data.hypothesis_evidence.clear();
        data.proposals.push(Proposal {
            id: Uuid::from_u128(800),
            investigation_id: data.investigation.id,
            agent_run_id: Uuid::from_u128(801),
            seq: 1,
            action: AgentAction::AddNote {
                body: "review me".into(),
            },
            status: ProposalStatus::Pending,
            error: None,
            created_at: stamp(4),
            decided_at: None,
            decided_by: None,
        });
        let view = build_release_readiness(&data, &default_spec(), reference()).expect("view");
        let pending = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "pending_human_review")
            .expect("pending");
        let ach = view
            .gates
            .iter()
            .find(|gate| gate.gate_id == "ach_hypothesis_rigor")
            .expect("ach");
        assert_eq!(pending.status, ReleaseGateStatus::Warn);
        assert_eq!(ach.status, ReleaseGateStatus::Block);
    }

    #[test]
    fn redaction_preview_counts_release_ceiling_impact() {
        let mut data = ready_case();
        data.entities.push(entity(
            &data,
            8,
            "amber-strict.example",
            Provenance::Collected,
            Some("tlp:amber+strict"),
            vec![Uuid::from_u128(10)],
        ));
        let spec = ReleaseReadinessSpec {
            marking_ceiling: Some(Marking::TlpRed),
            release_ceiling: Marking::TlpAmber,
            ..ReleaseReadinessSpec::default()
        };
        let view = build_release_readiness(&data, &spec, reference()).expect("view");
        assert_eq!(view.redaction_preview.entities.redacted, 1);
        assert!(view.redaction_preview.entities.included >= 2);
        assert!(view.redaction_preview.redaction_rate_pct > 0.0);
    }

    #[test]
    fn remediation_queue_sorts_block_before_warn_then_gate_id() {
        let mut data = ready_case();
        data.audit.clear();
        data.hypothesis_evidence.clear();
        let view = build_release_readiness(&data, &default_spec(), reference()).expect("view");
        assert!(!view.remediation_queue.is_empty());
        let statuses: Vec<_> = view
            .remediation_queue
            .iter()
            .map(|item| item.status)
            .collect();
        let mut sorted = statuses.clone();
        sorted.sort_by_key(|status| status.rank());
        assert_eq!(statuses, sorted);
        if view.remediation_queue.len() >= 2 {
            let first = &view.remediation_queue[0];
            let second = &view.remediation_queue[1];
            if first.status == second.status {
                assert!(first.gate_id <= second.gate_id);
            }
        }
    }

    #[test]
    fn target_marking_alias_is_accepted() {
        let request = ReleaseReadinessRequest {
            target_marking: Some("TLP:GREEN".into()),
            max_marking: Some("tlp:amber".into()),
            ..ReleaseReadinessRequest::default()
        };
        let spec = validate_release_readiness_spec(&request, None, None).expect("alias");
        assert_eq!(spec.release_ceiling, Marking::TlpGreen);
        assert_eq!(spec.marking_ceiling, Some(Marking::TlpAmber));
    }
}
