//! Ontology Health, Quality & Coverage Diagnostics Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies the marking ceiling **first**, then optional bi-temporal
//! [`snapshot_as_of`] / `known_at` filtering, and computes every metric, finding,
//! count, and score strictly on post-redaction visible records so hidden objects
//! never leak into the scorecard.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{AdmiraltyRating, InfoCredibility, SourceReliability};
use super::assertion::detect_property_conflicts;
use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::finding::Finding;
use super::hypothesis::{Hypothesis, HypothesisStatus};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for `stale_days`.
pub const MIN_HEALTH_STALE_DAYS: i64 = 1;

/// Inclusive upper bound for `stale_days`.
pub const MAX_HEALTH_STALE_DAYS: i64 = 3650;

/// Default stale-evidence threshold when `stale_days` is omitted.
pub const DEFAULT_HEALTH_STALE_DAYS: i64 = 90;

/// Degree at or above which an entity is treated as a hub.
pub const HEALTH_HUB_DEGREE: usize = 2;

/// Degree at or above which an AI-only record is `critical`.
pub const HEALTH_AI_CRITICAL_DEGREE: usize = 3;

const GENERIC_NOT_FOUND: &str = "investigation not found";

const WEIGHT_PROVENANCE: u32 = 18;
const WEIGHT_CORROBORATION: u32 = 16;
const WEIGHT_CONFLICTS: u32 = 14;
const WEIGHT_TOPOLOGY: u32 = 10;
const WEIGHT_FRESHNESS: u32 = 14;
const WEIGHT_NATO: u32 = 16;
const WEIGHT_HYPOTHESES: u32 = 12;

const PENALTY_CRITICAL: u32 = 20;
const PENALTY_HIGH: u32 = 12;
const PENALTY_MEDIUM: u32 = 6;
const PENALTY_LOW: u32 = 2;

/// Unvalidated query parameters for `GET …/health/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct HealthStudioRequest {
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub stale_days: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated health-studio specification.
#[derive(Clone, Debug, PartialEq)]
pub struct HealthStudioSpec {
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub stale_days: i64,
    pub severities: Vec<HealthSeverity>,
    pub categories: Vec<HealthCategory>,
    pub marking_ceiling: Option<Marking>,
}

impl Default for HealthStudioSpec {
    fn default() -> Self {
        Self {
            as_of: None,
            known_at: None,
            stale_days: DEFAULT_HEALTH_STALE_DAYS,
            severities: Vec::new(),
            categories: Vec::new(),
            marking_ceiling: None,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HealthStudioError {
    BadRequest(String),
    NotFound(String),
}

impl HealthStudioError {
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

impl std::fmt::Display for HealthStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for HealthStudioError {}

/// Diagnostic category for one finding or dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthCategory {
    Provenance,
    Corroboration,
    Conflicts,
    Topology,
    Freshness,
    Hypotheses,
    NatoGrading,
}

impl HealthCategory {
    pub const ALL: [HealthCategory; 7] = [
        HealthCategory::Provenance,
        HealthCategory::Corroboration,
        HealthCategory::Conflicts,
        HealthCategory::Topology,
        HealthCategory::Freshness,
        HealthCategory::Hypotheses,
        HealthCategory::NatoGrading,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provenance => "provenance",
            Self::Corroboration => "corroboration",
            Self::Conflicts => "conflicts",
            Self::Topology => "topology",
            Self::Freshness => "freshness",
            Self::Hypotheses => "hypotheses",
            Self::NatoGrading => "nato_grading",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "provenance" => Some(Self::Provenance),
            "corroboration" => Some(Self::Corroboration),
            "conflicts" => Some(Self::Conflicts),
            "topology" => Some(Self::Topology),
            "freshness" => Some(Self::Freshness),
            "hypotheses" => Some(Self::Hypotheses),
            "nato_grading" | "nato" => Some(Self::NatoGrading),
            _ => None,
        }
    }

    fn weight(self) -> u32 {
        match self {
            Self::Provenance => WEIGHT_PROVENANCE,
            Self::Corroboration => WEIGHT_CORROBORATION,
            Self::Conflicts => WEIGHT_CONFLICTS,
            Self::Topology => WEIGHT_TOPOLOGY,
            Self::Freshness => WEIGHT_FRESHNESS,
            Self::Hypotheses => WEIGHT_HYPOTHESES,
            Self::NatoGrading => WEIGHT_NATO,
        }
    }
}

/// Finding severity. Sort rank is descending (`critical` first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthSeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl HealthSeverity {
    pub const ALL: [HealthSeverity; 4] = [
        HealthSeverity::Critical,
        HealthSeverity::High,
        HealthSeverity::Medium,
        HealthSeverity::Low,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "critical" => Some(Self::Critical),
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    fn rank_desc(self) -> u8 {
        match self {
            Self::Critical => 0,
            Self::High => 1,
            Self::Medium => 2,
            Self::Low => 3,
        }
    }

    fn penalty(self) -> u32 {
        match self {
            Self::Critical => PENALTY_CRITICAL,
            Self::High => PENALTY_HIGH,
            Self::Medium => PENALTY_MEDIUM,
            Self::Low => PENALTY_LOW,
        }
    }
}

/// Object kind named by a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthSubjectKind {
    Entity,
    Relationship,
    Evidence,
    Hypothesis,
    Investigation,
}

impl HealthSubjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::Relationship => "relationship",
            Self::Evidence => "evidence",
            Self::Hypothesis => "hypothesis",
            Self::Investigation => "investigation",
        }
    }
}

/// One-click remediation destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthRecommendedStudio {
    Dossier360,
    Lineage,
    Resolution,
    Ach,
    Evidence,
    Graph,
}

impl HealthRecommendedStudio {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dossier360 => "dossier360",
            Self::Lineage => "lineage",
            Self::Resolution => "resolution",
            Self::Ach => "ach",
            Self::Evidence => "evidence",
            Self::Graph => "graph",
        }
    }
}

