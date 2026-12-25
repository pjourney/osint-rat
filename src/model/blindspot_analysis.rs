//! Adversarial Red-Team Coverage & Blind-Spot Analysis Studio.
//!
//! Pure view assembly: no SQLite, no network I/O, no collector execution.
//! Callers load [`InvestigationData`]. This module applies marking-ceiling
//! [`redact_investigation`] **before** any blind-spot detection, collector
//! coverage cell, single-source ratio, AI-reliance metric, or resilience score
//! so above-ceiling records never leak.
//!
//! Findings are advisory only. The engine never mutates case data and never
//! relabels `AI` provenance as `COL`. Staleness is anchored to `as_of` when
//! provided, otherwise to the latest redacted timestamp in the investigation.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::Duration;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::finding::Finding;
use super::hypothesis::{EvidenceStance, Hypothesis, HypothesisStatus};
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::Relationship;
use super::source::{Source, SourceKind};
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for `stale_days`.
pub const MIN_BLINDSPOT_STALE_DAYS: i64 = 1;
/// Inclusive upper bound for `stale_days`.
pub const MAX_BLINDSPOT_STALE_DAYS: i64 = 3650;
/// Default stale threshold when `stale_days` is omitted.
pub const DEFAULT_BLINDSPOT_STALE_DAYS: i64 = 90;
/// Inclusive lower bound for returned blind-spot rows.
pub const MIN_BLINDSPOT_LIMIT: usize = 1;
/// Inclusive upper bound for returned blind-spot rows.
pub const MAX_BLINDSPOT_LIMIT: usize = 200;
/// Default blind-spot row cap.
pub const DEFAULT_BLINDSPOT_LIMIT: usize = 100;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const PENALTY_CRITICAL: u32 = 18;
const PENALTY_HIGH: u32 = 10;
const PENALTY_MEDIUM: u32 = 5;
const PENALTY_LOW: u32 = 2;
const SCORE_CRITICAL: u8 = 95;
const SCORE_HIGH: u8 = 80;
const SCORE_MEDIUM: u8 = 55;
const SCORE_LOW: u8 = 30;

/// Blind-spot detector category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindSpotCategory {
    SingleSource,
    AiReliance,
    CollectorGap,
    TemporalGap,
    GraphIsolation,
    HypothesisGap,
}

impl BlindSpotCategory {
    pub const ALL: [BlindSpotCategory; 6] = [
        Self::SingleSource,
        Self::AiReliance,
        Self::CollectorGap,
        Self::TemporalGap,
        Self::GraphIsolation,
        Self::HypothesisGap,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleSource => "single_source",
            Self::AiReliance => "ai_reliance",
            Self::CollectorGap => "collector_gap",
            Self::TemporalGap => "temporal_gap",
            Self::GraphIsolation => "graph_isolation",
            Self::HypothesisGap => "hypothesis_gap",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "single_source" => Some(Self::SingleSource),
            "ai_reliance" => Some(Self::AiReliance),
            "collector_gap" => Some(Self::CollectorGap),
            "temporal_gap" => Some(Self::TemporalGap),
            "graph_isolation" => Some(Self::GraphIsolation),
            "hypothesis_gap" => Some(Self::HypothesisGap),
            _ => None,
        }
    }
}

/// Finding severity. Sort rank is descending (`critical` first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindSpotSeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl BlindSpotSeverity {
    pub const ALL: [BlindSpotSeverity; 4] = [Self::Critical, Self::High, Self::Medium, Self::Low];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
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

    fn score(self) -> u8 {
        match self {
            Self::Critical => SCORE_CRITICAL,
            Self::High => SCORE_HIGH,
            Self::Medium => SCORE_MEDIUM,
            Self::Low => SCORE_LOW,
        }
    }
}

/// Analytical resilience posture derived from the 0–100 scorecard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindSpotPosture {
    Resilient,
    Watch,
    Fragile,
    Critical,
}

impl BlindSpotPosture {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resilient => "resilient",
            Self::Watch => "watch",
            Self::Fragile => "fragile",
            Self::Critical => "critical",
        }
    }

    fn from_score(score: u8, critical_findings: usize) -> Self {
        if score < 40 || critical_findings >= 3 {
            Self::Critical
        } else if score < 60 {
            Self::Fragile
        } else if score < 80 || critical_findings > 0 {
            Self::Watch
        } else {
            Self::Resilient
        }
    }
}

/// One-click remediation destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindSpotTargetStudio {
    Playbooks,
    Collectors,
    Ach,
    EvidenceVault,
    Assertions,
    Dossier360,
    ReleaseGate,
}

impl BlindSpotTargetStudio {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playbooks => "playbooks",
            Self::Collectors => "collectors",
            Self::Ach => "ach",
            Self::EvidenceVault => "evidenceVault",
            Self::Assertions => "assertionConflicts",
            Self::Dossier360 => "dossier360",
            Self::ReleaseGate => "releaseReadiness",
        }
    }
}

/// Unvalidated query parameters for `GET …/blindspots/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct BlindSpotStudioRequest {
    #[serde(default)]
    pub categories: Option<String>,
    #[serde(default)]
    pub severities: Option<String>,
    #[serde(default)]
    pub stale_days: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

/// Validated blind-spot studio specification.
#[derive(Clone, Debug, PartialEq)]
pub struct BlindSpotStudioSpec {
    pub categories: Vec<BlindSpotCategory>,
    pub severities: Vec<BlindSpotSeverity>,
    pub stale_days: i64,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub marking_ceiling: Option<Marking>,
    pub limit: usize,
}

impl Default for BlindSpotStudioSpec {
    fn default() -> Self {
        Self {
            categories: Vec::new(),
            severities: Vec::new(),
            stale_days: DEFAULT_BLINDSPOT_STALE_DAYS,
            as_of: None,
            known_at: None,
            marking_ceiling: None,
            limit: DEFAULT_BLINDSPOT_LIMIT,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlindSpotStudioError {
    BadRequest(String),
    NotFound(String),
}

impl BlindSpotStudioError {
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

impl std::fmt::Display for BlindSpotStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for BlindSpotStudioError {}

/// Provenance mix. `AI` is never relabelled as `COL`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindSpotProvenanceMix {
    pub collected: usize,
    pub external: usize,
    pub analyst: usize,
    pub analytical: usize,
    pub agent: usize,
}

impl BlindSpotProvenanceMix {
    fn add(&mut self, provenance: Provenance) {
        match provenance {
            Provenance::Collected => self.collected += 1,
            Provenance::External => self.external += 1,
            Provenance::Analyst => self.analyst += 1,
            Provenance::Analytical => self.analytical += 1,
            Provenance::Agent => self.agent += 1,
        }
    }

    fn corroborating(&self) -> usize {
        self.collected + self.external + self.analyst + self.analytical
    }

    fn total(&self) -> usize {
        self.corroborating() + self.agent
    }

    fn predominantly_ai(&self) -> bool {
        (self.agent > 0 && self.corroborating() == 0)
            || (self.agent > self.corroborating() && self.total() > 0)
    }
}

/// One deterministic red-team finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindSpotFinding {
    pub finding_id: String,
    pub category: BlindSpotCategory,
    pub severity: BlindSpotSeverity,
    pub score: u8,
    pub title: String,
    pub explanation: String,
    pub remediation: String,
    pub target_studio: BlindSpotTargetStudio,
    pub entity_ids: Vec<Uuid>,
    pub evidence_ids: Vec<Uuid>,
    pub provenance_mix: BlindSpotProvenanceMix,
}

/// Per-category 0–100 sub-score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindSpotCategoryScore {
    pub category: BlindSpotCategory,
    pub score: u8,
    pub finding_count: usize,
}

/// Finding totals by severity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindSpotSeverityCounts {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

/// Finding totals by category.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindSpotCategoryCounts {
    pub single_source: usize,
    pub ai_reliance: usize,
    pub collector_gap: usize,
    pub temporal_gap: usize,
    pub graph_isolation: usize,
    pub hypothesis_gap: usize,
}

