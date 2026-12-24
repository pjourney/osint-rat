//! Executive Intelligence Briefing & Dossier Studio engine.
//!
//! Pure builders over existing ACH, Admiralty corroboration, centrality, redaction,
//! schema conformance, and audit-chain verification. No SQLite. No network. No shell.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::admiralty::{
    AdmiraltyRating, CorroborationReport, CorroborationStatus, InfoCredibility, SourceReliability,
    analyze_corroboration,
};
use super::assertion::{PropertyConflict, detect_property_conflicts};
use super::audit::{AUDIT_CHAIN_GENESIS, verify_audit_chain};
use super::common::{Confidence, Provenance, Timestamp};
use super::custody_studio::sanitize_filename_slug;
use super::graph_intel::{CentralitySort, EntityCentrality, PageRankParams, centrality_report};
use super::hypothesis::{AchEvidenceRow, AchHypothesisRow, AchMatrix, ach_matrix};
use super::marking::Marking;
use super::redaction::marking_from_fields;
use super::schema::{
    SchemaConformanceReport, SchemaValidationOptions, build_schema_conformance_report,
    validate_investigation_schema,
};
use super::workspace::InvestigationData;

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Default timeline event cap when the request omits `max_timeline_events`.
pub const DEFAULT_DOSSIER_TIMELINE_EVENTS: usize = 50;
/// Hard upper bound for timeline events in a briefing.
pub const MAX_DOSSIER_TIMELINE_EVENTS: usize = 500;
/// Top central entities surfaced in the executive summary.
pub const DEFAULT_DOSSIER_TOP_CENTRAL: usize = 8;

/// Ordered briefing sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DossierSection {
    ExecutiveSummary,
    KeyEntities,
    CompetingHypotheses,
    CorroborationAndConflicts,
    Timeline,
    CustodyAttestation,
}

impl DossierSection {
    pub const ALL: [DossierSection; 6] = [
        DossierSection::ExecutiveSummary,
        DossierSection::KeyEntities,
        DossierSection::CompetingHypotheses,
        DossierSection::CorroborationAndConflicts,
        DossierSection::Timeline,
        DossierSection::CustodyAttestation,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExecutiveSummary => "executive_summary",
            Self::KeyEntities => "key_entities",
            Self::CompetingHypotheses => "competing_hypotheses",
            Self::CorroborationAndConflicts => "corroboration_and_conflicts",
            Self::Timeline => "timeline",
            Self::CustodyAttestation => "custody_attestation",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ExecutiveSummary => "Executive Summary",
            Self::KeyEntities => "Key Entities",
            Self::CompetingHypotheses => "Competing Hypotheses",
            Self::CorroborationAndConflicts => "Corroboration & Conflicts",
            Self::Timeline => "Timeline",
            Self::CustodyAttestation => "Custody Attestation",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "executive_summary" | "summary" | "exec" => Ok(Self::ExecutiveSummary),
            "key_entities" | "entities" => Ok(Self::KeyEntities),
            "competing_hypotheses" | "ach" | "hypotheses" => Ok(Self::CompetingHypotheses),
            "corroboration_and_conflicts" | "corroboration" | "conflicts" | "admiralty" => {
                Ok(Self::CorroborationAndConflicts)
            }
            "timeline" | "events" => Ok(Self::Timeline),
            "custody_attestation" | "custody" | "attestation" => Ok(Self::CustodyAttestation),
            other => Err(format!(
                "unknown dossier section {other:?}; use executive_summary, key_entities, competing_hypotheses, corroboration_and_conflicts, timeline, or custody_attestation"
            )),
        }
    }
}

/// Rendered briefing format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DossierFormat {
    Markdown,
    Html,
}

impl DossierFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "markdown" | "md" => Ok(Self::Markdown),
            "html" | "htm" => Ok(Self::Html),
            other => Err(format!(
                "unknown dossier format {other:?}; use markdown or html"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Markdown => "text/markdown; charset=utf-8",
            Self::Html => "text/html; charset=utf-8",
        }
    }

    pub fn filename_extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
        }
    }
}

/// Typed request for preview / export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub sections: Vec<DossierSection>,
    #[serde(default)]
    pub focus_entity_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_timeline_events: Option<usize>,
}

impl Default for DossierRequest {
    fn default() -> Self {
        Self {
            ceiling: None,
            title: None,
            sections: DossierSection::ALL.to_vec(),
            focus_entity_ids: Vec::new(),
            max_timeline_events: None,
        }
    }
}

impl DossierRequest {
    /// Normalizes sections (canonical order, dedupe) and timeline cap.
    pub fn normalized(self) -> Result<Self, String> {
        let sections = if self.sections.is_empty() {
            DossierSection::ALL.to_vec()
        } else {
            let mut seen = HashSet::new();
            let mut ordered = Vec::new();
            for section in DossierSection::ALL {
                if self.sections.contains(&section) && seen.insert(section) {
                    ordered.push(section);
                }
            }
            for section in &self.sections {
                if !DossierSection::ALL.contains(section) {
                    return Err(format!("unknown dossier section {:?}", section.as_str()));
                }
            }
            if ordered.is_empty() {
                return Err("at least one dossier section is required".into());
            }
            ordered
        };
        let max_timeline_events = match self.max_timeline_events {
            None => None,
            Some(0) => {
                return Err(format!(
                    "max_timeline_events must be between 1 and {MAX_DOSSIER_TIMELINE_EVENTS}"
                ));
            }
            Some(value) if value > MAX_DOSSIER_TIMELINE_EVENTS => {
                return Err(format!(
                    "max_timeline_events must be between 1 and {MAX_DOSSIER_TIMELINE_EVENTS}"
                ));
            }
            Some(value) => Some(value),
        };
        let title = self
            .title
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let mut focus = self.focus_entity_ids;
        focus.sort_unstable();
        focus.dedup();
        Ok(Self {
            ceiling: self.ceiling,
            title,
            sections,
            focus_entity_ids: focus,
            max_timeline_events,
        })
    }
}

