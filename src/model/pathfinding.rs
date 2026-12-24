//! Graph Pathfinding, K-Shortest Paths & Flow Chokepoint Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies optional bi-temporal [`snapshot_as_of`] and marking-ceiling
//! [`redact_investigation`] **before** resolving endpoints or walking edges so
//! above-ceiling identifiers never leak. Domain algorithms are deterministic and
//! idempotent.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::graph_intel::PathDirection;
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::{Relationship, normalize_relationship_kind};
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workbench::REDACTED_CASE_NAME;
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by pathfinding analyze (32 KiB).
pub const MAX_PATHFINDING_PAYLOAD_BYTES: usize = 32 * 1024;

/// Default hop ceiling when the caller omits `max_hops`.
pub const DEFAULT_PATHFINDING_MAX_HOPS: usize = 6;

/// Inclusive lower bound for `max_hops`.
pub const MIN_PATHFINDING_MAX_HOPS: usize = 1;

/// Inclusive upper bound for `max_hops`.
pub const MAX_PATHFINDING_MAX_HOPS: usize = 10;

/// Default K when the caller omits `max_paths`.
pub const DEFAULT_PATHFINDING_MAX_PATHS: usize = 5;

/// Inclusive lower bound for `max_paths`.
pub const MIN_PATHFINDING_MAX_PATHS: usize = 1;

/// Inclusive upper bound for `max_paths`.
pub const MAX_PATHFINDING_MAX_PATHS: usize = 12;

const COST_HOPS: u64 = 1;
const COST_CONFIDENCE_CONFIRMED: u64 = 1;
const COST_CONFIDENCE_HIGH: u64 = 2;
const COST_CONFIDENCE_MEDIUM: u64 = 3;
const COST_CONFIDENCE_LOW: u64 = 4;
const COST_CONFIDENCE_UNKNOWN: u64 = 5;
const COST_PROVENANCE_COLLECTED: u64 = 1;
const COST_PROVENANCE_EXTERNAL: u64 = 1;
const COST_PROVENANCE_ANALYST: u64 = 3;
const COST_PROVENANCE_AGENT: u64 = 8;

/// How path cost is computed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathWeightMode {
    /// Every hop costs 1 (default).
    #[default]
    Hops,
    /// Lower-confidence links cost more.
    Confidence,
    /// `COL`/`EXT` cost less than `ANL`; `AI` carries a clear penalty.
    ProvenanceWeighted,
}

impl PathWeightMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hops => "hops",
            Self::Confidence => "confidence",
            Self::ProvenanceWeighted => "provenance_weighted",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, PathfindingError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "hops" | "hop" => Ok(Self::Hops),
            "confidence" => Ok(Self::Confidence),
            "provenance_weighted" | "provenance" => Ok(Self::ProvenanceWeighted),
            other => Err(PathfindingError::bad_request(format!(
                "invalid weight_mode {other:?}; use hops, confidence, or provenance_weighted"
            ))),
        }
    }
}

/// Unvalidated JSON body for `POST …/pathfinding/analyze`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PathfindingRequest {
    #[serde(default)]
    pub source_entity_id: Option<String>,
    #[serde(default)]
    pub target_entity_id: Option<String>,
    #[serde(default)]
    pub max_hops: Option<usize>,
    #[serde(default)]
    pub max_paths: Option<usize>,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub weight_mode: Option<String>,
    #[serde(default)]
    pub allowed_predicates: Option<Vec<String>>,
    #[serde(default)]
    pub exclude_entity_ids: Option<Vec<String>>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
}

/// Validated pathfinding specification.
#[derive(Clone, Debug, PartialEq)]
pub struct PathfindingSpec {
    pub source_entity_id: Uuid,
    pub target_entity_id: Uuid,
    pub max_hops: usize,
    pub max_paths: usize,
    pub direction: PathDirection,
    pub weight_mode: PathWeightMode,
    pub allowed_predicates: Vec<String>,
    pub exclude_entity_ids: Vec<Uuid>,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathfindingError {
    BadRequest(String),
    NotFound(String),
}

impl PathfindingError {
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

impl std::fmt::Display for PathfindingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for PathfindingError {}

/// Visible entity summary used by selectors and path nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathfindingEntity {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
}

/// One hop on a discovered path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathfindingEdge {
    pub relationship_id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub predicate: String,
    pub confidence: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub reversed: bool,
    pub weight: u64,
}

/// One ranked simple path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathfindingPath {
    pub rank: usize,
    pub hop_count: usize,
    pub total_weight: u64,
    pub min_confidence: String,
    pub worst_provenance: String,
    pub has_ai_dependency: bool,
    pub nodes: Vec<PathfindingEntity>,
    pub edges: Vec<PathfindingEdge>,
}

/// Intermediate node that appears on discovered paths.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathfindingChokepoint {
    pub entity: PathfindingEntity,
    pub path_count: usize,
    pub path_coverage_ratio: f64,
    pub is_mandatory_chokepoint: bool,
}

/// Full read-only pathfinding payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathfindingView {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub source: PathfindingEntity,
    pub target: PathfindingEntity,
    pub direction: PathDirection,
    pub weight_mode: PathWeightMode,
    pub max_hops: usize,
    pub max_paths: usize,
    pub allowed_predicates: Vec<String>,
    pub exclude_entity_ids: Vec<Uuid>,
    pub paths: Vec<PathfindingPath>,
    pub chokepoints: Vec<PathfindingChokepoint>,
    pub min_edge_cut: usize,
    pub min_vertex_cut: usize,
    pub mandatory_cut_vertices: Vec<PathfindingEntity>,
    pub visible_entities: Vec<PathfindingEntity>,
    pub available_predicates: Vec<String>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AdjEdge {
    relationship_id: Uuid,
    predicate: String,
    confidence: Confidence,
    provenance: Provenance,
    neighbor: Uuid,
    reversed: bool,
    weight: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PathCandidate {
    total_weight: u64,
    hop_count: usize,
    nodes: Vec<Uuid>,
    edges: Vec<AdjEdge>,
}

impl Ord for PathCandidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.total_weight
            .cmp(&other.total_weight)
            .then(self.hop_count.cmp(&other.hop_count))
            .then(self.nodes.cmp(&other.nodes))
            .then_with(|| edge_ids(&self.edges).cmp(&edge_ids(&other.edges)))
    }
}

