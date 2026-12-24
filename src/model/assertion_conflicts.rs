//! Property Assertions & Conflict Resolution Studio.
//!
//! Pure view assembly and resolution planning: no SQLite, no network I/O.
//! Callers load [`InvestigationData`]. This module applies the marking ceiling
//! **first**, then optional bi-temporal [`snapshot_as_of`] / `known_at` filtering,
//! and computes every conflict group, KPI, and `q` match strictly on
//! post-redaction visible records so hidden assertions can never leak as an
//! existence oracle.
//!
//! Recommended winners are advisory only and are never auto-applied. Resolution
//! planning never deletes or rewrites original `COL` / `EXT` / `AI` assertions
//! and never relabels `AI` as `COL`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{AdmiraltyRating, credibility_rank, reliability_rank};
use super::assertion::PropertyAssertion;
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for `limit`.
pub const MIN_ASSERTION_CONFLICT_LIMIT: usize = 1;

/// Inclusive upper bound for `limit`.
pub const MAX_ASSERTION_CONFLICT_LIMIT: usize = 500;

/// Default conflict-group budget when `limit` is omitted.
pub const DEFAULT_ASSERTION_CONFLICT_LIMIT: usize = 200;

/// Maximum length of the post-redaction `q` search string.
pub const MAX_ASSERTION_CONFLICT_QUERY_LEN: usize = 200;

/// Maximum JSON payload accepted by conflict resolution (32 KiB).
pub const MAX_ASSERTION_CONFLICT_PAYLOAD_BYTES: usize = 32 * 1024;

/// Maximum trimmed analyst rationale length.
pub const MAX_ASSERTION_CONFLICT_RATIONALE_LEN: usize = 1000;

/// Maximum attribute key length accepted by resolution.
pub const MAX_ASSERTION_CONFLICT_KEY_LEN: usize = 128;

const GENERIC_INVESTIGATION_NOT_FOUND: &str = "investigation not found";
const GENERIC_ENTITY_NOT_FOUND: &str = "entity does not exist in this investigation";
const GENERIC_ASSERTION_NOT_FOUND: &str = "assertion does not exist in this investigation";
const TOP_CONFLICTING_KEYS: usize = 8;

/// Unvalidated query parameters for `GET …/assertions/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AssertionConflictStudioRequest {
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub conflict_kind: Option<String>,
    #[serde(default)]
    pub entity_kind: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub include_resolved: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
}

/// Validated assertion-conflict studio specification.
#[derive(Clone, Debug, PartialEq)]
pub struct AssertionConflictStudioSpec {
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub severities: Vec<AssertionConflictSeverity>,
    pub conflict_kinds: Vec<AssertionConflictKind>,
    pub entity_kinds: Vec<String>,
    pub keys: Vec<String>,
    pub provenances: Vec<AssertionConflictProvenance>,
    pub q: Option<String>,
    pub include_resolved: bool,
    pub limit: usize,
    pub marking_ceiling: Option<Marking>,
}

impl Default for AssertionConflictStudioSpec {
    fn default() -> Self {
        Self {
            as_of: None,
            known_at: None,
            severities: Vec::new(),
            conflict_kinds: Vec::new(),
            entity_kinds: Vec::new(),
            keys: Vec::new(),
            provenances: Vec::new(),
            q: None,
            include_resolved: false,
            limit: DEFAULT_ASSERTION_CONFLICT_LIMIT,
            marking_ceiling: None,
        }
    }
}

/// Studio and resolution errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssertionConflictError {
    BadRequest(String),
    NotFound(String),
}

impl AssertionConflictError {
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

impl std::fmt::Display for AssertionConflictError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AssertionConflictError {}

/// Deterministic conflict severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionConflictSeverity {
    High,
    Medium,
    Low,
}

impl AssertionConflictSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::High => 0,
            Self::Medium => 1,
            Self::Low => 2,
        }
    }
}

/// Provenance-mix classification for one `(entity_id, attribute_key)` group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionConflictKind {
    AiVsCollected,
    MultiCollected,
    AnalystVsCollected,
    MultiAi,
    Mixed,
}

impl AssertionConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AiVsCollected => "ai_vs_collected",
            Self::MultiCollected => "multi_collected",
            Self::AnalystVsCollected => "analyst_vs_collected",
            Self::MultiAi => "multi_ai",
            Self::Mixed => "mixed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "ai_vs_collected" => Some(Self::AiVsCollected),
            "multi_collected" => Some(Self::MultiCollected),
            "analyst_vs_collected" => Some(Self::AnalystVsCollected),
            "multi_ai" => Some(Self::MultiAi),
            "mixed" => Some(Self::Mixed),
            _ => None,
        }
    }
}

/// Provenance facet accepted by the studio filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionConflictProvenance {
    Collected,
    Extracted,
    Analyst,
    Ai,
}

impl AssertionConflictProvenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collected => "collected",
            Self::Extracted => "extracted",
            Self::Analyst => "analyst",
            Self::Ai => "ai",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Collected => "COL",
            Self::Extracted => "EXT",
            Self::Analyst => "ANL",
            Self::Ai => "AI",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "collected" | "col" | "collector" => Some(Self::Collected),
            "extracted" | "external" | "ext" => Some(Self::Extracted),
            "analyst" | "analytical" | "anl" => Some(Self::Analyst),
            "ai" | "agent" => Some(Self::Ai),
            _ => None,
        }
    }

    fn from_provenance(provenance: Provenance) -> Self {
        match provenance {
            Provenance::Collected => Self::Collected,
            Provenance::External => Self::Extracted,
            Provenance::Analyst | Provenance::Analytical => Self::Analyst,
            Provenance::Agent => Self::Ai,
        }
    }
}

/// Count of visible assertions or conflicts for one provenance badge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssertionConflictProvenanceCount {
    pub provenance: String,
    pub badge: String,
    pub count: usize,
}

/// Count of visible assertions for one NATO Admiralty grade.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssertionConflictNatoCount {
    pub grade: String,
    pub count: usize,
}

/// Count of conflict groups for one attribute key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssertionConflictKeyCount {
    pub key: String,
    pub count: usize,
}

/// Investigation KPIs computed after redaction and before facet / `q` filters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictSummary {
    pub total_assertions: usize,
    pub active_conflicts: usize,
    pub high_severity_conflicts: usize,
    pub ai_vs_collected_conflicts: usize,
    pub affected_entities: usize,
    pub resolved_conflicts: usize,
    pub top_conflicting_keys: Vec<AssertionConflictKeyCount>,
    pub by_provenance: Vec<AssertionConflictProvenanceCount>,
    pub by_nato: Vec<AssertionConflictNatoCount>,
}

/// Advisory-only recommended winner. Never auto-applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictRecommendedWinner {
    pub assertion_id: Uuid,
    pub value: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub advisory: bool,
    pub reason: String,
}

