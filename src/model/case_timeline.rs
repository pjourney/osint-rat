//! Unified multi-track case timeline for the Gotham Timeline & Activity Forensics Studio.
//!
//! Pure: no SQLite. Callers compose bi-temporal `as_of` / `known_at` projection and
//! [`crate::model::redact_investigation`] before invoking [`build_case_timeline`] so TLP
//! ceilings never leak higher-marked records into any track.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{Duration, SecondsFormat};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::audit::AuditEntry;
use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::event::Event;
use super::finding::Finding;
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::{effective_marking, marking_from_fields};
use super::relationship::Relationship;
use super::source::Source;
use super::timeline::{TimelineEvent, TimelineKind};
use super::watch::Alert;
use super::workspace::InvestigationData;

/// Default page size for timeline events.
pub const DEFAULT_TIMELINE_LIMIT: usize = 250;
/// Hard cap on `limit` query parameter.
pub const MAX_TIMELINE_LIMIT: usize = 1000;
/// Fixed histogram bucket count (deterministic).
pub const TIMELINE_BUCKET_COUNT: usize = 24;

/// Multi-track taxonomy for the unified case timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineTrack {
    Observation,
    Assertion,
    Relationship,
    Snapshot,
    WatchTrigger,
    Audit,
}

impl TimelineTrack {
    pub const ALL: [TimelineTrack; 6] = [
        TimelineTrack::Observation,
        TimelineTrack::Assertion,
        TimelineTrack::Relationship,
        TimelineTrack::Snapshot,
        TimelineTrack::WatchTrigger,
        TimelineTrack::Audit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TimelineTrack::Observation => "observation",
            TimelineTrack::Assertion => "assertion",
            TimelineTrack::Relationship => "relationship",
            TimelineTrack::Snapshot => "snapshot",
            TimelineTrack::WatchTrigger => "watch_trigger",
            TimelineTrack::Audit => "audit",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "observation" | "observations" | "event" | "events" | "finding" | "findings" => {
                Ok(TimelineTrack::Observation)
            }
            "assertion" | "assertions" | "property_assertion" => Ok(TimelineTrack::Assertion),
            "relationship" | "relationships" | "link" | "links" => Ok(TimelineTrack::Relationship),
            "snapshot" | "snapshots" | "collector" => Ok(TimelineTrack::Snapshot),
            "watch_trigger" | "watch" | "watches" | "alert" | "alerts" => {
                Ok(TimelineTrack::WatchTrigger)
            }
            "audit" | "audits" | "governance" => Ok(TimelineTrack::Audit),
            other => Err(format!("unknown timeline track {other:?}")),
        }
    }
}

/// Which temporal axis drives sorting, windowing, and histogram bucketing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineAxis {
    /// When the fact was recorded / ingested (default).
    Recorded,
    /// When the real-world event / assertion was valid.
    Valid,
}

impl TimelineAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            TimelineAxis::Recorded => "recorded",
            TimelineAxis::Valid => "valid",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "recorded" | "record" | "known" | "transaction" | "transaction_time" => {
                Ok(TimelineAxis::Recorded)
            }
            "valid" | "valid_time" | "valid_at" => Ok(TimelineAxis::Valid),
            other => Err(format!(
                "unknown timeline axis {other:?}; expected recorded or valid"
            )),
        }
    }
}

/// Sort order for timeline events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineOrder {
    Desc,
    Asc,
}

impl TimelineOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            TimelineOrder::Desc => "desc",
            TimelineOrder::Asc => "asc",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "desc" | "descending" | "newest" => Ok(TimelineOrder::Desc),
            "asc" | "ascending" | "oldest" => Ok(TimelineOrder::Asc),
            other => Err(format!(
                "unknown timeline order {other:?}; expected asc or desc"
            )),
        }
    }
}

/// Which clock produced [`CaseTimelineEvent::timestamp`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimestampKind {
    Recorded,
    Valid,
}

impl TimestampKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TimestampKind::Recorded => "recorded",
            TimestampKind::Valid => "valid",
        }
    }
}

/// Provenance badge filter (`COL` / `EXT` / `ANL` / `AI`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TimelineProvenanceBadge {
    Col,
    Ext,
    Anl,
    Ai,
}

