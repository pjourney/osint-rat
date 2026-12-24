//! Per-case ontology schemas and strict conformance validation.
//!
//! Pure domain logic: no SQLite. Callers may persist a validated [`OntologySchema`] and run
//! [`validate_investigation_schema`] as an explicit audit. Validation never mutates provenance
//! and never drops collected facts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::common::Timestamp;
use super::marking::Marking;
use super::redaction::{RedactionManifest, redact_investigation};
use super::relationship::normalize_relationship_kind;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// How undeclared link kinds are treated during conformance checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaMode {
    /// Report only violations against declared object/link types.
    #[default]
    Advisory,
    /// Also flag relationships whose kind is not declared in the schema.
    StrictLinks,
}

impl SchemaMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SchemaMode::Advisory => "advisory",
            SchemaMode::StrictLinks => "strict_links",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "advisory" => Ok(SchemaMode::Advisory),
            "strict_links" | "strict-links" | "strict" => Ok(SchemaMode::StrictLinks),
            other => Err(format!("unknown schema mode {other:?}")),
        }
    }
}

/// Strongly typed property value expectations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyValueType {
    String,
    Integer,
    Float,
    Boolean,
    Timestamp,
    Uri,
    Enum { values: Vec<String> },
}

impl PropertyValueType {
    pub fn as_label(&self) -> String {
        match self {
            PropertyValueType::String => "string".into(),
            PropertyValueType::Integer => "integer".into(),
            PropertyValueType::Float => "float".into(),
            PropertyValueType::Boolean => "boolean".into(),
            PropertyValueType::Timestamp => "timestamp".into(),
            PropertyValueType::Uri => "uri".into(),
            PropertyValueType::Enum { values } => format!("enum[{}]", values.join(",")),
        }
    }
}

/// One property key on an object type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertySchema {
    pub key: String,
    pub value_type: PropertyValueType,
    #[serde(default)]
    pub required: bool,
    /// When false, more than one distinct active value is a cardinality violation.
    #[serde(default = "default_true")]
    pub allow_multiple: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

fn default_true() -> bool {
    true
}

/// Object type definition (built-in `EntityKind` name or custom kind via `EntityKind::Other`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectTypeSchema {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub properties: Vec<PropertySchema>,
}

/// Link type definition constraining relationship endpoints and cardinality.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTypeSchema {
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Empty = any object type allowed as source.
    #[serde(default)]
    pub allowed_sources: Vec<String>,
    /// Empty = any object type allowed as target.
    #[serde(default)]
    pub allowed_targets: Vec<String>,
    #[serde(default)]
    pub allow_self_loop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_per_source: Option<u32>,
}

/// Versioned per-investigation ontology schema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OntologySchema {
    #[serde(default)]
    pub mode: SchemaMode,
    #[serde(default)]
    pub object_types: Vec<ObjectTypeSchema>,
    #[serde(default)]
    pub link_types: Vec<LinkTypeSchema>,
}

impl Default for OntologySchema {
    fn default() -> Self {
        Self {
            mode: SchemaMode::Advisory,
            object_types: Vec::new(),
            link_types: Vec::new(),
        }
    }
}

/// Why a schema document itself is invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaDefinitionError {
    pub message: String,
}

impl fmt::Display for SchemaDefinitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SchemaDefinitionError {}

/// Kind of a conformance violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationKind {
    InvalidSchemaDefinition,
    MissingRequiredProperty,
    InvalidPropertyType,
    MultipleValuesNotAllowed,
    UndeclaredLinkKind,
    InvalidLinkEndpoint,
    SelfLoopNotAllowed,
    LinkCardinalityExceeded,
}

impl ViolationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ViolationKind::InvalidSchemaDefinition => "invalid_schema_definition",
            ViolationKind::MissingRequiredProperty => "missing_required_property",
            ViolationKind::InvalidPropertyType => "invalid_property_type",
            ViolationKind::MultipleValuesNotAllowed => "multiple_values_not_allowed",
            ViolationKind::UndeclaredLinkKind => "undeclared_link_kind",
            ViolationKind::InvalidLinkEndpoint => "invalid_link_endpoint",
            ViolationKind::SelfLoopNotAllowed => "self_loop_not_allowed",
            ViolationKind::LinkCardinalityExceeded => "link_cardinality_exceeded",
        }
    }

    pub fn severity(self) -> ViolationSeverity {
        ViolationSeverity::Error
    }
}

/// Severity used for deterministic report ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationSeverity {
    Error,
    Warning,
}

impl ViolationSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            ViolationSeverity::Error => "error",
            ViolationSeverity::Warning => "warning",
        }
    }
}

/// One conformance finding against an entity or relationship.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaViolation {
    pub kind: ViolationKind,
    pub severity: ViolationSeverity,
    pub subject_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub detail: String,
}

/// Options for [`validate_investigation_schema`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaValidationOptions {
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// Deterministic conformance report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SchemaValidationReport {
    pub entities_checked: u64,
    pub assertions_checked: u64,
    pub relationships_checked: u64,
    pub violation_count: u64,
    pub by_kind: BTreeMap<String, u64>,
    pub conformant: bool,
    pub violations: Vec<SchemaViolation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction_manifest: Option<RedactionManifest>,
}

/// Schema document plus persistence metadata for the Schema Studio API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OntologySchemaPage {
    pub schema: OntologySchema,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<Timestamp>,
}

