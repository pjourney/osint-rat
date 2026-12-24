//! Entity Dossier 360 & Relationship Deep-Dive Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`],
//! V17 merge ledger rows, and other investigations. This module applies optional
//! bi-temporal [`snapshot_as_of`] and marking-ceiling [`redact_investigation`]
//! **before** computing identity, assertions, relationships, evidence, cross-case
//! appearances, hypotheses, alerts, or merge lineage so above-ceiling identifiers
//! never leak.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::assertion::{PropertyAssertion, detect_property_conflicts};
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::finding::Finding;
use super::hypothesis::{EvidenceKind, Hypothesis};
use super::marking::Marking;
use super::redaction::{effective_marking, redact_investigation};
use super::relationship::Relationship;
use super::resolution::EntityMergeRecord;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::watch::Alert;
use super::workbench::REDACTED_CASE_NAME;
use super::workspace::InvestigationData;

/// Maximum characters kept in an evidence excerpt.
pub const MAX_DOSSIER_EXCERPT_CHARS: usize = 280;

/// Query options for [`build_dossier_360`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dossier360Options {
    pub entity_id: Uuid,
    pub marking_ceiling: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dossier360Error {
    BadRequest(String),
    NotFound(String),
}

impl Dossier360Error {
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

impl std::fmt::Display for Dossier360Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Dossier360Error {}

/// Canonical identity and telemetry for the focused entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360Identity {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    pub external_ids: Vec<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub in_degree: usize,
    pub out_degree: usize,
    pub total_degree: usize,
    pub reliability_posture: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_best_grade: Option<String>,
    pub nato_grade_breakdown: Vec<Dossier360GradeCount>,
}

/// Count of visible sources carrying one NATO Admiralty grade.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dossier360GradeCount {
    pub grade: String,
    pub count: usize,
}

/// One assertion row in the property ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360Assertion {
    pub id: Uuid,
    pub key: String,
    pub value: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_grade: Option<String>,
    pub asserted_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_at: Option<Timestamp>,
    pub is_active: bool,
    pub evidence_refs: Vec<String>,
}

/// Assertions grouped by property key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360PropertyGroup {
    pub key: String,
    pub has_conflict: bool,
    pub canonical_value: Option<String>,
    pub active: Vec<Dossier360Assertion>,
    pub historical: Vec<Dossier360Assertion>,
}

/// Neighbor summary on a 1-hop relationship.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360Neighbor {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub marking: Marking,
    pub provenance: String,
    pub provenance_badge: String,
}

/// One visible incident link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360Link {
    pub id: Uuid,
    pub predicate: String,
    pub direction: String,
    pub neighbor: Dossier360Neighbor,
    pub confidence: String,
    pub provenance: String,
    pub provenance_badge: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_grade: Option<String>,
    pub created_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Timestamp>,
}

/// Incident links grouped by predicate and direction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360RelationshipGroup {
    pub predicate: String,
    pub direction: String,
    pub links: Vec<Dossier360Link>,
}

/// One corroborating evidence item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360EvidenceItem {
    pub id: Uuid,
    pub kind: String,
    pub reference: String,
    pub title: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector: Option<String>,
    pub provenance: String,
    pub provenance_badge: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nato_grade: Option<String>,
    pub collected_at: Timestamp,
    pub excerpt: String,
}

/// One visible appearance of this entity in another investigation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360CrossCaseHit {
    pub investigation_id: Uuid,
    pub investigation_name: String,
    pub investigation_marking: Marking,
    pub entity_id: Uuid,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub match_reason: String,
}

/// Visible ACH hypothesis referencing this entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360HypothesisHit {
    pub id: Uuid,
    pub reference: String,
    pub title: String,
    pub status: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stance: Option<String>,
}

/// Visible watchlist alert matching this entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360AlertHit {
    pub id: Uuid,
    pub rule_name: String,
    pub severity: String,
    pub status: String,
    pub title: String,
    pub summary: String,
    pub provenance: String,
    pub provenance_badge: String,
    pub created_at: Timestamp,
}

/// Redacted V17 merge ledger row involving this entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360MergeHit {
    pub id: Uuid,
    pub kept_entity_id: Uuid,
    pub absorbed_entity_id: Uuid,
    pub kept_label: String,
    pub absorbed_label: String,
    pub status: String,
    pub reason: String,
    pub merged_by: String,
    pub merged_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmerged_at: Option<Timestamp>,
    pub aliases_added: Vec<String>,
}

/// Notebook citation helpers for the Investigator Notebook Studio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dossier360Citation {
    pub token: String,
    pub evidence_block: String,
}

/// Full read-only Entity Dossier 360 payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dossier360View {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub identity: Dossier360Identity,
    pub properties: Vec<Dossier360PropertyGroup>,
    pub relationships: Vec<Dossier360RelationshipGroup>,
    pub evidence: Vec<Dossier360EvidenceItem>,
    pub cross_case: Vec<Dossier360CrossCaseHit>,
    pub hypotheses: Vec<Dossier360HypothesisHit>,
    pub alerts: Vec<Dossier360AlertHit>,
    pub merges: Vec<Dossier360MergeHit>,
    pub citation: Dossier360Citation,
    pub visible_entities: Vec<Dossier360Neighbor>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Builds the read-only Entity Dossier 360. Applies `as_of` then TLP redaction first.
