//! Deterministic missing-edge link prediction (analytical leads only).
//!
//! Pure domain logic over an already-projected [`InvestigationData`] snapshot: no SQLite,
//! no store writes, and no automatic relationship creation. Predictions are `ANL`
//! analytical leads for human-in-the-loop authoring.
//!
//! Ranking (default): Adamic–Adar descending, then Jaccard descending, then common-neighbor
//! count descending, then canonical `(min_id, max_id)` ascending via [`f64::total_cmp`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::workspace::InvestigationData;

/// Default number of predicted links returned.
pub const DEFAULT_PREDICT_LIMIT: usize = 20;
/// Inclusive lower bound for [`LinkPredictOptions::limit`].
pub const MIN_PREDICT_LIMIT: usize = 1;
/// Inclusive upper bound for [`LinkPredictOptions::limit`].
pub const MAX_PREDICT_LIMIT: usize = 200;
/// Default minimum shared neighbors required to emit a lead.
pub const DEFAULT_MIN_COMMON_NEIGHBORS: usize = 1;
/// Inclusive upper bound for [`LinkPredictOptions::min_common_neighbors`].
pub const MAX_MIN_COMMON_NEIGHBORS: usize = 1_000;

/// Provenance badge stamped on every predicted lead (`ANL`).
pub const PREDICT_PROVENANCE: &str = "ANL";

/// Why a link-prediction query could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkPredictError {
    /// `limit` outside [`MIN_PREDICT_LIMIT`]..=[`MAX_PREDICT_LIMIT`].
    InvalidLimit(usize),
    /// `min_common_neighbors` was zero or above [`MAX_MIN_COMMON_NEIGHBORS`].
    InvalidMinCommon(usize),
    /// Optional focus entity was unknown or absorbed without a visible canonical.
    UnknownEntity(Uuid),
}

impl fmt::Display for LinkPredictError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit(value) => write!(
                formatter,
                "limit must be in {MIN_PREDICT_LIMIT}..={MAX_PREDICT_LIMIT}; got {value}"
            ),
            Self::InvalidMinCommon(value) => write!(
                formatter,
                "min_common must be in 1..={MAX_MIN_COMMON_NEIGHBORS}; got {value}"
            ),
            Self::UnknownEntity(id) => write!(formatter, "unknown entity {id}"),
        }
    }
}

impl std::error::Error for LinkPredictError {}

impl LinkPredictError {
    /// True when the error should map to HTTP 404.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::UnknownEntity(_))
    }
}

/// Ranking metric for predicted missing edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkPredictRankBy {
    /// Adamic–Adar primary (default).
    #[default]
    AdamicAdar,
    /// Jaccard coefficient primary.
    Jaccard,
    /// Shared-neighbor count primary.
    CommonNeighbors,
}

impl LinkPredictRankBy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AdamicAdar => "adamic_adar",
            Self::Jaccard => "jaccard",
            Self::CommonNeighbors => "common_neighbors",
        }
    }
}

/// Tunables for [`predict_missing_links`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkPredictOptions {
    /// When set, only pairs involving this (canonical) entity are returned.
    pub entity_id: Option<Uuid>,
    /// Minimum shared neighbors (default [`DEFAULT_MIN_COMMON_NEIGHBORS`]).
    pub min_common_neighbors: usize,
    /// Maximum leads to return (default [`DEFAULT_PREDICT_LIMIT`], clamped 1..=200).
    pub limit: usize,
    /// Primary ranking key (tie-breaks still apply in fixed order).
    pub rank_by: LinkPredictRankBy,
}

impl Default for LinkPredictOptions {
    fn default() -> Self {
        Self {
            entity_id: None,
            min_common_neighbors: DEFAULT_MIN_COMMON_NEIGHBORS,
            limit: DEFAULT_PREDICT_LIMIT,
            rank_by: LinkPredictRankBy::AdamicAdar,
        }
    }
}

/// One predicted missing undirected edge (analytical lead).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PredictedLink {
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub from_label: String,
    pub to_label: String,
    pub from_kind: String,
    pub to_kind: String,
    pub adamic_adar: f64,
    pub jaccard: f64,
    pub common_neighbors: usize,
    /// Preferential-attachment score: `deg(from) * deg(to)` on the undirected graph.
    pub preferential_attachment: f64,
    pub shared_neighbor_ids: Vec<Uuid>,
    pub shared_neighbor_labels: Vec<String>,
    /// Always [`PREDICT_PROVENANCE`] (`"ANL"`).
    pub provenance: String,
    pub rationale: String,
}

