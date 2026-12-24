//! Cross-Case Investigation Diff & Overlap Comparison Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load both
//! [`InvestigationData`] snapshots. This module applies [`redact_investigation`]
//! to **both** cases with the caller's marking ceiling **before** entity
//! matching, overlap scoring, attribute diffing, KPI computation, or `q`
//! filtering so hidden identifiers never leak.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::artifact::Artifact;
use super::common::{Confidence, Provenance};
use super::entity::{Entity, EntityKind};
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::redaction::redact_investigation;
use super::source::Source;
use super::workspace::InvestigationData;

/// Inclusive lower bound for `limit`.
pub const MIN_CASE_COMPARE_LIMIT: usize = 1;

/// Inclusive upper bound for `limit`.
pub const MAX_CASE_COMPARE_LIMIT: usize = 500;

/// Default row budget when `limit` is omitted.
pub const DEFAULT_CASE_COMPARE_LIMIT: usize = 100;

/// Maximum length of the post-redaction `q` search string.
pub const MAX_CASE_COMPARE_QUERY_LEN: usize = 200;

const GENERIC_NOT_FOUND: &str = "investigation not found";
const JACCARD_SCALE: f64 = 10.0;

const IDENTIFIER_KEYS: &[&str] = &[
    "email",
    "domain",
    "ip",
    "handle",
    "username",
    "phone",
    "registration_id",
    "registration_number",
    "company_number",
    "tax_id",
    "account_id",
];

const PLACEHOLDER_IDENTIFIER_VALUES: &[&str] = &["unknown", "n/a", "na", "none", "-", "null"];

/// Unvalidated query parameters for `GET …/compare-case/{other_id}/studio`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CaseCompareRequest {
    #[serde(default)]
    pub marking_ceiling: Option<String>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub match_mode: Option<String>,
    #[serde(default)]
    pub entity_kind: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

/// Cross-case entity matching strategy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseCompareMatchMode {
    Exact,
    #[default]
    Normalized,
    Identifier,
}

impl CaseCompareMatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Normalized => "normalized",
            Self::Identifier => "identifier",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "exact" => Some(Self::Exact),
            "normalized" => Some(Self::Normalized),
            "identifier" => Some(Self::Identifier),
            _ => None,
        }
    }
}

/// Validated cross-case comparison specification.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseCompareSpec {
    pub marking_ceiling: Option<Marking>,
    pub match_mode: CaseCompareMatchMode,
    pub entity_kind: Option<EntityKind>,
    pub q: Option<String>,
    pub limit: usize,
}

impl Default for CaseCompareSpec {
    fn default() -> Self {
        Self {
            marking_ceiling: None,
            match_mode: CaseCompareMatchMode::Normalized,
            entity_kind: None,
            q: None,
            limit: DEFAULT_CASE_COMPARE_LIMIT,
        }
    }
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaseCompareError {
    BadRequest(String),
    NotFound(String),
}

impl CaseCompareError {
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

impl std::fmt::Display for CaseCompareError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CaseCompareError {}

/// Why two entities were paired across cases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseCompareMatchReason {
    SameId,
    CanonicalLabel,
    SharedIdentifier,
}

impl CaseCompareMatchReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SameId => "same_id",
            Self::CanonicalLabel => "canonical_label",
            Self::SharedIdentifier => "shared_identifier",
        }
    }
}

/// Attribute divergence kind for one property key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseCompareDiffKind {
    Conflict,
    LeftOnly,
    RightOnly,
}

impl CaseCompareDiffKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Conflict => "conflict",
            Self::LeftOnly => "left_only",
            Self::RightOnly => "right_only",
        }
    }
}

/// One divergent property on a matched entity pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseCompareAttributeDiff {
    pub key: String,
    pub left_value: Option<String>,
    pub right_value: Option<String>,
    pub diff_kind: CaseCompareDiffKind,
}

/// Visible entity snapshot used in exclusive lists and matched pairs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareEntitySide {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub degree: usize,
}

/// One matched entity pair with divergence analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareMatchedPair {
    pub match_reason: CaseCompareMatchReason,
    pub left: CaseCompareEntitySide,
    pub right: CaseCompareEntitySide,
    pub attribute_diffs: Vec<CaseCompareAttributeDiff>,
    pub divergent: bool,
}

/// One exclusive entity on the left or right case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareExclusiveEntity {
    pub entity: CaseCompareEntitySide,
}

/// Shared evidence artifact matched by SHA-256 or canonical URI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareSharedEvidence {
    pub match_key: String,
    pub match_kind: String,
    pub left_id: Uuid,
    pub right_id: Uuid,
    pub left_title: String,
    pub right_title: String,
    pub left_provenance: String,
    pub right_provenance: String,
    pub left_provenance_badge: String,
    pub right_provenance_badge: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_nato_grade: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_nato_grade: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_uri: Option<String>,
}

/// Per-kind overlap counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseCompareKindBreakdown {
    pub kind: String,
    pub shared: usize,
    pub left_only: usize,
    pub right_only: usize,
}

/// Executive KPI strip for the comparison studio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareKpis {
    pub left_entity_count: usize,
    pub right_entity_count: usize,
    pub shared_entity_count: usize,
    pub left_only_entity_count: usize,
    pub right_only_entity_count: usize,
    pub divergent_entity_count: usize,
    pub total_attribute_conflicts: usize,
    pub shared_evidence_count: usize,
    pub entity_jaccard_pct: f64,
    pub evidence_jaccard_pct: f64,
    pub kind_breakdown: Vec<CaseCompareKindBreakdown>,
}

