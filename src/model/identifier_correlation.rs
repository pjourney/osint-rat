//! Entity Alias, Identifier & Handle Correlation Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies marking-ceiling [`redact_investigation`] **before** any identifier
//! extraction, alias normalization, shared-cluster counting, or summary total so
//! above-ceiling identifiers never leak.
//!
//! Findings are advisory only. The engine never mutates entities and never auto-merges
//! identities. Provenance badges (`COL` / `EXT` / `ANL` / `AI`) are preserved on every
//! sighting; `AI` is never relabelled as `COL`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use super::common::{Confidence, Fields, Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::{effective_marking, redact_investigation};
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Inclusive lower bound for returned identifier clusters / collision pairs.
pub const MIN_IDENTIFIER_LIMIT: usize = 1;
/// Inclusive upper bound for returned identifier clusters / collision pairs.
pub const MAX_IDENTIFIER_LIMIT: usize = 500;
/// Default cluster / pair cap.
pub const DEFAULT_IDENTIFIER_LIMIT: usize = 200;
/// Inclusive lower bound for `min_entities`.
pub const MIN_IDENTIFIER_MIN_ENTITIES: usize = 1;
/// Inclusive upper bound for `min_entities`.
pub const MAX_IDENTIFIER_MIN_ENTITIES: usize = 100;
/// Default `min_entities`.
pub const DEFAULT_IDENTIFIER_MIN_ENTITIES: usize = 1;
/// Maximum `q` search length.
pub const MAX_IDENTIFIER_QUERY_LEN: usize = 200;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const MAX_SCAN_CHARS: usize = 4_096;
const MAX_SIGHTINGS_PER_CLUSTER: usize = 64;

/// Identifier kinds extracted by the studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentifierKind {
    Email,
    Domain,
    Ip,
    Handle,
    Phone,
    Hash,
    Uri,
    Alias,
}

impl IdentifierKind {
    pub const ALL: [IdentifierKind; 8] = [
        Self::Email,
        Self::Domain,
        Self::Ip,
        Self::Handle,
        Self::Phone,
        Self::Hash,
        Self::Uri,
        Self::Alias,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Domain => "domain",
            Self::Ip => "ip",
            Self::Handle => "handle",
            Self::Phone => "phone",
            Self::Hash => "hash",
            Self::Uri => "uri",
            Self::Alias => "alias",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, IdentifierCorrelationError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "email" | "mail" => Ok(Self::Email),
            "domain" | "hostname" | "host" => Ok(Self::Domain),
            "ip" | "ipv4" | "ipv6" | "ip_address" => Ok(Self::Ip),
            "handle" | "username" | "user" => Ok(Self::Handle),
            "phone" | "telephone" | "tel" => Ok(Self::Phone),
            "hash" | "md5" | "sha1" | "sha256" | "sha512" => Ok(Self::Hash),
            "uri" | "url" | "link" => Ok(Self::Uri),
            "alias" | "aka" | "name" => Ok(Self::Alias),
            other => Err(IdentifierCorrelationError::bad_request(format!(
                "unknown identifier kind {other:?}; use email, domain, ip, handle, phone, hash, uri, or alias"
            ))),
        }
    }

    fn is_unique_identifier(self) -> bool {
        matches!(self, Self::Email | Self::Phone | Self::Hash)
    }

    fn pair_weight(self) -> u32 {
        match self {
            Self::Email | Self::Phone | Self::Hash => 40,
            Self::Ip => 25,
            Self::Handle => 20,
            Self::Domain | Self::Uri => 15,
            Self::Alias => 10,
        }
    }
}

/// Advisory collision risk for a normalized identifier cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentifierCollisionRisk {
    Low,
    Medium,
    High,
    Critical,
}

impl IdentifierCollisionRisk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Critical => 0,
            Self::High => 1,
            Self::Medium => 2,
            Self::Low => 3,
        }
    }
}

/// Unvalidated query parameters for `GET …/identifiers/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct IdentifierCorrelationRequest {
    #[serde(default)]
    pub kinds: Option<String>,
    #[serde(default)]
    pub entity_kinds: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub shared_only: Option<String>,
    #[serde(default)]
    pub min_entities: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

/// Validated identifier-correlation specification.
#[derive(Clone, Debug, PartialEq)]
pub struct IdentifierCorrelationSpec {
    pub kinds: Vec<IdentifierKind>,
    pub entity_kinds: Vec<EntityKind>,
    pub provenances: Vec<Provenance>,
    pub shared_only: bool,
    pub min_entities: usize,
    pub q: Option<String>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub marking_ceiling: Option<Marking>,
    pub limit: usize,
}

impl Default for IdentifierCorrelationSpec {
    fn default() -> Self {
        Self {
            kinds: Vec::new(),
            entity_kinds: Vec::new(),
            provenances: Vec::new(),
            shared_only: false,
            min_entities: DEFAULT_IDENTIFIER_MIN_ENTITIES,
            q: None,
            as_of: None,
            known_at: None,
            marking_ceiling: None,
            limit: DEFAULT_IDENTIFIER_LIMIT,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentifierCorrelationError {
    BadRequest(String),
    NotFound(String),
}

impl IdentifierCorrelationError {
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

impl std::fmt::Display for IdentifierCorrelationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for IdentifierCorrelationError {}

/// Provenance mix. `AI` is never relabelled as `COL`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierProvenanceMix {
    pub collected: usize,
    pub external: usize,
    pub analyst: usize,
    pub analytical: usize,
    pub agent: usize,
}

/// One extracted identifier sighting on a visible entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierSighting {
    pub entity_id: Uuid,
    pub entity_name: String,
    pub entity_kind: String,
    pub field: String,
    pub raw_value: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
}

/// Deterministic cluster of one normalized identifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierCluster {
    pub cluster_id: String,
    pub kind: IdentifierKind,
    pub normalized_value: String,
    pub raw_variants: Vec<String>,
    pub entity_count: usize,
    pub sighting_count: usize,
    pub collision_risk: IdentifierCollisionRisk,
    pub provenance_mix: IdentifierProvenanceMix,
    pub source_fields: Vec<String>,
    pub sightings: Vec<IdentifierSighting>,
}

/// Shared identifier listed on a collision pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierSharedValue {
    pub kind: IdentifierKind,
    pub normalized_value: String,
    pub cluster_id: String,
}

