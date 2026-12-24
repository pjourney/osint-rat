//! Pattern-of-life and temporal co-occurrence analytics.
//!
//! Pure domain logic over an already-projected [`InvestigationData`] snapshot: no SQLite,
//! no store writes, and no identity merges. Callers apply [`super::temporal::snapshot_as_of`]
//! and [`super::redaction::redact_investigation`] before invoking these functions so analytics
//! never see above-ceiling or future-as-of records.
//!
//! Temporal co-occurrence is an analytical lead (`ANL`-level inspection). It is **never** an
//! automatic link, never an identity merge, and never written back to the store.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Timestamp;
use super::workspace::InvestigationData;

/// Default daily bucket for burst detection (86_400 seconds).
pub const DEFAULT_BUCKET_SECS: u64 = 86_400;
/// Default z-score threshold for burst flagging.
pub const DEFAULT_Z_THRESHOLD: f64 = 2.0;
/// Default co-occurrence window (one hour).
pub const DEFAULT_WINDOW_SECS: u64 = 3_600;
/// Default ranked co-occurrence pair limit.
pub const DEFAULT_CO_OCCURRENCE_LIMIT: usize = 25;
/// Default minimum co-occurrence count to include a pair.
pub const DEFAULT_MIN_CO_OCCURRENCES: usize = 2;
/// Minimum observation count inside a bucket before it may be flagged as a burst.
pub const MIN_BURST_COUNT: u64 = 3;
/// Inclusive timezone offset bounds in minutes (`-12h` … `+14h`).
pub const MIN_TZ_OFFSET_MINUTES: i32 = -720;
pub const MAX_TZ_OFFSET_MINUTES: i32 = 840;
/// Sample co-occurrence timestamps retained per pair.
pub const MAX_CO_OCCURRENCE_SAMPLES: usize = 5;
/// Upper bound for burst `bucket_secs` (~100 years). Rejects values that would
/// wrap `u64 as i64` or panic inside [`Duration::seconds`] / `DateTime` addition.
pub const MAX_BUCKET_SECS: u64 = 366 * 86_400 * 100;
/// Upper bound for co-occurrence `window_secs` (~100 years). Same panic floor as
/// [`MAX_BUCKET_SECS`].
pub const MAX_WINDOW_SECS: u64 = 366 * 86_400 * 100;
/// Quiet-gap floor when using the adaptive inter-arrival heuristic (24 hours).
const MIN_ADAPTIVE_GAP_SECS: i64 = 86_400;
/// Multiplier on the median inter-arrival used by the adaptive quiet-gap threshold.
const ADAPTIVE_GAP_MEDIAN_FACTOR: i64 = 3;

/// Why a pattern-of-life / co-occurrence query could not run.
#[derive(Clone, Debug, PartialEq)]
pub enum PatternOfLifeError {
    /// `bucket_secs` was zero or above [`MAX_BUCKET_SECS`].
    InvalidBucketSecs,
    /// `window_secs` was zero or above [`MAX_WINDOW_SECS`].
    InvalidWindowSecs,
    /// `tz_offset_minutes` outside [`MIN_TZ_OFFSET_MINUTES`]..=[`MAX_TZ_OFFSET_MINUTES`].
    InvalidTzOffset(i32),
    /// `z_threshold` was non-finite or ≤ 0.
    InvalidZThreshold(f64),
    /// Optional entity filter named an unknown or absorbed id.
    UnknownEntity(Uuid),
}

impl std::fmt::Display for PatternOfLifeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidBucketSecs => {
                write!(formatter, "bucket_secs must be in 1..={MAX_BUCKET_SECS}")
            }
            Self::InvalidWindowSecs => {
                write!(formatter, "window_secs must be in 1..={MAX_WINDOW_SECS}")
            }
            Self::InvalidTzOffset(value) => write!(
                formatter,
                "tz_offset_minutes must be in [{MIN_TZ_OFFSET_MINUTES}, {MAX_TZ_OFFSET_MINUTES}]; got {value}"
            ),
            Self::InvalidZThreshold(value) => write!(
                formatter,
                "z_threshold must be finite and greater than 0; got {value}"
            ),
            Self::UnknownEntity(id) => write!(formatter, "unknown entity {id}"),
        }
    }
}

impl std::error::Error for PatternOfLifeError {}

/// Provenance kind for a dated activity observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Event,
    AssertionValidFrom,
    AssertionRecordedAt,
    RelationshipValidFrom,
    RelationshipCreatedAt,
}

impl ObservationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::AssertionValidFrom => "assertion_valid_from",
            Self::AssertionRecordedAt => "assertion_recorded_at",
            Self::RelationshipValidFrom => "relationship_valid_from",
            Self::RelationshipCreatedAt => "relationship_created_at",
        }
    }
}

/// One dated observation extracted from the projected investigation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityObservation {
    pub timestamp: Timestamp,
    pub entity_id: Option<Uuid>,
    pub kind: ObservationKind,
    pub source_id: Option<Uuid>,
}

/// Inclusive activity span for cadence reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSpan {
    pub first: Timestamp,
    pub last: Timestamp,
    pub total_observations: u64,
    pub active_days: u64,
}

/// A significant lull between consecutive observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietGap {
    pub start: Timestamp,
    pub end: Timestamp,
    pub duration_secs: i64,
}

/// A time bucket whose activity count exceeds the burst baseline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemporalBurst {
    pub bucket_start: Timestamp,
    pub bucket_end: Timestamp,
    pub count: u64,
    pub baseline_mean: f64,
    pub z_score: f64,
    pub entity_ids: Vec<Uuid>,
}

