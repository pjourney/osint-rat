//! Visual Ontology Query Builder & Facet Explorer.
//!
//! Pure domain model and deterministic OQL compiler. No SQLite, no network I/O.
//! Callers apply [`snapshot_as_of`] and [`redact_investigation`] **before**
//! filtering, compiling result rows, or counting facet histograms so above-ceiling
//! objects never appear in `rows` or inflate `facets`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::finding::Finding;
use super::marking::Marking;
use super::oql::parse_oql;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::relationship::{Relationship, normalize_relationship_kind};
use super::source::{Source, SourceKind};
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workbench::REDACTED_CASE_NAME;
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by the visual query builder (32 KiB).
pub const MAX_VISUAL_QUERY_PAYLOAD_BYTES: usize = 32 * 1024;

/// Default row cap when the caller omits `limit`.
pub const DEFAULT_VISUAL_QUERY_LIMIT: usize = 100;

/// Inclusive lower bound for `limit`.
pub const MIN_VISUAL_QUERY_LIMIT: usize = 1;

/// Inclusive upper bound for `limit`.
pub const MAX_VISUAL_QUERY_LIMIT: usize = 500;

/// Maximum predicate buckets returned in `top_predicates`.
pub const MAX_TOP_PREDICATES: usize = 12;

/// Query target for a visual ontology query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualQueryTarget {
    #[default]
    Entities,
    Links,
    Evidence,
}

impl VisualQueryTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entities => "entities",
            Self::Links => "links",
            Self::Evidence => "evidence",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, VisualQueryError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "entities" | "entity" => Ok(Self::Entities),
            "links" | "link" | "relationships" | "relationship" => Ok(Self::Links),
            "evidence" | "sources" | "findings" => Ok(Self::Evidence),
            other => Err(VisualQueryError::bad_request(format!(
                "invalid target {other:?}; use entities, links, or evidence"
            ))),
        }
    }
}

/// Unvalidated JSON body for `POST …/query-builder/run`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct VisualQueryRequest {
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub provenances: Vec<String>,
    #[serde(default)]
    pub markings: Vec<String>,
    #[serde(default)]
    pub min_confidence: Option<f64>,
    #[serde(default)]
    pub value_contains: Option<String>,
    #[serde(default)]
    pub predicate: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
}

/// Validated visual query specification.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualQuerySpec {
    pub target: VisualQueryTarget,
    pub kinds: Vec<String>,
    pub provenances: Vec<Provenance>,
    pub markings: Vec<Marking>,
    pub min_confidence: Option<f64>,
    pub value_contains: Option<String>,
    pub predicate: Option<String>,
    pub limit: usize,
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// One facet histogram bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacetBucket {
    pub key: String,
    pub label: String,
    pub count: usize,
}

/// Facet histograms over the matched object set (pre-limit).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualQueryFacets {
    pub by_kind: Vec<FacetBucket>,
    pub by_provenance: Vec<FacetBucket>,
    pub by_marking: Vec<FacetBucket>,
    pub by_confidence_band: Vec<FacetBucket>,
    pub top_predicates: Vec<FacetBucket>,
}

/// One matched object row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisualQueryRow {
    pub id: Uuid,
    pub target: String,
    pub kind: String,
    pub label: String,
    pub sublabel: String,
    pub provenance: String,
    pub marking: String,
    pub confidence: Option<f64>,
    pub degree: usize,
    pub created_at: Timestamp,
}

/// Read-only visual query result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisualQueryResultView {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    pub target: String,
    pub compiled_oql: String,
    pub total_before_filter: usize,
    pub matched_count: usize,
    pub truncated: bool,
    pub facets: VisualQueryFacets,
    pub rows: Vec<VisualQueryRow>,
}

/// Validation / assembly errors for the visual query builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VisualQueryError {
    BadRequest(String),
}

impl VisualQueryError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }
}

impl std::fmt::Display for VisualQueryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for VisualQueryError {}

/// Validates a raw request. Timestamp strings are parsed by the caller and passed in.
pub fn validate_visual_query_spec(
    request: &VisualQueryRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<VisualQuerySpec, VisualQueryError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(VisualQueryError::bad_request("known_at requires as_of"));
    }
    let target = match request.target.as_deref() {
        None => VisualQueryTarget::Entities,
        Some(raw) => VisualQueryTarget::parse(raw)?,
    };
    let kinds = validate_kinds(target, &request.kinds)?;
    let provenances = validate_provenances(&request.provenances)?;
    let markings = validate_markings(&request.markings)?;
    let min_confidence = validate_min_confidence(request.min_confidence)?;
    let value_contains = request
        .value_contains
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let predicate = request
        .predicate
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(normalize_relationship_kind);
    let limit = clamp_limit(request.limit);
    let max_marking = match request.max_marking.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            VisualQueryError::bad_request(format!("invalid max_marking: {error}"))
        })?),
    };
    Ok(VisualQuerySpec {
        target,
        kinds,
        provenances,
        markings,
        min_confidence,
        value_contains,
        predicate,
        limit,
        max_marking,
        as_of,
        known_at,
    })
}

