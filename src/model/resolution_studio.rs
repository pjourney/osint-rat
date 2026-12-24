//! Entity Resolution & Conflict Triage Studio views.
//!
//! Pure: no SQLite. When `max_marking` is set, [`build_resolution_studio`]
//! redacts the investigation first so TLP ceilings never leak hidden entity
//! names, identifiers, or property values. Building a studio view never mutates
//! entities, relationships, assertions, rejections, or the V17 merge ledger.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::{PropertyAssertion, detect_property_conflicts};
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::resolution::{
    EntityMergeRecord, EntityPair, MatchEvidence, ResolutionRejection, suggest_resolutions,
};
use super::workspace::InvestigationData;

/// High-confidence candidate threshold on the `[0.0, 1.0]` studio score scale.
pub const HIGH_CONFIDENCE_SCORE: f64 = 0.8;

/// Invalid studio query (score, kind, or marking).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolutionStudioError {
    pub message: String,
}

impl ResolutionStudioError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ResolutionStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ResolutionStudioError {}

/// Query options for [`build_resolution_studio`].
#[derive(Clone, Debug, PartialEq)]
pub struct ResolutionStudioOptions {
    pub max_marking: Option<Marking>,
    pub min_score: f64,
    pub entity_kind: Option<EntityKind>,
}

impl Default for ResolutionStudioOptions {
    fn default() -> Self {
        Self {
            max_marking: None,
            min_score: 0.0,
            entity_kind: None,
        }
    }
}

/// Parses `min_score`. Missing / empty values default to `0.0`.
pub fn parse_resolution_studio_min_score(raw: Option<&str>) -> Result<f64, ResolutionStudioError> {
    let Some(raw) = raw else {
        return Ok(0.0);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let value: f64 = trimmed
        .parse()
        .map_err(|_| ResolutionStudioError::new(format!("invalid min_score {trimmed:?}")))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(ResolutionStudioError::new(
            "min_score must be a finite number in [0.0, 1.0]",
        ));
    }
    Ok(value)
}

/// Parses optional `entity_kind`. Unknown values are rejected.
pub fn parse_resolution_studio_entity_kind(
    raw: Option<&str>,
) -> Result<Option<EntityKind>, ResolutionStudioError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    EntityKind::parse_known(trimmed)
        .map(Some)
        .ok_or_else(|| ResolutionStudioError::new(format!("unknown entity_kind {trimmed:?}")))
}

/// KPI strip for the resolution studio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioKpis {
    pub candidate_pair_count: u64,
    pub high_confidence_pair_count: u64,
    pub not_same_rejection_count: u64,
    pub active_merge_ledger_count: u64,
    pub property_conflict_count: u64,
    pub never_auto_merge: bool,
    pub reversible_v17_ledger: bool,
}

/// Compact entity snapshot used in side-by-side comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioEntitySnapshot {
    pub id: Uuid,
    pub short_ref: String,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub marking: Marking,
    pub provenance: Provenance,
    pub provenance_badge: String,
    pub identifier_summary: Vec<ResolutionStudioField>,
    pub neighbor_count: u64,
}

/// One identifier / field row on an entity snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioField {
    pub key: String,
    pub value: String,
}

/// Shared identifier evidence for a candidate pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioSharedIdentifier {
    pub key: String,
    pub canonical: String,
    pub left_value: String,
    pub right_value: String,
}

/// Shared 1-hop neighbor summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioSharedNeighbors {
    pub shared_count: u64,
    pub neighbor_ids: Vec<Uuid>,
    pub sample_neighbors: Vec<String>,
}

/// Field-level match or conflict between the two snapshots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioFieldDelta {
    pub key: String,
    pub left_value: Option<String>,
    pub right_value: Option<String>,
}

/// Deterministic scoring breakdown for a candidate pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioScoreBreakdown {
    pub shared_identifiers: Vec<ResolutionStudioSharedIdentifier>,
    pub name_similarity: f64,
    pub shared_neighbors: ResolutionStudioSharedNeighbors,
    pub field_matches: Vec<ResolutionStudioFieldDelta>,
    pub field_conflicts: Vec<ResolutionStudioFieldDelta>,
}

