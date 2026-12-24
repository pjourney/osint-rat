//! Structured evidence ingestion planner (CSV / JSON / STIX 2.1).
//!
//! Pure, deterministic, and side-effect free: parses analyst-supplied payloads, classifies
//! entities against an existing [`InvestigationData`] snapshot, optionally runs schema
//! conformance on a simulated merge, and builds an [`EvidenceBatch`] for commit. Never
//! fetches the network, never shells out, and never panics on malformed input.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::batch::{EntityKey, EvidenceBatch, NewEntity, NewSource};
use super::common::{Confidence, Fields, Provenance, now};
use super::entity::{Entity, EntityKind};
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::relationship::{Relationship, normalize_relationship_kind};
use super::schema::{SchemaValidationOptions, validate_investigation_schema};
use super::source::SourceKind;
use super::workspace::InvestigationData;

/// Hard cap on ingest payload size (matches the API body limit).
pub const MAX_INGEST_PAYLOAD_BYTES: usize = 1024 * 1024;
/// Maximum distinct entities accepted from one payload.
pub const MAX_INGEST_ENTITIES: usize = 500;
/// Maximum relationships accepted from one payload.
pub const MAX_INGEST_RELATIONSHIPS: usize = 1000;
/// Cap on entity value length after trim.
const MAX_VALUE_CHARS: usize = 2048;

/// Supported structured ingest formats for the Import Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuredIngestFormat {
    Csv,
    Json,
    Stix,
}

impl StructuredIngestFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Stix => "stix",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StructuredIngestError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "csv" => Ok(Self::Csv),
            "json" => Ok(Self::Json),
            "stix" | "stix2" | "stix2.1" | "stix_2.1" => Ok(Self::Stix),
            other => Err(StructuredIngestError::new(format!(
                "unknown ingest format {other:?}; use csv, json, or stix"
            ))),
        }
    }
}

/// Options for [`plan_structured_ingest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredIngestOptions {
    pub format: StructuredIngestFormat,
    pub payload: String,
    pub source_label: String,
    pub provenance: Provenance,
    pub default_marking: Marking,
}

/// Fatal planner error (invalid envelope, oversized payload, unsupported provenance).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredIngestError {
    pub message: String,
}

impl StructuredIngestError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for StructuredIngestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for StructuredIngestError {}

/// Whether a planned entity is new or already present by canonical kind+value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestEntityStatus {
    New,
    Existing,
}

/// One entity row in a dry-run / commit preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IngestEntityPreview {
    pub kind: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub marking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub status: IngestEntityStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_ref: Option<String>,
}

/// One relationship row in a dry-run / commit preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IngestRelationshipPreview {
    pub from_kind: String,
    pub from_value: String,
    pub relation: String,
    pub to_kind: String,
    pub to_value: String,
    pub marking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// True when an identical (from, relation, to) edge already exists in the case.
    pub already_present: bool,
}

/// A per-row parse / validation failure with optional 1-based line number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestRowError {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    pub message: String,
}

/// Full dry-run report returned by preview (and reused by commit planning).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IngestPreviewReport {
    pub format: String,
    pub source_label: String,
    pub provenance: String,
    pub new_entities: Vec<IngestEntityPreview>,
    pub existing_entities: Vec<IngestEntityPreview>,
    pub new_relationships: Vec<IngestRelationshipPreview>,
    pub row_errors: Vec<IngestRowError>,
    pub skipped_warnings: Vec<String>,
    pub schema_warnings: Vec<String>,
}

impl IngestPreviewReport {
    /// True when commit would create at least one entity or relationship.
    pub fn has_new_work(&self) -> bool {
        !self.new_entities.is_empty()
            || self
                .new_relationships
                .iter()
                .any(|relationship| !relationship.already_present)
    }

    /// True when the planner found blocking row errors.
    pub fn has_row_errors(&self) -> bool {
        !self.row_errors.is_empty()
    }
}

/// Result of a successful commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IngestCommitReport {
    pub created_entities: usize,
    pub matched_existing_entities: usize,
    pub created_relationships: usize,
    pub source_id: Uuid,
    pub entity_refs: Vec<IngestEntityRef>,
    pub format: String,
    pub source_label: String,
    pub provenance: String,
    pub skipped_warnings: Vec<String>,
    pub schema_warnings: Vec<String>,
}

/// A created or matched entity citation for the UI jump chips.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestEntityRef {
    pub id: Uuid,
    pub short_ref: String,
    pub kind: String,
    pub value: String,
    pub status: IngestEntityStatus,
}

/// Parses ingest provenance: only `external` (EXT) or `analyst` (ANL). Defaults to EXT.
///
/// Rejects `collected` / COL and `agent` / AI so structured feeds are never relabelled as
/// collected fact and AI inference is never written as fact.
pub fn parse_ingest_provenance(raw: Option<&str>) -> Result<Provenance, StructuredIngestError> {
    let value = raw
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .unwrap_or("external");
    let lowered = value.to_ascii_lowercase();
    match lowered.as_str() {
        "external" | "ext" | "original" => Ok(Provenance::External),
        "analyst" | "anl" | "human" | "user" => Ok(Provenance::Analyst),
        "collected" | "collector" | "auto" | "col" => Err(StructuredIngestError::new(
            "structured ingest cannot claim collected provenance (COL); use EXT or ANL",
        )),
        "agent" | "ai" => Err(StructuredIngestError::new(
            "structured ingest cannot claim agent provenance (AI); use EXT or ANL",
        )),
        "analytical" => Err(StructuredIngestError::new(
            "structured ingest cannot claim analytical provenance; use EXT or ANL",
        )),
        other => Err(StructuredIngestError::new(format!(
            "unknown ingest provenance {other:?}; use external (EXT) or analyst (ANL)"
        ))),
    }
}