impl TimelineProvenanceBadge {
    pub fn as_str(self) -> &'static str {
        match self {
            TimelineProvenanceBadge::Col => "COL",
            TimelineProvenanceBadge::Ext => "EXT",
            TimelineProvenanceBadge::Anl => "ANL",
            TimelineProvenanceBadge::Ai => "AI",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "COL" | "COLLECTED" => Ok(TimelineProvenanceBadge::Col),
            "EXT" | "EXTERNAL" => Ok(TimelineProvenanceBadge::Ext),
            "ANL" | "ANALYST" | "ANALYTICAL" => Ok(TimelineProvenanceBadge::Anl),
            "AI" | "AGENT" => Ok(TimelineProvenanceBadge::Ai),
            other => Err(format!(
                "unknown provenance badge {other:?}; expected COL, EXT, ANL, or AI"
            )),
        }
    }

    pub fn from_provenance(provenance: Provenance) -> Self {
        match provenance {
            Provenance::Collected => TimelineProvenanceBadge::Col,
            Provenance::External => TimelineProvenanceBadge::Ext,
            Provenance::Analyst | Provenance::Analytical => TimelineProvenanceBadge::Anl,
            Provenance::Agent => TimelineProvenanceBadge::Ai,
        }
    }
}

/// Query options for [`build_case_timeline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseTimelineOptions {
    pub axis: TimelineAxis,
    pub order: TimelineOrder,
    pub tracks: Option<BTreeSet<TimelineTrack>>,
    pub provenance: Option<BTreeSet<TimelineProvenanceBadge>>,
    pub entity_id: Option<Uuid>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub limit: usize,
}

impl Default for CaseTimelineOptions {
    fn default() -> Self {
        Self {
            axis: TimelineAxis::Recorded,
            order: TimelineOrder::Desc,
            tracks: None,
            provenance: None,
            entity_id: None,
            from: None,
            to: None,
            limit: DEFAULT_TIMELINE_LIMIT,
        }
    }
}

/// One unified timeline row (safe for API serialization).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseTimelineEvent {
    pub id: String,
    pub track: TimelineTrack,
    pub timestamp: Timestamp,
    pub recorded_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Timestamp>,
    pub timestamp_kind: TimestampKind,
    pub title: String,
    pub summary: String,
    /// `COL` / `EXT` / `ANL` / `AI`, or omitted for system audit rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    pub marking: String,
    pub entity_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    /// Safe structured summary fields (never raw secrets or unredacted payloads).
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

/// Per-track counts after filtering (before page limit).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineTrackCounts {
    pub observation: usize,
    pub assertion: usize,
    pub relationship: usize,
    pub snapshot: usize,
    pub watch_trigger: usize,
    pub audit: usize,
}

impl TimelineTrackCounts {
    fn bump(&mut self, track: TimelineTrack) {
        match track {
            TimelineTrack::Observation => self.observation += 1,
            TimelineTrack::Assertion => self.assertion += 1,
            TimelineTrack::Relationship => self.relationship += 1,
            TimelineTrack::Snapshot => self.snapshot += 1,
            TimelineTrack::WatchTrigger => self.watch_trigger += 1,
            TimelineTrack::Audit => self.audit += 1,
        }
    }

    pub fn get(&self, track: TimelineTrack) -> usize {
        match track {
            TimelineTrack::Observation => self.observation,
            TimelineTrack::Assertion => self.assertion,
            TimelineTrack::Relationship => self.relationship,
            TimelineTrack::Snapshot => self.snapshot,
            TimelineTrack::WatchTrigger => self.watch_trigger,
            TimelineTrack::Audit => self.audit,
        }
    }
}

/// One histogram bucket with optional per-track stacking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineHistogramBucket {
    pub start: Timestamp,
    pub end: Timestamp,
    pub label: String,
    pub count: usize,
    pub track_counts: TimelineTrackCounts,
}

/// Deterministic multi-track timeline report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseTimelineReport {
    pub events: Vec<CaseTimelineEvent>,
    pub total_matching: usize,
    pub truncated: bool,
    pub limit: usize,
    pub axis: TimelineAxis,
    pub order: TimelineOrder,
    pub track_counts: TimelineTrackCounts,
    pub buckets: Vec<TimelineHistogramBucket>,
}

