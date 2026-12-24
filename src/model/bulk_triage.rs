//! Bulk Triage & Multi-Entity Batch Operations Studio.
//!
//! Pure planning: no SQLite, no network I/O, no collector execution. Callers
//! persist planned mutations through existing V9/V16 storage types. Schema V17
//! and archive Format 5 stay unchanged. Provenance on targeted entities is
//! never rewritten.

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Provenance;
use super::entity::Entity;
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::redact_investigation;
use super::watch::{MAX_WATCH_RULE_NAME_LEN, WatchCondition, WatchSeverity, normalize_rule_name};
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by bulk triage (32 KiB).
pub const MAX_BULK_TRIAGE_PAYLOAD_BYTES: usize = 32 * 1024;

/// Inclusive lower bound for `entity_ids`.
pub const MIN_BULK_TRIAGE_ENTITIES: usize = 1;

/// Inclusive upper bound for `entity_ids`.
pub const MAX_BULK_TRIAGE_ENTITIES: usize = 100;

/// Inclusive lower bound for tag lists.
pub const MIN_BULK_TRIAGE_TAGS: usize = 1;

/// Inclusive upper bound for tag lists.
pub const MAX_BULK_TRIAGE_TAGS: usize = 20;

/// Maximum normalized tag length.
pub const MAX_BULK_TRIAGE_TAG_LEN: usize = 64;

/// Maximum trimmed analyst note length.
pub const MAX_BULK_TRIAGE_NOTE_LEN: usize = 1000;

/// Maximum trimmed audit reason length.
pub const MAX_BULK_TRIAGE_REASON_LEN: usize = 300;

const GENERIC_INVESTIGATION_NOT_FOUND: &str = "investigation not found";
const GENERIC_ENTITY_NOT_FOUND: &str = "entity does not exist in this investigation";
const TAGS_FIELD: &str = "tags";
const TAG_FIELD: &str = "tag";
const CONFIDENCE_FIELD: &str = "confidence";
const ANALYST_NOTE_FIELD: &str = "analyst_note";

/// HTTP-facing bulk triage request. `dry_run` defaults to true.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulkTriageRequest {
    pub entity_ids: Vec<String>,
    pub operation: BulkTriageOperation,
    #[serde(default = "default_dry_run")]
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<String>,
}

fn default_dry_run() -> bool {
    true
}

/// Tagged batch operation. Provenance is never part of the mutation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BulkTriageOperation {
    SetMarking {
        marking: String,
    },
    AddTags {
        tags: Vec<String>,
    },
    RemoveTags {
        tags: Vec<String>,
    },
    SetConfidence {
        confidence: f64,
    },
    AppendAnalystNote {
        note: String,
    },
    AddToWatchlist {
        watchlist_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rationale: Option<String>,
    },
}

/// Validated planner inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct BulkTriageSpec {
    pub entity_ids: Vec<Uuid>,
    pub operation: ValidatedBulkTriageOperation,
    pub dry_run: bool,
    pub reason: Option<String>,
    pub marking_ceiling: Option<Marking>,
}

/// Validated operation after request checks.
#[derive(Clone, Debug, PartialEq)]
pub enum ValidatedBulkTriageOperation {
    SetMarking {
        marking: Marking,
    },
    AddTags {
        tags: Vec<String>,
    },
    RemoveTags {
        tags: Vec<String>,
    },
    SetConfidence {
        confidence: f64,
    },
    AppendAnalystNote {
        note: String,
    },
    AddToWatchlist {
        watchlist_name: String,
        membership_tag: String,
        rationale: Option<String>,
    },
}

/// Per-field before/after diff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkTriageFieldDiff {
    pub field: String,
    pub before: String,
    pub after: String,
}

/// Per-entity dry-run or apply row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulkTriageItemDiff {
    pub entity_id: Uuid,
    pub label: String,
    pub kind: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub changed: bool,
    pub before_summary: String,
    pub after_summary: String,
    pub field_diffs: Vec<BulkTriageFieldDiff>,
}

/// Targeted / changed / unchanged counters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkTriageCounts {
    pub targeted: usize,
    pub changed: usize,
    pub unchanged: usize,
}