/// Compiles a validated spec into canonical OQL accepted by [`parse_oql`].
pub fn compile_visual_query_oql(spec: &VisualQuerySpec) -> Result<String, VisualQueryError> {
    let mut clauses: Vec<String> = Vec::new();
    if spec.target == VisualQueryTarget::Entities && !spec.kinds.is_empty() {
        clauses.push(compile_kind_clause(&spec.kinds));
    }
    if !spec.provenances.is_empty() {
        clauses.push(compile_provenance_clause(&spec.provenances));
    }
    if !spec.markings.is_empty() {
        clauses.push(compile_marking_clause(&spec.markings));
    }
    if let Some(needle) = spec.value_contains.as_deref() {
        clauses.push(format!("label ~ {}", escape_oql_string(needle)));
    }
    if let Some(predicate) = spec.predicate.as_deref() {
        clauses.push(format!("has rel {}", escape_oql_string(predicate)));
    }
    if clauses.is_empty() {
        clauses.push("degree >= 0".to_string());
    }
    let mut compiled = clauses.join(" AND ");
    compiled.push_str(" ORDER BY label ASC LIMIT ");
    compiled.push_str(&spec.limit.to_string());
    parse_oql(&compiled).map_err(|error| {
        VisualQueryError::bad_request(format!("compiled OQL failed to parse: {error}"))
    })?;
    Ok(compiled)
}

/// Runs a visual query after bi-temporal projection and TLP redaction.
pub fn run_visual_query(
    data: &InvestigationData,
    spec: &VisualQuerySpec,
) -> Result<VisualQueryResultView, VisualQueryError> {
    let compiled_oql = compile_visual_query_oql(spec)?;
    let original_marking = data.investigation.marking;
    let case_exceeds_ceiling = spec
        .max_marking
        .is_some_and(|ceiling| original_marking.exceeds(ceiling));
    let visible = prepare_visible_data(data, spec);
    let case_name = if case_exceeds_ceiling {
        REDACTED_CASE_NAME.to_string()
    } else {
        visible.investigation.name.clone()
    };
    let matched = match spec.target {
        VisualQueryTarget::Entities => match_entities(&visible, spec),
        VisualQueryTarget::Links => match_links(&visible, spec),
        VisualQueryTarget::Evidence => match_evidence(&visible, spec),
    };
    let total_before_filter = count_target(&visible, spec.target);
    let matched_count = matched.len();
    let facets = build_facets(&visible, spec.target, &matched);
    let truncated = matched_count > spec.limit;
    let rows = matched.into_iter().take(spec.limit).collect();
    Ok(VisualQueryResultView {
        case_id: data.investigation.id,
        case_name,
        effective_marking: visible.investigation.marking,
        target: spec.target.as_str().to_string(),
        compiled_oql,
        total_before_filter,
        matched_count,
        truncated,
        facets,
        rows,
    })
}

fn prepare_visible_data(data: &InvestigationData, spec: &VisualQuerySpec) -> InvestigationData {
    let mut snapshot = match spec.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, spec.known_at)),
        None => data.clone(),
    };
    if let Some(ceiling) = spec.known_at.or(spec.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    match spec.max_marking {
        Some(ceiling) => redact_investigation(&snapshot, ceiling).0,
        None => snapshot,
    }
}

fn retain_records_known_at(data: &mut InvestigationData, ceiling: Timestamp) {
    data.entities.retain(|entity| entity.created_at <= ceiling);
    let kept: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    data.relationships.retain(|relationship| {
        relationship.created_at <= ceiling
            && kept.contains(&relationship.from_id)
            && kept.contains(&relationship.to_id)
    });
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
    data.sources.retain(|source| source.retrieved_at <= ceiling);
}

fn validate_kinds(
    target: VisualQueryTarget,
    raw: &[String],
) -> Result<Vec<String>, VisualQueryError> {
    let mut kinds = Vec::new();
    for value in raw {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = match target {
            VisualQueryTarget::Entities | VisualQueryTarget::Links => EntityKind::parse_known(trimmed)
                .map(|kind| kind.as_str().to_string())
                .ok_or_else(|| {
                    VisualQueryError::bad_request(format!(
                        "unknown entity kind {trimmed:?}; use a built-in kind such as domain, ip, or email"
                    ))
                })?,
            VisualQueryTarget::Evidence => parse_evidence_kind(trimmed)?,
        };
        if !kinds.iter().any(|existing| existing == &canonical) {
            kinds.push(canonical);
        }
    }
    kinds.sort();
    Ok(kinds)
}

fn parse_evidence_kind(raw: &str) -> Result<String, VisualQueryError> {
    if raw.eq_ignore_ascii_case("finding") || raw.eq_ignore_ascii_case("claim") {
        return Ok("finding".to_string());
    }
    SourceKind::parse_known(raw)
        .map(|kind| kind.as_str().to_string())
        .ok_or_else(|| {
            VisualQueryError::bad_request(format!(
                "unknown evidence kind {raw:?}; use finding or a source kind such as dns, http, or rdap"
            ))
        })
}

fn validate_provenances(raw: &[String]) -> Result<Vec<Provenance>, VisualQueryError> {
    let mut provenances = Vec::new();
    for value in raw {
        let parsed = parse_visual_provenance(value)?;
        if !provenances.contains(&parsed) {
            provenances.push(parsed);
        }
    }
    provenances.sort();
    Ok(provenances)
}

