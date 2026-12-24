//! Saved Views, Analytical Workspaces & Investigation Bookmarks Studio.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`]
//! (including V14 `saved_views`). This module applies optional bi-temporal
//! [`snapshot_as_of`] and marking-ceiling [`redact_investigation`] **before**
//! evaluating any saved OQL so above-ceiling entity ids and labels never appear
//! in counts, sample matches, or preview rows. Malformed OQL becomes a row-level
//! error; evaluation never panics.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Provenance, Timestamp};
use super::entity::Entity;
use super::marking::Marking;
use super::object_explorer::entity_admiralty_summary;
use super::oql::{OqlEvalContext, SavedView, evaluate_oql, parse_oql, stricter_marking};
use super::redaction::{RedactionCounts, effective_marking, redact_investigation};
use super::relationship::Relationship;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workspace::InvestigationData;

/// Envelope prefix stored in [`SavedView::description`] for Graph Canvas lenses.
pub const GRAPH_LENS_ENVELOPE_PREFIX: &str = "os-int:graph-lens-v1:";

/// Maximum sample matches attached to a studio library row.
pub const MAX_STUDIO_SAMPLE_MATCHES: usize = 8;

/// Kind taxonomy for saved views. Graph lenses reuse V14 rows with a typed envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewsStudioKind {
    Oql,
    GraphLens,
}

impl ViewsStudioKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Oql => "oql",
            Self::GraphLens => "graph_lens",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "oql" | "query" | "saved_view" | "bookmark" => Ok(Self::Oql),
            "graph_lens" | "lens" | "workspace" | "graph" | "analytical_workspace" => {
                Ok(Self::GraphLens)
            }
            other => Err(format!("unknown views studio kind {other:?}")),
        }
    }
}

/// OQL parse / evaluation status for one saved view. Never a panic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewsStudioValidationStatus {
    Ok,
    Warning,
    Error,
}

impl ViewsStudioValidationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// COL / EXT / ANL / AI mix over a match set. Analytical provenance stays under ANL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewsStudioProvenanceMix {
    #[serde(rename = "COL")]
    pub collected: u64,
    #[serde(rename = "EXT")]
    pub external: u64,
    #[serde(rename = "ANL")]
    pub analyst: u64,
    #[serde(rename = "AI")]
    pub agent: u64,
}

impl ViewsStudioProvenanceMix {
    fn record(&mut self, provenance: Provenance) {
        match provenance {
            Provenance::Collected => self.collected += 1,
            Provenance::External => self.external += 1,
            Provenance::Analyst | Provenance::Analytical => self.analyst += 1,
            Provenance::Agent => self.agent += 1,
        }
    }
}

/// Locked safety posture advertised by every studio / preview payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewsStudioSafetyPosture {
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

impl ViewsStudioSafetyPosture {
    pub fn locked() -> Self {
        Self {
            passive_only: true,
            zero_writeback: true,
            tlp_enforced: true,
        }
    }
}

/// Summary KPIs for the Saved Views studio.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewsStudioKpis {
    pub total_saved_views: u64,
    pub oql_query_views: u64,
    pub graph_lens_views: u64,
    pub total_evaluated_matches: u64,
    pub views_with_errors: u64,
    pub views_with_warnings: u64,
    pub tlp_redacted_views: u64,
    pub tlp_redacted_entities: u64,
    pub tlp_redaction_total: u64,
}

/// Compact match sample for a library row. Labels come from the redacted snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewsStudioSampleMatch {
    pub entity_id: Uuid,
    pub label: String,
    pub kind: String,
    pub provenance: String,
}

/// One deterministically sorted library row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedViewStudioRow {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub query: String,
    pub kind: ViewsStudioKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_max_marking: Option<Marking>,
    pub tags: Vec<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub match_count: u64,
    pub sample_matches: Vec<ViewsStudioSampleMatch>,
    pub provenance_mix: ViewsStudioProvenanceMix,
    pub validation_status: ViewsStudioValidationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_message: Option<String>,
    pub exceeds_max_marking: bool,
}

/// Read-only studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewsStudioView {
    pub investigation_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    pub kpis: ViewsStudioKpis,
    pub views: Vec<SavedViewStudioRow>,
    pub redaction_counts: RedactionCounts,
    pub safety: ViewsStudioSafetyPosture,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Filters for [`build_views_studio`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewsStudioOptions {
    pub max_marking: Option<Marking>,
    pub kind: Option<ViewsStudioKind>,
    pub q: Option<String>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// One preview match with provenance, TLP, and NATO Admiralty grade.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewsStudioPreviewMatch {
    pub entity_id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub degree: usize,
    pub provenance: String,
    pub marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<String>,
    pub created_at: Timestamp,
}

/// Relationship whose endpoints both survived TLP redaction and matched the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewsStudioPreviewRelationship {
    pub id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub kind: String,
    pub provenance: String,
}