/// Read-only pre-merge impact preview. Never written back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioMergePreview {
    pub consolidating_fields: Vec<ResolutionStudioFieldDelta>,
    pub conflicting_fields: Vec<ResolutionStudioFieldDelta>,
    pub consolidating_edges: Vec<ResolutionStudioEdgePreview>,
    pub zero_writeback: bool,
}

/// One relationship that would reparent onto the survivor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioEdgePreview {
    pub relationship_id: Uuid,
    pub kind: String,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub from_label: String,
    pub to_label: String,
}

/// One scored duplicate candidate pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioCandidate {
    pub pair_id: String,
    pub score: f64,
    pub high_confidence: bool,
    pub rule: String,
    pub reason: String,
    pub evidence: Vec<MatchEvidence>,
    pub left: ResolutionStudioEntitySnapshot,
    pub right: ResolutionStudioEntitySnapshot,
    pub breakdown: ResolutionStudioScoreBreakdown,
    pub merge_preview: ResolutionStudioMergePreview,
}

/// Recorded analyst not-same rejection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStudioRejection {
    pub entity_a: Uuid,
    pub entity_b: Uuid,
    pub label_a: String,
    pub label_b: String,
    pub kind_a: String,
    pub kind_b: String,
    pub reason: Option<String>,
    pub created_at: Timestamp,
}

/// One competing assertion on a property conflict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioConflictAssertion {
    pub assertion_id: Uuid,
    pub entity_id: Uuid,
    pub value: String,
    pub provenance: Provenance,
    pub provenance_badge: String,
    pub admiralty: Option<String>,
    pub confidence: Confidence,
    pub asserted_at: Timestamp,
    pub source_id: Option<Uuid>,
    pub assertion_ref: String,
}

/// Property conflict triage row for one entity + key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioPropertyConflict {
    pub entity_id: Uuid,
    pub entity_label: String,
    pub entity_kind: String,
    pub entity_marking: Marking,
    pub key: String,
    pub assertions: Vec<ResolutionStudioConflictAssertion>,
}

/// Full studio payload for `GET …/resolution/studio`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolutionStudioView {
    pub investigation_id: Uuid,
    pub max_marking: Option<Marking>,
    pub min_score: f64,
    pub entity_kind: Option<String>,
    pub kpis: ResolutionStudioKpis,
    pub candidates: Vec<ResolutionStudioCandidate>,
    pub rejections: Vec<ResolutionStudioRejection>,
    pub property_conflicts: Vec<ResolutionStudioPropertyConflict>,
}

/// Build the studio view. Never mutates `data` or `merges`.
///
/// When `options.max_marking` is set, entities / assertions / rejections above
/// the ceiling are withheld before scoring.
pub fn build_resolution_studio(
    data: &InvestigationData,
    merges: &[EntityMergeRecord],
    options: &ResolutionStudioOptions,
) -> ResolutionStudioView {
    let redacted_owned;
    let visible = if let Some(ceiling) = options.max_marking {
        redacted_owned = redact_investigation(data, ceiling).0;
        &redacted_owned
    } else {
        data
    };

    let neighbors = neighbor_index(visible);
    let mut candidates = collect_candidates(visible, &neighbors, options);
    candidates.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.left.id.cmp(&right.left.id))
            .then_with(|| left.right.id.cmp(&right.right.id))
    });

    let rejections = collect_rejections(visible, options.entity_kind.as_ref());
    let property_conflicts = collect_property_conflicts(visible, options.entity_kind.as_ref());
    let visible_ids: HashSet<Uuid> = visible.entities.iter().map(|entity| entity.id).collect();
    let active_merge_ledger_count = merges
        .iter()
        .filter(|merge| {
            merge.is_active()
                && visible_ids.contains(&merge.kept_entity_id)
                && visible_ids.contains(&merge.absorbed_entity_id)
        })
        .count() as u64;
    let high_confidence_pair_count = candidates
        .iter()
        .filter(|candidate| candidate.high_confidence)
        .count() as u64;

    ResolutionStudioView {
        investigation_id: visible.investigation.id,
        max_marking: options.max_marking,
        min_score: options.min_score,
        entity_kind: options
            .entity_kind
            .as_ref()
            .map(|kind| kind.as_str().to_string()),
        kpis: ResolutionStudioKpis {
            candidate_pair_count: candidates.len() as u64,
            high_confidence_pair_count,
            not_same_rejection_count: rejections.len() as u64,
            active_merge_ledger_count,
            property_conflict_count: property_conflicts.len() as u64,
            never_auto_merge: true,
            reversible_v17_ledger: true,
        },
        candidates,
        rejections,
        property_conflicts,
    }
}