impl PartialOrd for PathCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Rejects a request whose serialized size exceeds [`MAX_PATHFINDING_PAYLOAD_BYTES`].
pub fn enforce_pathfinding_payload_cap(byte_len: usize) -> Result<(), PathfindingError> {
    if byte_len > MAX_PATHFINDING_PAYLOAD_BYTES {
        return Err(PathfindingError::bad_request(format!(
            "pathfinding payload is {byte_len} bytes; maximum is {MAX_PATHFINDING_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates a request after timestamps have been parsed by the HTTP layer.
pub fn validate_pathfinding_spec(
    request: &PathfindingRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<PathfindingSpec, PathfindingError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(PathfindingError::bad_request("known_at requires as_of"));
    }
    let source_entity_id = parse_endpoint_uuid(request.source_entity_id.as_deref())?;
    let target_entity_id = parse_endpoint_uuid(request.target_entity_id.as_deref())?;
    let max_hops = clamp_range(
        request.max_hops.unwrap_or(DEFAULT_PATHFINDING_MAX_HOPS),
        MIN_PATHFINDING_MAX_HOPS,
        MAX_PATHFINDING_MAX_HOPS,
        "max_hops",
    )?;
    let max_paths = clamp_range(
        request.max_paths.unwrap_or(DEFAULT_PATHFINDING_MAX_PATHS),
        MIN_PATHFINDING_MAX_PATHS,
        MAX_PATHFINDING_MAX_PATHS,
        "max_paths",
    )?;
    let direction = parse_direction(request.direction.as_deref())?;
    let weight_mode = match request.weight_mode.as_deref() {
        None => PathWeightMode::Hops,
        Some(raw) => PathWeightMode::parse(raw)?,
    };
    let allowed_predicates = normalize_predicates(request.allowed_predicates.as_deref());
    let exclude_entity_ids = parse_exclude_ids(request.exclude_entity_ids.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            PathfindingError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(PathfindingSpec {
        source_entity_id,
        target_entity_id,
        max_hops,
        max_paths,
        direction,
        weight_mode,
        allowed_predicates,
        exclude_entity_ids,
        marking_ceiling,
        as_of,
        known_at,
    })
}

/// Builds the read-only pathfinding view. Applies `as_of` then TLP redaction first.
pub fn analyze_pathfinding(
    data: &InvestigationData,
    spec: &PathfindingSpec,
) -> Result<PathfindingView, PathfindingError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(PathfindingError::bad_request("known_at requires as_of"));
    }
    let original_marking = data.investigation.marking;
    let case_exceeds_ceiling = spec
        .marking_ceiling
        .is_some_and(|ceiling| original_marking.exceeds(ceiling));
    let visible = prepare_visible_data(data, spec);
    let source = visible_canonical_entity(&visible, spec.source_entity_id).ok_or_else(|| {
        PathfindingError::not_found("entity does not exist in this investigation")
    })?;
    let target = visible_canonical_entity(&visible, spec.target_entity_id).ok_or_else(|| {
        PathfindingError::not_found("entity does not exist in this investigation")
    })?;
    let source_id = source.id;
    let target_id = target.id;
    let excluded = resolve_excluded_ids(&visible, &spec.exclude_entity_ids);
    if excluded.contains(&source_id) || excluded.contains(&target_id) {
        return Err(PathfindingError::bad_request(
            "exclude_entity_ids cannot include the source or target",
        ));
    }
    let graph = ProjectedGraph::build(
        &visible,
        spec.direction,
        spec.weight_mode,
        &spec.allowed_predicates,
        &excluded,
    );
    let candidates = yen_k_shortest(
        &graph.simple,
        source_id,
        target_id,
        spec.max_hops,
        spec.max_paths,
    );
    let entities_by_id = index_entities(&visible);
    let paths = rank_paths(&candidates, &entities_by_id, original_marking);
    let cut_vertices = mandatory_cut_vertices(&graph.simple, source_id, target_id);
    let chokepoints = build_chokepoints(
        &paths,
        &cut_vertices,
        source_id,
        target_id,
        &entities_by_id,
        original_marking,
        &visible,
    );
    let min_edge_cut = edge_connectivity(&graph.multi, source_id, target_id, spec.direction);
    let min_vertex_cut = vertex_connectivity(&graph.simple, source_id, target_id, spec.direction);
    let visible_entities = visible_entity_summaries(&visible, original_marking, &excluded);
    let available_predicates = graph.available_predicates.clone();
    let case_name = if case_exceeds_ceiling {
        REDACTED_CASE_NAME.to_string()
    } else {
        visible.investigation.name.clone()
    };
    Ok(PathfindingView {
        case_id: data.investigation.id,
        case_name,
        effective_marking: visible.investigation.marking,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        source: entity_summary(source, original_marking),
        target: entity_summary(target, original_marking),
        direction: spec.direction,
        weight_mode: spec.weight_mode,
        max_hops: spec.max_hops,
        max_paths: spec.max_paths,
        allowed_predicates: spec.allowed_predicates.clone(),
        exclude_entity_ids: excluded.into_iter().collect(),
        paths,
        chokepoints,
        min_edge_cut,
        min_vertex_cut,
        mandatory_cut_vertices: cut_vertices
            .iter()
            .filter_map(|id| entities_by_id.get(id).copied())
            .map(|entity| entity_summary(entity, original_marking))
            .collect(),
        visible_entities,
        available_predicates,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a pathfinding payload to JSON for leak tests. Never panics.
pub fn pathfinding_json_for_leak_check(view: &PathfindingView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_endpoint_uuid(raw: Option<&str>) -> Result<Uuid, PathfindingError> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Err(PathfindingError::not_found(
            "entity does not exist in this investigation",
        ));
    };
    Uuid::parse_str(value)
        .map_err(|_| PathfindingError::not_found("entity does not exist in this investigation"))
}

fn parse_exclude_ids(raw: Option<&[String]>) -> Result<Vec<Uuid>, PathfindingError> {
    let Some(values) = raw else {
        return Ok(Vec::new());
    };
    let mut ids = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = Uuid::parse_str(trimmed).map_err(|_| {
            PathfindingError::bad_request(format!("invalid exclude_entity_ids value {trimmed:?}"))
        })?;
        ids.push(id);
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn parse_direction(raw: Option<&str>) -> Result<PathDirection, PathfindingError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(PathDirection::Undirected),
        Some(value) => match value.to_ascii_lowercase().as_str() {
            "undirected" => Ok(PathDirection::Undirected),
            "directed" => Ok(PathDirection::Directed),
            other => Err(PathfindingError::bad_request(format!(
                "invalid direction {other:?}; use undirected or directed"
            ))),
        },
    }
}

fn clamp_range(
    value: usize,
    min: usize,
    max: usize,
    name: &str,
) -> Result<usize, PathfindingError> {
    if value < min || value > max {
        return Err(PathfindingError::bad_request(format!(
            "{name} must be in {min}..={max}; got {value}"
        )));
    }
    Ok(value)
}

fn normalize_predicates(raw: Option<&[String]>) -> Vec<String> {
    let Some(values) = raw else {
        return Vec::new();
    };
    let mut predicates: Vec<String> = values
        .iter()
        .map(|value| normalize_relationship_kind(value))
        .filter(|value| !value.is_empty())
        .collect();
    predicates.sort();
    predicates.dedup();
    predicates
}

fn prepare_visible_data(data: &InvestigationData, spec: &PathfindingSpec) -> InvestigationData {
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
    data.relationships.retain(|relationship| {
        relationship.created_at <= ceiling
            && kept_entities.contains(&relationship.from_id)
            && kept_entities.contains(&relationship.to_id)
    });
}

fn visible_canonical_entity(data: &InvestigationData, entity_id: Uuid) -> Option<&Entity> {
    data.entities.iter().find(|entity| entity.id == entity_id)?;
    let canonical_id = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical_id && !data.is_absorbed(entity.id))
}

fn resolve_excluded_ids(data: &InvestigationData, exclude_entity_ids: &[Uuid]) -> BTreeSet<Uuid> {
    let mut excluded = BTreeSet::new();
    for entity_id in exclude_entity_ids {
        if let Some(entity) = visible_canonical_entity(data, *entity_id) {
            excluded.insert(entity.id);
        }
    }
    excluded
}

fn entity_summary(entity: &Entity, case_marking: Marking) -> PathfindingEntity {
    PathfindingEntity {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        value: entity.value.clone(),
        marking: effective_marking(case_marking, entity.marking()),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
    }
}

fn index_entities(data: &InvestigationData) -> HashMap<Uuid, &Entity> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| (entity.id, entity))
        .collect()
}

fn visible_entity_summaries(
    data: &InvestigationData,
    case_marking: Marking,
    excluded: &BTreeSet<Uuid>,
) -> Vec<PathfindingEntity> {
    let mut entities: Vec<PathfindingEntity> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id) && !excluded.contains(&entity.id))
        .map(|entity| entity_summary(entity, case_marking))
        .collect();
    entities.sort_by_key(|entity| entity.id);
    entities
}

