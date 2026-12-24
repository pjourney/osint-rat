//! Data Lineage & Source Reliability Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies optional bi-temporal [`snapshot_as_of`] and marking-ceiling
//! [`redact_investigation`] **before** building DAG nodes, source profiles, Admiralty
//! cells, or vulnerability rows so above-ceiling identifiers never leak.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{InfoCredibility, SourceReliability};
use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::finding::Finding;
use super::hypothesis::{EvidenceKind, Hypothesis};
use super::marking::Marking;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workbench::REDACTED_CASE_NAME;
use super::workspace::InvestigationData;

/// Hard cap on DAG nodes so the offline SVG stays readable.
pub const MAX_LINEAGE_DAG_NODES: usize = 120;

/// Query options for [`build_lineage_studio`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineageStudioOptions {
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub entity_id: Option<Uuid>,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineageStudioError {
    BadRequest(String),
    NotFound(String),
}

impl LineageStudioError {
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

impl std::fmt::Display for LineageStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for LineageStudioError {}

/// COL / EXT / ANL / AI mix. Analytical provenance stays under ANL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageProvenanceMix {
    pub collected: u64,
    pub extracted: u64,
    pub analyst: u64,
    pub ai: u64,
}

impl LineageProvenanceMix {
    fn record(&mut self, provenance: Provenance) {
        match provenance {
            Provenance::Collected => self.collected += 1,
            Provenance::External => self.extracted += 1,
            Provenance::Analyst | Provenance::Analytical => self.analyst += 1,
            Provenance::Agent => self.ai += 1,
        }
    }
}

/// KPI ribbon for the lineage studio.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageStudioKpis {
    pub source_count: usize,
    pub evidence_count: usize,
    pub entity_count: usize,
    pub link_count: usize,
    pub corroborated_count: usize,
    pub single_source_count: usize,
    pub ai_only_count: usize,
    pub unverified_count: usize,
    pub provenance_mix: LineageProvenanceMix,
}

/// One node in the deterministic 3-layer provenance DAG.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageNode {
    pub id: String,
    pub layer: u8,
    pub kind: String,
    pub label: String,
    pub provenance: String,
    pub marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corroboration_grade: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct_source_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<Uuid>,
}

/// Directed lineage edge (`source -> evidence` or `evidence -> claim`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LineageEdge {
    pub from_id: String,
    pub to_id: String,
    pub kind: String,
}

/// Deterministic 3-layer DAG.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageDag {
    pub nodes: Vec<LineageNode>,
    pub edges: Vec<LineageEdge>,
}

/// One cell of the 6×6 NATO Admiralty reliability/credibility matrix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmiraltyCell {
    pub reliability: char,
    pub credibility: u8,
    pub evidence_count: usize,
    pub entity_support_count: usize,
}

/// Per-collector / source-group reliability profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceReliabilityProfile {
    pub source: String,
    pub evidence_count: usize,
    pub supported_entities: usize,
    pub provenance_mix: LineageProvenanceMix,
    pub rated_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominant_admiralty: Option<String>,
    pub share_pct: f64,
}

/// One corroboration-risk row for an entity or hypothesis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorroborationRiskRow {
    pub target_kind: String,
    pub target_id: Uuid,
    pub label: String,
    pub provenance: String,
    pub marking: Marking,
    pub corroboration_grade: String,
    pub distinct_source_count: usize,
    pub evidence_count: usize,
    pub has_ai_provenance: bool,
    pub recommendation: String,
}

/// Read-only lineage studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineageStudioView {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub focus_entity_id: Option<String>,
    pub kpis: LineageStudioKpis,
    pub dag: LineageDag,
    pub admiralty_matrix: Vec<AdmiraltyCell>,
    pub unrated_evidence_count: usize,
    pub source_profiles: Vec<SourceReliabilityProfile>,
    pub vulnerabilities: Vec<CorroborationRiskRow>,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

#[derive(Clone, Debug)]
struct SourceGroup {
    slug: String,
    label: String,
    source_ids: Vec<Uuid>,
}

#[derive(Clone, Debug)]
struct ClaimSupport {
    source_ids: BTreeSet<Uuid>,
    group_slugs: BTreeSet<String>,
    independent_count: usize,
    has_ai: bool,
    evidence_count: usize,
}

