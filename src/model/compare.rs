//! Entity Comparison & Side-by-Side Diff Matrix Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies optional bi-temporal [`snapshot_as_of`] and marking-ceiling
//! [`redact_investigation`] **before** resolving compared entities or computing
//! overlap metrics so above-ceiling identifiers never leak.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::assertion::PropertyAssertion;
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::finding::Finding;
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by entity comparison (32 KiB).
pub const MAX_COMPARE_PAYLOAD_BYTES: usize = 32 * 1024;

/// Inclusive lower bound for compared entities.
pub const MIN_COMPARE_ENTITIES: usize = 2;

/// Inclusive upper bound for compared entities.
pub const MAX_COMPARE_ENTITIES: usize = 4;

const COMPOSITE_NEIGHBOR_WEIGHT: f64 = 0.30;
const COMPOSITE_EVIDENCE_WEIGHT: f64 = 0.25;
const COMPOSITE_PROPERTY_WEIGHT: f64 = 0.20;
const COMPOSITE_HOP_WEIGHT: f64 = 0.15;
const COMPOSITE_DIRECT_WEIGHT: f64 = 0.10;
const VERDICT_STRONG: f64 = 0.75;
const VERDICT_MODERATE: f64 = 0.45;
const VERDICT_WEAK: f64 = 0.20;
const SCORE_SCALE: f64 = 1_000_000.0;

/// Unvalidated JSON body for `POST …/compare/entities`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CompareEntitiesRequest {
    #[serde(default)]
    pub entity_ids: Vec<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
}

/// Validated comparison specification.
#[derive(Clone, Debug, PartialEq)]
pub struct CompareEntitiesSpec {
    pub entity_ids: Vec<Uuid>,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareError {
    BadRequest(String),
    NotFound(String),
}

impl CompareError {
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

impl std::fmt::Display for CompareError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CompareError {}

/// Visible entity summary used by selectors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareEntityRef {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
}

/// Side-by-side profile for one compared entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareEntityProfile {
    pub id: Uuid,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub in_degree: usize,
    pub out_degree: usize,
    pub evidence_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_nato_grade: Option<String>,
    pub reliability_posture: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
}

/// Pairwise structural and attribute similarity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparePairwise {
    pub left_id: Uuid,
    pub right_id: Uuid,
    pub shared_neighbor_count: usize,
    pub neighbor_jaccard: f64,
    pub shared_evidence_count: usize,
    pub evidence_jaccard: f64,
    pub shared_property_value_count: usize,
    pub property_conflict_count: usize,
    pub direct_link_count: usize,
    pub direct_predicates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortest_hop_distance: Option<usize>,
    pub composite_similarity: f64,
    pub verdict: String,
}

/// One entity's active values for a property-diff row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparePropertyCell {
    pub entity_id: Uuid,
    pub values: Vec<ComparePropertyValue>,
}

/// One active property value with provenance and NATO grade.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparePropertyValue {
    pub value: String,
    pub provenance: String,
    pub provenance_badge: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_grade: Option<String>,
}

/// Aligned property-diff row across the compared entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparePropertyDiff {
    pub key: String,
    pub status: String,
    pub cells: Vec<ComparePropertyCell>,
}

/// Neighbor linked to two or more compared entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareSharedNeighbor {
    pub entity: CompareEntityRef,
    pub connected_entity_ids: Vec<Uuid>,
    pub predicates: Vec<String>,
}

/// Evidence item supporting two or more compared entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareSharedEvidence {
    pub id: Uuid,
    pub kind: String,
    pub reference: String,
    pub title: String,
    pub provenance: String,
    pub provenance_badge: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_grade: Option<String>,
    pub collected_at: Timestamp,
    pub connected_entity_ids: Vec<Uuid>,
}

/// Direct link between two compared entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareDirectLink {
    pub id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub predicate: String,
    pub confidence: String,
    pub provenance: String,
    pub provenance_badge: String,
}

/// Full read-only comparison payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompareEntitiesView {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub entities: Vec<CompareEntityProfile>,
    pub pairwise: Vec<ComparePairwise>,
    pub property_diffs: Vec<ComparePropertyDiff>,
    pub shared_neighbors: Vec<CompareSharedNeighbor>,
    pub shared_evidence: Vec<CompareSharedEvidence>,
    pub direct_links: Vec<CompareDirectLink>,
    pub visible_entities: Vec<CompareEntityRef>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Rejects a request whose serialized size exceeds [`MAX_COMPARE_PAYLOAD_BYTES`].
