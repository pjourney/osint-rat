//! Passive Collector & Sidecar Registry Studio view types.
//!
//! Pure DTOs and assembly helpers. Catalog construction that needs the collector
//! or tool registry lives in [`crate::collectors::studio`]. This module never
//! probes the network, never shells out, and never mutates SQLite.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Timestamp;
use super::delta::{CollectorSnapshot, CollectorSnapshotFilter, list_collector_snapshots};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::target::TargetKind;
use super::workspace::InvestigationData;

/// Maximum sidecar-manifest payload accepted by the dry-run validator (64 KiB).
pub const MAX_SIDECAR_MANIFEST_BYTES: usize = 64 * 1024;

/// Locked provenance badge for every built-in collector and admitted sidecar.
pub const COLLECTOR_PROVENANCE_BADGE: &str = "COL";

/// Provenance string enforced on collected observations.
pub const COLLECTOR_PROVENANCE_ENFORCED: &str = "collected";

/// Built-in collector tier.
pub const COLLECTOR_TIER_BUILT_IN: &str = "built_in";

/// Configured custom sidecar or tool tier.
pub const COLLECTOR_TIER_CUSTOM: &str = "custom_sidecar";

/// Passive observation mode.
pub const COLLECTOR_MODE_PASSIVE: &str = "passive";

/// Mode used only when a custom tool or sidecar is refused.
pub const COLLECTOR_MODE_ACTIVE_REFUSED: &str = "active_refused";

/// Query filters for [`assemble_collector_studio`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectorStudioOptions {
    pub kind: Option<String>,
    pub q: Option<String>,
    pub max_marking: Option<Marking>,
}

/// Locked safety posture advertised by the studio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorStudioSafety {
    pub passive_only: bool,
    pub active_tools_refused: bool,
    pub no_shell_execution: bool,
    pub zero_writeback: bool,
    pub provenance_enforced: String,
}

impl CollectorStudioSafety {
    /// Hard invariants of `os-int`. Always the same values.
    pub fn locked() -> Self {
        Self {
            passive_only: true,
            active_tools_refused: true,
            no_shell_execution: true,
            zero_writeback: true,
            provenance_enforced: COLLECTOR_PROVENANCE_ENFORCED.to_string(),
        }
    }
}

/// KPI ribbon for the collector registry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorStudioKpis {
    pub builtin_passive_collector_count: usize,
    pub supported_entity_kinds_count: usize,
    pub custom_sidecar_count: usize,
    pub custom_sidecar_admitted: usize,
    pub custom_sidecar_refused: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_snapshot_count: Option<usize>,
}

/// One built-in collector or configured custom sidecar / tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorRegistryRow {
    pub id: String,
    pub name: String,
    /// `built_in` or `custom_sidecar`.
    pub source_tier: String,
    /// `passive` or `active_refused`.
    pub mode: String,
    pub admitted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal_reason: Option<String>,
    pub supported_entity_kinds: Vec<String>,
    /// Always `COL` for collected observations.
    pub provenance: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_hint: Option<String>,
    pub requires_api_key: bool,
    pub offline_safe: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_captured_at: Option<Timestamp>,
}

/// Compatible admitted passive collectors for one entity / target kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorCompatibilityRow {
    pub entity_kind: String,
    pub collector_ids: Vec<String>,
}

/// Read-only studio envelope returned by `GET /v1/collectors/studio`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorStudioView {
    pub safety: CollectorStudioSafety,
    pub kpis: CollectorStudioKpis,
    pub collectors: Vec<CollectorRegistryRow>,
    pub compatibility: Vec<CollectorCompatibilityRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub investigation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// Parsed sidecar / tool summary when a manifest is readable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarManifestSummary {
    pub tool_name: String,
    pub mode: String,
    pub supported_entity_kinds: Vec<String>,
}

/// Dry-run report from `POST /v1/collectors/validate-manifest`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarManifestValidationReport {
    pub valid: bool,
    pub admitted: bool,
    pub passive_compliant: bool,
    pub zero_execution: bool,
    pub zero_writeback: bool,
    pub refusal_reasons: Vec<String>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed: Option<SidecarManifestSummary>,
}