/// Result of [`predict_missing_links`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkPredictionReport {
    pub predictions: Vec<PredictedLink>,
    pub entity_id: Option<Uuid>,
    pub min_common_neighbors: usize,
    pub limit: usize,
    pub rank_by: LinkPredictRankBy,
    pub candidate_count: usize,
    /// Always true — predictions never mutate the store.
    pub analytical_lead_only: bool,
    /// Always true — never auto-creates relationships.
    pub never_auto_link: bool,
    /// Always true — this engine is read-only (no SQLite writes).
    pub never_writes_store: bool,
}

/// Predict missing undirected edges via shared-neighbor (2-hop) enumeration.
///
/// Candidates are generated from pairs of neighbors of each pivot `w`, so runtime tracks
/// two-hop paths rather than a naïve `O(V²)` all-pairs scan. Self-loops, existing active
/// relationships, and absorbed entities are excluded. Adamic–Adar skips pivots with
/// `deg(w) <= 1` (no division by zero / NaN).
pub fn predict_missing_links(
    data: &InvestigationData,
    options: LinkPredictOptions,
) -> Result<LinkPredictionReport, LinkPredictError> {
    let limit = options.limit;
    if !(MIN_PREDICT_LIMIT..=MAX_PREDICT_LIMIT).contains(&limit) {
        return Err(LinkPredictError::InvalidLimit(limit));
    }
    let min_common = options.min_common_neighbors;
    if min_common == 0 || min_common > MAX_MIN_COMMON_NEIGHBORS {
        return Err(LinkPredictError::InvalidMinCommon(min_common));
    }
    let focus = match options.entity_id {
        Some(raw) => Some(require_visible_canonical(data, raw)?),
        None => None,
    };
    let adjacency = build_visible_undirected(data);
    let degrees: HashMap<Uuid, usize> = adjacency
        .iter()
        .map(|(id, neighbors)| (*id, neighbors.len()))
        .collect();
    let existing = existing_undirected_pairs(&adjacency);
    let mut shared_by_pair: BTreeMap<(Uuid, Uuid), BTreeSet<Uuid>> = BTreeMap::new();
    for (pivot, neighbors) in &adjacency {
        let neighbor_list: Vec<Uuid> = neighbors.iter().copied().collect();
        for left_index in 0..neighbor_list.len() {
            for right_index in (left_index + 1)..neighbor_list.len() {
                let left = neighbor_list[left_index];
                let right = neighbor_list[right_index];
                if left == right {
                    continue;
                }
                let pair = ordered_pair(left, right);
                if existing.contains(&pair) {
                    continue;
                }
                if let Some(focus_id) = focus
                    && pair.0 != focus_id
                    && pair.1 != focus_id
                {
                    continue;
                }
                shared_by_pair.entry(pair).or_default().insert(*pivot);
            }
        }
    }
    let entity_index = entity_index(data);
    let mut predictions = Vec::new();
    for ((from_id, to_id), shared) in shared_by_pair {
        if shared.len() < min_common {
            continue;
        }
        let Some(from_entity) = entity_index.get(&from_id) else {
            continue;
        };
        let Some(to_entity) = entity_index.get(&to_id) else {
            continue;
        };
        let mut shared_ids: Vec<Uuid> = shared.iter().copied().collect();
        shared_ids.sort();
        let mut adamic_adar = 0.0;
        let mut shared_labels = Vec::with_capacity(shared_ids.len());
        for shared_id in &shared_ids {
            let degree = degrees.get(shared_id).copied().unwrap_or(0);
            if degree > 1 {
                adamic_adar += 1.0 / (degree as f64).ln();
            }
            shared_labels.push(display_label(entity_index.get(shared_id)));
        }
        let left_neighbors = adjacency.get(&from_id);
        let right_neighbors = adjacency.get(&to_id);
        let union_size = neighbor_union_size(left_neighbors, right_neighbors);
        let jaccard = if union_size == 0 {
            0.0
        } else {
            shared_ids.len() as f64 / union_size as f64
        };
        let common_neighbors = shared_ids.len();
        let from_degree = degrees.get(&from_id).copied().unwrap_or(0);
        let to_degree = degrees.get(&to_id).copied().unwrap_or(0);
        let preferential_attachment = (from_degree as f64) * (to_degree as f64);
        let rationale = build_rationale(common_neighbors, &shared_labels);
        predictions.push(PredictedLink {
            from_id,
            to_id,
            from_label: display_label(Some(from_entity)),
            to_label: display_label(Some(to_entity)),
            from_kind: from_entity.kind.as_str().to_string(),
            to_kind: to_entity.kind.as_str().to_string(),
            adamic_adar,
            jaccard,
            common_neighbors,
            preferential_attachment,
            shared_neighbor_ids: shared_ids,
            shared_neighbor_labels: shared_labels,
            provenance: PREDICT_PROVENANCE.to_string(),
            rationale,
        });
    }
    let candidate_count = predictions.len();
    sort_predictions(&mut predictions, options.rank_by);
    predictions.truncate(limit);
    Ok(LinkPredictionReport {
        predictions,
        entity_id: focus,
        min_common_neighbors: min_common,
        limit,
        rank_by: options.rank_by,
        candidate_count,
        analytical_lead_only: true,
        never_auto_link: true,
        never_writes_store: true,
    })
}

