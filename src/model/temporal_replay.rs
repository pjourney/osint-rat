//! Temporal Replay & Graph Evolution Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies the marking ceiling **first**, then optional `known_at` filtering,
//! and extracts keyframe timestamps only from post-redaction visible records so
//! above-ceiling identifiers never leak into counts, deltas, or frame clocks.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::graph_intel::connected_components;
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::relationship::Relationship;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for replay keyframes.
pub const MIN_TEMPORAL_REPLAY_FRAMES: usize = 2;

/// Inclusive upper bound for replay keyframes.
pub const MAX_TEMPORAL_REPLAY_FRAMES: usize = 48;

/// Default keyframe budget when `max_frames` is omitted.
pub const DEFAULT_TEMPORAL_REPLAY_FRAMES: usize = 24;

/// Cap on property-change rows emitted per frame delta.
pub const MAX_TEMPORAL_REPLAY_PROPERTY_CHANGES: usize = 64;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const GENERIC_FOCUS_NOT_FOUND: &str = "entity does not exist in this investigation";

/// Unvalidated query parameters for `GET …/temporal/replay`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct TemporalReplayRequest {
    #[serde(default)]
    pub max_frames: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub min_confidence: Option<String>,
    #[serde(default)]
    pub focus_entity_id: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated replay specification.
#[derive(Clone, Debug, PartialEq)]
pub struct TemporalReplaySpec {
    pub max_frames: usize,
    pub known_at: Option<Timestamp>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub kinds: Vec<String>,
    pub min_confidence: Option<f64>,
    pub focus_entity_id: Option<Uuid>,
    pub marking_ceiling: Option<Marking>,
}

impl Default for TemporalReplaySpec {
    fn default() -> Self {
        Self {
            max_frames: DEFAULT_TEMPORAL_REPLAY_FRAMES,
            known_at: None,
            from: None,
            to: None,
            kinds: Vec::new(),
            min_confidence: None,
            focus_entity_id: None,
            marking_ceiling: None,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemporalReplayError {
    BadRequest(String),
    NotFound(String),
}

impl TemporalReplayError {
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

impl std::fmt::Display for TemporalReplayError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for TemporalReplayError {}

/// Graph metrics for one historical keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayMetrics {
    pub entity_count: usize,
    pub relationship_count: usize,
    pub evidence_count: usize,
    pub hypothesis_count: usize,
    pub ai_only_entity_count: usize,
    pub connected_components: usize,
    pub density: f64,
    pub max_degree: usize,
}

/// One property key whose active values changed between frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalReplayPropertyChange {
    pub entity_id: Uuid,
    pub key: String,
    pub provenance: String,
    pub provenance_badge: String,
}

/// Deterministic delta from the previous keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayDelta {
    pub added_entities: Vec<Uuid>,
    pub removed_entities: Vec<Uuid>,
    pub added_relationships: Vec<Uuid>,
    pub removed_relationships: Vec<Uuid>,
    pub property_changes: Vec<TemporalReplayPropertyChange>,
    pub new_evidence_ids: Vec<Uuid>,
}

/// Compact node snapshot for one keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayNode {
    pub id: Uuid,
    pub label: String,
    pub kind: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub degree: usize,
    pub status: String,
    pub in_focus_neighborhood: bool,
}

/// Compact edge snapshot for one keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayEdge {
    pub id: Uuid,
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub kind: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub status: String,
}

/// One discrete historical keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayFrame {
    pub index: usize,
    pub timestamp: Timestamp,
    pub label: String,
    pub metrics: TemporalReplayMetrics,
    pub delta_from_prev: TemporalReplayDelta,
    pub nodes: Vec<TemporalReplayNode>,
    pub edges: Vec<TemporalReplayEdge>,
}

/// Provenance mix across the last visible frame.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalReplayProvenanceMix {
    pub collected: usize,
    pub external: usize,
    pub analyst: usize,
    pub analytical: usize,
    pub agent: usize,
}

/// Top-level replay summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplaySummary {
    pub total_frames: usize,
    pub peak_entities: usize,
    pub peak_relationships: usize,
    pub net_entity_growth: i64,
    pub net_relationship_growth: i64,
    pub most_active_frame_index: usize,
    pub provenance_mix: TemporalReplayProvenanceMix,
}