/// One candidate assertion inside a conflict group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictCandidate {
    pub assertion_id: Uuid,
    pub entity_id: Uuid,
    pub key: String,
    pub value: String,
    pub normalized_value: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub nato_grade: Option<String>,
    pub evidence_count: usize,
    pub source_id: Option<Uuid>,
    pub asserted_by: String,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
    pub recorded_at: Timestamp,
    pub active: bool,
}

/// One `(entity_id, attribute_key)` conflict group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictGroup {
    pub group_id: String,
    pub entity_id: Uuid,
    pub entity_kind: String,
    pub entity_label: String,
    pub key: String,
    pub conflict_kind: String,
    pub severity: String,
    pub resolved: bool,
    pub distinct_value_count: usize,
    pub recommended_winner: AssertionConflictRecommendedWinner,
    pub candidates: Vec<AssertionConflictCandidate>,
}

/// Full read-only assertion-conflict studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictStudioView {
    pub investigation_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub include_resolved: bool,
    pub total_visible_assertions: usize,
    pub filtered_count: usize,
    pub truncated: bool,
    pub summary: AssertionConflictSummary,
    pub conflicts: Vec<AssertionConflictGroup>,
    pub recommended_winner_advisory_only: bool,
    pub never_auto_applied: bool,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// HTTP-facing conflict resolution request. `dry_run` is mandatory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictResolveRequest {
    pub dry_run: bool,
    pub operation: AssertionConflictResolveOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<String>,
}

/// Tagged human-reviewed resolution operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssertionConflictResolveOperation {
    ConfirmWinner {
        entity_id: String,
        key: String,
        winning_assertion_id: String,
        supersede_competing: bool,
        rationale: String,
    },
    RetireAssertion {
        entity_id: String,
        assertion_id: String,
        rationale: String,
    },
}

/// Validated resolution specification.
#[derive(Clone, Debug, PartialEq)]
pub struct AssertionConflictResolveSpec {
    pub dry_run: bool,
    pub operation: ValidatedAssertionConflictOperation,
    pub marking_ceiling: Option<Marking>,
}

/// Validated operation after UUID / rationale checks.
#[derive(Clone, Debug, PartialEq)]
pub enum ValidatedAssertionConflictOperation {
    ConfirmWinner {
        entity_id: Uuid,
        key: String,
        winning_assertion_id: Uuid,
        supersede_competing: bool,
        rationale: String,
    },
    RetireAssertion {
        entity_id: Uuid,
        assertion_id: Uuid,
        rationale: String,
    },
}

/// Planned mutation applied only when `dry_run` is false.
#[derive(Clone, Debug, PartialEq)]
pub struct AssertionConflictPlan {
    pub view: AssertionConflictResolveView,
    pub insert_analyst_assertion: Option<PlannedAnalystAssertion>,
    pub close_assertion_ids: Vec<Uuid>,
    pub project_key: Option<String>,
    pub project_value: Option<String>,
    pub entity_id: Uuid,
}

/// Analyst-verified assertion inserted by `confirm_winner`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedAnalystAssertion {
    pub entity_id: Uuid,
    pub key: String,
    pub value: String,
    pub rationale: String,
    pub confidence: Confidence,
    pub admiralty: Option<AdmiraltyRating>,
}

/// Dry-run or applied resolution preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertionConflictResolveView {
    pub investigation_id: Uuid,
    pub dry_run: bool,
    pub applied: bool,
    pub operation: String,
    pub rationale: String,
    pub entity_id: Uuid,
    pub key: Option<String>,
    pub winning_assertion_id: Option<Uuid>,
    pub retired_assertion_id: Option<Uuid>,
    pub inserted_analyst_assertion: Option<AssertionConflictCandidate>,
    pub superseded_assertion_ids: Vec<Uuid>,
    pub preserved_original_assertion_ids: Vec<Uuid>,
    pub projected_value: Option<String>,
    pub audit_event_id: Option<String>,
    pub marking_ceiling: Option<Marking>,
    pub original_assertions_preserved: bool,
    pub ai_never_relabelled_collected: bool,
    pub recommended_winner_advisory_only: bool,
    pub tlp_enforced: bool,
}