/// Read-only live evaluation of one saved view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewsStudioPreview {
    pub view: SavedView,
    pub kind: ViewsStudioKind,
    pub matches: Vec<ViewsStudioPreviewMatch>,
    pub relationships: Vec<ViewsStudioPreviewRelationship>,
    pub match_count: u64,
    pub provenance_mix: ViewsStudioProvenanceMix,
    pub validation_status: ViewsStudioValidationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    pub redaction_counts: RedactionCounts,
    pub exceeds_max_marking: bool,
    pub safety: ViewsStudioSafetyPosture,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Preview / filter failure that is safe to surface to API callers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewsStudioError {
    pub message: String,
    pub not_found: bool,
}

impl ViewsStudioError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: false,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: true,
        }
    }
}

impl std::fmt::Display for ViewsStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ViewsStudioError {}

/// True when the saved view is a Graph Canvas / Triad pinned lens envelope.
pub fn is_graph_lens_view(view: &SavedView) -> bool {
    view.description
        .trim_start()
        .starts_with(GRAPH_LENS_ENVELOPE_PREFIX)
}

/// Classifies a saved view without panicking on envelope JSON.
pub fn classify_saved_view(view: &SavedView) -> ViewsStudioKind {
    if is_graph_lens_view(view) {
        ViewsStudioKind::GraphLens
    } else {
        ViewsStudioKind::Oql
    }
}

/// Parses an optional studio `kind` query value.
pub fn parse_views_studio_kind(raw: Option<&str>) -> Result<Option<ViewsStudioKind>, String> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => ViewsStudioKind::parse(value).map(Some),
    }
}

/// Builds the read-only studio. Applies `as_of` then TLP redaction before evaluation.
pub fn build_views_studio(
    data: &InvestigationData,
    options: &ViewsStudioOptions,
) -> ViewsStudioView {
    let prepared = prepare_visible_data(data, options.as_of, options.known_at, options.max_marking);
    let visible = prepared.data;
    let redaction_counts = prepared.counts;
    let needle = options
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());

    let mut tlp_redacted_views = 0_u64;
    let mut rows = Vec::new();
    for view in &data.saved_views {
        if view_exceeds_ceiling(view, options.max_marking) {
            tlp_redacted_views += 1;
            continue;
        }
        let row = evaluate_studio_row(&visible, view, options.max_marking, options.known_at);
        if let Some(kind) = options.kind
            && row.kind != kind
        {
            continue;
        }
        if let Some(needle) = needle.as_deref()
            && !row_matches_query(&row, needle)
        {
            continue;
        }
        rows.push(row);
    }
    rows.sort_by_key(|row| (row.name.to_ascii_lowercase(), row.name.clone(), row.id));

    let mut kpis = ViewsStudioKpis {
        tlp_redacted_views,
        tlp_redacted_entities: redaction_counts.entities,
        tlp_redaction_total: redaction_counts.total(),
        ..ViewsStudioKpis::default()
    };
    for row in &rows {
        kpis.total_saved_views += 1;
        match row.kind {
            ViewsStudioKind::Oql => kpis.oql_query_views += 1,
            ViewsStudioKind::GraphLens => kpis.graph_lens_views += 1,
        }
        kpis.total_evaluated_matches += row.match_count;
        match row.validation_status {
            ViewsStudioValidationStatus::Error => kpis.views_with_errors += 1,
            ViewsStudioValidationStatus::Warning => kpis.views_with_warnings += 1,
            ViewsStudioValidationStatus::Ok => {}
        }
    }

    ViewsStudioView {
        investigation_id: data.investigation.id,
        max_marking: options.max_marking,
        kpis,
        views: rows,
        redaction_counts,
        safety: ViewsStudioSafetyPosture::locked(),
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    }
}