/// Full read-only temporal replay payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalReplayView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub known_at: Option<Timestamp>,
    pub window_start: Option<Timestamp>,
    pub window_end: Option<Timestamp>,
    pub total_candidate_timestamps: usize,
    pub downsampled: bool,
    pub summary: TemporalReplaySummary,
    pub frames: Vec<TemporalReplayFrame>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_temporal_replay_spec(
    request: &TemporalReplayRequest,
    known_at: Option<Timestamp>,
    from: Option<Timestamp>,
    to: Option<Timestamp>,
) -> Result<TemporalReplaySpec, TemporalReplayError> {
    let max_frames = parse_max_frames(request.max_frames.as_deref())?;
    if let (Some(start), Some(end)) = (from, to)
        && start > end
    {
        return Err(TemporalReplayError::bad_request(
            "from must not be after to",
        ));
    }
    let min_confidence = parse_replay_min_confidence(request.min_confidence.as_deref())?;
    let kinds = parse_kind_filter(request.kind.as_deref());
    let focus_entity_id = parse_focus_entity_id(request.focus_entity_id.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            TemporalReplayError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(TemporalReplaySpec {
        max_frames,
        known_at,
        from,
        to,
        kinds,
        min_confidence,
        focus_entity_id,
        marking_ceiling,
    })
}

/// Builds the read-only temporal replay view. Applies TLP redaction before timestamps.
pub fn build_temporal_replay(
    data: &InvestigationData,
    spec: &TemporalReplaySpec,
) -> Result<TemporalReplayView, TemporalReplayError> {
    if spec.max_frames < MIN_TEMPORAL_REPLAY_FRAMES || spec.max_frames > MAX_TEMPORAL_REPLAY_FRAMES
    {
        return Err(TemporalReplayError::bad_request(format!(
            "max_frames must be in {MIN_TEMPORAL_REPLAY_FRAMES}..={MAX_TEMPORAL_REPLAY_FRAMES}"
        )));
    }
    if let (Some(start), Some(end)) = (spec.from, spec.to)
        && start > end
    {
        return Err(TemporalReplayError::bad_request(
            "from must not be after to",
        ));
    }
    if let Some(min_confidence) = spec.min_confidence
        && (!min_confidence.is_finite() || !(0.0..=1.0).contains(&min_confidence))
    {
        return Err(TemporalReplayError::bad_request(
            "min_confidence must be a finite number in [0.0, 1.0]",
        ));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(TemporalReplayError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    if let Some(focus_id) = spec.focus_entity_id {
        let visible_focus = visible
            .entities
            .iter()
            .any(|entity| entity.id == focus_id && !visible.is_absorbed(entity.id));
        if !visible_focus {
            return Err(TemporalReplayError::not_found(GENERIC_FOCUS_NOT_FOUND));
        }
    }
    let (candidates, activity) = extract_candidate_timestamps(&visible, spec);
    let total_candidate_timestamps = candidates.len();
    let selected = downsample_timestamps(&candidates, &activity, spec.max_frames);
    let downsampled = selected.len() < total_candidate_timestamps;
    let mut frames = Vec::with_capacity(selected.len());
    let mut previous: Option<FrameState> = None;
    for (index, timestamp) in selected.iter().copied().enumerate() {
        let state = assemble_frame_state(&visible, spec, timestamp);
        let frame = render_frame(index, timestamp, &state, previous.as_ref(), spec);
        previous = Some(state);
        frames.push(frame);
    }
    let summary = summarize_frames(&frames);
    Ok(TemporalReplayView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        known_at: spec.known_at,
        window_start: spec.from.or_else(|| selected.first().copied()),
        window_end: spec.to.or_else(|| selected.last().copied()),
        total_candidate_timestamps,
        downsampled,
        summary,
        frames,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a replay payload to JSON for leak tests. Never panics.
pub fn temporal_replay_json_for_leak_check(view: &TemporalReplayView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_max_frames(raw: Option<&str>) -> Result<usize, TemporalReplayError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_TEMPORAL_REPLAY_FRAMES);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_TEMPORAL_REPLAY_FRAMES);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| TemporalReplayError::bad_request(format!("invalid max_frames {trimmed:?}")))?;
    if parsed < MIN_TEMPORAL_REPLAY_FRAMES as i64 || parsed > MAX_TEMPORAL_REPLAY_FRAMES as i64 {
        return Err(TemporalReplayError::bad_request(format!(
            "max_frames must be in {MIN_TEMPORAL_REPLAY_FRAMES}..={MAX_TEMPORAL_REPLAY_FRAMES}"
        )));
    }
    Ok(parsed as usize)
}

fn parse_replay_min_confidence(raw: Option<&str>) -> Result<Option<f64>, TemporalReplayError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed.parse().map_err(|_| {
        TemporalReplayError::bad_request(format!("invalid min_confidence {trimmed:?}"))
    })?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(TemporalReplayError::bad_request(
            "min_confidence must be a finite number in [0.0, 1.0]",
        ));
    }
    Ok(Some(value))
}