/// Enforces the 32 KiB JSON body cap.
pub fn enforce_assertion_conflict_payload_cap(len: usize) -> Result<(), AssertionConflictError> {
    if len > MAX_ASSERTION_CONFLICT_PAYLOAD_BYTES {
        return Err(AssertionConflictError::bad_request(format!(
            "assertion conflict payload exceeds {MAX_ASSERTION_CONFLICT_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates studio query parameters after timestamps have been parsed.
pub fn validate_assertion_conflict_studio_spec(
    request: &AssertionConflictStudioRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<AssertionConflictStudioSpec, AssertionConflictError> {
    let severities = parse_csv_filter(request.severity.as_deref(), "severity", |value| {
        AssertionConflictSeverity::parse(value)
    })?;
    let conflict_kinds = parse_csv_filter(
        request.conflict_kind.as_deref(),
        "conflict_kind",
        AssertionConflictKind::parse,
    )?;
    let entity_kinds = parse_plain_csv(request.entity_kind.as_deref());
    let keys = parse_plain_csv(request.key.as_deref());
    let provenances = parse_csv_filter(
        request.provenance.as_deref(),
        "provenance",
        AssertionConflictProvenance::parse,
    )?;
    let q = parse_query_filter(request.q.as_deref())?;
    let include_resolved = parse_bool_filter(request.include_resolved.as_deref())?;
    let limit = parse_limit(request.limit.as_deref())?;
    let marking_ceiling = parse_optional_ceiling(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
    )?;
    Ok(AssertionConflictStudioSpec {
        as_of,
        known_at,
        severities,
        conflict_kinds,
        entity_kinds,
        keys,
        provenances,
        q,
        include_resolved,
        limit,
        marking_ceiling,
    })
}

/// Validates a resolution request. `dry_run` must be present in JSON.
pub fn validate_assertion_conflict_resolve_request(
    request: &AssertionConflictResolveRequest,
) -> Result<AssertionConflictResolveSpec, AssertionConflictError> {
    let marking_ceiling = parse_optional_ceiling(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
    )?;
    let operation = match &request.operation {
        AssertionConflictResolveOperation::ConfirmWinner {
            entity_id,
            key,
            winning_assertion_id,
            supersede_competing,
            rationale,
        } => ValidatedAssertionConflictOperation::ConfirmWinner {
            entity_id: parse_uuid(entity_id, GENERIC_ENTITY_NOT_FOUND)?,
            key: parse_key(key)?,
            winning_assertion_id: parse_uuid(winning_assertion_id, GENERIC_ASSERTION_NOT_FOUND)?,
            supersede_competing: *supersede_competing,
            rationale: parse_rationale(rationale)?,
        },
        AssertionConflictResolveOperation::RetireAssertion {
            entity_id,
            assertion_id,
            rationale,
        } => ValidatedAssertionConflictOperation::RetireAssertion {
            entity_id: parse_uuid(entity_id, GENERIC_ENTITY_NOT_FOUND)?,
            assertion_id: parse_uuid(assertion_id, GENERIC_ASSERTION_NOT_FOUND)?,
            rationale: parse_rationale(rationale)?,
        },
    };
    Ok(AssertionConflictResolveSpec {
        dry_run: request.dry_run,
        operation,
        marking_ceiling,
    })
}

/// Builds the read-only assertion-conflict studio view.
pub fn build_assertion_conflict_studio(
    data: &InvestigationData,
    spec: &AssertionConflictStudioSpec,
    reference_time: DateTime<Utc>,
) -> Result<AssertionConflictStudioView, AssertionConflictError> {
    if !(MIN_ASSERTION_CONFLICT_LIMIT..=MAX_ASSERTION_CONFLICT_LIMIT).contains(&spec.limit) {
        return Err(AssertionConflictError::bad_request(format!(
            "limit must be in {MIN_ASSERTION_CONFLICT_LIMIT}..={MAX_ASSERTION_CONFLICT_LIMIT}"
        )));
    }
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(AssertionConflictError::not_found(
            GENERIC_INVESTIGATION_NOT_FOUND,
        ));
    }
    let redacted = redact_visible(data, spec.marking_ceiling);
    let visible = apply_temporal(&redacted, spec, reference_time);
    let groups = assemble_groups(&redacted, &visible, spec.include_resolved, reference_time);
    let summary = build_summary(&visible, &groups);
    let mut filtered = filter_groups(groups, spec);
    sort_groups(&mut filtered);
    let filtered_count = filtered.len();
    let truncated = filtered_count > spec.limit;
    filtered.truncate(spec.limit);
    Ok(AssertionConflictStudioView {
        investigation_id: data.investigation.id,
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        include_resolved: spec.include_resolved,
        total_visible_assertions: visible.property_assertions.len(),
        filtered_count,
        truncated,
        summary,
        conflicts: filtered,
        recommended_winner_advisory_only: true,
        never_auto_applied: true,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Plans a human-reviewed resolution without writing.
pub fn plan_assertion_conflict_resolve(
    data: &InvestigationData,
    spec: &AssertionConflictResolveSpec,
    reference_time: DateTime<Utc>,
) -> Result<AssertionConflictPlan, AssertionConflictError> {
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(AssertionConflictError::not_found(
            GENERIC_INVESTIGATION_NOT_FOUND,
        ));
    }
    let visible = redact_visible(data, spec.marking_ceiling);
    match &spec.operation {
        ValidatedAssertionConflictOperation::ConfirmWinner { .. } => {
            plan_confirm_winner(data.investigation.id, &visible, spec, reference_time)
        }
        ValidatedAssertionConflictOperation::RetireAssertion { .. } => {
            plan_retire_assertion(data.investigation.id, &visible, spec, reference_time)
        }
    }
}

/// Marks a dry-run preview as applied after the audit row is written.
pub fn mark_assertion_conflict_applied(
    mut view: AssertionConflictResolveView,
    audit_event_id: Uuid,
    inserted: Option<AssertionConflictCandidate>,
) -> AssertionConflictResolveView {
    view.dry_run = false;
    view.applied = true;
    view.audit_event_id = Some(audit_event_id.to_string());
    if let Some(candidate) = inserted {
        view.inserted_analyst_assertion = Some(candidate);
    }
    view
}

/// Serializes a studio payload to JSON for leak tests. Never panics.
pub fn assertion_conflict_studio_json_for_leak_check(view: &AssertionConflictStudioView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

/// Normalizes an assertion value for distinct-value comparison.
pub fn normalize_assertion_value(value: &str) -> String {
    value.trim().to_lowercase()
}

fn plan_confirm_winner(
    investigation_id: Uuid,
    visible: &InvestigationData,
    spec: &AssertionConflictResolveSpec,
    reference_time: DateTime<Utc>,
) -> Result<AssertionConflictPlan, AssertionConflictError> {
    let ValidatedAssertionConflictOperation::ConfirmWinner {
        entity_id,
        key,
        winning_assertion_id,
        supersede_competing,
        rationale,
    } = &spec.operation
    else {
        return Err(AssertionConflictError::bad_request(
            "confirm_winner operation required",
        ));
    };
    let entity = visible_entity(visible, *entity_id)?;
    let winner = visible_assertion(visible, *winning_assertion_id)?;
    if winner.entity_id != entity.id || winner.key != key.as_str() {
        return Err(AssertionConflictError::not_found(
            GENERIC_ASSERTION_NOT_FOUND,
        ));
    }
    let group = active_assertions_for_key(visible, entity.id, key, reference_time);
    if group.is_empty() || !group.iter().any(|assertion| assertion.id == winner.id) {
        return Err(AssertionConflictError::not_found(
            GENERIC_ASSERTION_NOT_FOUND,
        ));
    }
    let winner_norm = normalize_assertion_value(&winner.value);
    let mut competing: Vec<&PropertyAssertion> = group
        .iter()
        .copied()
        .filter(|assertion| {
            assertion.id != winner.id && normalize_assertion_value(&assertion.value) != winner_norm
        })
        .collect();
    competing.sort_by_key(|assertion| assertion.id);
    let close_ids: Vec<Uuid> = if *supersede_competing {
        competing.iter().map(|assertion| assertion.id).collect()
    } else {
        Vec::new()
    };
    let preserved: Vec<Uuid> = group.iter().map(|assertion| assertion.id).collect();
    let planned = PlannedAnalystAssertion {
        entity_id: entity.id,
        key: key.to_string(),
        value: winner.value.clone(),
        rationale: rationale.to_string(),
        confidence: Confidence::Confirmed,
        admiralty: winner.admiralty,
    };
    let preview_candidate = preview_analyst_candidate(&planned, reference_time);
    let view = AssertionConflictResolveView {
        investigation_id,
        dry_run: spec.dry_run,
        applied: false,
        operation: "confirm_winner".into(),
        rationale: rationale.to_string(),
        entity_id: entity.id,
        key: Some(key.to_string()),
        winning_assertion_id: Some(winner.id),
        retired_assertion_id: None,
        inserted_analyst_assertion: Some(preview_candidate),
        superseded_assertion_ids: close_ids.clone(),
        preserved_original_assertion_ids: preserved,
        projected_value: Some(winner.value.clone()),
        audit_event_id: None,
        marking_ceiling: spec.marking_ceiling,
        original_assertions_preserved: true,
        ai_never_relabelled_collected: true,
        recommended_winner_advisory_only: true,
        tlp_enforced: true,
    };
    Ok(AssertionConflictPlan {
        view,
        insert_analyst_assertion: Some(planned),
        close_assertion_ids: close_ids,
        project_key: Some(key.to_string()),
        project_value: Some(winner.value.clone()),
        entity_id: entity.id,
    })
}

fn plan_retire_assertion(
    investigation_id: Uuid,
    visible: &InvestigationData,
    spec: &AssertionConflictResolveSpec,
    reference_time: DateTime<Utc>,
) -> Result<AssertionConflictPlan, AssertionConflictError> {
    let ValidatedAssertionConflictOperation::RetireAssertion {
        entity_id,
        assertion_id,
        rationale,
    } = &spec.operation
    else {
        return Err(AssertionConflictError::bad_request(
            "retire_assertion operation required",
        ));
    };
    let entity = visible_entity(visible, *entity_id)?;
    let assertion = visible_assertion(visible, *assertion_id)?;
    if assertion.entity_id != entity.id {
        return Err(AssertionConflictError::not_found(
            GENERIC_ASSERTION_NOT_FOUND,
        ));
    }
    if !assertion_is_active(assertion, reference_time, None) {
        return Err(AssertionConflictError::bad_request(
            "assertion is already retired",
        ));
    }
    let remaining = remaining_projected_value(visible, entity.id, &assertion.key, assertion.id);
    let view = AssertionConflictResolveView {
        investigation_id,
        dry_run: spec.dry_run,
        applied: false,
        operation: "retire_assertion".into(),
        rationale: rationale.to_string(),
        entity_id: entity.id,
        key: Some(assertion.key.clone()),
        winning_assertion_id: None,
        retired_assertion_id: Some(assertion.id),
        inserted_analyst_assertion: None,
        superseded_assertion_ids: vec![assertion.id],
        preserved_original_assertion_ids: vec![assertion.id],
        projected_value: remaining.clone(),
        audit_event_id: None,
        marking_ceiling: spec.marking_ceiling,
        original_assertions_preserved: true,
        ai_never_relabelled_collected: true,
        recommended_winner_advisory_only: true,
        tlp_enforced: true,
    };
    Ok(AssertionConflictPlan {
        view,
        insert_analyst_assertion: None,
        close_assertion_ids: vec![assertion.id],
        project_key: Some(assertion.key.clone()),
        project_value: remaining,
        entity_id: entity.id,
    })
}

fn remaining_projected_value(
    data: &InvestigationData,
    entity_id: Uuid,
    key: &str,
    retired_id: Uuid,
) -> Option<String> {
    let mut remaining: Vec<&PropertyAssertion> = data
        .property_assertions
        .iter()
        .filter(|assertion| {
            assertion.entity_id == entity_id
                && assertion.key == key
                && assertion.id != retired_id
                && assertion.is_active()
                && assertion.valid_to.is_none()
        })
        .collect();
    remaining.sort_by(|left, right| {
        right
            .asserted_at
            .cmp(&left.asserted_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    remaining.first().map(|assertion| assertion.value.clone())
}

fn preview_analyst_candidate(
    planned: &PlannedAnalystAssertion,
    recorded_at: Timestamp,
) -> AssertionConflictCandidate {
    AssertionConflictCandidate {
        assertion_id: Uuid::nil(),
        entity_id: planned.entity_id,
        key: planned.key.clone(),
        value: planned.value.clone(),
        normalized_value: normalize_assertion_value(&planned.value),
        provenance: "analyst".into(),
        provenance_badge: "ANL".into(),
        confidence: planned.confidence.as_str().into(),
        nato_grade: planned.admiralty.map(|rating| rating.as_str().to_string()),
        evidence_count: 0,
        source_id: None,
        asserted_by: planned.rationale.clone(),
        valid_from: Some(recorded_at),
        valid_to: None,
        recorded_at,
        active: true,
    }
}

fn redact_visible(data: &InvestigationData, ceiling: Option<Marking>) -> InvestigationData {
    match ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    }
}

fn apply_temporal(
    redacted: &InvestigationData,
    spec: &AssertionConflictStudioSpec,
    reference_time: DateTime<Utc>,
) -> InvestigationData {
    let valid_at = spec.as_of.unwrap_or(reference_time);
    let mut snapshot = snapshot_as_of(redacted, TemporalQuery::new(valid_at, spec.known_at));
    snapshot
        .property_assertions
        .retain(|assertion| assertion_is_active(assertion, valid_at, spec.known_at));
    if let Some(ceiling) = spec.known_at {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    snapshot
}

fn retain_records_known_at(data: &mut InvestigationData, ceiling: Timestamp) {
    data.sources.retain(|source| source.retrieved_at <= ceiling);
    data.entities.retain(|entity| entity.created_at <= ceiling);
    let kept_entities: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    data.property_assertions
        .retain(|assertion| kept_entities.contains(&assertion.entity_id));
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
}

fn assemble_groups(
    redacted: &InvestigationData,
    visible: &InvestigationData,
    include_resolved: bool,
    reference_time: DateTime<Utc>,
) -> Vec<AssertionConflictGroup> {
    let entities: HashMap<Uuid, &Entity> = visible
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut active_by_group: BTreeMap<(Uuid, String), Vec<&PropertyAssertion>> = BTreeMap::new();
    for assertion in &visible.property_assertions {
        if !entities.contains_key(&assertion.entity_id) {
            continue;
        }
        active_by_group
            .entry((assertion.entity_id, assertion.key.clone()))
            .or_default()
            .push(assertion);
    }
    let mut history_by_group: BTreeMap<(Uuid, String), Vec<&PropertyAssertion>> = BTreeMap::new();
    if include_resolved {
        let visible_entities: HashSet<Uuid> =
            visible.entities.iter().map(|entity| entity.id).collect();
        for assertion in &redacted.property_assertions {
            if !visible_entities.contains(&assertion.entity_id) {
                continue;
            }
            history_by_group
                .entry((assertion.entity_id, assertion.key.clone()))
                .or_default()
                .push(assertion);
        }
    }
    let mut groups = Vec::new();
    let mut seen: BTreeSet<(Uuid, String)> = BTreeSet::new();
    for ((entity_id, key), assertions) in &active_by_group {
        seen.insert((*entity_id, key.clone()));
        if let Some(group) = build_group(
            visible,
            &entities,
            *entity_id,
            key,
            assertions,
            false,
            reference_time,
        ) {
            groups.push(group);
        }
    }
    if include_resolved {
        for ((entity_id, key), assertions) in &history_by_group {
            if seen.contains(&(*entity_id, key.clone()))
                && distinct_normalized_count(
                    active_by_group
                        .get(&(*entity_id, key.clone()))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                ) >= 2
            {
                continue;
            }
            if distinct_normalized_count(assertions) < 2 {
                continue;
            }
            if let Some(mut group) = build_group(
                redacted,
                &entities,
                *entity_id,
                key,
                assertions,
                true,
                reference_time,
            ) {
                group.resolved = true;
                groups.push(group);
            }
        }
    }
    groups
}

fn build_group(
    data: &InvestigationData,
    entities: &HashMap<Uuid, &Entity>,
    entity_id: Uuid,
    key: &str,
    assertions: &[&PropertyAssertion],
    resolved: bool,
    reference_time: DateTime<Utc>,
) -> Option<AssertionConflictGroup> {
    let entity = entities.get(&entity_id)?;
    let distinct = distinct_normalized_count(assertions);
    if !resolved && distinct < 2 {
        return None;
    }
    if resolved && distinct < 2 {
        return None;
    }
    let mut candidates: Vec<AssertionConflictCandidate> = assertions
        .iter()
        .map(|assertion| candidate_from(data, assertion, reference_time))
        .collect();
    sort_candidates(&mut candidates);
    let conflict_kind = classify_conflict_kind(assertions);
    let severity = classify_severity(conflict_kind, assertions);
    let recommended_winner = recommend_winner(&candidates)?;
    Some(AssertionConflictGroup {
        group_id: format!("{entity_id}:{key}"),
        entity_id,
        entity_kind: entity.kind.as_str().to_string(),
        entity_label: entity.display_name().to_string(),
        key: key.to_string(),
        conflict_kind: conflict_kind.as_str().to_string(),
        severity: severity.as_str().to_string(),
        resolved,
        distinct_value_count: distinct,
        recommended_winner,
        candidates,
    })
}

fn candidate_from(
    data: &InvestigationData,
    assertion: &PropertyAssertion,
    reference_time: DateTime<Utc>,
) -> AssertionConflictCandidate {
    let provenance = AssertionConflictProvenance::from_provenance(assertion.provenance);
    AssertionConflictCandidate {
        assertion_id: assertion.id,
        entity_id: assertion.entity_id,
        key: assertion.key.clone(),
        value: assertion.value.clone(),
        normalized_value: normalize_assertion_value(&assertion.value),
        provenance: provenance.as_str().to_string(),
        provenance_badge: provenance.badge().to_string(),
        confidence: assertion.confidence.as_str().to_string(),
        nato_grade: assertion
            .admiralty
            .map(|rating| rating.as_str().to_string()),
        evidence_count: evidence_count(data, assertion),
        source_id: assertion.source_id,
        asserted_by: assertion.asserted_by.clone(),
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
        recorded_at: assertion.asserted_at,
        active: assertion_is_active(assertion, reference_time, None),
    }
}

fn evidence_count(data: &InvestigationData, assertion: &PropertyAssertion) -> usize {
    let mut count = 0usize;
    if assertion.source_id.is_some() {
        count += 1;
    }
    if let Some(entity) = data
        .entities
        .iter()
        .find(|entity| entity.id == assertion.entity_id)
    {
        count += entity.source_ids.len();
    }
    count += data
        .findings
        .iter()
        .filter(|finding| {
            assertion
                .source_id
                .is_some_and(|source_id| finding.source_ids.contains(&source_id))
        })
        .count();
    count
}

fn classify_conflict_kind(assertions: &[&PropertyAssertion]) -> AssertionConflictKind {
    let mut has_collected = false;
    let mut has_analyst = false;
    let mut has_ai = false;
    let mut collected_values: BTreeSet<String> = BTreeSet::new();
    let mut ai_values: BTreeSet<String> = BTreeSet::new();
    for assertion in assertions {
        let normalized = normalize_assertion_value(&assertion.value);
        match AssertionConflictProvenance::from_provenance(assertion.provenance) {
            AssertionConflictProvenance::Collected | AssertionConflictProvenance::Extracted => {
                has_collected = true;
                collected_values.insert(normalized);
            }
            AssertionConflictProvenance::Analyst => has_analyst = true,
            AssertionConflictProvenance::Ai => {
                has_ai = true;
                ai_values.insert(normalized);
            }
        }
    }
    if has_ai && has_collected && !has_analyst {
        return AssertionConflictKind::AiVsCollected;
    }
    if has_analyst && has_collected && !has_ai {
        return AssertionConflictKind::AnalystVsCollected;
    }
    if has_collected && !has_analyst && !has_ai && collected_values.len() >= 2 {
        return AssertionConflictKind::MultiCollected;
    }
    if has_ai && !has_collected && !has_analyst && ai_values.len() >= 2 {
        return AssertionConflictKind::MultiAi;
    }
    AssertionConflictKind::Mixed
}

fn classify_severity(
    kind: AssertionConflictKind,
    assertions: &[&PropertyAssertion],
) -> AssertionConflictSeverity {
    match kind {
        AssertionConflictKind::AiVsCollected => AssertionConflictSeverity::High,
        AssertionConflictKind::Mixed => {
            let has_ai = assertions.iter().any(|assertion| {
                matches!(
                    AssertionConflictProvenance::from_provenance(assertion.provenance),
                    AssertionConflictProvenance::Ai
                )
            });
            let has_collected = assertions.iter().any(|assertion| {
                matches!(
                    AssertionConflictProvenance::from_provenance(assertion.provenance),
                    AssertionConflictProvenance::Collected | AssertionConflictProvenance::Extracted
                )
            });
            if has_ai && has_collected {
                AssertionConflictSeverity::High
            } else {
                AssertionConflictSeverity::Medium
            }
        }
        AssertionConflictKind::AnalystVsCollected | AssertionConflictKind::MultiCollected => {
            AssertionConflictSeverity::Medium
        }
        AssertionConflictKind::MultiAi => AssertionConflictSeverity::Low,
    }
}

fn recommend_winner(
    candidates: &[AssertionConflictCandidate],
) -> Option<AssertionConflictRecommendedWinner> {
    let mut ranked = candidates.to_vec();
    ranked.sort_by(|left, right| compare_winner_rank(right, left));
    let winner = ranked.first()?;
    Some(AssertionConflictRecommendedWinner {
        assertion_id: winner.assertion_id,
        value: winner.value.clone(),
        provenance: winner.provenance.clone(),
        provenance_badge: winner.provenance_badge.clone(),
        advisory: true,
        reason: format!(
            "Advisory only: rank by provenance {}, NATO {}, confidence {}, evidence {}, recorded_at. Never auto-applied.",
            winner.provenance_badge,
            winner.nato_grade.as_deref().unwrap_or("ungraded"),
            winner.confidence,
            winner.evidence_count
        ),
    })
}

fn compare_winner_rank(
    left: &AssertionConflictCandidate,
    right: &AssertionConflictCandidate,
) -> std::cmp::Ordering {
    provenance_rank(&left.provenance)
        .cmp(&provenance_rank(&right.provenance))
        .then_with(|| {
            nato_score(left.nato_grade.as_deref()).cmp(&nato_score(right.nato_grade.as_deref()))
        })
        .then_with(|| confidence_rank(&left.confidence).cmp(&confidence_rank(&right.confidence)))
        .then_with(|| left.evidence_count.cmp(&right.evidence_count))
        .then_with(|| left.recorded_at.cmp(&right.recorded_at))
        .then_with(|| right.assertion_id.cmp(&left.assertion_id))
}

fn provenance_rank(provenance: &str) -> u8 {
    match provenance {
        "analyst" => 4,
        "collected" => 3,
        "extracted" => 2,
        "ai" => 1,
        _ => 0,
    }
}

fn nato_score(grade: Option<&str>) -> u8 {
    let Some(grade) = grade else {
        return 0;
    };
    let Ok(rating) = AdmiraltyRating::parse(grade) else {
        return 0;
    };
    reliability_rank(rating.reliability) + credibility_rank(rating.credibility)
}

fn confidence_rank(confidence: &str) -> u8 {
    match confidence {
        "confirmed" => 4,
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

fn build_summary(
    visible: &InvestigationData,
    groups: &[AssertionConflictGroup],
) -> AssertionConflictSummary {
    let active: Vec<&AssertionConflictGroup> =
        groups.iter().filter(|group| !group.resolved).collect();
    let mut key_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut affected: BTreeSet<Uuid> = BTreeSet::new();
    for group in &active {
        *key_counts.entry(group.key.clone()).or_default() += 1;
        affected.insert(group.entity_id);
    }
    let mut top_conflicting_keys: Vec<AssertionConflictKeyCount> = key_counts
        .into_iter()
        .map(|(key, count)| AssertionConflictKeyCount { key, count })
        .collect();
    top_conflicting_keys.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.key.cmp(&right.key))
    });
    top_conflicting_keys.truncate(TOP_CONFLICTING_KEYS);
    AssertionConflictSummary {
        total_assertions: visible.property_assertions.len(),
        active_conflicts: active.len(),
        high_severity_conflicts: active
            .iter()
            .filter(|group| group.severity == "high")
            .count(),
        ai_vs_collected_conflicts: active
            .iter()
            .filter(|group| group.conflict_kind == "ai_vs_collected")
            .count(),
        affected_entities: affected.len(),
        resolved_conflicts: groups.iter().filter(|group| group.resolved).count(),
        top_conflicting_keys,
        by_provenance: provenance_breakdown(&visible.property_assertions),
        by_nato: nato_breakdown(&visible.property_assertions),
    }
}

fn provenance_breakdown(assertions: &[PropertyAssertion]) -> Vec<AssertionConflictProvenanceCount> {
    let mut counts: BTreeMap<AssertionConflictProvenance, usize> = BTreeMap::new();
    for assertion in assertions {
        *counts
            .entry(AssertionConflictProvenance::from_provenance(
                assertion.provenance,
            ))
            .or_default() += 1;
    }
    [
        AssertionConflictProvenance::Collected,
        AssertionConflictProvenance::Extracted,
        AssertionConflictProvenance::Analyst,
        AssertionConflictProvenance::Ai,
    ]
    .into_iter()
    .map(|provenance| AssertionConflictProvenanceCount {
        provenance: provenance.as_str().to_string(),
        badge: provenance.badge().to_string(),
        count: counts.get(&provenance).copied().unwrap_or(0),
    })
    .collect()
}

fn nato_breakdown(assertions: &[PropertyAssertion]) -> Vec<AssertionConflictNatoCount> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for assertion in assertions {
        let grade = assertion
            .admiralty
            .map(|rating| rating.as_str().to_string())
            .unwrap_or_else(|| "ungraded".into());
        *counts.entry(grade).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(grade, count)| AssertionConflictNatoCount { grade, count })
        .collect()
}

fn filter_groups(
    groups: Vec<AssertionConflictGroup>,
    spec: &AssertionConflictStudioSpec,
) -> Vec<AssertionConflictGroup> {
    groups
        .into_iter()
        .filter(|group| spec.include_resolved || !group.resolved)
        .filter(|group| {
            spec.severities.is_empty()
                || spec
                    .severities
                    .iter()
                    .any(|severity| severity.as_str() == group.severity)
        })
        .filter(|group| {
            spec.conflict_kinds.is_empty()
                || spec
                    .conflict_kinds
                    .iter()
                    .any(|kind| kind.as_str() == group.conflict_kind)
        })
        .filter(|group| {
            spec.entity_kinds.is_empty()
                || spec
                    .entity_kinds
                    .iter()
                    .any(|kind| kind == &group.entity_kind)
        })
        .filter(|group| spec.keys.is_empty() || spec.keys.iter().any(|key| key == &group.key))
        .filter(|group| {
            spec.provenances.is_empty()
                || group.candidates.iter().any(|candidate| {
                    spec.provenances
                        .iter()
                        .any(|provenance| provenance.as_str() == candidate.provenance)
                })
        })
        .filter(|group| match spec.q.as_deref() {
            None => true,
            Some(query) => group_matches_query(group, query),
        })
        .collect()
}

fn group_matches_query(group: &AssertionConflictGroup, query: &str) -> bool {
    let needle = query.to_lowercase();
    if group.key.to_lowercase().contains(&needle)
        || group.entity_label.to_lowercase().contains(&needle)
        || group.entity_kind.to_lowercase().contains(&needle)
        || group.conflict_kind.contains(&needle)
        || group.severity.contains(&needle)
    {
        return true;
    }
    group.candidates.iter().any(|candidate| {
        candidate.value.to_lowercase().contains(&needle)
            || candidate.provenance.contains(&needle)
            || candidate.provenance_badge.to_lowercase().contains(&needle)
            || candidate
                .nato_grade
                .as_deref()
                .is_some_and(|grade| grade.to_lowercase().contains(&needle))
    })
}

fn sort_groups(groups: &mut [AssertionConflictGroup]) {
    groups.sort_by(|left, right| {
        severity_rank(&left.severity)
            .cmp(&severity_rank(&right.severity))
            .then_with(|| left.entity_label.cmp(&right.entity_label))
            .then_with(|| left.entity_id.cmp(&right.entity_id))
            .then_with(|| left.key.cmp(&right.key))
    });
}

fn severity_rank(severity: &str) -> u8 {
    AssertionConflictSeverity::parse(severity)
        .map(AssertionConflictSeverity::rank)
        .unwrap_or(3)
}

fn sort_candidates(candidates: &mut [AssertionConflictCandidate]) {
    candidates.sort_by(|left, right| {
        left.normalized_value
            .cmp(&right.normalized_value)
            .then_with(|| right.recorded_at.cmp(&left.recorded_at))
            .then_with(|| left.assertion_id.cmp(&right.assertion_id))
    });
}

fn distinct_normalized_count(assertions: &[&PropertyAssertion]) -> usize {
    assertions
        .iter()
        .map(|assertion| normalize_assertion_value(&assertion.value))
        .collect::<BTreeSet<_>>()
        .len()
}

fn assertion_is_active(
    assertion: &PropertyAssertion,
    valid_at: Timestamp,
    known_at: Option<Timestamp>,
) -> bool {
    let window = super::temporal::ValidityWindow {
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
    };
    if !window.is_active_at(valid_at) {
        return false;
    }
    match known_at {
        Some(known_at) => {
            if assertion.asserted_at > known_at {
                return false;
            }
            !matches!(
                assertion.superseded_at,
                Some(superseded_at) if superseded_at <= known_at
            )
        }
        None => assertion.superseded_at.is_none(),
    }
}

fn active_assertions_for_key<'a>(
    data: &'a InvestigationData,
    entity_id: Uuid,
    key: &str,
    reference_time: DateTime<Utc>,
) -> Vec<&'a PropertyAssertion> {
    data.property_assertions
        .iter()
        .filter(|assertion| {
            assertion.entity_id == entity_id
                && assertion.key == key
                && assertion_is_active(assertion, reference_time, None)
        })
        .collect()
}

fn visible_entity(
    data: &InvestigationData,
    entity_id: Uuid,
) -> Result<&Entity, AssertionConflictError> {
    data.entities
        .iter()
        .find(|entity| entity.id == entity_id)
        .ok_or_else(|| AssertionConflictError::not_found(GENERIC_ENTITY_NOT_FOUND))
}

fn visible_assertion(
    data: &InvestigationData,
    assertion_id: Uuid,
) -> Result<&PropertyAssertion, AssertionConflictError> {
    data.property_assertions
        .iter()
        .find(|assertion| assertion.id == assertion_id)
        .ok_or_else(|| AssertionConflictError::not_found(GENERIC_ASSERTION_NOT_FOUND))
}

fn parse_csv_filter<T: Ord>(
    raw: Option<&str>,
    name: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Vec<T>, AssertionConflictError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let mut values = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(parsed) = parse(trimmed) else {
            return Err(AssertionConflictError::bad_request(format!(
                "unknown {name} {trimmed:?}"
            )));
        };
        values.push(parsed);
    }
    values.sort();
    values.dedup();
    Ok(values)
}

fn parse_plain_csv(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut values = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            continue;
        }
        values.push(trimmed);
    }
    values.sort();
    values.dedup();
    values
}

fn parse_query_filter(raw: Option<&str>) -> Result<Option<String>, AssertionConflictError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_ASSERTION_CONFLICT_QUERY_LEN {
        return Err(AssertionConflictError::bad_request(format!(
            "q must be at most {MAX_ASSERTION_CONFLICT_QUERY_LEN} characters"
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_bool_filter(raw: Option<&str>) -> Result<bool, AssertionConflictError> {
    let Some(raw) = raw else {
        return Ok(false);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(false),
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        other => Err(AssertionConflictError::bad_request(format!(
            "include_resolved must be true or false, got {other:?}"
        ))),
    }
}

fn parse_limit(raw: Option<&str>) -> Result<usize, AssertionConflictError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_ASSERTION_CONFLICT_LIMIT);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_ASSERTION_CONFLICT_LIMIT);
    }
    let parsed: usize = trimmed
        .parse()
        .map_err(|_| AssertionConflictError::bad_request(format!("invalid limit {trimmed:?}")))?;
    if !(MIN_ASSERTION_CONFLICT_LIMIT..=MAX_ASSERTION_CONFLICT_LIMIT).contains(&parsed) {
        return Err(AssertionConflictError::bad_request(format!(
            "limit must be in {MIN_ASSERTION_CONFLICT_LIMIT}..={MAX_ASSERTION_CONFLICT_LIMIT}"
        )));
    }
    Ok(parsed)
}

fn parse_optional_ceiling(raw: Option<&str>) -> Result<Option<Marking>, AssertionConflictError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value).map(Some).map_err(|error| {
            AssertionConflictError::bad_request(format!("invalid marking_ceiling: {error}"))
        }),
    }
}

fn parse_uuid(raw: &str, missing: &str) -> Result<Uuid, AssertionConflictError> {
    Uuid::parse_str(raw.trim()).map_err(|_| AssertionConflictError::not_found(missing))
}

fn parse_key(raw: &str) -> Result<String, AssertionConflictError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AssertionConflictError::bad_request("key is required"));
    }
    if trimmed.chars().count() > MAX_ASSERTION_CONFLICT_KEY_LEN {
        return Err(AssertionConflictError::bad_request(format!(
            "key must be at most {MAX_ASSERTION_CONFLICT_KEY_LEN} characters"
        )));
    }
    Ok(trimmed.to_string())
}

