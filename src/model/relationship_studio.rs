//! Relationship & Link Intelligence Matrix Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies the marking ceiling **first**, then optional bi-temporal
//! [`snapshot_as_of`] / `known_at` filtering, and computes every count, heatmap cell,
//! and relationship row strictly on post-redaction visible records so hidden edges
//! or endpoint labels can never be probed as an existence oracle.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::Relationship;
use super::temporal::{TemporalQuery, ValidityWindow, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for `limit`.
pub const MIN_RELATIONSHIP_STUDIO_LIMIT: usize = 1;

/// Inclusive upper bound for `limit`.
pub const MAX_RELATIONSHIP_STUDIO_LIMIT: usize = 500;

/// Default row budget when `limit` is omitted.
pub const DEFAULT_RELATIONSHIP_STUDIO_LIMIT: usize = 200;

/// Maximum length of the post-redaction `q` search string.
pub const MAX_RELATIONSHIP_STUDIO_QUERY_LEN: usize = 200;

/// Confidence at or above which an uncorroborated edge is `high_conf_uncorroborated`.
pub const HIGH_CONFIDENCE_UNCORROBORATED: f64 = 0.75;

const GENERIC_NOT_FOUND: &str = "investigation not found";

/// Unvalidated query parameters for `GET …/relationships/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct RelationshipStudioRequest {
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub source_kind: Option<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub min_confidence: Option<String>,
    #[serde(default)]
    pub uncorroborated_only: Option<String>,
    #[serde(default)]
    pub risk: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated relationship-studio specification.
#[derive(Clone, Debug, PartialEq)]
pub struct RelationshipStudioSpec {
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub kinds: Vec<String>,
    pub source_kind: Option<String>,
    pub target_kind: Option<String>,
    pub provenances: Vec<RelationshipStudioProvenance>,
    pub min_confidence: Option<f64>,
    pub uncorroborated_only: bool,
    pub risks: Vec<RelationshipStudioRisk>,
    pub q: Option<String>,
    pub limit: usize,
    pub marking_ceiling: Option<Marking>,
}

impl Default for RelationshipStudioSpec {
    fn default() -> Self {
        Self {
            as_of: None,
            known_at: None,
            kinds: Vec::new(),
            source_kind: None,
            target_kind: None,
            provenances: Vec::new(),
            min_confidence: None,
            uncorroborated_only: false,
            risks: Vec::new(),
            q: None,
            limit: DEFAULT_RELATIONSHIP_STUDIO_LIMIT,
            marking_ceiling: None,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelationshipStudioError {
    BadRequest(String),
    NotFound(String),
}

impl RelationshipStudioError {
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

impl std::fmt::Display for RelationshipStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for RelationshipStudioError {}

/// Provenance facet accepted by the studio filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipStudioProvenance {
    Collected,
    Extracted,
    Analyst,
    Ai,
}

impl RelationshipStudioProvenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collected => "collected",
            Self::Extracted => "extracted",
            Self::Analyst => "analyst",
            Self::Ai => "ai",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Collected => "COL",
            Self::Extracted => "EXT",
            Self::Analyst => "ANL",
            Self::Ai => "AI",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "collected" | "col" | "collector" => Some(Self::Collected),
            "extracted" | "external" | "ext" => Some(Self::Extracted),
            "analyst" | "analytical" | "anl" => Some(Self::Analyst),
            "ai" | "agent" => Some(Self::Ai),
            _ => None,
        }
    }

    fn from_provenance(provenance: Provenance) -> Self {
        match provenance {
            Provenance::Collected => Self::Collected,
            Provenance::External => Self::Extracted,
            Provenance::Analyst | Provenance::Analytical => Self::Analyst,
            Provenance::Agent => Self::Ai,
        }
    }
}

/// Risk facet accepted by the studio filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipStudioRisk {
    AiOnly,
    Uncorroborated,
    HighConfUncorroborated,
    Reciprocal,
    Expired,
}

impl RelationshipStudioRisk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AiOnly => "ai_only",
            Self::Uncorroborated => "uncorroborated",
            Self::HighConfUncorroborated => "high_conf_uncorroborated",
            Self::Reciprocal => "reciprocal",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "ai_only" => Some(Self::AiOnly),
            "uncorroborated" => Some(Self::Uncorroborated),
            "high_conf_uncorroborated" => Some(Self::HighConfUncorroborated),
            "reciprocal" => Some(Self::Reciprocal),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }
}