impl SidecarManifestValidationReport {
    /// Empty refused report used for cap / format failures.
    pub fn refused(reason: impl Into<String>) -> Self {
        Self {
            valid: false,
            admitted: false,
            passive_compliant: false,
            zero_execution: true,
            zero_writeback: true,
            refusal_reasons: vec![reason.into()],
            warnings: Vec::new(),
            parsed: None,
        }
    }
}

/// Snapshot coverage keyed by collector id after optional TLP redaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectorSnapshotCoverage {
    pub snapshot_count: usize,
    pub latest_captured_at: Option<Timestamp>,
}

/// Builds snapshot coverage from an investigation, redacting first when a ceiling is set.
///
/// Above-ceiling source titles, queries, and ids never appear in the returned map.
pub fn snapshot_coverage_for_case(
    data: &InvestigationData,
    max_marking: Option<Marking>,
) -> (usize, Vec<(String, CollectorSnapshotCoverage)>) {
    let redacted_owned;
    let visible = match max_marking {
        Some(ceiling) => {
            redacted_owned = redact_investigation(data, ceiling).0;
            &redacted_owned
        }
        None => data,
    };
    let snapshots = list_collector_snapshots(
        visible,
        &CollectorSnapshotFilter {
            collector: None,
            target: None,
            max_marking: None,
        },
    );
    let total = snapshots.len();
    let mut coverage: Vec<(String, CollectorSnapshotCoverage)> = Vec::new();
    for snapshot in snapshots {
        upsert_coverage(&mut coverage, &snapshot);
    }
    coverage.sort_by_key(|entry| entry.0.clone());
    (total, coverage)
}

fn upsert_coverage(
    coverage: &mut Vec<(String, CollectorSnapshotCoverage)>,
    snapshot: &CollectorSnapshot,
) {
    let key = snapshot.collector.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    if let Some((_, stats)) = coverage.iter_mut().find(|(id, _)| *id == key) {
        stats.snapshot_count = stats.snapshot_count.saturating_add(1);
        stats.latest_captured_at =
            latest_timestamp(stats.latest_captured_at, snapshot.collected_at);
        return;
    }
    coverage.push((
        key,
        CollectorSnapshotCoverage {
            snapshot_count: 1,
            latest_captured_at: Some(snapshot.collected_at),
        },
    ));
}

fn latest_timestamp(current: Option<Timestamp>, candidate: Timestamp) -> Option<Timestamp> {
    match current {
        Some(existing) if existing >= candidate => Some(existing),
        _ => Some(candidate),
    }
}

/// Assembles a studio view from pre-built registry rows.
///
/// KPI counts use the unfiltered catalog. `kind` / `q` only shrink `collectors`
/// and the compatibility matrix. Rows and matrix kinds are sorted with
/// [`slice::sort_by_key`].
pub fn assemble_collector_studio(
    mut collectors: Vec<CollectorRegistryRow>,
    investigation_id: Option<Uuid>,
    options: &CollectorStudioOptions,
    snapshot_total: Option<usize>,
    coverage: &[(String, CollectorSnapshotCoverage)],
) -> CollectorStudioView {
    for row in &mut collectors {
        row.supported_entity_kinds
            .sort_by_key(|kind| kind.to_ascii_lowercase());
        row.supported_entity_kinds.dedup();
        if investigation_id.is_some() {
            let stats = coverage
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(&row.id));
            row.snapshot_count = Some(stats.map(|(_, item)| item.snapshot_count).unwrap_or(0));
            row.latest_captured_at = stats.and_then(|(_, item)| item.latest_captured_at);
        }
    }
    collectors.sort_by_key(|row| row.id.to_ascii_lowercase());

    let builtin_passive_collector_count = collectors
        .iter()
        .filter(|row| row.source_tier == COLLECTOR_TIER_BUILT_IN && row.admitted)
        .count();
    let custom_sidecar_count = collectors
        .iter()
        .filter(|row| row.source_tier == COLLECTOR_TIER_CUSTOM)
        .count();
    let custom_sidecar_admitted = collectors
        .iter()
        .filter(|row| row.source_tier == COLLECTOR_TIER_CUSTOM && row.admitted)
        .count();
    let custom_sidecar_refused = custom_sidecar_count.saturating_sub(custom_sidecar_admitted);

    let mut kind_set: Vec<String> = TargetKind::ALL
        .iter()
        .map(|kind| kind.as_str().to_string())
        .collect();
    for row in &collectors {
        for kind in &row.supported_entity_kinds {
            if !kind_set.iter().any(|known| known == kind) {
                kind_set.push(kind.clone());
            }
        }
    }
    kind_set.sort_by_key(|kind| kind.to_ascii_lowercase());
    kind_set.dedup();

    let compatibility = build_compatibility_matrix(&collectors, &kind_set);
    let filtered = filter_collector_rows(&collectors, options);
    let filtered_compatibility = filter_compatibility_matrix(&compatibility, options);

    CollectorStudioView {
        safety: CollectorStudioSafety::locked(),
        kpis: CollectorStudioKpis {
            builtin_passive_collector_count,
            supported_entity_kinds_count: kind_set.len(),
            custom_sidecar_count,
            custom_sidecar_admitted,
            custom_sidecar_refused,
            case_snapshot_count: snapshot_total,
        },
        collectors: filtered,
        compatibility: filtered_compatibility,
        investigation_id,
        max_marking: options.max_marking,
    }
}