impl OntologySchemaPage {
    /// Empty/default schema state when no custom schema is configured.
    pub fn empty_default() -> Self {
        Self {
            schema: OntologySchema::default(),
            configured: false,
            updated_at: None,
        }
    }

    pub fn configured(schema: OntologySchema, updated_at: Timestamp) -> Self {
        Self {
            schema,
            configured: true,
            updated_at: Some(updated_at),
        }
    }
}

/// Studio-facing conformance violation with entity/relationship display fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaConformanceViolation {
    pub entity_id: Uuid,
    pub short_ref: String,
    pub entity_kind: String,
    pub display_label: String,
    pub rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub message: String,
}

/// Deterministic Schema Studio conformance summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SchemaConformanceReport {
    pub total_checked: u64,
    pub compliant_count: u64,
    pub violation_count: u64,
    pub conformance_pct: f64,
    pub by_kind: BTreeMap<String, u64>,
    pub violations: Vec<SchemaConformanceViolation>,
}

impl SchemaConformanceReport {
    /// Empty report used when no schema is configured (100% by convention).
    pub fn empty() -> Self {
        Self {
            total_checked: 0,
            compliant_count: 0,
            violation_count: 0,
            conformance_pct: 100.0,
            by_kind: BTreeMap::new(),
            violations: Vec::new(),
        }
    }
}

/// PUT `/schema` response: saved document plus live conformance summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OntologySchemaSaveResult {
    pub schema: OntologySchema,
    pub configured: bool,
    pub updated_at: Timestamp,
    pub conformance: SchemaConformanceReport,
}

/// Rounds conformance percentage: always `100.0` when nothing was checked or there are
/// zero violations; otherwise one decimal place.
pub fn round_conformance_pct(
    compliant_count: u64,
    total_checked: u64,
    violation_count: u64,
) -> f64 {
    if total_checked == 0 || violation_count == 0 {
        return 100.0;
    }
    let pct = (compliant_count as f64 / total_checked as f64) * 100.0;
    (pct * 10.0).round() / 10.0
}

/// Builds the Schema Studio conformance report from a validation report and case data.
pub fn build_schema_conformance_report(
    data: &InvestigationData,
    report: &SchemaValidationReport,
) -> SchemaConformanceReport {
    let entities_by_id: HashMap<Uuid, &crate::model::Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let relationships_by_id: HashMap<Uuid, &crate::model::Relationship> = data
        .relationships
        .iter()
        .map(|relationship| (relationship.id, relationship))
        .collect();
    let mut violations: Vec<SchemaConformanceViolation> = report
        .violations
        .iter()
        .map(|violation| {
            enrich_conformance_violation(violation, &entities_by_id, &relationships_by_id)
        })
        .collect();
    violations.sort_by(|left, right| {
        left.rule
            .cmp(&right.rule)
            .then_with(|| left.short_ref.cmp(&right.short_ref))
            .then_with(|| left.field.cmp(&right.field))
            .then_with(|| left.message.cmp(&right.message))
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });
    let total_checked = report
        .entities_checked
        .saturating_add(report.relationships_checked);
    let non_compliant: HashSet<Uuid> = report
        .violations
        .iter()
        .map(|violation| violation.subject_id)
        .collect();
    let compliant_count = total_checked.saturating_sub(non_compliant.len() as u64);
    SchemaConformanceReport {
        total_checked,
        compliant_count,
        violation_count: report.violation_count,
        conformance_pct: round_conformance_pct(
            compliant_count,
            total_checked,
            report.violation_count,
        ),
        by_kind: report.by_kind.clone(),
        violations,
    }
}

fn enrich_conformance_violation(
    violation: &SchemaViolation,
    entities_by_id: &HashMap<Uuid, &crate::model::Entity>,
    relationships_by_id: &HashMap<Uuid, &crate::model::Relationship>,
) -> SchemaConformanceViolation {
    if let Some(entity) = entities_by_id.get(&violation.subject_id) {
        return SchemaConformanceViolation {
            entity_id: entity.id,
            short_ref: entity.short_ref().to_string(),
            entity_kind: entity.kind.as_str().to_string(),
            display_label: entity.display_name().to_string(),
            rule: violation.kind.as_str().to_string(),
            field: violation.key.clone(),
            message: violation.detail.clone(),
        };
    }
    if let Some(relationship) = relationships_by_id.get(&violation.subject_id) {
        let from_label = entities_by_id
            .get(&relationship.from_id)
            .map(|entity| entity.display_name())
            .unwrap_or("?");
        let to_label = entities_by_id
            .get(&relationship.to_id)
            .map(|entity| entity.display_name())
            .unwrap_or("?");
        return SchemaConformanceViolation {
            entity_id: relationship.id,
            short_ref: relationship.short_ref().to_string(),
            entity_kind: relationship.kind.clone(),
            display_label: format!("{from_label} → {to_label}"),
            rule: violation.kind.as_str().to_string(),
            field: violation.key.clone(),
            message: violation.detail.clone(),
        };
    }
    SchemaConformanceViolation {
        entity_id: violation.subject_id,
        short_ref: String::new(),
        entity_kind: String::new(),
        display_label: String::new(),
        rule: violation.kind.as_str().to_string(),
        field: violation.key.clone(),
        message: violation.detail.clone(),
    }
}