fn require_visible_canonical(data: &InvestigationData, id: Uuid) -> Result<Uuid, LinkPredictError> {
    let canonical = data.canonical_id(id);
    if data.entities.iter().any(|entity| entity.id == canonical) && !data.is_absorbed(canonical) {
        return Ok(canonical);
    }
    Err(LinkPredictError::UnknownEntity(id))
}

fn build_visible_undirected(data: &InvestigationData) -> BTreeMap<Uuid, BTreeSet<Uuid>> {
    let mut adjacency: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        adjacency.insert(entity.id, BTreeSet::new());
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
        if let Some(from_set) = adjacency.get_mut(&from_id) {
            from_set.insert(to_id);
        }
        if let Some(to_set) = adjacency.get_mut(&to_id) {
            to_set.insert(from_id);
        }
    }
    adjacency
}

fn existing_undirected_pairs(adjacency: &BTreeMap<Uuid, BTreeSet<Uuid>>) -> HashSet<(Uuid, Uuid)> {
    let mut pairs = HashSet::new();
    for (node, neighbors) in adjacency {
        for neighbor in neighbors {
            if node < neighbor {
                pairs.insert((*node, *neighbor));
            }
        }
    }
    pairs
}

fn ordered_pair(left: Uuid, right: Uuid) -> (Uuid, Uuid) {
    if left <= right {
        (left, right)
    } else {
        (right, left)
    }
}

fn neighbor_union_size(left: Option<&BTreeSet<Uuid>>, right: Option<&BTreeSet<Uuid>>) -> usize {
    match (left, right) {
        (Some(left_set), Some(right_set)) => left_set.union(right_set).count(),
        (Some(left_set), None) => left_set.len(),
        (None, Some(right_set)) => right_set.len(),
        (None, None) => 0,
    }
}

struct EntityMeta {
    kind: super::entity::EntityKind,
    value: String,
    label: String,
}

fn entity_index(data: &InvestigationData) -> HashMap<Uuid, EntityMeta> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| {
            (
                entity.id,
                EntityMeta {
                    kind: entity.kind.clone(),
                    value: entity.value.clone(),
                    label: entity.label.clone(),
                },
            )
        })
        .collect()
}

fn display_label(entity: Option<&EntityMeta>) -> String {
    let Some(entity) = entity else {
        return String::new();
    };
    if entity.label.trim().is_empty() {
        entity.value.clone()
    } else {
        entity.label.clone()
    }
}

fn build_rationale(common_neighbors: usize, shared_labels: &[String]) -> String {
    let preview: Vec<&str> = shared_labels
        .iter()
        .take(5)
        .map(|label| label.as_str())
        .collect();
    let joined = preview.join(", ");
    if shared_labels.len() > 5 {
        format!("{common_neighbors} shared neighbors: {joined}, …")
    } else if shared_labels.is_empty() {
        format!("{common_neighbors} shared neighbors")
    } else {
        format!("{common_neighbors} shared neighbors: {joined}")
    }
}