/// Count of visible relationships for one kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationshipKindCount {
    pub kind: String,
    pub count: usize,
}

/// Count of visible relationships for one provenance badge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationshipProvenanceCount {
    pub provenance: String,
    pub badge: String,
    pub count: usize,
}

/// KPI strip computed on visible relationships before table filters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RelationshipStudioSummary {
    pub total_relationships: usize,
    pub corroborated_count: usize,
    pub uncorroborated_count: usize,
    pub ai_only_count: usize,
    pub reciprocal_pair_count: usize,
    pub average_confidence: f64,
    pub by_kind: Vec<RelationshipKindCount>,
    pub by_provenance: Vec<RelationshipProvenanceCount>,
}

/// One Entity-Kind × Entity-Kind heatmap cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdjacencyMatrixCell {
    pub source_kind: String,
    pub target_kind: String,
    pub count: usize,
    pub corroborated_count: usize,
    pub ai_only_count: usize,
    pub avg_confidence: f64,
}

/// Entity-Kind × Entity-Kind co-link heatmap.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RelationshipAdjacencyMatrix {
    pub kinds: Vec<String>,
    pub cells: Vec<AdjacencyMatrixCell>,
}

/// One first-class relationship intelligence row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelationshipIntelRow {
    pub id: Uuid,
    pub kind: String,
    pub source_id: Uuid,
    pub source_label: String,
    pub source_kind: String,
    pub target_id: Uuid,
    pub target_label: String,
    pub target_kind: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: f64,
    pub marking: Marking,
    pub valid_from: Option<Timestamp>,
    pub valid_until: Option<Timestamp>,
    pub created_at: Timestamp,
    pub corroborating_evidence_count: usize,
    pub has_reciprocal: bool,
    pub risk_flags: Vec<String>,
    pub rationale: Option<String>,
}