/// Pass / warn / fail status for one dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthDimensionStatus {
    Pass,
    Warn,
    Fail,
}

impl HealthDimensionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }

    fn from_score(score: u8) -> Self {
        if score >= 80 {
            Self::Pass
        } else if score >= 50 {
            Self::Warn
        } else {
            Self::Fail
        }
    }
}

/// One deterministic diagnostic finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthFinding {
    pub id: String,
    pub category: HealthCategory,
    pub severity: HealthSeverity,
    pub title: String,
    pub summary: String,
    pub subject_kind: HealthSubjectKind,
    pub subject_id: String,
    pub subject_label: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub remediation_hint: String,
    pub recommended_studio: HealthRecommendedStudio,
}

/// Per-category 0–100 sub-score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthDimensionScore {
    pub category: HealthCategory,
    pub score: u8,
    pub status: HealthDimensionStatus,
    pub finding_count: usize,
    pub weight: u32,
}

/// Aggregate counts and coverage ratios computed on visible records.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HealthCounts {
    pub total_findings: usize,
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub visible_entities: usize,
    pub visible_relationships: usize,
    pub visible_evidence: usize,
    pub visible_hypotheses: usize,
    pub corroborated_entity_ratio: f64,
    pub nato_graded_evidence_ratio: f64,
    pub ai_only_entity_ratio: f64,
}

/// Deterministic 0–100 health scorecard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HealthScorecard {
    pub overall_score: u8,
    pub grade: String,
    pub counts: HealthCounts,
    pub findings: Vec<HealthFinding>,
}