fn collect_candidates(
    data: &InvestigationData,
    neighbors: &HashMap<Uuid, BTreeSet<Uuid>>,
    options: &ResolutionStudioOptions,
) -> Vec<ResolutionStudioCandidate> {
    let entities: HashMap<Uuid, &Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut best: BTreeMap<(Uuid, Uuid), ResolutionStudioCandidate> = BTreeMap::new();
    for suggestion in suggest_resolutions(data) {
        let ids = &suggestion.entity_ids;
        for left_index in 0..ids.len() {
            for right_index in (left_index + 1)..ids.len() {
                let Some(left_id) = ids.get(left_index).copied() else {
                    continue;
                };
                let Some(right_id) = ids.get(right_index).copied() else {
                    continue;
                };
                let Ok(pair) = EntityPair::try_new(left_id, right_id) else {
                    continue;
                };
                let Some(left_entity) = entities.get(&pair.entity_a).copied() else {
                    continue;
                };
                let Some(right_entity) = entities.get(&pair.entity_b).copied() else {
                    continue;
                };
                if !kind_matches(left_entity, right_entity, options.entity_kind.as_ref()) {
                    continue;
                }
                let score = studio_score(suggestion.score);
                if score < options.min_score {
                    continue;
                }
                let candidate = build_candidate(CandidateBuildInput {
                    data,
                    neighbors,
                    left: left_entity,
                    right: right_entity,
                    score,
                    rule: suggestion.rule.as_str(),
                    reason: &suggestion.reason,
                    evidence: &suggestion.evidence,
                });
                match best.get(&(pair.entity_a, pair.entity_b)) {
                    Some(existing) if existing.score >= candidate.score => {}
                    _ => {
                        best.insert((pair.entity_a, pair.entity_b), candidate);
                    }
                }
            }
        }
    }
    best.into_values().collect()
}

fn kind_matches(left: &Entity, right: &Entity, wanted: Option<&EntityKind>) -> bool {
    let Some(wanted) = wanted else {
        return true;
    };
    left.kind == *wanted || right.kind == *wanted
}

fn studio_score(raw: u32) -> f64 {
    f64::from(raw) / 100.0
}

struct CandidateBuildInput<'a> {
    data: &'a InvestigationData,
    neighbors: &'a HashMap<Uuid, BTreeSet<Uuid>>,
    left: &'a Entity,
    right: &'a Entity,
    score: f64,
    rule: &'a str,
    reason: &'a str,
    evidence: &'a [MatchEvidence],
}

fn build_candidate(input: CandidateBuildInput<'_>) -> ResolutionStudioCandidate {
    let left_snap = entity_snapshot(input.data, input.neighbors, input.left);
    let right_snap = entity_snapshot(input.data, input.neighbors, input.right);
    let breakdown = score_breakdown(
        input.data,
        input.neighbors,
        input.left,
        input.right,
        input.evidence,
    );
    let merge_preview = merge_preview(input.data, input.left, input.right, &breakdown);
    ResolutionStudioCandidate {
        pair_id: format!("{}:{}", input.left.id, input.right.id),
        score: input.score,
        high_confidence: input.score >= HIGH_CONFIDENCE_SCORE,
        rule: input.rule.to_string(),
        reason: input.reason.to_string(),
        evidence: input.evidence.to_vec(),
        left: left_snap,
        right: right_snap,
        breakdown,
        merge_preview,
    }
}