fn parse_kind_filter(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut kinds: Vec<String> = raw
        .split(',')
        .map(|part| part.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
        .filter(|part| !part.is_empty())
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

fn parse_focus_entity_id(raw: Option<&str>) -> Result<Option<Uuid>, TemporalReplayError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(trimmed)
        .map(Some)
        .map_err(|_| TemporalReplayError::not_found(GENERIC_FOCUS_NOT_FOUND))
}

fn prepare_visible_data(data: &InvestigationData, spec: &TemporalReplaySpec) -> InvestigationData {
    let redacted = match spec.marking_ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    };
    let mut visible = redacted;
    if let Some(ceiling) = spec.known_at {
        retain_records_known_at(&mut visible, ceiling);
    }
    visible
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
    for finding in &mut data.findings {
        finding
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
}

fn extract_candidate_timestamps(
    data: &InvestigationData,
    spec: &TemporalReplaySpec,
) -> (Vec<Timestamp>, BTreeMap<Timestamp, usize>) {
    let mut activity: BTreeMap<Timestamp, usize> = BTreeMap::new();
    for entity in &data.entities {
        if !kind_allowed(entity, spec) {
            continue;
        }
        bump_timestamp(&mut activity, entity.created_at, spec);
        if let Some(stamp) = parse_field_timestamp(entity, "valid_from") {
            bump_timestamp(&mut activity, stamp, spec);
        }
        if let Some(stamp) = parse_field_timestamp(entity, "valid_until")
            .or_else(|| parse_field_timestamp(entity, "valid_to"))
        {
            bump_timestamp(&mut activity, stamp, spec);
        }
    }
    let visible_entities: HashSet<Uuid> = data
        .entities
        .iter()
        .filter(|entity| kind_allowed(entity, spec))
        .map(|entity| entity.id)
        .collect();
    for relationship in &data.relationships {
        if !visible_entities.contains(&relationship.from_id)
            || !visible_entities.contains(&relationship.to_id)
        {
            continue;
        }
        bump_timestamp(&mut activity, relationship.created_at, spec);
        if let Some(stamp) = relationship.valid_from {
            bump_timestamp(&mut activity, stamp, spec);
        }
        if let Some(stamp) = relationship.valid_to {
            bump_timestamp(&mut activity, stamp, spec);
        }
    }
    for source in &data.sources {
        bump_timestamp(&mut activity, source.retrieved_at, spec);
    }
    for finding in &data.findings {
        bump_timestamp(&mut activity, finding.created_at, spec);
    }
    for assertion in &data.property_assertions {
        if !visible_entities.contains(&assertion.entity_id) {
            continue;
        }
        bump_timestamp(&mut activity, assertion.asserted_at, spec);
        if let Some(stamp) = assertion.valid_from {
            bump_timestamp(&mut activity, stamp, spec);
        }
        if let Some(stamp) = assertion.valid_to {
            bump_timestamp(&mut activity, stamp, spec);
        }
    }
    for hypothesis in &data.hypotheses {
        bump_timestamp(&mut activity, hypothesis.created_at, spec);
        bump_timestamp(&mut activity, hypothesis.updated_at, spec);
    }
    if activity.is_empty() {
        bump_timestamp(&mut activity, data.investigation.created_at, spec);
    }
    let timestamps: Vec<Timestamp> = activity.keys().copied().collect();
    (timestamps, activity)
}

fn bump_timestamp(
    activity: &mut BTreeMap<Timestamp, usize>,
    stamp: Timestamp,
    spec: &TemporalReplaySpec,
) {
    if !timestamp_in_window(stamp, spec) {
        return;
    }
    *activity.entry(stamp).or_insert(0) += 1;
}

fn timestamp_in_window(stamp: Timestamp, spec: &TemporalReplaySpec) -> bool {
    if spec.known_at.is_some_and(|ceiling| stamp > ceiling) {
        return false;
    }
    if spec.from.is_some_and(|start| stamp < start) {
        return false;
    }
    if spec.to.is_some_and(|end| stamp > end) {
        return false;
    }
    true
}

fn parse_field_timestamp(entity: &Entity, key: &str) -> Option<Timestamp> {
    let raw = entity.fields.get(key)?;
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|parsed| parsed.with_timezone(&Utc))
}

fn downsample_timestamps(
    timestamps: &[Timestamp],
    activity: &BTreeMap<Timestamp, usize>,
    max_frames: usize,
) -> Vec<Timestamp> {
    if timestamps.len() <= max_frames {
        return timestamps.to_vec();
    }
    let mut selected: BTreeSet<Timestamp> = BTreeSet::new();
    if let Some(first) = timestamps.first() {
        selected.insert(*first);
    }
    if let Some(last) = timestamps.last() {
        selected.insert(*last);
    }
    let interior: Vec<Timestamp> = timestamps
        .iter()
        .copied()
        .filter(|stamp| Some(stamp) != timestamps.first() && Some(stamp) != timestamps.last())
        .collect();
    let remaining = max_frames.saturating_sub(selected.len());
    let activity_slots = remaining / 2;
    let mut ranked = interior.clone();
    ranked.sort_by_key(|stamp| {
        (
            std::cmp::Reverse(activity.get(stamp).copied().unwrap_or(0)),
            *stamp,
        )
    });
    for stamp in ranked.into_iter().take(activity_slots) {
        selected.insert(stamp);
    }
    let even_slots = max_frames.saturating_sub(selected.len());
    if even_slots > 0 && timestamps.len() > 1 {
        for slot in 1..=even_slots {
            let index = slot * (timestamps.len() - 1) / (even_slots + 1);
            if let Some(stamp) = timestamps.get(index) {
                selected.insert(*stamp);
            }
        }
    }
    if selected.len() < max_frames {
        for stamp in timestamps {
            if selected.len() >= max_frames {
                break;
            }
            selected.insert(*stamp);
        }
    }
    selected.into_iter().take(max_frames).collect()
}

#[derive(Clone)]
struct FrameState {
    entities: Vec<Entity>,
    relationships: Vec<Relationship>,
    evidence_ids: Vec<Uuid>,
    hypothesis_count: usize,
    property_values: BTreeMap<(Uuid, String), (BTreeSet<String>, Provenance)>,
    snapshot: InvestigationData,
}

