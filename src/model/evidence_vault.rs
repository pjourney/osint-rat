//! Evidence Vault & Forensic Artifact Explorer Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies the marking ceiling **first**, then optional bi-temporal
//! [`snapshot_as_of`] / `known_at` filtering, and computes every digest cluster,
//! NATO cell, linked-object count, and `q` match strictly on post-redaction visible
//! records so hidden evidence or hidden linked entities can never leak as an
//! existence oracle.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{AdmiraltyRating, InfoCredibility, SourceReliability};
use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::hypothesis::{EvidenceKind, Hypothesis, HypothesisEvidence};
use super::marking::Marking;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for `limit`.
pub const MIN_EVIDENCE_VAULT_LIMIT: usize = 1;

/// Inclusive upper bound for `limit`.
pub const MAX_EVIDENCE_VAULT_LIMIT: usize = 500;

/// Default row budget when `limit` is omitted.
pub const DEFAULT_EVIDENCE_VAULT_LIMIT: usize = 200;

/// Maximum length of the post-redaction `q` search string.
pub const MAX_EVIDENCE_VAULT_QUERY_LEN: usize = 200;

/// Inclusive lower bound for `stale_days`.
pub const MIN_EVIDENCE_VAULT_STALE_DAYS: i64 = 1;

/// Inclusive upper bound for `stale_days`.
pub const MAX_EVIDENCE_VAULT_STALE_DAYS: i64 = 3650;

/// Default stale-artifact threshold when `stale_days` is omitted.
pub const DEFAULT_EVIDENCE_VAULT_STALE_DAYS: i64 = 90;

/// Maximum characters kept in a forensic excerpt.
pub const MAX_EVIDENCE_VAULT_EXCERPT_CHARS: usize = 280;

/// Maximum characters kept in a title preview.
pub const MAX_EVIDENCE_VAULT_TITLE_CHARS: usize = 160;

/// Maximum linked entities returned on one artifact row.
pub const MAX_EVIDENCE_VAULT_LINKED_ENTITIES: usize = 12;

const GENERIC_NOT_FOUND: &str = "investigation not found";

/// Unvalidated query parameters for `GET …/evidence/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct EvidenceVaultRequest {
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub stale_days: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub nato_reliability: Option<String>,
    #[serde(default)]
    pub flag: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated evidence-vault specification.
#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceVaultSpec {
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub stale_days: i64,
    pub provenances: Vec<EvidenceVaultProvenance>,
    pub sources: Vec<String>,
    pub nato_reliabilities: Vec<SourceReliability>,
    pub flags: Vec<EvidenceVaultFlag>,
    pub q: Option<String>,
    pub limit: usize,
    pub marking_ceiling: Option<Marking>,
}

impl Default for EvidenceVaultSpec {
    fn default() -> Self {
        Self {
            as_of: None,
            known_at: None,
            stale_days: DEFAULT_EVIDENCE_VAULT_STALE_DAYS,
            provenances: Vec::new(),
            sources: Vec::new(),
            nato_reliabilities: Vec::new(),
            flags: Vec::new(),
            q: None,
            limit: DEFAULT_EVIDENCE_VAULT_LIMIT,
            marking_ceiling: None,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvidenceVaultError {
    BadRequest(String),
    NotFound(String),
}

impl EvidenceVaultError {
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

impl std::fmt::Display for EvidenceVaultError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for EvidenceVaultError {}

/// Provenance facet accepted by the studio filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceVaultProvenance {
    Collected,
    Extracted,
    Analyst,
    Ai,
}

impl EvidenceVaultProvenance {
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

/// Forensic flag accepted by the studio filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceVaultFlag {
    Unlinked,
    DuplicateHash,
    UnratedNato,
    WeakNato,
    Stale,
}

impl EvidenceVaultFlag {
    pub const ALL: [EvidenceVaultFlag; 5] = [
        EvidenceVaultFlag::Unlinked,
        EvidenceVaultFlag::DuplicateHash,
        EvidenceVaultFlag::UnratedNato,
        EvidenceVaultFlag::WeakNato,
        EvidenceVaultFlag::Stale,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unlinked => "unlinked",
            Self::DuplicateHash => "duplicate_hash",
            Self::UnratedNato => "unrated_nato",
            Self::WeakNato => "weak_nato",
            Self::Stale => "stale",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "unlinked" => Some(Self::Unlinked),
            "duplicate_hash" => Some(Self::DuplicateHash),
            "unrated_nato" => Some(Self::UnratedNato),
            "weak_nato" => Some(Self::WeakNato),
            "stale" => Some(Self::Stale),
            _ => None,
        }
    }
}

/// Count of visible artifacts for one collector/source name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCount {
    pub source: String,
    pub count: usize,
}

/// Count of visible artifacts for one provenance badge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceCount {
    pub provenance: String,
    pub badge: String,
    pub count: usize,
}

/// One NATO Admiralty reliability × credibility cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NatoCellCount {
    pub reliability: String,
    pub credibility: String,
    pub code: String,
    pub count: usize,
}