/// Full read-only cross-case comparison payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseCompareView {
    pub left_investigation_id: Uuid,
    pub right_investigation_id: Uuid,
    pub left_investigation_name: String,
    pub right_investigation_name: String,
    pub left_marking: Marking,
    pub right_marking: Marking,
    pub marking_ceiling: Option<Marking>,
    pub match_mode: CaseCompareMatchMode,
    pub entity_kind: Option<String>,
    pub q: Option<String>,
    pub limit: usize,
    pub truncated: bool,
    pub kpis: CaseCompareKpis,
    pub matched: Vec<CaseCompareMatchedPair>,
    pub left_only: Vec<CaseCompareExclusiveEntity>,
    pub right_only: Vec<CaseCompareExclusiveEntity>,
    pub shared_evidence: Vec<CaseCompareSharedEvidence>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Validates query parameters for the cross-case comparison studio.
pub fn validate_case_compare_spec(
    request: &CaseCompareRequest,
) -> Result<CaseCompareSpec, CaseCompareError> {
    let match_mode = parse_match_mode(request.match_mode.as_deref())?;
    let entity_kind = parse_entity_kind(request.entity_kind.as_deref())?;
    let q = parse_query_filter(request.q.as_deref())?;
    let limit = parse_limit(request.limit.as_deref())?;
    let ceiling_raw = request
        .marking_ceiling
        .as_deref()
        .or(request.max_marking.as_deref());
    let marking_ceiling = match ceiling_raw {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            CaseCompareError::bad_request(format!("invalid marking_ceiling: {error}"))
        })?),
    };
    Ok(CaseCompareSpec {
        marking_ceiling,
        match_mode,
        entity_kind,
        q,
        limit,
    })
}

/// Rejects comparing an investigation with itself.
pub fn reject_self_comparison(left_id: Uuid, right_id: Uuid) -> Result<(), CaseCompareError> {
    if left_id == right_id {
        return Err(CaseCompareError::bad_request(
            "cannot compare an investigation with itself",
        ));
    }
    Ok(())
}