/// Plans a structured ingest without mutating storage.
pub fn plan_structured_ingest(
    data: &InvestigationData,
    options: &StructuredIngestOptions,
) -> Result<IngestPreviewReport, StructuredIngestError> {
    validate_options(options)?;
    let mut parsed = match options.format {
        StructuredIngestFormat::Csv => {
            parse_csv_payload(&options.payload, options.default_marking)?
        }
        StructuredIngestFormat::Json => {
            parse_json_payload(&options.payload, options.default_marking)?
        }
        StructuredIngestFormat::Stix => {
            parse_stix_payload(&options.payload, options.default_marking)?
        }
    };
    enforce_count_caps(&mut parsed)?;
    let classified = classify_against_case(data, parsed, options.default_marking);
    let schema_warnings = run_schema_preview(data, &classified);
    Ok(IngestPreviewReport {
        format: options.format.as_str().to_string(),
        source_label: options.source_label.trim().to_string(),
        provenance: options.provenance.as_str().to_string(),
        new_entities: classified
            .entities
            .iter()
            .filter(|entity| entity.status == IngestEntityStatus::New)
            .cloned()
            .collect(),
        existing_entities: classified
            .entities
            .iter()
            .filter(|entity| entity.status == IngestEntityStatus::Existing)
            .cloned()
            .collect(),
        new_relationships: classified.relationships,
        row_errors: classified.row_errors,
        skipped_warnings: classified.skipped_warnings,
        schema_warnings,
    })
}

/// Builds an [`EvidenceBatch`] from a successful plan (new entities + new relationships only).
pub fn build_ingest_batch(
    report: &IngestPreviewReport,
    options: &StructuredIngestOptions,
    content_hash: Option<String>,
) -> Result<EvidenceBatch, StructuredIngestError> {
    if report.has_row_errors() {
        return Err(StructuredIngestError::new(
            "cannot commit structured ingest while row_errors are present",
        ));
    }
    if !report.has_new_work() {
        return Err(StructuredIngestError::new(
            "structured ingest has nothing new to commit",
        ));
    }
    validate_options(options)?;
    let mut batch = EvidenceBatch::new();
    let source_kind = match options.format {
        StructuredIngestFormat::Stix => SourceKind::Stix,
        StructuredIngestFormat::Csv | StructuredIngestFormat::Json => SourceKind::Document,
    };
    let label = options.source_label.trim();
    let title = if label.is_empty() {
        format!("Structured ingest ({})", options.format.as_str())
    } else {
        label.to_string()
    };
    let mut source = NewSource::external(
        source_kind,
        &format!("ingest:{}", options.format.as_str()),
        title,
    );
    source.provenance = options.provenance;
    source.content = truncate_chars(&options.payload, 32 * 1024);
    source.content_hash = content_hash;
    source.fields.push("ingest_format", options.format.as_str());
    source.fields.push("source_label", label);
    let source_key = batch.add_source(source);
    for entity in report
        .new_entities
        .iter()
        .chain(report.existing_entities.iter())
    {
        let kind = EntityKind::parse(&entity.kind);
        let key = EntityKey::new(kind, &entity.value);
        if let Some(existing) = batch.entities.iter_mut().find(|item| item.key == key) {
            if !existing.sources.contains(&source_key) {
                existing.sources.push(source_key);
            }
            continue;
        }
        let mut fields = Fields::new();
        if entity.marking != Marking::Unmarked.as_str() {
            fields.set(OBJECT_MARKING_FIELD, entity.marking.as_str());
        }
        batch.entities.push(NewEntity {
            key: key.clone(),
            label: entity.label.clone(),
            fields,
            sources: vec![source_key],
            link_to_page: false,
        });
        if let Some(notes) = entity
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            batch.set_field(&key, "notes", notes);
        }
    }
    for relationship in &report.new_relationships {
        if relationship.already_present {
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
        let kind = normalize_relationship_kind(&relationship.relation);
        batch.relate(&from, &kind, &to, Some(source_key));
    }
    // Ensure new-only entities are still present when relationships referenced existing ones.
    for entity in &report.new_entities {
        let key = EntityKey::new(EntityKind::parse(&entity.kind), &entity.value);
        if batch.entities.iter().any(|item| item.key == key) {
            continue;
        }
        let mut fields = Fields::new();
        if entity.marking != Marking::Unmarked.as_str() {
            fields.set(OBJECT_MARKING_FIELD, entity.marking.as_str());
        }
        batch.entities.push(NewEntity {
            key,
            label: entity.label.clone(),
            fields,
            sources: vec![source_key],
            link_to_page: false,
        });
    }
    // Drop existing-only entities that were only added to resolve relationship endpoints
    // when they already exist — upsert is fine and links the source.
    batch.summary = format!(
        "Structured ingest ({}): {} new entit(y/ies), {} relationship(s)",
        options.format.as_str(),
        report.new_entities.len(),
        report
            .new_relationships
            .iter()
            .filter(|item| !item.already_present)
            .count()
    );
    Ok(batch)
}