/// Central entity chip for the executive summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DossierCentralEntity {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub degree: usize,
    pub pagerank: f64,
}

/// Schema status embedded in the executive summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DossierSchemaStatus {
    pub configured: bool,
    pub conformance_pct: f64,
    pub violation_count: u64,
    pub total_checked: u64,
}

/// Executive summary section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DossierExecutiveSummary {
    pub total_entities: u64,
    pub total_relationships: u64,
    pub total_evidence: u64,
    pub total_findings: u64,
    pub total_hypotheses: u64,
    pub top_central_entities: Vec<DossierCentralEntity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_status: Option<DossierSchemaStatus>,
    pub custody_chain_valid: bool,
    pub custody_head_hash: String,
}

/// One entity row in the key-entities roster.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DossierEntityRow {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub provenance: Provenance,
    pub marking: Marking,
    pub confidence: Confidence,
    pub degree: usize,
    pub corroborated_count: u64,
}

/// ACH section (reuses matrix rows).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierAchSection {
    pub hypotheses: Vec<AchHypothesisRow>,
    pub diagnostic_evidence: Vec<AchEvidenceRow>,
}

/// One Admiralty grade bucket (A1–F6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmiraltyBucket {
    pub grade: String,
    pub count: u64,
}

/// Property conflict summary for the briefing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierPropertyConflict {
    pub entity_id: Uuid,
    pub entity_name: String,
    pub key: String,
    pub distinct_values: u64,
    pub assertion_count: u64,
}

/// Corroboration + conflicts section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierCorroborationSection {
    pub corroborated: u64,
    pub single_origin_echo: u64,
    pub uncorroborated: u64,
    pub circular_warning_count: u64,
    pub admiralty_distribution: Vec<AdmiraltyBucket>,
    pub open_conflicts: Vec<DossierPropertyConflict>,
}

/// One chronological timeline event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierTimelineEvent {
    pub occurred_at: Timestamp,
    pub kind: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<Uuid>,
    pub marking: Marking,
}

/// Custody attestation footer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierCustodyAttestation {
    pub audit_entry_count: usize,
    pub chain_valid: bool,
    pub genesis_hash: String,
    pub head_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dossier_sha256: Option<String>,
}

/// Full structured intelligence dossier view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntelligenceDossierView {
    pub investigation_id: Uuid,
    pub case_name: String,
    pub title: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<Marking>,
    pub generated_at: Timestamp,
    pub redacted_entity_count: u64,
    pub redacted_evidence_count: u64,
    pub redacted_relationship_count: u64,
    pub sections: Vec<DossierSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_summary: Option<DossierExecutiveSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_entities: Option<Vec<DossierEntityRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub competing_hypotheses: Option<DossierAchSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corroboration_and_conflicts: Option<DossierCorroborationSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Vec<DossierTimelineEvent>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custody_attestation: Option<DossierCustodyAttestation>,
}

/// Exported briefing payload with custody digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierExportView {
    pub investigation_id: Uuid,
    pub format: String,
    pub filename: String,
    pub content_type: String,
    pub payload_sha256: String,
    pub byte_length: u64,
    pub payload: String,
    pub audit_entry_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<Marking>,
}

/// Outcome of composing a dossier against a marking ceiling.
#[derive(Clone, Debug, PartialEq)]
pub enum DossierComposeResult {
    Ok(Box<IntelligenceDossierView>),
    CaseExceedsCeiling {
        investigation_id: Uuid,
        case_marking: Marking,
        ceiling: Marking,
        reason: String,
    },
}

/// True when the investigation marking itself exceeds the briefing ceiling.
pub fn case_exceeds_dossier_ceiling(data: &InvestigationData, ceiling: Marking) -> bool {
    data.investigation.marking.exceeds(ceiling)
}

/// Builds a structured intelligence dossier, redacting before every section when a ceiling is set.
pub fn build_intelligence_dossier(
    raw: &InvestigationData,
    request: DossierRequest,
) -> Result<DossierComposeResult, String> {
    let request = request.normalized()?;
    if let Some(ceiling) = request.ceiling
        && case_exceeds_dossier_ceiling(raw, ceiling)
    {
        return Ok(DossierComposeResult::CaseExceedsCeiling {
            investigation_id: raw.investigation.id,
            case_marking: raw.investigation.marking,
            ceiling,
            reason: format!(
                "case marking {} exceeds dossier ceiling {}",
                raw.investigation.marking.label(),
                ceiling.label()
            ),
        });
    }
    let before_entities = raw.entities.len() as u64;
    let before_evidence = raw.sources.len() as u64;
    let before_relationships = raw.relationships.len() as u64;
    let working = match request.ceiling {
        Some(ceiling) => super::redaction::redact_investigation(raw, ceiling).0,
        None => raw.clone(),
    };
    let redacted = (
        before_entities.saturating_sub(working.entities.len() as u64),
        before_evidence.saturating_sub(working.sources.len() as u64),
        before_relationships.saturating_sub(working.relationships.len() as u64),
    );
    Ok(DossierComposeResult::Ok(Box::new(compose_sections(
        &working, &request, redacted,
    ))))
}