/// Tunables for [`pattern_of_life_report`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatternOfLifeOptions {
    pub entity_id: Option<Uuid>,
    pub tz_offset_minutes: i32,
    pub bucket_secs: u64,
    pub z_threshold: f64,
    pub gap_threshold_secs: Option<i64>,
}

impl Default for PatternOfLifeOptions {
    fn default() -> Self {
        Self {
            entity_id: None,
            tz_offset_minutes: 0,
            bucket_secs: DEFAULT_BUCKET_SECS,
            z_threshold: DEFAULT_Z_THRESHOLD,
            gap_threshold_secs: None,
        }
    }
}

/// Cadence, quiet-gap, and burst report for an investigation (or one entity).
///
/// Analytical only — never mutates the store and never implies identity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternOfLifeReport {
    pub entity_id: Option<Uuid>,
    pub tz_offset_minutes: i32,
    pub observation_count: u64,
    pub hour_of_day: [u64; 24],
    pub day_of_week: [u64; 7],
    pub hour_of_week: [[u64; 24]; 7],
    pub peak_hours: Vec<u8>,
    pub peak_days: Vec<u8>,
    pub active_span: Option<TimeSpan>,
    pub cadence_entropy_bits: f64,
    pub quiet_gaps: Vec<QuietGap>,
    pub bursts: Vec<TemporalBurst>,
    /// Always true: temporal pattern-of-life is inspection, not a write-back.
    pub analytical_lead_only: bool,
}

/// Tunables for [`co_occurrence_report`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoOccurrenceOptions {
    pub window_secs: u64,
    pub min_co_occurrences: usize,
    pub limit: usize,
}

impl Default for CoOccurrenceOptions {
    fn default() -> Self {
        Self {
            window_secs: DEFAULT_WINDOW_SECS,
            min_co_occurrences: DEFAULT_MIN_CO_OCCURRENCES,
            limit: DEFAULT_CO_OCCURRENCE_LIMIT,
        }
    }
}

/// Temporal co-occurrence stats for one canonical entity pair (`entity_a < entity_b`).
///
/// This is an analytical lead (`ANL`), never an automatic link or identity merge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoOccurrencePair {
    pub entity_a: Uuid,
    pub entity_b: Uuid,
    pub co_occurrence_count: u64,
    pub entity_a_count: u64,
    pub entity_b_count: u64,
    pub jaccard: f64,
    pub first_co_occurrence: Timestamp,
    pub last_co_occurrence: Timestamp,
    pub min_delta_secs: i64,
    pub sample_timestamps: Vec<Timestamp>,
}

/// Ranked temporal co-occurrence report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoOccurrenceReport {
    pub window_secs: u64,
    pub min_co_occurrences: usize,
    pub pair_count: usize,
    pub pairs: Vec<CoOccurrencePair>,
    /// Explicit invariant: co-occurrence never writes links or merges.
    pub analytical_lead_only: bool,
    pub never_auto_link: bool,
    pub never_writes_store: bool,
}

/// Deterministically extract dated observations from a projected investigation.
///
/// Sources:
/// - Timeline [`super::event::Event`] records (one observation per associated entity, or
///   case-level when unlinked), anchored at `started_at`.
/// - [`super::assertion::PropertyAssertion`] `valid_from` / `asserted_at` (recorded-at),
///   deduplicated per assertion so identical stamps are not double-counted.
/// - [`super::relationship::Relationship`] `valid_from` / `created_at` for both endpoints,
///   likewise deduplicated per relationship+endpoint.
///
/// Absorbed entities are skipped. Output is sorted by `(timestamp, entity_id, kind)`.
pub fn extract_activity_observations(data: &InvestigationData) -> Vec<ActivityObservation> {
    let mut observations = Vec::new();
    for event in &data.events {
        if event.entity_ids.is_empty() {
            observations.push(ActivityObservation {
                timestamp: event.started_at,
                entity_id: None,
                kind: ObservationKind::Event,
                source_id: event.source_id,
            });
            continue;
        }
        let mut entity_ids: Vec<Uuid> = event
            .entity_ids
            .iter()
            .copied()
            .filter(|id| !data.is_absorbed(*id))
            .map(|id| data.canonical_id(id))
            .collect();
        entity_ids.sort_unstable();
        entity_ids.dedup();
        for entity_id in entity_ids {
            observations.push(ActivityObservation {
                timestamp: event.started_at,
                entity_id: Some(entity_id),
                kind: ObservationKind::Event,
                source_id: event.source_id,
            });
        }
    }
    for assertion in &data.property_assertions {
        if data.is_absorbed(assertion.entity_id) {
            continue;
        }
        let entity_id = data.canonical_id(assertion.entity_id);
        push_unique_assertion_stamps(
            &mut observations,
            entity_id,
            assertion.source_id,
            assertion.valid_from,
            assertion.asserted_at,
        );
    }
    for relationship in &data.relationships {
        let source_id = relationship.source_ids.first().copied();
        push_relationship_endpoint(
            &mut observations,
            data,
            relationship.from_id,
            source_id,
            relationship.valid_from,
            relationship.created_at,
        );
        push_relationship_endpoint(
            &mut observations,
            data,
            relationship.to_id,
            source_id,
            relationship.valid_from,
            relationship.created_at,
        );
    }
    observations.sort_by(|left, right| {
        left.timestamp
            .cmp(&right.timestamp)
            .then(left.entity_id.cmp(&right.entity_id))
            .then(left.kind.cmp(&right.kind))
            .then(left.source_id.cmp(&right.source_id))
    });
    observations
}