fn parse_rationale(raw: &str) -> Result<String, AssertionConflictError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AssertionConflictError::bad_request("rationale is required"));
    }
    if trimmed.chars().count() > MAX_ASSERTION_CONFLICT_RATIONALE_LEN {
        return Err(AssertionConflictError::bad_request(format!(
            "rationale must be at most {MAX_ASSERTION_CONFLICT_RATIONALE_LEN} characters"
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::entity::EntityKind;
    use crate::model::investigation::Investigation;
    use crate::model::marking::OBJECT_MARKING_FIELD;
    use crate::model::{Fields, InvestigationData};
    use chrono::TimeZone;

    fn stamp(day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(2024, 1, day, 0, 0, 0)
            .single()
            .expect("stamp")
    }

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Conflicts".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(1),
            updated_at: stamp(1),
        })
    }

    fn entity(data: &InvestigationData, seq: i64, value: &str, marking: Option<&str>) -> Entity {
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
            provenance: Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at: stamp(1),
            updated_at: stamp(1),
        }
    }

    fn assertion(
        data: &InvestigationData,
        id: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        provenance: Provenance,
        day: u32,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(id),
            investigation_id: data.investigation.id,
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp(day),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    fn seeded() -> InvestigationData {
        let mut data = empty_case(Marking::TlpGreen);
        let visible = entity(&data, 1, "hub.example", None);
        let hidden = entity(&data, 2, "secret-red.example", Some("tlp:red"));
        data.property_assertions.push(assertion(
            &data,
            11,
            visible.id,
            "registrar",
            "Alpha Registrar",
            Provenance::Collected,
            2,
        ));
        data.property_assertions.push(assertion(
            &data,
            12,
            visible.id,
            "registrar",
            "Beta Registrar",
            Provenance::Agent,
            3,
        ));
        data.property_assertions.push(assertion(
            &data,
            13,
            hidden.id,
            "registrar",
            "Hidden Registrar",
            Provenance::Collected,
            2,
        ));
        data.property_assertions.push(assertion(
            &data,
            14,
            hidden.id,
            "registrar",
            "Other Hidden",
            Provenance::Agent,
            3,
        ));
        data.entities.push(visible);
        data.entities.push(hidden);
        data
    }

    #[test]
    fn redacts_before_conflict_detection_and_search() {
        let data = seeded();
        let spec = AssertionConflictStudioSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            q: Some("secret-red".into()),
            ..AssertionConflictStudioSpec::default()
        };
        let view = build_assertion_conflict_studio(&data, &spec, stamp(20)).expect("view");
        let json = assertion_conflict_studio_json_for_leak_check(&view);
        assert!(!json.contains("secret-red"));
        assert!(!json.contains("Hidden Registrar"));
        assert_eq!(view.filtered_count, 0);
        assert_eq!(view.summary.active_conflicts, 1);
        assert_eq!(view.conflicts.len(), 0);
        assert!(view.recommended_winner_advisory_only);
        assert!(view.never_auto_applied);
    }

    #[test]
    fn detects_ai_vs_collected_and_advisory_winner() {
        let data = seeded();
        let spec = AssertionConflictStudioSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..AssertionConflictStudioSpec::default()
        };
        let view = build_assertion_conflict_studio(&data, &spec, stamp(20)).expect("view");
        assert_eq!(view.conflicts.len(), 1);
        let group = &view.conflicts[0];
        assert_eq!(group.conflict_kind, "ai_vs_collected");
        assert_eq!(group.severity, "high");
        assert!(group.recommended_winner.advisory);
        assert_eq!(group.recommended_winner.provenance_badge, "COL");
        assert_eq!(group.candidates.len(), 2);
        assert_eq!(view.summary.ai_vs_collected_conflicts, 1);
        assert_eq!(view.summary.high_severity_conflicts, 1);
        assert_eq!(view.summary.affected_entities, 1);
    }

    #[test]
    fn classifies_multi_collected_and_multi_ai() {
        let mut data = empty_case(Marking::Unmarked);
        let left = entity(&data, 1, "a.example", None);
        data.property_assertions.push(assertion(
            &data,
            21,
            left.id,
            "asn",
            "AS1",
            Provenance::Collected,
            2,
        ));
        data.property_assertions.push(assertion(
            &data,
            22,
            left.id,
            "asn",
            "AS2",
            Provenance::External,
            3,
        ));
        data.property_assertions.push(assertion(
            &data,
            23,
            left.id,
            "org",
            "One",
            Provenance::Agent,
            2,
        ));
        data.property_assertions.push(assertion(
            &data,
            24,
            left.id,
            "org",
            "Two",
            Provenance::Agent,
            3,
        ));
        data.entities.push(left);
        let view = build_assertion_conflict_studio(
            &data,
            &AssertionConflictStudioSpec::default(),
            stamp(20),
        )
        .expect("view");
        let kinds: Vec<&str> = view
            .conflicts
            .iter()
            .map(|group| group.conflict_kind.as_str())
            .collect();
        assert!(kinds.contains(&"multi_collected"));
        assert!(kinds.contains(&"multi_ai"));
        let multi_ai = view
            .conflicts
            .iter()
            .find(|group| group.conflict_kind == "multi_ai")
            .expect("multi_ai");
        assert_eq!(multi_ai.severity, "low");
    }

    #[test]
    fn above_ceiling_investigation_is_generic_404() {
        let data = empty_case(Marking::TlpRed);
        let spec = AssertionConflictStudioSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..AssertionConflictStudioSpec::default()
        };
        let error = build_assertion_conflict_studio(&data, &spec, stamp(20)).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), "investigation not found");
    }

    #[test]
    fn confirm_winner_plans_analyst_assertion_without_mutating_originals() {
        let data = seeded();
        let visible_id = Uuid::from_u128(101);
        let winner_id = Uuid::from_u128(11);
        let request = AssertionConflictResolveRequest {
            dry_run: true,
            operation: AssertionConflictResolveOperation::ConfirmWinner {
                entity_id: visible_id.to_string(),
                key: "registrar".into(),
                winning_assertion_id: winner_id.to_string(),
                supersede_competing: true,
                rationale: "Analyst confirmed collected registrar".into(),
            },
            marking_ceiling: Some("tlp:green".into()),
            max_marking: None,
        };
        let spec = validate_assertion_conflict_resolve_request(&request).expect("spec");
        let plan = plan_assertion_conflict_resolve(&data, &spec, stamp(20)).expect("plan");
        assert!(plan.view.dry_run);
        assert!(!plan.view.applied);
        assert!(plan.view.original_assertions_preserved);
        assert!(plan.view.ai_never_relabelled_collected);
        let inserted = plan.insert_analyst_assertion.expect("anl");
        assert_eq!(inserted.value, "Alpha Registrar");
        assert_eq!(plan.close_assertion_ids, vec![Uuid::from_u128(12)]);
        assert!(
            plan.view
                .preserved_original_assertion_ids
                .contains(&winner_id)
        );
        assert!(
            plan.view
                .preserved_original_assertion_ids
                .contains(&Uuid::from_u128(12))
        );
    }

    #[test]
    fn hidden_entity_or_assertion_is_generic_404() {
        let data = seeded();
        let request = AssertionConflictResolveRequest {
            dry_run: true,
            operation: AssertionConflictResolveOperation::RetireAssertion {
                entity_id: Uuid::from_u128(102).to_string(),
                assertion_id: Uuid::from_u128(13).to_string(),
                rationale: "retire hidden".into(),
            },
            marking_ceiling: Some("tlp:green".into()),
            max_marking: None,
        };
        let spec = validate_assertion_conflict_resolve_request(&request).expect("spec");
        let error = plan_assertion_conflict_resolve(&data, &spec, stamp(20)).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(
            error.to_string(),
            "entity does not exist in this investigation"
        );
    }

    #[test]
    fn rejects_unknown_filters_and_empty_rationale() {
        let request = AssertionConflictStudioRequest {
            severity: Some("spicy".into()),
            ..AssertionConflictStudioRequest::default()
        };
        let error =
            validate_assertion_conflict_studio_spec(&request, None, None).expect_err("severity");
        assert!(!error.is_not_found());
        let resolve = AssertionConflictResolveRequest {
            dry_run: true,
            operation: AssertionConflictResolveOperation::RetireAssertion {
                entity_id: Uuid::from_u128(1).to_string(),
                assertion_id: Uuid::from_u128(2).to_string(),
                rationale: "   ".into(),
            },
            marking_ceiling: None,
            max_marking: None,
        };
        let error = validate_assertion_conflict_resolve_request(&resolve).expect_err("rationale");
        assert_eq!(error.to_string(), "rationale is required");
    }

    #[test]
    fn normalizes_values_before_conflict_detection() {
        assert_eq!(normalize_assertion_value("  Alpha  "), "alpha");
        let mut data = empty_case(Marking::Unmarked);
        let item = entity(&data, 1, "a.example", None);
        data.property_assertions.push(assertion(
            &data,
            31,
            item.id,
            "org",
            "Example",
            Provenance::Collected,
            2,
        ));
        data.property_assertions.push(assertion(
            &data,
            32,
            item.id,
            "org",
            " example ",
            Provenance::Agent,
            3,
        ));
        data.entities.push(item);
        let view = build_assertion_conflict_studio(
            &data,
            &AssertionConflictStudioSpec::default(),
            stamp(20),
        )
        .expect("view");
        assert!(view.conflicts.is_empty());
    }
}