pub fn enforce_compare_payload_cap(byte_len: usize) -> Result<(), CompareError> {
    if byte_len > MAX_COMPARE_PAYLOAD_BYTES {
        return Err(CompareError::bad_request(format!(
            "compare payload is {byte_len} bytes; maximum is {MAX_COMPARE_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates a request after timestamps have been parsed by the HTTP layer.
pub fn validate_compare_spec(
    request: &CompareEntitiesRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<CompareEntitiesSpec, CompareError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(CompareError::bad_request("known_at requires as_of"));
    }
    if request.entity_ids.len() < MIN_COMPARE_ENTITIES
        || request.entity_ids.len() > MAX_COMPARE_ENTITIES
    {
        return Err(CompareError::bad_request(format!(
            "entity_ids must contain {MIN_COMPARE_ENTITIES}..={MAX_COMPARE_ENTITIES} distinct entities"
        )));
    }
    let mut entity_ids = Vec::with_capacity(request.entity_ids.len());
    for raw in &request.entity_ids {
        entity_ids.push(parse_entity_uuid(raw)?);
    }
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            CompareError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(CompareEntitiesSpec {
        entity_ids,
        marking_ceiling,
        as_of,
        known_at,
    })
}

/// Builds the read-only comparison view. Applies `as_of` then TLP redaction first.
pub fn compare_entities(
    data: &InvestigationData,
    spec: &CompareEntitiesSpec,
) -> Result<CompareEntitiesView, CompareError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(CompareError::bad_request("known_at requires as_of"));
    }
    if spec.entity_ids.len() < MIN_COMPARE_ENTITIES || spec.entity_ids.len() > MAX_COMPARE_ENTITIES
    {
        return Err(CompareError::bad_request(format!(
            "entity_ids must contain {MIN_COMPARE_ENTITIES}..={MAX_COMPARE_ENTITIES} distinct entities"
        )));
    }
    let original_marking = data.investigation.marking;
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| original_marking.exceeds(ceiling))
    {
        return Err(CompareError::not_found("investigation not found"));
    }
    let visible = prepare_visible_data(data, spec);
    let compared = resolve_compared_entities(&visible, &spec.entity_ids)?;
    let compared_ids: Vec<Uuid> = compared.iter().map(|entity| entity.id).collect();
    let compared_set: BTreeSet<Uuid> = compared_ids.iter().copied().collect();
    let sources_by_id: HashMap<Uuid, &Source> = visible
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let adjacency = undirected_adjacency(&visible);
    let neighbor_sets = neighbor_sets(&visible, &compared_ids, &compared_set);
    let evidence_sets = evidence_sets(&visible, &compared, &sources_by_id);
    let property_maps = property_maps(&visible, &compared, &sources_by_id);
    let profiles = compared
        .iter()
        .map(|entity| {
            build_profile(
                &visible,
                entity,
                original_marking,
                &sources_by_id,
                evidence_sets.get(&entity.id),
            )
        })
        .collect();
    let pairwise = build_pairwise(
        &compared_ids,
        &neighbor_sets,
        &evidence_sets,
        &property_maps,
        &visible,
        &adjacency,
    );
    let property_diffs = build_property_diffs(&compared_ids, &property_maps);
    let shared_neighbors =
        build_shared_neighbors(&visible, &compared_ids, &compared_set, original_marking);
    let shared_evidence = build_shared_evidence(&compared_ids, &evidence_sets, &visible);
    let direct_links = build_direct_links(&visible, &compared_set);
    let visible_entities = visible_entity_summaries(&visible, original_marking);
    Ok(CompareEntitiesView {
        case_id: data.investigation.id,
        case_name: visible.investigation.name.clone(),
        effective_marking: visible.investigation.marking,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        entities: profiles,
        pairwise,
        property_diffs,
        shared_neighbors,
        shared_evidence,
        direct_links,
        visible_entities,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a comparison payload to JSON for leak tests. Never panics.
pub fn compare_json_for_leak_check(view: &CompareEntitiesView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_entity_uuid(raw: &str) -> Result<Uuid, CompareError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CompareError::not_found(
            "entity does not exist in this investigation",
        ));
    }
    Uuid::parse_str(trimmed)
        .map_err(|_| CompareError::not_found("entity does not exist in this investigation"))
}

fn prepare_visible_data(data: &InvestigationData, spec: &CompareEntitiesSpec) -> InvestigationData {
    let mut snapshot = match spec.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, spec.known_at)),
        None => data.clone(),
    };
    if let Some(ceiling) = spec.known_at.or(spec.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    match spec.marking_ceiling {
        Some(marking) => redact_investigation(&snapshot, marking).0,
        None => snapshot,
    }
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

fn visible_canonical_entity(data: &InvestigationData, entity_id: Uuid) -> Option<&Entity> {
    data.entities.iter().find(|entity| entity.id == entity_id)?;
    let canonical_id = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical_id && !data.is_absorbed(entity.id))
}

fn resolve_compared_entities<'a>(
    data: &'a InvestigationData,
    entity_ids: &[Uuid],
) -> Result<Vec<&'a Entity>, CompareError> {
    let mut resolved = Vec::with_capacity(entity_ids.len());
    let mut seen = BTreeSet::new();
    for entity_id in entity_ids {
        let Some(entity) = visible_canonical_entity(data, *entity_id) else {
            return Err(CompareError::not_found(
                "entity does not exist in this investigation",
            ));
        };
        if !seen.insert(entity.id) {
            return Err(CompareError::bad_request(
                "entity_ids must contain distinct canonical entities",
            ));
        }
        resolved.push(entity);
    }
    Ok(resolved)
}

fn entity_ref(entity: &Entity, case_marking: Marking) -> CompareEntityRef {
    CompareEntityRef {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        value: entity.value.clone(),
        marking: effective_marking(case_marking, entity.marking()),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
    }
}

fn visible_entity_summaries(
    data: &InvestigationData,
    case_marking: Marking,
) -> Vec<CompareEntityRef> {
    let mut rows: Vec<CompareEntityRef> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity_ref(entity, case_marking))
        .collect();
    rows.sort_by_key(|row| (row.label.to_ascii_lowercase(), row.id));
    rows
}

fn degrees(data: &InvestigationData, entity_id: Uuid) -> (usize, usize) {
    let mut in_degree = 0usize;
    let mut out_degree = 0usize;
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        if relationship.from_id == entity_id {
            out_degree += 1;
        }
        if relationship.to_id == entity_id {
            in_degree += 1;
        }
    }
    (in_degree, out_degree)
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

fn classify_reliability(
    entity: &Entity,
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> String {
    let mut collectors: BTreeSet<String> = BTreeSet::new();
    let mut has_ai = entity.provenance == Provenance::Agent;
    let mut independent = 0usize;
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        if source.provenance == Provenance::Agent {
            has_ai = true;
        }
        let slug = source_slug(source);
        if collectors.insert(slug)
            && matches!(
                source.provenance,
                Provenance::Collected | Provenance::External
            )
        {
            independent += 1;
        }
    }
    if has_ai && independent == 0 {
        return "ai_only".to_string();
    }
    if collectors.len() >= 2 {
        return "corroborated".to_string();
    }
    if collectors.len() == 1 {
        return "single_source".to_string();
    }
    "unverified".to_string()
}

fn source_slug(source: &Source) -> String {
    source
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| source.kind.as_str())
        .to_ascii_lowercase()
}