/// One entity-kind × passive-collector coverage cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectorCoverageCell {
    pub entity_kind: String,
    pub collector: String,
    pub eligible_entities: usize,
    pub covered_entities: usize,
    pub coverage_pct: f64,
}

/// Full read-only blind-spot studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlindSpotStudioView {
    pub investigation_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub stale_days: i64,
    pub reference_time: Timestamp,
    pub categories: Vec<String>,
    pub severities: Vec<String>,
    pub limit: usize,
    pub resilience_score: u8,
    pub posture: BlindSpotPosture,
    pub category_scores: Vec<BlindSpotCategoryScore>,
    pub findings_by_severity: BlindSpotSeverityCounts,
    pub findings_by_category: BlindSpotCategoryCounts,
    pub collector_matrix: Vec<CollectorCoverageCell>,
    pub blind_spots: Vec<BlindSpotFinding>,
    pub truncated: bool,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_blindspot_studio_spec(
    request: &BlindSpotStudioRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<BlindSpotStudioSpec, BlindSpotStudioError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(BlindSpotStudioError::bad_request("known_at requires as_of"));
    }
    let categories = parse_category_filter(request.categories.as_deref())?;
    let severities = parse_severity_filter(request.severities.as_deref())?;
    let stale_days = parse_stale_days(request.stale_days.as_deref())?;
    let limit = parse_limit(request.limit.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling(ceiling_raw)?;
    Ok(BlindSpotStudioSpec {
        categories,
        severities,
        stale_days,
        as_of,
        known_at,
        marking_ceiling,
        limit,
    })
}

/// Builds the read-only blind-spot studio. Redacts before any detector runs.
pub fn build_blindspot_studio(
    data: &InvestigationData,
    spec: &BlindSpotStudioSpec,
) -> Result<BlindSpotStudioView, BlindSpotStudioError> {
    validate_built_spec(spec)?;
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(BlindSpotStudioError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let reference_time = resolve_reference_time(&visible, spec.as_of);
    let snapshot = BlindSpotSnapshot::assemble(&visible);
    let collector_matrix = build_collector_matrix(&snapshot);
    let mut findings = Vec::new();
    detect_single_source(&snapshot, &mut findings);
    detect_ai_reliance(&snapshot, &mut findings);
    detect_collector_gap(&snapshot, &mut findings);
    detect_temporal_gap(&snapshot, spec.stale_days, reference_time, &mut findings);
    detect_graph_isolation(&snapshot, &mut findings);
    detect_hypothesis_gap(&snapshot, &mut findings);
    sort_findings(&mut findings);
    let findings_by_severity = count_severities(&findings);
    let findings_by_category = count_categories(&findings);
    let category_scores = score_categories(&findings);
    let resilience_score = overall_score(&category_scores);
    let posture = BlindSpotPosture::from_score(resilience_score, findings_by_severity.critical);
    let mut filtered = filter_findings(findings, spec);
    let truncated = filtered.len() > spec.limit;
    filtered.truncate(spec.limit);
    let original_marking = data.investigation.marking;
    Ok(BlindSpotStudioView {
        investigation_id: data.investigation.id,
        case_name: visible.investigation.name.clone(),
        effective_marking: spec
            .marking_ceiling
            .map(|ceiling| effective_marking(original_marking, ceiling))
            .unwrap_or(original_marking),
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        stale_days: spec.stale_days,
        reference_time,
        categories: spec
            .categories
            .iter()
            .map(|category| category.as_str().to_string())
            .collect(),
        severities: spec
            .severities
            .iter()
            .map(|severity| severity.as_str().to_string())
            .collect(),
        limit: spec.limit,
        resilience_score,
        posture,
        category_scores,
        findings_by_severity,
        findings_by_category,
        collector_matrix,
        blind_spots: filtered,
        truncated,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a blind-spot payload to JSON for leak tests. Never panics.
pub fn blindspot_studio_json_for_leak_check(view: &BlindSpotStudioView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn validate_built_spec(spec: &BlindSpotStudioSpec) -> Result<(), BlindSpotStudioError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(BlindSpotStudioError::bad_request("known_at requires as_of"));
    }
    if !(MIN_BLINDSPOT_STALE_DAYS..=MAX_BLINDSPOT_STALE_DAYS).contains(&spec.stale_days) {
        return Err(BlindSpotStudioError::bad_request(format!(
            "stale_days must be in {MIN_BLINDSPOT_STALE_DAYS}..={MAX_BLINDSPOT_STALE_DAYS}"
        )));
    }
    if spec.limit < MIN_BLINDSPOT_LIMIT || spec.limit > MAX_BLINDSPOT_LIMIT {
        return Err(BlindSpotStudioError::bad_request(format!(
            "limit must be in {MIN_BLINDSPOT_LIMIT}..={MAX_BLINDSPOT_LIMIT}"
        )));
    }
    Ok(())
}

fn parse_stale_days(raw: Option<&str>) -> Result<i64, BlindSpotStudioError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_BLINDSPOT_STALE_DAYS);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_BLINDSPOT_STALE_DAYS);
    }
    let parsed: i64 = trimmed.parse().map_err(|_| {
        BlindSpotStudioError::bad_request(format!("invalid stale_days {trimmed:?}"))
    })?;
    if !(MIN_BLINDSPOT_STALE_DAYS..=MAX_BLINDSPOT_STALE_DAYS).contains(&parsed) {
        return Err(BlindSpotStudioError::bad_request(format!(
            "stale_days must be in {MIN_BLINDSPOT_STALE_DAYS}..={MAX_BLINDSPOT_STALE_DAYS}"
        )));
    }
    Ok(parsed)
}

fn parse_limit(raw: Option<&str>) -> Result<usize, BlindSpotStudioError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_BLINDSPOT_LIMIT);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_BLINDSPOT_LIMIT);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| BlindSpotStudioError::bad_request(format!("invalid limit {trimmed:?}")))?;
    if parsed < MIN_BLINDSPOT_LIMIT as i64 || parsed > MAX_BLINDSPOT_LIMIT as i64 {
        return Err(BlindSpotStudioError::bad_request(format!(
            "limit must be in {MIN_BLINDSPOT_LIMIT}..={MAX_BLINDSPOT_LIMIT}"
        )));
    }
    Ok(parsed as usize)
}

