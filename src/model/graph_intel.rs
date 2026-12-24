//! Graph intelligence over an investigation snapshot: shortest paths, common neighbors,
//! connected components, bridges, articulation points, centrality, and communities.
//!
//! Pure domain logic: walks [`InvestigationData`], never touches SQLite, and never mutates
//! provenance or ontology records. Output ordering is deterministic.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance};
use super::workspace::InvestigationData;

/// Default hop ceiling for shortest-path search.
pub const DEFAULT_MAX_HOPS: usize = 8;
/// Default number of equal-length shortest paths to return.
pub const DEFAULT_MAX_PATHS: usize = 3;
/// Hard ceiling for [`DEFAULT_MAX_PATHS`] (and CLI/API `--max-paths`).
pub const MAX_PATHS_LIMIT: usize = 10;
/// Maximum hubs listed per connected component.
pub const MAX_COMPONENT_HUBS: usize = 5;
/// Default PageRank damping factor.
pub const DEFAULT_PAGERANK_DAMPING: f64 = 0.85;
/// Default PageRank power-iteration ceiling.
pub const DEFAULT_PAGERANK_MAX_ITERATIONS: usize = 100;
/// Default PageRank convergence tolerance.
pub const DEFAULT_PAGERANK_TOLERANCE: f64 = 1e-9;
/// Default Label Propagation iteration ceiling.
pub const DEFAULT_COMMUNITY_MAX_ITERATIONS: usize = 100;
/// Absolute tolerance for PageRank mass conservation checks.
pub const PAGERANK_SUM_TOLERANCE: f64 = 1e-6;

/// Whether path search follows relationship direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathDirection {
    /// Traverse each relationship in either direction (default).
    #[default]
    Undirected,
    /// Traverse only from `from_id` toward `to_id` along the stored edge direction.
    Directed,
}

impl PathDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Undirected => "undirected",
            Self::Directed => "directed",
        }
    }
}

/// Why a graph-intelligence query could not run.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphIntelError {
    /// `from_id`, `to_id`, `left_id`, or `right_id` is not present (after canonical remap).
    UnknownEntity(Uuid),
    /// PageRank damping was outside the open interval `(0.0, 1.0)`.
    InvalidDamping(f64),
}

impl std::fmt::Display for GraphIntelError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownEntity(id) => write!(formatter, "unknown entity {id}"),
            Self::InvalidDamping(value) => {
                write!(
                    formatter,
                    "PageRank damping must be in (0.0, 1.0); got {value}"
                )
            }
        }
    }
}

impl std::error::Error for GraphIntelError {}

/// One hop along a [`GraphPath`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathStep {
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub relationship_id: Uuid,
    pub relationship_kind: String,
    pub confidence: Confidence,
    pub provenance: Provenance,
    /// True when this hop walked against the stored relationship direction (undirected mode).
    pub reversed: bool,
}

/// One shortest simple path between two entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphPath {
    pub hops: usize,
    pub entity_ids: Vec<Uuid>,
    pub steps: Vec<PathStep>,
}

/// Result of [`shortest_paths`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShortestPathsReport {
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub direction: PathDirection,
    pub max_hops: usize,
    pub paths: Vec<GraphPath>,
}

/// One shared neighbor between two entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommonNeighbor {
    pub entity_id: Uuid,
    pub kind: String,
    pub value: String,
    pub degree: usize,
    pub left_relationship_kinds: Vec<String>,
    pub right_relationship_kinds: Vec<String>,
}

/// Result of [`common_neighbors`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommonNeighborsReport {
    pub left_id: Uuid,
    pub right_id: Uuid,
    pub jaccard_similarity: f64,
    pub adamic_adar: f64,
    pub neighbors: Vec<CommonNeighbor>,
}

/// A high-degree node inside a connected component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubSummary {
    pub entity_id: Uuid,
    pub kind: String,
    pub value: String,
    pub degree: usize,
}

/// One weakly connected component.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentSummary {
    pub index: usize,
    pub size: usize,
    pub edge_count: usize,
    pub density: f64,
    pub entity_ids: Vec<Uuid>,
    pub top_hubs: Vec<HubSummary>,
}

/// Result of [`connected_components`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentsReport {
    pub total_components: usize,
    pub isolated_count: usize,
    pub components: Vec<ComponentSummary>,
}

/// A bridge edge: removing it increases the number of weakly connected components.
///
/// `split_sizes` is `(size of the component containing from_id after the cut,
/// size of the component containing to_id after the cut)`. The two sizes sum to the
/// size of the original component. Parallel relationships between the same undirected
/// pair are never bridges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeEdge {
    pub relationship_id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub relationship_kind: String,
    pub split_sizes: (usize, usize),
}

/// An articulation point: removing it splits its component into `components_created` pieces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticulationPoint {
    pub entity_id: Uuid,
    pub kind: String,
    pub value: String,
    pub degree: usize,
    pub components_created: usize,
}

/// Result of [`find_bridges_and_articulations`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgesReport {
    pub bridges: Vec<BridgeEdge>,
    pub articulation_points: Vec<ArticulationPoint>,
}

/// Tunables for [`pagerank`] / [`centrality_report`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRankParams {
    pub damping: f64,
    pub max_iterations: usize,
    pub tolerance: f64,
    pub directed: bool,
}

impl Default for PageRankParams {
    fn default() -> Self {
        Self {
            damping: DEFAULT_PAGERANK_DAMPING,
            max_iterations: DEFAULT_PAGERANK_MAX_ITERATIONS,
            tolerance: DEFAULT_PAGERANK_TOLERANCE,
            directed: false,
        }
    }
}

/// Result of [`pagerank`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRankReport {
    /// Per-entity ranks; iteration order is sorted by `entity_id`.
    pub ranks: BTreeMap<Uuid, f64>,
    pub iterations: usize,
    pub converged: bool,
}

/// Per-entity centrality bundle used by [`centrality_report`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityCentrality {
    pub entity_id: Uuid,
    pub kind: String,
    pub value: String,
    pub degree: usize,
    pub pagerank: f64,
    pub betweenness: f64,
    pub core_number: usize,
}

/// Combined centrality metrics for an investigation snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CentralityReport {
    pub entities: Vec<EntityCentrality>,
    pub entity_count: usize,
    pub edge_count: usize,
    pub max_core: usize,
    pub iterations: usize,
    pub converged: bool,
}

/// Sort key for [`centrality_report`] (descending metric, then `entity_id` ascending).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CentralitySort {
    #[default]
    PageRank,
    Betweenness,
    Degree,
    CoreNumber,
}

/// Result of [`k_core_decomposition`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KCoreReport {
    pub core_numbers: BTreeMap<Uuid, usize>,
    pub max_core: usize,
}

/// One community from [`detect_communities`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Community {
    pub id: usize,
    pub members: Vec<Uuid>,
    pub internal_edges: usize,
    pub external_edges: usize,
    pub conductance: f64,
}

/// Result of [`detect_communities`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommunityReport {
    pub communities: Vec<Community>,
    pub modularity: f64,
    pub entity_count: usize,
    pub edge_count: usize,
    pub converged: bool,
}

/// Shortest simple paths between `from_id` and `to_id`.
///
/// Returns exact shortest hop length only. When several paths share that length, they are
/// ordered by entity-id sequence then relationship-id sequence, and truncated to
/// `max_paths` (clamped to `1..=10`). Unknown endpoints are an error. Disconnected pairs
/// yield `paths: []`. `from_id == to_id` yields a single zero-hop path.
pub fn shortest_paths(
    data: &InvestigationData,
    from_id: Uuid,
    to_id: Uuid,
    direction: PathDirection,
    max_hops: Option<usize>,
    max_paths: usize,
) -> Result<ShortestPathsReport, GraphIntelError> {
    let from_id = require_canonical(data, from_id)?;
    let to_id = require_canonical(data, to_id)?;
    let max_hops = max_hops.unwrap_or(DEFAULT_MAX_HOPS);
    let max_paths = max_paths.clamp(1, MAX_PATHS_LIMIT);
    if from_id == to_id {
        return Ok(ShortestPathsReport {
            from_id,
            to_id,
            direction,
            max_hops,
            paths: vec![GraphPath {
                hops: 0,
                entity_ids: vec![from_id],
                steps: Vec::new(),
            }],
        });
    }
    let adjacency = build_directed_adjacency(data, direction);
    // Reverse BFS from `to` yields distance-to-target. Directed mode walks reversed
    // edges; undirected mode uses the same bidirectional adjacency.
    let dist_to = distances_to_target(&adjacency, to_id, max_hops);
    let Some(&distance) = dist_to.get(&from_id) else {
        return Ok(ShortestPathsReport {
            from_id,
            to_id,
            direction,
            max_hops,
            paths: Vec::new(),
        });
    };
    let paths = enumerate_shortest_paths(&adjacency, from_id, to_id, distance, &dist_to, max_paths);
    Ok(ShortestPathsReport {
        from_id,
        to_id,
        direction,
        max_hops,
        paths,
    })
}