/// KPI strip computed on visible artifacts before table filters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EvidenceVaultSummary {
    pub total_evidence: usize,
    pub hashed_count: usize,
    pub duplicate_hash_group_count: usize,
    pub unlinked_count: usize,
    pub nato_graded_count: usize,
    pub weak_nato_count: usize,
    pub stale_count: usize,
    pub by_source: Vec<SourceCount>,
    pub by_provenance: Vec<ProvenanceCount>,
    pub nato_matrix: Vec<NatoCellCount>,
}

/// One visible SHA-256 cluster with two or more artifacts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateHashGroup {
    pub content_hash: String,
    pub count: usize,
    pub evidence_ids: Vec<Uuid>,
}

/// One visible entity linked to an artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceLinkedEntity {
    pub id: Uuid,
    pub label: String,
    pub kind: String,
}

/// One first-class forensic artifact row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceVaultItem {
    pub id: Uuid,
    pub source: String,
    pub title: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub marking: Marking,
    pub collected_at: Timestamp,
    pub created_at: Timestamp,
    pub content_hash: Option<String>,
    pub content_bytes: usize,
    pub locator: Option<String>,
    pub nato_reliability: Option<String>,
    pub nato_credibility: Option<String>,
    pub nato_code: Option<String>,
    pub linked_entities: Vec<EvidenceLinkedEntity>,
    pub linked_relationship_count: usize,
    pub linked_hypothesis_count: usize,
    pub flags: Vec<String>,
    pub excerpt: Option<String>,
}

/// Full read-only evidence vault payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceVaultView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub stale_days: i64,
    pub total_visible_evidence: usize,
    pub filtered_count: usize,
    pub truncated: bool,
    pub summary: EvidenceVaultSummary,
    pub duplicate_groups: Vec<DuplicateHashGroup>,
    pub items: Vec<EvidenceVaultItem>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_evidence_vault_spec(
    request: &EvidenceVaultRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<EvidenceVaultSpec, EvidenceVaultError> {
    let stale_days = parse_stale_days(request.stale_days.as_deref())?;
    let provenances = parse_provenance_filter(request.provenance.as_deref())?;
    let sources = parse_source_filter(request.source.as_deref());
    let nato_reliabilities = parse_nato_filter(request.nato_reliability.as_deref())?;
    let flags = parse_flag_filter(request.flag.as_deref())?;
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
            EvidenceVaultError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(EvidenceVaultSpec {
        as_of,
        known_at,
        stale_days,
        provenances,
        sources,
        nato_reliabilities,
        flags,
        q,
        limit,
        marking_ceiling,
    })
}

/// Builds the read-only evidence vault view.
///
/// `reference_time` is the explicit stale-artifact clock so unit tests stay
/// deterministic. Callers pass `as_of` when present, otherwise `Utc::now()`.
pub fn build_evidence_vault(
    data: &InvestigationData,
    spec: &EvidenceVaultSpec,
    reference_time: DateTime<Utc>,
) -> Result<EvidenceVaultView, EvidenceVaultError> {
    if !(MIN_EVIDENCE_VAULT_LIMIT..=MAX_EVIDENCE_VAULT_LIMIT).contains(&spec.limit) {
        return Err(EvidenceVaultError::bad_request(format!(
            "limit must be in {MIN_EVIDENCE_VAULT_LIMIT}..={MAX_EVIDENCE_VAULT_LIMIT}"
        )));
    }
    if !(MIN_EVIDENCE_VAULT_STALE_DAYS..=MAX_EVIDENCE_VAULT_STALE_DAYS).contains(&spec.stale_days) {
        return Err(EvidenceVaultError::bad_request(format!(
            "stale_days must be in {MIN_EVIDENCE_VAULT_STALE_DAYS}..={MAX_EVIDENCE_VAULT_STALE_DAYS}"
        )));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(EvidenceVaultError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let clock = spec.as_of.unwrap_or(reference_time);
    let items = assemble_items(&visible, spec, clock);
    let summary = build_summary(&items);
    let duplicate_groups = build_duplicate_groups(&items);
    let mut filtered = filter_items(items, spec);
    sort_items(&mut filtered);
    let filtered_count = filtered.len();
    let truncated = filtered_count > spec.limit;
    filtered.truncate(spec.limit);
    Ok(EvidenceVaultView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        stale_days: spec.stale_days,
        total_visible_evidence: summary.total_evidence,
        filtered_count,
        truncated,
        summary,
        duplicate_groups,
        items: filtered,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes an evidence-vault payload to JSON for leak tests. Never panics.
pub fn evidence_vault_json_for_leak_check(view: &EvidenceVaultView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_stale_days(raw: Option<&str>) -> Result<i64, EvidenceVaultError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_EVIDENCE_VAULT_STALE_DAYS);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_EVIDENCE_VAULT_STALE_DAYS);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| EvidenceVaultError::bad_request(format!("invalid stale_days {trimmed:?}")))?;
    if !(MIN_EVIDENCE_VAULT_STALE_DAYS..=MAX_EVIDENCE_VAULT_STALE_DAYS).contains(&parsed) {
        return Err(EvidenceVaultError::bad_request(format!(
            "stale_days must be in {MIN_EVIDENCE_VAULT_STALE_DAYS}..={MAX_EVIDENCE_VAULT_STALE_DAYS}"
        )));
    }
    Ok(parsed)
}

fn parse_source_filter(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        sources.push(trimmed.to_ascii_lowercase());
    }
    sources.sort();
    sources.dedup();
    sources
}

fn parse_provenance_filter(
    raw: Option<&str>,
) -> Result<Vec<EvidenceVaultProvenance>, EvidenceVaultError> {
    parse_csv_filter(raw, "provenance", EvidenceVaultProvenance::parse)
}

fn parse_flag_filter(raw: Option<&str>) -> Result<Vec<EvidenceVaultFlag>, EvidenceVaultError> {
    parse_csv_filter(raw, "flag", EvidenceVaultFlag::parse)
}

fn parse_nato_filter(raw: Option<&str>) -> Result<Vec<SourceReliability>, EvidenceVaultError> {
    parse_csv_filter(raw, "nato_reliability", parse_reliability_letter)
}

fn parse_reliability_letter(value: &str) -> Option<SourceReliability> {
    let trimmed = value.trim();
    if trimmed.len() != 1 {
        return None;
    }
    let letter = trimmed.chars().next()?;
    match letter.to_ascii_uppercase() {
        'A' => Some(SourceReliability::A),
        'B' => Some(SourceReliability::B),
        'C' => Some(SourceReliability::C),
        'D' => Some(SourceReliability::D),
        'E' => Some(SourceReliability::E),
        'F' => Some(SourceReliability::F),
        _ => None,
    }
}

fn parse_csv_filter<T: Ord>(
    raw: Option<&str>,
    name: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Vec<T>, EvidenceVaultError> {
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
            return Err(EvidenceVaultError::bad_request(format!(
                "unknown {name} {trimmed:?}"
            )));
        };
        values.push(parsed);
    }
    values.sort();
    values.dedup();
    Ok(values)
}