fn parse_category_filter(
    raw: Option<&str>,
) -> Result<Vec<BlindSpotCategory>, BlindSpotStudioError> {
    parse_csv_filter(raw, "categories", BlindSpotCategory::parse)
}

fn parse_severity_filter(
    raw: Option<&str>,
) -> Result<Vec<BlindSpotSeverity>, BlindSpotStudioError> {
    parse_csv_filter(raw, "severities", BlindSpotSeverity::parse)
}

fn parse_csv_filter<T: Ord>(
    raw: Option<&str>,
    name: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Vec<T>, BlindSpotStudioError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(parsed) = parse(trimmed) else {
            return Err(BlindSpotStudioError::bad_request(format!(
                "unknown {name} {trimmed:?}"
            )));
        };
        values.push(parsed);
    }
    values.sort();
    values.dedup();
    Ok(values)
}

fn parse_optional_ceiling(raw: Option<&str>) -> Result<Option<Marking>, BlindSpotStudioError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value).map(Some).map_err(|error| {
            BlindSpotStudioError::bad_request(format!("invalid marking_ceiling: {error}"))
        }),
    }
}

fn prepare_visible_data(data: &InvestigationData, spec: &BlindSpotStudioSpec) -> InvestigationData {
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
    data.events.retain(|event| event.created_at <= ceiling);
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

fn resolve_reference_time(data: &InvestigationData, as_of: Option<Timestamp>) -> Timestamp {
    if let Some(as_of) = as_of {
        return as_of;
    }
    latest_redacted_timestamp(data).unwrap_or(data.investigation.updated_at)
}

fn latest_redacted_timestamp(data: &InvestigationData) -> Option<Timestamp> {
    let mut latest = None;
    consider_timestamp(&mut latest, data.investigation.created_at);
    consider_timestamp(&mut latest, data.investigation.updated_at);
    for source in &data.sources {
        consider_timestamp(&mut latest, source.retrieved_at);
        if let Some(seen) = source.last_seen_at {
            consider_timestamp(&mut latest, seen);
        }
        if let Some(published) = source.published_at {
            consider_timestamp(&mut latest, published);
        }
    }
    for entity in &data.entities {
        consider_timestamp(&mut latest, entity.created_at);
        consider_timestamp(&mut latest, entity.updated_at);
    }
    for relationship in &data.relationships {
        consider_timestamp(&mut latest, relationship.created_at);
        if let Some(valid_from) = relationship.valid_from {
            consider_timestamp(&mut latest, valid_from);
        }
        if let Some(valid_to) = relationship.valid_to {
            consider_timestamp(&mut latest, valid_to);
        }
    }
    for finding in &data.findings {
        consider_timestamp(&mut latest, finding.created_at);
        consider_timestamp(&mut latest, finding.updated_at);
    }
    for assertion in &data.property_assertions {
        consider_timestamp(&mut latest, assertion.asserted_at);
        if let Some(valid_from) = assertion.valid_from {
            consider_timestamp(&mut latest, valid_from);
        }
        if let Some(valid_to) = assertion.valid_to {
            consider_timestamp(&mut latest, valid_to);
        }
    }
    for hypothesis in &data.hypotheses {
        consider_timestamp(&mut latest, hypothesis.created_at);
        consider_timestamp(&mut latest, hypothesis.updated_at);
    }
    for row in &data.hypothesis_evidence {
        consider_timestamp(&mut latest, row.created_at);
    }
    for event in &data.events {
        consider_timestamp(&mut latest, event.started_at);
        consider_timestamp(&mut latest, event.created_at);
        if let Some(ended_at) = event.ended_at {
            consider_timestamp(&mut latest, ended_at);
        }
    }
    latest
}

fn consider_timestamp(latest: &mut Option<Timestamp>, candidate: Timestamp) {
    match latest {
        Some(current) if candidate > *current => *latest = Some(candidate),
        None => *latest = Some(candidate),
        _ => {}
    }
}

struct BlindSpotSnapshot<'a> {
    data: &'a InvestigationData,
    sources: HashMap<Uuid, &'a Source>,
    entities: Vec<&'a Entity>,
    relationships: Vec<&'a Relationship>,
    findings: Vec<&'a Finding>,
    hypotheses: Vec<&'a Hypothesis>,
}

impl<'a> BlindSpotSnapshot<'a> {
    fn assemble(data: &'a InvestigationData) -> Self {
        let sources = data
            .sources
            .iter()
            .map(|source| (source.id, source))
            .collect();
        let entities = data
            .entities
            .iter()
            .filter(|entity| !data.is_absorbed(entity.id))
            .collect();
        let relationships = data
            .relationships
            .iter()
            .filter(|relationship| {
                !data.is_absorbed(relationship.from_id) && !data.is_absorbed(relationship.to_id)
            })
            .collect();
        Self {
            data,
            sources,
            entities,
            relationships,
            findings: data.findings.iter().collect(),
            hypotheses: data.hypotheses.iter().collect(),
        }
    }
}

fn applicable_collectors(kind: &EntityKind) -> &'static [&'static str] {
    match kind {
        EntityKind::Domain | EntityKind::Hostname => &["dns", "ct", "rdap", "tls", "http"],
        EntityKind::Ip => &["ip", "rdap"],
        EntityKind::Email => &["email", "dns"],
        EntityKind::Repository => &["repository"],
        EntityKind::Username => &["username"],
        _ => &[],
    }
}

fn collector_id_for_source(source: &Source) -> Option<String> {
    if let Some(collector) = source.collector.as_deref() {
        let trimmed = collector.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_ascii_lowercase());
        }
    }
    match source.kind {
        SourceKind::Dns => Some("dns".into()),
        SourceKind::Rdap => Some("rdap".into()),
        SourceKind::Http => Some("http".into()),
        SourceKind::Tls => Some("tls".into()),
        SourceKind::Ct => Some("ct".into()),
        SourceKind::IpIntel => Some("ip".into()),
        SourceKind::Repository => Some("repository".into()),
        _ => None,
    }
}

fn entity_collector_ids(entity: &Entity, sources: &HashMap<Uuid, &Source>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for source_id in &entity.source_ids {
        if let Some(source) = sources.get(source_id)
            && let Some(collector) = collector_id_for_source(source)
        {
            ids.insert(collector);
        }
    }
    ids
}

fn unique_source_ids(ids: &[Uuid]) -> BTreeSet<Uuid> {
    ids.iter().copied().collect()
}

fn unique_collector_kinds(ids: &[Uuid], sources: &HashMap<Uuid, &Source>) -> BTreeSet<String> {
    let mut kinds = BTreeSet::new();
    for source_id in ids {
        if let Some(source) = sources.get(source_id) {
            if let Some(collector) = collector_id_for_source(source) {
                kinds.insert(collector);
            } else {
                kinds.insert(source.kind.as_str().to_string());
            }
        }
    }
    kinds
}

fn mix_for_sources(ids: &[Uuid], sources: &HashMap<Uuid, &Source>) -> BlindSpotProvenanceMix {
    let mut mix = BlindSpotProvenanceMix::default();
    for source_id in unique_source_ids(ids) {
        if let Some(source) = sources.get(&source_id) {
            mix.add(source.provenance);
        }
    }
    mix
}

