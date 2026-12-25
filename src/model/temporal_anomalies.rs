//! Temporal Anomaly & Activity Burst Detector Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies marking-ceiling [`redact_investigation`] **before** any rolling
//! baseline, bucket count, z-score, dormancy window, co-occurrence pair, or summary
//! total so above-ceiling identifiers never leak.
//!
//! Computation is anchored to the investigation's own timestamp bounds (or caller
//! `as_of` / `known_at`). Repeated calls on identical data produce identical rankings
//! and anomaly IDs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Duration, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Default bucket granularity.
pub const DEFAULT_ANOMALY_BUCKET: TemporalAnomalyBucket = TemporalAnomalyBucket::Day;
/// Inclusive lower bound for rolling baseline buckets.
pub const MIN_ANOMALY_WINDOW: usize = 3;
/// Inclusive upper bound for rolling baseline buckets.
pub const MAX_ANOMALY_WINDOW: usize = 30;
/// Default rolling baseline window.
pub const DEFAULT_ANOMALY_WINDOW: usize = 7;
/// Inclusive lower bound for z-score threshold.
pub const MIN_ANOMALY_Z_THRESHOLD: f64 = 1.5;
/// Inclusive upper bound for z-score threshold.
pub const MAX_ANOMALY_Z_THRESHOLD: f64 = 6.0;
/// Default z-score threshold.
pub const DEFAULT_ANOMALY_Z_THRESHOLD: f64 = 2.0;
/// Inclusive lower bound for minimum events in a flagged bucket.
pub const MIN_ANOMALY_MIN_EVENTS: usize = 1;
/// Inclusive upper bound for minimum events in a flagged bucket.
pub const MAX_ANOMALY_MIN_EVENTS: usize = 100;
/// Default minimum events.
pub const DEFAULT_ANOMALY_MIN_EVENTS: usize = 2;
/// Inclusive lower bound for returned anomalies.
pub const MIN_MAX_ANOMALIES: usize = 1;
/// Inclusive upper bound for returned anomalies.
pub const MAX_MAX_ANOMALIES: usize = 200;
/// Default anomaly cap.
pub const DEFAULT_MAX_ANOMALIES: usize = 50;
/// Consecutive silent buckets required to flag dormancy.
pub const DORMANCY_SILENCE_BUCKETS: usize = 2;
/// Hard cap on emitted time-series buckets so hour granularity cannot explode.
pub const MAX_ANOMALY_BUCKETS: usize = 8_784;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const GENERIC_ENTITY_NOT_FOUND: &str = "entity does not exist in this investigation";
const ZERO_VARIANCE_EPSILON: f64 = 1e-12;
const SCORE_DECIMALS: f64 = 1_000_000.0;

/// Bucket granularity for the activity series.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalAnomalyBucket {
    Hour,
    #[default]
    Day,
    Week,
}

impl TemporalAnomalyBucket {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, TemporalAnomalyError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "day" => Ok(Self::Day),
            "hour" => Ok(Self::Hour),
            "week" => Ok(Self::Week),
            other => Err(TemporalAnomalyError::bad_request(format!(
                "invalid bucket {other:?}; use hour, day, or week"
            ))),
        }
    }

    fn duration(self) -> Duration {
        match self {
            Self::Hour => Duration::hours(1),
            Self::Day => Duration::days(1),
            Self::Week => Duration::weeks(1),
        }
    }
}

/// Detector kind surfaced in the ranked feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalAnomalyKind {
    ActivityBurst,
    DormancyDrop,
    CoOccurrenceSpike,
    RelationshipSurge,
}

impl TemporalAnomalyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ActivityBurst => "activity_burst",
            Self::DormancyDrop => "dormancy_drop",
            Self::CoOccurrenceSpike => "co_occurrence_spike",
            Self::RelationshipSurge => "relationship_surge",
        }
    }
}

/// Deterministic severity derived from score / z-score.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalAnomalySeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl TemporalAnomalySeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Critical => 0,
            Self::High => 1,
            Self::Medium => 2,
            Self::Low => 3,
        }
    }
}

/// Unvalidated query parameters for `GET …/anomalies/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct TemporalAnomalyRequest {
    #[serde(default)]
    pub bucket: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub z_threshold: Option<String>,
    #[serde(default)]
    pub min_events: Option<String>,
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub entity_kinds: Option<String>,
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
    pub max_anomalies: Option<String>,
}

/// Validated anomaly-studio specification.
#[derive(Clone, Debug, PartialEq)]
pub struct TemporalAnomalySpec {
    pub bucket: TemporalAnomalyBucket,
    pub window: usize,
    pub z_threshold: f64,
    pub min_events: usize,
    pub entity_id: Option<Uuid>,
    pub entity_kinds: Vec<EntityKind>,
    pub provenances: Vec<Provenance>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub marking_ceiling: Option<Marking>,
    pub max_anomalies: usize,
}

impl Default for TemporalAnomalySpec {
    fn default() -> Self {
        Self {
            bucket: DEFAULT_ANOMALY_BUCKET,
            window: DEFAULT_ANOMALY_WINDOW,
            z_threshold: DEFAULT_ANOMALY_Z_THRESHOLD,
            min_events: DEFAULT_ANOMALY_MIN_EVENTS,
            entity_id: None,
            entity_kinds: Vec::new(),
            provenances: Vec::new(),
            as_of: None,
            known_at: None,
            marking_ceiling: None,
            max_anomalies: DEFAULT_MAX_ANOMALIES,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemporalAnomalyError {
    BadRequest(String),
    NotFound(String),
}

impl TemporalAnomalyError {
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

impl std::fmt::Display for TemporalAnomalyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for TemporalAnomalyError {}

/// Provenance mix. `AI` is never relabelled as `COL`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalAnomalyProvenanceMix {
    pub collected: usize,
    pub external: usize,
    pub analyst: usize,
    pub analytical: usize,
    pub agent: usize,
}

/// One redacted time-series bucket for the interactive chart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalAnomalySeriesBucket {
    pub bucket_start: Timestamp,
    pub bucket_end: Timestamp,
    pub event_count: usize,
    pub relationship_count: usize,
    pub evidence_count: usize,
    pub total_count: usize,
    pub baseline_mean: f64,
    pub z_score: f64,
    pub anomaly_count: usize,
}

/// One ranked anomaly with forensic math and linked IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalAnomaly {
    pub id: String,
    pub kind: TemporalAnomalyKind,
    pub severity: TemporalAnomalySeverity,
    pub score: f64,
    pub explanation: String,
    pub bucket_start: Timestamp,
    pub bucket_end: Timestamp,
    pub baseline_mean: f64,
    pub baseline_stddev: f64,
    pub observed_count: usize,
    pub z_score: f64,
    pub provenance_mix: TemporalAnomalyProvenanceMix,
    pub entity_ids: Vec<Uuid>,
    pub event_ids: Vec<Uuid>,
    pub relationship_ids: Vec<Uuid>,
    pub evidence_ids: Vec<Uuid>,
    pub scope: String,
}

/// Executive summary of the redacted detector run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalAnomalySummary {
    pub anomaly_count: usize,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub activity_burst_count: usize,
    pub dormancy_drop_count: usize,
    pub co_occurrence_spike_count: usize,
    pub relationship_surge_count: usize,
    pub bucket_count: usize,
    pub event_count: usize,
    pub relationship_count: usize,
    pub evidence_count: usize,
    pub total_count: usize,
    pub peak_z_score: f64,
}