/// Live read-only preview of one saved view under the active TLP ceiling.
pub fn preview_saved_view(
    data: &InvestigationData,
    view: &SavedView,
    max_marking: Option<Marking>,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<ViewsStudioPreview, ViewsStudioError> {
    if known_at.is_some() && as_of.is_none() {
        return Err(ViewsStudioError::bad_request("known_at requires as_of"));
    }
    if view_exceeds_ceiling(view, max_marking) {
        return Err(ViewsStudioError::not_found(format!(
            "saved view {:?} is withheld under the active marking ceiling",
            view.name
        )));
    }
    let ceiling = stricter_marking(view.default_max_marking, max_marking);
    let prepared = prepare_visible_data(data, as_of, known_at, ceiling);
    let visible = prepared.data;
    let evaluation = evaluate_view_query(&visible, view, known_at);
    let entities_by_id: HashMap<Uuid, &Entity> = visible
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut matches = Vec::new();
    let mut provenance_mix = ViewsStudioProvenanceMix::default();
    let mut matched_ids = HashSet::new();
    for oql_match in &evaluation.matches {
        let Some(entity) = entities_by_id.get(&oql_match.entity_id) else {
            continue;
        };
        if entity_exceeds_ceiling(entity, visible.investigation.marking, ceiling) {
            continue;
        }
        provenance_mix.record(entity.provenance);
        matched_ids.insert(entity.id);
        let admiralty =
            entity_admiralty_summary(&visible, entity.id, &visible.property_assertions).strongest;
        matches.push(ViewsStudioPreviewMatch {
            entity_id: entity.id,
            reference: entity.short_ref().to_string(),
            kind: entity.kind.as_str().to_string(),
            value: entity.value.clone(),
            label: entity.display_name().to_string(),
            degree: oql_match.degree,
            provenance: provenance_badge(entity.provenance).to_string(),
            marking: effective_marking(visible.investigation.marking, entity.marking()),
            admiralty,
            created_at: entity.created_at,
        });
    }
    matches.sort_by_key(|row| (row.label.to_ascii_lowercase(), row.entity_id));
    let mut relationships = preview_relationships(&visible.relationships, &matched_ids);
    relationships.sort_by_key(|row| (row.kind.clone(), row.id));

    Ok(ViewsStudioPreview {
        view: view.clone(),
        kind: classify_saved_view(view),
        match_count: matches.len() as u64,
        matches,
        relationships,
        provenance_mix,
        validation_status: evaluation.status,
        validation_message: evaluation.message,
        max_marking: ceiling,
        as_of,
        redaction_counts: prepared.counts,
        exceeds_max_marking: false,
        safety: ViewsStudioSafetyPosture::locked(),
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    })
}

struct PreparedData {
    data: InvestigationData,
    counts: RedactionCounts,
}

struct ViewEvaluation {
    matches: Vec<super::oql::OqlMatch>,
    status: ViewsStudioValidationStatus,
    message: Option<String>,
}

fn prepare_visible_data(
    data: &InvestigationData,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
    ceiling: Option<Marking>,
) -> PreparedData {
    let snapshotted = match as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, known_at)),
        None => data.clone(),
    };
    match ceiling {
        Some(marking) => {
            let (redacted, manifest) = redact_investigation(&snapshotted, marking);
            PreparedData {
                data: redacted,
                counts: manifest.counts,
            }
        }
        None => PreparedData {
            data: snapshotted,
            counts: RedactionCounts::default(),
        },
    }
}

fn view_exceeds_ceiling(view: &SavedView, ceiling: Option<Marking>) -> bool {
    match (view.default_max_marking, ceiling) {
        (Some(marking), Some(ceiling)) => marking.exceeds(ceiling),
        _ => false,
    }
}

fn entity_exceeds_ceiling(entity: &Entity, case: Marking, ceiling: Option<Marking>) -> bool {
    match ceiling {
        Some(ceiling) => effective_marking(case, entity.marking()).exceeds(ceiling),
        None => false,
    }
}

fn evaluate_studio_row(
    visible: &InvestigationData,
    view: &SavedView,
    ceiling: Option<Marking>,
    known_at: Option<Timestamp>,
) -> SavedViewStudioRow {
    let evaluation = evaluate_view_query(visible, view, known_at);
    let entities_by_id: HashMap<Uuid, &Entity> = visible
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut provenance_mix = ViewsStudioProvenanceMix::default();
    let mut sample_matches = Vec::new();
    let mut match_count = 0_u64;
    for oql_match in &evaluation.matches {
        let Some(entity) = entities_by_id.get(&oql_match.entity_id) else {
            continue;
        };
        if entity_exceeds_ceiling(entity, visible.investigation.marking, ceiling) {
            continue;
        }
        match_count += 1;
        provenance_mix.record(entity.provenance);
        if sample_matches.len() < MAX_STUDIO_SAMPLE_MATCHES {
            sample_matches.push(ViewsStudioSampleMatch {
                entity_id: entity.id,
                label: entity.display_name().to_string(),
                kind: entity.kind.as_str().to_string(),
                provenance: provenance_badge(entity.provenance).to_string(),
            });
        }
    }
    SavedViewStudioRow {
        id: view.id,
        name: view.name.clone(),
        description: view.description.clone(),
        query: view.query.clone(),
        kind: classify_saved_view(view),
        marking: view.default_max_marking,
        default_max_marking: view.default_max_marking,
        tags: view_tags(view),
        created_at: view.created_at,
        updated_at: view.updated_at,
        match_count,
        sample_matches,
        provenance_mix,
        validation_status: evaluation.status,
        validation_message: evaluation.message,
        exceeds_max_marking: false,
    }
}