/// Builds the read-only lineage studio. Applies `as_of` then TLP redaction first.
pub fn build_lineage_studio(
    data: &InvestigationData,
    options: &LineageStudioOptions,
) -> Result<LineageStudioView, LineageStudioError> {
    if options.known_at.is_some() && options.as_of.is_none() {
        return Err(LineageStudioError::bad_request("known_at requires as_of"));
    }
    let original_marking = data.investigation.marking;
    let case_exceeds_ceiling = options
        .max_marking
        .is_some_and(|ceiling| original_marking.exceeds(ceiling));
    let visible = prepare_visible_data(data, options);
    if let Some(entity_id) = options.entity_id {
        let visible_entity = visible
            .entities
            .iter()
            .any(|entity| entity.id == entity_id && !visible.is_absorbed(entity.id));
        if !visible_entity {
            return Err(LineageStudioError::not_found(
                "entity does not exist in this investigation",
            ));
        }
    }
    let groups = group_sources(&visible.sources);
    let sources_by_id: HashMap<Uuid, &Source> = visible
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let slug_by_source = slug_index(&groups);
    let visible_entities: Vec<&Entity> = visible
        .entities
        .iter()
        .filter(|entity| !visible.is_absorbed(entity.id))
        .collect();
    let entity_support =
        entity_support_map(&visible, &visible_entities, &sources_by_id, &slug_by_source);
    let hypothesis_support = hypothesis_support_map(&visible, &sources_by_id, &slug_by_source);
    let kpis = build_kpis(&visible, &visible_entities, &groups, &entity_support);
    let dag = build_dag(
        &visible,
        &visible_entities,
        &groups,
        &sources_by_id,
        &entity_support,
        &hypothesis_support,
        options.entity_id,
    );
    let (admiralty_matrix, unrated_evidence_count) =
        build_admiralty_matrix(&visible, &visible_entities);
    let source_profiles = build_source_profiles(&visible, &groups, &visible_entities);
    let vulnerabilities = build_vulnerabilities(
        &visible,
        &visible_entities,
        &entity_support,
        &hypothesis_support,
    );
    let case_name = if case_exceeds_ceiling {
        REDACTED_CASE_NAME.to_string()
    } else {
        visible.investigation.name.clone()
    };
    Ok(LineageStudioView {
        case_id: data.investigation.id,
        case_name,
        effective_marking: visible.investigation.marking,
        max_marking: options.max_marking,
        as_of: options.as_of,
        known_at: options.known_at,
        focus_entity_id: options.entity_id.map(|id| id.to_string()),
        kpis,
        dag,
        admiralty_matrix,
        unrated_evidence_count,
        source_profiles,
        vulnerabilities,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

/// Serializes a studio payload to JSON for leak tests. Never panics.
pub fn lineage_json_for_leak_check(view: &LineageStudioView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

fn prepare_visible_data(
    data: &InvestigationData,
    options: &LineageStudioOptions,
) -> InvestigationData {
    let mut snapshot = match options.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, options.known_at)),
        None => data.clone(),
    };
    if let Some(ceiling) = options.known_at.or(options.as_of) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    match options.max_marking {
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
        kept_entities.contains(&relationship.from_id) && kept_entities.contains(&relationship.to_id)
    });
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
    data.hypotheses
        .retain(|hypothesis| hypothesis.created_at <= ceiling);
    data.hypothesis_evidence
        .retain(|link| link.created_at <= ceiling);
    data.property_assertions
        .retain(|assertion| assertion.asserted_at <= ceiling);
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

fn group_sources(sources: &[Source]) -> Vec<SourceGroup> {
    let mut by_slug: BTreeMap<String, SourceGroup> = BTreeMap::new();
    for source in sources {
        let label = source_group_label(source);
        let slug = slugify(&label);
        let entry = by_slug.entry(slug.clone()).or_insert_with(|| SourceGroup {
            slug,
            label: label.clone(),
            source_ids: Vec::new(),
        });
        entry.source_ids.push(source.id);
        if label < entry.label {
            entry.label = label;
        }
    }
    let mut groups: Vec<SourceGroup> = by_slug.into_values().collect();
    for group in &mut groups {
        group.source_ids.sort_unstable();
    }
    groups.sort_by_key(|group| group.slug.clone());
    groups
}

fn source_group_label(source: &Source) -> String {
    if let Some(collector) = source.collector.as_deref() {
        let trimmed = collector.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let title = source.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    source.kind.as_str().to_string()
}

fn slugify(label: &str) -> String {
    let mut slug = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed
    }
}

fn slug_index(groups: &[SourceGroup]) -> HashMap<Uuid, String> {
    let mut index = HashMap::new();
    for group in groups {
        for source_id in &group.source_ids {
            index.insert(*source_id, group.slug.clone());
        }
    }
    index
}

fn entity_support_map(
    data: &InvestigationData,
    entities: &[&Entity],
    sources_by_id: &HashMap<Uuid, &Source>,
    slug_by_source: &HashMap<Uuid, String>,
) -> HashMap<Uuid, ClaimSupport> {
    let mut map = HashMap::new();
    for entity in entities {
        let mut source_ids: BTreeSet<Uuid> = entity.source_ids.iter().copied().collect();
        for assertion in &data.property_assertions {
            if assertion.entity_id == entity.id
                && let Some(source_id) = assertion.source_id
            {
                source_ids.insert(source_id);
            }
        }
        for finding in &data.findings {
            if finding_mentions_entity(finding, entity) {
                source_ids.extend(finding.source_ids.iter().copied());
            }
        }
        map.insert(
            entity.id,
            support_from_sources(
                entity.provenance,
                &source_ids,
                sources_by_id,
                slug_by_source,
            ),
        );
    }
    map
}

fn finding_mentions_entity(finding: &Finding, entity: &Entity) -> bool {
    finding
        .source_ids
        .iter()
        .any(|source_id| entity.source_ids.contains(source_id))
}

fn hypothesis_support_map(
    data: &InvestigationData,
    sources_by_id: &HashMap<Uuid, &Source>,
    slug_by_source: &HashMap<Uuid, String>,
) -> HashMap<Uuid, ClaimSupport> {
    let findings_by_id: HashMap<Uuid, &Finding> = data
        .findings
        .iter()
        .map(|finding| (finding.id, finding))
        .collect();
    let entities_by_id: HashMap<Uuid, &Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut map = HashMap::new();
    for hypothesis in &data.hypotheses {
        let mut source_ids = BTreeSet::new();
        for link in &data.hypothesis_evidence {
            if link.hypothesis_id != hypothesis.id {
                continue;
            }
            match link.evidence_kind {
                EvidenceKind::Source => {
                    source_ids.insert(link.evidence_id);
                }
                EvidenceKind::Finding => {
                    if let Some(finding) = findings_by_id.get(&link.evidence_id) {
                        source_ids.extend(finding.source_ids.iter().copied());
                    }
                }
                EvidenceKind::Entity => {
                    if let Some(entity) = entities_by_id.get(&link.evidence_id) {
                        source_ids.extend(entity.source_ids.iter().copied());
                    }
                }
                EvidenceKind::Event | EvidenceKind::Note => {}
            }
        }
        map.insert(
            hypothesis.id,
            support_from_sources(
                hypothesis.provenance,
                &source_ids,
                sources_by_id,
                slug_by_source,
            ),
        );
    }
    map
}

fn support_from_sources(
    provenance: Provenance,
    source_ids: &BTreeSet<Uuid>,
    sources_by_id: &HashMap<Uuid, &Source>,
    slug_by_source: &HashMap<Uuid, String>,
) -> ClaimSupport {
    let mut visible_ids = BTreeSet::new();
    let mut group_slugs = BTreeSet::new();
    let mut independent = BTreeSet::new();
    let mut has_ai = provenance == Provenance::Agent;
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(source_id) else {
            continue;
        };
        visible_ids.insert(*source_id);
        if source.provenance == Provenance::Agent {
            has_ai = true;
        }
        if let Some(slug) = slug_by_source.get(source_id) {
            group_slugs.insert(slug.clone());
            if matches!(
                source.provenance,
                Provenance::Collected | Provenance::External
            ) {
                independent.insert(slug.clone());
            }
        }
    }
    ClaimSupport {
        evidence_count: visible_ids.len(),
        independent_count: independent.len(),
        has_ai,
        source_ids: visible_ids,
        group_slugs,
    }
}