/// Builds the read-only cross-case comparison view.
///
/// Both investigations are redacted with the caller ceiling **before** any
/// matching, scoring, attribute diffing, KPI computation, or `q` filtering.
pub fn build_case_compare(
    left: &InvestigationData,
    right: &InvestigationData,
    spec: &CaseCompareSpec,
) -> Result<CaseCompareView, CaseCompareError> {
    reject_self_comparison(left.investigation.id, right.investigation.id)?;
    if !(MIN_CASE_COMPARE_LIMIT..=MAX_CASE_COMPARE_LIMIT).contains(&spec.limit) {
        return Err(CaseCompareError::bad_request(format!(
            "limit must be in {MIN_CASE_COMPARE_LIMIT}..={MAX_CASE_COMPARE_LIMIT}"
        )));
    }
    ensure_visible_case(left, spec.marking_ceiling)?;
    ensure_visible_case(right, spec.marking_ceiling)?;
    let visible_left = redact_case(left, spec.marking_ceiling);
    let visible_right = redact_case(right, spec.marking_ceiling);
    let left_entities = visible_entities(&visible_left, spec.entity_kind.as_ref());
    let right_entities = visible_entities(&visible_right, spec.entity_kind.as_ref());
    let mut matched = match_entities(
        &visible_left,
        &visible_right,
        &left_entities,
        &right_entities,
        spec.match_mode,
    );
    let matched_left: HashSet<Uuid> = matched.iter().map(|pair| pair.left.id).collect();
    let matched_right: HashSet<Uuid> = matched.iter().map(|pair| pair.right.id).collect();
    let mut left_only = exclusive_entities(&visible_left, &left_entities, &matched_left);
    let mut right_only = exclusive_entities(&visible_right, &right_entities, &matched_right);
    let mut shared_evidence = match_shared_evidence(&visible_left, &visible_right);
    apply_query_filters(
        spec.q.as_deref(),
        &mut matched,
        &mut left_only,
        &mut right_only,
        &mut shared_evidence,
    );
    sort_matched(&mut matched);
    sort_exclusive(&mut left_only);
    sort_exclusive(&mut right_only);
    sort_evidence(&mut shared_evidence);
    let kpis = compute_kpis(
        &left_entities,
        &right_entities,
        &matched,
        &left_only,
        &right_only,
        &shared_evidence,
        &visible_left,
        &visible_right,
        spec.entity_kind.as_ref(),
    );
    let truncated = matched.len() > spec.limit
        || left_only.len() > spec.limit
        || right_only.len() > spec.limit
        || shared_evidence.len() > spec.limit;
    matched.truncate(spec.limit);
    left_only.truncate(spec.limit);
    right_only.truncate(spec.limit);
    shared_evidence.truncate(spec.limit);
    Ok(CaseCompareView {
        left_investigation_id: visible_left.investigation.id,
        right_investigation_id: visible_right.investigation.id,
        left_investigation_name: visible_left.investigation.name.clone(),
        right_investigation_name: visible_right.investigation.name.clone(),
        left_marking: visible_left.investigation.marking,
        right_marking: visible_right.investigation.marking,
        marking_ceiling: spec.marking_ceiling,
        match_mode: spec.match_mode,
        entity_kind: spec
            .entity_kind
            .as_ref()
            .map(|kind| kind.as_str().to_string()),
        q: spec.q.clone(),
        limit: spec.limit,
        truncated,
        kpis,
        matched,
        left_only,
        right_only,
        shared_evidence,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a comparison payload to JSON for leak tests. Never panics.
pub fn case_compare_json_for_leak_check(view: &CaseCompareView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn parse_match_mode(raw: Option<&str>) -> Result<CaseCompareMatchMode, CaseCompareError> {
    let Some(raw) = raw else {
        return Ok(CaseCompareMatchMode::Normalized);
    };
    if raw.trim().is_empty() {
        return Ok(CaseCompareMatchMode::Normalized);
    }
    CaseCompareMatchMode::parse(raw).ok_or_else(|| {
        CaseCompareError::bad_request(format!(
            "invalid match_mode {raw:?}; use exact, normalized, or identifier"
        ))
    })
}

fn parse_entity_kind(raw: Option<&str>) -> Result<Option<EntityKind>, CaseCompareError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    EntityKind::parse_known(raw)
        .map(Some)
        .ok_or_else(|| CaseCompareError::bad_request(format!("invalid entity_kind {raw:?}")))
}

fn parse_query_filter(raw: Option<&str>) -> Result<Option<String>, CaseCompareError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_CASE_COMPARE_QUERY_LEN {
        return Err(CaseCompareError::bad_request(format!(
            "q must be at most {MAX_CASE_COMPARE_QUERY_LEN} characters"
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_limit(raw: Option<&str>) -> Result<usize, CaseCompareError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_CASE_COMPARE_LIMIT);
    };
    if raw.trim().is_empty() {
        return Ok(DEFAULT_CASE_COMPARE_LIMIT);
    }
    let parsed = raw.trim().parse::<usize>().map_err(|_| {
        CaseCompareError::bad_request(format!(
            "limit must be an integer in {MIN_CASE_COMPARE_LIMIT}..={MAX_CASE_COMPARE_LIMIT}"
        ))
    })?;
    if !(MIN_CASE_COMPARE_LIMIT..=MAX_CASE_COMPARE_LIMIT).contains(&parsed) {
        return Err(CaseCompareError::bad_request(format!(
            "limit must be in {MIN_CASE_COMPARE_LIMIT}..={MAX_CASE_COMPARE_LIMIT}"
        )));
    }
    Ok(parsed)
}

fn ensure_visible_case(
    data: &InvestigationData,
    ceiling: Option<Marking>,
) -> Result<(), CaseCompareError> {
    if ceiling.is_some_and(|marking| data.investigation.marking.exceeds(marking)) {
        return Err(CaseCompareError::not_found(GENERIC_NOT_FOUND));
    }
    Ok(())
}

fn redact_case(data: &InvestigationData, ceiling: Option<Marking>) -> InvestigationData {
    match ceiling {
        Some(marking) => redact_investigation(data, marking).0,
        None => data.clone(),
    }
}

fn visible_entities<'a>(data: &'a InvestigationData, kind: Option<&EntityKind>) -> Vec<&'a Entity> {
    let mut entities: Vec<&Entity> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .filter(|entity| kind.is_none_or(|wanted| entity.kind == *wanted))
        .collect();
    entities.sort_by_key(|entity| {
        (
            entity.kind.as_str().to_string(),
            entity.display_name().to_ascii_lowercase(),
            entity.id,
        )
    });
    entities
}

fn match_entities(
    left_data: &InvestigationData,
    right_data: &InvestigationData,
    left_entities: &[&Entity],
    right_entities: &[&Entity],
    mode: CaseCompareMatchMode,
) -> Vec<CaseCompareMatchedPair> {
    let mut used_right: HashSet<Uuid> = HashSet::new();
    let mut pairs = Vec::new();
    for left in left_entities {
        if let Some((right, reason)) = find_best_match(
            left,
            right_entities,
            &used_right,
            left_data,
            right_data,
            mode,
        ) {
            used_right.insert(right.id);
            pairs.push(build_matched_pair(
                left_data, right_data, left, right, reason,
            ));
        }
    }
    pairs
}

fn find_best_match<'a>(
    left: &Entity,
    right_entities: &[&'a Entity],
    used_right: &HashSet<Uuid>,
    left_data: &InvestigationData,
    right_data: &InvestigationData,
    mode: CaseCompareMatchMode,
) -> Option<(&'a Entity, CaseCompareMatchReason)> {
    let mut best: Option<(&Entity, CaseCompareMatchReason)> = None;
    for right in right_entities {
        if used_right.contains(&right.id) {
            continue;
        }
        let Some(reason) = match_reason(left, right, left_data, right_data, mode) else {
            continue;
        };
        let replace = match best {
            None => true,
            Some((current, current_reason)) => {
                reason < current_reason || (reason == current_reason && right.id < current.id)
            }
        };
        if replace {
            best = Some((*right, reason));
        }
    }
    best
}

fn match_reason(
    left: &Entity,
    right: &Entity,
    left_data: &InvestigationData,
    right_data: &InvestigationData,
    mode: CaseCompareMatchMode,
) -> Option<CaseCompareMatchReason> {
    if left.id == right.id {
        return Some(CaseCompareMatchReason::SameId);
    }
    if labels_match(left, right, mode) {
        return Some(CaseCompareMatchReason::CanonicalLabel);
    }
    if mode == CaseCompareMatchMode::Identifier
        && kinds_compatible_for_identifier(&left.kind, &right.kind)
        && shares_identifier(left, right, left_data, right_data)
    {
        return Some(CaseCompareMatchReason::SharedIdentifier);
    }
    None
}

fn labels_match(left: &Entity, right: &Entity, mode: CaseCompareMatchMode) -> bool {
    if left.kind != right.kind {
        return false;
    }
    let left_label = entity_label_key(left, mode);
    let right_label = entity_label_key(right, mode);
    !left_label.is_empty() && left_label == right_label
}

fn entity_label_key(entity: &Entity, mode: CaseCompareMatchMode) -> String {
    let raw = entity.display_name();
    match mode {
        CaseCompareMatchMode::Exact => raw.to_string(),
        CaseCompareMatchMode::Normalized | CaseCompareMatchMode::Identifier => {
            raw.trim().to_ascii_lowercase()
        }
    }
}

fn kinds_compatible_for_identifier(left: &EntityKind, right: &EntityKind) -> bool {
    if left == right {
        return true;
    }
    identifier_kind(left) || identifier_kind(right)
}

fn identifier_kind(kind: &EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Email
            | EntityKind::Domain
            | EntityKind::Hostname
            | EntityKind::Ip
            | EntityKind::Phone
            | EntityKind::Username
            | EntityKind::Url
    )
}

fn shares_identifier(
    left: &Entity,
    right: &Entity,
    left_data: &InvestigationData,
    right_data: &InvestigationData,
) -> bool {
    let left_ids = collect_identifiers(left_data, left);
    let right_ids = collect_identifiers(right_data, right);
    left_ids.iter().any(|value| right_ids.contains(value))
}

fn collect_identifiers(data: &InvestigationData, entity: &Entity) -> BTreeSet<String> {
    let mut values = BTreeSet::new();
    if identifier_kind(&entity.kind)
        && let Some(canonical) = normalize_identifier_value(entity.kind.as_str(), &entity.value)
    {
        values.insert(canonical);
    }
    if let Some(canonical) = normalize_identifier_value("label", entity.display_name())
        && identifier_kind(&entity.kind)
    {
        values.insert(canonical);
    }
    for (key, value) in entity.fields.iter() {
        if let Some(canonical_key) = canonicalize_identifier_key(key)
            && let Some(canonical) = normalize_identifier_value(canonical_key, value)
        {
            values.insert(canonical);
        }
    }
    for assertion in &data.property_assertions {
        if assertion.entity_id != entity.id || !assertion.is_active() {
            continue;
        }
        if let Some(canonical_key) = canonicalize_identifier_key(&assertion.key)
            && let Some(canonical) = normalize_identifier_value(canonical_key, &assertion.value)
        {
            values.insert(canonical);
        }
    }
    values
}

fn canonicalize_identifier_key(raw: &str) -> Option<&'static str> {
    let needle = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    IDENTIFIER_KEYS
        .iter()
        .copied()
        .find(|key| *key == needle)
        .or(match needle.as_str() {
            "e_mail" | "mail" => Some("email"),
            "ipv4" | "ipv6" | "ip_address" => Some("ip"),
            "telephone" | "tel" => Some("phone"),
            "user" | "uname" => Some("username"),
            "registration" => Some("registration_id"),
            _ => None,
        })
}