fn best_nato_grade(
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Option<String> {
    let mut best: Option<AdmiraltyRating> = None;
    for source_id in source_ids {
        let Some(grade) = sources_by_id
            .get(source_id)
            .and_then(|source| source.admiralty)
        else {
            continue;
        };
        best = Some(match best {
            Some(current) if current.strength() >= grade.strength() => current,
            _ => grade,
        });
    }
    best.map(|grade| grade.as_str().to_string())
}

fn entity_confidence(data: &InvestigationData, entity_id: Uuid) -> Confidence {
    let mut best = Confidence::Unknown;
    for relationship in &data.relationships {
        if relationship.from_id == entity_id || relationship.to_id == entity_id {
            best = stronger_confidence(best, relationship.confidence);
        }
    }
    for assertion in &data.property_assertions {
        if assertion.entity_id == entity_id && assertion.is_active() {
            best = stronger_confidence(best, assertion.confidence);
        }
    }
    best
}

fn stronger_confidence(left: Confidence, right: Confidence) -> Confidence {
    if confidence_rank(right) > confidence_rank(left) {
        right
    } else {
        left
    }
}

fn confidence_rank(confidence: Confidence) -> u8 {
    match confidence {
        Confidence::Unknown => 0,
        Confidence::Low => 1,
        Confidence::Medium => 2,
        Confidence::High => 3,
        Confidence::Confirmed => 4,
    }
}

fn collect_aliases(data: &InvestigationData, entity: &Entity) -> Vec<String> {
    let mut aliases: BTreeSet<String> = BTreeSet::new();
    if !entity.label.trim().is_empty() && entity.label.trim() != entity.value.trim() {
        aliases.insert(entity.label.trim().to_string());
    }
    for token in collect_field_tokens(entity, &["alias", "aliases"]) {
        aliases.insert(token);
    }
    for resolution in data.active_resolutions() {
        if resolution.canonical_id != entity.id {
            continue;
        }
        for constituent_id in resolution.others() {
            if let Some(constituent) = data.entities.iter().find(|item| item.id == constituent_id)
                && constituent.value.trim() != entity.value.trim()
            {
                aliases.insert(constituent.value.clone());
            }
        }
    }
    aliases.into_iter().collect()
}

fn collect_field_tokens(entity: &Entity, keys: &[&str]) -> Vec<String> {
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    for (key, value) in &entity.fields.0 {
        if keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            for part in value.split([',', ';', '|']) {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    tokens.insert(trimmed.to_string());
                }
            }
        }
    }
    tokens.into_iter().collect()
}

fn last_seen_at(
    entity: &Entity,
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Timestamp {
    let mut latest = entity.updated_at.max(entity.created_at);
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        latest = latest.max(source.retrieved_at);
        if let Some(seen) = source.last_seen_at {
            latest = latest.max(seen);
        }
    }
    latest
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

fn evidence_sets(
    data: &InvestigationData,
    compared: &[&Entity],
    sources_by_id: &HashMap<Uuid, &Source>,
) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    compared
        .iter()
        .map(|entity| {
            (
                entity.id,
                evidence_ids_for_entity(data, entity, sources_by_id),
            )
        })
        .collect()
}

fn neighbor_sets(
    data: &InvestigationData,
    compared_ids: &[Uuid],
    compared_set: &BTreeSet<Uuid>,
) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    let mut sets: BTreeMap<Uuid, BTreeSet<Uuid>> = compared_ids
        .iter()
        .copied()
        .map(|id| (id, BTreeSet::new()))
        .collect();
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        if compared_set.contains(&relationship.from_id)
            && !compared_set.contains(&relationship.to_id)
            && let Some(neighbors) = sets.get_mut(&relationship.from_id)
        {
            neighbors.insert(relationship.to_id);
        }
        if compared_set.contains(&relationship.to_id)
            && !compared_set.contains(&relationship.from_id)
            && let Some(neighbors) = sets.get_mut(&relationship.to_id)
        {
            neighbors.insert(relationship.from_id);
        }
    }
    sets
}

fn undirected_adjacency(data: &InvestigationData) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    let mut adjacency: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for entity in &data.entities {
        if !data.is_absorbed(entity.id) {
            adjacency.entry(entity.id).or_default();
        }
    }
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        if !adjacency.contains_key(&relationship.from_id)
            || !adjacency.contains_key(&relationship.to_id)
        {
            continue;
        }
        adjacency
            .entry(relationship.from_id)
            .or_default()
            .insert(relationship.to_id);
        adjacency
            .entry(relationship.to_id)
            .or_default()
            .insert(relationship.from_id);
    }
    adjacency
}

fn shortest_hop_distance(
    adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    start: Uuid,
    goal: Uuid,
) -> Option<usize> {
    if start == goal {
        return Some(0);
    }
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    queue.push_back((start, 0usize));
    seen.insert(start);
    while let Some((node, dist)) = queue.pop_front() {
        let Some(neighbors) = adjacency.get(&node) else {
            continue;
        };
        for neighbor in neighbors {
            if !seen.insert(*neighbor) {
                continue;
            }
            let next = dist + 1;
            if *neighbor == goal {
                return Some(next);
            }
            queue.push_back((*neighbor, next));
        }
    }
    None
}

fn jaccard(left: &BTreeSet<Uuid>, right: &BTreeSet<Uuid>) -> f64 {
    let union = left.union(right).count();
    if union == 0 {
        return 0.0;
    }
    let intersection = left.intersection(right).count();
    round_score(intersection as f64 / union as f64)
}

fn round_score(value: f64) -> f64 {
    (value.clamp(0.0, 1.0) * SCORE_SCALE).round() / SCORE_SCALE
}

fn property_maps(
    data: &InvestigationData,
    compared: &[&Entity],
    sources_by_id: &HashMap<Uuid, &Source>,
) -> BTreeMap<Uuid, BTreeMap<String, Vec<ComparePropertyValue>>> {
    compared
        .iter()
        .map(|entity| (entity.id, property_map_for(data, entity, sources_by_id)))
        .collect()
}