fn mix_for_entity(entity: &Entity, sources: &HashMap<Uuid, &Source>) -> BlindSpotProvenanceMix {
    let mut mix = mix_for_sources(&entity.source_ids, sources);
    mix.add(entity.provenance);
    mix
}

fn entity_degree(entity_id: Uuid, relationships: &[&Relationship]) -> usize {
    relationships
        .iter()
        .filter(|relationship| relationship.from_id == entity_id || relationship.to_id == entity_id)
        .count()
}

fn sorted_ids(ids: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    let mut values: Vec<Uuid> = ids.into_iter().collect();
    values.sort();
    values.dedup();
    values
}

fn push_finding(findings: &mut Vec<BlindSpotFinding>, finding: BlindSpotFinding) {
    findings.push(finding);
}

#[allow(clippy::too_many_arguments)]
fn make_finding(
    finding_id: String,
    category: BlindSpotCategory,
    severity: BlindSpotSeverity,
    title: String,
    explanation: String,
    remediation: String,
    target_studio: BlindSpotTargetStudio,
    entity_ids: Vec<Uuid>,
    evidence_ids: Vec<Uuid>,
    provenance_mix: BlindSpotProvenanceMix,
) -> BlindSpotFinding {
    BlindSpotFinding {
        finding_id,
        category,
        severity,
        score: severity.score(),
        title,
        explanation,
        remediation,
        target_studio,
        entity_ids: sorted_ids(entity_ids),
        evidence_ids: sorted_ids(evidence_ids),
        provenance_mix,
    }
}

fn detect_single_source(snapshot: &BlindSpotSnapshot<'_>, findings: &mut Vec<BlindSpotFinding>) {
    for entity in &snapshot.entities {
        let source_ids = unique_source_ids(&entity.source_ids);
        let collectors = unique_collector_kinds(&entity.source_ids, &snapshot.sources);
        if source_ids.len() == 1 || collectors.len() == 1 {
            let severity = if entity.provenance == Provenance::Agent {
                BlindSpotSeverity::High
            } else {
                BlindSpotSeverity::Medium
            };
            push_finding(
                findings,
                make_finding(
                    format!("single_source:entity:{}", entity.id),
                    BlindSpotCategory::SingleSource,
                    severity,
                    format!("Single-source entity {}", entity.label_or_value()),
                    format!(
                        "{} is supported by {} evidence source(s) and {} collector kind(s).",
                        entity.label_or_value(),
                        source_ids.len(),
                        collectors.len()
                    ),
                    "Corroborate the entity with an independent collector or original source before treating it as settled.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    vec![entity.id],
                    source_ids.iter().copied().collect(),
                    mix_for_entity(entity, &snapshot.sources),
                ),
            );
        }
    }
    for relationship in &snapshot.relationships {
        let source_ids = unique_source_ids(&relationship.source_ids);
        let collectors = unique_collector_kinds(&relationship.source_ids, &snapshot.sources);
        if source_ids.len() <= 1 || collectors.len() == 1 {
            push_finding(
                findings,
                make_finding(
                    format!("single_source:relationship:{}", relationship.id),
                    BlindSpotCategory::SingleSource,
                    BlindSpotSeverity::Medium,
                    format!("Single-source relationship {}", relationship.kind),
                    format!(
                        "Relationship {} is supported by {} evidence source(s).",
                        relationship.kind,
                        source_ids.len()
                    ),
                    "Collect an independent observation that cites the same link, or record an analyst corroboration.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    vec![relationship.from_id, relationship.to_id],
                    source_ids.iter().copied().collect(),
                    {
                        let mut mix = mix_for_sources(&relationship.source_ids, &snapshot.sources);
                        mix.add(relationship.provenance);
                        mix
                    },
                ),
            );
        }
    }
    for finding in &snapshot.findings {
        let source_ids = unique_source_ids(&finding.source_ids);
        if source_ids.len() <= 1 {
            let severity = if finding.provenance == Provenance::Agent {
                BlindSpotSeverity::High
            } else {
                BlindSpotSeverity::Medium
            };
            push_finding(
                findings,
                make_finding(
                    format!("single_source:finding:{}", finding.id),
                    BlindSpotCategory::SingleSource,
                    severity,
                    format!("Single-source finding {}", finding.title),
                    format!(
                        "Finding {:?} cites {} supporting source(s).",
                        finding.title,
                        source_ids.len()
                    ),
                    "Attach a second independent source or downgrade the finding until corroboration exists.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    Vec::new(),
                    source_ids.iter().copied().collect(),
                    {
                        let mut mix = mix_for_sources(&finding.source_ids, &snapshot.sources);
                        mix.add(finding.provenance);
                        mix
                    },
                ),
            );
        }
    }
}

fn detect_ai_reliance(snapshot: &BlindSpotSnapshot<'_>, findings: &mut Vec<BlindSpotFinding>) {
    for entity in &snapshot.entities {
        let mix = mix_for_entity(entity, &snapshot.sources);
        if (entity.provenance == Provenance::Agent && mix.corroborating() <= 1)
            || mix.predominantly_ai()
        {
            let severity = if entity_degree(entity.id, &snapshot.relationships) >= 2 {
                BlindSpotSeverity::Critical
            } else {
                BlindSpotSeverity::High
            };
            push_finding(
                findings,
                make_finding(
                    format!("ai_reliance:entity:{}", entity.id),
                    BlindSpotCategory::AiReliance,
                    severity,
                    format!("AI-reliant entity {}", entity.label_or_value()),
                    format!(
                        "{} relies predominantly on AI provenance without corroborating COL/EXT/ANL records.",
                        entity.label_or_value()
                    ),
                    "Keep the AI inference labelled AI and collect independent COL/EXT evidence before relying on it.".into(),
                    BlindSpotTargetStudio::Dossier360,
                    vec![entity.id],
                    entity.source_ids.clone(),
                    mix,
                ),
            );
        }
    }
    for relationship in &snapshot.relationships {
        let mut mix = mix_for_sources(&relationship.source_ids, &snapshot.sources);
        mix.add(relationship.provenance);
        if (relationship.provenance == Provenance::Agent && mix.corroborating() == 0)
            || mix.predominantly_ai()
        {
            push_finding(
                findings,
                make_finding(
                    format!("ai_reliance:relationship:{}", relationship.id),
                    BlindSpotCategory::AiReliance,
                    BlindSpotSeverity::High,
                    format!("AI-reliant relationship {}", relationship.kind),
                    "This link is supported predominantly by AI provenance.".into(),
                    "Do not promote the AI link to collected fact; corroborate with a collector or analyst source.".into(),
                    BlindSpotTargetStudio::Dossier360,
                    vec![relationship.from_id, relationship.to_id],
                    relationship.source_ids.clone(),
                    mix,
                ),
            );
        }
    }
    for assertion in &snapshot.data.property_assertions {
        if snapshot.data.is_absorbed(assertion.entity_id) {
            continue;
        }
        if assertion.provenance != Provenance::Agent {
            continue;
        }
        let mut mix = BlindSpotProvenanceMix::default();
        mix.add(assertion.provenance);
        if let Some(source_id) = assertion.source_id
            && let Some(source) = snapshot.sources.get(&source_id)
        {
            mix.add(source.provenance);
        }
        if mix.corroborating() == 0 {
            push_finding(
                findings,
                make_finding(
                    format!("ai_reliance:assertion:{}", assertion.id),
                    BlindSpotCategory::AiReliance,
                    BlindSpotSeverity::High,
                    format!("AI-only assertion {}", assertion.key),
                    format!(
                        "Property {} is asserted only by AI provenance.",
                        assertion.key
                    ),
                    "Review the assertion in the Assertions studio and corroborate with COL/EXT/ANL evidence.".into(),
                    BlindSpotTargetStudio::Assertions,
                    vec![assertion.entity_id],
                    assertion.source_id.into_iter().collect(),
                    mix,
                ),
            );
        }
    }
    for hypothesis in &snapshot.hypotheses {
        if hypothesis.provenance != Provenance::Agent {
            continue;
        }
        let rows: Vec<_> = snapshot
            .data
            .hypothesis_evidence
            .iter()
            .filter(|row| row.hypothesis_id == hypothesis.id)
            .collect();
        let mut mix = BlindSpotProvenanceMix::default();
        mix.add(hypothesis.provenance);
        for row in &rows {
            mix.add(row.provenance);
        }
        if mix.corroborating() == 0 {
            push_finding(
                findings,
                make_finding(
                    format!("ai_reliance:hypothesis:{}", hypothesis.id),
                    BlindSpotCategory::AiReliance,
                    BlindSpotSeverity::High,
                    format!("AI-reliant hypothesis {}", hypothesis.title),
                    "This ACH hypothesis is supported only by AI provenance.".into(),
                    "Open ACH Studio, keep the hypothesis labelled AI, and attach independent evidence.".into(),
                    BlindSpotTargetStudio::Ach,
                    Vec::new(),
                    rows.iter().map(|row| row.evidence_id).collect(),
                    mix,
                ),
            );
        }
    }
}