fn evaluate_view_query(
    visible: &InvestigationData,
    view: &SavedView,
    known_at: Option<Timestamp>,
) -> ViewEvaluation {
    match parse_oql(&view.query) {
        Err(error) => ViewEvaluation {
            matches: Vec::new(),
            status: ViewsStudioValidationStatus::Error,
            message: Some(error.to_string()),
        },
        Ok(parsed) => match evaluate_oql(visible, &parsed, OqlEvalContext { known_at }) {
            Err(error) => ViewEvaluation {
                matches: Vec::new(),
                status: ViewsStudioValidationStatus::Warning,
                message: Some(error.to_string()),
            },
            Ok(matches) => ViewEvaluation {
                matches,
                status: ViewsStudioValidationStatus::Ok,
                message: None,
            },
        },
    }
}

fn row_matches_query(row: &SavedViewStudioRow, needle: &str) -> bool {
    row.name.to_ascii_lowercase().contains(needle)
        || row.description.to_ascii_lowercase().contains(needle)
        || row.query.to_ascii_lowercase().contains(needle)
        || row.kind.as_str().contains(needle)
}

fn view_tags(view: &SavedView) -> Vec<String> {
    let mut tags = vec![classify_saved_view(view).as_str().to_string()];
    if let Some(marking) = view.default_max_marking {
        tags.push(marking.as_str().to_string());
    }
    tags.sort_by_key(|tag| tag.clone());
    tags
}

fn provenance_badge(provenance: Provenance) -> &'static str {
    provenance.badge()
}

fn preview_relationships(
    relationships: &[Relationship],
    matched_ids: &HashSet<Uuid>,
) -> Vec<ViewsStudioPreviewRelationship> {
    relationships
        .iter()
        .filter(|relationship| {
            matched_ids.contains(&relationship.from_id) && matched_ids.contains(&relationship.to_id)
        })
        .map(|relationship| ViewsStudioPreviewRelationship {
            id: relationship.id,
            from_id: relationship.from_id,
            to_id: relationship.to_id,
            kind: relationship.kind.clone(),
            provenance: provenance_badge(relationship.provenance).to_string(),
        })
        .collect()
}