impl SchemaValidationReport {
    /// Compact Markdown summary suitable for CLI output.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# Ontology schema validation\n\n");
        out.push_str(&format!(
            "- Conformant: {}\n- Entities checked: {}\n- Assertions checked: {}\n- Relationships checked: {}\n- Violations: {}\n",
            if self.conformant { "yes" } else { "no" },
            self.entities_checked,
            self.assertions_checked,
            self.relationships_checked,
            self.violation_count
        ));
        if let Some(manifest) = &self.redaction_manifest {
            out.push_str(&format!(
                "- Redaction ceiling: {} ({} records redacted)\n",
                manifest.max_marking.as_str(),
                manifest.total_redacted
            ));
        }
        if !self.by_kind.is_empty() {
            out.push_str("\n## By kind\n\n");
            for (kind, count) in &self.by_kind {
                out.push_str(&format!("- `{kind}`: {count}\n"));
            }
        }
        if !self.violations.is_empty() {
            out.push_str("\n## Violations\n\n");
            for violation in &self.violations {
                let key = violation
                    .key
                    .as_deref()
                    .map(|value| format!(" key={value}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- [{}] {} subject={}{} — {}\n",
                    violation.severity.as_str(),
                    violation.kind.as_str(),
                    violation.subject_id,
                    key,
                    violation.detail
                ));
            }
        }
        out
    }

    /// Pretty JSON for `--json` / API responses.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Normalizes object type names, property keys, and similar identifiers.
pub fn normalize_schema_identifier(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    let mut output = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            output.push(ch);
        } else if !output.ends_with('_') && !output.is_empty() {
            output.push('_');
        }
    }
    output.trim_matches('_').to_string()
}

/// Validates and normalizes a schema document. Rejects empty names, duplicates, empty enums,
/// and `max_per_source: Some(0)`.
pub fn validate_schema_definition(
    schema: &OntologySchema,
) -> Result<OntologySchema, SchemaDefinitionError> {
    let mut object_types = Vec::with_capacity(schema.object_types.len());
    let mut seen_objects: HashSet<String> = HashSet::new();
    for object in &schema.object_types {
        let name = normalize_schema_identifier(&object.name);
        if name.is_empty() {
            return Err(SchemaDefinitionError {
                message: "object type name must not be empty".into(),
            });
        }
        if !seen_objects.insert(name.clone()) {
            return Err(SchemaDefinitionError {
                message: format!("duplicate object type {name:?}"),
            });
        }
        let mut properties = Vec::with_capacity(object.properties.len());
        let mut seen_keys: HashSet<String> = HashSet::new();
        for property in &object.properties {
            let key = normalize_schema_identifier(&property.key);
            if key.is_empty() {
                return Err(SchemaDefinitionError {
                    message: format!("property key on object type {name:?} must not be empty"),
                });
            }
            if !seen_keys.insert(key.clone()) {
                return Err(SchemaDefinitionError {
                    message: format!("duplicate property key {key:?} on object type {name:?}"),
                });
            }
            let value_type = match &property.value_type {
                PropertyValueType::Enum { values } => {
                    if values.is_empty() {
                        return Err(SchemaDefinitionError {
                            message: format!(
                                "enum property {key:?} on object type {name:?} must list at least one value"
                            ),
                        });
                    }
                    if values.iter().any(|value| value.trim().is_empty()) {
                        return Err(SchemaDefinitionError {
                            message: format!(
                                "enum property {key:?} on object type {name:?} has an empty value"
                            ),
                        });
                    }
                    PropertyValueType::Enum {
                        values: values.clone(),
                    }
                }
                other => other.clone(),
            };
            properties.push(PropertySchema {
                key,
                value_type,
                required: property.required,
                allow_multiple: property.allow_multiple,
                description: property.description.trim().to_string(),
            });
        }
        object_types.push(ObjectTypeSchema {
            name,
            description: object.description.trim().to_string(),
            properties,
        });
    }
    let mut link_types = Vec::with_capacity(schema.link_types.len());
    let mut seen_links: HashSet<String> = HashSet::new();
    for link in &schema.link_types {
        if link.kind.trim().is_empty() {
            return Err(SchemaDefinitionError {
                message: "link type kind must not be empty".into(),
            });
        }
        let kind = normalize_relationship_kind(&link.kind);
        if !seen_links.insert(kind.clone()) {
            return Err(SchemaDefinitionError {
                message: format!("duplicate link type {kind:?}"),
            });
        }
        if link.max_per_source == Some(0) {
            return Err(SchemaDefinitionError {
                message: format!("link type {kind:?} max_per_source must not be 0"),
            });
        }
        let allowed_sources = normalize_endpoint_list(&link.allowed_sources, "allowed_sources")?;
        let allowed_targets = normalize_endpoint_list(&link.allowed_targets, "allowed_targets")?;
        link_types.push(LinkTypeSchema {
            kind,
            description: link.description.trim().to_string(),
            allowed_sources,
            allowed_targets,
            allow_self_loop: link.allow_self_loop,
            max_per_source: link.max_per_source,
        });
    }
    object_types.sort_by(|left, right| left.name.cmp(&right.name));
    link_types.sort_by(|left, right| left.kind.cmp(&right.kind));
    Ok(OntologySchema {
        mode: schema.mode,
        object_types,
        link_types,
    })
}