fn edge_weight(mode: PathWeightMode, relationship: &Relationship) -> u64 {
    match mode {
        PathWeightMode::Hops => COST_HOPS,
        PathWeightMode::Confidence => confidence_cost(relationship.confidence),
        PathWeightMode::ProvenanceWeighted => provenance_cost(relationship.provenance),
    }
}

fn confidence_cost(confidence: Confidence) -> u64 {
    match confidence {
        Confidence::Confirmed => COST_CONFIDENCE_CONFIRMED,
        Confidence::High => COST_CONFIDENCE_HIGH,
        Confidence::Medium => COST_CONFIDENCE_MEDIUM,
        Confidence::Low => COST_CONFIDENCE_LOW,
        Confidence::Unknown => COST_CONFIDENCE_UNKNOWN,
    }
}

fn provenance_cost(provenance: Provenance) -> u64 {
    match provenance {
        Provenance::Collected => COST_PROVENANCE_COLLECTED,
        Provenance::External => COST_PROVENANCE_EXTERNAL,
        Provenance::Analyst | Provenance::Analytical => COST_PROVENANCE_ANALYST,
        Provenance::Agent => COST_PROVENANCE_AGENT,
    }
}

fn provenance_rank(badge: &str) -> u8 {
    match badge {
        "COL" => 0,
        "EXT" => 1,
        "ANL" => 2,
        "AI" => 3,
        _ => 4,
    }
}