fn parse_query_filter(raw: Option<&str>) -> Result<Option<String>, EvidenceVaultError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_EVIDENCE_VAULT_QUERY_LEN {
        return Err(EvidenceVaultError::bad_request(format!(
            "q must be at most {MAX_EVIDENCE_VAULT_QUERY_LEN} characters"
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_limit(raw: Option<&str>) -> Result<usize, EvidenceVaultError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_EVIDENCE_VAULT_LIMIT);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_EVIDENCE_VAULT_LIMIT);
    }
    let parsed: usize = trimmed
        .parse()
        .map_err(|_| EvidenceVaultError::bad_request(format!("invalid limit {trimmed:?}")))?;
    if !(MIN_EVIDENCE_VAULT_LIMIT..=MAX_EVIDENCE_VAULT_LIMIT).contains(&parsed) {
        return Err(EvidenceVaultError::bad_request(format!(
            "limit must be in {MIN_EVIDENCE_VAULT_LIMIT}..={MAX_EVIDENCE_VAULT_LIMIT}"
        )));
    }
    Ok(parsed)
}

fn prepare_visible_data(data: &InvestigationData, spec: &EvidenceVaultSpec) -> InvestigationData {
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
}

struct ArtifactIndex<'a> {
    hash_counts: HashMap<String, usize>,
    entities_by_source: HashMap<Uuid, Vec<&'a Entity>>,
    relationship_counts: HashMap<Uuid, usize>,
    hypothesis_counts: HashMap<Uuid, usize>,
}

fn assemble_items(
    data: &InvestigationData,
    spec: &EvidenceVaultSpec,
    clock: Timestamp,
) -> Vec<EvidenceVaultItem> {
    let index = ArtifactIndex {
        hash_counts: hash_cluster_counts(&data.sources),
        entities_by_source: entities_by_source(&data.entities),
        relationship_counts: relationship_counts_by_source(&data.relationships),
        hypothesis_counts: hypothesis_counts_by_source(&data.hypotheses, &data.hypothesis_evidence),
    };
    data.sources
        .iter()
        .map(|source| build_item(data, source, spec, clock, &index))
        .collect()
}

fn hash_cluster_counts(sources: &[Source]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for source in sources {
        let Some(hash) = normalized_hash(source.content_hash.as_deref()) else {
            continue;
        };
        *counts.entry(hash).or_insert(0) += 1;
    }
    counts
}

fn entities_by_source(entities: &[Entity]) -> HashMap<Uuid, Vec<&Entity>> {
    let mut map: HashMap<Uuid, Vec<&Entity>> = HashMap::new();
    for entity in entities {
        for source_id in &entity.source_ids {
            map.entry(*source_id).or_default().push(entity);
        }
    }
    map
}

fn relationship_counts_by_source(relationships: &[Relationship]) -> HashMap<Uuid, usize> {
    let mut counts: HashMap<Uuid, usize> = HashMap::new();
    for relationship in relationships {
        let mut seen = HashSet::new();
        for source_id in &relationship.source_ids {
            if seen.insert(*source_id) {
                *counts.entry(*source_id).or_insert(0) += 1;
            }
        }
    }
    counts
}