/// Full read-only relationship studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelationshipStudioView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub total_visible_relationships: usize,
    pub filtered_count: usize,
    pub truncated: bool,
    pub summary: RelationshipStudioSummary,
    pub adjacency_matrix: RelationshipAdjacencyMatrix,
    pub relationships: Vec<RelationshipIntelRow>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_relationship_studio_spec(
    request: &RelationshipStudioRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<RelationshipStudioSpec, RelationshipStudioError> {
    let kinds = parse_kind_filter(request.kind.as_deref());
    let source_kind = parse_optional_kind(request.source_kind.as_deref());
    let target_kind = parse_optional_kind(request.target_kind.as_deref());
    let provenances = parse_provenance_filter(request.provenance.as_deref())?;
    let min_confidence = parse_min_confidence_filter(request.min_confidence.as_deref())?;
    let uncorroborated_only = parse_bool_filter(request.uncorroborated_only.as_deref())?;
    let risks = parse_risk_filter(request.risk.as_deref())?;
    let q = parse_query_filter(request.q.as_deref())?;
    let limit = parse_limit(request.limit.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            RelationshipStudioError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(RelationshipStudioSpec {
        as_of,
        known_at,
        kinds,
        source_kind,
        target_kind,
        provenances,
        min_confidence,
        uncorroborated_only,
        risks,
        q,
        limit,
        marking_ceiling,
    })
}

/// Builds the read-only relationship studio view.
///
/// `reference_time` is the explicit expired-edge clock so unit tests stay
/// deterministic. Callers pass `as_of` when present, otherwise `Utc::now()`.
pub fn build_relationship_studio(
    data: &InvestigationData,
    spec: &RelationshipStudioSpec,
    reference_time: DateTime<Utc>,
) -> Result<RelationshipStudioView, RelationshipStudioError> {
    if !(MIN_RELATIONSHIP_STUDIO_LIMIT..=MAX_RELATIONSHIP_STUDIO_LIMIT).contains(&spec.limit) {
        return Err(RelationshipStudioError::bad_request(format!(
            "limit must be in {MIN_RELATIONSHIP_STUDIO_LIMIT}..={MAX_RELATIONSHIP_STUDIO_LIMIT}"
        )));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(RelationshipStudioError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let rows = assemble_rows(&visible, spec, reference_time);
    let summary = build_summary(&rows);
    let adjacency_matrix = build_adjacency_matrix(&rows);
    let mut filtered = filter_rows(rows, spec);
    sort_rows(&mut filtered);
    let filtered_count = filtered.len();
    let truncated = filtered_count > spec.limit;
    filtered.truncate(spec.limit);
    Ok(RelationshipStudioView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        total_visible_relationships: summary.total_relationships,
        filtered_count,
        truncated,
        summary,
        adjacency_matrix,
        relationships: filtered,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a relationship payload to JSON for leak tests. Never panics.
pub fn relationship_studio_json_for_leak_check(view: &RelationshipStudioView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_kind_filter(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut kinds = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        kinds.push(trimmed.to_ascii_lowercase());
    }
    kinds.sort();
    kinds.dedup();
    kinds
}

fn parse_optional_kind(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
}

fn parse_provenance_filter(
    raw: Option<&str>,
) -> Result<Vec<RelationshipStudioProvenance>, RelationshipStudioError> {
    parse_csv_filter(raw, "provenance", RelationshipStudioProvenance::parse)
}

fn parse_risk_filter(
    raw: Option<&str>,
) -> Result<Vec<RelationshipStudioRisk>, RelationshipStudioError> {
    parse_csv_filter(raw, "risk", RelationshipStudioRisk::parse)
}

fn parse_csv_filter<T: Ord>(
    raw: Option<&str>,
    name: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Vec<T>, RelationshipStudioError> {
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
            return Err(RelationshipStudioError::bad_request(format!(
                "unknown {name} {trimmed:?}"
            )));
        };
        values.push(parsed);
    }
    values.sort();
    values.dedup();
    Ok(values)
}

fn parse_min_confidence_filter(raw: Option<&str>) -> Result<Option<f64>, RelationshipStudioError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed.parse().map_err(|_| {
        RelationshipStudioError::bad_request(format!("invalid min_confidence {trimmed:?}"))
    })?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(RelationshipStudioError::bad_request(
            "min_confidence must be a finite number in 0.0..=1.0",
        ));
    }
    Ok(Some(value))
}

fn parse_bool_filter(raw: Option<&str>) -> Result<bool, RelationshipStudioError> {
    let Some(raw) = raw else {
        return Ok(false);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(false),
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        other => Err(RelationshipStudioError::bad_request(format!(
            "uncorroborated_only must be true or false, got {other:?}"
        ))),
    }
}

fn parse_query_filter(raw: Option<&str>) -> Result<Option<String>, RelationshipStudioError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_RELATIONSHIP_STUDIO_QUERY_LEN {
        return Err(RelationshipStudioError::bad_request(format!(
            "q must be at most {MAX_RELATIONSHIP_STUDIO_QUERY_LEN} characters"
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_limit(raw: Option<&str>) -> Result<usize, RelationshipStudioError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_RELATIONSHIP_STUDIO_LIMIT);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_RELATIONSHIP_STUDIO_LIMIT);
    }
    let parsed: usize = trimmed
        .parse()
        .map_err(|_| RelationshipStudioError::bad_request(format!("invalid limit {trimmed:?}")))?;
    if !(MIN_RELATIONSHIP_STUDIO_LIMIT..=MAX_RELATIONSHIP_STUDIO_LIMIT).contains(&parsed) {
        return Err(RelationshipStudioError::bad_request(format!(
            "limit must be in {MIN_RELATIONSHIP_STUDIO_LIMIT}..={MAX_RELATIONSHIP_STUDIO_LIMIT}"
        )));
    }
    Ok(parsed)
}

fn prepare_visible_data(
    data: &InvestigationData,
    spec: &RelationshipStudioSpec,
) -> InvestigationData {
    let redacted = match spec.marking_ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    };
    let mut snapshot = match spec.as_of {
        Some(valid_at) => snapshot_as_of(&redacted, TemporalQuery::new(valid_at, spec.known_at)),
        None => redacted,
    };
    if let Some(ceiling) = spec.known_at {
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
}

fn assemble_rows(
    data: &InvestigationData,
    spec: &RelationshipStudioSpec,
    reference_time: DateTime<Utc>,
) -> Vec<RelationshipIntelRow> {
    let entities: HashMap<Uuid, &Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let visible_sources: HashSet<Uuid> = data.sources.iter().map(|source| source.id).collect();
    let reverse_pairs: HashSet<(Uuid, Uuid)> = data
        .relationships
        .iter()
        .map(|relationship| (relationship.to_id, relationship.from_id))
        .collect();
    let clock = spec.as_of.unwrap_or(reference_time);
    let mut rows = Vec::new();
    for relationship in &data.relationships {
        let Some(source) = entities.get(&relationship.from_id).copied() else {
            continue;
        };
        let Some(target) = entities.get(&relationship.to_id).copied() else {
            continue;
        };
        if spec.as_of.is_some() && !relationship_active_at(relationship, clock) {
            continue;
        }
        rows.push(build_row(
            data,
            relationship,
            source,
            target,
            &visible_sources,
            &reverse_pairs,
            clock,
        ));
    }
    rows
}

fn relationship_active_at(relationship: &Relationship, at: Timestamp) -> bool {
    ValidityWindow {
        valid_from: relationship.valid_from,
        valid_to: relationship.valid_to,
    }
    .is_active_at(at)
}

fn build_row(
    data: &InvestigationData,
    relationship: &Relationship,
    source: &Entity,
    target: &Entity,
    visible_sources: &HashSet<Uuid>,
    reverse_pairs: &HashSet<(Uuid, Uuid)>,
    clock: Timestamp,
) -> RelationshipIntelRow {
    let corroborating_evidence_count =
        corroborating_evidence_count(relationship, source, target, visible_sources);
    let confidence = confidence_score(relationship.confidence);
    let provenance = RelationshipStudioProvenance::from_provenance(relationship.provenance);
    let has_reciprocal = reverse_pairs.contains(&(relationship.from_id, relationship.to_id));
    let expired = relationship.valid_to.is_some_and(|until| clock > until)
        || relationship.valid_from.is_some_and(|from| clock < from);
    let mut risk_flags = Vec::new();
    if provenance == RelationshipStudioProvenance::Ai {
        risk_flags.push(RelationshipStudioRisk::AiOnly.as_str().to_string());
    }
    if corroborating_evidence_count == 0 {
        risk_flags.push(RelationshipStudioRisk::Uncorroborated.as_str().to_string());
        if confidence >= HIGH_CONFIDENCE_UNCORROBORATED {
            risk_flags.push(
                RelationshipStudioRisk::HighConfUncorroborated
                    .as_str()
                    .to_string(),
            );
        }
    }
    if expired {
        risk_flags.push(RelationshipStudioRisk::Expired.as_str().to_string());
    }
    let rationale = {
        let notes = relationship.notes.trim();
        if notes.is_empty() {
            None
        } else {
            Some(notes.to_string())
        }
    };
    RelationshipIntelRow {
        id: relationship.id,
        kind: relationship.kind.clone(),
        source_id: source.id,
        source_label: source.display_name().to_string(),
        source_kind: source.kind.as_str().to_string(),
        target_id: target.id,
        target_label: target.display_name().to_string(),
        target_kind: target.kind.as_str().to_string(),
        provenance: relationship.provenance.as_str().to_string(),
        provenance_badge: provenance.badge().to_string(),
        confidence,
        marking: relationship_marking(data, source, target),
        valid_from: relationship.valid_from,
        valid_until: relationship.valid_to,
        created_at: relationship.created_at,
        corroborating_evidence_count,
        has_reciprocal,
        risk_flags,
        rationale,
    }
}

fn corroborating_evidence_count(
    relationship: &Relationship,
    source: &Entity,
    target: &Entity,
    visible_sources: &HashSet<Uuid>,
) -> usize {
    let mut evidence = BTreeSet::new();
    for source_id in &relationship.source_ids {
        if visible_sources.contains(source_id) {
            evidence.insert(*source_id);
        }
    }
    let source_ids: HashSet<Uuid> = source.source_ids.iter().copied().collect();
    for source_id in &target.source_ids {
        if source_ids.contains(source_id) && visible_sources.contains(source_id) {
            evidence.insert(*source_id);
        }
    }
    evidence.len()
}

fn relationship_marking(data: &InvestigationData, source: &Entity, target: &Entity) -> Marking {
    let case = data.investigation.marking;
    effective_marking(case, source.marking()).restrict(target.marking())
}

fn confidence_score(confidence: Confidence) -> f64 {
    match confidence {
        Confidence::Unknown => 0.0,
        Confidence::Low => 0.25,
        Confidence::Medium => 0.5,
        Confidence::High => 0.75,
        Confidence::Confirmed => 1.0,
    }
}

fn build_summary(rows: &[RelationshipIntelRow]) -> RelationshipStudioSummary {
    let total_relationships = rows.len();
    let corroborated_count = rows
        .iter()
        .filter(|row| row.corroborating_evidence_count > 0)
        .count();
    let uncorroborated_count = total_relationships.saturating_sub(corroborated_count);
    let ai_only_count = rows
        .iter()
        .filter(|row| row.risk_flags.iter().any(|flag| flag == "ai_only"))
        .count();
    let reciprocal_pair_count = count_reciprocal_pairs(rows);
    let average_confidence = if total_relationships == 0 {
        0.0
    } else {
        rows.iter().map(|row| row.confidence).sum::<f64>() / total_relationships as f64
    };
    RelationshipStudioSummary {
        total_relationships,
        corroborated_count,
        uncorroborated_count,
        ai_only_count,
        reciprocal_pair_count,
        average_confidence,
        by_kind: count_by_kind(rows),
        by_provenance: count_by_provenance(rows),
    }
}

fn count_reciprocal_pairs(rows: &[RelationshipIntelRow]) -> usize {
    let pairs: HashSet<(Uuid, Uuid)> = rows
        .iter()
        .map(|row| (row.source_id, row.target_id))
        .collect();
    let mut seen = HashSet::new();
    let mut count = 0;
    for row in rows {
        let forward = (row.source_id, row.target_id);
        let reverse = (row.target_id, row.source_id);
        if forward.0 == forward.1 {
            continue;
        }
        if pairs.contains(&reverse) {
            let key = if forward.0 < forward.1 {
                (forward.0, forward.1)
            } else {
                (forward.1, forward.0)
            };
            if seen.insert(key) {
                count += 1;
            }
        }
    }
    count
}

fn count_by_kind(rows: &[RelationshipIntelRow]) -> Vec<RelationshipKindCount> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.kind.clone()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(kind, count)| RelationshipKindCount { kind, count })
        .collect()
}

fn count_by_provenance(rows: &[RelationshipIntelRow]) -> Vec<RelationshipProvenanceCount> {
    let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for row in rows {
        let entry = counts
            .entry(row.provenance.clone())
            .or_insert((row.provenance_badge.clone(), 0));
        entry.1 += 1;
    }
    counts
        .into_iter()
        .map(|(provenance, (badge, count))| RelationshipProvenanceCount {
            provenance,
            badge,
            count,
        })
        .collect()
}

fn build_adjacency_matrix(rows: &[RelationshipIntelRow]) -> RelationshipAdjacencyMatrix {
    let mut kinds = BTreeSet::new();
    let mut buckets: BTreeMap<(String, String), Vec<&RelationshipIntelRow>> = BTreeMap::new();
    for row in rows {
        kinds.insert(row.source_kind.clone());
        kinds.insert(row.target_kind.clone());
        buckets
            .entry((row.source_kind.clone(), row.target_kind.clone()))
            .or_default()
            .push(row);
    }
    let cells = buckets
        .into_iter()
        .map(|((source_kind, target_kind), members)| {
            let count = members.len();
            let corroborated_count = members
                .iter()
                .filter(|row| row.corroborating_evidence_count > 0)
                .count();
            let ai_only_count = members
                .iter()
                .filter(|row| row.risk_flags.iter().any(|flag| flag == "ai_only"))
                .count();
            let avg_confidence = if count == 0 {
                0.0
            } else {
                members.iter().map(|row| row.confidence).sum::<f64>() / count as f64
            };
            AdjacencyMatrixCell {
                source_kind,
                target_kind,
                count,
                corroborated_count,
                ai_only_count,
                avg_confidence,
            }
        })
        .collect();
    RelationshipAdjacencyMatrix {
        kinds: kinds.into_iter().collect(),
        cells,
    }
}

fn filter_rows(
    rows: Vec<RelationshipIntelRow>,
    spec: &RelationshipStudioSpec,
) -> Vec<RelationshipIntelRow> {
    rows.into_iter()
        .filter(|row| row_matches(row, spec))
        .collect()
}

fn row_matches(row: &RelationshipIntelRow, spec: &RelationshipStudioSpec) -> bool {
    if !spec.kinds.is_empty() && !spec.kinds.iter().any(|kind| kind == &row.kind) {
        return false;
    }
    if let Some(source_kind) = spec.source_kind.as_deref()
        && row.source_kind != source_kind
    {
        return false;
    }
    if let Some(target_kind) = spec.target_kind.as_deref()
        && row.target_kind != target_kind
    {
        return false;
    }
    if !spec.provenances.is_empty() {
        let Some(parsed) = RelationshipStudioProvenance::parse(&row.provenance)
            .or_else(|| RelationshipStudioProvenance::parse(&row.provenance_badge))
        else {
            return false;
        };
        if !spec.provenances.contains(&parsed) {
            return false;
        }
    }
    if let Some(min_confidence) = spec.min_confidence
        && row.confidence < min_confidence
    {
        return false;
    }
    if spec.uncorroborated_only && row.corroborating_evidence_count > 0 {
        return false;
    }
    if !spec.risks.is_empty() && !risk_matches(row, &spec.risks) {
        return false;
    }
    if let Some(query) = spec.q.as_deref()
        && !row_matches_query(row, query)
    {
        return false;
    }
    true
}

fn risk_matches(row: &RelationshipIntelRow, risks: &[RelationshipStudioRisk]) -> bool {
    risks.iter().any(|risk| match risk {
        RelationshipStudioRisk::Reciprocal => row.has_reciprocal,
        other => row.risk_flags.iter().any(|flag| flag == other.as_str()),
    })
}

fn row_matches_query(row: &RelationshipIntelRow, query: &str) -> bool {
    let needle = query.to_ascii_lowercase();
    let rationale = row.rationale.as_deref().unwrap_or("");
    [
        row.kind.as_str(),
        row.source_label.as_str(),
        row.target_label.as_str(),
        rationale,
    ]
    .iter()
    .any(|value| value.to_ascii_lowercase().contains(&needle))
}

fn sort_rows(rows: &mut [RelationshipIntelRow]) {
    rows.sort_by(|left, right| {
        right
            .corroborating_evidence_count
            .cmp(&left.corroborating_evidence_count)
            .then_with(|| right.confidence.total_cmp(&left.confidence))
            .then_with(|| left.id.cmp(&right.id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Fields;
    use crate::model::entity::EntityKind;
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::{Source, SourceKind};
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

    fn source(data: &InvestigationData, seq: u128, retrieved_at: Timestamp) -> Source {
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
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        kind: EntityKind,
        value: &str,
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
            kind,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids,
            created_at,
            updated_at: created_at,
        }
    }

    struct RelateFixture<'a> {
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        kind: &'a str,
        provenance: Provenance,
        confidence: Confidence,
        source_ids: Vec<Uuid>,
        notes: &'a str,
        valid_to: Option<Timestamp>,
    }

    fn relate(data: &InvestigationData, fixture: RelateFixture<'_>) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + fixture.seq as u128),
            investigation_id: data.investigation.id,
            seq: fixture.seq,
            from_id: fixture.from_id,
            to_id: fixture.to_id,
            kind: fixture.kind.into(),
            provenance: fixture.provenance,
            confidence: fixture.confidence,
            notes: fixture.notes.into(),
            source_ids: fixture.source_ids,
            created_at: stamp(2),
            valid_from: Some(stamp(2)),
            valid_to: fixture.valid_to,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "rel-case", Marking::TlpGreen);
        data.sources.push(source(&data, 10, stamp(1)));
        data.sources.push(source(&data, 11, stamp(2)));
        let domain = entity(
            &data,
            1,
            EntityKind::Domain,
            "hub.example",
            None,
            vec![Uuid::from_u128(10)],
            stamp(1),
        );
        let ip = entity(
            &data,
            2,
            EntityKind::Ip,
            "192.0.2.10",
            None,
            vec![Uuid::from_u128(10)],
            stamp(1),
        );
        let org = entity(
            &data,
            3,
            EntityKind::Organization,
            "Example Org",
            None,
            vec![Uuid::from_u128(11)],
            stamp(1),
        );
        let ai = entity(
            &data,
            4,
            EntityKind::Domain,
            "ai-only.example",
            None,
            Vec::new(),
            stamp(2),
        );
        let red = entity(
            &data,
            5,
            EntityKind::Domain,
            "secret-red.example",
            Some("tlp:red"),
            vec![Uuid::from_u128(10)],
            stamp(2),
        );
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 1,
                from_id: domain.id,
                to_id: ip.id,
                kind: "resolves_to",
                provenance: Provenance::Collected,
                confidence: Confidence::High,
                source_ids: vec![Uuid::from_u128(10)],
                notes: "collected dns",
                valid_to: None,
            },
        ));
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 2,
                from_id: ip.id,
                to_id: domain.id,
                kind: "reverse_dns",
                provenance: Provenance::Collected,
                confidence: Confidence::Medium,
                source_ids: vec![Uuid::from_u128(10)],
                notes: "",
                valid_to: None,
            },
        ));
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 3,
                from_id: domain.id,
                to_id: org.id,
                kind: "operated_by",
                provenance: Provenance::Analyst,
                confidence: Confidence::High,
                source_ids: Vec::new(),
                notes: "analyst assertion",
                valid_to: None,
            },
        ));
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 4,
                from_id: domain.id,
                to_id: ai.id,
                kind: "alias_of",
                provenance: Provenance::Agent,
                confidence: Confidence::High,
                source_ids: Vec::new(),
                notes: "ai inference",
                valid_to: None,
            },
        ));
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 5,
                from_id: domain.id,
                to_id: red.id,
                kind: "alias_of",
                provenance: Provenance::Collected,
                confidence: Confidence::Confirmed,
                source_ids: vec![Uuid::from_u128(10)],
                notes: "hidden alias",
                valid_to: None,
            },
        ));
        data.relationships.push(relate(
            &data,
            RelateFixture {
                seq: 6,
                from_id: org.id,
                to_id: domain.id,
                kind: "operated_by",
                provenance: Provenance::External,
                confidence: Confidence::Low,
                source_ids: vec![Uuid::from_u128(11)],
                notes: "expired extracted",
                valid_to: Some(stamp(5)),
            },
        ));
        data.entities.extend([domain, ip, org, ai, red]);
        data
    }

    fn default_spec() -> RelationshipStudioSpec {
        RelationshipStudioSpec::default()
    }

    #[test]
    fn relationship_studio_is_deterministic_and_ranks_visible_edges() {
        let data = seeded_case();
        let first = build_relationship_studio(&data, &default_spec(), reference()).expect("studio");
        let second =
            build_relationship_studio(&data, &default_spec(), reference()).expect("studio");
        assert_eq!(first, second);
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
        assert_eq!(first.total_visible_relationships, 6);
        assert!(first.summary.reciprocal_pair_count >= 1);
        assert!(first.summary.ai_only_count >= 1);
        assert!(!first.adjacency_matrix.kinds.is_empty());
        assert!(!first.adjacency_matrix.cells.is_empty());
        let scores: Vec<(usize, f64, Uuid)> = first
            .relationships
            .iter()
            .map(|row| (row.corroborating_evidence_count, row.confidence, row.id))
            .collect();
        let mut expected = scores.clone();
        expected.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| right.1.total_cmp(&left.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        assert_eq!(scores, expected);
        assert!(
            first
                .relationships
                .iter()
                .any(|row| row.provenance_badge == "AI"
                    && row.risk_flags.iter().any(|flag| flag == "ai_only"))
        );
        assert!(
            first
                .relationships
                .iter()
                .any(|row| row.has_reciprocal && row.kind == "resolves_to")
        );
        assert!(
            first
                .relationships
                .iter()
                .any(|row| row.risk_flags.iter().any(|flag| flag == "expired"))
        );
        assert!(first.relationships.iter().any(|row| {
            row.risk_flags
                .iter()
                .any(|flag| flag == "high_conf_uncorroborated")
        }));
    }

    #[test]
    fn tlp_redacts_before_search_and_hides_red_labels() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        spec.q = Some("secret-red".into());
        let view = build_relationship_studio(&data, &spec, reference()).expect("redacted");
        let json = relationship_studio_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(105).to_string()));
        assert_eq!(view.filtered_count, 0);
        assert_eq!(view.total_visible_relationships, 5);
    }

    #[test]
    fn investigation_above_ceiling_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = build_relationship_studio(&data, &spec, reference()).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn query_filters_and_limit_are_validated() {
        let request = RelationshipStudioRequest {
            provenance: Some("rumour".into()),
            ..RelationshipStudioRequest::default()
        };
        let error =
            validate_relationship_studio_spec(&request, None, None).expect_err("provenance");
        assert!(error.to_string().contains("unknown provenance"));
        let request = RelationshipStudioRequest {
            risk: Some("spicy".into()),
            ..RelationshipStudioRequest::default()
        };
        let error = validate_relationship_studio_spec(&request, None, None).expect_err("risk");
        assert!(error.to_string().contains("unknown risk"));
        let request = RelationshipStudioRequest {
            min_confidence: Some("NaN".into()),
            ..RelationshipStudioRequest::default()
        };
        let error =
            validate_relationship_studio_spec(&request, None, None).expect_err("confidence");
        assert!(error.to_string().contains("min_confidence"));
        let request = RelationshipStudioRequest {
            min_confidence: Some("1.5".into()),
            ..RelationshipStudioRequest::default()
        };
        assert!(validate_relationship_studio_spec(&request, None, None).is_err());
        let request = RelationshipStudioRequest {
            q: Some("x".repeat(201)),
            ..RelationshipStudioRequest::default()
        };
        let error = validate_relationship_studio_spec(&request, None, None).expect_err("q");
        assert!(error.to_string().contains("q must be at most"));
        let request = RelationshipStudioRequest {
            limit: Some("0".into()),
            ..RelationshipStudioRequest::default()
        };
        assert!(validate_relationship_studio_spec(&request, None, None).is_err());
        let request = RelationshipStudioRequest {
            limit: Some("501".into()),
            ..RelationshipStudioRequest::default()
        };
        assert!(validate_relationship_studio_spec(&request, None, None).is_err());
        let request = RelationshipStudioRequest {
            uncorroborated_only: Some("maybe".into()),
            ..RelationshipStudioRequest::default()
        };
        assert!(validate_relationship_studio_spec(&request, None, None).is_err());
    }

    #[test]
    fn filters_apply_after_redaction_and_limit_truncates() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        spec.provenances = vec![RelationshipStudioProvenance::Ai];
        spec.uncorroborated_only = true;
        spec.risks = vec![RelationshipStudioRisk::AiOnly];
        spec.limit = 1;
        let view = build_relationship_studio(&data, &spec, reference()).expect("filtered");
        assert_eq!(view.filtered_count, 1);
        assert_eq!(view.relationships.len(), 1);
        assert_eq!(view.relationships[0].provenance_badge, "AI");
        spec.limit = 1;
        spec.provenances.clear();
        spec.uncorroborated_only = false;
        spec.risks.clear();
        spec.q = Some("hub.example".into());
        let searched = build_relationship_studio(&data, &spec, reference()).expect("search");
        assert!(searched.filtered_count >= 1);
        assert!(searched.truncated);
        assert_eq!(searched.relationships.len(), 1);
    }

    #[test]
    fn heatmap_cell_kinds_match_source_and_target_filters() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.source_kind = Some("domain".into());
        spec.target_kind = Some("ip".into());
        let view = build_relationship_studio(&data, &spec, reference()).expect("heatmap");
        assert!(
            view.relationships
                .iter()
                .all(|row| row.source_kind == "domain" && row.target_kind == "ip")
        );
        assert!(
            view.adjacency_matrix
                .cells
                .iter()
                .any(|cell| cell.source_kind == "domain" && cell.target_kind == "ip")
        );
    }

    #[test]
    fn as_of_hides_expired_edges_and_known_at_hides_later_records() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.as_of = Some(stamp(10));
        let view = build_relationship_studio(&data, &spec, stamp(10)).expect("as_of");
        assert!(
            view.relationships
                .iter()
                .all(|row| !row.risk_flags.iter().any(|flag| flag == "expired"))
        );
        spec.as_of = None;
        spec.known_at = Some(stamp(1));
        let known = build_relationship_studio(&data, &spec, reference()).expect("known_at");
        assert_eq!(known.total_visible_relationships, 0);
    }
}
