//! Passive Playbook & Collection Orchestration Studio views.
//!
//! Pure, serializable DTOs for the HTTP catalog / dry-run planner / run history.
//! Planning logic that needs the collector or tool registry lives in
//! [`crate::playbook::studio`]. This module never probes the network, never shells
//! out, and never mutates SQLite.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Provenance, Timestamp};
use super::delta::CollectorSnapshot;
use super::playbook::PlaybookRun;

/// Stable mode string for every executable catalog step.
pub const PLAYBOOK_STEP_MODE_PASSIVE: &str = "passive";
/// Mode string used only when a custom tool/sidecar is refused.
pub const PLAYBOOK_STEP_MODE_ACTIVE: &str = "active";

/// One step in a registered playbook catalog entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookCatalogStep {
    pub index: usize,
    /// `collect` | `run_tool` | `search_around` | `assert_finding_template` | `propose_resolve`
    pub kind: String,
    /// Collector or tool id when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector_or_tool: Option<String>,
    /// Always `"passive"` for executable steps; `"active"` only when refused.
    pub mode: String,
    /// Expected provenance badge (`COL` / `EXT`) for collect/tool steps; omitted for proposals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_provenance: Option<String>,
    /// Human-readable required inputs (seed kind, optional filters).
    pub required_inputs: Vec<String>,
    /// True when the step needs network I/O (DNS/HTTP/etc.).
    pub requires_network: bool,
    /// `ok` when the step may run; `refused` when blocked.
    pub safety: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    pub detail: String,
}

/// A registered passive playbook (bundled or configured custom).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookCatalogEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Seed / target entity kinds this playbook accepts.
    pub target_kinds: Vec<String>,
    pub steps: Vec<PlaybookCatalogStep>,
    /// Explicit invariant: catalog entries are passive-only orchestration.
    pub passive_only: bool,
    /// `bundled` or `file`.
    pub origin: String,
    pub step_count: usize,
    /// False when any step is refused (active tool/sidecar).
    pub executable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
}

/// Catalog list envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookCatalog {
    pub playbooks: Vec<PlaybookCatalogEntry>,
    pub passive_only: bool,
}

/// Entity chip referenced by a dry-run plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookPlanEntity {
    pub id: Uuid,
    pub short_ref: String,
    pub kind: String,
    pub value: String,
    pub label: String,
}

/// Why an entity was skipped for a step or the whole playbook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookSkipReason {
    pub entity_id: Option<Uuid>,
    pub short_ref: Option<String>,
    pub value: Option<String>,
    pub reason: String,
}

/// Passive safety summary for a plan or run request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookPassiveSafety {
    pub ok: bool,
    pub passive_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    pub checked_steps: usize,
    pub refused_steps: usize,
}

/// One planned step with matched / skipped entities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookPlanStep {
    pub index: usize,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector_or_tool: Option<String>,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_provenance: Option<String>,
    pub requires_network: bool,
    pub safety: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    pub matched_entities: Vec<PlaybookPlanEntity>,
    pub skipped: Vec<PlaybookSkipReason>,
    pub detail: String,
}

/// Deterministic dry-run plan — never mutates the store and never makes network calls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookPlanReport {
    pub playbook_id: String,
    pub playbook_name: String,
    pub target_kinds: Vec<String>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub estimated_step_count: usize,
    pub selected_entity_count: usize,
    pub matched_entity_count: usize,
    pub passive_safety: PlaybookPassiveSafety,
    pub steps: Vec<PlaybookPlanStep>,
    pub skipped_entities: Vec<PlaybookSkipReason>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<String>,
}

/// Options for the investigation-scoped dry-run planner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaybookPlanOptions {
    pub entity_ids: Vec<Uuid>,
    pub max_marking: Option<super::marking::Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// One historical playbook run row for the Collection Run History table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookRunHistoryItem {
    pub id: Uuid,
    pub kind: String,
    pub playbook_id: String,
    pub playbook_name: String,
    pub seed_kind: String,
    pub seed_value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_entity_ids: Vec<Uuid>,
    pub dry_run: bool,
    pub automation: bool,
    pub status: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Provenance badge for collected output (`COL` for gather runs).
    pub provenance: String,
    pub created_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
}