fn build_compatibility_matrix(
    collectors: &[CollectorRegistryRow],
    kinds: &[String],
) -> Vec<CollectorCompatibilityRow> {
    let mut rows: Vec<CollectorCompatibilityRow> = kinds
        .iter()
        .map(|kind| {
            let mut collector_ids: Vec<String> = collectors
                .iter()
                .filter(|row| row.admitted && row.mode == COLLECTOR_MODE_PASSIVE)
                .filter(|row| {
                    row.supported_entity_kinds
                        .iter()
                        .any(|supported| supported.eq_ignore_ascii_case(kind))
                })
                .map(|row| row.id.clone())
                .collect();
            collector_ids.sort_by_key(|id| id.to_ascii_lowercase());
            collector_ids.dedup();
            CollectorCompatibilityRow {
                entity_kind: kind.clone(),
                collector_ids,
            }
        })
        .collect();
    rows.sort_by_key(|row| row.entity_kind.to_ascii_lowercase());
    rows
}

fn filter_collector_rows(
    collectors: &[CollectorRegistryRow],
    options: &CollectorStudioOptions,
) -> Vec<CollectorRegistryRow> {
    let kind = options
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            TargetKind::parse(value)
                .map(|parsed| parsed.as_str().to_string())
                .unwrap_or_else(|| value.to_ascii_lowercase())
        });
    let query = options
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    collectors
        .iter()
        .filter(|row| match &kind {
            Some(wanted) => row
                .supported_entity_kinds
                .iter()
                .any(|supported| supported.eq_ignore_ascii_case(wanted)),
            None => true,
        })
        .filter(|row| match &query {
            Some(wanted) => row_matches_query(row, wanted),
            None => true,
        })
        .cloned()
        .collect()
}

fn row_matches_query(row: &CollectorRegistryRow, query: &str) -> bool {
    row.id.to_ascii_lowercase().contains(query)
        || row.name.to_ascii_lowercase().contains(query)
        || row.description.to_ascii_lowercase().contains(query)
        || row
            .supported_entity_kinds
            .iter()
            .any(|kind| kind.to_ascii_lowercase().contains(query))
}

fn filter_compatibility_matrix(
    compatibility: &[CollectorCompatibilityRow],
    options: &CollectorStudioOptions,
) -> Vec<CollectorCompatibilityRow> {
    let kind = options
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            TargetKind::parse(value)
                .map(|parsed| parsed.as_str().to_string())
                .unwrap_or_else(|| value.to_ascii_lowercase())
        });
    compatibility
        .iter()
        .filter(|row| match &kind {
            Some(wanted) => row.entity_kind.eq_ignore_ascii_case(wanted),
            None => true,
        })
        .cloned()
        .collect()
}

/// Parses a studio `kind` query value. Unknown kinds are rejected.
pub fn parse_collector_studio_kind(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = raw.map(str::trim).filter(|item| !item.is_empty()) else {
        return Ok(None);
    };
    match TargetKind::parse(value) {
        Some(kind) => Ok(Some(kind.as_str().to_string())),
        None => Err(format!("unknown collector studio kind {value:?}")),
    }
}
