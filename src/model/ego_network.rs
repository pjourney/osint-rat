//! Ego-Network & N-Hop Subgraph Extraction Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies marking-ceiling [`redact_investigation`] **before** any BFS
//! expansion, filtering, or metric calculation so above-ceiling identifiers never leak.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::{Relationship, normalize_relationship_kind};
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for ego-network hops.
pub const MIN_EGO_NETWORK_HOPS: usize = 1;

/// Inclusive upper bound for ego-network hops.
pub const MAX_EGO_NETWORK_HOPS: usize = 4;

/// Default hop depth when `hops` is omitted.
pub const DEFAULT_EGO_NETWORK_HOPS: usize = 2;

/// Inclusive lower bound for extracted node count.
pub const MIN_EGO_NETWORK_NODES: usize = 1;

/// Inclusive upper bound for extracted node count.
pub const MAX_EGO_NETWORK_NODES: usize = 300;

/// Default node cap when `max_nodes` is omitted.
pub const DEFAULT_EGO_NETWORK_NODES: usize = 100;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const GENERIC_ENTITY_NOT_FOUND: &str = "entity does not exist in this investigation";

/// Traversal direction for N-hop ego expansion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EgoNetworkDirection {
    /// Follow relationships in either direction (default).
    #[default]
    Both,
    /// Follow stored `from_id` → `to_id` only.
    Outbound,
    /// Follow stored `to_id` → `from_id` only.
    Inbound,
}

impl EgoNetworkDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Outbound => "outbound",
            Self::Inbound => "inbound",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, EgoNetworkError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "both" | "undirected" => Ok(Self::Both),
            "outbound" | "out" | "directed" => Ok(Self::Outbound),
            "inbound" | "in" => Ok(Self::Inbound),
            other => Err(EgoNetworkError::bad_request(format!(
                "invalid direction {other:?}; use both, outbound, or inbound"
            ))),
        }
    }
}

/// Unvalidated query parameters for `GET …/graph/ego/{entity_id}/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct EgoNetworkRequest {
    #[serde(default)]
    pub hops: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub entity_kinds: Option<String>,
    #[serde(default)]
    pub relation_kinds: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub max_nodes: Option<String>,
}

/// Validated ego-network specification.
#[derive(Clone, Debug, PartialEq)]
pub struct EgoNetworkSpec {
    pub entity_id: Uuid,
    pub hops: usize,
    pub direction: EgoNetworkDirection,
    pub entity_kinds: Vec<EntityKind>,
    pub relation_kinds: Vec<String>,
    pub provenances: Vec<Provenance>,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub max_nodes: usize,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EgoNetworkError {
    BadRequest(String),
    NotFound(String),
}

impl EgoNetworkError {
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

impl std::fmt::Display for EgoNetworkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for EgoNetworkError {}

/// One extracted ego-network node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EgoNetworkNode {
    pub entity_id: Uuid,
    pub label: String,
    pub kind: String,
    pub hop_distance: usize,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub in_degree: usize,
    pub out_degree: usize,
    pub is_frontier: bool,
    pub unexplored_degree: usize,
}

/// One extracted relationship between included nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EgoNetworkEdge {
    pub relationship_id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub kind: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
}

/// Per-hop ring summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoNetworkRingSummary {
    pub hop: usize,
    pub node_count: usize,
    pub edge_count: usize,
    pub entity_kinds: BTreeMap<String, usize>,
}

/// 1-hop neighbor ranked by how many 2+-hop nodes it reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoNetworkBridgingNeighbor {
    pub entity_id: Uuid,
    pub label: String,
    pub kind: String,
    pub reached_far_nodes: usize,
    pub hop_distance: usize,
}

/// Executive KPIs for the extracted subgraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EgoNetworkKpis {
    pub total_nodes: usize,
    pub total_edges: usize,
    pub ego_density: f64,
    pub clustering_coefficient: f64,
    pub frontier_count: usize,
    pub truncated: bool,
    pub truncated_node_count: usize,
}

/// Compact selector row for visible case entities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoNetworkSelectorEntity {
    pub entity_id: Uuid,
    pub label: String,
    pub kind: String,
    pub degree: usize,
}