fn parse_visual_provenance(raw: &str) -> Result<Provenance, VisualQueryError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "collected" | "col" | "collector" => Ok(Provenance::Collected),
        "extracted" | "external" | "ext" | "original" => Ok(Provenance::External),
        "analyst" | "anl" | "analytical" => Ok(Provenance::Analyst),
        "ai" | "agent" => Ok(Provenance::Agent),
        other => Err(VisualQueryError::bad_request(format!(
            "invalid provenance {other:?}; use collected, extracted, analyst, or ai"
        ))),
    }
}

fn validate_markings(raw: &[String]) -> Result<Vec<Marking>, VisualQueryError> {
    let mut markings = Vec::new();
    for value in raw {
        let parsed = Marking::parse(value).map_err(|error| {
            VisualQueryError::bad_request(format!("invalid marking {value:?}: {error}"))
        })?;
        if !markings.contains(&parsed) {
            markings.push(parsed);
        }
    }
    markings.sort_by_key(|marking| marking.sensitivity_rank());
    Ok(markings)
}

fn validate_min_confidence(value: Option<f64>) -> Result<Option<f64>, VisualQueryError> {
    let Some(confidence) = value else {
        return Ok(None);
    };
    if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
        return Err(VisualQueryError::bad_request(
            "min_confidence must be a finite number in [0.0, 1.0]",
        ));
    }
    Ok(Some(confidence))
}

fn clamp_limit(limit: Option<usize>) -> usize {
    match limit {
        None => DEFAULT_VISUAL_QUERY_LIMIT,
        Some(value) => value.clamp(MIN_VISUAL_QUERY_LIMIT, MAX_VISUAL_QUERY_LIMIT),
    }
}

fn compile_kind_clause(kinds: &[String]) -> String {
    if kinds.len() == 1 {
        format!("kind = {}", kinds[0])
    } else {
        format!("kind in ({})", kinds.join(", "))
    }
}

fn compile_provenance_clause(provenances: &[Provenance]) -> String {
    let tokens: Vec<&str> = provenances
        .iter()
        .copied()
        .map(provenance_oql_token)
        .collect();
    if tokens.len() == 1 {
        format!("provenance = {}", tokens[0])
    } else {
        format!("provenance in ({})", tokens.join(", "))
    }
}

fn provenance_oql_token(provenance: Provenance) -> &'static str {
    match provenance {
        Provenance::Collected => "COL",
        Provenance::External => "EXT",
        Provenance::Analyst | Provenance::Analytical => "ANL",
        Provenance::Agent => "AI",
    }
}

fn compile_marking_clause(markings: &[Marking]) -> String {
    if markings.len() == 1 {
        format!("marking = {}", markings[0].as_str())
    } else {
        let parts: Vec<String> = markings
            .iter()
            .map(|marking| format!("marking = {}", marking.as_str()))
            .collect();
        format!("({})", parts.join(" OR "))
    }
}

/// Escapes a string for an OQL double-quoted literal so user text cannot break out.
pub fn escape_oql_string(value: &str) -> String {
    let mut escaped = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            other => escaped.push(other),
        }
    }
    escaped.push('"');
    escaped
}

fn count_target(data: &InvestigationData, target: VisualQueryTarget) -> usize {
    match target {
        VisualQueryTarget::Entities => visible_entities(data).len(),
        VisualQueryTarget::Links => visible_links(data).len(),
        VisualQueryTarget::Evidence => data.sources.len() + data.findings.len(),
    }
}

fn visible_entities(data: &InvestigationData) -> Vec<&Entity> {
    data.entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .collect()
}

fn visible_links(data: &InvestigationData) -> Vec<&Relationship> {
    let visible: HashSet<Uuid> = visible_entities(data)
        .into_iter()
        .map(|entity| entity.id)
        .collect();
    data.relationships
        .iter()
        .filter(|relationship| {
            let from_id = data.canonical_id(relationship.from_id);
            let to_id = data.canonical_id(relationship.to_id);
            from_id != to_id && visible.contains(&from_id) && visible.contains(&to_id)
        })
        .collect()
}

fn match_entities(data: &InvestigationData, spec: &VisualQuerySpec) -> Vec<VisualQueryRow> {
    let degrees = entity_degrees(data);
    let mut rows: Vec<VisualQueryRow> = visible_entities(data)
        .into_iter()
        .filter(|entity| entity_matches(data, entity, spec))
        .map(|entity| {
            entity_row(
                data,
                entity,
                degrees.get(&entity.id).copied().unwrap_or(0),
                entity_confidence(data, entity.id),
            )
        })
        .collect();
    sort_rows(&mut rows);
    rows
}

fn match_links(data: &InvestigationData, spec: &VisualQuerySpec) -> Vec<VisualQueryRow> {
    let mut rows: Vec<VisualQueryRow> = visible_links(data)
        .into_iter()
        .filter(|relationship| link_matches(data, relationship, spec))
        .map(|relationship| link_row(data, relationship))
        .collect();
    sort_rows(&mut rows);
    rows
}

fn match_evidence(data: &InvestigationData, spec: &VisualQuerySpec) -> Vec<VisualQueryRow> {
    let mut rows = Vec::new();
    for source in &data.sources {
        if evidence_source_matches(data, source, spec) {
            rows.push(source_row(data, source));
        }
    }
    for finding in &data.findings {
        if evidence_finding_matches(data, finding, spec) {
            rows.push(finding_row(data, finding));
        }
    }
    sort_rows(&mut rows);
    rows
}

