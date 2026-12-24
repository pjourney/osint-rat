//! Interoperability exporters: STIX 2.1, GraphML, CSV graph views, offline HTML dossiers.
//!
//! Pure serializers over a prepared investigation snapshot. No SQLite I/O, no schema migration,
//! and no archive Format 5 changes. Every format shares the same pre-export pipeline:
//! optional bi-temporal `as_of`, optional marking-ceiling redaction, absorbed-entity exclusion,
//! deterministic ordering, and graph analytics enrichment.

mod csv;
mod escape;
mod graphml;
mod html;

use std::collections::{BTreeMap, HashSet};

use uuid::Uuid;

use crate::ingest::export_stix_bundle_with_redaction;
use crate::model::{
    AdmiraltyRating, CentralitySort, CommunityReport, Confidence, Entity, InvestigationData,
    Marking, PageRankParams, RedactionManifest, Relationship, TemporalQuery, centrality_report,
    detect_communities, redact_investigation, snapshot_as_of,
};

pub use csv::{render_csv_edges, render_csv_nodes};
pub use escape::{escape_csv_field, escape_html, escape_xml};
pub use graphml::render_graphml;
pub use html::render_html_dossier;

/// Supported interoperability export formats (archive/geojson stay on the CLI/API separately).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Stix,
    GraphMl,
    CsvNodes,
    CsvEdges,
    Html,
}

impl ExportFormat {
    /// Parses CLI/API format tokens (`stix`, `graphml`, `csv-nodes`, `csv_edges`, `html`, …).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "stix" | "stix2" | "stix2.1" => Some(Self::Stix),
            "graphml" | "graph-ml" => Some(Self::GraphMl),
            "csv-nodes" | "csvnodes" | "nodes-csv" => Some(Self::CsvNodes),
            "csv-edges" | "csvedges" | "edges-csv" => Some(Self::CsvEdges),
            "html" | "dossier" => Some(Self::Html),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stix => "stix",
            Self::GraphMl => "graphml",
            Self::CsvNodes => "csv-nodes",
            Self::CsvEdges => "csv-edges",
            Self::Html => "html",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Stix => "application/stix+json;version=2.1",
            Self::GraphMl => "application/graphml+xml",
            Self::CsvNodes | Self::CsvEdges => "text/csv; charset=utf-8",
            Self::Html => "text/html; charset=utf-8",
        }
    }

    pub fn default_extension(self) -> &'static str {
        match self {
            Self::Stix => "json",
            Self::GraphMl => "graphml",
            Self::CsvNodes | Self::CsvEdges => "csv",
            Self::Html => "html",
        }
    }
}

/// Options for the shared pre-export pipeline.
#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    pub max_marking: Option<Marking>,
    pub as_of: Option<TemporalQuery>,
}

/// Graph metrics attached to a prepared export (deterministic; pure).
#[derive(Clone, Debug)]
pub struct ExportAnalytics {
    pub pagerank: BTreeMap<Uuid, f64>,
    pub betweenness: BTreeMap<Uuid, f64>,
    pub k_core: BTreeMap<Uuid, usize>,
    pub community: BTreeMap<Uuid, usize>,
}

impl ExportAnalytics {
    pub fn empty() -> Self {
        Self {
            pagerank: BTreeMap::new(),
            betweenness: BTreeMap::new(),
            k_core: BTreeMap::new(),
            community: BTreeMap::new(),
        }
    }
}

/// Snapshot ready for any serializer: redacted, de-absorbed, sorted, analytics attached.
#[derive(Clone, Debug)]
pub struct PreparedExport {
    pub data: InvestigationData,
    pub redaction: Option<RedactionManifest>,
    pub analytics: ExportAnalytics,
}

