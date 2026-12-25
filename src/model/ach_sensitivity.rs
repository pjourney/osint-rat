//! ACH Hypothesis Sensitivity & What-If Scenario Simulator.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies [`redact_investigation`] with the caller's marking ceiling
//! **before** ACH scoring, leave-one-out analysis, stress-test evaluation, `q`
//! search, or scenario simulation so hidden identifiers never leak.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{AdmiraltyRating, InfoCredibility, SourceReliability};
use super::common::Provenance;
use super::hypothesis::{EvidenceKind, EvidenceStance, Hypothesis, HypothesisEvidence};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by the ACH simulator (32 KiB).
pub const MAX_ACH_SIMULATE_PAYLOAD_BYTES: usize = 32 * 1024;

/// Maximum length of the post-redaction `q` search string.
pub const MAX_ACH_SENSITIVITY_QUERY_LEN: usize = 200;

/// Maximum rating overrides accepted by one simulation.
pub const MAX_ACH_RATING_OVERRIDES: usize = 200;

/// Maximum excluded evidence ids accepted by one simulation.
pub const MAX_ACH_EXCLUDED_EVIDENCE: usize = 500;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const NATO_UNGRADED_POINTS: u32 = 9;
const DIAGNOSTICITY_HIGH: u8 = 50;
const DIAGNOSTICITY_MODERATE: u8 = 20;
const HIGH_LEVERAGE_MARGIN: i32 = 2;
const ROBUST_SCORE: u8 = 80;
const SENSITIVE_SCORE: u8 = 45;

/// Unvalidated query parameters for `GET …/ach/sensitivity`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AchSensitivityRequest {
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub nato_weighted: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
}

/// Validated ACH sensitivity specification.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AchSensitivitySpec {
    pub marking_ceiling: Option<Marking>,
    pub nato_weighted: bool,
    pub q: Option<String>,
}

/// Unvalidated JSON body for `POST …/ach/simulate`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AchSimulateRequest {
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub excluded_evidence_ids: Vec<Uuid>,
    #[serde(default)]
    pub exclude_provenances: Vec<String>,
    #[serde(default)]
    pub min_nato_reliability: Option<String>,
    #[serde(default)]
    pub nato_weighted: bool,
    #[serde(default)]
    pub rating_overrides: Vec<AchRatingOverrideRequest>,
}

/// One temporary matrix-cell override. Never written to SQLite.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AchRatingOverrideRequest {
    pub evidence_id: Uuid,
    pub hypothesis_id: Uuid,
    pub rating: String,
}

/// Validated ACH simulation specification.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AchSimulateSpec {
    pub marking_ceiling: Option<Marking>,
    pub excluded_evidence_ids: Vec<Uuid>,
    pub exclude_provenances: Vec<Provenance>,
    pub min_nato_reliability: Option<SourceReliability>,
    pub nato_weighted: bool,
    pub rating_overrides: Vec<AchRatingOverride>,
}

/// Validated rating override using ACH stances.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AchRatingOverride {
    pub evidence_id: Uuid,
    pub hypothesis_id: Uuid,
    pub stance: EvidenceStance,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AchSensitivityError {
    BadRequest(String),
    NotFound(String),
}

impl AchSensitivityError {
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

impl std::fmt::Display for AchSensitivityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AchSensitivityError {}

/// Leave-one-out impact classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchImpactTier {
    CriticalFlip,
    HighLeverage,
    Moderate,
    NonDiagnostic,
}

impl AchImpactTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CriticalFlip => "critical_flip",
            Self::HighLeverage => "high_leverage",
            Self::Moderate => "moderate",
            Self::NonDiagnostic => "non_diagnostic",
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            Self::CriticalFlip => 0,
            Self::HighLeverage => 1,
            Self::Moderate => 2,
            Self::NonDiagnostic => 3,
        }
    }
}

/// Fragility verdict for the current ACH conclusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchFragilityVerdict {
    Robust,
    Sensitive,
    Fragile,
    InsufficientData,
}

impl AchFragilityVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Robust => "robust",
            Self::Sensitive => "sensitive",
            Self::Fragile => "fragile",
            Self::InsufficientData => "insufficient_data",
        }
    }
}

/// Automated stress-test identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchStressScenarioId {
    Baseline,
    NoAiEvidence,
    HighReliabilityOnly,
    NatoWeighted,
    DeceptionStress,
}

impl AchStressScenarioId {
    pub const ALL: [AchStressScenarioId; 5] = [
        AchStressScenarioId::Baseline,
        AchStressScenarioId::NoAiEvidence,
        AchStressScenarioId::HighReliabilityOnly,
        AchStressScenarioId::NatoWeighted,
        AchStressScenarioId::DeceptionStress,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::NoAiEvidence => "no_ai_evidence",
            Self::HighReliabilityOnly => "high_reliability_only",
            Self::NatoWeighted => "nato_weighted",
            Self::DeceptionStress => "deception_stress",
        }
    }
}

/// One ranked hypothesis after ACH scoring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchSensitivityHypothesisScore {
    pub hypothesis_id: Uuid,
    pub title: String,
    pub inconsistency_score: u32,
    pub consistency_count: u32,
    pub support_score: u32,
    pub rank: u32,
}

/// Leave-one-out row for one visible ACH evidence item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchLeaveOneOutRow {
    pub evidence_id: Uuid,
    pub evidence_kind: EvidenceKind,
    pub label: String,
    pub provenance: Provenance,
    pub nato_grade: Option<String>,
    pub diagnosticity_score: u8,
    pub flips_leader: bool,
    pub new_leader_id: Option<Uuid>,
    pub new_leader_title: Option<String>,
    pub lead_margin_delta: i32,
    pub impact_tier: AchImpactTier,
}

/// One automated stress-test result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchStressTestResult {
    pub scenario_id: AchStressScenarioId,
    pub leader_id: Option<Uuid>,
    pub leader_title: Option<String>,
    pub leader_changed: bool,
    pub lead_margin: i32,
    pub included_evidence_count: u32,
    pub ranking: Vec<AchSensitivityHypothesisScore>,
}