fn validate_options(options: &StructuredIngestOptions) -> Result<(), StructuredIngestError> {
    if options.payload.len() > MAX_INGEST_PAYLOAD_BYTES {
        return Err(StructuredIngestError::new(format!(
            "ingest payload is {} bytes; maximum is {MAX_INGEST_PAYLOAD_BYTES} bytes",
            options.payload.len()
        )));
    }
    match options.provenance {
        Provenance::External | Provenance::Analyst => {}
        Provenance::Collected => {
            return Err(StructuredIngestError::new(
                "structured ingest cannot claim collected provenance (COL); use EXT or ANL",
            ));
        }
        Provenance::Agent => {
            return Err(StructuredIngestError::new(
                "structured ingest cannot claim agent provenance (AI); use EXT or ANL",
            ));
        }
        Provenance::Analytical => {
            return Err(StructuredIngestError::new(
                "structured ingest cannot claim analytical provenance; use EXT or ANL",
            ));
        }
    }
    if options.source_label.trim().is_empty() {
        return Err(StructuredIngestError::new(
            "source_label is required for structured ingest",
        ));
    }
    if options.source_label.chars().count() > 256 {
        return Err(StructuredIngestError::new(
            "source_label exceeds 256 characters",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
struct ParsedPayload {
    entities: Vec<ParsedEntity>,
    relationships: Vec<ParsedRelationship>,
    row_errors: Vec<IngestRowError>,
    skipped_warnings: Vec<String>,
}

#[derive(Clone, Debug)]
struct ParsedEntity {
    kind: EntityKind,
    value: String,
    label: Option<String>,
    marking: Marking,
    notes: Option<String>,
}

#[derive(Clone, Debug)]
struct ParsedRelationship {
    from: EntityKey,
    relation: String,
    to: EntityKey,
    marking: Marking,
    notes: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ClassifiedPayload {
    entities: Vec<IngestEntityPreview>,
    relationships: Vec<IngestRelationshipPreview>,
    row_errors: Vec<IngestRowError>,
    skipped_warnings: Vec<String>,
}

fn enforce_count_caps(parsed: &mut ParsedPayload) -> Result<(), StructuredIngestError> {
    if parsed.entities.len() > MAX_INGEST_ENTITIES {
        return Err(StructuredIngestError::new(format!(
            "ingest declares {} entities; maximum is {MAX_INGEST_ENTITIES}",
            parsed.entities.len()
        )));
    }
    if parsed.relationships.len() > MAX_INGEST_RELATIONSHIPS {
        return Err(StructuredIngestError::new(format!(
            "ingest declares {} relationships; maximum is {MAX_INGEST_RELATIONSHIPS}",
            parsed.relationships.len()
        )));
    }
    Ok(())
}

fn classify_against_case(
    data: &InvestigationData,
    parsed: ParsedPayload,
    default_marking: Marking,
) -> ClassifiedPayload {
    let existing_by_key: HashMap<(String, String), &Entity> = data
        .entities
        .iter()
        .map(|entity| {
            (
                (entity.kind.as_str().to_string(), entity.value.to_string()),
                entity,
            )
        })
        .collect();
    let existing_rels: HashSet<(Uuid, String, Uuid)> = data
        .relationships
        .iter()
        .map(|relationship| {
            (
                relationship.from_id,
                normalize_relationship_kind(&relationship.kind),
                relationship.to_id,
            )
        })
        .collect();
    let mut classified = ClassifiedPayload {
        row_errors: parsed.row_errors,
        skipped_warnings: parsed.skipped_warnings,
        ..ClassifiedPayload::default()
    };
    let mut seen_keys: HashSet<(String, String)> = HashSet::new();
    for entity in parsed.entities {
        let kind_key = entity.kind.as_str().to_string();
        let value = entity.value.clone();
        let map_key = (kind_key.clone(), value.clone());
        if !seen_keys.insert(map_key.clone()) {
            continue;
        }
        let marking = if entity.marking == Marking::Unmarked {
            default_marking
        } else {
            entity.marking
        };
        if let Some(existing) = existing_by_key.get(&map_key) {
            classified.entities.push(IngestEntityPreview {
                kind: kind_key,
                value,
                label: non_empty_opt(entity.label.or_else(|| {
                    if existing.label.trim().is_empty() {
                        None
                    } else {
                        Some(existing.label.clone())
                    }
                })),
                marking: marking.as_str().to_string(),
                notes: entity.notes,
                status: IngestEntityStatus::Existing,
                existing_id: Some(existing.id),
                existing_ref: Some(existing.short_ref().to_string()),
            });
        } else {
            classified.entities.push(IngestEntityPreview {
                kind: kind_key,
                value,
                label: entity.label,
                marking: marking.as_str().to_string(),
                notes: entity.notes,
                status: IngestEntityStatus::New,
                existing_id: None,
                existing_ref: None,
            });
        }
    }
    let id_by_key: HashMap<(String, String), Uuid> = existing_by_key
        .iter()
        .map(|((kind, value), entity)| ((kind.clone(), value.clone()), entity.id))
        .collect();
    let mut seen_rels: HashSet<(String, String, String, String, String)> = HashSet::new();
    for relationship in parsed.relationships {
        let from_kind = relationship.from.kind.as_str().to_string();
        let to_kind = relationship.to.kind.as_str().to_string();
        let relation = normalize_relationship_kind(&relationship.relation);
        let dedupe_key = (
            from_kind.clone(),
            relationship.from.value.clone(),
            relation.clone(),
            to_kind.clone(),
            relationship.to.value.clone(),
        );
        if !seen_rels.insert(dedupe_key) {
            continue;
        }
        let already_present = match (
            id_by_key.get(&(from_kind.clone(), relationship.from.value.clone())),
            id_by_key.get(&(to_kind.clone(), relationship.to.value.clone())),
        ) {
            (Some(from_id), Some(to_id)) => {
                existing_rels.contains(&(*from_id, relation.clone(), *to_id))
            }
            _ => false,
        };
        let marking = if relationship.marking == Marking::Unmarked {
            default_marking
        } else {
            relationship.marking
        };
        classified.relationships.push(IngestRelationshipPreview {
            from_kind,
            from_value: relationship.from.value,
            relation,
            to_kind,
            to_value: relationship.to.value,
            marking: marking.as_str().to_string(),
            notes: relationship.notes,
            already_present,
        });
    }
    classified
}

fn run_schema_preview(data: &InvestigationData, classified: &ClassifiedPayload) -> Vec<String> {
    let Some(schema) = data.ontology_schema.as_ref() else {
        return Vec::new();
    };
    let mut simulated = data.clone();
    let investigation_id = data.investigation.id;
    let mut next_seq = simulated
        .entities
        .iter()
        .map(|entity| entity.seq)
        .max()
        .unwrap_or(0)
        + 1;
    let mut id_by_key: HashMap<(String, String), Uuid> = simulated
        .entities
        .iter()
        .map(|entity| {
            (
                (entity.kind.as_str().to_string(), entity.value.clone()),
                entity.id,
            )
        })
        .collect();
    let stamp = now();
    for entity in &classified.entities {
        if entity.status != IngestEntityStatus::New {
            continue;
        }
        let kind = EntityKind::parse(&entity.kind);
        let id = Uuid::new_v4();
        let mut fields = Fields::new();
        if entity.marking != Marking::Unmarked.as_str() {
            fields.set(OBJECT_MARKING_FIELD, entity.marking.as_str());
        }
        simulated.entities.push(Entity {
            id,
            investigation_id,
            seq: next_seq,
            kind: kind.clone(),
            value: entity.value.clone(),
            label: entity.label.clone().unwrap_or_default(),
            notes: entity.notes.clone().unwrap_or_default(),
            provenance: Provenance::External,
            fields,
            source_ids: Vec::new(),
            created_at: stamp,
            updated_at: stamp,
        });
        id_by_key.insert((kind.as_str().to_string(), entity.value.clone()), id);
        next_seq += 1;
    }
    let mut rel_seq = simulated
        .relationships
        .iter()
        .map(|relationship| relationship.seq)
        .max()
        .unwrap_or(0)
        + 1;
    for relationship in &classified.relationships {
        if relationship.already_present {
            continue;
        }
        let Some(from_id) = id_by_key
            .get(&(
                relationship.from_kind.clone(),
                relationship.from_value.clone(),
            ))
            .copied()
        else {
            continue;
        };
        let Some(to_id) = id_by_key
            .get(&(relationship.to_kind.clone(), relationship.to_value.clone()))
            .copied()
        else {
            continue;
        };
        simulated.relationships.push(Relationship {
            id: Uuid::new_v4(),
            investigation_id,
            seq: rel_seq,
            from_id,
            to_id,
            kind: relationship.relation.clone(),
            provenance: Provenance::External,
            confidence: Confidence::High,
            notes: relationship.notes.clone().unwrap_or_default(),
            source_ids: Vec::new(),
            created_at: stamp,
            valid_from: None,
            valid_to: None,
        });
        rel_seq += 1;
    }
    let report =
        validate_investigation_schema(&simulated, schema, &SchemaValidationOptions::default());
    report
        .violations
        .into_iter()
        .map(|violation| {
            let key = violation
                .key
                .as_deref()
                .map(|value| format!(" key={value}"))
                .unwrap_or_default();
            format!(
                "{} ({}){key}: {}",
                violation.kind.as_str(),
                violation.severity.as_str(),
                violation.detail
            )
        })
        .collect()
}

fn parse_csv_payload(
    payload: &str,
    default_marking: Marking,
) -> Result<ParsedPayload, StructuredIngestError> {
    let rows = parse_csv(payload)?;
    if rows.is_empty() {
        return Err(StructuredIngestError::new("CSV payload has no rows"));
    }
    let header = &rows[0];
    let kind_idx = find_header(header, &["kind", "type"]).ok_or_else(|| {
        StructuredIngestError::new("CSV header must include a kind (or type) column")
    })?;
    let value_idx = find_header(header, &["value", "observable", "indicator"])
        .ok_or_else(|| StructuredIngestError::new("CSV header must include a value column"))?;
    let label_idx = find_header(header, &["label", "name"]);
    let marking_idx = find_header(header, &["marking", "tlp"]);
    let notes_idx = find_header(header, &["notes", "note", "comment"]);
    let known = [
        "kind",
        "type",
        "value",
        "observable",
        "indicator",
        "label",
        "name",
        "marking",
        "tlp",
        "notes",
        "note",
        "comment",
    ];
    for cell in header {
        let normalized = cell.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            continue;
        }
        if !known.iter().any(|name| *name == normalized) {
            return Err(StructuredIngestError::new(format!(
                "unknown CSV column {normalized:?}; expected kind,value[,label,marking,notes]"
            )));
        }
    }
    let mut parsed = ParsedPayload::default();
    for (offset, row) in rows.iter().skip(1).enumerate() {
        let line = offset + 2;
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let kind_raw = cell_at(row, kind_idx).unwrap_or("");
        let value_raw = cell_at(row, value_idx).unwrap_or("");
        if kind_raw.is_empty() && value_raw.is_empty() {
            continue;
        }
        if kind_raw.is_empty() {
            parsed.row_errors.push(IngestRowError {
                line: Some(line),
                message: "missing entity kind".into(),
            });
            continue;
        }
        if value_raw.is_empty() {
            parsed.row_errors.push(IngestRowError {
                line: Some(line),
                message: "missing entity value".into(),
            });
            continue;
        }
        let Some(kind) = EntityKind::parse_known(kind_raw) else {
            parsed.row_errors.push(IngestRowError {
                line: Some(line),
                message: format!("unknown entity kind {kind_raw:?}"),
            });
            continue;
        };
        if value_raw.chars().count() > MAX_VALUE_CHARS {
            parsed.row_errors.push(IngestRowError {
                line: Some(line),
                message: format!("entity value exceeds {MAX_VALUE_CHARS} characters"),
            });
            continue;
        }
        let marking = match marking_idx.and_then(|idx| cell_at(row, idx)) {
            None | Some("") => default_marking,
            Some(raw) => match Marking::parse(raw) {
                Ok(marking) => marking,
                Err(error) => {
                    parsed.row_errors.push(IngestRowError {
                        line: Some(line),
                        message: format!("invalid marking: {error}"),
                    });
                    continue;
                }
            },
        };
        let label = label_idx
            .and_then(|idx| cell_at(row, idx))
            .map(str::to_string)
            .and_then(non_empty_string);
        let notes = notes_idx
            .and_then(|idx| cell_at(row, idx))
            .map(str::to_string)
            .and_then(non_empty_string);
        let value = kind.normalize_value(value_raw);
        parsed.entities.push(ParsedEntity {
            kind,
            value,
            label,
            marking,
            notes,
        });
    }
    Ok(parsed)
}

fn parse_json_payload(
    payload: &str,
    default_marking: Marking,
) -> Result<ParsedPayload, StructuredIngestError> {
    let value: Value = serde_json::from_str(payload)
        .map_err(|error| StructuredIngestError::new(format!("JSON payload is invalid: {error}")))?;
    let mut parsed = ParsedPayload::default();
    if let Some(array) = value.as_array() {
        for (index, item) in array.iter().enumerate() {
            push_json_entity(&mut parsed, item, index + 1, default_marking);
        }
        return Ok(parsed);
    }
    let Some(object) = value.as_object() else {
        return Err(StructuredIngestError::new(
            "JSON ingest must be an object with entities/relationships or an array of entities",
        ));
    };
    if let Some(entities) = object.get("entities").and_then(Value::as_array) {
        for (index, item) in entities.iter().enumerate() {
            push_json_entity(&mut parsed, item, index + 1, default_marking);
        }
    } else if object.contains_key("kind") || object.contains_key("value") {
        push_json_entity(&mut parsed, &value, 1, default_marking);
    }
    if let Some(relationships) = object.get("relationships").and_then(Value::as_array) {
        for (index, item) in relationships.iter().enumerate() {
            push_json_relationship(&mut parsed, item, index + 1, default_marking);
        }
    }
    if parsed.entities.is_empty() && parsed.relationships.is_empty() && parsed.row_errors.is_empty()
    {
        return Err(StructuredIngestError::new(
            "JSON ingest contained no entities or relationships",
        ));
    }
    Ok(parsed)
}

fn push_json_entity(
    parsed: &mut ParsedPayload,
    item: &Value,
    line: usize,
    default_marking: Marking,
) {
    let Some(object) = item.as_object() else {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: "entity entry must be a JSON object".into(),
        });
        return;
    };
    let kind_raw = object
        .get("kind")
        .or_else(|| object.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let value_raw = object
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if kind_raw.is_empty() {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: "missing entity kind".into(),
        });
        return;
    }
    if value_raw.is_empty() {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: "missing entity value".into(),
        });
        return;
    }
    let Some(kind) = EntityKind::parse_known(kind_raw) else {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: format!("unknown entity kind {kind_raw:?}"),
        });
        return;
    };
    if value_raw.chars().count() > MAX_VALUE_CHARS {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: format!("entity value exceeds {MAX_VALUE_CHARS} characters"),
        });
        return;
    }
    let marking = match object
        .get("marking")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => default_marking,
        Some(raw) => match Marking::parse(raw) {
            Ok(marking) => marking,
            Err(error) => {
                parsed.row_errors.push(IngestRowError {
                    line: Some(line),
                    message: format!("invalid marking: {error}"),
                });
                return;
            }
        },
    };
    let label = object
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let notes = object
        .get("notes")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let value = kind.normalize_value(value_raw);
    parsed.entities.push(ParsedEntity {
        kind,
        value,
        label,
        marking,
        notes,
    });
}