fn compose_sections(
    data: &InvestigationData,
    request: &DossierRequest,
    redacted: (u64, u64, u64),
) -> IntelligenceDossierView {
    let (redacted_entity_count, redacted_evidence_count, redacted_relationship_count) = redacted;
    let effective_marking = match request.ceiling {
        Some(ceiling) => data.investigation.marking.restrict(ceiling),
        None => data.investigation.marking,
    };
    let generated_at = dossier_generated_at(data);
    let title = request.title.clone().unwrap_or_else(|| {
        format!(
            "{} — Executive Intelligence Briefing",
            data.investigation.name
        )
    });
    let mut view = IntelligenceDossierView {
        investigation_id: data.investigation.id,
        case_name: data.investigation.name.clone(),
        title,
        effective_marking,
        ceiling: request.ceiling,
        generated_at,
        redacted_entity_count,
        redacted_evidence_count,
        redacted_relationship_count,
        sections: request.sections.clone(),
        executive_summary: None,
        key_entities: None,
        competing_hypotheses: None,
        corroboration_and_conflicts: None,
        timeline: None,
        custody_attestation: None,
    };
    for section in &request.sections {
        match section {
            DossierSection::ExecutiveSummary => {
                view.executive_summary = Some(build_executive_summary(data));
            }
            DossierSection::KeyEntities => {
                view.key_entities = Some(build_key_entities(data, &request.focus_entity_ids));
            }
            DossierSection::CompetingHypotheses => {
                view.competing_hypotheses = Some(build_ach_section(data));
            }
            DossierSection::CorroborationAndConflicts => {
                view.corroboration_and_conflicts = Some(build_corroboration_section(data));
            }
            DossierSection::Timeline => {
                let cap = request
                    .max_timeline_events
                    .unwrap_or(DEFAULT_DOSSIER_TIMELINE_EVENTS);
                view.timeline = Some(build_timeline(data, &request.focus_entity_ids, cap));
            }
            DossierSection::CustodyAttestation => {
                view.custody_attestation = Some(build_custody_attestation(data, None));
            }
        }
    }
    view
}

fn dossier_generated_at(data: &InvestigationData) -> Timestamp {
    let mut latest = data.investigation.updated_at;
    if let Some(entry) = data.audit.last()
        && entry.occurred_at > latest
    {
        latest = entry.occurred_at;
    }
    latest
}