/// Full read-only ACH sensitivity payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchSensitivityView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub nato_weighted: bool,
    pub q: Option<String>,
    pub baseline_ranking: Vec<AchSensitivityHypothesisScore>,
    pub baseline_leader_id: Option<Uuid>,
    pub baseline_leader_title: Option<String>,
    pub lead_margin: i32,
    pub leave_one_out: Vec<AchLeaveOneOutRow>,
    pub stress_tests: Vec<AchStressTestResult>,
    pub robustness_score: u8,
    pub fragility_verdict: AchFragilityVerdict,
    pub visible_hypothesis_count: u32,
    pub visible_evidence_count: u32,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Side-by-side what-if simulation payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchSimulateView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub nato_weighted: bool,
    pub baseline_ranking: Vec<AchSensitivityHypothesisScore>,
    pub simulated_ranking: Vec<AchSensitivityHypothesisScore>,
    pub leader_changed: bool,
    pub baseline_leader: Option<AchSensitivityHypothesisScore>,
    pub simulated_leader: Option<AchSensitivityHypothesisScore>,
    pub lead_margin_before: i32,
    pub lead_margin_after: i32,
    pub applied_override_count: u32,
    pub excluded_evidence_count: u32,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

#[derive(Clone, Debug)]
struct EvidenceMeta {
    evidence_kind: EvidenceKind,
    label: String,
    provenance: Provenance,
    admiralty: Option<AdmiraltyRating>,
}

#[derive(Clone, Debug, Default)]
struct ScenarioOptions {
    excluded_evidence_ids: HashSet<Uuid>,
    exclude_provenances: HashSet<Provenance>,
    min_nato_reliability: Option<SourceReliability>,
    high_reliability_only: bool,
    nato_weighted: bool,
    invert_evidence_id: Option<Uuid>,
    rating_overrides: Vec<AchRatingOverride>,
}