fn build_collector_matrix(snapshot: &BlindSpotSnapshot<'_>) -> Vec<CollectorCoverageCell> {
    let mut eligible: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut covered: BTreeMap<(String, String), usize> = BTreeMap::new();
    for entity in &snapshot.entities {
        let collectors = applicable_collectors(&entity.kind);
        if collectors.is_empty() {
            continue;
        }
        let observed = entity_collector_ids(entity, &snapshot.sources);
        let kind = entity.kind.as_str().to_string();
        for collector in collectors {
            let key = (kind.clone(), (*collector).to_string());
            *eligible.entry(key.clone()).or_insert(0) += 1;
            if observed.contains(*collector) {
                *covered.entry(key).or_insert(0) += 1;
            }
        }
    }
    let mut cells = Vec::new();
    for ((entity_kind, collector), eligible_entities) in eligible {
        let covered_entities = covered
            .get(&(entity_kind.clone(), collector.clone()))
            .copied()
            .unwrap_or(0);
        let coverage_pct = if eligible_entities == 0 {
            0.0
        } else {
            ((covered_entities as f64) * 1000.0 / (eligible_entities as f64)).round() / 10.0
        };
        cells.push(CollectorCoverageCell {
            entity_kind,
            collector,
            eligible_entities,
            covered_entities,
            coverage_pct,
        });
    }
    cells.sort_by_key(|cell| (cell.entity_kind.clone(), cell.collector.clone()));
    cells
}

fn detect_collector_gap(snapshot: &BlindSpotSnapshot<'_>, findings: &mut Vec<BlindSpotFinding>) {
    for entity in &snapshot.entities {
        let applicable = applicable_collectors(&entity.kind);
        if applicable.is_empty() {
            continue;
        }
        let observed = entity_collector_ids(entity, &snapshot.sources);
        let missing: Vec<&str> = applicable
            .iter()
            .copied()
            .filter(|collector| !observed.contains(*collector))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let severity = if observed.is_empty() {
            BlindSpotSeverity::High
        } else {
            BlindSpotSeverity::Medium
        };
        push_finding(
            findings,
            make_finding(
                format!("collector_gap:entity:{}", entity.id),
                BlindSpotCategory::CollectorGap,
                severity,
                format!("Collector gap on {}", entity.label_or_value()),
                format!(
                    "{} ({}) is missing passive collector coverage: {}.",
                    entity.label_or_value(),
                    entity.kind.as_str(),
                    missing.join(", ")
                ),
                "Open Collectors or Playbooks and run the missing passive collectors. This studio never executes them.".into(),
                BlindSpotTargetStudio::Collectors,
                vec![entity.id],
                entity.source_ids.clone(),
                mix_for_entity(entity, &snapshot.sources),
            ),
        );
    }
}

fn is_stale(timestamp: Timestamp, stale_days: i64, reference_time: Timestamp) -> bool {
    reference_time.signed_duration_since(timestamp) > Duration::days(stale_days)
}

fn detect_temporal_gap(
    snapshot: &BlindSpotSnapshot<'_>,
    stale_days: i64,
    reference_time: Timestamp,
    findings: &mut Vec<BlindSpotFinding>,
) {
    for entity in &snapshot.entities {
        if is_stale(entity.updated_at, stale_days, reference_time) {
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:entity:{}", entity.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Medium,
                    format!("Stale entity {}", entity.label_or_value()),
                    format!(
                        "{} was last updated more than {stale_days} days before the reference clock.",
                        entity.label_or_value()
                    ),
                    "Refresh collection or record a current analyst observation. This studio never writes.".into(),
                    BlindSpotTargetStudio::Playbooks,
                    vec![entity.id],
                    entity.source_ids.clone(),
                    mix_for_entity(entity, &snapshot.sources),
                ),
            );
        }
    }
    for source in &snapshot.data.sources {
        let stamp = source.last_seen_at.unwrap_or(source.retrieved_at);
        if is_stale(stamp, stale_days, reference_time) {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(source.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:source:{}", source.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Medium,
                    format!("Stale evidence {}", source.title),
                    format!(
                        "Evidence {:?} is older than {stale_days} days relative to the reference clock.",
                        source.title
                    ),
                    "Re-collect the public record or note why the observation remains current."
                        .into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    Vec::new(),
                    vec![source.id],
                    mix,
                ),
            );
        }
        if source.published_at.is_none() && source.last_seen_at.is_none() {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(source.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:source-time:{}", source.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Low,
                    format!("Missing event timestamp on {}", source.title),
                    "Evidence has no published_at or last_seen_at timestamp.".into(),
                    "Record a valid-time or retrieval window in Evidence Vault.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    Vec::new(),
                    vec![source.id],
                    mix,
                ),
            );
        }
    }
    for assertion in &snapshot.data.property_assertions {
        if snapshot.data.is_absorbed(assertion.entity_id) {
            continue;
        }
        if is_stale(assertion.asserted_at, stale_days, reference_time) {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(assertion.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:assertion:{}", assertion.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Low,
                    format!("Stale assertion {}", assertion.key),
                    format!(
                        "Assertion {} is older than {stale_days} days relative to the reference clock.",
                        assertion.key
                    ),
                    "Review the assertion timeline in the Assertions studio.".into(),
                    BlindSpotTargetStudio::Assertions,
                    vec![assertion.entity_id],
                    assertion.source_id.into_iter().collect(),
                    mix,
                ),
            );
        }
        if assertion.valid_from.is_none() {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(assertion.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:assertion-valid:{}", assertion.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Low,
                    format!("Missing valid-time on assertion {}", assertion.key),
                    "Property assertion has no valid_from timestamp.".into(),
                    "Add a valid-time window in Assertions without rewriting provenance.".into(),
                    BlindSpotTargetStudio::Assertions,
                    vec![assertion.entity_id],
                    assertion.source_id.into_iter().collect(),
                    mix,
                ),
            );
        }
    }
    for relationship in &snapshot.relationships {
        if relationship.valid_from.is_none() && relationship.valid_to.is_none() {
            let mut mix = mix_for_sources(&relationship.source_ids, &snapshot.sources);
            mix.add(relationship.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("temporal_gap:relationship:{}", relationship.id),
                    BlindSpotCategory::TemporalGap,
                    BlindSpotSeverity::Low,
                    format!("Missing valid-time on {}", relationship.kind),
                    "Relationship has no valid-time window.".into(),
                    "Record valid_from / valid_to so temporal replay can place the link.".into(),
                    BlindSpotTargetStudio::ReleaseGate,
                    vec![relationship.from_id, relationship.to_id],
                    relationship.source_ids.clone(),
                    mix,
                ),
            );
        }
    }
}