fn entity_snapshot(
    data: &InvestigationData,
    neighbors: &HashMap<Uuid, BTreeSet<Uuid>>,
    entity: &Entity,
) -> ResolutionStudioEntitySnapshot {
    let marking = effective_marking(data.investigation.marking, entity.marking());
    ResolutionStudioEntitySnapshot {
        id: entity.id,
        short_ref: entity.short_ref().to_string(),
        kind: entity.kind.as_str().to_string(),
        value: entity.value.clone(),
        label: entity.display_name().to_string(),
        marking,
        provenance: entity.provenance,
        provenance_badge: entity.provenance.badge().to_string(),
        identifier_summary: identifier_summary(entity),
        neighbor_count: neighbors
            .get(&entity.id)
            .map(|set| set.len() as u64)
            .unwrap_or(0),
    }
}

fn identifier_summary(entity: &Entity) -> Vec<ResolutionStudioField> {
    let mut fields: Vec<ResolutionStudioField> = entity
        .fields
        .iter()
        .filter(|(key, _)| *key != "marking")
        .map(|(key, value)| ResolutionStudioField {
            key: key.to_string(),
            value: value.to_string(),
        })
        .collect();
    fields.sort_by(|left, right| left.key.cmp(&right.key).then(left.value.cmp(&right.value)));
    fields.insert(
        0,
        ResolutionStudioField {
            key: "value".into(),
            value: entity.value.clone(),
        },
    );
    fields
}

fn score_breakdown(
    data: &InvestigationData,
    neighbors: &HashMap<Uuid, BTreeSet<Uuid>>,
    left: &Entity,
    right: &Entity,
    evidence: &[MatchEvidence],
) -> ResolutionStudioScoreBreakdown {
    let mut shared_identifiers = Vec::new();
    for item in evidence {
        match item {
            MatchEvidence::SharedIdentifier {
                key,
                canonical,
                left_value,
                right_value,
            } => shared_identifiers.push(ResolutionStudioSharedIdentifier {
                key: key.clone(),
                canonical: canonical.clone(),
                left_value: left_value.clone(),
                right_value: right_value.clone(),
            }),
            MatchEvidence::CanonicalValueMatch {
                kind,
                canonical,
                left_value,
                right_value,
            } => shared_identifiers.push(ResolutionStudioSharedIdentifier {
                key: kind.clone(),
                canonical: canonical.clone(),
                left_value: left_value.clone(),
                right_value: right_value.clone(),
            }),
            _ => {}
        }
    }
    if left.kind == right.kind && left.value == right.value {
        let already = shared_identifiers
            .iter()
            .any(|item| item.canonical == left.value);
        if !already {
            shared_identifiers.push(ResolutionStudioSharedIdentifier {
                key: "canonical_value".into(),
                canonical: left.value.clone(),
                left_value: left.value.clone(),
                right_value: right.value.clone(),
            });
        }
    }
    shared_identifiers.sort_by(|left_item, right_item| {
        left_item
            .key
            .cmp(&right_item.key)
            .then(left_item.canonical.cmp(&right_item.canonical))
    });

    let (field_matches, field_conflicts) = field_deltas(left, right);
    ResolutionStudioScoreBreakdown {
        shared_identifiers,
        name_similarity: name_similarity(left, right),
        shared_neighbors: shared_neighbor_summary(data, neighbors, left.id, right.id),
        field_matches,
        field_conflicts,
    }
}

fn field_deltas(
    left: &Entity,
    right: &Entity,
) -> (
    Vec<ResolutionStudioFieldDelta>,
    Vec<ResolutionStudioFieldDelta>,
) {
    let mut keys = BTreeSet::new();
    for (key, _) in left.fields.iter() {
        if key != "marking" {
            keys.insert(key.to_string());
        }
    }
    for (key, _) in right.fields.iter() {
        if key != "marking" {
            keys.insert(key.to_string());
        }
    }
    let mut matches = Vec::new();
    let mut conflicts = Vec::new();
    for key in keys {
        let left_value = left.fields.get(&key).map(str::to_string);
        let right_value = right.fields.get(&key).map(str::to_string);
        let delta = ResolutionStudioFieldDelta {
            key,
            left_value: left_value.clone(),
            right_value: right_value.clone(),
        };
        match (left_value.as_deref(), right_value.as_deref()) {
            (Some(left_text), Some(right_text)) if left_text == right_text => matches.push(delta),
            (Some(_), Some(_)) => conflicts.push(delta),
            _ => matches.push(delta),
        }
    }
    (matches, conflicts)
}