/// Build a pattern-of-life report from a projected investigation snapshot.
pub fn pattern_of_life_report(
    data: &InvestigationData,
    options: PatternOfLifeOptions,
) -> Result<PatternOfLifeReport, PatternOfLifeError> {
    validate_pattern_options(&options)?;
    if let Some(entity_id) = options.entity_id {
        require_visible_entity(data, entity_id)?;
    }
    let observations = filter_observations(
        extract_activity_observations(data),
        options.entity_id.map(|id| data.canonical_id(id)),
    );
    let observation_count = observations.len() as u64;
    let mut hour_of_day = [0_u64; 24];
    let mut day_of_week = [0_u64; 7];
    let mut hour_of_week = [[0_u64; 24]; 7];
    for observation in &observations {
        let local = shift_timestamp(observation.timestamp, options.tz_offset_minutes);
        let hour = local.hour() as usize;
        let day = monday_based_weekday(local.weekday().num_days_from_monday());
        hour_of_day[hour] += 1;
        day_of_week[day] += 1;
        hour_of_week[day][hour] += 1;
    }
    let peak_hours = peak_indices_u8(&hour_of_day);
    let peak_days = peak_indices_u8(&day_of_week);
    let active_span = compute_active_span(&observations);
    let cadence_entropy_bits = shannon_entropy_bits(&hour_of_day);
    let quiet_gaps = detect_quiet_gaps(&observations, options.gap_threshold_secs);
    let bursts = detect_bursts(&observations, options.bucket_secs, options.z_threshold);
    Ok(PatternOfLifeReport {
        entity_id: options.entity_id.map(|id| data.canonical_id(id)),
        tz_offset_minutes: options.tz_offset_minutes,
        observation_count,
        hour_of_day,
        day_of_week,
        hour_of_week,
        peak_hours,
        peak_days,
        active_span,
        cadence_entropy_bits,
        quiet_gaps,
        bursts,
        analytical_lead_only: true,
    })
}