fn classify_grade(support: &ClaimSupport, provenance: Provenance) -> &'static str {
    if (support.has_ai || provenance == Provenance::Agent) && support.independent_count == 0 {
        return "ai_only";
    }
    if support.group_slugs.len() >= 2 {
        return "corroborated";
    }
    if support.group_slugs.len() == 1 {
        return "single_source";
    }
    "unverified"
}

fn recommendation_for(grade: &str) -> &'static str {
    match grade {
        "ai_only" => "AI-only inference — verify against collected evidence before release",
        "single_source" => "Corroborate with independent passive collector",
        "unverified" => "Attach collected evidence before publishing the assessment",
        _ => "Corroborated — retain citations in the release package",
    }
}

fn risk_rank(grade: &str) -> u8 {
    match grade {
        "ai_only" => 0,
        "single_source" => 1,
        "unverified" => 2,
        _ => 3,
    }
}

fn build_kpis(
    data: &InvestigationData,
    entities: &[&Entity],
    groups: &[SourceGroup],
    entity_support: &HashMap<Uuid, ClaimSupport>,
) -> LineageStudioKpis {
    let mut kpis = LineageStudioKpis {
        source_count: groups.len(),
        evidence_count: data.sources.len(),
        entity_count: entities.len(),
        link_count: data.relationships.len(),
        ..LineageStudioKpis::default()
    };
    for entity in entities {
        kpis.provenance_mix.record(entity.provenance);
        let support = entity_support
            .get(&entity.id)
            .cloned()
            .unwrap_or_else(empty_support);
        match classify_grade(&support, entity.provenance) {
            "corroborated" => kpis.corroborated_count += 1,
            "single_source" => kpis.single_source_count += 1,
            "ai_only" => kpis.ai_only_count += 1,
            _ => kpis.unverified_count += 1,
        }
    }
    kpis
}

fn empty_support() -> ClaimSupport {
    ClaimSupport {
        source_ids: BTreeSet::new(),
        group_slugs: BTreeSet::new(),
        independent_count: 0,
        has_ai: false,
        evidence_count: 0,
    }
}

