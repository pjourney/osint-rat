//! STIX 2.1 Threat-Intel Interoperability & Indicator Studio.
//!
//! Pure preview / dry-run / commit planning over an [`InvestigationData`] snapshot.
//! Reuses the existing STIX 2.1 exporter and structured-ingest planner. Never touches
//! SQLite, never fetches the network, never shells out, and never panics on malformed input.
//! Import provenance is locked to [`Provenance::External`] (`EXT`). Potential duplicates
//! are flagged and never auto-merged.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::batch::{EntityKey, EvidenceBatch, NewEntity, NewSource};
use super::common::{Fields, Provenance};
use super::entity::EntityKind;
use super::ingest::{
    IngestEntityPreview, IngestEntityStatus, IngestRelationshipPreview, MAX_INGEST_PAYLOAD_BYTES,
    StructuredIngestError, StructuredIngestFormat, StructuredIngestOptions, plan_structured_ingest,
};
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::RedactionManifest;
use super::relationship::normalize_relationship_kind;
use super::source::SourceKind;
use super::workspace::InvestigationData;
use crate::export::{ExportOptions, prepare_export};
use crate::ingest::{export_stix_bundle_with_redaction, marking_from_stix_id};

/// Hard cap on a STIX 2.1 studio payload (matches structured ingest).
pub const MAX_STIX_BUNDLE_BYTES: usize = MAX_INGEST_PAYLOAD_BYTES;

/// Fatal studio error (invalid JSON, non-STIX-2.1 bundle, oversized payload).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StixStudioError {
    pub message: String,
}

impl StixStudioError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for StixStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for StixStudioError {}

impl From<StructuredIngestError> for StixStudioError {
    fn from(error: StructuredIngestError) -> Self {
        Self::new(error.message)
    }
}

/// Options for [`build_stix_preview`].
#[derive(Clone, Debug, Default)]
pub struct StixPreviewOptions {
    pub max_marking: Option<Marking>,
}

/// Counts and TLP compliance for an export preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StixPreviewSummary {
    pub counts_by_type: BTreeMap<String, u64>,
    pub total_objects: u64,
    pub redacted_entities_omitted: u64,
    pub max_marking_applied: String,
    pub tlp_compliant: bool,
}

/// One indicator / observable row for the studio table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StixIndicatorRow {
    pub stix_id: String,
    pub stix_type: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    pub marking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<Uuid>,
    pub provenance: String,
}

/// Structured STIX 2.1 export preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StixPreviewReport {
    pub bundle: Value,
    pub summary: StixPreviewSummary,
    pub indicators: Vec<StixIndicatorRow>,
}

/// One candidate entity produced by a STIX import dry-run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StixImportCandidate {
    pub kind: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub marking: String,
    pub provenance: String,
    pub status: IngestEntityStatus,
    pub potential_duplicate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stix_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stix_type: Option<String>,
}

/// One skipped / unsupported STIX object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StixSkippedObject {
    pub stix_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stix_id: Option<String>,
    pub reason: String,
}

/// Read-only STIX 2.1 import dry-run report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StixImportPreviewReport {
    pub zero_writeback: bool,
    pub provenance: String,
    pub never_auto_merge: bool,
    pub source_label: String,
    pub candidates: Vec<StixImportCandidate>,
    pub relationships: Vec<IngestRelationshipPreview>,
    pub potential_duplicates: Vec<StixImportCandidate>,
    pub skipped: Vec<StixSkippedObject>,
    pub skipped_warnings: Vec<String>,
    pub schema_warnings: Vec<String>,
    pub row_errors: Vec<super::ingest::IngestRowError>,
}

impl StixImportPreviewReport {
    /// True when commit would create at least one new entity or relationship.
    pub fn has_new_work(&self) -> bool {
        self.candidates
            .iter()
            .any(|candidate| candidate.status == IngestEntityStatus::New)
            || self
                .relationships
                .iter()
                .any(|relationship| !relationship.already_present)
    }

    /// True when the planner found blocking row errors.
    pub fn has_row_errors(&self) -> bool {
        !self.row_errors.is_empty()
    }
}