fn hypothesis_counts_by_source(
    hypotheses: &[Hypothesis],
    links: &[HypothesisEvidence],
) -> HashMap<Uuid, usize> {
    let visible: HashSet<Uuid> = hypotheses.iter().map(|hypothesis| hypothesis.id).collect();
    let mut grouped: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for link in links {
        if link.evidence_kind != EvidenceKind::Source {
            continue;
        }
        if !visible.contains(&link.hypothesis_id) {
            continue;
        }
        grouped
            .entry(link.evidence_id)
            .or_default()
            .insert(link.hypothesis_id);
    }
    grouped
        .into_iter()
        .map(|(source_id, ids)| (source_id, ids.len()))
        .collect()
}

fn build_item(
    data: &InvestigationData,
    source: &Source,
    spec: &EvidenceVaultSpec,
    clock: Timestamp,
    index: &ArtifactIndex<'_>,
) -> EvidenceVaultItem {
    let provenance = EvidenceVaultProvenance::from_provenance(source.provenance);
    let content_hash = normalized_hash(source.content_hash.as_deref());
    let linked_entities = linked_entities_for(source.id, &index.entities_by_source);
    let linked_relationship_count = index
        .relationship_counts
        .get(&source.id)
        .copied()
        .unwrap_or(0);
    let linked_hypothesis_count = index
        .hypothesis_counts
        .get(&source.id)
        .copied()
        .unwrap_or(0);
    let flags = artifact_flags(
        source,
        spec,
        clock,
        content_hash.as_deref(),
        &index.hash_counts,
        linked_entities.is_empty()
            && linked_relationship_count == 0
            && linked_hypothesis_count == 0,
    );
    let (nato_reliability, nato_credibility, nato_code) = nato_fields(source.admiralty);
    EvidenceVaultItem {
        id: source.id,
        source: source_name(source),
        title: title_preview(source),
        provenance: provenance.as_str().to_string(),
        provenance_badge: provenance.badge().to_string(),
        marking: effective_marking(
            data.investigation.marking,
            marking_from_fields(&source.fields),
        ),
        collected_at: source.retrieved_at,
        created_at: source.retrieved_at,
        content_hash,
        content_bytes: source.content.len(),
        locator: locator_preview(source),
        nato_reliability,
        nato_credibility,
        nato_code,
        linked_entities,
        linked_relationship_count,
        linked_hypothesis_count,
        flags,
        excerpt: excerpt_preview(source),
    }
}

fn source_name(source: &Source) -> String {
    source
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| source.kind.as_str())
        .to_string()
}

fn title_preview(source: &Source) -> String {
    let title = sanitize_plain(&source.title);
    if !title.trim().is_empty() {
        return truncate_chars(title.trim(), MAX_EVIDENCE_VAULT_TITLE_CHARS);
    }
    if let Some(locator) = locator_preview(source) {
        return truncate_chars(&locator, MAX_EVIDENCE_VAULT_TITLE_CHARS);
    }
    let notes = sanitize_plain(&source.notes);
    if !notes.trim().is_empty() {
        return truncate_chars(notes.trim(), MAX_EVIDENCE_VAULT_TITLE_CHARS);
    }
    truncate_chars(
        sanitize_plain(&source.content).trim(),
        MAX_EVIDENCE_VAULT_TITLE_CHARS,
    )
}