fn build_dag(
    data: &InvestigationData,
    entities: &[&Entity],
    groups: &[SourceGroup],
    sources_by_id: &HashMap<Uuid, &Source>,
    entity_support: &HashMap<Uuid, ClaimSupport>,
    hypothesis_support: &HashMap<Uuid, ClaimSupport>,
    focus_entity_id: Option<Uuid>,
) -> LineageDag {
    let case_marking = data.investigation.marking;
    let claim_entities = focused_entities(data, entities, focus_entity_id);
    let mut evidence_ids: BTreeSet<Uuid> = BTreeSet::new();
    if focus_entity_id.is_some() {
        for entity in &claim_entities {
            if let Some(support) = entity_support.get(&entity.id) {
                evidence_ids.extend(support.source_ids.iter().copied());
            }
        }
        for relationship in focused_relationships(data, focus_entity_id) {
            evidence_ids.extend(relationship.source_ids.iter().copied());
        }
        for hypothesis in focused_hypotheses(data, focus_entity_id) {
            if let Some(support) = hypothesis_support.get(&hypothesis.id) {
                evidence_ids.extend(support.source_ids.iter().copied());
            }
        }
    } else {
        evidence_ids.extend(data.sources.iter().map(|source| source.id));
    }
    let evidence: Vec<&Source> = evidence_ids
        .iter()
        .filter_map(|id| sources_by_id.get(id).copied())
        .collect();
    let used_slugs: BTreeSet<String> = evidence
        .iter()
        .filter_map(|source| {
            groups
                .iter()
                .find(|group| group.source_ids.contains(&source.id))
                .map(|group| group.slug.clone())
        })
        .collect();
    let source_groups: Vec<&SourceGroup> = groups
        .iter()
        .filter(|group| used_slugs.contains(&group.slug))
        .collect();

    let mut nodes = Vec::new();
    for group in &source_groups {
        nodes.push(LineageNode {
            id: format!("src:{}", group.slug),
            layer: 0,
            kind: "source".into(),
            label: group.label.clone(),
            provenance: "collected".into(),
            marking: case_marking,
            admiralty: None,
            corroboration_grade: None,
            distinct_source_count: None,
            target_id: None,
        });
    }
    for source in &evidence {
        nodes.push(LineageNode {
            id: format!("ev:{}", source.id),
            layer: 1,
            kind: "evidence".into(),
            label: source.title.clone(),
            provenance: source.provenance.as_str().to_string(),
            marking: effective_marking(case_marking, marking_from_fields(&source.fields)),
            admiralty: source.admiralty.map(|rating| rating.as_str().to_string()),
            corroboration_grade: None,
            distinct_source_count: None,
            target_id: Some(source.id),
        });
    }
    for entity in &claim_entities {
        let support = entity_support
            .get(&entity.id)
            .cloned()
            .unwrap_or_else(empty_support);
        let grade = classify_grade(&support, entity.provenance);
        nodes.push(LineageNode {
            id: format!("ent:{}", entity.id),
            layer: 2,
            kind: "claim".into(),
            label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            marking: effective_marking(case_marking, entity.marking()),
            admiralty: None,
            corroboration_grade: Some(grade.to_string()),
            distinct_source_count: Some(support.group_slugs.len()),
            target_id: Some(entity.id),
        });
    }
    if focus_entity_id.is_some() {
        for relationship in focused_relationships(data, focus_entity_id) {
            let support = support_from_relationship(relationship, sources_by_id, groups);
            let grade = classify_grade(&support, relationship.provenance);
            nodes.push(LineageNode {
                id: format!("rel:{}", relationship.id),
                layer: 2,
                kind: "claim".into(),
                label: relationship.kind.clone(),
                provenance: relationship.provenance.as_str().to_string(),
                marking: case_marking,
                admiralty: None,
                corroboration_grade: Some(grade.to_string()),
                distinct_source_count: Some(support.group_slugs.len()),
                target_id: Some(relationship.id),
            });
        }
        for hypothesis in focused_hypotheses(data, focus_entity_id) {
            let support = hypothesis_support
                .get(&hypothesis.id)
                .cloned()
                .unwrap_or_else(empty_support);
            let grade = classify_grade(&support, hypothesis.provenance);
            nodes.push(LineageNode {
                id: format!("hyp:{}", hypothesis.id),
                layer: 2,
                kind: "claim".into(),
                label: hypothesis.title.clone(),
                provenance: hypothesis.provenance.as_str().to_string(),
                marking: effective_marking(case_marking, hypothesis.marking),
                admiralty: None,
                corroboration_grade: Some(grade.to_string()),
                distinct_source_count: Some(support.group_slugs.len()),
                target_id: Some(hypothesis.id),
            });
        }
    }

    cap_dag_nodes(&mut nodes, focus_entity_id);
    let kept: HashSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let mut edges = Vec::new();
    for source in &evidence {
        if let Some(group) = groups
            .iter()
            .find(|group| group.source_ids.contains(&source.id))
        {
            let from_id = format!("src:{}", group.slug);
            let to_id = format!("ev:{}", source.id);
            if kept.contains(&from_id) && kept.contains(&to_id) {
                edges.push(LineageEdge {
                    from_id,
                    to_id,
                    kind: "source_evidence".into(),
                });
            }
        }
    }
    for entity in &claim_entities {
        let Some(support) = entity_support.get(&entity.id) else {
            continue;
        };
        let to_id = format!("ent:{}", entity.id);
        if !kept.contains(&to_id) {
            continue;
        }
        for source_id in &support.source_ids {
            let from_id = format!("ev:{source_id}");
            if kept.contains(&from_id) {
                edges.push(LineageEdge {
                    from_id,
                    to_id: to_id.clone(),
                    kind: "evidence_claim".into(),
                });
            }
        }
    }
    if focus_entity_id.is_some() {
        for relationship in focused_relationships(data, focus_entity_id) {
            let to_id = format!("rel:{}", relationship.id);
            if !kept.contains(&to_id) {
                continue;
            }
            for source_id in &relationship.source_ids {
                let from_id = format!("ev:{source_id}");
                if kept.contains(&from_id) {
                    edges.push(LineageEdge {
                        from_id,
                        to_id: to_id.clone(),
                        kind: "evidence_claim".into(),
                    });
                }
            }
        }
        for hypothesis in focused_hypotheses(data, focus_entity_id) {
            let Some(support) = hypothesis_support.get(&hypothesis.id) else {
                continue;
            };
            let to_id = format!("hyp:{}", hypothesis.id);
            if !kept.contains(&to_id) {
                continue;
            }
            for source_id in &support.source_ids {
                let from_id = format!("ev:{source_id}");
                if kept.contains(&from_id) {
                    edges.push(LineageEdge {
                        from_id,
                        to_id: to_id.clone(),
                        kind: "evidence_claim".into(),
                    });
                }
            }
        }
    }
    nodes.sort_by_key(|node| (node.layer, node.id.clone()));
    edges.sort_by_key(|edge| (edge.from_id.clone(), edge.to_id.clone(), edge.kind.clone()));
    edges.dedup();
    LineageDag { nodes, edges }
}