pub fn build_dossier_360(
    data: &InvestigationData,
    other_cases: &[InvestigationData],
    merges: &[EntityMergeRecord],
    options: &Dossier360Options,
) -> Result<Dossier360View, Dossier360Error> {
    if options.known_at.is_some() && options.as_of.is_none() {
        return Err(Dossier360Error::bad_request("known_at requires as_of"));
    }
    let original_marking = data.investigation.marking;
    let case_exceeds_ceiling = options
        .marking_ceiling
        .is_some_and(|ceiling| original_marking.exceeds(ceiling));
    let visible = prepare_visible_data(data, options);
    let Some(entity) = visible_canonical_entity(&visible, options.entity_id) else {
        return Err(Dossier360Error::not_found(
            "entity does not exist in this investigation",
        ));
    };
    let focus_id = entity.id;
    let sources_by_id: HashMap<Uuid, &Source> = visible
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let entities_by_id: HashMap<Uuid, &Entity> = visible
        .entities
        .iter()
        .map(|item| (item.id, item))
        .collect();
    let identity = build_identity(&visible, entity, &sources_by_id);
    let properties = build_property_groups(&visible, focus_id, &sources_by_id);
    let relationships = build_relationship_groups(
        &visible,
        focus_id,
        &entities_by_id,
        &sources_by_id,
        original_marking,
    );
    let evidence = build_evidence_feed(
        &visible,
        entity,
        &relationships,
        &properties,
        &sources_by_id,
    );
    let cross_case = build_cross_case(entity, other_cases, data.investigation.id, options);
    let hypotheses = build_hypotheses(&visible, entity, original_marking);
    let alerts = build_alerts(&visible, focus_id);
    let merge_hits = build_merges(&visible, focus_id, merges);
    let citation = build_citation(focus_id, &evidence);
    let visible_entities = visible_entity_summaries(&visible, original_marking);
    let case_name = if case_exceeds_ceiling {
        REDACTED_CASE_NAME.to_string()
    } else {
        visible.investigation.name.clone()
    };
    Ok(Dossier360View {
        case_id: data.investigation.id,
        case_name,
        effective_marking: visible.investigation.marking,
        marking_ceiling: options.marking_ceiling,
        as_of: options.as_of,
        known_at: options.known_at,
        identity,
        properties,
        relationships,
        evidence,
        cross_case,
        hypotheses,
        alerts,
        merges: merge_hits,
        citation,
        visible_entities,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a dossier payload to JSON for leak tests. Never panics.
pub fn dossier_360_json_for_leak_check(view: &Dossier360View) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn prepare_visible_data(
    data: &InvestigationData,
    options: &Dossier360Options,
) -> InvestigationData {
    let mut snapshot = match options.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, options.known_at)),
        None => data.clone(),
    };
    if let Some(ceiling) = options.known_at.or(options.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    match options.marking_ceiling {
        Some(marking) => redact_investigation(&snapshot, marking).0,
        None => snapshot,
    }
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
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
    data.hypotheses
        .retain(|hypothesis| hypothesis.created_at <= ceiling);
    data.hypothesis_evidence
        .retain(|link| link.created_at <= ceiling);
    data.property_assertions
        .retain(|assertion| assertion.asserted_at <= ceiling);
    data.alerts.retain(|alert| alert.created_at <= ceiling);
    for entity in &mut data.entities {
        entity
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
    for relationship in &mut data.relationships {
        relationship
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
    for finding in &mut data.findings {
        finding
            .source_ids
            .retain(|source_id| kept_sources.contains(source_id));
    }
}

fn visible_canonical_entity(data: &InvestigationData, entity_id: Uuid) -> Option<&Entity> {
    data.entities.iter().find(|entity| entity.id == entity_id)?;
    let canonical_id = data.canonical_id(entity_id);
    data.entities
        .iter()
        .find(|entity| entity.id == canonical_id && !data.is_absorbed(entity.id))
}

fn build_identity(
    data: &InvestigationData,
    entity: &Entity,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Dossier360Identity {
    let (in_degree, out_degree) = degrees(data, entity.id);
    let source_ids = supporting_source_ids(data, entity);
    let reliability_posture = classify_reliability(entity, &source_ids, sources_by_id);
    let (nato_best_grade, nato_grade_breakdown) = grade_summary(&source_ids, sources_by_id);
    Dossier360Identity {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        value: entity.value.clone(),
        marking: effective_marking(data.investigation.marking, entity.marking()),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
        confidence: entity_confidence(data, entity.id).as_str().to_string(),
        aliases: collect_aliases(data, entity),
        tags: collect_field_tokens(entity, &["tag", "tags"]),
        external_ids: collect_external_ids(entity),
        created_at: entity.created_at,
        updated_at: entity.updated_at,
        in_degree,
        out_degree,
        total_degree: in_degree + out_degree,
        reliability_posture,
        nato_best_grade,
        nato_grade_breakdown,
    }
}

fn degrees(data: &InvestigationData, entity_id: Uuid) -> (usize, usize) {
    let mut in_degree = 0usize;
    let mut out_degree = 0usize;
    for relationship in &data.relationships {
        if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
            continue;
        }
        if relationship.from_id == entity_id {
            out_degree += 1;
        }
        if relationship.to_id == entity_id {
            in_degree += 1;
        }
    }
    (in_degree, out_degree)
}

fn supporting_source_ids(data: &InvestigationData, entity: &Entity) -> BTreeSet<Uuid> {
    let mut ids: BTreeSet<Uuid> = entity.source_ids.iter().copied().collect();
    for assertion in &data.property_assertions {
        if assertion.entity_id == entity.id
            && let Some(source_id) = assertion.source_id
        {
            ids.insert(source_id);
        }
    }
    for relationship in &data.relationships {
        if relationship.from_id == entity.id || relationship.to_id == entity.id {
            ids.extend(relationship.source_ids.iter().copied());
        }
    }
    ids
}

fn classify_reliability(
    entity: &Entity,
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> String {
    let mut collectors: BTreeSet<String> = BTreeSet::new();
    let mut has_ai = entity.provenance == Provenance::Agent;
    let mut independent = 0usize;
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        if source.provenance == Provenance::Agent {
            has_ai = true;
        }
        let slug = source_slug(source);
        if collectors.insert(slug)
            && matches!(
                source.provenance,
                Provenance::Collected | Provenance::External
            )
        {
            independent += 1;
        }
    }
    if has_ai && independent == 0 {
        return "ai_only".to_string();
    }
    if collectors.len() >= 2 {
        return "corroborated".to_string();
    }
    if collectors.len() == 1 {
        return "single_source".to_string();
    }
    "unverified".to_string()
}

fn source_slug(source: &Source) -> String {
    source
        .collector
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| source.kind.as_str())
        .to_ascii_lowercase()
}

fn grade_summary(
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> (Option<String>, Vec<Dossier360GradeCount>) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut best: Option<AdmiraltyRating> = None;
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        let Some(grade) = source.admiralty else {
            continue;
        };
        *counts.entry(grade.as_str().to_string()).or_insert(0) += 1;
        best = Some(match best {
            Some(current) if current.strength() >= grade.strength() => current,
            _ => grade,
        });
    }
    let mut breakdown: Vec<Dossier360GradeCount> = counts
        .into_iter()
        .map(|(grade, count)| Dossier360GradeCount { grade, count })
        .collect();
    breakdown.sort_by_key(|row| row.grade.clone());
    (best.map(|grade| grade.as_str().to_string()), breakdown)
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

fn collect_aliases(data: &InvestigationData, entity: &Entity) -> Vec<String> {
    let mut aliases: BTreeSet<String> = BTreeSet::new();
    if !entity.label.trim().is_empty() && entity.label.trim() != entity.value.trim() {
        aliases.insert(entity.label.trim().to_string());
    }
    for token in collect_field_tokens(entity, &["alias", "aliases"]) {
        aliases.insert(token);
    }
    for resolution in data.active_resolutions() {
        if resolution.canonical_id != entity.id {
            continue;
        }
        for constituent_id in resolution.others() {
            if let Some(constituent) = data.entities.iter().find(|item| item.id == constituent_id)
                && constituent.value.trim() != entity.value.trim()
            {
                aliases.insert(constituent.value.clone());
            }
        }
    }
    aliases.into_iter().collect()
}

fn collect_field_tokens(entity: &Entity, keys: &[&str]) -> Vec<String> {
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    for (key, value) in &entity.fields.0 {
        if keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            for part in value.split([',', ';', '|']) {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    tokens.insert(trimmed.to_string());
                }
            }
        }
    }
    tokens.into_iter().collect()
}