fn confidence_rank(value: &str) -> u8 {
    match value {
        "confirmed" => 4,
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

struct ProjectedGraph {
    simple: BTreeMap<Uuid, Vec<AdjEdge>>,
    multi: BTreeMap<Uuid, Vec<AdjEdge>>,
    available_predicates: Vec<String>,
}

impl ProjectedGraph {
    fn build(
        data: &InvestigationData,
        direction: PathDirection,
        weight_mode: PathWeightMode,
        allowed_predicates: &[String],
        excluded: &BTreeSet<Uuid>,
    ) -> Self {
        let allowed: BTreeSet<String> = allowed_predicates.iter().cloned().collect();
        let mut simple: BTreeMap<Uuid, Vec<AdjEdge>> = BTreeMap::new();
        let mut multi: BTreeMap<Uuid, Vec<AdjEdge>> = BTreeMap::new();
        let mut predicates = BTreeSet::new();
        for entity in &data.entities {
            if data.is_absorbed(entity.id) || excluded.contains(&entity.id) {
                continue;
            }
            simple.entry(entity.id).or_default();
            multi.entry(entity.id).or_default();
        }
        for relationship in &data.relationships {
            if let Some((from_id, to_id, edge_fwd, edge_rev)) =
                project_relationship(data, relationship, weight_mode, &allowed, excluded)
            {
                predicates.insert(edge_fwd.predicate.clone());
                push_edge(&mut multi, from_id, edge_fwd.clone());
                insert_best_edge(&mut simple, from_id, edge_fwd);
                if direction == PathDirection::Undirected
                    && let Some(reversed) = edge_rev
                {
                    push_edge(&mut multi, to_id, reversed.clone());
                    insert_best_edge(&mut simple, to_id, reversed);
                }
            }
        }
        for edges in simple.values_mut() {
            sort_adj(edges);
        }
        for edges in multi.values_mut() {
            sort_adj(edges);
        }
        Self {
            simple,
            multi,
            available_predicates: predicates.into_iter().collect(),
        }
    }
}

fn project_relationship(
    data: &InvestigationData,
    relationship: &Relationship,
    weight_mode: PathWeightMode,
    allowed: &BTreeSet<String>,
    excluded: &BTreeSet<Uuid>,
) -> Option<(Uuid, Uuid, AdjEdge, Option<AdjEdge>)> {
    let from_id = data.canonical_id(relationship.from_id);
    let to_id = data.canonical_id(relationship.to_id);
    if from_id == to_id {
        return None;
    }
    if data.is_absorbed(from_id) || data.is_absorbed(to_id) {
        return None;
    }
    if excluded.contains(&from_id) || excluded.contains(&to_id) {
        return None;
    }
    if !entity_visible(data, from_id) || !entity_visible(data, to_id) {
        return None;
    }
    let predicate = normalize_relationship_kind(&relationship.kind);
    if !allowed.is_empty() && !allowed.contains(&predicate) {
        return None;
    }
    let weight = edge_weight(weight_mode, relationship);
    let forward = AdjEdge {
        relationship_id: relationship.id,
        predicate: predicate.clone(),
        confidence: relationship.confidence,
        provenance: relationship.provenance,
        neighbor: to_id,
        reversed: false,
        weight,
    };
    let reverse = AdjEdge {
        relationship_id: relationship.id,
        predicate,
        confidence: relationship.confidence,
        provenance: relationship.provenance,
        neighbor: from_id,
        reversed: true,
        weight,
    };
    Some((from_id, to_id, forward, Some(reverse)))
}

fn entity_visible(data: &InvestigationData, entity_id: Uuid) -> bool {
    data.entities
        .iter()
        .any(|entity| entity.id == entity_id && !data.is_absorbed(entity.id))
}

fn push_edge(adjacency: &mut BTreeMap<Uuid, Vec<AdjEdge>>, from_id: Uuid, edge: AdjEdge) {
    adjacency.entry(from_id).or_default().push(edge);
}

fn insert_best_edge(adjacency: &mut BTreeMap<Uuid, Vec<AdjEdge>>, from_id: Uuid, edge: AdjEdge) {
    let edges = adjacency.entry(from_id).or_default();
    if let Some(existing) = edges.iter_mut().find(|item| item.neighbor == edge.neighbor) {
        if edge_better(&edge, existing) {
            *existing = edge;
        }
        return;
    }
    edges.push(edge);
}

fn edge_better(candidate: &AdjEdge, current: &AdjEdge) -> bool {
    candidate
        .weight
        .cmp(&current.weight)
        .then(candidate.relationship_id.cmp(&current.relationship_id))
        == std::cmp::Ordering::Less
}

fn sort_adj(edges: &mut [AdjEdge]) {
    edges.sort_by(|left, right| {
        left.neighbor
            .cmp(&right.neighbor)
            .then(left.relationship_id.cmp(&right.relationship_id))
    });
}

fn yen_k_shortest(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
    max_hops: usize,
    max_paths: usize,
) -> Vec<PathCandidate> {
    if source == target {
        return vec![PathCandidate {
            total_weight: 0,
            hop_count: 0,
            nodes: vec![source],
            edges: Vec::new(),
        }];
    }
    let Some(first) = dijkstra(
        adjacency,
        source,
        target,
        max_hops,
        &HashSet::new(),
        &HashSet::new(),
    ) else {
        return Vec::new();
    };
    let mut accepted: Vec<PathCandidate> = vec![first];
    let mut candidates: BTreeSet<PathCandidate> = BTreeSet::new();
    while accepted.len() < max_paths {
        let Some(previous) = accepted.last().cloned() else {
            break;
        };
        if previous.nodes.len() < 2 {
            break;
        }
        for spur_index in 0..previous.nodes.len() - 1 {
            let Some(&spur_node) = previous.nodes.get(spur_index) else {
                continue;
            };
            let root_nodes = previous.nodes[..=spur_index].to_vec();
            let root_edges = previous.edges[..spur_index].to_vec();
            let banned_edges = banned_root_edges(&accepted, &root_nodes);
            let mut banned_nodes: HashSet<Uuid> = root_nodes.iter().copied().collect();
            banned_nodes.remove(&spur_node);
            let remaining_hops = max_hops.saturating_sub(spur_index);
            if remaining_hops == 0 {
                continue;
            }
            let Some(spur_path) = dijkstra(
                adjacency,
                spur_node,
                target,
                remaining_hops,
                &banned_nodes,
                &banned_edges,
            ) else {
                continue;
            };
            let combined = combine_root_and_spur(&root_nodes, &root_edges, &spur_path);
            if combined.hop_count > max_hops {
                continue;
            }
            if accepted.iter().any(|path| path.nodes == combined.nodes) {
                continue;
            }
            candidates.insert(combined);
        }
        let Some(next) = candidates.pop_first() else {
            break;
        };
        accepted.push(next);
    }
    accepted
}

fn banned_root_edges(accepted: &[PathCandidate], root_nodes: &[Uuid]) -> HashSet<(Uuid, Uuid)> {
    let mut banned = HashSet::new();
    for path in accepted {
        if path.nodes.len() <= root_nodes.len() {
            continue;
        }
        if path.nodes[..root_nodes.len()] != *root_nodes {
            continue;
        }
        if let (Some(&from_id), Some(&to_id)) = (
            path.nodes.get(root_nodes.len() - 1),
            path.nodes.get(root_nodes.len()),
        ) {
            banned.insert((from_id, to_id));
        }
    }
    banned
}

fn combine_root_and_spur(
    root_nodes: &[Uuid],
    root_edges: &[AdjEdge],
    spur: &PathCandidate,
) -> PathCandidate {
    let mut nodes = root_nodes.to_vec();
    if spur.nodes.len() > 1 {
        nodes.extend_from_slice(&spur.nodes[1..]);
    }
    let mut edges = root_edges.to_vec();
    edges.extend(spur.edges.iter().cloned());
    let total_weight = edges.iter().map(|edge| edge.weight).sum();
    PathCandidate {
        total_weight,
        hop_count: edges.len(),
        nodes,
        edges,
    }
}

type DijkstraBest = (u64, usize, Vec<Uuid>);
type DijkstraHeapEntry = Reverse<(u64, usize, Vec<Uuid>, Uuid)>;

fn dijkstra(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
    max_hops: usize,
    banned_nodes: &HashSet<Uuid>,
    banned_edges: &HashSet<(Uuid, Uuid)>,
) -> Option<PathCandidate> {
    if banned_nodes.contains(&source) || banned_nodes.contains(&target) {
        return None;
    }
    let mut best: HashMap<Uuid, DijkstraBest> = HashMap::new();
    let mut previous: HashMap<Uuid, (Uuid, AdjEdge)> = HashMap::new();
    let mut heap: BinaryHeap<DijkstraHeapEntry> = BinaryHeap::new();
    best.insert(source, (0, 0, vec![source]));
    heap.push(Reverse((0, 0, vec![source], source)));
    while let Some(Reverse((cost, hops, path_nodes, node))) = heap.pop() {
        if let Some((best_cost, best_hops, best_path)) = best.get(&node)
            && (cost, hops, path_nodes.as_slice()) > (*best_cost, *best_hops, best_path.as_slice())
        {
            continue;
        }
        if node == target {
            return reconstruct_path(source, target, cost, &previous);
        }
        if hops >= max_hops {
            continue;
        }
        let Some(edges) = adjacency.get(&node) else {
            continue;
        };
        for edge in edges {
            if banned_nodes.contains(&edge.neighbor) {
                continue;
            }
            if banned_edges.contains(&(node, edge.neighbor)) {
                continue;
            }
            if path_nodes.contains(&edge.neighbor) {
                continue;
            }
            let next_cost = cost.saturating_add(edge.weight);
            let next_hops = hops + 1;
            let mut next_path = path_nodes.clone();
            next_path.push(edge.neighbor);
            let better = match best.get(&edge.neighbor) {
                None => true,
                Some((best_cost, best_hops, best_path)) => {
                    (next_cost, next_hops, next_path.as_slice())
                        < (*best_cost, *best_hops, best_path.as_slice())
                }
            };
            if !better {
                continue;
            }
            best.insert(edge.neighbor, (next_cost, next_hops, next_path.clone()));
            previous.insert(edge.neighbor, (node, edge.clone()));
            heap.push(Reverse((next_cost, next_hops, next_path, edge.neighbor)));
        }
    }
    None
}

fn reconstruct_path(
    source: Uuid,
    target: Uuid,
    total_weight: u64,
    previous: &HashMap<Uuid, (Uuid, AdjEdge)>,
) -> Option<PathCandidate> {
    if source == target {
        return Some(PathCandidate {
            total_weight: 0,
            hop_count: 0,
            nodes: vec![source],
            edges: Vec::new(),
        });
    }
    let mut nodes = vec![target];
    let mut edges = Vec::new();
    let mut current = target;
    let mut guard = 0usize;
    while current != source {
        let (prev, edge) = previous.get(&current)?;
        edges.push(edge.clone());
        nodes.push(*prev);
        current = *prev;
        guard += 1;
        if guard > previous.len() + 1 {
            return None;
        }
    }
    nodes.reverse();
    edges.reverse();
    Some(PathCandidate {
        total_weight,
        hop_count: edges.len(),
        nodes,
        edges,
    })
}

fn rank_paths(
    candidates: &[PathCandidate],
    entities_by_id: &HashMap<Uuid, &Entity>,
    case_marking: Marking,
) -> Vec<PathfindingPath> {
    candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let nodes = candidate
                .nodes
                .iter()
                .filter_map(|id| entities_by_id.get(id).copied())
                .map(|entity| entity_summary(entity, case_marking))
                .collect();
            let edges: Vec<PathfindingEdge> = candidate
                .edges
                .iter()
                .enumerate()
                .filter_map(|(edge_index, edge)| {
                    let from_id = *candidate.nodes.get(edge_index)?;
                    Some(PathfindingEdge {
                        relationship_id: edge.relationship_id,
                        from_id,
                        to_id: edge.neighbor,
                        predicate: edge.predicate.clone(),
                        confidence: edge.confidence.as_str().to_string(),
                        provenance: edge.provenance.as_str().to_string(),
                        provenance_badge: edge.provenance.badge().to_string(),
                        reversed: edge.reversed,
                        weight: edge.weight,
                    })
                })
                .collect();
            PathfindingPath {
                rank: index + 1,
                hop_count: candidate.hop_count,
                total_weight: candidate.total_weight,
                min_confidence: bottleneck_confidence(&edges),
                worst_provenance: worst_provenance(&edges),
                has_ai_dependency: edges.iter().any(|edge| edge.provenance_badge == "AI"),
                nodes,
                edges,
            }
        })
        .collect()
}