fn build_executive_summary(data: &InvestigationData) -> DossierExecutiveSummary {
    let chain = verify_audit_chain(&data.audit);
    let top_central_entities = match centrality_report(
        data,
        PageRankParams::default(),
        CentralitySort::PageRank,
        Some(DEFAULT_DOSSIER_TOP_CENTRAL),
    ) {
        Ok(report) => report
            .entities
            .into_iter()
            .map(|row: EntityCentrality| {
                let name = data
                    .entities
                    .iter()
                    .find(|entity| entity.id == row.entity_id)
                    .map(|entity| entity.display_name().to_string())
                    .unwrap_or_else(|| row.value.clone());
                DossierCentralEntity {
                    id: row.entity_id,
                    name,
                    kind: row.kind,
                    degree: row.degree,
                    pagerank: row.pagerank,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    let schema_status = data.ontology_schema.as_ref().map(|schema| {
        let report =
            validate_investigation_schema(data, schema, &SchemaValidationOptions::default());
        let conformance: SchemaConformanceReport = build_schema_conformance_report(data, &report);
        DossierSchemaStatus {
            configured: true,
            conformance_pct: conformance.conformance_pct,
            violation_count: conformance.violation_count,
            total_checked: conformance.total_checked,
        }
    });
    DossierExecutiveSummary {
        total_entities: data.entities.len() as u64,
        total_relationships: data.relationships.len() as u64,
        total_evidence: data.sources.len() as u64,
        total_findings: data.findings.len() as u64,
        total_hypotheses: data.hypotheses.len() as u64,
        top_central_entities,
        schema_status,
        custody_chain_valid: chain.valid,
        custody_head_hash: chain.head_hash,
    }
}

fn build_key_entities(data: &InvestigationData, focus: &[Uuid]) -> Vec<DossierEntityRow> {
    let degrees = entity_degrees(data);
    let corroborated = entity_corroborated_counts(data);
    let confidence_by_entity = entity_confidence_map(data);
    let focus_set: HashSet<Uuid> = focus.iter().copied().collect();
    let mut rows: Vec<DossierEntityRow> = data
        .entities
        .iter()
        .filter(|entity| focus_set.is_empty() || focus_set.contains(&entity.id))
        .map(|entity| {
            let marking = data.investigation.marking.restrict(entity.marking());
            DossierEntityRow {
                id: entity.id,
                name: entity.display_name().to_string(),
                kind: entity.kind.as_str().to_string(),
                provenance: entity.provenance,
                marking,
                confidence: confidence_by_entity
                    .get(&entity.id)
                    .copied()
                    .unwrap_or(Confidence::Unknown),
                degree: degrees.get(&entity.id).copied().unwrap_or(0),
                corroborated_count: corroborated.get(&entity.id).copied().unwrap_or(0),
            }
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .degree
            .cmp(&left.degree)
            .then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    rows
}

fn entity_degrees(data: &InvestigationData) -> HashMap<Uuid, usize> {
    let mut degrees: HashMap<Uuid, usize> = HashMap::new();
    for relationship in &data.relationships {
        *degrees.entry(relationship.from_id).or_insert(0) += 1;
        *degrees.entry(relationship.to_id).or_insert(0) += 1;
    }
    degrees
}

fn entity_corroborated_counts(data: &InvestigationData) -> HashMap<Uuid, u64> {
    let report = analyze_corroboration(data);
    let mut counts: HashMap<Uuid, u64> = HashMap::new();
    for claim in report.claims {
        if claim.status == CorroborationStatus::Corroborated
            && let Some(entity_id) = claim.entity_id
        {
            *counts.entry(entity_id).or_insert(0) += 1;
        }
    }
    counts
}

fn entity_confidence_map(data: &InvestigationData) -> HashMap<Uuid, Confidence> {
    let mut map: HashMap<Uuid, Confidence> = HashMap::new();
    for assertion in &data.property_assertions {
        if !assertion.is_active() {
            continue;
        }
        let entry = map
            .entry(assertion.entity_id)
            .or_insert(Confidence::Unknown);
        if assertion.confidence > *entry {
            *entry = assertion.confidence;
        }
    }
    map
}

fn build_ach_section(data: &InvestigationData) -> DossierAchSection {
    let matrix: AchMatrix = ach_matrix(&data.hypotheses, &data.hypothesis_evidence);
    let diagnostic_evidence: Vec<AchEvidenceRow> = matrix
        .evidence
        .into_iter()
        .filter(|row| row.diagnostic)
        .collect();
    DossierAchSection {
        hypotheses: matrix.hypotheses,
        diagnostic_evidence,
    }
}

fn build_corroboration_section(data: &InvestigationData) -> DossierCorroborationSection {
    let report: CorroborationReport = analyze_corroboration(data);
    let admiralty_distribution = admiralty_distribution(data);
    let entity_ids: Vec<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    let conflicts: Vec<PropertyConflict> =
        detect_property_conflicts(&data.property_assertions, &entity_ids);
    let name_by_id: HashMap<Uuid, String> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity.display_name().to_string()))
        .collect();
    let mut open_conflicts: Vec<DossierPropertyConflict> = conflicts
        .into_iter()
        .map(|conflict| {
            let entity_id = conflict
                .assertions
                .first()
                .map(|item| item.entity_id)
                .unwrap_or(Uuid::nil());
            let mut values: BTreeSet<String> = BTreeSet::new();
            for assertion in &conflict.assertions {
                values.insert(assertion.value.clone());
            }
            DossierPropertyConflict {
                entity_id,
                entity_name: name_by_id
                    .get(&entity_id)
                    .cloned()
                    .unwrap_or_else(|| entity_id.to_string()),
                key: conflict.key,
                distinct_values: values.len() as u64,
                assertion_count: conflict.assertions.len() as u64,
            }
        })
        .collect();
    open_conflicts.sort_by(|left, right| {
        left.entity_name
            .to_ascii_lowercase()
            .cmp(&right.entity_name.to_ascii_lowercase())
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });
    DossierCorroborationSection {
        corroborated: report.corroborated,
        single_origin_echo: report.single_origin_echo,
        uncorroborated: report.uncorroborated,
        circular_warning_count: report.circular_warning_count,
        admiralty_distribution,
        open_conflicts,
    }
}

fn admiralty_distribution(data: &InvestigationData) -> Vec<AdmiraltyBucket> {
    let mut counts: BTreeMap<&'static str, u64> = BTreeMap::new();
    for reliability in [
        SourceReliability::A,
        SourceReliability::B,
        SourceReliability::C,
        SourceReliability::D,
        SourceReliability::E,
        SourceReliability::F,
    ] {
        for credibility in [
            InfoCredibility::One,
            InfoCredibility::Two,
            InfoCredibility::Three,
            InfoCredibility::Four,
            InfoCredibility::Five,
            InfoCredibility::Six,
        ] {
            counts.insert(AdmiraltyRating::new(reliability, credibility).as_str(), 0);
        }
    }
    for source in &data.sources {
        if let Some(grade) = source.admiralty {
            *counts.entry(grade.as_str()).or_insert(0) += 1;
        }
    }
    for finding in &data.findings {
        if let Some(grade) = finding.admiralty {
            *counts.entry(grade.as_str()).or_insert(0) += 1;
        }
    }
    for assertion in &data.property_assertions {
        if !assertion.is_active() {
            continue;
        }
        if let Some(grade) = assertion.admiralty {
            *counts.entry(grade.as_str()).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(grade, count)| AdmiraltyBucket {
            grade: grade.to_string(),
            count,
        })
        .collect()
}

fn build_timeline(
    data: &InvestigationData,
    focus: &[Uuid],
    cap: usize,
) -> Vec<DossierTimelineEvent> {
    let focus_set: HashSet<Uuid> = focus.iter().copied().collect();
    let case = data.investigation.marking;
    let mut events: Vec<DossierTimelineEvent> = Vec::new();
    for entity in &data.entities {
        if !focus_set.is_empty() && !focus_set.contains(&entity.id) {
            continue;
        }
        events.push(DossierTimelineEvent {
            occurred_at: entity.created_at,
            kind: "entity".into(),
            summary: format!(
                "Entity {} ({}) observed",
                entity.display_name(),
                entity.kind.as_str()
            ),
            subject_id: Some(entity.id),
            marking: case.restrict(entity.marking()),
        });
    }
    for relationship in &data.relationships {
        if !focus_set.is_empty()
            && !focus_set.contains(&relationship.from_id)
            && !focus_set.contains(&relationship.to_id)
        {
            continue;
        }
        let stamp = relationship.valid_from.unwrap_or(relationship.created_at);
        events.push(DossierTimelineEvent {
            occurred_at: stamp,
            kind: "relationship".into(),
            summary: format!("Relationship {} recorded", relationship.kind),
            subject_id: Some(relationship.id),
            marking: dossier_relationship_marking(data, relationship),
        });
    }
    for finding in &data.findings {
        events.push(DossierTimelineEvent {
            occurred_at: finding.created_at,
            kind: "finding".into(),
            summary: format!("Finding: {}", finding.title),
            subject_id: Some(finding.id),
            marking: case.restrict(finding.marking),
        });
    }
    for source in &data.sources {
        events.push(DossierTimelineEvent {
            occurred_at: source.retrieved_at,
            kind: "evidence".into(),
            summary: format!("Evidence: {}", source.title),
            subject_id: Some(source.id),
            marking: case.restrict(marking_from_fields(&source.fields)),
        });
    }
    for event in &data.events {
        let involves_focus = focus_set.is_empty()
            || event
                .entity_ids
                .iter()
                .any(|entity_id| focus_set.contains(entity_id));
        if !involves_focus {
            continue;
        }
        events.push(DossierTimelineEvent {
            occurred_at: event.started_at,
            kind: "event".into(),
            summary: event.title.clone(),
            subject_id: Some(event.id),
            marking: case.restrict(marking_from_fields(&event.fields)),
        });
    }
    events.sort_by(|left, right| {
        left.occurred_at
            .cmp(&right.occurred_at)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.summary.cmp(&right.summary))
            .then_with(|| left.subject_id.cmp(&right.subject_id))
    });
    if events.len() > cap {
        events.truncate(cap);
    }
    events
}

fn dossier_relationship_marking(
    data: &InvestigationData,
    relationship: &super::relationship::Relationship,
) -> Marking {
    let case = data.investigation.marking;
    let mut marking = case;
    if let Some(from) = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.from_id)
    {
        marking = marking.restrict(from.marking());
    }
    if let Some(to) = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.to_id)
    {
        marking = marking.restrict(to.marking());
    }
    marking
}

fn build_custody_attestation(
    data: &InvestigationData,
    dossier_sha256: Option<String>,
) -> DossierCustodyAttestation {
    let chain = verify_audit_chain(&data.audit);
    DossierCustodyAttestation {
        audit_entry_count: chain.entry_count,
        chain_valid: chain.valid,
        genesis_hash: AUDIT_CHAIN_GENESIS.to_string(),
        head_hash: chain.head_hash,
        dossier_sha256,
    }
}

/// SHA-256 hex digest of UTF-8 payload bytes.
pub fn dossier_payload_sha256_hex(payload: &str) -> String {
    hex::encode(Sha256::digest(payload.as_bytes()))
}

/// Builds a safe briefing download filename.
pub fn dossier_filename(
    case_name: &str,
    format: DossierFormat,
    ceiling: Option<Marking>,
) -> String {
    let case_slug = sanitize_filename_slug(case_name);
    let ceiling_slug = ceiling
        .map(|marking| marking.as_str().replace([':', '+'], "-"))
        .unwrap_or_else(|| "full".into());
    format!(
        "os-int-briefing-{case_slug}-{ceiling_slug}.{}",
        format.filename_extension()
    )
}

/// Renders the structured view to Markdown (deterministic).
pub fn render_dossier_markdown(view: &IntelligenceDossierView) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", view.title));
    out.push_str(&format!(
        "**Case:** {}  \n**Effective marking:** {}  \n**Generated:** {}  \n",
        view.case_name,
        view.effective_marking.label(),
        view.generated_at.to_rfc3339()
    ));
    if let Some(ceiling) = view.ceiling {
        out.push_str(&format!("**Ceiling:** {}  \n", ceiling.label()));
    }
    out.push_str(&format!(
        "**Redacted:** {} entities · {} evidence · {} relationships\n\n",
        view.redacted_entity_count, view.redacted_evidence_count, view.redacted_relationship_count
    ));
    out.push_str(&format!(
        "> Classification banner: {}\n\n",
        view.effective_marking.label()
    ));
    if let Some(summary) = &view.executive_summary {
        out.push_str("## Executive Summary\n\n");
        out.push_str(&format!(
            "- Entities: {}\n- Relationships: {}\n- Evidence: {}\n- Findings: {}\n- Hypotheses: {}\n- Custody chain: {} (`{}`)\n",
            summary.total_entities,
            summary.total_relationships,
            summary.total_evidence,
            summary.total_findings,
            summary.total_hypotheses,
            if summary.custody_chain_valid {
                "VALID"
            } else {
                "BROKEN"
            },
            summary.custody_head_hash
        ));
        if let Some(schema) = &summary.schema_status {
            out.push_str(&format!(
                "- Schema conformance: {:.1}% ({} violations / {} checked)\n",
                schema.conformance_pct, schema.violation_count, schema.total_checked
            ));
        }
        if !summary.top_central_entities.is_empty() {
            out.push_str("\n### Top central entities\n\n");
            for entity in &summary.top_central_entities {
                out.push_str(&format!(
                    "- {} ({}) — degree {}, PageRank {:.4}\n",
                    entity.name, entity.kind, entity.degree, entity.pagerank
                ));
            }
        }
        out.push('\n');
    }
    if let Some(entities) = &view.key_entities {
        out.push_str("## Key Entities\n\n");
        out.push_str(
            "| Name | Kind | Provenance | Marking | Confidence | Degree | Corroborated |\n",
        );
        out.push_str("| --- | --- | --- | --- | --- | ---: | ---: |\n");
        for entity in entities {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} |\n",
                entity.name,
                entity.kind,
                entity.provenance.badge(),
                entity.marking.label(),
                entity.confidence.as_str(),
                entity.degree,
                entity.corroborated_count
            ));
        }
        out.push('\n');
    }
    if let Some(ach) = &view.competing_hypotheses {
        out.push_str("## Competing Hypotheses (ACH)\n\n");
        for hypothesis in &ach.hypotheses {
            out.push_str(&format!(
                "{}. **{}** — status `{}`; inconsistency {}; support {}; supports {}; refutes {}\n",
                hypothesis.rank,
                hypothesis.title,
                hypothesis.status.as_str(),
                hypothesis.inconsistency_score,
                hypothesis.support_score,
                hypothesis.supports_count,
                hypothesis.refutes_count
            ));
        }
        if !ach.diagnostic_evidence.is_empty() {
            out.push_str("\n### Diagnostic evidence\n\n");
            for evidence in &ach.diagnostic_evidence {
                out.push_str(&format!(
                    "- {} `{}` (diagnosticity {})\n",
                    evidence.evidence_kind.as_str(),
                    evidence.evidence_id,
                    evidence.diagnosticity_score
                ));
            }
        }
        out.push('\n');
    }
    if let Some(corr) = &view.corroboration_and_conflicts {
        out.push_str("## Corroboration & Conflicts\n\n");
        out.push_str(&format!(
            "- Corroborated claims: {}\n- Single-origin echo: {}\n- Uncorroborated: {}\n- Circular warnings: {}\n\n",
            corr.corroborated, corr.single_origin_echo, corr.uncorroborated, corr.circular_warning_count
        ));
        if !corr.admiralty_distribution.is_empty() {
            out.push_str("### Admiralty distribution\n\n");
            for bucket in &corr.admiralty_distribution {
                out.push_str(&format!("- {}: {}\n", bucket.grade, bucket.count));
            }
            out.push('\n');
        }
        if !corr.open_conflicts.is_empty() {
            out.push_str("### Open property conflicts\n\n");
            for conflict in &corr.open_conflicts {
                out.push_str(&format!(
                    "- {} · `{}` — {} values across {} assertions\n",
                    conflict.entity_name,
                    conflict.key,
                    conflict.distinct_values,
                    conflict.assertion_count
                ));
            }
            out.push('\n');
        }
    }
    if let Some(timeline) = &view.timeline {
        out.push_str("## Timeline\n\n");
        for event in timeline {
            out.push_str(&format!(
                "- `{}` · {} · {} ({})\n",
                event.occurred_at.to_rfc3339(),
                event.kind,
                event.summary,
                event.marking.label()
            ));
        }
        out.push('\n');
    }
    if let Some(custody) = &view.custody_attestation {
        out.push_str("## Custody Attestation\n\n");
        out.push_str(&format!(
            "- Audit entries: {}\n- Chain: {}\n- Genesis: `{}`\n- Head: `{}`\n",
            custody.audit_entry_count,
            if custody.chain_valid {
                "VALID"
            } else {
                "BROKEN"
            },
            custody.genesis_hash,
            custody.head_hash
        ));
        if let Some(digest) = &custody.dossier_sha256 {
            out.push_str(&format!("- Dossier SHA-256: `{digest}`\n"));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "---\n\nClassification footer: {}\n",
        view.effective_marking.label()
    ));
    out
}

