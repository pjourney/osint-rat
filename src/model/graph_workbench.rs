//! Graph Canvas workbench view: Search Around, structural overlays, and TLP-safe metadata.
//!
//! Pure domain logic. Callers apply bi-temporal `as_of` / `axis` and marking-ceiling
//! redaction before [`build_graph_workbench`]. The builder never touches SQLite, never
//! writes relationships, and never panics on empty or filtered snapshots.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::case_archive_studio::ProvenanceBreakdown;
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::graph::{DEFAULT_EDGE_CAP, DEFAULT_NODE_CAP, SearchAroundQuery, search_around};
use super::graph_intel::{
    CentralitySort, DEFAULT_MAX_HOPS, DEFAULT_MAX_PATHS, PageRankParams, PathDirection,
    centrality_report, detect_communities, find_bridges_and_articulations, shortest_paths,
};
use super::marking::Marking;
use super::redaction::RedactionCounts;
use super::relationship::{Relationship, normalize_relationship_kind};
use super::workspace::InvestigationData;

/// Inclusive lower bound for workbench Search Around hops.
pub const MIN_WORKBENCH_HOPS: u32 = 1;
/// Inclusive upper bound for workbench Search Around hops.
pub const MAX_WORKBENCH_HOPS: u32 = 3;
/// Default hops when a seed is present and `hops` is omitted.
pub const DEFAULT_WORKBENCH_HOPS: u32 = 1;

/// Bi-temporal axis for the workbench snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchAxis {
    /// `as_of` is a valid-time instant; optional `known_at` is the transaction-time ceiling.
    #[default]
    Valid,
    /// `as_of` is a recorded / transaction-time ceiling (`known_at` equals `as_of`).
    Recorded,
}

impl WorkbenchAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Recorded => "recorded",
        }
    }

    /// Parse `valid` | `recorded` (plus existing `known` / `transaction` aliases).
    pub fn parse(raw: &str) -> Result<Self, GraphWorkbenchError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "valid" | "valid_time" | "valid-time" | "vt" => Ok(Self::Valid),
            "recorded" | "known" | "known_at" | "transaction" | "transaction_time"
            | "transaction-time" | "tt" => Ok(Self::Recorded),
            other => Err(GraphWorkbenchError::new(format!(
                "axis must be valid or recorded; got {other:?}"
            ))),
        }
    }
}

/// Invalid workbench query (hops, axis, filters, or unpaired path endpoints).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphWorkbenchError {
    pub message: String,
}

impl GraphWorkbenchError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for GraphWorkbenchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for GraphWorkbenchError {}

/// Parsed filters for [`build_graph_workbench`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphWorkbenchQuery {
    pub seed_id: Option<Uuid>,
    pub hops: Option<u32>,
    pub entity_kinds: Vec<EntityKind>,
    pub predicates: Vec<String>,
    pub provenances: Vec<Provenance>,
    pub path_from: Option<Uuid>,
    pub path_to: Option<Uuid>,
}

/// Counts-only TLP withhold summary. Never includes redacted IDs or values.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchRedactionSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    pub entities: u64,
    pub relationships: u64,
    pub total_redacted: u64,
}

impl WorkbenchRedactionSummary {
    pub fn from_counts(max_marking: Option<Marking>, counts: &RedactionCounts) -> Self {
        Self {
            max_marking,
            entities: counts.entities,
            relationships: counts.relationships,
            total_redacted: counts.total(),
        }
    }
}

/// One visible canvas node with structural overlay annotations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphWorkbenchNode {
    pub id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub provenance: Provenance,
    pub marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hop: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community_id: Option<usize>,
    pub centrality_score: f64,
    pub pagerank: f64,
    pub degree: usize,
    pub is_articulation_point: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<String>,
}

/// One visible canvas edge with bridge / path annotations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphWorkbenchEdge {
    pub id: Uuid,
    pub reference: String,
    pub kind: String,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub from_ref: String,
    pub to_ref: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub is_bridge: bool,
    pub on_shortest_path: bool,
}