fn detect_graph_isolation(snapshot: &BlindSpotSnapshot<'_>, findings: &mut Vec<BlindSpotFinding>) {
    for entity in &snapshot.entities {
        if entity_degree(entity.id, &snapshot.relationships) == 0 {
            push_finding(
                findings,
                make_finding(
                    format!("graph_isolation:orphan:{}", entity.id),
                    BlindSpotCategory::GraphIsolation,
                    BlindSpotSeverity::Medium,
                    format!("Orphan entity {}", entity.label_or_value()),
                    format!(
                        "{} has degree 0 and is disconnected from the investigation graph.",
                        entity.label_or_value()
                    ),
                    "Inspect the entity in Dossier 360 and decide whether a corroborated link is warranted.".into(),
                    BlindSpotTargetStudio::Dossier360,
                    vec![entity.id],
                    entity.source_ids.clone(),
                    mix_for_entity(entity, &snapshot.sources),
                ),
            );
        }
    }
    let mut cited: HashSet<Uuid> = HashSet::new();
    for entity in &snapshot.entities {
        cited.extend(entity.source_ids.iter().copied());
    }
    for relationship in &snapshot.relationships {
        cited.extend(relationship.source_ids.iter().copied());
    }
    for finding in &snapshot.findings {
        cited.extend(finding.source_ids.iter().copied());
    }
    for source in &snapshot.data.sources {
        if !cited.contains(&source.id) {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(source.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("graph_isolation:unlinked:{}", source.id),
                    BlindSpotCategory::GraphIsolation,
                    BlindSpotSeverity::Low,
                    format!("Unlinked evidence {}", source.title),
                    "Evidence artifact is not cited by any visible entity, relationship, or finding.".into(),
                    "Link the artifact in Evidence Vault or retire it from the working set.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    Vec::new(),
                    vec![source.id],
                    mix,
                ),
            );
        }
    }
    let components = connected_components(snapshot);
    if components.len() > 1 {
        let mut ranked = components;
        ranked.sort_by_key(|component| std::cmp::Reverse(component.len()));
        for (index, component) in ranked.into_iter().enumerate().skip(1) {
            if component.is_empty() {
                continue;
            }
            let mix = BlindSpotProvenanceMix::default();
            push_finding(
                findings,
                make_finding(
                    format!("graph_isolation:component:{index}"),
                    BlindSpotCategory::GraphIsolation,
                    BlindSpotSeverity::Medium,
                    format!("Disconnected component {index}"),
                    format!(
                        "A disconnected component of {} entities lacks cross-links to the primary graph.",
                        component.len()
                    ),
                    "Review whether the component should be linked, split into another case, or left isolated with an explicit rationale.".into(),
                    BlindSpotTargetStudio::Dossier360,
                    component,
                    Vec::new(),
                    mix,
                ),
            );
        }
    }
}

fn connected_components(snapshot: &BlindSpotSnapshot<'_>) -> Vec<Vec<Uuid>> {
    let mut adjacency: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for entity in &snapshot.entities {
        adjacency.entry(entity.id).or_default();
    }
    for relationship in &snapshot.relationships {
        adjacency
            .entry(relationship.from_id)
            .or_default()
            .push(relationship.to_id);
        adjacency
            .entry(relationship.to_id)
            .or_default()
            .push(relationship.from_id);
    }
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut components = Vec::new();
    let mut seeds: Vec<Uuid> = snapshot.entities.iter().map(|entity| entity.id).collect();
    seeds.sort();
    for seed in seeds {
        if !seen.insert(seed) {
            continue;
        }
        let mut stack = vec![seed];
        let mut component = Vec::new();
        while let Some(current) = stack.pop() {
            component.push(current);
            if let Some(neighbors) = adjacency.get(&current) {
                let mut ordered = neighbors.clone();
                ordered.sort();
                for neighbor in ordered {
                    if seen.insert(neighbor) {
                        stack.push(neighbor);
                    }
                }
            }
        }
        component.sort();
        if component.len() > 1 {
            components.push(component);
        }
    }
    components
}

fn detect_hypothesis_gap(snapshot: &BlindSpotSnapshot<'_>, findings: &mut Vec<BlindSpotFinding>) {
    for hypothesis in &snapshot.hypotheses {
        if matches!(
            hypothesis.status,
            HypothesisStatus::Archived | HypothesisStatus::Refuted
        ) {
            continue;
        }
        let rows: Vec<_> = snapshot
            .data
            .hypothesis_evidence
            .iter()
            .filter(|row| row.hypothesis_id == hypothesis.id)
            .collect();
        let disconfirming = rows
            .iter()
            .filter(|row| row.stance == EvidenceStance::Refutes)
            .count();
        if disconfirming == 0 {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(hypothesis.provenance);
            for row in &rows {
                mix.add(row.provenance);
            }
            let severity = if rows.is_empty() {
                BlindSpotSeverity::High
            } else {
                BlindSpotSeverity::Medium
            };
            push_finding(
                findings,
                make_finding(
                    format!("hypothesis_gap:hypothesis:{}", hypothesis.id),
                    BlindSpotCategory::HypothesisGap,
                    severity,
                    format!("No disconfirming ACH evaluation for {}", hypothesis.title),
                    "Hypothesis has zero inconsistent/refuting evidence evaluations.".into(),
                    "Open ACH Studio and score at least one disconfirming evaluation before treating the hypothesis as resilient.".into(),
                    BlindSpotTargetStudio::Ach,
                    Vec::new(),
                    rows.iter().map(|row| row.evidence_id).collect(),
                    mix,
                ),
            );
        }
    }
    for finding in &snapshot.findings {
        if finding.admiralty.is_none() {
            let mut mix = mix_for_sources(&finding.source_ids, &snapshot.sources);
            mix.add(finding.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("hypothesis_gap:finding:{}", finding.id),
                    BlindSpotCategory::HypothesisGap,
                    BlindSpotSeverity::Medium,
                    format!("Ungraded finding {}", finding.title),
                    "Key finding is not graded with a NATO Admiralty rating.".into(),
                    "Grade the finding in Evidence Vault or ACH Studio before release.".into(),
                    BlindSpotTargetStudio::ReleaseGate,
                    Vec::new(),
                    finding.source_ids.clone(),
                    mix,
                ),
            );
        }
    }
    for source in &snapshot.data.sources {
        if source.admiralty.is_none() {
            let mut mix = BlindSpotProvenanceMix::default();
            mix.add(source.provenance);
            push_finding(
                findings,
                make_finding(
                    format!("hypothesis_gap:source:{}", source.id),
                    BlindSpotCategory::HypothesisGap,
                    BlindSpotSeverity::Low,
                    format!("Ungraded evidence {}", source.title),
                    "Evidence backing the investigation has no NATO Admiralty grade.".into(),
                    "Assign an Admiralty grade in Evidence Vault.".into(),
                    BlindSpotTargetStudio::EvidenceVault,
                    Vec::new(),
                    vec![source.id],
                    mix,
                ),
            );
        }
    }
}