/// Builds a filtered, ordered, paginated multi-track timeline from an already-redacted snapshot.
pub fn build_case_timeline(
    data: &InvestigationData,
    options: &CaseTimelineOptions,
) -> CaseTimelineReport {
    let limit = options.limit.clamp(1, MAX_TIMELINE_LIMIT);
    let mut events = collect_raw_events(data);
    for event in &mut events {
        apply_axis(event, options.axis);
    }
    let entity_members: Option<HashSet<Uuid>> = options
        .entity_id
        .map(|id| data.member_ids_of(id).into_iter().collect::<HashSet<_>>());
    events.retain(|event| {
        track_allowed(options.tracks.as_ref(), event.track)
            && provenance_allowed(options.provenance.as_ref(), event.provenance.as_deref())
            && entity_touches(entity_members.as_ref(), &event.entity_ids)
            && in_window(event.timestamp, options.from, options.to)
    });
    let mut track_counts = TimelineTrackCounts::default();
    for event in &events {
        track_counts.bump(event.track);
    }
    let buckets = build_histogram_buckets(&events);
    let total_matching = events.len();
    sort_timeline_events(&mut events, options.order);
    let truncated = total_matching > limit;
    events.truncate(limit);
    CaseTimelineReport {
        events,
        total_matching,
        truncated,
        limit,
        axis: options.axis,
        order: options.order,
        track_counts,
        buckets,
    }
}

/// Parses a comma-separated track list. Empty / whitespace → `None` (all tracks).
pub fn parse_tracks_csv(raw: Option<&str>) -> Result<Option<BTreeSet<TimelineTrack>>, String> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let mut tracks = BTreeSet::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        tracks.insert(TimelineTrack::parse(trimmed)?);
    }
    if tracks.is_empty() {
        return Ok(None);
    }
    Ok(Some(tracks))
}

/// Parses a comma-separated provenance badge list.
pub fn parse_provenance_csv(
    raw: Option<&str>,
) -> Result<Option<BTreeSet<TimelineProvenanceBadge>>, String> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let mut badges = BTreeSet::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        badges.insert(TimelineProvenanceBadge::parse(trimmed)?);
    }
    if badges.is_empty() {
        return Ok(None);
    }
    Ok(Some(badges))
}

/// Parses and clamps `limit` (default [`DEFAULT_TIMELINE_LIMIT`], max [`MAX_TIMELINE_LIMIT`]).
pub fn parse_timeline_limit(raw: Option<u32>) -> Result<usize, String> {
    match raw {
        None => Ok(DEFAULT_TIMELINE_LIMIT),
        Some(0) => Err("limit must be at least 1".into()),
        Some(value) if value as usize > MAX_TIMELINE_LIMIT => Err(format!(
            "limit {value} exceeds maximum {MAX_TIMELINE_LIMIT}"
        )),
        Some(value) => Ok(value as usize),
    }
}

fn collect_raw_events(data: &InvestigationData) -> Vec<CaseTimelineEvent> {
    let case_marking = data.investigation.marking;
    let mut events = Vec::new();
    let mut observation_keys: HashSet<(TimelineKind, Timestamp, String)> = HashSet::new();
    for event in &data.events {
        observation_keys.insert((event.kind.clone(), event.started_at, event.title.clone()));
        events.push(event_from_case_event(data, case_marking, event));
    }
    for event in &data.timeline {
        if observation_keys.contains(&(event.kind.clone(), event.occurred_at, event.title.clone()))
        {
            continue;
        }
        events.push(event_from_timeline_log(data, case_marking, event));
    }
    for finding in &data.findings {
        events.push(event_from_finding(case_marking, finding));
    }
    for source in &data.sources {
        let collector = source.collector.as_deref().map(str::trim).unwrap_or("");
        if collector.is_empty() {
            events.push(event_from_source_observation(data, case_marking, source));
        } else {
            events.push(event_from_snapshot_source(data, case_marking, source));
        }
    }
    for assertion in &data.property_assertions {
        if data.is_absorbed(assertion.entity_id) {
            continue;
        }
        events.push(event_from_assertion(data, case_marking, assertion));
    }
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        events.push(event_from_relationship(data, case_marking, relationship));
    }
    for alert in &data.alerts {
        events.push(event_from_alert(data, case_marking, alert));
    }
    for entry in &data.audit {
        events.push(event_from_audit(data, case_marking, entry));
    }
    events
}