/// Advisory pair of distinct entities that share at least one identifier.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityCollisionPair {
    pub pair_id: String,
    pub left_entity_id: Uuid,
    pub right_entity_id: Uuid,
    pub left_entity_name: String,
    pub right_entity_name: String,
    pub left_entity_kind: String,
    pub right_entity_kind: String,
    pub shared_identifiers: Vec<IdentifierSharedValue>,
    pub collision_score: f64,
    pub same_kind_merge_candidate: bool,
    pub link_kind: String,
}

/// Kind / provenance breakdown row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierCountRow {
    pub key: String,
    pub count: usize,
}

/// Executive KPIs for the redacted identifier studio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierCorrelationSummary {
    pub total_unique_identifiers: usize,
    pub shared_identifier_count: usize,
    pub collision_pair_count: usize,
    pub high_critical_collision_count: usize,
    pub by_kind: Vec<IdentifierCountRow>,
    pub by_provenance: Vec<IdentifierCountRow>,
    pub provenance_mix: IdentifierProvenanceMix,
}

/// Full read-only identifier correlation studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IdentifierCorrelationView {
    pub investigation_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub kinds: Vec<String>,
    pub entity_kinds: Vec<String>,
    pub provenances: Vec<String>,
    pub shared_only: bool,
    pub min_entities: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    pub limit: usize,
    pub clusters: Vec<IdentifierCluster>,
    pub collision_pairs: Vec<EntityCollisionPair>,
    pub summary: IdentifierCorrelationSummary,
    pub available_entity_kinds: Vec<String>,
    pub truncated: bool,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
    pub never_auto_merge: bool,
}

#[derive(Clone, Debug)]
struct RawSighting {
    kind: IdentifierKind,
    normalized_value: String,
    raw_value: String,
    entity_id: Uuid,
    entity_name: String,
    entity_kind: String,
    field: String,
    provenance: Provenance,
    confidence: Confidence,
}

/// Validates query parameters after timestamps have been parsed by the HTTP layer.
pub fn validate_identifier_correlation_spec(
    request: &IdentifierCorrelationRequest,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<IdentifierCorrelationSpec, IdentifierCorrelationError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(IdentifierCorrelationError::bad_request(
            "known_at requires as_of",
        ));
    }
    let kinds = parse_identifier_kinds(request.kinds.as_deref())?;
    let entity_kinds = parse_entity_kinds(request.entity_kinds.as_deref())?;
    let provenances = parse_provenances(request.provenance.as_deref())?;
    let shared_only = parse_optional_bool(request.shared_only.as_deref(), false, "shared_only")?;
    let min_entities = parse_bounded_usize(
        request.min_entities.as_deref(),
        DEFAULT_IDENTIFIER_MIN_ENTITIES,
        MIN_IDENTIFIER_MIN_ENTITIES,
        MAX_IDENTIFIER_MIN_ENTITIES,
        "min_entities",
    )?;
    let limit = parse_bounded_usize(
        request.limit.as_deref(),
        DEFAULT_IDENTIFIER_LIMIT,
        MIN_IDENTIFIER_LIMIT,
        MAX_IDENTIFIER_LIMIT,
        "limit",
    )?;
    let q = parse_optional_query(request.q.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling(ceiling_raw)?;
    Ok(IdentifierCorrelationSpec {
        kinds,
        entity_kinds,
        provenances,
        shared_only,
        min_entities,
        q,
        as_of,
        known_at,
        marking_ceiling,
        limit,
    })
}

/// Builds the read-only identifier studio. Redacts before any extraction or count.
pub fn build_identifier_correlation_studio(
    data: &InvestigationData,
    spec: &IdentifierCorrelationSpec,
) -> Result<IdentifierCorrelationView, IdentifierCorrelationError> {
    validate_built_spec(spec)?;
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling))
    {
        return Err(IdentifierCorrelationError::not_found(GENERIC_NOT_FOUND));
    }
    let visible = prepare_visible_data(data, spec);
    let sightings = extract_sightings(&visible, spec);
    let mut clusters = assemble_clusters(&sightings, spec);
    rank_clusters(&mut clusters);
    let mut pairs = assemble_collision_pairs(&clusters, &visible);
    rank_pairs(&mut pairs);
    let summary = summarize(&clusters, &pairs);
    let truncated = clusters.len() > spec.limit || pairs.len() > spec.limit;
    for cluster in &mut clusters {
        cluster.sightings.truncate(MAX_SIGHTINGS_PER_CLUSTER);
    }
    clusters.truncate(spec.limit);
    pairs.truncate(spec.limit);
    let original_marking = data.investigation.marking;
    Ok(IdentifierCorrelationView {
        investigation_id: data.investigation.id,
        case_name: visible.investigation.name.clone(),
        effective_marking: spec
            .marking_ceiling
            .map(|ceiling| effective_marking(original_marking, ceiling))
            .unwrap_or(original_marking),
        marking_ceiling: spec.marking_ceiling,
        as_of: spec.as_of,
        known_at: spec.known_at,
        kinds: spec
            .kinds
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        entity_kinds: spec
            .entity_kinds
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        provenances: spec
            .provenances
            .iter()
            .map(|provenance| provenance.as_str().to_string())
            .collect(),
        shared_only: spec.shared_only,
        min_entities: spec.min_entities,
        q: spec.q.clone(),
        limit: spec.limit,
        clusters,
        collision_pairs: pairs,
        summary,
        available_entity_kinds: available_kinds(&visible),
        truncated,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
        never_auto_merge: true,
    })
}