fn push_json_relationship(
    parsed: &mut ParsedPayload,
    item: &Value,
    line: usize,
    default_marking: Marking,
) {
    let Some(object) = item.as_object() else {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: "relationship entry must be a JSON object".into(),
        });
        return;
    };
    let from_kind_raw = object
        .get("from_kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let from_value_raw = object
        .get("from_value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let to_kind_raw = object
        .get("to_kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let to_value_raw = object
        .get("to_value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let relation_raw = object
        .get("relation")
        .or_else(|| object.get("kind"))
        .or_else(|| object.get("predicate"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if from_kind_raw.is_empty()
        || from_value_raw.is_empty()
        || to_kind_raw.is_empty()
        || to_value_raw.is_empty()
        || relation_raw.is_empty()
    {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: "relationship requires from_kind, from_value, relation, to_kind, to_value"
                .into(),
        });
        return;
    }
    let Some(from_kind) = EntityKind::parse_known(from_kind_raw) else {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: format!("unknown from_kind {from_kind_raw:?}"),
        });
        return;
    };
    let Some(to_kind) = EntityKind::parse_known(to_kind_raw) else {
        parsed.row_errors.push(IngestRowError {
            line: Some(line),
            message: format!("unknown to_kind {to_kind_raw:?}"),
        });
        return;
    };
    let marking = match object
        .get("marking")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => default_marking,
        Some(raw) => match Marking::parse(raw) {
            Ok(marking) => marking,
            Err(error) => {
                parsed.row_errors.push(IngestRowError {
                    line: Some(line),
                    message: format!("invalid relationship marking: {error}"),
                });
                return;
            }
        },
    };
    let notes = object
        .get("notes")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let from = EntityKey::new(from_kind.clone(), from_value_raw);
    let to = EntityKey::new(to_kind.clone(), to_value_raw);
    if !parsed
        .entities
        .iter()
        .any(|entity| entity.kind == from.kind && entity.value == from.value)
    {
        parsed.entities.push(ParsedEntity {
            kind: from.kind.clone(),
            value: from.value.clone(),
            label: None,
            marking: default_marking,
            notes: None,
        });
    }
    if !parsed
        .entities
        .iter()
        .any(|entity| entity.kind == to.kind && entity.value == to.value)
    {
        parsed.entities.push(ParsedEntity {
            kind: to.kind.clone(),
            value: to.value.clone(),
            label: None,
            marking: default_marking,
            notes: None,
        });
    }
    parsed.relationships.push(ParsedRelationship {
        from,
        relation: normalize_relationship_kind(relation_raw),
        to,
        marking,
        notes,
    });
}