fn support_from_relationship(
    relationship: &Relationship,
    sources_by_id: &HashMap<Uuid, &Source>,
    groups: &[SourceGroup],
) -> ClaimSupport {
    let slug_by_source = slug_index(groups);
    let source_ids: BTreeSet<Uuid> = relationship.source_ids.iter().copied().collect();
    support_from_sources(
        relationship.provenance,
        &source_ids,
        sources_by_id,
        &slug_by_source,
    )
}

fn focused_entities<'a>(
    data: &'a InvestigationData,
    entities: &[&'a Entity],
    focus_entity_id: Option<Uuid>,
) -> Vec<&'a Entity> {
    let Some(focus) = focus_entity_id else {
        let mut all = entities.to_vec();
        all.sort_by_key(|entity| (entity.display_name().to_ascii_lowercase(), entity.id));
        return all;
    };
    let mut ids = BTreeSet::new();
    ids.insert(focus);
    for relationship in &data.relationships {
        if relationship.from_id == focus {
            ids.insert(relationship.to_id);
        }
        if relationship.to_id == focus {
            ids.insert(relationship.from_id);
        }
    }
    let mut selected: Vec<&Entity> = entities
        .iter()
        .copied()
        .filter(|entity| ids.contains(&entity.id))
        .collect();
    selected.sort_by_key(|entity| (entity.display_name().to_ascii_lowercase(), entity.id));
    selected
}

fn focused_relationships(
    data: &InvestigationData,
    focus_entity_id: Option<Uuid>,
) -> Vec<&Relationship> {
    let Some(focus) = focus_entity_id else {
        return Vec::new();
    };
    let mut rows: Vec<&Relationship> = data
        .relationships
        .iter()
        .filter(|relationship| relationship.from_id == focus || relationship.to_id == focus)
        .collect();
    rows.sort_by_key(|relationship| relationship.id);
    rows
}

fn focused_hypotheses(data: &InvestigationData, focus_entity_id: Option<Uuid>) -> Vec<&Hypothesis> {
    let Some(focus) = focus_entity_id else {
        return Vec::new();
    };
    let linked: HashSet<Uuid> = data
        .hypothesis_evidence
        .iter()
        .filter(|link| link.evidence_kind == EvidenceKind::Entity && link.evidence_id == focus)
        .map(|link| link.hypothesis_id)
        .collect();
    let mut rows: Vec<&Hypothesis> = data
        .hypotheses
        .iter()
        .filter(|hypothesis| linked.contains(&hypothesis.id))
        .collect();
    rows.sort_by_key(|hypothesis| (hypothesis.title.to_ascii_lowercase(), hypothesis.id));
    rows
}

fn cap_dag_nodes(nodes: &mut Vec<LineageNode>, focus_entity_id: Option<Uuid>) {
    if nodes.len() <= MAX_LINEAGE_DAG_NODES {
        return;
    }
    let focus_id = focus_entity_id.map(|id| format!("ent:{id}"));
    nodes.sort_by_key(|node| {
        let focus_rank = if focus_id.as_ref() == Some(&node.id) {
            0_u8
        } else {
            1_u8
        };
        (node.layer, focus_rank, node.id.clone())
    });
    nodes.truncate(MAX_LINEAGE_DAG_NODES);
}