/// Serializes an identifier payload to JSON for leak tests. Never panics.
pub fn identifier_correlation_json_for_leak_check(view: &IdentifierCorrelationView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

/// Deterministic normalization for one identifier kind. Returns `None` when invalid.
pub fn normalize_identifier(kind: IdentifierKind, raw: &str) -> Option<String> {
    match kind {
        IdentifierKind::Email => normalize_email(raw),
        IdentifierKind::Domain => normalize_domain(raw),
        IdentifierKind::Ip => normalize_ip(raw),
        IdentifierKind::Handle => normalize_handle(raw),
        IdentifierKind::Phone => normalize_phone(raw),
        IdentifierKind::Hash => normalize_hash(raw),
        IdentifierKind::Uri => normalize_uri(raw),
        IdentifierKind::Alias => normalize_alias(raw),
    }
}

fn validate_built_spec(spec: &IdentifierCorrelationSpec) -> Result<(), IdentifierCorrelationError> {
    if spec.known_at.is_some() && spec.as_of.is_none() {
        return Err(IdentifierCorrelationError::bad_request(
            "known_at requires as_of",
        ));
    }
    if spec.min_entities < MIN_IDENTIFIER_MIN_ENTITIES
        || spec.min_entities > MAX_IDENTIFIER_MIN_ENTITIES
    {
        return Err(IdentifierCorrelationError::bad_request(format!(
            "min_entities must be in {MIN_IDENTIFIER_MIN_ENTITIES}..={MAX_IDENTIFIER_MIN_ENTITIES}"
        )));
    }
    if spec.limit < MIN_IDENTIFIER_LIMIT || spec.limit > MAX_IDENTIFIER_LIMIT {
        return Err(IdentifierCorrelationError::bad_request(format!(
            "limit must be in {MIN_IDENTIFIER_LIMIT}..={MAX_IDENTIFIER_LIMIT}"
        )));
    }
    if spec
        .q
        .as_ref()
        .is_some_and(|query| query.chars().count() > MAX_IDENTIFIER_QUERY_LEN)
    {
        return Err(IdentifierCorrelationError::bad_request(format!(
            "q must be at most {MAX_IDENTIFIER_QUERY_LEN} characters"
        )));
    }
    Ok(())
}

fn prepare_visible_data(
    data: &InvestigationData,
    spec: &IdentifierCorrelationSpec,
) -> InvestigationData {
    let redacted = match spec.marking_ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    };
    let mut snapshot = match spec.as_of {
        Some(valid_at) => snapshot_as_of(&redacted, TemporalQuery::new(valid_at, spec.known_at)),
        None => redacted,
    };
    if let Some(ceiling) = spec.known_at.or(spec.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    snapshot
}

fn retain_records_known_at(data: &mut InvestigationData, ceiling: Timestamp) {
    data.sources.retain(|source| source.retrieved_at <= ceiling);
    data.entities.retain(|entity| entity.created_at <= ceiling);
    let kept_entities: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    let kept_sources: HashSet<Uuid> = data.sources.iter().map(|source| source.id).collect();
    data.relationships.retain(|relationship| {
        relationship.created_at <= ceiling
            && kept_entities.contains(&relationship.from_id)
            && kept_entities.contains(&relationship.to_id)
    });
    data.property_assertions
        .retain(|assertion| assertion.asserted_at <= ceiling);
    for entity in &mut data.entities {
        entity
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
}

fn extract_sightings(
    data: &InvestigationData,
    spec: &IdentifierCorrelationSpec,
) -> Vec<RawSighting> {
    let sources_by_id: HashMap<Uuid, &Source> = data
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let mut sightings = Vec::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        if !spec.entity_kinds.is_empty() && !spec.entity_kinds.contains(&entity.kind) {
            continue;
        }
        extract_from_entity(entity, spec, &mut sightings);
        extract_from_assertions(data, entity, spec, &mut sightings);
        extract_from_sources(entity, spec, &sources_by_id, &mut sightings);
    }
    sightings
}

fn extract_from_entity(
    entity: &Entity,
    spec: &IdentifierCorrelationSpec,
    sightings: &mut Vec<RawSighting>,
) {
    push_kind_aware(
        sightings,
        spec,
        entity,
        "value",
        &entity.value,
        entity.provenance,
        Confidence::Unknown,
        kind_from_entity_kind(&entity.kind),
    );
    if !entity.label.trim().is_empty() && entity.label != entity.value {
        push_kind_aware(
            sightings,
            spec,
            entity,
            "label",
            &entity.label,
            entity.provenance,
            Confidence::Unknown,
            Some(IdentifierKind::Alias),
        );
    }
    scan_text(
        sightings,
        spec,
        entity,
        "value",
        &entity.value,
        entity.provenance,
        Confidence::Unknown,
    );
    if !entity.label.trim().is_empty() {
        scan_text(
            sightings,
            spec,
            entity,
            "label",
            &entity.label,
            entity.provenance,
            Confidence::Unknown,
        );
    }
    extract_fields(
        sightings,
        spec,
        entity,
        &entity.fields,
        "fields",
        entity.provenance,
        Confidence::Unknown,
    );
}

fn extract_from_assertions(
    data: &InvestigationData,
    entity: &Entity,
    spec: &IdentifierCorrelationSpec,
    sightings: &mut Vec<RawSighting>,
) {
    for assertion in &data.property_assertions {
        if assertion.entity_id != entity.id || !assertion.is_active() {
            continue;
        }
        if assertion.key == OBJECT_MARKING_FIELD {
            continue;
        }
        let field = format!("assertion:{}", assertion.key);
        push_kind_aware(
            sightings,
            spec,
            entity,
            &field,
            &assertion.value,
            assertion.provenance,
            assertion.confidence,
            kind_from_field_key(&assertion.key),
        );
        scan_text(
            sightings,
            spec,
            entity,
            &field,
            &assertion.value,
            assertion.provenance,
            assertion.confidence,
        );
    }
}

fn extract_from_sources(
    entity: &Entity,
    spec: &IdentifierCorrelationSpec,
    sources_by_id: &HashMap<Uuid, &Source>,
    sightings: &mut Vec<RawSighting>,
) {
    for source_id in &entity.source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        if let Some(url) = source.url.as_deref() {
            push_kind_aware(
                sightings,
                spec,
                entity,
                "evidence.url",
                url,
                source.provenance,
                Confidence::Unknown,
                Some(IdentifierKind::Uri),
            );
            scan_text(
                sightings,
                spec,
                entity,
                "evidence.url",
                url,
                source.provenance,
                Confidence::Unknown,
            );
        }
        if let Some(hash) = source.content_hash.as_deref() {
            push_kind_aware(
                sightings,
                spec,
                entity,
                "evidence.content_hash",
                hash,
                source.provenance,
                Confidence::Unknown,
                Some(IdentifierKind::Hash),
            );
        }
        scan_text(
            sightings,
            spec,
            entity,
            "evidence.title",
            &source.title,
            source.provenance,
            Confidence::Unknown,
        );
        extract_fields(
            sightings,
            spec,
            entity,
            &source.fields,
            "evidence.fields",
            source.provenance,
            Confidence::Unknown,
        );
    }
}