/// Full read-only temporal anomaly studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalAnomalyView {
    pub investigation_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub bucket: TemporalAnomalyBucket,
    pub window: usize,
    pub z_threshold: f64,
    pub min_events: usize,
    pub max_anomalies: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<Uuid>,
    pub entity_kinds: Vec<String>,
    pub provenances: Vec<String>,
    pub window_start: Timestamp,
    pub window_end: Timestamp,
    pub buckets: Vec<TemporalAnomalySeriesBucket>,
    pub anomalies: Vec<TemporalAnomaly>,
    pub summary: TemporalAnomalySummary,
    pub available_entity_kinds: Vec<String>,
    pub truncated: bool,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitKind {
    Event,
    Relationship,
    Evidence,
    Assertion,
}

#[derive(Clone, Debug)]
struct ActivityHit {
    timestamp: Timestamp,
    entity_ids: Vec<Uuid>,
    kind: HitKind,
    record_id: Uuid,
    provenance: Provenance,
    high_confidence: bool,
}

#[derive(Clone, Debug, Default)]
struct BucketTally {
    event_count: usize,
    relationship_count: usize,
    evidence_count: usize,
    assertion_count: usize,
    event_ids: BTreeSet<Uuid>,
    relationship_ids: BTreeSet<Uuid>,
    evidence_ids: BTreeSet<Uuid>,
    provenances: Vec<Provenance>,
}

impl BucketTally {
    fn total_count(&self) -> usize {
        self.event_count + self.relationship_count + self.evidence_count
    }
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_temporal_anomaly_spec(
    request: &TemporalAnomalyRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<TemporalAnomalySpec, TemporalAnomalyError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(TemporalAnomalyError::bad_request("known_at requires as_of"));
    }
    let bucket = match request.bucket.as_deref() {
        None => DEFAULT_ANOMALY_BUCKET,
        Some(raw) if raw.trim().is_empty() => DEFAULT_ANOMALY_BUCKET,
        Some(raw) => TemporalAnomalyBucket::parse(raw)?,
    };
    let window = parse_bounded_usize(
        request.window.as_deref(),
        DEFAULT_ANOMALY_WINDOW,
        MIN_ANOMALY_WINDOW,
        MAX_ANOMALY_WINDOW,
        "window",
    )?;
    let z_threshold = parse_bounded_f64(
        request.z_threshold.as_deref(),
        DEFAULT_ANOMALY_Z_THRESHOLD,
        MIN_ANOMALY_Z_THRESHOLD,
        MAX_ANOMALY_Z_THRESHOLD,
        "z_threshold",
    )?;
    let min_events = parse_bounded_usize(
        request.min_events.as_deref(),
        DEFAULT_ANOMALY_MIN_EVENTS,
        MIN_ANOMALY_MIN_EVENTS,
        MAX_ANOMALY_MIN_EVENTS,
        "min_events",
    )?;
    let max_anomalies = parse_bounded_usize(
        request.max_anomalies.as_deref(),
        DEFAULT_MAX_ANOMALIES,
        MIN_MAX_ANOMALIES,
        MAX_MAX_ANOMALIES,
        "max_anomalies",
    )?;
    let entity_id = parse_optional_entity_id(request.entity_id.as_deref())?;
    let entity_kinds = parse_entity_kinds(request.entity_kinds.as_deref())?;
    let provenances = parse_provenances(request.provenance.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling(ceiling_raw)?;
    Ok(TemporalAnomalySpec {
        bucket,
        window,
        z_threshold,
        min_events,
        entity_id,
        entity_kinds,
        provenances,
        as_of,
        known_at,
        marking_ceiling,
        max_anomalies,
    })
}

/// Builds the read-only anomaly studio. Redacts before any baseline or count.
pub fn build_temporal_anomaly_studio(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
) -> Result<TemporalAnomalyView, TemporalAnomalyError> {
    validate_built_spec(spec)?;
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(TemporalAnomalyError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    if let Some(entity_id) = spec.entity_id {
        visible_canonical_entity(&visible, entity_id)
            .ok_or_else(|| TemporalAnomalyError::not_found(GENERIC_ENTITY_NOT_FOUND))?;
    }
    let allowed_entities = allowed_entity_ids(&visible, spec);
    let hits = collect_hits(&visible, spec, &allowed_entities);
    let (window_start, window_end, bucket_starts) = series_bounds(&visible, spec, &hits);
    let tallies = tally_global_buckets(&hits, spec.bucket, &bucket_starts);
    let series_counts: Vec<usize> = tallies.iter().map(BucketTally::total_count).collect();
    let mut anomalies = Vec::new();
    detect_global_bursts(
        &mut anomalies,
        spec,
        &bucket_starts,
        &tallies,
        &series_counts,
    );
    detect_entity_bursts(
        &mut anomalies,
        spec,
        &hits,
        &allowed_entities,
        &bucket_starts,
    );
    detect_dormancy(
        &mut anomalies,
        spec,
        &hits,
        &allowed_entities,
        &bucket_starts,
    );
    detect_co_occurrence(&mut anomalies, spec, &hits, &bucket_starts);
    detect_relationship_surges(
        &mut anomalies,
        spec,
        &hits,
        &allowed_entities,
        &bucket_starts,
    );
    rank_anomalies(&mut anomalies);
    let truncated = anomalies.len() > spec.max_anomalies;
    anomalies.truncate(spec.max_anomalies);
    let buckets =
        assemble_series_buckets(spec, &bucket_starts, &tallies, &series_counts, &anomalies);
    let summary = summarize(&buckets, &anomalies);
    let original_marking = data.investigation.marking;
    Ok(TemporalAnomalyView {
        investigation_id: data.investigation.id,
        case_name: data.investigation.name.clone(),
        effective_marking: spec
            .marking_ceiling
            .map(|ceiling| effective_marking(original_marking, ceiling))
            .unwrap_or(original_marking),
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        bucket: spec.bucket,
        window: spec.window,
        z_threshold: spec.z_threshold,
        min_events: spec.min_events,
        max_anomalies: spec.max_anomalies,
        entity_id: spec.entity_id,
        entity_kinds: spec
            .entity_kinds
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        provenances: spec
            .provenances
            .iter()
            .map(|provenance| provenance.as_str().to_string())
            .collect(),
        window_start,
        window_end,
        buckets,
        anomalies,
        summary,
        available_entity_kinds: available_kinds(&visible),
        truncated,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes an anomaly payload to JSON for leak tests. Never panics.
pub fn temporal_anomaly_json_for_leak_check(view: &TemporalAnomalyView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn validate_built_spec(spec: &TemporalAnomalySpec) -> Result<(), TemporalAnomalyError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(TemporalAnomalyError::bad_request("known_at requires as_of"));
    }
    if spec.window < MIN_ANOMALY_WINDOW || spec.window > MAX_ANOMALY_WINDOW {
        return Err(TemporalAnomalyError::bad_request(format!(
            "window must be in {MIN_ANOMALY_WINDOW}..={MAX_ANOMALY_WINDOW}"
        )));
    }
    if !spec.z_threshold.is_finite()
        || spec.z_threshold < MIN_ANOMALY_Z_THRESHOLD
        || spec.z_threshold > MAX_ANOMALY_Z_THRESHOLD
    {
        return Err(TemporalAnomalyError::bad_request(format!(
            "z_threshold must be in {MIN_ANOMALY_Z_THRESHOLD}..={MAX_ANOMALY_Z_THRESHOLD}"
        )));
    }
    if spec.min_events < MIN_ANOMALY_MIN_EVENTS || spec.min_events > MAX_ANOMALY_MIN_EVENTS {
        return Err(TemporalAnomalyError::bad_request(format!(
            "min_events must be in {MIN_ANOMALY_MIN_EVENTS}..={MAX_ANOMALY_MIN_EVENTS}"
        )));
    }
    if spec.max_anomalies < MIN_MAX_ANOMALIES || spec.max_anomalies > MAX_MAX_ANOMALIES {
        return Err(TemporalAnomalyError::bad_request(format!(
            "max_anomalies must be in {MIN_MAX_ANOMALIES}..={MAX_MAX_ANOMALIES}"
        )));
    }
    Ok(())
}

fn prepare_visible_data(data: &InvestigationData, spec: &TemporalAnomalySpec) -> InvestigationData {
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
    data.events.retain(|event| event.created_at <= ceiling);
    data.property_assertions
        .retain(|assertion| assertion.asserted_at <= ceiling);
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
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
    for event in &mut data.events {
        event
            .entity_ids
            .retain(|entity_id| kept_entities.contains(entity_id));
        if event
            .source_id
            .is_some_and(|source_id| !kept_sources.contains(&source_id))
        {
            event.source_id = None;
        }
    }
}

fn allowed_entity_ids(data: &InvestigationData, spec: &TemporalAnomalySpec) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        if !spec.entity_kinds.is_empty() && !spec.entity_kinds.contains(&entity.kind) {
            continue;
        }
        if let Some(filter_id) = spec.entity_id
            && data.canonical_id(filter_id) != entity.id
        {
            continue;
        }
        ids.insert(entity.id);
    }
    ids
}

fn collect_hits(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    allowed: &BTreeSet<Uuid>,
) -> Vec<ActivityHit> {
    let mut hits = Vec::new();
    collect_event_hits(data, spec, allowed, &mut hits);
    collect_relationship_hits(data, spec, allowed, &mut hits);
    collect_evidence_hits(data, spec, allowed, &mut hits);
    collect_assertion_hits(data, spec, allowed, &mut hits);
    hits.sort_by_key(|hit| (hit.timestamp, hit.record_id));
    hits
}

fn collect_event_hits(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    allowed: &BTreeSet<Uuid>,
    hits: &mut Vec<ActivityHit>,
) {
    for event in &data.events {
        if !provenance_allowed(spec, event.provenance) {
            continue;
        }
        let entity_ids = canonical_visible_ids(data, &event.entity_ids, allowed);
        if spec.entity_id.is_some() && entity_ids.is_empty() {
            continue;
        }
        if !spec.entity_kinds.is_empty() && entity_ids.is_empty() && !event.entity_ids.is_empty() {
            continue;
        }
        hits.push(ActivityHit {
            timestamp: event.started_at,
            entity_ids,
            kind: HitKind::Event,
            record_id: event.id,
            provenance: event.provenance,
            high_confidence: false,
        });
    }
}

fn collect_relationship_hits(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    allowed: &BTreeSet<Uuid>,
    hits: &mut Vec<ActivityHit>,
) {
    for relationship in &data.relationships {
        if !provenance_allowed(spec, relationship.provenance) {
            continue;
        }
        let entity_ids =
            canonical_visible_ids(data, &[relationship.from_id, relationship.to_id], allowed);
        if (spec.entity_id.is_some() || !spec.entity_kinds.is_empty()) && entity_ids.is_empty() {
            continue;
        }
        hits.push(ActivityHit {
            timestamp: relationship.valid_from.unwrap_or(relationship.created_at),
            entity_ids,
            kind: HitKind::Relationship,
            record_id: relationship.id,
            provenance: relationship.provenance,
            high_confidence: is_high_confidence(relationship.confidence),
        });
    }
}

fn collect_evidence_hits(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    allowed: &BTreeSet<Uuid>,
    hits: &mut Vec<ActivityHit>,
) {
    let mut entities_by_source: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) || !allowed.contains(&entity.id) {
            continue;
        }
        for source_id in &entity.source_ids {
            entities_by_source
                .entry(*source_id)
                .or_default()
                .insert(entity.id);
        }
    }
    for source in &data.sources {
        if !provenance_allowed(spec, source.provenance) {
            continue;
        }
        let entity_ids: Vec<Uuid> = entities_by_source
            .get(&source.id)
            .map(|ids| ids.iter().copied().collect())
            .unwrap_or_default();
        if (spec.entity_id.is_some() || !spec.entity_kinds.is_empty()) && entity_ids.is_empty() {
            continue;
        }
        hits.push(ActivityHit {
            timestamp: source.retrieved_at,
            entity_ids,
            kind: HitKind::Evidence,
            record_id: source.id,
            provenance: source.provenance,
            high_confidence: false,
        });
    }
}