fn locator_preview(source: &Source) -> Option<String> {
    source
        .url
        .as_deref()
        .map(sanitize_plain)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn excerpt_preview(source: &Source) -> Option<String> {
    let content = sanitize_plain(&source.content);
    let notes = sanitize_plain(&source.notes);
    let text = if !content.trim().is_empty() {
        content
    } else if !notes.trim().is_empty() {
        notes
    } else {
        return None;
    };
    Some(truncate_chars(
        text.trim(),
        MAX_EVIDENCE_VAULT_EXCERPT_CHARS,
    ))
}

fn nato_fields(
    admiralty: Option<AdmiraltyRating>,
) -> (Option<String>, Option<String>, Option<String>) {
    match admiralty {
        Some(rating) => (
            Some(rating.reliability.as_str().to_string()),
            Some(rating.credibility.as_str().to_string()),
            Some(rating.as_str().to_string()),
        ),
        None => (None, None, None),
    }
}

fn artifact_flags(
    source: &Source,
    spec: &EvidenceVaultSpec,
    clock: Timestamp,
    content_hash: Option<&str>,
    hash_counts: &HashMap<String, usize>,
    unlinked: bool,
) -> Vec<String> {
    let mut flags = Vec::new();
    if unlinked {
        flags.push(EvidenceVaultFlag::Unlinked.as_str().to_string());
    }
    if content_hash.is_some_and(|hash| hash_counts.get(hash).copied().unwrap_or(0) >= 2) {
        flags.push(EvidenceVaultFlag::DuplicateHash.as_str().to_string());
    }
    match source.admiralty {
        None => flags.push(EvidenceVaultFlag::UnratedNato.as_str().to_string()),
        Some(rating) if is_weak_nato(rating) => {
            flags.push(EvidenceVaultFlag::WeakNato.as_str().to_string());
        }
        Some(_) => {}
    }
    if is_stale(source, spec.stale_days, clock) {
        flags.push(EvidenceVaultFlag::Stale.as_str().to_string());
    }
    flags
}

fn is_weak_nato(rating: AdmiraltyRating) -> bool {
    matches!(
        rating.reliability,
        SourceReliability::E | SourceReliability::F
    ) || matches!(
        rating.credibility,
        InfoCredibility::Five | InfoCredibility::Six
    )
}

fn is_stale(source: &Source, stale_days: i64, clock: Timestamp) -> bool {
    let observed_at = source.last_seen_at.unwrap_or(source.retrieved_at);
    clock.signed_duration_since(observed_at) > Duration::days(stale_days)
}

fn linked_entities_for(
    source_id: Uuid,
    entities_by_source: &HashMap<Uuid, Vec<&Entity>>,
) -> Vec<EvidenceLinkedEntity> {
    let Some(entities) = entities_by_source.get(&source_id) else {
        return Vec::new();
    };
    let mut linked: Vec<EvidenceLinkedEntity> = entities
        .iter()
        .map(|entity| EvidenceLinkedEntity {
            id: entity.id,
            label: sanitize_plain(entity.display_name()),
            kind: entity.kind.as_str().to_string(),
        })
        .collect();
    linked.sort_by(|left, right| {
        left.label
            .cmp(&right.label)
            .then_with(|| left.id.cmp(&right.id))
    });
    linked.truncate(MAX_EVIDENCE_VAULT_LINKED_ENTITIES);
    linked
}

fn build_summary(items: &[EvidenceVaultItem]) -> EvidenceVaultSummary {
    let total_evidence = items.len();
    let hashed_count = items
        .iter()
        .filter(|item| item.content_hash.is_some())
        .count();
    let duplicate_hash_group_count = build_duplicate_groups(items).len();
    let unlinked_count = count_flag(items, EvidenceVaultFlag::Unlinked);
    let nato_graded_count = items.iter().filter(|item| item.nato_code.is_some()).count();
    let weak_nato_count = count_flag(items, EvidenceVaultFlag::WeakNato);
    let stale_count = count_flag(items, EvidenceVaultFlag::Stale);
    EvidenceVaultSummary {
        total_evidence,
        hashed_count,
        duplicate_hash_group_count,
        unlinked_count,
        nato_graded_count,
        weak_nato_count,
        stale_count,
        by_source: count_by_source(items),
        by_provenance: count_by_provenance(items),
        nato_matrix: build_nato_matrix(items),
    }
}

fn count_flag(items: &[EvidenceVaultItem], flag: EvidenceVaultFlag) -> usize {
    items
        .iter()
        .filter(|item| item.flags.iter().any(|value| value == flag.as_str()))
        .count()
}

fn count_by_source(items: &[EvidenceVaultItem]) -> Vec<SourceCount> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *counts.entry(item.source.clone()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(source, count)| SourceCount { source, count })
        .collect()
}

fn count_by_provenance(items: &[EvidenceVaultItem]) -> Vec<ProvenanceCount> {
    let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for item in items {
        let entry = counts
            .entry(item.provenance.clone())
            .or_insert((item.provenance_badge.clone(), 0));
        entry.1 += 1;
    }
    counts
        .into_iter()
        .map(|(provenance, (badge, count))| ProvenanceCount {
            provenance,
            badge,
            count,
        })
        .collect()
}

fn build_nato_matrix(items: &[EvidenceVaultItem]) -> Vec<NatoCellCount> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for reliability in SourceReliability::ALL {
        for credibility in InfoCredibility::ALL {
            counts.insert(
                (
                    reliability.as_str().to_string(),
                    credibility.as_str().to_string(),
                ),
                0,
            );
        }
    }
    for item in items {
        let (Some(reliability), Some(credibility)) = (
            item.nato_reliability.as_ref(),
            item.nato_credibility.as_ref(),
        ) else {
            continue;
        };
        if let Some(count) = counts.get_mut(&(reliability.clone(), credibility.clone())) {
            *count += 1;
        }
    }
    let mut cells = Vec::new();
    for reliability in SourceReliability::ALL {
        for credibility in InfoCredibility::ALL {
            let key = (
                reliability.as_str().to_string(),
                credibility.as_str().to_string(),
            );
            let count = counts.get(&key).copied().unwrap_or(0);
            cells.push(NatoCellCount {
                reliability: reliability.as_str().to_string(),
                credibility: credibility.as_str().to_string(),
                code: format!("{}{}", reliability.as_str(), credibility.as_str()),
                count,
            });
        }
    }
    cells
}

fn build_duplicate_groups(items: &[EvidenceVaultItem]) -> Vec<DuplicateHashGroup> {
    let mut grouped: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
    for item in items {
        let Some(hash) = item.content_hash.as_ref() else {
            continue;
        };
        grouped.entry(hash.clone()).or_default().push(item.id);
    }
    let mut groups = Vec::new();
    for (content_hash, mut evidence_ids) in grouped {
        if evidence_ids.len() < 2 {
            continue;
        }
        evidence_ids.sort();
        groups.push(DuplicateHashGroup {
            count: evidence_ids.len(),
            content_hash,
            evidence_ids,
        });
    }
    groups
}