/// Renders a self-contained, print-ready HTML briefing (no external URLs).
pub fn render_dossier_html(view: &IntelligenceDossierView) -> String {
    let mut out = String::new();
    let marking = escape_html(view.effective_marking.label());
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str(&format!(
        "<title>{}</title>\n<style>\n{INLINE_DOSSIER_CSS}\n</style>\n</head>\n<body>\n",
        escape_html(&view.title)
    ));
    out.push_str(&format!(
        "<div class=\"banner top\" role=\"banner\">CLASSIFICATION: {marking}</div>\n"
    ));
    out.push_str("<header class=\"briefing\">\n");
    out.push_str(&format!("<h1>{}</h1>\n", escape_html(&view.title)));
    out.push_str(&format!(
        "<p class=\"meta\"><span class=\"marking\">{}</span> · case {} · generated {}</p>\n",
        marking,
        escape_html(&view.case_name),
        escape_html(&view.generated_at.to_rfc3339())
    ));
    if let Some(ceiling) = view.ceiling {
        out.push_str(&format!(
            "<p class=\"meta\">Ceiling: {}</p>\n",
            escape_html(ceiling.label())
        ));
    }
    out.push_str(&format!(
        "<p class=\"meta\">Redacted: {} entities · {} evidence · {} relationships</p>\n",
        view.redacted_entity_count, view.redacted_evidence_count, view.redacted_relationship_count
    ));
    out.push_str("</header>\n");
    if let Some(summary) = &view.executive_summary {
        out.push_str("<section>\n<h2>Executive Summary</h2>\n<ul class=\"kpi\">\n");
        out.push_str(&format!(
            "<li>Entities: {}</li><li>Relationships: {}</li><li>Evidence: {}</li><li>Findings: {}</li><li>Hypotheses: {}</li>\n",
            summary.total_entities,
            summary.total_relationships,
            summary.total_evidence,
            summary.total_findings,
            summary.total_hypotheses
        ));
        out.push_str(&format!(
            "<li>Custody: {} (<code>{}</code>)</li>\n",
            if summary.custody_chain_valid {
                "VALID"
            } else {
                "BROKEN"
            },
            escape_html(&summary.custody_head_hash)
        ));
        out.push_str("</ul>\n");
        if let Some(schema) = &summary.schema_status {
            out.push_str(&format!(
                "<p>Schema conformance: {:.1}% ({} violations / {} checked)</p>\n",
                schema.conformance_pct, schema.violation_count, schema.total_checked
            ));
        }
        if !summary.top_central_entities.is_empty() {
            out.push_str("<h3>Top central entities</h3>\n<ol>\n");
            for entity in &summary.top_central_entities {
                out.push_str(&format!(
                    "<li>{} <span class=\"muted\">({})</span> — degree {}, PageRank {:.4}</li>\n",
                    escape_html(&entity.name),
                    escape_html(&entity.kind),
                    entity.degree,
                    entity.pagerank
                ));
            }
            out.push_str("</ol>\n");
        }
        out.push_str("</section>\n");
    }
    if let Some(entities) = &view.key_entities {
        out.push_str("<section>\n<h2>Key Entities</h2>\n<table>\n<thead><tr>");
        out.push_str(
            "<th>Name</th><th>Kind</th><th>Prov</th><th>Marking</th><th>Confidence</th><th>Degree</th><th>Corr.</th>",
        );
        out.push_str("</tr></thead>\n<tbody>\n");
        for entity in entities {
            out.push_str("<tr>");
            out.push_str(&format!("<td>{}</td>", escape_html(&entity.name)));
            out.push_str(&format!("<td>{}</td>", escape_html(&entity.kind)));
            out.push_str(&format!(
                "<td><span class=\"pill\">{}</span></td>",
                escape_html(entity.provenance.badge())
            ));
            out.push_str(&format!("<td>{}</td>", escape_html(entity.marking.label())));
            out.push_str(&format!(
                "<td><span class=\"pill\">{}</span></td>",
                escape_html(entity.confidence.as_str())
            ));
            out.push_str(&format!("<td>{}</td>", entity.degree));
            out.push_str(&format!("<td>{}</td>", entity.corroborated_count));
            out.push_str("</tr>\n");
        }
        out.push_str("</tbody></table>\n</section>\n");
    }
    if let Some(ach) = &view.competing_hypotheses {
        out.push_str("<section>\n<h2>Competing Hypotheses (ACH)</h2>\n<ol class=\"ach\">\n");
        for hypothesis in &ach.hypotheses {
            out.push_str(&format!(
                "<li><strong>{}</strong> — <code>{}</code>; inconsistency {}; support {}</li>\n",
                escape_html(&hypothesis.title),
                escape_html(hypothesis.status.as_str()),
                hypothesis.inconsistency_score,
                hypothesis.support_score
            ));
        }
        out.push_str("</ol>\n");
        if !ach.diagnostic_evidence.is_empty() {
            out.push_str("<h3>Diagnostic evidence</h3>\n<ul>\n");
            for evidence in &ach.diagnostic_evidence {
                out.push_str(&format!(
                    "<li>{} <code>{}</code> (diagnosticity {})</li>\n",
                    escape_html(evidence.evidence_kind.as_str()),
                    escape_html(&evidence.evidence_id.to_string()),
                    evidence.diagnosticity_score
                ));
            }
            out.push_str("</ul>\n");
        }
        out.push_str("</section>\n");
    }
    if let Some(corr) = &view.corroboration_and_conflicts {
        out.push_str("<section>\n<h2>Corroboration &amp; Conflicts</h2>\n<ul>\n");
        out.push_str(&format!(
            "<li>Corroborated: {}</li><li>Single-origin echo: {}</li><li>Uncorroborated: {}</li><li>Circular warnings: {}</li>\n",
            corr.corroborated, corr.single_origin_echo, corr.uncorroborated, corr.circular_warning_count
        ));
        out.push_str("</ul>\n");
        if !corr.admiralty_distribution.is_empty() {
            out.push_str("<h3>Admiralty distribution</h3>\n<ul>\n");
            for bucket in &corr.admiralty_distribution {
                out.push_str(&format!(
                    "<li><code>{}</code>: {}</li>\n",
                    escape_html(&bucket.grade),
                    bucket.count
                ));
            }
            out.push_str("</ul>\n");
        }
        if !corr.open_conflicts.is_empty() {
            out.push_str("<h3>Open property conflicts</h3>\n<ul>\n");
            for conflict in &corr.open_conflicts {
                out.push_str(&format!(
                    "<li>{} · <code>{}</code> — {} values / {} assertions</li>\n",
                    escape_html(&conflict.entity_name),
                    escape_html(&conflict.key),
                    conflict.distinct_values,
                    conflict.assertion_count
                ));
            }
            out.push_str("</ul>\n");
        }
        out.push_str("</section>\n");
    }
    if let Some(timeline) = &view.timeline {
        out.push_str("<section>\n<h2>Timeline</h2>\n<ol class=\"timeline\">\n");
        for event in timeline {
            out.push_str(&format!(
                "<li><time>{}</time> · <span class=\"kind\">{}</span> · {} <span class=\"muted\">({})</span></li>\n",
                escape_html(&event.occurred_at.to_rfc3339()),
                escape_html(&event.kind),
                escape_html(&event.summary),
                escape_html(event.marking.label())
            ));
        }
        out.push_str("</ol>\n</section>\n");
    }
    if let Some(custody) = &view.custody_attestation {
        out.push_str("<section class=\"custody\">\n<h2>Custody Attestation</h2>\n<ul>\n");
        out.push_str(&format!(
            "<li>Audit entries: {}</li><li>Chain: {}</li><li>Genesis: <code>{}</code></li><li>Head: <code>{}</code></li>\n",
            custody.audit_entry_count,
            if custody.chain_valid {
                "VALID"
            } else {
                "BROKEN"
            },
            escape_html(&custody.genesis_hash),
            escape_html(&custody.head_hash)
        ));
        if let Some(digest) = &custody.dossier_sha256 {
            out.push_str(&format!(
                "<li>Dossier SHA-256: <code>{}</code></li>\n",
                escape_html(digest)
            ));
        }
        out.push_str("</ul>\n</section>\n");
    }
    out.push_str(&format!(
        "<div class=\"banner bottom\" role=\"contentinfo\">CLASSIFICATION: {marking}</div>\n"
    ));
    out.push_str("</body>\n</html>\n");
    out
}