/// Result of a confirmed STIX import commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StixImportCommitReport {
    pub created_entities: usize,
    pub matched_existing_entities: usize,
    pub created_relationships: usize,
    pub skipped_duplicates: usize,
    pub source_id: Uuid,
    pub provenance: String,
    pub never_auto_merge: bool,
    pub source_label: String,
    pub payload_sha256: String,
    pub audit_entry_id: Uuid,
    pub audit_hash: String,
    pub entity_refs: Vec<super::ingest::IngestEntityRef>,
}

/// Builds a TLP-redacted STIX 2.1 preview from a prepared investigation snapshot.
pub fn build_stix_preview(
    data: &InvestigationData,
    options: &StixPreviewOptions,
) -> StixPreviewReport {
    let prepared = prepare_export(
        data,
        &ExportOptions {
            max_marking: options.max_marking,
            as_of: None,
        },
    );
    let bundle = export_stix_bundle_with_redaction(&prepared.data, prepared.redaction.as_ref());
    let indicators = extract_indicator_rows(&bundle, &prepared.data);
    let summary = summarize_bundle(
        &bundle,
        prepared.redaction.as_ref(),
        options.max_marking,
        prepared.data.investigation.marking,
    );
    StixPreviewReport {
        bundle,
        summary,
        indicators,
    }
}

/// Validates that `payload` is a STIX 2.1 bundle and returns the parsed JSON.
pub fn validate_stix21_bundle(payload: &str) -> Result<Value, StixStudioError> {
    if payload.len() > MAX_STIX_BUNDLE_BYTES {
        return Err(StixStudioError::new(format!(
            "STIX payload is {} bytes; maximum is {MAX_STIX_BUNDLE_BYTES} bytes",
            payload.len()
        )));
    }
    let value: Value = serde_json::from_str(payload)
        .map_err(|error| StixStudioError::new(format!("STIX JSON is invalid: {error}")))?;
    validate_stix21_value(&value)?;
    Ok(value)
}

/// Validates a parsed JSON value as a STIX 2.1 bundle.
pub fn validate_stix21_value(value: &Value) -> Result<(), StixStudioError> {
    let Some(object) = value.as_object() else {
        return Err(StixStudioError::new(
            "STIX document must be a JSON object (bundle)",
        ));
    };
    let type_name = object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if type_name != "bundle" {
        return Err(StixStudioError::new(
            "STIX document is not a 2.1 bundle (expected type \"bundle\")",
        ));
    }
    let spec = object
        .get("spec_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if spec != "2.1" {
        return Err(StixStudioError::new(format!(
            "STIX bundle spec_version must be \"2.1\" (got {spec:?})"
        )));
    }
    if !object.get("objects").is_some_and(Value::is_array) {
        return Err(StixStudioError::new(
            "STIX 2.1 bundle is missing an `objects` array",
        ));
    }
    Ok(())
}

/// Dry-run a STIX 2.1 import. Never mutates storage.
pub fn plan_stix_import(
    data: &InvestigationData,
    payload: &str,
    source_label: &str,
    default_marking: Marking,
) -> Result<StixImportPreviewReport, StixStudioError> {
    let value = validate_stix21_bundle(payload)?;
    let label = normalize_source_label(source_label)?;
    let options = StructuredIngestOptions {
        format: StructuredIngestFormat::Stix,
        payload: payload.to_string(),
        source_label: label.clone(),
        provenance: Provenance::External,
        default_marking,
    };
    let planned = plan_structured_ingest(data, &options)?;
    let objects = bundle_objects(&value);
    let marking_defs = collect_marking_definitions(&objects);
    let stix_index = index_stix_objects(&objects, &marking_defs, default_marking);
    let mut candidates = Vec::new();
    for entity in planned
        .new_entities
        .iter()
        .chain(planned.existing_entities.iter())
    {
        candidates.push(candidate_from_preview(entity, &stix_index));
    }
    candidates.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.value.cmp(&right.value))
    });
    let potential_duplicates: Vec<StixImportCandidate> = candidates
        .iter()
        .filter(|candidate| candidate.potential_duplicate)
        .cloned()
        .collect();
    let skipped = skipped_objects(&objects);
    Ok(StixImportPreviewReport {
        zero_writeback: true,
        provenance: Provenance::External.as_str().to_string(),
        never_auto_merge: true,
        source_label: label,
        candidates,
        relationships: planned.new_relationships,
        potential_duplicates,
        skipped,
        skipped_warnings: planned.skipped_warnings,
        schema_warnings: planned.schema_warnings,
        row_errors: planned.row_errors,
    })
}