/// Full read-only ego-network studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EgoNetworkView {
    pub investigation_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub seed_entity_id: Uuid,
    pub hops: usize,
    pub direction: EgoNetworkDirection,
    pub entity_kinds: Vec<String>,
    pub relation_kinds: Vec<String>,
    pub provenances: Vec<String>,
    pub max_nodes: usize,
    pub nodes: Vec<EgoNetworkNode>,
    pub edges: Vec<EgoNetworkEdge>,
    pub ring_summary: Vec<EgoNetworkRingSummary>,
    pub bridging_neighbors: Vec<EgoNetworkBridgingNeighbor>,
    pub kpis: EgoNetworkKpis,
    pub visible_entities: Vec<EgoNetworkSelectorEntity>,
    pub available_entity_kinds: Vec<String>,
    pub available_relation_kinds: Vec<String>,
    pub truncated: bool,
    pub truncated_node_count: usize,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

#[derive(Clone, Debug)]
struct AdjHop {
    neighbor: Uuid,
    relationship_id: Uuid,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_ego_network_spec(
    request: &EgoNetworkRequest,
    entity_id: Uuid,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<EgoNetworkSpec, EgoNetworkError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(EgoNetworkError::bad_request("known_at requires as_of"));
    }
    let hops = parse_bounded_usize(
        request.hops.as_deref(),
        DEFAULT_EGO_NETWORK_HOPS,
        MIN_EGO_NETWORK_HOPS,
        MAX_EGO_NETWORK_HOPS,
        "hops",
    )?;
    let max_nodes = parse_bounded_usize(
        request.max_nodes.as_deref(),
        DEFAULT_EGO_NETWORK_NODES,
        MIN_EGO_NETWORK_NODES,
        MAX_EGO_NETWORK_NODES,
        "max_nodes",
    )?;
    let direction = match request.direction.as_deref() {
        None => EgoNetworkDirection::Both,
        Some(raw) if raw.trim().is_empty() => EgoNetworkDirection::Both,
        Some(raw) => EgoNetworkDirection::parse(raw)?,
    };
    let entity_kinds = parse_entity_kinds(request.entity_kinds.as_deref())?;
    let relation_kinds = parse_relation_kinds(request.relation_kinds.as_deref())?;
    let provenances = parse_provenances(request.provenance.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling(ceiling_raw)?;
    Ok(EgoNetworkSpec {
        entity_id,
        hops,
        direction,
        entity_kinds,
        relation_kinds,
        provenances,
        marking_ceiling,
        as_of,
        known_at,
        max_nodes,
    })
}

/// Builds the read-only ego-network view. Redacts before BFS, filtering, or metrics.
pub fn build_ego_network_studio(
    data: &InvestigationData,
    spec: &EgoNetworkSpec,
) -> Result<EgoNetworkView, EgoNetworkError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(EgoNetworkError::bad_request("known_at requires as_of"));
    }
    if spec.hops < MIN_EGO_NETWORK_HOPS || spec.hops > MAX_EGO_NETWORK_HOPS {
        return Err(EgoNetworkError::bad_request(format!(
            "hops must be in {MIN_EGO_NETWORK_HOPS}..={MAX_EGO_NETWORK_HOPS}"
        )));
    }
    if spec.max_nodes < MIN_EGO_NETWORK_NODES || spec.max_nodes > MAX_EGO_NETWORK_NODES {
        return Err(EgoNetworkError::bad_request(format!(
            "max_nodes must be in {MIN_EGO_NETWORK_NODES}..={MAX_EGO_NETWORK_NODES}"
        )));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(EgoNetworkError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let seed = visible_canonical_entity(&visible, spec.entity_id)
        .ok_or_else(|| EgoNetworkError::not_found(GENERIC_ENTITY_NOT_FOUND))?;
    let seed_id = seed.id;
    let entities_by_id = index_entities(&visible);
    let adjacency = build_adjacency(&visible, spec, &entities_by_id, seed_id);
    let expansion = expand_ego(&adjacency, seed_id, spec.hops, spec.max_nodes);
    let included: HashSet<Uuid> = expansion.hop_of.keys().copied().collect();
    let edges = collect_edges(&visible, spec, &included);
    let nodes = assemble_nodes(
        &visible,
        spec,
        &entities_by_id,
        &expansion,
        &adjacency,
        &edges,
        &included,
    );
    let ring_summary = build_ring_summary(&nodes, &edges, spec.hops);
    let bridging_neighbors = build_bridging_neighbors(&nodes, &edges);
    let kpis = build_kpis(
        &nodes,
        &edges,
        expansion.truncated,
        expansion.truncated_node_count,
    );
    let visible_entities = selector_entities(&visible, spec);
    let available_entity_kinds = available_kinds(&visible);
    let available_relation_kinds = available_predicates(&visible);
    let original_marking = data.investigation.marking;
    Ok(EgoNetworkView {
        investigation_id: data.investigation.id,
        case_name: data.investigation.name.clone(),
        effective_marking: spec
            .marking_ceiling
            .map(|ceiling| effective_marking(original_marking, ceiling))
            .unwrap_or(original_marking),
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        seed_entity_id: seed_id,
        hops: spec.hops,
        direction: spec.direction,
        entity_kinds: spec
            .entity_kinds
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        relation_kinds: spec.relation_kinds.clone(),
        provenances: spec
            .provenances
            .iter()
            .map(|provenance| provenance.as_str().to_string())
            .collect(),
        max_nodes: spec.max_nodes,
        nodes,
        edges,
        ring_summary,
        bridging_neighbors,
        truncated: kpis.truncated,
        truncated_node_count: kpis.truncated_node_count,
        kpis,
        visible_entities,
        available_entity_kinds,
        available_relation_kinds,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes an ego-network payload to JSON for leak tests. Never panics.
pub fn ego_network_json_for_leak_check(view: &EgoNetworkView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_bounded_usize(
    raw: Option<&str>,
    default: usize,
    min: usize,
    max: usize,
    name: &str,
) -> Result<usize, EgoNetworkError> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| EgoNetworkError::bad_request(format!("invalid {name} {trimmed:?}")))?;
    if parsed < min as i64 || parsed > max as i64 {
        return Err(EgoNetworkError::bad_request(format!(
            "{name} must be in {min}..={max}"
        )));
    }
    Ok(parsed as usize)
}

fn parse_entity_kinds(raw: Option<&str>) -> Result<Vec<EntityKind>, EgoNetworkError> {
    let mut kinds = Vec::new();
    for token in split_csv(raw) {
        let kind = EntityKind::parse_known(&token).ok_or_else(|| {
            EgoNetworkError::bad_request(format!(
                "unknown entity kind {token:?}; use a built-in kind such as domain, ip, or email"
            ))
        })?;
        kinds.push(kind);
    }
    kinds.sort_by_key(|kind| kind.as_str().to_string());
    kinds.dedup();
    Ok(kinds)
}

fn parse_relation_kinds(raw: Option<&str>) -> Result<Vec<String>, EgoNetworkError> {
    let mut kinds = Vec::new();
    for token in split_csv(raw) {
        if !token.chars().any(|ch| ch.is_ascii_alphanumeric()) {
            return Err(EgoNetworkError::bad_request(format!(
                "invalid relation kind {token:?}"
            )));
        }
        kinds.push(normalize_relationship_kind(&token));
    }
    kinds.sort();
    kinds.dedup();
    Ok(kinds)
}

fn parse_provenances(raw: Option<&str>) -> Result<Vec<Provenance>, EgoNetworkError> {
    let mut provenances = Vec::new();
    for token in split_csv(raw) {
        let provenance = Provenance::parse(&token)
            .ok_or_else(|| EgoNetworkError::bad_request(format!("unknown provenance {token:?}")))?;
        provenances.push(provenance);
    }
    provenances.sort_by_key(|provenance| provenance.as_str());
    provenances.dedup();
    Ok(provenances)
}

fn parse_optional_ceiling(raw: Option<&str>) -> Result<Option<Marking>, EgoNetworkError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value).map(Some).map_err(|error| {
            EgoNetworkError::bad_request(format!("invalid marking_ceiling: {error}"))
        }),
    }
}