/// Full read-only ontology health payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OntologyHealthView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub stale_days: i64,
    pub reference_time: Timestamp,
    pub scorecard: HealthScorecard,
    pub dimensions: Vec<HealthDimensionScore>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_health_studio_spec(
    request: &HealthStudioRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<HealthStudioSpec, HealthStudioError> {
    let stale_days = parse_stale_days(request.stale_days.as_deref())?;
    let severities = parse_severity_filter(request.severity.as_deref())?;
    let categories = parse_category_filter(request.category.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            HealthStudioError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(HealthStudioSpec {
        as_of,
        known_at,
        stale_days,
        severities,
        categories,
        marking_ceiling,
    })
}

/// Builds the read-only health studio view.
///
/// `reference_time` is the explicit stale-evidence clock so unit tests stay
/// deterministic. Callers pass `as_of` when present, otherwise `Utc::now()`.
pub fn build_health_studio(
    data: &InvestigationData,
    spec: &HealthStudioSpec,
    reference_time: DateTime<Utc>,
) -> Result<OntologyHealthView, HealthStudioError> {
    if !(MIN_HEALTH_STALE_DAYS..=MAX_HEALTH_STALE_DAYS).contains(&spec.stale_days) {
        return Err(HealthStudioError::bad_request(format!(
            "stale_days must be in {MIN_HEALTH_STALE_DAYS}..={MAX_HEALTH_STALE_DAYS}"
        )));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(HealthStudioError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let snapshot = HealthSnapshot::assemble(&visible);
    let mut findings = collect_findings(&snapshot, spec, reference_time);
    sort_findings(&mut findings);
    let counts = build_counts(&snapshot, &findings);
    let dimensions = build_dimensions(&findings);
    let overall_score = weighted_overall(&dimensions);
    let filtered = filter_findings(findings, spec);
    Ok(OntologyHealthView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        stale_days: spec.stale_days,
        reference_time,
        scorecard: HealthScorecard {
            overall_score,
            grade: letter_grade(overall_score).to_string(),
            counts,
            findings: filtered,
        },
        dimensions,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a health payload to JSON for leak tests. Never panics.
pub fn health_studio_json_for_leak_check(view: &OntologyHealthView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_stale_days(raw: Option<&str>) -> Result<i64, HealthStudioError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_HEALTH_STALE_DAYS);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_HEALTH_STALE_DAYS);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| HealthStudioError::bad_request(format!("invalid stale_days {trimmed:?}")))?;
    if !(MIN_HEALTH_STALE_DAYS..=MAX_HEALTH_STALE_DAYS).contains(&parsed) {
        return Err(HealthStudioError::bad_request(format!(
            "stale_days must be in {MIN_HEALTH_STALE_DAYS}..={MAX_HEALTH_STALE_DAYS}"
        )));
    }
    Ok(parsed)
}

fn parse_severity_filter(raw: Option<&str>) -> Result<Vec<HealthSeverity>, HealthStudioError> {
    parse_csv_filter(raw, "severity", HealthSeverity::parse)
}

fn parse_category_filter(raw: Option<&str>) -> Result<Vec<HealthCategory>, HealthStudioError> {
    parse_csv_filter(raw, "category", HealthCategory::parse)
}

fn parse_csv_filter<T: Ord>(
    raw: Option<&str>,
    name: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Vec<T>, HealthStudioError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let mut values = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(parsed) = parse(trimmed) else {
            return Err(HealthStudioError::bad_request(format!(
                "unknown {name} {trimmed:?}"
            )));
        };
        values.push(parsed);
    }
    values.sort();
    values.dedup();
    Ok(values)
}

fn prepare_visible_data(data: &InvestigationData, spec: &HealthStudioSpec) -> InvestigationData {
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

struct HealthSnapshot<'a> {
    data: &'a InvestigationData,
    entities: Vec<&'a Entity>,
    relationships: Vec<&'a Relationship>,
    sources: Vec<&'a Source>,
    findings: Vec<&'a Finding>,
    hypotheses: Vec<&'a Hypothesis>,
    sources_by_id: HashMap<Uuid, &'a Source>,
    findings_by_id: HashMap<Uuid, &'a Finding>,
    degree: HashMap<Uuid, usize>,
    entity_evidence: HashMap<Uuid, BTreeSet<Uuid>>,
    entity_source_ids: HashMap<Uuid, BTreeSet<Uuid>>,
}

impl<'a> HealthSnapshot<'a> {
    fn assemble(data: &'a InvestigationData) -> Self {
        let entities: Vec<&Entity> = data
            .entities
            .iter()
            .filter(|entity| !data.is_absorbed(entity.id))
            .collect();
        let visible_ids: HashSet<Uuid> = entities.iter().map(|entity| entity.id).collect();
        let relationships: Vec<&Relationship> = data
            .relationships
            .iter()
            .filter(|relationship| {
                visible_ids.contains(&relationship.from_id)
                    && visible_ids.contains(&relationship.to_id)
                    && !data.is_absorbed(relationship.from_id)
                    && !data.is_absorbed(relationship.to_id)
            })
            .collect();
        let sources: Vec<&Source> = data.sources.iter().collect();
        let findings: Vec<&Finding> = data.findings.iter().collect();
        let hypotheses: Vec<&Hypothesis> = data.hypotheses.iter().collect();
        let sources_by_id = sources.iter().map(|source| (source.id, *source)).collect();
        let findings_by_id = findings
            .iter()
            .map(|finding| (finding.id, *finding))
            .collect();
        let mut degree: HashMap<Uuid, usize> = HashMap::new();
        for relationship in &relationships {
            *degree.entry(relationship.from_id).or_insert(0) += 1;
            *degree.entry(relationship.to_id).or_insert(0) += 1;
        }
        let mut snapshot = Self {
            data,
            entities,
            relationships,
            sources,
            findings,
            hypotheses,
            sources_by_id,
            findings_by_id,
            degree,
            entity_evidence: HashMap::new(),
            entity_source_ids: HashMap::new(),
        };
        snapshot.index_entity_evidence();
        snapshot
    }

    fn index_entity_evidence(&mut self) {
        for entity in &self.entities {
            let source_ids = supporting_source_ids(self.data, entity);
            let evidence_ids = evidence_ids_for_entity(self.data, entity, &self.sources_by_id);
            self.entity_source_ids.insert(entity.id, source_ids);
            self.entity_evidence.insert(entity.id, evidence_ids);
        }
    }

    fn degree_of(&self, entity_id: Uuid) -> usize {
        self.degree.get(&entity_id).copied().unwrap_or(0)
    }

    fn evidence_count(&self, entity_id: Uuid) -> usize {
        self.entity_evidence
            .get(&entity_id)
            .map(BTreeSet::len)
            .unwrap_or(0)
    }

    fn is_hub(&self, entity_id: Uuid) -> bool {
        self.degree_of(entity_id) >= HEALTH_HUB_DEGREE
    }
}

fn supporting_source_ids(data: &InvestigationData, entity: &Entity) -> BTreeSet<Uuid> {
    let mut ids: BTreeSet<Uuid> = entity.source_ids.iter().copied().collect();
    for assertion in &data.property_assertions {
        if assertion.entity_id == entity.id
            && let Some(source_id) = assertion.source_id
        {
            ids.insert(source_id);
        }
    }
    for relationship in &data.relationships {
        if relationship.from_id == entity.id || relationship.to_id == entity.id {
            ids.extend(relationship.source_ids.iter().copied());
        }
    }
    ids
}

fn mentions_entity(finding: &Finding, entity: &Entity) -> bool {
    let haystack = format!("{} {}", finding.title, finding.details).to_ascii_lowercase();
    let value = entity.value.to_ascii_lowercase();
    let label = entity.display_name().to_ascii_lowercase();
    (!value.is_empty() && haystack.contains(&value))
        || (!label.is_empty() && haystack.contains(&label))
}

fn evidence_ids_for_entity(
    data: &InvestigationData,
    entity: &Entity,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> BTreeSet<Uuid> {
    let source_ids = supporting_source_ids(data, entity);
    let mut ids: BTreeSet<Uuid> = source_ids
        .iter()
        .copied()
        .filter(|source_id| sources_by_id.contains_key(source_id))
        .collect();
    for finding in &data.findings {
        if finding
            .source_ids
            .iter()
            .any(|source_id| source_ids.contains(source_id))
            || mentions_entity(finding, entity)
        {
            ids.insert(finding.id);
        }
    }
    ids
}

fn is_corroborating_provenance(provenance: Provenance) -> bool {
    matches!(
        provenance,
        Provenance::Collected | Provenance::External | Provenance::Analyst | Provenance::Analytical
    )
}

fn entity_has_corroborating_evidence(snapshot: &HealthSnapshot<'_>, entity: &Entity) -> bool {
    if is_corroborating_provenance(entity.provenance) && !entity.source_ids.is_empty() {
        return true;
    }
    let Some(evidence_ids) = snapshot.entity_evidence.get(&entity.id) else {
        return false;
    };
    evidence_ids.iter().any(|evidence_id| {
        snapshot
            .sources_by_id
            .get(evidence_id)
            .is_some_and(|source| is_corroborating_provenance(source.provenance))
            || snapshot
                .findings_by_id
                .get(evidence_id)
                .is_some_and(|finding| is_corroborating_provenance(finding.provenance))
    })
}

fn relationship_has_corroborating_evidence(
    snapshot: &HealthSnapshot<'_>,
    relationship: &Relationship,
) -> bool {
    if is_corroborating_provenance(relationship.provenance) && !relationship.source_ids.is_empty() {
        return true;
    }
    relationship.source_ids.iter().any(|source_id| {
        snapshot
            .sources_by_id
            .get(source_id)
            .is_some_and(|source| is_corroborating_provenance(source.provenance))
    })
}

fn is_ai_only_entity(snapshot: &HealthSnapshot<'_>, entity: &Entity) -> bool {
    entity.provenance == Provenance::Agent && !entity_has_corroborating_evidence(snapshot, entity)
}

fn is_ai_only_relationship(snapshot: &HealthSnapshot<'_>, relationship: &Relationship) -> bool {
    relationship.provenance == Provenance::Agent
        && !relationship_has_corroborating_evidence(snapshot, relationship)
}

fn collect_findings(
    snapshot: &HealthSnapshot<'_>,
    spec: &HealthStudioSpec,
    reference_time: Timestamp,
) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    findings.extend(ai_only_findings(snapshot));
    findings.extend(corroboration_findings(snapshot));
    findings.extend(conflict_findings(snapshot));
    findings.extend(topology_findings(snapshot));
    findings.extend(freshness_findings(snapshot, spec, reference_time));
    findings.extend(nato_findings(snapshot));
    findings.extend(hypothesis_findings(snapshot));
    findings
}

fn ai_only_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    for entity in &snapshot.entities {
        if !is_ai_only_entity(snapshot, entity) {
            continue;
        }
        let degree = snapshot.degree_of(entity.id);
        let severity = if degree >= HEALTH_AI_CRITICAL_DEGREE {
            HealthSeverity::Critical
        } else {
            HealthSeverity::High
        };
        findings.push(HealthFinding {
            id: format!("provenance:entity:{}", entity.id),
            category: HealthCategory::Provenance,
            severity,
            title: format!("AI-only entity {}", entity.display_name()),
            summary: format!(
                "Entity {} is backed solely by AI provenance with no corroborating COL/EXT/ANL evidence (degree {degree}).",
                entity.display_name()
            ),
            subject_kind: HealthSubjectKind::Entity,
            subject_id: entity.id.to_string(),
            subject_label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            provenance_badge: entity.provenance.badge().to_string(),
            remediation_hint: "Open Lineage and attach collected or analyst evidence before treating this node as fact.".to_string(),
            recommended_studio: HealthRecommendedStudio::Lineage,
        });
    }
    for relationship in &snapshot.relationships {
        if !is_ai_only_relationship(snapshot, relationship) {
            continue;
        }
        let degree = snapshot
            .degree_of(relationship.from_id)
            .max(snapshot.degree_of(relationship.to_id));
        let severity = if degree >= HEALTH_AI_CRITICAL_DEGREE {
            HealthSeverity::Critical
        } else {
            HealthSeverity::High
        };
        findings.push(HealthFinding {
            id: format!("provenance:relationship:{}", relationship.id),
            category: HealthCategory::Provenance,
            severity,
            title: format!("AI-only relationship {}", relationship.kind),
            summary: format!(
                "Relationship {} is backed solely by AI provenance with no corroborating COL/EXT/ANL evidence.",
                relationship.kind
            ),
            subject_kind: HealthSubjectKind::Relationship,
            subject_id: relationship.id.to_string(),
            subject_label: relationship.kind.clone(),
            provenance: relationship.provenance.as_str().to_string(),
            provenance_badge: relationship.provenance.badge().to_string(),
            remediation_hint: "Inspect the link in Graph and corroborate it with collected evidence in Lineage.".to_string(),
            recommended_studio: HealthRecommendedStudio::Lineage,
        });
    }
    findings
}

fn corroboration_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    for entity in &snapshot.entities {
        if !snapshot.is_hub(entity.id) {
            continue;
        }
        let evidence_count = snapshot.evidence_count(entity.id);
        let (severity, title, summary) = if evidence_count == 0 {
            (
                HealthSeverity::High,
                format!("Uncorroborated hub {}", entity.display_name()),
                format!(
                    "Hub entity {} has degree {} and 0 linked evidence items.",
                    entity.display_name(),
                    snapshot.degree_of(entity.id)
                ),
            )
        } else if evidence_count == 1 {
            (
                HealthSeverity::Medium,
                format!("Thinly corroborated hub {}", entity.display_name()),
                format!(
                    "Hub entity {} has degree {} and only 1 linked evidence item.",
                    entity.display_name(),
                    snapshot.degree_of(entity.id)
                ),
            )
        } else {
            continue;
        };
        findings.push(HealthFinding {
            id: format!("corroboration:entity:{}", entity.id),
            category: HealthCategory::Corroboration,
            severity,
            title,
            summary,
            subject_kind: HealthSubjectKind::Entity,
            subject_id: entity.id.to_string(),
            subject_label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            provenance_badge: entity.provenance.badge().to_string(),
            remediation_hint:
                "Open Dossier 360 and attach additional independent evidence to this hub."
                    .to_string(),
            recommended_studio: HealthRecommendedStudio::Dossier360,
        });
    }
    findings
}