fn parse_stix_payload(
    payload: &str,
    default_marking: Marking,
) -> Result<ParsedPayload, StructuredIngestError> {
    let value: Value = serde_json::from_str(payload)
        .map_err(|error| StructuredIngestError::new(format!("STIX JSON is invalid: {error}")))?;
    let objects = stix_objects(&value)?;
    let marking_defs = collect_ingest_marking_definitions(&objects);
    let mut parsed = ParsedPayload::default();
    let mut id_map: HashMap<String, EntityKey> = HashMap::new();
    for object in &objects {
        let type_name = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match type_name {
            "domain-name" | "hostname" | "ipv4-addr" | "ipv6-addr" | "email-addr" | "url"
            | "user-account" | "autonomous-system" | "file" | "x509-certificate" | "identity"
            | "threat-actor" | "organization" | "person" | "malware" | "infrastructure"
            | "indicator" => {
                if let Some((key, label)) = stix_object_to_entity(object) {
                    if let Some(stix_id) = object.get("id").and_then(Value::as_str) {
                        id_map.insert(stix_id.to_string(), key.clone());
                    }
                    if !parsed
                        .entities
                        .iter()
                        .any(|entity| entity.kind == key.kind && entity.value == key.value)
                    {
                        let marking =
                            stix_object_marking(object, &marking_defs).unwrap_or(default_marking);
                        parsed.entities.push(ParsedEntity {
                            kind: key.kind,
                            value: key.value,
                            label,
                            marking,
                            notes: object
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(str::to_string),
                        });
                    }
                } else if type_name == "indicator" {
                    // Indicators may only contribute pattern-extracted observables.
                    for (kind, raw) in extract_stix_pattern_values(
                        object.get("pattern").and_then(Value::as_str).unwrap_or(""),
                    ) {
                        let key = EntityKey::new(kind, &raw);
                        if let Some(stix_id) = object.get("id").and_then(Value::as_str) {
                            id_map.entry(stix_id.to_string()).or_insert(key.clone());
                        }
                        if !parsed
                            .entities
                            .iter()
                            .any(|entity| entity.kind == key.kind && entity.value == key.value)
                        {
                            parsed.entities.push(ParsedEntity {
                                kind: key.kind,
                                value: key.value,
                                label: None,
                                marking: default_marking,
                                notes: None,
                            });
                        }
                    }
                } else {
                    parsed.skipped_warnings.push(format!(
                        "skipped unsupported or incomplete STIX object type {type_name}"
                    ));
                }
            }
            "relationship" | "bundle" | "marking-definition" | "observed-data" | "" => {
                if type_name == "observed-data"
                    && let Some(map) = object.get("objects").and_then(Value::as_object)
                {
                    for nested in map.values() {
                        if let Some((key, label)) = stix_object_to_entity(nested) {
                            if let Some(stix_id) = nested.get("id").and_then(Value::as_str) {
                                id_map.insert(stix_id.to_string(), key.clone());
                            }
                            if !parsed
                                .entities
                                .iter()
                                .any(|entity| entity.kind == key.kind && entity.value == key.value)
                            {
                                parsed.entities.push(ParsedEntity {
                                    kind: key.kind,
                                    value: key.value,
                                    label,
                                    marking: default_marking,
                                    notes: None,
                                });
                            }
                        }
                    }
                }
            }
            other => {
                parsed
                    .skipped_warnings
                    .push(format!("skipped unsupported STIX object type {other}"));
            }
        }
    }
    for object in &objects {
        if object.get("type").and_then(Value::as_str) != Some("relationship") {
            continue;
        }
        let Some(from_id) = object.get("source_ref").and_then(Value::as_str) else {
            parsed
                .skipped_warnings
                .push("STIX relationship missing source_ref".into());
            continue;
        };
        let Some(to_id) = object.get("target_ref").and_then(Value::as_str) else {
            parsed
                .skipped_warnings
                .push("STIX relationship missing target_ref".into());
            continue;
        };
        let Some(from) = id_map.get(from_id).cloned() else {
            parsed
                .skipped_warnings
                .push(format!("STIX relationship source_ref {from_id} is unknown"));
            continue;
        };
        let Some(to) = id_map.get(to_id).cloned() else {
            parsed
                .skipped_warnings
                .push(format!("STIX relationship target_ref {to_id} is unknown"));
            continue;
        };
        let relation = object
            .get("relationship_type")
            .and_then(Value::as_str)
            .unwrap_or("associated_with");
        parsed.relationships.push(ParsedRelationship {
            from,
            relation: normalize_relationship_kind(relation),
            to,
            marking: stix_object_marking(object, &marking_defs).unwrap_or(default_marking),
            notes: object
                .get("description")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        });
    }
    if parsed.entities.is_empty() && parsed.relationships.is_empty() {
        return Err(StructuredIngestError::new(
            "STIX bundle contained no supported objects",
        ));
    }
    Ok(parsed)
}