fn assemble_frame_state(
    visible: &InvestigationData,
    spec: &TemporalReplaySpec,
    timestamp: Timestamp,
) -> FrameState {
    let mut known = visible.clone();
    known
        .entities
        .retain(|entity| entity.created_at <= timestamp);
    known
        .findings
        .retain(|finding| finding.created_at <= timestamp);
    known
        .sources
        .retain(|source| source.retrieved_at <= timestamp);
    known
        .hypotheses
        .retain(|hypothesis| hypothesis.created_at <= timestamp);
    let kept_entities: HashSet<Uuid> = known.entities.iter().map(|entity| entity.id).collect();
    known.relationships.retain(|relationship| {
        kept_entities.contains(&relationship.from_id) && kept_entities.contains(&relationship.to_id)
    });
    known
        .property_assertions
        .retain(|assertion| kept_entities.contains(&assertion.entity_id));
    let snap = snapshot_as_of(
        &known,
        TemporalQuery::new(timestamp, spec.known_at.or(Some(timestamp))),
    );
    let mut entities: Vec<Entity> = snap
        .entities
        .iter()
        .filter(|entity| !snap.is_absorbed(entity.id) && kind_allowed(entity, spec))
        .cloned()
        .collect();
    let entity_ids: HashSet<Uuid> = entities.iter().map(|entity| entity.id).collect();
    let mut relationships: Vec<Relationship> = snap
        .relationships
        .iter()
        .filter(|relationship| {
            entity_ids.contains(&relationship.from_id) && entity_ids.contains(&relationship.to_id)
        })
        .cloned()
        .collect();
    if let Some(min_confidence) = spec.min_confidence {
        relationships.retain(|relationship| {
            confidence_score(relationship.confidence).is_some_and(|score| score >= min_confidence)
        });
        entities.retain(|entity| {
            entity_confidence(&relationships, entity.id)
                .is_some_and(|score| score >= min_confidence)
        });
        let kept: HashSet<Uuid> = entities.iter().map(|entity| entity.id).collect();
        relationships.retain(|relationship| {
            kept.contains(&relationship.from_id) && kept.contains(&relationship.to_id)
        });
    }
    entities.sort_by_key(|entity| entity.id);
    relationships.sort_by_key(|relationship| relationship.id);
    let mut evidence_ids: Vec<Uuid> = snap
        .sources
        .iter()
        .map(|source| source.id)
        .chain(snap.findings.iter().map(|finding| finding.id))
        .collect();
    evidence_ids.sort();
    evidence_ids.dedup();
    let property_values = active_property_map(&snap.property_assertions, spec.known_at);
    let mut snapshot = snap;
    snapshot.entities = entities.clone();
    snapshot.relationships = relationships.clone();
    FrameState {
        entities,
        relationships,
        evidence_ids,
        hypothesis_count: snapshot.hypotheses.len(),
        property_values,
        snapshot,
    }
}

fn render_frame(
    index: usize,
    timestamp: Timestamp,
    state: &FrameState,
    previous: Option<&FrameState>,
    spec: &TemporalReplaySpec,
) -> TemporalReplayFrame {
    let degrees = undirected_degrees(&state.relationships);
    let focus_neighborhood = focus_neighborhood_ids(state, spec.focus_entity_id);
    let previous_entities: HashSet<Uuid> = previous
        .map(|frame| frame.entities.iter().map(|entity| entity.id).collect())
        .unwrap_or_default();
    let previous_relationships: HashSet<Uuid> = previous
        .map(|frame| {
            frame
                .relationships
                .iter()
                .map(|relationship| relationship.id)
                .collect()
        })
        .unwrap_or_default();
    let previous_degrees = previous
        .map(|frame| undirected_degrees(&frame.relationships))
        .unwrap_or_default();
    let mut nodes: Vec<TemporalReplayNode> = state
        .entities
        .iter()
        .map(|entity| {
            let degree = degrees.get(&entity.id).copied().unwrap_or(0);
            let status = node_status(
                entity.id,
                degree,
                previous,
                &previous_entities,
                &previous_degrees,
                state,
            );
            TemporalReplayNode {
                id: entity.id,
                label: entity.display_name().to_string(),
                kind: entity.kind.as_str().to_string(),
                provenance: entity.provenance.as_str().to_string(),
                provenance_badge: entity.provenance.badge().to_string(),
                confidence: node_confidence_label(&state.relationships, entity.id),
                degree,
                status,
                in_focus_neighborhood: focus_neighborhood.contains(&entity.id),
            }
        })
        .collect();
    nodes.sort_by_key(|node| node.id);
    let mut edges: Vec<TemporalReplayEdge> = state
        .relationships
        .iter()
        .map(|relationship| TemporalReplayEdge {
            id: relationship.id,
            source_id: relationship.from_id,
            target_id: relationship.to_id,
            kind: relationship.kind.clone(),
            provenance: relationship.provenance.as_str().to_string(),
            provenance_badge: relationship.provenance.badge().to_string(),
            confidence: relationship.confidence.as_str().to_string(),
            status: if previous.is_none() || !previous_relationships.contains(&relationship.id) {
                "added".to_string()
            } else {
                "persisted".to_string()
            },
        })
        .collect();
    edges.sort_by_key(|edge| edge.id);
    let metrics = compute_metrics(state, &degrees);
    let delta = compute_delta(state, previous);
    let label = format!(
        "t{index} · {}e/{}r · +{}/-{}",
        metrics.entity_count,
        metrics.relationship_count,
        delta.added_entities.len() + delta.added_relationships.len(),
        delta.removed_entities.len() + delta.removed_relationships.len()
    );
    TemporalReplayFrame {
        index,
        timestamp,
        label,
        metrics,
        delta_from_prev: delta,
        nodes,
        edges,
    }
}