fn normalize_identifier_value(key: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    if PLACEHOLDER_IDENTIFIER_VALUES
        .iter()
        .any(|placeholder| *placeholder == lowered)
    {
        return None;
    }
    let canonical = match key {
        "phone" | "telephone" => lowered
            .chars()
            .filter(|ch| !matches!(ch, ' ' | '-' | '(' | ')' | '.' | '+'))
            .collect::<String>(),
        "email" | "mail" => lowered,
        "domain" | "hostname" => lowered.trim_end_matches('.').to_string(),
        "handle" | "username" => lowered.trim_start_matches('@').to_string(),
        "ip" => lowered.trim_matches(['[', ']']).to_string(),
        _ => lowered,
    };
    if canonical.chars().count() < 3 {
        None
    } else {
        Some(canonical)
    }
}

fn build_matched_pair(
    left_data: &InvestigationData,
    right_data: &InvestigationData,
    left: &Entity,
    right: &Entity,
    reason: CaseCompareMatchReason,
) -> CaseCompareMatchedPair {
    let attribute_diffs = attribute_diffs(left, right);
    let divergent = !attribute_diffs.is_empty();
    CaseCompareMatchedPair {
        match_reason: reason,
        left: entity_side(left_data, left),
        right: entity_side(right_data, right),
        attribute_diffs,
        divergent,
    }
}

fn entity_side(data: &InvestigationData, entity: &Entity) -> CaseCompareEntitySide {
    CaseCompareEntitySide {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        value: entity.value.clone(),
        marking: entity.marking(),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
        confidence: entity_confidence(data, entity.id).as_str().to_string(),
        degree: entity_degree(data, entity.id),
    }
}

fn entity_degree(data: &InvestigationData, entity_id: Uuid) -> usize {
    data.relationships
        .iter()
        .filter(|relationship| relationship.from_id == entity_id || relationship.to_id == entity_id)
        .count()
}

fn entity_confidence(data: &InvestigationData, entity_id: Uuid) -> Confidence {
    let mut best = Confidence::Unknown;
    for relationship in &data.relationships {
        if relationship.from_id == entity_id || relationship.to_id == entity_id {
            best = stronger_confidence(best, relationship.confidence);
        }
    }
    for assertion in &data.property_assertions {
        if assertion.entity_id == entity_id && assertion.is_active() {
            best = stronger_confidence(best, assertion.confidence);
        }
    }
    best
}

fn stronger_confidence(left: Confidence, right: Confidence) -> Confidence {
    if confidence_rank(right) > confidence_rank(left) {
        right
    } else {
        left
    }
}

fn confidence_rank(confidence: Confidence) -> u8 {
    match confidence {
        Confidence::Unknown => 0,
        Confidence::Low => 1,
        Confidence::Medium => 2,
        Confidence::High => 3,
        Confidence::Confirmed => 4,
    }
}

fn attribute_diffs(left: &Entity, right: &Entity) -> Vec<CaseCompareAttributeDiff> {
    let left_map = property_map(left);
    let right_map = property_map(right);
    let mut keys: BTreeSet<String> = BTreeSet::new();
    keys.extend(left_map.keys().cloned());
    keys.extend(right_map.keys().cloned());
    let mut diffs = Vec::new();
    for key in keys {
        let left_value = left_map.get(&key).cloned();
        let right_value = right_map.get(&key).cloned();
        let diff_kind = match (&left_value, &right_value) {
            (Some(left_text), Some(right_text)) if left_text != right_text => {
                Some(CaseCompareDiffKind::Conflict)
            }
            (Some(_), None) => Some(CaseCompareDiffKind::LeftOnly),
            (None, Some(_)) => Some(CaseCompareDiffKind::RightOnly),
            _ => None,
        };
        if let Some(diff_kind) = diff_kind {
            diffs.push(CaseCompareAttributeDiff {
                key,
                left_value,
                right_value,
                diff_kind,
            });
        }
    }
    diffs
}

fn property_map(entity: &Entity) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("label".to_string(), entity.label.clone());
    map.insert("value".to_string(), entity.value.clone());
    if !entity.notes.trim().is_empty() {
        map.insert("notes".to_string(), entity.notes.clone());
    }
    for (key, value) in entity.fields.iter() {
        if key == OBJECT_MARKING_FIELD {
            continue;
        }
        map.insert(key.to_string(), value.to_string());
    }
    map
}