fn bottleneck_confidence(edges: &[PathfindingEdge]) -> String {
    match edges
        .iter()
        .min_by_key(|edge| confidence_rank(&edge.confidence))
    {
        Some(edge) => edge.confidence.clone(),
        None => Confidence::Unknown.as_str().to_string(),
    }
}

fn worst_provenance(edges: &[PathfindingEdge]) -> String {
    match edges
        .iter()
        .max_by_key(|edge| provenance_rank(&edge.provenance_badge))
    {
        Some(edge) => edge.provenance_badge.clone(),
        None => Provenance::Collected.badge().to_string(),
    }
}

fn build_chokepoints(
    paths: &[PathfindingPath],
    cut_vertices: &BTreeSet<Uuid>,
    source_id: Uuid,
    target_id: Uuid,
    entities_by_id: &HashMap<Uuid, &Entity>,
    case_marking: Marking,
    data: &InvestigationData,
) -> Vec<PathfindingChokepoint> {
    if paths.is_empty() {
        return Vec::new();
    }
    let mut counts: BTreeMap<Uuid, usize> = BTreeMap::new();
    for path in paths {
        let mut seen = BTreeSet::new();
        for node in &path.nodes {
            if node.id == source_id || node.id == target_id {
                continue;
            }
            if seen.insert(node.id) {
                *counts.entry(node.id).or_insert(0) += 1;
            }
        }
    }
    let path_total = paths.len() as f64;
    let mut rows: Vec<PathfindingChokepoint> = counts
        .into_iter()
        .filter_map(|(entity_id, path_count)| {
            let entity = entities_by_id.get(&entity_id).copied()?;
            if data.is_absorbed(entity.id) {
                return None;
            }
            let path_coverage_ratio = path_count as f64 / path_total;
            let on_all_paths = path_count == paths.len();
            let severs_all = cut_vertices.contains(&entity_id);
            Some(PathfindingChokepoint {
                entity: entity_summary(entity, case_marking),
                path_count,
                path_coverage_ratio,
                is_mandatory_chokepoint: on_all_paths || severs_all,
            })
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .path_count
            .cmp(&left.path_count)
            .then(left.entity.id.cmp(&right.entity.id))
    });
    rows
}

