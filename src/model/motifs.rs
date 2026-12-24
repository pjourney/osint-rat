//! Deterministic structural motifs, bounded cycle detection, and bi-temporal ego-network diffs.
//!
//! Pure domain logic: walks [`InvestigationData`], never touches SQLite, and never mutates
//! provenance (`COL` / `EXT` / `ANL` / `AI`). Outputs are analytical (`ANL`) only.
//!
//! When [`MotifsOptions::max_marking`], [`CyclesOptions::max_marking`], or
//! [`EgoDiffOptions::max_marking`] is set, [`redact_investigation`] runs **before** analysis so
//! above-ceiling entities, relationships, and property assertions never leak into reports.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Timestamp;
use super::entity::EntityKind;
use super::graph::{SearchAroundQuery, search_around};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Default / bound constants for cycle detection.
pub const DEFAULT_MAX_CYCLE_LEN: usize = 5;
pub const MIN_MAX_CYCLE_LEN: usize = 2;
pub const MAX_MAX_CYCLE_LEN: usize = 8;
pub const DEFAULT_MAX_CYCLES: usize = 50;
pub const MIN_MAX_CYCLES: usize = 1;
pub const MAX_MAX_CYCLES: usize = 500;
/// Deterministic visit budget so dense graphs never hang.
pub const DEFAULT_CYCLE_STEP_BUDGET: usize = 250_000;

/// Default / bound constants for motif enumeration.
pub const DEFAULT_MAX_MOTIFS: usize = 50;
pub const MIN_MAX_MOTIFS: usize = 1;
pub const MAX_MAX_MOTIFS: usize = 500;
pub const DEFAULT_MIN_STAR_DEGREE: usize = 3;
pub const MIN_MIN_STAR_DEGREE: usize = 2;
pub const MAX_MIN_STAR_DEGREE: usize = 10_000;
pub const DEFAULT_MIN_SHARED_PIVOTS: usize = 2;
pub const MIN_MIN_SHARED_PIVOTS: usize = 2;
pub const MAX_MIN_SHARED_PIVOTS: usize = 1_000;
/// Cap listed spoke entity ids per star (total degree is always reported in full).
pub const MAX_STAR_SPOKES_LISTED: usize = 256;
/// Cap listed shared pivot ids per biclique motif.
pub const MAX_SHARED_PIVOTS_LISTED: usize = 256;

/// Default / bound constants for ego-network depth.
pub const DEFAULT_EGO_DEPTH: usize = 2;
pub const MIN_EGO_DEPTH: usize = 1;
pub const MAX_EGO_DEPTH: usize = 6;

/// Typed validation / resolution failures for motif, cycle, and ego-diff queries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MotifError {
    InvalidOption(String),
    InvalidRange(String),
    UnknownEntity(Uuid),
}

impl fmt::Display for MotifError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOption(message) | Self::InvalidRange(message) => {
                formatter.write_str(message)
            }
            Self::UnknownEntity(id) => write!(formatter, "unknown entity {id}"),
        }
    }
}

impl std::error::Error for MotifError {}

impl MotifError {
    /// True when the error should map to HTTP 404.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::UnknownEntity(_))
    }
}

/// Which bi-temporal axis [`EgoDiffOptions::from`] / [`EgoDiffOptions::to`] interpret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalAxis {
    /// `from` / `to` are valid-time instants; optional shared transaction-time ceiling.
    #[default]
    ValidTime,
    /// `from` / `to` are transaction-time ceilings (`known_at`); valid-time equals each stamp.
    TransactionTime,
}

impl TemporalAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ValidTime => "valid_time",
            Self::TransactionTime => "transaction_time",
        }
    }

    /// Parse CLI/API axis tokens (`valid`, `valid_time`, `transaction`, `transaction_time`, …).
    pub fn parse(raw: &str) -> Result<Self, MotifError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "valid" | "valid_time" | "valid-time" | "vt" => Ok(Self::ValidTime),
            "transaction" | "transaction_time" | "transaction-time" | "tt" | "known"
            | "known_at" => Ok(Self::TransactionTime),
            other => Err(MotifError::InvalidOption(format!(
                "axis must be valid_time or transaction_time; got {other:?}"
            ))),
        }
    }
}

/// Tunables for [`detect_motifs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotifsOptions {
    pub min_star_degree: usize,
    pub min_shared_pivots: usize,
    pub max_motifs: usize,
    pub max_marking: Option<Marking>,
}

impl Default for MotifsOptions {
    fn default() -> Self {
        Self {
            min_star_degree: DEFAULT_MIN_STAR_DEGREE,
            min_shared_pivots: DEFAULT_MIN_SHARED_PIVOTS,
            max_motifs: DEFAULT_MAX_MOTIFS,
            max_marking: None,
        }
    }
}

impl MotifsOptions {
    /// Validates and clamps option ranges. Rejects values outside documented bounds.
    pub fn validated(self) -> Result<Self, MotifError> {
        if !(MIN_MIN_STAR_DEGREE..=MAX_MIN_STAR_DEGREE).contains(&self.min_star_degree) {
            return Err(MotifError::InvalidOption(format!(
                "min_star_degree must be in {MIN_MIN_STAR_DEGREE}..={MAX_MIN_STAR_DEGREE}; got {}",
                self.min_star_degree
            )));
        }
        if !(MIN_MIN_SHARED_PIVOTS..=MAX_MIN_SHARED_PIVOTS).contains(&self.min_shared_pivots) {
            return Err(MotifError::InvalidOption(format!(
                "min_shared_pivots must be in {MIN_MIN_SHARED_PIVOTS}..={MAX_MIN_SHARED_PIVOTS}; got {}",
                self.min_shared_pivots
            )));
        }
        if !(MIN_MAX_MOTIFS..=MAX_MAX_MOTIFS).contains(&self.max_motifs) {
            return Err(MotifError::InvalidOption(format!(
                "max_motifs must be in {MIN_MAX_MOTIFS}..={MAX_MAX_MOTIFS}; got {}",
                self.max_motifs
            )));
        }
        Ok(self)
    }
}