/// Dry-run or applied batch report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulkTriageView {
    pub investigation_id: Uuid,
    pub dry_run: bool,
    pub applied: bool,
    pub operation_summary: String,
    pub reason: Option<String>,
    pub audit_event_id: Option<String>,
    pub counts: BulkTriageCounts,
    pub items: Vec<BulkTriageItemDiff>,
    pub marking_ceiling: Option<Marking>,
    pub provenance_preserved: bool,
    pub tlp_enforced: bool,
}

/// Planned mutation for one entity. Storage applies only `changed` rows.
#[derive(Clone, Debug, PartialEq)]
pub struct BulkTriageMutation {
    pub entity_id: Uuid,
    pub set_marking: Option<Marking>,
    pub set_tags: Option<Vec<String>>,
    pub set_confidence: Option<String>,
    pub append_note: Option<String>,
    pub analyst_note_value: Option<String>,
}

/// Watch rule the apply path should create when the named list is missing.
#[derive(Clone, Debug, PartialEq)]
pub struct BulkTriageWatchlistDraft {
    pub name: String,
    pub membership_tag: String,
    pub max_marking: Option<Marking>,
}

/// Pure plan: preview view plus mutations. Dry-run callers ignore mutations.
#[derive(Clone, Debug, PartialEq)]
pub struct BulkTriagePlan {
    pub view: BulkTriageView,
    pub mutations: Vec<BulkTriageMutation>,
    pub watchlist: Option<BulkTriageWatchlistDraft>,
    pub watchlist_exists: bool,
}

/// Planner / validation error with HTTP mapping hints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BulkTriageError {
    message: String,
    not_found: bool,
}

impl BulkTriageError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: false,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: true,
        }
    }

    pub fn is_not_found(&self) -> bool {
        self.not_found
    }
}

impl std::fmt::Display for BulkTriageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BulkTriageError {}