fn apply_axis(event: &mut CaseTimelineEvent, axis: TimelineAxis) {
    match axis {
        TimelineAxis::Recorded => {
            event.timestamp = event.recorded_at;
            event.timestamp_kind = TimestampKind::Recorded;
        }
        TimelineAxis::Valid => match event.valid_from {
            Some(valid) => {
                event.timestamp = valid;
                event.timestamp_kind = TimestampKind::Valid;
            }
            None => {
                event.timestamp = event.recorded_at;
                event.timestamp_kind = TimestampKind::Recorded;
            }
        },
    }
}

fn track_allowed(tracks: Option<&BTreeSet<TimelineTrack>>, track: TimelineTrack) -> bool {
    tracks.is_none_or(|set| set.contains(&track))
}

fn provenance_allowed(
    badges: Option<&BTreeSet<TimelineProvenanceBadge>>,
    badge: Option<&str>,
) -> bool {
    let Some(wanted) = badges else {
        return true;
    };
    let Some(badge) = badge else {
        return false;
    };
    wanted.iter().any(|item| item.as_str() == badge)
}

fn entity_touches(members: Option<&HashSet<Uuid>>, entity_ids: &[Uuid]) -> bool {
    let Some(members) = members else {
        return true;
    };
    entity_ids.iter().any(|id| members.contains(id))
}

fn in_window(timestamp: Timestamp, from: Option<Timestamp>, to: Option<Timestamp>) -> bool {
    if from.is_some_and(|bound| timestamp < bound) {
        return false;
    }
    if to.is_some_and(|bound| timestamp > bound) {
        return false;
    }
    true
}

fn sort_timeline_events(events: &mut [CaseTimelineEvent], order: TimelineOrder) {
    events.sort_by(|left, right| {
        let time = match order {
            TimelineOrder::Desc => right.timestamp.cmp(&left.timestamp),
            TimelineOrder::Asc => left.timestamp.cmp(&right.timestamp),
        };
        time.then_with(|| left.id.cmp(&right.id))
    });
}

fn build_histogram_buckets(events: &[CaseTimelineEvent]) -> Vec<TimelineHistogramBucket> {
    if events.is_empty() {
        return Vec::new();
    }
    let mut times: Vec<Timestamp> = events.iter().map(|event| event.timestamp).collect();
    times.sort();
    let Some(min) = times.first().copied() else {
        return Vec::new();
    };
    let Some(max) = times.last().copied() else {
        return Vec::new();
    };
    let span_ms = (max - min).num_milliseconds().max(1);
    let width_ms = (span_ms / TIMELINE_BUCKET_COUNT as i64).max(1);
    let mut buckets = Vec::with_capacity(TIMELINE_BUCKET_COUNT);
    for index in 0..TIMELINE_BUCKET_COUNT {
        let start = min + Duration::milliseconds(width_ms * index as i64);
        let end = if index + 1 == TIMELINE_BUCKET_COUNT {
            max + Duration::milliseconds(1)
        } else {
            min + Duration::milliseconds(width_ms * (index as i64 + 1))
        };
        buckets.push(TimelineHistogramBucket {
            start,
            end,
            label: start.to_rfc3339_opts(SecondsFormat::Secs, true),
            count: 0,
            track_counts: TimelineTrackCounts::default(),
        });
    }
    for event in events {
        let offset_ms = (event.timestamp - min).num_milliseconds().max(0);
        let mut index = (offset_ms / width_ms) as usize;
        if index >= TIMELINE_BUCKET_COUNT {
            index = TIMELINE_BUCKET_COUNT - 1;
        }
        if let Some(bucket) = buckets.get_mut(index) {
            bucket.count += 1;
            bucket.track_counts.bump(event.track);
        }
    }
    buckets
}

fn find_entity(data: &InvestigationData, id: Uuid) -> Option<&Entity> {
    data.entities.iter().find(|entity| entity.id == id)
}

fn marking_label(case: Marking, object: Marking) -> String {
    effective_marking(case, object).as_str().to_string()
}

fn provenance_badge(provenance: Provenance) -> String {
    TimelineProvenanceBadge::from_provenance(provenance)
        .as_str()
        .to_string()
}