/// One unordered triangle (3-clique), canonicalized `u < v < w`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriangleMotif {
    pub entity_ids: [Uuid; 3],
    pub relationship_ids: Vec<Uuid>,
    pub relationship_kinds: Vec<String>,
}

/// One hub-and-spoke star.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarMotif {
    pub hub_id: Uuid,
    pub degree: usize,
    pub spoke_ids: Vec<Uuid>,
    /// Kind → spoke count among all spokes (not only listed ids).
    pub spoke_kind_counts: BTreeMap<String, usize>,
}

/// Shared-infrastructure biclique: two entities sharing many common neighbors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPivotMotif {
    pub left_id: Uuid,
    pub right_id: Uuid,
    pub shared_pivot_count: usize,
    pub shared_pivot_ids: Vec<Uuid>,
    pub shared_pivot_kinds: Vec<String>,
}

/// Deterministic structural motif report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotifsReport {
    pub triangles: Vec<TriangleMotif>,
    pub stars: Vec<StarMotif>,
    pub shared_pivots: Vec<SharedPivotMotif>,
    pub truncated: bool,
    pub max_motifs: usize,
    pub min_star_degree: usize,
    pub min_shared_pivots: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// Tunables for [`detect_cycles`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CyclesOptions {
    pub directed: bool,
    pub max_cycle_len: usize,
    pub max_cycles: usize,
    pub step_budget: usize,
    pub max_marking: Option<Marking>,
}

impl Default for CyclesOptions {
    fn default() -> Self {
        Self {
            directed: true,
            max_cycle_len: DEFAULT_MAX_CYCLE_LEN,
            max_cycles: DEFAULT_MAX_CYCLES,
            step_budget: DEFAULT_CYCLE_STEP_BUDGET,
            max_marking: None,
        }
    }
}

impl CyclesOptions {
    pub fn validated(self) -> Result<Self, MotifError> {
        if !(MIN_MAX_CYCLE_LEN..=MAX_MAX_CYCLE_LEN).contains(&self.max_cycle_len) {
            return Err(MotifError::InvalidOption(format!(
                "max_cycle_len must be in {MIN_MAX_CYCLE_LEN}..={MAX_MAX_CYCLE_LEN}; got {}",
                self.max_cycle_len
            )));
        }
        if !(MIN_MAX_CYCLES..=MAX_MAX_CYCLES).contains(&self.max_cycles) {
            return Err(MotifError::InvalidOption(format!(
                "max_cycles must be in {MIN_MAX_CYCLES}..={MAX_MAX_CYCLES}; got {}",
                self.max_cycles
            )));
        }
        if self.step_budget == 0 {
            return Err(MotifError::InvalidOption(
                "step_budget must be greater than 0".into(),
            ));
        }
        Ok(self)
    }
}

/// One canonical simple cycle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleMatch {
    pub entity_ids: Vec<Uuid>,
    pub relationship_ids: Vec<Uuid>,
    pub length: usize,
    pub directed: bool,
}

/// Bounded simple-cycle report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyclesReport {
    pub cycles: Vec<CycleMatch>,
    pub truncated: bool,
    pub directed: bool,
    pub max_cycle_len: usize,
    pub max_cycles: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// Tunables for [`ego_diff`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EgoDiffOptions {
    pub entity_id: Uuid,
    pub from: Timestamp,
    pub to: Timestamp,
    pub depth: usize,
    pub axis: TemporalAxis,
    /// Shared transaction-time ceiling when [`TemporalAxis::ValidTime`].
    pub known_at: Option<Timestamp>,
    pub max_marking: Option<Marking>,
}

impl EgoDiffOptions {
    pub fn validated(self) -> Result<Self, MotifError> {
        if !(MIN_EGO_DEPTH..=MAX_EGO_DEPTH).contains(&self.depth) {
            return Err(MotifError::InvalidOption(format!(
                "ego_depth must be in {MIN_EGO_DEPTH}..={MAX_EGO_DEPTH}; got {}",
                self.depth
            )));
        }
        if self.from > self.to {
            return Err(MotifError::InvalidRange(format!(
                "from ({}) must not be after to ({})",
                self.from.to_rfc3339(),
                self.to.to_rfc3339()
            )));
        }
        Ok(self)
    }
}

/// Property assertion value-set change for one entity key inside an ego network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoAssertionChange {
    pub entity_id: Uuid,
    pub property_key: String,
    pub before_values: Vec<String>,
    pub after_values: Vec<String>,
}

/// Summary counts for an ego-network diff.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoDiffCounts {
    pub added_entities: usize,
    pub removed_entities: usize,
    pub retained_entities: usize,
    pub added_relationships: usize,
    pub removed_relationships: usize,
    pub retained_relationships: usize,
    pub changed_assertions: usize,
}

/// Bi-temporal ego-network diff report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgoDiffReport {
    pub entity_id: Uuid,
    pub depth: usize,
    pub axis: TemporalAxis,
    pub from: Timestamp,
    pub to: Timestamp,
    pub added_entities: Vec<Uuid>,
    pub removed_entities: Vec<Uuid>,
    pub retained_entity_count: usize,
    pub added_relationships: Vec<Uuid>,
    pub removed_relationships: Vec<Uuid>,
    pub retained_relationship_count: usize,
    pub changed_assertions: Vec<EgoAssertionChange>,
    pub counts: EgoDiffCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// Detect triangles, hub-and-spoke stars, and shared-pivot bicliques.
pub fn detect_motifs(
    data: &InvestigationData,
    options: MotifsOptions,
) -> Result<MotifsReport, MotifError> {
    let options = options.validated()?;
    let prepared = prepare_data(data, options.max_marking);
    let undirected = build_undirected_multi(&prepared);
    let entity_kinds = entity_kind_index(&prepared);
    let triangles = find_triangles(&prepared, &undirected, options.max_motifs);
    let stars = find_stars(
        &prepared,
        &undirected,
        &entity_kinds,
        options.min_star_degree,
        options.max_motifs,
    );
    let shared_pivots = find_shared_pivots(
        &undirected,
        &entity_kinds,
        options.min_shared_pivots,
        options.max_motifs,
    );
    // "Hits max_motifs" means a list reached the reporting cap (deterministic truncation).
    let truncated = triangles.len() >= options.max_motifs
        || stars.len() >= options.max_motifs
        || shared_pivots.len() >= options.max_motifs;
    Ok(MotifsReport {
        triangles,
        stars,
        shared_pivots,
        truncated,
        max_motifs: options.max_motifs,
        min_star_degree: options.min_star_degree,
        min_shared_pivots: options.min_shared_pivots,
        max_marking: options.max_marking,
    })
}