fn normalize_endpoint_list(
    values: &[String],
    field: &str,
) -> Result<Vec<String>, SchemaDefinitionError> {
    let mut out = Vec::with_capacity(values.len());
    let mut seen: HashSet<String> = HashSet::new();
    for value in values {
        let name = normalize_schema_identifier(value);
        if name.is_empty() {
            return Err(SchemaDefinitionError {
                message: format!("{field} entry must not be empty"),
            });
        }
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}

/// Runs conformance validation. Applies optional bi-temporal snapshot and marking-ceiling
/// redaction first so above-ceiling ids/values never appear in violations.
pub fn validate_investigation_schema(
    data: &InvestigationData,
    schema: &OntologySchema,
    opts: &SchemaValidationOptions,
) -> SchemaValidationReport {
    let schema = match validate_schema_definition(schema) {
        Ok(normalized) => normalized,
        Err(error) => {
            let kind = ViolationKind::InvalidSchemaDefinition;
            let mut by_kind = BTreeMap::new();
            by_kind.insert(kind.as_str().to_string(), 1);
            return SchemaValidationReport {
                entities_checked: 0,
                assertions_checked: 0,
                relationships_checked: 0,
                violation_count: 1,
                by_kind,
                conformant: false,
                violations: vec![SchemaViolation {
                    kind,
                    severity: kind.severity(),
                    subject_id: Uuid::nil(),
                    key: None,
                    detail: format!("schema definition invalid: {error}"),
                }],
                redaction_manifest: None,
            };
        }
    };
    let mut working = match opts.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, opts.known_at)),
        None => data.clone(),
    };
    let redaction_manifest = match opts.max_marking {
        Some(ceiling) => {
            let (redacted, manifest) = redact_investigation(&working, ceiling);
            working = redacted;
            Some(manifest)
        }
        None => None,
    };
    exclude_absorbed(&mut working);
    let object_index: HashMap<&str, &ObjectTypeSchema> = schema
        .object_types
        .iter()
        .map(|object| (object.name.as_str(), object))
        .collect();
    let link_index: HashMap<&str, &LinkTypeSchema> = schema
        .link_types
        .iter()
        .map(|link| (link.kind.as_str(), link))
        .collect();
    let entity_type: HashMap<Uuid, String> = working
        .entities
        .iter()
        .map(|entity| (entity.id, normalize_schema_identifier(entity.kind.as_str())))
        .collect();
    let visible_entities: HashSet<Uuid> = working.entities.iter().map(|entity| entity.id).collect();
    let mut violations = Vec::new();
    let assertions_checked = working
        .property_assertions
        .iter()
        .filter(|assertion| {
            visible_entities.contains(&assertion.entity_id)
                && assertion_is_active(assertion, opts.known_at)
        })
        .count() as u64;
    for entity in &working.entities {
        let type_name = entity_type
            .get(&entity.id)
            .cloned()
            .unwrap_or_else(|| normalize_schema_identifier(entity.kind.as_str()));
        let Some(object) = object_index.get(type_name.as_str()) else {
            continue;
        };
        let mut values_by_key: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for assertion in &working.property_assertions {
            if assertion.entity_id != entity.id {
                continue;
            }
            if !assertion_is_active(assertion, opts.known_at) {
                continue;
            }
            let key = normalize_schema_identifier(&assertion.key);
            let Some(property) = object
                .properties
                .iter()
                .find(|property| property.key == key)
            else {
                continue;
            };
            if !value_matches_type(&assertion.value, &property.value_type) {
                violations.push(SchemaViolation {
                    kind: ViolationKind::InvalidPropertyType,
                    severity: ViolationKind::InvalidPropertyType.severity(),
                    subject_id: entity.id,
                    key: Some(key.clone()),
                    detail: format!(
                        "value {:?} is not a valid {}",
                        assertion.value,
                        property.value_type.as_label()
                    ),
                });
            }
            values_by_key
                .entry(property.key.as_str())
                .or_default()
                .insert(assertion.value.as_str());
        }
        for property in &object.properties {
            let distinct = values_by_key
                .get(property.key.as_str())
                .map(|values| values.len())
                .unwrap_or(0);
            if property.required && distinct == 0 {
                violations.push(SchemaViolation {
                    kind: ViolationKind::MissingRequiredProperty,
                    severity: ViolationKind::MissingRequiredProperty.severity(),
                    subject_id: entity.id,
                    key: Some(property.key.clone()),
                    detail: format!(
                        "object type {:?} requires property {:?}",
                        object.name, property.key
                    ),
                });
            }
            if !property.allow_multiple && distinct > 1 {
                violations.push(SchemaViolation {
                    kind: ViolationKind::MultipleValuesNotAllowed,
                    severity: ViolationKind::MultipleValuesNotAllowed.severity(),
                    subject_id: entity.id,
                    key: Some(property.key.clone()),
                    detail: format!(
                        "property {:?} allows at most one distinct value, found {distinct}",
                        property.key
                    ),
                });
            }
        }
    }
    let mut outgoing: HashMap<(Uuid, String), u32> = HashMap::new();
    let mut relationships_checked = 0u64;
    for relationship in &working.relationships {
        if !visible_entities.contains(&relationship.from_id)
            || !visible_entities.contains(&relationship.to_id)
        {
            continue;
        }
        relationships_checked += 1;
        let kind = normalize_relationship_kind(&relationship.kind);
        match link_index.get(kind.as_str()) {
            None => {
                if schema.mode == SchemaMode::StrictLinks {
                    violations.push(SchemaViolation {
                        kind: ViolationKind::UndeclaredLinkKind,
                        severity: ViolationKind::UndeclaredLinkKind.severity(),
                        subject_id: relationship.id,
                        key: Some(kind.clone()),
                        detail: format!("relationship kind {kind:?} is not declared in the schema"),
                    });
                }
            }
            Some(link) => {
                if !link.allow_self_loop && relationship.from_id == relationship.to_id {
                    violations.push(SchemaViolation {
                        kind: ViolationKind::SelfLoopNotAllowed,
                        severity: ViolationKind::SelfLoopNotAllowed.severity(),
                        subject_id: relationship.id,
                        key: Some(kind.clone()),
                        detail: format!("link kind {kind:?} does not allow self-loops"),
                    });
                }
                let source_type = entity_type
                    .get(&relationship.from_id)
                    .map(String::as_str)
                    .unwrap_or("");
                let target_type = entity_type
                    .get(&relationship.to_id)
                    .map(String::as_str)
                    .unwrap_or("");
                if !link.allowed_sources.is_empty()
                    && !link
                        .allowed_sources
                        .iter()
                        .any(|allowed| allowed == source_type)
                {
                    violations.push(SchemaViolation {
                        kind: ViolationKind::InvalidLinkEndpoint,
                        severity: ViolationKind::InvalidLinkEndpoint.severity(),
                        subject_id: relationship.id,
                        key: Some(kind.clone()),
                        detail: format!(
                            "source object type {source_type:?} is not allowed for link {kind:?}"
                        ),
                    });
                }
                if !link.allowed_targets.is_empty()
                    && !link
                        .allowed_targets
                        .iter()
                        .any(|allowed| allowed == target_type)
                {
                    violations.push(SchemaViolation {
                        kind: ViolationKind::InvalidLinkEndpoint,
                        severity: ViolationKind::InvalidLinkEndpoint.severity(),
                        subject_id: relationship.id,
                        key: Some(kind.clone()),
                        detail: format!(
                            "target object type {target_type:?} is not allowed for link {kind:?}"
                        ),
                    });
                }
                let count = outgoing
                    .entry((relationship.from_id, kind.clone()))
                    .or_insert(0);
                *count = count.saturating_add(1);
            }
        }
    }
    for ((source_id, kind), count) in &outgoing {
        let Some(link) = link_index.get(kind.as_str()) else {
            continue;
        };
        if let Some(max) = link.max_per_source
            && *count > max
        {
            violations.push(SchemaViolation {
                kind: ViolationKind::LinkCardinalityExceeded,
                severity: ViolationKind::LinkCardinalityExceeded.severity(),
                subject_id: *source_id,
                key: Some(kind.clone()),
                detail: format!(
                    "link kind {kind:?} allows at most {max} outgoing edges per source, found {count}"
                ),
            });
        }
    }
    sort_violations(&mut violations);
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    for violation in &violations {
        *by_kind
            .entry(violation.kind.as_str().to_string())
            .or_insert(0) += 1;
    }
    let violation_count = violations.len() as u64;
    SchemaValidationReport {
        entities_checked: working.entities.len() as u64,
        assertions_checked,
        relationships_checked,
        violation_count,
        by_kind,
        conformant: violation_count == 0,
        violations,
        redaction_manifest,
    }
}