fn mandatory_cut_vertices(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
) -> BTreeSet<Uuid> {
    let mut cuts = BTreeSet::new();
    if source == target {
        return cuts;
    }
    if !reachable(adjacency, source, target, None) {
        return cuts;
    }
    for node in adjacency.keys().copied() {
        if node == source || node == target {
            continue;
        }
        if !reachable(adjacency, source, target, Some(node)) {
            cuts.insert(node);
        }
    }
    cuts
}

fn reachable(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
    removed: Option<Uuid>,
) -> bool {
    if removed == Some(source) || removed == Some(target) {
        return false;
    }
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(source);
    seen.insert(source);
    while let Some(node) = queue.pop_front() {
        if node == target {
            return true;
        }
        let Some(edges) = adjacency.get(&node) else {
            continue;
        };
        for edge in edges {
            if removed == Some(edge.neighbor) {
                continue;
            }
            if seen.insert(edge.neighbor) {
                queue.push_back(edge.neighbor);
            }
        }
    }
    false
}

fn edge_connectivity(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
    direction: PathDirection,
) -> usize {
    if source == target {
        return 0;
    }
    let mut nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    nodes.sort();
    let index: HashMap<Uuid, usize> = nodes
        .iter()
        .enumerate()
        .map(|(idx, id)| (*id, idx))
        .collect();
    let Some(&source_idx) = index.get(&source) else {
        return 0;
    };
    let Some(&target_idx) = index.get(&target) else {
        return 0;
    };
    let mut residual = vec![BTreeMap::<usize, i32>::new(); nodes.len()];
    let mut seen_undirected = HashSet::new();
    for (from_id, edges) in adjacency {
        let Some(&from_idx) = index.get(from_id) else {
            continue;
        };
        for edge in edges {
            let Some(&to_idx) = index.get(&edge.neighbor) else {
                continue;
            };
            if direction == PathDirection::Undirected {
                let key = undirected_edge_key(*from_id, edge.neighbor, edge.relationship_id);
                if !seen_undirected.insert(key) {
                    continue;
                }
                add_capacity(&mut residual, from_idx, to_idx, 1);
                add_capacity(&mut residual, to_idx, from_idx, 1);
            } else if !edge.reversed {
                add_capacity(&mut residual, from_idx, to_idx, 1);
            }
        }
    }
    max_flow(&mut residual, source_idx, target_idx)
}

fn vertex_connectivity(
    adjacency: &BTreeMap<Uuid, Vec<AdjEdge>>,
    source: Uuid,
    target: Uuid,
    direction: PathDirection,
) -> usize {
    if source == target {
        return 0;
    }
    let mut nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    nodes.sort();
    let mut index: HashMap<Uuid, usize> = HashMap::new();
    for (idx, id) in nodes.iter().enumerate() {
        index.insert(*id, idx);
    }
    let n = nodes.len();
    let split_len = n * 2;
    let mut residual = vec![BTreeMap::<usize, i32>::new(); split_len];
    for (idx, id) in nodes.iter().enumerate() {
        let capacity = if *id == source || *id == target {
            i32::MAX / 4
        } else {
            1
        };
        add_capacity(&mut residual, in_node(idx), out_node(idx), capacity);
    }
    let mut seen_undirected = HashSet::new();
    for (from_id, edges) in adjacency {
        let Some(&from_idx) = index.get(from_id) else {
            continue;
        };
        for edge in edges {
            let Some(&to_idx) = index.get(&edge.neighbor) else {
                continue;
            };
            if direction == PathDirection::Undirected {
                let key = (*from_id.min(&edge.neighbor), *from_id.max(&edge.neighbor));
                if !seen_undirected.insert(key) {
                    continue;
                }
                add_capacity(&mut residual, out_node(from_idx), in_node(to_idx), 1);
                add_capacity(&mut residual, out_node(to_idx), in_node(from_idx), 1);
            } else if !edge.reversed {
                add_capacity(&mut residual, out_node(from_idx), in_node(to_idx), 1);
            }
        }
    }
    let Some(&source_idx) = index.get(&source) else {
        return 0;
    };
    let Some(&target_idx) = index.get(&target) else {
        return 0;
    };
    max_flow(&mut residual, out_node(source_idx), in_node(target_idx))
}