fn event_from_case_event(
    data: &InvestigationData,
    case: Marking,
    event: &Event,
) -> CaseTimelineEvent {
    let mut entity_ids: Vec<Uuid> = event
        .entity_ids
        .iter()
        .copied()
        .filter(|id| !data.is_absorbed(*id))
        .map(|id| data.canonical_id(id))
        .collect();
    entity_ids.sort_unstable();
    entity_ids.dedup();
    let object_marking = marking_from_fields(&event.fields);
    let mut metadata = BTreeMap::new();
    metadata.insert("kind".into(), event.kind.as_str().to_string());
    metadata.insert("origin".into(), "event".into());
    metadata.insert("short_ref".into(), event.short_ref().to_string());
    CaseTimelineEvent {
        id: format!("observation:event:{}", event.id),
        track: TimelineTrack::Observation,
        timestamp: event.created_at,
        recorded_at: event.created_at,
        valid_from: Some(event.started_at),
        valid_to: event.ended_at,
        timestamp_kind: TimestampKind::Recorded,
        title: event.title.clone(),
        summary: truncate_summary(&event.description),
        provenance: Some(provenance_badge(event.provenance)),
        marking: marking_label(case, object_marking),
        entity_ids,
        source_id: event.source_id,
        metadata,
    }
}

fn event_from_timeline_log(
    data: &InvestigationData,
    case: Marking,
    event: &TimelineEvent,
) -> CaseTimelineEvent {
    let mut entity_ids = Vec::new();
    if let Some(entity_id) = event.entity_id
        && !data.is_absorbed(entity_id)
    {
        entity_ids.push(data.canonical_id(entity_id));
    }
    let mut metadata = BTreeMap::new();
    metadata.insert("kind".into(), event.kind.as_str().to_string());
    metadata.insert("origin".into(), "timeline_log".into());
    metadata.insert("short_ref".into(), event.short_ref().to_string());
    CaseTimelineEvent {
        id: format!("observation:log:{}", event.id),
        track: TimelineTrack::Observation,
        timestamp: event.created_at,
        recorded_at: event.created_at,
        valid_from: Some(event.occurred_at),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: event.title.clone(),
        summary: truncate_summary(&event.description),
        provenance: Some(provenance_badge(event.provenance)),
        marking: marking_label(case, Marking::Unmarked),
        entity_ids,
        source_id: event.source_id,
        metadata,
    }
}

fn event_from_finding(case: Marking, finding: &Finding) -> CaseTimelineEvent {
    let mut metadata = BTreeMap::new();
    metadata.insert("origin".into(), "finding".into());
    metadata.insert("short_ref".into(), finding.short_ref().to_string());
    metadata.insert("confidence".into(), finding.confidence.as_str().to_string());
    CaseTimelineEvent {
        id: format!("observation:finding:{}", finding.id),
        track: TimelineTrack::Observation,
        timestamp: finding.created_at,
        recorded_at: finding.created_at,
        valid_from: Some(finding.created_at),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: finding.title.clone(),
        summary: truncate_summary(&finding.details),
        provenance: Some(provenance_badge(finding.provenance)),
        marking: marking_label(case, finding.marking),
        entity_ids: Vec::new(),
        source_id: finding.source_ids.first().copied(),
        metadata,
    }
}

fn event_from_source_observation(
    data: &InvestigationData,
    case: Marking,
    source: &Source,
) -> CaseTimelineEvent {
    let object_marking = marking_from_fields(&source.fields);
    let mut metadata = BTreeMap::new();
    metadata.insert("origin".into(), "source".into());
    metadata.insert("kind".into(), source.kind.as_str().to_string());
    metadata.insert("short_ref".into(), source.short_ref().to_string());
    CaseTimelineEvent {
        id: format!("observation:source:{}", source.id),
        track: TimelineTrack::Observation,
        timestamp: source.retrieved_at,
        recorded_at: source.retrieved_at,
        valid_from: source.published_at.or(Some(source.retrieved_at)),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: source.title.clone(),
        summary: truncate_summary(source.kind.label()),
        provenance: Some(provenance_badge(source.provenance)),
        marking: marking_label(case, object_marking),
        entity_ids: entities_citing_source(data, source.id),
        source_id: Some(source.id),
        metadata,
    }
}