fn exclusive_entities(
    data: &InvestigationData,
    entities: &[&Entity],
    matched_ids: &HashSet<Uuid>,
) -> Vec<CaseCompareExclusiveEntity> {
    entities
        .iter()
        .filter(|entity| !matched_ids.contains(&entity.id))
        .map(|entity| CaseCompareExclusiveEntity {
            entity: entity_side(data, entity),
        })
        .collect()
}

fn match_shared_evidence(
    left: &InvestigationData,
    right: &InvestigationData,
) -> Vec<CaseCompareSharedEvidence> {
    let mut rows = Vec::new();
    let mut used_right_sources: HashSet<Uuid> = HashSet::new();
    let mut left_sources: Vec<&Source> = left.sources.iter().collect();
    left_sources.sort_by_key(|source| source.id);
    let mut right_sources: Vec<&Source> = right.sources.iter().collect();
    right_sources.sort_by_key(|source| source.id);
    for left_source in left_sources {
        if let Some((right_source, match_kind, match_key)) =
            find_source_match(left_source, &right_sources, &used_right_sources)
        {
            used_right_sources.insert(right_source.id);
            rows.push(shared_source_row(
                left_source,
                right_source,
                match_kind,
                match_key,
            ));
        }
    }
    let mut used_right_artifacts: HashSet<Uuid> = HashSet::new();
    let mut left_artifacts: Vec<&Artifact> = left.artifacts.iter().collect();
    left_artifacts.sort_by_key(|artifact| artifact.id);
    let mut right_artifacts: Vec<&Artifact> = right.artifacts.iter().collect();
    right_artifacts.sort_by_key(|artifact| artifact.id);
    for left_artifact in left_artifacts {
        if let Some((right_artifact, match_kind, match_key)) =
            find_artifact_match(left_artifact, &right_artifacts, &used_right_artifacts)
        {
            used_right_artifacts.insert(right_artifact.id);
            rows.push(shared_artifact_row(
                left_artifact,
                right_artifact,
                match_kind,
                match_key,
            ));
        }
    }
    rows
}

fn find_source_match<'a>(
    left: &Source,
    right_sources: &[&'a Source],
    used_right: &HashSet<Uuid>,
) -> Option<(&'a Source, &'static str, String)> {
    if let Some(hash) = normalize_hash(left.content_hash.as_deref()) {
        for right in right_sources {
            if used_right.contains(&right.id) {
                continue;
            }
            if normalize_hash(right.content_hash.as_deref()).as_deref() == Some(hash.as_str()) {
                return Some((*right, "sha256", hash));
            }
        }
    }
    if let Some(uri) = normalize_uri(left.url.as_deref()) {
        for right in right_sources {
            if used_right.contains(&right.id) {
                continue;
            }
            if normalize_uri(right.url.as_deref()).as_deref() == Some(uri.as_str()) {
                return Some((*right, "uri", uri));
            }
        }
    }
    None
}

fn find_artifact_match<'a>(
    left: &Artifact,
    right_artifacts: &[&'a Artifact],
    used_right: &HashSet<Uuid>,
) -> Option<(&'a Artifact, &'static str, String)> {
    if let Some(hash) = normalize_hash(left.sha256.as_deref()) {
        for right in right_artifacts {
            if used_right.contains(&right.id) {
                continue;
            }
            if normalize_hash(right.sha256.as_deref()).as_deref() == Some(hash.as_str()) {
                return Some((*right, "sha256", hash));
            }
        }
    }
    if let Some(uri) = normalize_uri(Some(left.path.as_str())) {
        for right in right_artifacts {
            if used_right.contains(&right.id) {
                continue;
            }
            if normalize_uri(Some(right.path.as_str())).as_deref() == Some(uri.as_str()) {
                return Some((*right, "uri", uri));
            }
        }
    }
    None
}

fn shared_source_row(
    left: &Source,
    right: &Source,
    match_kind: &str,
    match_key: String,
) -> CaseCompareSharedEvidence {
    CaseCompareSharedEvidence {
        match_key,
        match_kind: match_kind.to_string(),
        left_id: left.id,
        right_id: right.id,
        left_title: left.title.clone(),
        right_title: right.title.clone(),
        left_provenance: left.provenance.as_str().to_string(),
        right_provenance: right.provenance.as_str().to_string(),
        left_provenance_badge: left.provenance.badge().to_string(),
        right_provenance_badge: right.provenance.badge().to_string(),
        left_nato_grade: nato_grade(left.admiralty),
        right_nato_grade: nato_grade(right.admiralty),
        content_hash: normalize_hash(left.content_hash.as_deref())
            .or_else(|| normalize_hash(right.content_hash.as_deref())),
        canonical_uri: normalize_uri(left.url.as_deref())
            .or_else(|| normalize_uri(right.url.as_deref())),
    }
}

fn shared_artifact_row(
    left: &Artifact,
    right: &Artifact,
    match_kind: &str,
    match_key: String,
) -> CaseCompareSharedEvidence {
    CaseCompareSharedEvidence {
        match_key,
        match_kind: match_kind.to_string(),
        left_id: left.id,
        right_id: right.id,
        left_title: left.name.clone(),
        right_title: right.name.clone(),
        left_provenance: Provenance::External.as_str().to_string(),
        right_provenance: Provenance::External.as_str().to_string(),
        left_provenance_badge: Provenance::External.badge().to_string(),
        right_provenance_badge: Provenance::External.badge().to_string(),
        left_nato_grade: None,
        right_nato_grade: None,
        content_hash: normalize_hash(left.sha256.as_deref())
            .or_else(|| normalize_hash(right.sha256.as_deref())),
        canonical_uri: normalize_uri(Some(left.path.as_str()))
            .or_else(|| normalize_uri(Some(right.path.as_str()))),
    }
}

fn nato_grade(rating: Option<AdmiraltyRating>) -> Option<String> {
    rating.map(|grade| grade.as_str().to_string())
}