fn sort_findings(findings: &mut [BlindSpotFinding]) {
    findings.sort_by_key(|finding| {
        (
            finding.severity.rank_desc(),
            std::cmp::Reverse(finding.score),
            finding.category,
            finding.finding_id.clone(),
        )
    });
}

fn filter_findings(
    findings: Vec<BlindSpotFinding>,
    spec: &BlindSpotStudioSpec,
) -> Vec<BlindSpotFinding> {
    findings
        .into_iter()
        .filter(|finding| {
            (spec.categories.is_empty() || spec.categories.contains(&finding.category))
                && (spec.severities.is_empty() || spec.severities.contains(&finding.severity))
        })
        .collect()
}

fn count_severities(findings: &[BlindSpotFinding]) -> BlindSpotSeverityCounts {
    let mut counts = BlindSpotSeverityCounts::default();
    for finding in findings {
        match finding.severity {
            BlindSpotSeverity::Critical => counts.critical += 1,
            BlindSpotSeverity::High => counts.high += 1,
            BlindSpotSeverity::Medium => counts.medium += 1,
            BlindSpotSeverity::Low => counts.low += 1,
        }
    }
    counts
}

fn count_categories(findings: &[BlindSpotFinding]) -> BlindSpotCategoryCounts {
    let mut counts = BlindSpotCategoryCounts::default();
    for finding in findings {
        match finding.category {
            BlindSpotCategory::SingleSource => counts.single_source += 1,
            BlindSpotCategory::AiReliance => counts.ai_reliance += 1,
            BlindSpotCategory::CollectorGap => counts.collector_gap += 1,
            BlindSpotCategory::TemporalGap => counts.temporal_gap += 1,
            BlindSpotCategory::GraphIsolation => counts.graph_isolation += 1,
            BlindSpotCategory::HypothesisGap => counts.hypothesis_gap += 1,
        }
    }
    counts
}

fn score_categories(findings: &[BlindSpotFinding]) -> Vec<BlindSpotCategoryScore> {
    BlindSpotCategory::ALL
        .into_iter()
        .map(|category| {
            let rows: Vec<&BlindSpotFinding> = findings
                .iter()
                .filter(|finding| finding.category == category)
                .collect();
            let penalty: u32 = rows.iter().map(|finding| finding.severity.penalty()).sum();
            let score = 100u32.saturating_sub(penalty).min(100) as u8;
            BlindSpotCategoryScore {
                category,
                score,
                finding_count: rows.len(),
            }
        })
        .collect()
}

fn overall_score(category_scores: &[BlindSpotCategoryScore]) -> u8 {
    if category_scores.is_empty() {
        return 100;
    }
    let total: u32 = category_scores.iter().map(|row| u32::from(row.score)).sum();
    (total / category_scores.len() as u32) as u8
}

trait EntityLabel {
    fn label_or_value(&self) -> &str;
}