fn event_from_assertion(
    data: &InvestigationData,
    case: Marking,
    assertion: &PropertyAssertion,
) -> CaseTimelineEvent {
    let entity_id = data.canonical_id(assertion.entity_id);
    let object_marking = if assertion.key == OBJECT_MARKING_FIELD {
        Marking::parse(&assertion.value).unwrap_or(Marking::Unmarked)
    } else {
        find_entity(data, entity_id)
            .map(Entity::marking)
            .unwrap_or(Marking::Unmarked)
    };
    let mut metadata = BTreeMap::new();
    metadata.insert("key".into(), assertion.key.clone());
    metadata.insert("value".into(), truncate_summary(&assertion.value));
    metadata.insert(
        "active".into(),
        if assertion.is_active() {
            "true".into()
        } else {
            "false".into()
        },
    );
    CaseTimelineEvent {
        id: format!("assertion:{}", assertion.id),
        track: TimelineTrack::Assertion,
        timestamp: assertion.asserted_at,
        recorded_at: assertion.asserted_at,
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
        timestamp_kind: TimestampKind::Recorded,
        title: format!("{} = {}", assertion.key, truncate_summary(&assertion.value)),
        summary: format!(
            "Property assertion on {}",
            short_entity_label(data, entity_id)
        ),
        provenance: Some(provenance_badge(assertion.provenance)),
        marking: marking_label(case, object_marking),
        entity_ids: vec![entity_id],
        source_id: assertion.source_id,
        metadata,
    }
}

fn event_from_relationship(
    data: &InvestigationData,
    case: Marking,
    relationship: &Relationship,
) -> CaseTimelineEvent {
    let from_id = data.canonical_id(relationship.from_id);
    let to_id = data.canonical_id(relationship.to_id);
    let from_marking = find_entity(data, from_id)
        .map(Entity::marking)
        .unwrap_or(Marking::Unmarked);
    let to_marking = find_entity(data, to_id)
        .map(Entity::marking)
        .unwrap_or(Marking::Unmarked);
    let edge_marking = effective_marking(case, from_marking).restrict(to_marking);
    let mut metadata = BTreeMap::new();
    metadata.insert("kind".into(), relationship.kind.clone());
    metadata.insert("from_id".into(), from_id.to_string());
    metadata.insert("to_id".into(), to_id.to_string());
    metadata.insert("short_ref".into(), relationship.short_ref().to_string());
    let mut entity_ids = vec![from_id, to_id];
    entity_ids.sort_unstable();
    entity_ids.dedup();
    CaseTimelineEvent {
        id: format!("relationship:{}", relationship.id),
        track: TimelineTrack::Relationship,
        timestamp: relationship.created_at,
        recorded_at: relationship.created_at,
        valid_from: relationship.valid_from,
        valid_to: relationship.valid_to,
        timestamp_kind: TimestampKind::Recorded,
        title: format!(
            "{} {} {}",
            short_entity_label(data, from_id),
            relationship.kind,
            short_entity_label(data, to_id)
        ),
        summary: truncate_summary(&relationship.notes),
        provenance: Some(provenance_badge(relationship.provenance)),
        marking: edge_marking.as_str().to_string(),
        entity_ids,
        source_id: relationship.source_ids.first().copied(),
        metadata,
    }
}

fn event_from_snapshot_source(
    data: &InvestigationData,
    case: Marking,
    source: &Source,
) -> CaseTimelineEvent {
    let object_marking = marking_from_fields(&source.fields);
    let collector = source
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("collector");
    let mut metadata = BTreeMap::new();
    metadata.insert("collector".into(), collector.to_string());
    metadata.insert("origin".into(), "snapshot".into());
    metadata.insert("short_ref".into(), source.short_ref().to_string());
    if let Some(hash) = source.content_hash.as_deref() {
        metadata.insert("content_hash".into(), hash.chars().take(16).collect());
    }
    CaseTimelineEvent {
        id: format!("snapshot:{}", source.id),
        track: TimelineTrack::Snapshot,
        timestamp: source.retrieved_at,
        recorded_at: source.retrieved_at,
        valid_from: Some(source.retrieved_at),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: format!("{collector}: {}", source.title),
        summary: truncate_summary(source.kind.label()),
        provenance: Some(provenance_badge(source.provenance)),
        marking: marking_label(case, object_marking),
        entity_ids: entities_citing_source(data, source.id),
        source_id: Some(source.id),
        metadata,
    }
}