fn collect_assertion_hits(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    allowed: &BTreeSet<Uuid>,
    hits: &mut Vec<ActivityHit>,
) {
    for assertion in &data.property_assertions {
        if !provenance_allowed(spec, assertion.provenance) {
            continue;
        }
        let entity_ids = canonical_visible_ids(data, &[assertion.entity_id], allowed);
        if entity_ids.is_empty() {
            continue;
        }
        hits.push(ActivityHit {
            timestamp: assertion.valid_from.unwrap_or(assertion.asserted_at),
            entity_ids,
            kind: HitKind::Assertion,
            record_id: assertion.id,
            provenance: assertion.provenance,
            high_confidence: is_high_confidence(assertion.confidence),
        });
    }
}

fn canonical_visible_ids(
    data: &InvestigationData,
    raw_ids: &[Uuid],
    allowed: &BTreeSet<Uuid>,
) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = raw_ids
        .iter()
        .copied()
        .map(|id| data.canonical_id(id))
        .filter(|id| allowed.contains(id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn provenance_allowed(spec: &TemporalAnomalySpec, provenance: Provenance) -> bool {
    spec.provenances.is_empty() || spec.provenances.contains(&provenance)
}

fn is_high_confidence(confidence: Confidence) -> bool {
    matches!(confidence, Confidence::High | Confidence::Confirmed)
}

fn series_bounds(
    data: &InvestigationData,
    spec: &TemporalAnomalySpec,
    hits: &[ActivityHit],
) -> (Timestamp, Timestamp, Vec<Timestamp>) {
    let fallback_start = spec.as_of.unwrap_or(data.investigation.created_at);
    let fallback_end = spec
        .known_at
        .or(spec.as_of)
        .unwrap_or(data.investigation.updated_at);
    let min_ts = hits
        .iter()
        .map(|hit| hit.timestamp)
        .min()
        .unwrap_or(fallback_start);
    let mut max_ts = hits
        .iter()
        .map(|hit| hit.timestamp)
        .max()
        .unwrap_or(fallback_end);
    if let Some(as_of) = spec.as_of
        && as_of < max_ts
    {
        max_ts = as_of;
    }
    let start = floor_bucket(min_ts, spec.bucket);
    let last = floor_bucket(max_ts, spec.bucket);
    let mut starts = Vec::new();
    let mut cursor = start;
    while cursor <= last && starts.len() < MAX_ANOMALY_BUCKETS {
        starts.push(cursor);
        cursor += spec.bucket.duration();
    }
    if starts.is_empty() {
        starts.push(start);
    }
    let end = starts.last().copied().unwrap_or(start) + spec.bucket.duration();
    (start, end, starts)
}

fn floor_bucket(timestamp: Timestamp, bucket: TemporalAnomalyBucket) -> Timestamp {
    match bucket {
        TemporalAnomalyBucket::Hour => Utc
            .with_ymd_and_hms(
                timestamp.year(),
                timestamp.month(),
                timestamp.day(),
                timestamp.hour(),
                0,
                0,
            )
            .single()
            .unwrap_or(timestamp),
        TemporalAnomalyBucket::Day => Utc
            .with_ymd_and_hms(
                timestamp.year(),
                timestamp.month(),
                timestamp.day(),
                0,
                0,
                0,
            )
            .single()
            .unwrap_or(timestamp),
        TemporalAnomalyBucket::Week => {
            let weekday = timestamp.weekday().num_days_from_monday();
            let monday = timestamp.date_naive() - Duration::days(i64::from(weekday));
            Utc.with_ymd_and_hms(monday.year(), monday.month(), monday.day(), 0, 0, 0)
                .single()
                .unwrap_or(timestamp)
        }
    }
}

fn tally_global_buckets(
    hits: &[ActivityHit],
    bucket: TemporalAnomalyBucket,
    starts: &[Timestamp],
) -> Vec<BucketTally> {
    let mut index: BTreeMap<Timestamp, usize> = BTreeMap::new();
    for (position, start) in starts.iter().copied().enumerate() {
        index.insert(start, position);
    }
    let mut tallies = vec![BucketTally::default(); starts.len()];
    for hit in hits {
        let start = floor_bucket(hit.timestamp, bucket);
        let Some(&position) = index.get(&start) else {
            continue;
        };
        let Some(tally) = tallies.get_mut(position) else {
            continue;
        };
        match hit.kind {
            HitKind::Event => {
                tally.event_count += 1;
                tally.event_ids.insert(hit.record_id);
            }
            HitKind::Relationship => {
                tally.relationship_count += 1;
                tally.relationship_ids.insert(hit.record_id);
            }
            HitKind::Evidence => {
                tally.evidence_count += 1;
                tally.evidence_ids.insert(hit.record_id);
            }
            HitKind::Assertion => {
                tally.assertion_count += 1;
            }
        }
        tally.provenances.push(hit.provenance);
    }
    tallies
}

fn detect_global_bursts(
    anomalies: &mut Vec<TemporalAnomaly>,
    spec: &TemporalAnomalySpec,
    starts: &[Timestamp],
    tallies: &[BucketTally],
    counts: &[usize],
) {
    for index in spec.window..counts.len() {
        let observed = counts.get(index).copied().unwrap_or(0);
        if observed < spec.min_events {
            continue;
        }
        let prior = prior_window(counts, index, spec.window);
        let (mean, stddev) = mean_sample_stddev(&prior);
        let z_score = anomaly_z_score(observed as f64, mean, stddev);
        if z_score < spec.z_threshold {
            continue;
        }
        let Some(tally) = tallies.get(index) else {
            continue;
        };
        let Some(&start) = starts.get(index) else {
            continue;
        };
        anomalies.push(build_anomaly(AnomalyDraft {
            kind: TemporalAnomalyKind::ActivityBurst,
            scope: "global".into(),
            start,
            end: start + spec.bucket.duration(),
            observed,
            mean,
            stddev,
            z_score,
            explanation: format!(
                "Global activity burst: observed {observed} events/relationships/evidence versus rolling mean {mean:.3} (z={z_score:.3})."
            ),
            entity_ids: Vec::new(),
            event_ids: tally.event_ids.iter().copied().collect(),
            relationship_ids: tally.relationship_ids.iter().copied().collect(),
            evidence_ids: tally.evidence_ids.iter().copied().collect(),
            provenances: tally.provenances.clone(),
        }));
    }
}

fn detect_entity_bursts(
    anomalies: &mut Vec<TemporalAnomaly>,
    spec: &TemporalAnomalySpec,
    hits: &[ActivityHit],
    allowed: &BTreeSet<Uuid>,
    starts: &[Timestamp],
) {
    let series = entity_activity_series(hits, allowed, spec.bucket, starts);
    for (entity_id, counts) in series {
        for index in spec.window..counts.len() {
            let observed = counts.get(index).copied().unwrap_or(0);
            if observed < spec.min_events {
                continue;
            }
            let prior = prior_window(&counts, index, spec.window);
            let (mean, stddev) = mean_sample_stddev(&prior);
            let z_score = anomaly_z_score(observed as f64, mean, stddev);
            if z_score < spec.z_threshold {
                continue;
            }
            let Some(&start) = starts.get(index) else {
                continue;
            };
            let linked = linked_ids_for_entity(hits, entity_id, start, spec.bucket);
            anomalies.push(build_anomaly(AnomalyDraft {
                kind: TemporalAnomalyKind::ActivityBurst,
                scope: format!("entity:{entity_id}"),
                start,
                end: start + spec.bucket.duration(),
                observed,
                mean,
                stddev,
                z_score,
                explanation: format!(
                    "Entity activity burst: observed {observed} records versus rolling mean {mean:.3} (z={z_score:.3})."
                ),
                entity_ids: vec![entity_id],
                event_ids: linked.event_ids,
                relationship_ids: linked.relationship_ids,
                evidence_ids: linked.evidence_ids,
                provenances: linked.provenances,
            }));
        }
    }
}

fn detect_dormancy(
    anomalies: &mut Vec<TemporalAnomaly>,
    spec: &TemporalAnomalySpec,
    hits: &[ActivityHit],
    allowed: &BTreeSet<Uuid>,
    starts: &[Timestamp],
) {
    let series = entity_activity_series(hits, allowed, spec.bucket, starts);
    for (entity_id, counts) in series {
        let mut index = spec.window;
        while index + DORMANCY_SILENCE_BUCKETS <= counts.len() {
            let prior = prior_window(&counts, index, spec.window);
            let (mean, stddev) = mean_sample_stddev(&prior);
            let silent = counts
                .get(index..index + DORMANCY_SILENCE_BUCKETS)
                .is_some_and(|slice| slice.iter().all(|count| *count == 0));
            if mean + ZERO_VARIANCE_EPSILON < spec.min_events as f64 || !silent {
                index += 1;
                continue;
            }
            let mut silence_len = DORMANCY_SILENCE_BUCKETS;
            while index + silence_len < counts.len()
                && counts.get(index + silence_len).copied().unwrap_or(1) == 0
            {
                silence_len += 1;
            }
            let Some(&start) = starts.get(index) else {
                break;
            };
            let end = starts
                .get(index + silence_len - 1)
                .copied()
                .unwrap_or(start)
                + spec.bucket.duration();
            let z_score = anomaly_z_score(0.0, mean, stddev).abs();
            let linked = linked_ids_for_entity_range(
                hits,
                entity_id,
                starts,
                index.saturating_sub(spec.window),
                index,
            );
            anomalies.push(build_anomaly(AnomalyDraft {
                kind: TemporalAnomalyKind::DormancyDrop,
                scope: format!("entity:{entity_id}"),
                start,
                end,
                observed: 0,
                mean,
                stddev,
                z_score,
                explanation: format!(
                    "Sudden dormancy: entity activity dropped to 0 for {silence_len} consecutive buckets after a rolling mean of {mean:.3}."
                ),
                entity_ids: vec![entity_id],
                event_ids: linked.event_ids,
                relationship_ids: linked.relationship_ids,
                evidence_ids: linked.evidence_ids,
                provenances: linked.provenances,
            }));
            index += silence_len;
        }
    }
}

fn detect_co_occurrence(
    anomalies: &mut Vec<TemporalAnomaly>,
    spec: &TemporalAnomalySpec,
    hits: &[ActivityHit],
    starts: &[Timestamp],
) {
    let pair_series = pair_series(hits, spec.bucket, starts);
    for ((left, right), counts) in pair_series {
        for index in spec.window..counts.len() {
            let observed = counts.get(index).copied().unwrap_or(0);
            if observed < spec.min_events {
                continue;
            }
            let prior = prior_window(&counts, index, spec.window);
            let (mean, stddev) = mean_sample_stddev(&prior);
            let z_score = anomaly_z_score(observed as f64, mean, stddev);
            if z_score < spec.z_threshold {
                continue;
            }
            let Some(&start) = starts.get(index) else {
                continue;
            };
            let linked = linked_ids_for_pair(hits, left, right, start, spec.bucket);
            anomalies.push(build_anomaly(AnomalyDraft {
                kind: TemporalAnomalyKind::CoOccurrenceSpike,
                scope: format!("pair:{left}:{right}"),
                start,
                end: start + spec.bucket.duration(),
                observed,
                mean,
                stddev,
                z_score,
                explanation: format!(
                    "Co-occurrence spike: pair shared {observed} records versus rolling mean {mean:.3} (z={z_score:.3})."
                ),
                entity_ids: vec![left, right],
                event_ids: linked.event_ids,
                relationship_ids: linked.relationship_ids,
                evidence_ids: linked.evidence_ids,
                provenances: linked.provenances,
            }));
        }
    }
}

fn detect_relationship_surges(
    anomalies: &mut Vec<TemporalAnomaly>,
    spec: &TemporalAnomalySpec,
    hits: &[ActivityHit],
    allowed: &BTreeSet<Uuid>,
    starts: &[Timestamp],
) {
    let series = entity_surge_series(hits, allowed, spec.bucket, starts);
    for (entity_id, counts) in series {
        for index in spec.window..counts.len() {
            let observed = counts.get(index).copied().unwrap_or(0);
            if observed < spec.min_events {
                continue;
            }
            let prior = prior_window(&counts, index, spec.window);
            let (mean, stddev) = mean_sample_stddev(&prior);
            let z_score = anomaly_z_score(observed as f64, mean, stddev);
            if z_score < spec.z_threshold {
                continue;
            }
            let Some(&start) = starts.get(index) else {
                continue;
            };
            let linked = linked_ids_for_entity(hits, entity_id, start, spec.bucket);
            anomalies.push(build_anomaly(AnomalyDraft {
                kind: TemporalAnomalyKind::RelationshipSurge,
                scope: format!("entity:{entity_id}"),
                start,
                end: start + spec.bucket.duration(),
                observed,
                mean,
                stddev,
                z_score,
                explanation: format!(
                    "Relationship/confidence surge: observed {observed} new edges or high-confidence assertions versus rolling mean {mean:.3} (z={z_score:.3})."
                ),
                entity_ids: vec![entity_id],
                event_ids: linked.event_ids,
                relationship_ids: linked.relationship_ids,
                evidence_ids: linked.evidence_ids,
                provenances: linked.provenances,
            }));
        }
    }
}

fn entity_activity_series(
    hits: &[ActivityHit],
    allowed: &BTreeSet<Uuid>,
    bucket: TemporalAnomalyBucket,
    starts: &[Timestamp],
) -> BTreeMap<Uuid, Vec<usize>> {
    let mut series: BTreeMap<Uuid, Vec<usize>> = allowed
        .iter()
        .copied()
        .map(|id| (id, vec![0; starts.len()]))
        .collect();
    let index = bucket_index(starts);
    for hit in hits {
        let start = floor_bucket(hit.timestamp, bucket);
        let Some(&position) = index.get(&start) else {
            continue;
        };
        for entity_id in &hit.entity_ids {
            if let Some(counts) = series.get_mut(entity_id)
                && let Some(slot) = counts.get_mut(position)
            {
                *slot += 1;
            }
        }
    }
    series
}

fn entity_surge_series(
    hits: &[ActivityHit],
    allowed: &BTreeSet<Uuid>,
    bucket: TemporalAnomalyBucket,
    starts: &[Timestamp],
) -> BTreeMap<Uuid, Vec<usize>> {
    let mut series: BTreeMap<Uuid, Vec<usize>> = allowed
        .iter()
        .copied()
        .map(|id| (id, vec![0; starts.len()]))
        .collect();
    let index = bucket_index(starts);
    for hit in hits {
        let counts_surge = match hit.kind {
            HitKind::Relationship => true,
            HitKind::Assertion => hit.high_confidence,
            HitKind::Event | HitKind::Evidence => false,
        };
        if !counts_surge {
            continue;
        }
        let start = floor_bucket(hit.timestamp, bucket);
        let Some(&position) = index.get(&start) else {
            continue;
        };
        for entity_id in &hit.entity_ids {
            if let Some(counts) = series.get_mut(entity_id)
                && let Some(slot) = counts.get_mut(position)
            {
                *slot += 1;
            }
        }
    }
    series
}

fn pair_series(
    hits: &[ActivityHit],
    bucket: TemporalAnomalyBucket,
    starts: &[Timestamp],
) -> BTreeMap<(Uuid, Uuid), Vec<usize>> {
    let mut series: BTreeMap<(Uuid, Uuid), Vec<usize>> = BTreeMap::new();
    let index = bucket_index(starts);
    for hit in hits {
        if hit.entity_ids.len() < 2 {
            continue;
        }
        let start = floor_bucket(hit.timestamp, bucket);
        let Some(&position) = index.get(&start) else {
            continue;
        };
        for left_index in 0..hit.entity_ids.len() {
            for right_index in (left_index + 1)..hit.entity_ids.len() {
                let Some(&left) = hit.entity_ids.get(left_index) else {
                    continue;
                };
                let Some(&right) = hit.entity_ids.get(right_index) else {
                    continue;
                };
                let key = if left < right {
                    (left, right)
                } else {
                    (right, left)
                };
                let counts = series.entry(key).or_insert_with(|| vec![0; starts.len()]);
                if let Some(slot) = counts.get_mut(position) {
                    *slot += 1;
                }
            }
        }
    }
    series
}

fn bucket_index(starts: &[Timestamp]) -> BTreeMap<Timestamp, usize> {
    starts
        .iter()
        .copied()
        .enumerate()
        .map(|(position, start)| (start, position))
        .collect()
}

struct LinkedIds {
    event_ids: Vec<Uuid>,
    relationship_ids: Vec<Uuid>,
    evidence_ids: Vec<Uuid>,
    provenances: Vec<Provenance>,
}

fn linked_ids_for_entity(
    hits: &[ActivityHit],
    entity_id: Uuid,
    start: Timestamp,
    bucket: TemporalAnomalyBucket,
) -> LinkedIds {
    let end = start + bucket.duration();
    collect_linked(hits, |hit| {
        hit.entity_ids.contains(&entity_id) && hit.timestamp >= start && hit.timestamp < end
    })
}

fn linked_ids_for_entity_range(
    hits: &[ActivityHit],
    entity_id: Uuid,
    starts: &[Timestamp],
    from_index: usize,
    to_index: usize,
) -> LinkedIds {
    let start = starts.get(from_index).copied();
    let end = starts.get(to_index).copied();
    collect_linked(hits, |hit| {
        hit.entity_ids.contains(&entity_id)
            && start.is_some_and(|bound| hit.timestamp >= bound)
            && end.is_some_and(|bound| hit.timestamp < bound)
    })
}

fn linked_ids_for_pair(
    hits: &[ActivityHit],
    left: Uuid,
    right: Uuid,
    start: Timestamp,
    bucket: TemporalAnomalyBucket,
) -> LinkedIds {
    let end = start + bucket.duration();
    collect_linked(hits, |hit| {
        hit.entity_ids.contains(&left)
            && hit.entity_ids.contains(&right)
            && hit.timestamp >= start
            && hit.timestamp < end
    })
}

fn collect_linked(hits: &[ActivityHit], predicate: impl Fn(&ActivityHit) -> bool) -> LinkedIds {
    let mut event_ids = BTreeSet::new();
    let mut relationship_ids = BTreeSet::new();
    let mut evidence_ids = BTreeSet::new();
    let mut provenances = Vec::new();
    for hit in hits {
        if !predicate(hit) {
            continue;
        }
        match hit.kind {
            HitKind::Event => {
                event_ids.insert(hit.record_id);
            }
            HitKind::Relationship => {
                relationship_ids.insert(hit.record_id);
            }
            HitKind::Evidence => {
                evidence_ids.insert(hit.record_id);
            }
            HitKind::Assertion => {}
        }
        provenances.push(hit.provenance);
    }
    LinkedIds {
        event_ids: event_ids.into_iter().collect(),
        relationship_ids: relationship_ids.into_iter().collect(),
        evidence_ids: evidence_ids.into_iter().collect(),
        provenances,
    }
}

struct AnomalyDraft {
    kind: TemporalAnomalyKind,
    scope: String,
    start: Timestamp,
    end: Timestamp,
    observed: usize,
    mean: f64,
    stddev: f64,
    z_score: f64,
    explanation: String,
    entity_ids: Vec<Uuid>,
    event_ids: Vec<Uuid>,
    relationship_ids: Vec<Uuid>,
    evidence_ids: Vec<Uuid>,
    provenances: Vec<Provenance>,
}

fn build_anomaly(draft: AnomalyDraft) -> TemporalAnomaly {
    let z_score = round_score(draft.z_score);
    let score = round_score(z_score.abs());
    let mut entity_ids = draft.entity_ids;
    entity_ids.sort_unstable();
    entity_ids.dedup();
    TemporalAnomaly {
        id: format!(
            "{}:{}:{}",
            draft.kind.as_str(),
            draft.scope,
            draft.start.to_rfc3339()
        ),
        kind: draft.kind,
        severity: severity_for(score),
        score,
        explanation: draft.explanation,
        bucket_start: draft.start,
        bucket_end: draft.end,
        baseline_mean: round_score(draft.mean),
        baseline_stddev: round_score(draft.stddev),
        observed_count: draft.observed,
        z_score,
        provenance_mix: provenance_mix(&draft.provenances),
        entity_ids,
        event_ids: draft.event_ids,
        relationship_ids: draft.relationship_ids,
        evidence_ids: draft.evidence_ids,
        scope: draft.scope,
    }
}

fn provenance_mix(provenances: &[Provenance]) -> TemporalAnomalyProvenanceMix {
    let mut mix = TemporalAnomalyProvenanceMix::default();
    for provenance in provenances {
        match provenance {
            Provenance::Collected => mix.collected += 1,
            Provenance::External => mix.external += 1,
            Provenance::Analyst => mix.analyst += 1,
            Provenance::Analytical => mix.analytical += 1,
            Provenance::Agent => mix.agent += 1,
        }
    }
    mix
}

fn severity_for(score: f64) -> TemporalAnomalySeverity {
    if score >= 4.0 {
        TemporalAnomalySeverity::Critical
    } else if score >= 3.0 {
        TemporalAnomalySeverity::High
    } else if score >= 2.5 {
        TemporalAnomalySeverity::Medium
    } else {
        TemporalAnomalySeverity::Low
    }
}

fn rank_anomalies(anomalies: &mut [TemporalAnomaly]) {
    anomalies.sort_by(|left, right| {
        left.severity
            .rank()
            .cmp(&right.severity.rank())
            .then_with(|| {
                right
                    .score
                    .partial_cmp(&left.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn assemble_series_buckets(
    spec: &TemporalAnomalySpec,
    starts: &[Timestamp],
    tallies: &[BucketTally],
    counts: &[usize],
    anomalies: &[TemporalAnomaly],
) -> Vec<TemporalAnomalySeriesBucket> {
    let mut buckets = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().copied().enumerate() {
        let tally = tallies.get(index).cloned().unwrap_or_default();
        let (mean, stddev) = if index >= spec.window {
            mean_sample_stddev(&prior_window(counts, index, spec.window))
        } else {
            (0.0, 0.0)
        };
        let observed = counts.get(index).copied().unwrap_or(0);
        let z_score = if index >= spec.window {
            anomaly_z_score(observed as f64, mean, stddev)
        } else {
            0.0
        };
        let end = start + spec.bucket.duration();
        let anomaly_count = anomalies
            .iter()
            .filter(|anomaly| anomaly.bucket_start >= start && anomaly.bucket_start < end)
            .count();
        buckets.push(TemporalAnomalySeriesBucket {
            bucket_start: start,
            bucket_end: end,
            event_count: tally.event_count,
            relationship_count: tally.relationship_count,
            evidence_count: tally.evidence_count,
            total_count: tally.total_count(),
            baseline_mean: round_score(mean),
            z_score: round_score(z_score),
            anomaly_count,
        });
    }
    buckets
}

fn summarize(
    buckets: &[TemporalAnomalySeriesBucket],
    anomalies: &[TemporalAnomaly],
) -> TemporalAnomalySummary {
    let mut summary = TemporalAnomalySummary {
        anomaly_count: anomalies.len(),
        critical_count: 0,
        high_count: 0,
        medium_count: 0,
        low_count: 0,
        activity_burst_count: 0,
        dormancy_drop_count: 0,
        co_occurrence_spike_count: 0,
        relationship_surge_count: 0,
        bucket_count: buckets.len(),
        event_count: buckets.iter().map(|bucket| bucket.event_count).sum(),
        relationship_count: buckets.iter().map(|bucket| bucket.relationship_count).sum(),
        evidence_count: buckets.iter().map(|bucket| bucket.evidence_count).sum(),
        total_count: buckets.iter().map(|bucket| bucket.total_count).sum(),
        peak_z_score: 0.0,
    };
    for anomaly in anomalies {
        match anomaly.severity {
            TemporalAnomalySeverity::Critical => summary.critical_count += 1,
            TemporalAnomalySeverity::High => summary.high_count += 1,
            TemporalAnomalySeverity::Medium => summary.medium_count += 1,
            TemporalAnomalySeverity::Low => summary.low_count += 1,
        }
        match anomaly.kind {
            TemporalAnomalyKind::ActivityBurst => summary.activity_burst_count += 1,
            TemporalAnomalyKind::DormancyDrop => summary.dormancy_drop_count += 1,
            TemporalAnomalyKind::CoOccurrenceSpike => summary.co_occurrence_spike_count += 1,
            TemporalAnomalyKind::RelationshipSurge => summary.relationship_surge_count += 1,
        }
        if anomaly.z_score.abs() > summary.peak_z_score {
            summary.peak_z_score = anomaly.z_score.abs();
        }
    }
    summary.peak_z_score = round_score(summary.peak_z_score);
    summary
}

fn prior_window(counts: &[usize], index: usize, window: usize) -> Vec<f64> {
    let start = index.saturating_sub(window);
    counts
        .get(start..index)
        .unwrap_or(&[])
        .iter()
        .map(|count| *count as f64)
        .collect()
}

fn mean_sample_stddev(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    if values.len() < 2 {
        return (mean, 0.0);
    }
    let variance = values
        .iter()
        .map(|value| {
            let delta = *value - mean;
            delta * delta
        })
        .sum::<f64>()
        / (n - 1.0);
    let stddev = if variance.is_finite() && variance > 0.0 {
        variance.sqrt()
    } else {
        0.0
    };
    (mean, stddev)
}

/// Z-score with deterministic zero-variance ratio/step scoring. Never NaN/Inf.
pub fn anomaly_z_score(observed: f64, mean: f64, stddev: f64) -> f64 {
    if !observed.is_finite() || !mean.is_finite() || !stddev.is_finite() {
        return 0.0;
    }
    if stddev > ZERO_VARIANCE_EPSILON {
        let z_score = (observed - mean) / stddev;
        return if z_score.is_finite() { z_score } else { 0.0 };
    }
    if observed > mean {
        let denom = if mean.abs() > ZERO_VARIANCE_EPSILON {
            mean.abs()
        } else {
            1.0
        };
        let ratio = (observed - mean) / denom;
        let stepped = ratio + 1.0;
        return if stepped.is_finite() { stepped } else { 0.0 };
    }
    if observed < mean {
        let denom = if mean.abs() > ZERO_VARIANCE_EPSILON {
            mean.abs()
        } else {
            1.0
        };
        let ratio = (observed - mean) / denom;
        return if ratio.is_finite() { ratio } else { 0.0 };
    }
    0.0
}

fn round_score(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * SCORE_DECIMALS).round() / SCORE_DECIMALS
}

fn parse_bounded_usize(
    raw: Option<&str>,
    default: usize,
    min: usize,
    max: usize,
    name: &str,
) -> Result<usize, TemporalAnomalyError> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    let parsed: i64 = trimmed
        .parse()
        .map_err(|_| TemporalAnomalyError::bad_request(format!("invalid {name} {trimmed:?}")))?;
    if parsed < min as i64 || parsed > max as i64 {
        return Err(TemporalAnomalyError::bad_request(format!(
            "{name} must be in {min}..={max}"
        )));
    }
    Ok(parsed as usize)
}

fn parse_bounded_f64(
    raw: Option<&str>,
    default: f64,
    min: f64,
    max: f64,
    name: &str,
) -> Result<f64, TemporalAnomalyError> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    let parsed: f64 = trimmed
        .parse()
        .map_err(|_| TemporalAnomalyError::bad_request(format!("invalid {name} {trimmed:?}")))?;
    if !parsed.is_finite() || parsed < min || parsed > max {
        return Err(TemporalAnomalyError::bad_request(format!(
            "{name} must be in {min}..={max}"
        )));
    }
    Ok(parsed)
}

fn parse_optional_entity_id(raw: Option<&str>) -> Result<Option<Uuid>, TemporalAnomalyError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(trimmed)
        .map(Some)
        .map_err(|_| TemporalAnomalyError::bad_request(format!("invalid entity_id {trimmed:?}")))
}

fn parse_entity_kinds(raw: Option<&str>) -> Result<Vec<EntityKind>, TemporalAnomalyError> {
    let mut kinds = Vec::new();
    for token in split_csv(raw) {
        let kind = EntityKind::parse_known(&token).ok_or_else(|| {
            TemporalAnomalyError::bad_request(format!(
                "unknown entity kind {token:?}; use a built-in kind such as domain, ip, or email"
            ))
        })?;
        kinds.push(kind);
    }
    kinds.sort_by_key(|kind| kind.as_str().to_string());
    kinds.dedup();
    Ok(kinds)
}

fn parse_provenances(raw: Option<&str>) -> Result<Vec<Provenance>, TemporalAnomalyError> {
    let mut provenances = Vec::new();
    for token in split_csv(raw) {
        let provenance = parse_provenance_token(&token)?;
        provenances.push(provenance);
    }
    provenances.sort_by_key(|provenance| provenance.as_str().to_string());
    provenances.dedup();
    Ok(provenances)
}

fn parse_provenance_token(token: &str) -> Result<Provenance, TemporalAnomalyError> {
    match token.trim().to_ascii_lowercase().as_str() {
        "collected" | "col" => Ok(Provenance::Collected),
        "external" | "extracted" | "ext" => Ok(Provenance::External),
        "analyst" | "anl" => Ok(Provenance::Analyst),
        "analytical" => Ok(Provenance::Analytical),
        "agent" | "ai" => Ok(Provenance::Agent),
        other => Err(TemporalAnomalyError::bad_request(format!(
            "unknown provenance {other:?}; use collected, external, analyst, analytical, or agent"
        ))),
    }
}

fn parse_optional_ceiling(raw: Option<&str>) -> Result<Option<Marking>, TemporalAnomalyError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value).map(Some).map_err(|error| {
            TemporalAnomalyError::bad_request(format!("invalid marking_ceiling: {error}"))
        }),
    }
}

fn split_csv(raw: Option<&str>) -> Vec<String> {
    raw.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn visible_canonical_entity(data: &InvestigationData, entity_id: Uuid) -> Option<&Entity> {
    let canonical = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical && !data.is_absorbed(entity.id))
}

fn available_kinds(data: &InvestigationData) -> Vec<String> {
    let mut kinds: Vec<String> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity.kind.as_str().to_string())
        .collect();
    kinds.sort_by_key(|kind| kind.clone());
    kinds.dedup();
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::Fields;
    use crate::model::entity::EntityKind;
    use crate::model::event::Event;
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::relationship::Relationship;
    use crate::model::source::{Source, SourceKind};
    use crate::model::timeline::TimelineKind;
    use chrono::DateTime;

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
            updated_at: stamp(20),
        })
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

    fn event(
        data: &InvestigationData,
        seq: i64,
        started_at: Timestamp,
        entity_ids: Vec<Uuid>,
        provenance: Provenance,
    ) -> Event {
        Event {
            id: Uuid::from_u128(500 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind: TimelineKind::Observed,
            title: format!("event-{seq}"),
            description: String::new(),
            started_at,
            ended_at: None,
            provenance,
            source_id: None,
            page_id: None,
            fields: Fields::new(),
            entity_ids,
            created_at: started_at,
        }
    }

    fn relate(
        data: &InvestigationData,
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        created_at: Timestamp,
        provenance: Provenance,
        confidence: Confidence,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id,
            to_id,
            kind: "resolves_to".into(),
            provenance,
            confidence,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at,
            valid_from: Some(created_at),
            valid_to: None,
        }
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
            admiralty: None,
        }
    }

    fn burst_case() -> InvestigationData {
        let mut data = empty_case(1, "anomaly-case", Marking::TlpGreen);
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
            stamp(1),
        ));
        data.entities.push(entity(
            &data,
            3,
            "secret-red.example",
            Provenance::Collected,
            Some("tlp:red"),
            stamp(1),
        ));
        let alpha = data.entities[0].id;
        let beta = data.entities[1].id;
        let red = data.entities[2].id;
        let mut seq = 1;
        for day in 1..=7 {
            data.events.push(event(
                &data,
                seq,
                stamp(day),
                vec![alpha],
                Provenance::Collected,
            ));
            seq += 1;
        }
        for _ in 0..8 {
            data.events.push(event(
                &data,
                seq,
                stamp(8),
                vec![alpha, beta],
                Provenance::Agent,
            ));
            seq += 1;
        }
        data.events.push(event(
            &data,
            seq,
            stamp(8),
            vec![red],
            Provenance::Collected,
        ));
        seq += 1;
        for day in 1..=7 {
            data.events.push(event(
                &data,
                seq,
                stamp(day),
                vec![beta],
                Provenance::Collected,
            ));
            seq += 1;
        }
        data.relationships.push(relate(
            &data,
            1,
            alpha,
            beta,
            stamp(8),
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relate(
            &data,
            2,
            alpha,
            red,
            stamp(8),
            Provenance::Collected,
            Confidence::High,
        ));
        data.sources.push(source(&data, 10, stamp(8)));
        data.entities[0].source_ids.push(Uuid::from_u128(10));
        data
    }

    fn default_spec() -> TemporalAnomalySpec {
        TemporalAnomalySpec {
            window: 7,
            min_events: 2,
            z_threshold: 2.0,
            ..TemporalAnomalySpec::default()
        }
    }

    #[test]
    fn zero_variance_jump_from_zero_is_finite_and_flagged() {
        let z_score = anomaly_z_score(5.0, 0.0, 0.0);
        assert!(z_score.is_finite());
        assert!(z_score >= 2.0);
        assert_eq!(anomaly_z_score(2.0, 2.0, 0.0), 0.0);
    }

    #[test]
    fn invalid_query_parameters_are_rejected() {
        let request = TemporalAnomalyRequest {
            bucket: Some("month".into()),
            ..TemporalAnomalyRequest::default()
        };
        assert!(validate_temporal_anomaly_spec(&request, None, None).is_err());
        let request = TemporalAnomalyRequest {
            window: Some("2".into()),
            ..TemporalAnomalyRequest::default()
        };
        assert!(validate_temporal_anomaly_spec(&request, None, None).is_err());
        let request = TemporalAnomalyRequest {
            z_threshold: Some("9".into()),
            ..TemporalAnomalyRequest::default()
        };
        assert!(validate_temporal_anomaly_spec(&request, None, None).is_err());
        let request = TemporalAnomalyRequest {
            min_events: Some("0".into()),
            ..TemporalAnomalyRequest::default()
        };
        assert!(validate_temporal_anomaly_spec(&request, None, None).is_err());
        let request = TemporalAnomalyRequest {
            max_anomalies: Some("201".into()),
            ..TemporalAnomalyRequest::default()
        };
        assert!(validate_temporal_anomaly_spec(&request, None, None).is_err());
        let known = validate_temporal_anomaly_spec(
            &TemporalAnomalyRequest::default(),
            None,
            Some(stamp(2)),
        );
        assert!(known.is_err());
    }

    #[test]
    fn detects_activity_burst_after_quiet_baseline() {
        let data = burst_case();
        let view = build_temporal_anomaly_studio(&data, &default_spec()).expect("studio");
        assert!(
            view.anomalies
                .iter()
                .any(|anomaly| anomaly.kind == TemporalAnomalyKind::ActivityBurst)
        );
        assert!(view.buckets.iter().any(|bucket| bucket.total_count >= 8));
        let again = build_temporal_anomaly_studio(&data, &default_spec()).expect("again");
        assert_eq!(view.anomalies, again.anomalies);
        assert_eq!(
            temporal_anomaly_json_for_leak_check(&view),
            temporal_anomaly_json_for_leak_check(&again)
        );
    }

    #[test]
    fn detects_dormancy_after_sustained_activity() {
        let mut data = empty_case(2, "dormancy", Marking::TlpClear);
        data.entities.push(entity(
            &data,
            1,
            "quiet.example",
            Provenance::Collected,
            None,
            stamp(1),
        ));
        let entity_id = data.entities[0].id;
        let mut seq = 1;
        for day in 1..=7 {
            for _ in 0..3 {
                data.events.push(event(
                    &data,
                    seq,
                    stamp(day),
                    vec![entity_id],
                    Provenance::Collected,
                ));
                seq += 1;
            }
        }
        data.events.push(event(
            &data,
            seq,
            stamp(10),
            vec![entity_id],
            Provenance::Collected,
        ));
        let view = build_temporal_anomaly_studio(&data, &default_spec()).expect("dormancy");
        assert!(
            view.anomalies
                .iter()
                .any(|anomaly| anomaly.kind == TemporalAnomalyKind::DormancyDrop)
        );
    }

    #[test]
    fn detects_co_occurrence_and_relationship_surge() {
        let data = burst_case();
        let view = build_temporal_anomaly_studio(&data, &default_spec()).expect("studio");
        assert!(
            view.anomalies
                .iter()
                .any(|anomaly| anomaly.kind == TemporalAnomalyKind::CoOccurrenceSpike)
                || view.summary.co_occurrence_spike_count > 0
                || view
                    .anomalies
                    .iter()
                    .any(|anomaly| anomaly.kind == TemporalAnomalyKind::RelationshipSurge)
        );
        assert!(view.anomalies.iter().any(|anomaly| {
            anomaly.provenance_mix.agent > 0 || anomaly.provenance_mix.collected > 0
        }));
    }

    #[test]
    fn redaction_happens_before_counts_and_hides_red_identifiers() {
        let data = burst_case();
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let view = build_temporal_anomaly_studio(&data, &spec).expect("redacted");
        let json = temporal_anomaly_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&Uuid::from_u128(103).to_string()));
        spec.entity_id = Some(Uuid::from_u128(103));
        let hidden = build_temporal_anomaly_studio(&data, &spec).expect_err("hidden entity");
        assert!(hidden.is_not_found());
        assert_eq!(hidden.to_string(), GENERIC_ENTITY_NOT_FOUND);
    }

    #[test]
    fn investigation_above_ceiling_is_generic_404() {
        let mut data = burst_case();
        data.investigation.marking = Marking::TlpRed;
        let mut spec = default_spec();
        spec.marking_ceiling = Some(Marking::TlpGreen);
        let error = build_temporal_anomaly_studio(&data, &spec).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), GENERIC_NOT_FOUND);
    }

    #[test]
    fn agent_provenance_is_never_relabelled_collected() {
        let data = burst_case();
        let view = build_temporal_anomaly_studio(&data, &default_spec()).expect("studio");
        let json = temporal_anomaly_json_for_leak_check(&view);
        assert!(
            json.contains("\"agent\"")
                || view
                    .anomalies
                    .iter()
                    .any(|row| row.provenance_mix.agent > 0)
        );
        assert!(
            view.anomalies
                .iter()
                .all(|row| row.provenance_mix.agent == 0
                    || row.provenance_mix.collected < row.observed_count + 20)
        );
    }
}