/// Shared undirected neighbors of `left_id` and `right_id`, with Jaccard and Adamic–Adar.
///
/// Neighbors are sorted by `(degree asc, entity_id asc)`. Relationship kind lists on each
/// neighbor are sorted and deduplicated. Unknown endpoints are an error.
pub fn common_neighbors(
    data: &InvestigationData,
    left_id: Uuid,
    right_id: Uuid,
) -> Result<CommonNeighborsReport, GraphIntelError> {
    let left_id = require_canonical(data, left_id)?;
    let right_id = require_canonical(data, right_id)?;
    let undirected = build_undirected_multi(data);
    let left_neighbors = neighbor_set(&undirected, left_id);
    let right_neighbors = neighbor_set(&undirected, right_id);
    let mut shared: Vec<Uuid> = left_neighbors
        .intersection(&right_neighbors)
        .copied()
        .filter(|id| *id != left_id && *id != right_id)
        .collect();
    shared.sort();
    let union_size = left_neighbors.union(&right_neighbors).count();
    let jaccard_similarity = if union_size == 0 {
        0.0
    } else {
        shared.len() as f64 / union_size as f64
    };
    let degrees = undirected_degrees(&undirected);
    let mut adamic_adar = 0.0;
    let mut neighbors = Vec::with_capacity(shared.len());
    for entity_id in shared {
        let degree = *degrees.get(&entity_id).unwrap_or(&0);
        if degree >= 2 {
            adamic_adar += 1.0 / (degree as f64).ln();
        }
        let Some(entity) = data.entities.iter().find(|entity| entity.id == entity_id) else {
            continue;
        };
        neighbors.push(CommonNeighbor {
            entity_id,
            kind: entity.kind.as_str().to_string(),
            value: entity.value.clone(),
            degree,
            left_relationship_kinds: edge_kinds_between(&undirected, left_id, entity_id),
            right_relationship_kinds: edge_kinds_between(&undirected, right_id, entity_id),
        });
    }
    neighbors.sort_by(|left, right| {
        left.degree
            .cmp(&right.degree)
            .then(left.entity_id.cmp(&right.entity_id))
    });
    Ok(CommonNeighborsReport {
        left_id,
        right_id,
        jaccard_similarity,
        adamic_adar,
        neighbors,
    })
}

/// Weakly connected components over visible (non-absorbed) entities.
///
/// Components are sorted by `(size desc, entity_ids[0] asc)`. Isolated nodes are components
/// of size 1. Density is `2 * edge_count / (size * (size - 1))` for `size >= 2`, else `0`.
pub fn connected_components(data: &InvestigationData) -> ComponentsReport {
    let undirected = build_undirected_multi(data);
    let nodes = visible_entity_ids(data);
    let degrees = undirected_degrees(&undirected);
    let mut remaining: HashSet<Uuid> = nodes.iter().copied().collect();
    let mut components = Vec::new();
    let mut sorted_seeds = nodes;
    sorted_seeds.sort();
    for seed in sorted_seeds {
        if !remaining.remove(&seed) {
            continue;
        }
        let mut stack = vec![seed];
        let mut members = vec![seed];
        while let Some(node) = stack.pop() {
            let Some(edges) = undirected.get(&node) else {
                continue;
            };
            for edge in edges {
                if remaining.remove(&edge.neighbor) {
                    members.push(edge.neighbor);
                    stack.push(edge.neighbor);
                }
            }
        }
        members.sort();
        let member_set: HashSet<Uuid> = members.iter().copied().collect();
        let edge_count = count_undirected_edges_in(&undirected, &member_set);
        let size = members.len();
        let density = if size < 2 {
            0.0
        } else {
            (2.0 * edge_count as f64) / (size as f64 * (size as f64 - 1.0))
        };
        let mut hubs: Vec<HubSummary> = members
            .iter()
            .filter_map(|id| {
                let entity = data.entities.iter().find(|entity| entity.id == *id)?;
                Some(HubSummary {
                    entity_id: *id,
                    kind: entity.kind.as_str().to_string(),
                    value: entity.value.clone(),
                    degree: *degrees.get(id).unwrap_or(&0),
                })
            })
            .collect();
        hubs.sort_by(|left, right| {
            right
                .degree
                .cmp(&left.degree)
                .then(left.entity_id.cmp(&right.entity_id))
        });
        hubs.truncate(MAX_COMPONENT_HUBS);
        components.push(ComponentSummary {
            index: 0,
            size,
            edge_count,
            density,
            entity_ids: members,
            top_hubs: hubs,
        });
    }
    components.sort_by(|left, right| {
        right.size.cmp(&left.size).then_with(|| {
            let left_first = left.entity_ids.first().copied().unwrap_or(Uuid::nil());
            let right_first = right.entity_ids.first().copied().unwrap_or(Uuid::nil());
            left_first.cmp(&right_first)
        })
    });
    for (index, component) in components.iter_mut().enumerate() {
        component.index = index;
    }
    let isolated_count = components
        .iter()
        .filter(|component| component.size == 1)
        .count();
    let total_components = components.len();
    ComponentsReport {
        total_components,
        isolated_count,
        components,
    }
}

/// Bridges and articulation points via iterative Tarjan over the undirected multigraph.
///
/// Parallel relationships on the same undirected pair are never bridges. Deep chains are
/// stack-safe (no recursive DFS). Bridges sort by `(min(split_sizes) desc, relationship_id
/// asc)`; articulation points by `(components_created desc, degree desc, entity_id asc)`.
pub fn find_bridges_and_articulations(data: &InvestigationData) -> BridgesReport {
    let undirected = build_undirected_multi(data);
    let nodes = visible_entity_ids(data);
    let degrees = undirected_degrees(&undirected);
    let pair_multiplicity = undirected_pair_counts(&undirected);
    let mut discovery: HashMap<Uuid, u32> = HashMap::new();
    let mut low: HashMap<Uuid, u32> = HashMap::new();
    let mut parent: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    let mut bridge_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();
    let mut articulations: HashMap<Uuid, usize> = HashMap::new();
    let mut timer: u32 = 0;
    let mut sorted_nodes = nodes.clone();
    sorted_nodes.sort();
    let mut maps = TarjanMaps {
        discovery: &mut discovery,
        low: &mut low,
        parent: &mut parent,
        bridge_pairs: &mut bridge_pairs,
        articulations: &mut articulations,
        timer: &mut timer,
    };
    for root in sorted_nodes {
        if maps.discovery.contains_key(&root) {
            continue;
        }
        iterative_tarjan(root, &undirected, &mut maps);
    }
    let mut bridges = Vec::new();
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if data.is_absorbed(from_id) || data.is_absorbed(to_id) {
            continue;
        }
        if !data.entities.iter().any(|entity| entity.id == from_id)
            || !data.entities.iter().any(|entity| entity.id == to_id)
        {
            continue;
        }
        let key = ordered_pair(from_id, to_id);
        if pair_multiplicity.get(&key).copied().unwrap_or(0) != 1 {
            continue;
        }
        if !bridge_pairs.contains(&key) {
            continue;
        }
        let split_sizes = bridge_split_sizes(&undirected, from_id, to_id);
        bridges.push(BridgeEdge {
            relationship_id: relationship.id,
            from_id,
            to_id,
            relationship_kind: relationship.kind.clone(),
            split_sizes,
        });
    }
    bridges.sort_by(|left, right| {
        let left_min = left.split_sizes.0.min(left.split_sizes.1);
        let right_min = right.split_sizes.0.min(right.split_sizes.1);
        right_min
            .cmp(&left_min)
            .then(left.relationship_id.cmp(&right.relationship_id))
    });
    let mut articulation_points = articulations
        .into_iter()
        .filter_map(|(entity_id, components_created)| {
            if components_created < 2 {
                return None;
            }
            let entity = data.entities.iter().find(|entity| entity.id == entity_id)?;
            Some(ArticulationPoint {
                entity_id,
                kind: entity.kind.as_str().to_string(),
                value: entity.value.clone(),
                degree: *degrees.get(&entity_id).unwrap_or(&0),
                components_created,
            })
        })
        .collect::<Vec<_>>();
    articulation_points.sort_by(|left, right| {
        right
            .components_created
            .cmp(&left.components_created)
            .then(right.degree.cmp(&left.degree))
            .then(left.entity_id.cmp(&right.entity_id))
    });
    BridgesReport {
        bridges,
        articulation_points,
    }
}

/// PageRank via power iteration on the (optionally directed) simple graph.
///
/// Dangling-node mass is redistributed uniformly each iteration so ranks sum to `1.0`
/// (within [`PAGERANK_SUM_TOLERANCE`]) whenever `N > 0`. `damping` must be in `(0.0, 1.0)`.
pub fn pagerank(
    data: &InvestigationData,
    params: PageRankParams,
) -> Result<PageRankReport, GraphIntelError> {
    if !(params.damping > 0.0 && params.damping < 1.0) {
        return Err(GraphIntelError::InvalidDamping(params.damping));
    }
    let adjacency = if params.directed {
        build_directed_simple(data)
    } else {
        build_undirected_simple(data)
    };
    let nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    let node_count = nodes.len();
    if node_count == 0 {
        return Ok(PageRankReport {
            ranks: BTreeMap::new(),
            iterations: 0,
            converged: true,
        });
    }
    let n = node_count as f64;
    let teleport = (1.0 - params.damping) / n;
    let mut ranks: BTreeMap<Uuid, f64> = nodes.iter().map(|id| (*id, 1.0 / n)).collect();
    let mut converged = false;
    let mut iterations = 0usize;
    for iteration in 1..=params.max_iterations {
        iterations = iteration;
        let dangling_mass: f64 = nodes
            .iter()
            .filter(|id| adjacency.get(*id).map(|set| set.is_empty()).unwrap_or(true))
            .map(|id| ranks[id])
            .sum();
        let mut next: BTreeMap<Uuid, f64> = BTreeMap::new();
        for &node in &nodes {
            next.insert(node, teleport + params.damping * dangling_mass / n);
        }
        for (&source, neighbors) in &adjacency {
            let out_degree = neighbors.len();
            if out_degree == 0 {
                continue;
            }
            let share = params.damping * ranks[&source] / out_degree as f64;
            for &target in neighbors {
                *next.entry(target).or_insert(teleport) += share;
            }
        }
        let mut delta = 0.0;
        for &node in &nodes {
            delta += (next[&node] - ranks[&node]).abs();
        }
        ranks = next;
        if delta < params.tolerance {
            converged = true;
            break;
        }
    }
    debug_assert!(
        node_count == 0 || (ranks.values().sum::<f64>() - 1.0).abs() < PAGERANK_SUM_TOLERANCE
    );
    Ok(PageRankReport {
        ranks,
        iterations,
        converged,
    })
}