/// Optional shortest-path highlight over the visible subgraph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchShortestPath {
    pub found: bool,
    pub hops: usize,
    pub node_ids: Vec<Uuid>,
    pub edge_ids: Vec<Uuid>,
}

/// Deterministic community summary for the visible subgraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkbenchCommunity {
    pub id: usize,
    pub member_ids: Vec<Uuid>,
    pub size: usize,
}

/// Single deterministic payload for `GET …/graph/workbench`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphWorkbenchView {
    pub nodes: Vec<GraphWorkbenchNode>,
    pub edges: Vec<GraphWorkbenchEdge>,
    pub node_count: usize,
    pub edge_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hops_used: Option<u32>,
    pub truncated: bool,
    pub provenance: ProvenanceBreakdown,
    pub provenance_badges: BTreeMap<String, u64>,
    pub redaction: WorkbenchRedactionSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortest_path: Option<WorkbenchShortestPath>,
    pub communities: Vec<WorkbenchCommunity>,
    pub articulation_ids: Vec<Uuid>,
    pub bridge_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<WorkbenchAxis>,
    pub passive_only: bool,
    pub zero_writeback: bool,
}

/// Metadata the HTTP handler stamps onto a built view after snapshotting.
#[derive(Clone, Debug, Default)]
pub struct GraphWorkbenchStamp {
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub axis: Option<WorkbenchAxis>,
    pub redaction: WorkbenchRedactionSummary,
}

/// Parses optional hops. Seed requires hops in `1..=3`; hops without a seed is an error.
pub fn parse_workbench_hops(
    hops: Option<u32>,
    seed_present: bool,
) -> Result<Option<u32>, GraphWorkbenchError> {
    match (seed_present, hops) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err(GraphWorkbenchError::new("hops requires seed".to_string())),
        (true, None) => Ok(Some(DEFAULT_WORKBENCH_HOPS)),
        (true, Some(value)) if (MIN_WORKBENCH_HOPS..=MAX_WORKBENCH_HOPS).contains(&value) => {
            Ok(Some(value))
        }
        (true, Some(value)) => Err(GraphWorkbenchError::new(format!(
            "hops must be in {MIN_WORKBENCH_HOPS}..={MAX_WORKBENCH_HOPS}; got {value}"
        ))),
    }
}

/// Parses a comma-separated entity-kind filter. Unknown kinds are errors.
pub fn parse_workbench_kinds(raw: Option<&str>) -> Result<Vec<EntityKind>, GraphWorkbenchError> {
    parse_csv(raw)
        .into_iter()
        .map(|token| {
            EntityKind::parse_known(&token).ok_or_else(|| {
                GraphWorkbenchError::new(format!(
                    "unknown entity kind {token:?}; use a built-in kind such as domain, ip, or email"
                ))
            })
        })
        .collect()
}

/// Parses a comma-separated predicate / link-type filter.
pub fn parse_workbench_predicates(raw: Option<&str>) -> Vec<String> {
    let mut predicates: Vec<String> = parse_csv(raw)
        .into_iter()
        .map(|token| normalize_relationship_kind(&token))
        .filter(|token| !token.is_empty())
        .collect();
    predicates.sort();
    predicates.dedup();
    predicates
}

/// Parses a comma-separated provenance filter (`collected`, `COL`, `analyst`, …).
pub fn parse_workbench_provenances(
    raw: Option<&str>,
) -> Result<Vec<Provenance>, GraphWorkbenchError> {
    parse_csv(raw)
        .into_iter()
        .map(|token| {
            Provenance::parse(&token)
                .ok_or_else(|| GraphWorkbenchError::new(format!("unknown provenance {token:?}")))
        })
        .collect()
}