fn extract_fields(
    sightings: &mut Vec<RawSighting>,
    spec: &IdentifierCorrelationSpec,
    entity: &Entity,
    fields: &Fields,
    prefix: &str,
    provenance: Provenance,
    confidence: Confidence,
) {
    for (key, value) in &fields.0 {
        if key == OBJECT_MARKING_FIELD {
            continue;
        }
        let field = format!("{prefix}.{key}");
        push_kind_aware(
            sightings,
            spec,
            entity,
            &field,
            value,
            provenance,
            confidence,
            kind_from_field_key(key),
        );
        scan_text(
            sightings, spec, entity, &field, value, provenance, confidence,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_kind_aware(
    sightings: &mut Vec<RawSighting>,
    spec: &IdentifierCorrelationSpec,
    entity: &Entity,
    field: &str,
    raw: &str,
    provenance: Provenance,
    confidence: Confidence,
    hinted: Option<IdentifierKind>,
) {
    if let Some(kind) = hinted {
        push_normalized(
            sightings, spec, entity, field, raw, provenance, confidence, kind,
        );
        if kind == IdentifierKind::Uri && domain_from_uri(raw).is_some() {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                raw,
                provenance,
                confidence,
                IdentifierKind::Domain,
            );
        }
        if kind == IdentifierKind::Email
            && let Some(domain) = email_domain(raw)
        {
            push_sighting(
                sightings,
                spec,
                entity,
                field,
                raw,
                provenance,
                confidence,
                IdentifierKind::Domain,
                domain,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_text(
    sightings: &mut Vec<RawSighting>,
    spec: &IdentifierCorrelationSpec,
    entity: &Entity,
    field: &str,
    raw: &str,
    provenance: Provenance,
    confidence: Confidence,
) {
    let text = bounded_text(raw);
    if text.is_empty() {
        return;
    }
    if let Some(regex) = email_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Email,
            );
            if let Some(domain) = email_domain(found.as_str()) {
                push_sighting(
                    sightings,
                    spec,
                    entity,
                    field,
                    found.as_str(),
                    provenance,
                    confidence,
                    IdentifierKind::Domain,
                    domain,
                );
            }
        }
    }
    if let Some(regex) = uri_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Uri,
            );
            if let Some(domain) = domain_from_uri(found.as_str()) {
                push_sighting(
                    sightings,
                    spec,
                    entity,
                    field,
                    found.as_str(),
                    provenance,
                    confidence,
                    IdentifierKind::Domain,
                    domain,
                );
            }
        }
    }
    if let Some(regex) = ipv4_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Ip,
            );
        }
    }
    if let Some(regex) = ipv6_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Ip,
            );
        }
    }
    if let Some(regex) = hash_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Hash,
            );
        }
    }
    if let Some(regex) = handle_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Handle,
            );
        }
    }
    if let Some(regex) = phone_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Phone,
            );
        }
    }
    if let Some(regex) = domain_regex() {
        for found in regex.find_iter(text) {
            push_normalized(
                sightings,
                spec,
                entity,
                field,
                found.as_str(),
                provenance,
                confidence,
                IdentifierKind::Domain,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_normalized(
    sightings: &mut Vec<RawSighting>,
    spec: &IdentifierCorrelationSpec,
    entity: &Entity,
    field: &str,
    raw: &str,
    provenance: Provenance,
    confidence: Confidence,
    kind: IdentifierKind,
) {
    let Some(normalized) = normalize_identifier(kind, raw) else {
        return;
    };
    push_sighting(
        sightings, spec, entity, field, raw, provenance, confidence, kind, normalized,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_sighting(
    sightings: &mut Vec<RawSighting>,
    spec: &IdentifierCorrelationSpec,
    entity: &Entity,
    field: &str,
    raw: &str,
    provenance: Provenance,
    confidence: Confidence,
    kind: IdentifierKind,
    normalized_value: String,
) {
    if !spec.kinds.is_empty() && !spec.kinds.contains(&kind) {
        return;
    }
    if !spec.provenances.is_empty() && !spec.provenances.contains(&provenance) {
        return;
    }
    if normalized_value.is_empty() {
        return;
    }
    sightings.push(RawSighting {
        kind,
        normalized_value,
        raw_value: raw.trim().to_string(),
        entity_id: entity.id,
        entity_name: entity.display_name().to_string(),
        entity_kind: entity.kind.as_str().to_string(),
        field: field.to_string(),
        provenance,
        confidence,
    });
}

fn assemble_clusters(
    sightings: &[RawSighting],
    spec: &IdentifierCorrelationSpec,
) -> Vec<IdentifierCluster> {
    let mut grouped: BTreeMap<(IdentifierKind, String), Vec<&RawSighting>> = BTreeMap::new();
    for sighting in sightings {
        grouped
            .entry((sighting.kind, sighting.normalized_value.clone()))
            .or_default()
            .push(sighting);
    }
    let min_entities = if spec.shared_only {
        spec.min_entities.max(2)
    } else {
        spec.min_entities
    };
    let query = spec.q.as_deref().map(str::to_ascii_lowercase);
    let mut clusters = Vec::new();
    for ((kind, normalized_value), rows) in grouped {
        let mut entity_ids = BTreeSet::new();
        let mut raw_variants = BTreeSet::new();
        let mut source_fields = BTreeSet::new();
        let mut mix = IdentifierProvenanceMix::default();
        let mut entity_kinds = BTreeSet::new();
        let mut assembled_sightings = Vec::new();
        let mut seen_keys = BTreeSet::new();
        for row in rows {
            entity_ids.insert(row.entity_id);
            raw_variants.insert(row.raw_value.clone());
            source_fields.insert(row.field.clone());
            entity_kinds.insert(row.entity_kind.clone());
            bump_mix(&mut mix, row.provenance);
            let key = (
                row.entity_id,
                row.field.clone(),
                row.raw_value.clone(),
                row.provenance.as_str().to_string(),
            );
            if seen_keys.insert(key) {
                assembled_sightings.push(IdentifierSighting {
                    entity_id: row.entity_id,
                    entity_name: row.entity_name.clone(),
                    entity_kind: row.entity_kind.clone(),
                    field: row.field.clone(),
                    raw_value: row.raw_value.clone(),
                    provenance: row.provenance.as_str().to_string(),
                    provenance_badge: row.provenance.badge().to_string(),
                    confidence: row.confidence.as_str().to_string(),
                });
            }
        }
        assembled_sightings.sort_by(|left, right| {
            left.entity_name
                .cmp(&right.entity_name)
                .then(left.entity_id.cmp(&right.entity_id))
                .then(left.field.cmp(&right.field))
                .then(left.raw_value.cmp(&right.raw_value))
                .then(left.provenance.cmp(&right.provenance))
        });
        let entity_count = entity_ids.len();
        if entity_count < min_entities {
            continue;
        }
        if let Some(query) = query.as_deref()
            && !cluster_matches_query(
                query,
                &normalized_value,
                &raw_variants,
                &assembled_sightings,
            )
        {
            continue;
        }
        let sighting_count = assembled_sightings.len();
        clusters.push(IdentifierCluster {
            cluster_id: cluster_id(kind, &normalized_value),
            kind,
            normalized_value,
            raw_variants: raw_variants.into_iter().collect(),
            entity_count,
            sighting_count,
            collision_risk: collision_risk(kind, entity_count, entity_kinds.len()),
            provenance_mix: mix,
            source_fields: source_fields.into_iter().collect(),
            sightings: assembled_sightings,
        });
    }
    clusters
}

fn cluster_matches_query(
    query: &str,
    normalized_value: &str,
    raw_variants: &BTreeSet<String>,
    sightings: &[IdentifierSighting],
) -> bool {
    if normalized_value.to_ascii_lowercase().contains(query) {
        return true;
    }
    if raw_variants
        .iter()
        .any(|raw| raw.to_ascii_lowercase().contains(query))
    {
        return true;
    }
    sightings
        .iter()
        .any(|sighting| sighting.entity_name.to_ascii_lowercase().contains(query))
}

fn collision_risk(
    kind: IdentifierKind,
    entity_count: usize,
    distinct_entity_kinds: usize,
) -> IdentifierCollisionRisk {
    if entity_count < 2 {
        return IdentifierCollisionRisk::Low;
    }
    if kind.is_unique_identifier() {
        if entity_count >= 3 {
            return IdentifierCollisionRisk::Critical;
        }
        return IdentifierCollisionRisk::High;
    }
    if matches!(kind, IdentifierKind::Handle | IdentifierKind::Alias) && distinct_entity_kinds >= 2
    {
        return IdentifierCollisionRisk::High;
    }
    if matches!(
        kind,
        IdentifierKind::Ip | IdentifierKind::Domain | IdentifierKind::Uri
    ) {
        return IdentifierCollisionRisk::Medium;
    }
    IdentifierCollisionRisk::Medium
}

fn assemble_collision_pairs(
    clusters: &[IdentifierCluster],
    data: &InvestigationData,
) -> Vec<EntityCollisionPair> {
    let names: HashMap<Uuid, (&str, &str)> = data
        .entities
        .iter()
        .map(|entity| (entity.id, (entity.display_name(), entity.kind.as_str())))
        .collect();
    let mut pair_map: BTreeMap<(Uuid, Uuid), Vec<IdentifierSharedValue>> = BTreeMap::new();
    for cluster in clusters {
        if cluster.entity_count < 2 {
            continue;
        }
        let mut ids: Vec<Uuid> = cluster
            .sightings
            .iter()
            .map(|sighting| sighting.entity_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        ids.sort();
        for (index, left) in ids.iter().enumerate() {
            for right in ids.iter().skip(index + 1) {
                pair_map
                    .entry((*left, *right))
                    .or_default()
                    .push(IdentifierSharedValue {
                        kind: cluster.kind,
                        normalized_value: cluster.normalized_value.clone(),
                        cluster_id: cluster.cluster_id.clone(),
                    });
            }
        }
    }
    let mut pairs = Vec::new();
    for ((left_id, right_id), mut shared) in pair_map {
        shared.sort_by(|left, right| {
            left.kind
                .cmp(&right.kind)
                .then(left.normalized_value.cmp(&right.normalized_value))
        });
        shared.dedup();
        let (left_name, left_kind) = names
            .get(&left_id)
            .copied()
            .unwrap_or(("unknown", "unknown"));
        let (right_name, right_kind) = names
            .get(&right_id)
            .copied()
            .unwrap_or(("unknown", "unknown"));
        let same_kind = left_kind == right_kind;
        let unique_shared = shared.iter().any(|item| item.kind.is_unique_identifier());
        let same_kind_merge_candidate = same_kind && unique_shared;
        let score = pair_score(&shared);
        pairs.push(EntityCollisionPair {
            pair_id: format!("icp:{left_id}:{right_id}"),
            left_entity_id: left_id,
            right_entity_id: right_id,
            left_entity_name: left_name.to_string(),
            right_entity_name: right_name.to_string(),
            left_entity_kind: left_kind.to_string(),
            right_entity_kind: right_kind.to_string(),
            shared_identifiers: shared,
            collision_score: score,
            same_kind_merge_candidate,
            link_kind: if same_kind_merge_candidate {
                "merge_candidate".into()
            } else {
                "infrastructure_link".into()
            },
        });
    }
    pairs
}

fn pair_score(shared: &[IdentifierSharedValue]) -> f64 {
    let raw: u32 = shared.iter().map(|item| item.kind.pair_weight()).sum();
    f64::from(raw.min(100))
}

fn summarize(
    clusters: &[IdentifierCluster],
    pairs: &[EntityCollisionPair],
) -> IdentifierCorrelationSummary {
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut mix = IdentifierProvenanceMix::default();
    let mut shared_identifier_count = 0;
    let mut high_critical_collision_count = 0;
    for cluster in clusters {
        *by_kind
            .entry(cluster.kind.as_str().to_string())
            .or_default() += 1;
        mix.collected += cluster.provenance_mix.collected;
        mix.external += cluster.provenance_mix.external;
        mix.analyst += cluster.provenance_mix.analyst;
        mix.analytical += cluster.provenance_mix.analytical;
        mix.agent += cluster.provenance_mix.agent;
        if cluster.entity_count >= 2 {
            shared_identifier_count += 1;
        }
        if matches!(
            cluster.collision_risk,
            IdentifierCollisionRisk::High | IdentifierCollisionRisk::Critical
        ) {
            high_critical_collision_count += 1;
        }
    }
    let by_provenance = vec![
        IdentifierCountRow {
            key: "COL".into(),
            count: mix.collected,
        },
        IdentifierCountRow {
            key: "EXT".into(),
            count: mix.external,
        },
        IdentifierCountRow {
            key: "ANL".into(),
            count: mix.analyst + mix.analytical,
        },
        IdentifierCountRow {
            key: "AI".into(),
            count: mix.agent,
        },
    ];
    IdentifierCorrelationSummary {
        total_unique_identifiers: clusters.len(),
        shared_identifier_count,
        collision_pair_count: pairs.len(),
        high_critical_collision_count,
        by_kind: by_kind
            .into_iter()
            .map(|(key, count)| IdentifierCountRow { key, count })
            .collect(),
        by_provenance,
        provenance_mix: mix,
    }
}

fn rank_clusters(clusters: &mut [IdentifierCluster]) {
    clusters.sort_by(|left, right| {
        left.collision_risk
            .rank()
            .cmp(&right.collision_risk.rank())
            .then(right.entity_count.cmp(&left.entity_count))
            .then(right.sighting_count.cmp(&left.sighting_count))
            .then(left.kind.cmp(&right.kind))
            .then(left.normalized_value.cmp(&right.normalized_value))
            .then(left.cluster_id.cmp(&right.cluster_id))
    });
}

fn rank_pairs(pairs: &mut [EntityCollisionPair]) {
    pairs.sort_by(|left, right| {
        right
            .collision_score
            .partial_cmp(&left.collision_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(left.pair_id.cmp(&right.pair_id))
    });
}

fn cluster_id(kind: IdentifierKind, normalized_value: &str) -> String {
    format!("idc:{}:{normalized_value}", kind.as_str())
}

fn bump_mix(mix: &mut IdentifierProvenanceMix, provenance: Provenance) {
    match provenance {
        Provenance::Collected => mix.collected += 1,
        Provenance::External => mix.external += 1,
        Provenance::Analyst => mix.analyst += 1,
        Provenance::Analytical => mix.analytical += 1,
        Provenance::Agent => mix.agent += 1,
    }
}

fn kind_from_entity_kind(kind: &EntityKind) -> Option<IdentifierKind> {
    match kind {
        EntityKind::Email => Some(IdentifierKind::Email),
        EntityKind::Domain | EntityKind::Hostname => Some(IdentifierKind::Domain),
        EntityKind::Ip => Some(IdentifierKind::Ip),
        EntityKind::Username => Some(IdentifierKind::Handle),
        EntityKind::Phone => Some(IdentifierKind::Phone),
        EntityKind::Url => Some(IdentifierKind::Uri),
        EntityKind::Person | EntityKind::Organization => Some(IdentifierKind::Alias),
        EntityKind::File => Some(IdentifierKind::Hash),
        _ => None,
    }
}

fn kind_from_field_key(key: &str) -> Option<IdentifierKind> {
    let normalized = key.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    match normalized.as_str() {
        "email" | "mail" | "e_mail" => Some(IdentifierKind::Email),
        "domain" | "hostname" | "host" | "fqdn" => Some(IdentifierKind::Domain),
        "ip" | "ipv4" | "ipv6" | "ip_address" | "address" => Some(IdentifierKind::Ip),
        "handle" | "username" | "user" | "screen_name" | "twitter" => Some(IdentifierKind::Handle),
        "phone" | "telephone" | "tel" | "mobile" => Some(IdentifierKind::Phone),
        "hash" | "md5" | "sha1" | "sha256" | "sha512" | "content_hash" => {
            Some(IdentifierKind::Hash)
        }
        "uri" | "url" | "link" | "website" => Some(IdentifierKind::Uri),
        "alias" | "aka" | "name" | "label" | "also_known_as" => Some(IdentifierKind::Alias),
        _ => None,
    }
}

fn normalize_email(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let (local, domain) = trimmed.split_once('@')?;
    if local.is_empty() || domain.is_empty() || !domain.contains('.') {
        return None;
    }
    Some(format!("{local}@{domain}"))
}

fn email_domain(raw: &str) -> Option<String> {
    let email = normalize_email(raw)?;
    email.split_once('@').map(|(_, domain)| domain.to_string())
}

fn normalize_domain(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(domain) = domain_from_uri(trimmed) {
        return Some(domain);
    }
    let without_dot = trimmed.trim_end_matches('.').to_ascii_lowercase();
    if without_dot.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !without_dot.contains('.') || without_dot.contains('@') || without_dot.contains(' ') {
        return None;
    }
    if without_dot
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '-'))
    {
        return None;
    }
    Some(without_dot)
}

fn domain_from_uri(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let host = parsed.host_str()?;
    normalize_domain_host(host)
}

fn normalize_domain_host(host: &str) -> Option<String> {
    let without_dot = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if without_dot.is_empty() || without_dot.parse::<IpAddr>().is_ok() {
        return None;
    }
    Some(without_dot)
}

fn normalize_ip(raw: &str) -> Option<String> {
    raw.trim()
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .ok()
        .map(|ip| ip.to_string())
}

fn normalize_handle(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if trimmed.len() < 2 {
        return None;
    }
    if trimmed
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-'))
    {
        return None;
    }
    Some(trimmed)
}

fn normalize_phone(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut digits = String::new();
    let mut saw_plus = false;
    for (index, ch) in trimmed.chars().enumerate() {
        if ch == '+' && index == 0 {
            saw_plus = true;
            continue;
        }
        if ch.is_ascii_digit() {
            digits.push(ch);
        }
    }
    if digits.len() < 7 || digits.len() > 15 {
        return None;
    }
    if saw_plus {
        Some(format!("+{digits}"))
    } else {
        Some(digits)
    }
}

fn normalize_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let hex: String = trimmed.chars().filter(|ch| *ch != ':').collect();
    if !matches!(hex.len(), 32 | 40 | 64 | 128) {
        return None;
    }
    if !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    Some(hex)
}

fn normalize_uri(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let path = parsed.path().trim_end_matches('/');
    let path = if path.is_empty() { "" } else { path };
    Some(format!("{scheme}://{host}{path}"))
}

fn normalize_alias(raw: &str) -> Option<String> {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let trimmed = collapsed
        .trim_matches(|ch: char| ch.is_ascii_punctuation())
        .trim()
        .to_string();
    if trimmed.len() < 2 {
        return None;
    }
    Some(trimmed)
}

fn bounded_text(raw: &str) -> &str {
    if raw.len() <= MAX_SCAN_CHARS {
        raw
    } else {
        raw.get(..MAX_SCAN_CHARS).unwrap_or(raw)
    }
}

fn email_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}\b").ok())
        .as_ref()
}

fn uri_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)\bhttps?://[^\s<>"']+"#).ok())
        .as_ref()
}