/// Builds an [`EvidenceBatch`] that creates only new entities (duplicates stay unmerged).
pub fn build_stix_import_batch(
    preview: &StixImportPreviewReport,
    payload: &str,
    content_hash: Option<String>,
) -> Result<EvidenceBatch, StixStudioError> {
    if preview.has_row_errors() {
        return Err(StixStudioError::new(
            "cannot commit STIX import while row_errors are present",
        ));
    }
    if !preview.has_new_work() {
        return Err(StixStudioError::new(
            "STIX import has nothing new to commit",
        ));
    }
    let mut batch = EvidenceBatch::new();
    let mut source = NewSource::external(
        SourceKind::Stix,
        "stix-studio",
        preview.source_label.clone(),
    );
    source.provenance = Provenance::External;
    source.content = truncate_chars(payload, 32 * 1024);
    source.content_hash = content_hash;
    source.fields.push("ingest_format", "stix");
    source
        .fields
        .push("source_label", preview.source_label.as_str());
    source
        .fields
        .push("provenance", Provenance::External.as_str());
    let source_key = batch.add_source(source);
    let new_keys: HashSet<(String, String)> = preview
        .candidates
        .iter()
        .filter(|candidate| candidate.status == IngestEntityStatus::New)
        .map(|candidate| (candidate.kind.clone(), candidate.value.clone()))
        .collect();
    for candidate in preview
        .candidates
        .iter()
        .filter(|candidate| candidate.status == IngestEntityStatus::New)
    {
        let kind = EntityKind::parse(&candidate.kind);
        let key = EntityKey::new(kind, &candidate.value);
        let mut fields = Fields::new();
        if candidate.marking != Marking::Unmarked.as_str() {
            fields.set(OBJECT_MARKING_FIELD, candidate.marking.as_str());
        }
        batch.entities.push(NewEntity {
            key,
            label: candidate.label.clone(),
            fields,
            sources: vec![source_key],
            link_to_page: false,
        });
    }
    for relationship in &preview.relationships {
        if relationship.already_present {
            continue;
        }
        let from_new = new_keys.contains(&(
            relationship.from_kind.clone(),
            relationship.from_value.clone(),
        ));
        let to_new =
            new_keys.contains(&(relationship.to_kind.clone(), relationship.to_value.clone()));
        if !from_new && !to_new {
            continue;
        }
        let from = EntityKey::new(
            EntityKind::parse(&relationship.from_kind),
            &relationship.from_value,
        );
        let to = EntityKey::new(
            EntityKind::parse(&relationship.to_kind),
            &relationship.to_value,
        );
        // Existing endpoints stay unmerged: include them only as relationship keys so
        // apply can resolve the already-stored identity without rewriting provenance.
        if !from_new {
            push_existing_endpoint(&mut batch, from.clone(), source_key);
        }
        if !to_new {
            push_existing_endpoint(&mut batch, to.clone(), source_key);
        }
        let kind = normalize_relationship_kind(&relationship.relation);
        batch.relate(&from, &kind, &to, Some(source_key));
    }
    batch.summary = format!(
        "STIX 2.1 import (EXT): {} new entit(y/ies), {} relationship(s); {} potential duplicate(s) left unmerged",
        preview
            .candidates
            .iter()
            .filter(|candidate| candidate.status == IngestEntityStatus::New)
            .count(),
        preview
            .relationships
            .iter()
            .filter(|relationship| !relationship.already_present)
            .count(),
        preview.potential_duplicates.len()
    );
    Ok(batch)
}

/// Serializes a request bundle field that may be a JSON object or a JSON string.
pub fn bundle_payload_text(value: &Value) -> Result<String, StixStudioError> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if value.is_object() {
        return serde_json::to_string(value)
            .map_err(|error| StixStudioError::new(format!("STIX JSON is invalid: {error}")));
    }
    Err(StixStudioError::new(
        "STIX bundle must be a JSON object or a JSON string",
    ))
}