const INLINE_DOSSIER_CSS: &str = r#"
:root { color-scheme: light; }
body { font-family: "IBM Plex Sans", "Segoe UI", sans-serif; margin: 0; padding: 0 1.5rem 2rem; color: #1a1f2b; background: #f7f5f1; line-height: 1.45; }
.banner { background: #1a1f2b; color: #f4f1ea; text-align: center; font-weight: 700; letter-spacing: 0.08em; padding: 0.55rem 1rem; font-size: 0.85rem; }
.banner.top { margin: 0 -1.5rem 1.25rem; }
.banner.bottom { margin: 2rem -1.5rem 0; }
header.briefing h1 { font-family: "IBM Plex Serif", Georgia, serif; font-size: 1.75rem; margin: 0 0 0.35rem; }
.meta { color: #4a5568; font-size: 0.92rem; margin: 0.2rem 0; }
.marking { font-weight: 700; }
section { margin: 1.4rem 0; padding-top: 0.4rem; border-top: 1px solid #d7d2c8; }
h2 { font-size: 1.15rem; margin: 0 0 0.6rem; }
h3 { font-size: 1rem; margin: 0.8rem 0 0.4rem; }
ul.kpi { display: grid; grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr)); gap: 0.35rem 1rem; list-style: none; padding: 0; }
table { width: 100%; border-collapse: collapse; font-size: 0.9rem; }
th, td { border-bottom: 1px solid #e2ddd3; padding: 0.35rem 0.45rem; text-align: left; vertical-align: top; }
th { font-size: 0.75rem; text-transform: uppercase; letter-spacing: 0.04em; color: #5a6472; }
.pill { display: inline-block; border: 1px solid #c9c2b4; padding: 0.05rem 0.35rem; border-radius: 2px; font-size: 0.75rem; }
.muted { color: #6b7280; }
code { font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 0.85em; }
.timeline time, .timeline .kind { font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 0.85em; }
.custody { background: #efeae1; padding: 0.75rem 1rem; border-radius: 2px; }
@media print {
  body { background: #fff; color: #000; }
  .banner { background: #000; color: #fff; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
  section { break-inside: avoid; }
}
"#;

/// Renders a dossier and attaches the SHA-256 onto the custody attestation section.
///
/// The digest covers the canonical body *without* the self-referential `dossier_sha256`
/// line, then that digest is stamped into the custody footer. `payload_sha256` returned to
/// clients is the digest of the final stamped payload bytes (matches the download).
pub fn render_dossier_with_digest(
    mut view: IntelligenceDossierView,
    format: DossierFormat,
) -> (String, String) {
    if let Some(custody) = view.custody_attestation.as_mut() {
        custody.dossier_sha256 = None;
    }
    let canonical = match format {
        DossierFormat::Markdown => render_dossier_markdown(&view),
        DossierFormat::Html => render_dossier_html(&view),
    };
    let canonical_digest = dossier_payload_sha256_hex(&canonical);
    if let Some(custody) = view.custody_attestation.as_mut() {
        custody.dossier_sha256 = Some(canonical_digest);
    }
    let stamped = match format {
        DossierFormat::Markdown => render_dossier_markdown(&view),
        DossierFormat::Html => render_dossier_html(&view),
    };
    let payload_digest = dossier_payload_sha256_hex(&stamped);
    (stamped, payload_digest)
}

/// Convenience used by export: compose + render + digest.
pub fn build_dossier_export_payload(
    raw: &InvestigationData,
    request: DossierRequest,
    format: DossierFormat,
) -> Result<(IntelligenceDossierView, String, String), DossierExportError> {
    match build_intelligence_dossier(raw, request)? {
        DossierComposeResult::Ok(view) => {
            let (payload, digest) = render_dossier_with_digest((*view).clone(), format);
            Ok((*view, payload, digest))
        }
        DossierComposeResult::CaseExceedsCeiling {
            case_marking,
            ceiling,
            reason,
            ..
        } => Err(DossierExportError::CaseExceedsCeiling {
            case_marking,
            ceiling,
            reason,
        }),
    }
}

/// Export-time errors (ceiling refusal vs validation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DossierExportError {
    CaseExceedsCeiling {
        case_marking: Marking,
        ceiling: Marking,
        reason: String,
    },
    Invalid(String),
}

impl From<String> for DossierExportError {
    fn from(value: String) -> Self {
        Self::Invalid(value)
    }
}

impl std::fmt::Display for DossierExportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CaseExceedsCeiling { reason, .. } => formatter.write_str(reason),
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for DossierExportError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AuditEntry, AuditKind, Entity, EntityKind, Fields, Identity, Investigation, Provenance,
    };

    fn sample_case(marking: Marking) -> InvestigationData {
        let timestamp = Timestamp::from_timestamp(1_700_000_000, 0).expect("ts");
        let investigation_id = Uuid::from_u128(41);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Briefing Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let mut clear = Entity {
            id: Uuid::from_u128(100),
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "clear.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        };
        clear.fields.push("marking", "tlp:clear");
        let mut red = Entity {
            id: Uuid::from_u128(101),
            investigation_id,
            seq: 2,
            kind: EntityKind::Domain,
            value: "red.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        };
        red.fields.push("marking", "tlp:red");
        data.entities.push(clear);
        data.entities.push(red);
        let identity = Identity {
            user_id: "analyst".into(),
            machine_name: "lab".into(),
        };
        let mut entry = AuditEntry::new(
            investigation_id,
            1,
            &identity,
            AuditKind::InvestigationCreated,
            "created",
            Fields::new(),
            Vec::new(),
        );
        entry.id = Uuid::from_u128(200);
        entry.occurred_at = timestamp;
        entry.seal_with_prev("");
        data.audit.push(entry);
        data
    }

    #[test]
    fn dossier_request_defaults_to_all_sections_in_order() {
        let request = DossierRequest::default().normalized().expect("ok");
        assert_eq!(request.sections, DossierSection::ALL.to_vec());
    }

    #[test]
    fn compose_refuses_when_case_exceeds_ceiling() {
        let data = sample_case(Marking::TlpRed);
        let result = build_intelligence_dossier(
            &data,
            DossierRequest {
                ceiling: Some(Marking::TlpClear),
                ..DossierRequest::default()
            },
        )
        .expect("ok");
        match result {
            DossierComposeResult::CaseExceedsCeiling { .. } => {}
            DossierComposeResult::Ok(_) => panic!("expected refuse"),
        }
    }

    #[test]
    fn compose_redacts_before_sections() {
        let data = sample_case(Marking::TlpGreen);
        let result = build_intelligence_dossier(
            &data,
            DossierRequest {
                ceiling: Some(Marking::TlpGreen),
                ..DossierRequest::default()
            },
        )
        .expect("ok");
        let DossierComposeResult::Ok(view) = result else {
            panic!("expected ok");
        };
        assert_eq!(view.redacted_entity_count, 1);
        let entities = view.key_entities.as_ref().expect("entities");
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].name, "clear.example");
    }

    #[test]
    fn html_escapes_hostile_title() {
        let mut data = sample_case(Marking::TlpClear);
        data.investigation.name = "<script>alert(1)</script>".into();
        let result = build_intelligence_dossier(
            &data,
            DossierRequest {
                title: Some("<img src=x onerror=alert(1)>".into()),
                sections: vec![DossierSection::ExecutiveSummary],
                ..DossierRequest::default()
            },
        )
        .expect("ok");
        let DossierComposeResult::Ok(view) = result else {
            panic!("expected ok");
        };
        let html = render_dossier_html(&view);
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(!html.contains("<link"));
        assert!(!html.contains("src=\"http"));
        assert!(!html.contains("href=\"http"));
    }

    #[test]
    fn markdown_and_digest_are_deterministic() {
        let data = sample_case(Marking::TlpClear);
        let result = build_intelligence_dossier(&data, DossierRequest::default()).expect("ok");
        let DossierComposeResult::Ok(view) = result else {
            panic!("expected ok");
        };
        let (first, digest_a) =
            render_dossier_with_digest((*view).clone(), DossierFormat::Markdown);
        let (second, digest_b) = render_dossier_with_digest(*view, DossierFormat::Markdown);
        assert_eq!(first, second);
        assert_eq!(digest_a, digest_b);
        assert_eq!(digest_a.len(), 64);
    }
}