/// Requires both path endpoints or neither.
pub fn parse_workbench_path_pair(
    path_from: Option<Uuid>,
    path_to: Option<Uuid>,
) -> Result<(Option<Uuid>, Option<Uuid>), GraphWorkbenchError> {
    match (path_from, path_to) {
        (None, None) | (Some(_), Some(_)) => Ok((path_from, path_to)),
        _ => Err(GraphWorkbenchError::new(
            "path_from and path_to must be provided together".to_string(),
        )),
    }
}

/// Builds a deterministic, overlay-annotated workbench view of an already-redacted snapshot.
pub fn build_graph_workbench(
    data: &InvestigationData,
    query: &GraphWorkbenchQuery,
    stamp: GraphWorkbenchStamp,
) -> GraphWorkbenchView {
    let hops = query.hops;
    let selection = select_visible(data, query, hops);
    let subgraph = subset_investigation(data, &selection.node_ids, &selection.edge_ids);
    let communities = detect_communities(&subgraph, None);
    let community_of = community_index(&communities.communities);
    let centrality = centrality_scores(&subgraph);
    let bridges = find_bridges_and_articulations(&subgraph);
    let articulation: BTreeSet<Uuid> = bridges
        .articulation_points
        .iter()
        .map(|point| point.entity_id)
        .collect();
    let bridge_ids: BTreeSet<Uuid> = bridges
        .bridges
        .iter()
        .map(|bridge| bridge.relationship_id)
        .collect();
    let path = shortest_path_highlight(&subgraph, query.path_from, query.path_to);
    let path_edges: BTreeSet<Uuid> = match path.as_ref() {
        Some(item) => item.edge_ids.iter().copied().collect(),
        None => BTreeSet::new(),
    };
    let mut nodes = annotate_nodes(data, &selection, &community_of, &centrality, &articulation);
    nodes.sort_by_key(|node| (node.reference.clone(), node.id));
    let mut edges = annotate_edges(data, &selection, &bridge_ids, &path_edges);
    edges.sort_by_key(|edge| (edge.reference.clone(), edge.id));
    let provenance = provenance_of(&nodes, &edges);
    let provenance_badges = provenance.badge_counts();
    let community_rows = community_rows(&communities.communities);
    let mut articulation_ids: Vec<Uuid> = articulation.into_iter().collect();
    articulation_ids.sort();
    let mut bridge_id_list: Vec<Uuid> = bridge_ids.into_iter().collect();
    bridge_id_list.sort();
    GraphWorkbenchView {
        node_count: nodes.len(),
        edge_count: edges.len(),
        nodes,
        edges,
        seed_id: query.seed_id,
        hops_used: hops,
        truncated: selection.truncated,
        provenance,
        provenance_badges,
        redaction: stamp.redaction,
        shortest_path: path,
        communities: community_rows,
        articulation_ids,
        bridge_ids: bridge_id_list,
        max_marking: stamp.max_marking,
        as_of: stamp.as_of,
        known_at: stamp.known_at,
        axis: stamp.axis,
        passive_only: true,
        zero_writeback: true,
    }
}

struct VisibleSelection {
    node_ids: BTreeSet<Uuid>,
    edge_ids: BTreeSet<Uuid>,
    hops: HashMap<Uuid, u32>,
    truncated: bool,
}

fn select_visible(
    data: &InvestigationData,
    query: &GraphWorkbenchQuery,
    hops: Option<u32>,
) -> VisibleSelection {
    if let (Some(seed_id), Some(hops)) = (query.seed_id, hops) {
        return select_search_around(data, query, seed_id, hops);
    }
    select_full_graph(data, query)
}