fn property_map_for(
    data: &InvestigationData,
    entity: &Entity,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> BTreeMap<String, Vec<ComparePropertyValue>> {
    let mut by_key: BTreeMap<String, Vec<ComparePropertyValue>> = BTreeMap::new();
    let mut asserted_keys: BTreeSet<String> = BTreeSet::new();
    let mut assertions: Vec<&PropertyAssertion> = data
        .property_assertions
        .iter()
        .filter(|assertion| assertion.entity_id == entity.id && assertion.is_active())
        .collect();
    assertions
        .sort_by_key(|assertion| (assertion.key.clone(), assertion.value.clone(), assertion.id));
    for assertion in assertions {
        asserted_keys.insert(assertion.key.clone());
        by_key
            .entry(assertion.key.clone())
            .or_default()
            .push(property_value_from_assertion(assertion, sources_by_id));
    }
    for (key, value) in &entity.fields.0 {
        if key.eq_ignore_ascii_case(OBJECT_MARKING_FIELD) {
            continue;
        }
        if asserted_keys
            .iter()
            .any(|asserted| asserted.eq_ignore_ascii_case(key))
        {
            continue;
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        by_key
            .entry(key.clone())
            .or_default()
            .push(ComparePropertyValue {
                value: trimmed.to_string(),
                provenance: entity.provenance.as_str().to_string(),
                provenance_badge: entity.provenance.badge().to_string(),
                nato_grade: None,
            });
    }
    for values in by_key.values_mut() {
        values.sort_by_key(|row| (row.value.to_ascii_lowercase(), row.provenance.clone()));
        values.dedup_by(|left, right| {
            left.value == right.value && left.provenance == right.provenance
        });
    }
    by_key
}

fn property_value_from_assertion(
    assertion: &PropertyAssertion,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> ComparePropertyValue {
    let nato_grade = assertion
        .admiralty
        .map(|grade| grade.as_str().to_string())
        .or_else(|| {
            assertion
                .source_id
                .and_then(|source_id| sources_by_id.get(&source_id))
                .and_then(|source| source.admiralty)
                .map(|grade| grade.as_str().to_string())
        });
    ComparePropertyValue {
        value: assertion.value.clone(),
        provenance: assertion.provenance.as_str().to_string(),
        provenance_badge: assertion.provenance.badge().to_string(),
        nato_grade,
    }
}

fn value_set(values: &[ComparePropertyValue]) -> BTreeSet<String> {
    values
        .iter()
        .map(|row| row.value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect()
}

fn build_profile(
    data: &InvestigationData,
    entity: &Entity,
    case_marking: Marking,
    sources_by_id: &HashMap<Uuid, &Source>,
    evidence: Option<&BTreeSet<Uuid>>,
) -> CompareEntityProfile {
    let (in_degree, out_degree) = degrees(data, entity.id);
    let source_ids = supporting_source_ids(data, entity);
    CompareEntityProfile {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        value: entity.value.clone(),
        label: entity.display_name().to_string(),
        marking: effective_marking(case_marking, entity.marking()),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
        confidence: entity_confidence(data, entity.id).as_str().to_string(),
        in_degree,
        out_degree,
        evidence_count: evidence.map(BTreeSet::len).unwrap_or(0),
        best_nato_grade: best_nato_grade(&source_ids, sources_by_id),
        reliability_posture: classify_reliability(entity, &source_ids, sources_by_id),
        first_seen: entity.created_at,
        last_seen: last_seen_at(entity, &source_ids, sources_by_id),
        aliases: collect_aliases(data, entity),
        tags: collect_field_tokens(entity, &["tag", "tags"]),
    }
}

fn pair_property_stats(
    left: &BTreeMap<String, Vec<ComparePropertyValue>>,
    right: &BTreeMap<String, Vec<ComparePropertyValue>>,
) -> (usize, usize, usize) {
    let mut keys: BTreeSet<String> = left.keys().cloned().collect();
    keys.extend(right.keys().cloned());
    let mut shared_values = 0usize;
    let mut conflicts = 0usize;
    let mut union_values = 0usize;
    for key in keys {
        let left_values = left
            .get(&key)
            .map(|rows| value_set(rows))
            .unwrap_or_default();
        let right_values = right
            .get(&key)
            .map(|rows| value_set(rows))
            .unwrap_or_default();
        let intersection = left_values.intersection(&right_values).count();
        let union = left_values.union(&right_values).count();
        shared_values += intersection;
        union_values += union;
        if !left_values.is_empty() && !right_values.is_empty() && left_values != right_values {
            conflicts += 1;
        }
    }
    (shared_values, conflicts, union_values)
}

fn direct_links_between(data: &InvestigationData, left: Uuid, right: Uuid) -> Vec<&Relationship> {
    data.relationships
        .iter()
        .filter(|relationship| {
            !data.is_absorbed(relationship.from_id)
                && !data.is_absorbed(relationship.to_id)
                && ((relationship.from_id == left && relationship.to_id == right)
                    || (relationship.from_id == right && relationship.to_id == left))
        })
        .collect()
}

fn verdict_for(score: f64) -> String {
    if score >= VERDICT_STRONG {
        "strong_overlap".to_string()
    } else if score >= VERDICT_MODERATE {
        "moderate_overlap".to_string()
    } else if score >= VERDICT_WEAK {
        "weak_overlap".to_string()
    } else {
        "disjoint".to_string()
    }
}

fn composite_similarity(
    neighbor_jaccard: f64,
    evidence_jaccard: f64,
    shared_property_value_count: usize,
    property_union: usize,
    hop: Option<usize>,
    direct_link_count: usize,
) -> f64 {
    let property_score = if property_union == 0 {
        0.0
    } else {
        shared_property_value_count as f64 / property_union as f64
    };
    let hop_score = match hop {
        Some(0) => 1.0,
        Some(distance) => 1.0 / distance as f64,
        None => 0.0,
    };
    let direct_score = if direct_link_count > 0 { 1.0 } else { 0.0 };
    round_score(
        COMPOSITE_NEIGHBOR_WEIGHT * neighbor_jaccard
            + COMPOSITE_EVIDENCE_WEIGHT * evidence_jaccard
            + COMPOSITE_PROPERTY_WEIGHT * property_score
            + COMPOSITE_HOP_WEIGHT * hop_score
            + COMPOSITE_DIRECT_WEIGHT * direct_score,
    )
}

fn build_pairwise(
    compared_ids: &[Uuid],
    neighbor_sets: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    evidence_sets: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    property_maps: &BTreeMap<Uuid, BTreeMap<String, Vec<ComparePropertyValue>>>,
    data: &InvestigationData,
    adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>,
) -> Vec<ComparePairwise> {
    let mut ordered = compared_ids.to_vec();
    ordered.sort();
    let empty_neighbors = BTreeSet::new();
    let empty_evidence = BTreeSet::new();
    let empty_properties = BTreeMap::new();
    let mut rows = Vec::new();
    for (index, left_id) in ordered.iter().enumerate() {
        for right_id in ordered.iter().skip(index + 1) {
            let left_neighbors = neighbor_sets.get(left_id).unwrap_or(&empty_neighbors);
            let right_neighbors = neighbor_sets.get(right_id).unwrap_or(&empty_neighbors);
            let left_evidence = evidence_sets.get(left_id).unwrap_or(&empty_evidence);
            let right_evidence = evidence_sets.get(right_id).unwrap_or(&empty_evidence);
            let left_properties = property_maps.get(left_id).unwrap_or(&empty_properties);
            let right_properties = property_maps.get(right_id).unwrap_or(&empty_properties);
            let shared_neighbor_count = left_neighbors.intersection(right_neighbors).count();
            let neighbor_jaccard = jaccard(left_neighbors, right_neighbors);
            let shared_evidence_count = left_evidence.intersection(right_evidence).count();
            let evidence_jaccard = jaccard(left_evidence, right_evidence);
            let (shared_property_value_count, property_conflict_count, property_union) =
                pair_property_stats(left_properties, right_properties);
            let links = direct_links_between(data, *left_id, *right_id);
            let mut predicates: BTreeSet<String> = BTreeSet::new();
            for link in &links {
                predicates.insert(link.kind.clone());
            }
            let hop = shortest_hop_distance(adjacency, *left_id, *right_id);
            let composite = composite_similarity(
                neighbor_jaccard,
                evidence_jaccard,
                shared_property_value_count,
                property_union,
                hop,
                links.len(),
            );
            rows.push(ComparePairwise {
                left_id: *left_id,
                right_id: *right_id,
                shared_neighbor_count,
                neighbor_jaccard,
                shared_evidence_count,
                evidence_jaccard,
                shared_property_value_count,
                property_conflict_count,
                direct_link_count: links.len(),
                direct_predicates: predicates.into_iter().collect(),
                shortest_hop_distance: hop,
                composite_similarity: composite,
                verdict: verdict_for(composite),
            });
        }
    }
    rows
}

fn property_status(
    compared_ids: &[Uuid],
    property_maps: &BTreeMap<Uuid, BTreeMap<String, Vec<ComparePropertyValue>>>,
    key: &str,
) -> String {
    let empty = Vec::new();
    let sets: Vec<BTreeSet<String>> = compared_ids
        .iter()
        .map(|entity_id| {
            property_maps
                .get(entity_id)
                .and_then(|map| map.get(key))
                .map(|rows| value_set(rows))
                .unwrap_or_else(|| value_set(&empty))
        })
        .collect();
    let nonempty = sets.iter().filter(|set| !set.is_empty()).count();
    if nonempty <= 1 {
        return "unique".to_string();
    }
    if sets.iter().all(|set| set == &sets[0]) {
        return "identical".to_string();
    }
    let mut shared = false;
    for (index, left) in sets.iter().enumerate() {
        for right in sets.iter().skip(index + 1) {
            if left.intersection(right).next().is_some() {
                shared = true;
            }
        }
    }
    if shared {
        "partial_overlap".to_string()
    } else {
        "divergent".to_string()
    }
}

fn build_property_diffs(
    compared_ids: &[Uuid],
    property_maps: &BTreeMap<Uuid, BTreeMap<String, Vec<ComparePropertyValue>>>,
) -> Vec<ComparePropertyDiff> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for entity_id in compared_ids {
        if let Some(map) = property_maps.get(entity_id) {
            keys.extend(map.keys().cloned());
        }
    }
    keys.into_iter()
        .map(|key| {
            let cells = compared_ids
                .iter()
                .map(|entity_id| ComparePropertyCell {
                    entity_id: *entity_id,
                    values: property_maps
                        .get(entity_id)
                        .and_then(|map| map.get(&key))
                        .cloned()
                        .unwrap_or_default(),
                })
                .collect();
            ComparePropertyDiff {
                status: property_status(compared_ids, property_maps, &key),
                key,
                cells,
            }
        })
        .collect()
}

fn build_shared_neighbors(
    data: &InvestigationData,
    compared_ids: &[Uuid],
    compared_set: &BTreeSet<Uuid>,
    case_marking: Marking,
) -> Vec<CompareSharedNeighbor> {
    let mut connected: BTreeMap<Uuid, (BTreeSet<Uuid>, BTreeSet<String>)> = BTreeMap::new();
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        let (compared_id, neighbor_id) = if compared_set.contains(&relationship.from_id)
            && !compared_set.contains(&relationship.to_id)
        {
            (relationship.from_id, relationship.to_id)
        } else if compared_set.contains(&relationship.to_id)
            && !compared_set.contains(&relationship.from_id)
        {
            (relationship.to_id, relationship.from_id)
        } else {
            continue;
        };
        let entry = connected.entry(neighbor_id).or_default();
        entry.0.insert(compared_id);
        entry.1.insert(relationship.kind.clone());
    }
    let mut rows = Vec::new();
    for (neighbor_id, (connected_ids, predicates)) in connected {
        if connected_ids.len() < 2 {
            continue;
        }
        let Some(entity) = data.entities.iter().find(|item| item.id == neighbor_id) else {
            continue;
        };
        let mut connected_entity_ids: Vec<Uuid> = compared_ids
            .iter()
            .copied()
            .filter(|id| connected_ids.contains(id))
            .collect();
        connected_entity_ids.sort();
        rows.push(CompareSharedNeighbor {
            entity: entity_ref(entity, case_marking),
            connected_entity_ids,
            predicates: predicates.into_iter().collect(),
        });
    }
    rows.sort_by_key(|row| (row.entity.label.to_ascii_lowercase(), row.entity.id));
    rows
}

fn build_shared_evidence(
    compared_ids: &[Uuid],
    evidence_sets: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    data: &InvestigationData,
) -> Vec<CompareSharedEvidence> {
    let mut owners: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for entity_id in compared_ids {
        let Some(ids) = evidence_sets.get(entity_id) else {
            continue;
        };
        for evidence_id in ids {
            owners.entry(*evidence_id).or_default().insert(*entity_id);
        }
    }
    let sources_by_id: HashMap<Uuid, &Source> = data
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let findings_by_id: HashMap<Uuid, &Finding> = data
        .findings
        .iter()
        .map(|finding| (finding.id, finding))
        .collect();
    let mut rows = Vec::new();
    for (evidence_id, connected) in owners {
        if connected.len() < 2 {
            continue;
        }
        let mut connected_entity_ids: Vec<Uuid> = compared_ids
            .iter()
            .copied()
            .filter(|id| connected.contains(id))
            .collect();
        connected_entity_ids.sort();
        if let Some(source) = sources_by_id.get(&evidence_id) {
            rows.push(CompareSharedEvidence {
                id: source.id,
                kind: "source".to_string(),
                reference: source.short_ref().to_string(),
                title: source.title.clone(),
                provenance: source.provenance.as_str().to_string(),
                provenance_badge: source.provenance.badge().to_string(),
                nato_grade: source.admiralty.map(|grade| grade.as_str().to_string()),
                collected_at: source.retrieved_at,
                connected_entity_ids,
            });
            continue;
        }
        if let Some(finding) = findings_by_id.get(&evidence_id) {
            rows.push(CompareSharedEvidence {
                id: finding.id,
                kind: "finding".to_string(),
                reference: finding.short_ref().to_string(),
                title: finding.title.clone(),
                provenance: finding.provenance.as_str().to_string(),
                provenance_badge: finding.provenance.badge().to_string(),
                nato_grade: finding.admiralty.map(|grade| grade.as_str().to_string()),
                collected_at: finding.created_at,
                connected_entity_ids,
            });
        }
    }
    rows.sort_by_key(|row| (row.collected_at, row.kind.clone(), row.id));
    rows
}

fn build_direct_links(
    data: &InvestigationData,
    compared_set: &BTreeSet<Uuid>,
) -> Vec<CompareDirectLink> {
    let mut rows: Vec<CompareDirectLink> = data
        .relationships
        .iter()
        .filter(|relationship| {
            !data.is_absorbed(relationship.from_id)
                && !data.is_absorbed(relationship.to_id)
                && compared_set.contains(&relationship.from_id)
                && compared_set.contains(&relationship.to_id)
        })
        .map(|relationship| CompareDirectLink {
            id: relationship.id,
            from_id: relationship.from_id,
            to_id: relationship.to_id,
            predicate: relationship.kind.clone(),
            confidence: relationship.confidence.as_str().to_string(),
            provenance: relationship.provenance.as_str().to_string(),
            provenance_badge: relationship.provenance.badge().to_string(),
        })
        .collect();
    rows.sort_by_key(|row| (row.from_id, row.to_id, row.predicate.clone(), row.id));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AdmiraltyRating, Confidence, EntityKind, Fields, Investigation, PropertyAssertion,
        Resolution, ResolutionStatus, SourceKind,
    };
    use chrono::{TimeZone, Utc};

    fn stamp(seconds: i64) -> Timestamp {
        Utc.timestamp_opt(1_700_000_000 + seconds, 0)
            .single()
            .expect("stamp")
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(0),
            updated_at: stamp(0),
        })
    }

    fn source(
        data: &InvestigationData,
        seq: u128,
        collector: &str,
        provenance: Provenance,
        admiralty: Option<&str>,
        retrieved_at: Timestamp,
    ) -> Source {
        Source {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            seq: seq as i64,
            kind: SourceKind::Dns,
            title: format!("{collector} lookup"),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some(collector.into()),
            content_hash: None,
            snapshot_path: None,
            content: format!("{collector} observed records"),
            fields: Fields::new(),
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: admiralty.and_then(|code| AdmiraltyRating::parse(code).ok()),
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        provenance: Provenance,
        source_ids: Vec<Uuid>,
        marking: Option<&str>,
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
        kind: &str,
        source_ids: Vec<Uuid>,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id,
            to_id,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids,
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "compare-case", Marking::TlpGreen);
        let dns = source(
            &data,
            10,
            "dns",
            Provenance::Collected,
            Some("B2"),
            stamp(1),
        );
        let rdap = source(
            &data,
            11,
            "rdap",
            Provenance::Collected,
            Some("A1"),
            stamp(1),
        );
        let mut left = entity(
            &data,
            1,
            "left.example",
            Provenance::Collected,
            vec![dns.id, rdap.id],
            None,
            stamp(1),
        );
        left.fields.push("owner", "Example Corp");
        left.fields.push("tags", "infra");
        let mut right = entity(
            &data,
            2,
            "right.example",
            Provenance::Collected,
            vec![dns.id],
            None,
            stamp(1),
        );
        right.fields.push("owner", "Example Corp");
        let mid = entity(
            &data,
            3,
            "bridge.example",
            Provenance::Collected,
            vec![dns.id],
            None,
            stamp(1),
        );
        let isolated = entity(
            &data,
            4,
            "isolated.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(1),
        );
        let red = entity(
            &data,
            5,
            "secret-red.example",
            Provenance::Collected,
            vec![dns.id],
            Some("tlp:red"),
            stamp(1),
        );
        data.relationships.push(relate(
            &data,
            1,
            left.id,
            right.id,
            "alias_of",
            vec![dns.id],
        ));
        data.relationships.push(relate(
            &data,
            2,
            left.id,
            mid.id,
            "resolves_to",
            vec![dns.id],
        ));
        data.relationships.push(relate(
            &data,
            3,
            right.id,
            mid.id,
            "resolves_to",
            vec![dns.id],
        ));
        data.relationships
            .push(relate(&data, 4, left.id, red.id, "alias_of", vec![dns.id]));
        data.relationships
            .push(relate(&data, 5, right.id, red.id, "alias_of", vec![dns.id]));
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(400),
            investigation_id: data.investigation.id,
            entity_id: left.id,
            key: "registrar".into(),
            value: "Example Registrar".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: Some(dns.id),
            asserted_by: "dns".into(),
            asserted_at: stamp(1),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(401),
            investigation_id: data.investigation.id,
            entity_id: right.id,
            key: "registrar".into(),
            value: "Other Registrar".into(),
            provenance: Provenance::External,
            confidence: Confidence::Medium,
            source_id: Some(rdap.id),
            asserted_by: "rdap".into(),
            asserted_at: stamp(1),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: AdmiraltyRating::parse("A1").ok(),
        });
        data.sources.extend([dns, rdap]);
        data.entities.extend([left, right, mid, isolated, red]);
        data
    }

    fn spec_for(ids: &[Uuid]) -> CompareEntitiesSpec {
        CompareEntitiesSpec {
            entity_ids: ids.to_vec(),
            marking_ceiling: None,
            as_of: None,
            known_at: None,
        }
    }

    #[test]
    fn two_entity_compare_is_deterministic_and_reports_overlap() {
        let data = seeded_case();
        let left = Uuid::from_u128(101);
        let right = Uuid::from_u128(102);
        let first = compare_entities(&data, &spec_for(&[left, right])).expect("compare");
        let second = compare_entities(&data, &spec_for(&[left, right])).expect("compare");
        assert_eq!(first, second);
        assert_eq!(first.entities.len(), 2);
        assert_eq!(first.pairwise.len(), 1);
        let pair = &first.pairwise[0];
        assert_eq!(pair.left_id, left);
        assert_eq!(pair.right_id, right);
        assert_eq!(pair.shared_neighbor_count, 2);
        assert!(pair.neighbor_jaccard > 0.0);
        assert!(pair.shared_evidence_count >= 1);
        assert!(pair.evidence_jaccard > 0.0);
        assert_eq!(pair.direct_link_count, 1);
        assert_eq!(pair.direct_predicates, vec!["alias_of".to_string()]);
        assert_eq!(pair.shortest_hop_distance, Some(1));
        assert!(pair.composite_similarity >= 0.0 && pair.composite_similarity <= 1.0);
        assert!(
            first
                .shared_neighbors
                .iter()
                .any(|row| row.entity.label == "bridge.example")
        );
        assert!(first.shared_evidence.iter().any(|row| row.kind == "source"));
        assert_eq!(first.direct_links.len(), 1);
        assert!(
            first
                .property_diffs
                .iter()
                .any(|row| row.key == "owner" && row.status == "identical")
        );
        assert!(
            first
                .property_diffs
                .iter()
                .any(|row| row.key == "registrar" && row.status == "divergent")
        );
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
    }

    #[test]
    fn four_entity_compare_emits_all_pairs_in_id_order() {
        let data = seeded_case();
        let ids = [
            Uuid::from_u128(104),
            Uuid::from_u128(101),
            Uuid::from_u128(103),
            Uuid::from_u128(102),
        ];
        let view = compare_entities(&data, &spec_for(&ids)).expect("compare");
        assert_eq!(view.entities.len(), 4);
        assert_eq!(view.entities[0].id, ids[0]);
        assert_eq!(view.pairwise.len(), 6);
        let pair_ids: Vec<(Uuid, Uuid)> = view
            .pairwise
            .iter()
            .map(|row| (row.left_id, row.right_id))
            .collect();
        let mut expected = pair_ids.clone();
        expected.sort();
        assert_eq!(pair_ids, expected);
        let isolated_pair = view
            .pairwise
            .iter()
            .find(|row| {
                (row.left_id == Uuid::from_u128(101) && row.right_id == Uuid::from_u128(104))
                    || (row.left_id == Uuid::from_u128(104) && row.right_id == Uuid::from_u128(101))
            })
            .expect("pair");
        assert_eq!(isolated_pair.shortest_hop_distance, None);
        assert_eq!(isolated_pair.direct_link_count, 0);
    }

    #[test]
    fn hop_distance_covers_direct_and_disconnected_pairs() {
        let mut data = seeded_case();
        let hop2 = entity(
            &data,
            6,
            "hop2.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(1),
        );
        data.relationships.push(relate(
            &data,
            6,
            Uuid::from_u128(103),
            hop2.id,
            "resolves_to",
            Vec::new(),
        ));
        data.entities.push(hop2);
        let direct = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(103)]),
        )
        .expect("compare");
        assert_eq!(direct.pairwise[0].shortest_hop_distance, Some(1));
        let two_hop = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(106)]),
        )
        .expect("compare");
        assert_eq!(two_hop.pairwise[0].shortest_hop_distance, Some(2));
        let disconnected = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(103), Uuid::from_u128(104)]),
        )
        .expect("compare");
        assert_eq!(disconnected.pairwise[0].shortest_hop_distance, None);
        assert_eq!(disconnected.pairwise[0].verdict, "disjoint");
    }

    #[test]
    fn partial_overlap_property_status_when_values_intersect() {
        let mut data = seeded_case();
        data.entities[0].fields.push("alias", "shared.example");
        data.entities[0].fields.push("alias", "left-only.example");
        data.entities[1].fields.push("alias", "shared.example");
        data.entities[1].fields.push("alias", "right-only.example");
        let view = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(102)]),
        )
        .expect("compare");
        assert!(
            view.property_diffs
                .iter()
                .any(|row| row.key == "alias" && row.status == "partial_overlap")
        );
    }

    #[test]
    fn unique_property_status_when_only_one_entity_has_key() {
        let data = seeded_case();
        let view = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(104)]),
        )
        .expect("compare");
        assert!(
            view.property_diffs
                .iter()
                .any(|row| row.key == "tags" && row.status == "unique")
        );
    }

    #[test]
    fn count_and_duplicate_canonical_ids_are_bad_request() {
        let request = CompareEntitiesRequest {
            entity_ids: vec![Uuid::from_u128(101).to_string()],
            ..CompareEntitiesRequest::default()
        };
        let error = validate_compare_spec(&request, None, None).expect_err("too few");
        assert!(!error.is_not_found());
        let request = CompareEntitiesRequest {
            entity_ids: (1..=5)
                .map(|seq| Uuid::from_u128(100 + seq).to_string())
                .collect(),
            ..CompareEntitiesRequest::default()
        };
        let error = validate_compare_spec(&request, None, None).expect_err("too many");
        assert!(!error.is_not_found());
        let mut data = seeded_case();
        data.resolutions.push(Resolution {
            id: Uuid::from_u128(800),
            investigation_id: data.investigation.id,
            seq: 1,
            canonical_id: Uuid::from_u128(101),
            constituent_ids: vec![Uuid::from_u128(101), Uuid::from_u128(102)],
            status: ResolutionStatus::Active,
            reason: "same host".into(),
            created_by: "analyst".into(),
            created_at: stamp(2),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        let error = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(102)]),
        )
        .expect_err("canonical duplicate");
        assert!(!error.is_not_found());
    }

    #[test]
    fn invalid_missing_hidden_and_temporal_entities_are_not_found() {
        let request = CompareEntitiesRequest {
            entity_ids: vec!["not-a-uuid".into(), Uuid::from_u128(102).to_string()],
            ..CompareEntitiesRequest::default()
        };
        let error = validate_compare_spec(&request, None, None).expect_err("uuid");
        assert!(error.is_not_found());
        let data = seeded_case();
        let missing = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(101), Uuid::from_u128(999)]),
        )
        .expect_err("missing");
        assert!(missing.is_not_found());
        let mut hidden = spec_for(&[Uuid::from_u128(101), Uuid::from_u128(105)]);
        hidden.marking_ceiling = Some(Marking::TlpGreen);
        let error = compare_entities(&data, &hidden).expect_err("hidden");
        assert!(error.is_not_found());
        let mut later = seeded_case();
        later.entities.push(entity(
            &later,
            6,
            "later.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(50),
        ));
        let mut temporal = spec_for(&[Uuid::from_u128(101), Uuid::from_u128(106)]);
        temporal.as_of = Some(stamp(10));
        temporal.known_at = Some(stamp(10));
        let error = compare_entities(&later, &temporal).expect_err("temporal");
        assert!(error.is_not_found());
    }

    #[test]
    fn investigation_above_ceiling_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = spec_for(&[Uuid::from_u128(101), Uuid::from_u128(102)]);
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = compare_entities(&data, &spec).expect_err("case hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn tlp_omits_above_ceiling_shared_neighbors_and_evidence() {
        let mut data = seeded_case();
        let red_source = source(
            &data,
            12,
            "secret",
            Provenance::Collected,
            Some("A1"),
            stamp(1),
        );
        data.entities[0].source_ids.push(red_source.id);
        data.entities[1].source_ids.push(red_source.id);
        let mut red_source = red_source;
        red_source.fields.push(OBJECT_MARKING_FIELD, "tlp:red");
        data.sources.push(red_source);
        let mut spec = spec_for(&[Uuid::from_u128(101), Uuid::from_u128(102)]);
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let view = compare_entities(&data, &spec).expect("redacted");
        let json = compare_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(105).to_string()));
        assert!(!json.contains(&Uuid::from_u128(12).to_string()));
        assert!(
            view.shared_neighbors
                .iter()
                .all(|row| row.entity.id != Uuid::from_u128(105))
        );
        assert_eq!(view.pairwise[0].shared_neighbor_count, 1);
        assert!(
            view.visible_entities
                .iter()
                .all(|entity| entity.id != Uuid::from_u128(105))
        );
    }

    #[test]
    fn payload_cap_and_known_at_without_as_of_are_rejected() {
        let cap = enforce_compare_payload_cap(MAX_COMPARE_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(!cap.is_not_found());
        let request = CompareEntitiesRequest {
            entity_ids: vec![
                Uuid::from_u128(101).to_string(),
                Uuid::from_u128(102).to_string(),
            ],
            known_at: Some("2024-01-01T00:00:00Z".into()),
            ..CompareEntitiesRequest::default()
        };
        let error = validate_compare_spec(&request, None, Some(stamp(1))).expect_err("known");
        assert!(!error.is_not_found());
    }

    #[test]
    fn absorbed_entity_resolves_to_canonical_survivor() {
        let mut data = seeded_case();
        data.resolutions.push(Resolution {
            id: Uuid::from_u128(800),
            investigation_id: data.investigation.id,
            seq: 1,
            canonical_id: Uuid::from_u128(101),
            constituent_ids: vec![Uuid::from_u128(101), Uuid::from_u128(103)],
            status: ResolutionStatus::Active,
            reason: "same host".into(),
            created_by: "analyst".into(),
            created_at: stamp(2),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        let view = compare_entities(
            &data,
            &spec_for(&[Uuid::from_u128(103), Uuid::from_u128(102)]),
        )
        .expect("canonical");
        assert_eq!(view.entities[0].id, Uuid::from_u128(101));
        assert!(
            view.visible_entities
                .iter()
                .all(|entity| entity.id != Uuid::from_u128(103))
        );
    }
}