fn conflict_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    for entity in &snapshot.entities {
        let conflicts = detect_property_conflicts(&snapshot.data.property_assertions, &[entity.id]);
        if conflicts.is_empty() {
            continue;
        }
        let conflicting_col = conflicts.iter().any(|conflict| {
            let collected_sources: BTreeSet<Uuid> = conflict
                .assertions
                .iter()
                .filter(|assertion| assertion.provenance == Provenance::Collected)
                .filter_map(|assertion| assertion.source_id)
                .collect();
            collected_sources.len() >= 2
        });
        let severity = if conflicts.len() >= 2 || conflicting_col {
            HealthSeverity::High
        } else {
            HealthSeverity::Medium
        };
        let keys: Vec<&str> = conflicts
            .iter()
            .map(|conflict| conflict.key.as_str())
            .collect();
        findings.push(HealthFinding {
            id: format!("conflicts:entity:{}", entity.id),
            category: HealthCategory::Conflicts,
            severity,
            title: format!("Unresolved property conflicts on {}", entity.display_name()),
            summary: format!(
                "Entity {} has {} conflicting property key(s): {}.",
                entity.display_name(),
                conflicts.len(),
                keys.join(", ")
            ),
            subject_kind: HealthSubjectKind::Entity,
            subject_id: entity.id.to_string(),
            subject_label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            provenance_badge: entity.provenance.badge().to_string(),
            remediation_hint:
                "Open Resolution and reconcile the conflicting assertions with a rationale."
                    .to_string(),
            recommended_studio: HealthRecommendedStudio::Resolution,
        });
    }
    findings
}