/// Detect bounded simple cycles with canonical deduplication and a visit budget.
pub fn detect_cycles(
    data: &InvestigationData,
    options: CyclesOptions,
) -> Result<CyclesReport, MotifError> {
    let options = options.validated()?;
    let prepared = prepare_data(data, options.max_marking);
    let adjacency = if options.directed {
        build_directed_multi(&prepared)
    } else {
        build_undirected_multi(&prepared)
    };
    let mut nodes: Vec<Uuid> = visible_entity_ids(&prepared);
    nodes.sort();
    let mut found: BTreeMap<Vec<Uuid>, CycleMatch> = BTreeMap::new();
    let mut steps = 0usize;
    let mut truncated = false;
    let min_len = if options.directed { 2 } else { 3 };
    let max_len = options.max_cycle_len.max(min_len);
    'outer: for start in &nodes {
        if found.len() >= options.max_cycles || steps >= options.step_budget {
            truncated = true;
            break;
        }
        let mut stack = vec![DfsFrame {
            node: *start,
            next_index: 0,
            edge_id: None,
        }];
        let mut path_nodes = vec![*start];
        let mut path_edges: Vec<Uuid> = Vec::new();
        let mut on_path: HashSet<Uuid> = HashSet::from([*start]);
        while let Some(frame) = stack.last_mut() {
            if steps >= options.step_budget {
                truncated = true;
                break 'outer;
            }
            steps += 1;
            let neighbors = adjacency.get(&frame.node).map(Vec::as_slice).unwrap_or(&[]);
            if frame.next_index >= neighbors.len() {
                on_path.remove(&frame.node);
                path_nodes.pop();
                path_edges.pop();
                stack.pop();
                continue;
            }
            let edge = &neighbors[frame.next_index];
            frame.next_index += 1;
            let neighbor = edge.neighbor;
            if neighbor == *start {
                let length = path_nodes.len();
                if length >= min_len && length <= max_len {
                    let mut cycle_nodes = path_nodes.clone();
                    let mut cycle_edges = path_edges.clone();
                    cycle_edges.push(edge.relationship_id);
                    if let Some(canonical) =
                        canonicalize_cycle(&mut cycle_nodes, &mut cycle_edges, options.directed)
                    {
                        found
                            .entry(canonical.entity_ids.clone())
                            .or_insert(canonical);
                        if found.len() >= options.max_cycles {
                            truncated = true;
                            break 'outer;
                        }
                    }
                }
                continue;
            }
            if on_path.contains(&neighbor) {
                continue;
            }
            if path_nodes.len() >= max_len {
                continue;
            }
            // Undirected: only expand to neighbors with id >= start to cut duplicates early.
            if !options.directed && neighbor < *start {
                continue;
            }
            on_path.insert(neighbor);
            path_nodes.push(neighbor);
            path_edges.push(edge.relationship_id);
            stack.push(DfsFrame {
                node: neighbor,
                next_index: 0,
                edge_id: Some(edge.relationship_id),
            });
        }
    }
    if steps >= options.step_budget {
        truncated = true;
    }
    let cycles: Vec<CycleMatch> = found.into_values().collect();
    Ok(CyclesReport {
        truncated,
        cycles,
        directed: options.directed,
        max_cycle_len: options.max_cycle_len,
        max_cycles: options.max_cycles,
        max_marking: options.max_marking,
    })
}

/// Diff a seed entity's depth-hop ego-network between two bi-temporal snapshots.
pub fn ego_diff(
    data: &InvestigationData,
    options: EgoDiffOptions,
) -> Result<EgoDiffReport, MotifError> {
    let options = options.validated()?;
    let prepared = prepare_data(data, options.max_marking);
    let seed = require_canonical(&prepared, options.entity_id)?;
    let from_query = temporal_query(options.axis, options.from, options.known_at);
    let to_query = temporal_query(options.axis, options.to, options.known_at);
    let from_snap = snapshot_as_of(&prepared, from_query);
    let to_snap = snapshot_as_of(&prepared, to_query);
    if require_canonical(&from_snap, seed).is_err() && require_canonical(&to_snap, seed).is_err() {
        // Seed may still exist as an entity row even when no edges are active; entities are
        // not bi-temporally filtered. Re-check against prepared entities.
        require_canonical(&prepared, seed)?;
    }
    let from_ego = ego_neighborhood(&from_snap, seed, options.depth);
    let to_ego = ego_neighborhood(&to_snap, seed, options.depth);
    let added_entities: Vec<Uuid> = to_ego
        .entities
        .difference(&from_ego.entities)
        .copied()
        .collect();
    let removed_entities: Vec<Uuid> = from_ego
        .entities
        .difference(&to_ego.entities)
        .copied()
        .collect();
    let retained_entity_count = from_ego.entities.intersection(&to_ego.entities).count();
    let added_relationships: Vec<Uuid> = to_ego
        .relationships
        .difference(&from_ego.relationships)
        .copied()
        .collect();
    let removed_relationships: Vec<Uuid> = from_ego
        .relationships
        .difference(&to_ego.relationships)
        .copied()
        .collect();
    let retained_relationship_count = from_ego
        .relationships
        .intersection(&to_ego.relationships)
        .count();
    let ego_union: BTreeSet<Uuid> = from_ego.entities.union(&to_ego.entities).copied().collect();
    let from_props = active_property_values(&from_snap, &ego_union, from_query.known_at);
    let to_props = active_property_values(&to_snap, &ego_union, to_query.known_at);
    let mut keys: BTreeSet<(Uuid, String)> = BTreeSet::new();
    keys.extend(from_props.keys().cloned());
    keys.extend(to_props.keys().cloned());
    let mut changed_assertions = Vec::new();
    for key in keys {
        let before = from_props.get(&key).cloned().unwrap_or_default();
        let after = to_props.get(&key).cloned().unwrap_or_default();
        if before != after {
            changed_assertions.push(EgoAssertionChange {
                entity_id: key.0,
                property_key: key.1,
                before_values: before.into_iter().collect(),
                after_values: after.into_iter().collect(),
            });
        }
    }
    changed_assertions.sort_by(|left, right| {
        left.entity_id
            .cmp(&right.entity_id)
            .then(left.property_key.cmp(&right.property_key))
    });
    let counts = EgoDiffCounts {
        added_entities: added_entities.len(),
        removed_entities: removed_entities.len(),
        retained_entities: retained_entity_count,
        added_relationships: added_relationships.len(),
        removed_relationships: removed_relationships.len(),
        retained_relationships: retained_relationship_count,
        changed_assertions: changed_assertions.len(),
    };
    Ok(EgoDiffReport {
        entity_id: seed,
        depth: options.depth,
        axis: options.axis,
        from: options.from,
        to: options.to,
        added_entities,
        removed_entities,
        retained_entity_count,
        added_relationships,
        removed_relationships,
        retained_relationship_count,
        changed_assertions,
        counts,
        max_marking: options.max_marking,
    })
}