fn summarize_bundle(
    bundle: &Value,
    redaction: Option<&RedactionManifest>,
    max_marking: Option<Marking>,
    case_marking: Marking,
) -> StixPreviewSummary {
    let mut counts_by_type = BTreeMap::new();
    let objects = bundle
        .get("objects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for object in &objects {
        let type_name = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        *counts_by_type.entry(type_name).or_insert(0) += 1;
    }
    let applied = max_marking.unwrap_or(case_marking);
    StixPreviewSummary {
        total_objects: objects.len() as u64,
        counts_by_type,
        redacted_entities_omitted: redaction
            .map(|manifest| manifest.counts.entities)
            .unwrap_or(0),
        max_marking_applied: applied.as_str().to_string(),
        tlp_compliant: true,
    }
}

fn extract_indicator_rows(bundle: &Value, data: &InvestigationData) -> Vec<StixIndicatorRow> {
    let refs: HashMap<String, (Uuid, String)> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| {
            (
                entity.short_ref().to_string(),
                (entity.id, entity.provenance.badge().to_string()),
            )
        })
        .collect();
    let mut rows = Vec::new();
    let Some(objects) = bundle.get("objects").and_then(Value::as_array) else {
        return rows;
    };
    for object in objects {
        let stix_type = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_indicator_or_observable(stix_type) {
            continue;
        }
        let stix_id = object
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let value = object_value(object);
        let pattern = object
            .get("pattern")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| value.clone())
            .or_else(|| pattern.clone())
            .unwrap_or_else(|| stix_id.clone());
        let marking = object
            .get("x_osint_marking")
            .and_then(Value::as_str)
            .unwrap_or(Marking::Unmarked.as_str())
            .to_string();
        let short_ref = object
            .get("x_osint_ref")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let (entity_id, provenance) = refs
            .get(short_ref)
            .map(|(id, badge)| (Some(*id), badge.clone()))
            .unwrap_or_else(|| {
                (
                    None,
                    object
                        .get("x_osint_provenance")
                        .and_then(Value::as_str)
                        .unwrap_or("EXT")
                        .to_string(),
                )
            });
        rows.push(StixIndicatorRow {
            stix_id,
            stix_type: stix_type.to_string(),
            name,
            pattern,
            value,
            marking,
            entity_id,
            provenance,
        });
    }
    rows.sort_by(|left, right| left.stix_id.cmp(&right.stix_id));
    rows
}

fn is_indicator_or_observable(stix_type: &str) -> bool {
    matches!(
        stix_type,
        "indicator"
            | "domain-name"
            | "ipv4-addr"
            | "ipv6-addr"
            | "email-addr"
            | "url"
            | "user-account"
            | "file"
            | "artifact"
            | "x509-certificate"
            | "autonomous-system"
            | "hostname"
    )
}