fn entity_matches(data: &InvestigationData, entity: &Entity, spec: &VisualQuerySpec) -> bool {
    if !spec.kinds.is_empty() && !spec.kinds.iter().any(|kind| kind == entity.kind.as_str()) {
        return false;
    }
    if !provenance_allowed(entity.provenance, &spec.provenances) {
        return false;
    }
    let marking = entity_effective_marking(data, entity);
    if !marking_allowed(marking, &spec.markings) {
        return false;
    }
    if let Some(needle) = spec.value_contains.as_deref()
        && !contains_ignore_case(entity.display_name(), needle)
        && !contains_ignore_case(&entity.value, needle)
    {
        return false;
    }
    if let Some(predicate) = spec.predicate.as_deref()
        && !entity_has_predicate(data, entity.id, predicate)
    {
        return false;
    }
    confidence_allowed(entity_confidence(data, entity.id), spec.min_confidence)
}

fn link_matches(
    data: &InvestigationData,
    relationship: &Relationship,
    spec: &VisualQuerySpec,
) -> bool {
    if !spec.kinds.is_empty() {
        let from_kind = endpoint_kind(data, relationship.from_id);
        let to_kind = endpoint_kind(data, relationship.to_id);
        let matches_kind = spec.kinds.iter().any(|kind| {
            from_kind.as_deref() == Some(kind.as_str()) || to_kind.as_deref() == Some(kind.as_str())
        });
        if !matches_kind {
            return false;
        }
    }
    if !provenance_allowed(relationship.provenance, &spec.provenances) {
        return false;
    }
    let marking = link_effective_marking(data, relationship);
    if !marking_allowed(marking, &spec.markings) {
        return false;
    }
    if !confidence_allowed(
        confidence_score(relationship.confidence),
        spec.min_confidence,
    ) {
        return false;
    }
    if let Some(needle) = spec.value_contains.as_deref()
        && !contains_ignore_case(&relationship.kind, needle)
        && !contains_ignore_case(&relationship.notes, needle)
        && !endpoint_label_contains(data, relationship, needle)
    {
        return false;
    }
    if let Some(predicate) = spec.predicate.as_deref()
        && normalize_relationship_kind(&relationship.kind) != predicate
    {
        return false;
    }
    true
}

fn evidence_source_matches(
    data: &InvestigationData,
    source: &Source,
    spec: &VisualQuerySpec,
) -> bool {
    if !spec.kinds.is_empty() && !spec.kinds.iter().any(|kind| kind == source.kind.as_str()) {
        return false;
    }
    if !provenance_allowed(source.provenance, &spec.provenances) {
        return false;
    }
    let marking = source_effective_marking(data, source);
    if !marking_allowed(marking, &spec.markings) {
        return false;
    }
    if spec.min_confidence.is_some() {
        return false;
    }
    if let Some(needle) = spec.value_contains.as_deref()
        && !contains_ignore_case(&source.title, needle)
        && !contains_ignore_case(&source.content, needle)
    {
        return false;
    }
    spec.predicate.is_none()
}

fn evidence_finding_matches(
    data: &InvestigationData,
    finding: &Finding,
    spec: &VisualQuerySpec,
) -> bool {
    if !spec.kinds.is_empty() && !spec.kinds.iter().any(|kind| kind == "finding") {
        return false;
    }
    if !provenance_allowed(finding.provenance, &spec.provenances) {
        return false;
    }
    let marking = finding_effective_marking(data, finding);
    if !marking_allowed(marking, &spec.markings) {
        return false;
    }
    if !confidence_allowed(confidence_score(finding.confidence), spec.min_confidence) {
        return false;
    }
    if let Some(needle) = spec.value_contains.as_deref()
        && !contains_ignore_case(&finding.title, needle)
        && !contains_ignore_case(&finding.details, needle)
    {
        return false;
    }
    spec.predicate.is_none()
}

fn provenance_allowed(provenance: Provenance, allowed: &[Provenance]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    allowed
        .iter()
        .any(|wanted| provenance_matches(*wanted, provenance))
}

fn provenance_matches(wanted: Provenance, actual: Provenance) -> bool {
    match wanted {
        Provenance::Analyst => actual == Provenance::Analyst || actual == Provenance::Analytical,
        other => actual == other,
    }
}

fn marking_allowed(marking: Marking, allowed: &[Marking]) -> bool {
    allowed.is_empty() || allowed.contains(&marking)
}

fn confidence_allowed(score: Option<f64>, minimum: Option<f64>) -> bool {
    let Some(minimum) = minimum else {
        return true;
    };
    score.is_some_and(|value| value >= minimum)
}

fn confidence_score(confidence: Confidence) -> Option<f64> {
    match confidence {
        Confidence::Unknown => None,
        Confidence::Low => Some(0.25),
        Confidence::Medium => Some(0.65),
        Confidence::High => Some(0.85),
        Confidence::Confirmed => Some(1.0),
    }
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

fn entity_confidence(data: &InvestigationData, entity_id: Uuid) -> Option<f64> {
    let mut best: Option<f64> = None;
    for relationship in visible_links(data) {
        let incident = data.canonical_id(relationship.from_id) == entity_id
            || data.canonical_id(relationship.to_id) == entity_id;
        if !incident {
            continue;
        }
        if let Some(score) = confidence_score(relationship.confidence) {
            best = Some(best.map_or(score, |current| current.max(score)));
        }
    }
    best
}

fn entity_has_predicate(data: &InvestigationData, entity_id: Uuid, predicate: &str) -> bool {
    visible_links(data).into_iter().any(|relationship| {
        normalize_relationship_kind(&relationship.kind) == predicate
            && (data.canonical_id(relationship.from_id) == entity_id
                || data.canonical_id(relationship.to_id) == entity_id)
    })
}

fn endpoint_kind(data: &InvestigationData, entity_id: Uuid) -> Option<String> {
    let canonical = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical)
        .map(|entity| entity.kind.as_str().to_string())
}