fn filter_items(items: Vec<EvidenceVaultItem>, spec: &EvidenceVaultSpec) -> Vec<EvidenceVaultItem> {
    items
        .into_iter()
        .filter(|item| item_matches(item, spec))
        .collect()
}

fn item_matches(item: &EvidenceVaultItem, spec: &EvidenceVaultSpec) -> bool {
    if !spec.provenances.is_empty() {
        let Some(parsed) = EvidenceVaultProvenance::parse(&item.provenance)
            .or_else(|| EvidenceVaultProvenance::parse(&item.provenance_badge))
        else {
            return false;
        };
        if !spec.provenances.contains(&parsed) {
            return false;
        }
    }
    if !spec.sources.is_empty()
        && !spec
            .sources
            .iter()
            .any(|source| item.source.eq_ignore_ascii_case(source))
    {
        return false;
    }
    if !spec.nato_reliabilities.is_empty() {
        let Some(letter) = item.nato_reliability.as_deref() else {
            return false;
        };
        let Some(parsed) = parse_reliability_letter(letter) else {
            return false;
        };
        if !spec.nato_reliabilities.contains(&parsed) {
            return false;
        }
    }
    if !spec.flags.is_empty()
        && !spec
            .flags
            .iter()
            .any(|flag| item.flags.iter().any(|value| value == flag.as_str()))
    {
        return false;
    }
    if let Some(query) = spec.q.as_deref()
        && !item_matches_query(item, query)
    {
        return false;
    }
    true
}

fn item_matches_query(item: &EvidenceVaultItem, query: &str) -> bool {
    let needle = query.to_ascii_lowercase();
    let hash = item.content_hash.as_deref().unwrap_or("");
    let locator = item.locator.as_deref().unwrap_or("");
    let excerpt = item.excerpt.as_deref().unwrap_or("");
    let mut haystacks = vec![
        item.title.as_str(),
        item.source.as_str(),
        hash,
        locator,
        excerpt,
    ];
    for entity in &item.linked_entities {
        haystacks.push(entity.label.as_str());
    }
    haystacks
        .iter()
        .any(|value| value.to_ascii_lowercase().contains(&needle))
}