fn stix_objects(value: &Value) -> Result<Vec<&Value>, StructuredIngestError> {
    if let Some(objects) = value.get("objects").and_then(Value::as_array) {
        return Ok(objects.iter().collect());
    }
    if value.get("type").and_then(Value::as_str) == Some("bundle") {
        return Ok(Vec::new());
    }
    if value.get("type").is_some() {
        return Ok(vec![value]);
    }
    Err(StructuredIngestError::new(
        "STIX document is missing `objects` (expected a bundle)",
    ))
}

fn stix_object_to_entity(object: &Value) -> Option<(EntityKey, Option<String>)> {
    let type_name = object.get("type").and_then(Value::as_str)?;
    let (kind, raw, label) = match type_name {
        "domain-name" => (EntityKind::Domain, json_str(object, "value")?, None),
        "hostname" => (EntityKind::Hostname, json_str(object, "value")?, None),
        "ipv4-addr" | "ipv6-addr" => (EntityKind::Ip, json_str(object, "value")?, None),
        "email-addr" => (EntityKind::Email, json_str(object, "value")?, None),
        "url" => (EntityKind::Url, json_str(object, "value")?, None),
        "user-account" => (
            EntityKind::Username,
            json_str(object, "user_id")
                .or_else(|| json_str(object, "account_login"))
                .or_else(|| json_str(object, "display_name"))?,
            None,
        ),
        "autonomous-system" => (
            EntityKind::Asn,
            object
                .get("number")
                .and_then(|number| {
                    number
                        .as_u64()
                        .map(|n| n.to_string())
                        .or_else(|| number.as_str().map(ToOwned::to_owned))
                })
                .or_else(|| json_str(object, "name"))?,
            None,
        ),
        "file" => (
            EntityKind::File,
            json_str(object, "name")
                .or_else(|| stix_hash_value(object))
                .or_else(|| json_str(object, "id"))?,
            json_str(object, "name"),
        ),
        "x509-certificate" => (
            EntityKind::Certificate,
            stix_hash_value(object)
                .or_else(|| json_str(object, "subject"))
                .or_else(|| json_str(object, "id"))?,
            json_str(object, "subject"),
        ),
        "identity" => {
            let name = json_str(object, "name").or_else(|| json_str(object, "id"))?;
            let class = json_str(object, "identity_class").unwrap_or_default();
            let kind = if class.eq_ignore_ascii_case("individual") {
                EntityKind::Person
            } else {
                EntityKind::Organization
            };
            (kind, name.clone(), Some(name))
        }
        "person" => {
            let name = json_str(object, "name").or_else(|| json_str(object, "id"))?;
            (EntityKind::Person, name.clone(), Some(name))
        }
        "organization" => {
            let name = json_str(object, "name").or_else(|| json_str(object, "id"))?;
            (EntityKind::Organization, name.clone(), Some(name))
        }
        "threat-actor" => {
            let name = json_str(object, "name").or_else(|| json_str(object, "id"))?;
            (EntityKind::Person, name.clone(), Some(name))
        }
        "malware" | "infrastructure" => {
            let name = json_str(object, "name").or_else(|| json_str(object, "id"))?;
            (EntityKind::Unknown, name.clone(), Some(name))
        }
        "indicator" => return None,
        _ => return None,
    };
    if raw.chars().count() > MAX_VALUE_CHARS {
        return None;
    }
    Some((EntityKey::new(kind, &raw), label))
}