/// Exact unweighted Brandes betweenness on the undirected simple graph.
///
/// Raw accumulation is halved (each pair is counted from both directions). When
/// `normalized` is set and `N > 2`, scores are divided by `(N-1)(N-2)/2`.
pub fn betweenness_centrality(data: &InvestigationData, normalized: bool) -> BTreeMap<Uuid, f64> {
    let adjacency = build_undirected_simple(data);
    let nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    let node_count = nodes.len();
    let mut scores: BTreeMap<Uuid, f64> = nodes.iter().map(|id| (*id, 0.0)).collect();
    if node_count <= 1 {
        return scores;
    }
    for &source in &nodes {
        let mut stack: Vec<Uuid> = Vec::new();
        let mut predecessors: BTreeMap<Uuid, Vec<Uuid>> =
            nodes.iter().map(|id| (*id, Vec::new())).collect();
        let mut sigma: BTreeMap<Uuid, f64> = nodes.iter().map(|id| (*id, 0.0)).collect();
        let mut distance: BTreeMap<Uuid, i64> = nodes.iter().map(|id| (*id, -1)).collect();
        sigma.insert(source, 1.0);
        distance.insert(source, 0);
        let mut queue = VecDeque::new();
        queue.push_back(source);
        while let Some(node) = queue.pop_front() {
            stack.push(node);
            let node_distance = distance[&node];
            let Some(neighbors) = adjacency.get(&node) else {
                continue;
            };
            for &neighbor in neighbors {
                if distance[&neighbor] < 0 {
                    queue.push_back(neighbor);
                    distance.insert(neighbor, node_distance + 1);
                }
                if distance[&neighbor] == node_distance + 1 {
                    *sigma.get_mut(&neighbor).expect("sigma") += sigma[&node];
                    predecessors
                        .get_mut(&neighbor)
                        .expect("predecessors")
                        .push(node);
                }
            }
        }
        let mut dependency: BTreeMap<Uuid, f64> = nodes.iter().map(|id| (*id, 0.0)).collect();
        while let Some(node) = stack.pop() {
            for &predecessor in &predecessors[&node] {
                let contribution = (sigma[&predecessor] / sigma[&node]) * (1.0 + dependency[&node]);
                *dependency.get_mut(&predecessor).expect("dependency") += contribution;
            }
            if node != source {
                *scores.get_mut(&node).expect("score") += dependency[&node];
            }
        }
    }
    for score in scores.values_mut() {
        *score /= 2.0;
    }
    if normalized {
        let scale = if node_count > 2 {
            ((node_count - 1) * (node_count - 2)) as f64 / 2.0
        } else {
            0.0
        };
        if scale > 0.0 {
            for score in scores.values_mut() {
                *score /= scale;
            }
        }
    }
    scores
}

/// Exact Batagelj–Zaversnik k-core decomposition on the undirected simple graph.
pub fn k_core_decomposition(data: &InvestigationData) -> KCoreReport {
    let adjacency = build_undirected_simple(data);
    let nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    let node_count = nodes.len();
    if node_count == 0 {
        return KCoreReport {
            core_numbers: BTreeMap::new(),
            max_core: 0,
        };
    }
    let mut degree: BTreeMap<Uuid, usize> = BTreeMap::new();
    let mut max_degree = 0usize;
    for &node in &nodes {
        let value = adjacency.get(&node).map(|set| set.len()).unwrap_or(0);
        max_degree = max_degree.max(value);
        degree.insert(node, value);
    }
    let mut bins: Vec<Vec<Uuid>> = (0..=max_degree).map(|_| Vec::new()).collect();
    for &node in &nodes {
        bins[degree[&node]].push(node);
    }
    for bin in &mut bins {
        bin.sort();
    }
    let mut core_numbers: BTreeMap<Uuid, usize> = BTreeMap::new();
    let mut remaining: BTreeSet<Uuid> = nodes.iter().copied().collect();
    let mut current_bin = 0usize;
    while !remaining.is_empty() {
        while current_bin <= max_degree && bins[current_bin].is_empty() {
            current_bin += 1;
        }
        if current_bin > max_degree {
            break;
        }
        let node = bins[current_bin].remove(0);
        if !remaining.remove(&node) {
            continue;
        }
        core_numbers.insert(node, degree[&node]);
        let neighbors: Vec<Uuid> = adjacency
            .get(&node)
            .into_iter()
            .flatten()
            .copied()
            .filter(|neighbor| remaining.contains(neighbor))
            .collect();
        for neighbor in neighbors {
            let old_degree = degree[&neighbor];
            if old_degree > degree[&node] {
                bins[old_degree].retain(|candidate| *candidate != neighbor);
                let new_degree = old_degree - 1;
                degree.insert(neighbor, new_degree);
                let insert_at = bins[new_degree]
                    .binary_search(&neighbor)
                    .unwrap_or_else(|index| index);
                bins[new_degree].insert(insert_at, neighbor);
            }
        }
    }
    let max_core = core_numbers.values().copied().max().unwrap_or(0);
    KCoreReport {
        core_numbers,
        max_core,
    }
}

/// Combined degree / PageRank / betweenness / k-core report.
///
/// Entities are sorted by `sort` descending with `entity_id` ascending as the tie-break.
/// `top` truncates after sorting when set.
pub fn centrality_report(
    data: &InvestigationData,
    params: PageRankParams,
    sort: CentralitySort,
    top: Option<usize>,
) -> Result<CentralityReport, GraphIntelError> {
    let pagerank_report = pagerank(data, params)?;
    let betweenness = betweenness_centrality(data, true);
    let k_core = k_core_decomposition(data);
    let adjacency = build_undirected_simple(data);
    let edge_count = count_simple_undirected_edges(&adjacency);
    let mut entities: Vec<EntityCentrality> = adjacency
        .keys()
        .filter_map(|entity_id| {
            let entity = data
                .entities
                .iter()
                .find(|entity| entity.id == *entity_id)?;
            Some(EntityCentrality {
                entity_id: *entity_id,
                kind: entity.kind.as_str().to_string(),
                value: entity.value.clone(),
                degree: adjacency.get(entity_id).map(|set| set.len()).unwrap_or(0),
                pagerank: pagerank_report.ranks.get(entity_id).copied().unwrap_or(0.0),
                betweenness: betweenness.get(entity_id).copied().unwrap_or(0.0),
                core_number: k_core.core_numbers.get(entity_id).copied().unwrap_or(0),
            })
        })
        .collect();
    entities.sort_by(|left, right| {
        let metric = match sort {
            CentralitySort::PageRank => cmp_f64_desc(left.pagerank, right.pagerank),
            CentralitySort::Betweenness => cmp_f64_desc(left.betweenness, right.betweenness),
            CentralitySort::Degree => right.degree.cmp(&left.degree),
            CentralitySort::CoreNumber => right.core_number.cmp(&left.core_number),
        };
        metric.then(left.entity_id.cmp(&right.entity_id))
    });
    if let Some(top) = top {
        entities.truncate(top);
    }
    Ok(CentralityReport {
        entity_count: adjacency.len(),
        edge_count,
        max_core: k_core.max_core,
        iterations: pagerank_report.iterations,
        converged: pagerank_report.converged,
        entities,
    })
}