impl EntityLabel for Entity {
    fn label_or_value(&self) -> &str {
        if self.label.trim().is_empty() {
            self.value.as_str()
        } else {
            self.label.as_str()
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};

    use super::super::admiralty::AdmiraltyRating;
    use super::super::assertion::PropertyAssertion;
    use super::super::common::{Confidence, Fields};
    use super::super::hypothesis::{EvidenceKind, EvidenceWeight, HypothesisEvidence};
    use super::super::investigation::Investigation;
    use super::super::marking::OBJECT_MARKING_FIELD;
    use super::*;

    fn stamp(day: u32) -> Timestamp {
        DateTime::parse_from_rfc3339(&format!("2024-01-{day:02}T00:00:00Z"))
            .expect("stamp")
            .with_timezone(&Utc)
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(1),
            updated_at: stamp(20),
        })
    }

    fn source(
        data: &InvestigationData,
        seq: i64,
        kind: SourceKind,
        collector: &str,
        provenance: Provenance,
        retrieved: Timestamp,
        admiralty: Option<&str>,
    ) -> Source {
        Source {
            id: Uuid::from_u128(10 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind,
            title: format!("{collector}-{seq}"),
            url: None,
            retrieved_at: retrieved,
            last_seen_at: Some(retrieved),
            published_at: Some(retrieved),
            author: None,
            collector: Some(collector.into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: admiralty.and_then(|value| AdmiraltyRating::parse(value).ok()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn entity(
        data: &InvestigationData,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
        marking: Option<&str>,
        source_ids: Vec<Uuid>,
        updated_at: Timestamp,
    ) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::from_u128(100 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance,
            fields,
            source_ids,
            created_at: stamp(1),
            updated_at,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "blindspot-case", Marking::TlpGreen);
        data.sources.push(source(
            &data,
            1,
            SourceKind::Dns,
            "dns",
            Provenance::Collected,
            stamp(2),
            Some("B2"),
        ));
        data.sources.push(source(
            &data,
            2,
            SourceKind::Http,
            "http",
            Provenance::Agent,
            stamp(2),
            None,
        ));
        data.sources.push(source(
            &data,
            3,
            SourceKind::Manual,
            "manual",
            Provenance::Analyst,
            stamp(2),
            None,
        ));
        let domain = entity(
            &data,
            1,
            EntityKind::Domain,
            "examplecorp.com",
            Provenance::Collected,
            None,
            vec![Uuid::from_u128(11)],
            stamp(2),
        );
        let ai = entity(
            &data,
            2,
            EntityKind::Person,
            "ai-persona",
            Provenance::Agent,
            None,
            vec![Uuid::from_u128(12)],
            stamp(2),
        );
        let orphan = entity(
            &data,
            3,
            EntityKind::Email,
            "orphan@examplecorp.com",
            Provenance::Analyst,
            None,
            Vec::new(),
            stamp(2),
        );
        let red = entity(
            &data,
            4,
            EntityKind::Domain,
            "secret-red.example",
            Provenance::Collected,
            Some("tlp:red"),
            vec![Uuid::from_u128(11)],
            stamp(2),
        );
        data.relationships.push(Relationship {
            id: Uuid::from_u128(200),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: domain.id,
            to_id: ai.id,
            kind: "associated_with".into(),
            provenance: Provenance::Agent,
            confidence: Confidence::Low,
            notes: String::new(),
            source_ids: vec![Uuid::from_u128(12)],
            created_at: stamp(2),
            valid_from: None,
            valid_to: None,
        });
        data.entities.extend([domain, ai, orphan, red]);
        data.findings.push(Finding {
            id: Uuid::from_u128(500),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "single source claim".into(),
            details: String::new(),
            confidence: Confidence::Medium,
            provenance: Provenance::Collected,
            source_ids: vec![Uuid::from_u128(11)],
            marking: Marking::Unmarked,
            admiralty: None,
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
            provenance: Provenance::Agent,
            created_at: stamp(2),
            updated_at: stamp(2),
        });
        data.hypothesis_evidence.push(HypothesisEvidence {
            id: Uuid::from_u128(700),
            investigation_id: data.investigation.id,
            hypothesis_id: Uuid::from_u128(600),
            evidence_kind: EvidenceKind::Finding,
            evidence_id: Uuid::from_u128(500),
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::Medium,
            rationale: String::new(),
            provenance: Provenance::Agent,
            created_at: stamp(2),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(900),
            investigation_id: data.investigation.id,
            entity_id: Uuid::from_u128(102),
            key: "role".into(),
            value: "operator".into(),
            provenance: Provenance::Agent,
            confidence: Confidence::Low,
            source_id: Some(Uuid::from_u128(12)),
            asserted_by: "agent".into(),
            asserted_at: stamp(2),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        data
    }

    #[test]
    fn invalid_query_parameters_are_rejected() {
        let request = BlindSpotStudioRequest {
            categories: Some("wallet".into()),
            ..BlindSpotStudioRequest::default()
        };
        assert!(validate_blindspot_studio_spec(&request, None, None).is_err());
        let request = BlindSpotStudioRequest {
            severities: Some("severe".into()),
            ..BlindSpotStudioRequest::default()
        };
        assert!(validate_blindspot_studio_spec(&request, None, None).is_err());
        let request = BlindSpotStudioRequest {
            stale_days: Some("0".into()),
            ..BlindSpotStudioRequest::default()
        };
        assert!(validate_blindspot_studio_spec(&request, None, None).is_err());
        let request = BlindSpotStudioRequest {
            limit: Some("201".into()),
            ..BlindSpotStudioRequest::default()
        };
        assert!(validate_blindspot_studio_spec(&request, None, None).is_err());
        let known = validate_blindspot_studio_spec(
            &BlindSpotStudioRequest::default(),
            None,
            Some(stamp(2)),
        );
        assert!(known.is_err());
    }

    #[test]
    fn empty_investigation_is_resilient_and_deterministic() {
        let data = empty_case(2, "empty", Marking::Unmarked);
        let view = build_blindspot_studio(&data, &BlindSpotStudioSpec::default()).expect("empty");
        assert_eq!(view.resilience_score, 100);
        assert_eq!(view.posture, BlindSpotPosture::Resilient);
        assert!(view.blind_spots.is_empty());
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
        let again = build_blindspot_studio(&data, &BlindSpotStudioSpec::default()).expect("again");
        assert_eq!(
            blindspot_studio_json_for_leak_check(&view),
            blindspot_studio_json_for_leak_check(&again)
        );
        assert_eq!(view.reference_time, stamp(20));
    }

    #[test]
    fn detectors_cover_the_six_blind_spot_categories() {
        let data = seeded_case();
        let view = build_blindspot_studio(&data, &BlindSpotStudioSpec::default()).expect("studio");
        assert!(view.findings_by_category.single_source > 0);
        assert!(view.findings_by_category.ai_reliance > 0);
        assert!(view.findings_by_category.collector_gap > 0);
        assert!(view.findings_by_category.graph_isolation > 0);
        assert!(view.findings_by_category.hypothesis_gap > 0);
        assert!(
            view.collector_matrix
                .iter()
                .any(|cell| cell.entity_kind == "domain" && cell.collector == "dns")
        );
        assert!(
            view.blind_spots
                .iter()
                .any(|finding| finding.provenance_mix.agent > 0)
        );
        assert!(view.resilience_score < 100);
    }

    #[test]
    fn category_and_severity_filters_do_not_change_the_score() {
        let data = seeded_case();
        let baseline =
            build_blindspot_studio(&data, &BlindSpotStudioSpec::default()).expect("baseline");
        let spec = BlindSpotStudioSpec {
            categories: vec![BlindSpotCategory::CollectorGap],
            severities: vec![BlindSpotSeverity::High],
            ..BlindSpotStudioSpec::default()
        };
        let filtered = build_blindspot_studio(&data, &spec).expect("filtered");
        assert_eq!(filtered.resilience_score, baseline.resilience_score);
        assert!(filtered.blind_spots.iter().all(|finding| finding.category
            == BlindSpotCategory::CollectorGap
            && finding.severity == BlindSpotSeverity::High));
    }

    #[test]
    fn stale_days_uses_deterministic_reference_time() {
        let data = seeded_case();
        let mut spec = BlindSpotStudioSpec {
            stale_days: 7,
            as_of: Some(stamp(20)),
            ..BlindSpotStudioSpec::default()
        };
        let stale = build_blindspot_studio(&data, &spec).expect("stale");
        assert!(stale.findings_by_category.temporal_gap > 0);
        spec.as_of = Some(stamp(3));
        spec.stale_days = 90;
        let fresh = build_blindspot_studio(&data, &spec).expect("fresh");
        assert!(
            fresh
                .blind_spots
                .iter()
                .filter(|finding| finding.category == BlindSpotCategory::TemporalGap
                    && finding.finding_id.starts_with("temporal_gap:entity:"))
                .count()
                == 0
        );
    }

    #[test]
    fn redaction_happens_before_scoring_and_hides_red_entities() {
        let data = seeded_case();
        let spec = BlindSpotStudioSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..BlindSpotStudioSpec::default()
        };
        let view = build_blindspot_studio(&data, &spec).expect("redacted");
        let json = blindspot_studio_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(104).to_string()));
    }

    #[test]
    fn investigation_above_ceiling_is_generic_404() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let spec = BlindSpotStudioSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..BlindSpotStudioSpec::default()
        };
        let error = build_blindspot_studio(&data, &spec).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), GENERIC_NOT_FOUND);
    }

    #[test]
    fn agent_provenance_is_never_relabelled_collected() {
        let data = seeded_case();
        let view = build_blindspot_studio(&data, &BlindSpotStudioSpec::default()).expect("studio");
        assert!(
            view.blind_spots
                .iter()
                .any(|finding| finding.provenance_mix.agent > 0)
        );
        let json = blindspot_studio_json_for_leak_check(&view);
        assert!(json.contains("\"agent\":"));
    }
}