/// Combined collection history: playbook runs + passive collector snapshots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookCollectionHistory {
    pub playbook_runs: Vec<PlaybookRunHistoryItem>,
    pub collector_snapshots: Vec<CollectorSnapshot>,
}

/// Result of `POST …/playbooks/{id}/run`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookRunReport {
    pub dry_run: bool,
    pub executed: bool,
    pub passive_safety: PlaybookPassiveSafety,
    pub plan: PlaybookPlanReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl PlaybookPassiveSafety {
    pub fn ok_status(checked_steps: usize) -> Self {
        Self {
            ok: true,
            passive_only: true,
            blocked_reason: None,
            checked_steps,
            refused_steps: 0,
        }
    }

    pub fn refused(checked_steps: usize, refused_steps: usize, reason: impl Into<String>) -> Self {
        Self {
            ok: false,
            passive_only: true,
            blocked_reason: Some(reason.into()),
            checked_steps,
            refused_steps,
        }
    }
}

/// Map a stored [`PlaybookRun`] into a history item (newest-first callers sort).
pub fn playbook_run_history_item(
    run: &PlaybookRun,
    target_entity_ids: Vec<Uuid>,
) -> PlaybookRunHistoryItem {
    PlaybookRunHistoryItem {
        id: run.id,
        kind: "playbook_run".into(),
        playbook_id: run.playbook_id.clone(),
        playbook_name: run.playbook_name.clone(),
        seed_kind: run.seed_kind.clone(),
        seed_value: run.seed_value.clone(),
        target_entity_ids,
        dry_run: run.dry_run,
        automation: run.automation,
        status: run.status.as_str().to_string(),
        summary: run.summary.clone(),
        error: run.error.clone(),
        provenance: Provenance::Collected.badge().to_string(),
        created_at: run.created_at,
        finished_at: run.finished_at,
    }
}

/// Group skip reasons by the reason string (stable key order via BTreeMap at call site).
pub fn group_skip_reasons(skipped: &[PlaybookSkipReason]) -> Vec<(String, usize)> {
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for item in skipped {
        *counts.entry(item.reason.as_str()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(reason, count)| (reason.to_string(), count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{JobStatus, now};

    #[test]
    fn playbook_run_history_item_uses_collected_badge() {
        let run = PlaybookRun {
            id: Uuid::nil(),
            investigation_id: Uuid::nil(),
            seq: 1,
            playbook_id: "domain-infra".into(),
            playbook_name: "Domain infrastructure".into(),
            seed_kind: "domain".into(),
            seed_value: "example.com".into(),
            dry_run: false,
            automation: false,
            status: JobStatus::Succeeded,
            summary: "ok".into(),
            error: None,
            created_at: now(),
            finished_at: Some(now()),
        };
        let actual = playbook_run_history_item(&run, vec![Uuid::nil()]);
        assert_eq!(actual.provenance, "COL");
        assert_eq!(actual.kind, "playbook_run");
        assert_eq!(actual.target_entity_ids.len(), 1);
    }

    #[test]
    fn group_skip_reasons_counts_deterministically() {
        let skipped = vec![
            PlaybookSkipReason {
                entity_id: None,
                short_ref: None,
                value: Some("a".into()),
                reason: "kind mismatch".into(),
            },
            PlaybookSkipReason {
                entity_id: None,
                short_ref: None,
                value: Some("b".into()),
                reason: "kind mismatch".into(),
            },
            PlaybookSkipReason {
                entity_id: None,
                short_ref: None,
                value: Some("c".into()),
                reason: "above marking ceiling".into(),
            },
        ];
        let actual = group_skip_reasons(&skipped);
        assert_eq!(
            actual,
            vec![
                ("above marking ceiling".into(), 1),
                ("kind mismatch".into(), 2),
            ]
        );
    }
}