/// Deterministic Label Propagation communities on the undirected simple graph.
///
/// Nodes are visited in sorted `Uuid` order. Neighbor-label ties prefer the smallest label
/// id. Communities are renumbered `0..k` after sorting by `(size desc, smallest member asc)`.
pub fn detect_communities(
    data: &InvestigationData,
    max_iterations: Option<usize>,
) -> CommunityReport {
    let adjacency = build_undirected_simple(data);
    let nodes: Vec<Uuid> = adjacency.keys().copied().collect();
    let entity_count = nodes.len();
    let edge_count = count_simple_undirected_edges(&adjacency);
    if entity_count == 0 {
        return CommunityReport {
            communities: Vec::new(),
            modularity: 0.0,
            entity_count: 0,
            edge_count: 0,
            converged: true,
        };
    }
    let max_iterations = max_iterations.unwrap_or(DEFAULT_COMMUNITY_MAX_ITERATIONS);
    let mut labels: BTreeMap<Uuid, Uuid> = nodes.iter().map(|id| (*id, *id)).collect();
    let mut converged = false;
    for _ in 0..max_iterations {
        let mut next_labels = labels.clone();
        let mut changed = false;
        // Synchronous sweep in sorted Uuid order: every node reads the previous
        // iteration's labels, so bridge endpoints cannot race a whole clique across.
        for &node in &nodes {
            let Some(neighbors) = adjacency.get(&node) else {
                continue;
            };
            if neighbors.is_empty() {
                continue;
            }
            let mut frequencies: BTreeMap<Uuid, usize> = BTreeMap::new();
            for &neighbor in neighbors {
                let label = labels[&neighbor];
                *frequencies.entry(label).or_insert(0) += 1;
            }
            // Highest frequency wins; ties prefer the smallest label id.
            let Some((&best_label, _)) = frequencies
                .iter()
                .max_by_key(|(label, count)| (**count, std::cmp::Reverse(**label)))
            else {
                continue;
            };
            if labels[&node] != best_label {
                next_labels.insert(node, best_label);
                changed = true;
            }
        }
        labels = next_labels;
        if !changed {
            converged = true;
            break;
        }
    }
    let mut groups: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (&node, &label) in &labels {
        groups.entry(label).or_default().push(node);
    }
    let mut communities: Vec<Community> = groups
        .into_values()
        .map(|mut members| {
            members.sort();
            let member_set: BTreeSet<Uuid> = members.iter().copied().collect();
            let (internal_edges, external_edges) = community_edge_counts(&adjacency, &member_set);
            let conductance = if internal_edges == 0 && external_edges == 0 {
                0.0
            } else {
                external_edges as f64 / (2.0 * internal_edges as f64 + external_edges as f64)
            };
            Community {
                id: 0,
                members,
                internal_edges,
                external_edges,
                conductance,
            }
        })
        .collect();
    communities.sort_by(|left, right| {
        right.members.len().cmp(&left.members.len()).then_with(|| {
            let left_first = left.members.first().copied().unwrap_or(Uuid::nil());
            let right_first = right.members.first().copied().unwrap_or(Uuid::nil());
            left_first.cmp(&right_first)
        })
    });
    for (index, community) in communities.iter_mut().enumerate() {
        community.id = index;
    }
    let modularity = newman_girvan_modularity(&adjacency, &labels, edge_count);
    CommunityReport {
        communities,
        modularity,
        entity_count,
        edge_count,
        converged,
    }
}

#[derive(Clone, Debug)]
struct AdjEdge {
    relationship_id: Uuid,
    relationship_kind: String,
    confidence: Confidence,
    provenance: Provenance,
    neighbor: Uuid,
    /// True when walking this adjacency entry goes against the stored edge direction.
    reversed: bool,
}

fn require_canonical(data: &InvestigationData, id: Uuid) -> Result<Uuid, GraphIntelError> {
    let canonical = data.canonical_id(id);
    if data.entities.iter().any(|entity| entity.id == canonical) && !data.is_absorbed(canonical) {
        return Ok(canonical);
    }
    if data.entities.iter().any(|entity| entity.id == id) {
        // Absorbed seed: still resolve to the visible canonical when it exists.
        if data.entities.iter().any(|entity| entity.id == canonical) {
            return Ok(canonical);
        }
    }
    Err(GraphIntelError::UnknownEntity(id))
}

fn visible_entity_ids(data: &InvestigationData) -> Vec<Uuid> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity.id)
        .collect()
}

fn build_directed_adjacency(
    data: &InvestigationData,
    direction: PathDirection,
) -> HashMap<Uuid, Vec<AdjEdge>> {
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
            confidence: relationship.confidence,
            provenance: relationship.provenance,
            neighbor: to_id,
            reversed: false,
        });
        if direction == PathDirection::Undirected {
            adjacency.entry(to_id).or_default().push(AdjEdge {
                relationship_id: relationship.id,
                relationship_kind: relationship.kind.clone(),
                confidence: relationship.confidence,
                provenance: relationship.provenance,
                neighbor: from_id,
                reversed: true,
            });
        }
    }
    for edges in adjacency.values_mut() {
        edges.sort_by(|left, right| {
            left.neighbor
                .cmp(&right.neighbor)
                .then(left.relationship_id.cmp(&right.relationship_id))
        });
    }
    adjacency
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
            confidence: relationship.confidence,
            provenance: relationship.provenance,
            neighbor: to_id,
            reversed: false,
        });
        adjacency.entry(to_id).or_default().push(AdjEdge {
            relationship_id: relationship.id,
            relationship_kind: relationship.kind.clone(),
            confidence: relationship.confidence,
            provenance: relationship.provenance,
            neighbor: from_id,
            reversed: true,
        });
    }
    for edges in adjacency.values_mut() {
        edges.sort_by(|left, right| {
            left.neighbor
                .cmp(&right.neighbor)
                .then(left.relationship_id.cmp(&right.relationship_id))
        });
    }
    adjacency
}

/// Undirected simple adjacency: visible entities, no self-loops, parallel edges collapsed.
fn build_undirected_simple(data: &InvestigationData) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    let mut adjacency: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for id in visible_entity_ids(data) {
        adjacency.insert(id, BTreeSet::new());
    }
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if data.is_absorbed(from_id) || data.is_absorbed(to_id) {
            continue;
        }
        if !adjacency.contains_key(&from_id) || !adjacency.contains_key(&to_id) {
            continue;
        }
        adjacency.get_mut(&from_id).expect("from").insert(to_id);
        adjacency.get_mut(&to_id).expect("to").insert(from_id);
    }
    adjacency
}

/// Directed simple out-adjacency: visible entities, no self-loops, parallel edges collapsed.
fn build_directed_simple(data: &InvestigationData) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    let mut adjacency: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for id in visible_entity_ids(data) {
        adjacency.insert(id, BTreeSet::new());
    }
    for relationship in &data.relationships {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        if from_id == to_id {
            continue;
        }
        if data.is_absorbed(from_id) || data.is_absorbed(to_id) {
            continue;
        }
        if !adjacency.contains_key(&from_id) || !adjacency.contains_key(&to_id) {
            continue;
        }
        adjacency.get_mut(&from_id).expect("from").insert(to_id);
    }
    adjacency
}

fn count_simple_undirected_edges(adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>) -> usize {
    let mut count = 0usize;
    for (node, neighbors) in adjacency {
        for neighbor in neighbors {
            if node < neighbor {
                count += 1;
            }
        }
    }
    count
}

fn community_edge_counts(
    adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    members: &BTreeSet<Uuid>,
) -> (usize, usize) {
    let mut internal = 0usize;
    let mut external = 0usize;
    for node in members {
        let Some(neighbors) = adjacency.get(node) else {
            continue;
        };
        for neighbor in neighbors {
            if members.contains(neighbor) {
                if node < neighbor {
                    internal += 1;
                }
            } else {
                external += 1;
            }
        }
    }
    (internal, external)
}

fn newman_girvan_modularity(
    adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>,
    labels: &BTreeMap<Uuid, Uuid>,
    edge_count: usize,
) -> f64 {
    if edge_count == 0 {
        return 0.0;
    }
    let m = edge_count as f64;
    let mut communities: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (&node, &label) in labels {
        communities.entry(label).or_default().push(node);
    }
    let mut modularity = 0.0;
    for members in communities.values() {
        let member_set: BTreeSet<Uuid> = members.iter().copied().collect();
        let (internal_edges, _) = community_edge_counts(adjacency, &member_set);
        let degree_sum: usize = members
            .iter()
            .map(|id| adjacency.get(id).map(|set| set.len()).unwrap_or(0))
            .sum();
        let fraction_edges = internal_edges as f64 / m;
        let fraction_degree = degree_sum as f64 / (2.0 * m);
        modularity += fraction_edges - fraction_degree * fraction_degree;
    }
    modularity
}