fn split_csv(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn prepare_visible_data(data: &InvestigationData, spec: &EgoNetworkSpec) -> InvestigationData {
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
    data.relationships.retain(|relationship| {
        relationship.created_at <= ceiling
            && kept_entities.contains(&relationship.from_id)
            && kept_entities.contains(&relationship.to_id)
    });
}

fn visible_canonical_entity(data: &InvestigationData, entity_id: Uuid) -> Option<&Entity> {
    let canonical = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical && !data.is_absorbed(entity.id))
}

fn index_entities(data: &InvestigationData) -> HashMap<Uuid, &Entity> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| (entity.id, entity))
        .collect()
}

fn entity_allowed(entity: &Entity, spec: &EgoNetworkSpec, seed_id: Uuid) -> bool {
    if entity.id == seed_id {
        return true;
    }
    if !spec.entity_kinds.is_empty() && !spec.entity_kinds.contains(&entity.kind) {
        return false;
    }
    if !spec.provenances.is_empty() && !spec.provenances.contains(&entity.provenance) {
        return false;
    }
    true
}

fn relationship_allowed(relationship: &Relationship, spec: &EgoNetworkSpec) -> bool {
    if !spec.relation_kinds.is_empty()
        && !spec
            .relation_kinds
            .iter()
            .any(|kind| kind == &normalize_relationship_kind(&relationship.kind))
    {
        return false;
    }
    if !spec.provenances.is_empty() && !spec.provenances.contains(&relationship.provenance) {
        return false;
    }
    true
}