/// Runs the mandatory shared pre-export pipeline.
pub fn prepare_export(data: &InvestigationData, options: &ExportOptions) -> PreparedExport {
    let mut snapshot = match options.as_of {
        Some(query) => snapshot_as_of(data, query),
        None => data.clone(),
    };
    let redaction = match options.max_marking {
        Some(ceiling) => {
            let (redacted, manifest) = redact_investigation(&snapshot, ceiling);
            snapshot = redacted;
            Some(manifest)
        }
        None => None,
    };
    exclude_absorbed(&mut snapshot);
    sort_collections(&mut snapshot);
    let analytics = compute_analytics(&snapshot);
    PreparedExport {
        data: snapshot,
        redaction,
        analytics,
    }
}

/// Renders one interoperability format from a prepared snapshot.
pub fn render_export(prepared: &PreparedExport, format: ExportFormat) -> String {
    match format {
        ExportFormat::Stix => {
            let bundle =
                export_stix_bundle_with_redaction(&prepared.data, prepared.redaction.as_ref());
            serde_json::to_string_pretty(&bundle).unwrap_or_else(|_| "{}".into())
        }
        ExportFormat::GraphMl => render_graphml(prepared),
        ExportFormat::CsvNodes => render_csv_nodes(prepared),
        ExportFormat::CsvEdges => render_csv_edges(prepared),
        ExportFormat::Html => render_html_dossier(prepared),
    }
}

/// Convenience: prepare then render in one call.
pub fn export_investigation(
    data: &InvestigationData,
    options: &ExportOptions,
    format: ExportFormat,
) -> (String, Option<RedactionManifest>) {
    let prepared = prepare_export(data, options);
    let body = render_export(&prepared, format);
    (body, prepared.redaction)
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
    for event in &mut data.events {
        event
            .entity_ids
            .retain(|entity_id| !absorbed.contains(entity_id));
    }
}

fn sort_collections(data: &mut InvestigationData) {
    data.entities.sort_by_key(|entity| entity.id);
    data.relationships
        .sort_by_key(|relationship| relationship.id);
    data.findings.sort_by_key(|finding| finding.id);
    data.notes.sort_by_key(|note| note.id);
    data.events.sort_by_key(|event| event.id);
    data.sources.sort_by_key(|source| source.id);
    data.hypotheses.sort_by_key(|hypothesis| hypothesis.id);
    data.hypothesis_evidence.sort_by_key(|link| link.id);
    data.property_assertions
        .sort_by_key(|assertion| assertion.id);
    data.pages.sort_by_key(|page| page.id);
    data.artifacts.sort_by_key(|artifact| artifact.id);
    data.timeline.sort_by_key(|event| event.id);
    data.audit.sort_by_key(|entry| entry.seq);
}

fn compute_analytics(data: &InvestigationData) -> ExportAnalytics {
    let Ok(centrality) = centrality_report(
        data,
        PageRankParams::default(),
        CentralitySort::PageRank,
        None,
    ) else {
        return ExportAnalytics::empty();
    };
    let communities: CommunityReport = detect_communities(data, None);
    let mut pagerank = BTreeMap::new();
    let mut betweenness = BTreeMap::new();
    let mut k_core = BTreeMap::new();
    for entity in &centrality.entities {
        pagerank.insert(entity.entity_id, entity.pagerank);
        betweenness.insert(entity.entity_id, entity.betweenness);
        k_core.insert(entity.entity_id, entity.core_number);
    }
    let mut community = BTreeMap::new();
    for group in &communities.communities {
        for member in &group.members {
            community.insert(*member, group.id);
        }
    }
    ExportAnalytics {
        pagerank,
        betweenness,
        k_core,
        community,
    }
}

pub(crate) fn confidence_weight(confidence: Confidence) -> f64 {
    match confidence {
        Confidence::Confirmed => 1.0,
        Confidence::High => 0.8,
        Confidence::Medium => 0.5,
        Confidence::Low => 0.25,
        Confidence::Unknown => 0.1,
    }
}

pub(crate) fn entity_admiralty(
    data: &InvestigationData,
    entity: &Entity,
) -> Option<AdmiraltyRating> {
    data.property_assertions
        .iter()
        .filter(|assertion| assertion.entity_id == entity.id)
        .filter_map(|assertion| assertion.admiralty)
        .max_by_key(|rating| (rating.reliability.rank(), rating.credibility.rank()))
}