fn in_node(index: usize) -> usize {
    index * 2
}

fn out_node(index: usize) -> usize {
    index * 2 + 1
}

fn undirected_edge_key(left: Uuid, right: Uuid, relationship_id: Uuid) -> (Uuid, Uuid, Uuid) {
    if left <= right {
        (left, right, relationship_id)
    } else {
        (right, left, relationship_id)
    }
}

fn add_capacity(residual: &mut [BTreeMap<usize, i32>], from: usize, to: usize, capacity: i32) {
    if from >= residual.len() || to >= residual.len() {
        return;
    }
    *residual[from].entry(to).or_insert(0) += capacity;
    residual[to].entry(from).or_insert(0);
}

fn max_flow(residual: &mut [BTreeMap<usize, i32>], source: usize, target: usize) -> usize {
    if source >= residual.len() || target >= residual.len() || source == target {
        return 0;
    }
    let mut flow = 0i32;
    while let Some(parent) = bfs_parent(residual, source, target) {
        let mut increment = i32::MAX;
        let mut current = target;
        while current != source {
            let Some(&prev) = parent.get(&current) else {
                increment = 0;
                break;
            };
            let capacity = residual[prev].get(&current).copied().unwrap_or(0);
            increment = increment.min(capacity);
            current = prev;
        }
        if increment <= 0 {
            break;
        }
        current = target;
        while current != source {
            let Some(&prev) = parent.get(&current) else {
                break;
            };
            if let Some(value) = residual[prev].get_mut(&current) {
                *value -= increment;
            }
            *residual[current].entry(prev).or_insert(0) += increment;
            current = prev;
        }
        flow = flow.saturating_add(increment);
    }
    usize::try_from(flow.max(0)).unwrap_or_default()
}

fn bfs_parent(
    residual: &[BTreeMap<usize, i32>],
    source: usize,
    target: usize,
) -> Option<HashMap<usize, usize>> {
    let mut parent = HashMap::new();
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    queue.push_back(source);
    seen.insert(source);
    while let Some(node) = queue.pop_front() {
        let Some(edges) = residual.get(node) else {
            continue;
        };
        for (&neighbor, &capacity) in edges {
            if capacity <= 0 || !seen.insert(neighbor) {
                continue;
            }
            parent.insert(neighbor, node);
            if neighbor == target {
                return Some(parent);
            }
            queue.push_back(neighbor);
        }
    }
    None
}