fn assertion_is_active(assertion: &PropertyAssertion, known_at: Option<Timestamp>) -> bool {
    match known_at {
        Some(known_at) => !matches!(
            assertion.superseded_at,
            Some(superseded_at) if superseded_at <= known_at
        ),
        None => assertion.is_active(),
    }
}

fn exclude_absorbed(data: &mut InvestigationData) {
    let absorbed: HashSet<Uuid> = data
        .entities
        .iter()
        .filter(|entity| data.is_absorbed(entity.id))
        .map(|entity| entity.id)
        .collect();
    if absorbed.is_empty() {
        return;
    }
    data.entities
        .retain(|entity| !absorbed.contains(&entity.id));
    data.relationships.retain(|relationship| {
        !absorbed.contains(&relationship.from_id) && !absorbed.contains(&relationship.to_id)
    });
    data.property_assertions
        .retain(|assertion| !absorbed.contains(&assertion.entity_id));
}

fn sort_violations(violations: &mut [SchemaViolation]) {
    violations.sort_by(|left, right| {
        left.severity
            .cmp(&right.severity)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.subject_id.cmp(&right.subject_id))
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.detail.cmp(&right.detail))
    });
}

fn value_matches_type(value: &str, expected: &PropertyValueType) -> bool {
    match expected {
        PropertyValueType::String => true,
        PropertyValueType::Integer => value.parse::<i64>().is_ok(),
        PropertyValueType::Float => value
            .parse::<f64>()
            .ok()
            .is_some_and(|number| number.is_finite()),
        PropertyValueType::Boolean => value == "true" || value == "false",
        PropertyValueType::Timestamp => {
            chrono::DateTime::parse_from_rfc3339(value.trim()).is_ok()
                || value
                    .trim()
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .is_ok()
        }
        PropertyValueType::Enum { values } => values.iter().any(|allowed| allowed == value),
        PropertyValueType::Uri => is_valid_uri(value),
    }
}

