//! Repeatable passive collector snapshot delta-diffing.
//!
//! Pure domain logic: walks [`InvestigationData`], never touches SQLite, never mutates
//! provenance, and never probes the network. When [`SnapshotDeltaOptions::max_marking`] is set,
//! [`redact_investigation`] runs **before** diffing so above-ceiling records never appear in
//! counts or items.
//!
//! Two modes share one deterministic [`SnapshotDelta`] report:
//! - **Time-window** — bi-temporal `as_of` snapshots at `from` vs `to` (optional collector scope).
//! - **Source/run** — two specific passive collector [`Source`] rows (or the two most recent
//!   runs of a named collector via [`resolve_latest_collector_runs`]).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::assertion::PropertyAssertion;
use super::common::{Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// How the two sides of a [`SnapshotDelta`] were selected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotDeltaMode {
    TimeWindow,
    SourceRun,
}

/// Typed validation / resolution failures for snapshot diffs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeltaError {
    InvalidCombination(String),
    InvalidRange(String),
    UnknownSource(Uuid),
    InsufficientCollectorRuns { collector: String, found: usize },
    MissingCollector,
}

impl fmt::Display for DeltaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeltaError::InvalidCombination(message) => formatter.write_str(message),
            DeltaError::InvalidRange(message) => formatter.write_str(message),
            DeltaError::UnknownSource(id) => {
                write!(formatter, "unknown source {id}")
            }
            DeltaError::InsufficientCollectorRuns { collector, found } => {
                write!(
                    formatter,
                    "collector {collector:?} has {found} run(s); need at least 2 for --latest"
                )
            }
            DeltaError::MissingCollector => {
                formatter.write_str("--latest / latest=true requires collector")
            }
        }
    }
}

impl std::error::Error for DeltaError {}

impl DeltaError {
    /// True when the error should map to HTTP 404 (unknown source id).
    pub fn is_not_found(&self) -> bool {
        matches!(self, DeltaError::UnknownSource(_))
    }
}

/// Input for [`diff_snapshot`]. Callers parse CLI/API flags into this shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotDeltaOptions {
    pub from: Option<TemporalQuery>,
    pub to: Option<TemporalQuery>,
    pub base_source: Option<Uuid>,
    pub head_source: Option<Uuid>,
    pub collector: Option<String>,
    pub latest: bool,
    pub max_marking: Option<Marking>,
}

/// Counts-only summary. Never includes values or IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotDeltaCounts {
    pub appeared_entities: usize,
    pub disappeared_entities: usize,
    pub changed_entities: usize,
    pub appeared_relationships: usize,
    pub disappeared_relationships: usize,
    pub added_assertions: usize,
    pub removed_assertions: usize,
    pub changed_assertions: usize,
}

/// One entity side of a delta (appeared / disappeared).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaEntity {
    pub id: Uuid,
    pub kind: EntityKind,
    pub normalized_value: String,
    pub label: String,
    pub provenance: Provenance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<AdmiraltyRating>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<Uuid>,
}

/// Entity present on both sides whose active property values differ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaEntityChange {
    pub id: Uuid,
    pub kind: EntityKind,
    pub normalized_value: String,
    pub label: String,
    pub provenance: Provenance,
    pub changed_keys: Vec<String>,
}

/// One relationship side of a delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaRelationship {
    pub id: Uuid,
    pub kind: String,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub provenance: Provenance,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<Uuid>,
}

/// One property assertion side of a delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaAssertion {
    pub id: Uuid,
    pub entity_id: Uuid,
    pub key: String,
    pub value: String,
    pub provenance: Provenance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<AdmiraltyRating>,
}

/// Same entity+key with different active values across the two sides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaAssertionChange {
    pub entity_id: Uuid,
    pub key: String,
    pub base_values: Vec<String>,
    pub head_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_admiralty: Option<AdmiraltyRating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_admiralty: Option<AdmiraltyRating>,
}

/// Deterministic collector / bi-temporal snapshot delta report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotDelta {
    pub mode: SnapshotDeltaMode,
    pub investigation_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_source_id: Option<Uuid>,
    pub counts: SnapshotDeltaCounts,
    pub appeared_entities: Vec<DeltaEntity>,
    pub disappeared_entities: Vec<DeltaEntity>,
    pub changed_entities: Vec<DeltaEntityChange>,
    pub appeared_relationships: Vec<DeltaRelationship>,
    pub disappeared_relationships: Vec<DeltaRelationship>,
    pub added_assertions: Vec<DeltaAssertion>,
    pub removed_assertions: Vec<DeltaAssertion>,
    pub changed_assertions: Vec<DeltaAssertionChange>,
}

/// Per-source item counts for the passive collector run ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorSnapshotCounts {
    pub entities: usize,
    pub relationships: usize,
    pub assertions: usize,
}

