//! Workspace-wide operations portfolio aggregation (Mission Control).
//!
//! Pure view types for multi-case KPI rollups. Aggregation lives in
//! [`crate::query::operations_overview_view`]. No SQLite and no network I/O here.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Timestamp;
use super::marking::Marking;

/// Default number of cross-case audit stream rows returned by Mission Control.
pub const DEFAULT_RECENT_ACTIVITY_LIMIT: usize = 25;

/// Maximum recent-activity rows a caller may request.
pub const MAX_RECENT_ACTIVITY_LIMIT: usize = 100;

/// Workspace-wide Mission Control overview under an optional TLP ceiling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationsOverviewView {
    /// Ceiling applied for this response (`None` = no ceiling / full visibility).
    pub ceiling: Option<Marking>,
    pub kpis: OperationsKpis,
    pub audit_chain_health: AuditChainHealth,
    pub cases: Vec<CaseOperationalSummary>,
    pub recent_activity: Vec<RecentAuditActivityItem>,
}

/// Aggregated counts across visible cases (post-ceiling isolation + redaction).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationsKpis {
    pub visible_case_count: usize,
    pub excluded_case_count: usize,
    pub total_entities: usize,
    pub total_relationships: usize,
    pub total_pending_proposals: usize,
    pub total_open_conflicts: usize,
    pub total_triggered_watches: usize,
    pub total_schema_violations: usize,
    pub verified_audit_chain_count: usize,
}

/// Custody hash-chain integrity across the visible portfolio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditChainHealth {
    pub verified_case_count: usize,
    pub broken_case_count: usize,
    pub total_audit_entries: usize,
}

/// Per-case operational card for the Mission Control portfolio grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseOperationalSummary {
    pub investigation_id: Uuid,
    pub name: String,
    pub description: String,
    pub marking: Marking,
    pub updated_at: Timestamp,
    pub entity_count: usize,
    pub relationship_count: usize,
    pub evidence_count: usize,
    pub finding_count: usize,
    pub pending_proposal_count: usize,
    pub open_conflict_count: usize,
    pub active_watch_count: usize,
    pub triggered_watch_count: usize,
    pub schema_has_custom: bool,
    pub schema_violation_count: usize,
    pub active_merge_count: usize,
    pub audit_entry_count: usize,
    pub audit_chain_valid: bool,
    pub latest_activity_at: Option<Timestamp>,
}

/// One row in the cross-case custody & activity stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentAuditActivityItem {
    pub investigation_id: Uuid,
    pub investigation_name: String,
    pub investigation_marking: Marking,
    pub action: String,
    pub actor: String,
    pub timestamp: Timestamp,
    pub summary: String,
    pub audit_seq: i64,
}