fn node_status(
    entity_id: Uuid,
    degree: usize,
    previous: Option<&FrameState>,
    previous_entities: &HashSet<Uuid>,
    previous_degrees: &HashMap<Uuid, usize>,
    state: &FrameState,
) -> String {
    let Some(previous) = previous else {
        return "added".to_string();
    };
    if !previous_entities.contains(&entity_id) {
        return "added".to_string();
    }
    let previous_degree = previous_degrees.get(&entity_id).copied().unwrap_or(0);
    if previous_degree != degree
        || property_fingerprint(previous, entity_id) != property_fingerprint(state, entity_id)
    {
        return "changed".to_string();
    }
    "persisted".to_string()
}

fn property_fingerprint(state: &FrameState, entity_id: Uuid) -> Vec<(String, Vec<String>)> {
    let mut rows: Vec<(String, Vec<String>)> = state
        .property_values
        .iter()
        .filter(|((id, _), _)| *id == entity_id)
        .map(|((_, key), (values, _))| (key.clone(), values.iter().cloned().collect()))
        .collect();
    rows.sort_by_key(|row| row.0.clone());
    rows
}

fn compute_metrics(state: &FrameState, degrees: &HashMap<Uuid, usize>) -> TemporalReplayMetrics {
    let entity_count = state.entities.len();
    let relationship_count = state.relationships.len();
    let components = connected_components(&state.snapshot);
    let density = graph_density(entity_count, relationship_count);
    let max_degree = degrees.values().copied().max().unwrap_or(0);
    let ai_only_entity_count = state
        .entities
        .iter()
        .filter(|entity| entity.provenance == Provenance::Agent)
        .count();
    TemporalReplayMetrics {
        entity_count,
        relationship_count,
        evidence_count: state.evidence_ids.len(),
        hypothesis_count: state.hypothesis_count,
        ai_only_entity_count,
        connected_components: components.total_components,
        density,
        max_degree,
    }
}

fn graph_density(entity_count: usize, relationship_count: usize) -> f64 {
    if entity_count < 2 {
        return 0.0;
    }
    let possible = (entity_count * (entity_count - 1)) as f64;
    ((relationship_count as f64) / possible).clamp(0.0, 1.0)
}

fn compute_delta(state: &FrameState, previous: Option<&FrameState>) -> TemporalReplayDelta {
    let current_entities: BTreeSet<Uuid> = state.entities.iter().map(|entity| entity.id).collect();
    let current_relationships: BTreeSet<Uuid> = state
        .relationships
        .iter()
        .map(|relationship| relationship.id)
        .collect();
    let current_evidence: BTreeSet<Uuid> = state.evidence_ids.iter().copied().collect();
    let (previous_entities, previous_relationships, previous_evidence, previous_properties) =
        match previous {
            Some(frame) => (
                frame
                    .entities
                    .iter()
                    .map(|entity| entity.id)
                    .collect::<BTreeSet<_>>(),
                frame
                    .relationships
                    .iter()
                    .map(|relationship| relationship.id)
                    .collect::<BTreeSet<_>>(),
                frame.evidence_ids.iter().copied().collect::<BTreeSet<_>>(),
                frame.property_values.clone(),
            ),
            None => (
                BTreeSet::new(),
                BTreeSet::new(),
                BTreeSet::new(),
                BTreeMap::new(),
            ),
        };
    let added_entities: Vec<Uuid> = current_entities
        .difference(&previous_entities)
        .copied()
        .collect();
    let removed_entities: Vec<Uuid> = previous_entities
        .difference(&current_entities)
        .copied()
        .collect();
    let added_relationships: Vec<Uuid> = current_relationships
        .difference(&previous_relationships)
        .copied()
        .collect();
    let removed_relationships: Vec<Uuid> = previous_relationships
        .difference(&current_relationships)
        .copied()
        .collect();
    let new_evidence_ids: Vec<Uuid> = current_evidence
        .difference(&previous_evidence)
        .copied()
        .collect();
    let mut property_changes = Vec::new();
    let mut keys: BTreeSet<(Uuid, String)> = BTreeSet::new();
    keys.extend(state.property_values.keys().cloned());
    keys.extend(previous_properties.keys().cloned());
    for key in keys {
        let left = previous_properties.get(&key).map(|row| &row.0);
        let right = state.property_values.get(&key).map(|row| &row.0);
        if left != right {
            let provenance = state
                .property_values
                .get(&key)
                .map(|row| row.1)
                .or_else(|| previous_properties.get(&key).map(|row| row.1))
                .unwrap_or(Provenance::Analyst);
            property_changes.push(TemporalReplayPropertyChange {
                entity_id: key.0,
                key: key.1,
                provenance: provenance.as_str().to_string(),
                provenance_badge: provenance.badge().to_string(),
            });
        }
    }
    property_changes.sort_by_key(|change| (change.entity_id, change.key.clone()));
    property_changes.truncate(MAX_TEMPORAL_REPLAY_PROPERTY_CHANGES);
    TemporalReplayDelta {
        added_entities,
        removed_entities,
        added_relationships,
        removed_relationships,
        property_changes,
        new_evidence_ids,
    }
}