fn topology_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    for entity in &snapshot.entities {
        if snapshot.degree_of(entity.id) != 0 {
            continue;
        }
        let evidence_count = snapshot.evidence_count(entity.id);
        let severity = if evidence_count == 0 {
            HealthSeverity::Medium
        } else {
            HealthSeverity::Low
        };
        findings.push(HealthFinding {
            id: format!("topology:entity:{}", entity.id),
            category: HealthCategory::Topology,
            severity,
            title: format!("Isolated entity {}", entity.display_name()),
            summary: format!(
                "Entity {} has 0 visible relationships{}.",
                entity.display_name(),
                if evidence_count == 0 {
                    " and 0 linked evidence items"
                } else {
                    ""
                }
            ),
            subject_kind: HealthSubjectKind::Entity,
            subject_id: entity.id.to_string(),
            subject_label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            provenance_badge: entity.provenance.badge().to_string(),
            remediation_hint:
                "Open Graph and connect this entity or confirm it is intentionally standalone."
                    .to_string(),
            recommended_studio: HealthRecommendedStudio::Graph,
        });
    }
    findings
}

fn freshness_findings(
    snapshot: &HealthSnapshot<'_>,
    spec: &HealthStudioSpec,
    reference_time: Timestamp,
) -> Vec<HealthFinding> {
    let threshold = Duration::days(spec.stale_days);
    let mut findings = Vec::new();
    for source in &snapshot.sources {
        let observed_at = source_observed_at(source);
        if reference_time.signed_duration_since(observed_at) <= threshold {
            continue;
        }
        let newer = source_has_newer_corroboration(snapshot, source, reference_time, threshold);
        findings.push(stale_finding(
            format!("freshness:source:{}", source.id),
            source.id.to_string(),
            source.title.clone(),
            source.provenance,
            observed_at,
            spec.stale_days,
            newer,
        ));
    }
    for finding in &snapshot.findings {
        if reference_time.signed_duration_since(finding.created_at) <= threshold {
            continue;
        }
        let newer = finding_has_newer_corroboration(snapshot, finding, reference_time, threshold);
        findings.push(stale_finding(
            format!("freshness:finding:{}", finding.id),
            finding.id.to_string(),
            finding.title.clone(),
            finding.provenance,
            finding.created_at,
            spec.stale_days,
            newer,
        ));
    }
    findings
}

fn stale_finding(
    id: String,
    subject_id: String,
    label: String,
    provenance: Provenance,
    observed_at: Timestamp,
    stale_days: i64,
    newer: bool,
) -> HealthFinding {
    let severity = if newer {
        HealthSeverity::Low
    } else {
        HealthSeverity::Medium
    };
    HealthFinding {
        id,
        category: HealthCategory::Freshness,
        severity,
        title: format!("Stale evidence {label}"),
        summary: format!(
            "Evidence {label} was last observed at {} and is older than {stale_days} days{}.",
            observed_at.to_rfc3339(),
            if newer {
                "; newer corroborating evidence exists"
            } else {
                ""
            }
        ),
        subject_kind: HealthSubjectKind::Evidence,
        subject_id,
        subject_label: label,
        provenance: provenance.as_str().to_string(),
        provenance_badge: provenance.badge().to_string(),
        remediation_hint:
            "Re-collect or attach newer corroborating evidence before relying on this item."
                .to_string(),
        recommended_studio: HealthRecommendedStudio::Evidence,
    }
}

fn source_observed_at(source: &Source) -> Timestamp {
    match source.last_seen_at {
        Some(seen) if seen > source.retrieved_at => seen,
        _ => source.retrieved_at,
    }
}

fn source_has_newer_corroboration(
    snapshot: &HealthSnapshot<'_>,
    source: &Source,
    reference_time: Timestamp,
    threshold: Duration,
) -> bool {
    snapshot.entities.iter().any(|entity| {
        snapshot
            .entity_source_ids
            .get(&entity.id)
            .is_some_and(|ids| ids.contains(&source.id))
            && entity_has_newer_evidence(snapshot, entity.id, source.id, reference_time, threshold)
    })
}

fn finding_has_newer_corroboration(
    snapshot: &HealthSnapshot<'_>,
    finding: &Finding,
    reference_time: Timestamp,
    threshold: Duration,
) -> bool {
    snapshot.entities.iter().any(|entity| {
        snapshot
            .entity_evidence
            .get(&entity.id)
            .is_some_and(|ids| ids.contains(&finding.id))
            && entity_has_newer_evidence(snapshot, entity.id, finding.id, reference_time, threshold)
    })
}

fn entity_has_newer_evidence(
    snapshot: &HealthSnapshot<'_>,
    entity_id: Uuid,
    stale_id: Uuid,
    reference_time: Timestamp,
    threshold: Duration,
) -> bool {
    let Some(evidence_ids) = snapshot.entity_evidence.get(&entity_id) else {
        return false;
    };
    evidence_ids.iter().any(|evidence_id| {
        if *evidence_id == stale_id {
            return false;
        }
        evidence_observed_at(snapshot, *evidence_id).is_some_and(|observed_at| {
            reference_time.signed_duration_since(observed_at) <= threshold
        })
    })
}

fn evidence_observed_at(snapshot: &HealthSnapshot<'_>, evidence_id: Uuid) -> Option<Timestamp> {
    if let Some(source) = snapshot.sources_by_id.get(&evidence_id) {
        return Some(source_observed_at(source));
    }
    snapshot
        .findings_by_id
        .get(&evidence_id)
        .map(|finding| finding.created_at)
}

fn nato_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    for source in &snapshot.sources {
        if !is_weak_or_unrated(source.admiralty) {
            continue;
        }
        let hub = evidence_supports_hub(snapshot, source.id);
        findings.push(nato_finding(
            format!("nato_grading:source:{}", source.id),
            source.id.to_string(),
            source.title.clone(),
            source.provenance,
            source.admiralty,
            hub,
        ));
    }
    for finding in &snapshot.findings {
        if !is_weak_or_unrated(finding.admiralty) {
            continue;
        }
        let hub = evidence_supports_hub(snapshot, finding.id);
        findings.push(nato_finding(
            format!("nato_grading:finding:{}", finding.id),
            finding.id.to_string(),
            finding.title.clone(),
            finding.provenance,
            finding.admiralty,
            hub,
        ));
    }
    findings
}