pub(crate) fn relationship_marking(
    data: &InvestigationData,
    relationship: &Relationship,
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

pub(crate) fn marking_label(marking: Marking) -> &'static str {
    marking.label()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Entity, EntityKind, Fields, Investigation, OBJECT_MARKING_FIELD, Provenance, Relationship,
        now,
    };

    const CANARY_RED: &str = "CANARY_RED_EXPORT_99";

    fn fixture() -> InvestigationData {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Export fixture".into(),
            description: "desc".into(),
            tags: vec!["ops".into()],
            marking: Marking::TlpClear,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let mut red_fields = Fields::new();
        red_fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities = vec![
            Entity {
                id: Uuid::from_u128(10),
                investigation_id: data.investigation.id,
                seq: 1,
                kind: EntityKind::Domain,
                value: "clear.example".into(),
                label: "Clear".into(),
                notes: String::new(),
                provenance: Provenance::Collected,
                fields: Fields::new(),
                source_ids: Vec::new(),
                created_at: timestamp,
                updated_at: timestamp,
            },
            Entity {
                id: Uuid::from_u128(11),
                investigation_id: data.investigation.id,
                seq: 2,
                kind: EntityKind::Domain,
                value: CANARY_RED.into(),
                label: format!("Secret {CANARY_RED}"),
                notes: String::new(),
                provenance: Provenance::Analyst,
                fields: red_fields,
                source_ids: Vec::new(),
                created_at: timestamp,
                updated_at: timestamp,
            },
        ];
        data.relationships = vec![Relationship {
            id: Uuid::from_u128(20),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: Uuid::from_u128(10),
            to_id: Uuid::from_u128(11),
            kind: "mentions".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            valid_from: None,
            valid_to: None,
        }];
        data
    }

    #[test]
    fn marking_ceiling_isolates_all_formats() {
        let input = fixture();
        let options = ExportOptions {
            max_marking: Some(Marking::TlpGreen),
            as_of: None,
        };
        for format in [
            ExportFormat::Stix,
            ExportFormat::GraphMl,
            ExportFormat::CsvNodes,
            ExportFormat::CsvEdges,
            ExportFormat::Html,
        ] {
            let (body, manifest) = export_investigation(&input, &options, format);
            assert!(!body.contains(CANARY_RED), "{:?} leaked red canary", format);
            assert!(
                !body.contains(&Uuid::from_u128(11).to_string()),
                "{:?} leaked red entity id",
                format
            );
            if format != ExportFormat::CsvEdges {
                assert!(body.contains("clear.example"), "{:?} dropped clear", format);
            } else {
                // The only edge touched the red entity and is stripped; survivors still omit red ids.
                assert!(body.starts_with("id,from_id,to_id,kind"));
            }
            assert_eq!(
                manifest.as_ref().map(|item| item.max_marking),
                Some(Marking::TlpGreen)
            );
        }
    }

    #[test]
    fn repeated_runs_are_byte_identical() {
        let input = fixture();
        let options = ExportOptions::default();
        for format in [
            ExportFormat::Stix,
            ExportFormat::GraphMl,
            ExportFormat::CsvNodes,
            ExportFormat::CsvEdges,
            ExportFormat::Html,
        ] {
            let first = export_investigation(&input, &options, format).0;
            let second = export_investigation(&input, &options, format).0;
            assert_eq!(first, second, "{:?} not deterministic", format);
        }
    }

    #[test]
    fn parse_format_tokens() {
        assert_eq!(ExportFormat::parse("stix2.1"), Some(ExportFormat::Stix));
        assert_eq!(
            ExportFormat::parse("csv_nodes"),
            Some(ExportFormat::CsvNodes)
        );
        assert_eq!(ExportFormat::parse("GRAPHML"), Some(ExportFormat::GraphMl));
        assert_eq!(ExportFormat::parse("archive"), None);
    }
}