fn edge_ids(edges: &[AdjEdge]) -> Vec<Uuid> {
    edges.iter().map(|edge| edge.relationship_id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, EntityKind, Fields, Investigation, OBJECT_MARKING_FIELD, Provenance,
        Relationship,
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

    fn entity(data: &InvestigationData, seq: i64, value: &str, marking: Option<&str>) -> Entity {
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
            source_ids: Vec::new(),
            created_at: stamp(1),
            updated_at: stamp(1),
        }
    }

    fn relate(
        data: &InvestigationData,
        seq: i64,
        from: Uuid,
        to: Uuid,
        kind: &str,
        provenance: Provenance,
        confidence: Confidence,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance,
            confidence,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        }
    }

    fn spec(source: Uuid, target: Uuid) -> PathfindingSpec {
        PathfindingSpec {
            source_entity_id: source,
            target_entity_id: target,
            max_hops: DEFAULT_PATHFINDING_MAX_HOPS,
            max_paths: DEFAULT_PATHFINDING_MAX_PATHS,
            direction: PathDirection::Undirected,
            weight_mode: PathWeightMode::Hops,
            allowed_predicates: Vec::new(),
            exclude_entity_ids: Vec::new(),
            marking_ceiling: None,
            as_of: None,
            known_at: None,
        }
    }

    fn diamond_case() -> InvestigationData {
        let mut data = empty_case(1, "paths", Marking::TlpGreen);
        let source = entity(&data, 1, "source.example", None);
        let left = entity(&data, 2, "left.example", None);
        let right = entity(&data, 3, "right.example", None);
        let target = entity(&data, 4, "target.example", None);
        let red = entity(&data, 5, "secret-red.example", Some("tlp:red"));
        data.relationships.push(relate(
            &data,
            1,
            source.id,
            left.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            left.id,
            target.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            3,
            source.id,
            right.id,
            "related_to",
            Provenance::Agent,
            Confidence::Medium,
        ));
        data.relationships.push(relate(
            &data,
            4,
            right.id,
            target.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            5,
            source.id,
            red.id,
            "alias_of",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            6,
            red.id,
            target.id,
            "alias_of",
            Provenance::Collected,
            Confidence::High,
        ));
        data.entities.extend([source, left, right, target, red]);
        data
    }

    fn bridge_case() -> InvestigationData {
        let mut data = empty_case(2, "bridge", Marking::TlpGreen);
        let source = entity(&data, 1, "source.example", None);
        let bridge = entity(&data, 2, "bridge.example", None);
        let target = entity(&data, 3, "target.example", None);
        data.relationships.push(relate(
            &data,
            1,
            source.id,
            bridge.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            bridge.id,
            target.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.entities.extend([source, bridge, target]);
        data
    }

    #[test]
    fn k_shortest_simple_paths_are_ranked_deterministically() {
        let data = diamond_case();
        let source = Uuid::from_u128(101);
        let target = Uuid::from_u128(104);
        let view = analyze_pathfinding(&data, &spec(source, target)).expect("paths");
        assert!(view.paths.len() >= 2);
        assert_eq!(view.paths[0].rank, 1);
        assert_eq!(view.paths[0].hop_count, 2);
        assert_eq!(view.paths[1].rank, 2);
        let again = analyze_pathfinding(&data, &spec(source, target)).expect("again");
        assert_eq!(view.paths, again.paths);
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
    }

    #[test]
    fn directed_mode_respects_stored_edge_orientation() {
        let mut data = empty_case(3, "directed", Marking::TlpGreen);
        let source = entity(&data, 1, "source.example", None);
        let mid = entity(&data, 2, "mid.example", None);
        let target = entity(&data, 3, "target.example", None);
        data.relationships.push(relate(
            &data,
            1,
            target.id,
            mid.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            mid.id,
            source.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.entities.extend([source.clone(), mid, target.clone()]);
        let undirected =
            analyze_pathfinding(&data, &spec(source.id, target.id)).expect("undirected");
        assert_eq!(undirected.paths.len(), 1);
        let mut directed_spec = spec(source.id, target.id);
        directed_spec.direction = PathDirection::Directed;
        let directed = analyze_pathfinding(&data, &directed_spec).expect("directed");
        assert!(directed.paths.is_empty());
    }

    #[test]
    fn provenance_weighted_prefers_collected_over_ai() {
        let data = diamond_case();
        let mut weighted = spec(Uuid::from_u128(101), Uuid::from_u128(104));
        weighted.weight_mode = PathWeightMode::ProvenanceWeighted;
        weighted.max_paths = 2;
        weighted.marking_ceiling = Some(Marking::TlpGreen);
        let view = analyze_pathfinding(&data, &weighted).expect("weighted");
        assert_eq!(view.paths[0].worst_provenance, "COL");
        assert!(!view.paths[0].has_ai_dependency);
        assert!(view.paths[0].total_weight < view.paths[1].total_weight);
        assert!(view.paths[1].has_ai_dependency);
    }

    #[test]
    fn exclude_entity_ids_reroutes_around_what_if_nodes() {
        let data = diamond_case();
        let left = Uuid::from_u128(102);
        let mut excluded = spec(Uuid::from_u128(101), Uuid::from_u128(104));
        excluded.exclude_entity_ids = vec![left];
        excluded.marking_ceiling = Some(Marking::TlpGreen);
        let view = analyze_pathfinding(&data, &excluded).expect("excluded");
        assert!(
            view.paths
                .iter()
                .all(|path| path.nodes.iter().all(|node| node.id != left))
        );
        assert!(view.paths.iter().any(|path| {
            path.nodes
                .iter()
                .any(|node| node.id == Uuid::from_u128(103))
        }));
    }

    #[test]
    fn min_cuts_and_mandatory_vertices_are_exact_on_bridge_graph() {
        let data = bridge_case();
        let view = analyze_pathfinding(&data, &spec(Uuid::from_u128(101), Uuid::from_u128(103)))
            .expect("bridge");
        assert_eq!(view.min_edge_cut, 1);
        assert_eq!(view.min_vertex_cut, 1);
        assert_eq!(view.mandatory_cut_vertices.len(), 1);
        assert_eq!(view.mandatory_cut_vertices[0].id, Uuid::from_u128(102));
        assert!(view.chokepoints[0].is_mandatory_chokepoint);
    }

    #[test]
    fn diamond_graph_has_two_disjoint_routes() {
        let data = diamond_case();
        let mut open = spec(Uuid::from_u128(101), Uuid::from_u128(104));
        open.marking_ceiling = Some(Marking::TlpGreen);
        let view = analyze_pathfinding(&data, &open).expect("diamond");
        assert_eq!(view.min_edge_cut, 2);
        assert_eq!(view.min_vertex_cut, 2);
        assert!(view.mandatory_cut_vertices.is_empty());
    }

    #[test]
    fn above_ceiling_source_or_target_is_not_found() {
        let data = diamond_case();
        let mut hidden = spec(Uuid::from_u128(105), Uuid::from_u128(104));
        hidden.marking_ceiling = Some(Marking::TlpGreen);
        let error = analyze_pathfinding(&data, &hidden).expect_err("hidden source");
        assert!(error.is_not_found());
        let mut hidden_target = spec(Uuid::from_u128(101), Uuid::from_u128(105));
        hidden_target.marking_ceiling = Some(Marking::TlpGreen);
        let error = analyze_pathfinding(&data, &hidden_target).expect_err("hidden target");
        assert!(error.is_not_found());
    }

    #[test]
    fn above_ceiling_bridge_nodes_are_omitted() {
        let data = diamond_case();
        let mut redacted = spec(Uuid::from_u128(101), Uuid::from_u128(104));
        redacted.marking_ceiling = Some(Marking::TlpGreen);
        let view = analyze_pathfinding(&data, &redacted).expect("redacted");
        let json = pathfinding_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(105).to_string()));
        assert!(
            view.visible_entities
                .iter()
                .all(|entity| entity.id != Uuid::from_u128(105))
        );
        assert!(view.paths.iter().all(|path| {
            path.nodes
                .iter()
                .all(|node| node.id != Uuid::from_u128(105))
        }));
    }

    #[test]
    fn payload_cap_and_known_at_without_as_of_are_rejected() {
        let cap =
            enforce_pathfinding_payload_cap(MAX_PATHFINDING_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(!cap.is_not_found());
        let request = PathfindingRequest {
            source_entity_id: Some(Uuid::from_u128(101).to_string()),
            target_entity_id: Some(Uuid::from_u128(104).to_string()),
            known_at: Some("2024-01-01T00:00:00Z".into()),
            ..PathfindingRequest::default()
        };
        let error = validate_pathfinding_spec(&request, None, Some(stamp(1))).expect_err("known");
        assert!(!error.is_not_found());
    }

    #[test]
    fn invalid_endpoint_uuid_is_not_found() {
        let request = PathfindingRequest {
            source_entity_id: Some("not-a-uuid".into()),
            target_entity_id: Some(Uuid::from_u128(104).to_string()),
            ..PathfindingRequest::default()
        };
        let error = validate_pathfinding_spec(&request, None, None).expect_err("uuid");
        assert!(error.is_not_found());
    }
}