/// Serializes a studio payload to JSON for leak tests. Never panics.
pub fn studio_json_for_leak_check(view: &ViewsStudioView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

/// Serializes a preview payload to JSON for leak tests. Never panics.
pub fn preview_json_for_leak_check(preview: &ViewsStudioPreview) -> String {
    serde_json::to_string(preview).unwrap_or_else(|_| String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        EntityKind, Fields, Investigation, InvestigationData, OBJECT_MARKING_FIELD, Provenance, now,
    };

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "views-studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: now(),
            updated_at: now(),
        })
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        marking: &str,
        provenance: Provenance,
    ) -> Entity {
        let mut fields = Fields::new();
        if !marking.is_empty() {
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
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn view(
        data: &InvestigationData,
        seq: u128,
        name: &str,
        query: &str,
        description: &str,
        marking: Option<Marking>,
    ) -> SavedView {
        SavedView {
            id: Uuid::from_u128(seq),
            investigation_id: data.investigation.id,
            name: name.into(),
            description: description.into(),
            query: query.into(),
            default_max_marking: marking,
            created_at: now(),
            updated_at: now(),
        }
    }

    #[test]
    fn studio_redacts_before_counting_and_never_leaks_above_ceiling_labels() {
        let mut data = empty_case(Marking::Unmarked);
        data.entities.push(entity(
            &data,
            1,
            "clear.example",
            "tlp:clear",
            Provenance::Collected,
        ));
        data.entities.push(entity(
            &data,
            2,
            "red.example",
            "tlp:red",
            Provenance::Collected,
        ));
        data.saved_views.push(view(
            &data,
            10,
            "domains",
            "kind = domain",
            "all domains",
            None,
        ));
        data.saved_views.push(view(
            &data,
            11,
            "secret-red",
            "kind = domain",
            "above ceiling",
            Some(Marking::TlpRed),
        ));
        let studio = build_views_studio(
            &data,
            &ViewsStudioOptions {
                max_marking: Some(Marking::TlpClear),
                ..ViewsStudioOptions::default()
            },
        );
        assert_eq!(studio.kpis.total_saved_views, 1);
        assert_eq!(studio.kpis.tlp_redacted_views, 1);
        assert_eq!(studio.views[0].match_count, 1);
        assert_eq!(studio.views[0].sample_matches[0].label, "clear.example");
        let encoded = studio_json_for_leak_check(&studio);
        assert!(!encoded.contains("red.example"));
        assert!(!encoded.contains(&Uuid::from_u128(102).to_string()));
        assert!(!encoded.contains("secret-red"));
        assert!(studio.passive_only && studio.zero_writeback && studio.tlp_enforced);
    }

    #[test]
    fn malformed_oql_is_a_row_error_and_does_not_panic() {
        let mut data = empty_case(Marking::Unmarked);
        data.saved_views
            .push(view(&data, 3, "broken", "kind = domian", "", None));
        let studio = build_views_studio(&data, &ViewsStudioOptions::default());
        assert_eq!(studio.views.len(), 1);
        assert_eq!(
            studio.views[0].validation_status,
            ViewsStudioValidationStatus::Error
        );
        assert_eq!(studio.kpis.views_with_errors, 1);
        assert_eq!(studio.views[0].match_count, 0);
    }

    #[test]
    fn rows_are_sorted_deterministically_by_name_then_id() {
        let mut data = empty_case(Marking::Unmarked);
        data.saved_views
            .push(view(&data, 30, "zeta", "kind = domain", "", None));
        data.saved_views
            .push(view(&data, 20, "Alpha", "kind = domain", "", None));
        data.saved_views
            .push(view(&data, 10, "alpha", "kind = ip", "", None));
        let studio = build_views_studio(&data, &ViewsStudioOptions::default());
        let names: Vec<&str> = studio.views.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "alpha", "zeta"]);
        let again = build_views_studio(&data, &ViewsStudioOptions::default());
        assert_eq!(studio.views, again.views);
    }

    #[test]
    fn preview_redacts_matches_and_withholds_above_ceiling_views() {
        let mut data = empty_case(Marking::Unmarked);
        data.entities.push(entity(
            &data,
            1,
            "clear.example",
            "tlp:clear",
            Provenance::Analyst,
        ));
        data.entities.push(entity(
            &data,
            2,
            "red.example",
            "tlp:red",
            Provenance::Agent,
        ));
        let visible = view(&data, 10, "domains", "kind = domain", "", None);
        let withheld = view(
            &data,
            11,
            "secret-red",
            "kind = domain",
            "",
            Some(Marking::TlpRed),
        );
        let preview = preview_saved_view(&data, &visible, Some(Marking::TlpClear), None, None)
            .expect("preview");
        assert_eq!(preview.match_count, 1);
        assert_eq!(preview.matches[0].label, "clear.example");
        assert_eq!(preview.matches[0].provenance, "ANL");
        let encoded = preview_json_for_leak_check(&preview);
        assert!(!encoded.contains("red.example"));
        let err = preview_saved_view(&data, &withheld, Some(Marking::TlpClear), None, None)
            .expect_err("withheld");
        assert!(err.not_found);
        assert!(!err.message.contains("red.example"));
    }

    #[test]
    fn kind_and_search_filters_keep_graph_lenses_distinct() {
        let mut data = empty_case(Marking::Unmarked);
        data.saved_views
            .push(view(&data, 1, "domains", "kind = domain", "oql", None));
        data.saved_views.push(view(
            &data,
            2,
            "canvas",
            "degree >= 0",
            "os-int:graph-lens-v1:{}",
            None,
        ));
        let lenses = build_views_studio(
            &data,
            &ViewsStudioOptions {
                kind: Some(ViewsStudioKind::GraphLens),
                ..ViewsStudioOptions::default()
            },
        );
        assert_eq!(lenses.views.len(), 1);
        assert_eq!(lenses.views[0].kind, ViewsStudioKind::GraphLens);
        let searched = build_views_studio(
            &data,
            &ViewsStudioOptions {
                q: Some("domain".into()),
                ..ViewsStudioOptions::default()
            },
        );
        assert_eq!(searched.views.len(), 1);
        assert_eq!(searched.views[0].name, "domains");
    }
}