/// Rank entity pairs by temporal co-occurrence inside `window_secs`.
///
/// Pairs are canonicalized `entity_a < entity_b`. Ranking is deterministic:
/// `(co_occurrence_count DESC, jaccard DESC, entity_a, entity_b)`.
///
/// Co-occurrence is an analytical lead only — never an automatic link or merge.
pub fn co_occurrence_report(
    data: &InvestigationData,
    options: CoOccurrenceOptions,
) -> Result<CoOccurrenceReport, PatternOfLifeError> {
    if !is_valid_window_secs(options.window_secs) {
        return Err(PatternOfLifeError::InvalidWindowSecs);
    }
    let observations = extract_activity_observations(data);
    let mut by_entity: BTreeMap<Uuid, Vec<Timestamp>> = BTreeMap::new();
    for observation in observations {
        let Some(entity_id) = observation.entity_id else {
            continue;
        };
        by_entity
            .entry(entity_id)
            .or_default()
            .push(observation.timestamp);
    }
    for stamps in by_entity.values_mut() {
        stamps.sort_unstable();
        stamps.dedup();
    }
    let entity_ids: Vec<Uuid> = by_entity.keys().copied().collect();
    // Bound-checked above; fits in i64 and chrono Duration::seconds.
    let window_secs = options.window_secs as i64;
    let mut pairs = Vec::new();
    for (left_index, &entity_a) in entity_ids.iter().enumerate() {
        for &entity_b in &entity_ids[left_index + 1..] {
            let left = by_entity.get(&entity_a).expect("present");
            let right = by_entity.get(&entity_b).expect("present");
            if let Some(pair) =
                score_co_occurrence_pair(entity_a, entity_b, left, right, window_secs)
                && pair.co_occurrence_count as usize >= options.min_co_occurrences
            {
                pairs.push(pair);
            }
        }
    }
    pairs.sort_by(|left, right| {
        right
            .co_occurrence_count
            .cmp(&left.co_occurrence_count)
            .then(
                right
                    .jaccard
                    .partial_cmp(&left.jaccard)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(left.entity_a.cmp(&right.entity_a))
            .then(left.entity_b.cmp(&right.entity_b))
    });
    let pair_count = pairs.len();
    if options.limit > 0 && pairs.len() > options.limit {
        pairs.truncate(options.limit);
    }
    Ok(CoOccurrenceReport {
        window_secs: options.window_secs,
        min_co_occurrences: options.min_co_occurrences,
        pair_count,
        pairs,
        analytical_lead_only: true,
        never_auto_link: true,
        never_writes_store: true,
    })
}

fn validate_pattern_options(options: &PatternOfLifeOptions) -> Result<(), PatternOfLifeError> {
    if !is_valid_bucket_secs(options.bucket_secs) {
        return Err(PatternOfLifeError::InvalidBucketSecs);
    }
    if !(MIN_TZ_OFFSET_MINUTES..=MAX_TZ_OFFSET_MINUTES).contains(&options.tz_offset_minutes) {
        return Err(PatternOfLifeError::InvalidTzOffset(
            options.tz_offset_minutes,
        ));
    }
    if !options.z_threshold.is_finite() || options.z_threshold <= 0.0 {
        return Err(PatternOfLifeError::InvalidZThreshold(options.z_threshold));
    }
    Ok(())
}

fn is_valid_bucket_secs(bucket_secs: u64) -> bool {
    bucket_secs > 0 && bucket_secs <= MAX_BUCKET_SECS
}

fn is_valid_window_secs(window_secs: u64) -> bool {
    window_secs > 0 && window_secs <= MAX_WINDOW_SECS
}

/// Inclusive lower bound for co-occurrence sweep: `stamp - secs`, saturating.
fn stamp_minus_secs(stamp: Timestamp, secs: i64) -> Timestamp {
    stamp
        .checked_sub_signed(Duration::seconds(secs))
        .unwrap_or(DateTime::<Utc>::MIN_UTC)
}

/// Inclusive upper bound for co-occurrence sweep: `stamp + secs`, saturating.
fn stamp_plus_secs(stamp: Timestamp, secs: i64) -> Timestamp {
    stamp
        .checked_add_signed(Duration::seconds(secs))
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}

fn require_visible_entity(
    data: &InvestigationData,
    entity_id: Uuid,
) -> Result<Uuid, PatternOfLifeError> {
    let canonical = data.canonical_id(entity_id);
    if data.is_absorbed(entity_id) || !data.entities.iter().any(|entity| entity.id == canonical) {
        return Err(PatternOfLifeError::UnknownEntity(entity_id));
    }
    Ok(canonical)
}

fn filter_observations(
    observations: Vec<ActivityObservation>,
    entity_id: Option<Uuid>,
) -> Vec<ActivityObservation> {
    match entity_id {
        None => observations,
        Some(wanted) => observations
            .into_iter()
            .filter(|observation| observation.entity_id == Some(wanted))
            .collect(),
    }
}

fn push_unique_assertion_stamps(
    observations: &mut Vec<ActivityObservation>,
    entity_id: Uuid,
    source_id: Option<Uuid>,
    valid_from: Option<Timestamp>,
    asserted_at: Timestamp,
) {
    let mut stamps: BTreeSet<(Timestamp, ObservationKind)> = BTreeSet::new();
    if let Some(valid_from) = valid_from {
        stamps.insert((valid_from, ObservationKind::AssertionValidFrom));
    }
    stamps.insert((asserted_at, ObservationKind::AssertionRecordedAt));
    // Same instant from both fields → keep a single observation (prefer recorded-at kind only
    // when stamps collide so one assertion is not double-counted).
    let mut seen_instants = BTreeSet::new();
    for (timestamp, kind) in stamps {
        if !seen_instants.insert(timestamp) {
            continue;
        }
        observations.push(ActivityObservation {
            timestamp,
            entity_id: Some(entity_id),
            kind,
            source_id,
        });
    }
}

fn push_relationship_endpoint(
    observations: &mut Vec<ActivityObservation>,
    data: &InvestigationData,
    endpoint: Uuid,
    source_id: Option<Uuid>,
    valid_from: Option<Timestamp>,
    created_at: Timestamp,
) {
    if data.is_absorbed(endpoint) {
        return;
    }
    let entity_id = data.canonical_id(endpoint);
    let mut stamps: BTreeSet<(Timestamp, ObservationKind)> = BTreeSet::new();
    if let Some(valid_from) = valid_from {
        stamps.insert((valid_from, ObservationKind::RelationshipValidFrom));
    }
    stamps.insert((created_at, ObservationKind::RelationshipCreatedAt));
    let mut seen_instants = BTreeSet::new();
    for (timestamp, kind) in stamps {
        if !seen_instants.insert(timestamp) {
            continue;
        }
        observations.push(ActivityObservation {
            timestamp,
            entity_id: Some(entity_id),
            kind,
            source_id,
        });
    }
}

fn shift_timestamp(timestamp: Timestamp, tz_offset_minutes: i32) -> Timestamp {
    timestamp
        .checked_add_signed(Duration::minutes(i64::from(tz_offset_minutes)))
        .unwrap_or(timestamp)
}

fn monday_based_weekday(num_days_from_monday: u32) -> usize {
    (num_days_from_monday as usize) % 7
}

fn peak_indices_u8(counts: &[u64]) -> Vec<u8> {
    let Some(&max) = counts.iter().max() else {
        return Vec::new();
    };
    if max == 0 {
        return Vec::new();
    }
    counts
        .iter()
        .enumerate()
        .filter(|(_, count)| **count == max)
        .map(|(index, _)| index as u8)
        .collect()
}

fn compute_active_span(observations: &[ActivityObservation]) -> Option<TimeSpan> {
    let first = observations.first()?.timestamp;
    let last = observations.last()?.timestamp;
    let mut days = BTreeSet::new();
    for observation in observations {
        days.insert(observation.timestamp.date_naive());
    }
    Some(TimeSpan {
        first,
        last,
        total_observations: observations.len() as u64,
        active_days: days.len() as u64,
    })
}

/// Shannon entropy (bits) of a non-negative count distribution.
pub fn shannon_entropy_bits(counts: &[u64]) -> f64 {
    let total: u64 = counts.iter().sum();
    if total == 0 {
        return 0.0;
    }
    let total_f = total as f64;
    let mut entropy = 0.0;
    for &count in counts {
        if count == 0 {
            continue;
        }
        let probability = count as f64 / total_f;
        entropy -= probability * probability.log2();
    }
    entropy
}

fn detect_quiet_gaps(
    observations: &[ActivityObservation],
    gap_threshold_secs: Option<i64>,
) -> Vec<QuietGap> {
    if observations.len() < 2 {
        return Vec::new();
    }
    // Include zero-length inter-arrivals (simultaneous observations) so the median
    // reflects typical spacing. Skipping zeros lets a single long lull dominate the
    // median and push the adaptive threshold above the lull itself.
    let mut deltas = Vec::with_capacity(observations.len() - 1);
    for window in observations.windows(2) {
        deltas.push(
            (window[1].timestamp - window[0].timestamp)
                .num_seconds()
                .max(0),
        );
    }
    let threshold = gap_threshold_secs.unwrap_or_else(|| {
        let mut sorted = deltas.clone();
        sorted.sort_unstable();
        let median = percentile_nearest(&sorted, 0.5);
        MIN_ADAPTIVE_GAP_SECS.max(ADAPTIVE_GAP_MEDIAN_FACTOR.saturating_mul(median))
    });
    let mut gaps = Vec::new();
    for window in observations.windows(2) {
        let duration_secs = (window[1].timestamp - window[0].timestamp).num_seconds();
        if duration_secs > threshold {
            gaps.push(QuietGap {
                start: window[0].timestamp,
                end: window[1].timestamp,
                duration_secs,
            });
        }
    }
    gaps.sort_by(|left, right| {
        right
            .duration_secs
            .cmp(&left.duration_secs)
            .then(left.start.cmp(&right.start))
    });
    gaps
}

fn detect_bursts(
    observations: &[ActivityObservation],
    bucket_secs: u64,
    z_threshold: f64,
) -> Vec<TemporalBurst> {
    if observations.is_empty() || !is_valid_bucket_secs(bucket_secs) {
        return Vec::new();
    }
    // Bound-checked above; fits in i64 without wrapping.
    let bucket_secs_i64 = bucket_secs as i64;
    let mut buckets: BTreeMap<i64, (u64, BTreeSet<Uuid>)> = BTreeMap::new();
    for observation in observations {
        let start_secs = floor_div_i64(observation.timestamp.timestamp(), bucket_secs_i64)
            .saturating_mul(bucket_secs_i64);
        let entry = buckets
            .entry(start_secs)
            .or_insert_with(|| (0, BTreeSet::new()));
        entry.0 += 1;
        if let Some(entity_id) = observation.entity_id {
            entry.1.insert(entity_id);
        }
    }
    let counts: Vec<f64> = buckets.values().map(|(count, _)| *count as f64).collect();
    if counts.is_empty() {
        return Vec::new();
    }
    let (mean, std_dev) = mean_and_sample_std(&counts);
    let (baseline_mean, threshold_count) = if counts.len() >= 5 && std_dev > 0.0 {
        (mean, mean + z_threshold * std_dev)
    } else {
        // Small series: median + 1.5·IQR fallback (still require MIN_BURST_COUNT).
        let mut sorted = counts.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = percentile_nearest_f64(&sorted, 0.5);
        let q1 = percentile_nearest_f64(&sorted, 0.25);
        let q3 = percentile_nearest_f64(&sorted, 0.75);
        let iqr = (q3 - q1).max(0.0);
        (median, median + 1.5 * iqr)
    };
    let mut bursts = Vec::new();
    for (start_secs, (count, entity_ids)) in buckets {
        if count < MIN_BURST_COUNT {
            continue;
        }
        let count_f = count as f64;
        if count_f <= threshold_count {
            continue;
        }
        let z_score = if std_dev > 0.0 {
            (count_f - mean) / std_dev
        } else {
            count_f - baseline_mean
        };
        let bucket_start = Utc
            .timestamp_opt(start_secs, 0)
            .single()
            .unwrap_or_else(|| observations[0].timestamp);
        let bucket_end = stamp_plus_secs(bucket_start, bucket_secs_i64.saturating_sub(1));
        bursts.push(TemporalBurst {
            bucket_start,
            bucket_end,
            count,
            baseline_mean,
            z_score,
            entity_ids: entity_ids.into_iter().collect(),
        });
    }
    bursts.sort_by(|left, right| {
        right
            .z_score
            .partial_cmp(&left.z_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(left.bucket_start.cmp(&right.bucket_start))
    });
    bursts
}

fn score_co_occurrence_pair(
    entity_a: Uuid,
    entity_b: Uuid,
    left: &[Timestamp],
    right: &[Timestamp],
    window_secs: i64,
) -> Option<CoOccurrencePair> {
    if left.is_empty() || right.is_empty() || window_secs <= 0 {
        return None;
    }
    // Two-pointer sweep: count distinct co-occurrence windows keyed by the earlier stamp
    // floored to `window_secs`, so a noisy entity cannot explode pair counts to O(N·M).
    let mut window_keys: BTreeSet<i64> = BTreeSet::new();
    let mut sample_timestamps = Vec::new();
    let mut first_co: Option<Timestamp> = None;
    let mut last_co: Option<Timestamp> = None;
    let mut min_delta_secs: Option<i64> = None;
    let mut right_lo = 0usize;
    for &left_stamp in left {
        let window_lo = stamp_minus_secs(left_stamp, window_secs);
        let window_hi = stamp_plus_secs(left_stamp, window_secs);
        while right_lo < right.len() && right[right_lo] < window_lo {
            right_lo += 1;
        }
        let mut right_hi = right_lo;
        while right_hi < right.len() && right[right_hi] <= window_hi {
            let right_stamp = right[right_hi];
            let delta = (right_stamp - left_stamp).num_seconds().abs();
            if delta <= window_secs {
                let earlier = left_stamp.min(right_stamp);
                let key = floor_div_i64(earlier.timestamp(), window_secs);
                if window_keys.insert(key) {
                    first_co = Some(first_co.map_or(earlier, |current| current.min(earlier)));
                    last_co = Some(last_co.map_or(earlier, |current| current.max(earlier)));
                    if sample_timestamps.len() < MAX_CO_OCCURRENCE_SAMPLES {
                        sample_timestamps.push(earlier);
                    }
                }
                min_delta_secs = Some(match min_delta_secs {
                    Some(current) => current.min(delta),
                    None => delta,
                });
            }
            right_hi += 1;
        }
    }
    let co_occurrence_count = window_keys.len() as u64;
    if co_occurrence_count == 0 {
        return None;
    }
    let entity_a_count = left.len() as u64;
    let entity_b_count = right.len() as u64;
    let denominator =
        (entity_a_count as f64) + (entity_b_count as f64) - (co_occurrence_count as f64);
    let jaccard = if denominator <= 0.0 {
        0.0
    } else {
        ((co_occurrence_count as f64) / denominator).clamp(0.0, 1.0)
    };
    Some(CoOccurrencePair {
        entity_a,
        entity_b,
        co_occurrence_count,
        entity_a_count,
        entity_b_count,
        jaccard,
        first_co_occurrence: first_co.expect("co-occurrence"),
        last_co_occurrence: last_co.expect("co-occurrence"),
        min_delta_secs: min_delta_secs.unwrap_or(0),
        sample_timestamps,
    })
}

fn mean_and_sample_std(values: &[f64]) -> (f64, f64) {
    let n = values.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let mean = values.iter().sum::<f64>() / n as f64;
    if n < 2 {
        return (mean, 0.0);
    }
    let variance = values
        .iter()
        .map(|value| {
            let delta = *value - mean;
            delta * delta
        })
        .sum::<f64>()
        / (n as f64 - 1.0);
    (mean, variance.sqrt())
}

fn percentile_nearest(sorted: &[i64], percentile: f64) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    let index = ((sorted.len() as f64 - 1.0) * percentile).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn percentile_nearest_f64(sorted: &[f64], percentile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f64 - 1.0) * percentile).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn floor_div_i64(value: i64, divisor: i64) -> i64 {
    if divisor <= 0 {
        return 0;
    }
    if value >= 0 {
        value / divisor
    } else {
        // Toward −∞ for negative timestamps.
        let q = value / divisor;
        if value % divisor == 0 { q } else { q - 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Event, Fields, Investigation, Marking,
        OBJECT_MARKING_FIELD, PropertyAssertion, Provenance, Relationship, TemporalQuery,
        TimelineKind, redact_investigation, snapshot_as_of,
    };
    use chrono::{TimeZone, Utc};

    fn stamp(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("timestamp")
    }

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn investigation() -> Investigation {
        Investigation {
            id: uid(1),
            name: "PoL".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp(2024, 1, 1, 0, 0),
            updated_at: stamp(2024, 1, 1, 0, 0),
        }
    }

    fn entity(id: Uuid, value: &str, seq: i64) -> Entity {
        Entity {
            id,
            investigation_id: uid(1),
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 1, 1, 0, 0),
            updated_at: stamp(2024, 1, 1, 0, 0),
        }
    }

    fn empty_data(entities: Vec<Entity>) -> InvestigationData {
        InvestigationData {
            investigation: investigation(),
            pages: Vec::new(),
            sources: Vec::new(),
            findings: Vec::new(),
            entities,
            relationships: Vec::new(),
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

    fn event_at(id: Uuid, started_at: Timestamp, entity_ids: Vec<Uuid>, seq: i64) -> Event {
        Event {
            id,
            investigation_id: uid(1),
            seq,
            kind: TimelineKind::Observed,
            title: "obs".into(),
            description: String::new(),
            started_at,
            ended_at: None,
            provenance: Provenance::Collected,
            source_id: None,
            page_id: None,
            fields: Fields::new(),
            entity_ids,
            created_at: started_at,
        }
    }

    #[test]
    fn empty_case_report_is_zeroed() {
        let data = empty_data(Vec::new());
        let report = pattern_of_life_report(&data, PatternOfLifeOptions::default()).expect("ok");
        assert_eq!(report.observation_count, 0);
        assert!(report.peak_hours.is_empty());
        assert!(report.quiet_gaps.is_empty());
        assert!(report.bursts.is_empty());
        assert_eq!(report.cadence_entropy_bits, 0.0);
        assert!(report.analytical_lead_only);
    }

    #[test]
    fn timezone_offset_wraps_midnight_and_week_boundary() {
        let a = uid(10);
        let mut data = empty_data(vec![entity(a, "a.example", 1)]);
        // Sunday 23:30 UTC → Monday 00:30 with +60 minutes.
        data.events
            .push(event_at(uid(100), stamp(2024, 1, 7, 23, 30), vec![a], 1));
        let utc = pattern_of_life_report(&data, PatternOfLifeOptions::default()).expect("utc");
        assert_eq!(utc.hour_of_day[23], 1);
        assert_eq!(utc.day_of_week[6], 1); // Sunday
        let shifted = pattern_of_life_report(
            &data,
            PatternOfLifeOptions {
                tz_offset_minutes: 60,
                ..PatternOfLifeOptions::default()
            },
        )
        .expect("shifted");
        assert_eq!(shifted.hour_of_day[0], 1);
        assert_eq!(shifted.day_of_week[0], 1); // Monday
        assert_eq!(shifted.hour_of_week[0][0], 1);
    }

    #[test]
    fn shannon_entropy_rigid_vs_uniform() {
        let mut rigid = [0_u64; 24];
        rigid[9] = 100;
        let mut uniform = [0_u64; 24];
        uniform.fill(5);
        let rigid_h = shannon_entropy_bits(&rigid);
        let uniform_h = shannon_entropy_bits(&uniform);
        assert!(rigid_h < 0.01, "rigid={rigid_h}");
        assert!(
            (uniform_h - 24f64.log2()).abs() < 1e-9,
            "uniform={uniform_h}"
        );
    }

    #[test]
    fn quiet_gap_detection_orders_by_duration() {
        let a = uid(10);
        let mut data = empty_data(vec![entity(a, "a.example", 1)]);
        data.events.extend([
            event_at(uid(1), stamp(2024, 1, 1, 0, 0), vec![a], 1),
            event_at(uid(2), stamp(2024, 1, 1, 1, 0), vec![a], 2),
            event_at(uid(3), stamp(2024, 1, 5, 1, 0), vec![a], 3),
            event_at(uid(4), stamp(2024, 1, 5, 2, 0), vec![a], 4),
        ]);
        let report = pattern_of_life_report(
            &data,
            PatternOfLifeOptions {
                gap_threshold_secs: Some(3_600),
                ..PatternOfLifeOptions::default()
            },
        )
        .expect("gaps");
        assert_eq!(report.quiet_gaps.len(), 1);
        assert_eq!(report.quiet_gaps[0].duration_secs, 4 * 86_400);
    }

    #[test]
    fn adaptive_quiet_gap_survives_simultaneous_observations() {
        let a = uid(10);
        let b = uid(20);
        let mut data = empty_data(vec![entity(a, "a.example", 1), entity(b, "b.example", 2)]);
        // Cluster on day 1 (several simultaneous stamps) then a multi-day lull.
        data.events.extend([
            event_at(uid(1), stamp(2024, 1, 1, 12, 0), vec![a, b], 1),
            event_at(uid(2), stamp(2024, 1, 1, 12, 0), vec![a], 2),
            event_at(uid(3), stamp(2024, 1, 10, 12, 0), vec![a], 3),
        ]);
        let report =
            pattern_of_life_report(&data, PatternOfLifeOptions::default()).expect("adaptive");
        assert!(
            report
                .quiet_gaps
                .iter()
                .any(|gap| gap.duration_secs >= 8 * 86_400),
            "{:?}",
            report.quiet_gaps
        );
    }

    #[test]
    fn burst_z_score_flags_outliers_and_skips_tiny_counts() {
        let a = uid(10);
        let mut data = empty_data(vec![entity(a, "a.example", 1)]);
        // Seven quiet days (1 event each) plus one burst day (10 events).
        for day in 1..=7 {
            data.events.push(event_at(
                uid(day),
                stamp(2024, 1, day as u32, 12, 0),
                vec![a],
                day as i64,
            ));
        }
        for index in 0..9 {
            data.events.push(event_at(
                uid(100 + index),
                stamp(2024, 1, 8, 12, index as u32),
                vec![a],
                100 + index as i64,
            ));
        }
        let report = pattern_of_life_report(
            &data,
            PatternOfLifeOptions {
                bucket_secs: 86_400,
                z_threshold: 2.0,
                ..PatternOfLifeOptions::default()
            },
        )
        .expect("bursts");
        assert!(
            report.bursts.iter().any(|burst| burst.count >= 9),
            "{:?}",
            report.bursts
        );
        // Tiny single-event buckets must not false-alarm.
        let tiny = pattern_of_life_report(
            &empty_data(vec![entity(a, "a.example", 1)]),
            PatternOfLifeOptions::default(),
        )
        .expect("tiny");
        assert!(tiny.bursts.is_empty());
        let mut one = empty_data(vec![entity(a, "a.example", 1)]);
        one.events
            .push(event_at(uid(1), stamp(2024, 1, 1, 0, 0), vec![a], 1));
        let one_report =
            pattern_of_life_report(&one, PatternOfLifeOptions::default()).expect("one");
        assert!(one_report.bursts.is_empty());
    }

    #[test]
    fn assertion_valid_from_and_recorded_at_dedupe_same_instant() {
        let a = uid(10);
        let mut data = empty_data(vec![entity(a, "a.example", 1)]);
        let at = stamp(2024, 2, 1, 10, 0);
        data.property_assertions.push(PropertyAssertion {
            id: uid(50),
            investigation_id: uid(1),
            entity_id: a,
            key: "asn".into(),
            value: "AS1".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: at,
            superseded_at: None,
            superseded_by: None,
            valid_from: Some(at),
            valid_to: None,
            admiralty: None,
        });
        let observations = extract_activity_observations(&data);
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].timestamp, at);
    }

    #[test]
    fn co_occurrence_two_pointer_jaccard_and_bounds() {
        let a = uid(10);
        let b = uid(20);
        let c = uid(30);
        let mut data = empty_data(vec![
            entity(a, "a.example", 1),
            entity(b, "b.example", 2),
            entity(c, "c.example", 3),
        ]);
        data.events.extend([
            event_at(uid(1), stamp(2024, 3, 1, 12, 0), vec![a], 1),
            event_at(uid(2), stamp(2024, 3, 1, 12, 10), vec![b], 2),
            event_at(uid(3), stamp(2024, 3, 1, 13, 0), vec![a], 3),
            event_at(uid(4), stamp(2024, 3, 1, 13, 5), vec![b], 4),
            event_at(uid(5), stamp(2024, 3, 2, 12, 0), vec![c], 5),
        ]);
        let report = co_occurrence_report(
            &data,
            CoOccurrenceOptions {
                window_secs: 3_600,
                min_co_occurrences: 1,
                limit: 25,
            },
        )
        .expect("co");
        assert!(report.analytical_lead_only);
        assert!(report.never_auto_link);
        assert!(report.never_writes_store);
        let pair = report
            .pairs
            .iter()
            .find(|pair| pair.entity_a == a && pair.entity_b == b)
            .expect("a-b");
        assert!(pair.co_occurrence_count >= 1);
        assert!(pair.jaccard >= 0.0 && pair.jaccard <= 1.0);
        assert!(pair.min_delta_secs <= 600);
        assert!(
            !report
                .pairs
                .iter()
                .any(|pair| pair.entity_a == a && pair.entity_b == c
                    || pair.entity_a == c && pair.entity_b == a
                    || pair.entity_a == b && pair.entity_b == c
                    || pair.entity_a == c && pair.entity_b == b)
        );
    }

    #[test]
    fn rejects_zero_bucket_window_and_bad_tz_z() {
        let data = empty_data(Vec::new());
        assert_eq!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    bucket_secs: 0,
                    ..PatternOfLifeOptions::default()
                }
            )
            .expect_err("bucket"),
            PatternOfLifeError::InvalidBucketSecs
        );
        assert_eq!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    tz_offset_minutes: 900,
                    ..PatternOfLifeOptions::default()
                }
            )
            .expect_err("tz"),
            PatternOfLifeError::InvalidTzOffset(900)
        );
        assert!(matches!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    z_threshold: f64::NAN,
                    ..PatternOfLifeOptions::default()
                }
            )
            .expect_err("z"),
            PatternOfLifeError::InvalidZThreshold(_)
        ));
        assert_eq!(
            co_occurrence_report(
                &data,
                CoOccurrenceOptions {
                    window_secs: 0,
                    ..CoOccurrenceOptions::default()
                }
            )
            .expect_err("window"),
            PatternOfLifeError::InvalidWindowSecs
        );
    }

    #[test]
    fn rejects_huge_bucket_and_window_without_panic() {
        let data = empty_data(Vec::new());
        assert_eq!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    bucket_secs: u64::MAX,
                    ..PatternOfLifeOptions::default()
                }
            )
            .expect_err("bucket max"),
            PatternOfLifeError::InvalidBucketSecs
        );
        assert_eq!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    bucket_secs: MAX_BUCKET_SECS + 1,
                    ..PatternOfLifeOptions::default()
                }
            )
            .expect_err("bucket over max"),
            PatternOfLifeError::InvalidBucketSecs
        );
        assert_eq!(
            co_occurrence_report(
                &data,
                CoOccurrenceOptions {
                    window_secs: u64::MAX,
                    ..CoOccurrenceOptions::default()
                }
            )
            .expect_err("window max"),
            PatternOfLifeError::InvalidWindowSecs
        );
        assert_eq!(
            co_occurrence_report(
                &data,
                CoOccurrenceOptions {
                    window_secs: i64::MAX as u64,
                    ..CoOccurrenceOptions::default()
                }
            )
            .expect_err("window i64::MAX"),
            PatternOfLifeError::InvalidWindowSecs
        );
        // Max-legal bounds still succeed on empty data (no chrono panic).
        assert!(
            pattern_of_life_report(
                &data,
                PatternOfLifeOptions {
                    bucket_secs: MAX_BUCKET_SECS,
                    ..PatternOfLifeOptions::default()
                }
            )
            .is_ok()
        );
        assert!(
            co_occurrence_report(
                &data,
                CoOccurrenceOptions {
                    window_secs: MAX_WINDOW_SECS,
                    ..CoOccurrenceOptions::default()
                }
            )
            .is_ok()
        );
    }

    #[test]
    fn marking_redaction_and_as_of_projection_zero_leakage() {
        let public = uid(10);
        let secret = uid(20);
        let mut data = empty_data(vec![
            entity(public, "public.example", 1),
            entity(secret, "secret.example", 2),
        ]);
        data.entities[1]
            .fields
            .set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.events.extend([
            event_at(uid(1), stamp(2024, 4, 1, 10, 0), vec![public], 1),
            event_at(uid(2), stamp(2024, 4, 1, 10, 5), vec![secret], 2),
        ]);
        data.relationships.push(Relationship {
            id: uid(3),
            investigation_id: uid(1),
            seq: 1,
            from_id: public,
            to_id: secret,
            kind: "resolves_to".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 6, 1, 0, 0),
            valid_from: Some(stamp(2024, 6, 1, 0, 0)),
            valid_to: None,
        });
        let (redacted, _) = redact_investigation(&data, Marking::TlpGreen);
        let pol = pattern_of_life_report(&redacted, PatternOfLifeOptions::default()).expect("pol");
        assert!(
            !pol.bursts
                .iter()
                .any(|burst| burst.entity_ids.contains(&secret))
        );
        let co = co_occurrence_report(
            &redacted,
            CoOccurrenceOptions {
                min_co_occurrences: 1,
                ..CoOccurrenceOptions::default()
            },
        )
        .expect("co");
        assert!(
            !co.pairs
                .iter()
                .any(|pair| pair.entity_a == secret || pair.entity_b == secret)
        );
        let before = snapshot_as_of(&data, TemporalQuery::new(stamp(2024, 5, 1, 0, 0), None));
        let before_obs = extract_activity_observations(&before);
        assert!(
            !before_obs
                .iter()
                .any(|obs| obs.kind == ObservationKind::RelationshipCreatedAt
                    || obs.kind == ObservationKind::RelationshipValidFrom)
        );
    }

    #[test]
    fn observations_sort_deterministically() {
        let a = uid(10);
        let b = uid(5);
        let mut data = empty_data(vec![entity(a, "a", 1), entity(b, "b", 2)]);
        let at = stamp(2024, 5, 1, 12, 0);
        data.events.push(event_at(uid(1), at, vec![a, b], 1));
        let first = extract_activity_observations(&data);
        let second = extract_activity_observations(&data);
        assert_eq!(first, second);
        assert!(first[0].entity_id <= first[1].entity_id);
    }
}