fn build_admiralty_matrix(
    data: &InvestigationData,
    entities: &[&Entity],
) -> (Vec<AdmiraltyCell>, usize) {
    let mut cells = Vec::new();
    for reliability in SourceReliability::ALL {
        for credibility in InfoCredibility::ALL {
            cells.push(AdmiraltyCell {
                reliability: reliability_letter(reliability),
                credibility: credibility_number(credibility),
                evidence_count: 0,
                entity_support_count: 0,
            });
        }
    }
    let mut unrated = 0_usize;
    let mut support_sets: BTreeMap<(char, u8), BTreeSet<Uuid>> = BTreeMap::new();
    for source in &data.sources {
        match source.admiralty {
            Some(rating) => {
                if let Some(cell) = cells.iter_mut().find(|cell| {
                    cell.reliability == reliability_letter(rating.reliability)
                        && cell.credibility == credibility_number(rating.credibility)
                }) {
                    cell.evidence_count += 1;
                }
                let key = (
                    reliability_letter(rating.reliability),
                    credibility_number(rating.credibility),
                );
                let entry = support_sets.entry(key).or_default();
                for entity in entities {
                    if entity.source_ids.contains(&source.id) {
                        entry.insert(entity.id);
                    }
                }
            }
            None => unrated += 1,
        }
    }
    for cell in &mut cells {
        if let Some(ids) = support_sets.get(&(cell.reliability, cell.credibility)) {
            cell.entity_support_count = ids.len();
        }
    }
    (cells, unrated)
}

fn reliability_letter(reliability: SourceReliability) -> char {
    match reliability {
        SourceReliability::A => 'A',
        SourceReliability::B => 'B',
        SourceReliability::C => 'C',
        SourceReliability::D => 'D',
        SourceReliability::E => 'E',
        SourceReliability::F => 'F',
    }
}

fn credibility_number(credibility: InfoCredibility) -> u8 {
    match credibility {
        InfoCredibility::One => 1,
        InfoCredibility::Two => 2,
        InfoCredibility::Three => 3,
        InfoCredibility::Four => 4,
        InfoCredibility::Five => 5,
        InfoCredibility::Six => 6,
    }
}

fn build_source_profiles(
    data: &InvestigationData,
    groups: &[SourceGroup],
    entities: &[&Entity],
) -> Vec<SourceReliabilityProfile> {
    let total_evidence = data.sources.len().max(1) as f64;
    let sources_by_id: HashMap<Uuid, &Source> = data
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let mut profiles = Vec::new();
    for group in groups {
        let mut mix = LineageProvenanceMix::default();
        let mut rated_count = 0_usize;
        let mut rating_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut supported = BTreeSet::new();
        for source_id in &group.source_ids {
            let Some(source) = sources_by_id.get(source_id) else {
                continue;
            };
            mix.record(source.provenance);
            if let Some(rating) = source.admiralty {
                rated_count += 1;
                *rating_counts
                    .entry(rating.as_str().to_string())
                    .or_insert(0) += 1;
            }
            for entity in entities {
                if entity.source_ids.contains(source_id) {
                    supported.insert(entity.id);
                }
            }
        }
        let dominant = rating_counts
            .iter()
            .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
            .map(|(code, _)| code.clone());
        let evidence_count = group.source_ids.len();
        profiles.push(SourceReliabilityProfile {
            source: group.label.clone(),
            evidence_count,
            supported_entities: supported.len(),
            provenance_mix: mix,
            rated_count,
            dominant_admiralty: dominant,
            share_pct: (evidence_count as f64) * 100.0 / total_evidence,
        });
    }
    profiles.sort_by_key(|profile| {
        (
            std::cmp::Reverse(profile.evidence_count),
            profile.source.to_ascii_lowercase(),
            profile.source.clone(),
        )
    });
    profiles
}