fn build_adjacency(
    data: &InvestigationData,
    spec: &EgoNetworkSpec,
    entities_by_id: &HashMap<Uuid, &Entity>,
    seed_id: Uuid,
) -> HashMap<Uuid, Vec<AdjHop>> {
    let mut adjacency: HashMap<Uuid, Vec<AdjHop>> = HashMap::new();
    for relationship in &data.relationships {
        if !relationship_allowed(relationship, spec) {
            continue;
        }
        let from = data.canonical_id(relationship.from_id);
        let to = data.canonical_id(relationship.to_id);
        if from == to {
            continue;
        }
        let Some(from_entity) = entities_by_id.get(&from) else {
            continue;
        };
        let Some(to_entity) = entities_by_id.get(&to) else {
            continue;
        };
        if !entity_allowed(from_entity, spec, seed_id) || !entity_allowed(to_entity, spec, seed_id)
        {
            continue;
        }
        match spec.direction {
            EgoNetworkDirection::Both => {
                push_adj(&mut adjacency, from, to, relationship.id);
                push_adj(&mut adjacency, to, from, relationship.id);
            }
            EgoNetworkDirection::Outbound => {
                push_adj(&mut adjacency, from, to, relationship.id);
            }
            EgoNetworkDirection::Inbound => {
                push_adj(&mut adjacency, to, from, relationship.id);
            }
        }
    }
    for hops in adjacency.values_mut() {
        hops.sort_by_key(|hop| (hop.neighbor, hop.relationship_id));
        hops.dedup_by_key(|hop| hop.neighbor);
    }
    adjacency
}

fn push_adj(
    adjacency: &mut HashMap<Uuid, Vec<AdjHop>>,
    from: Uuid,
    to: Uuid,
    relationship_id: Uuid,
) {
    adjacency.entry(from).or_default().push(AdjHop {
        neighbor: to,
        relationship_id,
    });
}

struct Expansion {
    hop_of: HashMap<Uuid, usize>,
    truncated: bool,
    truncated_node_count: usize,
}

fn expand_ego(
    adjacency: &HashMap<Uuid, Vec<AdjHop>>,
    seed_id: Uuid,
    hops: usize,
    max_nodes: usize,
) -> Expansion {
    let mut hop_of: HashMap<Uuid, usize> = HashMap::new();
    let mut queue: VecDeque<(Uuid, usize)> = VecDeque::new();
    hop_of.insert(seed_id, 0);
    queue.push_back((seed_id, 0));
    let mut discovered: Vec<Uuid> = vec![seed_id];
    while let Some((current, hop)) = queue.pop_front() {
        if hop >= hops {
            continue;
        }
        let Some(neighbors) = adjacency.get(&current) else {
            continue;
        };
        for edge in neighbors {
            if hop_of.contains_key(&edge.neighbor) {
                continue;
            }
            hop_of.insert(edge.neighbor, hop + 1);
            discovered.push(edge.neighbor);
            queue.push_back((edge.neighbor, hop + 1));
        }
    }
    discovered.sort_by_key(|entity_id| {
        (
            hop_of.get(entity_id).copied().unwrap_or(usize::MAX),
            *entity_id,
        )
    });
    let uncapped = discovered.len();
    if discovered.len() > max_nodes {
        discovered.truncate(max_nodes);
    }
    let kept: HashSet<Uuid> = discovered.iter().copied().collect();
    hop_of.retain(|entity_id, _| kept.contains(entity_id));
    let truncated_node_count = uncapped.saturating_sub(hop_of.len());
    Expansion {
        hop_of,
        truncated: truncated_node_count > 0,
        truncated_node_count,
    }
}