fn prepare_data(data: &InvestigationData, max_marking: Option<Marking>) -> InvestigationData {
    match max_marking {
        Some(ceiling) => redact_investigation(data, ceiling).0,
        None => data.clone(),
    }
}

fn temporal_query(
    axis: TemporalAxis,
    stamp: Timestamp,
    known_at: Option<Timestamp>,
) -> TemporalQuery {
    match axis {
        TemporalAxis::ValidTime => TemporalQuery::new(stamp, known_at),
        TemporalAxis::TransactionTime => TemporalQuery::new(stamp, Some(stamp)),
    }
}

fn require_canonical(data: &InvestigationData, id: Uuid) -> Result<Uuid, MotifError> {
    let canonical = data.canonical_id(id);
    if data.entities.iter().any(|entity| entity.id == canonical) && !data.is_absorbed(canonical) {
        return Ok(canonical);
    }
    if data.entities.iter().any(|entity| entity.id == id)
        && data.entities.iter().any(|entity| entity.id == canonical)
        && !data.is_absorbed(canonical)
    {
        return Ok(canonical);
    }
    Err(MotifError::UnknownEntity(id))
}

fn visible_entity_ids(data: &InvestigationData) -> Vec<Uuid> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity.id)
        .collect()
}

fn entity_known(data: &InvestigationData, id: Uuid) -> bool {
    data.entities.iter().any(|entity| entity.id == id) && !data.is_absorbed(id)
}

fn entity_kind_index(data: &InvestigationData) -> HashMap<Uuid, EntityKind> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| (entity.id, entity.kind.clone()))
        .collect()
}

#[derive(Clone, Debug)]
struct AdjEdge {
    relationship_id: Uuid,
    relationship_kind: String,
    neighbor: Uuid,
}

fn build_undirected_multi(data: &InvestigationData) -> HashMap<Uuid, Vec<AdjEdge>> {
    let mut adjacency: HashMap<Uuid, Vec<AdjEdge>> = HashMap::new();
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if !entity_known(data, from_id) || !entity_known(data, to_id) {
            continue;
        }
        adjacency.entry(from_id).or_default().push(AdjEdge {
            relationship_id: relationship.id,
            relationship_kind: relationship.kind.clone(),
            neighbor: to_id,
        });
        adjacency.entry(to_id).or_default().push(AdjEdge {
            relationship_id: relationship.id,
            relationship_kind: relationship.kind.clone(),
            neighbor: from_id,
        });
    }
    sort_adjacency(&mut adjacency);
    adjacency
}

fn build_directed_multi(data: &InvestigationData) -> HashMap<Uuid, Vec<AdjEdge>> {
    let mut adjacency: HashMap<Uuid, Vec<AdjEdge>> = HashMap::new();
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if !entity_known(data, from_id) || !entity_known(data, to_id) {
            continue;
        }
        adjacency.entry(from_id).or_default().push(AdjEdge {
            relationship_id: relationship.id,
            relationship_kind: relationship.kind.clone(),
            neighbor: to_id,
        });
    }
    sort_adjacency(&mut adjacency);
    adjacency
}

fn sort_adjacency(adjacency: &mut HashMap<Uuid, Vec<AdjEdge>>) {
    for edges in adjacency.values_mut() {
        edges.sort_by(|left, right| {
            left.neighbor
                .cmp(&right.neighbor)
                .then(left.relationship_id.cmp(&right.relationship_id))
        });
    }
}

fn unique_neighbors(edges: &[AdjEdge]) -> BTreeSet<Uuid> {
    edges.iter().map(|edge| edge.neighbor).collect()
}

fn find_triangles(
    data: &InvestigationData,
    undirected: &HashMap<Uuid, Vec<AdjEdge>>,
    max_motifs: usize,
) -> Vec<TriangleMotif> {
    let mut nodes: Vec<Uuid> = undirected.keys().copied().collect();
    nodes.sort();
    let neighbor_sets: HashMap<Uuid, BTreeSet<Uuid>> = undirected
        .iter()
        .map(|(id, edges)| (*id, unique_neighbors(edges)))
        .collect();
    let mut triangles = Vec::new();
    for (index, &u) in nodes.iter().enumerate() {
        if triangles.len() >= max_motifs {
            break;
        }
        let Some(u_neighbors) = neighbor_sets.get(&u) else {
            continue;
        };
        for &v in u_neighbors.iter().filter(|id| **id > u) {
            if triangles.len() >= max_motifs {
                break;
            }
            let Some(v_neighbors) = neighbor_sets.get(&v) else {
                continue;
            };
            for &w in v_neighbors.iter().filter(|id| **id > v) {
                if !u_neighbors.contains(&w) {
                    continue;
                }
                let edges_uv = edges_between(undirected, u, v);
                let edges_vw = edges_between(undirected, v, w);
                let edges_uw = edges_between(undirected, u, w);
                let mut relationship_ids = Vec::new();
                let mut relationship_kinds = BTreeSet::new();
                for edge in edges_uv
                    .iter()
                    .chain(edges_vw.iter())
                    .chain(edges_uw.iter())
                {
                    relationship_ids.push(edge.relationship_id);
                    relationship_kinds.insert(edge.relationship_kind.clone());
                }
                relationship_ids.sort();
                relationship_ids.dedup();
                // Ensure participating endpoints exist after canonical remap.
                if !entity_known(data, u) || !entity_known(data, v) || !entity_known(data, w) {
                    continue;
                }
                triangles.push(TriangleMotif {
                    entity_ids: [u, v, w],
                    relationship_ids,
                    relationship_kinds: relationship_kinds.into_iter().collect(),
                });
                if triangles.len() >= max_motifs {
                    break;
                }
            }
        }
        let _ = index;
    }
    triangles.sort_by_key(|left| left.entity_ids);
    triangles.truncate(max_motifs);
    triangles
}