fn is_valid_uri(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    let scheme = parsed.scheme();
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        return parsed.has_host();
    }
    if scheme.is_empty() {
        return false;
    }
    let has_host = parsed.host_str().is_some_and(|host| !host.is_empty());
    let has_path = !parsed.path().is_empty() && parsed.path() != "/";
    has_host || has_path
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, Marking, OBJECT_MARKING_FIELD,
        Provenance, Relationship, Resolution, ResolutionStatus, now,
    };

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0)
            .single()
            .expect("timestamp")
    }

    fn investigation() -> Investigation {
        Investigation {
            id: Uuid::new_v4(),
            name: "Schema Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn entity(kind: EntityKind, value: &str, seq: i64) -> Entity {
        Entity {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn assertion(entity_id: Uuid, key: &str, value: &str) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: "tester".into(),
            asserted_at: now(),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    fn relationship(from: Uuid, to: Uuid, kind: &str, seq: i64) -> Relationship {
        Relationship {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        }
    }

    fn sample_schema() -> OntologySchema {
        OntologySchema {
            mode: SchemaMode::Advisory,
            object_types: vec![
                ObjectTypeSchema {
                    name: "domain".into(),
                    description: String::new(),
                    properties: vec![
                        PropertySchema {
                            key: "registrar".into(),
                            value_type: PropertyValueType::String,
                            required: true,
                            allow_multiple: false,
                            description: String::new(),
                        },
                        PropertySchema {
                            key: "score".into(),
                            value_type: PropertyValueType::Integer,
                            required: false,
                            allow_multiple: false,
                            description: String::new(),
                        },
                    ],
                },
                ObjectTypeSchema {
                    name: "shell_company".into(),
                    description: "Custom object type".into(),
                    properties: vec![PropertySchema {
                        key: "jurisdiction".into(),
                        value_type: PropertyValueType::Enum {
                            values: vec!["CY".into(), "VG".into()],
                        },
                        required: true,
                        allow_multiple: false,
                        description: String::new(),
                    }],
                },
            ],
            link_types: vec![LinkTypeSchema {
                kind: "resolves_to".into(),
                description: String::new(),
                allowed_sources: vec!["domain".into()],
                allowed_targets: vec!["ip".into()],
                allow_self_loop: false,
                max_per_source: Some(2),
            }],
        }
    }

    #[test]
    fn schema_definition_rejects_duplicates_empty_names_enums_and_zero_cardinality() {
        let mut schema = sample_schema();
        schema.object_types.push(ObjectTypeSchema {
            name: "Domain".into(),
            description: String::new(),
            properties: Vec::new(),
        });
        assert!(
            validate_schema_definition(&schema)
                .expect_err("dup")
                .message
                .contains("duplicate object type")
        );
        let mut schema = sample_schema();
        schema.object_types[0].name = "   ".into();
        assert!(
            validate_schema_definition(&schema)
                .expect_err("empty")
                .message
                .contains("must not be empty")
        );
        let mut schema = sample_schema();
        schema.object_types[0].properties.push(PropertySchema {
            key: "Registrar".into(),
            value_type: PropertyValueType::String,
            required: false,
            allow_multiple: true,
            description: String::new(),
        });
        assert!(
            validate_schema_definition(&schema)
                .expect_err("dup prop")
                .message
                .contains("duplicate property key")
        );
        let mut schema = sample_schema();
        schema.object_types[1].properties[0].value_type =
            PropertyValueType::Enum { values: vec![] };
        assert!(
            validate_schema_definition(&schema)
                .expect_err("empty enum")
                .message
                .contains("at least one value")
        );
        let mut schema = sample_schema();
        schema.link_types[0].max_per_source = Some(0);
        assert!(
            validate_schema_definition(&schema)
                .expect_err("zero")
                .message
                .contains("must not be 0")
        );
        let mut schema = sample_schema();
        schema.link_types.push(LinkTypeSchema {
            kind: "RESOLVES_TO".into(),
            description: String::new(),
            allowed_sources: Vec::new(),
            allowed_targets: Vec::new(),
            allow_self_loop: false,
            max_per_source: None,
        });
        assert!(
            validate_schema_definition(&schema)
                .expect_err("dup link")
                .message
                .contains("duplicate link type")
        );
    }

    #[test]
    fn every_property_value_type_is_checked_including_non_finite_floats() {
        let schema = OntologySchema {
            mode: SchemaMode::Advisory,
            object_types: vec![ObjectTypeSchema {
                name: "domain".into(),
                description: String::new(),
                properties: vec![
                    PropertySchema {
                        key: "i".into(),
                        value_type: PropertyValueType::Integer,
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                    PropertySchema {
                        key: "f".into(),
                        value_type: PropertyValueType::Float,
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                    PropertySchema {
                        key: "b".into(),
                        value_type: PropertyValueType::Boolean,
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                    PropertySchema {
                        key: "t".into(),
                        value_type: PropertyValueType::Timestamp,
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                    PropertySchema {
                        key: "e".into(),
                        value_type: PropertyValueType::Enum {
                            values: vec!["alpha".into()],
                        },
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                    PropertySchema {
                        key: "u".into(),
                        value_type: PropertyValueType::Uri,
                        required: false,
                        allow_multiple: true,
                        description: String::new(),
                    },
                ],
            }],
            link_types: Vec::new(),
        };
        let mut domain = entity(EntityKind::Domain, "example.com", 1);
        let inv = investigation();
        domain.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv);
        data.entities.push(domain.clone());
        data.property_assertions.extend([
            assertion(domain.id, "i", "not-int"),
            assertion(domain.id, "f", "NaN"),
            assertion(domain.id, "f", "inf"),
            assertion(domain.id, "b", "TRUE"),
            assertion(domain.id, "t", "yesterday"),
            assertion(domain.id, "e", "beta"),
            assertion(domain.id, "u", "not a uri"),
        ]);
        // Second float assertion would be two values; replace with one NaN only for clarity.
        data.property_assertions
            .retain(|item| !(item.key == "f" && item.value == "inf"));
        data.property_assertions
            .push(assertion(domain.id, "f", "inf"));
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        assert!(!report.conformant);
        let kinds: BTreeSet<_> = report
            .violations
            .iter()
            .map(|violation| violation.kind)
            .collect();
        assert!(kinds.contains(&ViolationKind::InvalidPropertyType));
        assert!(
            report
                .violations
                .iter()
                .any(|violation| violation.key.as_deref() == Some("f")
                    && violation.detail.contains("NaN"))
        );
        assert!(
            report
                .violations
                .iter()
                .any(|violation| violation.key.as_deref() == Some("f")
                    && violation.detail.contains("inf"))
        );
        assert!(value_matches_type("42", &PropertyValueType::Integer));
        assert!(value_matches_type("3.14", &PropertyValueType::Float));
        assert!(!value_matches_type("NaN", &PropertyValueType::Float));
        assert!(!value_matches_type("inf", &PropertyValueType::Float));
        assert!(!value_matches_type("-inf", &PropertyValueType::Float));
        assert!(value_matches_type("true", &PropertyValueType::Boolean));
        assert!(!value_matches_type("True", &PropertyValueType::Boolean));
        assert!(value_matches_type(
            "2024-01-02T03:04:05Z",
            &PropertyValueType::Timestamp
        ));
        assert!(value_matches_type(
            "https://example.com/path",
            &PropertyValueType::Uri
        ));
        assert!(value_matches_type(
            "http://example.com",
            &PropertyValueType::Uri
        ));
        assert!(value_matches_type(
            "mailto:analyst@example.com",
            &PropertyValueType::Uri
        ));
        assert!(!value_matches_type(
            "://missing-scheme",
            &PropertyValueType::Uri
        ));
    }

    #[test]
    fn every_violation_kind_is_emitted() {
        let mut schema = sample_schema();
        schema.mode = SchemaMode::StrictLinks;
        schema.link_types[0].max_per_source = Some(1);
        let inv = investigation();
        let mut domain = entity(EntityKind::Domain, "example.com", 1);
        domain.investigation_id = inv.id;
        let mut ip = entity(EntityKind::Ip, "192.0.2.1", 2);
        ip.investigation_id = inv.id;
        let mut other_ip = entity(EntityKind::Ip, "192.0.2.2", 3);
        other_ip.investigation_id = inv.id;
        let mut org = entity(EntityKind::Organization, "Acme", 4);
        org.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv);
        data.entities
            .extend([domain.clone(), ip.clone(), other_ip.clone(), org.clone()]);
        data.property_assertions.extend([
            assertion(domain.id, "score", "nope"),
            assertion(domain.id, "score", "1"),
            assertion(domain.id, "score", "2"),
        ]);
        data.relationships.extend([
            relationship(domain.id, domain.id, "resolves_to", 1),
            relationship(org.id, ip.id, "resolves_to", 2),
            relationship(domain.id, ip.id, "resolves_to", 3),
            relationship(domain.id, other_ip.id, "resolves_to", 4),
            relationship(domain.id, ip.id, "mentions", 5),
        ]);
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        let kinds: BTreeSet<_> = report
            .violations
            .iter()
            .map(|violation| violation.kind)
            .collect();
        assert!(kinds.contains(&ViolationKind::MissingRequiredProperty));
        assert!(kinds.contains(&ViolationKind::InvalidPropertyType));
        assert!(kinds.contains(&ViolationKind::MultipleValuesNotAllowed));
        assert!(kinds.contains(&ViolationKind::UndeclaredLinkKind));
        assert!(kinds.contains(&ViolationKind::InvalidLinkEndpoint));
        assert!(kinds.contains(&ViolationKind::SelfLoopNotAllowed));
        assert!(kinds.contains(&ViolationKind::LinkCardinalityExceeded));
    }

    #[test]
    fn absorbed_entities_are_excluded_from_checks() {
        let schema = sample_schema();
        let inv = investigation();
        let mut survivor = entity(EntityKind::Domain, "example.com", 1);
        survivor.investigation_id = inv.id;
        let mut absorbed = entity(EntityKind::Domain, "www.example.com", 2);
        absorbed.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv.clone());
        data.entities.extend([survivor.clone(), absorbed.clone()]);
        data.property_assertions
            .push(assertion(survivor.id, "registrar", "Example Registrar"));
        data.resolutions.push(Resolution {
            id: Uuid::new_v4(),
            investigation_id: inv.id,
            seq: 1,
            canonical_id: survivor.id,
            constituent_ids: vec![survivor.id, absorbed.id],
            status: ResolutionStatus::Active,
            created_by: "tester".into(),
            reason: String::new(),
            property_writes: Vec::new(),
            source_writes: Vec::new(),
            created_at: now(),
            unresolved_at: None,
            unresolved_by: None,
        });
        data.relationships
            .push(relationship(absorbed.id, absorbed.id, "resolves_to", 1));
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        assert_eq!(report.entities_checked, 1);
        assert!(
            report
                .violations
                .iter()
                .all(|violation| violation.subject_id != absorbed.id)
        );
    }

    #[test]
    fn as_of_and_max_marking_never_leak_above_ceiling_ids() {
        let schema = sample_schema();
        let mut inv = investigation();
        inv.marking = Marking::TlpGreen;
        let mut green = entity(EntityKind::Domain, "green.example", 1);
        green.investigation_id = inv.id;
        green.fields.push(OBJECT_MARKING_FIELD, "tlp:green");
        let mut red = entity(EntityKind::Domain, "red.example", 2);
        red.investigation_id = inv.id;
        red.fields.push(OBJECT_MARKING_FIELD, "tlp:red");
        let mut data = InvestigationData::empty(inv);
        data.entities.extend([green.clone(), red.clone()]);
        let mut early = assertion(green.id, "registrar", "Early");
        early.asserted_at = stamp(2024, 1, 1);
        early.valid_from = Some(stamp(2024, 1, 1));
        early.valid_to = Some(stamp(2024, 2, 1));
        let mut late = assertion(green.id, "registrar", "Late");
        late.asserted_at = stamp(2024, 3, 1);
        late.valid_from = Some(stamp(2024, 3, 1));
        data.property_assertions.extend([early, late]);
        data.property_assertions
            .push(assertion(red.id, "registrar", "Secret Registrar"));
        data.relationships
            .push(relationship(red.id, red.id, "resolves_to", 1));
        let report = validate_investigation_schema(
            &data,
            &schema,
            &SchemaValidationOptions {
                max_marking: Some(Marking::TlpGreen),
                as_of: Some(stamp(2024, 1, 15)),
                known_at: None,
            },
        );
        assert!(report.redaction_manifest.is_some());
        assert!(
            report
                .violations
                .iter()
                .all(|violation| violation.subject_id != red.id)
        );
        let blob = report.to_markdown();
        assert!(!blob.contains(&red.id.to_string()));
        assert!(!blob.contains("Secret Registrar"));
        assert!(!blob.contains("red.example"));
        // At Jan 15 the required registrar is present via the early assertion.
        assert!(
            !report
                .violations
                .iter()
                .any(|violation| violation.kind == ViolationKind::MissingRequiredProperty)
        );
    }

    #[test]
    fn custom_entity_kind_matches_object_type_schema() {
        let schema = sample_schema();
        let inv = investigation();
        let mut shell = entity(
            EntityKind::Other("shell_company".into()),
            "Acme Holdings",
            1,
        );
        shell.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv);
        data.entities.push(shell.clone());
        data.property_assertions
            .push(assertion(shell.id, "jurisdiction", "US"));
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        assert!(
            report
                .violations
                .iter()
                .any(|violation| violation.kind == ViolationKind::InvalidPropertyType)
        );
    }

    #[test]
    fn invalid_schema_definition_keeps_report_count_invariants() {
        let inv = investigation();
        let data = InvestigationData::empty(inv);
        let mut schema = sample_schema();
        schema.object_types[0].name.clear();
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        assert!(!report.conformant);
        assert_eq!(report.violations.len(), 1);
        assert_eq!(report.violation_count, 1);
        assert_eq!(report.violation_count, report.violations.len() as u64);
        assert_eq!(report.by_kind.values().sum::<u64>(), report.violation_count);
        assert_eq!(
            report.violations[0].kind,
            ViolationKind::InvalidSchemaDefinition
        );
        assert_eq!(report.by_kind.get("invalid_schema_definition"), Some(&1));
        assert!(
            report.violations[0]
                .detail
                .contains("schema definition invalid")
        );
    }

    #[test]
    fn markdown_and_json_renderers_are_deterministic() {
        let schema = sample_schema();
        let inv = investigation();
        let mut domain = entity(EntityKind::Domain, "example.com", 1);
        domain.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv);
        data.entities.push(domain);
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        let markdown = report.to_markdown();
        let again = report.to_markdown();
        assert_eq!(markdown, again);
        let json = report.to_json_pretty().expect("json");
        assert!(json.contains("missing_required_property"));
        assert!(json.contains("\"conformant\": false"));
    }

    #[test]
    fn conformance_pct_is_100_when_unchecked_or_clean() {
        assert_eq!(round_conformance_pct(0, 0, 0), 100.0);
        assert_eq!(round_conformance_pct(0, 0, 1), 100.0);
        assert_eq!(round_conformance_pct(5, 5, 0), 100.0);
        assert_eq!(round_conformance_pct(1, 2, 1), 50.0);
        assert_eq!(round_conformance_pct(2, 3, 1), 66.7);
    }

    #[test]
    fn schema_conformance_report_enriches_entity_and_relationship_subjects() {
        let schema = sample_schema();
        let inv = investigation();
        let mut domain = entity(EntityKind::Domain, "example.com", 1);
        domain.investigation_id = inv.id;
        let mut ip = entity(EntityKind::Ip, "192.0.2.1", 2);
        ip.investigation_id = inv.id;
        let mut data = InvestigationData::empty(inv);
        data.entities.extend([domain.clone(), ip.clone()]);
        data.relationships
            .push(relationship(domain.id, domain.id, "resolves_to", 1));
        let report =
            validate_investigation_schema(&data, &schema, &SchemaValidationOptions::default());
        let conformance = build_schema_conformance_report(&data, &report);
        assert_eq!(
            conformance.total_checked,
            report.entities_checked + report.relationships_checked
        );
        assert!(conformance.violation_count > 0);
        assert!(
            conformance.violations.iter().any(|violation| {
                violation.short_ref == domain.short_ref().to_string()
                    && violation.entity_kind == "domain"
                    && violation.display_label == "example.com"
                    && violation.rule == "missing_required_property"
                    && violation.field.as_deref() == Some("registrar")
            }),
            "{:?}",
            conformance.violations
        );
        assert!(
            conformance.violations.iter().any(|violation| {
                violation.short_ref.starts_with('R') && violation.rule == "self_loop_not_allowed"
            }),
            "{:?}",
            conformance.violations
        );
        let again = build_schema_conformance_report(&data, &report);
        assert_eq!(conformance, again);
    }
}