/// One passive collector run in the snapshot ledger (derived from a [`Source`] row).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorSnapshot {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub short_ref: String,
    pub collector: String,
    pub target: String,
    pub title: String,
    pub kind: String,
    pub collected_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub provenance: Provenance,
    /// `complete` when a content hash or snapshot blob exists; otherwise field `status` or `recorded`.
    pub status: String,
    pub summary: CollectorSnapshotCounts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Optional filters for [`list_collector_snapshots`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectorSnapshotFilter {
    pub collector: Option<String>,
    pub target: Option<String>,
    /// When set, [`redact_investigation`] runs before listing so above-ceiling
    /// collector runs never appear in the ledger.
    pub max_marking: Option<Marking>,
}

/// Lists passive collector runs (sources with a non-empty `collector`) newest-first.
///
/// Pure: never probes the network. Optional `collector` is case-insensitive equality;
/// optional `target` is a case-insensitive substring of the resolved target string.
/// Optional `max_marking` redacts the investigation before listing.
pub fn list_collector_snapshots(
    data: &InvestigationData,
    filter: &CollectorSnapshotFilter,
) -> Vec<CollectorSnapshot> {
    match filter.max_marking {
        Some(ceiling) => {
            let redacted = redact_investigation(data, ceiling).0;
            list_collector_snapshots_unredacted(&redacted, filter)
        }
        None => list_collector_snapshots_unredacted(data, filter),
    }
}

fn list_collector_snapshots_unredacted(
    data: &InvestigationData,
    filter: &CollectorSnapshotFilter,
) -> Vec<CollectorSnapshot> {
    let collector_filter = filter
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    let target_filter = filter
        .target
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    let mut snapshots: Vec<CollectorSnapshot> = data
        .sources
        .iter()
        .filter_map(|source| {
            let collector = source.collector.as_deref()?.trim();
            if collector.is_empty() {
                return None;
            }
            if collector_filter
                .as_ref()
                .is_some_and(|wanted| collector.to_ascii_lowercase() != *wanted)
            {
                return None;
            }
            let target = resolve_snapshot_target(source, &data.pages);
            if target_filter
                .as_ref()
                .is_some_and(|wanted| !target.to_ascii_lowercase().contains(wanted))
            {
                return None;
            }
            Some(build_collector_snapshot(data, source, target))
        })
        .collect();
    snapshots.sort_by(|left, right| {
        right
            .collected_at
            .cmp(&left.collected_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    snapshots
}

fn build_collector_snapshot(
    data: &InvestigationData,
    source: &Source,
    target: String,
) -> CollectorSnapshot {
    let collector = source
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown")
        .to_string();
    CollectorSnapshot {
        id: source.id,
        investigation_id: source.investigation_id,
        seq: source.seq,
        short_ref: source.short_ref().to_string(),
        collector,
        target,
        title: source.title.clone(),
        kind: source.kind.as_str().to_string(),
        collected_at: source.retrieved_at,
        content_hash: source.content_hash.clone(),
        provenance: source.provenance,
        status: resolve_snapshot_status(source),
        summary: count_source_summary(data, source.id),
        snapshot_path: source.snapshot_path.clone(),
        page_id: source.page_id,
        url: source.url.clone(),
    }
}

fn count_source_summary(data: &InvestigationData, source_id: Uuid) -> CollectorSnapshotCounts {
    let entities = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id) && entity.source_ids.contains(&source_id))
        .count();
    let relationships = data
        .relationships
        .iter()
        .filter(|relationship| {
            relationship.source_ids.contains(&source_id)
                && !data.is_absorbed(relationship.from_id)
                && !data.is_absorbed(relationship.to_id)
        })
        .count();
    let assertions = data
        .property_assertions
        .iter()
        .filter(|assertion| {
            assertion.source_id == Some(source_id) && !data.is_absorbed(assertion.entity_id)
        })
        .count();
    CollectorSnapshotCounts {
        entities,
        relationships,
        assertions,
    }
}

fn resolve_snapshot_status(source: &Source) -> String {
    if let Some(status) = source.fields.get("status") {
        let trimmed = status.trim();
        if !trimmed.is_empty() {
            return trimmed.to_ascii_lowercase();
        }
    }
    if source.content_hash.is_some() || source.snapshot_path.is_some() {
        "complete".to_string()
    } else {
        "recorded".to_string()
    }
}

/// Resolves the human-facing collection target for a source row.
pub fn resolve_snapshot_target(source: &Source, pages: &[crate::model::Page]) -> String {
    if let Some(page_id) = source.page_id
        && let Some(page) = pages.iter().find(|page| page.id == page_id)
        && let Some(target) = page.target.as_deref()
    {
        let trimmed = target.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    for key in ["target", "domain", "query", "host", "ip", "hostname"] {
        if let Some(value) = source.fields.get(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Some(url) = source.url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && (source.kind.as_str() == "http"
                || source.kind.as_str() == "web"
                || source.collector.as_deref() == Some("http"))
        {
            return trimmed.to_string();
        }
    }
    if let Some(from_title) = extract_target_from_title(&source.title) {
        return from_title;
    }
    if let Some(url) = source.url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    source.title.clone()
}

fn extract_target_from_title(title: &str) -> Option<String> {
    const PREFIXES: &[&str] = &[
        "DNS records for ",
        "WHOIS for ",
        "RDAP for ",
        "HTTP fetch of ",
        "TLS certificate for ",
        "Certificate transparency for ",
        "CT for ",
        "URLScan search for ",
        "OTX indicator for ",
        "IP intelligence for ",
        "Subdomain expansion for ",
        "Email identity for ",
        "Username profiles for ",
        "Repository for ",
    ];
    for prefix in PREFIXES {
        if let Some(rest) = title.strip_prefix(prefix) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some((_, after)) = title.rsplit_once(" for ") {
        let trimmed = after.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Resolves the two most recent sources for `collector` (older = base, newer = head).
///
/// Ordering is `retrieved_at DESC`, then `id DESC`. Requires at least two matching runs.
pub fn resolve_latest_collector_runs(
    data: &InvestigationData,
    collector: &str,
) -> Result<(Uuid, Uuid), DeltaError> {
    let trimmed = collector.trim();
    if trimmed.is_empty() {
        return Err(DeltaError::MissingCollector);
    }
    let mut matching: Vec<&Source> = data
        .sources
        .iter()
        .filter(|source| {
            source
                .collector
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(trimmed))
        })
        .collect();
    matching.sort_by(|left, right| {
        right
            .retrieved_at
            .cmp(&left.retrieved_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    if matching.len() < 2 {
        return Err(DeltaError::InsufficientCollectorRuns {
            collector: trimmed.to_string(),
            found: matching.len(),
        });
    }
    let head = matching[0].id;
    let base = matching[1].id;
    Ok((base, head))
}

/// Diffs two passive collector / bi-temporal snapshots into a deterministic report.
pub fn diff_snapshot(
    data: &InvestigationData,
    options: &SnapshotDeltaOptions,
) -> Result<SnapshotDelta, DeltaError> {
    let mode = resolve_mode(options)?;
    let prepared = prepare_data(data, options.max_marking);
    match mode {
        ResolvedMode::TimeWindow {
            from,
            to,
            collector,
        } => diff_time_window(&prepared, from, to, collector, options.max_marking),
        ResolvedMode::SourceRun {
            base_source,
            head_source,
            collector,
        } => diff_source_run(
            &prepared,
            base_source,
            head_source,
            collector,
            options.max_marking,
        ),
        ResolvedMode::Latest { collector } => {
            let (base_source, head_source) = resolve_latest_collector_runs(&prepared, &collector)?;
            diff_source_run(
                &prepared,
                base_source,
                head_source,
                Some(collector),
                options.max_marking,
            )
        }
    }
}

/// Renders a Markdown report for CLI `--markdown` / scripting.
pub fn render_snapshot_delta_markdown(delta: &SnapshotDelta) -> String {
    let mut lines = Vec::new();
    lines.push("# Snapshot delta".to_string());
    lines.push(String::new());
    lines.push(format!(
        "- **mode:** {}",
        match delta.mode {
            SnapshotDeltaMode::TimeWindow => "time_window",
            SnapshotDeltaMode::SourceRun => "source_run",
        }
    ));
    lines.push(format!("- **investigation:** `{}`", delta.investigation_id));
    if let Some(collector) = &delta.collector {
        lines.push(format!("- **collector:** `{collector}`"));
    }
    if let Some(from) = delta.from {
        lines.push(format!("- **from:** {}", from.to_rfc3339()));
    }
    if let Some(to) = delta.to {
        lines.push(format!("- **to:** {}", to.to_rfc3339()));
    }
    if let Some(base) = delta.base_source_id {
        lines.push(format!("- **base_source:** `{base}`"));
    }
    if let Some(head) = delta.head_source_id {
        lines.push(format!("- **head_source:** `{head}`"));
    }
    if let Some(marking) = delta.max_marking {
        lines.push(format!("- **max_marking:** {}", marking.as_str()));
    }
    lines.push(String::new());
    lines.push("## Counts".to_string());
    lines.push(String::new());
    lines.push("| Metric | Count |".to_string());
    lines.push("| --- | ---: |".to_string());
    lines.push(format!(
        "| appeared entities | {} |",
        delta.counts.appeared_entities
    ));
    lines.push(format!(
        "| disappeared entities | {} |",
        delta.counts.disappeared_entities
    ));
    lines.push(format!(
        "| changed entities | {} |",
        delta.counts.changed_entities
    ));
    lines.push(format!(
        "| appeared relationships | {} |",
        delta.counts.appeared_relationships
    ));
    lines.push(format!(
        "| disappeared relationships | {} |",
        delta.counts.disappeared_relationships
    ));
    lines.push(format!(
        "| added assertions | {} |",
        delta.counts.added_assertions
    ));
    lines.push(format!(
        "| removed assertions | {} |",
        delta.counts.removed_assertions
    ));
    lines.push(format!(
        "| changed assertions | {} |",
        delta.counts.changed_assertions
    ));
    append_entity_section(
        &mut lines,
        "Appeared entities",
        &delta.appeared_entities,
        "+",
    );
    append_entity_section(
        &mut lines,
        "Disappeared entities",
        &delta.disappeared_entities,
        "-",
    );
    if !delta.changed_entities.is_empty() {
        lines.push(String::new());
        lines.push("## Changed entities".to_string());
        lines.push(String::new());
        for entity in &delta.changed_entities {
            lines.push(format!(
                "- ~ `{}` {} `{}` keys={}",
                entity.kind.as_str(),
                entity.normalized_value,
                entity.id,
                entity.changed_keys.join(",")
            ));
        }
    }
    append_relationship_section(
        &mut lines,
        "Appeared relationships",
        &delta.appeared_relationships,
        "+",
    );
    append_relationship_section(
        &mut lines,
        "Disappeared relationships",
        &delta.disappeared_relationships,
        "-",
    );
    append_assertion_section(&mut lines, "Added assertions", &delta.added_assertions, "+");
    append_assertion_section(
        &mut lines,
        "Removed assertions",
        &delta.removed_assertions,
        "-",
    );
    if !delta.changed_assertions.is_empty() {
        lines.push(String::new());
        lines.push("## Changed assertions".to_string());
        lines.push(String::new());
        for change in &delta.changed_assertions {
            lines.push(format!(
                "- ~ entity=`{}` key=`{}` base={:?} head={:?}",
                change.entity_id, change.key, change.base_values, change.head_values
            ));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

enum ResolvedMode {
    TimeWindow {
        from: TemporalQuery,
        to: TemporalQuery,
        collector: Option<String>,
    },
    SourceRun {
        base_source: Uuid,
        head_source: Uuid,
        collector: Option<String>,
    },
    Latest {
        collector: String,
    },
}

fn resolve_mode(options: &SnapshotDeltaOptions) -> Result<ResolvedMode, DeltaError> {
    let has_time = options.from.is_some() || options.to.is_some();
    let has_sources = options.base_source.is_some() || options.head_source.is_some();
    if options.latest && has_time {
        return Err(DeltaError::InvalidCombination(
            "cannot combine --latest with --from/--to".into(),
        ));
    }
    if has_time && has_sources {
        return Err(DeltaError::InvalidCombination(
            "cannot mix --from/--to with --base-source/--head-source".into(),
        ));
    }
    if options.latest && has_sources {
        return Err(DeltaError::InvalidCombination(
            "cannot combine --latest with --base-source/--head-source".into(),
        ));
    }
    if options.latest {
        let collector = options
            .collector
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(DeltaError::MissingCollector)?;
        return Ok(ResolvedMode::Latest {
            collector: collector.to_string(),
        });
    }
    if has_time {
        let from = options.from.ok_or_else(|| {
            DeltaError::InvalidCombination("time-window diff requires both --from and --to".into())
        })?;
        let to = options.to.ok_or_else(|| {
            DeltaError::InvalidCombination("time-window diff requires both --from and --to".into())
        })?;
        if from.valid_at >= to.valid_at {
            return Err(DeltaError::InvalidRange(format!(
                "from ({}) must be earlier than to ({})",
                from.valid_at.to_rfc3339(),
                to.valid_at.to_rfc3339()
            )));
        }
        return Ok(ResolvedMode::TimeWindow {
            from,
            to,
            collector: normalize_collector(options.collector.as_deref()),
        });
    }
    if has_sources {
        let base_source = options.base_source.ok_or_else(|| {
            DeltaError::InvalidCombination(
                "source-run diff requires both --base-source and --head-source".into(),
            )
        })?;
        let head_source = options.head_source.ok_or_else(|| {
            DeltaError::InvalidCombination(
                "source-run diff requires both --base-source and --head-source".into(),
            )
        })?;
        if base_source == head_source {
            return Err(DeltaError::InvalidRange(
                "base_source and head_source must differ".into(),
            ));
        }
        return Ok(ResolvedMode::SourceRun {
            base_source,
            head_source,
            collector: normalize_collector(options.collector.as_deref()),
        });
    }
    Err(DeltaError::InvalidCombination(
        "provide --from/--to, --base-source/--head-source, or --collector --latest".into(),
    ))
}

fn normalize_collector(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
}

fn prepare_data(data: &InvestigationData, max_marking: Option<Marking>) -> InvestigationData {
    match max_marking {
        Some(ceiling) => redact_investigation(data, ceiling).0,
        None => data.clone(),
    }
}

fn diff_time_window(
    data: &InvestigationData,
    from: TemporalQuery,
    to: TemporalQuery,
    collector: Option<String>,
    max_marking: Option<Marking>,
) -> Result<SnapshotDelta, DeltaError> {
    let scoped = match collector.as_deref() {
        Some(name) => scope_to_collector(data, name),
        None => data.clone(),
    };
    let base_snap = snapshot_as_of(&scoped, from);
    let head_snap = snapshot_as_of(&scoped, to);
    let base_view = SideView::from_as_of(&base_snap, from);
    let head_view = SideView::from_as_of(&head_snap, to);
    Ok(build_delta(
        DeltaBuildMeta {
            investigation_id: data.investigation.id,
            mode: SnapshotDeltaMode::TimeWindow,
            collector,
            max_marking,
            from: Some(from.valid_at),
            to: Some(to.valid_at),
            known_at: from.known_at.or(to.known_at),
            base_source_id: None,
            head_source_id: None,
        },
        &base_view,
        &head_view,
        &scoped,
    ))
}

fn diff_source_run(
    data: &InvestigationData,
    base_source: Uuid,
    head_source: Uuid,
    collector: Option<String>,
    max_marking: Option<Marking>,
) -> Result<SnapshotDelta, DeltaError> {
    if data.sources.iter().all(|source| source.id != base_source) {
        return Err(DeltaError::UnknownSource(base_source));
    }
    if data.sources.iter().all(|source| source.id != head_source) {
        return Err(DeltaError::UnknownSource(head_source));
    }
    if base_source == head_source {
        return Err(DeltaError::InvalidRange(
            "base_source and head_source must differ".into(),
        ));
    }
    let resolved_collector = collector.or_else(|| {
        data.sources
            .iter()
            .find(|source| source.id == head_source)
            .and_then(|source| source.collector.clone())
    });
    let base_view = SideView::from_source(data, base_source);
    let head_view = SideView::from_source(data, head_source);
    Ok(build_delta(
        DeltaBuildMeta {
            investigation_id: data.investigation.id,
            mode: SnapshotDeltaMode::SourceRun,
            collector: resolved_collector,
            max_marking,
            from: None,
            to: None,
            known_at: None,
            base_source_id: Some(base_source),
            head_source_id: Some(head_source),
        },
        &base_view,
        &head_view,
        data,
    ))
}

struct DeltaBuildMeta {
    investigation_id: Uuid,
    mode: SnapshotDeltaMode,
    collector: Option<String>,
    max_marking: Option<Marking>,
    from: Option<Timestamp>,
    to: Option<Timestamp>,
    known_at: Option<Timestamp>,
    base_source_id: Option<Uuid>,
    head_source_id: Option<Uuid>,
}

struct SideView {
    entity_ids: BTreeSet<Uuid>,
    relationships: BTreeMap<Uuid, Relationship>,
    /// Active assertions keyed by id.
    assertions: BTreeMap<Uuid, PropertyAssertion>,
    /// Active property values per entity+key.
    property_values: BTreeMap<(Uuid, String), BTreeSet<String>>,
    /// Representative assertion metadata per entity+key (deterministic pick).
    property_meta: BTreeMap<(Uuid, String), PropertyMeta>,
}

#[derive(Clone, Debug)]
struct PropertyMeta {
    provenance: Provenance,
    source_id: Option<Uuid>,
    admiralty: Option<AdmiraltyRating>,
}

impl SideView {
    fn from_as_of(data: &InvestigationData, query: TemporalQuery) -> Self {
        let entity_ids = observed_entity_ids(data, query);
        let relationships = data
            .relationships
            .iter()
            .filter(|relationship| {
                !data.is_absorbed(relationship.from_id)
                    && !data.is_absorbed(relationship.to_id)
                    && entity_ids.contains(&relationship.from_id)
                    && entity_ids.contains(&relationship.to_id)
            })
            .map(|relationship| (relationship.id, relationship.clone()))
            .collect();
        let mut assertions = BTreeMap::new();
        let mut property_values: BTreeMap<(Uuid, String), BTreeSet<String>> = BTreeMap::new();
        let mut property_meta: BTreeMap<(Uuid, String), PropertyMeta> = BTreeMap::new();
        for assertion in &data.property_assertions {
            if data.is_absorbed(assertion.entity_id) || !entity_ids.contains(&assertion.entity_id) {
                continue;
            }
            if !assertion_active_at(assertion, query) {
                continue;
            }
            let key = (assertion.entity_id, assertion.key.clone());
            property_values
                .entry(key.clone())
                .or_default()
                .insert(assertion.value.clone());
            property_meta
                .entry(key)
                .and_modify(|meta| {
                    // Prefer higher-rank admiralty; otherwise keep first by id order (BTree insert).
                    if meta.admiralty.is_none() {
                        meta.admiralty = assertion.admiralty;
                    }
                })
                .or_insert(PropertyMeta {
                    provenance: assertion.provenance,
                    source_id: assertion.source_id,
                    admiralty: assertion.admiralty,
                });
            assertions.insert(assertion.id, assertion.clone());
        }
        Self {
            entity_ids,
            relationships,
            assertions,
            property_values,
            property_meta,
        }
    }

    fn from_source(data: &InvestigationData, source_id: Uuid) -> Self {
        let entity_ids: BTreeSet<Uuid> = data
            .entities
            .iter()
            .filter(|entity| !data.is_absorbed(entity.id) && entity.source_ids.contains(&source_id))
            .map(|entity| entity.id)
            .collect();
        let relationships = data
            .relationships
            .iter()
            .filter(|relationship| {
                relationship.source_ids.contains(&source_id)
                    && !data.is_absorbed(relationship.from_id)
                    && !data.is_absorbed(relationship.to_id)
            })
            .map(|relationship| (relationship.id, relationship.clone()))
            .collect();
        let mut assertions = BTreeMap::new();
        let mut property_values: BTreeMap<(Uuid, String), BTreeSet<String>> = BTreeMap::new();
        let mut property_meta: BTreeMap<(Uuid, String), PropertyMeta> = BTreeMap::new();
        for assertion in &data.property_assertions {
            if assertion.source_id != Some(source_id) {
                continue;
            }
            // Include superseded rows: a later head run may supersede a base assertion, but
            // source-run diffs must still see the base value for drift (`base_values` → `head_values`).
            if data.is_absorbed(assertion.entity_id) {
                continue;
            }
            let key = (assertion.entity_id, assertion.key.clone());
            property_values
                .entry(key.clone())
                .or_default()
                .insert(assertion.value.clone());
            property_meta.entry(key).or_insert(PropertyMeta {
                provenance: assertion.provenance,
                source_id: assertion.source_id,
                admiralty: assertion.admiralty,
            });
            assertions.insert(assertion.id, assertion.clone());
        }
        Self {
            entity_ids,
            relationships,
            assertions,
            property_values,
            property_meta,
        }
    }
}

fn observed_entity_ids(data: &InvestigationData, query: TemporalQuery) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::new();
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        ids.insert(relationship.from_id);
        ids.insert(relationship.to_id);
    }
    for assertion in &data.property_assertions {
        if data.is_absorbed(assertion.entity_id) {
            continue;
        }
        if assertion_active_at(assertion, query) {
            ids.insert(assertion.entity_id);
        }
    }
    // Entities created by this as-of that have no edges yet still count when created_at fits.
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        if entity.created_at > query.valid_at {
            continue;
        }
        if query
            .known_at
            .is_some_and(|known_at| entity.created_at > known_at)
        {
            continue;
        }
        if ids.contains(&entity.id) {
            continue;
        }
        // Keep orphan entities that are "known" at the as-of instant.
        ids.insert(entity.id);
    }
    ids
}

fn assertion_active_at(assertion: &PropertyAssertion, query: TemporalQuery) -> bool {
    let window_ok = assertion
        .valid_from
        .is_none_or(|from| query.valid_at >= from)
        && assertion.valid_to.is_none_or(|to| query.valid_at <= to);
    if !window_ok {
        return false;
    }
    match query.known_at {
        Some(known_at) => {
            if assertion.asserted_at > known_at {
                return false;
            }
            !matches!(
                assertion.superseded_at,
                Some(superseded_at) if superseded_at <= known_at
            )
        }
        None => assertion.is_active(),
    }
}

fn scope_to_collector(data: &InvestigationData, collector: &str) -> InvestigationData {
    let source_ids: HashSet<Uuid> = data
        .sources
        .iter()
        .filter(|source| {
            source
                .collector
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(collector))
        })
        .map(|source| source.id)
        .collect();
    let mut scoped = data.clone();
    scoped.sources = data
        .sources
        .iter()
        .filter(|source| source_ids.contains(&source.id))
        .cloned()
        .collect();
    scoped.entities = data
        .entities
        .iter()
        .filter(|entity| entity.source_ids.iter().any(|id| source_ids.contains(id)))
        .cloned()
        .collect();
    let entity_ids: HashSet<Uuid> = scoped.entities.iter().map(|entity| entity.id).collect();
    scoped.relationships = data
        .relationships
        .iter()
        .filter(|relationship| {
            relationship
                .source_ids
                .iter()
                .any(|id| source_ids.contains(id))
                && entity_ids.contains(&relationship.from_id)
                && entity_ids.contains(&relationship.to_id)
        })
        .cloned()
        .collect();
    scoped.property_assertions = data
        .property_assertions
        .iter()
        .filter(|assertion| {
            assertion
                .source_id
                .is_some_and(|id| source_ids.contains(&id))
                && entity_ids.contains(&assertion.entity_id)
        })
        .cloned()
        .collect();
    scoped
}

fn build_delta(
    meta: DeltaBuildMeta,
    base: &SideView,
    head: &SideView,
    catalog: &InvestigationData,
) -> SnapshotDelta {
    let appeared_ids: Vec<Uuid> = head
        .entity_ids
        .difference(&base.entity_ids)
        .copied()
        .collect();
    let disappeared_ids: Vec<Uuid> = base
        .entity_ids
        .difference(&head.entity_ids)
        .copied()
        .collect();
    let mut appeared_entities: Vec<DeltaEntity> = appeared_ids
        .iter()
        .filter_map(|id| catalog.entities.iter().find(|entity| entity.id == *id))
        .map(delta_entity)
        .collect();
    let mut disappeared_entities: Vec<DeltaEntity> = disappeared_ids
        .iter()
        .filter_map(|id| catalog.entities.iter().find(|entity| entity.id == *id))
        .map(delta_entity)
        .collect();
    sort_entities(&mut appeared_entities);
    sort_entities(&mut disappeared_entities);

    let mut changed_entities = Vec::new();
    for entity_id in base.entity_ids.intersection(&head.entity_ids) {
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for (id, key) in base.property_values.keys() {
            if id == entity_id {
                keys.insert(key.clone());
            }
        }
        for (id, key) in head.property_values.keys() {
            if id == entity_id {
                keys.insert(key.clone());
            }
        }
        let mut changed_keys = Vec::new();
        for key in keys {
            let left = base.property_values.get(&(*entity_id, key.clone()));
            let right = head.property_values.get(&(*entity_id, key.clone()));
            if left != right {
                changed_keys.push(key);
            }
        }
        if changed_keys.is_empty() {
            continue;
        }
        let Some(entity) = catalog
            .entities
            .iter()
            .find(|entity| entity.id == *entity_id)
        else {
            continue;
        };
        changed_entities.push(DeltaEntityChange {
            id: entity.id,
            kind: entity.kind.clone(),
            normalized_value: entity.value.clone(),
            label: entity.label.clone(),
            provenance: entity.provenance,
            changed_keys,
        });
    }
    sort_entity_changes(&mut changed_entities);

    let base_rel_ids: BTreeSet<Uuid> = base.relationships.keys().copied().collect();
    let head_rel_ids: BTreeSet<Uuid> = head.relationships.keys().copied().collect();
    let mut appeared_relationships: Vec<DeltaRelationship> = head_rel_ids
        .difference(&base_rel_ids)
        .filter_map(|id| head.relationships.get(id))
        .map(delta_relationship)
        .collect();
    let mut disappeared_relationships: Vec<DeltaRelationship> = base_rel_ids
        .difference(&head_rel_ids)
        .filter_map(|id| base.relationships.get(id))
        .map(delta_relationship)
        .collect();
    sort_relationships(&mut appeared_relationships);
    sort_relationships(&mut disappeared_relationships);

    // Diff by semantic fact (entity_id, key, value), not assertion UUID, so a later
    // collector run that re-asserts the same value does not look like remove+add drift.
    let base_facts = assertion_facts(&base.assertions);
    let head_facts = assertion_facts(&head.assertions);
    let mut added_assertions: Vec<DeltaAssertion> = head_facts
        .keys()
        .filter(|fact| !base_facts.contains_key(*fact))
        .filter_map(|fact| head_facts.get(fact))
        .map(delta_assertion)
        .collect();
    let mut removed_assertions: Vec<DeltaAssertion> = base_facts
        .keys()
        .filter(|fact| !head_facts.contains_key(*fact))
        .filter_map(|fact| base_facts.get(fact))
        .map(delta_assertion)
        .collect();
    sort_assertions(&mut added_assertions);
    sort_assertions(&mut removed_assertions);

    let mut prop_keys: BTreeSet<(Uuid, String)> = BTreeSet::new();
    prop_keys.extend(base.property_values.keys().cloned());
    prop_keys.extend(head.property_values.keys().cloned());
    let mut changed_assertions = Vec::new();
    for key in prop_keys {
        let left = base.property_values.get(&key);
        let right = head.property_values.get(&key);
        if left == right {
            continue;
        }
        // Skip keys that are purely add/remove of the only assertion already listed —
        // still report as changed when both sides have values (or one side empty after overlap).
        let base_meta = base.property_meta.get(&key);
        let head_meta = head.property_meta.get(&key);
        let mut base_values: Vec<String> = left
            .map(|values| values.iter().cloned().collect())
            .unwrap_or_default();
        let mut head_values: Vec<String> = right
            .map(|values| values.iter().cloned().collect())
            .unwrap_or_default();
        base_values.sort();
        head_values.sort();
        changed_assertions.push(DeltaAssertionChange {
            entity_id: key.0,
            key: key.1,
            base_values,
            head_values,
            base_provenance: base_meta.map(|meta| meta.provenance),
            head_provenance: head_meta.map(|meta| meta.provenance),
            base_source_id: base_meta.and_then(|meta| meta.source_id),
            head_source_id: head_meta.and_then(|meta| meta.source_id),
            base_admiralty: base_meta.and_then(|meta| meta.admiralty),
            head_admiralty: head_meta.and_then(|meta| meta.admiralty),
        });
    }
    sort_assertion_changes(&mut changed_assertions);

    let counts = SnapshotDeltaCounts {
        appeared_entities: appeared_entities.len(),
        disappeared_entities: disappeared_entities.len(),
        changed_entities: changed_entities.len(),
        appeared_relationships: appeared_relationships.len(),
        disappeared_relationships: disappeared_relationships.len(),
        added_assertions: added_assertions.len(),
        removed_assertions: removed_assertions.len(),
        changed_assertions: changed_assertions.len(),
    };
    SnapshotDelta {
        mode: meta.mode,
        investigation_id: meta.investigation_id,
        collector: meta.collector,
        max_marking: meta.max_marking,
        from: meta.from,
        to: meta.to,
        known_at: meta.known_at,
        base_source_id: meta.base_source_id,
        head_source_id: meta.head_source_id,
        counts,
        appeared_entities,
        disappeared_entities,
        changed_entities,
        appeared_relationships,
        disappeared_relationships,
        added_assertions,
        removed_assertions,
        changed_assertions,
    }
}

fn delta_entity(entity: &Entity) -> DeltaEntity {
    DeltaEntity {
        id: entity.id,
        kind: entity.kind.clone(),
        normalized_value: entity.value.clone(),
        label: entity.label.clone(),
        provenance: entity.provenance,
        admiralty: None,
        source_ids: entity.source_ids.clone(),
    }
}

fn delta_relationship(relationship: &Relationship) -> DeltaRelationship {
    DeltaRelationship {
        id: relationship.id,
        kind: relationship.kind.clone(),
        from_id: relationship.from_id,
        to_id: relationship.to_id,
        provenance: relationship.provenance,
        source_ids: relationship.source_ids.clone(),
    }
}

fn delta_assertion(assertion: &PropertyAssertion) -> DeltaAssertion {
    DeltaAssertion {
        id: assertion.id,
        entity_id: assertion.entity_id,
        key: assertion.key.clone(),
        value: assertion.value.clone(),
        provenance: assertion.provenance,
        source_id: assertion.source_id,
        admiralty: assertion.admiralty,
    }
}

/// Semantic assertion identity for add/remove diffs (stable across re-observation UUIDs).
type AssertionFact = (Uuid, String, String);

fn assertion_facts(
    assertions: &BTreeMap<Uuid, PropertyAssertion>,
) -> BTreeMap<AssertionFact, PropertyAssertion> {
    let mut facts: BTreeMap<AssertionFact, PropertyAssertion> = BTreeMap::new();
    for assertion in assertions.values() {
        let fact = (
            assertion.entity_id,
            assertion.key.clone(),
            assertion.value.clone(),
        );
        // Deterministic representative: lowest assertion id wins.
        match facts.get(&fact) {
            Some(existing) if existing.id <= assertion.id => {}
            _ => {
                facts.insert(fact, assertion.clone());
            }
        }
    }
    facts
}

fn sort_entities(items: &mut [DeltaEntity]) {
    items.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.normalized_value.cmp(&right.normalized_value))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn sort_entity_changes(items: &mut [DeltaEntityChange]) {
    items.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.normalized_value.cmp(&right.normalized_value))
            .then_with(|| left.id.cmp(&right.id))
    });
    for item in items.iter_mut() {
        item.changed_keys.sort();
    }
}

fn sort_relationships(items: &mut [DeltaRelationship]) {
    items.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.from_id.cmp(&right.from_id))
            .then_with(|| left.to_id.cmp(&right.to_id))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn sort_assertions(items: &mut [DeltaAssertion]) {
    items.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then_with(|| left.entity_id.cmp(&right.entity_id))
            .then_with(|| left.value.cmp(&right.value))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn sort_assertion_changes(items: &mut [DeltaAssertionChange]) {
    items.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });
}

fn append_entity_section(
    lines: &mut Vec<String>,
    title: &str,
    items: &[DeltaEntity],
    marker: &str,
) {
    if items.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("## {title}"));
    lines.push(String::new());
    for entity in items {
        lines.push(format!(
            "- {marker} `{}` {} `{}` [{}]",
            entity.kind.as_str(),
            entity.normalized_value,
            entity.id,
            entity.provenance.badge()
        ));
    }
}

fn append_relationship_section(
    lines: &mut Vec<String>,
    title: &str,
    items: &[DeltaRelationship],
    marker: &str,
) {
    if items.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("## {title}"));
    lines.push(String::new());
    for relationship in items {
        lines.push(format!(
            "- {marker} `{}` {} → {} `{}`",
            relationship.kind, relationship.from_id, relationship.to_id, relationship.id
        ));
    }
}

fn append_assertion_section(
    lines: &mut Vec<String>,
    title: &str,
    items: &[DeltaAssertion],
    marker: &str,
) {
    if items.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("## {title}"));
    lines.push(String::new());
    for assertion in items {
        lines.push(format!(
            "- {marker} entity=`{}` `{}`={} [{}]",
            assertion.entity_id,
            assertion.key,
            assertion.value,
            assertion.provenance.badge()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, OBJECT_MARKING_FIELD, Provenance,
        Relationship, Resolution, ResolutionStatus, Source, SourceKind, now,
    };

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()
            .expect("timestamp")
    }

    fn empty_data() -> InvestigationData {
        let timestamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "delta-case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        })
    }

    fn source(id: u128, collector: &str, retrieved_at: Timestamp, marking: Marking) -> Source {
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Source {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: SourceKind::Dns,
            title: format!("{collector}-{id}"),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some(collector.into()),
            content_hash: Some(format!("hash-{id}")),
            snapshot_path: None,
            content: String::new(),
            fields,
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    fn entity(
        id: u128,
        kind: EntityKind,
        value: &str,
        created_at: Timestamp,
        source_ids: Vec<Uuid>,
        marking: Marking,
    ) -> Entity {
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: kind.clone(),
            value: kind.normalize_value(value),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids,
            created_at,
            updated_at: created_at,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn edge(
        id: u128,
        from: Uuid,
        to: Uuid,
        kind: &str,
        source_ids: Vec<Uuid>,
        created_at: Timestamp,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids,
            created_at,
            valid_from,
            valid_to,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn assertion(
        id: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        source_id: Option<Uuid>,
        asserted_at: Timestamp,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            source_id,
            asserted_by: String::new(),
            asserted_at,
            superseded_at: None,
            superseded_by: None,
            valid_from,
            valid_to,
            admiralty: None,
        }
    }

    #[test]
    fn rejects_mixed_modes_and_identical_sources() {
        let data = empty_data();
        let mixed = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: Some(TemporalQuery::new(stamp(2024, 1, 1), None)),
                to: Some(TemporalQuery::new(stamp(2024, 6, 1), None)),
                base_source: Some(Uuid::from_u128(10)),
                head_source: Some(Uuid::from_u128(11)),
                collector: None,
                latest: false,
                max_marking: None,
            },
        );
        assert!(matches!(mixed, Err(DeltaError::InvalidCombination(_))));
        let same = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(Uuid::from_u128(10)),
                head_source: Some(Uuid::from_u128(10)),
                collector: None,
                latest: false,
                max_marking: None,
            },
        );
        assert!(matches!(same, Err(DeltaError::InvalidRange(_))));
        let inverted = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: Some(TemporalQuery::new(stamp(2024, 6, 1), None)),
                to: Some(TemporalQuery::new(stamp(2024, 1, 1), None)),
                base_source: None,
                head_source: None,
                collector: None,
                latest: false,
                max_marking: None,
            },
        );
        assert!(matches!(inverted, Err(DeltaError::InvalidRange(_))));
    }

    #[test]
    fn resolve_latest_requires_two_runs() {
        let mut data = empty_data();
        data.sources = vec![source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked)];
        let error = resolve_latest_collector_runs(&data, "dns").expect_err("one run");
        assert!(matches!(
            error,
            DeltaError::InsufficientCollectorRuns { found: 1, .. }
        ));
        data.sources
            .push(source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked));
        let (base, head) = resolve_latest_collector_runs(&data, "dns").expect("two runs");
        assert_eq!(base, Uuid::from_u128(10));
        assert_eq!(head, Uuid::from_u128(11));
    }

    #[test]
    fn source_run_diff_surfaces_appeared_disappeared_and_changed() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked),
        ];
        let domain = entity(
            100,
            EntityKind::Domain,
            "example.com",
            stamp(2024, 1, 1),
            vec![base_id, head_id],
            Marking::Unmarked,
        );
        let old_host = entity(
            101,
            EntityKind::Hostname,
            "old.example.com",
            stamp(2024, 1, 1),
            vec![base_id],
            Marking::Unmarked,
        );
        let new_host = entity(
            102,
            EntityKind::Hostname,
            "new.example.com",
            stamp(2024, 2, 1),
            vec![head_id],
            Marking::Unmarked,
        );
        data.entities = vec![domain.clone(), old_host.clone(), new_host.clone()];
        data.relationships = vec![
            edge(
                200,
                domain.id,
                old_host.id,
                "alias_of",
                vec![base_id],
                stamp(2024, 1, 1),
                None,
                None,
            ),
            edge(
                201,
                domain.id,
                new_host.id,
                "alias_of",
                vec![head_id],
                stamp(2024, 2, 1),
                None,
                None,
            ),
        ];
        data.property_assertions = vec![
            assertion(
                300,
                domain.id,
                "registrar",
                "OldCo",
                Some(base_id),
                stamp(2024, 1, 1),
                None,
                None,
            ),
            assertion(
                301,
                domain.id,
                "registrar",
                "NewCo",
                Some(head_id),
                stamp(2024, 2, 1),
                None,
                None,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("diff");
        assert_eq!(delta.mode, SnapshotDeltaMode::SourceRun);
        assert_eq!(delta.appeared_entities.len(), 1);
        assert_eq!(
            delta.appeared_entities[0].normalized_value,
            "new.example.com"
        );
        assert_eq!(delta.disappeared_entities.len(), 1);
        assert_eq!(
            delta.disappeared_entities[0].normalized_value,
            "old.example.com"
        );
        assert_eq!(delta.appeared_relationships.len(), 1);
        assert_eq!(delta.disappeared_relationships.len(), 1);
        assert_eq!(delta.changed_entities.len(), 1);
        assert_eq!(delta.changed_entities[0].changed_keys, vec!["registrar"]);
        assert_eq!(delta.changed_assertions.len(), 1);
        assert_eq!(delta.changed_assertions[0].base_values, vec!["OldCo"]);
        assert_eq!(delta.changed_assertions[0].head_values, vec!["NewCo"]);
        // Deterministic ordering: hostname before domain would sort by kind; domain < hostname.
        assert!(delta.appeared_entities[0].kind == EntityKind::Hostname);
    }

    #[test]
    fn latest_flag_resolves_two_most_recent_runs() {
        let mut data = empty_data();
        let s1 = Uuid::from_u128(10);
        let s2 = Uuid::from_u128(11);
        let s3 = Uuid::from_u128(12);
        data.sources = vec![
            source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked),
            source(12, "dns", stamp(2024, 3, 1), Marking::Unmarked),
            source(20, "rdap", stamp(2024, 3, 2), Marking::Unmarked),
        ];
        data.entities = vec![
            entity(
                100,
                EntityKind::Domain,
                "a.example",
                stamp(2024, 2, 1),
                vec![s2],
                Marking::Unmarked,
            ),
            entity(
                101,
                EntityKind::Domain,
                "b.example",
                stamp(2024, 3, 1),
                vec![s3],
                Marking::Unmarked,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: None,
                head_source: None,
                collector: Some("dns".into()),
                latest: true,
                max_marking: None,
            },
        )
        .expect("latest");
        assert_eq!(delta.base_source_id, Some(s2));
        assert_eq!(delta.head_source_id, Some(s3));
        assert_eq!(delta.appeared_entities[0].normalized_value, "b.example");
        assert_eq!(delta.disappeared_entities[0].normalized_value, "a.example");
        let _ = s1;
    }

    #[test]
    fn time_window_diff_uses_bi_temporal_snapshots() {
        let mut data = empty_data();
        let a = Uuid::from_u128(100);
        let b = Uuid::from_u128(101);
        data.entities = vec![
            entity(
                100,
                EntityKind::Domain,
                "a.example",
                stamp(2024, 1, 1),
                vec![],
                Marking::Unmarked,
            ),
            entity(
                101,
                EntityKind::Ip,
                "192.0.2.1",
                stamp(2024, 1, 1),
                vec![],
                Marking::Unmarked,
            ),
        ];
        data.relationships = vec![
            edge(
                200,
                a,
                b,
                "resolves_to",
                vec![],
                stamp(2024, 1, 1),
                None,
                Some(stamp(2024, 3, 31)),
            ),
            edge(
                201,
                a,
                b,
                "alias_of",
                vec![],
                stamp(2024, 4, 1),
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        data.property_assertions = vec![
            assertion(
                300,
                a,
                "asn",
                "64500",
                None,
                stamp(2024, 1, 1),
                None,
                Some(stamp(2024, 3, 31)),
            ),
            assertion(
                301,
                a,
                "asn",
                "64501",
                None,
                stamp(2024, 4, 1),
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: Some(TemporalQuery::new(stamp(2024, 2, 1), None)),
                to: Some(TemporalQuery::new(stamp(2024, 5, 1), None)),
                base_source: None,
                head_source: None,
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("time window");
        assert_eq!(delta.mode, SnapshotDeltaMode::TimeWindow);
        assert_eq!(delta.appeared_relationships.len(), 1);
        assert_eq!(delta.appeared_relationships[0].kind, "alias_of");
        assert_eq!(delta.disappeared_relationships.len(), 1);
        assert_eq!(delta.disappeared_relationships[0].kind, "resolves_to");
        assert_eq!(delta.changed_assertions.len(), 1);
        assert_eq!(delta.changed_assertions[0].key, "asn");
        assert_eq!(delta.changed_entities.len(), 1);
    }

    #[test]
    fn absorbed_entities_are_excluded() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked),
        ];
        let survivor = entity(
            100,
            EntityKind::Domain,
            "example.com",
            stamp(2024, 1, 1),
            vec![base_id, head_id],
            Marking::Unmarked,
        );
        let absorbed = entity(
            101,
            EntityKind::Domain,
            "www.example.com",
            stamp(2024, 1, 1),
            vec![head_id],
            Marking::Unmarked,
        );
        data.entities = vec![survivor.clone(), absorbed.clone()];
        data.resolutions = vec![Resolution {
            id: Uuid::from_u128(900),
            investigation_id: Uuid::from_u128(1),
            seq: 1,
            canonical_id: survivor.id,
            constituent_ids: vec![survivor.id, absorbed.id],
            status: ResolutionStatus::Active,
            reason: String::new(),
            created_by: String::new(),
            created_at: stamp(2024, 1, 15),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        }];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("diff");
        assert!(
            delta
                .appeared_entities
                .iter()
                .all(|entity| entity.id != absorbed.id)
        );
        assert_eq!(delta.counts.appeared_entities, 0);
    }

    #[test]
    fn marking_ceiling_redacts_before_diff() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "dns", stamp(2024, 1, 1), Marking::TlpClear),
            source(11, "dns", stamp(2024, 2, 1), Marking::TlpClear),
        ];
        // Clear entity present in both runs; amber only in head but above the ceiling.
        data.entities = vec![
            entity(
                100,
                EntityKind::Domain,
                "clear.example",
                stamp(2024, 2, 1),
                vec![base_id, head_id],
                Marking::TlpClear,
            ),
            entity(
                101,
                EntityKind::Domain,
                "amber.example",
                stamp(2024, 2, 1),
                vec![head_id],
                Marking::TlpAmber,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: Some(Marking::TlpGreen),
            },
        )
        .expect("redacted");
        assert!(
            delta
                .appeared_entities
                .iter()
                .all(|entity| entity.normalized_value != "amber.example")
        );
        assert!(!format!("{:?}", delta).contains("amber.example"));
        assert_eq!(delta.counts.appeared_entities, 0);
        let markdown = render_snapshot_delta_markdown(&delta);
        assert!(!markdown.contains("amber.example"));
    }

    #[test]
    fn deterministic_ordering_by_kind_value_id() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "ct", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "ct", stamp(2024, 2, 1), Marking::Unmarked),
        ];
        data.entities = vec![
            entity(
                103,
                EntityKind::Hostname,
                "z.example",
                stamp(2024, 2, 1),
                vec![head_id],
                Marking::Unmarked,
            ),
            entity(
                101,
                EntityKind::Domain,
                "b.example",
                stamp(2024, 2, 1),
                vec![head_id],
                Marking::Unmarked,
            ),
            entity(
                102,
                EntityKind::Domain,
                "a.example",
                stamp(2024, 2, 1),
                vec![head_id],
                Marking::Unmarked,
            ),
            entity(
                100,
                EntityKind::Domain,
                "keep.example",
                stamp(2024, 1, 1),
                vec![base_id],
                Marking::Unmarked,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("diff");
        let values: Vec<&str> = delta
            .appeared_entities
            .iter()
            .map(|entity| entity.normalized_value.as_str())
            .collect();
        assert_eq!(values, vec!["a.example", "b.example", "z.example"]);
    }

    #[test]
    fn unknown_source_is_not_found() {
        let data = empty_data();
        let error = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(Uuid::from_u128(99)),
                head_source: Some(Uuid::from_u128(100)),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect_err("unknown");
        assert!(error.is_not_found());
    }

    #[test]
    fn source_run_keeps_superseded_base_assertion_for_value_drift() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked),
        ];
        let domain = entity(
            100,
            EntityKind::Domain,
            "example.com",
            stamp(2024, 1, 1),
            vec![base_id, head_id],
            Marking::Unmarked,
        );
        data.entities = vec![domain.clone()];
        let mut base_assertion = assertion(
            300,
            domain.id,
            "ttl",
            "300",
            Some(base_id),
            stamp(2024, 1, 1),
            None,
            None,
        );
        base_assertion.superseded_at = Some(stamp(2024, 2, 1));
        base_assertion.superseded_by = Some(Uuid::from_u128(301));
        let head_assertion = assertion(
            301,
            domain.id,
            "ttl",
            "60",
            Some(head_id),
            stamp(2024, 2, 1),
            None,
            None,
        );
        data.property_assertions = vec![base_assertion, head_assertion];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("diff");
        assert_eq!(delta.changed_assertions.len(), 1);
        assert_eq!(delta.changed_assertions[0].key, "ttl");
        assert_eq!(delta.changed_assertions[0].base_values, vec!["300"]);
        assert_eq!(delta.changed_assertions[0].head_values, vec!["60"]);
        assert_eq!(delta.changed_entities.len(), 1);
        assert_eq!(delta.changed_entities[0].changed_keys, vec!["ttl"]);
    }

    #[test]
    fn source_run_same_fact_new_uuid_is_not_assertion_drift() {
        let mut data = empty_data();
        let base_id = Uuid::from_u128(10);
        let head_id = Uuid::from_u128(11);
        data.sources = vec![
            source(10, "rdap", stamp(2024, 1, 1), Marking::Unmarked),
            source(11, "rdap", stamp(2024, 2, 1), Marking::Unmarked),
        ];
        let domain = entity(
            100,
            EntityKind::Domain,
            "example.com",
            stamp(2024, 1, 1),
            vec![base_id, head_id],
            Marking::Unmarked,
        );
        data.entities = vec![domain.clone()];
        // Same semantic fact, distinct assertion UUIDs across runs.
        data.property_assertions = vec![
            assertion(
                400,
                domain.id,
                "registrar",
                "Example Registrar",
                Some(base_id),
                stamp(2024, 1, 1),
                None,
                None,
            ),
            assertion(
                401,
                domain.id,
                "registrar",
                "Example Registrar",
                Some(head_id),
                stamp(2024, 2, 1),
                None,
                None,
            ),
        ];
        let delta = diff_snapshot(
            &data,
            &SnapshotDeltaOptions {
                from: None,
                to: None,
                base_source: Some(base_id),
                head_source: Some(head_id),
                collector: None,
                latest: false,
                max_marking: None,
            },
        )
        .expect("diff");
        assert_eq!(delta.counts.added_assertions, 0);
        assert_eq!(delta.counts.removed_assertions, 0);
        assert_eq!(delta.counts.changed_assertions, 0);
        assert!(delta.added_assertions.is_empty());
        assert!(delta.removed_assertions.is_empty());
        assert!(delta.changed_assertions.is_empty());
        assert!(delta.changed_entities.is_empty());
    }

    #[test]
    fn list_collector_snapshots_filters_and_resolves_targets() {
        let mut data = empty_data();
        let mut dns_old = source(10, "dns", stamp(2024, 1, 1), Marking::Unmarked);
        dns_old.title = "DNS records for example.com".into();
        let mut dns_new = source(11, "dns", stamp(2024, 2, 1), Marking::Unmarked);
        dns_new.title = "DNS records for example.com".into();
        dns_new.fields.push("status", "NXDOMAIN");
        let mut rdap = source(12, "rdap", stamp(2024, 1, 15), Marking::Unmarked);
        rdap.title = "RDAP for other.example".into();
        let mut manual = source(13, "manual", stamp(2024, 3, 1), Marking::Unmarked);
        manual.collector = None;
        manual.title = "Analyst note".into();
        data.sources = vec![dns_old.clone(), dns_new.clone(), rdap, manual];
        data.entities = vec![entity(
            100,
            EntityKind::Domain,
            "example.com",
            stamp(2024, 1, 1),
            vec![dns_old.id, dns_new.id],
            Marking::Unmarked,
        )];
        let all = list_collector_snapshots(&data, &CollectorSnapshotFilter::default());
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, dns_new.id);
        assert_eq!(all[0].target, "example.com");
        assert_eq!(all[0].status, "nxdomain");
        assert_eq!(all[0].summary.entities, 1);
        assert_eq!(all[0].short_ref, "S-11");
        let dns_only = list_collector_snapshots(
            &data,
            &CollectorSnapshotFilter {
                collector: Some("DNS".into()),
                target: None,
                max_marking: None,
            },
        );
        assert_eq!(dns_only.len(), 2);
        let target_only = list_collector_snapshots(
            &data,
            &CollectorSnapshotFilter {
                collector: None,
                target: Some("OTHER".into()),
                max_marking: None,
            },
        );
        assert_eq!(target_only.len(), 1);
        assert_eq!(target_only[0].collector, "rdap");
        let empty = list_collector_snapshots(
            &data,
            &CollectorSnapshotFilter {
                collector: Some("http".into()),
                target: None,
                max_marking: None,
            },
        );
        assert!(empty.is_empty());
    }

    #[test]
    fn list_collector_snapshots_redacts_above_ceiling_sources() {
        let mut data = empty_data();
        let clear = source(10, "dns", stamp(2024, 1, 1), Marking::TlpClear);
        let amber = source(11, "dns", stamp(2024, 2, 1), Marking::TlpAmber);
        data.sources = vec![clear.clone(), amber.clone()];
        let listed = list_collector_snapshots(
            &data,
            &CollectorSnapshotFilter {
                collector: None,
                target: None,
                max_marking: Some(Marking::TlpGreen),
            },
        );
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, clear.id);
        assert!(!format!("{:?}", listed).contains(&amber.id.to_string()));
    }

    #[test]
    fn markdown_counts_table_has_header_and_separator() {
        let data = empty_data();
        let delta = SnapshotDelta {
            mode: SnapshotDeltaMode::TimeWindow,
            investigation_id: data.investigation.id,
            collector: None,
            max_marking: None,
            from: Some(stamp(2024, 1, 1)),
            to: Some(stamp(2024, 6, 1)),
            known_at: None,
            base_source_id: None,
            head_source_id: None,
            counts: SnapshotDeltaCounts::default(),
            appeared_entities: Vec::new(),
            disappeared_entities: Vec::new(),
            changed_entities: Vec::new(),
            appeared_relationships: Vec::new(),
            disappeared_relationships: Vec::new(),
            added_assertions: Vec::new(),
            removed_assertions: Vec::new(),
            changed_assertions: Vec::new(),
        };
        let markdown = render_snapshot_delta_markdown(&delta);
        assert!(markdown.contains("| Metric | Count |"));
        assert!(markdown.contains("| --- | ---: |"));
        assert!(markdown.contains("| appeared entities | 0 |"));
    }
}