fn nato_finding(
    id: String,
    subject_id: String,
    label: String,
    provenance: Provenance,
    admiralty: Option<AdmiraltyRating>,
    hub: bool,
) -> HealthFinding {
    let severity = if hub {
        HealthSeverity::High
    } else {
        HealthSeverity::Medium
    };
    let grade = admiralty
        .map(|rating| rating.as_str().to_string())
        .unwrap_or_else(|| "ungraded".to_string());
    HealthFinding {
        id,
        category: HealthCategory::NatoGrading,
        severity,
        title: format!("Weak or unrated NATO grade on {label}"),
        summary: format!(
            "Evidence {label} is {grade}{}.",
            if hub {
                " and supports a hub entity"
            } else {
                ""
            }
        ),
        subject_kind: HealthSubjectKind::Evidence,
        subject_id,
        subject_label: label,
        provenance: provenance.as_str().to_string(),
        provenance_badge: provenance.badge().to_string(),
        remediation_hint: "Open Lineage and assign a NATO Admiralty reliability/credibility grade."
            .to_string(),
        recommended_studio: HealthRecommendedStudio::Lineage,
    }
}

fn is_weak_or_unrated(admiralty: Option<AdmiraltyRating>) -> bool {
    match admiralty {
        None => true,
        Some(rating) => {
            matches!(
                rating.reliability,
                SourceReliability::E | SourceReliability::F
            ) || matches!(
                rating.credibility,
                InfoCredibility::Five | InfoCredibility::Six
            )
        }
    }
}

fn evidence_supports_hub(snapshot: &HealthSnapshot<'_>, evidence_id: Uuid) -> bool {
    snapshot.entities.iter().any(|entity| {
        snapshot.is_hub(entity.id)
            && snapshot
                .entity_evidence
                .get(&entity.id)
                .is_some_and(|ids| ids.contains(&evidence_id))
    })
}

fn hypothesis_findings(snapshot: &HealthSnapshot<'_>) -> Vec<HealthFinding> {
    let mut findings = Vec::new();
    let assessed: HashSet<Uuid> = snapshot
        .data
        .hypothesis_evidence
        .iter()
        .map(|row| row.hypothesis_id)
        .collect();
    for hypothesis in &snapshot.hypotheses {
        if !is_active_hypothesis(hypothesis) {
            continue;
        }
        if assessed.contains(&hypothesis.id) {
            continue;
        }
        findings.push(HealthFinding {
            id: format!("hypotheses:hypothesis:{}", hypothesis.id),
            category: HealthCategory::Hypotheses,
            severity: HealthSeverity::Medium,
            title: format!(
                "Hypothesis {} has no evidence assessments",
                hypothesis.title
            ),
            summary: format!(
                "Active ACH hypothesis {} has 0 linked evidence assessments.",
                hypothesis.title
            ),
            subject_kind: HealthSubjectKind::Hypothesis,
            subject_id: hypothesis.id.to_string(),
            subject_label: hypothesis.title.clone(),
            provenance: hypothesis.provenance.as_str().to_string(),
            provenance_badge: hypothesis.provenance.badge().to_string(),
            remediation_hint: "Open ACH Studio and score supporting or refuting evidence."
                .to_string(),
            recommended_studio: HealthRecommendedStudio::Ach,
        });
    }
    let has_material = !snapshot.entities.is_empty()
        || !snapshot.sources.is_empty()
        || !snapshot.findings.is_empty();
    if has_material && snapshot.hypotheses.is_empty() {
        findings.push(HealthFinding {
            id: format!(
                "hypotheses:investigation:{}",
                snapshot.data.investigation.id
            ),
            category: HealthCategory::Hypotheses,
            severity: HealthSeverity::Low,
            title: "Investigation has no ACH hypotheses".to_string(),
            summary: "Visible entities or evidence exist, but the investigation has 0 hypotheses."
                .to_string(),
            subject_kind: HealthSubjectKind::Investigation,
            subject_id: snapshot.data.investigation.id.to_string(),
            subject_label: snapshot.data.investigation.name.clone(),
            provenance: Provenance::Analytical.as_str().to_string(),
            provenance_badge: Provenance::Analytical.badge().to_string(),
            remediation_hint: "Open ACH Studio and seed competing hypotheses for the visible case."
                .to_string(),
            recommended_studio: HealthRecommendedStudio::Ach,
        });
    }
    findings
}

fn is_active_hypothesis(hypothesis: &Hypothesis) -> bool {
    matches!(
        hypothesis.status,
        HypothesisStatus::Open | HypothesisStatus::Supported
    )
}

fn sort_findings(findings: &mut [HealthFinding]) {
    findings.sort_by_key(|finding| {
        (
            finding.severity.rank_desc(),
            finding.category.as_str().to_string(),
            finding.id.clone(),
        )
    });
}

fn filter_findings(findings: Vec<HealthFinding>, spec: &HealthStudioSpec) -> Vec<HealthFinding> {
    findings
        .into_iter()
        .filter(|finding| {
            (spec.severities.is_empty() || spec.severities.contains(&finding.severity))
                && (spec.categories.is_empty() || spec.categories.contains(&finding.category))
        })
        .collect()
}