fn collect_external_ids(entity: &Entity) -> Vec<String> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for (key, value) in &entity.fields.0 {
        let lowered = key.to_ascii_lowercase();
        if lowered == "external_id"
            || lowered == "external_ids"
            || lowered.starts_with("external_")
            || lowered == "stix_id"
            || lowered == "misp_id"
        {
            for part in value.split([',', ';', '|']) {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    ids.insert(trimmed.to_string());
                }
            }
        }
    }
    ids.into_iter().collect()
}

fn build_property_groups(
    data: &InvestigationData,
    entity_id: Uuid,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Vec<Dossier360PropertyGroup> {
    let assertions: Vec<&PropertyAssertion> = data
        .property_assertions
        .iter()
        .filter(|assertion| assertion.entity_id == entity_id)
        .collect();
    let conflict_keys: HashSet<String> = detect_property_conflicts(
        &assertions.iter().copied().cloned().collect::<Vec<_>>(),
        &[entity_id],
    )
    .into_iter()
    .map(|conflict| conflict.key)
    .collect();
    let mut by_key: BTreeMap<String, Vec<&PropertyAssertion>> = BTreeMap::new();
    for assertion in assertions {
        by_key
            .entry(assertion.key.clone())
            .or_default()
            .push(assertion);
    }
    by_key
        .into_iter()
        .map(|(key, mut group)| {
            group.sort_by_key(|assertion| (std::cmp::Reverse(assertion.asserted_at), assertion.id));
            let mut active = Vec::new();
            let mut historical = Vec::new();
            for assertion in group {
                let row = assertion_row(assertion, sources_by_id);
                if assertion.is_active() {
                    active.push(row);
                } else {
                    historical.push(row);
                }
            }
            let canonical_value = data
                .entities
                .iter()
                .find(|entity| entity.id == entity_id)
                .and_then(|entity| entity.fields.get(&key).map(ToOwned::to_owned))
                .or_else(|| active.first().map(|row| row.value.clone()));
            Dossier360PropertyGroup {
                has_conflict: conflict_keys.contains(&key),
                key,
                canonical_value,
                active,
                historical,
            }
        })
        .collect()
}

fn assertion_row(
    assertion: &PropertyAssertion,
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Dossier360Assertion {
    let nato_grade = assertion
        .admiralty
        .map(|grade| grade.as_str().to_string())
        .or_else(|| {
            assertion
                .source_id
                .and_then(|source_id| sources_by_id.get(&source_id))
                .and_then(|source| source.admiralty)
                .map(|grade| grade.as_str().to_string())
        });
    let mut evidence_refs = Vec::new();
    if let Some(source_id) = assertion.source_id
        && let Some(source) = sources_by_id.get(&source_id)
    {
        evidence_refs.push(source.short_ref().to_string());
    }
    Dossier360Assertion {
        id: assertion.id,
        key: assertion.key.clone(),
        value: assertion.value.clone(),
        provenance: assertion.provenance.as_str().to_string(),
        provenance_badge: assertion.provenance.badge().to_string(),
        confidence: assertion.confidence.as_str().to_string(),
        source_id: assertion.source_id,
        nato_grade,
        asserted_at: assertion.asserted_at,
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
        superseded_at: assertion.superseded_at,
        is_active: assertion.is_active(),
        evidence_refs,
    }
}

fn build_relationship_groups(
    data: &InvestigationData,
    entity_id: Uuid,
    entities_by_id: &HashMap<Uuid, &Entity>,
    sources_by_id: &HashMap<Uuid, &Source>,
    case_marking: Marking,
) -> Vec<Dossier360RelationshipGroup> {
    let mut grouped: BTreeMap<(String, String), Vec<Dossier360Link>> = BTreeMap::new();
    for relationship in &data.relationships {
        let Some(link) = incident_link(
            data,
            entity_id,
            relationship,
            entities_by_id,
            sources_by_id,
            case_marking,
        ) else {
            continue;
        };
        grouped
            .entry((link.predicate.clone(), link.direction.clone()))
            .or_default()
            .push(link);
    }
    grouped
        .into_iter()
        .map(|((predicate, direction), mut links)| {
            links.sort_by_key(|link| (link.neighbor.label.to_ascii_lowercase(), link.id));
            Dossier360RelationshipGroup {
                predicate,
                direction,
                links,
            }
        })
        .collect()
}

fn incident_link(
    data: &InvestigationData,
    entity_id: Uuid,
    relationship: &Relationship,
    entities_by_id: &HashMap<Uuid, &Entity>,
    sources_by_id: &HashMap<Uuid, &Source>,
    case_marking: Marking,
) -> Option<Dossier360Link> {
    let (direction, neighbor_id) = if relationship.from_id == entity_id {
        ("outgoing", relationship.to_id)
    } else if relationship.to_id == entity_id {
        ("incoming", relationship.from_id)
    } else {
        return None;
    };
    if data.is_absorbed(neighbor_id) {
        return None;
    }
    let neighbor = entities_by_id.get(&neighbor_id)?;
    Some(Dossier360Link {
        id: relationship.id,
        predicate: relationship.kind.clone(),
        direction: direction.to_string(),
        neighbor: neighbor_summary(neighbor, case_marking),
        confidence: relationship.confidence.as_str().to_string(),
        provenance: relationship.provenance.as_str().to_string(),
        provenance_badge: relationship.provenance.badge().to_string(),
        nato_grade: best_source_grade(&relationship.source_ids, sources_by_id),
        created_at: relationship.created_at,
        valid_from: relationship.valid_from,
        valid_to: relationship.valid_to,
    })
}

fn neighbor_summary(entity: &Entity, case_marking: Marking) -> Dossier360Neighbor {
    Dossier360Neighbor {
        id: entity.id,
        kind: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        value: entity.value.clone(),
        marking: effective_marking(case_marking, entity.marking()),
        provenance: entity.provenance.as_str().to_string(),
        provenance_badge: entity.provenance.badge().to_string(),
    }
}

fn best_source_grade(
    source_ids: &[Uuid],
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Option<String> {
    let mut best: Option<AdmiraltyRating> = None;
    for source_id in source_ids {
        let Some(grade) = sources_by_id
            .get(source_id)
            .and_then(|source| source.admiralty)
        else {
            continue;
        };
        best = Some(match best {
            Some(current) if current.strength() >= grade.strength() => current,
            _ => grade,
        });
    }
    best.map(|grade| grade.as_str().to_string())
}

fn build_evidence_feed(
    data: &InvestigationData,
    entity: &Entity,
    relationships: &[Dossier360RelationshipGroup],
    properties: &[Dossier360PropertyGroup],
    sources_by_id: &HashMap<Uuid, &Source>,
) -> Vec<Dossier360EvidenceItem> {
    let mut source_ids: BTreeSet<Uuid> = entity.source_ids.iter().copied().collect();
    for group in properties {
        for assertion in group.active.iter().chain(group.historical.iter()) {
            if let Some(source_id) = assertion.source_id {
                source_ids.insert(source_id);
            }
        }
    }
    let visible_link_ids: HashSet<Uuid> = relationships
        .iter()
        .flat_map(|group| group.links.iter().map(|link| link.id))
        .collect();
    for relationship in &data.relationships {
        if visible_link_ids.contains(&relationship.id) {
            source_ids.extend(relationship.source_ids.iter().copied());
        }
    }
    let mut items = Vec::new();
    for source_id in &source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        items.push(source_evidence_item(source));
    }
    for finding in &data.findings {
        if finding
            .source_ids
            .iter()
            .any(|source_id| source_ids.contains(source_id))
            || mentions_entity(finding, entity)
        {
            items.push(finding_evidence_item(finding));
        }
    }
    items.sort_by_key(|item| (item.collected_at, item.kind.clone(), item.id));
    items
}

fn source_evidence_item(source: &Source) -> Dossier360EvidenceItem {
    Dossier360EvidenceItem {
        id: source.id,
        kind: "source".to_string(),
        reference: source.short_ref().to_string(),
        title: source.title.clone(),
        source: source
            .collector
            .clone()
            .unwrap_or_else(|| source.kind.as_str().to_string()),
        collector: source.collector.clone(),
        provenance: source.provenance.as_str().to_string(),
        provenance_badge: source.provenance.badge().to_string(),
        nato_grade: source.admiralty.map(|grade| grade.as_str().to_string()),
        collected_at: source.retrieved_at,
        excerpt: excerpt_text(&source.content, &source.title),
    }
}

fn finding_evidence_item(finding: &Finding) -> Dossier360EvidenceItem {
    Dossier360EvidenceItem {
        id: finding.id,
        kind: "finding".to_string(),
        reference: finding.short_ref().to_string(),
        title: finding.title.clone(),
        source: "finding".to_string(),
        collector: None,
        provenance: finding.provenance.as_str().to_string(),
        provenance_badge: finding.provenance.badge().to_string(),
        nato_grade: finding.admiralty.map(|grade| grade.as_str().to_string()),
        collected_at: finding.created_at,
        excerpt: excerpt_text(&finding.details, &finding.title),
    }
}

fn mentions_entity(finding: &Finding, entity: &Entity) -> bool {
    let haystack = format!("{} {}", finding.title, finding.details).to_ascii_lowercase();
    let value = entity.value.to_ascii_lowercase();
    let label = entity.display_name().to_ascii_lowercase();
    (!value.is_empty() && haystack.contains(&value))
        || (!label.is_empty() && haystack.contains(&label))
}

fn excerpt_text(primary: &str, fallback: &str) -> String {
    let text = if primary.trim().is_empty() {
        fallback.trim()
    } else {
        primary.trim()
    };
    if text.chars().count() <= MAX_DOSSIER_EXCERPT_CHARS {
        return text.to_string();
    }
    let mut excerpt: String = text.chars().take(MAX_DOSSIER_EXCERPT_CHARS - 1).collect();
    excerpt.push('…');
    excerpt
}

fn build_cross_case(
    entity: &Entity,
    other_cases: &[InvestigationData],
    current_case_id: Uuid,
    options: &Dossier360Options,
) -> Vec<Dossier360CrossCaseHit> {
    let mut hits = Vec::new();
    let needle_ids = collect_external_ids(entity);
    let needle_label = normalize_token(entity.display_name());
    let needle_value = entity.kind.normalize_value(&entity.value);
    for case in other_cases {
        if case.investigation.id == current_case_id {
            continue;
        }
        if options
            .marking_ceiling
            .is_some_and(|ceiling| case.investigation.marking.exceeds(ceiling))
        {
            continue;
        }
        let visible = prepare_visible_data(case, options);
        for candidate in &visible.entities {
            if visible.is_absorbed(candidate.id) {
                continue;
            }
            let Some(reason) = cross_case_match_reason(
                entity,
                candidate,
                &needle_label,
                &needle_value,
                &needle_ids,
            ) else {
                continue;
            };
            hits.push(Dossier360CrossCaseHit {
                investigation_id: visible.investigation.id,
                investigation_name: visible.investigation.name.clone(),
                investigation_marking: visible.investigation.marking,
                entity_id: candidate.id,
                kind: candidate.kind.as_str().to_string(),
                label: candidate.display_name().to_string(),
                value: candidate.value.clone(),
                match_reason: reason,
            });
        }
    }
    hits.sort_by_key(|hit| {
        (
            hit.investigation_name.to_ascii_lowercase(),
            hit.investigation_id,
            hit.label.to_ascii_lowercase(),
            hit.entity_id,
        )
    });
    hits
}

fn cross_case_match_reason(
    focus: &Entity,
    candidate: &Entity,
    needle_label: &str,
    needle_value: &str,
    needle_ids: &[String],
) -> Option<String> {
    let candidate_ids = collect_external_ids(candidate);
    if needle_ids
        .iter()
        .any(|id| candidate_ids.iter().any(|other| other == id))
    {
        return Some("shared_external_id".to_string());
    }
    if candidate.kind != focus.kind {
        return None;
    }
    let label_match = normalize_token(candidate.display_name()) == needle_label;
    let value_match = candidate.kind.normalize_value(&candidate.value) == needle_value;
    if label_match || value_match {
        return Some("normalized_label_kind".to_string());
    }
    None
}

fn normalize_token(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn build_hypotheses(
    data: &InvestigationData,
    entity: &Entity,
    case_marking: Marking,
) -> Vec<Dossier360HypothesisHit> {
    let mut stance_by_hypothesis: HashMap<Uuid, String> = HashMap::new();
    for link in &data.hypothesis_evidence {
        if link.evidence_kind == EvidenceKind::Entity && link.evidence_id == entity.id {
            stance_by_hypothesis.insert(link.hypothesis_id, link.stance.as_str().to_string());
        }
    }
    let mut hits = Vec::new();
    for hypothesis in &data.hypotheses {
        if !hypothesis_references(hypothesis, entity, &stance_by_hypothesis) {
            continue;
        }
        hits.push(Dossier360HypothesisHit {
            id: hypothesis.id,
            reference: hypothesis.short_ref().to_string(),
            title: hypothesis.title.clone(),
            status: hypothesis.status.as_str().to_string(),
            provenance: hypothesis.provenance.as_str().to_string(),
            provenance_badge: hypothesis.provenance.badge().to_string(),
            marking: effective_marking(case_marking, hypothesis.marking),
            stance: stance_by_hypothesis.get(&hypothesis.id).cloned(),
        });
    }
    hits.sort_by_key(|hit| (hit.title.to_ascii_lowercase(), hit.id));
    hits
}

fn hypothesis_references(
    hypothesis: &Hypothesis,
    entity: &Entity,
    stance_by_hypothesis: &HashMap<Uuid, String>,
) -> bool {
    if stance_by_hypothesis.contains_key(&hypothesis.id) {
        return true;
    }
    let haystack = format!("{} {}", hypothesis.title, hypothesis.statement).to_ascii_lowercase();
    let value = entity.value.to_ascii_lowercase();
    let label = entity.display_name().to_ascii_lowercase();
    (!value.is_empty() && haystack.contains(&value))
        || (!label.is_empty() && haystack.contains(&label))
}

fn build_alerts(data: &InvestigationData, entity_id: Uuid) -> Vec<Dossier360AlertHit> {
    let mut hits: Vec<Dossier360AlertHit> = data
        .alerts
        .iter()
        .filter(|alert| alert_matches(alert, entity_id))
        .map(|alert| Dossier360AlertHit {
            id: alert.id,
            rule_name: alert.rule_name.clone(),
            severity: alert.severity.as_str().to_string(),
            status: alert.status.as_str().to_string(),
            title: alert.title.clone(),
            summary: alert.summary.clone(),
            provenance: alert.provenance.as_str().to_string(),
            provenance_badge: alert.provenance.badge().to_string(),
            created_at: alert.created_at,
        })
        .collect();
    hits.sort_by_key(|hit| (hit.created_at, hit.id));
    hits
}

fn alert_matches(alert: &Alert, entity_id: Uuid) -> bool {
    alert.matched_entity_ids.contains(&entity_id)
}

fn build_merges(
    data: &InvestigationData,
    entity_id: Uuid,
    merges: &[EntityMergeRecord],
) -> Vec<Dossier360MergeHit> {
    let visible_ids: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    let mut hits = Vec::new();
    for merge in merges {
        if merge.investigation_id != data.investigation.id {
            continue;
        }
        if merge.kept_entity_id != entity_id && merge.absorbed_entity_id != entity_id {
            continue;
        }
        if !visible_ids.contains(&merge.kept_entity_id) {
            continue;
        }
        let absorbed_visible = visible_ids.contains(&merge.absorbed_entity_id);
        if !absorbed_visible && merge.absorbed_entity_id != entity_id {
            continue;
        }
        if merge.absorbed_entity_id == entity_id && !absorbed_visible {
            continue;
        }
        hits.push(Dossier360MergeHit {
            id: merge.id,
            kept_entity_id: merge.kept_entity_id,
            absorbed_entity_id: merge.absorbed_entity_id,
            kept_label: label_for(data, merge.kept_entity_id),
            absorbed_label: if absorbed_visible {
                merge.absorbed_entity.label.clone()
            } else {
                String::new()
            },
            status: merge.status().as_str().to_string(),
            reason: merge.reason.clone(),
            merged_by: merge.merged_by.clone(),
            merged_at: merge.merged_at,
            unmerged_at: merge.unmerged_at,
            aliases_added: merge.repointed_state.aliases_added.clone(),
        });
    }
    hits.sort_by_key(|hit| (hit.merged_at, hit.id));
    hits
}

fn label_for(data: &InvestigationData, entity_id: Uuid) -> String {
    data.entities
        .iter()
        .find(|entity| entity.id == entity_id)
        .map(|entity| entity.display_name().to_string())
        .unwrap_or_default()
}

fn build_citation(entity_id: Uuid, evidence: &[Dossier360EvidenceItem]) -> Dossier360Citation {
    let token = format!("[[entity:{entity_id}]]");
    let mut lines = vec![token.clone(), "Evidence:".to_string()];
    if evidence.is_empty() {
        lines.push("- (no visible corroborating evidence)".to_string());
    } else {
        for item in evidence {
            let grade = item.nato_grade.as_deref().unwrap_or("ungraded");
            lines.push(format!(
                "- {} {} ({}, {}, {})",
                item.reference, item.title, grade, item.provenance_badge, item.collected_at
            ));
        }
    }
    Dossier360Citation {
        token,
        evidence_block: lines.join("\n"),
    }
}

fn visible_entity_summaries(
    data: &InvestigationData,
    case_marking: Marking,
) -> Vec<Dossier360Neighbor> {
    let mut rows: Vec<Dossier360Neighbor> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .map(|entity| neighbor_summary(entity, case_marking))
        .collect();
    rows.sort_by_key(|row| (row.label.to_ascii_lowercase(), row.id));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::resolution::AbsorbedEntitySnapshot;
    use crate::model::{
        AdmiraltyRating, AlertStatus, Confidence, EntityKind, EntityMergeStatus, EvidenceStance,
        EvidenceWeight, Fields, HypothesisStatus, Investigation, OBJECT_MARKING_FIELD,
        PropertyAssertion, RepointedMergeState, Resolution, ResolutionStatus, SourceKind,
        WatchSeverity,
    };
    use chrono::{TimeZone, Utc};

    fn stamp(seconds: i64) -> Timestamp {
        Utc.timestamp_opt(1_700_000_000 + seconds, 0)
            .single()
            .expect("stamp")
    }

    fn empty_case(id: u128, name: &str, marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(0),
            updated_at: stamp(0),
        })
    }

    fn source(
        data: &InvestigationData,
        seq: u128,
        collector: &str,
        provenance: Provenance,
        admiralty: Option<&str>,
        retrieved_at: Timestamp,
    ) -> Source {
        Source {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            seq: seq as i64,
            kind: SourceKind::Dns,
            title: format!("{collector} lookup"),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some(collector.into()),
            content_hash: None,
            snapshot_path: None,
            content: format!("{collector} observed records"),
            fields: Fields::new(),
            notes: String::new(),
            provenance,
            page_id: None,
            job_id: None,
            admiralty: admiralty.and_then(|code| AdmiraltyRating::parse(code).ok()),
        }
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        provenance: Provenance,
        source_ids: Vec<Uuid>,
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
            kind: EntityKind::Domain,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance,
            fields,
            source_ids,
            created_at,
            updated_at: created_at,
        }
    }

    fn seeded_case() -> InvestigationData {
        let mut data = empty_case(1, "dossier-360", Marking::TlpGreen);
        let dns = source(
            &data,
            10,
            "dns",
            Provenance::Collected,
            Some("B2"),
            stamp(1),
        );
        let rdap = source(
            &data,
            11,
            "rdap",
            Provenance::Collected,
            Some("A1"),
            stamp(1),
        );
        let mut focus = entity(
            &data,
            1,
            "clear.example",
            Provenance::Collected,
            vec![dns.id, rdap.id],
            None,
            stamp(1),
        );
        focus.fields.push("external_id", "ext-clear");
        focus.fields.push("tags", "infra,prod");
        let neighbor = entity(
            &data,
            2,
            "192.0.2.10",
            Provenance::Collected,
            vec![dns.id],
            None,
            stamp(1),
        );
        let mut red = entity(
            &data,
            3,
            "secret-red.example",
            Provenance::Collected,
            vec![dns.id],
            Some("tlp:red"),
            stamp(1),
        );
        red.fields.push("external_id", "ext-red");
        data.relationships.push(Relationship {
            id: Uuid::from_u128(300),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: focus.id,
            to_id: neighbor.id,
            kind: "resolves_to".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: vec![dns.id],
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        });
        data.relationships.push(Relationship {
            id: Uuid::from_u128(301),
            investigation_id: data.investigation.id,
            seq: 2,
            from_id: focus.id,
            to_id: red.id,
            kind: "alias_of".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: vec![dns.id],
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(400),
            investigation_id: data.investigation.id,
            entity_id: focus.id,
            key: "owner".into(),
            value: "Example Corp".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: Some(dns.id),
            asserted_by: "dns".into(),
            asserted_at: stamp(1),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(401),
            investigation_id: data.investigation.id,
            entity_id: focus.id,
            key: "owner".into(),
            value: "Other Org".into(),
            provenance: Provenance::External,
            confidence: Confidence::Medium,
            source_id: Some(rdap.id),
            asserted_by: "rdap".into(),
            asserted_at: stamp(2),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: AdmiraltyRating::parse("A1").ok(),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(402),
            investigation_id: data.investigation.id,
            entity_id: focus.id,
            key: "owner".into(),
            value: "Legacy Org".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Low,
            source_id: None,
            asserted_by: "analyst".into(),
            asserted_at: stamp(0),
            superseded_at: Some(stamp(1)),
            superseded_by: Some(Uuid::from_u128(400)),
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(500),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "clear.example is attacker infrastructure".into(),
            statement: "focus host".into(),
            status: HypothesisStatus::Open,
            marking: Marking::Unmarked,
            provenance: Provenance::Analyst,
            created_at: stamp(1),
            updated_at: stamp(1),
        });
        data.hypothesis_evidence
            .push(crate::model::HypothesisEvidence {
                id: Uuid::from_u128(501),
                investigation_id: data.investigation.id,
                hypothesis_id: Uuid::from_u128(500),
                evidence_kind: EvidenceKind::Entity,
                evidence_id: focus.id,
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::Medium,
                rationale: String::new(),
                provenance: Provenance::Analyst,
                created_at: stamp(1),
            });
        data.alerts.push(Alert {
            id: Uuid::from_u128(600),
            investigation_id: data.investigation.id,
            rule_id: Uuid::from_u128(601),
            rule_name: "watch-clear".into(),
            severity: WatchSeverity::High,
            status: AlertStatus::Open,
            provenance: Provenance::Analytical,
            fingerprint: "fp".into(),
            title: "Watch hit".into(),
            summary: "clear.example matched".into(),
            matched_entity_ids: vec![focus.id],
            created_at: stamp(1),
            updated_at: stamp(1),
            triaged_at: None,
            triage_note: None,
        });
        data.sources.extend([dns, rdap]);
        data.entities.extend([focus, neighbor, red]);
        data
    }

    fn options_for(entity_id: Uuid) -> Dossier360Options {
        Dossier360Options {
            entity_id,
            marking_ceiling: None,
            as_of: None,
            known_at: None,
        }
    }

    #[test]
    fn dossier_is_deterministic_and_detects_property_conflicts() {
        let data = seeded_case();
        let entity_id = Uuid::from_u128(101);
        let first = build_dossier_360(&data, &[], &[], &options_for(entity_id)).expect("dossier");
        let second = build_dossier_360(&data, &[], &[], &options_for(entity_id)).expect("dossier");
        assert_eq!(first, second);
        assert_eq!(first.identity.reliability_posture, "corroborated");
        assert_eq!(first.identity.nato_best_grade.as_deref(), Some("A1"));
        assert_eq!(first.identity.out_degree, 2);
        assert!(
            first
                .properties
                .iter()
                .any(|group| group.key == "owner" && group.has_conflict)
        );
        assert!(
            first
                .properties
                .iter()
                .any(|group| group.key == "owner" && !group.historical.is_empty())
        );
        assert_eq!(first.citation.token, format!("[[entity:{entity_id}]]"));
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
    }

    #[test]
    fn above_ceiling_entity_returns_not_found_without_leaking() {
        let data = seeded_case();
        let red_id = Uuid::from_u128(103);
        let error = build_dossier_360(
            &data,
            &[],
            &[],
            &Dossier360Options {
                entity_id: red_id,
                marking_ceiling: Some(Marking::TlpGreen),
                as_of: None,
                known_at: None,
            },
        )
        .expect_err("hidden");
        assert!(error.is_not_found());
        let visible = build_dossier_360(
            &data,
            &[],
            &[],
            &Dossier360Options {
                entity_id: Uuid::from_u128(101),
                marking_ceiling: Some(Marking::TlpGreen),
                as_of: None,
                known_at: None,
            },
        )
        .expect("visible");
        let json = dossier_360_json_for_leak_check(&visible);
        assert!(!json.contains("secret-red.example"));
        assert!(!json.contains(&red_id.to_string()));
        assert!(
            visible
                .relationships
                .iter()
                .all(|group| group.links.iter().all(|link| link.neighbor.id != red_id))
        );
    }

    #[test]
    fn bi_temporal_projection_hides_later_entities() {
        let mut data = seeded_case();
        data.entities.push(entity(
            &data,
            4,
            "later.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(50),
        ));
        let missing = build_dossier_360(
            &data,
            &[],
            &[],
            &Dossier360Options {
                entity_id: Uuid::from_u128(104),
                marking_ceiling: None,
                as_of: Some(stamp(10)),
                known_at: Some(stamp(10)),
            },
        )
        .expect_err("not yet known");
        assert!(missing.is_not_found());
        let known_without_as_of = build_dossier_360(
            &data,
            &[],
            &[],
            &Dossier360Options {
                entity_id: Uuid::from_u128(101),
                marking_ceiling: None,
                as_of: None,
                known_at: Some(stamp(10)),
            },
        )
        .expect_err("known_at");
        assert!(!known_without_as_of.is_not_found());
    }

    #[test]
    fn cross_case_omits_above_ceiling_investigations() {
        let data = seeded_case();
        let mut other = empty_case(2, "other-clear", Marking::TlpGreen);
        let mut match_entity = entity(
            &other,
            1,
            "clear.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(1),
        );
        match_entity.id = Uuid::from_u128(201);
        match_entity.investigation_id = other.investigation.id;
        other.entities.push(match_entity);
        let mut secret = empty_case(3, "secret-case", Marking::TlpRed);
        let mut secret_entity = entity(
            &secret,
            1,
            "clear.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(1),
        );
        secret_entity.id = Uuid::from_u128(301);
        secret_entity.investigation_id = secret.investigation.id;
        secret.entities.push(secret_entity);
        let view = build_dossier_360(
            &data,
            &[other, secret],
            &[],
            &Dossier360Options {
                entity_id: Uuid::from_u128(101),
                marking_ceiling: Some(Marking::TlpGreen),
                as_of: None,
                known_at: None,
            },
        )
        .expect("dossier");
        assert_eq!(view.cross_case.len(), 1);
        assert_eq!(view.cross_case[0].investigation_name, "other-clear");
        let json = dossier_360_json_for_leak_check(&view);
        assert!(!json.contains("secret-case"));
        assert!(!json.contains(&Uuid::from_u128(3).to_string()));
    }

    #[test]
    fn merge_lineage_is_redacted_to_ceiling() {
        let data = seeded_case();
        let kept = data.entities[0].clone();
        let absorbed = data.entities[2].clone();
        let merge = EntityMergeRecord {
            id: Uuid::from_u128(700),
            investigation_id: data.investigation.id,
            kept_entity_id: kept.id,
            absorbed_entity_id: absorbed.id,
            absorbed_entity: AbsorbedEntitySnapshot::from_entity(&absorbed),
            repointed_state: RepointedMergeState {
                resolution_id: Uuid::from_u128(701),
                property_writes: Vec::new(),
                source_writes: Vec::new(),
                reparented_assertions: Vec::new(),
                aliases_added: vec!["secret-red.example".into()],
                repointed_relationships: Vec::new(),
            },
            reason: "same host".into(),
            merged_by: "analyst".into(),
            merged_at: stamp(3),
            unmerged_at: None,
            unmerged_by: None,
            unmerge_reason: None,
        };
        let open = build_dossier_360(
            &data,
            &[],
            std::slice::from_ref(&merge),
            &options_for(kept.id),
        )
        .expect("open");
        assert_eq!(open.merges.len(), 1);
        assert_eq!(open.merges[0].status, EntityMergeStatus::Active.as_str());
        let redacted = build_dossier_360(
            &data,
            &[],
            &[merge],
            &Dossier360Options {
                entity_id: kept.id,
                marking_ceiling: Some(Marking::TlpGreen),
                as_of: None,
                known_at: None,
            },
        )
        .expect("redacted");
        assert!(redacted.merges.is_empty());
        let json = dossier_360_json_for_leak_check(&redacted);
        assert!(!json.contains("secret-red.example"));
    }

    #[test]
    fn absorbed_entity_resolves_to_visible_canonical_dossier() {
        let mut data = seeded_case();
        let canonical_id = Uuid::from_u128(101);
        let absorbed_id = Uuid::from_u128(102);
        data.resolutions.push(Resolution {
            id: Uuid::from_u128(800),
            investigation_id: data.investigation.id,
            seq: 1,
            canonical_id,
            constituent_ids: vec![canonical_id, absorbed_id],
            status: ResolutionStatus::Active,
            reason: "same host".into(),
            created_by: "analyst".into(),
            created_at: stamp(2),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        let view =
            build_dossier_360(&data, &[], &[], &options_for(absorbed_id)).expect("canonical");
        assert_eq!(view.identity.id, canonical_id);
        assert_eq!(view.citation.token, format!("[[entity:{canonical_id}]]"));
        assert!(
            view.visible_entities
                .iter()
                .all(|entity| entity.id != absorbed_id)
        );
        let missing = build_dossier_360(&data, &[], &[], &options_for(Uuid::from_u128(999)))
            .expect_err("missing");
        assert!(missing.is_not_found());
    }
}