fn build_vulnerabilities(
    data: &InvestigationData,
    entities: &[&Entity],
    entity_support: &HashMap<Uuid, ClaimSupport>,
    hypothesis_support: &HashMap<Uuid, ClaimSupport>,
) -> Vec<CorroborationRiskRow> {
    let case_marking = data.investigation.marking;
    let mut rows = Vec::new();
    for entity in entities {
        let support = entity_support
            .get(&entity.id)
            .cloned()
            .unwrap_or_else(empty_support);
        let grade = classify_grade(&support, entity.provenance);
        rows.push(CorroborationRiskRow {
            target_kind: "entity".into(),
            target_id: entity.id,
            label: entity.display_name().to_string(),
            provenance: entity.provenance.as_str().to_string(),
            marking: effective_marking(case_marking, entity.marking()),
            corroboration_grade: grade.to_string(),
            distinct_source_count: support.group_slugs.len(),
            evidence_count: support.evidence_count,
            has_ai_provenance: support.has_ai || entity.provenance == Provenance::Agent,
            recommendation: recommendation_for(grade).to_string(),
        });
    }
    for hypothesis in &data.hypotheses {
        let support = hypothesis_support
            .get(&hypothesis.id)
            .cloned()
            .unwrap_or_else(empty_support);
        let grade = classify_grade(&support, hypothesis.provenance);
        rows.push(CorroborationRiskRow {
            target_kind: "hypothesis".into(),
            target_id: hypothesis.id,
            label: hypothesis.title.clone(),
            provenance: hypothesis.provenance.as_str().to_string(),
            marking: effective_marking(case_marking, hypothesis.marking),
            corroboration_grade: grade.to_string(),
            distinct_source_count: support.group_slugs.len(),
            evidence_count: support.evidence_count,
            has_ai_provenance: support.has_ai || hypothesis.provenance == Provenance::Agent,
            recommendation: recommendation_for(grade).to_string(),
        });
    }
    rows.sort_by_key(|row| {
        (
            risk_rank(&row.corroboration_grade),
            row.label.to_ascii_lowercase(),
            row.label.clone(),
            row.target_id,
        )
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AdmiraltyRating, Confidence, EntityKind, Fields, HypothesisStatus, Investigation,
        OBJECT_MARKING_FIELD, SourceKind,
    };
    use chrono::{TimeZone, Utc};

    fn stamp(seconds: i64) -> Timestamp {
        Utc.timestamp_opt(1_700_000_000 + seconds, 0)
            .single()
            .expect("stamp")
    }

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "lineage-studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(0),
            updated_at: stamp(0),
        })
    }

    struct SourceFixture<'a> {
        seq: u128,
        collector: &'a str,
        title: &'a str,
        provenance: Provenance,
        admiralty: Option<&'a str>,
        marking: Option<&'a str>,
        retrieved_at: Timestamp,
    }

    fn source(data: &InvestigationData, fixture: SourceFixture<'_>) -> Source {
        let SourceFixture {
            seq,
            collector,
            title,
            provenance,
            admiralty,
            marking,
            retrieved_at,
        } = fixture;
        let mut fields = Fields::new();
        if let Some(marking) = marking {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Source {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            seq: seq as i64,
            kind: SourceKind::Dns,
            title: title.into(),
            url: None,
            retrieved_at,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some(collector.into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields,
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
        let mut data = empty_case(Marking::TlpGreen);
        let dns = source(
            &data,
            SourceFixture {
                seq: 10,
                collector: "dns",
                title: "DNS lookup",
                provenance: Provenance::Collected,
                admiralty: Some("B2"),
                marking: None,
                retrieved_at: stamp(1),
            },
        );
        let rdap = source(
            &data,
            SourceFixture {
                seq: 11,
                collector: "rdap",
                title: "RDAP lookup",
                provenance: Provenance::Collected,
                admiralty: Some("A1"),
                marking: None,
                retrieved_at: stamp(1),
            },
        );
        let ai = source(
            &data,
            SourceFixture {
                seq: 12,
                collector: "agent",
                title: "Agent inference",
                provenance: Provenance::Agent,
                admiralty: None,
                marking: None,
                retrieved_at: stamp(1),
            },
        );
        data.entities.push(entity(
            &data,
            1,
            "solo.example",
            Provenance::Collected,
            vec![dns.id],
            None,
            stamp(1),
        ));
        data.entities.push(entity(
            &data,
            2,
            "pair.example",
            Provenance::Collected,
            vec![dns.id, rdap.id],
            None,
            stamp(1),
        ));
        data.entities.push(entity(
            &data,
            3,
            "ghost.example",
            Provenance::Agent,
            vec![ai.id],
            None,
            stamp(1),
        ));
        data.entities.push(entity(
            &data,
            4,
            "bare.example",
            Provenance::Analyst,
            Vec::new(),
            None,
            stamp(1),
        ));
        data.sources.extend([dns, rdap, ai]);
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(200),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "AI attribution".into(),
            statement: "inferred".into(),
            status: HypothesisStatus::Open,
            marking: Marking::Unmarked,
            provenance: Provenance::Agent,
            created_at: stamp(1),
            updated_at: stamp(1),
        });
        data
    }

    #[test]
    fn dag_is_deterministic_three_layers_and_classifies_risk() {
        let data = seeded_case();
        let first = build_lineage_studio(&data, &LineageStudioOptions::default()).expect("studio");
        let second = build_lineage_studio(&data, &LineageStudioOptions::default()).expect("studio");
        assert_eq!(first.dag, second.dag);
        assert!(
            first
                .dag
                .nodes
                .iter()
                .any(|node| node.layer == 0 && node.id.starts_with("src:"))
        );
        assert!(
            first
                .dag
                .nodes
                .iter()
                .any(|node| node.layer == 1 && node.id.starts_with("ev:"))
        );
        assert!(
            first
                .dag
                .nodes
                .iter()
                .any(|node| node.layer == 2 && node.id.starts_with("ent:"))
        );
        assert!(
            first
                .dag
                .edges
                .iter()
                .any(|edge| edge.from_id.starts_with("src:") && edge.to_id.starts_with("ev:"))
        );
        assert_eq!(first.kpis.single_source_count, 1);
        assert_eq!(first.kpis.corroborated_count, 1);
        assert_eq!(first.kpis.ai_only_count, 1);
        assert_eq!(first.kpis.unverified_count, 1);
        let grades: Vec<&str> = first
            .vulnerabilities
            .iter()
            .map(|row| row.corroboration_grade.as_str())
            .collect();
        assert_eq!(grades.first().copied(), Some("ai_only"));
        assert!(first.admiralty_matrix.len() == 36);
        let a1 = first
            .admiralty_matrix
            .iter()
            .find(|cell| cell.reliability == 'A' && cell.credibility == 1)
            .expect("A1");
        assert_eq!(a1.evidence_count, 1);
        assert_eq!(first.unrated_evidence_count, 1);
        let profile_keys: Vec<(usize, String)> = first
            .source_profiles
            .iter()
            .map(|profile| (profile.evidence_count, profile.source.clone()))
            .collect();
        let mut expected_keys = profile_keys.clone();
        expected_keys.sort_by_key(|row| (std::cmp::Reverse(row.0), row.1.clone()));
        assert_eq!(profile_keys, expected_keys);
        assert!(
            first
                .source_profiles
                .iter()
                .any(|profile| profile.source == "dns")
        );
        assert!(first.passive_only && first.zero_writeback && first.tlp_enforced);
    }

    #[test]
    fn tlp_redaction_hides_above_ceiling_records_and_hidden_focus_is_not_found() {
        let mut data = seeded_case();
        data.investigation.marking = Marking::TlpAmber;
        let red_source = source(
            &data,
            SourceFixture {
                seq: 13,
                collector: "secret-collector",
                title: "secret-red-source",
                provenance: Provenance::Collected,
                admiralty: Some("C3"),
                marking: Some("tlp:red"),
                retrieved_at: stamp(1),
            },
        );
        data.entities.push(entity(
            &data,
            9,
            "secret-red.example",
            Provenance::Collected,
            vec![red_source.id],
            Some("tlp:red"),
            stamp(1),
        ));
        let hidden_id = data.entities.last().expect("hidden").id;
        data.sources.push(red_source);
        let studio = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                max_marking: Some(Marking::TlpGreen),
                ..LineageStudioOptions::default()
            },
        )
        .expect("redacted");
        let encoded = lineage_json_for_leak_check(&studio);
        assert!(!encoded.contains("secret-red.example"));
        assert!(!encoded.contains("secret-red-source"));
        assert!(!encoded.contains("secret-collector"));
        assert!(!encoded.contains(&hidden_id.to_string()));
        assert_eq!(studio.case_name, REDACTED_CASE_NAME);
        let missing = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                max_marking: Some(Marking::TlpGreen),
                entity_id: Some(hidden_id),
                ..LineageStudioOptions::default()
            },
        )
        .expect_err("hidden");
        assert!(missing.is_not_found());
    }

    #[test]
    fn known_at_requires_as_of_and_as_of_filters_later_records() {
        let mut data = seeded_case();
        data.entities.push(entity(
            &data,
            8,
            "later.example",
            Provenance::Collected,
            Vec::new(),
            None,
            stamp(50),
        ));
        let missing_as_of = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                known_at: Some(stamp(10)),
                ..LineageStudioOptions::default()
            },
        )
        .expect_err("known_at");
        assert!(matches!(missing_as_of, LineageStudioError::BadRequest(_)));
        let filtered = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                as_of: Some(stamp(10)),
                known_at: Some(stamp(10)),
                ..LineageStudioOptions::default()
            },
        )
        .expect("as_of");
        let encoded = lineage_json_for_leak_check(&filtered);
        assert!(!encoded.contains("later.example"));
        assert!(encoded.contains("solo.example"));
    }

    #[test]
    fn focused_entity_includes_incident_claims_without_hidden_neighbors() {
        let mut data = seeded_case();
        let focus = data.entities[0].id;
        let neighbor = data.entities[1].id;
        data.relationships.push(Relationship {
            id: Uuid::from_u128(300),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: focus,
            to_id: neighbor,
            kind: "resolves_to".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: vec![Uuid::from_u128(10)],
            created_at: stamp(1),
            valid_from: None,
            valid_to: None,
        });
        let studio = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                entity_id: Some(focus),
                ..LineageStudioOptions::default()
            },
        )
        .expect("focus");
        assert_eq!(studio.focus_entity_id, Some(focus.to_string()));
        assert!(
            studio
                .dag
                .nodes
                .iter()
                .any(|node| node.id == format!("ent:{focus}"))
        );
        assert!(
            studio
                .dag
                .nodes
                .iter()
                .any(|node| node.id.starts_with("rel:"))
        );
        let unknown = build_lineage_studio(
            &data,
            &LineageStudioOptions {
                entity_id: Some(Uuid::from_u128(999)),
                ..LineageStudioOptions::default()
            },
        )
        .expect_err("missing");
        assert!(unknown.is_not_found());
    }

    #[test]
    fn does_not_mutate_investigation() {
        let data = seeded_case();
        let before = data.clone();
        let _ = build_lineage_studio(&data, &LineageStudioOptions::default()).expect("studio");
        assert_eq!(data, before);
    }
}