fn select_search_around(
    data: &InvestigationData,
    query: &GraphWorkbenchQuery,
    seed_id: Uuid,
    hops: u32,
) -> VisibleSelection {
    let mut search = SearchAroundQuery::new(vec![seed_id], hops);
    search.entity_kinds = query.entity_kinds.clone();
    search.link_types = query.predicates.clone();
    search.provenances = query.provenances.clone();
    search.node_cap = DEFAULT_NODE_CAP;
    search.edge_cap = DEFAULT_EDGE_CAP;
    let result = search_around(data, &search);
    let mut node_ids = BTreeSet::new();
    let mut hops_map = HashMap::new();
    for node in &result.nodes {
        node_ids.insert(node.id);
        hops_map.insert(node.id, node.hop);
    }
    let mut edge_ids = BTreeSet::new();
    for edge in &result.edges {
        if node_ids.contains(&edge.from_id) && node_ids.contains(&edge.to_id) {
            edge_ids.insert(edge.id);
        }
    }
    VisibleSelection {
        node_ids,
        edge_ids,
        hops: hops_map,
        truncated: result.truncated,
    }
}

fn select_full_graph(data: &InvestigationData, query: &GraphWorkbenchQuery) -> VisibleSelection {
    let mut node_ids = BTreeSet::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        if !kind_allowed(entity, &query.entity_kinds) {
            continue;
        }
        if !provenance_allowed(entity.provenance, &query.provenances) {
            continue;
        }
        node_ids.insert(entity.id);
    }
    let mut edge_ids = BTreeSet::new();
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if !node_ids.contains(&from_id) || !node_ids.contains(&to_id) {
            continue;
        }
        if !predicate_allowed(&relationship.kind, &query.predicates) {
            continue;
        }
        if !provenance_allowed(relationship.provenance, &query.provenances) {
            continue;
        }
        edge_ids.insert(relationship.id);
    }
    VisibleSelection {
        node_ids,
        edge_ids,
        hops: HashMap::new(),
        truncated: false,
    }
}

fn kind_allowed(entity: &Entity, kinds: &[EntityKind]) -> bool {
    kinds.is_empty() || kinds.iter().any(|kind| kind == &entity.kind)
}

fn provenance_allowed(provenance: Provenance, allowed: &[Provenance]) -> bool {
    allowed.is_empty() || allowed.contains(&provenance)
}

fn predicate_allowed(kind: &str, predicates: &[String]) -> bool {
    predicates.is_empty()
        || predicates
            .iter()
            .any(|predicate| predicate == &normalize_relationship_kind(kind))
}

fn subset_investigation(
    data: &InvestigationData,
    node_ids: &BTreeSet<Uuid>,
    edge_ids: &BTreeSet<Uuid>,
) -> InvestigationData {
    let mut subgraph = data.clone();
    subgraph
        .entities
        .retain(|entity| node_ids.contains(&entity.id));
    subgraph
        .relationships
        .retain(|relationship| edge_ids.contains(&relationship.id));
    subgraph
}

fn community_index(communities: &[super::graph_intel::Community]) -> HashMap<Uuid, usize> {
    let mut index = HashMap::new();
    for community in communities {
        for member in &community.members {
            index.insert(*member, community.id);
        }
    }
    index
}

fn community_rows(communities: &[super::graph_intel::Community]) -> Vec<WorkbenchCommunity> {
    let mut rows: Vec<WorkbenchCommunity> = communities
        .iter()
        .map(|community| {
            let mut member_ids = community.members.clone();
            member_ids.sort();
            WorkbenchCommunity {
                id: community.id,
                size: member_ids.len(),
                member_ids,
            }
        })
        .collect();
    rows.sort_by_key(|row| row.id);
    rows
}

struct CentralityScore {
    pagerank: f64,
    degree: usize,
    normalized: f64,
}

fn centrality_scores(data: &InvestigationData) -> HashMap<Uuid, CentralityScore> {
    let report = match centrality_report(
        data,
        PageRankParams::default(),
        CentralitySort::PageRank,
        None,
    ) {
        Ok(report) => report,
        Err(_) => {
            return HashMap::new();
        }
    };
    let max = report
        .entities
        .iter()
        .map(|row| row.pagerank)
        .fold(0.0_f64, f64::max);
    let mut scores = HashMap::new();
    for row in report.entities {
        let normalized = if max > 0.0 { row.pagerank / max } else { 0.0 };
        scores.insert(
            row.entity_id,
            CentralityScore {
                pagerank: row.pagerank,
                degree: row.degree,
                normalized,
            },
        );
    }
    scores
}