fn find_stars(
    data: &InvestigationData,
    undirected: &HashMap<Uuid, Vec<AdjEdge>>,
    entity_kinds: &HashMap<Uuid, EntityKind>,
    min_star_degree: usize,
    max_motifs: usize,
) -> Vec<StarMotif> {
    let mut stars = Vec::new();
    let mut hubs: Vec<(Uuid, usize)> = undirected
        .iter()
        .map(|(id, edges)| (*id, unique_neighbors(edges).len()))
        .filter(|(_, degree)| *degree >= min_star_degree)
        .collect();
    hubs.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    for (hub_id, degree) in hubs {
        if stars.len() >= max_motifs {
            break;
        }
        if !entity_known(data, hub_id) {
            continue;
        }
        let Some(edges) = undirected.get(&hub_id) else {
            continue;
        };
        let mut spoke_ids: Vec<Uuid> = unique_neighbors(edges).into_iter().collect();
        spoke_ids.sort();
        let mut spoke_kind_counts: BTreeMap<String, usize> = BTreeMap::new();
        for spoke in &spoke_ids {
            let kind = entity_kinds
                .get(spoke)
                .map(|kind| kind.as_str().to_string())
                .unwrap_or_else(|| EntityKind::Unknown.as_str().to_string());
            *spoke_kind_counts.entry(kind).or_default() += 1;
        }
        spoke_ids.truncate(MAX_STAR_SPOKES_LISTED);
        stars.push(StarMotif {
            hub_id,
            degree,
            spoke_ids,
            spoke_kind_counts,
        });
    }
    stars
}

fn find_shared_pivots(
    undirected: &HashMap<Uuid, Vec<AdjEdge>>,
    entity_kinds: &HashMap<Uuid, EntityKind>,
    min_shared_pivots: usize,
    max_motifs: usize,
) -> Vec<SharedPivotMotif> {
    let neighbor_sets: BTreeMap<Uuid, BTreeSet<Uuid>> = undirected
        .iter()
        .map(|(id, edges)| (*id, unique_neighbors(edges)))
        .collect();
    let nodes: Vec<Uuid> = neighbor_sets.keys().copied().collect();
    let mut motifs = Vec::new();
    for (index, &left) in nodes.iter().enumerate() {
        if motifs.len() >= max_motifs {
            break;
        }
        let Some(left_neighbors) = neighbor_sets.get(&left) else {
            continue;
        };
        for &right in nodes.iter().skip(index + 1) {
            if motifs.len() >= max_motifs {
                break;
            }
            let Some(right_neighbors) = neighbor_sets.get(&right) else {
                continue;
            };
            let mut shared: Vec<Uuid> = left_neighbors
                .intersection(right_neighbors)
                .copied()
                .filter(|id| *id != left && *id != right)
                .collect();
            if shared.len() < min_shared_pivots {
                continue;
            }
            shared.sort();
            let shared_pivot_count = shared.len();
            let shared_pivot_kinds: Vec<String> = shared
                .iter()
                .map(|id| {
                    entity_kinds
                        .get(id)
                        .map(|kind| kind.as_str().to_string())
                        .unwrap_or_else(|| EntityKind::Unknown.as_str().to_string())
                })
                .collect();
            let mut listed = shared;
            listed.truncate(MAX_SHARED_PIVOTS_LISTED);
            let listed_kinds = shared_pivot_kinds
                .iter()
                .take(listed.len())
                .cloned()
                .collect();
            motifs.push(SharedPivotMotif {
                left_id: left,
                right_id: right,
                shared_pivot_count,
                shared_pivot_ids: listed,
                shared_pivot_kinds: listed_kinds,
            });
        }
    }
    motifs.sort_by(|left, right| {
        right
            .shared_pivot_count
            .cmp(&left.shared_pivot_count)
            .then(left.left_id.cmp(&right.left_id))
            .then(left.right_id.cmp(&right.right_id))
    });
    motifs.truncate(max_motifs);
    motifs
}

fn edges_between(undirected: &HashMap<Uuid, Vec<AdjEdge>>, from: Uuid, to: Uuid) -> Vec<&AdjEdge> {
    undirected
        .get(&from)
        .into_iter()
        .flatten()
        .filter(|edge| edge.neighbor == to)
        .collect()
}

struct DfsFrame {
    node: Uuid,
    next_index: usize,
    #[allow(dead_code)]
    edge_id: Option<Uuid>,
}

fn canonicalize_cycle(
    nodes: &mut [Uuid],
    edges: &mut [Uuid],
    directed: bool,
) -> Option<CycleMatch> {
    if nodes.is_empty() || nodes.len() != edges.len() {
        return None;
    }
    let length = nodes.len();
    let (best_nodes, best_edges) = if directed {
        rotate_from_min(nodes, edges)
    } else {
        canonicalize_undirected(nodes, edges)
    };
    Some(CycleMatch {
        entity_ids: best_nodes,
        relationship_ids: best_edges,
        length,
        directed,
    })
}

fn rotate_from_min(nodes: &[Uuid], edges: &[Uuid]) -> (Vec<Uuid>, Vec<Uuid>) {
    let length = nodes.len();
    let mut best_index = 0usize;
    for index in 1..length {
        if nodes[index] < nodes[best_index] {
            best_index = index;
        }
    }
    rotate_at(nodes, edges, best_index)
}