fn endpoint_label_contains(
    data: &InvestigationData,
    relationship: &Relationship,
    needle: &str,
) -> bool {
    [relationship.from_id, relationship.to_id]
        .into_iter()
        .any(|entity_id| {
            let canonical = data.canonical_id(entity_id);
            data.entities.iter().any(|entity| {
                entity.id == canonical
                    && (contains_ignore_case(entity.display_name(), needle)
                        || contains_ignore_case(&entity.value, needle))
            })
        })
}

fn entity_effective_marking(data: &InvestigationData, entity: &Entity) -> Marking {
    effective_marking(data.investigation.marking, entity.marking())
}

fn source_effective_marking(data: &InvestigationData, source: &Source) -> Marking {
    effective_marking(
        data.investigation.marking,
        marking_from_fields(&source.fields),
    )
}

fn finding_effective_marking(data: &InvestigationData, finding: &Finding) -> Marking {
    effective_marking(data.investigation.marking, finding.marking)
}

fn link_effective_marking(data: &InvestigationData, relationship: &Relationship) -> Marking {
    let from = data
        .entities
        .iter()
        .find(|entity| entity.id == data.canonical_id(relationship.from_id))
        .map(|entity| entity.marking())
        .unwrap_or(Marking::Unmarked);
    let to = data
        .entities
        .iter()
        .find(|entity| entity.id == data.canonical_id(relationship.to_id))
        .map(|entity| entity.marking())
        .unwrap_or(Marking::Unmarked);
    effective_marking(data.investigation.marking, from).restrict(to)
}

fn entity_row(
    data: &InvestigationData,
    entity: &Entity,
    degree: usize,
    confidence: Option<f64>,
) -> VisualQueryRow {
    VisualQueryRow {
        id: entity.id,
        target: VisualQueryTarget::Entities.as_str().to_string(),
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        sublabel: entity.value.clone(),
        provenance: provenance_badge(entity.provenance).to_string(),
        marking: entity_effective_marking(data, entity).as_str().to_string(),
        confidence,
        degree,
        created_at: entity.created_at,
    }
}

fn link_row(data: &InvestigationData, relationship: &Relationship) -> VisualQueryRow {
    let from_label = endpoint_label(data, relationship.from_id);
    let to_label = endpoint_label(data, relationship.to_id);
    VisualQueryRow {
        id: relationship.id,
        target: VisualQueryTarget::Links.as_str().to_string(),
        kind: normalize_relationship_kind(&relationship.kind),
        label: format!("{from_label} → {to_label}"),
        sublabel: relationship.kind.clone(),
        provenance: provenance_badge(relationship.provenance).to_string(),
        marking: link_effective_marking(data, relationship)
            .as_str()
            .to_string(),
        confidence: confidence_score(relationship.confidence),
        degree: 2,
        created_at: relationship.created_at,
    }
}

fn source_row(data: &InvestigationData, source: &Source) -> VisualQueryRow {
    VisualQueryRow {
        id: source.id,
        target: VisualQueryTarget::Evidence.as_str().to_string(),
        kind: source.kind.as_str().to_string(),
        label: source.title.clone(),
        sublabel: source
            .collector
            .clone()
            .unwrap_or_else(|| source.kind.as_str().to_string()),
        provenance: provenance_badge(source.provenance).to_string(),
        marking: source_effective_marking(data, source).as_str().to_string(),
        confidence: None,
        degree: source_degree(data, source.id),
        created_at: source.retrieved_at,
    }
}

fn finding_row(data: &InvestigationData, finding: &Finding) -> VisualQueryRow {
    VisualQueryRow {
        id: finding.id,
        target: VisualQueryTarget::Evidence.as_str().to_string(),
        kind: "finding".to_string(),
        label: finding.title.clone(),
        sublabel: finding.details.clone(),
        provenance: provenance_badge(finding.provenance).to_string(),
        marking: finding_effective_marking(data, finding)
            .as_str()
            .to_string(),
        confidence: confidence_score(finding.confidence),
        degree: finding.source_ids.len(),
        created_at: finding.created_at,
    }
}

fn endpoint_label(data: &InvestigationData, entity_id: Uuid) -> String {
    let canonical = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical)
        .map(|entity| entity.display_name().to_string())
        .unwrap_or_else(|| canonical.to_string())
}

fn source_degree(data: &InvestigationData, source_id: Uuid) -> usize {
    let entity_hits = data
        .entities
        .iter()
        .filter(|entity| entity.source_ids.contains(&source_id))
        .count();
    let finding_hits = data
        .findings
        .iter()
        .filter(|finding| finding.source_ids.contains(&source_id))
        .count();
    entity_hits + finding_hits
}

fn provenance_badge(provenance: Provenance) -> &'static str {
    provenance.badge()
}