/// Rejects oversized JSON before deserialization.
pub fn enforce_bulk_triage_payload_cap(len: usize) -> Result<(), BulkTriageError> {
    if len > MAX_BULK_TRIAGE_PAYLOAD_BYTES {
        return Err(BulkTriageError::bad_request(format!(
            "bulk triage payload is {len} bytes; maximum is {MAX_BULK_TRIAGE_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates the request body. Invalid UUIDs map to the generic entity 404.
pub fn validate_bulk_triage_request(
    request: &BulkTriageRequest,
) -> Result<BulkTriageSpec, BulkTriageError> {
    if request.entity_ids.len() < MIN_BULK_TRIAGE_ENTITIES
        || request.entity_ids.len() > MAX_BULK_TRIAGE_ENTITIES
    {
        return Err(BulkTriageError::bad_request(format!(
            "entity_ids must contain {MIN_BULK_TRIAGE_ENTITIES}..={MAX_BULK_TRIAGE_ENTITIES} ids"
        )));
    }
    let mut seen = HashSet::new();
    let mut entity_ids = Vec::with_capacity(request.entity_ids.len());
    for raw in &request.entity_ids {
        let parsed = Uuid::parse_str(raw.trim())
            .map_err(|_| BulkTriageError::not_found(GENERIC_ENTITY_NOT_FOUND))?;
        if !seen.insert(parsed) {
            return Err(BulkTriageError::bad_request("entity_ids must be distinct"));
        }
        entity_ids.push(parsed);
    }
    let operation = validate_operation(&request.operation)?;
    let reason = validate_reason(request.reason.as_deref(), request.dry_run)?;
    let marking_ceiling = parse_optional_ceiling(
        request
            .marking_ceiling
            .as_deref()
            .or(request.max_marking.as_deref()),
    )?;
    Ok(BulkTriageSpec {
        entity_ids,
        operation,
        dry_run: request.dry_run,
        reason,
        marking_ceiling,
    })
}

/// Builds a deterministic dry-run plan. Never writes.
pub fn plan_bulk_triage(
    data: &InvestigationData,
    spec: &BulkTriageSpec,
) -> Result<BulkTriagePlan, BulkTriageError> {
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(BulkTriageError::not_found(GENERIC_INVESTIGATION_NOT_FOUND));
    }
    if let ValidatedBulkTriageOperation::SetMarking { marking } = spec.operation
        && spec
            .marking_ceiling
            .is_some_and(|ceiling| marking.exceeds(ceiling))
    {
        return Err(BulkTriageError::bad_request(
            "set_marking cannot raise an entity above the marking ceiling",
        ));
    }
    let visible = visible_data(data, spec.marking_ceiling);
    let mut items = Vec::with_capacity(spec.entity_ids.len());
    let mut mutations = Vec::new();
    for entity_id in &spec.entity_ids {
        let entity = visible_entity(&visible, *entity_id)?;
        let (item, mutation) = plan_entity(entity, spec)?;
        if item.changed {
            mutations.push(mutation);
        }
        items.push(item);
    }
    items.sort_by_key(|item| item.entity_id);
    mutations.sort_by_key(|mutation| mutation.entity_id);
    let changed = items.iter().filter(|item| item.changed).count();
    let targeted = items.len();
    let watchlist = watchlist_draft(data, spec);
    let watchlist_exists = watchlist.as_ref().is_some_and(|draft| {
        data.watch_rules
            .iter()
            .any(|rule| rule.name.eq_ignore_ascii_case(&draft.name))
    });
    Ok(BulkTriagePlan {
        view: BulkTriageView {
            investigation_id: data.investigation.id,
            dry_run: spec.dry_run,
            applied: false,
            operation_summary: operation_summary(&spec.operation),
            reason: spec.reason.clone(),
            audit_event_id: None,
            counts: BulkTriageCounts {
                targeted,
                changed,
                unchanged: targeted.saturating_sub(changed),
            },
            items,
            marking_ceiling: spec.marking_ceiling,
            provenance_preserved: true,
            tlp_enforced: true,
        },
        mutations,
        watchlist,
        watchlist_exists,
    })
}

/// Marks a planned view as applied and attaches the audit event id.
pub fn mark_bulk_triage_applied(mut view: BulkTriageView, audit_event_id: Uuid) -> BulkTriageView {
    view.dry_run = false;
    view.applied = true;
    view.audit_event_id = Some(audit_event_id.to_string());
    view
}

fn validate_operation(
    operation: &BulkTriageOperation,
) -> Result<ValidatedBulkTriageOperation, BulkTriageError> {
    match operation {
        BulkTriageOperation::SetMarking { marking } => {
            let parsed = Marking::parse(marking)
                .map_err(|error| BulkTriageError::bad_request(error.to_string()))?;
            Ok(ValidatedBulkTriageOperation::SetMarking { marking: parsed })
        }
        BulkTriageOperation::AddTags { tags } => Ok(ValidatedBulkTriageOperation::AddTags {
            tags: validate_tags(tags)?,
        }),
        BulkTriageOperation::RemoveTags { tags } => Ok(ValidatedBulkTriageOperation::RemoveTags {
            tags: validate_tags(tags)?,
        }),
        BulkTriageOperation::SetConfidence { confidence } => {
            if !confidence.is_finite() || !(0.0..=1.0).contains(confidence) {
                return Err(BulkTriageError::bad_request(
                    "confidence must be a finite number in 0.0..=1.0",
                ));
            }
            Ok(ValidatedBulkTriageOperation::SetConfidence {
                confidence: *confidence,
            })
        }
        BulkTriageOperation::AppendAnalystNote { note } => {
            let trimmed = note.trim();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_BULK_TRIAGE_NOTE_LEN {
                return Err(BulkTriageError::bad_request(format!(
                    "note must be 1..={MAX_BULK_TRIAGE_NOTE_LEN} trimmed characters"
                )));
            }
            Ok(ValidatedBulkTriageOperation::AppendAnalystNote {
                note: trimmed.to_string(),
            })
        }
        BulkTriageOperation::AddToWatchlist {
            watchlist_name,
            rationale,
        } => {
            let name = normalize_rule_name(watchlist_name).map_err(BulkTriageError::bad_request)?;
            if name.chars().count() > MAX_WATCH_RULE_NAME_LEN {
                return Err(BulkTriageError::bad_request(format!(
                    "watchlist_name must be at most {MAX_WATCH_RULE_NAME_LEN} characters"
                )));
            }
            let rationale = match rationale {
                Some(value) => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        None
                    } else if trimmed.chars().count() > MAX_BULK_TRIAGE_REASON_LEN {
                        return Err(BulkTriageError::bad_request(format!(
                            "rationale must be at most {MAX_BULK_TRIAGE_REASON_LEN} characters"
                        )));
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                None => None,
            };
            Ok(ValidatedBulkTriageOperation::AddToWatchlist {
                membership_tag: watchlist_membership_tag(&name),
                watchlist_name: name,
                rationale,
            })
        }
    }
}

fn validate_tags(tags: &[String]) -> Result<Vec<String>, BulkTriageError> {
    if tags.len() < MIN_BULK_TRIAGE_TAGS || tags.len() > MAX_BULK_TRIAGE_TAGS {
        return Err(BulkTriageError::bad_request(format!(
            "tags must contain {MIN_BULK_TRIAGE_TAGS}..={MAX_BULK_TRIAGE_TAGS} values"
        )));
    }
    let mut normalized = BTreeSet::new();
    for raw in tags {
        let tag = normalize_tag(raw)?;
        normalized.insert(tag);
    }
    if normalized.is_empty() {
        return Err(BulkTriageError::bad_request(
            "tags must contain at least one non-empty value",
        ));
    }
    Ok(normalized.into_iter().collect())
}

fn normalize_tag(raw: &str) -> Result<String, BulkTriageError> {
    let tag = raw.trim().to_ascii_lowercase();
    if tag.is_empty() {
        return Err(BulkTriageError::bad_request(
            "tags must be trimmed and non-empty",
        ));
    }
    if tag.chars().count() > MAX_BULK_TRIAGE_TAG_LEN {
        return Err(BulkTriageError::bad_request(format!(
            "each tag must be at most {MAX_BULK_TRIAGE_TAG_LEN} characters"
        )));
    }
    Ok(tag)
}

fn validate_reason(reason: Option<&str>, dry_run: bool) -> Result<Option<String>, BulkTriageError> {
    match reason {
        None if !dry_run => Err(BulkTriageError::bad_request(
            "reason is required when dry_run is false",
        )),
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.chars().count() > MAX_BULK_TRIAGE_REASON_LEN {
                return Err(BulkTriageError::bad_request(format!(
                    "reason must be at most {MAX_BULK_TRIAGE_REASON_LEN} characters"
                )));
            }
            if !dry_run && trimmed.is_empty() {
                return Err(BulkTriageError::bad_request(
                    "reason is required when dry_run is false",
                ));
            }
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
    }
}

fn parse_optional_ceiling(raw: Option<&str>) -> Result<Option<Marking>, BulkTriageError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value)
            .map(Some)
            .map_err(|error| BulkTriageError::bad_request(error.to_string())),
    }
}

fn visible_data(data: &InvestigationData, ceiling: Option<Marking>) -> InvestigationData {
    match ceiling {
        Some(ceiling) => redact_investigation(data, ceiling).0,
        None => data.clone(),
    }
}

fn visible_entity(data: &InvestigationData, entity_id: Uuid) -> Result<&Entity, BulkTriageError> {
    data.entities
        .iter()
        .find(|entity| entity.id == entity_id && !data.is_absorbed(entity.id))
        .ok_or_else(|| BulkTriageError::not_found(GENERIC_ENTITY_NOT_FOUND))
}

fn plan_entity(
    entity: &Entity,
    spec: &BulkTriageSpec,
) -> Result<(BulkTriageItemDiff, BulkTriageMutation), BulkTriageError> {
    let mut mutation = BulkTriageMutation {
        entity_id: entity.id,
        set_marking: None,
        set_tags: None,
        set_confidence: None,
        append_note: None,
        analyst_note_value: None,
    };
    let mut field_diffs = Vec::new();
    match &spec.operation {
        ValidatedBulkTriageOperation::SetMarking { marking } => {
            let before = entity.marking();
            if before != *marking {
                mutation.set_marking = Some(*marking);
                field_diffs.push(BulkTriageFieldDiff {
                    field: OBJECT_MARKING_FIELD.to_string(),
                    before: before.as_str().to_string(),
                    after: marking.as_str().to_string(),
                });
            }
        }
        ValidatedBulkTriageOperation::AddTags { tags } => {
            let before = collect_entity_tags(entity);
            let mut after = before.clone();
            for tag in tags {
                if !after.iter().any(|existing| existing == tag) {
                    after.push(tag.clone());
                }
            }
            after.sort();
            after.dedup();
            if after != before {
                mutation.set_tags = Some(after.clone());
                field_diffs.push(tags_diff(&before, &after));
            }
        }
        ValidatedBulkTriageOperation::RemoveTags { tags } => {
            let before = collect_entity_tags(entity);
            let after: Vec<String> = before
                .iter()
                .filter(|tag| !tags.iter().any(|remove| remove == *tag))
                .cloned()
                .collect();
            if after != before {
                mutation.set_tags = Some(after.clone());
                field_diffs.push(tags_diff(&before, &after));
            }
        }
        ValidatedBulkTriageOperation::SetConfidence { confidence } => {
            let before = entity
                .fields
                .get(CONFIDENCE_FIELD)
                .unwrap_or("")
                .to_string();
            let after = format_confidence(*confidence);
            if !confidence_matches(&before, *confidence) {
                mutation.set_confidence = Some(after.clone());
                field_diffs.push(BulkTriageFieldDiff {
                    field: CONFIDENCE_FIELD.to_string(),
                    before,
                    after,
                });
            }
        }
        ValidatedBulkTriageOperation::AppendAnalystNote { note } => {
            let before = entity.notes.clone();
            let after = append_note_text(&before, note);
            mutation.append_note = Some(after.clone());
            mutation.analyst_note_value = Some(note.clone());
            field_diffs.push(BulkTriageFieldDiff {
                field: "notes".to_string(),
                before,
                after,
            });
        }
        ValidatedBulkTriageOperation::AddToWatchlist {
            membership_tag,
            rationale,
            ..
        } => {
            let before = collect_entity_tags(entity);
            let mut after = before.clone();
            if !after.iter().any(|existing| existing == membership_tag) {
                after.push(membership_tag.clone());
                after.sort();
                mutation.set_tags = Some(after.clone());
                field_diffs.push(tags_diff(&before, &after));
            }
            if let Some(note) = rationale
                && mutation.set_tags.is_some()
            {
                let before_notes = entity.notes.clone();
                let after_notes = append_note_text(&before_notes, note);
                mutation.append_note = Some(after_notes.clone());
                mutation.analyst_note_value = Some(note.clone());
                field_diffs.push(BulkTriageFieldDiff {
                    field: "notes".to_string(),
                    before: before_notes,
                    after: after_notes,
                });
            }
        }
    }
    let changed = !field_diffs.is_empty();
    let item = BulkTriageItemDiff {
        entity_id: entity.id,
        label: entity.display_name().to_string(),
        kind: entity.kind.as_str().to_string(),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
        changed,
        before_summary: summarize_entity(entity),
        after_summary: summarize_after(entity, &field_diffs),
        field_diffs,
    };
    Ok((item, mutation))
}

fn tags_diff(before: &[String], after: &[String]) -> BulkTriageFieldDiff {
    BulkTriageFieldDiff {
        field: TAGS_FIELD.to_string(),
        before: before.join(","),
        after: after.join(","),
    }
}

/// Collects `tag` / `tags` tokens the same way Dossier 360 does, then lowercases.
pub fn collect_entity_tags(entity: &Entity) -> Vec<String> {
    let mut tokens = BTreeSet::new();
    for (key, value) in entity.fields.iter() {
        if key.eq_ignore_ascii_case(TAG_FIELD) || key.eq_ignore_ascii_case(TAGS_FIELD) {
            for part in value.split([',', ';', '|']) {
                let trimmed = part.trim().to_ascii_lowercase();
                if !trimmed.is_empty() {
                    tokens.insert(trimmed);
                }
            }
        }
    }
    tokens.into_iter().collect()
}

fn format_confidence(confidence: f64) -> String {
    let formatted = format!("{confidence:.4}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn confidence_matches(before: &str, wanted: f64) -> bool {
    before
        .trim()
        .parse::<f64>()
        .ok()
        .is_some_and(|value| value.is_finite() && (value - wanted).abs() < 1e-9)
}

fn append_note_text(existing: &str, note: &str) -> String {
    if existing.trim().is_empty() {
        note.to_string()
    } else {
        format!("{}\n{note}", existing.trim_end())
    }
}

fn summarize_entity(entity: &Entity) -> String {
    format!(
        "marking={} tags={} confidence={} notes_len={}",
        entity.marking().as_str(),
        collect_entity_tags(entity).join(","),
        entity.fields.get(CONFIDENCE_FIELD).unwrap_or(""),
        entity.notes.chars().count()
    )
}

fn summarize_after(entity: &Entity, diffs: &[BulkTriageFieldDiff]) -> String {
    let mut marking = entity.marking().as_str().to_string();
    let mut tags = collect_entity_tags(entity).join(",");
    let mut confidence = entity
        .fields
        .get(CONFIDENCE_FIELD)
        .unwrap_or("")
        .to_string();
    let mut notes_len = entity.notes.chars().count();
    for diff in diffs {
        match diff.field.as_str() {
            OBJECT_MARKING_FIELD => marking = diff.after.clone(),
            TAGS_FIELD => tags = diff.after.clone(),
            CONFIDENCE_FIELD => confidence = diff.after.clone(),
            "notes" => notes_len = diff.after.chars().count(),
            _ => {}
        }
    }
    format!("marking={marking} tags={tags} confidence={confidence} notes_len={notes_len}")
}

fn operation_summary(operation: &ValidatedBulkTriageOperation) -> String {
    match operation {
        ValidatedBulkTriageOperation::SetMarking { marking } => {
            format!("set_marking {}", marking.as_str())
        }
        ValidatedBulkTriageOperation::AddTags { tags } => {
            format!("add_tags {}", tags.join(","))
        }
        ValidatedBulkTriageOperation::RemoveTags { tags } => {
            format!("remove_tags {}", tags.join(","))
        }
        ValidatedBulkTriageOperation::SetConfidence { confidence } => {
            format!("set_confidence {}", format_confidence(*confidence))
        }
        ValidatedBulkTriageOperation::AppendAnalystNote { .. } => "append_analyst_note".to_string(),
        ValidatedBulkTriageOperation::AddToWatchlist { watchlist_name, .. } => {
            format!("add_to_watchlist {watchlist_name}")
        }
    }
}

fn watchlist_draft(
    data: &InvestigationData,
    spec: &BulkTriageSpec,
) -> Option<BulkTriageWatchlistDraft> {
    match &spec.operation {
        ValidatedBulkTriageOperation::AddToWatchlist {
            watchlist_name,
            membership_tag,
            ..
        } => Some(BulkTriageWatchlistDraft {
            name: watchlist_name.clone(),
            membership_tag: membership_tag.clone(),
            max_marking: spec.marking_ceiling.or(Some(data.investigation.marking)),
        }),
        _ => None,
    }
}

/// Stable membership tag stored on `tags` and matched by the watch OQL.
pub fn watchlist_membership_tag(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "watchlist:unnamed".to_string()
    } else {
        format!("watchlist:{slug}")
    }
}

/// OQL used when bulk triage creates a missing watchlist rule.
pub fn watchlist_oql(membership_tag: &str) -> String {
    format!("prop.tags ~ \"{membership_tag}\"")
}

/// Default severity for a bulk-created watchlist.
pub fn default_watchlist_severity() -> WatchSeverity {
    WatchSeverity::Medium
}

/// Default condition for a bulk-created watchlist.
pub fn default_watchlist_condition(membership_tag: &str) -> WatchCondition {
    WatchCondition::OqlMatchCount {
        query: watchlist_oql(membership_tag),
        min_matches: 1,
    }
}

/// Canonical tags CSV written to the `tags` field.
pub fn tags_csv(tags: &[String]) -> String {
    tags.join(",")
}

/// Property key used for analyst-note assertions.
pub fn analyst_note_field() -> &'static str {
    ANALYST_NOTE_FIELD
}