fn name_similarity(left: &Entity, right: &Entity) -> f64 {
    let left_tokens = name_tokens(left.display_name());
    let right_tokens = name_tokens(right.display_name());
    if left_tokens.is_empty() && right_tokens.is_empty() {
        return 0.0;
    }
    let intersection = left_tokens.intersection(&right_tokens).count() as f64;
    let union = left_tokens.union(&right_tokens).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        intersection / union
    }
}

fn name_tokens(raw: &str) -> BTreeSet<String> {
    raw.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

fn neighbor_index(data: &InvestigationData) -> HashMap<Uuid, BTreeSet<Uuid>> {
    let mut index: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for relationship in &data.relationships {
        if relationship.from_id == relationship.to_id {
            continue;
        }
        index
            .entry(relationship.from_id)
            .or_default()
            .insert(relationship.to_id);
        index
            .entry(relationship.to_id)
            .or_default()
            .insert(relationship.from_id);
    }
    index
}

fn shared_neighbor_summary(
    data: &InvestigationData,
    neighbors: &HashMap<Uuid, BTreeSet<Uuid>>,
    left: Uuid,
    right: Uuid,
) -> ResolutionStudioSharedNeighbors {
    let empty = BTreeSet::new();
    let left_neighbors = neighbors.get(&left).unwrap_or(&empty);
    let right_neighbors = neighbors.get(&right).unwrap_or(&empty);
    let mut shared: Vec<Uuid> = left_neighbors
        .intersection(right_neighbors)
        .copied()
        .filter(|id| *id != left && *id != right)
        .collect();
    shared.sort();
    let labels: HashMap<Uuid, String> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity.display_name().to_string()))
        .collect();
    let sample_neighbors = shared
        .iter()
        .take(5)
        .filter_map(|id| labels.get(id).cloned())
        .collect();
    ResolutionStudioSharedNeighbors {
        shared_count: shared.len() as u64,
        neighbor_ids: shared,
        sample_neighbors,
    }
}

fn merge_preview(
    data: &InvestigationData,
    left: &Entity,
    right: &Entity,
    breakdown: &ResolutionStudioScoreBreakdown,
) -> ResolutionStudioMergePreview {
    let labels: HashMap<Uuid, String> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity.display_name().to_string()))
        .collect();
    let mut consolidating_edges = Vec::new();
    for relationship in &data.relationships {
        let touches = relationship.from_id == left.id
            || relationship.to_id == left.id
            || relationship.from_id == right.id
            || relationship.to_id == right.id;
        if !touches {
            continue;
        }
        consolidating_edges.push(ResolutionStudioEdgePreview {
            relationship_id: relationship.id,
            kind: relationship.kind.clone(),
            from_id: relationship.from_id,
            to_id: relationship.to_id,
            from_label: labels
                .get(&relationship.from_id)
                .cloned()
                .unwrap_or_default(),
            to_label: labels.get(&relationship.to_id).cloned().unwrap_or_default(),
        });
    }
    consolidating_edges.sort_by(|left_edge, right_edge| {
        left_edge
            .kind
            .cmp(&right_edge.kind)
            .then(left_edge.from_id.cmp(&right_edge.from_id))
            .then(left_edge.to_id.cmp(&right_edge.to_id))
            .then(left_edge.relationship_id.cmp(&right_edge.relationship_id))
    });
    ResolutionStudioMergePreview {
        consolidating_fields: breakdown.field_matches.clone(),
        conflicting_fields: breakdown.field_conflicts.clone(),
        consolidating_edges,
        zero_writeback: true,
    }
}