fn cmp_f64_desc(left: f64, right: f64) -> std::cmp::Ordering {
    right
        .partial_cmp(&left)
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn entity_known(data: &InvestigationData, id: Uuid) -> bool {
    data.entities.iter().any(|entity| entity.id == id)
}

fn neighbor_set(adjacency: &HashMap<Uuid, Vec<AdjEdge>>, id: Uuid) -> HashSet<Uuid> {
    adjacency
        .get(&id)
        .map(|edges| edges.iter().map(|edge| edge.neighbor).collect())
        .unwrap_or_default()
}

fn undirected_degrees(adjacency: &HashMap<Uuid, Vec<AdjEdge>>) -> HashMap<Uuid, usize> {
    let mut degrees = HashMap::new();
    for (node, edges) in adjacency {
        let distinct: HashSet<Uuid> = edges.iter().map(|edge| edge.neighbor).collect();
        degrees.insert(*node, distinct.len());
    }
    degrees
}

fn edge_kinds_between(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    from: Uuid,
    to: Uuid,
) -> Vec<String> {
    let mut kinds: Vec<String> = adjacency
        .get(&from)
        .into_iter()
        .flatten()
        .filter(|edge| edge.neighbor == to)
        .map(|edge| edge.relationship_kind.clone())
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

fn count_undirected_edges_in(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    members: &HashSet<Uuid>,
) -> usize {
    let mut seen = HashSet::new();
    for node in members {
        let Some(edges) = adjacency.get(node) else {
            continue;
        };
        for edge in edges {
            if !members.contains(&edge.neighbor) {
                continue;
            }
            seen.insert(edge.relationship_id);
        }
    }
    seen.len()
}

fn undirected_pair_counts(adjacency: &HashMap<Uuid, Vec<AdjEdge>>) -> HashMap<(Uuid, Uuid), usize> {
    let mut counts = HashMap::new();
    let mut seen_relationships = HashSet::new();
    for (node, edges) in adjacency {
        for edge in edges {
            if !seen_relationships.insert(edge.relationship_id) {
                continue;
            }
            let key = ordered_pair(*node, edge.neighbor);
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
}

fn ordered_pair(left: Uuid, right: Uuid) -> (Uuid, Uuid) {
    if left <= right {
        (left, right)
    } else {
        (right, left)
    }
}

/// Distances from every reachable node to `to`, capped at `max_hops`.
///
/// Built by BFS from `to` over the reverse of `adjacency` (so directed graphs walk
/// against edge direction; undirected graphs see the same bidirectional neighborhood).
fn distances_to_target(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    to: Uuid,
    max_hops: usize,
) -> HashMap<Uuid, usize> {
    let mut reverse: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (node, edges) in adjacency {
        for edge in edges {
            reverse.entry(edge.neighbor).or_default().push(*node);
        }
    }
    for predecessors in reverse.values_mut() {
        predecessors.sort();
        predecessors.dedup();
    }
    let mut dist_to: HashMap<Uuid, usize> = HashMap::new();
    dist_to.insert(to, 0);
    let mut queue = VecDeque::new();
    queue.push_back(to);
    while let Some(node) = queue.pop_front() {
        let hops = *dist_to.get(&node).unwrap_or(&0);
        if hops >= max_hops {
            continue;
        }
        let Some(predecessors) = reverse.get(&node) else {
            continue;
        };
        for &predecessor in predecessors {
            if dist_to.contains_key(&predecessor) {
                continue;
            }
            dist_to.insert(predecessor, hops + 1);
            queue.push_back(predecessor);
        }
    }
    dist_to
}

struct PathSearchFrame {
    node: Uuid,
    steps: Vec<PathStep>,
    entity_ids: Vec<Uuid>,
}

fn enumerate_shortest_paths(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    from: Uuid,
    to: Uuid,
    target_hops: usize,
    dist_to: &HashMap<Uuid, usize>,
    max_paths: usize,
) -> Vec<GraphPath> {
    let mut paths = Vec::new();
    let mut stack = vec![PathSearchFrame {
        node: from,
        steps: Vec::new(),
        entity_ids: vec![from],
    }];
    while let Some(frame) = stack.pop() {
        if paths.len() >= max_paths {
            break;
        }
        if frame.steps.len() == target_hops {
            if frame.node == to {
                paths.push(GraphPath {
                    hops: target_hops,
                    entity_ids: frame.entity_ids,
                    steps: frame.steps,
                });
            }
            continue;
        }
        let Some(edges) = adjacency.get(&frame.node) else {
            continue;
        };
        let remaining_after = target_hops - frame.steps.len() - 1;
        // Push in reverse so lower (neighbor, relationship_id) expands first: DFS then
        // yields paths in lexicographical order and we can stop at max_paths.
        for edge in edges.iter().rev() {
            if dist_to.get(&edge.neighbor) != Some(&remaining_after) {
                continue;
            }
            let mut next_steps = frame.steps.clone();
            next_steps.push(PathStep {
                from_id: frame.node,
                to_id: edge.neighbor,
                relationship_id: edge.relationship_id,
                relationship_kind: edge.relationship_kind.clone(),
                confidence: edge.confidence,
                provenance: edge.provenance,
                reversed: edge.reversed,
            });
            let mut next_entities = frame.entity_ids.clone();
            next_entities.push(edge.neighbor);
            stack.push(PathSearchFrame {
                node: edge.neighbor,
                steps: next_steps,
                entity_ids: next_entities,
            });
        }
    }
    paths
}

/// Explicit DFS frame for iterative Tarjan (bridges + articulation points).
struct TarjanState {
    node: Uuid,
    parent: Option<Uuid>,
    next_neighbor: usize,
    /// DFS-tree children processed so far (root articulation test).
    tree_children: usize,
    /// Children `v` with `low[v] >= disc[u]` (non-root articulation pieces).
    artic_children: usize,
    /// Set when returning from a DFS-tree child that still needs low-link updates.
    pending_child: Option<Uuid>,
}

struct TarjanMaps<'a> {
    discovery: &'a mut HashMap<Uuid, u32>,
    low: &'a mut HashMap<Uuid, u32>,
    parent: &'a mut HashMap<Uuid, Option<Uuid>>,
    bridge_pairs: &'a mut HashSet<(Uuid, Uuid)>,
    articulations: &'a mut HashMap<Uuid, usize>,
    timer: &'a mut u32,
}

fn iterative_tarjan(
    root: Uuid,
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    maps: &mut TarjanMaps<'_>,
) {
    let mut stack = vec![TarjanState {
        node: root,
        parent: None,
        next_neighbor: 0,
        tree_children: 0,
        artic_children: 0,
        pending_child: None,
    }];
    while let Some(mut state) = stack.pop() {
        if let Some(child) = state.pending_child.take() {
            let child_low = *maps.low.get(&child).unwrap_or(&0);
            let node_disc = *maps.discovery.get(&state.node).unwrap_or(&0);
            let node_low = maps.low.entry(state.node).or_insert(u32::MAX);
            *node_low = (*node_low).min(child_low);
            if child_low > node_disc {
                maps.bridge_pairs.insert(ordered_pair(state.node, child));
            }
            if child_low >= node_disc {
                state.artic_children += 1;
            }
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = maps.discovery.entry(state.node) {
            *maps.timer += 1;
            entry.insert(*maps.timer);
            maps.low.insert(state.node, *maps.timer);
            maps.parent.insert(state.node, state.parent);
        }
        let neighbors = unique_neighbors(adjacency.get(&state.node).into_iter().flatten());
        if state.next_neighbor < neighbors.len() {
            let neighbor = neighbors[state.next_neighbor];
            state.next_neighbor += 1;
            if state.parent == Some(neighbor) {
                stack.push(state);
                continue;
            }
            if let Some(neighbor_disc) = maps.discovery.get(&neighbor).copied() {
                let node_low = maps.low.entry(state.node).or_insert(u32::MAX);
                *node_low = (*node_low).min(neighbor_disc);
                stack.push(state);
                continue;
            }
            state.tree_children += 1;
            state.pending_child = Some(neighbor);
            let child_state = TarjanState {
                node: neighbor,
                parent: Some(state.node),
                next_neighbor: 0,
                tree_children: 0,
                artic_children: 0,
                pending_child: None,
            };
            stack.push(state);
            stack.push(child_state);
            continue;
        }
        if state.parent.is_none() {
            if state.tree_children >= 2 {
                maps.articulations.insert(state.node, state.tree_children);
            }
        } else if state.artic_children >= 1 {
            // Parent side remains one piece, plus each disconnecting child subtree.
            maps.articulations
                .insert(state.node, state.artic_children + 1);
        }
    }
}

fn unique_neighbors<'a>(edges: impl Iterator<Item = &'a AdjEdge>) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    let mut neighbors = Vec::new();
    for edge in edges {
        if seen.insert(edge.neighbor) {
            neighbors.push(edge.neighbor);
        }
    }
    neighbors.sort();
    neighbors
}

fn bridge_split_sizes(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    from_id: Uuid,
    to_id: Uuid,
) -> (usize, usize) {
    let from_size = component_size_without_edge(adjacency, from_id, from_id, to_id);
    let to_size = component_size_without_edge(adjacency, to_id, from_id, to_id);
    (from_size, to_size)
}

fn component_size_without_edge(
    adjacency: &HashMap<Uuid, Vec<AdjEdge>>,
    start: Uuid,
    banned_a: Uuid,
    banned_b: Uuid,
) -> usize {
    let mut seen = HashSet::new();
    let mut stack = vec![start];
    seen.insert(start);
    while let Some(node) = stack.pop() {
        let Some(edges) = adjacency.get(&node) else {
            continue;
        };
        for edge in edges {
            let crosses_bridge = (node == banned_a && edge.neighbor == banned_b)
                || (node == banned_b && edge.neighbor == banned_a);
            if crosses_bridge {
                continue;
            }
            if seen.insert(edge.neighbor) {
                stack.push(edge.neighbor);
            }
        }
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, InvestigationData, Provenance,
        Relationship, now,
    };

    fn investigation() -> Investigation {
        Investigation {
            id: Uuid::new_v4(),
            name: "Graph intel".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn entity_with_id(
        id: Uuid,
        kind: EntityKind,
        value: &str,
        seq: i64,
        investigation_id: Uuid,
    ) -> Entity {
        Entity {
            id,
            investigation_id,
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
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
        investigation_id: Uuid,
    ) -> Relationship {
        Relationship {
            id,
            investigation_id,
            seq,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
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

    /// Deterministic UUIDs so path tie-breaking assertions stay stable.
    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn line_fixture() -> (InvestigationData, Uuid, Uuid, Uuid, Uuid) {
        let inv = uid(1);
        let a = uid(10);
        let b = uid(20);
        let c = uid(30);
        let d = uid(40);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a.example", 1, inv),
                entity_with_id(b, EntityKind::Ip, "192.0.2.1", 2, inv),
                entity_with_id(c, EntityKind::Asn, "AS1", 3, inv),
                entity_with_id(d, EntityKind::Hostname, "ns.example", 4, inv),
            ],
            vec![
                edge_with_id(uid(100), a, b, "resolves_to", 1, inv),
                edge_with_id(uid(101), b, c, "announced_by", 2, inv),
                edge_with_id(uid(102), a, d, "uses_nameserver", 3, inv),
            ],
        );
        (data, a, b, c, d)
    }

    #[test]
    fn shortest_path_undirected_self_and_unknown() {
        let (data, a, _, _, _) = line_fixture();
        let self_path =
            shortest_paths(&data, a, a, PathDirection::Undirected, None, 3).expect("self path");
        assert_eq!(self_path.paths.len(), 1);
        assert_eq!(self_path.paths[0].hops, 0);
        assert_eq!(self_path.paths[0].entity_ids, vec![a]);
        assert!(self_path.paths[0].steps.is_empty());
        let missing = uid(999);
        let err = shortest_paths(&data, a, missing, PathDirection::Undirected, None, 3)
            .expect_err("unknown");
        assert_eq!(err, GraphIntelError::UnknownEntity(missing));
    }

    #[test]
    fn shortest_path_undirected_reversed_and_unreachable() {
        let (data, a, b, c, _) = line_fixture();
        let report =
            shortest_paths(&data, c, a, PathDirection::Undirected, None, 3).expect("path c->a");
        assert_eq!(report.paths.len(), 1);
        assert_eq!(report.paths[0].hops, 2);
        assert_eq!(report.paths[0].entity_ids, vec![c, b, a]);
        assert!(report.paths[0].steps.iter().all(|step| step.reversed));
        let isolated = uid(50);
        let mut data = data;
        data.entities.push(entity_with_id(
            isolated,
            EntityKind::Person,
            "alone",
            5,
            uid(1),
        ));
        let unreachable =
            shortest_paths(&data, a, isolated, PathDirection::Undirected, None, 3).expect("ok");
        assert!(unreachable.paths.is_empty());
    }

    #[test]
    fn shortest_path_directed_respects_direction_and_max_hops() {
        let (data, a, b, c, _) = line_fixture();
        let forward =
            shortest_paths(&data, a, c, PathDirection::Directed, None, 3).expect("forward");
        assert_eq!(forward.paths.len(), 1);
        assert_eq!(forward.paths[0].hops, 2);
        assert!(forward.paths[0].steps.iter().all(|step| !step.reversed));
        let backward =
            shortest_paths(&data, c, a, PathDirection::Directed, None, 3).expect("backward");
        assert!(backward.paths.is_empty());
        let capped =
            shortest_paths(&data, a, c, PathDirection::Undirected, Some(1), 3).expect("capped");
        assert!(capped.paths.is_empty());
        let via_b = shortest_paths(&data, a, b, PathDirection::Undirected, Some(1), 3).expect("1");
        assert_eq!(via_b.paths[0].hops, 1);
    }

    #[test]
    fn shortest_path_tie_break_and_parallel_edges() {
        let inv = uid(2);
        let a = uid(10);
        let b = uid(11);
        let c = uid(12);
        let mid_low = uid(5);
        let mid_high = uid(15);
        // Two equal-length paths a→mid→c; lower mid UUID wins first.
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b", 2, inv),
                entity_with_id(c, EntityKind::Domain, "c", 3, inv),
                entity_with_id(mid_low, EntityKind::Ip, "low", 4, inv),
                entity_with_id(mid_high, EntityKind::Ip, "high", 5, inv),
            ],
            vec![
                edge_with_id(uid(200), a, mid_high, "resolves_to", 1, inv),
                edge_with_id(uid(201), mid_high, c, "resolves_to", 2, inv),
                edge_with_id(uid(202), a, mid_low, "resolves_to", 3, inv),
                edge_with_id(uid(203), mid_low, c, "resolves_to", 4, inv),
                edge_with_id(uid(204), a, b, "mentions", 5, inv),
                edge_with_id(uid(205), a, b, "links_to", 6, inv),
            ],
        );
        let report =
            shortest_paths(&data, a, c, PathDirection::Undirected, None, 10).expect("ties");
        assert_eq!(report.paths.len(), 2);
        assert_eq!(report.paths[0].entity_ids, vec![a, mid_low, c]);
        assert_eq!(report.paths[1].entity_ids, vec![a, mid_high, c]);
        let parallel =
            shortest_paths(&data, a, b, PathDirection::Undirected, None, 10).expect("parallel");
        assert_eq!(parallel.paths.len(), 2);
        assert_eq!(parallel.paths[0].hops, 1);
        assert!(
            parallel.paths[0].steps[0].relationship_id < parallel.paths[1].steps[0].relationship_id
        );
    }

    #[test]
    fn common_neighbors_metrics_and_empty_overlap() {
        let inv = uid(3);
        let left = uid(1);
        let right = uid(2);
        let shared_low = uid(3);
        let shared_high = uid(4);
        let only_left = uid(5);
        let data = empty_data(
            vec![
                entity_with_id(left, EntityKind::Domain, "left", 1, inv),
                entity_with_id(right, EntityKind::Domain, "right", 2, inv),
                entity_with_id(shared_low, EntityKind::Ip, "shared-low", 3, inv),
                entity_with_id(shared_high, EntityKind::Ip, "shared-high", 4, inv),
                entity_with_id(only_left, EntityKind::Hostname, "solo", 5, inv),
            ],
            vec![
                edge_with_id(uid(300), left, shared_low, "resolves_to", 1, inv),
                edge_with_id(uid(301), right, shared_low, "resolves_to", 2, inv),
                edge_with_id(uid(302), left, shared_high, "mentions", 3, inv),
                edge_with_id(uid(303), right, shared_high, "links_to", 4, inv),
                edge_with_id(uid(304), left, only_left, "uses_nameserver", 5, inv),
                // Raise shared_high degree to 3 (left, right, only_left).
                edge_with_id(uid(305), only_left, shared_high, "resolves_to", 6, inv),
            ],
        );
        let report = common_neighbors(&data, left, right).expect("common");
        assert_eq!(report.neighbors.len(), 2);
        assert_eq!(report.neighbors[0].entity_id, shared_low);
        assert_eq!(report.neighbors[0].degree, 2);
        assert_eq!(report.neighbors[1].entity_id, shared_high);
        assert_eq!(report.neighbors[1].degree, 3);
        // left neighbors: shared_low, shared_high, only_left (3)
        // right neighbors: shared_low, shared_high (2)
        // union 3, intersection 2 → 2/3
        assert!((report.jaccard_similarity - 2.0 / 3.0).abs() < 1e-12);
        let expected_aa = 1.0 / 2f64.ln() + 1.0 / 3f64.ln();
        assert!((report.adamic_adar - expected_aa).abs() < 1e-12);
        let isolated = uid(9);
        let mut data = data;
        data.entities
            .push(entity_with_id(isolated, EntityKind::Person, "x", 9, inv));
        let none = common_neighbors(&data, left, isolated).expect("no overlap");
        assert!(none.neighbors.is_empty());
        assert_eq!(none.jaccard_similarity, 0.0);
        assert_eq!(none.adamic_adar, 0.0);
    }

    #[test]
    fn connected_components_clusters_isolates_and_density() {
        let inv = uid(4);
        let a = uid(1);
        let b = uid(2);
        let c = uid(3);
        let d = uid(4);
        let e = uid(5);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Ip, "b", 2, inv),
                entity_with_id(c, EntityKind::Asn, "c", 3, inv),
                entity_with_id(d, EntityKind::Hostname, "d", 4, inv),
                entity_with_id(e, EntityKind::Person, "e", 5, inv),
            ],
            vec![
                edge_with_id(uid(400), a, b, "resolves_to", 1, inv),
                edge_with_id(uid(401), b, c, "announced_by", 2, inv),
                edge_with_id(uid(402), a, c, "mentions", 3, inv),
                edge_with_id(uid(403), d, d, "alias_of", 4, inv), // self-loop ignored
            ],
        );
        let report = connected_components(&data);
        assert_eq!(report.total_components, 3);
        assert_eq!(report.isolated_count, 2);
        assert_eq!(report.components[0].size, 3);
        assert_eq!(report.components[0].edge_count, 3);
        assert!((report.components[0].density - 1.0).abs() < 1e-12);
        assert_eq!(report.components[0].entity_ids, vec![a, b, c]);
        assert_eq!(report.components[1].size, 1);
        assert_eq!(report.components[2].size, 1);
    }

    #[test]
    fn bridges_cycle_has_none() {
        let inv = uid(5);
        let a = uid(1);
        let b = uid(2);
        let c = uid(3);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Ip, "b", 2, inv),
                entity_with_id(c, EntityKind::Asn, "c", 3, inv),
            ],
            vec![
                edge_with_id(uid(500), a, b, "resolves_to", 1, inv),
                edge_with_id(uid(501), b, c, "announced_by", 2, inv),
                edge_with_id(uid(502), c, a, "mentions", 3, inv),
            ],
        );
        let report = find_bridges_and_articulations(&data);
        assert!(report.bridges.is_empty());
        assert!(report.articulation_points.is_empty());
    }

    #[test]
    fn bridges_barbell_and_parallel_edges() {
        let inv = uid(6);
        // Two triangles connected by a single bridge: (1-2-3) --bridge-- (4-5-6)
        let n1 = uid(1);
        let n2 = uid(2);
        let n3 = uid(3);
        let n4 = uid(4);
        let n5 = uid(5);
        let n6 = uid(6);
        let bridge_id = uid(600);
        let data = empty_data(
            vec![
                entity_with_id(n1, EntityKind::Domain, "1", 1, inv),
                entity_with_id(n2, EntityKind::Domain, "2", 2, inv),
                entity_with_id(n3, EntityKind::Domain, "3", 3, inv),
                entity_with_id(n4, EntityKind::Domain, "4", 4, inv),
                entity_with_id(n5, EntityKind::Domain, "5", 5, inv),
                entity_with_id(n6, EntityKind::Domain, "6", 6, inv),
            ],
            vec![
                edge_with_id(uid(601), n1, n2, "links_to", 1, inv),
                edge_with_id(uid(602), n2, n3, "links_to", 2, inv),
                edge_with_id(uid(603), n3, n1, "links_to", 3, inv),
                edge_with_id(bridge_id, n3, n4, "resolves_to", 4, inv),
                edge_with_id(uid(604), n4, n5, "links_to", 5, inv),
                edge_with_id(uid(605), n5, n6, "links_to", 6, inv),
                edge_with_id(uid(606), n6, n4, "links_to", 7, inv),
            ],
        );
        let report = find_bridges_and_articulations(&data);
        assert_eq!(report.bridges.len(), 1);
        assert_eq!(report.bridges[0].relationship_id, bridge_id);
        assert_eq!(report.bridges[0].split_sizes, (3, 3));
        assert_eq!(report.articulation_points.len(), 2);
        let artic_ids: Vec<Uuid> = report
            .articulation_points
            .iter()
            .map(|point| point.entity_id)
            .collect();
        assert!(artic_ids.contains(&n3));
        assert!(artic_ids.contains(&n4));
        for point in &report.articulation_points {
            assert_eq!(point.components_created, 2);
        }

        // Parallel edges on the bridge pair: neither is a bridge.
        let mut parallel = data.clone();
        parallel
            .relationships
            .push(edge_with_id(uid(607), n3, n4, "mentions", 8, inv));
        let no_bridge = find_bridges_and_articulations(&parallel);
        assert!(no_bridge.bridges.is_empty());
    }

    #[test]
    fn bridges_deep_chain_is_stack_safe() {
        let inv = uid(7);
        let count = 2000usize;
        let mut entities = Vec::with_capacity(count);
        let mut relationships = Vec::with_capacity(count - 1);
        for index in 0..count {
            let id = uid(10_000 + index as u128);
            entities.push(entity_with_id(
                id,
                EntityKind::Domain,
                &format!("n{index}"),
                index as i64 + 1,
                inv,
            ));
            if index > 0 {
                let prev = uid(10_000 + (index as u128 - 1));
                relationships.push(edge_with_id(
                    uid(20_000 + index as u128),
                    prev,
                    id,
                    "links_to",
                    index as i64,
                    inv,
                ));
            }
        }
        let data = empty_data(entities, relationships);
        let report = find_bridges_and_articulations(&data);
        assert_eq!(report.bridges.len(), count - 1);
        // Internal nodes are articulations; endpoints are not.
        assert_eq!(report.articulation_points.len(), count - 2);
        assert!(
            report
                .articulation_points
                .iter()
                .all(|point| point.components_created == 2)
        );
    }

    #[test]
    fn max_paths_is_clamped() {
        let (data, a, b, _, _) = line_fixture();
        let report =
            shortest_paths(&data, a, b, PathDirection::Undirected, None, 0).expect("clamp low");
        assert_eq!(report.paths.len(), 1);
        let report =
            shortest_paths(&data, a, b, PathDirection::Undirected, None, 99).expect("clamp high");
        assert_eq!(report.paths.len(), 1);
    }

    /// 8-hop layered diamond: 2^7 = 128 equal-length shortest paths (binary choices on
    /// layers 1..7), plus long side branches that an unpruned DFS would explode on.
    /// With `max_paths = 3` the search must return the three lexicographically smallest
    /// paths immediately.
    #[test]
    fn shortest_path_prunes_diamond_lattice_and_stops_at_max_paths() {
        let inv = uid(8);
        let hops = 8usize;
        let from = uid(1);
        let to = uid(9_000);
        let mut entities = vec![
            entity_with_id(from, EntityKind::Domain, "from", 1, inv),
            entity_with_id(to, EntityKind::Domain, "to", 2, inv),
        ];
        let mut relationships = Vec::new();
        let mut seq = 3i64;
        let mut edge_seq = 1i64;
        // layers[0] = [from], layers[hops] = [to], layers[1..hops] each have 2 nodes.
        let mut layers: Vec<Vec<Uuid>> = Vec::with_capacity(hops + 1);
        layers.push(vec![from]);
        for layer in 1..hops {
            let low = uid(100 + layer as u128 * 10);
            let high = uid(100 + layer as u128 * 10 + 1);
            entities.push(entity_with_id(
                low,
                EntityKind::Ip,
                &format!("L{layer}a"),
                seq,
                inv,
            ));
            seq += 1;
            entities.push(entity_with_id(
                high,
                EntityKind::Ip,
                &format!("L{layer}b"),
                seq,
                inv,
            ));
            seq += 1;
            layers.push(vec![low, high]);
        }
        layers.push(vec![to]);
        for layer in 0..hops {
            for &left in &layers[layer] {
                for &right in &layers[layer + 1] {
                    relationships.push(edge_with_id(
                        uid(10_000 + edge_seq as u128),
                        left,
                        right,
                        "links_to",
                        edge_seq,
                        inv,
                    ));
                    edge_seq += 1;
                }
            }
        }
        // Side branches: from each intermediate node, a 6-hop dead-end chain (degree ~1
        // along the chain). Unpruned DFS at depth 8 would thrash here; DAG pruning skips it.
        for (layer, nodes) in layers.iter().enumerate().take(hops).skip(1) {
            for (branch, &node) in nodes.iter().enumerate() {
                let mut prev = node;
                for step in 0..6 {
                    let side =
                        uid(50_000 + layer as u128 * 100 + branch as u128 * 10 + step as u128);
                    entities.push(entity_with_id(
                        side,
                        EntityKind::Hostname,
                        &format!("side-{layer}-{branch}-{step}"),
                        seq,
                        inv,
                    ));
                    seq += 1;
                    relationships.push(edge_with_id(
                        uid(60_000 + edge_seq as u128),
                        prev,
                        side,
                        "mentions",
                        edge_seq,
                        inv,
                    ));
                    edge_seq += 1;
                    prev = side;
                }
            }
        }
        let data = empty_data(entities, relationships);
        let started = std::time::Instant::now();
        let report =
            shortest_paths(&data, from, to, PathDirection::Directed, Some(hops), 3).expect("paths");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "diamond search took {:?}",
            started.elapsed()
        );
        assert_eq!(report.paths.len(), 3);
        assert!(report.paths.iter().all(|path| path.hops == hops));
        // Lexicographically smallest paths prefer the lower UUID at every binary layer.
        let lows: Vec<Uuid> = layers[1..hops].iter().map(|layer| layer[0]).collect();
        let expected_first: Vec<Uuid> = std::iter::once(from)
            .chain(lows.iter().copied())
            .chain(std::iter::once(to))
            .collect();
        let expected_second: Vec<Uuid> = std::iter::once(from)
            .chain(lows[..hops - 2].iter().copied())
            .chain([layers[hops - 1][1], to])
            .collect();
        let expected_third: Vec<Uuid> = std::iter::once(from)
            .chain(lows[..hops - 3].iter().copied())
            .chain([layers[hops - 2][1], layers[hops - 1][0], to])
            .collect();
        assert_eq!(report.paths[0].entity_ids, expected_first);
        assert_eq!(report.paths[1].entity_ids, expected_second);
        assert_eq!(report.paths[2].entity_ids, expected_third);
        // Full enumeration without early stop would return 2^(hops-1) = 128 paths.
        let uncapped = shortest_paths(&data, from, to, PathDirection::Directed, Some(hops), 10)
            .expect("cap10");
        assert_eq!(uncapped.paths.len(), 10);
    }

    fn star_fixture() -> (InvestigationData, Uuid, Vec<Uuid>) {
        let inv = uid(50);
        let center = uid(100);
        let leaves = vec![uid(101), uid(102), uid(103), uid(104)];
        let mut entities = vec![entity_with_id(
            center,
            EntityKind::Domain,
            "hub.example",
            1,
            inv,
        )];
        let mut relationships = Vec::new();
        for (index, leaf) in leaves.iter().enumerate() {
            entities.push(entity_with_id(
                *leaf,
                EntityKind::Ip,
                &format!("192.0.2.{}", index + 1),
                (index + 2) as i64,
                inv,
            ));
            relationships.push(edge_with_id(
                uid(200 + index as u128),
                center,
                *leaf,
                "resolves_to",
                (index + 1) as i64,
                inv,
            ));
        }
        (empty_data(entities, relationships), center, leaves)
    }

    fn path_fixture() -> (InvestigationData, [Uuid; 5]) {
        let inv = uid(60);
        let nodes = [uid(1), uid(2), uid(3), uid(4), uid(5)];
        let labels = ["A", "B", "C", "D", "E"];
        let entities: Vec<Entity> = nodes
            .iter()
            .enumerate()
            .map(|(index, id)| {
                entity_with_id(
                    *id,
                    EntityKind::Domain,
                    &format!("{}.example", labels[index]),
                    (index + 1) as i64,
                    inv,
                )
            })
            .collect();
        let relationships: Vec<Relationship> = (0..4)
            .map(|index| {
                edge_with_id(
                    uid(300 + index as u128),
                    nodes[index],
                    nodes[index + 1],
                    "linked_to",
                    (index + 1) as i64,
                    inv,
                )
            })
            .collect();
        (empty_data(entities, relationships), nodes)
    }

    fn barbell_fixture() -> (InvestigationData, Uuid, Uuid) {
        let inv = uid(70);
        // Clique A: 10,11,12,13 — Clique B: 20,21,22,23 — bridge 10—20
        let left = [uid(10), uid(11), uid(12), uid(13)];
        let right = [uid(20), uid(21), uid(22), uid(23)];
        let mut entities = Vec::new();
        let mut relationships = Vec::new();
        for (index, id) in left.iter().chain(right.iter()).enumerate() {
            entities.push(entity_with_id(
                *id,
                EntityKind::Domain,
                &format!("n{index}.example"),
                (index + 1) as i64,
                inv,
            ));
        }
        let mut edge_id = 400u128;
        let mut edge_seq = 1i64;
        for clique in [&left[..], &right[..]] {
            for i in 0..clique.len() {
                for j in (i + 1)..clique.len() {
                    relationships.push(edge_with_id(
                        uid(edge_id),
                        clique[i],
                        clique[j],
                        "associated_with",
                        edge_seq,
                        inv,
                    ));
                    edge_id += 1;
                    edge_seq += 1;
                }
            }
        }
        relationships.push(edge_with_id(
            uid(edge_id),
            left[0],
            right[0],
            "bridges",
            edge_seq,
            inv,
        ));
        (empty_data(entities, relationships), left[0], right[0])
    }

    #[test]
    fn star_centrality_and_k_core() {
        let (data, center, leaves) = star_fixture();
        let betweenness = betweenness_centrality(&data, true);
        assert!((betweenness[&center] - 1.0).abs() < 1e-9);
        for leaf in &leaves {
            assert!((betweenness[leaf] - 0.0).abs() < 1e-12);
        }
        let ranks = pagerank(&data, PageRankParams::default()).expect("pagerank");
        let sum: f64 = ranks.ranks.values().sum();
        assert!((sum - 1.0).abs() < PAGERANK_SUM_TOLERANCE, "sum={sum}");
        assert!(
            ranks
                .ranks
                .values()
                .all(|value| value.is_finite() && *value > 0.0)
        );
        let tight = pagerank(
            &data,
            PageRankParams {
                max_iterations: 200,
                ..PageRankParams::default()
            },
        )
        .expect("tight");
        assert!(tight.converged);
        let k_core = k_core_decomposition(&data);
        assert_eq!(k_core.max_core, 1);
        assert_eq!(k_core.core_numbers[&center], 1);
        for leaf in &leaves {
            assert_eq!(k_core.core_numbers[leaf], 1);
        }
    }

    #[test]
    fn path_normalized_betweenness() {
        let (data, nodes) = path_fixture();
        let betweenness = betweenness_centrality(&data, true);
        let expected = [0.0, 0.5, 2.0 / 3.0, 0.5, 0.0];
        for (index, id) in nodes.iter().enumerate() {
            assert!(
                (betweenness[id] - expected[index]).abs() < 1e-9,
                "node {index}: got {} want {}",
                betweenness[id],
                expected[index]
            );
        }
    }

    #[test]
    fn barbell_k_core_betweenness_and_communities() {
        let (data, left_bridge, right_bridge) = barbell_fixture();
        let k_core = k_core_decomposition(&data);
        assert_eq!(k_core.max_core, 3);
        for core in k_core.core_numbers.values() {
            assert_eq!(*core, 3);
        }
        let betweenness = betweenness_centrality(&data, true);
        let bridge_score = betweenness[&left_bridge].max(betweenness[&right_bridge]);
        for (id, score) in &betweenness {
            if *id == left_bridge || *id == right_bridge {
                continue;
            }
            assert!(
                *score < bridge_score,
                "non-bridge {id} score {score} >= bridge {bridge_score}"
            );
        }
        let communities = detect_communities(&data, None);
        assert_eq!(communities.communities.len(), 2);
        assert!(communities.modularity > 0.3, "Q={}", communities.modularity);
        let sizes: Vec<usize> = communities
            .communities
            .iter()
            .map(|community| community.members.len())
            .collect();
        assert_eq!(sizes, vec![4, 4]);
    }

    #[test]
    fn empty_isolated_disconnected_pagerank_safe() {
        let empty = empty_data(Vec::new(), Vec::new());
        let empty_ranks = pagerank(&empty, PageRankParams::default()).expect("empty");
        assert!(empty_ranks.ranks.is_empty());
        assert!(empty_ranks.converged);
        assert_eq!(betweenness_centrality(&empty, true).len(), 0);
        assert_eq!(k_core_decomposition(&empty).max_core, 0);
        let communities = detect_communities(&empty, None);
        assert!(communities.communities.is_empty());
        assert_eq!(communities.modularity, 0.0);

        let inv = uid(80);
        let alone = uid(1);
        let isolated = empty_data(
            vec![entity_with_id(alone, EntityKind::Person, "solo", 1, inv)],
            Vec::new(),
        );
        let isolated_ranks = pagerank(&isolated, PageRankParams::default()).expect("iso");
        assert!((isolated_ranks.ranks[&alone] - 1.0).abs() < 1e-12);
        assert_eq!(betweenness_centrality(&isolated, true)[&alone], 0.0);
        assert_eq!(k_core_decomposition(&isolated).core_numbers[&alone], 0);

        let a = uid(1);
        let b = uid(2);
        let c = uid(3);
        let disconnected = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a.example", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b.example", 2, inv),
                entity_with_id(c, EntityKind::Domain, "c.example", 3, inv),
            ],
            vec![edge_with_id(uid(10), a, b, "linked_to", 1, inv)],
        );
        let ranks = pagerank(&disconnected, PageRankParams::default()).expect("disc");
        let sum: f64 = ranks.ranks.values().sum();
        assert!((sum - 1.0).abs() < PAGERANK_SUM_TOLERANCE);
        assert!(ranks.ranks.values().all(|value| value.is_finite()));
        assert!(
            !betweenness_centrality(&disconnected, true)
                .values()
                .any(|value| value.is_nan())
        );
    }

    #[test]
    fn centrality_and_communities_are_deterministic() {
        let (data, _, _) = barbell_fixture();
        let first = centrality_report(
            &data,
            PageRankParams::default(),
            CentralitySort::PageRank,
            None,
        )
        .expect("first");
        let second = centrality_report(
            &data,
            PageRankParams::default(),
            CentralitySort::PageRank,
            None,
        )
        .expect("second");
        assert_eq!(first, second);
        let communities_a = detect_communities(&data, None);
        let communities_b = detect_communities(&data, None);
        assert_eq!(communities_a, communities_b);
    }

    #[test]
    fn pagerank_rejects_invalid_damping() {
        let (data, _, _) = star_fixture();
        let err = pagerank(
            &data,
            PageRankParams {
                damping: 1.0,
                ..PageRankParams::default()
            },
        )
        .expect_err("damping");
        assert!(matches!(err, GraphIntelError::InvalidDamping(1.0)));
    }

    #[test]
    fn centrality_as_of_and_redaction_zero_leakage() {
        use crate::model::{
            Marking, OBJECT_MARKING_FIELD, TemporalQuery, redact_investigation, snapshot_as_of,
        };
        use chrono::{TimeZone, Utc};

        let inv = uid(90);
        let public = uid(1);
        let secret = uid(2);
        let other = uid(3);
        let mut data = empty_data(
            vec![
                entity_with_id(public, EntityKind::Domain, "public.example", 1, inv),
                entity_with_id(secret, EntityKind::Domain, "secret.example", 2, inv),
                entity_with_id(other, EntityKind::Ip, "192.0.2.9", 3, inv),
            ],
            vec![
                edge_with_id(uid(10), public, other, "resolves_to", 1, inv),
                edge_with_id(uid(11), secret, other, "resolves_to", 2, inv),
            ],
        );
        data.entities[1]
            .fields
            .set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.relationships[0].valid_from = Some(
            Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0)
                .single()
                .expect("from"),
        );
        data.relationships[0].valid_to = Some(
            Utc.with_ymd_and_hms(2024, 6, 1, 0, 0, 0)
                .single()
                .expect("to"),
        );
        data.relationships[1].valid_from = Some(
            Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0)
                .single()
                .expect("from"),
        );

        let before = snapshot_as_of(
            &data,
            TemporalQuery::new(
                Utc.with_ymd_and_hms(2023, 6, 1, 0, 0, 0)
                    .single()
                    .expect("as_of"),
                None,
            ),
        );
        let before_report = centrality_report(
            &before,
            PageRankParams::default(),
            CentralitySort::PageRank,
            None,
        )
        .expect("before");
        assert_eq!(before_report.edge_count, 0);

        let mid = snapshot_as_of(
            &data,
            TemporalQuery::new(
                Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0)
                    .single()
                    .expect("as_of"),
                None,
            ),
        );
        let mid_report = centrality_report(
            &mid,
            PageRankParams::default(),
            CentralitySort::PageRank,
            None,
        )
        .expect("mid");
        assert_eq!(mid_report.edge_count, 2);

        let (redacted, _) = redact_investigation(&data, Marking::TlpGreen);
        assert!(!redacted.entities.iter().any(|entity| entity.id == secret));
        let redacted_report = centrality_report(
            &redacted,
            PageRankParams::default(),
            CentralitySort::PageRank,
            None,
        )
        .expect("redacted");
        assert!(
            !redacted_report
                .entities
                .iter()
                .any(|entity| entity.entity_id == secret || entity.value.contains("secret"))
        );
        let redacted_communities = detect_communities(&redacted, None);
        assert!(
            !redacted_communities
                .communities
                .iter()
                .any(|community| { community.members.contains(&secret) })
        );
    }
}