fn object_value(object: &Value) -> Option<String> {
    object
        .get("value")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| {
            object
                .get("user_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .or_else(|| {
            object
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
}

fn bundle_objects(value: &Value) -> Vec<&Value> {
    value
        .get("objects")
        .and_then(Value::as_array)
        .map(|objects| objects.iter().collect())
        .unwrap_or_default()
}

fn collect_marking_definitions(objects: &[&Value]) -> HashMap<String, Marking> {
    let mut defs = HashMap::new();
    for object in objects {
        if object.get("type").and_then(Value::as_str) != Some("marking-definition") {
            continue;
        }
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(marking) = parse_marking_definition(object) {
            defs.insert(id.to_string(), marking);
        }
    }
    defs
}

fn parse_marking_definition(object: &Value) -> Option<Marking> {
    if let Some(custom) = object.get("x_osint_marking").and_then(Value::as_str)
        && let Ok(parsed) = Marking::parse(custom)
    {
        return Some(parsed);
    }
    if let Some(id) = object.get("id").and_then(Value::as_str)
        && let Some(marking) = marking_from_stix_id(id)
    {
        return Some(marking);
    }
    let definition = object.get("definition")?;
    if let Some(tlp) = definition.get("tlp").and_then(Value::as_str) {
        return Marking::parse(tlp).ok();
    }
    object
        .get("name")
        .and_then(Value::as_str)
        .and_then(|name| Marking::parse(name).ok())
}

fn marking_from_object(
    object: &Value,
    defs: &HashMap<String, Marking>,
    default_marking: Marking,
) -> Marking {
    let mut marking = Marking::Unmarked;
    if let Some(custom) = object.get("x_osint_marking").and_then(Value::as_str)
        && let Ok(parsed) = Marking::parse(custom)
    {
        marking = marking.restrict(parsed);
    }
    if let Some(refs) = object.get("object_marking_refs").and_then(Value::as_array) {
        for value in refs {
            let Some(id) = value.as_str() else {
                continue;
            };
            if let Some(&defined) = defs.get(id) {
                marking = marking.restrict(defined);
            } else if let Some(from_id) = marking_from_stix_id(id) {
                marking = marking.restrict(from_id);
            }
        }
    }
    if marking == Marking::Unmarked {
        default_marking
    } else {
        marking
    }
}

struct StixObjectIndex {
    by_kind_value: HashMap<(String, String), (String, String, String)>,
}

fn index_stix_objects(
    objects: &[&Value],
    defs: &HashMap<String, Marking>,
    default_marking: Marking,
) -> StixObjectIndex {
    let mut by_kind_value = HashMap::new();
    for object in objects {
        let stix_type = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some((kind, value)) = stix_kind_value(object) else {
            continue;
        };
        let stix_id = object
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let marking = marking_from_object(object, defs, default_marking);
        by_kind_value.insert(
            (kind, value),
            (stix_id, stix_type.to_string(), marking.as_str().to_string()),
        );
    }
    StixObjectIndex { by_kind_value }
}

fn stix_kind_value(object: &Value) -> Option<(String, String)> {
    let type_name = object.get("type").and_then(Value::as_str)?;
    let (kind, raw) = match type_name {
        "domain-name" => (EntityKind::Domain, json_str(object, "value")?),
        "hostname" => (EntityKind::Hostname, json_str(object, "value")?),
        "ipv4-addr" | "ipv6-addr" => (EntityKind::Ip, json_str(object, "value")?),
        "email-addr" => (EntityKind::Email, json_str(object, "value")?),
        "url" => (EntityKind::Url, json_str(object, "value")?),
        "identity" | "organization" | "person" | "threat-actor" => {
            let name = json_str(object, "name")?;
            let class = json_str(object, "identity_class").unwrap_or_default();
            let kind = if type_name == "person"
                || type_name == "threat-actor"
                || class.eq_ignore_ascii_case("individual")
            {
                EntityKind::Person
            } else {
                EntityKind::Organization
            };
            (kind, name)
        }
        "malware" | "infrastructure" => (EntityKind::Unknown, json_str(object, "name")?),
        _ => return None,
    };
    let key = EntityKey::new(kind, &raw);
    Some((key.kind.as_str().to_string(), key.value))
}

fn json_str(object: &Value, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn candidate_from_preview(
    entity: &IngestEntityPreview,
    index: &StixObjectIndex,
) -> StixImportCandidate {
    let lookup = index
        .by_kind_value
        .get(&(entity.kind.clone(), entity.value.clone()));
    let marking = lookup
        .map(|(_, _, marking)| marking.clone())
        .unwrap_or_else(|| entity.marking.clone());
    StixImportCandidate {
        kind: entity.kind.clone(),
        value: entity.value.clone(),
        label: entity.label.clone(),
        marking,
        provenance: Provenance::External.badge().to_string(),
        status: entity.status,
        potential_duplicate: entity.status == IngestEntityStatus::Existing,
        existing_id: entity.existing_id,
        existing_ref: entity.existing_ref.clone(),
        stix_id: lookup.map(|(id, _, _)| id.clone()),
        stix_type: lookup.map(|(_, stix_type, _)| stix_type.clone()),
    }
}

fn skipped_objects(objects: &[&Value]) -> Vec<StixSkippedObject> {
    let mut skipped = Vec::new();
    for object in objects {
        let stix_type = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if is_supported_import_type(stix_type) {
            continue;
        }
        skipped.push(StixSkippedObject {
            stix_type: if stix_type.is_empty() {
                "unknown".into()
            } else {
                stix_type.to_string()
            },
            stix_id: object
                .get("id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            reason: format!("unsupported STIX object type {stix_type}"),
        });
    }
    skipped.sort_by_key(|item| (item.stix_type.clone(), item.stix_id.clone()));
    skipped
}

fn is_supported_import_type(stix_type: &str) -> bool {
    matches!(
        stix_type,
        "indicator"
            | "observed-data"
            | "malware"
            | "identity"
            | "threat-actor"
            | "organization"
            | "person"
            | "infrastructure"
            | "domain-name"
            | "hostname"
            | "ipv4-addr"
            | "ipv6-addr"
            | "email-addr"
            | "url"
            | "user-account"
            | "autonomous-system"
            | "file"
            | "x509-certificate"
            | "relationship"
            | "bundle"
            | "marking-definition"
            | ""
    )
}

fn push_existing_endpoint(batch: &mut EvidenceBatch, key: EntityKey, source_key: usize) {
    if batch.entities.iter().any(|entity| entity.key == key) {
        return;
    }
    batch.entities.push(NewEntity {
        key,
        label: None,
        fields: Fields::new(),
        sources: vec![source_key],
        link_to_page: false,
    });
}

fn normalize_source_label(source_label: &str) -> Result<String, StixStudioError> {
    let label = source_label.trim();
    if label.is_empty() {
        return Ok("stix-interop-studio".into());
    }
    if label.chars().count() > 256 {
        return Err(StixStudioError::new("source_label exceeds 256 characters"));
    }
    Ok(label.to_string())
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Rejects COL / AI provenance claims on STIX studio import.
pub fn lock_stix_import_provenance(raw: Option<&str>) -> Result<Provenance, StixStudioError> {
    let value = raw
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .unwrap_or("external");
    match value.to_ascii_lowercase().as_str() {
        "external" | "ext" => Ok(Provenance::External),
        "collected" | "collector" | "col" => Err(StixStudioError::new(
            "STIX import cannot claim collected provenance (COL); imported objects are EXT",
        )),
        "agent" | "ai" => Err(StixStudioError::new(
            "STIX import cannot claim agent provenance (AI); imported objects are EXT",
        )),
        "analyst" | "anl" | "analytical" => Err(StixStudioError::new(
            "STIX studio import is locked to EXT provenance",
        )),
        other => Err(StixStudioError::new(format!(
            "unknown STIX import provenance {other:?}; studio import is locked to EXT"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entity, Fields, Investigation, Provenance, now};
    use serde_json::json;

    fn sample_entity(
        investigation_id: Uuid,
        seq: i64,
        value: &str,
        provenance: Provenance,
        marking: Marking,
    ) -> Entity {
        let timestamp = now();
        let mut fields = Fields::new();
        fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        Entity {
            id: Uuid::from_u128(seq as u128 + 10),
            investigation_id,
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn sample_data() -> InvestigationData {
        let timestamp = now();
        let investigation = Investigation {
            id: Uuid::from_u128(42),
            name: "STIX Studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpGreen,
            created_at: timestamp,
            updated_at: timestamp,
        };
        let mut data = InvestigationData::empty(investigation);
        data.entities.push(sample_entity(
            data.investigation.id,
            1,
            "visible.example",
            Provenance::Collected,
            Marking::TlpGreen,
        ));
        data.entities.push(sample_entity(
            data.investigation.id,
            2,
            "secret.example",
            Provenance::Analyst,
            Marking::TlpRed,
        ));
        data
    }

    #[test]
    fn preview_redacts_above_ceiling_and_counts_types() {
        let data = sample_data();
        let report = build_stix_preview(
            &data,
            &StixPreviewOptions {
                max_marking: Some(Marking::TlpGreen),
            },
        );
        assert_eq!(report.bundle["type"], "bundle");
        assert_eq!(report.bundle["spec_version"], "2.1");
        assert!(report.summary.tlp_compliant);
        assert_eq!(report.summary.max_marking_applied, "tlp:green");
        assert!(report.summary.redacted_entities_omitted >= 1);
        let encoded = report.bundle.to_string();
        assert!(encoded.contains("visible.example"));
        assert!(!encoded.contains("secret.example"));
        assert!(
            report
                .indicators
                .iter()
                .any(|row| row.value.as_deref() == Some("visible.example"))
        );
        assert!(
            !report
                .indicators
                .iter()
                .any(|row| row.value.as_deref() == Some("secret.example"))
        );
    }

    #[test]
    fn import_preview_is_zero_writeback_ext_and_flags_duplicates() {
        let data = sample_data();
        let payload = json!({
            "type": "bundle",
            "id": "bundle--studio",
            "spec_version": "2.1",
            "objects": [
                {
                    "type": "marking-definition",
                    "id": "marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da",
                    "spec_version": "2.1",
                    "definition_type": "tlp",
                    "definition": { "tlp": "green" }
                },
                {
                    "type": "domain-name",
                    "id": "domain-name--dup",
                    "spec_version": "2.1",
                    "value": "visible.example",
                    "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
                },
                {
                    "type": "domain-name",
                    "id": "domain-name--new",
                    "spec_version": "2.1",
                    "value": "fresh-stix.example",
                    "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
                },
                {
                    "type": "campaign",
                    "id": "campaign--skip",
                    "spec_version": "2.1",
                    "name": "skip me"
                }
            ]
        })
        .to_string();
        let preview =
            plan_stix_import(&data, &payload, "unit-stix", Marking::TlpClear).expect("preview");
        assert!(preview.zero_writeback);
        assert_eq!(preview.provenance, "external");
        assert!(preview.never_auto_merge);
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.provenance == "EXT")
        );
        assert!(
            preview
                .potential_duplicates
                .iter()
                .any(|candidate| candidate.value == "visible.example")
        );
        assert!(
            preview
                .candidates
                .iter()
                .any(|candidate| candidate.value == "fresh-stix.example"
                    && candidate.status == IngestEntityStatus::New)
        );
        assert!(
            preview
                .skipped
                .iter()
                .any(|item| item.stix_type == "campaign")
        );
        let fresh = preview
            .candidates
            .iter()
            .find(|candidate| candidate.value == "fresh-stix.example");
        assert!(fresh.is_some());
        if let Some(candidate) = fresh {
            assert_eq!(candidate.marking, "tlp:green");
        }
    }

    #[test]
    fn rejects_non_stix_21_and_malformed_json() {
        let malformed = validate_stix21_bundle("{not json");
        assert!(malformed.is_err());
        let stix1 =
            validate_stix21_bundle(r#"{"type":"bundle","spec_version":"2.0","objects":[]}"#);
        assert!(stix1.is_err());
        let not_bundle = validate_stix21_bundle(r#"{"type":"indicator","spec_version":"2.1"}"#);
        assert!(not_bundle.is_err());
    }

    #[test]
    fn commit_batch_omits_duplicate_rewrites_and_locks_ext() {
        let data = sample_data();
        let payload = json!({
            "type": "bundle",
            "id": "bundle--commit",
            "spec_version": "2.1",
            "objects": [
                {"type": "domain-name", "id": "domain-name--dup", "spec_version": "2.1", "value": "visible.example"},
                {"type": "ipv4-addr", "id": "ipv4-addr--new", "spec_version": "2.1", "value": "198.51.100.9"},
                {"type": "relationship", "id": "relationship--1", "spec_version": "2.1",
                 "relationship_type": "resolves-to", "source_ref": "domain-name--dup", "target_ref": "ipv4-addr--new"}
            ]
        })
        .to_string();
        let preview =
            plan_stix_import(&data, &payload, "commit-stix", Marking::Unmarked).expect("plan");
        let batch = build_stix_import_batch(&preview, &payload, Some("abc".into())).expect("batch");
        assert_eq!(batch.sources[0].provenance, Provenance::External);
        assert!(
            batch
                .entities
                .iter()
                .any(|entity| entity.key.value == "198.51.100.9")
        );
        let duplicate = batch
            .entities
            .iter()
            .find(|entity| entity.key.value == "visible.example");
        if let Some(existing) = duplicate {
            assert!(existing.fields.is_empty());
        }
        assert!(!batch.relationships.is_empty());
    }

    #[test]
    fn provenance_lock_rejects_col_and_ai() {
        assert!(lock_stix_import_provenance(Some("collected")).is_err());
        assert!(lock_stix_import_provenance(Some("agent")).is_err());
        assert_eq!(
            lock_stix_import_provenance(None).ok(),
            Some(Provenance::External)
        );
    }
}