fn event_from_alert(data: &InvestigationData, case: Marking, alert: &Alert) -> CaseTimelineEvent {
    let mut entity_ids: Vec<Uuid> = alert
        .matched_entity_ids
        .iter()
        .copied()
        .filter(|id| !data.is_absorbed(*id))
        .map(|id| data.canonical_id(id))
        .collect();
    entity_ids.sort_unstable();
    entity_ids.dedup();
    let mut metadata = BTreeMap::new();
    metadata.insert("rule_id".into(), alert.rule_id.to_string());
    metadata.insert("rule_name".into(), alert.rule_name.clone());
    metadata.insert("severity".into(), alert.severity.as_str().to_string());
    metadata.insert("status".into(), alert.status.as_str().to_string());
    CaseTimelineEvent {
        id: format!("watch_trigger:{}", alert.id),
        track: TimelineTrack::WatchTrigger,
        timestamp: alert.created_at,
        recorded_at: alert.created_at,
        valid_from: Some(alert.created_at),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: alert.title.clone(),
        summary: truncate_summary(&alert.summary),
        provenance: Some(provenance_badge(alert.provenance)),
        marking: marking_label(case, Marking::Unmarked),
        entity_ids,
        source_id: None,
        metadata,
    }
}

fn event_from_audit(
    data: &InvestigationData,
    case: Marking,
    entry: &AuditEntry,
) -> CaseTimelineEvent {
    let mut entity_ids: Vec<Uuid> = entry
        .target_ids
        .iter()
        .copied()
        .filter(|id| find_entity(data, *id).is_some() && !data.is_absorbed(*id))
        .map(|id| data.canonical_id(id))
        .collect();
    entity_ids.sort_unstable();
    entity_ids.dedup();
    let mut metadata = BTreeMap::new();
    metadata.insert("kind".into(), entry.kind.as_str().to_string());
    metadata.insert("actor".into(), entry.actor.clone());
    metadata.insert("short_ref".into(), entry.short_ref().to_string());
    CaseTimelineEvent {
        id: format!("audit:{}", entry.id),
        track: TimelineTrack::Audit,
        timestamp: entry.occurred_at,
        recorded_at: entry.occurred_at,
        valid_from: Some(entry.occurred_at),
        valid_to: None,
        timestamp_kind: TimestampKind::Recorded,
        title: entry.kind.label().to_string(),
        summary: truncate_summary(&entry.summary),
        provenance: None,
        marking: marking_label(case, Marking::Unmarked),
        entity_ids,
        source_id: None,
        metadata,
    }
}