fn normalize_hash(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    let stripped = value
        .strip_prefix("sha256:")
        .or_else(|| value.strip_prefix("SHA256:"))
        .unwrap_or(value);
    let lowered = stripped.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        None
    } else {
        Some(lowered)
    }
}

fn normalize_uri(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    let lowered = value.to_ascii_lowercase();
    let trimmed = lowered.trim_end_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn apply_query_filters(
    q: Option<&str>,
    matched: &mut Vec<CaseCompareMatchedPair>,
    left_only: &mut Vec<CaseCompareExclusiveEntity>,
    right_only: &mut Vec<CaseCompareExclusiveEntity>,
    shared_evidence: &mut Vec<CaseCompareSharedEvidence>,
) {
    let Some(query) = q else {
        return;
    };
    let needle = query.to_ascii_lowercase();
    matched.retain(|pair| matched_pair_matches(pair, &needle));
    left_only.retain(|row| entity_side_matches(&row.entity, &needle));
    right_only.retain(|row| entity_side_matches(&row.entity, &needle));
    shared_evidence.retain(|row| evidence_matches(row, &needle));
}

fn matched_pair_matches(pair: &CaseCompareMatchedPair, needle: &str) -> bool {
    entity_side_matches(&pair.left, needle)
        || entity_side_matches(&pair.right, needle)
        || pair.match_reason.as_str().contains(needle)
        || pair
            .attribute_diffs
            .iter()
            .any(|diff| diff.key.to_ascii_lowercase().contains(needle))
}

fn entity_side_matches(entity: &CaseCompareEntitySide, needle: &str) -> bool {
    entity.label.to_ascii_lowercase().contains(needle)
        || entity.value.to_ascii_lowercase().contains(needle)
        || entity.kind.to_ascii_lowercase().contains(needle)
        || entity.id.to_string().contains(needle)
}

fn evidence_matches(row: &CaseCompareSharedEvidence, needle: &str) -> bool {
    row.left_title.to_ascii_lowercase().contains(needle)
        || row.right_title.to_ascii_lowercase().contains(needle)
        || row.match_key.to_ascii_lowercase().contains(needle)
        || row
            .content_hash
            .as_deref()
            .is_some_and(|hash| hash.contains(needle))
        || row
            .canonical_uri
            .as_deref()
            .is_some_and(|uri| uri.contains(needle))
}

fn sort_matched(rows: &mut [CaseCompareMatchedPair]) {
    rows.sort_by_key(|pair| {
        (
            pair.left.kind.clone(),
            pair.left.label.to_ascii_lowercase(),
            pair.left.id,
            pair.right.id,
        )
    });
}

fn sort_exclusive(rows: &mut [CaseCompareExclusiveEntity]) {
    rows.sort_by_key(|row| {
        (
            row.entity.kind.clone(),
            row.entity.label.to_ascii_lowercase(),
            row.entity.id,
        )
    });
}

fn sort_evidence(rows: &mut [CaseCompareSharedEvidence]) {
    rows.sort_by_key(|row| (row.match_kind.clone(), row.match_key.clone(), row.left_id));
}

#[allow(clippy::too_many_arguments)]
fn compute_kpis(
    left_entities: &[&Entity],
    right_entities: &[&Entity],
    matched: &[CaseCompareMatchedPair],
    left_only: &[CaseCompareExclusiveEntity],
    right_only: &[CaseCompareExclusiveEntity],
    shared_evidence: &[CaseCompareSharedEvidence],
    left_data: &InvestigationData,
    right_data: &InvestigationData,
    kind_filter: Option<&EntityKind>,
) -> CaseCompareKpis {
    let shared_entity_count = matched.len();
    let left_only_entity_count = left_only.len();
    let right_only_entity_count = right_only.len();
    let divergent_entity_count = matched.iter().filter(|pair| pair.divergent).count();
    let total_attribute_conflicts = matched
        .iter()
        .flat_map(|pair| pair.attribute_diffs.iter())
        .filter(|diff| diff.diff_kind == CaseCompareDiffKind::Conflict)
        .count();
    let left_evidence = evidence_keys(left_data);
    let right_evidence = evidence_keys(right_data);
    let shared_evidence_count = shared_evidence.len();
    CaseCompareKpis {
        left_entity_count: left_entities.len(),
        right_entity_count: right_entities.len(),
        shared_entity_count,
        left_only_entity_count,
        right_only_entity_count,
        divergent_entity_count,
        total_attribute_conflicts,
        shared_evidence_count,
        entity_jaccard_pct: jaccard_pct(
            shared_entity_count,
            left_only_entity_count + right_only_entity_count + shared_entity_count,
        ),
        evidence_jaccard_pct: jaccard_pct(
            left_evidence.intersection(&right_evidence).count(),
            left_evidence.union(&right_evidence).count(),
        ),
        kind_breakdown: kind_breakdown(matched, left_only, right_only, kind_filter),
    }
}

fn evidence_keys(data: &InvestigationData) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for source in &data.sources {
        if let Some(hash) = normalize_hash(source.content_hash.as_deref()) {
            keys.insert(format!("sha256:{hash}"));
        } else if let Some(uri) = normalize_uri(source.url.as_deref()) {
            keys.insert(format!("uri:{uri}"));
        }
    }
    for artifact in &data.artifacts {
        if let Some(hash) = normalize_hash(artifact.sha256.as_deref()) {
            keys.insert(format!("sha256:{hash}"));
        } else if let Some(uri) = normalize_uri(Some(artifact.path.as_str())) {
            keys.insert(format!("uri:{uri}"));
        }
    }
    keys
}

fn kind_breakdown(
    matched: &[CaseCompareMatchedPair],
    left_only: &[CaseCompareExclusiveEntity],
    right_only: &[CaseCompareExclusiveEntity],
    kind_filter: Option<&EntityKind>,
) -> Vec<CaseCompareKindBreakdown> {
    let mut counts: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for pair in matched {
        counts.entry(pair.left.kind.clone()).or_default().0 += 1;
    }
    for row in left_only {
        counts.entry(row.entity.kind.clone()).or_default().1 += 1;
    }
    for row in right_only {
        counts.entry(row.entity.kind.clone()).or_default().2 += 1;
    }
    if let Some(kind) = kind_filter {
        counts.retain(|key, _| key == kind.as_str());
    }
    counts
        .into_iter()
        .map(
            |(kind, (shared, left_only_count, right_only_count))| CaseCompareKindBreakdown {
                kind,
                shared,
                left_only: left_only_count,
                right_only: right_only_count,
            },
        )
        .collect()
}