fn build_counts(snapshot: &HealthSnapshot<'_>, findings: &[HealthFinding]) -> HealthCounts {
    let mut counts = HealthCounts {
        total_findings: findings.len(),
        visible_entities: snapshot.entities.len(),
        visible_relationships: snapshot.relationships.len(),
        visible_evidence: snapshot.sources.len() + snapshot.findings.len(),
        visible_hypotheses: snapshot.hypotheses.len(),
        ..HealthCounts::default()
    };
    for finding in findings {
        match finding.severity {
            HealthSeverity::Critical => counts.critical += 1,
            HealthSeverity::High => counts.high += 1,
            HealthSeverity::Medium => counts.medium += 1,
            HealthSeverity::Low => counts.low += 1,
        }
    }
    let corroborated = snapshot
        .entities
        .iter()
        .filter(|entity| snapshot.evidence_count(entity.id) >= 2)
        .count();
    let ai_only = snapshot
        .entities
        .iter()
        .filter(|entity| is_ai_only_entity(snapshot, entity))
        .count();
    let graded = snapshot
        .sources
        .iter()
        .filter(|source| source.admiralty.is_some())
        .count()
        + snapshot
            .findings
            .iter()
            .filter(|finding| finding.admiralty.is_some())
            .count();
    counts.corroborated_entity_ratio = ratio(corroborated, snapshot.entities.len());
    counts.nato_graded_evidence_ratio = ratio(graded, counts.visible_evidence);
    counts.ai_only_entity_ratio = ratio(ai_only, snapshot.entities.len());
    counts
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn build_dimensions(findings: &[HealthFinding]) -> Vec<HealthDimensionScore> {
    HealthCategory::ALL
        .into_iter()
        .map(|category| {
            let category_findings: Vec<&HealthFinding> = findings
                .iter()
                .filter(|finding| finding.category == category)
                .collect();
            let penalty: u32 = category_findings
                .iter()
                .map(|finding| finding.severity.penalty())
                .sum();
            let score = 100u8.saturating_sub(penalty.min(100) as u8);
            HealthDimensionScore {
                category,
                score,
                status: HealthDimensionStatus::from_score(score),
                finding_count: category_findings.len(),
                weight: category.weight(),
            }
        })
        .collect()
}

fn weighted_overall(dimensions: &[HealthDimensionScore]) -> u8 {
    let weighted: u32 = dimensions
        .iter()
        .map(|dimension| u32::from(dimension.score) * dimension.weight)
        .sum();
    let total_weight: u32 = dimensions.iter().map(|dimension| dimension.weight).sum();
    if total_weight == 0 {
        return 100;
    }
    ((weighted + total_weight / 2) / total_weight).min(100) as u8
}

fn letter_grade(score: u8) -> &'static str {
    if score >= 90 {
        "A"
    } else if score >= 75 {
        "B"
    } else if score >= 60 {
        "C"
    } else if score >= 40 {
        "D"
    } else {
        "F"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::admiralty::AdmiraltyRating;
    use crate::model::assertion::PropertyAssertion;
    use crate::model::common::{Confidence, Fields};
    use crate::model::entity::EntityKind;
    use crate::model::hypothesis::{
        EvidenceKind, EvidenceStance, EvidenceWeight, HypothesisEvidence,
    };
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::SourceKind;
    use chrono::TimeZone;

    fn stamp(day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(2024, 1, day, 0, 0, 0)
            .single()
            .unwrap_or_else(|| {
                Utc.timestamp_opt(0, 0)
                    .single()
                    .unwrap_or(DateTime::<Utc>::MIN_UTC)
            })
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
        retrieved_at: Timestamp,
        provenance: Provenance,
        admiralty: Option<&str>,
    ) -> Source {
        Source {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            seq: seq as i64,
            kind: SourceKind::Dns,
            title: format!("source-{seq}"),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: "observed".into(),
            fields: Fields::new(),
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
        created_at: Timestamp,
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
            created_at,
            updated_at: created_at,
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
        source_id: Option<Uuid>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(400 + seq),
            investigation_id: data.investigation.id,
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::High,
            source_id,
            asserted_by: "analyst".into(),
            asserted_at: stamp(3),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "health-case", Marking::TlpGreen);
        data.sources.push(source(
            &data,
            10,
            stamp(1),
            Provenance::Collected,
            Some("B2"),
        ));
        data.sources.push(source(
            &data,
            11,
            stamp(2),
            Provenance::Collected,
            Some("A1"),
        ));
        data.sources
            .push(source(&data, 12, stamp(1), Provenance::Agent, None));
        let hub = entity(
            &data,
            1,
            "hub.example",
            Provenance::Collected,
            None,
            vec![Uuid::from_u128(10)],
            stamp(1),
        );
        let leaf = entity(
            &data,
            2,
            "leaf.example",
            Provenance::Collected,
            None,
            vec![Uuid::from_u128(11)],
            stamp(1),
        );
        let other = entity(
            &data,
            3,
            "other.example",
            Provenance::Collected,
            None,
            vec![Uuid::from_u128(11)],
            stamp(1),
        );
        let ai = entity(
            &data,
            4,
            "ai-only.example",
            Provenance::Agent,
            None,
            vec![Uuid::from_u128(12)],
            stamp(2),
        );
        let orphan = entity(
            &data,
            5,
            "orphan.example",
            Provenance::Analyst,
            None,
            Vec::new(),
            stamp(2),
        );
        let red = entity(
            &data,
            6,
            "secret-red.example",
            Provenance::Collected,
            Some("tlp:red"),
            vec![Uuid::from_u128(10)],
            stamp(2),
        );
        data.relationships.push(relate(
            &data,
            1,
            hub.id,
            leaf.id,
            Provenance::Collected,
            vec![Uuid::from_u128(10)],
        ));
        data.relationships.push(relate(
            &data,
            2,
            hub.id,
            other.id,
            Provenance::Collected,
            vec![Uuid::from_u128(11)],
        ));
        data.relationships.push(relate(
            &data,
            3,
            hub.id,
            ai.id,
            Provenance::Agent,
            Vec::new(),
        ));
        data.relationships.push(relate(
            &data,
            4,
            hub.id,
            red.id,
            Provenance::Collected,
            vec![Uuid::from_u128(10)],
        ));
        data.entities.extend([hub, leaf, other, ai, orphan, red]);
        data.property_assertions.push(assertion(
            &data,
            1,
            Uuid::from_u128(101),
            "owner",
            "alice",
            Provenance::Collected,
            Some(Uuid::from_u128(10)),
        ));
        data.property_assertions.push(assertion(
            &data,
            2,
            Uuid::from_u128(101),
            "owner",
            "bob",
            Provenance::Collected,
            Some(Uuid::from_u128(11)),
        ));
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
            marking: Marking::Unmarked,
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
            marking: Marking::Unmarked,
            provenance: Provenance::Analyst,
            created_at: stamp(3),
            updated_at: stamp(3),
        });
        data
    }

    fn default_spec() -> HealthStudioSpec {
        HealthStudioSpec::default()
    }

    #[test]
    fn health_studio_is_deterministic_and_scores_visible_records() {
        let data = seeded_case();
        let first = build_health_studio(&data, &default_spec(), reference()).expect("health");
        let second = build_health_studio(&data, &default_spec(), reference()).expect("health");
        assert_eq!(first, second);
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
        assert_eq!(first.dimensions.len(), 7);
        assert!(first.scorecard.counts.visible_entities >= 5);
        assert!(
            first
                .scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::Provenance
                    && finding.provenance_badge == "AI")
        );
        assert!(
            first
                .scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::Conflicts)
        );
        assert!(
            first
                .scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::Topology
                    && finding.subject_label == "orphan.example")
        );
        assert!(
            first
                .scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::Hypotheses)
        );
        let ids: Vec<&str> = first
            .scorecard
            .findings
            .iter()
            .map(|finding| finding.id.as_str())
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(first.scorecard.counts.total_findings, ids.len());
        assert!(first.scorecard.overall_score <= 100);
        assert!(matches!(
            first.scorecard.grade.as_str(),
            "A" | "B" | "C" | "D" | "F"
        ));
    }

    #[test]
    fn tlp_redacts_before_scoring_and_hides_red_labels() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let view = build_health_studio(&data, &spec, reference()).expect("redacted");
        let json = health_studio_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(106).to_string()));
        assert_eq!(
            view.scorecard.counts.visible_entities,
            data.entities
                .iter()
                .filter(|entity| entity.value != "secret-red.example")
                .count()
        );
    }

    #[test]
    fn investigation_above_ceiling_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = build_health_studio(&data, &spec, reference()).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn stale_days_and_filters_are_validated() {
        let request = HealthStudioRequest {
            stale_days: Some("0".into()),
            ..HealthStudioRequest::default()
        };
        let error = validate_health_studio_spec(&request, None, None).expect_err("stale");
        assert!(!error.is_not_found());
        let request = HealthStudioRequest {
            severity: Some("urgent".into()),
            ..HealthStudioRequest::default()
        };
        let error = validate_health_studio_spec(&request, None, None).expect_err("severity");
        assert!(error.to_string().contains("unknown severity"));
        let request = HealthStudioRequest {
            category: Some("weather".into()),
            ..HealthStudioRequest::default()
        };
        let error = validate_health_studio_spec(&request, None, None).expect_err("category");
        assert!(error.to_string().contains("unknown category"));
    }

    #[test]
    fn severity_filter_keeps_scorecard_counts_and_trims_findings() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.severities = vec![HealthSeverity::High];
        let view = build_health_studio(&data, &spec, reference()).expect("filtered");
        assert!(view.scorecard.counts.total_findings >= view.scorecard.findings.len());
        assert!(
            view.scorecard
                .findings
                .iter()
                .all(|finding| finding.severity == HealthSeverity::High)
        );
    }

    #[test]
    fn known_at_hides_later_records_from_scores() {
        let mut data = seeded_case();
        data.entities.push(entity(
            &data,
            7,
            "later.example",
            Provenance::Collected,
            None,
            Vec::new(),
            stamp(10),
        ));
        let mut spec = default_spec();
        spec.known_at = Some(stamp(3));
        let view = build_health_studio(&data, &spec, reference()).expect("known_at");
        let json = health_studio_json_for_leak_check(&view);
        assert!(!json.contains("later.example"));
    }

    #[test]
    fn empty_investigation_scores_perfect() {
        let data = empty_case(2, "empty", Marking::Unmarked);
        let view = build_health_studio(&data, &default_spec(), reference()).expect("empty");
        assert_eq!(view.scorecard.overall_score, 100);
        assert_eq!(view.scorecard.grade, "A");
        assert!(view.scorecard.findings.is_empty());
    }

    #[test]
    fn nato_and_freshness_use_explicit_reference_time() {
        let mut data = empty_case(3, "stale", Marking::Unmarked);
        data.sources
            .push(source(&data, 10, stamp(1), Provenance::Collected, None));
        data.entities.push(entity(
            &data,
            1,
            "solo.example",
            Provenance::Collected,
            None,
            vec![Uuid::from_u128(10)],
            stamp(1),
        ));
        let mut spec = default_spec();
        spec.stale_days = 7;
        let view = build_health_studio(&data, &spec, stamp(20)).expect("stale");
        assert!(
            view.scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::Freshness)
        );
        assert!(
            view.scorecard
                .findings
                .iter()
                .any(|finding| finding.category == HealthCategory::NatoGrading)
        );
        let fresh = build_health_studio(&data, &spec, stamp(2)).expect("fresh");
        assert!(
            fresh
                .scorecard
                .findings
                .iter()
                .all(|finding| finding.category != HealthCategory::Freshness)
        );
    }

    #[test]
    fn assessed_hypothesis_is_not_a_coverage_gap() {
        let mut data = seeded_case();
        data.hypothesis_evidence.push(HypothesisEvidence {
            id: Uuid::from_u128(700),
            investigation_id: data.investigation.id,
            hypothesis_id: Uuid::from_u128(600),
            evidence_kind: EvidenceKind::Finding,
            evidence_id: Uuid::from_u128(500),
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::Medium,
            rationale: String::new(),
            provenance: Provenance::Analyst,
            created_at: stamp(4),
        });
        let view = build_health_studio(&data, &default_spec(), reference()).expect("assessed");
        assert!(
            view.scorecard
                .findings
                .iter()
                .all(|finding| finding.id
                    != format!("hypotheses:hypothesis:{}", Uuid::from_u128(600)))
        );
    }
}