fn ipv4_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b").ok()
    })
    .as_ref()
}

fn ipv6_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:[0-9A-Fa-f]{1,4}:){2,7}[0-9A-Fa-f]{1,4}\b").ok())
        .as_ref()
}

fn hash_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:[A-Fa-f0-9]{32}|[A-Fa-f0-9]{40}|[A-Fa-f0-9]{64}|[A-Fa-f0-9]{128})\b").ok()
    })
    .as_ref()
}

fn handle_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(^|[^A-Za-z0-9_])@([A-Za-z0-9_]{2,32})\b").ok())
        .as_ref()
}

fn phone_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\+?\d[\d\s().\-]{6,18}\d").ok())
        .as_ref()
}

fn domain_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?\.)+[a-z]{2,}\b").ok()
    })
    .as_ref()
}

fn parse_identifier_kinds(
    raw: Option<&str>,
) -> Result<Vec<IdentifierKind>, IdentifierCorrelationError> {
    let mut kinds = Vec::new();
    for token in split_csv(raw) {
        kinds.push(IdentifierKind::parse(&token)?);
    }
    kinds.sort_by_key(|kind| kind.as_str().to_string());
    kinds.dedup();
    Ok(kinds)
}

fn parse_entity_kinds(raw: Option<&str>) -> Result<Vec<EntityKind>, IdentifierCorrelationError> {
    let mut kinds = Vec::new();
    for token in split_csv(raw) {
        let kind = EntityKind::parse_known(&token).ok_or_else(|| {
            IdentifierCorrelationError::bad_request(format!(
                "unknown entity kind {token:?}; use a built-in kind such as person, domain, or email"
            ))
        })?;
        kinds.push(kind);
    }
    kinds.sort_by_key(|kind| kind.as_str().to_string());
    kinds.dedup();
    Ok(kinds)
}