fn rotate_at(nodes: &[Uuid], edges: &[Uuid], start: usize) -> (Vec<Uuid>, Vec<Uuid>) {
    let length = nodes.len();
    let mut rotated_nodes = Vec::with_capacity(length);
    let mut rotated_edges = Vec::with_capacity(length);
    for offset in 0..length {
        rotated_nodes.push(nodes[(start + offset) % length]);
        rotated_edges.push(edges[(start + offset) % length]);
    }
    (rotated_nodes, rotated_edges)
}

/// Rotate so the minimum UUID is first, then pick the lexicographically smaller direction.
fn canonicalize_undirected(nodes: &[Uuid], edges: &[Uuid]) -> (Vec<Uuid>, Vec<Uuid>) {
    let length = nodes.len();
    let mut min_index = 0usize;
    for index in 1..length {
        if nodes[index] < nodes[min_index] {
            min_index = index;
        }
    }
    let forward = rotate_at(nodes, edges, min_index);
    let mut backward_nodes = Vec::with_capacity(length);
    let mut backward_edges = Vec::with_capacity(length);
    for offset in 0..length {
        backward_nodes.push(nodes[(min_index + length - offset) % length]);
        // Edge between current and next on the backward walk.
        backward_edges.push(edges[(min_index + length - offset - 1) % length]);
    }
    if forward.0 < backward_nodes || (forward.0 == backward_nodes && forward.1 <= backward_edges) {
        forward
    } else {
        (backward_nodes, backward_edges)
    }
}

#[derive(Clone, Debug, Default)]
struct EgoNeighborhood {
    entities: BTreeSet<Uuid>,
    relationships: BTreeSet<Uuid>,
}

fn ego_neighborhood(data: &InvestigationData, seed: Uuid, depth: usize) -> EgoNeighborhood {
    let mut query = SearchAroundQuery::new(vec![seed], depth as u32);
    // Exact ego diffs must not silently drop neighborhood members.
    query.node_cap = 1_000_000;
    query.edge_cap = 1_000_000;
    let result = search_around(data, &query);
    let mut entities: BTreeSet<Uuid> = result.nodes.iter().map(|node| node.id).collect();
    entities.insert(seed);
    let relationships: BTreeSet<Uuid> = result.edges.iter().map(|edge| edge.id).collect();
    EgoNeighborhood {
        entities,
        relationships,
    }
}