fn sort_items(items: &mut [EvidenceVaultItem]) {
    items.sort_by(|left, right| {
        right
            .collected_at
            .cmp(&left.collected_at)
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn normalized_hash(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut truncated: String = value.chars().take(keep).collect();
    truncated.push('…');
    truncated
}

fn sanitize_plain(input: &str) -> String {
    input
        .chars()
        .filter(|character| *character == '\n' || *character == '\t' || !character.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::{Confidence, Fields};
    use crate::model::entity::EntityKind;
    use crate::model::hypothesis::{EvidenceStance, EvidenceWeight, HypothesisStatus};
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::SourceKind;

    fn stamp(day: u32) -> Timestamp {
        DateTime::parse_from_rfc3339(&format!("2024-01-{day:02}T00:00:00Z"))
            .expect("stamp")
            .with_timezone(&Utc)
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

    struct SourceFixture<'a> {
        seq: u128,
        title: &'a str,
        collector: Option<&'a str>,
        url: Option<&'a str>,
        hash: Option<&'a str>,
        content: &'a str,
        provenance: Provenance,
        retrieved_at: Timestamp,
        last_seen_at: Option<Timestamp>,
        admiralty: Option<AdmiraltyRating>,
        marking: Option<&'a str>,
    }

    fn source(data: &InvestigationData, fixture: SourceFixture<'_>) -> Source {
        let mut fields = Fields::new();
        if let Some(marking) = fixture.marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Source {
            id: Uuid::from_u128(fixture.seq),
            investigation_id: data.investigation.id,
            seq: fixture.seq as i64,
            kind: SourceKind::Dns,
            title: fixture.title.into(),
            url: fixture.url.map(str::to_string),
            retrieved_at: fixture.retrieved_at,
            last_seen_at: fixture.last_seen_at,
            published_at: None,
            author: None,
            collector: fixture.collector.map(str::to_string),
            content_hash: fixture.hash.map(str::to_string),
            snapshot_path: None,
            content: fixture.content.into(),
            fields,
            notes: String::new(),
            provenance: fixture.provenance,
            page_id: None,
            job_id: None,
            admiralty: fixture.admiralty,
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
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
            kind: EntityKind::Domain,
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

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "Vault", Marking::TlpGreen);
        data.sources.push(source(
            &data,
            SourceFixture {
                seq: 10,
                title: "DNS lookup",
                collector: Some("dns"),
                url: Some("dns://hub.example"),
                hash: Some("aaa111"),
                content: "A 192.0.2.10",
                provenance: Provenance::Collected,
                retrieved_at: stamp(10),
                last_seen_at: Some(stamp(18)),
                admiralty: Some(AdmiraltyRating::new(
                    SourceReliability::B,
                    InfoCredibility::Two,
                )),
                marking: None,
            },
        ));
        data.sources.push(source(
            &data,
            SourceFixture {
                seq: 11,
                title: "Duplicate DNS",
                collector: Some("dns"),
                url: None,
                hash: Some("aaa111"),
                content: "A 192.0.2.10",
                provenance: Provenance::Collected,
                retrieved_at: stamp(11),
                last_seen_at: None,
                admiralty: None,
                marking: None,
            },
        ));
        data.sources.push(source(
            &data,
            SourceFixture {
                seq: 12,
                title: "Analyst note",
                collector: Some("manual"),
                url: None,
                hash: None,
                content: "analyst observation",
                provenance: Provenance::Analyst,
                retrieved_at: DateTime::parse_from_rfc3339("2023-01-01T00:00:00Z")
                    .expect("stale stamp")
                    .with_timezone(&Utc),
                last_seen_at: None,
                admiralty: Some(AdmiraltyRating::new(
                    SourceReliability::E,
                    InfoCredibility::Five,
                )),
                marking: None,
            },
        ));
        data.sources.push(source(
            &data,
            SourceFixture {
                seq: 13,
                title: "Agent inference pack",
                collector: Some("agent"),
                url: None,
                hash: Some("ccc333"),
                content: "ai inference",
                provenance: Provenance::Agent,
                retrieved_at: stamp(12),
                last_seen_at: None,
                admiralty: Some(AdmiraltyRating::new(
                    SourceReliability::C,
                    InfoCredibility::Three,
                )),
                marking: None,
            },
        ));
        data.sources.push(source(
            &data,
            SourceFixture {
                seq: 14,
                title: "secret-red snapshot",
                collector: Some("http"),
                url: Some("https://secret-red.example"),
                hash: Some("ddd444"),
                content: "hidden red body",
                provenance: Provenance::External,
                retrieved_at: stamp(13),
                last_seen_at: None,
                admiralty: Some(AdmiraltyRating::new(
                    SourceReliability::A,
                    InfoCredibility::One,
                )),
                marking: Some("tlp:red"),
            },
        ));
        data.entities.push(entity(
            &data,
            1,
            "hub.example",
            None,
            vec![Uuid::from_u128(10), Uuid::from_u128(11)],
            stamp(10),
        ));
        data.entities.push(entity(
            &data,
            2,
            "secret-red.example",
            Some("tlp:red"),
            vec![Uuid::from_u128(14)],
            stamp(13),
        ));
        data.relationships.push(Relationship {
            id: Uuid::from_u128(200),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: Uuid::from_u128(101),
            to_id: Uuid::from_u128(101),
            kind: "associated_with".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: vec![Uuid::from_u128(10)],
            created_at: stamp(10),
            valid_from: None,
            valid_to: None,
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(300),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "Hub is live".into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::Unmarked,
            provenance: Provenance::Analyst,
            created_at: stamp(10),
            updated_at: stamp(10),
        });
        data.hypothesis_evidence.push(HypothesisEvidence {
            id: Uuid::from_u128(400),
            investigation_id: data.investigation.id,
            hypothesis_id: Uuid::from_u128(300),
            evidence_kind: EvidenceKind::Source,
            evidence_id: Uuid::from_u128(10),
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::Medium,
            rationale: String::new(),
            provenance: Provenance::Analyst,
            created_at: stamp(10),
        });
        data
    }

    fn default_spec() -> EvidenceVaultSpec {
        EvidenceVaultSpec::default()
    }

    #[test]
    fn evidence_vault_is_deterministic_and_flags_visible_artifacts() {
        let data = seeded_case();
        let first = build_evidence_vault(&data, &default_spec(), reference()).expect("vault");
        let second = build_evidence_vault(&data, &default_spec(), reference()).expect("vault");
        assert_eq!(first, second);
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
        assert_eq!(first.total_visible_evidence, 5);
        assert_eq!(first.summary.hashed_count, 4);
        assert_eq!(first.summary.duplicate_hash_group_count, 1);
        assert_eq!(first.duplicate_groups[0].content_hash, "aaa111");
        assert_eq!(first.summary.nato_matrix.len(), 36);
        assert!(
            first
                .summary
                .nato_matrix
                .iter()
                .any(|cell| cell.code == "B2" && cell.count == 1)
        );
        let collected: Vec<Timestamp> = first.items.iter().map(|item| item.collected_at).collect();
        let mut expected = collected.clone();
        expected.sort_by(|left, right| right.cmp(left));
        assert_eq!(collected, expected);
        let dns = first
            .items
            .iter()
            .find(|item| item.id == Uuid::from_u128(10))
            .expect("dns");
        assert_eq!(dns.nato_code.as_deref(), Some("B2"));
        assert_eq!(dns.provenance_badge, "COL");
        assert_eq!(dns.linked_relationship_count, 1);
        assert_eq!(dns.linked_hypothesis_count, 1);
        assert!(dns.flags.iter().any(|flag| flag == "duplicate_hash"));
        let ai = first
            .items
            .iter()
            .find(|item| item.id == Uuid::from_u128(13))
            .expect("ai");
        assert_eq!(ai.provenance, "ai");
        assert_eq!(ai.provenance_badge, "AI");
        assert!(ai.flags.iter().any(|flag| flag == "unlinked"));
        let analyst = first
            .items
            .iter()
            .find(|item| item.id == Uuid::from_u128(12))
            .expect("analyst");
        assert!(analyst.flags.iter().any(|flag| flag == "weak_nato"));
        assert!(analyst.flags.iter().any(|flag| flag == "stale"));
        assert!(analyst.flags.iter().any(|flag| flag == "unlinked"));
        let unrated = first
            .items
            .iter()
            .find(|item| item.id == Uuid::from_u128(11))
            .expect("unrated");
        assert!(unrated.flags.iter().any(|flag| flag == "unrated_nato"));
    }

    #[test]
    fn tlp_redacts_before_search_and_hides_red_labels() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        spec.q = Some("secret-red".into());
        let view = build_evidence_vault(&data, &spec, reference()).expect("redacted");
        let json = evidence_vault_json_for_leak_check(&view);
        assert!(!json.contains("secret-red"));
        assert!(!json.contains("hidden red body"));
        assert!(!json.contains(&Uuid::from_u128(14).to_string()));
        assert!(!json.contains(&Uuid::from_u128(102).to_string()));
        assert_eq!(view.filtered_count, 0);
        assert_eq!(view.total_visible_evidence, 4);
        assert_eq!(view.summary.duplicate_hash_group_count, 1);
    }

    #[test]
    fn investigation_above_ceiling_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = build_evidence_vault(&data, &spec, reference()).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn query_filters_and_limit_are_validated() {
        let request = EvidenceVaultRequest {
            provenance: Some("rumour".into()),
            ..EvidenceVaultRequest::default()
        };
        let error = validate_evidence_vault_spec(&request, None, None).expect_err("provenance");
        assert!(error.to_string().contains("unknown provenance"));
        let request = EvidenceVaultRequest {
            flag: Some("spicy".into()),
            ..EvidenceVaultRequest::default()
        };
        let error = validate_evidence_vault_spec(&request, None, None).expect_err("flag");
        assert!(error.to_string().contains("unknown flag"));
        let request = EvidenceVaultRequest {
            nato_reliability: Some("Z".into()),
            ..EvidenceVaultRequest::default()
        };
        let error = validate_evidence_vault_spec(&request, None, None).expect_err("nato");
        assert!(error.to_string().contains("unknown nato_reliability"));
        let request = EvidenceVaultRequest {
            stale_days: Some("0".into()),
            ..EvidenceVaultRequest::default()
        };
        assert!(validate_evidence_vault_spec(&request, None, None).is_err());
        let request = EvidenceVaultRequest {
            stale_days: Some("3651".into()),
            ..EvidenceVaultRequest::default()
        };
        assert!(validate_evidence_vault_spec(&request, None, None).is_err());
        let request = EvidenceVaultRequest {
            q: Some("x".repeat(201)),
            ..EvidenceVaultRequest::default()
        };
        let error = validate_evidence_vault_spec(&request, None, None).expect_err("q");
        assert!(error.to_string().contains("q must be at most"));
        let request = EvidenceVaultRequest {
            limit: Some("0".into()),
            ..EvidenceVaultRequest::default()
        };
        assert!(validate_evidence_vault_spec(&request, None, None).is_err());
        let request = EvidenceVaultRequest {
            limit: Some("501".into()),
            ..EvidenceVaultRequest::default()
        };
        assert!(validate_evidence_vault_spec(&request, None, None).is_err());
    }

    #[test]
    fn filters_apply_after_redaction_and_limit_truncates() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        spec.provenances = vec![EvidenceVaultProvenance::Ai];
        spec.flags = vec![EvidenceVaultFlag::Unlinked];
        spec.limit = 1;
        let view = build_evidence_vault(&data, &spec, reference()).expect("filtered");
        assert_eq!(view.filtered_count, 1);
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].provenance_badge, "AI");
        spec.provenances.clear();
        spec.flags.clear();
        spec.q = Some("hub.example".into());
        spec.limit = 1;
        let searched = build_evidence_vault(&data, &spec, reference()).expect("search");
        assert!(searched.filtered_count >= 1);
        assert!(searched.truncated);
        assert_eq!(searched.items.len(), 1);
        spec.q = None;
        spec.nato_reliabilities = vec![SourceReliability::B];
        spec.limit = DEFAULT_EVIDENCE_VAULT_LIMIT;
        let nato = build_evidence_vault(&data, &spec, reference()).expect("nato");
        assert!(
            nato.items
                .iter()
                .all(|item| item.nato_reliability.as_deref() == Some("B"))
        );
        spec.nato_reliabilities.clear();
        spec.sources = vec!["dns".into()];
        let sourced = build_evidence_vault(&data, &spec, reference()).expect("source");
        assert!(sourced.items.iter().all(|item| item.source == "dns"));
    }

    #[test]
    fn as_of_and_known_at_hide_later_artifacts() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.as_of = Some(stamp(10));
        let view = build_evidence_vault(&data, &spec, stamp(10)).expect("as_of");
        assert!(view.items.iter().all(|item| item.collected_at <= stamp(10)));
        spec.as_of = None;
        spec.known_at = Some(
            DateTime::parse_from_rfc3339("2022-12-31T00:00:00Z")
                .expect("known stamp")
                .with_timezone(&Utc),
        );
        let known = build_evidence_vault(&data, &spec, reference()).expect("known_at");
        assert_eq!(known.total_visible_evidence, 0);
    }
}