/// Rejects a request whose serialized size exceeds [`MAX_ACH_SIMULATE_PAYLOAD_BYTES`].
pub fn enforce_ach_simulate_payload_cap(byte_len: usize) -> Result<(), AchSensitivityError> {
    if byte_len > MAX_ACH_SIMULATE_PAYLOAD_BYTES {
        return Err(AchSensitivityError::bad_request(format!(
            "ach simulate payload is {byte_len} bytes; maximum is {MAX_ACH_SIMULATE_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates GET query parameters.
pub fn validate_ach_sensitivity_spec(
    request: &AchSensitivityRequest,
) -> Result<AchSensitivitySpec, AchSensitivityError> {
    let marking_ceiling = parse_optional_marking(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
        "marking_ceiling",
    )?;
    let nato_weighted = parse_optional_bool(request.nato_weighted.as_deref(), "nato_weighted")?;
    let q = parse_optional_query(request.q.as_deref())?;
    Ok(AchSensitivitySpec {
        marking_ceiling,
        nato_weighted,
        q,
    })
}

/// Validates POST simulation body.
pub fn validate_ach_simulate_request(
    request: &AchSimulateRequest,
) -> Result<AchSimulateSpec, AchSensitivityError> {
    let marking_ceiling = parse_optional_marking(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
        "marking_ceiling",
    )?;
    if request.excluded_evidence_ids.len() > MAX_ACH_EXCLUDED_EVIDENCE {
        return Err(AchSensitivityError::bad_request(format!(
            "excluded_evidence_ids exceeds {MAX_ACH_EXCLUDED_EVIDENCE} items"
        )));
    }
    if request.rating_overrides.len() > MAX_ACH_RATING_OVERRIDES {
        return Err(AchSensitivityError::bad_request(format!(
            "rating_overrides exceeds {MAX_ACH_RATING_OVERRIDES} items"
        )));
    }
    let mut exclude_provenances = Vec::new();
    for raw in &request.exclude_provenances {
        let parsed = parse_provenance_token(raw)?;
        if !exclude_provenances.contains(&parsed) {
            exclude_provenances.push(parsed);
        }
    }
    let min_nato_reliability = match request.min_nato_reliability.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(parse_reliability_letter(raw)?),
    };
    let mut rating_overrides = Vec::new();
    for item in &request.rating_overrides {
        rating_overrides.push(AchRatingOverride {
            evidence_id: item.evidence_id,
            hypothesis_id: item.hypothesis_id,
            stance: parse_override_rating(&item.rating)?,
        });
    }
    Ok(AchSimulateSpec {
        marking_ceiling,
        excluded_evidence_ids: request.excluded_evidence_ids.clone(),
        exclude_provenances,
        min_nato_reliability,
        nato_weighted: request.nato_weighted,
        rating_overrides,
    })
}

/// Builds the read-only ACH sensitivity studio view.
pub fn build_ach_sensitivity(
    data: &InvestigationData,
    spec: &AchSensitivitySpec,
) -> Result<AchSensitivityView, AchSensitivityError> {
    let visible = prepare_visible_data(data, spec.marking_ceiling)?;
    let catalog = evidence_catalog(&visible);
    let ranking = rank_hypotheses(
        &visible.hypotheses,
        &visible.hypothesis_evidence,
        &catalog,
        spec.nato_weighted,
    );
    let leader = ranking.first().cloned();
    let lead_margin = compute_lead_margin(&ranking);
    let mut leave_one_out = build_leave_one_out(&visible, &catalog, &ranking, spec.nato_weighted);
    if let Some(query) = spec.q.as_deref() {
        leave_one_out.retain(|row| leave_one_out_matches(row, query));
    }
    let stress_tests = build_stress_tests(&visible, &catalog, leader.as_ref());
    let (robustness_score, fragility_verdict) = score_robustness(
        visible.hypotheses.len(),
        unique_evidence_ids(&visible.hypothesis_evidence).len(),
        lead_margin,
        &leave_one_out,
        &stress_tests,
    );
    Ok(AchSensitivityView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        nato_weighted: spec.nato_weighted,
        q: spec.q.clone(),
        baseline_leader_id: leader.as_ref().map(|row| row.hypothesis_id),
        baseline_leader_title: leader.as_ref().map(|row| row.title.clone()),
        baseline_ranking: ranking,
        lead_margin,
        leave_one_out,
        stress_tests,
        robustness_score,
        fragility_verdict,
        visible_hypothesis_count: visible.hypotheses.len() as u32,
        visible_evidence_count: unique_evidence_ids(&visible.hypothesis_evidence).len() as u32,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Runs a read-only what-if ACH simulation against post-redaction records.
pub fn simulate_ach_scenario(
    data: &InvestigationData,
    spec: &AchSimulateSpec,
) -> Result<AchSimulateView, AchSensitivityError> {
    let visible = prepare_visible_data(data, spec.marking_ceiling)?;
    require_visible_references(&visible, spec)?;
    let catalog = evidence_catalog(&visible);
    let baseline = rank_hypotheses(
        &visible.hypotheses,
        &visible.hypothesis_evidence,
        &catalog,
        false,
    );
    let options = ScenarioOptions {
        excluded_evidence_ids: spec.excluded_evidence_ids.iter().copied().collect(),
        exclude_provenances: spec.exclude_provenances.iter().copied().collect(),
        min_nato_reliability: spec.min_nato_reliability,
        high_reliability_only: false,
        nato_weighted: spec.nato_weighted,
        invert_evidence_id: None,
        rating_overrides: spec.rating_overrides.clone(),
    };
    let simulated_links = apply_scenario(&visible.hypothesis_evidence, &catalog, &options);
    let simulated = rank_hypotheses(
        &visible.hypotheses,
        &simulated_links,
        &catalog,
        spec.nato_weighted,
    );
    let baseline_leader = baseline.first().cloned();
    let simulated_leader = simulated.first().cloned();
    let leader_changed = match (&baseline_leader, &simulated_leader) {
        (Some(left), Some(right)) => left.hypothesis_id != right.hypothesis_id,
        (None, None) => false,
        _ => true,
    };
    let excluded_evidence_count = count_excluded_evidence(&visible, &catalog, &options);
    Ok(AchSimulateView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        nato_weighted: spec.nato_weighted,
        lead_margin_before: compute_lead_margin(&baseline),
        lead_margin_after: compute_lead_margin(&simulated),
        applied_override_count: spec.rating_overrides.len() as u32,
        excluded_evidence_count,
        baseline_ranking: baseline,
        simulated_ranking: simulated,
        leader_changed,
        baseline_leader,
        simulated_leader,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a sensitivity payload to JSON for leak tests. Never panics.
pub fn ach_sensitivity_json_for_leak_check(view: &AchSensitivityView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn prepare_visible_data(
    data: &InvestigationData,
    marking_ceiling: Option<Marking>,
) -> Result<InvestigationData, AchSensitivityError> {
    if marking_ceiling.is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling)) {
        return Err(AchSensitivityError::not_found(GENERIC_NOT_FOUND));
    }
    Ok(match marking_ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    })
}

fn require_visible_references(
    visible: &InvestigationData,
    spec: &AchSimulateSpec,
) -> Result<(), AchSensitivityError> {
    let visible_hypotheses: HashSet<Uuid> = visible.hypotheses.iter().map(|row| row.id).collect();
    let visible_evidence = visible_evidence_ids(visible);
    for evidence_id in &spec.excluded_evidence_ids {
        if !visible_evidence.contains(evidence_id) {
            return Err(AchSensitivityError::not_found(GENERIC_NOT_FOUND));
        }
    }
    for item in &spec.rating_overrides {
        if !visible_evidence.contains(&item.evidence_id)
            || !visible_hypotheses.contains(&item.hypothesis_id)
        {
            return Err(AchSensitivityError::not_found(GENERIC_NOT_FOUND));
        }
    }
    Ok(())
}

fn visible_evidence_ids(visible: &InvestigationData) -> HashSet<Uuid> {
    let mut ids = HashSet::new();
    ids.extend(visible.sources.iter().map(|row| row.id));
    ids.extend(visible.findings.iter().map(|row| row.id));
    ids.extend(visible.entities.iter().map(|row| row.id));
    ids.extend(visible.events.iter().map(|row| row.id));
    ids.extend(visible.notes.iter().map(|row| row.id));
    ids
}

fn evidence_catalog(visible: &InvestigationData) -> HashMap<Uuid, EvidenceMeta> {
    let mut catalog = HashMap::new();
    for source in &visible.sources {
        catalog.insert(
            source.id,
            EvidenceMeta {
                evidence_kind: EvidenceKind::Source,
                label: source.title.clone(),
                provenance: source.provenance,
                admiralty: source.admiralty,
            },
        );
    }
    for finding in &visible.findings {
        catalog.insert(
            finding.id,
            EvidenceMeta {
                evidence_kind: EvidenceKind::Finding,
                label: finding.title.clone(),
                provenance: finding.provenance,
                admiralty: finding.admiralty,
            },
        );
    }
    for entity in &visible.entities {
        catalog.insert(
            entity.id,
            EvidenceMeta {
                evidence_kind: EvidenceKind::Entity,
                label: entity.value.clone(),
                provenance: entity.provenance,
                admiralty: None,
            },
        );
    }
    for event in &visible.events {
        catalog.insert(
            event.id,
            EvidenceMeta {
                evidence_kind: EvidenceKind::Event,
                label: event.title.clone(),
                provenance: event.provenance,
                admiralty: None,
            },
        );
    }
    for note in &visible.notes {
        catalog.insert(
            note.id,
            EvidenceMeta {
                evidence_kind: EvidenceKind::Note,
                label: note.headline().to_string(),
                provenance: note.provenance,
                admiralty: None,
            },
        );
    }
    catalog
}

fn rank_hypotheses(
    hypotheses: &[Hypothesis],
    evidence: &[HypothesisEvidence],
    catalog: &HashMap<Uuid, EvidenceMeta>,
    nato_weighted: bool,
) -> Vec<AchSensitivityHypothesisScore> {
    let mut rows: Vec<AchSensitivityHypothesisScore> = hypotheses
        .iter()
        .map(|hypothesis| {
            let mut inconsistency_score = 0u32;
            let mut consistency_count = 0u32;
            let mut support_score = 0u32;
            for link in evidence
                .iter()
                .filter(|link| link.hypothesis_id == hypothesis.id)
            {
                let points = cell_points(link, catalog, nato_weighted);
                match link.stance {
                    EvidenceStance::Supports => {
                        consistency_count = consistency_count.saturating_add(1);
                        support_score = support_score.saturating_add(points);
                    }
                    EvidenceStance::Refutes => {
                        inconsistency_score = inconsistency_score.saturating_add(points);
                    }
                    EvidenceStance::Neutral => {}
                }
            }
            AchSensitivityHypothesisScore {
                hypothesis_id: hypothesis.id,
                title: hypothesis.title.clone(),
                inconsistency_score,
                consistency_count,
                support_score,
                rank: 0,
            }
        })
        .collect();
    rows.sort_by(|left, right| {
        left.inconsistency_score
            .cmp(&right.inconsistency_score)
            .then_with(|| right.consistency_count.cmp(&left.consistency_count))
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.hypothesis_id.cmp(&right.hypothesis_id))
    });
    for (index, row) in rows.iter_mut().enumerate() {
        row.rank = (index + 1) as u32;
    }
    rows
}

fn cell_points(
    link: &HypothesisEvidence,
    catalog: &HashMap<Uuid, EvidenceMeta>,
    nato_weighted: bool,
) -> u32 {
    let base = link.weight.score();
    if !nato_weighted {
        return base;
    }
    let nato = catalog
        .get(&link.evidence_id)
        .map(|meta| nato_points(meta.admiralty))
        .unwrap_or(NATO_UNGRADED_POINTS);
    base.saturating_mul(nato)
}

fn nato_points(rating: Option<AdmiraltyRating>) -> u32 {
    match rating {
        Some(value) => {
            let reliability = u32::from(value.reliability.rank()).saturating_add(1);
            let credibility = u32::from(value.credibility.rank()).saturating_add(1);
            reliability.saturating_mul(credibility)
        }
        None => NATO_UNGRADED_POINTS,
    }
}

fn compute_lead_margin(ranking: &[AchSensitivityHypothesisScore]) -> i32 {
    if ranking.len() < 2 {
        return 0;
    }
    let leader = &ranking[0];
    let runner = &ranking[1];
    let inconsistency_gap = runner.inconsistency_score as i32 - leader.inconsistency_score as i32;
    if inconsistency_gap != 0 {
        return inconsistency_gap;
    }
    leader.consistency_count as i32 - runner.consistency_count as i32
}

fn unique_evidence_ids(evidence: &[HypothesisEvidence]) -> BTreeSet<Uuid> {
    evidence.iter().map(|link| link.evidence_id).collect()
}

fn build_leave_one_out(
    visible: &InvestigationData,
    catalog: &HashMap<Uuid, EvidenceMeta>,
    baseline: &[AchSensitivityHypothesisScore],
    nato_weighted: bool,
) -> Vec<AchLeaveOneOutRow> {
    let baseline_leader = baseline.first().map(|row| row.hypothesis_id);
    let baseline_margin = compute_lead_margin(baseline);
    let hypothesis_ids: Vec<Uuid> = visible.hypotheses.iter().map(|row| row.id).collect();
    let mut rows = Vec::new();
    for evidence_id in unique_evidence_ids(&visible.hypothesis_evidence) {
        let meta = catalog.get(&evidence_id);
        let diagnosticity_score =
            diagnosticity_score(&visible.hypothesis_evidence, evidence_id, &hypothesis_ids);
        let remaining: Vec<HypothesisEvidence> = visible
            .hypothesis_evidence
            .iter()
            .filter(|link| link.evidence_id != evidence_id)
            .cloned()
            .collect();
        let ranking = rank_hypotheses(&visible.hypotheses, &remaining, catalog, nato_weighted);
        let new_leader = ranking.first();
        let flips_leader = match (baseline_leader, new_leader) {
            (Some(before), Some(after)) => before != after.hypothesis_id,
            (None, None) => false,
            _ => true,
        };
        let lead_margin_delta = compute_lead_margin(&ranking) - baseline_margin;
        let impact_tier = classify_impact(flips_leader, diagnosticity_score, lead_margin_delta);
        rows.push(AchLeaveOneOutRow {
            evidence_id,
            evidence_kind: meta
                .map(|item| item.evidence_kind)
                .unwrap_or(EvidenceKind::Source),
            label: meta
                .map(|item| item.label.clone())
                .unwrap_or_else(|| evidence_id.to_string()),
            provenance: meta
                .map(|item| item.provenance)
                .unwrap_or(Provenance::Analyst),
            nato_grade: meta
                .and_then(|item| item.admiralty.map(|rating| rating.as_str().to_string())),
            diagnosticity_score,
            flips_leader,
            new_leader_id: new_leader.map(|row| row.hypothesis_id),
            new_leader_title: new_leader.map(|row| row.title.clone()),
            lead_margin_delta,
            impact_tier,
        });
    }
    rows.sort_by(|left, right| {
        left.impact_tier
            .sort_rank()
            .cmp(&right.impact_tier.sort_rank())
            .then_with(|| right.diagnosticity_score.cmp(&left.diagnosticity_score))
            .then_with(|| left.evidence_id.cmp(&right.evidence_id))
    });
    rows
}

fn diagnosticity_score(
    evidence: &[HypothesisEvidence],
    evidence_id: Uuid,
    hypothesis_ids: &[Uuid],
) -> u8 {
    if hypothesis_ids.len() < 2 {
        return 0;
    }
    let mut by_hypothesis: HashMap<Uuid, EvidenceStance> = HashMap::new();
    for link in evidence
        .iter()
        .filter(|link| link.evidence_id == evidence_id)
    {
        by_hypothesis.insert(link.hypothesis_id, link.stance);
    }
    let values: Vec<f64> = hypothesis_ids
        .iter()
        .map(|hypothesis_id| {
            stance_numeric(
                by_hypothesis
                    .get(hypothesis_id)
                    .copied()
                    .unwrap_or(EvidenceStance::Neutral),
            )
        })
        .collect();
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let variance = values
        .iter()
        .map(|value| {
            let delta = value - mean;
            delta * delta
        })
        .sum::<f64>()
        / count;
    let scaled = (variance * 100.0).round();
    if scaled.is_finite() {
        scaled.clamp(0.0, 100.0) as u8
    } else {
        0
    }
}

fn stance_numeric(stance: EvidenceStance) -> f64 {
    match stance {
        EvidenceStance::Supports => 1.0,
        EvidenceStance::Neutral => 0.0,
        EvidenceStance::Refutes => -1.0,
    }
}

fn classify_impact(
    flips_leader: bool,
    diagnosticity_score: u8,
    lead_margin_delta: i32,
) -> AchImpactTier {
    if flips_leader {
        return AchImpactTier::CriticalFlip;
    }
    if diagnosticity_score >= DIAGNOSTICITY_HIGH || lead_margin_delta.abs() >= HIGH_LEVERAGE_MARGIN
    {
        return AchImpactTier::HighLeverage;
    }
    if diagnosticity_score >= DIAGNOSTICITY_MODERATE || lead_margin_delta != 0 {
        return AchImpactTier::Moderate;
    }
    AchImpactTier::NonDiagnostic
}

fn leave_one_out_matches(row: &AchLeaveOneOutRow, query: &str) -> bool {
    let needle = query.to_ascii_lowercase();
    row.label.to_ascii_lowercase().contains(&needle)
        || row.evidence_id.to_string().contains(&needle)
        || row
            .nato_grade
            .as_deref()
            .is_some_and(|grade| grade.to_ascii_lowercase().contains(&needle))
        || row.provenance.as_str().contains(&needle)
        || row
            .provenance
            .badge()
            .to_ascii_lowercase()
            .contains(&needle)
        || row
            .new_leader_title
            .as_deref()
            .is_some_and(|title| title.to_ascii_lowercase().contains(&needle))
}

fn build_stress_tests(
    visible: &InvestigationData,
    catalog: &HashMap<Uuid, EvidenceMeta>,
    baseline_leader: Option<&AchSensitivityHypothesisScore>,
) -> Vec<AchStressTestResult> {
    let deception_target = select_deception_target(visible, catalog);
    AchStressScenarioId::ALL
        .into_iter()
        .map(|scenario_id| {
            let options = stress_options(scenario_id, deception_target);
            let links = apply_scenario(&visible.hypothesis_evidence, catalog, &options);
            let ranking =
                rank_hypotheses(&visible.hypotheses, &links, catalog, options.nato_weighted);
            let leader = ranking.first();
            let leader_changed = match (baseline_leader, leader) {
                (Some(before), Some(after)) => before.hypothesis_id != after.hypothesis_id,
                (None, None) => false,
                _ => true,
            };
            AchStressTestResult {
                scenario_id,
                leader_id: leader.map(|row| row.hypothesis_id),
                leader_title: leader.map(|row| row.title.clone()),
                leader_changed: if scenario_id == AchStressScenarioId::Baseline {
                    false
                } else {
                    leader_changed
                },
                lead_margin: compute_lead_margin(&ranking),
                included_evidence_count: unique_evidence_ids(&links).len() as u32,
                ranking,
            }
        })
        .collect()
}

fn stress_options(
    scenario_id: AchStressScenarioId,
    deception_target: Option<Uuid>,
) -> ScenarioOptions {
    match scenario_id {
        AchStressScenarioId::Baseline => ScenarioOptions::default(),
        AchStressScenarioId::NoAiEvidence => ScenarioOptions {
            exclude_provenances: HashSet::from([Provenance::Agent]),
            ..ScenarioOptions::default()
        },
        AchStressScenarioId::HighReliabilityOnly => ScenarioOptions {
            high_reliability_only: true,
            ..ScenarioOptions::default()
        },
        AchStressScenarioId::NatoWeighted => ScenarioOptions {
            nato_weighted: true,
            ..ScenarioOptions::default()
        },
        AchStressScenarioId::DeceptionStress => ScenarioOptions {
            invert_evidence_id: deception_target,
            ..ScenarioOptions::default()
        },
    }
}

fn select_deception_target(
    visible: &InvestigationData,
    catalog: &HashMap<Uuid, EvidenceMeta>,
) -> Option<Uuid> {
    let baseline = rank_hypotheses(
        &visible.hypotheses,
        &visible.hypothesis_evidence,
        catalog,
        false,
    );
    let loo = build_leave_one_out(visible, catalog, &baseline, false);
    let mut candidates: Vec<&AchLeaveOneOutRow> = loo
        .iter()
        .filter(|row| is_low_reliability_or_ungraded(catalog.get(&row.evidence_id)))
        .collect();
    candidates.sort_by(|left, right| {
        right
            .flips_leader
            .cmp(&left.flips_leader)
            .then_with(|| {
                right
                    .lead_margin_delta
                    .abs()
                    .cmp(&left.lead_margin_delta.abs())
            })
            .then_with(|| right.diagnosticity_score.cmp(&left.diagnosticity_score))
            .then_with(|| left.evidence_id.cmp(&right.evidence_id))
    });
    candidates.first().map(|row| row.evidence_id)
}

fn is_low_reliability_or_ungraded(meta: Option<&EvidenceMeta>) -> bool {
    match meta.and_then(|item| item.admiralty) {
        None => true,
        Some(rating) => matches!(
            rating.reliability,
            SourceReliability::D | SourceReliability::E | SourceReliability::F
        ),
    }
}

fn apply_scenario(
    evidence: &[HypothesisEvidence],
    catalog: &HashMap<Uuid, EvidenceMeta>,
    options: &ScenarioOptions,
) -> Vec<HypothesisEvidence> {
    let mut links: Vec<HypothesisEvidence> = evidence
        .iter()
        .filter(|link| include_link(link, catalog, options))
        .cloned()
        .map(|mut link| {
            if options.invert_evidence_id == Some(link.evidence_id) {
                link.stance = invert_stance(link.stance);
            }
            link
        })
        .collect();
    apply_rating_overrides(&mut links, &options.rating_overrides);
    links
}

fn include_link(
    link: &HypothesisEvidence,
    catalog: &HashMap<Uuid, EvidenceMeta>,
    options: &ScenarioOptions,
) -> bool {
    if options.excluded_evidence_ids.contains(&link.evidence_id) {
        return false;
    }
    let meta = catalog.get(&link.evidence_id);
    if let Some(item) = meta
        && options.exclude_provenances.contains(&item.provenance)
    {
        return false;
    }
    if options.high_reliability_only && !is_high_reliability(meta) {
        return false;
    }
    if let Some(minimum) = options.min_nato_reliability
        && !meets_min_reliability(meta, minimum)
    {
        return false;
    }
    true
}

fn is_high_reliability(meta: Option<&EvidenceMeta>) -> bool {
    match meta.and_then(|item| item.admiralty) {
        Some(rating) => {
            matches!(
                rating.reliability,
                SourceReliability::A | SourceReliability::B
            ) && matches!(
                rating.credibility,
                InfoCredibility::One | InfoCredibility::Two
            )
        }
        None => false,
    }
}

fn meets_min_reliability(meta: Option<&EvidenceMeta>, minimum: SourceReliability) -> bool {
    match meta.and_then(|item| item.admiralty) {
        Some(rating) => rating.reliability.rank() >= minimum.rank(),
        None => false,
    }
}

fn invert_stance(stance: EvidenceStance) -> EvidenceStance {
    match stance {
        EvidenceStance::Supports => EvidenceStance::Refutes,
        EvidenceStance::Refutes => EvidenceStance::Supports,
        EvidenceStance::Neutral => EvidenceStance::Neutral,
    }
}

fn apply_rating_overrides(links: &mut [HypothesisEvidence], overrides: &[AchRatingOverride]) {
    for item in overrides {
        for link in links.iter_mut() {
            if link.evidence_id == item.evidence_id && link.hypothesis_id == item.hypothesis_id {
                link.stance = item.stance;
            }
        }
    }
}

fn count_excluded_evidence(
    visible: &InvestigationData,
    catalog: &HashMap<Uuid, EvidenceMeta>,
    options: &ScenarioOptions,
) -> u32 {
    let before = unique_evidence_ids(&visible.hypothesis_evidence);
    let after_links = apply_scenario(&visible.hypothesis_evidence, catalog, options);
    let after = unique_evidence_ids(&after_links);
    before.difference(&after).count() as u32
}

fn score_robustness(
    hypothesis_count: usize,
    evidence_count: usize,
    lead_margin: i32,
    leave_one_out: &[AchLeaveOneOutRow],
    stress_tests: &[AchStressTestResult],
) -> (u8, AchFragilityVerdict) {
    if hypothesis_count < 2 || evidence_count == 0 {
        return (0, AchFragilityVerdict::InsufficientData);
    }
    let mut score: i32 = 100;
    let leader_flips = stress_tests
        .iter()
        .filter(|row| row.scenario_id != AchStressScenarioId::Baseline && row.leader_changed)
        .count() as i32;
    score -= leader_flips.saturating_mul(20);
    let loo_flips = leave_one_out.iter().filter(|row| row.flips_leader).count() as i32;
    if loo_flips > 0 {
        score -= 15;
        score -= (loo_flips - 1).saturating_mul(5).min(20);
    }
    if lead_margin == 0 {
        score -= 10;
    }
    let clamped = score.clamp(0, 100) as u8;
    let verdict = if clamped >= ROBUST_SCORE && leader_flips == 0 && loo_flips == 0 {
        AchFragilityVerdict::Robust
    } else if clamped >= SENSITIVE_SCORE {
        AchFragilityVerdict::Sensitive
    } else {
        AchFragilityVerdict::Fragile
    };
    (clamped, verdict)
}

fn parse_optional_marking(
    raw: Option<&str>,
    name: &str,
) -> Result<Option<Marking>, AchSensitivityError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value)
            .map(Some)
            .map_err(|error| AchSensitivityError::bad_request(format!("invalid {name}: {error}"))),
    }
}

fn parse_optional_bool(raw: Option<&str>, name: &str) -> Result<bool, AchSensitivityError> {
    let Some(raw) = raw else {
        return Ok(false);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(false),
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(AchSensitivityError::bad_request(format!(
            "invalid {name} {other:?}; use true or false"
        ))),
    }
}

fn parse_optional_query(raw: Option<&str>) -> Result<Option<String>, AchSensitivityError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_ACH_SENSITIVITY_QUERY_LEN {
        return Err(AchSensitivityError::bad_request(format!(
            "q exceeds {MAX_ACH_SENSITIVITY_QUERY_LEN} characters"
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_provenance_token(raw: &str) -> Result<Provenance, AchSensitivityError> {
    Provenance::parse(raw).ok_or_else(|| {
        AchSensitivityError::bad_request(format!(
            "unknown exclude_provenances value {raw:?}; use collected, external, analyst, analytical, agent, or ai"
        ))
    })
}

fn parse_reliability_letter(raw: &str) -> Result<SourceReliability, AchSensitivityError> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "A" => Ok(SourceReliability::A),
        "B" => Ok(SourceReliability::B),
        "C" => Ok(SourceReliability::C),
        "D" => Ok(SourceReliability::D),
        "E" => Ok(SourceReliability::E),
        "F" => Ok(SourceReliability::F),
        other => Err(AchSensitivityError::bad_request(format!(
            "invalid min_nato_reliability {other:?}; use A, B, C, D, E, or F"
        ))),
    }
}

fn parse_override_rating(raw: &str) -> Result<EvidenceStance, AchSensitivityError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "consistent" | "supports" | "support" | "+" => Ok(EvidenceStance::Supports),
        "inconsistent" | "refutes" | "refute" | "-" => Ok(EvidenceStance::Refutes),
        "neutral" | "n/a" | "na" | "0" => Ok(EvidenceStance::Neutral),
        other => Err(AchSensitivityError::bad_request(format!(
            "invalid rating {other:?}; use consistent, inconsistent, or neutral"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::now;
    use crate::model::finding::Finding;
    use crate::model::investigation::Investigation;
    use crate::model::source::{Source, SourceKind};
    use crate::model::{Confidence, EvidenceWeight, Marking};

    fn investigation(id: u128, marking: Marking) -> Investigation {
        let stamp = now();
        Investigation {
            id: Uuid::from_u128(id),
            name: "ACH case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp,
            updated_at: stamp,
        }
    }

    fn empty_case(id: u128, marking: Marking) -> InvestigationData {
        InvestigationData::empty(investigation(id, marking))
    }

    fn hypothesis(case_id: u128, id: u128, seq: i64, title: &str, marking: Marking) -> Hypothesis {
        let stamp = now();
        Hypothesis {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(case_id),
            seq,
            title: title.into(),
            statement: String::new(),
            status: crate::model::HypothesisStatus::Open,
            marking,
            provenance: Provenance::Analyst,
            created_at: stamp,
            updated_at: stamp,
        }
    }

    fn source(
        case_id: u128,
        id: u128,
        seq: i64,
        title: &str,
        provenance: Provenance,
        admiralty: Option<&str>,
    ) -> Source {
        Source {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(case_id),
            seq,
            kind: SourceKind::Manual,
            title: title.into(),
            url: None,
            retrieved_at: now(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: crate::model::Fields::new(),
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: admiralty.and_then(|value| AdmiraltyRating::parse(value).ok()),
        }
    }

    fn finding(case_id: u128, id: u128, title: &str, marking: Marking) -> Finding {
        let stamp = now();
        Finding {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(case_id),
            seq: 1,
            page_id: None,
            title: title.into(),
            details: String::new(),
            confidence: Confidence::Medium,
            provenance: Provenance::Analyst,
            source_ids: Vec::new(),
            marking,
            admiralty: None,
            created_at: stamp,
            updated_at: stamp,
        }
    }

    fn link(
        case_id: u128,
        id: u128,
        hypothesis_id: u128,
        evidence_id: u128,
        stance: EvidenceStance,
        weight: EvidenceWeight,
    ) -> HypothesisEvidence {
        HypothesisEvidence {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(case_id),
            hypothesis_id: Uuid::from_u128(hypothesis_id),
            evidence_kind: EvidenceKind::Source,
            evidence_id: Uuid::from_u128(evidence_id),
            stance,
            weight,
            rationale: String::new(),
            provenance: Provenance::Analyst,
            created_at: now(),
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, Marking::TlpGreen);
        data.hypotheses = vec![
            hypothesis(1, 10, 1, "Alpha attribution", Marking::TlpGreen),
            hypothesis(1, 20, 2, "Beta attribution", Marking::TlpGreen),
        ];
        data.sources = vec![
            source(
                1,
                100,
                1,
                "Collector DNS",
                Provenance::Collected,
                Some("A1"),
            ),
            source(1, 101, 2, "AI scrape", Provenance::Agent, Some("C3")),
            source(1, 102, 3, "Weak rumor", Provenance::External, Some("E5")),
        ];
        data.hypothesis_evidence = vec![
            link(
                1,
                1,
                10,
                100,
                EvidenceStance::Supports,
                EvidenceWeight::High,
            ),
            link(1, 2, 20, 100, EvidenceStance::Refutes, EvidenceWeight::High),
            link(
                1,
                3,
                10,
                101,
                EvidenceStance::Refutes,
                EvidenceWeight::Medium,
            ),
            link(
                1,
                4,
                20,
                101,
                EvidenceStance::Supports,
                EvidenceWeight::High,
            ),
            link(1, 5, 10, 102, EvidenceStance::Neutral, EvidenceWeight::Low),
            link(1, 6, 20, 102, EvidenceStance::Supports, EvidenceWeight::Low),
        ];
        data
    }

    #[test]
    fn ranking_prefers_lowest_inconsistency_then_consistency_then_title() {
        let data = seeded_case();
        let view = build_ach_sensitivity(&data, &AchSensitivitySpec::default()).expect("view");
        assert_eq!(view.baseline_ranking.len(), 2);
        assert_eq!(view.baseline_ranking[0].title, "Alpha attribution");
        assert_eq!(view.baseline_ranking[0].inconsistency_score, 2);
        assert_eq!(view.baseline_ranking[1].inconsistency_score, 3);
        assert_eq!(view.stress_tests.len(), 5);
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
    }

    #[test]
    fn leave_one_out_detects_leader_flip_and_diagnosticity() {
        let data = seeded_case();
        let view = build_ach_sensitivity(&data, &AchSensitivitySpec::default()).expect("view");
        let ai_row = view
            .leave_one_out
            .iter()
            .find(|row| row.evidence_id == Uuid::from_u128(101))
            .expect("ai evidence");
        assert!(ai_row.diagnosticity_score > 0);
        let dns_row = view
            .leave_one_out
            .iter()
            .find(|row| row.evidence_id == Uuid::from_u128(100))
            .expect("dns evidence");
        assert!(dns_row.diagnosticity_score >= ai_row.diagnosticity_score);
        assert_eq!(
            view.leave_one_out[0].impact_tier,
            AchImpactTier::CriticalFlip
        );
    }

    #[test]
    fn redacts_before_scoring_and_hides_above_ceiling_cases() {
        let mut data = seeded_case();
        data.hypotheses
            .push(hypothesis(1, 30, 3, "Secret hypothesis", Marking::TlpRed));
        data.findings
            .push(finding(1, 200, "secret-red.example", Marking::TlpRed));
        data.hypothesis_evidence.push(HypothesisEvidence {
            id: Uuid::from_u128(9),
            investigation_id: Uuid::from_u128(1),
            hypothesis_id: Uuid::from_u128(30),
            evidence_kind: EvidenceKind::Finding,
            evidence_id: Uuid::from_u128(200),
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::High,
            rationale: String::new(),
            provenance: Provenance::Analyst,
            created_at: now(),
        });
        let spec = AchSensitivitySpec {
            marking_ceiling: Some(Marking::TlpGreen),
            nato_weighted: false,
            q: None,
        };
        let view = build_ach_sensitivity(&data, &spec).expect("visible");
        let json = ach_sensitivity_json_for_leak_check(&view);
        assert!(!json.contains("Secret hypothesis"));
        assert!(!json.contains("secret-red.example"));
        assert_eq!(view.visible_hypothesis_count, 2);

        let mut hidden = data.clone();
        hidden.investigation.marking = Marking::TlpRed;
        let error = build_ach_sensitivity(&hidden, &spec).expect_err("hidden");
        assert!(error.is_not_found());
    }

    #[test]
    fn query_filters_leave_one_out_after_redaction() {
        let data = seeded_case();
        let spec = AchSensitivitySpec {
            marking_ceiling: None,
            nato_weighted: false,
            q: Some("rumor".into()),
        };
        let view = build_ach_sensitivity(&data, &spec).expect("view");
        assert_eq!(view.leave_one_out.len(), 1);
        assert_eq!(view.leave_one_out[0].label, "Weak rumor");
        assert_eq!(view.baseline_ranking.len(), 2);
    }

    #[test]
    fn simulate_is_read_only_and_404s_hidden_ids() {
        let mut data = seeded_case();
        data.findings
            .push(finding(1, 200, "secret-red.example", Marking::TlpRed));
        let spec = AchSimulateSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            excluded_evidence_ids: vec![Uuid::from_u128(101)],
            exclude_provenances: Vec::new(),
            min_nato_reliability: None,
            nato_weighted: false,
            rating_overrides: Vec::new(),
        };
        let view = simulate_ach_scenario(&data, &spec).expect("sim");
        assert_eq!(view.excluded_evidence_count, 1);
        assert!(view.zero_writeback);

        let hidden = AchSimulateSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            excluded_evidence_ids: vec![Uuid::from_u128(200)],
            ..AchSimulateSpec::default()
        };
        let error = simulate_ach_scenario(&data, &hidden).expect_err("hidden id");
        assert!(error.is_not_found());
    }

    #[test]
    fn rating_override_can_flip_leader_without_mutating_input() {
        let data = seeded_case();
        let original = data.hypothesis_evidence.clone();
        let spec = AchSimulateSpec {
            rating_overrides: vec![AchRatingOverride {
                evidence_id: Uuid::from_u128(100),
                hypothesis_id: Uuid::from_u128(10),
                stance: EvidenceStance::Refutes,
            }],
            ..AchSimulateSpec::default()
        };
        let view = simulate_ach_scenario(&data, &spec).expect("sim");
        assert_eq!(view.applied_override_count, 1);
        assert_eq!(data.hypothesis_evidence, original);
        assert!(view.leader_changed);
    }

    #[test]
    fn validation_rejects_bad_inputs_and_payload_cap() {
        let error = validate_ach_sensitivity_spec(&AchSensitivityRequest {
            nato_weighted: Some("maybe".into()),
            ..AchSensitivityRequest::default()
        })
        .expect_err("bool");
        assert!(!error.is_not_found());
        let error = validate_ach_simulate_request(&AchSimulateRequest {
            min_nato_reliability: Some("Z".into()),
            ..AchSimulateRequest::default()
        })
        .expect_err("nato");
        assert!(!error.is_not_found());
        let error = validate_ach_simulate_request(&AchSimulateRequest {
            rating_overrides: vec![AchRatingOverrideRequest {
                evidence_id: Uuid::from_u128(1),
                hypothesis_id: Uuid::from_u128(2),
                rating: "maybe".into(),
            }],
            ..AchSimulateRequest::default()
        })
        .expect_err("rating");
        assert!(!error.is_not_found());
        let cap =
            enforce_ach_simulate_payload_cap(MAX_ACH_SIMULATE_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(!cap.is_not_found());
    }

    #[test]
    fn insufficient_data_when_matrix_is_empty() {
        let data = empty_case(1, Marking::Unmarked);
        let view = build_ach_sensitivity(&data, &AchSensitivitySpec::default()).expect("view");
        assert_eq!(
            view.fragility_verdict,
            AchFragilityVerdict::InsufficientData
        );
        assert_eq!(view.robustness_score, 0);
    }

    #[test]
    fn nato_weighted_query_changes_scores() {
        let data = seeded_case();
        let unweighted =
            build_ach_sensitivity(&data, &AchSensitivitySpec::default()).expect("plain");
        let weighted = build_ach_sensitivity(
            &data,
            &AchSensitivitySpec {
                nato_weighted: true,
                ..AchSensitivitySpec::default()
            },
        )
        .expect("weighted");
        assert_ne!(
            unweighted.baseline_ranking[0].inconsistency_score,
            weighted.baseline_ranking[0].inconsistency_score
        );
        let nato = weighted
            .stress_tests
            .iter()
            .find(|row| row.scenario_id == AchStressScenarioId::NatoWeighted)
            .expect("nato scenario");
        assert_eq!(
            nato.ranking[0].inconsistency_score,
            weighted.baseline_ranking[0].inconsistency_score
        );
    }
}