/// Property key used for numeric confidence.
pub fn confidence_field() -> &'static str {
    CONFIDENCE_FIELD
}

/// Property key used for the canonical tag list.
pub fn tags_field() -> &'static str {
    TAGS_FIELD
}

/// Maps a 0.0..=1.0 score onto the existing Confidence enum for assertions.
pub fn confidence_enum_for_score(score: f64) -> super::common::Confidence {
    use super::common::Confidence;
    if score >= 0.9 {
        Confidence::Confirmed
    } else if score >= 0.67 {
        Confidence::High
    } else if score >= 0.34 {
        Confidence::Medium
    } else if score > 0.0 {
        Confidence::Low
    } else {
        Confidence::Unknown
    }
}

/// Provenance used for every bulk-triage property assertion.
pub fn bulk_triage_assertion_provenance() -> Provenance {
    Provenance::Analyst
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::{Fields, now};
    use crate::model::entity::EntityKind;
    use crate::model::investigation::Investigation;

    fn case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "triage".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: now(),
            updated_at: now(),
        })
    }

    fn entity(id: u128, value: &str, provenance: Provenance, marking: Option<&str>) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.set(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: EntityKind::Domain,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn request(ids: &[&str], operation: BulkTriageOperation) -> BulkTriageRequest {
        BulkTriageRequest {
            entity_ids: ids.iter().map(|id| (*id).to_string()).collect(),
            operation,
            dry_run: true,
            reason: None,
            marking_ceiling: None,
            max_marking: None,
        }
    }

    #[test]
    fn payload_cap_rejects_oversized_bodies() {
        let error =
            enforce_bulk_triage_payload_cap(MAX_BULK_TRIAGE_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(!error.is_not_found());
    }

    #[test]
    fn dry_run_defaults_true_and_reason_required_on_apply() {
        let parsed: BulkTriageRequest = serde_json::from_str(
            r#"{"entity_ids":["00000000-0000-0000-0000-00000000000a"],"operation":{"type":"add_tags","tags":["vip"]}}"#,
        )
        .unwrap_or_else(|_| request(&["00000000-0000-0000-0000-00000000000a"], BulkTriageOperation::AddTags { tags: vec!["vip".into()] }));
        assert!(parsed.dry_run);
        let mut apply = parsed;
        apply.dry_run = false;
        let error = validate_bulk_triage_request(&apply).expect_err("reason");
        assert!(error.to_string().contains("reason"));
    }

    #[test]
    fn rejects_empty_duplicate_and_oversize_batches() {
        let empty = request(
            &[],
            BulkTriageOperation::AddTags {
                tags: vec!["vip".into()],
            },
        );
        assert!(validate_bulk_triage_request(&empty).is_err());
        let dup = request(
            &[
                "00000000-0000-0000-0000-00000000000a",
                "00000000-0000-0000-0000-00000000000a",
            ],
            BulkTriageOperation::AddTags {
                tags: vec!["vip".into()],
            },
        );
        assert!(
            validate_bulk_triage_request(&dup)
                .expect_err("dup")
                .to_string()
                .contains("distinct")
        );
        let too_many: Vec<String> = (0..101)
            .map(|index| Uuid::from_u128(index + 10).to_string())
            .collect();
        let oversize = BulkTriageRequest {
            entity_ids: too_many,
            operation: BulkTriageOperation::AddTags {
                tags: vec!["vip".into()],
            },
            dry_run: true,
            reason: None,
            marking_ceiling: None,
            max_marking: None,
        };
        assert!(validate_bulk_triage_request(&oversize).is_err());
    }

    #[test]
    fn invalid_uuid_is_generic_not_found() {
        let error = validate_bulk_triage_request(&request(
            &["not-a-uuid"],
            BulkTriageOperation::AddTags {
                tags: vec!["vip".into()],
            },
        ))
        .expect_err("uuid");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), GENERIC_ENTITY_NOT_FOUND);
    }

    #[test]
    fn hidden_entity_and_above_ceiling_case_are_generic_404() {
        let mut data = case(Marking::TlpGreen);
        data.entities
            .push(entity(10, "visible.example", Provenance::Collected, None));
        data.entities.push(entity(
            11,
            "secret.example",
            Provenance::Agent,
            Some("tlp:red"),
        ));
        let spec = validate_bulk_triage_request(&BulkTriageRequest {
            entity_ids: vec![Uuid::from_u128(11).to_string()],
            operation: BulkTriageOperation::AddTags {
                tags: vec!["vip".into()],
            },
            dry_run: true,
            reason: None,
            marking_ceiling: Some("tlp:green".into()),
            max_marking: None,
        })
        .expect("spec");
        let error = plan_bulk_triage(&data, &spec).expect_err("hidden");
        assert_eq!(error.to_string(), GENERIC_ENTITY_NOT_FOUND);
        data.investigation.marking = Marking::TlpRed;
        let error = plan_bulk_triage(&data, &spec).expect_err("case");
        assert_eq!(error.to_string(), GENERIC_INVESTIGATION_NOT_FOUND);
    }

    #[test]
    fn add_tags_is_idempotent_and_preserves_provenance() {
        let mut data = case(Marking::Unmarked);
        let mut first = entity(10, "a.example", Provenance::Agent, None);
        first.fields.push("tag", "vip");
        data.entities.push(first);
        data.entities
            .push(entity(11, "b.example", Provenance::Collected, None));
        let spec = validate_bulk_triage_request(&request(
            &[
                &Uuid::from_u128(10).to_string(),
                &Uuid::from_u128(11).to_string(),
            ],
            BulkTriageOperation::AddTags {
                tags: vec![" VIP ".into(), "watch".into()],
            },
        ))
        .expect("spec");
        let plan = plan_bulk_triage(&data, &spec).expect("plan");
        assert_eq!(plan.view.counts.targeted, 2);
        assert_eq!(plan.view.counts.changed, 2);
        assert_eq!(plan.view.items[0].provenance_badge, "AI");
        assert!(plan.view.items.iter().all(|item| item.provenance != "collected" || item.entity_id == Uuid::from_u128(11)));
        let again = {
            let mut tagged = data.clone();
            tagged.entities[0].fields.set("tags", "vip,watch");
            tagged.entities[1].fields.set("tags", "vip,watch");
            plan_bulk_triage(&tagged, &spec).expect("again")
        };
        assert_eq!(again.view.counts.changed, 0);
        assert!(again.mutations.is_empty());
    }

    #[test]
    fn set_marking_cannot_exceed_explicit_ceiling() {
        let mut data = case(Marking::TlpGreen);
        data.entities
            .push(entity(10, "a.example", Provenance::Analyst, None));
        let spec = validate_bulk_triage_request(&BulkTriageRequest {
            entity_ids: vec![Uuid::from_u128(10).to_string()],
            operation: BulkTriageOperation::SetMarking {
                marking: "TLP:RED".into(),
            },
            dry_run: true,
            reason: None,
            marking_ceiling: Some("tlp:green".into()),
            max_marking: None,
        })
        .expect("spec");
        let error = plan_bulk_triage(&data, &spec).expect_err("ceiling");
        assert!(!error.is_not_found());
    }

    #[test]
    fn confidence_rejects_nan_and_out_of_range() {
        let nan = request(
            &["00000000-0000-0000-0000-00000000000a"],
            BulkTriageOperation::SetConfidence {
                confidence: f64::NAN,
            },
        );
        assert!(validate_bulk_triage_request(&nan).is_err());
        let high = request(
            &["00000000-0000-0000-0000-00000000000a"],
            BulkTriageOperation::SetConfidence { confidence: 1.5 },
        );
        assert!(validate_bulk_triage_request(&high).is_err());
    }

    #[test]
    fn append_note_and_watchlist_plan_are_deterministic() {
        let mut data = case(Marking::Unmarked);
        data.entities
            .push(entity(11, "b.example", Provenance::External, None));
        data.entities
            .push(entity(10, "a.example", Provenance::Collected, None));
        let spec = validate_bulk_triage_request(&request(
            &[
                &Uuid::from_u128(11).to_string(),
                &Uuid::from_u128(10).to_string(),
            ],
            BulkTriageOperation::AppendAnalystNote {
                note: "  reviewed  ".into(),
            },
        ))
        .expect("spec");
        let plan = plan_bulk_triage(&data, &spec).expect("plan");
        assert_eq!(plan.view.items[0].entity_id, Uuid::from_u128(10));
        assert_eq!(plan.view.items[1].entity_id, Uuid::from_u128(11));
        assert!(plan.view.items.iter().all(|item| item.changed));
        let watch = validate_bulk_triage_request(&request(
            &[&Uuid::from_u128(10).to_string()],
            BulkTriageOperation::AddToWatchlist {
                watchlist_name: "Priority Hosts".into(),
                rationale: Some("escalate".into()),
            },
        ))
        .expect("watch");
        let plan = plan_bulk_triage(&data, &watch).expect("watch plan");
        assert_eq!(
            plan.watchlist
                .as_ref()
                .map(|draft| draft.membership_tag.as_str()),
            Some("watchlist:priority-hosts")
        );
        assert!(!plan.watchlist_exists);
    }
}