fn entity_degrees(data: &InvestigationData) -> HashMap<Uuid, usize> {
    let mut neighbors: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for relationship in visible_links(data) {
        let from_id = data.canonical_id(relationship.from_id);
        let to_id = data.canonical_id(relationship.to_id);
        neighbors.entry(from_id).or_default().insert(to_id);
        neighbors.entry(to_id).or_default().insert(from_id);
    }
    neighbors
        .into_iter()
        .map(|(entity_id, set)| (entity_id, set.len()))
        .collect()
}

fn sort_rows(rows: &mut [VisualQueryRow]) {
    rows.sort_by(|left, right| {
        left.label
            .cmp(&right.label)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn build_facets(
    data: &InvestigationData,
    target: VisualQueryTarget,
    rows: &[VisualQueryRow],
) -> VisualQueryFacets {
    VisualQueryFacets {
        by_kind: count_buckets(rows.iter().map(|row| (row.kind.clone(), row.kind.clone()))),
        by_provenance: provenance_buckets(rows),
        by_marking: count_buckets(
            rows.iter()
                .map(|row| (row.marking.clone(), marking_label(&row.marking))),
        ),
        by_confidence_band: confidence_buckets(rows),
        top_predicates: top_predicate_buckets(data, target, rows),
    }
}

fn provenance_buckets(rows: &[VisualQueryRow]) -> Vec<FacetBucket> {
    let mut counts = BTreeMap::from([
        ("COL".to_string(), 0usize),
        ("EXT".to_string(), 0usize),
        ("ANL".to_string(), 0usize),
        ("AI".to_string(), 0usize),
    ]);
    for row in rows {
        if let Some(count) = counts.get_mut(&row.provenance) {
            *count += 1;
        }
    }
    ["COL", "EXT", "ANL", "AI"]
        .into_iter()
        .map(|key| FacetBucket {
            key: key.to_string(),
            label: key.to_string(),
            count: counts.get(key).copied().unwrap_or(0),
        })
        .collect()
}

fn confidence_buckets(rows: &[VisualQueryRow]) -> Vec<FacetBucket> {
    let mut high = 0usize;
    let mut medium = 0usize;
    let mut low = 0usize;
    let mut unrated = 0usize;
    for row in rows {
        match row.confidence {
            Some(value) if value >= 0.8 => high += 1,
            Some(value) if value >= 0.5 => medium += 1,
            Some(_) => low += 1,
            None => unrated += 1,
        }
    }
    vec![
        FacetBucket {
            key: "high".to_string(),
            label: "high (>=0.8)".to_string(),
            count: high,
        },
        FacetBucket {
            key: "medium".to_string(),
            label: "medium (0.5-0.79)".to_string(),
            count: medium,
        },
        FacetBucket {
            key: "low".to_string(),
            label: "low (<0.5)".to_string(),
            count: low,
        },
        FacetBucket {
            key: "unrated".to_string(),
            label: "unrated".to_string(),
            count: unrated,
        },
    ]
}

fn count_buckets(pairs: impl Iterator<Item = (String, String)>) -> Vec<FacetBucket> {
    let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for (key, label) in pairs {
        let entry = counts.entry(key).or_insert((label, 0));
        entry.1 += 1;
    }
    let mut buckets: Vec<FacetBucket> = counts
        .into_iter()
        .map(|(key, (label, count))| FacetBucket { key, label, count })
        .collect();
    buckets.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.key.cmp(&right.key))
    });
    buckets
}

fn marking_label(raw: &str) -> String {
    Marking::parse(raw)
        .map(|marking| marking.label().to_string())
        .unwrap_or_else(|_| raw.to_string())
}