fn shortest_path_highlight(
    data: &InvestigationData,
    path_from: Option<Uuid>,
    path_to: Option<Uuid>,
) -> Option<WorkbenchShortestPath> {
    let (Some(from_id), Some(to_id)) = (path_from, path_to) else {
        return None;
    };
    if !data.entities.iter().any(|entity| entity.id == from_id)
        || !data.entities.iter().any(|entity| entity.id == to_id)
    {
        return Some(WorkbenchShortestPath {
            found: false,
            hops: 0,
            node_ids: Vec::new(),
            edge_ids: Vec::new(),
        });
    }
    let report = match shortest_paths(
        data,
        from_id,
        to_id,
        PathDirection::Undirected,
        Some(DEFAULT_MAX_HOPS),
        DEFAULT_MAX_PATHS,
    ) {
        Ok(report) => report,
        Err(_) => {
            return Some(WorkbenchShortestPath {
                found: false,
                hops: 0,
                node_ids: Vec::new(),
                edge_ids: Vec::new(),
            });
        }
    };
    let Some(path) = report.paths.first() else {
        return Some(WorkbenchShortestPath {
            found: false,
            hops: 0,
            node_ids: Vec::new(),
            edge_ids: Vec::new(),
        });
    };
    Some(WorkbenchShortestPath {
        found: true,
        hops: path.hops,
        node_ids: path.entity_ids.clone(),
        edge_ids: path.steps.iter().map(|step| step.relationship_id).collect(),
    })
}

fn annotate_nodes(
    data: &InvestigationData,
    selection: &VisibleSelection,
    community_of: &HashMap<Uuid, usize>,
    centrality: &HashMap<Uuid, CentralityScore>,
    articulation: &BTreeSet<Uuid>,
) -> Vec<GraphWorkbenchNode> {
    selection
        .node_ids
        .iter()
        .filter_map(|id| data.entities.iter().find(|entity| entity.id == *id))
        .map(|entity| {
            let score = centrality.get(&entity.id);
            GraphWorkbenchNode {
                id: entity.id,
                reference: entity.short_ref().to_string(),
                kind: entity.kind.as_str().to_string(),
                value: entity.value.clone(),
                label: entity.display_name().to_string(),
                provenance: entity.provenance,
                marking: entity.marking(),
                hop: selection.hops.get(&entity.id).copied(),
                community_id: community_of.get(&entity.id).copied(),
                centrality_score: score.map(|item| item.normalized).unwrap_or(0.0),
                pagerank: score.map(|item| item.pagerank).unwrap_or(0.0),
                degree: score.map(|item| item.degree).unwrap_or(0),
                is_articulation_point: articulation.contains(&entity.id),
                admiralty: strongest_admiralty(data, entity),
            }
        })
        .collect()
}

fn annotate_edges(
    data: &InvestigationData,
    selection: &VisibleSelection,
    bridge_ids: &BTreeSet<Uuid>,
    path_edges: &BTreeSet<Uuid>,
) -> Vec<GraphWorkbenchEdge> {
    selection
        .edge_ids
        .iter()
        .filter_map(|id| {
            data.relationships
                .iter()
                .find(|relationship| relationship.id == *id)
        })
        .filter_map(|relationship| edge_view(data, relationship, bridge_ids, path_edges))
        .collect()
}