fn jaccard_pct(intersection: usize, union: usize) -> f64 {
    if union == 0 {
        return 0.0;
    }
    ((intersection as f64 / union as f64) * 100.0 * JACCARD_SCALE).round() / JACCARD_SCALE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::now;
    use crate::model::investigation::Investigation;
    use crate::model::source::SourceKind;

    fn stamp() -> crate::model::Timestamp {
        now()
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.to_string(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(),
            updated_at: stamp(),
        })
    }

    fn entity(
        case: &InvestigationData,
        id: u128,
        kind: EntityKind,
        value: &str,
        label: &str,
    ) -> Entity {
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: case.investigation.id,
            seq: id as i64,
            kind,
            value: value.to_string(),
            label: label.to_string(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: crate::model::Fields::new(),
            source_ids: Vec::new(),
            created_at: stamp(),
            updated_at: stamp(),
        }
    }

    fn source(case: &InvestigationData, id: u128, title: &str, hash: &str, url: &str) -> Source {
        Source {
            id: Uuid::from_u128(id),
            investigation_id: case.investigation.id,
            seq: id as i64,
            kind: SourceKind::Http,
            title: title.to_string(),
            url: Some(url.to_string()),
            retrieved_at: stamp(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("http".into()),
            content_hash: Some(hash.to_string()),
            snapshot_path: None,
            content: String::new(),
            fields: crate::model::Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        }
    }

    #[test]
    fn rejects_self_comparison_and_invalid_filters() {
        let left = empty_case(1, "left", Marking::TlpGreen);
        let error =
            build_case_compare(&left, &left, &CaseCompareSpec::default()).expect_err("self");
        assert!(!error.is_not_found());
        let bad_mode = validate_case_compare_spec(&CaseCompareRequest {
            match_mode: Some("fuzzy".into()),
            ..CaseCompareRequest::default()
        })
        .expect_err("mode");
        assert!(bad_mode.to_string().contains("match_mode"));
        let bad_kind = validate_case_compare_spec(&CaseCompareRequest {
            entity_kind: Some("not-a-kind".into()),
            ..CaseCompareRequest::default()
        })
        .expect_err("kind");
        assert!(bad_kind.to_string().contains("entity_kind"));
        let bad_limit = validate_case_compare_spec(&CaseCompareRequest {
            limit: Some("0".into()),
            ..CaseCompareRequest::default()
        })
        .expect_err("limit");
        assert!(bad_limit.to_string().contains("limit"));
        let bad_marking = validate_case_compare_spec(&CaseCompareRequest {
            marking_ceiling: Some("tlp:purple".into()),
            ..CaseCompareRequest::default()
        })
        .expect_err("marking");
        assert!(bad_marking.to_string().contains("marking_ceiling"));
    }

    #[test]
    fn default_match_mode_is_normalized() {
        let spec = validate_case_compare_spec(&CaseCompareRequest::default()).expect("spec");
        assert_eq!(spec.match_mode, CaseCompareMatchMode::Normalized);
        assert_eq!(spec.limit, DEFAULT_CASE_COMPARE_LIMIT);
    }

    #[test]
    fn normalized_label_match_and_attribute_conflict() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        let mut left_entity = entity(&left, 10, EntityKind::Person, "alice", "Alice Example");
        left_entity.fields.push("email", "alice@example.com");
        left_entity.fields.push("role", "analyst");
        let mut right_entity = entity(&right, 20, EntityKind::Person, "alice", "alice example");
        right_entity.fields.push("email", "alice@example.com");
        right_entity.fields.push("role", "operator");
        left.entities.push(left_entity);
        right.entities.push(right_entity);
        left.entities.push(entity(
            &left,
            11,
            EntityKind::Domain,
            "left-only.example",
            "",
        ));
        right.entities.push(entity(
            &right,
            21,
            EntityKind::Domain,
            "right-only.example",
            "",
        ));
        let view = build_case_compare(&left, &right, &CaseCompareSpec::default()).expect("view");
        assert_eq!(view.kpis.shared_entity_count, 1);
        assert_eq!(view.kpis.left_only_entity_count, 1);
        assert_eq!(view.kpis.right_only_entity_count, 1);
        assert_eq!(
            view.matched[0].match_reason,
            CaseCompareMatchReason::CanonicalLabel
        );
        assert!(view.matched[0].divergent);
        assert!(
            view.matched[0]
                .attribute_diffs
                .iter()
                .any(|diff| diff.key == "role" && diff.diff_kind == CaseCompareDiffKind::Conflict)
        );
        assert_eq!(view.kpis.entity_jaccard_pct, 33.3);
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
    }

    #[test]
    fn exact_mode_does_not_fold_label_case() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        left.entities
            .push(entity(&left, 10, EntityKind::Person, "alice", "Alice"));
        right
            .entities
            .push(entity(&right, 20, EntityKind::Person, "alice", "alice"));
        let spec = CaseCompareSpec {
            match_mode: CaseCompareMatchMode::Exact,
            ..CaseCompareSpec::default()
        };
        let view = build_case_compare(&left, &right, &spec).expect("view");
        assert_eq!(view.kpis.shared_entity_count, 0);
        assert_eq!(view.kpis.left_only_entity_count, 1);
    }

    #[test]
    fn identifier_mode_matches_shared_email_across_kinds() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        let mut person = entity(&left, 10, EntityKind::Person, "alice", "Alice");
        person.fields.push("email", "Alice@Example.COM");
        left.entities.push(person);
        right.entities.push(entity(
            &right,
            20,
            EntityKind::Email,
            "alice@example.com",
            "",
        ));
        let normalized = build_case_compare(&left, &right, &CaseCompareSpec::default()).expect("n");
        assert_eq!(normalized.kpis.shared_entity_count, 0);
        let spec = CaseCompareSpec {
            match_mode: CaseCompareMatchMode::Identifier,
            ..CaseCompareSpec::default()
        };
        let view = build_case_compare(&left, &right, &spec).expect("id");
        assert_eq!(view.kpis.shared_entity_count, 1);
        assert_eq!(
            view.matched[0].match_reason,
            CaseCompareMatchReason::SharedIdentifier
        );
    }

    #[test]
    fn same_uuid_matches_even_when_labels_differ() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        left.entities.push(entity(
            &left,
            10,
            EntityKind::Domain,
            "shared.example",
            "Left",
        ));
        right.entities.push(entity(
            &right,
            10,
            EntityKind::Domain,
            "shared.example",
            "Right",
        ));
        let spec = CaseCompareSpec {
            match_mode: CaseCompareMatchMode::Exact,
            ..CaseCompareSpec::default()
        };
        let view = build_case_compare(&left, &right, &spec).expect("view");
        assert_eq!(view.matched[0].match_reason, CaseCompareMatchReason::SameId);
    }

    #[test]
    fn shared_evidence_matches_hash_then_uri() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        left.sources.push(source(
            &left,
            30,
            "Left page",
            "ABC123",
            "https://Example.com/Path/",
        ));
        right.sources.push(source(
            &right,
            40,
            "Right page",
            "abc123",
            "https://other.example/",
        ));
        left.sources.push(source(
            &left,
            31,
            "URI left",
            "",
            "https://Shared.Example/Doc/",
        ));
        right.sources.push(source(
            &right,
            41,
            "URI right",
            "ffff",
            "https://shared.example/doc",
        ));
        let view = build_case_compare(&left, &right, &CaseCompareSpec::default()).expect("view");
        assert_eq!(view.kpis.shared_evidence_count, 2);
        assert_eq!(view.shared_evidence[0].match_kind, "sha256");
        assert_eq!(
            view.shared_evidence[0].left_nato_grade.as_deref(),
            Some("B2")
        );
        assert!(view.kpis.evidence_jaccard_pct > 0.0);
    }

    #[test]
    fn redacts_both_cases_before_matching_and_hides_above_ceiling_cases() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "secret-right", Marking::TlpRed);
        left.entities
            .push(entity(&left, 10, EntityKind::Domain, "visible.example", ""));
        let mut hidden = entity(&left, 11, EntityKind::Domain, "secret-red.example", "");
        hidden.fields.push("marking", "tlp:red");
        left.entities.push(hidden);
        right.entities.push(entity(
            &right,
            20,
            EntityKind::Domain,
            "visible.example",
            "",
        ));
        let spec = CaseCompareSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            ..CaseCompareSpec::default()
        };
        let hidden_case = build_case_compare(&left, &right, &spec).expect_err("hidden");
        assert!(hidden_case.is_not_found());
        assert_eq!(hidden_case.to_string(), "investigation not found");
        right.investigation.marking = Marking::TlpGreen;
        right.investigation.name = "beta".into();
        let view = build_case_compare(&left, &right, &spec).expect("view");
        let json = case_compare_json_for_leak_check(&view);
        assert!(!json.contains("secret-red.example"));
        assert_eq!(view.kpis.shared_entity_count, 1);
        assert_eq!(view.kpis.left_entity_count, 1);
    }

    #[test]
    fn query_filter_runs_after_redaction() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        left.entities
            .push(entity(&left, 10, EntityKind::Domain, "visible.example", ""));
        right.entities.push(entity(
            &right,
            20,
            EntityKind::Domain,
            "visible.example",
            "",
        ));
        let mut hidden = entity(&left, 11, EntityKind::Domain, "secret-red.example", "");
        hidden.fields.push("marking", "tlp:red");
        left.entities.push(hidden);
        let spec = CaseCompareSpec {
            marking_ceiling: Some(Marking::TlpGreen),
            q: Some("secret-red".into()),
            ..CaseCompareSpec::default()
        };
        let view = build_case_compare(&left, &right, &spec).expect("view");
        assert_eq!(view.kpis.shared_entity_count, 0);
        assert!(view.matched.is_empty());
        assert!(view.left_only.is_empty());
    }

    #[test]
    fn entity_kind_filter_and_limit_truncate_lists() {
        let mut left = empty_case(1, "alpha", Marking::TlpGreen);
        let mut right = empty_case(2, "beta", Marking::TlpGreen);
        left.entities
            .push(entity(&left, 10, EntityKind::Domain, "a.example", ""));
        left.entities
            .push(entity(&left, 11, EntityKind::Ip, "192.0.2.10", ""));
        right
            .entities
            .push(entity(&right, 20, EntityKind::Domain, "a.example", ""));
        let spec = CaseCompareSpec {
            entity_kind: Some(EntityKind::Domain),
            limit: 1,
            ..CaseCompareSpec::default()
        };
        let view = build_case_compare(&left, &right, &spec).expect("view");
        assert_eq!(view.kpis.left_entity_count, 1);
        assert_eq!(view.kpis.shared_entity_count, 1);
        assert_eq!(view.matched.len(), 1);
        assert_eq!(view.kpis.kind_breakdown.len(), 1);
        assert_eq!(view.kpis.kind_breakdown[0].kind, "domain");
    }

    #[test]
    fn max_marking_alias_is_accepted() {
        let spec = validate_case_compare_spec(&CaseCompareRequest {
            max_marking: Some("TLP:GREEN".into()),
            match_mode: Some("IDENTIFIER".into()),
            ..CaseCompareRequest::default()
        })
        .expect("alias");
        assert_eq!(spec.marking_ceiling, Some(Marking::TlpGreen));
        assert_eq!(spec.match_mode, CaseCompareMatchMode::Identifier);
    }
}