fn parse_provenances(raw: Option<&str>) -> Result<Vec<Provenance>, IdentifierCorrelationError> {
    let mut provenances = Vec::new();
    for token in split_csv(raw) {
        provenances.push(parse_provenance_token(&token)?);
    }
    provenances.sort_by_key(|provenance| provenance.as_str().to_string());
    provenances.dedup();
    Ok(provenances)
}

fn parse_provenance_token(token: &str) -> Result<Provenance, IdentifierCorrelationError> {
    match token.trim().to_ascii_lowercase().as_str() {
        "collected" | "col" => Ok(Provenance::Collected),
        "external" | "extracted" | "ext" => Ok(Provenance::External),
        "analyst" | "anl" => Ok(Provenance::Analyst),
        "analytical" => Ok(Provenance::Analytical),
        "agent" | "ai" => Ok(Provenance::Agent),
        other => Err(IdentifierCorrelationError::bad_request(format!(
            "unknown provenance {other:?}; use COL, EXT, ANL, or AI"
        ))),
    }
}

fn parse_optional_bool(
    raw: Option<&str>,
    default: bool,
    name: &str,
) -> Result<bool, IdentifierCorrelationError> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(default),
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(IdentifierCorrelationError::bad_request(format!(
            "invalid {name} {other:?}; use true or false"
        ))),
    }
}