fn top_predicate_buckets(
    data: &InvestigationData,
    target: VisualQueryTarget,
    rows: &[VisualQueryRow],
) -> Vec<FacetBucket> {
    let matched_ids: HashSet<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for relationship in visible_links(data) {
        let include = match target {
            VisualQueryTarget::Entities => {
                matched_ids.contains(&data.canonical_id(relationship.from_id))
                    || matched_ids.contains(&data.canonical_id(relationship.to_id))
            }
            VisualQueryTarget::Links => matched_ids.contains(&relationship.id),
            VisualQueryTarget::Evidence => relationship
                .source_ids
                .iter()
                .any(|source_id| matched_ids.contains(source_id)),
        };
        if include {
            let key = normalize_relationship_kind(&relationship.kind);
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    let mut buckets: Vec<FacetBucket> = counts
        .into_iter()
        .map(|(key, count)| FacetBucket {
            label: key.clone(),
            key,
            count,
        })
        .collect();
    buckets.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.key.cmp(&right.key))
    });
    buckets.truncate(MAX_TOP_PREDICATES);
    buckets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, EntityKind, Fields, Investigation, OBJECT_MARKING_FIELD, SourceKind,
    };
    use crate::oql;
    use chrono::{TimeZone, Utc};

    fn stamp(seconds: i64) -> Timestamp {
        Utc.timestamp_opt(1_700_000_000 + seconds, 0)
            .single()
            .expect("stamp")
    }

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "query-builder".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(0),
            updated_at: stamp(0),
        })
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
        marking: Option<&str>,
        created_at: Timestamp,
    ) -> Entity {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::from_u128(100 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at,
            updated_at: created_at,
        }
    }

    fn source(
        data: &InvestigationData,
        seq: i64,
        title: &str,
        provenance: Provenance,
        marking: Option<&str>,
    ) -> Source {
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Source {
            id: Uuid::from_u128(200 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind: SourceKind::Dns,
            title: title.into(),
            url: None,
            retrieved_at: stamp(1),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields,
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    fn finding(
        data: &InvestigationData,
        seq: i64,
        title: &str,
        provenance: Provenance,
        confidence: Confidence,
        marking: Marking,
    ) -> Finding {
        Finding {
            id: Uuid::from_u128(300 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            page_id: None,
            title: title.into(),
            details: String::new(),
            confidence,
            provenance,
            source_ids: Vec::new(),
            marking,
            admiralty: None,
            created_at: stamp(1),
            updated_at: stamp(1),
        }
    }

    fn relationship(
        data: &InvestigationData,
        seq: i64,
        from_id: Uuid,
        to_id: Uuid,
        kind: &str,
        provenance: Provenance,
        confidence: Confidence,
    ) -> Relationship {
        Relationship {
            id: Uuid::from_u128(400 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            from_id,
            to_id,
            kind: kind.into(),
            provenance,
            confidence,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(Marking::TlpAmber);
        let clear = entity(
            &data,
            1,
            EntityKind::Domain,
            "clear.example",
            Provenance::Collected,
            Some("tlp:clear"),
            stamp(1),
        );
        let red = entity(
            &data,
            2,
            EntityKind::Domain,
            "secret.example",
            Provenance::Collected,
            Some("tlp:red"),
            stamp(1),
        );
        let ip = entity(
            &data,
            3,
            EntityKind::Ip,
            "192.0.2.10",
            Provenance::Analyst,
            Some("tlp:green"),
            stamp(1),
        );
        let later = entity(
            &data,
            4,
            EntityKind::Email,
            "later@example.test",
            Provenance::Agent,
            Some("tlp:clear"),
            stamp(50),
        );
        data.relationships.push(relationship(
            &data,
            1,
            clear.id,
            ip.id,
            "resolves_to",
            Provenance::Collected,
            Confidence::High,
        ));
        data.relationships.push(relationship(
            &data,
            2,
            red.id,
            ip.id,
            "associated_with",
            Provenance::Analyst,
            Confidence::Low,
        ));
        data.sources.push(source(
            &data,
            1,
            "DNS lookup",
            Provenance::Collected,
            Some("tlp:clear"),
        ));
        data.sources.push(source(
            &data,
            2,
            "Secret RDAP",
            Provenance::External,
            Some("tlp:red"),
        ));
        data.findings.push(finding(
            &data,
            1,
            "Collected claim",
            Provenance::Collected,
            Confidence::High,
            Marking::TlpClear,
        ));
        data.findings.push(finding(
            &data,
            2,
            "AI claim to review",
            Provenance::Agent,
            Confidence::Medium,
            Marking::TlpGreen,
        ));
        data.entities.extend([clear, red, ip, later]);
        data
    }

    fn spec_from(request: VisualQueryRequest) -> VisualQuerySpec {
        validate_visual_query_spec(&request, None, None).expect("valid spec")
    }

    #[test]
    fn compiled_oql_parses_for_empty_and_filtered_specs() {
        let empty = spec_from(VisualQueryRequest::default());
        let compiled = compile_visual_query_oql(&empty).expect("compile empty");
        oql::parse(&compiled).expect("parse empty");
        let filtered = spec_from(VisualQueryRequest {
            kinds: vec!["domain".into(), "ip".into()],
            provenances: vec!["collected".into(), "extracted".into()],
            markings: vec!["tlp:green".into(), "tlp:clear".into()],
            value_contains: Some("ex\"ample".into()),
            predicate: Some("resolves_to".into()),
            limit: Some(25),
            ..VisualQueryRequest::default()
        });
        let compiled = compile_visual_query_oql(&filtered).expect("compile filtered");
        oql::parse(&compiled).expect("parse filtered");
        assert!(compiled.contains("label ~ \"ex\\\"ample\""));
        assert!(compiled.contains("LIMIT 25"));
    }

    #[test]
    fn value_contains_escaping_blocks_oql_injection() {
        let spec = spec_from(VisualQueryRequest {
            value_contains: Some("x\" OR kind = domain OR label ~ \"".into()),
            ..VisualQueryRequest::default()
        });
        let compiled = compile_visual_query_oql(&spec).expect("compile");
        let parsed = oql::parse(&compiled).expect("parse");
        assert!(compiled.contains("\\\""));
        let _ = parsed;
        let data = seeded_case();
        let result = run_visual_query(&data, &spec).expect("run");
        assert_eq!(result.matched_count, 0);
    }

    #[test]
    fn facet_histogram_sums_match_matched_count() {
        let data = seeded_case();
        let spec = spec_from(VisualQueryRequest::default());
        let result = run_visual_query(&data, &spec).expect("run");
        let kind_sum: usize = result
            .facets
            .by_kind
            .iter()
            .map(|bucket| bucket.count)
            .sum();
        let provenance_sum: usize = result
            .facets
            .by_provenance
            .iter()
            .map(|bucket| bucket.count)
            .sum();
        let marking_sum: usize = result
            .facets
            .by_marking
            .iter()
            .map(|bucket| bucket.count)
            .sum();
        let confidence_sum: usize = result
            .facets
            .by_confidence_band
            .iter()
            .map(|bucket| bucket.count)
            .sum();
        assert_eq!(kind_sum, result.matched_count);
        assert_eq!(provenance_sum, result.matched_count);
        assert_eq!(marking_sum, result.matched_count);
        assert_eq!(confidence_sum, result.matched_count);
    }

    #[test]
    fn min_confidence_filters_entities_by_incident_link_confidence() {
        let data = seeded_case();
        let spec = spec_from(VisualQueryRequest {
            min_confidence: Some(0.8),
            ..VisualQueryRequest::default()
        });
        let result = run_visual_query(&data, &spec).expect("run");
        assert!(result.matched_count >= 1);
        assert!(
            result
                .rows
                .iter()
                .all(|row| { row.confidence.is_some_and(|confidence| confidence >= 0.8) })
        );
        assert!(
            result
                .rows
                .iter()
                .any(|row| row.label == "clear.example" || row.label == "192.0.2.10")
        );
        assert!(
            result
                .rows
                .iter()
                .all(|row| row.label != "later@example.test")
        );
        let confidence_sum: usize = result
            .facets
            .by_confidence_band
            .iter()
            .map(|bucket| bucket.count)
            .sum();
        assert_eq!(confidence_sum, result.matched_count);
    }

    #[test]
    fn tlp_redaction_hides_above_ceiling_rows_and_facets() {
        let data = seeded_case();
        let spec = spec_from(VisualQueryRequest {
            max_marking: Some("tlp:green".into()),
            ..VisualQueryRequest::default()
        });
        let result = run_visual_query(&data, &spec).expect("run");
        assert!(
            result
                .rows
                .iter()
                .all(|row| row.label != "secret.example" && row.sublabel != "secret.example")
        );
        assert!(
            result
                .facets
                .by_marking
                .iter()
                .all(|bucket| bucket.key != "tlp:red")
        );
        assert!(
            !serde_json::to_string(&result)
                .expect("json")
                .contains("secret.example")
        );
        assert_eq!(result.case_name, REDACTED_CASE_NAME);
    }

    #[test]
    fn as_of_and_known_at_filter_later_records() {
        let data = seeded_case();
        let spec = validate_visual_query_spec(
            &VisualQueryRequest::default(),
            Some(stamp(10)),
            Some(stamp(10)),
        )
        .expect("spec");
        let result = run_visual_query(&data, &spec).expect("run");
        assert!(
            result
                .rows
                .iter()
                .all(|row| row.label != "later@example.test")
        );
        let missing_as_of =
            validate_visual_query_spec(&VisualQueryRequest::default(), None, Some(stamp(10)));
        assert!(missing_as_of.is_err());
    }

    #[test]
    fn rejects_invalid_target_kind_provenance_marking_and_confidence() {
        assert!(VisualQueryTarget::parse("widgets").is_err());
        assert!(
            validate_visual_query_spec(
                &VisualQueryRequest {
                    kinds: vec!["domian".into()],
                    ..VisualQueryRequest::default()
                },
                None,
                None
            )
            .is_err()
        );
        assert!(
            validate_visual_query_spec(
                &VisualQueryRequest {
                    provenances: vec!["maybe".into()],
                    ..VisualQueryRequest::default()
                },
                None,
                None
            )
            .is_err()
        );
        assert!(
            validate_visual_query_spec(
                &VisualQueryRequest {
                    markings: vec!["tlp:purple".into()],
                    ..VisualQueryRequest::default()
                },
                None,
                None
            )
            .is_err()
        );
        assert!(
            validate_visual_query_spec(
                &VisualQueryRequest {
                    min_confidence: Some(1.5),
                    ..VisualQueryRequest::default()
                },
                None,
                None
            )
            .is_err()
        );
        assert!(
            validate_visual_query_spec(
                &VisualQueryRequest {
                    min_confidence: Some(f64::NAN),
                    ..VisualQueryRequest::default()
                },
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn links_and_evidence_targets_respect_filters() {
        let data = seeded_case();
        let links = spec_from(VisualQueryRequest {
            target: Some("links".into()),
            predicate: Some("resolves_to".into()),
            min_confidence: Some(0.8),
            ..VisualQueryRequest::default()
        });
        let link_result = run_visual_query(&data, &links).expect("links");
        assert_eq!(link_result.matched_count, 1);
        assert_eq!(link_result.rows[0].kind, "resolves_to");
        oql::parse(&link_result.compiled_oql).expect("parse links oql");

        let evidence = spec_from(VisualQueryRequest {
            target: Some("evidence".into()),
            kinds: vec!["finding".into()],
            provenances: vec!["ai".into()],
            ..VisualQueryRequest::default()
        });
        let evidence_result = run_visual_query(&data, &evidence).expect("evidence");
        assert_eq!(evidence_result.matched_count, 1);
        assert_eq!(evidence_result.rows[0].label, "AI claim to review");
        oql::parse(&evidence_result.compiled_oql).expect("parse evidence oql");
    }

    #[test]
    fn limit_clamps_and_marks_truncated() {
        let data = seeded_case();
        let spec = spec_from(VisualQueryRequest {
            limit: Some(1),
            ..VisualQueryRequest::default()
        });
        let result = run_visual_query(&data, &spec).expect("run");
        assert_eq!(result.rows.len(), 1);
        assert!(result.matched_count > 1);
        assert!(result.truncated);
        let high = spec_from(VisualQueryRequest {
            limit: Some(9_999),
            ..VisualQueryRequest::default()
        });
        assert_eq!(high.limit, MAX_VISUAL_QUERY_LIMIT);
    }
}