fn entities_citing_source(data: &InvestigationData, source_id: Uuid) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id) && entity.source_ids.contains(&source_id))
        .map(|entity| data.canonical_id(entity.id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn short_entity_label(data: &InvestigationData, entity_id: Uuid) -> String {
    match find_entity(data, entity_id) {
        Some(entity) => {
            let name = entity.display_name();
            if name.is_empty() {
                entity.short_ref().to_string()
            } else {
                name.to_string()
            }
        }
        None => entity_id.to_string(),
    }
}

fn truncate_summary(raw: &str) -> String {
    const MAX: usize = 240;
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX {
        return trimmed.to_string();
    }
    let mut out = String::new();
    for (index, ch) in trimmed.chars().enumerate() {
        if index >= MAX.saturating_sub(1) {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AlertStatus, Confidence, EntityKind, Fields, Investigation, Provenance, Relationship,
        SourceKind, TimelineKind, WatchSeverity, now,
    };
    use chrono::{TimeZone, Utc};

    fn empty_case(marking: Marking) -> InvestigationData {
        let stamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::new_v4(),
            name: "timeline-test".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp,
            updated_at: stamp,
        })
    }

    fn entity(investigation_id: Uuid, id: Uuid, seq: i64, value: &str) -> Entity {
        Entity {
            id,
            investigation_id,
            seq,
            kind: EntityKind::Domain,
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

    #[test]
    fn multi_track_counts_and_entity_filter() {
        let mut data = empty_case(Marking::TlpGreen);
        let investigation_id = data.investigation.id;
        let alpha = Uuid::new_v4();
        let beta = Uuid::new_v4();
        data.entities = vec![
            entity(investigation_id, alpha, 1, "alpha.example"),
            entity(investigation_id, beta, 2, "beta.example"),
        ];
        let stamp = now();
        data.events.push(Event {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            kind: TimelineKind::Observed,
            title: "seen alpha".into(),
            description: "desc".into(),
            started_at: stamp,
            ended_at: None,
            provenance: Provenance::External,
            source_id: None,
            page_id: None,
            fields: Fields::new(),
            entity_ids: vec![alpha],
            created_at: stamp,
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id,
            entity_id: alpha,
            key: "asn".into(),
            value: "64500".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp,
            superseded_at: None,
            superseded_by: None,
            valid_from: Some(stamp),
            valid_to: None,
            admiralty: None,
        });
        data.relationships.push(Relationship {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            from_id: alpha,
            to_id: beta,
            kind: "resolves_to".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp,
            valid_from: Some(stamp),
            valid_to: None,
        });
        data.alerts.push(Alert {
            id: Uuid::new_v4(),
            investigation_id,
            rule_id: Uuid::new_v4(),
            rule_name: "watch".into(),
            severity: WatchSeverity::High,
            status: AlertStatus::Open,
            provenance: Provenance::Analytical,
            fingerprint: "fp".into(),
            title: "trigger".into(),
            summary: "hit".into(),
            matched_entity_ids: vec![beta],
            created_at: stamp,
            updated_at: stamp,
            triaged_at: None,
            triage_note: None,
        });
        let report = build_case_timeline(&data, &CaseTimelineOptions::default());
        assert!(report.track_counts.observation >= 1);
        assert_eq!(report.track_counts.assertion, 1);
        assert_eq!(report.track_counts.relationship, 1);
        assert_eq!(report.track_counts.watch_trigger, 1);
        assert!(!report.buckets.is_empty());
        let focused = build_case_timeline(
            &data,
            &CaseTimelineOptions {
                entity_id: Some(alpha),
                ..CaseTimelineOptions::default()
            },
        );
        assert!(
            focused
                .events
                .iter()
                .all(|event| event.entity_ids.contains(&alpha))
        );
        assert!(
            !focused
                .events
                .iter()
                .any(|event| event.track == TimelineTrack::WatchTrigger)
        );
    }

    #[test]
    fn axis_valid_falls_back_and_tags_timestamp_kind() {
        let mut data = empty_case(Marking::Unmarked);
        let investigation_id = data.investigation.id;
        let stamp = now();
        let entity_id = Uuid::new_v4();
        data.entities
            .push(entity(investigation_id, entity_id, 1, "x.example"));
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id,
            entity_id,
            key: "note".into(),
            value: "x".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Low,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp,
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        let report = build_case_timeline(
            &data,
            &CaseTimelineOptions {
                axis: TimelineAxis::Valid,
                tracks: Some(BTreeSet::from([TimelineTrack::Assertion])),
                ..CaseTimelineOptions::default()
            },
        );
        assert_eq!(report.events.len(), 1);
        assert_eq!(report.events[0].timestamp_kind, TimestampKind::Recorded);
        assert_eq!(report.events[0].timestamp, stamp);
    }

    #[test]
    fn parse_helpers_reject_unknown_values() {
        assert!(TimelineTrack::parse("nope").is_err());
        assert!(TimelineAxis::parse("sideways").is_err());
        assert!(TimelineOrder::parse("random").is_err());
        assert!(TimelineProvenanceBadge::parse("ZZ").is_err());
        assert!(parse_timeline_limit(Some(0)).is_err());
        assert!(parse_timeline_limit(Some(1001)).is_err());
        assert_eq!(
            parse_timeline_limit(None).expect("default"),
            DEFAULT_TIMELINE_LIMIT
        );
        let tracks = parse_tracks_csv(Some("observation,audit")).expect("ok");
        assert_eq!(tracks.expect("set").len(), 2);
    }

    #[test]
    fn snapshot_track_from_collector_source() {
        let mut data = empty_case(Marking::TlpClear);
        let investigation_id = data.investigation.id;
        let stamp = Utc
            .with_ymd_and_hms(2024, 6, 1, 12, 0, 0)
            .single()
            .unwrap_or_else(now);
        data.sources.push(Source {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            kind: SourceKind::Dns,
            title: "dns run".into(),
            url: None,
            retrieved_at: stamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: Some("abc".into()),
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        let report = build_case_timeline(
            &data,
            &CaseTimelineOptions {
                tracks: Some(BTreeSet::from([TimelineTrack::Snapshot])),
                ..CaseTimelineOptions::default()
            },
        );
        assert_eq!(report.total_matching, 1);
        assert_eq!(report.events[0].track, TimelineTrack::Snapshot);
        assert_eq!(report.events[0].provenance.as_deref(), Some("COL"));
    }
}