fn summarize_frames(frames: &[TemporalReplayFrame]) -> TemporalReplaySummary {
    let total_frames = frames.len();
    let peak_entities = frames
        .iter()
        .map(|frame| frame.metrics.entity_count)
        .max()
        .unwrap_or(0);
    let peak_relationships = frames
        .iter()
        .map(|frame| frame.metrics.relationship_count)
        .max()
        .unwrap_or(0);
    let first_entities = frames
        .first()
        .map(|frame| frame.metrics.entity_count)
        .unwrap_or(0) as i64;
    let last_entities = frames
        .last()
        .map(|frame| frame.metrics.entity_count)
        .unwrap_or(0) as i64;
    let first_relationships = frames
        .first()
        .map(|frame| frame.metrics.relationship_count)
        .unwrap_or(0) as i64;
    let last_relationships = frames
        .last()
        .map(|frame| frame.metrics.relationship_count)
        .unwrap_or(0) as i64;
    let mut most_active_frame_index = 0;
    let mut best_activity = 0usize;
    for frame in frames {
        let activity = frame.delta_from_prev.added_entities.len()
            + frame.delta_from_prev.removed_entities.len()
            + frame.delta_from_prev.added_relationships.len()
            + frame.delta_from_prev.removed_relationships.len()
            + frame.delta_from_prev.property_changes.len()
            + frame.delta_from_prev.new_evidence_ids.len();
        if activity > best_activity {
            best_activity = activity;
            most_active_frame_index = frame.index;
        }
    }
    let mut provenance_mix = TemporalReplayProvenanceMix::default();
    if let Some(last) = frames.last() {
        for node in &last.nodes {
            match node.provenance_badge.as_str() {
                "COL" => provenance_mix.collected += 1,
                "EXT" => provenance_mix.external += 1,
                "AI" => provenance_mix.agent += 1,
                _ if node.provenance == "analytical" => provenance_mix.analytical += 1,
                _ => provenance_mix.analyst += 1,
            }
        }
    }
    TemporalReplaySummary {
        total_frames,
        peak_entities,
        peak_relationships,
        net_entity_growth: last_entities - first_entities,
        net_relationship_growth: last_relationships - first_relationships,
        most_active_frame_index,
        provenance_mix,
    }
}

fn kind_allowed(entity: &Entity, spec: &TemporalReplaySpec) -> bool {
    if spec.kinds.is_empty() {
        return true;
    }
    spec.kinds.iter().any(|kind| {
        kind == entity.kind.as_str() || kind == &entity.kind.label().to_ascii_lowercase()
    })
}

fn confidence_score(confidence: Confidence) -> Option<f64> {
    match confidence {
        Confidence::Unknown => None,
        Confidence::Low => Some(0.25),
        Confidence::Medium => Some(0.65),
        Confidence::High => Some(0.85),
        Confidence::Confirmed => Some(1.0),
    }
}

fn entity_confidence(relationships: &[Relationship], entity_id: Uuid) -> Option<f64> {
    let mut best: Option<f64> = None;
    for relationship in relationships {
        if relationship.from_id != entity_id && relationship.to_id != entity_id {
            continue;
        }
        if let Some(score) = confidence_score(relationship.confidence) {
            best = Some(best.map_or(score, |current| current.max(score)));
        }
    }
    best
}