fn edge_view(
    data: &InvestigationData,
    relationship: &Relationship,
    bridge_ids: &BTreeSet<Uuid>,
    path_edges: &BTreeSet<Uuid>,
) -> Option<GraphWorkbenchEdge> {
    let from_id = data.canonical_id(relationship.from_id);
    let to_id = data.canonical_id(relationship.to_id);
    let from = data.entities.iter().find(|entity| entity.id == from_id)?;
    let to = data.entities.iter().find(|entity| entity.id == to_id)?;
    Some(GraphWorkbenchEdge {
        id: relationship.id,
        reference: relationship.short_ref().to_string(),
        kind: relationship.kind.clone(),
        from_id,
        to_id,
        from_ref: from.short_ref().to_string(),
        to_ref: to.short_ref().to_string(),
        provenance: relationship.provenance,
        confidence: relationship.confidence,
        is_bridge: bridge_ids.contains(&relationship.id),
        on_shortest_path: path_edges.contains(&relationship.id),
    })
}

fn strongest_admiralty(data: &InvestigationData, entity: &Entity) -> Option<String> {
    let mut best: Option<AdmiraltyRating> = None;
    for source_id in &entity.source_ids {
        let Some(source) = data.sources.iter().find(|source| source.id == *source_id) else {
            continue;
        };
        let Some(grade) = source.admiralty else {
            continue;
        };
        best = Some(match best {
            Some(current) if current.strength() >= grade.strength() => current,
            _ => grade,
        });
    }
    best.map(|grade| grade.as_str().to_string())
}

fn provenance_of(
    nodes: &[GraphWorkbenchNode],
    edges: &[GraphWorkbenchEdge],
) -> ProvenanceBreakdown {
    let mut breakdown = ProvenanceBreakdown::default();
    for node in nodes {
        breakdown.record(node.provenance);
    }
    for edge in edges {
        breakdown.record(edge.provenance);
    }
    breakdown
}