fn collect_ingest_marking_definitions(objects: &[&Value]) -> HashMap<String, Marking> {
    let mut defs = HashMap::new();
    for object in objects {
        if object.get("type").and_then(Value::as_str) != Some("marking-definition") {
            continue;
        }
        let Some(id) = json_str(object, "id") else {
            continue;
        };
        if let Some(custom) = json_str(object, "x_osint_marking")
            && let Ok(parsed) = Marking::parse(&custom)
        {
            defs.insert(id, parsed);
            continue;
        }
        if let Some(marking) = crate::ingest::marking_from_stix_id(&id) {
            defs.insert(id, marking);
            continue;
        }
        if let Some(tlp) = object
            .get("definition")
            .and_then(|definition| definition.get("tlp"))
            .and_then(Value::as_str)
            && let Ok(parsed) = Marking::parse(tlp)
        {
            defs.insert(id, parsed);
        }
    }
    defs
}

fn stix_object_marking(object: &Value, defs: &HashMap<String, Marking>) -> Option<Marking> {
    let mut marking = Marking::Unmarked;
    if let Some(custom) = json_str(object, "x_osint_marking")
        && let Ok(parsed) = Marking::parse(&custom)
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
            } else if let Some(from_id) = crate::ingest::marking_from_stix_id(id) {
                marking = marking.restrict(from_id);
            }
        }
    }
    if marking == Marking::Unmarked {
        None
    } else {
        Some(marking)
    }
}

fn stix_hash_value(object: &Value) -> Option<String> {
    let hashes = object.get("hashes")?.as_object()?;
    for key in ["SHA-256", "SHA256", "SHA-1", "SHA1", "MD5"] {
        if let Some(value) = hashes.get(key).and_then(Value::as_str) {
            return Some(value.to_string());
        }
    }
    hashes
        .values()
        .next()
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn extract_stix_pattern_values(pattern: &str) -> Vec<(EntityKind, String)> {
    let mut out = Vec::new();
    let lower = pattern.to_ascii_lowercase();
    for (needle, kind) in [
        ("domain-name:value", EntityKind::Domain),
        ("ipv4-addr:value", EntityKind::Ip),
        ("ipv6-addr:value", EntityKind::Ip),
        ("email-addr:value", EntityKind::Email),
        ("url:value", EntityKind::Url),
    ] {
        if let Some(index) = lower.find(needle) {
            let after = &pattern[index + needle.len()..];
            if let Some(value) = extract_quoted(after) {
                out.push((kind, value));
            }
        }
    }
    out
}

fn extract_quoted(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut start = None;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\'' || *byte == b'"' {
            if let Some(begin) = start {
                return Some(text[begin + 1..index].to_string());
            }
            start = Some(index);
        }
    }
    None
}