fn node_confidence_label(relationships: &[Relationship], entity_id: Uuid) -> String {
    let mut best = Confidence::Unknown;
    for relationship in relationships {
        if relationship.from_id != entity_id && relationship.to_id != entity_id {
            continue;
        }
        if confidence_rank(relationship.confidence) > confidence_rank(best) {
            best = relationship.confidence;
        }
    }
    best.as_str().to_string()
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

fn undirected_degrees(relationships: &[Relationship]) -> HashMap<Uuid, usize> {
    let mut neighbors: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for relationship in relationships {
        neighbors
            .entry(relationship.from_id)
            .or_default()
            .insert(relationship.to_id);
        neighbors
            .entry(relationship.to_id)
            .or_default()
            .insert(relationship.from_id);
    }
    neighbors
        .into_iter()
        .map(|(id, set)| (id, set.len()))
        .collect()
}

fn focus_neighborhood_ids(state: &FrameState, focus: Option<Uuid>) -> HashSet<Uuid> {
    let Some(focus) = focus else {
        return HashSet::new();
    };
    let mut ids = HashSet::new();
    ids.insert(focus);
    for relationship in &state.relationships {
        if relationship.from_id == focus {
            ids.insert(relationship.to_id);
        }
        if relationship.to_id == focus {
            ids.insert(relationship.from_id);
        }
    }
    ids
}

fn active_property_map(
    assertions: &[PropertyAssertion],
    known_at: Option<Timestamp>,
) -> BTreeMap<(Uuid, String), (BTreeSet<String>, Provenance)> {
    let mut map: BTreeMap<(Uuid, String), (BTreeSet<String>, Provenance)> = BTreeMap::new();
    for assertion in assertions {
        let is_active = match known_at {
            Some(known_at) => {
                assertion.asserted_at <= known_at
                    && !matches!(
                        assertion.superseded_at,
                        Some(superseded_at) if superseded_at <= known_at
                    )
            }
            None => assertion.is_active(),
        };
        if !is_active {
            continue;
        }
        let entry = map
            .entry((assertion.entity_id, assertion.key.clone()))
            .or_insert_with(|| (BTreeSet::new(), assertion.provenance));
        entry.0.insert(assertion.value.clone());
        entry.1 = assertion.provenance;
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::admiralty::AdmiraltyRating;
    use crate::model::common::Fields;
    use crate::model::entity::EntityKind;
    use crate::model::finding::Finding;
    use crate::model::hypothesis::{Hypothesis, HypothesisStatus};
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::source::{Source, SourceKind};

    fn stamp(day: u32) -> Timestamp {
        DateTime::parse_from_rfc3339(&format!("2024-01-{day:02}T00:00:00Z"))
            .expect("stamp")
            .with_timezone(&Utc)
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
            title: "dns lookup".into(),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: "dns observed records".into(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        provenance: Provenance,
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
            source_ids: Vec::new(),
            created_at,
            updated_at: created_at,
        }
    }

    fn relate(
        data: &InvestigationData,
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        created_at: Timestamp,
        provenance: Provenance,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id,
            to_id,
            kind: "resolves_to".into(),
            provenance,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at,
            valid_from: Some(created_at),
            valid_to: None,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "replay-case", Marking::TlpGreen);
        data.sources.push(source(&data, 10, stamp(1)));
        data.sources.push(source(&data, 11, stamp(3)));
        data.entities.push(entity(
            &data,
            1,
            "alpha.example",
            Provenance::Collected,
            None,
            stamp(1),
        ));
        data.entities.push(entity(
            &data,
            2,
            "beta.example",
            Provenance::Collected,
            None,
            stamp(2),
        ));
        data.entities.push(entity(
            &data,
            3,
            "gamma.example",
            Provenance::Agent,
            None,
            stamp(3),
        ));
        data.entities.push(entity(
            &data,
            4,
            "secret-red.example",
            Provenance::Collected,
            Some("tlp:red"),
            stamp(2),
        ));
        let alpha = data.entities[0].id;
        let beta = data.entities[1].id;
        let gamma = data.entities[2].id;
        let red = data.entities[3].id;
        data.relationships.push(relate(
            &data,
            1,
            alpha,
            beta,
            stamp(2),
            Provenance::Collected,
        ));
        data.relationships
            .push(relate(&data, 2, beta, gamma, stamp(3), Provenance::Agent));
        data.relationships.push(relate(
            &data,
            3,
            alpha,
            red,
            stamp(2),
            Provenance::Collected,
        ));
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(400),
            investigation_id: data.investigation.id,
            entity_id: alpha,
            key: "registrar".into(),
            value: "Example Registrar".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: Some(Uuid::from_u128(10)),
            asserted_by: "dns".into(),
            asserted_at: stamp(1),
            superseded_at: Some(stamp(3)),
            superseded_by: Some(Uuid::from_u128(401)),
            valid_from: None,
            valid_to: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(401),
            investigation_id: data.investigation.id,
            entity_id: alpha,
            key: "registrar".into(),
            value: "Other Registrar".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: "analyst".into(),
            asserted_at: stamp(3),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        data.findings.push(Finding {
            id: Uuid::from_u128(500),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "alpha resolves".into(),
            details: String::new(),
            confidence: Confidence::High,
            provenance: Provenance::Collected,
            source_ids: vec![Uuid::from_u128(10)],
            marking: Marking::Unmarked,
            admiralty: None,
            created_at: stamp(1),
            updated_at: stamp(1),
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(600),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "shared operator".into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::Unmarked,
            provenance: Provenance::Analyst,
            created_at: stamp(3),
            updated_at: stamp(3),
        });
        data
    }

    fn default_spec() -> TemporalReplaySpec {
        TemporalReplaySpec::default()
    }

    #[test]
    fn replay_is_deterministic_and_tracks_growth() {
        let data = seeded_case();
        let first = build_temporal_replay(&data, &default_spec()).expect("replay");
        let second = build_temporal_replay(&data, &default_spec()).expect("replay");
        assert_eq!(first, second);
        assert!(first.frames.len() >= 2);
        assert_eq!(first.summary.total_frames, first.frames.len());
        assert!(first.summary.peak_entities >= 3);
        assert!(first.summary.net_entity_growth >= 1);
        let last = first.frames.last().expect("last");
        assert!(last.nodes.iter().any(|node| node.provenance_badge == "AI"));
        assert!(last.edges.iter().any(|edge| edge.provenance_badge == "AI"));
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
    }

    #[test]
    fn tlp_redacts_before_keyframe_extraction() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let view = build_temporal_replay(&data, &spec).expect("redacted");
        let json = temporal_replay_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(104).to_string()));
        assert!(!json.contains(&Uuid::from_u128(303).to_string()));
        for frame in &view.frames {
            assert!(
                frame
                    .nodes
                    .iter()
                    .all(|node| node.label != "secret-red.example")
            );
        }
    }

    #[test]
    fn investigation_above_ceiling_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = build_temporal_replay(&data, &spec).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn hidden_or_invalid_focus_entity_is_generic_404() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        spec.focus_entity_id = Some(Uuid::from_u128(104));
        let hidden = build_temporal_replay(&data, &spec).expect_err("hidden focus");
        assert!(hidden.is_not_found());
        spec.focus_entity_id = Some(Uuid::from_u128(999));
        let missing = build_temporal_replay(&data, &spec).expect_err("missing focus");
        assert_eq!(hidden.to_string(), missing.to_string());
        let invalid = parse_focus_entity_id(Some("not-a-uuid")).expect_err("invalid");
        assert!(invalid.is_not_found());
        assert_eq!(invalid.to_string(), GENERIC_FOCUS_NOT_FOUND);
    }

    #[test]
    fn focus_neighborhood_marks_one_hop_neighbors() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.focus_entity_id = Some(Uuid::from_u128(101));
        let view = build_temporal_replay(&data, &spec).expect("focus");
        let last = view.frames.last().expect("last");
        let alpha = last
            .nodes
            .iter()
            .find(|node| node.id == Uuid::from_u128(101))
            .expect("alpha");
        assert!(alpha.in_focus_neighborhood);
        assert!(
            last.nodes
                .iter()
                .any(|node| node.id == Uuid::from_u128(102) && node.in_focus_neighborhood)
        );
    }

    #[test]
    fn max_frames_and_window_and_confidence_are_validated() {
        assert!(parse_max_frames(Some("1")).is_err());
        assert!(parse_max_frames(Some("49")).is_err());
        assert!(parse_max_frames(Some("nope")).is_err());
        assert_eq!(parse_max_frames(Some("24")).expect("ok"), 24);
        assert!(parse_replay_min_confidence(Some("1.5")).is_err());
        assert!(parse_replay_min_confidence(Some("NaN")).is_err());
        let request = TemporalReplayRequest {
            from: Some(stamp(4).to_rfc3339()),
            to: Some(stamp(1).to_rfc3339()),
            ..TemporalReplayRequest::default()
        };
        let error = validate_temporal_replay_spec(&request, None, Some(stamp(4)), Some(stamp(1)))
            .expect_err("window");
        assert!(!error.is_not_found());
    }

    #[test]
    fn downsampling_preserves_first_last_and_is_bounded() {
        let mut data = empty_case(2, "dense", Marking::TlpClear);
        for day in 1..=40 {
            data.entities.push(entity(
                &data,
                day,
                &format!("n{day}.example"),
                Provenance::Collected,
                None,
                stamp(1),
            ));
        }
        // Spread unique timestamps across January by rewriting created_at with hour offsets.
        for (index, entity) in data.entities.iter_mut().enumerate() {
            entity.created_at = stamp(1) + chrono::Duration::hours(index as i64);
            entity.updated_at = entity.created_at;
        }
        let mut spec = default_spec();
        spec.max_frames = 8;
        let view = build_temporal_replay(&data, &spec).expect("downsampled");
        assert!(view.downsampled);
        assert!(view.frames.len() <= 8);
        let first = view.frames.first().expect("first").timestamp;
        let last = view.frames.last().expect("last").timestamp;
        assert!(first < last);
        let again = build_temporal_replay(&data, &spec).expect("again");
        assert_eq!(view.frames, again.frames);
    }

    #[test]
    fn known_at_hides_later_records_from_every_frame() {
        let data = seeded_case();
        let mut spec = default_spec();
        spec.known_at = Some(stamp(2));
        let view = build_temporal_replay(&data, &spec).expect("known");
        let json = temporal_replay_json_for_leak_check(&view);
        assert!(!json.contains("gamma.example"));
        assert!(!json.contains(&Uuid::from_u128(103).to_string()));
        for frame in &view.frames {
            assert!(frame.metrics.hypothesis_count == 0);
            assert!(
                frame
                    .nodes
                    .iter()
                    .all(|node| node.id != Uuid::from_u128(103))
            );
        }
    }

    #[test]
    fn property_supersede_appears_as_changed_node() {
        let data = seeded_case();
        let view = build_temporal_replay(&data, &default_spec()).expect("replay");
        let changed = view.frames.iter().any(|frame| {
            frame
                .delta_from_prev
                .property_changes
                .iter()
                .any(|change| change.key == "registrar" && change.provenance_badge == "ANL")
        });
        assert!(changed);
    }
}