fn collect_rejections(
    data: &InvestigationData,
    wanted_kind: Option<&EntityKind>,
) -> Vec<ResolutionStudioRejection> {
    let entities: HashMap<Uuid, &Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut rows = Vec::new();
    for rejection in &data.resolution_rejections {
        let Some(left) = entities.get(&rejection.entity_a).copied() else {
            continue;
        };
        let Some(right) = entities.get(&rejection.entity_b).copied() else {
            continue;
        };
        if !kind_matches(left, right, wanted_kind) {
            continue;
        }
        rows.push(rejection_row(rejection, left, right));
    }
    rows.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then(left.entity_a.cmp(&right.entity_a))
            .then(left.entity_b.cmp(&right.entity_b))
    });
    rows
}

fn rejection_row(
    rejection: &ResolutionRejection,
    left: &Entity,
    right: &Entity,
) -> ResolutionStudioRejection {
    ResolutionStudioRejection {
        entity_a: rejection.entity_a,
        entity_b: rejection.entity_b,
        label_a: left.display_name().to_string(),
        label_b: right.display_name().to_string(),
        kind_a: left.kind.as_str().to_string(),
        kind_b: right.kind.as_str().to_string(),
        reason: rejection.reason.clone(),
        created_at: rejection.created_at,
    }
}