fn parse_csv(raw: Option<&str>) -> Vec<String> {
    raw.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::{Fields, now};
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::{Source, SourceKind};

    fn investigation() -> Investigation {
        let timestamp = now();
        Investigation {
            id: Uuid::new_v4(),
            name: "workbench".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn entity(
        investigation_id: Uuid,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
        marking: Option<&str>,
    ) -> Entity {
        let timestamp = now();
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn relationship(
        investigation_id: Uuid,
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        kind: &str,
        provenance: Provenance,
    ) -> Relationship {
        Relationship {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            from_id,
            to_id,
            kind: kind.into(),
            provenance,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        }
    }

    fn chain_case() -> (InvestigationData, Entity, Entity, Entity, Entity) {
        let investigation = investigation();
        let investigation_id = investigation.id;
        let mut data = InvestigationData::empty(investigation);
        let seed = entity(
            investigation_id,
            1,
            EntityKind::Domain,
            "example.com",
            Provenance::Collected,
            Some("tlp:green"),
        );
        let hop1 = entity(
            investigation_id,
            2,
            EntityKind::Ip,
            "192.0.2.10",
            Provenance::Collected,
            Some("tlp:green"),
        );
        let hop2 = entity(
            investigation_id,
            3,
            EntityKind::Asn,
            "AS64500",
            Provenance::External,
            Some("tlp:green"),
        );
        let secret = entity(
            investigation_id,
            4,
            EntityKind::Email,
            "secret@example.com",
            Provenance::Analyst,
            Some("tlp:amber"),
        );
        data.relationships.push(relationship(
            investigation_id,
            1,
            seed.id,
            hop1.id,
            "resolves_to",
            Provenance::Collected,
        ));
        data.relationships.push(relationship(
            investigation_id,
            2,
            hop1.id,
            hop2.id,
            "announced_by",
            Provenance::External,
        ));
        data.relationships.push(relationship(
            investigation_id,
            3,
            seed.id,
            secret.id,
            "contact_for",
            Provenance::Analyst,
        ));
        data.entities
            .extend([seed.clone(), hop1.clone(), hop2.clone(), secret.clone()]);
        (data, seed, hop1, hop2, secret)
    }

    fn empty_stamp() -> GraphWorkbenchStamp {
        GraphWorkbenchStamp::default()
    }

    #[test]
    fn hops_require_seed_and_stay_in_one_to_three() {
        assert!(parse_workbench_hops(Some(2), false).is_err());
        assert_eq!(parse_workbench_hops(None, true).expect("default"), Some(1));
        assert!(parse_workbench_hops(Some(0), true).is_err());
        assert!(parse_workbench_hops(Some(4), true).is_err());
        assert_eq!(parse_workbench_hops(Some(3), true).expect("3"), Some(3));
    }

    #[test]
    fn axis_accepts_valid_and_recorded_aliases() {
        assert_eq!(
            WorkbenchAxis::parse("valid").expect("valid"),
            WorkbenchAxis::Valid
        );
        assert_eq!(
            WorkbenchAxis::parse("recorded").expect("recorded"),
            WorkbenchAxis::Recorded
        );
        assert_eq!(
            WorkbenchAxis::parse("known").expect("known"),
            WorkbenchAxis::Recorded
        );
        assert!(WorkbenchAxis::parse("sideways").is_err());
    }

    #[test]
    fn search_around_hops_limit_the_visible_neighborhood() {
        let (data, seed, hop1, hop2, _) = chain_case();
        let one = build_graph_workbench(
            &data,
            &GraphWorkbenchQuery {
                seed_id: Some(seed.id),
                hops: Some(1),
                ..GraphWorkbenchQuery::default()
            },
            empty_stamp(),
        );
        let two = build_graph_workbench(
            &data,
            &GraphWorkbenchQuery {
                seed_id: Some(seed.id),
                hops: Some(2),
                ..GraphWorkbenchQuery::default()
            },
            empty_stamp(),
        );
        let one_ids: BTreeSet<Uuid> = one.nodes.iter().map(|node| node.id).collect();
        let two_ids: BTreeSet<Uuid> = two.nodes.iter().map(|node| node.id).collect();
        assert!(one_ids.contains(&seed.id));
        assert!(one_ids.contains(&hop1.id));
        assert!(!one_ids.contains(&hop2.id));
        assert!(two_ids.contains(&hop2.id));
        assert_eq!(one.hops_used, Some(1));
        assert!(one.passive_only);
        assert!(one.zero_writeback);
    }

    #[test]
    fn redacted_nodes_never_leak_into_overlays_or_paths() {
        let (mut data, seed, hop1, _, secret) = chain_case();
        data.entities.retain(|entity| entity.id != secret.id);
        data.relationships
            .retain(|relationship| relationship.to_id != secret.id);
        let view = build_graph_workbench(
            &data,
            &GraphWorkbenchQuery {
                path_from: Some(seed.id),
                path_to: Some(hop1.id),
                ..GraphWorkbenchQuery::default()
            },
            GraphWorkbenchStamp {
                max_marking: Some(Marking::TlpGreen),
                redaction: WorkbenchRedactionSummary {
                    max_marking: Some(Marking::TlpGreen),
                    entities: 1,
                    relationships: 1,
                    total_redacted: 2,
                },
                ..GraphWorkbenchStamp::default()
            },
        );
        let leaked = view.nodes.iter().any(|node| node.id == secret.id)
            || view
                .edges
                .iter()
                .any(|edge| edge.from_id == secret.id || edge.to_id == secret.id)
            || view
                .communities
                .iter()
                .any(|community| community.member_ids.contains(&secret.id))
            || view.articulation_ids.contains(&secret.id)
            || view
                .shortest_path
                .as_ref()
                .is_some_and(|path| path.node_ids.contains(&secret.id));
        assert!(
            !leaked,
            "above-ceiling entity leaked into workbench overlays"
        );
        assert!(view.shortest_path.as_ref().is_some_and(|path| path.found));
        assert_eq!(view.redaction.entities, 1);
    }

    #[test]
    fn kind_predicate_and_provenance_filters_are_honored() {
        let (data, seed, hop1, _, _) = chain_case();
        let view = build_graph_workbench(
            &data,
            &GraphWorkbenchQuery {
                entity_kinds: vec![EntityKind::Domain, EntityKind::Ip],
                predicates: vec!["resolves_to".into()],
                provenances: vec![Provenance::Collected],
                ..GraphWorkbenchQuery::default()
            },
            empty_stamp(),
        );
        let ids: BTreeSet<Uuid> = view.nodes.iter().map(|node| node.id).collect();
        assert!(ids.contains(&seed.id));
        assert!(ids.contains(&hop1.id));
        assert_eq!(view.edges.len(), 1);
        assert_eq!(view.edges[0].kind, "resolves_to");
    }

    #[test]
    fn node_and_edge_order_is_deterministic() {
        let (data, _, _, _, _) = chain_case();
        let first = build_graph_workbench(&data, &GraphWorkbenchQuery::default(), empty_stamp());
        let second = build_graph_workbench(&data, &GraphWorkbenchQuery::default(), empty_stamp());
        let first_nodes: Vec<Uuid> = first.nodes.iter().map(|node| node.id).collect();
        let second_nodes: Vec<Uuid> = second.nodes.iter().map(|node| node.id).collect();
        let first_edges: Vec<Uuid> = first.edges.iter().map(|edge| edge.id).collect();
        let second_edges: Vec<Uuid> = second.edges.iter().map(|edge| edge.id).collect();
        assert_eq!(first_nodes, second_nodes);
        assert_eq!(first_edges, second_edges);
        let mut sorted_refs: Vec<String> = first
            .nodes
            .iter()
            .map(|node| node.reference.clone())
            .collect();
        let original = sorted_refs.clone();
        sorted_refs.sort();
        assert_eq!(original, sorted_refs);
    }

    #[test]
    fn structural_overlays_annotate_visible_chain() {
        let (data, seed, hop1, hop2, secret) = chain_case();
        let view = build_graph_workbench(&data, &GraphWorkbenchQuery::default(), empty_stamp());
        assert_eq!(view.node_count, 4);
        assert!(view.nodes.iter().all(|node| node.community_id.is_some()));
        let hop1_node = view
            .nodes
            .iter()
            .find(|node| node.id == hop1.id)
            .expect("hop1");
        assert!(hop1_node.is_articulation_point);
        assert!(view.edges.iter().any(|edge| edge.is_bridge));
        let path = build_graph_workbench(
            &data,
            &GraphWorkbenchQuery {
                path_from: Some(seed.id),
                path_to: Some(hop2.id),
                ..GraphWorkbenchQuery::default()
            },
            empty_stamp(),
        );
        let highlight = path.shortest_path.expect("path");
        assert!(highlight.found);
        assert!(highlight.node_ids.contains(&hop1.id));
        assert!(view.nodes.iter().any(|node| node.id == secret.id));
    }

    #[test]
    fn unpaired_path_endpoints_are_rejected() {
        assert!(parse_workbench_path_pair(Some(Uuid::nil()), None).is_err());
        assert!(parse_workbench_path_pair(None, Some(Uuid::nil())).is_err());
        assert!(parse_workbench_path_pair(None, None).is_ok());
    }

    #[test]
    fn admiralty_uses_strongest_cited_source_grade() {
        let investigation = investigation();
        let investigation_id = investigation.id;
        let mut data = InvestigationData::empty(investigation);
        let source = Source {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            kind: SourceKind::Dns,
            title: "dns".into(),
            url: None,
            retrieved_at: now(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        };
        let mut node = entity(
            investigation_id,
            1,
            EntityKind::Domain,
            "example.com",
            Provenance::Collected,
            None,
        );
        node.source_ids.push(source.id);
        data.sources.push(source);
        data.entities.push(node);
        let view = build_graph_workbench(&data, &GraphWorkbenchQuery::default(), empty_stamp());
        assert_eq!(view.nodes[0].admiralty.as_deref(), Some("B2"));
    }
}