fn collect_edges(
    data: &InvestigationData,
    spec: &EgoNetworkSpec,
    included: &HashSet<Uuid>,
) -> Vec<EgoNetworkEdge> {
    let mut edges = Vec::new();
    for relationship in &data.relationships {
        if !relationship_allowed(relationship, spec) {
            continue;
        }
        let from = data.canonical_id(relationship.from_id);
        let to = data.canonical_id(relationship.to_id);
        if !included.contains(&from) || !included.contains(&to) {
            continue;
        }
        edges.push(EgoNetworkEdge {
            relationship_id: relationship.id,
            from_id: from,
            to_id: to,
            kind: normalize_relationship_kind(&relationship.kind),
            provenance: relationship.provenance.as_str().to_string(),
            provenance_badge: relationship.provenance.badge().to_string(),
            confidence: relationship.confidence.as_str().to_string(),
        });
    }
    edges.sort_by_key(|edge| (edge.from_id, edge.to_id, edge.relationship_id));
    edges
}

fn assemble_nodes(
    _data: &InvestigationData,
    spec: &EgoNetworkSpec,
    entities_by_id: &HashMap<Uuid, &Entity>,
    expansion: &Expansion,
    adjacency: &HashMap<Uuid, Vec<AdjHop>>,
    edges: &[EgoNetworkEdge],
    included: &HashSet<Uuid>,
) -> Vec<EgoNetworkNode> {
    let mut in_degree: HashMap<Uuid, usize> = HashMap::new();
    let mut out_degree: HashMap<Uuid, usize> = HashMap::new();
    let mut best_confidence: HashMap<Uuid, Confidence> = HashMap::new();
    for edge in edges {
        *out_degree.entry(edge.from_id).or_insert(0) += 1;
        *in_degree.entry(edge.to_id).or_insert(0) += 1;
        bump_confidence(&mut best_confidence, edge.from_id, &edge.confidence);
        bump_confidence(&mut best_confidence, edge.to_id, &edge.confidence);
    }
    let mut nodes = Vec::new();
    for (entity_id, hop_distance) in &expansion.hop_of {
        let Some(entity) = entities_by_id.get(entity_id) else {
            continue;
        };
        let unexplored_degree = adjacency
            .get(entity_id)
            .map(|neighbors| {
                neighbors
                    .iter()
                    .filter(|hop| !included.contains(&hop.neighbor))
                    .count()
            })
            .unwrap_or(0);
        let is_frontier = *hop_distance == spec.hops || unexplored_degree > 0;
        nodes.push(EgoNetworkNode {
            entity_id: *entity_id,
            label: entity.display_name().to_string(),
            kind: entity.kind.as_str().to_string(),
            hop_distance: *hop_distance,
            provenance: entity.provenance.as_str().to_string(),
            provenance_badge: entity.provenance.badge().to_string(),
            confidence: best_confidence
                .get(entity_id)
                .copied()
                .unwrap_or(Confidence::Unknown)
                .as_str()
                .to_string(),
            in_degree: in_degree.get(entity_id).copied().unwrap_or(0),
            out_degree: out_degree.get(entity_id).copied().unwrap_or(0),
            is_frontier,
            unexplored_degree,
        });
    }
    nodes.sort_by_key(|node| (node.hop_distance, node.entity_id));
    nodes
}

fn bump_confidence(best: &mut HashMap<Uuid, Confidence>, entity_id: Uuid, raw: &str) {
    let parsed = Confidence::parse(raw).unwrap_or(Confidence::Unknown);
    best.entry(entity_id)
        .and_modify(|current| {
            if parsed > *current {
                *current = parsed;
            }
        })
        .or_insert(parsed);
}