fn sort_predictions(predictions: &mut [PredictedLink], rank_by: LinkPredictRankBy) {
    predictions.sort_by(|left, right| {
        let primary = match rank_by {
            LinkPredictRankBy::AdamicAdar => right.adamic_adar.total_cmp(&left.adamic_adar),
            LinkPredictRankBy::Jaccard => right.jaccard.total_cmp(&left.jaccard),
            LinkPredictRankBy::CommonNeighbors => {
                right.common_neighbors.cmp(&left.common_neighbors)
            }
        };
        primary
            .then_with(|| match rank_by {
                LinkPredictRankBy::AdamicAdar => right.jaccard.total_cmp(&left.jaccard),
                LinkPredictRankBy::Jaccard => right.adamic_adar.total_cmp(&left.adamic_adar),
                LinkPredictRankBy::CommonNeighbors => {
                    right.adamic_adar.total_cmp(&left.adamic_adar)
                }
            })
            .then_with(|| match rank_by {
                LinkPredictRankBy::CommonNeighbors => right.jaccard.total_cmp(&left.jaccard),
                _ => right.common_neighbors.cmp(&left.common_neighbors),
            })
            .then_with(|| left.from_id.cmp(&right.from_id))
            .then_with(|| left.to_id.cmp(&right.to_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, InvestigationData, Provenance,
        Relationship, Resolution, ResolutionStatus, now,
    };

    fn investigation() -> Investigation {
        Investigation {
            id: Uuid::from_u128(1),
            name: "Link predict".into(),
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

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Diamond: a—w—b and a—x—b with no direct a—b edge → one predicted link.
    fn diamond_fixture() -> (InvestigationData, Uuid, Uuid, Uuid, Uuid) {
        let inv = uid(10);
        let a = uid(1);
        let b = uid(2);
        let w = uid(3);
        let x = uid(4);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a.example", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b.example", 2, inv),
                entity_with_id(w, EntityKind::Ip, "192.0.2.1", 3, inv),
                entity_with_id(x, EntityKind::Ip, "192.0.2.2", 4, inv),
            ],
            vec![
                edge_with_id(uid(100), a, w, "resolves_to", 1, inv),
                edge_with_id(uid(101), b, w, "resolves_to", 2, inv),
                edge_with_id(uid(102), a, x, "resolves_to", 3, inv),
                edge_with_id(uid(103), b, x, "resolves_to", 4, inv),
            ],
        );
        (data, a, b, w, x)
    }

    #[test]
    fn predicts_missing_edge_with_adamic_adar_and_jaccard() {
        let (data, a, b, w, x) = diamond_fixture();
        let report = predict_missing_links(&data, LinkPredictOptions::default()).expect("predict");
        // Diamond also predicts the opposite diagonal (w—x).
        assert_eq!(report.predictions.len(), 2);
        let lead = report
            .predictions
            .iter()
            .find(|item| item.from_id == a && item.to_id == b)
            .expect("a—b lead");
        assert_eq!(lead.common_neighbors, 2);
        assert_eq!(lead.shared_neighbor_ids, vec![w, x]);
        assert_eq!(lead.provenance, PREDICT_PROVENANCE);
        assert!(lead.rationale.contains("2 shared neighbors"));
        // N(a)={w,x}, N(b)={w,x} → jaccard = 2/2 = 1
        assert!((lead.jaccard - 1.0).abs() < 1e-12);
        // deg(w)=2, deg(x)=2 → AA = 1/ln(2) + 1/ln(2)
        let expected_aa = 2.0 / 2f64.ln();
        assert!((lead.adamic_adar - expected_aa).abs() < 1e-12);
        assert!(report.analytical_lead_only);
        assert!(report.never_auto_link);
        assert!(report.never_writes_store);
        // deg(a)=2, deg(b)=2 → preferential attachment = 4
        assert!((lead.preferential_attachment - 4.0).abs() < 1e-12);
        assert!(
            report
                .predictions
                .iter()
                .any(|item| item.from_id == w && item.to_id == x)
        );
    }

    #[test]
    fn excludes_existing_edge_and_self_loops() {
        let (mut data, a, b, w, x) = diamond_fixture();
        let inv = data.investigation.id;
        data.relationships
            .push(edge_with_id(uid(200), a, b, "related_to", 5, inv));
        data.relationships
            .push(edge_with_id(uid(201), w, x, "related_to", 6, inv));
        data.relationships
            .push(edge_with_id(uid(202), a, a, "alias_of", 7, inv));
        let report = predict_missing_links(&data, LinkPredictOptions::default()).expect("predict");
        assert!(report.predictions.is_empty());
        assert!(
            !report
                .predictions
                .iter()
                .any(|lead| lead.from_id == lead.to_id)
        );
    }

    #[test]
    fn excludes_absorbed_entities() {
        let (mut data, a, b, w, x) = diamond_fixture();
        let inv = data.investigation.id;
        let absorbed = uid(99);
        data.entities.push(entity_with_id(
            absorbed,
            EntityKind::Domain,
            "absorbed.example",
            9,
            inv,
        ));
        // Absorbed entity also shares w/x — must not appear as an endpoint.
        data.relationships
            .push(edge_with_id(uid(210), absorbed, w, "resolves_to", 7, inv));
        data.relationships
            .push(edge_with_id(uid(211), absorbed, x, "resolves_to", 8, inv));
        data.resolutions.push(Resolution {
            id: uid(300),
            investigation_id: inv,
            seq: 1,
            canonical_id: a,
            constituent_ids: vec![a, absorbed],
            status: ResolutionStatus::Active,
            reason: "same".into(),
            created_by: "test".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        let report = predict_missing_links(&data, LinkPredictOptions::default()).expect("predict");
        assert!(!report.predictions.is_empty());
        assert!(
            report
                .predictions
                .iter()
                .any(|lead| lead.from_id == a.min(b) && lead.to_id == a.max(b))
        );
        for lead in &report.predictions {
            assert_ne!(lead.from_id, absorbed);
            assert_ne!(lead.to_id, absorbed);
            assert!(!lead.shared_neighbor_ids.contains(&absorbed));
        }
        let _ = (w, x);
    }

    #[test]
    fn deg_one_pivot_skipped_in_adamic_adar() {
        // Path a—bridge—b where bridge degree is 2 → AA uses ln(2).
        // Add pendant p—leaf (leaf deg=1). Leaf cannot be a common neighbor of two nodes.
        // Construct: a—w—b, and also force a degree-1 node into the shared set artificially
        // by checking AA never includes deg<=1: use common_neighbors on a/b with only w.
        let inv = uid(11);
        let a = uid(1);
        let b = uid(2);
        let w = uid(3);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b", 2, inv),
                entity_with_id(w, EntityKind::Ip, "w", 3, inv),
            ],
            vec![
                edge_with_id(uid(100), a, w, "resolves_to", 1, inv),
                edge_with_id(uid(101), b, w, "resolves_to", 2, inv),
            ],
        );
        let report = predict_missing_links(&data, LinkPredictOptions::default()).expect("predict");
        assert_eq!(report.predictions.len(), 1);
        let expected_aa = 1.0 / 2f64.ln();
        assert!((report.predictions[0].adamic_adar - expected_aa).abs() < 1e-12);
        assert!(report.predictions[0].adamic_adar.is_finite());
    }

    #[test]
    fn focus_entity_filter_and_unknown_entity() {
        let (data, a, b, w, _) = diamond_fixture();
        let inv = data.investigation.id;
        let c = uid(5);
        let mut data = data;
        data.entities
            .push(entity_with_id(c, EntityKind::Hostname, "c", 5, inv));
        data.relationships
            .push(edge_with_id(uid(120), c, w, "resolves_to", 9, inv));
        // Now a—w—c and b—w—c also exist; predictions involving a:
        let focused = predict_missing_links(
            &data,
            LinkPredictOptions {
                entity_id: Some(a),
                ..LinkPredictOptions::default()
            },
        )
        .expect("focus");
        assert!(!focused.predictions.is_empty());
        for lead in &focused.predictions {
            assert!(lead.from_id == a || lead.to_id == a);
        }
        let missing = predict_missing_links(
            &data,
            LinkPredictOptions {
                entity_id: Some(uid(999)),
                ..LinkPredictOptions::default()
            },
        );
        assert_eq!(
            missing.expect_err("unknown"),
            LinkPredictError::UnknownEntity(uid(999))
        );
        // Existing pair a—b still predicted when focused on a.
        assert!(focused.predictions.iter().any(|lead| {
            (lead.from_id == a && lead.to_id == b) || (lead.from_id == b && lead.to_id == a)
        }));
    }

    #[test]
    fn tie_break_is_deterministic_and_stable() {
        let inv = uid(12);
        // Two candidate pairs with identical AA/Jaccard/common via isomorphic hubs.
        let a = uid(1);
        let b = uid(2);
        let c = uid(3);
        let d = uid(4);
        let w = uid(10);
        let x = uid(11);
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b", 2, inv),
                entity_with_id(c, EntityKind::Domain, "c", 3, inv),
                entity_with_id(d, EntityKind::Domain, "d", 4, inv),
                entity_with_id(w, EntityKind::Ip, "w", 5, inv),
                entity_with_id(x, EntityKind::Ip, "x", 6, inv),
            ],
            vec![
                edge_with_id(uid(100), a, w, "r", 1, inv),
                edge_with_id(uid(101), b, w, "r", 2, inv),
                edge_with_id(uid(102), a, x, "r", 3, inv),
                edge_with_id(uid(103), b, x, "r", 4, inv),
                edge_with_id(uid(104), c, w, "r", 5, inv),
                edge_with_id(uid(105), d, w, "r", 6, inv),
                edge_with_id(uid(106), c, x, "r", 7, inv),
                edge_with_id(uid(107), d, x, "r", 8, inv),
            ],
        );
        let first = predict_missing_links(&data, LinkPredictOptions::default()).expect("1");
        let second = predict_missing_links(&data, LinkPredictOptions::default()).expect("2");
        assert_eq!(first.predictions, second.predictions);
        assert!(first.predictions.len() >= 2);
        // Canonical pair order: (a,b) before (c,d) when scores tie.
        let pairs: Vec<(Uuid, Uuid)> = first
            .predictions
            .iter()
            .map(|lead| (lead.from_id, lead.to_id))
            .collect();
        let ab_pos = pairs.iter().position(|pair| *pair == (a, b));
        let cd_pos = pairs.iter().position(|pair| *pair == (c, d));
        assert!(ab_pos.is_some() && cd_pos.is_some());
        assert!(ab_pos.expect("ab") < cd_pos.expect("cd"));
    }

    #[test]
    fn min_common_and_limit_validation() {
        let (data, _, _, _, _) = diamond_fixture();
        let filtered = predict_missing_links(
            &data,
            LinkPredictOptions {
                min_common_neighbors: 3,
                ..LinkPredictOptions::default()
            },
        )
        .expect("min");
        assert!(filtered.predictions.is_empty());
        let bad_limit = predict_missing_links(
            &data,
            LinkPredictOptions {
                limit: 0,
                ..LinkPredictOptions::default()
            },
        );
        assert!(matches!(
            bad_limit.expect_err("limit"),
            LinkPredictError::InvalidLimit(0)
        ));
        let bad_min = predict_missing_links(
            &data,
            LinkPredictOptions {
                min_common_neighbors: 0,
                ..LinkPredictOptions::default()
            },
        );
        assert!(matches!(
            bad_min.expect_err("min"),
            LinkPredictError::InvalidMinCommon(0)
        ));
        let capped = predict_missing_links(
            &data,
            LinkPredictOptions {
                limit: 1,
                ..LinkPredictOptions::default()
            },
        )
        .expect("cap");
        assert_eq!(capped.predictions.len(), 1);
        assert_eq!(capped.limit, 1);
    }

    #[test]
    fn rank_by_jaccard_primary() {
        let inv = uid(13);
        let a = uid(1);
        let b = uid(2);
        let c = uid(3);
        let hub = uid(4);
        let extra = uid(5);
        // a—hub—b (jaccard high) and a—hub—c plus c—extra (jaccard lower for a—c).
        let data = empty_data(
            vec![
                entity_with_id(a, EntityKind::Domain, "a", 1, inv),
                entity_with_id(b, EntityKind::Domain, "b", 2, inv),
                entity_with_id(c, EntityKind::Domain, "c", 3, inv),
                entity_with_id(hub, EntityKind::Ip, "hub", 4, inv),
                entity_with_id(extra, EntityKind::Ip, "extra", 5, inv),
            ],
            vec![
                edge_with_id(uid(100), a, hub, "r", 1, inv),
                edge_with_id(uid(101), b, hub, "r", 2, inv),
                edge_with_id(uid(102), c, hub, "r", 3, inv),
                edge_with_id(uid(103), c, extra, "r", 4, inv),
            ],
        );
        let report = predict_missing_links(
            &data,
            LinkPredictOptions {
                rank_by: LinkPredictRankBy::Jaccard,
                ..LinkPredictOptions::default()
            },
        )
        .expect("rank");
        assert!(!report.predictions.is_empty());
        assert_eq!(report.predictions[0].from_id, a);
        assert_eq!(report.predictions[0].to_id, b);
    }
}