fn active_property_values(
    data: &InvestigationData,
    entity_filter: &BTreeSet<Uuid>,
    known_at: Option<Timestamp>,
) -> BTreeMap<(Uuid, String), BTreeSet<String>> {
    let mut map: BTreeMap<(Uuid, String), BTreeSet<String>> = BTreeMap::new();
    for assertion in &data.property_assertions {
        if !entity_filter.contains(&assertion.entity_id) {
            continue;
        }
        let is_active = match known_at {
            Some(known_at) => !matches!(
                assertion.superseded_at,
                Some(superseded_at) if superseded_at <= known_at
            ),
            None => assertion.is_active(),
        };
        if !is_active {
            continue;
        }
        map.entry((assertion.entity_id, assertion.key.clone()))
            .or_default()
            .insert(assertion.value.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, InvestigationData, Marking,
        OBJECT_MARKING_FIELD, PropertyAssertion, Provenance, Relationship, now,
    };

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()
            .expect("timestamp")
    }

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn investigation() -> Investigation {
        Investigation {
            id: uid(1),
            name: "Motifs".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn entity_with_id(
        id: Uuid,
        kind: EntityKind,
        value: &str,
        seq: i64,
        marking: Option<Marking>,
    ) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Entity {
            id,
            investigation_id: uid(1),
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn edge_with_id(
        id: Uuid,
        from: Uuid,
        to: Uuid,
        kind: &str,
        seq: i64,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Relationship {
        Relationship {
            id,
            investigation_id: uid(1),
            seq,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 1, 1),
            valid_from,
            valid_to,
        }
    }

    fn assertion(
        id: Uuid,
        entity_id: Uuid,
        key: &str,
        value: &str,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id,
            investigation_id: uid(1),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp(2024, 1, 1),
            superseded_at: None,
            superseded_by: None,
            valid_from,
            valid_to,
            admiralty: None,
        }
    }

    fn empty_data(entities: Vec<Entity>, relationships: Vec<Relationship>) -> InvestigationData {
        InvestigationData {
            investigation: investigation(),
            pages: Vec::new(),
            sources: Vec::new(),
            findings: Vec::new(),
            entities,
            relationships,
            notes: Vec::new(),
            artifacts: Vec::new(),
            timeline: Vec::new(),
            jobs: Vec::new(),
            agent_runs: Vec::new(),
            proposals: Vec::new(),
            page_entities: Vec::new(),
            resolutions: Vec::new(),
            events: Vec::new(),
            audit: Vec::new(),
            members: Vec::new(),
            property_assertions: Vec::new(),
            hypotheses: Vec::new(),
            hypothesis_evidence: Vec::new(),
            saved_views: Vec::new(),
            ontology_schema: None,
            watch_rules: Vec::new(),
            alerts: Vec::new(),
            resolution_rejections: Vec::new(),
        }
    }

    fn triangle_fixture() -> InvestigationData {
        let a = uid(10);
        let b = uid(20);
        let c = uid(30);
        empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a.example", 1, None),
                entity_with_id(b, EntityKind::Ip, "192.0.2.1", 2, None),
                entity_with_id(c, EntityKind::Asn, "AS1", 3, None),
            ],
            vec![
                edge_with_id(uid(100), a, b, "resolves_to", 1, None, None),
                edge_with_id(uid(101), b, c, "announced_by", 2, None, None),
                edge_with_id(uid(102), c, a, "hosts", 3, None, None),
            ],
        )
    }

    #[test]
    fn motifs_detect_triangle_star_and_shared_pivots() {
        let hub = uid(10);
        let s1 = uid(20);
        let s2 = uid(30);
        let s3 = uid(40);
        let left = uid(50);
        let right = uid(60);
        let p1 = uid(70);
        let p2 = uid(80);
        let data = empty_data(
            vec![
                entity_with_id(hub, EntityKind::Domain, "hub.example", 1, None),
                entity_with_id(s1, EntityKind::Ip, "192.0.2.1", 2, None),
                entity_with_id(s2, EntityKind::Ip, "192.0.2.2", 3, None),
                entity_with_id(s3, EntityKind::Ip, "192.0.2.3", 4, None),
                entity_with_id(left, EntityKind::Person, "alice", 5, None),
                entity_with_id(right, EntityKind::Person, "bob", 6, None),
                entity_with_id(p1, EntityKind::Ip, "198.51.100.1", 7, None),
                entity_with_id(p2, EntityKind::Asn, "AS64500", 8, None),
                // close triangle on hub-s1-s2
            ],
            vec![
                edge_with_id(uid(100), hub, s1, "resolves_to", 1, None, None),
                edge_with_id(uid(101), hub, s2, "resolves_to", 2, None, None),
                edge_with_id(uid(102), hub, s3, "resolves_to", 3, None, None),
                edge_with_id(uid(103), s1, s2, "related", 4, None, None),
                edge_with_id(uid(104), left, p1, "uses", 5, None, None),
                edge_with_id(uid(105), left, p2, "uses", 6, None, None),
                edge_with_id(uid(106), right, p1, "uses", 7, None, None),
                edge_with_id(uid(107), right, p2, "uses", 8, None, None),
            ],
        );
        let report = detect_motifs(
            &data,
            MotifsOptions {
                min_star_degree: 3,
                min_shared_pivots: 2,
                max_motifs: 50,
                max_marking: None,
            },
        )
        .expect("motifs");
        assert_eq!(report.triangles.len(), 1);
        assert_eq!(report.triangles[0].entity_ids, [hub, s1, s2]);
        assert_eq!(report.stars.len(), 1);
        assert_eq!(report.stars[0].hub_id, hub);
        assert_eq!(report.stars[0].degree, 3);
        assert!(!report.shared_pivots.is_empty());
        let person_pair = report
            .shared_pivots
            .iter()
            .find(|motif| motif.left_id == left && motif.right_id == right)
            .expect("person shared-pivot motif");
        assert_eq!(person_pair.shared_pivot_count, 2);
        // Infrastructure pivots that share the same two people are also a biclique.
        assert!(
            report
                .shared_pivots
                .iter()
                .any(|motif| motif.left_id == p1 && motif.right_id == p2)
        );
        let again = detect_motifs(&data, MotifsOptions::default()).expect("again");
        assert_eq!(
            serde_json::to_string(&report).expect("json"),
            serde_json::to_string(&again).expect("json")
        );
    }

    #[test]
    fn motifs_truncation_budget() {
        let mut entities = vec![entity_with_id(
            uid(1),
            EntityKind::Domain,
            "hub.example",
            1,
            None,
        )];
        let mut relationships = Vec::new();
        for index in 0..6u128 {
            let spoke = uid(100 + index);
            entities.push(entity_with_id(
                spoke,
                EntityKind::Ip,
                &format!("192.0.2.{index}"),
                (index as i64) + 2,
                None,
            ));
            relationships.push(edge_with_id(
                uid(200 + index),
                uid(1),
                spoke,
                "resolves_to",
                (index as i64) + 1,
                None,
                None,
            ));
        }
        let data = empty_data(entities, relationships);
        let report = detect_motifs(
            &data,
            MotifsOptions {
                min_star_degree: 2,
                min_shared_pivots: 2,
                max_motifs: 1,
                max_marking: None,
            },
        )
        .expect("motifs");
        assert!(report.truncated);
        assert!(report.stars.len() <= 1);
    }

    #[test]
    fn motifs_options_reject_out_of_range() {
        let err = MotifsOptions {
            min_star_degree: 1,
            ..MotifsOptions::default()
        }
        .validated()
        .expect_err("range");
        assert!(matches!(err, MotifError::InvalidOption(_)));
    }

    #[test]
    fn cycles_directed_and_undirected_canonicalize() {
        let data = triangle_fixture();
        let directed = detect_cycles(
            &data,
            CyclesOptions {
                directed: true,
                max_cycle_len: 5,
                max_cycles: 50,
                step_budget: DEFAULT_CYCLE_STEP_BUDGET,
                max_marking: None,
            },
        )
        .expect("directed");
        assert_eq!(directed.cycles.len(), 1);
        assert_eq!(directed.cycles[0].length, 3);
        assert!(directed.cycles[0].directed);
        let first = directed.cycles[0].entity_ids[0];
        assert_eq!(first, *directed.cycles[0].entity_ids.iter().min().unwrap());

        let undirected = detect_cycles(
            &data,
            CyclesOptions {
                directed: false,
                ..CyclesOptions::default()
            },
        )
        .expect("undirected");
        assert_eq!(undirected.cycles.len(), 1);
        assert!(!undirected.cycles[0].directed);
    }

    #[test]
    fn cycles_respect_length_and_count_bounds() {
        let a = uid(10);
        let b = uid(20);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a.example", 1, None),
                entity_with_id(b, EntityKind::Ip, "192.0.2.1", 2, None),
            ],
            vec![
                edge_with_id(uid(100), a, b, "resolves_to", 1, None, None),
                edge_with_id(uid(101), b, a, "reverse", 2, None, None),
            ],
        );
        let short = detect_cycles(
            &data,
            CyclesOptions {
                directed: true,
                max_cycle_len: 2,
                max_cycles: 50,
                step_budget: DEFAULT_CYCLE_STEP_BUDGET,
                max_marking: None,
            },
        )
        .expect("len2");
        assert_eq!(short.cycles.len(), 1);
        assert_eq!(short.cycles[0].length, 2);

        let capped = detect_cycles(
            &data,
            CyclesOptions {
                directed: true,
                max_cycle_len: 2,
                max_cycles: 1,
                step_budget: DEFAULT_CYCLE_STEP_BUDGET,
                max_marking: None,
            },
        )
        .expect("cap");
        assert_eq!(capped.cycles.len(), 1);
    }

    #[test]
    fn cycles_dense_graph_budget_safety() {
        let mut entities = Vec::new();
        let mut relationships = Vec::new();
        let n = 12u128;
        for index in 0..n {
            entities.push(entity_with_id(
                uid(10 + index),
                EntityKind::Ip,
                &format!("198.51.100.{index}"),
                index as i64 + 1,
                None,
            ));
        }
        let mut seq = 1i64;
        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                relationships.push(edge_with_id(
                    uid(1_000 + i * n + j),
                    uid(10 + i),
                    uid(10 + j),
                    "link",
                    seq,
                    None,
                    None,
                ));
                seq += 1;
            }
        }
        let data = empty_data(entities, relationships);
        let report = detect_cycles(
            &data,
            CyclesOptions {
                directed: true,
                max_cycle_len: 5,
                max_cycles: 5,
                step_budget: 200,
                max_marking: None,
            },
        )
        .expect("dense");
        assert!(report.truncated);
        assert!(report.cycles.len() <= 5);
    }

    #[test]
    fn ego_diff_detects_entity_relationship_and_assertion_changes() {
        let seed = uid(10);
        let early = uid(20);
        let late = uid(30);
        let mut data = empty_data(
            vec![
                entity_with_id(seed, EntityKind::Domain, "seed.example", 1, None),
                entity_with_id(early, EntityKind::Ip, "192.0.2.1", 2, None),
                entity_with_id(late, EntityKind::Ip, "192.0.2.2", 3, None),
            ],
            vec![
                edge_with_id(
                    uid(100),
                    seed,
                    early,
                    "resolves_to",
                    1,
                    Some(stamp(2024, 1, 1)),
                    Some(stamp(2024, 3, 31)),
                ),
                edge_with_id(
                    uid(101),
                    seed,
                    late,
                    "resolves_to",
                    2,
                    Some(stamp(2024, 4, 1)),
                    None,
                ),
            ],
        );
        data.property_assertions = vec![
            assertion(
                uid(200),
                seed,
                "registrar",
                "old-reg",
                Some(stamp(2024, 1, 1)),
                Some(stamp(2024, 3, 31)),
            ),
            assertion(
                uid(201),
                seed,
                "registrar",
                "new-reg",
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        let report = ego_diff(
            &data,
            EgoDiffOptions {
                entity_id: seed,
                from: stamp(2024, 2, 1),
                to: stamp(2024, 5, 1),
                depth: 1,
                axis: TemporalAxis::ValidTime,
                known_at: None,
                max_marking: None,
            },
        )
        .expect("ego diff");
        assert_eq!(report.removed_entities, vec![early]);
        assert_eq!(report.added_entities, vec![late]);
        assert_eq!(report.removed_relationships, vec![uid(100)]);
        assert_eq!(report.added_relationships, vec![uid(101)]);
        assert_eq!(report.changed_assertions.len(), 1);
        assert_eq!(report.changed_assertions[0].property_key, "registrar");
        assert_eq!(
            report.changed_assertions[0].before_values,
            vec!["old-reg".to_string()]
        );
        assert_eq!(
            report.changed_assertions[0].after_values,
            vec!["new-reg".to_string()]
        );
        assert_eq!(report.counts.added_entities, 1);
        assert_eq!(report.counts.removed_entities, 1);
    }

    #[test]
    fn ego_diff_rejects_inverted_range_and_bad_depth() {
        let seed = uid(10);
        let data = empty_data(
            vec![entity_with_id(
                seed,
                EntityKind::Domain,
                "seed.example",
                1,
                None,
            )],
            Vec::new(),
        );
        let err = ego_diff(
            &data,
            EgoDiffOptions {
                entity_id: seed,
                from: stamp(2024, 6, 1),
                to: stamp(2024, 1, 1),
                depth: 2,
                axis: TemporalAxis::ValidTime,
                known_at: None,
                max_marking: None,
            },
        )
        .expect_err("inverted");
        assert!(matches!(err, MotifError::InvalidRange(_)));
        let err = EgoDiffOptions {
            entity_id: seed,
            from: stamp(2024, 1, 1),
            to: stamp(2024, 2, 1),
            depth: 0,
            axis: TemporalAxis::ValidTime,
            known_at: None,
            max_marking: None,
        }
        .validated()
        .expect_err("depth");
        assert!(matches!(err, MotifError::InvalidOption(_)));
    }

    #[test]
    fn marking_ceiling_excludes_above_ceiling_from_motifs_cycles_and_ego() {
        let clear = uid(10);
        let red = uid(20);
        let other = uid(30);
        let data = empty_data(
            vec![
                entity_with_id(clear, EntityKind::Domain, "clear.example", 1, None),
                entity_with_id(red, EntityKind::Ip, "192.0.2.9", 2, Some(Marking::TlpRed)),
                entity_with_id(other, EntityKind::Asn, "AS1", 3, None),
            ],
            vec![
                edge_with_id(uid(100), clear, red, "resolves_to", 1, None, None),
                edge_with_id(uid(101), red, other, "announced_by", 2, None, None),
                edge_with_id(uid(102), other, clear, "hosts", 3, None, None),
            ],
        );
        let motifs = detect_motifs(
            &data,
            MotifsOptions {
                max_marking: Some(Marking::TlpGreen),
                ..MotifsOptions::default()
            },
        )
        .expect("motifs");
        assert!(motifs.triangles.is_empty());
        let cycles = detect_cycles(
            &data,
            CyclesOptions {
                directed: true,
                max_marking: Some(Marking::TlpGreen),
                ..CyclesOptions::default()
            },
        )
        .expect("cycles");
        assert!(cycles.cycles.is_empty());
        let ego = ego_diff(
            &data,
            EgoDiffOptions {
                entity_id: clear,
                from: stamp(2024, 1, 1),
                to: stamp(2024, 12, 1),
                depth: 2,
                axis: TemporalAxis::ValidTime,
                known_at: None,
                max_marking: Some(Marking::TlpGreen),
            },
        )
        .expect("ego");
        assert!(!ego.added_entities.contains(&red));
        assert!(!ego.removed_entities.contains(&red));
        // clear ↔ other remains after redaction; red is gone.
        assert_eq!(ego.retained_entity_count, 2);
        assert!(!ego.added_relationships.contains(&uid(100)));
        assert!(!ego.removed_relationships.contains(&uid(100)));
    }
}