fn build_ring_summary(
    nodes: &[EgoNetworkNode],
    edges: &[EgoNetworkEdge],
    hops: usize,
) -> Vec<EgoNetworkRingSummary> {
    let hop_of: HashMap<Uuid, usize> = nodes
        .iter()
        .map(|node| (node.entity_id, node.hop_distance))
        .collect();
    let mut rings = Vec::new();
    for hop in 0..=hops {
        let ring_nodes: Vec<&EgoNetworkNode> = nodes
            .iter()
            .filter(|node| node.hop_distance == hop)
            .collect();
        let mut entity_kinds: BTreeMap<String, usize> = BTreeMap::new();
        for node in &ring_nodes {
            *entity_kinds.entry(node.kind.clone()).or_insert(0) += 1;
        }
        let edge_count = edges
            .iter()
            .filter(|edge| {
                let from_hop = hop_of.get(&edge.from_id).copied().unwrap_or(0);
                let to_hop = hop_of.get(&edge.to_id).copied().unwrap_or(0);
                from_hop.max(to_hop) == hop
            })
            .count();
        rings.push(EgoNetworkRingSummary {
            hop,
            node_count: ring_nodes.len(),
            edge_count,
            entity_kinds,
        });
    }
    rings
}

fn build_bridging_neighbors(
    nodes: &[EgoNetworkNode],
    edges: &[EgoNetworkEdge],
) -> Vec<EgoNetworkBridgingNeighbor> {
    let hop_of: HashMap<Uuid, usize> = nodes
        .iter()
        .map(|node| (node.entity_id, node.hop_distance))
        .collect();
    let mut neighbors: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for edge in edges {
        neighbors
            .entry(edge.from_id)
            .or_default()
            .insert(edge.to_id);
        neighbors
            .entry(edge.to_id)
            .or_default()
            .insert(edge.from_id);
    }
    let mut rows = Vec::new();
    for node in nodes.iter().filter(|node| node.hop_distance == 1) {
        let reached_far_nodes = neighbors
            .get(&node.entity_id)
            .map(|linked| {
                linked
                    .iter()
                    .filter(|other| hop_of.get(other).copied().unwrap_or(0) >= 2)
                    .count()
            })
            .unwrap_or(0);
        rows.push(EgoNetworkBridgingNeighbor {
            entity_id: node.entity_id,
            label: node.label.clone(),
            kind: node.kind.clone(),
            reached_far_nodes,
            hop_distance: node.hop_distance,
        });
    }
    rows.sort_by_key(|row| (std::cmp::Reverse(row.reached_far_nodes), row.entity_id));
    rows
}

fn build_kpis(
    nodes: &[EgoNetworkNode],
    edges: &[EgoNetworkEdge],
    truncated: bool,
    truncated_node_count: usize,
) -> EgoNetworkKpis {
    let total_nodes = nodes.len();
    let total_edges = edges.len();
    EgoNetworkKpis {
        total_nodes,
        total_edges,
        ego_density: ego_density(total_nodes, total_edges),
        clustering_coefficient: clustering_coefficient(nodes, edges),
        frontier_count: nodes.iter().filter(|node| node.is_frontier).count(),
        truncated,
        truncated_node_count,
    }
}

fn ego_density(total_nodes: usize, total_edges: usize) -> f64 {
    if total_nodes < 2 {
        return 0.0;
    }
    let possible = (total_nodes * (total_nodes - 1)) as f64;
    (total_edges as f64) / possible
}

fn clustering_coefficient(nodes: &[EgoNetworkNode], edges: &[EgoNetworkEdge]) -> f64 {
    if nodes.is_empty() {
        return 0.0;
    }
    let mut undirected: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for node in nodes {
        undirected.entry(node.entity_id).or_default();
    }
    for edge in edges {
        undirected
            .entry(edge.from_id)
            .or_default()
            .insert(edge.to_id);
        undirected
            .entry(edge.to_id)
            .or_default()
            .insert(edge.from_id);
    }
    let mut total = 0.0;
    let mut counted = 0usize;
    for neighbors in undirected.values() {
        let degree = neighbors.len();
        if degree < 2 {
            continue;
        }
        let neighbor_ids: Vec<Uuid> = neighbors.iter().copied().collect();
        let mut links = 0usize;
        for i in 0..neighbor_ids.len() {
            for j in (i + 1)..neighbor_ids.len() {
                if undirected
                    .get(&neighbor_ids[i])
                    .is_some_and(|set| set.contains(&neighbor_ids[j]))
                {
                    links += 1;
                }
            }
        }
        let possible = (degree * (degree - 1)) / 2;
        if possible > 0 {
            total += (links as f64) / (possible as f64);
            counted += 1;
        }
    }
    if counted == 0 {
        0.0
    } else {
        total / (counted as f64)
    }
}