fn parse_optional_query(raw: Option<&str>) -> Result<Option<String>, IdentifierCorrelationError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_IDENTIFIER_QUERY_LEN {
        return Err(IdentifierCorrelationError::bad_request(format!(
            "q must be at most {MAX_IDENTIFIER_QUERY_LEN} characters"
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_bounded_usize(
    raw: Option<&str>,
    default: usize,
    min: usize,
    max: usize,
    name: &str,
) -> Result<usize, IdentifierCorrelationError> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    let parsed: i64 = trimmed.parse().map_err(|_| {
        IdentifierCorrelationError::bad_request(format!("invalid {name} {trimmed:?}"))
    })?;
    if parsed < min as i64 || parsed > max as i64 {
        return Err(IdentifierCorrelationError::bad_request(format!(
            "{name} must be in {min}..={max}"
        )));
    }
    Ok(parsed as usize)
}

fn parse_optional_ceiling(
    raw: Option<&str>,
) -> Result<Option<Marking>, IdentifierCorrelationError> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value).map(Some).map_err(|error| {
            IdentifierCorrelationError::bad_request(format!("invalid marking_ceiling: {error}"))
        }),
    }
}

fn split_csv(raw: Option<&str>) -> Vec<String> {
    raw.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn available_kinds(data: &InvestigationData) -> Vec<String> {
    let mut kinds: Vec<String> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| entity.kind.as_str().to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    kinds.sort_by_key(|kind| kind.clone());
    kinds
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};

    use super::super::assertion::PropertyAssertion;
    use super::super::investigation::Investigation;
    use super::super::source::SourceKind;
    use super::*;

    fn stamp(day: u32) -> Timestamp {
        DateTime::parse_from_rfc3339(&format!("2024-01-{day:02}T00:00:00Z"))
            .expect("stamp")
            .with_timezone(&Utc)
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(1),
            updated_at: stamp(20),
        })
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
        marking: Option<&str>,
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
            created_at: stamp(1),
            updated_at: stamp(1),
        }
    }

    fn collision_case() -> InvestigationData {
        let mut data = empty_case(1, "identifier-case", Marking::TlpGreen);
        let mut alice = entity(
            &data,
            1,
            EntityKind::Person,
            "Alice Example",
            Provenance::Collected,
            None,
        );
        alice.fields.push("email", "Alice@ExampleCorp.com");
        alice.fields.push("phone", "+1 (415) 555-0100");
        alice.fields.push("handle", "@alice");
        let mut bob = entity(
            &data,
            2,
            EntityKind::Person,
            "Bob Example",
            Provenance::Agent,
            None,
        );
        bob.fields.push("email", "alice@examplecorp.com");
        bob.fields.push("alias", "Alice Example");
        let mut org = entity(
            &data,
            3,
            EntityKind::Organization,
            "Example Corp",
            Provenance::External,
            None,
        );
        org.fields.push("domain", "ExampleCorp.com.");
        org.fields.push("email", "alice@examplecorp.com");
        let red = entity(
            &data,
            4,
            EntityKind::Person,
            "secret-red-person",
            Provenance::Collected,
            Some("tlp:red"),
        );
        data.entities.extend([alice, bob, org, red]);
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(900),
            investigation_id: data.investigation.id,
            entity_id: Uuid::from_u128(101),
            key: "email".into(),
            value: "Alice@ExampleCorp.com".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: "analyst".into(),
            asserted_at: stamp(2),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        data.sources.push(Source {
            id: Uuid::from_u128(10),
            investigation_id: data.investigation.id,
            seq: 10,
            kind: SourceKind::Http,
            title: "profile".into(),
            url: Some("https://ExampleCorp.com/alice".into()),
            retrieved_at: stamp(2),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("http".into()),
            content_hash: Some(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            ),
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        data.entities[0].source_ids.push(Uuid::from_u128(10));
        data
    }

    #[test]
    fn normalizes_identifier_kinds_deterministically() {
        assert_eq!(
            normalize_identifier(IdentifierKind::Email, "  Alice@Example.COM "),
            Some("alice@example.com".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Domain, "https://WWW.Example.com./path"),
            Some("www.example.com".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Ip, "2001:DB8::0001"),
            Some("2001:db8::1".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Handle, "@Alice"),
            Some("alice".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Phone, "+1 (415) 555-0100"),
            Some("+14155550100".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Hash, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Uri, "HTTPS://Example.COM/Alice/"),
            Some("https://example.com/Alice".into())
        );
        assert_eq!(
            normalize_identifier(IdentifierKind::Alias, "  Alice   Example. "),
            Some("alice example".into())
        );
    }

    #[test]
    fn invalid_query_parameters_are_rejected() {
        let request = IdentifierCorrelationRequest {
            kinds: Some("wallet".into()),
            ..IdentifierCorrelationRequest::default()
        };
        assert!(validate_identifier_correlation_spec(&request, None, None).is_err());
        let request = IdentifierCorrelationRequest {
            shared_only: Some("maybe".into()),
            ..IdentifierCorrelationRequest::default()
        };
        assert!(validate_identifier_correlation_spec(&request, None, None).is_err());
        let request = IdentifierCorrelationRequest {
            min_entities: Some("0".into()),
            ..IdentifierCorrelationRequest::default()
        };
        assert!(validate_identifier_correlation_spec(&request, None, None).is_err());
        let request = IdentifierCorrelationRequest {
            limit: Some("501".into()),
            ..IdentifierCorrelationRequest::default()
        };
        assert!(validate_identifier_correlation_spec(&request, None, None).is_err());
        let known = validate_identifier_correlation_spec(
            &IdentifierCorrelationRequest::default(),
            None,
            Some(stamp(2)),
        );
        assert!(known.is_err());
    }

    #[test]
    fn shared_email_builds_high_collision_and_merge_candidate() {
        let data = collision_case();
        let view =
            build_identifier_correlation_studio(&data, &IdentifierCorrelationSpec::default())
                .expect("studio");
        let email = view
            .clusters
            .iter()
            .find(|cluster| {
                cluster.kind == IdentifierKind::Email
                    && cluster.normalized_value == "alice@examplecorp.com"
            })
            .expect("shared email");
        assert!(email.entity_count >= 2);
        assert!(matches!(
            email.collision_risk,
            IdentifierCollisionRisk::High | IdentifierCollisionRisk::Critical
        ));
        assert!(email.provenance_mix.agent > 0);
        assert!(
            email
                .sightings
                .iter()
                .any(|sighting| sighting.provenance_badge == "AI")
        );
        assert!(view.summary.shared_identifier_count >= 1);
        assert!(
            view.collision_pairs
                .iter()
                .any(|pair| pair.same_kind_merge_candidate)
        );
        assert!(view.never_auto_merge);
        let again =
            build_identifier_correlation_studio(&data, &IdentifierCorrelationSpec::default())
                .expect("again");
        assert_eq!(
            identifier_correlation_json_for_leak_check(&view),
            identifier_correlation_json_for_leak_check(&again)
        );
    }

    #[test]
    fn shared_only_and_search_filters_are_applied() {
        let data = collision_case();
        let spec = IdentifierCorrelationSpec {
            shared_only: true,
            q: Some("alice".into()),
            ..IdentifierCorrelationSpec::default()
        };
        let view = build_identifier_correlation_studio(&data, &spec).expect("filtered");
        assert!(
            view.clusters
                .iter()
                .all(|cluster| cluster.entity_count >= 2)
        );
        assert!(!view.clusters.is_empty());
    }

    #[test]
    fn redaction_happens_before_extraction_and_hides_red_identifiers() {
        let data = collision_case();
        let spec = IdentifierCorrelationSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..IdentifierCorrelationSpec::default()
        };
        let view = build_identifier_correlation_studio(&data, &spec).expect("redacted");
        let json = identifier_correlation_json_for_leak_check(&view);
        assert!(!json.contains("secret-red-person"));
        assert!(!json.contains(&Uuid::from_u128(104).to_string()));
    }

    #[test]
    fn investigation_above_ceiling_is_generic_404() {
        let mut data = collision_case();
        data.investigation.marking = Marking::TlpRed;
        let spec = IdentifierCorrelationSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..IdentifierCorrelationSpec::default()
        };
        let error = build_identifier_correlation_studio(&data, &spec).expect_err("hidden");
        assert!(error.is_not_found());
        assert_eq!(error.to_string(), GENERIC_NOT_FOUND);
    }

    #[test]
    fn agent_provenance_is_never_relabelled_collected() {
        let data = collision_case();
        let view =
            build_identifier_correlation_studio(&data, &IdentifierCorrelationSpec::default())
                .expect("studio");
        assert!(view.summary.provenance_mix.agent > 0);
        assert!(view.clusters.iter().any(|cluster| {
            cluster
                .sightings
                .iter()
                .any(|sighting| sighting.provenance == "agent" && sighting.provenance_badge == "AI")
        }));
    }
}