fn json_str(object: &Value, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn find_header(header: &[String], aliases: &[&str]) -> Option<usize> {
    header.iter().position(|cell| {
        let normalized = cell.trim().to_ascii_lowercase();
        aliases.iter().any(|alias| *alias == normalized)
    })
}

fn cell_at(row: &[String], index: usize) -> Option<&str> {
    row.get(index).map(|cell| cell.trim())
}

fn non_empty_string(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn non_empty_opt(value: Option<String>) -> Option<String> {
    value.and_then(non_empty_string)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

/// Minimal RFC 4180-ish CSV parser. Quoted fields may contain commas and doubled quotes.
fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, StructuredIngestError> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => in_quotes = true,
            ',' => {
                row.push(std::mem::take(&mut field));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' => {}
            other => field.push(other),
        }
        if rows.len() > MAX_INGEST_ENTITIES + 8 {
            break;
        }
    }
    if in_quotes {
        return Err(StructuredIngestError::new(
            "CSV has an unterminated quoted field",
        ));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Investigation, ObjectTypeSchema, OntologySchema, SchemaMode};

    fn empty_case() -> InvestigationData {
        let stamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::new_v4(),
            name: "ingest-case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpClear,
            created_at: stamp,
            updated_at: stamp,
        })
    }

    fn opts(format: StructuredIngestFormat, payload: &str) -> StructuredIngestOptions {
        StructuredIngestOptions {
            format,
            payload: payload.to_string(),
            source_label: "fixture".into(),
            provenance: Provenance::External,
            default_marking: Marking::TlpGreen,
        }
    }

    #[test]
    fn csv_plans_new_entities_and_rejects_bad_kind() {
        let data = empty_case();
        let payload = "kind,value,label,marking,notes\ndomain,Example.COM,Example,TLP:AMBER,note\nbogus,x,,,\n";
        let report = plan_structured_ingest(&data, &opts(StructuredIngestFormat::Csv, payload))
            .expect("plan");
        assert_eq!(report.new_entities.len(), 1);
        assert_eq!(report.new_entities[0].value, "example.com");
        assert_eq!(report.new_entities[0].marking, "tlp:amber");
        assert_eq!(report.row_errors.len(), 1);
        assert!(report.row_errors[0].message.contains("unknown entity kind"));
    }

    #[test]
    fn json_dedupes_against_existing_and_plans_relationships() {
        let mut data = empty_case();
        let stamp = now();
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "example.com".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: stamp,
            updated_at: stamp,
        });
        let payload = r#"{
          "entities": [{"kind":"domain","value":"Example.COM"},{"kind":"ip","value":"192.0.2.10"}],
          "relationships": [{
            "from_kind":"domain","from_value":"example.com",
            "relation":"resolves_to",
            "to_kind":"ip","to_value":"192.0.2.10"
          }]
        }"#;
        let report = plan_structured_ingest(&data, &opts(StructuredIngestFormat::Json, payload))
            .expect("plan");
        assert_eq!(report.existing_entities.len(), 1);
        assert_eq!(report.new_entities.len(), 1);
        assert_eq!(report.new_relationships.len(), 1);
        assert!(!report.new_relationships[0].already_present);
    }

    #[test]
    fn stix_maps_observables_and_skips_unknown_types() {
        let data = empty_case();
        let payload = r#"{
          "type":"bundle","id":"bundle--1","objects":[
            {"type":"domain-name","id":"domain-name--1","value":"evil.example"},
            {"type":"ipv4-addr","id":"ipv4-addr--1","value":"203.0.113.9"},
            {"type":"relationship","id":"relationship--1","relationship_type":"resolves-to",
             "source_ref":"domain-name--1","target_ref":"ipv4-addr--1"},
            {"type":"campaign","id":"campaign--1","name":"Ignored"}
          ]
        }"#;
        let report = plan_structured_ingest(&data, &opts(StructuredIngestFormat::Stix, payload))
            .expect("plan");
        assert_eq!(report.new_entities.len(), 2);
        assert_eq!(report.new_relationships.len(), 1);
        assert!(
            report
                .skipped_warnings
                .iter()
                .any(|warning| warning.contains("campaign"))
        );
    }

    #[test]
    fn provenance_parser_rejects_col_and_ai() {
        assert!(parse_ingest_provenance(Some("COL")).is_err());
        assert!(parse_ingest_provenance(Some("collected")).is_err());
        assert!(parse_ingest_provenance(Some("AI")).is_err());
        assert!(parse_ingest_provenance(Some("agent")).is_err());
        assert_eq!(
            parse_ingest_provenance(None).expect("default"),
            Provenance::External
        );
        assert_eq!(
            parse_ingest_provenance(Some("ANL")).expect("anl"),
            Provenance::Analyst
        );
    }

    #[test]
    fn schema_warnings_appear_on_simulated_merge() {
        let mut data = empty_case();
        data.ontology_schema = Some(OntologySchema {
            mode: SchemaMode::StrictLinks,
            object_types: vec![ObjectTypeSchema {
                name: "domain".into(),
                description: String::new(),
                properties: Vec::new(),
            }],
            link_types: Vec::new(),
        });
        let payload = r#"{
          "entities":[
            {"kind":"domain","value":"a.example"},
            {"kind":"ip","value":"192.0.2.44"}
          ],
          "relationships":[{
            "from_kind":"domain","from_value":"a.example",
            "relation":"resolves_to",
            "to_kind":"ip","to_value":"192.0.2.44"
          }]
        }"#;
        let report = plan_structured_ingest(&data, &opts(StructuredIngestFormat::Json, payload))
            .expect("plan");
        assert!(
            report
                .schema_warnings
                .iter()
                .any(|warning| warning.contains("undeclared_link_kind")),
            "expected undeclared link warning, got {:?}",
            report.schema_warnings
        );
    }

    #[test]
    fn oversized_payload_is_rejected() {
        let data = empty_case();
        let mut options = opts(StructuredIngestFormat::Csv, "kind,value\ndomain,a.com\n");
        options.payload = "x".repeat(MAX_INGEST_PAYLOAD_BYTES + 1);
        let error = plan_structured_ingest(&data, &options).expect_err("oversize");
        assert!(error.message.contains("maximum"));
    }

    #[test]
    fn build_batch_refuses_row_errors() {
        let data = empty_case();
        let payload = "kind,value\nbogus,x\n";
        let report = plan_structured_ingest(&data, &opts(StructuredIngestFormat::Csv, payload))
            .expect("plan");
        let error = build_ingest_batch(&report, &opts(StructuredIngestFormat::Csv, payload), None)
            .expect_err("refuse");
        assert!(error.message.contains("row_errors"));
    }
}