fn selector_entities(
    data: &InvestigationData,
    spec: &EgoNetworkSpec,
) -> Vec<EgoNetworkSelectorEntity> {
    let mut degrees: HashMap<Uuid, usize> = HashMap::new();
    for relationship in &data.relationships {
        let from = data.canonical_id(relationship.from_id);
        let to = data.canonical_id(relationship.to_id);
        *degrees.entry(from).or_insert(0) += 1;
        *degrees.entry(to).or_insert(0) += 1;
    }
    let mut rows: Vec<EgoNetworkSelectorEntity> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .filter(|entity| entity_allowed(entity, spec, spec.entity_id))
        .map(|entity| EgoNetworkSelectorEntity {
            entity_id: entity.id,
            label: entity.display_name().to_string(),
            kind: entity.kind.as_str().to_string(),
            degree: degrees.get(&entity.id).copied().unwrap_or(0),
        })
        .collect();
    rows.sort_by_key(|row| (std::cmp::Reverse(row.degree), row.entity_id));
    rows
}

fn available_kinds(data: &InvestigationData) -> Vec<String> {
    let mut kinds: Vec<String> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity.kind.as_str().to_string())
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

fn available_predicates(data: &InvestigationData) -> Vec<String> {
    let mut kinds: Vec<String> = data
        .relationships
        .iter()
        .map(|relationship| normalize_relationship_kind(&relationship.kind))
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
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

    fn spec(entity_id: Uuid) -> EgoNetworkSpec {
        EgoNetworkSpec {
            entity_id,
            hops: DEFAULT_EGO_NETWORK_HOPS,
            direction: EgoNetworkDirection::Both,
            entity_kinds: Vec::new(),
            relation_kinds: Vec::new(),
            provenances: Vec::new(),
            marking_ceiling: None,
            as_of: None,
            known_at: None,
            max_nodes: DEFAULT_EGO_NETWORK_NODES,
        }
    }

    fn chain_case() -> InvestigationData {
        let mut data = empty_case(1, "ego", Marking::TlpGreen);
        let seed = entity(&data, 1, "seed.example", None);
        let hop1 = entity(&data, 2, "hop1.example", None);
        let hop2 = entity(&data, 3, "hop2.example", None);
        let hop3 = entity(&data, 4, "hop3.example", None);
        let red = entity(&data, 5, "secret-red.example", Some("tlp:red"));
        data.relationships.push(relate(
            &data,
            1,
            seed.id,
            hop1.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            hop1.id,
            hop2.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            3,
            hop2.id,
            hop3.id,
            "related_to",
            Provenance::Collected,
            Confidence::Medium,
        ));
        data.relationships.push(relate(
            &data,
            4,
            seed.id,
            red.id,
            "alias_of",
            Provenance::Collected,
            Confidence::High,
        ));
        data.entities.extend([seed, hop1, hop2, hop3, red]);
        data
    }

    #[test]
    fn rejects_invalid_hops_direction_kinds_provenance_and_max_nodes() {
        let entity_id = Uuid::from_u128(101);
        let mut request = EgoNetworkRequest {
            hops: Some("0".into()),
            ..EgoNetworkRequest::default()
        };
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.hops = Some("5".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.hops = Some("2".into());
        request.direction = Some("sideways".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.direction = Some("both".into());
        request.entity_kinds = Some("not_a_kind".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.entity_kinds = Some("domain".into());
        request.provenance = Some("rumor".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.provenance = Some("collected".into());
        request.max_nodes = Some("0".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.max_nodes = Some("301".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.max_nodes = Some("100".into());
        request.marking_ceiling = Some("not-a-marking".into());
        assert!(validate_ego_network_spec(&request, entity_id, None, None).is_err());
        request.marking_ceiling = None;
        assert!(validate_ego_network_spec(&request, entity_id, None, Some(stamp(1))).is_err());
    }

    #[test]
    fn two_hop_ego_extracts_rings_and_hides_red_neighbor() {
        let data = chain_case();
        let seed = Uuid::from_u128(101);
        let mut query = spec(seed);
        query.marking_ceiling = Some(Marking::TlpGreen);
        let view = build_ego_network_studio(&data, &query).expect("ego");
        let ids: Vec<Uuid> = view.nodes.iter().map(|node| node.entity_id).collect();
        assert!(ids.contains(&seed));
        assert!(ids.contains(&Uuid::from_u128(102)));
        assert!(ids.contains(&Uuid::from_u128(103)));
        assert!(!ids.contains(&Uuid::from_u128(104)));
        assert!(!ids.contains(&Uuid::from_u128(105)));
        let json = ego_network_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(105).to_string()));
        assert_eq!(
            view.nodes
                .iter()
                .find(|node| node.entity_id == seed)
                .map(|node| node.hop_distance),
            Some(0)
        );
        assert_eq!(view.kpis.total_nodes, 3);
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
        let again = build_ego_network_studio(&data, &query).expect("again");
        assert_eq!(view.nodes, again.nodes);
        assert_eq!(view.edges, again.edges);
    }

    #[test]
    fn hidden_seed_and_above_ceiling_case_return_generic_not_found() {
        let data = chain_case();
        let mut query = spec(Uuid::from_u128(105));
        query.marking_ceiling = Some(Marking::TlpGreen);
        let hidden = build_ego_network_studio(&data, &query).expect_err("hidden seed");
        assert!(hidden.is_not_found());
        assert_eq!(hidden.to_string(), GENERIC_ENTITY_NOT_FOUND);
        let mut red_case = data.clone();
        red_case.investigation.marking = Marking::TlpRed;
        let blocked = build_ego_network_studio(&red_case, &query).expect_err("case");
        assert!(blocked.is_not_found());
        assert_eq!(blocked.to_string(), GENERIC_NOT_FOUND);
    }

    #[test]
    fn outbound_direction_and_max_nodes_truncate_deterministically() {
        let data = chain_case();
        let seed = Uuid::from_u128(101);
        let mut outbound = spec(seed);
        outbound.direction = EgoNetworkDirection::Outbound;
        outbound.hops = 3;
        outbound.marking_ceiling = Some(Marking::TlpGreen);
        let view = build_ego_network_studio(&data, &outbound).expect("outbound");
        assert_eq!(view.kpis.total_nodes, 4);
        let mut inbound = spec(Uuid::from_u128(104));
        inbound.direction = EgoNetworkDirection::Inbound;
        inbound.hops = 3;
        inbound.marking_ceiling = Some(Marking::TlpGreen);
        let inbound_view = build_ego_network_studio(&data, &inbound).expect("inbound");
        assert_eq!(inbound_view.kpis.total_nodes, 4);
        let mut capped = spec(seed);
        capped.hops = 3;
        capped.max_nodes = 2;
        capped.marking_ceiling = Some(Marking::TlpGreen);
        let truncated = build_ego_network_studio(&data, &capped).expect("cap");
        assert!(truncated.truncated);
        assert_eq!(truncated.kpis.total_nodes, 2);
        assert!(truncated.truncated_node_count >= 1);
        let hop1 = truncated
            .nodes
            .iter()
            .find(|node| node.hop_distance == 1)
            .expect("hop1");
        assert!(hop1.unexplored_degree >= 1 || hop1.is_frontier);
    }

    #[test]
    fn bridging_neighbors_rank_by_far_reach() {
        let mut data = empty_case(2, "bridge", Marking::TlpGreen);
        let seed = entity(&data, 1, "seed.example", None);
        let left = entity(&data, 2, "left.example", None);
        let right = entity(&data, 3, "right.example", None);
        let far_a = entity(&data, 4, "far-a.example", None);
        let far_b = entity(&data, 5, "far-b.example", None);
        data.relationships.push(relate(
            &data,
            1,
            seed.id,
            left.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            seed.id,
            right.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            3,
            left.id,
            far_a.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            4,
            left.id,
            far_b.id,
            "related_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.entities
            .extend([seed.clone(), left.clone(), right, far_a, far_b]);
        let view = build_ego_network_studio(&data, &spec(seed.id)).expect("bridge");
        assert_eq!(view.bridging_neighbors[0].entity_id, left.id);
        assert_eq!(view.bridging_neighbors[0].reached_far_nodes, 2);
        assert!(view.kpis.ego_density > 0.0);
        assert_eq!(view.ring_summary.len(), 3);
    }
}