fn collect_property_conflicts(
    data: &InvestigationData,
    wanted_kind: Option<&EntityKind>,
) -> Vec<ResolutionStudioPropertyConflict> {
    let assertions_by_id: HashMap<Uuid, &PropertyAssertion> = data
        .property_assertions
        .iter()
        .map(|assertion| (assertion.id, assertion))
        .collect();
    let mut rows = Vec::new();
    let mut entities: Vec<&Entity> = data.entities.iter().collect();
    entities.sort_by(|left, right| left.id.cmp(&right.id));
    for entity in entities {
        if let Some(wanted) = wanted_kind
            && entity.kind != *wanted
        {
            continue;
        }
        let conflicts = detect_property_conflicts(&data.property_assertions, &[entity.id]);
        for conflict in conflicts {
            let mut assertions = Vec::new();
            for item in conflict.assertions {
                let stored = assertions_by_id.get(&item.assertion_id).copied();
                assertions.push(ResolutionStudioConflictAssertion {
                    assertion_id: item.assertion_id,
                    entity_id: item.entity_id,
                    value: item.value,
                    provenance: item.provenance,
                    provenance_badge: item.provenance.badge().to_string(),
                    admiralty: stored.and_then(|assertion| {
                        assertion
                            .admiralty
                            .map(|rating| rating.as_str().to_string())
                    }),
                    confidence: item.confidence,
                    asserted_at: item.asserted_at,
                    source_id: item.source_id,
                    assertion_ref: item
                        .source_id
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| item.assertion_id.to_string()),
                });
            }
            rows.push(ResolutionStudioPropertyConflict {
                entity_id: entity.id,
                entity_label: entity.display_name().to_string(),
                entity_kind: entity.kind.as_str().to_string(),
                entity_marking: effective_marking(data.investigation.marking, entity.marking()),
                key: conflict.key,
                assertions,
            });
        }
    }
    rows.sort_by(|left, right| {
        left.entity_id
            .cmp(&right.entity_id)
            .then(left.key.cmp(&right.key))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AdmiraltyRating, Confidence, Fields, Investigation, PropertyAssertion, Provenance,
        Relationship,
    };
    use chrono::{TimeZone, Utc};

    fn stamp() -> Timestamp {
        Utc.with_ymd_and_hms(2024, 9, 18, 16, 0, 0)
            .single()
            .expect("stamp")
    }

    fn investigation(marking: Marking) -> Investigation {
        Investigation {
            id: Uuid::from_u128(1),
            name: "studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(),
            updated_at: stamp(),
        }
    }

    fn entity(id: u128, seq: i64, kind: EntityKind, value: &str, marking: Option<&str>) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.set("marking", marking);
        }
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq,
            kind: kind.clone(),
            value: kind.normalize_value(value),
            label: value.into(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields,
            source_ids: Vec::new(),
            created_at: stamp(),
            updated_at: stamp(),
        }
    }

    fn assertion(
        id: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        provenance: Provenance,
        admiralty: Option<AdmiraltyRating>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: "analyst".into(),
            asserted_at: stamp(),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty,
        }
    }

    fn relationship(id: u128, seq: i64, from: Uuid, to: Uuid) -> Relationship {
        Relationship {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq,
            from_id: from,
            to_id: to,
            kind: "associated_with".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(),
            valid_from: None,
            valid_to: None,
        }
    }

    fn fixture() -> InvestigationData {
        let mut data = InvestigationData::empty(investigation(Marking::TlpGreen));
        let mut left = entity(10, 1, EntityKind::Person, "Jordan Hale", Some("tlp:green"));
        left.fields.set("email", "jordan@examplecorp.com");
        left.fields.set("role", "analyst");
        let mut right = entity(11, 2, EntityKind::Person, "Hale, Jordan", Some("tlp:green"));
        right.fields.set("email", "jordan@examplecorp.com");
        right.fields.set("role", "operator");
        let hidden_left = entity(12, 3, EntityKind::Person, "Hidden Twin", Some("tlp:amber"));
        let hidden_right = entity(13, 4, EntityKind::Person, "Twin, Hidden", Some("tlp:amber"));
        let neighbor = entity(
            14,
            5,
            EntityKind::Organization,
            "Northbridge",
            Some("tlp:green"),
        );
        data.entities = vec![left, right, hidden_left, hidden_right, neighbor];
        data.relationships = vec![
            relationship(20, 1, Uuid::from_u128(10), Uuid::from_u128(14)),
            relationship(21, 2, Uuid::from_u128(11), Uuid::from_u128(14)),
        ];
        data.property_assertions = vec![
            assertion(
                30,
                Uuid::from_u128(10),
                "role",
                "analyst",
                Provenance::Collected,
                AdmiraltyRating::parse("A1").ok(),
            ),
            assertion(
                31,
                Uuid::from_u128(10),
                "role",
                "operator",
                Provenance::Agent,
                AdmiraltyRating::parse("C3").ok(),
            ),
        ];
        data
    }

    #[test]
    fn parse_min_score_accepts_unit_interval_and_rejects_out_of_range() {
        assert_eq!(
            parse_resolution_studio_min_score(None).expect("default"),
            0.0
        );
        assert_eq!(
            parse_resolution_studio_min_score(Some("0.8")).expect("ok"),
            0.8
        );
        assert!(parse_resolution_studio_min_score(Some("1.5")).is_err());
        assert!(parse_resolution_studio_min_score(Some("-0.1")).is_err());
        assert!(parse_resolution_studio_min_score(Some("nan")).is_err());
    }

    #[test]
    fn parse_entity_kind_rejects_unknown_values() {
        assert_eq!(
            parse_resolution_studio_entity_kind(Some("person")).expect("person"),
            Some(EntityKind::Person)
        );
        assert!(parse_resolution_studio_entity_kind(Some("spaceship")).is_err());
    }

    #[test]
    fn studio_scores_pairs_deterministically_and_never_writes() {
        let data = fixture();
        let before = data.clone();
        let view = build_resolution_studio(&data, &[], &ResolutionStudioOptions::default());
        assert_eq!(data, before, "studio assembly must not mutate the snapshot");
        assert!(view.kpis.never_auto_merge);
        assert!(view.kpis.reversible_v17_ledger);
        assert!(
            view.candidates
                .iter()
                .any(|candidate| candidate.left.label.contains("Jordan")
                    || candidate.right.label.contains("Jordan")),
            "{view:?}"
        );
        let jordan = view
            .candidates
            .iter()
            .find(|candidate| {
                candidate.left.id == Uuid::from_u128(10)
                    || candidate.right.id == Uuid::from_u128(10)
            })
            .expect("jordan pair");
        assert!(jordan.score >= 0.75, "{}", jordan.score);
        assert!(jordan.high_confidence);
        assert!(jordan.breakdown.name_similarity > 0.0);
        assert!(jordan.breakdown.shared_neighbors.shared_count >= 1);
        assert!(
            jordan
                .breakdown
                .field_conflicts
                .iter()
                .any(|delta| delta.key == "role")
        );
        assert!(jordan.merge_preview.zero_writeback);
        assert!(!jordan.merge_preview.consolidating_edges.is_empty());
        let again = build_resolution_studio(&data, &[], &ResolutionStudioOptions::default());
        assert_eq!(view.candidates, again.candidates);
    }

    #[test]
    fn studio_redacts_above_ceiling_pairs_and_conflicts() {
        let data = fixture();
        let view = build_resolution_studio(
            &data,
            &[],
            &ResolutionStudioOptions {
                max_marking: Some(Marking::TlpGreen),
                min_score: 0.0,
                entity_kind: None,
            },
        );
        let encoded = serde_json::to_string(&view).expect("json");
        assert!(
            !encoded.contains("Hidden Twin"),
            "amber labels leaked: {encoded}"
        );
        assert!(
            view.candidates.iter().all(|candidate| {
                candidate.left.marking != Marking::TlpAmber
                    && candidate.right.marking != Marking::TlpAmber
            }),
            "{view:?}"
        );
    }

    #[test]
    fn not_same_rejection_suppresses_candidate_and_lists_in_registry() {
        let mut data = fixture();
        data.resolution_rejections.push(ResolutionRejection {
            investigation_id: data.investigation.id,
            entity_a: Uuid::from_u128(10),
            entity_b: Uuid::from_u128(11),
            reason: Some("different operators".into()),
            created_at: stamp(),
        });
        let view = build_resolution_studio(&data, &[], &ResolutionStudioOptions::default());
        assert!(
            view.candidates.iter().all(|candidate| {
                let ids = [candidate.left.id, candidate.right.id];
                !(ids.contains(&Uuid::from_u128(10)) && ids.contains(&Uuid::from_u128(11)))
            }),
            "{view:?}"
        );
        assert_eq!(view.rejections.len(), 1);
        assert_eq!(
            view.rejections[0].reason.as_deref(),
            Some("different operators")
        );
        assert_eq!(view.kpis.not_same_rejection_count, 1);
    }

    #[test]
    fn property_conflicts_keep_provenance_and_admiralty() {
        let data = fixture();
        let view = build_resolution_studio(&data, &[], &ResolutionStudioOptions::default());
        let conflict = view
            .property_conflicts
            .iter()
            .find(|row| row.entity_id == Uuid::from_u128(10) && row.key == "role")
            .expect("role conflict");
        assert_eq!(conflict.assertions.len(), 2);
        let badges: Vec<&str> = conflict
            .assertions
            .iter()
            .map(|item| item.provenance_badge.as_str())
            .collect();
        assert!(badges.contains(&"COL"), "{badges:?}");
        assert!(badges.contains(&"AI"), "{badges:?}");
        assert!(
            conflict
                .assertions
                .iter()
                .any(|item| item.admiralty.as_deref() == Some("A1"))
        );
        assert_eq!(view.kpis.property_conflict_count, 1);
    }

    #[test]
    fn min_score_and_kind_filters_are_applied() {
        let data = fixture();
        let high = build_resolution_studio(
            &data,
            &[],
            &ResolutionStudioOptions {
                max_marking: None,
                min_score: 0.99,
                entity_kind: None,
            },
        );
        assert!(high.candidates.is_empty(), "{high:?}");
        let people = build_resolution_studio(
            &data,
            &[],
            &ResolutionStudioOptions {
                max_marking: None,
                min_score: 0.0,
                entity_kind: Some(EntityKind::Person),
            },
        );
        assert!(
            people.candidates.iter().all(
                |candidate| candidate.left.kind == "person" || candidate.right.kind == "person"
            )
        );
        let orgs = build_resolution_studio(
            &data,
            &[],
            &ResolutionStudioOptions {
                max_marking: None,
                min_score: 0.0,
                entity_kind: Some(EntityKind::Organization),
            },
        );
        assert!(orgs.candidates.is_empty(), "{orgs:?}");
    }
}
