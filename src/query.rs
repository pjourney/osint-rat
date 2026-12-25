//! Scriptable read + Action propose helpers shared by the CLI and the HTTP API.
//!
//! Writes that change the ontology go through pending [`crate::model::AgentAction`]s.
//! This module never silently accepts them. Explicit analyst approve/reject applies
//! store-side Actions only after a confirmed request.

use color_eyre::eyre::{Result, bail, eyre};
use serde::Serialize;
use uuid::Uuid;

use crate::model::{
    AbsorbedEntitySnapshot, AgentAction, ArchiveExportPreview, ArchiveImportCommitReport,
    ArchiveImportPreview, ArchiveObjectCounts, AuditChainHealth, AuditChainStatus, AuditKind,
    AuditStudioError, AuditStudioOptions, AuditStudioView, BlueprintApplyOptions,
    BlueprintApplyReport, BlueprintComponentKind, BlueprintError, BlueprintPlanItem,
    BlueprintStudioView, BridgesReport, BuiltNotebookExport, CaseAuditChainStatus,
    CaseOperationalSummary, CasePortfolioRow, CaseStudioDoctor, CaseStudioKpis,
    CaseStudioSafetyPosture, CaseStudioView, CaseTimelineOptions, CaseTimelineReport,
    CentralityReport, CentralitySort, ChangedProperty, CoOccurrenceOptions, CoOccurrenceReport,
    CollectorSnapshot, CollectorSnapshotFilter, CollectorStudioOptions, CollectorStudioView,
    CommonNeighborsReport, CommunityReport, CompareEntitiesSpec, CompareEntitiesView, CompareError,
    ComponentsReport, Confidence, CustodyAuditReportView, CustodyReleaseFormat, CyclesOptions,
    CyclesReport, DEFAULT_MAX_HOPS, DEFAULT_MAX_PATHS, DEFAULT_MIN_CASES,
    DEFAULT_RECENT_ACTIVITY_LIMIT, DeltaError, Dossier360Error, Dossier360Options, Dossier360View,
    DossierComposeResult, DossierExportError, DossierExportView, DossierFormat, DossierRequest,
    EgoDiffOptions, EgoDiffReport, Entity, EntityKind, EntityMergeRecord, EntityMergeStatus,
    Fields, GraphWorkbenchQuery, GraphWorkbenchStamp, GraphWorkbenchView, HealthStudioError,
    HealthStudioSpec, InvestigationData, LineageStudioError, LineageStudioOptions,
    LineageStudioView, LinkPredictError, LinkPredictOptions, LinkPredictionReport,
    MAX_RECENT_ACTIVITY_LIMIT, Marking, MatchEvidence, MotifError, MotifsOptions, MotifsReport,
    NotebookDocumentInput, NotebookPreviewView, NotebookRequest, ObjectExplorerPivotSummary,
    ObjectExplorerView, ObjectView, OntologyHealthView, OntologySchema, OperationsKpis,
    OperationsOverviewView, OqlEvalContext, OqlMatch, PageKind, PageRankParams, PathDirection,
    PathfindingError, PathfindingSpec, PathfindingView, PatternOfLifeOptions, PatternOfLifeReport,
    PivotLookupReport, PivotMatrixReport, PivotOptions, PivotReport, PortfolioMatrixView,
    PortfolioSort, PortfolioVisibleCase, PropertyConflict, Proposal, ProposalStatus,
    ProposalStudioOptions, ProposalStudioView, Provenance, RecentAuditActivityItem,
    RedactionCounts, RedactionManifest, RefKind, Relationship, ReleaseExportView,
    ReleasePreviewView, ResolutionStudioOptions, ResolutionStudioView,
    STUDIO_ARCHIVE_FORMAT_VERSION, SavedView, SchemaConformanceReport, SchemaValidationOptions,
    SearchAroundQuery, SearchAroundResult, SearchItemKind, ShortestPathsReport,
    SidecarManifestValidationReport, SignatureVerifyView, SnapshotDelta, SnapshotDeltaOptions,
    TemporalAxis, TemporalQuery, TemporalReplayError, TemporalReplaySpec, TemporalReplayView,
    Timestamp, UnmergeResult, ViewsStudioOptions, ViewsStudioPreview, ViewsStudioView,
    VisualQueryError, VisualQueryResultView, VisualQuerySpec, WatchCondition,
    WatchEvaluationReport, WorkbenchLayoutsOptions, WorkbenchLayoutsView, Workspace,
    archive_payload_sha256_hex, blueprint_apply_report, build_audit_studio, build_blueprint_studio,
    build_case_timeline, build_dossier_360, build_dossier_export_payload, build_graph_workbench,
    build_intelligence_dossier, build_lineage_studio, build_match_query,
    build_notebook_export as compose_notebook_export, build_notebook_preview,
    build_object_explorer_for_entity, build_portfolio_matrix, build_schema_conformance_report,
    canonical_blueprint_slug, case_exceeds_release_ceiling, case_overlaps, centrality_report,
    co_occurrence_report, common_neighbors, connected_components, cross_case_matrix,
    cross_case_overlaps, custody_audit_report_view, detect_communities, detect_cycles,
    detect_motifs, detect_property_conflicts, diff_graph_as_of, diff_snapshot, dossier_filename,
    ego_diff, evaluate_oql, find_bridges_and_articulations, list_collector_snapshots,
    marking_from_fields, merge_blueprint_schema, original_audit_chain_ok, parse_oql,
    pattern_of_life_report, payload_sha256_hex, pivot_lookup, plan_blueprint_apply,
    predict_missing_links, preview_saved_view, redact_investigation, release_filename,
    release_preview_view, run_visual_query, search_around, shortest_paths, signature_verify_view,
    snapshot_as_of, stricter_marking, suggest_resolutions, summarize_pivot_for_case,
    tlp_distribution, validate_batch_decide, validate_investigation_schema, verify_audit_chain,
};
pub use crate::model::{
    AchSensitivityError, AchSensitivitySpec, AchSensitivityView, AchSimulateSpec, AchSimulateView,
    build_ach_sensitivity, simulate_ach_scenario, validate_ach_sensitivity_spec,
    validate_ach_simulate_request,
};
pub use crate::model::{
    AssertionConflictError, AssertionConflictResolveSpec, AssertionConflictResolveView,
    AssertionConflictStudioSpec, AssertionConflictStudioView, build_assertion_conflict_studio,
    mark_assertion_conflict_applied, plan_assertion_conflict_resolve,
    validate_assertion_conflict_resolve_request, validate_assertion_conflict_studio_spec,
};
use crate::model::{BatchDecideOutcome, BatchDecideOutcomeStatus, BatchDecideReport};
pub use crate::model::{
    BulkTriageCounts, BulkTriageError, BulkTriageFieldDiff, BulkTriageItemDiff,
    BulkTriageOperation, BulkTriagePlan, BulkTriageRequest, BulkTriageSpec, BulkTriageView,
    MAX_BULK_TRIAGE_PAYLOAD_BYTES, mark_bulk_triage_applied, plan_bulk_triage,
    validate_bulk_triage_request,
};
pub use crate::model::{
    CaseCompareError, CaseCompareSpec, CaseCompareView, build_case_compare, reject_self_comparison,
    validate_case_compare_spec,
};
pub use crate::model::{
    EvidenceVaultError, EvidenceVaultSpec, EvidenceVaultView, build_evidence_vault,
    validate_evidence_vault_spec,
};
pub use crate::model::{
    RelationshipStudioError, RelationshipStudioSpec, RelationshipStudioView,
    build_relationship_studio, validate_relationship_studio_spec,
};
use crate::model::{enforce_archive_payload_cap, provenance_breakdown};
use crate::storage::{
    DEFAULT_GLOBAL_SEARCH_LIMIT, MAX_GLOBAL_SEARCH_LIMIT, NewFinding, NewPage, PLAYBOOK_AGENT_NAME,
    SearchOptions, SearchPage, Store,
};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Serialize)]
pub struct ObjectSummary {
    pub id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub provenance: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchAroundView {
    pub hops_used: u32,
    pub truncated: bool,
    pub uncapped_node_count: usize,
    pub uncapped_edge_count: usize,
    pub nodes: Vec<SearchAroundNodeView>,
    pub edges: Vec<SearchAroundEdgeView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchAroundNodeView {
    pub hop: u32,
    #[serde(flatten)]
    pub object: ObjectSummary,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchAroundEdgeView {
    pub id: Uuid,
    pub kind: String,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub from_ref: String,
    pub to_ref: String,
    pub discovered_at_hop: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolutionSuggestionView {
    pub score: u32,
    pub rule: String,
    pub reason: String,
    pub evidence: Vec<MatchEvidence>,
    pub conflicts: Vec<PropertyConflict>,
    pub entities: Vec<ObjectSummary>,
}

/// Enriched V17 merge ledger row for API / Merge Studio consumers.
///
/// Flattens [`EntityMergeRecord`] and adds derived `status`, survivor chip metadata, and
/// analyst-facing `actor` / `created_at` aliases. Never invents auto-merge state.
#[derive(Clone, Debug, Serialize)]
pub struct EntityMergeView {
    #[serde(flatten)]
    pub record: EntityMergeRecord,
    pub status: EntityMergeStatus,
    pub survivor: ObjectSummary,
    pub actor: String,
    pub created_at: Timestamp,
}

/// Result of an explicit pairwise merge via `POST …/merges`.
#[derive(Clone, Debug, Serialize)]
pub struct MergeEntitiesResult {
    pub merge: EntityMergeView,
    pub survivor: ObjectSummary,
}

/// Result of a safe unmerge with an enriched ledger row.
#[derive(Clone, Debug, Serialize)]
pub struct UnmergeEntitiesResult {
    pub merge: EntityMergeView,
    pub restored_entity: AbsorbedEntitySnapshot,
}

/// Parses a user-supplied `--kind` / `?kind=` filter. Typos are errors, not `Other`.
pub fn parse_entity_kind_filter(raw: &str) -> Result<EntityKind> {
    EntityKind::parse_known(raw).ok_or_else(|| {
        eyre!("unknown entity kind {raw:?}; use a built-in kind such as domain, ip, or email")
    })
}

pub fn list_objects(workspace: &Workspace, kind: Option<&EntityKind>) -> Vec<ObjectSummary> {
    workspace
        .visible_entities()
        .into_iter()
        .filter(|entity| kind.is_none_or(|wanted| entity.kind == *wanted))
        .map(|entity| {
            object_summary(
                workspace,
                entity.id,
                entity.kind.as_str(),
                &entity.value,
                entity.display_name(),
                entity.provenance.as_str(),
            )
        })
        .collect()
}

pub fn object_view_for_ref(store: &Store, investigation_id: Uuid, raw: &str) -> Result<ObjectView> {
    let data = store.load_investigation(investigation_id)?;
    let workspace = Workspace::new(data);
    let (kind, record_id) = store
        .resolve_record_ref(investigation_id, raw)?
        .ok_or_else(|| eyre!("no object {raw:?} in this investigation"))?;
    match kind {
        RefKind::Entity => {
            let entity = workspace
                .entity(record_id)
                .ok_or_else(|| eyre!("entity {raw} is missing"))?;
            Ok(ObjectView::for_entity(&workspace, entity))
        }
        RefKind::Page => {
            let page = workspace
                .page(record_id)
                .ok_or_else(|| eyre!("page {raw} is missing"))?;
            Ok(ObjectView::for_page(&workspace, page))
        }
        other => Err(eyre!(
            "{raw} is a {} reference; Object View needs an entity (E-n) or page (P-n)",
            other.prefix()
        )),
    }
}

/// Enriched Object Explorer panel for the Gotham Entity Inspector.
///
/// Additive fields on top of [`ObjectView`]: property assertion history with conflict flags,
/// entity-scoped Admiralty / corroboration, chronological events, and a TLP-isolated cross-case
/// pivot summary. No schema or archive bump.
pub fn object_explorer_view_for_ref(
    store: &Store,
    investigation_id: Uuid,
    raw: &str,
) -> Result<ObjectExplorerView> {
    let data = store.load_investigation(investigation_id)?;
    let workspace = Workspace::new(data);
    let (kind, record_id) = store
        .resolve_record_ref(investigation_id, raw)?
        .ok_or_else(|| eyre!("no object {raw:?} in this investigation"))?;
    match kind {
        RefKind::Entity => {
            let entity = workspace
                .entity(record_id)
                .ok_or_else(|| eyre!("entity {raw} is missing"))?
                .clone();
            let assertions = store.list_property_assertions(entity.id, true)?;
            let kind_filter = explorer_kind_filter(&entity.kind);
            let pivot = explorer_pivot_summary(
                store,
                investigation_id,
                &entity.value,
                kind_filter,
                workspace.data.investigation.marking,
            );
            Ok(build_object_explorer_for_entity(
                &workspace,
                entity.id,
                &assertions,
                pivot,
            ))
        }
        RefKind::Page => {
            let page = workspace
                .page(record_id)
                .ok_or_else(|| eyre!("page {raw} is missing"))?;
            if let Some(entity_id) = page.entity_id {
                let assertions = store.list_property_assertions(entity_id, true)?;
                let entity = workspace
                    .entity(entity_id)
                    .ok_or_else(|| eyre!("page entity {entity_id} is missing"))?;
                let kind_filter = explorer_kind_filter(&entity.kind);
                let pivot = explorer_pivot_summary(
                    store,
                    investigation_id,
                    &entity.value,
                    kind_filter,
                    workspace.data.investigation.marking,
                );
                let mut view =
                    build_object_explorer_for_entity(&workspace, entity_id, &assertions, pivot);
                view.object = ObjectView::for_page(&workspace, page);
                Ok(view)
            } else {
                Ok(ObjectExplorerView::from_object(ObjectView::for_page(
                    &workspace, page,
                )))
            }
        }
        other => Err(eyre!(
            "{raw} is a {} reference; Object Explorer needs an entity (E-n) or page (P-n)",
            other.prefix()
        )),
    }
}

fn explorer_kind_filter(kind: &EntityKind) -> Option<&str> {
    match kind {
        EntityKind::Other(_) | EntityKind::Unknown => None,
        other => Some(other.as_str()),
    }
}

fn explorer_pivot_summary(
    store: &Store,
    investigation_id: Uuid,
    value: &str,
    kind_filter: Option<&str>,
    ceiling: Marking,
) -> ObjectExplorerPivotSummary {
    match pivot_lookup_view(store, value, kind_filter, Some(ceiling)) {
        Ok(report) => {
            let occurrence_pairs: Vec<(Uuid, Uuid)> = report
                .occurrences
                .iter()
                .map(|occurrence| (occurrence.investigation_id, occurrence.entity_id))
                .collect();
            summarize_pivot_for_case(
                &report.value,
                kind_filter,
                investigation_id,
                report.case_count,
                &occurrence_pairs,
            )
        }
        Err(_) => ObjectExplorerPivotSummary {
            value: value.to_string(),
            kind: kind_filter.map(str::to_string),
            case_count: 1,
            other_case_count: 0,
            other_match_count: 0,
            has_cross_case_matches: false,
        },
    }
}

/// Parses `--kind` / `?kind=` for case-wide FTS search.
pub fn parse_search_item_kind(raw: &str) -> Result<SearchItemKind> {
    raw.parse().map_err(|error: String| eyre!(error))
}

/// Case-wide FTS5 search (entities, sources, findings, notes, events).
pub fn search_case_view(
    store: &Store,
    investigation_id: Uuid,
    query: &str,
    kind: Option<&str>,
    limit: Option<u32>,
    cursor: Option<&str>,
) -> Result<SearchPage> {
    let kind = match kind {
        Some(raw) if !raw.trim().is_empty() => Some(parse_search_item_kind(raw)?),
        _ => None,
    };
    store.search_case(
        investigation_id,
        query,
        SearchOptions {
            kind,
            limit,
            cursor,
        },
    )
}

/// One TLP-isolated hit from workspace-wide FTS5 search.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GlobalSearchHit {
    pub investigation_id: Uuid,
    pub investigation_name: String,
    pub investigation_marking: Marking,
    pub record_kind: SearchItemKind,
    pub record_id: Uuid,
    pub title: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    pub marking: Marking,
    #[serde(skip)]
    pub rank: f64,
}

/// Workspace-wide FTS5 search page (`GET /v1/search`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GlobalSearchPage {
    pub query: String,
    pub match_query: String,
    pub hits: Vec<GlobalSearchHit>,
    pub total: usize,
}

/// Cross-case FTS5 search with strict TLP marking isolation.
///
/// When `ceiling` is set, investigations whose marking exceeds the ceiling are
/// excluded entirely (zero leakage of existence/title/hits), and individual
/// records above the ceiling are dropped via the same redaction rules as release.
pub fn search_all_cases_view(
    store: &Store,
    query: &str,
    kind: Option<&str>,
    ceiling: Option<Marking>,
    limit: Option<u32>,
) -> Result<GlobalSearchPage> {
    let limit = resolve_global_search_limit(limit)?;
    let kind = match kind {
        Some(raw) if !raw.trim().is_empty() => Some(parse_search_item_kind(raw)?),
        _ => None,
    };
    let Some(match_query) = build_match_query(query) else {
        return Ok(GlobalSearchPage {
            query: query.to_string(),
            match_query: String::new(),
            hits: Vec::new(),
            total: 0,
        });
    };
    let raw_hits = store.search_all_cases(query, kind)?;
    let mut visible_cases: HashMap<Uuid, InvestigationData> = HashMap::new();
    let mut hidden_cases: HashSet<Uuid> = HashSet::new();
    let mut hits = Vec::new();
    for raw in raw_hits {
        if hidden_cases.contains(&raw.investigation_id) {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) =
            visible_cases.entry(raw.investigation_id)
        {
            match load_visible_case(store, raw.investigation_id, ceiling)? {
                Some(loaded) => {
                    entry.insert(loaded);
                }
                None => {
                    hidden_cases.insert(raw.investigation_id);
                    continue;
                }
            }
        }
        let Some(data) = visible_cases.get(&raw.investigation_id) else {
            continue;
        };
        let Some((marking, provenance)) =
            record_marking_and_provenance(data, raw.kind, raw.item_id)
        else {
            continue;
        };
        hits.push(GlobalSearchHit {
            investigation_id: data.investigation.id,
            investigation_name: data.investigation.name.clone(),
            investigation_marking: data.investigation.marking,
            record_kind: raw.kind,
            record_id: raw.item_id,
            title: raw.title,
            snippet: raw.snippet,
            provenance,
            marking,
            rank: raw.rank,
        });
    }
    hits.sort_by(|left, right| {
        left.rank
            .partial_cmp(&right.rank)
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                left.investigation_name
                    .to_ascii_lowercase()
                    .cmp(&right.investigation_name.to_ascii_lowercase())
            })
            .then_with(|| left.investigation_name.cmp(&right.investigation_name))
            .then_with(|| left.record_kind.cmp(&right.record_kind))
            .then_with(|| left.record_id.cmp(&right.record_id))
    });
    let total = hits.len();
    hits.truncate(limit as usize);
    Ok(GlobalSearchPage {
        query: query.to_string(),
        match_query,
        hits,
        total,
    })
}

fn resolve_global_search_limit(limit: Option<u32>) -> Result<u32> {
    match limit {
        None => Ok(DEFAULT_GLOBAL_SEARCH_LIMIT),
        Some(0) => bail!("limit must be between 1 and {MAX_GLOBAL_SEARCH_LIMIT}"),
        Some(value) if value > MAX_GLOBAL_SEARCH_LIMIT => {
            bail!("limit must be between 1 and {MAX_GLOBAL_SEARCH_LIMIT}")
        }
        Some(value) => Ok(value),
    }
}

fn load_visible_case(
    store: &Store,
    investigation_id: Uuid,
    ceiling: Option<Marking>,
) -> Result<Option<InvestigationData>> {
    let data = store.load_investigation(investigation_id)?;
    let Some(ceiling) = ceiling else {
        return Ok(Some(data));
    };
    if data.investigation.marking.exceeds(ceiling) {
        return Ok(None);
    }
    Ok(Some(redact_investigation(&data, ceiling).0))
}

fn record_marking_and_provenance(
    data: &InvestigationData,
    kind: SearchItemKind,
    record_id: Uuid,
) -> Option<(Marking, Option<String>)> {
    match kind {
        SearchItemKind::Entity => data
            .entities
            .iter()
            .find(|entity| entity.id == record_id)
            .map(|entity| {
                (
                    entity.marking(),
                    Some(entity.provenance.as_str().to_string()),
                )
            }),
        SearchItemKind::Source => data
            .sources
            .iter()
            .find(|source| source.id == record_id)
            .map(|source| {
                (
                    marking_from_fields(&source.fields),
                    Some(source.provenance.as_str().to_string()),
                )
            }),
        SearchItemKind::Finding => data
            .findings
            .iter()
            .find(|finding| finding.id == record_id)
            .map(|finding| {
                (
                    finding.marking,
                    Some(finding.provenance.as_str().to_string()),
                )
            }),
        SearchItemKind::Note => data
            .notes
            .iter()
            .find(|note| note.id == record_id)
            .map(|note| (note.marking, Some(note.provenance.as_str().to_string()))),
        SearchItemKind::Event => {
            data.events
                .iter()
                .find(|event| event.id == record_id)
                .map(|event| {
                    (
                        marking_from_fields(&event.fields),
                        Some(event.provenance.as_str().to_string()),
                    )
                })
        }
        SearchItemKind::Hypothesis => data
            .hypotheses
            .iter()
            .find(|hypothesis| hypothesis.id == record_id)
            .map(|hypothesis| {
                (
                    hypothesis.marking,
                    Some(hypothesis.provenance.as_str().to_string()),
                )
            }),
    }
}

pub fn search_around_view(
    workspace: &Workspace,
    seed: &str,
    hops: u32,
    kinds: &[EntityKind],
    link_types: &[String],
) -> Result<SearchAroundView> {
    let seed_id = parse_entity_seed(workspace, seed)?;
    let mut query = SearchAroundQuery::new(vec![seed_id], hops);
    query.entity_kinds = kinds.to_vec();
    query.link_types = link_types.to_vec();
    let result = search_around(&workspace.data, &query);
    Ok(search_view(workspace, &result))
}

pub fn resolution_suggestion_views(workspace: &Workspace) -> Vec<ResolutionSuggestionView> {
    suggest_resolutions(&workspace.data)
        .into_iter()
        .map(|suggestion| {
            let conflicts = detect_property_conflicts(
                &workspace.data.property_assertions,
                &suggestion.entity_ids,
            );
            ResolutionSuggestionView {
                score: suggestion.score,
                rule: suggestion.rule.as_str().to_string(),
                reason: suggestion.reason,
                evidence: suggestion.evidence,
                conflicts,
                entities: suggestion
                    .entity_ids
                    .iter()
                    .filter_map(|id| {
                        let entity = workspace.entity(*id)?;
                        Some(object_summary(
                            workspace,
                            entity.id,
                            entity.kind.as_str(),
                            &entity.value,
                            entity.display_name(),
                            entity.provenance.as_str(),
                        ))
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Build enriched merge-ledger views (newest first; caller supplies that order).
pub fn entity_merge_views(
    workspace: &Workspace,
    merges: &[EntityMergeRecord],
) -> Vec<EntityMergeView> {
    merges
        .iter()
        .map(|record| entity_merge_view(workspace, record))
        .collect()
}

/// Enrich one ledger row with survivor chip metadata and derived status.
pub fn entity_merge_view(workspace: &Workspace, record: &EntityMergeRecord) -> EntityMergeView {
    let survivor = survivor_summary(workspace, record);
    EntityMergeView {
        status: record.status(),
        survivor: survivor.clone(),
        actor: record.merged_by.clone(),
        created_at: record.merged_at,
        record: record.clone(),
    }
}

/// Map a store unmerge result onto the enriched API shape.
pub fn unmerge_entities_result(
    workspace: &Workspace,
    result: UnmergeResult,
) -> UnmergeEntitiesResult {
    UnmergeEntitiesResult {
        merge: entity_merge_view(workspace, &result.merge),
        restored_entity: result.restored_entity,
    }
}

fn survivor_summary(workspace: &Workspace, record: &EntityMergeRecord) -> ObjectSummary {
    if let Some(entity) = workspace.entity(record.kept_entity_id) {
        return object_summary(
            workspace,
            entity.id,
            entity.kind.as_str(),
            &entity.value,
            entity.display_name(),
            entity.provenance.as_str(),
        );
    }
    ObjectSummary {
        id: record.kept_entity_id,
        reference: workspace
            .ref_of(record.kept_entity_id)
            .map(|reference| reference.to_string())
            .unwrap_or_default(),
        kind: String::new(),
        value: String::new(),
        label: String::new(),
        provenance: String::new(),
    }
}

/// Stores Actions as pending proposals. Does not apply them.
pub fn propose_actions(
    store: &mut Store,
    investigation_id: Uuid,
    origin: &str,
    actions: Vec<AgentAction>,
) -> Result<Vec<Proposal>> {
    store.insert_pending_actions(investigation_id, origin, actions)
}

/// Explicit human decision on a pending proposal. AI never auto-applies.
///
/// On accept: applies store-side Actions, then marks Accepted (or Invalid on apply failure).
/// On reject: marks Rejected without writing ontology rows.
/// Job-backed Actions (`RUN_COLLECTOR`, `GENERATE_REPORT`, `RUN_PLAYBOOK`) are refused here.
pub fn decide_proposal(
    store: &mut Store,
    investigation_id: Uuid,
    proposal_id: Uuid,
    status: ProposalStatus,
) -> Result<Proposal> {
    decide_proposal_with_rationale(store, investigation_id, proposal_id, status, None)
}

/// Same as [`decide_proposal`], recording optional analyst rationale on the audit row.
pub fn decide_proposal_with_rationale(
    store: &mut Store,
    investigation_id: Uuid,
    proposal_id: Uuid,
    status: ProposalStatus,
    rationale: Option<&str>,
) -> Result<Proposal> {
    if !matches!(status, ProposalStatus::Accepted | ProposalStatus::Rejected) {
        bail!("proposal decision must be accepted or rejected");
    }
    store.assert_can_mutate(investigation_id)?;
    let data = store.load_investigation(investigation_id)?;
    let proposal = data
        .proposals
        .iter()
        .find(|item| item.id == proposal_id)
        .cloned()
        .ok_or_else(|| eyre!("proposal {proposal_id} does not exist in this investigation"))?;
    if proposal.investigation_id != investigation_id {
        bail!("proposal does not belong to this investigation");
    }
    if proposal.status != ProposalStatus::Pending {
        bail!(
            "proposal is already {} and cannot be decided again",
            proposal.status.as_str()
        );
    }
    if status == ProposalStatus::Accepted {
        let workspace = Workspace::new(data);
        if let Err(error) = apply_proposal_actions(store, &workspace, &proposal) {
            store.update_proposal(
                proposal_id,
                ProposalStatus::Invalid,
                Some(&error.to_string()),
            )?;
            bail!("{error}");
        }
    }
    store.update_proposal_with_rationale(proposal_id, status, None, rationale)?;
    let refreshed = store.load_investigation(investigation_id)?;
    refreshed
        .proposals
        .into_iter()
        .find(|item| item.id == proposal_id)
        .ok_or_else(|| eyre!("proposal missing after decision"))
}

/// Read-only studio view. Never writes SQLite.
pub fn proposal_studio_view(
    data: &InvestigationData,
    options: &ProposalStudioOptions,
) -> ProposalStudioView {
    crate::model::build_proposal_studio(data, options)
}

/// Read-only Entity Resolution & Conflict Triage Studio. Never writes SQLite.
///
/// Callers supply the V17 merge ledger separately because those rows are local
/// and are not part of the investigation archive snapshot.
pub fn resolution_studio_view(
    data: &InvestigationData,
    merges: &[crate::model::EntityMergeRecord],
    options: &ResolutionStudioOptions,
) -> ResolutionStudioView {
    crate::model::build_resolution_studio(data, merges, options)
}

/// Guarded batch decision. Each proposal is processed through [`decide_proposal_with_rationale`].
pub fn batch_decide_proposals(
    store: &mut Store,
    investigation_id: Uuid,
    confirm: bool,
    decision: &str,
    proposal_ids: &[String],
    rationale: Option<&str>,
) -> Result<BatchDecideReport> {
    let status =
        validate_batch_decide(confirm, decision, proposal_ids).map_err(|error| eyre!(error))?;
    store.assert_can_mutate(investigation_id)?;
    store.load_investigation(investigation_id)?;
    let mut outcomes = Vec::with_capacity(proposal_ids.len());
    let mut succeeded = 0_u64;
    let mut skipped = 0_u64;
    let mut failed = 0_u64;
    for raw_id in proposal_ids {
        let trimmed = raw_id.trim();
        let Ok(proposal_id) = Uuid::parse_str(trimmed) else {
            failed += 1;
            outcomes.push(BatchDecideOutcome {
                proposal_id: raw_id.clone(),
                status: BatchDecideOutcomeStatus::Failed,
                proposal_status: None,
                error: Some("invalid proposal id".into()),
            });
            continue;
        };
        match decide_proposal_with_rationale(
            store,
            investigation_id,
            proposal_id,
            status,
            rationale,
        ) {
            Ok(proposal) => {
                succeeded += 1;
                outcomes.push(BatchDecideOutcome {
                    proposal_id: proposal.id.to_string(),
                    status: BatchDecideOutcomeStatus::Succeeded,
                    proposal_status: Some(proposal.status),
                    error: None,
                });
            }
            Err(error) => {
                let message = error.to_string();
                if message.contains("already") {
                    skipped += 1;
                    outcomes.push(BatchDecideOutcome {
                        proposal_id: proposal_id.to_string(),
                        status: BatchDecideOutcomeStatus::Skipped,
                        proposal_status: None,
                        error: Some(message),
                    });
                } else {
                    failed += 1;
                    outcomes.push(BatchDecideOutcome {
                        proposal_id: proposal_id.to_string(),
                        status: BatchDecideOutcomeStatus::Failed,
                        proposal_status: None,
                        error: Some(message),
                    });
                }
            }
        }
    }
    Ok(BatchDecideReport {
        decision: decision.trim().to_ascii_lowercase(),
        confirm: true,
        succeeded,
        skipped,
        failed,
        outcomes,
    })
}

fn apply_proposal_actions(
    store: &mut Store,
    workspace: &Workspace,
    proposal: &Proposal,
) -> Result<()> {
    let investigation_id = proposal.investigation_id;
    match &proposal.action {
        AgentAction::AddFinding {
            title,
            details,
            confidence,
            sources,
        } => {
            let source_ids = resolve_source_citations(workspace, sources);
            store.create_finding(NewFinding {
                investigation_id,
                page_id: None,
                title: title.clone(),
                details: details.clone(),
                confidence: confidence
                    .as_deref()
                    .and_then(Confidence::parse)
                    .unwrap_or(Confidence::Medium),
                provenance: Provenance::Agent,
                source_ids,
            })?;
        }
        AgentAction::AddNote { body } => {
            store.create_note(investigation_id, None, body, Provenance::Agent)?;
        }
        AgentAction::CreatePage {
            title,
            page_type,
            target,
            description: _,
        } => {
            let kind = PageKind::parse(page_type.as_deref().unwrap_or("generic"));
            store.create_page(NewPage::new(
                investigation_id,
                title,
                kind,
                target.as_deref(),
            ))?;
        }
        AgentAction::LinkEntity {
            from,
            to,
            relation,
            sources,
        } => {
            let from_id = parse_entity_seed(workspace, from)?;
            let to_id = parse_entity_seed(workspace, to)?;
            let source_ids = resolve_source_citations(workspace, sources);
            store.link_entities(
                investigation_id,
                from_id,
                relation,
                to_id,
                Provenance::Agent,
                Confidence::Medium,
                &source_ids,
            )?;
        }
        AgentAction::ProposeResolve { entities, reason } => {
            let mut ids = Vec::new();
            for item in entities {
                let id = parse_entity_seed(workspace, item)?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if ids.len() < 2 {
                bail!("PROPOSE_RESOLVE needs at least two entities");
            }
            let canonical_id = ids[0];
            let actor = store.identity().user_id.clone();
            store.resolve_entities(investigation_id, &ids, canonical_id, reason, &actor)?;
        }
        AgentAction::ProposeUnresolve { entity, .. } => {
            let id = parse_entity_seed(workspace, entity)?;
            let resolution = workspace
                .latest_active_resolution(id)
                .ok_or_else(|| eyre!("{entity} is not resolved"))?;
            let actor = store.identity().user_id.clone();
            store.unresolve_entities(resolution.id, &actor)?;
        }
        AgentAction::AssertFindingTemplate { title, details } => {
            let provenance = workspace
                .data
                .agent_runs
                .iter()
                .find(|run| run.id == proposal.agent_run_id)
                .map(|run| {
                    if run.agent_name == PLAYBOOK_AGENT_NAME {
                        Provenance::Analyst
                    } else {
                        Provenance::Agent
                    }
                })
                .unwrap_or(Provenance::Agent);
            store.create_finding(NewFinding {
                investigation_id,
                page_id: None,
                title: title.clone(),
                details: details.clone(),
                confidence: Confidence::Medium,
                provenance,
                source_ids: Vec::new(),
            })?;
        }
        AgentAction::ProposeHypothesis { title, statement } => {
            store.add_hypothesis(
                investigation_id,
                title,
                statement,
                Marking::Unmarked,
                Provenance::Agent,
            )?;
        }
        AgentAction::RunCollector { .. }
        | AgentAction::GenerateReport { .. }
        | AgentAction::RunPlaybook { .. } => {
            bail!(
                "{} requires the workbench job runner; approve from the TUI/CLI or propose a store-side Action",
                proposal.action.name()
            );
        }
    }
    Ok(())
}

fn resolve_source_citations(workspace: &Workspace, citations: &[String]) -> Vec<Uuid> {
    citations
        .iter()
        .filter_map(|reference| {
            let raw = reference.trim();
            if raw.is_empty() {
                return None;
            }
            if let Ok(uuid) = Uuid::parse_str(raw) {
                return workspace.source(uuid).map(|source| source.id);
            }
            if let Ok(short) = raw.parse::<crate::model::ShortRef>() {
                return workspace
                    .resolve_ref(short)
                    .filter(|_| short.kind == RefKind::Source);
            }
            let matches: Vec<_> = workspace
                .data
                .sources
                .iter()
                .filter(|source| source.title.eq_ignore_ascii_case(raw))
                .collect();
            match matches.as_slice() {
                [source] => Some(source.id),
                _ => None,
            }
        })
        .collect()
}

pub fn parse_entity_seed(workspace: &Workspace, raw: &str) -> Result<Uuid> {
    let raw = raw.trim();
    if let Ok(uuid) = Uuid::parse_str(raw) {
        if workspace.entity(uuid).is_some() {
            return Ok(uuid);
        }
        return Err(eyre!("no entity {raw}"));
    }
    if let Ok(reference) = raw.parse::<crate::model::ShortRef>() {
        return workspace
            .resolve_ref(reference)
            .filter(|_| reference.kind == RefKind::Entity)
            .ok_or_else(|| eyre!("no entity {raw}"));
    }
    let matches: Vec<_> = workspace
        .visible_entities()
        .into_iter()
        .filter(|entity| {
            entity.value.eq_ignore_ascii_case(raw)
                || entity.display_name().eq_ignore_ascii_case(raw)
        })
        .collect();
    match matches.as_slice() {
        [entity] => Ok(entity.id),
        [] => Err(eyre!(
            "no entity {raw:?}; use a short ref such as E-1, a UUID, or an exact entity value"
        )),
        _ => Err(eyre!(
            "multiple entities match {raw:?}; use a short ref such as E-1"
        )),
    }
}

/// Shortest paths between two entity seeds (`E-n`, UUID, or unique value).
pub fn shortest_paths_view(
    workspace: &Workspace,
    from: &str,
    to: &str,
    directed: bool,
    max_hops: Option<usize>,
    max_paths: Option<usize>,
) -> Result<ShortestPathsReport> {
    let from_id = parse_entity_seed(workspace, from)?;
    let to_id = parse_entity_seed(workspace, to)?;
    let direction = if directed {
        PathDirection::Directed
    } else {
        PathDirection::Undirected
    };
    shortest_paths(
        &workspace.data,
        from_id,
        to_id,
        direction,
        max_hops.or(Some(DEFAULT_MAX_HOPS)),
        max_paths.unwrap_or(DEFAULT_MAX_PATHS),
    )
    .map_err(|error| eyre!("{error}"))
}

/// Common undirected neighbors of two entity seeds.
pub fn common_neighbors_view(
    workspace: &Workspace,
    left: &str,
    right: &str,
) -> Result<CommonNeighborsReport> {
    let left_id = parse_entity_seed(workspace, left)?;
    let right_id = parse_entity_seed(workspace, right)?;
    common_neighbors(&workspace.data, left_id, right_id).map_err(|error| eyre!("{error}"))
}

/// Weakly connected components. When `min_size` is set, components smaller than it are omitted
/// from `components` (totals still describe the full graph).
pub fn components_view(workspace: &Workspace, min_size: Option<usize>) -> ComponentsReport {
    let mut report = connected_components(&workspace.data);
    if let Some(min_size) = min_size {
        report
            .components
            .retain(|component| component.size >= min_size);
        for (index, component) in report.components.iter_mut().enumerate() {
            component.index = index;
        }
    }
    report
}

/// Bridges and articulation points for the investigation graph.
pub fn bridges_view(workspace: &Workspace) -> BridgesReport {
    find_bridges_and_articulations(&workspace.data)
}

/// Structural motifs (triangles, stars, shared-pivot bicliques). Marking ceiling is applied
/// inside [`detect_motifs`] when `options.max_marking` is set.
pub fn motifs_view(
    workspace: &Workspace,
    options: MotifsOptions,
) -> Result<MotifsReportView, MotifError> {
    let report = detect_motifs(&workspace.data, options)?;
    Ok(enrich_motifs(workspace, report))
}

/// Bounded simple-cycle detection. Marking ceiling is applied inside [`detect_cycles`].
pub fn cycles_view(
    workspace: &Workspace,
    options: CyclesOptions,
) -> Result<CyclesReportView, MotifError> {
    let report = detect_cycles(&workspace.data, options)?;
    Ok(enrich_cycles(workspace, report))
}

/// Bi-temporal ego-network diff for a seed entity (`E-n`, UUID, or unique value).
pub fn ego_diff_view(
    workspace: &Workspace,
    entity: &str,
    mut options: EgoDiffOptions,
) -> Result<EgoDiffReportView, color_eyre::eyre::Report> {
    let entity_id = parse_entity_seed(workspace, entity)?;
    options.entity_id = entity_id;
    let report = ego_diff(&workspace.data, options).map_err(|error| eyre!("{error}"))?;
    Ok(enrich_ego_diff(workspace, report))
}

/// Maps a [`MotifError`] to HTTP-ish status: unknown entity → not found; else bad request.
pub fn motif_error_is_not_found(error: &MotifError) -> bool {
    error.is_not_found()
}

/// Entity id with short ref / kind / label for CLI and HTTP consumers.
#[derive(Clone, Debug, Serialize)]
pub struct EntityRefView {
    pub entity_id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
}

/// Triangle motif with enriched entity metadata.
#[derive(Clone, Debug, Serialize)]
pub struct TriangleMotifView {
    pub entity_ids: [Uuid; 3],
    pub entities: Vec<EntityRefView>,
    pub relationship_ids: Vec<Uuid>,
    pub relationship_kinds: Vec<String>,
}

/// Star motif with enriched hub / spoke metadata.
#[derive(Clone, Debug, Serialize)]
pub struct StarMotifView {
    pub hub: EntityRefView,
    pub degree: usize,
    pub spoke_ids: Vec<Uuid>,
    pub spokes: Vec<EntityRefView>,
    pub spoke_kind_counts: std::collections::BTreeMap<String, usize>,
}

/// Shared-pivot biclique with enriched endpoints and pivots.
#[derive(Clone, Debug, Serialize)]
pub struct SharedPivotMotifView {
    pub left: EntityRefView,
    pub right: EntityRefView,
    pub shared_pivot_count: usize,
    pub shared_pivot_ids: Vec<Uuid>,
    pub shared_pivots: Vec<EntityRefView>,
    pub shared_pivot_kinds: Vec<String>,
}

/// Motifs report with entity metadata for CLI/API consumers.
#[derive(Clone, Debug, Serialize)]
pub struct MotifsReportView {
    pub triangles: Vec<TriangleMotifView>,
    pub stars: Vec<StarMotifView>,
    pub shared_pivots: Vec<SharedPivotMotifView>,
    pub truncated: bool,
    pub max_motifs: usize,
    pub min_star_degree: usize,
    pub min_shared_pivots: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// One cycle with enriched entity metadata.
#[derive(Clone, Debug, Serialize)]
pub struct CycleMatchView {
    pub entity_ids: Vec<Uuid>,
    pub entities: Vec<EntityRefView>,
    pub relationship_ids: Vec<Uuid>,
    pub length: usize,
    pub directed: bool,
}

/// Cycles report with entity metadata for CLI/API consumers.
#[derive(Clone, Debug, Serialize)]
pub struct CyclesReportView {
    pub cycles: Vec<CycleMatchView>,
    pub truncated: bool,
    pub directed: bool,
    pub max_cycle_len: usize,
    pub max_cycles: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

/// Ego-diff report with entity metadata for CLI/API consumers.
#[derive(Clone, Debug, Serialize)]
pub struct EgoDiffReportView {
    pub seed: EntityRefView,
    pub depth: usize,
    pub axis: crate::model::TemporalAxis,
    pub from: Timestamp,
    pub to: Timestamp,
    pub added_entities: Vec<EntityRefView>,
    pub removed_entities: Vec<EntityRefView>,
    pub retained_entity_count: usize,
    pub added_relationships: Vec<Uuid>,
    pub removed_relationships: Vec<Uuid>,
    pub retained_relationship_count: usize,
    pub changed_assertions: Vec<crate::model::EgoAssertionChange>,
    pub counts: crate::model::EgoDiffCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
}

fn entity_ref_view(workspace: &Workspace, entity_id: Uuid) -> EntityRefView {
    if let Some(entity) = workspace.entity(entity_id) {
        EntityRefView {
            entity_id,
            reference: workspace
                .ref_of(entity_id)
                .map(|reference| reference.to_string())
                .unwrap_or_default(),
            kind: entity.kind.as_str().to_string(),
            value: entity.value.clone(),
            label: entity.display_name().to_string(),
        }
    } else {
        EntityRefView {
            entity_id,
            reference: String::new(),
            kind: String::new(),
            value: String::new(),
            label: entity_id.to_string(),
        }
    }
}

fn enrich_motifs(workspace: &Workspace, report: MotifsReport) -> MotifsReportView {
    MotifsReportView {
        triangles: report
            .triangles
            .into_iter()
            .map(|triangle| TriangleMotifView {
                entities: triangle
                    .entity_ids
                    .iter()
                    .map(|id| entity_ref_view(workspace, *id))
                    .collect(),
                entity_ids: triangle.entity_ids,
                relationship_ids: triangle.relationship_ids,
                relationship_kinds: triangle.relationship_kinds,
            })
            .collect(),
        stars: report
            .stars
            .into_iter()
            .map(|star| StarMotifView {
                hub: entity_ref_view(workspace, star.hub_id),
                degree: star.degree,
                spokes: star
                    .spoke_ids
                    .iter()
                    .map(|id| entity_ref_view(workspace, *id))
                    .collect(),
                spoke_ids: star.spoke_ids,
                spoke_kind_counts: star.spoke_kind_counts,
            })
            .collect(),
        shared_pivots: report
            .shared_pivots
            .into_iter()
            .map(|motif| SharedPivotMotifView {
                left: entity_ref_view(workspace, motif.left_id),
                right: entity_ref_view(workspace, motif.right_id),
                shared_pivot_count: motif.shared_pivot_count,
                shared_pivots: motif
                    .shared_pivot_ids
                    .iter()
                    .map(|id| entity_ref_view(workspace, *id))
                    .collect(),
                shared_pivot_ids: motif.shared_pivot_ids,
                shared_pivot_kinds: motif.shared_pivot_kinds,
            })
            .collect(),
        truncated: report.truncated,
        max_motifs: report.max_motifs,
        min_star_degree: report.min_star_degree,
        min_shared_pivots: report.min_shared_pivots,
        max_marking: report.max_marking,
    }
}

fn enrich_cycles(workspace: &Workspace, report: CyclesReport) -> CyclesReportView {
    CyclesReportView {
        cycles: report
            .cycles
            .into_iter()
            .map(|cycle| CycleMatchView {
                entities: cycle
                    .entity_ids
                    .iter()
                    .map(|id| entity_ref_view(workspace, *id))
                    .collect(),
                entity_ids: cycle.entity_ids,
                relationship_ids: cycle.relationship_ids,
                length: cycle.length,
                directed: cycle.directed,
            })
            .collect(),
        truncated: report.truncated,
        directed: report.directed,
        max_cycle_len: report.max_cycle_len,
        max_cycles: report.max_cycles,
        max_marking: report.max_marking,
    }
}

fn enrich_ego_diff(workspace: &Workspace, report: EgoDiffReport) -> EgoDiffReportView {
    EgoDiffReportView {
        seed: entity_ref_view(workspace, report.entity_id),
        depth: report.depth,
        axis: report.axis,
        from: report.from,
        to: report.to,
        added_entities: report
            .added_entities
            .into_iter()
            .map(|id| entity_ref_view(workspace, id))
            .collect(),
        removed_entities: report
            .removed_entities
            .into_iter()
            .map(|id| entity_ref_view(workspace, id))
            .collect(),
        retained_entity_count: report.retained_entity_count,
        added_relationships: report.added_relationships,
        removed_relationships: report.removed_relationships,
        retained_relationship_count: report.retained_relationship_count,
        changed_assertions: report.changed_assertions,
        counts: report.counts,
        max_marking: report.max_marking,
    }
}

/// Renderable bi-temporal graph snapshot for as-of scrubbing.
#[derive(Clone, Debug, Serialize)]
pub struct GraphAsOfView {
    pub valid_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub entity_count: usize,
    pub relationship_count: usize,
}

/// Compact entity/relationship payload nested inside a temporal graph diff.
#[derive(Clone, Debug, Serialize)]
pub struct GraphAsOfSnapshot {
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
}

/// Case-wide bi-temporal graph diff with sorted deltas and renderable snapshots.
#[derive(Clone, Debug, Serialize)]
pub struct GraphTemporalDiffView {
    pub from: Timestamp,
    pub to: Timestamp,
    pub axis: TemporalAxis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub added_entities: Vec<Uuid>,
    pub removed_entities: Vec<Uuid>,
    pub added_relationships: Vec<Uuid>,
    pub removed_relationships: Vec<Uuid>,
    pub unchanged_entities: usize,
    pub unchanged_relationships: usize,
    pub added_assertions: Vec<Uuid>,
    pub removed_assertions: Vec<Uuid>,
    pub changed_properties: Vec<ChangedProperty>,
    pub from_snapshot: GraphAsOfSnapshot,
    pub to_snapshot: GraphAsOfSnapshot,
}

/// Builds a deterministic as-of graph snapshot for the Graph Workbench scrubber.
pub fn graph_as_of_view(data: &InvestigationData, query: TemporalQuery) -> GraphAsOfView {
    let snap = snapshot_as_of(data, query);
    let (entities, relationships) = sorted_graph_snapshot(data, &snap, query.known_at);
    let entity_count = entities.len();
    let relationship_count = relationships.len();
    GraphAsOfView {
        valid_at: query.valid_at,
        known_at: query.known_at,
        entities,
        relationships,
        entity_count,
        relationship_count,
    }
}

/// Diffs two bi-temporal graph snapshots with entity/relationship deltas for rendering.
pub fn graph_temporal_diff_view(
    data: &InvestigationData,
    from_stamp: Timestamp,
    to_stamp: Timestamp,
    axis: TemporalAxis,
    known_at: Option<Timestamp>,
) -> GraphTemporalDiffView {
    let from_query = temporal_axis_query(axis, from_stamp, known_at);
    let to_query = temporal_axis_query(axis, to_stamp, known_at);
    let from_snap = snapshot_as_of(data, from_query);
    let to_snap = snapshot_as_of(data, to_query);
    let from_entities = graph_entity_ids(&from_snap, data, from_query.known_at);
    let to_entities = graph_entity_ids(&to_snap, data, to_query.known_at);
    let from_rels: BTreeSet<Uuid> = from_snap.relationships.iter().map(|item| item.id).collect();
    let to_rels: BTreeSet<Uuid> = to_snap.relationships.iter().map(|item| item.id).collect();
    let added_entities: Vec<Uuid> = to_entities.difference(&from_entities).copied().collect();
    let removed_entities: Vec<Uuid> = from_entities.difference(&to_entities).copied().collect();
    let unchanged_entities = from_entities.intersection(&to_entities).count();
    let added_relationships: Vec<Uuid> = to_rels.difference(&from_rels).copied().collect();
    let removed_relationships: Vec<Uuid> = from_rels.difference(&to_rels).copied().collect();
    let unchanged_relationships = from_rels.intersection(&to_rels).count();
    let property_diff = diff_graph_as_of(data, from_query, to_query);
    let (from_entities_list, from_relationships_list) =
        sorted_graph_snapshot(data, &from_snap, from_query.known_at);
    let (to_entities_list, to_relationships_list) =
        sorted_graph_snapshot(data, &to_snap, to_query.known_at);
    GraphTemporalDiffView {
        from: from_stamp,
        to: to_stamp,
        axis,
        known_at: match axis {
            TemporalAxis::ValidTime => known_at,
            TemporalAxis::TransactionTime => None,
        },
        added_entities,
        removed_entities,
        added_relationships,
        removed_relationships,
        unchanged_entities,
        unchanged_relationships,
        added_assertions: property_diff.added_assertions,
        removed_assertions: property_diff.removed_assertions,
        changed_properties: property_diff.changed_properties,
        from_snapshot: GraphAsOfSnapshot {
            entities: from_entities_list,
            relationships: from_relationships_list,
        },
        to_snapshot: GraphAsOfSnapshot {
            entities: to_entities_list,
            relationships: to_relationships_list,
        },
    }
}

fn temporal_axis_query(
    axis: TemporalAxis,
    stamp: Timestamp,
    known_at: Option<Timestamp>,
) -> TemporalQuery {
    match axis {
        TemporalAxis::ValidTime => TemporalQuery::new(stamp, known_at),
        TemporalAxis::TransactionTime => TemporalQuery::new(stamp, Some(stamp)),
    }
}

fn graph_entity_ids(
    snap: &InvestigationData,
    full: &InvestigationData,
    known_at: Option<Timestamp>,
) -> BTreeSet<Uuid> {
    let mut ids = BTreeSet::new();
    for relationship in &snap.relationships {
        ids.insert(relationship.from_id);
        ids.insert(relationship.to_id);
    }
    for entity in &full.entities {
        let include = match known_at {
            Some(ceiling) => entity.created_at <= ceiling,
            None => true,
        };
        if include {
            ids.insert(entity.id);
        }
    }
    ids
}

fn sorted_graph_snapshot(
    full: &InvestigationData,
    snap: &InvestigationData,
    known_at: Option<Timestamp>,
) -> (Vec<Entity>, Vec<Relationship>) {
    let entity_ids = graph_entity_ids(snap, full, known_at);
    let mut entities: Vec<Entity> = full
        .entities
        .iter()
        .filter(|entity| entity_ids.contains(&entity.id))
        .cloned()
        .collect();
    entities.sort_by(|left, right| left.id.cmp(&right.id).then(left.seq.cmp(&right.seq)));
    let mut relationships = snap.relationships.clone();
    relationships.sort_by(|left, right| left.id.cmp(&right.id).then(left.seq.cmp(&right.seq)));
    (entities, relationships)
}

/// Enriched centrality row (metadata mirrors [`ObjectSummary`] fields).
#[derive(Clone, Debug, Serialize)]
pub struct EntityCentralityView {
    pub entity_id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub degree: usize,
    pub pagerank: f64,
    pub betweenness: f64,
    pub core_number: usize,
}

/// Centrality report with entity metadata for CLI/API consumers.
#[derive(Clone, Debug, Serialize)]
pub struct CentralityReportView {
    pub entities: Vec<EntityCentralityView>,
    pub entity_count: usize,
    pub edge_count: usize,
    pub max_core: usize,
    pub iterations: usize,
    pub converged: bool,
}

/// Community member with entity metadata.
#[derive(Clone, Debug, Serialize)]
pub struct CommunityMemberView {
    pub entity_id: Uuid,
    pub reference: String,
    pub kind: String,
    pub value: String,
    pub label: String,
}

/// Community with enriched members.
#[derive(Clone, Debug, Serialize)]
pub struct CommunityView {
    pub id: usize,
    pub members: Vec<CommunityMemberView>,
    pub internal_edges: usize,
    pub external_edges: usize,
    pub conductance: f64,
}

/// Community report with entity metadata for CLI/API consumers.
#[derive(Clone, Debug, Serialize)]
pub struct CommunityReportView {
    pub communities: Vec<CommunityView>,
    pub modularity: f64,
    pub entity_count: usize,
    pub edge_count: usize,
    pub converged: bool,
}

/// PageRank / betweenness / k-core centrality, enriched with short refs and labels.
pub fn centrality_view(
    workspace: &Workspace,
    directed: bool,
    top: Option<usize>,
) -> Result<CentralityReportView> {
    let report = centrality_report(
        &workspace.data,
        PageRankParams {
            directed,
            ..PageRankParams::default()
        },
        CentralitySort::PageRank,
        top,
    )
    .map_err(|error| eyre!("{error}"))?;
    Ok(enrich_centrality(workspace, report))
}

/// Deterministic Label Propagation communities, enriched with short refs and labels.
pub fn communities_view(workspace: &Workspace, min_size: Option<usize>) -> CommunityReportView {
    let mut report = detect_communities(&workspace.data, None);
    if let Some(min_size) = min_size {
        report
            .communities
            .retain(|community| community.members.len() >= min_size);
        for (index, community) in report.communities.iter_mut().enumerate() {
            community.id = index;
        }
    }
    enrich_communities(workspace, report)
}

/// Pattern-of-life / cadence / burst report for a projected workspace.
pub fn pattern_of_life_view(
    workspace: &Workspace,
    options: PatternOfLifeOptions,
) -> Result<PatternOfLifeReport> {
    pattern_of_life_report(&workspace.data, options).map_err(|error| eyre!("{error}"))
}

/// Temporal co-occurrence pairs for a projected workspace (analytical lead only).
pub fn co_occurrence_view(
    workspace: &Workspace,
    options: CoOccurrenceOptions,
) -> Result<CoOccurrenceReport> {
    co_occurrence_report(&workspace.data, options).map_err(|error| eyre!("{error}"))
}

/// Deterministic missing-edge link prediction (analytical lead only; never auto-links).
pub fn link_predict_view(
    workspace: &Workspace,
    mut options: LinkPredictOptions,
    entity: Option<&str>,
) -> Result<LinkPredictionReport, color_eyre::eyre::Report> {
    if let Some(seed) = entity {
        options.entity_id = Some(parse_entity_seed(workspace, seed)?);
    }
    predict_missing_links(&workspace.data, options).map_err(|error| eyre!("{error}"))
}

/// Maps a [`LinkPredictError`] to HTTP-ish status: unknown entity → not found; else bad request.
pub fn link_predict_error_is_not_found(error: &LinkPredictError) -> bool {
    error.is_not_found()
}

fn enrich_centrality(workspace: &Workspace, report: CentralityReport) -> CentralityReportView {
    let entities = report
        .entities
        .into_iter()
        .map(|entity| {
            let (label, reference) = workspace
                .entity(entity.entity_id)
                .map(|record| {
                    (
                        record.display_name().to_string(),
                        workspace
                            .ref_of(record.id)
                            .map(|reference| reference.to_string())
                            .unwrap_or_default(),
                    )
                })
                .unwrap_or_else(|| (entity.value.clone(), String::new()));
            EntityCentralityView {
                entity_id: entity.entity_id,
                reference,
                kind: entity.kind,
                value: entity.value,
                label,
                degree: entity.degree,
                pagerank: entity.pagerank,
                betweenness: entity.betweenness,
                core_number: entity.core_number,
            }
        })
        .collect();
    CentralityReportView {
        entities,
        entity_count: report.entity_count,
        edge_count: report.edge_count,
        max_core: report.max_core,
        iterations: report.iterations,
        converged: report.converged,
    }
}

fn enrich_communities(workspace: &Workspace, report: CommunityReport) -> CommunityReportView {
    let communities = report
        .communities
        .into_iter()
        .map(|community| CommunityView {
            id: community.id,
            members: community
                .members
                .into_iter()
                .filter_map(|entity_id| {
                    let entity = workspace.entity(entity_id)?;
                    Some(CommunityMemberView {
                        entity_id,
                        reference: workspace
                            .ref_of(entity_id)
                            .map(|reference| reference.to_string())
                            .unwrap_or_default(),
                        kind: entity.kind.as_str().to_string(),
                        value: entity.value.clone(),
                        label: entity.display_name().to_string(),
                    })
                })
                .collect(),
            internal_edges: community.internal_edges,
            external_edges: community.external_edges,
            conductance: community.conductance,
        })
        .collect();
    CommunityReportView {
        communities,
        modularity: report.modularity,
        entity_count: report.entity_count,
        edge_count: report.edge_count,
        converged: report.converged,
    }
}

fn search_view(workspace: &Workspace, result: &SearchAroundResult) -> SearchAroundView {
    let nodes = result
        .nodes
        .iter()
        .filter_map(|node| {
            let entity = workspace.entity(node.id)?;
            Some(SearchAroundNodeView {
                hop: node.hop,
                object: object_summary(
                    workspace,
                    entity.id,
                    entity.kind.as_str(),
                    &entity.value,
                    entity.display_name(),
                    entity.provenance.as_str(),
                ),
            })
        })
        .collect();
    let edges = result
        .edges
        .iter()
        .map(|edge| SearchAroundEdgeView {
            id: edge.id,
            kind: edge.kind.clone(),
            from_id: edge.from_id,
            to_id: edge.to_id,
            from_ref: workspace
                .ref_of(edge.from_id)
                .map(|reference| reference.to_string())
                .unwrap_or_default(),
            to_ref: workspace
                .ref_of(edge.to_id)
                .map(|reference| reference.to_string())
                .unwrap_or_default(),
            discovered_at_hop: edge.discovered_at_hop,
        })
        .collect();
    SearchAroundView {
        hops_used: result.hops_used,
        truncated: result.truncated,
        uncapped_node_count: result.uncapped_node_count,
        uncapped_edge_count: result.uncapped_edge_count,
        nodes,
        edges,
    }
}

/// Runs OQL over investigation data after optional as-of snapshot and marking-ceiling redaction.
pub fn run_oql_view(
    workspace: &Workspace,
    query: &str,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
    max_marking: Option<Marking>,
) -> Result<Vec<OqlMatch>> {
    let parsed = parse_oql(query).map_err(|error| eyre!(error))?;
    let data = match as_of {
        Some(valid_at) => snapshot_as_of(&workspace.data, TemporalQuery::new(valid_at, known_at)),
        None => {
            if known_at.is_some() {
                return Err(eyre!("known_at requires as_of"));
            }
            workspace.data.clone()
        }
    };
    let data = match max_marking {
        Some(ceiling) => redact_investigation(&data, ceiling).0,
        None => data,
    };
    evaluate_oql(&data, &parsed, OqlEvalContext { known_at }).map_err(|error| eyre!(error))
}

/// Combines a saved view's default marking ceiling with a caller ceiling (stricter wins).
pub fn effective_view_marking(
    view_default: Option<Marking>,
    caller: Option<Marking>,
) -> Option<Marking> {
    stricter_marking(view_default, caller)
}

/// Read-only Saved Views studio. Never writes SQLite.
///
/// Applies optional `as_of` then marking-ceiling redaction before evaluating any
/// saved OQL so above-ceiling entity ids and labels cannot leak.
pub fn views_studio_view(
    data: &InvestigationData,
    options: &ViewsStudioOptions,
) -> ViewsStudioView {
    crate::model::build_views_studio(data, options)
}

/// Read-only visual ontology query builder. Never writes SQLite.
///
/// Applies optional `as_of` / `known_at` then marking-ceiling redaction before
/// filtering, compiling result rows, or counting facet histograms.
pub fn run_visual_query_view(
    data: &InvestigationData,
    spec: &VisualQuerySpec,
) -> Result<VisualQueryResultView, VisualQueryError> {
    run_visual_query(data, spec)
}

/// Read-only Data Lineage & Source Reliability Studio. Never writes SQLite.
///
/// Applies optional `as_of` / `known_at` then marking-ceiling redaction before
/// assembling DAG nodes, Admiralty cells, source profiles, or vulnerability rows.
pub fn lineage_studio_view(
    data: &InvestigationData,
    options: &LineageStudioOptions,
) -> Result<LineageStudioView, LineageStudioError> {
    build_lineage_studio(data, options)
}

/// True when a lineage studio error should be mapped to HTTP 404.
pub fn lineage_studio_error_is_not_found(error: &LineageStudioError) -> bool {
    error.is_not_found()
}

/// Read-only Entity Dossier 360. Never writes SQLite.
///
/// Applies optional `as_of` / `known_at` then marking-ceiling redaction before
/// assembling identity, assertions, relationships, evidence, cross-case hits,
/// hypotheses, alerts, or V17 merge lineage.
pub fn dossier_360_view(
    data: &InvestigationData,
    other_cases: &[InvestigationData],
    merges: &[crate::model::EntityMergeRecord],
    options: &Dossier360Options,
) -> Result<Dossier360View, Dossier360Error> {
    build_dossier_360(data, other_cases, merges, options)
}

/// True when a dossier 360 error should be mapped to HTTP 404.
pub fn dossier_360_error_is_not_found(error: &Dossier360Error) -> bool {
    error.is_not_found()
}

/// Read-only K-shortest paths and flow chokepoint analysis. Never writes SQLite.
///
/// Applies optional `as_of` / `known_at` then marking-ceiling redaction before
/// resolving endpoints or walking edges.
pub fn pathfinding_view(
    data: &InvestigationData,
    spec: &PathfindingSpec,
) -> Result<PathfindingView, PathfindingError> {
    crate::model::analyze_pathfinding(data, spec)
}

/// True when a pathfinding error should be mapped to HTTP 404.
pub fn pathfinding_error_is_not_found(error: &PathfindingError) -> bool {
    error.is_not_found()
}

/// Read-only entity comparison and side-by-side diff matrix. Never writes SQLite.
///
/// Applies optional `as_of` / `known_at` then marking-ceiling redaction before
/// resolving compared entities or computing overlap metrics.
pub fn compare_entities_view(
    data: &InvestigationData,
    spec: &CompareEntitiesSpec,
) -> Result<CompareEntitiesView, CompareError> {
    crate::model::compare_entities(data, spec)
}

/// True when a compare error should be mapped to HTTP 404.
pub fn compare_error_is_not_found(error: &CompareError) -> bool {
    error.is_not_found()
}

/// Read-only ontology health, quality, and coverage diagnostics. Never writes SQLite.
///
/// Applies marking-ceiling redaction before bi-temporal filtering so hidden
/// records cannot leak into scores, counts, or findings.
pub fn health_studio_view(
    data: &InvestigationData,
    spec: &HealthStudioSpec,
    reference_time: crate::model::Timestamp,
) -> Result<OntologyHealthView, HealthStudioError> {
    crate::model::build_health_studio(data, spec, reference_time)
}

/// True when a health-studio error should be mapped to HTTP 404.
pub fn health_studio_error_is_not_found(error: &HealthStudioError) -> bool {
    error.is_not_found()
}

/// Read-only relationship and link intelligence matrix. Never writes SQLite.
///
/// Applies marking-ceiling redaction before bi-temporal filtering so hidden
/// edges or endpoint labels cannot leak into counts, heatmaps, or search.
pub fn relationship_studio_view(
    data: &InvestigationData,
    spec: &RelationshipStudioSpec,
    reference_time: crate::model::Timestamp,
) -> Result<RelationshipStudioView, RelationshipStudioError> {
    crate::model::build_relationship_studio(data, spec, reference_time)
}

/// True when a relationship-studio error should be mapped to HTTP 404.
pub fn relationship_studio_error_is_not_found(error: &RelationshipStudioError) -> bool {
    error.is_not_found()
}

/// Read-only evidence vault and forensic artifact explorer. Never writes SQLite.
///
/// Applies marking-ceiling redaction before bi-temporal filtering so hidden
/// evidence or linked entity labels cannot leak into counts, hashes, or search.
pub fn evidence_vault_view(
    data: &InvestigationData,
    spec: &EvidenceVaultSpec,
    reference_time: crate::model::Timestamp,
) -> Result<EvidenceVaultView, EvidenceVaultError> {
    crate::model::build_evidence_vault(data, spec, reference_time)
}

/// True when an evidence-vault error should be mapped to HTTP 404.
pub fn evidence_vault_error_is_not_found(error: &EvidenceVaultError) -> bool {
    error.is_not_found()
}

/// Read-only property assertion conflict studio. Never writes SQLite.
///
/// Applies marking-ceiling redaction before conflict detection, grouping, KPI
/// aggregation, and `q` search so hidden assertions cannot leak.
pub fn assertion_conflict_studio_view(
    data: &InvestigationData,
    spec: &AssertionConflictStudioSpec,
    reference_time: crate::model::Timestamp,
) -> Result<AssertionConflictStudioView, AssertionConflictError> {
    crate::model::build_assertion_conflict_studio(data, spec, reference_time)
}

/// True when an assertion-conflict error should be mapped to HTTP 404.
pub fn assertion_conflict_error_is_not_found(error: &AssertionConflictError) -> bool {
    error.is_not_found()
}

/// Read-only case executive readiness and release-gate studio. Never writes SQLite.
///
/// Applies marking-ceiling redaction before gate evaluation, KPI calculation,
/// and release-ceiling simulation so hidden records cannot leak.
pub fn release_readiness_view(
    data: &InvestigationData,
    spec: &crate::model::ReleaseReadinessSpec,
    reference_time: crate::model::Timestamp,
) -> Result<crate::model::ReleaseReadinessView, crate::model::ReleaseReadinessError> {
    crate::model::build_release_readiness(data, spec, reference_time)
}

/// True when a release-readiness error should be mapped to HTTP 404.
pub fn release_readiness_error_is_not_found(error: &crate::model::ReleaseReadinessError) -> bool {
    error.is_not_found()
}

/// Read-only cross-case investigation diff and overlap comparison. Never writes SQLite.
///
/// Applies marking-ceiling redaction to **both** investigations before matching,
/// overlap scoring, attribute diffing, KPI computation, or `q` filtering.
pub fn case_compare_view(
    left: &InvestigationData,
    right: &InvestigationData,
    spec: &crate::model::CaseCompareSpec,
) -> Result<crate::model::CaseCompareView, crate::model::CaseCompareError> {
    crate::model::build_case_compare(left, right, spec)
}

/// True when a case-compare error should be mapped to HTTP 404.
pub fn case_compare_error_is_not_found(error: &crate::model::CaseCompareError) -> bool {
    error.is_not_found()
}

/// Read-only ACH hypothesis sensitivity and leave-one-out analysis. Never writes SQLite.
///
/// Applies marking-ceiling redaction before ACH scoring, leave-one-out analysis,
/// stress-test evaluation, or `q` filtering so hidden records cannot leak.
pub fn ach_sensitivity_view(
    data: &InvestigationData,
    spec: &crate::model::AchSensitivitySpec,
) -> Result<crate::model::AchSensitivityView, crate::model::AchSensitivityError> {
    crate::model::build_ach_sensitivity(data, spec)
}

/// True when an ACH sensitivity error should be mapped to HTTP 404.
pub fn ach_sensitivity_error_is_not_found(error: &crate::model::AchSensitivityError) -> bool {
    error.is_not_found()
}

/// Read-only ACH what-if simulation. Never writes SQLite.
///
/// Applies marking-ceiling redaction before scenario overrides so hidden
/// evidence or hypothesis identifiers cannot leak.
pub fn ach_simulate_view(
    data: &InvestigationData,
    spec: &crate::model::AchSimulateSpec,
) -> Result<crate::model::AchSimulateView, crate::model::AchSensitivityError> {
    crate::model::simulate_ach_scenario(data, spec)
}

/// Dry-run or audited apply of a human-reviewed assertion conflict resolution.
pub fn apply_assertion_conflict_resolve(
    store: &mut Store,
    investigation_id: Uuid,
    spec: &AssertionConflictResolveSpec,
    reference_time: crate::model::Timestamp,
) -> Result<AssertionConflictResolveView, AssertionConflictApplyError> {
    let data = store
        .load_investigation(investigation_id)
        .map_err(AssertionConflictApplyError::Store)?;
    let plan = plan_assertion_conflict_resolve(&data, spec, reference_time)
        .map_err(AssertionConflictApplyError::Plan)?;
    if spec.dry_run {
        return Ok(plan.view);
    }
    let (audit, inserted) = store
        .apply_assertion_conflict_plan(investigation_id, &plan)
        .map_err(AssertionConflictApplyError::Store)?;
    let candidate = inserted
        .as_ref()
        .map(crate::storage::candidate_from_assertion_conflict);
    Ok(mark_assertion_conflict_applied(
        plan.view, audit.id, candidate,
    ))
}

/// Apply failure: planner 400/404 versus store internals.
#[derive(Debug)]
pub enum AssertionConflictApplyError {
    Plan(AssertionConflictError),
    Store(color_eyre::eyre::Report),
}

impl std::fmt::Display for AssertionConflictApplyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssertionConflictApplyError::Plan(error) => write!(formatter, "{error}"),
            AssertionConflictApplyError::Store(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for AssertionConflictApplyError {}

/// Dry-run or audited apply of a multi-entity bulk triage batch.
pub fn apply_bulk_triage(
    store: &mut Store,
    investigation_id: Uuid,
    spec: &BulkTriageSpec,
) -> Result<BulkTriageView, BulkTriageApplyError> {
    let data = store
        .load_investigation(investigation_id)
        .map_err(BulkTriageApplyError::Store)?;
    let plan = plan_bulk_triage(&data, spec).map_err(BulkTriageApplyError::Plan)?;
    if spec.dry_run {
        return Ok(plan.view);
    }
    let reason = spec.reason.as_deref().ok_or_else(|| {
        BulkTriageApplyError::Plan(BulkTriageError::bad_request(
            "reason is required when dry_run is false",
        ))
    })?;
    let audit = store
        .apply_bulk_triage_plan(investigation_id, &plan, reason)
        .map_err(BulkTriageApplyError::Store)?;
    Ok(mark_bulk_triage_applied(plan.view, audit.id))
}

/// Apply failure: planner 400/404 versus store internals.
#[derive(Debug)]
pub enum BulkTriageApplyError {
    Plan(BulkTriageError),
    Store(color_eyre::eyre::Report),
}

impl std::fmt::Display for BulkTriageApplyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BulkTriageApplyError::Plan(error) => write!(formatter, "{error}"),
            BulkTriageApplyError::Store(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for BulkTriageApplyError {}

/// True when a bulk-triage error should be mapped to HTTP 404.
pub fn bulk_triage_error_is_not_found(error: &BulkTriageError) -> bool {
    error.is_not_found()
}

/// Validates a bulk-triage request for CLI/API callers.
pub fn validate_bulk_triage(
    request: &BulkTriageRequest,
) -> Result<BulkTriageSpec, BulkTriageError> {
    validate_bulk_triage_request(request)
}

/// Plans a bulk-triage batch without writing. Used by tests and dry-run.
pub fn plan_bulk_triage_view(
    data: &crate::model::InvestigationData,
    spec: &BulkTriageSpec,
) -> Result<BulkTriagePlan, BulkTriageError> {
    plan_bulk_triage(data, spec)
}

/// Read-only ego-network and N-hop subgraph extraction. Never writes SQLite.
///
/// Applies marking-ceiling redaction before BFS expansion, filtering, or metric
/// calculation so above-ceiling identifiers cannot leak.
pub fn ego_network_studio_view(
    data: &InvestigationData,
    spec: &crate::model::EgoNetworkSpec,
) -> Result<crate::model::EgoNetworkView, crate::model::EgoNetworkError> {
    crate::model::build_ego_network_studio(data, spec)
}

/// True when an ego-network error should be mapped to HTTP 404.
pub fn ego_network_error_is_not_found(error: &crate::model::EgoNetworkError) -> bool {
    error.is_not_found()
}

/// Read-only temporal anomaly and activity-burst detection. Never writes SQLite.
///
/// Applies marking-ceiling redaction before rolling baselines, bucket counts,
/// z-scores, dormancy windows, co-occurrence pairs, or summary totals so
/// above-ceiling identifiers cannot leak.
pub fn temporal_anomalies_studio_view(
    data: &InvestigationData,
    spec: &crate::model::TemporalAnomalySpec,
) -> Result<crate::model::TemporalAnomalyView, crate::model::TemporalAnomalyError> {
    crate::model::build_temporal_anomaly_studio(data, spec)
}

/// True when a temporal-anomaly error should be mapped to HTTP 404.
pub fn temporal_anomalies_error_is_not_found(error: &crate::model::TemporalAnomalyError) -> bool {
    error.is_not_found()
}

/// Read-only adversarial red-team coverage and blind-spot analysis. Never writes SQLite.
///
/// Applies marking-ceiling redaction before any detector, collector-coverage cell,
/// single-source ratio, AI-reliance metric, or resilience score so above-ceiling
/// records cannot leak. Collectors are never executed.
pub fn blindspot_studio_view(
    data: &InvestigationData,
    spec: &crate::model::BlindSpotStudioSpec,
) -> Result<crate::model::BlindSpotStudioView, crate::model::BlindSpotStudioError> {
    crate::model::build_blindspot_studio(data, spec)
}

/// True when a blind-spot studio error should be mapped to HTTP 404.
pub fn blindspot_studio_error_is_not_found(error: &crate::model::BlindSpotStudioError) -> bool {
    error.is_not_found()
}

/// Read-only identifier, alias, and handle correlation. Never writes SQLite.
///
/// Applies marking-ceiling redaction before extracting identifiers, normalizing
/// aliases, computing shared clusters, or counting totals so above-ceiling
/// identifiers cannot leak. Collision findings are advisory and never auto-merge.
pub fn identifier_correlation_studio_view(
    data: &InvestigationData,
    spec: &crate::model::IdentifierCorrelationSpec,
) -> Result<crate::model::IdentifierCorrelationView, crate::model::IdentifierCorrelationError> {
    crate::model::build_identifier_correlation_studio(data, spec)
}

/// True when an identifier-correlation error should be mapped to HTTP 404.
pub fn identifier_correlation_error_is_not_found(
    error: &crate::model::IdentifierCorrelationError,
) -> bool {
    error.is_not_found()
}

/// Read-only temporal replay and graph evolution. Never writes SQLite.
///
/// Applies marking-ceiling redaction before extracting keyframe timestamps so
/// above-ceiling records cannot leak into clocks, counts, or deltas.
pub fn temporal_replay_view(
    data: &InvestigationData,
    spec: &TemporalReplaySpec,
) -> Result<TemporalReplayView, TemporalReplayError> {
    crate::model::build_temporal_replay(data, spec)
}

/// True when a temporal-replay error should be mapped to HTTP 404.
pub fn temporal_replay_error_is_not_found(error: &TemporalReplayError) -> bool {
    error.is_not_found()
}

/// Read-only split-pane workbench layouts. Never writes SQLite.
///
/// Applies optional `as_of` then marking-ceiling redaction before counting so
/// above-ceiling titles and values cannot leak into presets or case signals.
pub fn workbench_layouts_view(
    data: &InvestigationData,
    options: &WorkbenchLayoutsOptions,
) -> WorkbenchLayoutsView {
    crate::model::build_workbench_layouts(data, options)
}

/// Read-only live preview of one saved view. Never writes SQLite.
pub fn views_studio_preview(
    data: &InvestigationData,
    view: &SavedView,
    max_marking: Option<Marking>,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> Result<ViewsStudioPreview> {
    preview_saved_view(data, view, max_marking, as_of, known_at).map_err(|error| eyre!(error))
}

/// True when a studio preview error should be mapped to HTTP 404.
pub fn views_studio_error_is_not_found(error: &color_eyre::eyre::Report) -> bool {
    let message = error.to_string();
    message.contains("withheld") || message.contains("does not exist")
}

/// Store-wide portfolio analytics matrix under an optional TLP ceiling.
///
/// Investigations whose marking exceeds `max_marking` are omitted entirely and counted
/// only in `redacted_case_count`. Visible cases are passed through [`redact_investigation`]
/// before entity / link / evidence / proposal / alert / hypothesis counts and cross-case
/// overlap math. Audit-chain integrity is verified on the original (pre-redaction) log so
/// resealing cannot hide tampering. `q` filters case names; `sort` reorders the case rows.
pub fn portfolio_matrix_view(
    store: &Store,
    max_marking: Option<Marking>,
    query: Option<&str>,
    sort: Option<&str>,
) -> Result<PortfolioMatrixView> {
    let sort = match sort {
        None => PortfolioSort::Risk,
        Some(raw) => PortfolioSort::parse(raw).map_err(|error| eyre!(error))?,
    };
    let summaries = store.list_investigations()?;
    let mut redacted_case_count = 0usize;
    let mut visible = Vec::new();
    for summary in summaries {
        let raw = store.load_investigation(summary.investigation.id)?;
        if let Some(ceiling) = max_marking
            && raw.investigation.marking.exceeds(ceiling)
        {
            redacted_case_count += 1;
            continue;
        }
        let audit_chain_ok = original_audit_chain_ok(&raw);
        let data = match max_marking {
            Some(ceiling) => redact_investigation(&raw, ceiling).0,
            None => raw,
        };
        visible.push(PortfolioVisibleCase {
            data,
            audit_chain_ok,
        });
    }
    Ok(build_portfolio_matrix(
        &visible,
        redacted_case_count,
        max_marking,
        query,
        sort,
    ))
}

/// True when a portfolio matrix error should be mapped to HTTP 400.
pub fn portfolio_matrix_error_is_bad_request(error: &color_eyre::eyre::Report) -> bool {
    error.to_string().contains("unknown sort")
}

/// Loads every investigation snapshot for cross-case pivot queries.
pub fn load_all_investigations(store: &Store) -> Result<Vec<InvestigationData>> {
    let summaries = store.list_investigations()?;
    let mut cases = Vec::with_capacity(summaries.len());
    for summary in summaries {
        cases.push(store.load_investigation(summary.investigation.id)?);
    }
    Ok(cases)
}

/// Workspace-wide Mission Control portfolio under an optional TLP ceiling.
///
/// When `ceiling` is set, investigations whose marking exceeds the ceiling are
/// excluded entirely (counted only in `excluded_case_count`), and each visible
/// case is passed through [`redact_investigation`] before entity / relationship /
/// evidence / finding / conflict / proposal / conformance counts so nothing above
/// the ceiling leaks. Watch triggers use stored alert state (open / acknowledged)
/// — never collectors or network probes. Audit chains are verified via
/// [`verify_audit_chain`] on the (possibly resealed) redacted audit log.
pub fn operations_overview_view(
    store: &Store,
    ceiling: Option<Marking>,
    recent_limit: Option<usize>,
) -> Result<OperationsOverviewView> {
    let recent_limit = resolve_recent_activity_limit(recent_limit)?;
    let summaries = store.list_investigations()?;
    let mut excluded_case_count = 0usize;
    let mut cases: Vec<CaseOperationalSummary> = Vec::new();
    let mut activity: Vec<RecentAuditActivityItem> = Vec::new();
    let mut total_entities = 0usize;
    let mut total_relationships = 0usize;
    let mut total_pending_proposals = 0usize;
    let mut total_open_conflicts = 0usize;
    let mut total_triggered_watches = 0usize;
    let mut total_schema_violations = 0usize;
    let mut verified_audit_chain_count = 0usize;
    let mut broken_case_count = 0usize;
    let mut total_audit_entries = 0usize;
    for summary in summaries {
        let raw = store.load_investigation(summary.investigation.id)?;
        if let Some(ceiling) = ceiling
            && raw.investigation.marking.exceeds(ceiling)
        {
            excluded_case_count += 1;
            continue;
        }
        let data = match ceiling {
            Some(ceiling) => redact_investigation(&raw, ceiling).0,
            None => raw,
        };
        let entity_ids: Vec<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
        let open_conflict_count =
            detect_property_conflicts(&data.property_assertions, &entity_ids).len();
        let pending_proposal_count = data
            .proposals
            .iter()
            .filter(|proposal| proposal.status == ProposalStatus::Pending)
            .count();
        let active_watch_count = data.watch_rules.iter().filter(|rule| rule.enabled).count();
        let triggered_watch_count = data
            .alerts
            .iter()
            .filter(|alert| alert.status.blocks_duplicate())
            .count();
        let schema_has_custom = data.ontology_schema.is_some();
        let schema_violation_count = match data.ontology_schema.as_ref() {
            Some(schema) => {
                let report = validate_investigation_schema(
                    &data,
                    schema,
                    &SchemaValidationOptions::default(),
                );
                report.violation_count as usize
            }
            None => 0,
        };
        let active_merge_count = store
            .list_entity_merges(data.investigation.id)?
            .into_iter()
            .filter(|merge| merge.is_active())
            .count();
        let chain = verify_audit_chain(&data.audit);
        if chain.valid {
            verified_audit_chain_count += 1;
        } else {
            broken_case_count += 1;
        }
        total_audit_entries += data.audit.len();
        let latest_activity_at = data
            .audit
            .iter()
            .map(|entry| entry.occurred_at)
            .max()
            .or(Some(data.investigation.updated_at));
        for entry in &data.audit {
            activity.push(RecentAuditActivityItem {
                investigation_id: data.investigation.id,
                investigation_name: data.investigation.name.clone(),
                investigation_marking: data.investigation.marking,
                action: entry.kind.as_str().to_string(),
                actor: entry.actor.clone(),
                timestamp: entry.occurred_at,
                summary: entry.summary.clone(),
                audit_seq: entry.seq,
            });
        }
        total_entities += data.entities.len();
        total_relationships += data.relationships.len();
        total_pending_proposals += pending_proposal_count;
        total_open_conflicts += open_conflict_count;
        total_triggered_watches += triggered_watch_count;
        total_schema_violations += schema_violation_count;
        cases.push(CaseOperationalSummary {
            investigation_id: data.investigation.id,
            name: data.investigation.name.clone(),
            description: data.investigation.description.clone(),
            marking: data.investigation.marking,
            updated_at: data.investigation.updated_at,
            entity_count: data.entities.len(),
            relationship_count: data.relationships.len(),
            evidence_count: data.sources.len(),
            finding_count: data.findings.len(),
            pending_proposal_count,
            open_conflict_count,
            active_watch_count,
            triggered_watch_count,
            schema_has_custom,
            schema_violation_count,
            active_merge_count,
            audit_entry_count: data.audit.len(),
            audit_chain_valid: chain.valid,
            latest_activity_at,
        });
    }
    cases.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.investigation_id.cmp(&right.investigation_id))
    });
    activity.sort_by(|left, right| {
        right
            .timestamp
            .cmp(&left.timestamp)
            .then_with(|| right.audit_seq.cmp(&left.audit_seq))
            .then_with(|| left.investigation_id.cmp(&right.investigation_id))
            .then_with(|| left.action.cmp(&right.action))
            .then_with(|| left.summary.cmp(&right.summary))
    });
    activity.truncate(recent_limit);
    let visible_case_count = cases.len();
    Ok(OperationsOverviewView {
        ceiling,
        kpis: OperationsKpis {
            visible_case_count,
            excluded_case_count,
            total_entities,
            total_relationships,
            total_pending_proposals,
            total_open_conflicts,
            total_triggered_watches,
            total_schema_violations,
            verified_audit_chain_count,
        },
        audit_chain_health: AuditChainHealth {
            verified_case_count: verified_audit_chain_count,
            broken_case_count,
            total_audit_entries,
        },
        cases,
        recent_activity: activity,
    })
}

fn resolve_recent_activity_limit(limit: Option<usize>) -> Result<usize> {
    match limit {
        None => Ok(DEFAULT_RECENT_ACTIVITY_LIMIT),
        Some(0) => bail!("recent_limit must be between 1 and {MAX_RECENT_ACTIVITY_LIMIT}"),
        Some(value) if value > MAX_RECENT_ACTIVITY_LIMIT => {
            bail!("recent_limit must be between 1 and {MAX_RECENT_ACTIVITY_LIMIT}")
        }
        Some(value) => Ok(value),
    }
}

/// Evaluates watch rules, loading every case when a selected rule is a cross-case pivot.
pub fn evaluate_watches_view(
    store: &mut Store,
    investigation_id: Uuid,
    rule_id: Option<Uuid>,
    auto_resolve: bool,
) -> Result<WatchEvaluationReport> {
    let rules = store.list_watch_rules(investigation_id)?;
    let needs_all_cases = rules.iter().any(|rule| {
        rule.enabled
            && rule_id.is_none_or(|wanted| rule.id == wanted)
            && matches!(rule.condition, WatchCondition::CrossCasePivot { .. })
    });
    let all_cases = if needs_all_cases {
        load_all_investigations(store)?
    } else {
        Vec::new()
    };
    store.evaluate_watch_rules(investigation_id, rule_id, auto_resolve, &all_cases)
}

/// Cross-case entity overlaps (`os-int pivot overlaps` / `GET /v1/pivot/overlaps`).
pub fn pivot_overlaps_view(
    store: &Store,
    case_id: Option<Uuid>,
    kind: Option<&str>,
    min_cases: Option<usize>,
    limit: Option<usize>,
    max_marking: Option<Marking>,
) -> Result<PivotReport> {
    let kind = match kind {
        Some(raw) if !raw.trim().is_empty() => Some(parse_entity_kind_filter(raw)?),
        _ => None,
    };
    let min_cases = min_cases.unwrap_or(DEFAULT_MIN_CASES);
    let options = PivotOptions {
        kind,
        min_cases,
        limit,
        max_marking,
    };
    let cases = load_all_investigations(store)?;
    match case_id {
        Some(target) => case_overlaps(&cases, target, &options).map_err(|error| eyre!("{error}")),
        None => cross_case_overlaps(&cases, &options).map_err(|error| eyre!("{error}")),
    }
}

/// Cross-case entity lookup (`os-int pivot lookup` / `GET /v1/pivot/lookup`).
pub fn pivot_lookup_view(
    store: &Store,
    value: &str,
    kind: Option<&str>,
    max_marking: Option<Marking>,
) -> Result<PivotLookupReport> {
    let kind = match kind {
        Some(raw) if !raw.trim().is_empty() => Some(parse_entity_kind_filter(raw)?),
        _ => None,
    };
    let cases = load_all_investigations(store)?;
    pivot_lookup(&cases, value, kind, max_marking).map_err(|error| eyre!("{error}"))
}

/// Cross-case bridge matrix (`GET /v1/pivot/matrix`).
pub fn pivot_matrix_view(
    store: &Store,
    kind: Option<&str>,
    min_cases: Option<usize>,
    max_marking: Option<Marking>,
) -> Result<PivotMatrixReport> {
    let kind = match kind {
        Some(raw) if !raw.trim().is_empty() => Some(parse_entity_kind_filter(raw)?),
        _ => None,
    };
    let min_cases = min_cases.unwrap_or(DEFAULT_MIN_CASES);
    let options = PivotOptions {
        kind,
        min_cases,
        limit: None,
        max_marking,
    };
    let cases = load_all_investigations(store)?;
    cross_case_matrix(&cases, &options).map_err(|error| eyre!("{error}"))
}

/// Passive collector / bi-temporal snapshot delta (`os-int diff` / `GET …/diff`).
pub fn snapshot_delta_view(
    data: &InvestigationData,
    options: SnapshotDeltaOptions,
) -> Result<SnapshotDelta, DeltaError> {
    diff_snapshot(data, &options)
}

/// Read-only collector & sidecar registry studio. Never writes SQLite or executes a program.
pub fn collector_studio_view(
    config: &crate::config::Config,
    data: Option<&InvestigationData>,
    options: &CollectorStudioOptions,
) -> CollectorStudioView {
    crate::collectors::studio::build_collector_studio(config, data, options)
}

/// Dry-run sidecar / custom-tool manifest validation. Zero execution, zero writeback.
pub fn validate_sidecar_manifest_view(
    format: &str,
    manifest_text: &str,
) -> SidecarManifestValidationReport {
    crate::collectors::studio::validate_sidecar_manifest(format, manifest_text)
}

/// Unified multi-track case timeline (`GET …/timeline`). Pure; no SQLite.
///
/// Callers must apply `as_of` / `known_at` and marking-ceiling redaction before invoking.
pub fn case_timeline_view(
    data: &InvestigationData,
    options: &CaseTimelineOptions,
) -> CaseTimelineReport {
    build_case_timeline(data, options)
}

/// Deterministic geospatial intelligence view (`GET …/geo`). Pure; no SQLite.
pub fn geo_view(data: &InvestigationData) -> crate::model::GeoView {
    crate::model::build_geo_view(data)
}

/// Geospatial & Infrastructure Map Studio (`GET …/geo/studio`). Pure; no SQLite.
///
/// Callers must apply `as_of` and marking-ceiling redaction before invoking.
pub fn geo_studio_view(data: &InvestigationData, radius_km: f64) -> crate::model::GeoStudioView {
    crate::model::build_geo_studio(data, radius_km)
}

/// Graph Canvas workbench (`GET …/graph/workbench`). Pure; no SQLite.
///
/// Callers must apply `as_of` / `axis` and marking-ceiling redaction before invoking.
pub fn graph_workbench_view(
    data: &InvestigationData,
    query: &GraphWorkbenchQuery,
    stamp: GraphWorkbenchStamp,
) -> GraphWorkbenchView {
    build_graph_workbench(data, query, stamp)
}

/// Runs schema conformance and returns the Schema Studio report shape.
///
/// When `schema` is `None`, returns an empty 100% report (no custom schema configured).
pub fn schema_conformance_view(
    data: &InvestigationData,
    schema: Option<&OntologySchema>,
    opts: &SchemaValidationOptions,
) -> SchemaConformanceReport {
    let Some(schema) = schema else {
        return SchemaConformanceReport::empty();
    };
    let report = validate_investigation_schema(data, schema, opts);
    build_schema_conformance_report(data, &report)
}

/// Passive collector run ledger (`GET …/snapshots`).
pub fn list_collector_snapshots_view(
    data: &InvestigationData,
    filter: CollectorSnapshotFilter,
) -> Vec<CollectorSnapshot> {
    list_collector_snapshots(data, &filter)
}

/// Maps a [`DeltaError`] to HTTP-ish status: unknown sources → not found; else bad request.
pub fn delta_error_is_not_found(error: &DeltaError) -> bool {
    error.is_not_found()
}

/// Read-only Audit Chain Explorer (`GET …/audit/studio`). Never writes SQLite.
///
/// Verifies the original SHA-256 chain, then TLP-redacts event labels before
/// filtering so `q` cannot oracle-probe above-ceiling objects. Above-ceiling
/// investigations return not-found.
pub fn audit_studio_view(
    data: &InvestigationData,
    options: &AuditStudioOptions,
) -> Result<AuditStudioView, AuditStudioError> {
    build_audit_studio(data, options)
}

/// True when an audit studio error should be mapped to HTTP 404.
pub fn audit_studio_error_is_not_found(error: &AuditStudioError) -> bool {
    error.is_not_found()
}

/// Hash-chain custody inspector (`GET …/custody/audit`).
pub fn custody_audit_view(
    investigation_id: Uuid,
    entries: &[crate::model::AuditEntry],
    limit: Option<usize>,
) -> Result<CustodyAuditReportView> {
    custody_audit_report_view(investigation_id, entries, limit).map_err(|error| eyre!(error))
}

/// Marking-ceiling release dry-run (`POST …/custody/release/preview`).
pub fn custody_release_preview_view(
    data: &InvestigationData,
    ceiling: Marking,
    format: CustodyReleaseFormat,
) -> ReleasePreviewView {
    release_preview_view(data, ceiling, format)
}

/// Builds a redacted release payload (no audit write).
///
/// Refuses when the case marking exceeds the ceiling. Callers must record
/// `custody_release_export` before returning the view to a client.
pub fn build_custody_release_payload(
    data: &InvestigationData,
    ceiling: Marking,
    format: CustodyReleaseFormat,
) -> Result<BuiltCustodyRelease, String> {
    if case_exceeds_release_ceiling(data, ceiling) {
        return Err(format!(
            "case marking {} exceeds release ceiling {}; refuse export",
            data.investigation.marking.label(),
            ceiling.label()
        ));
    }
    let preview = release_preview_view(data, ceiling, format);
    let body = render_custody_release_body(data, ceiling, format)?;
    let digest = payload_sha256_hex(&body);
    let filename = release_filename(&data.investigation.name, ceiling, format);
    let redaction_summary =
        preview
            .redaction_summary
            .clone()
            .unwrap_or_else(|| RedactionManifest {
                max_marking: ceiling,
                redacted_at: crate::model::now(),
                total_redacted: 0,
                counts: RedactionCounts::default(),
            });
    Ok(BuiltCustodyRelease {
        investigation_id: data.investigation.id,
        ceiling,
        format: format.as_str().to_string(),
        filename,
        content_type: format.content_type().to_string(),
        payload_sha256: digest,
        byte_length: body.len() as u64,
        payload: body,
        redaction_summary,
        kept: preview.kept,
        redacted: preview.redacted,
    })
}

/// Intermediate custody release payload before the audit row id is attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltCustodyRelease {
    pub investigation_id: Uuid,
    pub ceiling: Marking,
    pub format: String,
    pub filename: String,
    pub content_type: String,
    pub payload_sha256: String,
    pub byte_length: u64,
    pub payload: String,
    pub redaction_summary: RedactionManifest,
    pub kept: crate::model::ReleaseObjectCounts,
    pub redacted: crate::model::ReleaseObjectCounts,
}

impl BuiltCustodyRelease {
    pub fn into_view(self, audit_entry_id: Uuid) -> ReleaseExportView {
        ReleaseExportView {
            investigation_id: self.investigation_id,
            ceiling: self.ceiling,
            format: self.format,
            filename: self.filename,
            content_type: self.content_type,
            payload_sha256: self.payload_sha256,
            byte_length: self.byte_length,
            payload: self.payload,
            redaction_summary: self.redaction_summary,
            kept: self.kept,
            redacted: self.redacted,
            audit_entry_id,
        }
    }
}

/// Stateless Ed25519 signed-release verification (`POST /v1/custody/verify`).
pub fn custody_signature_verify_view(
    attestation_json: Option<&str>,
    payload: Option<&str>,
    signature_hex: Option<&str>,
    public_key: &str,
) -> Result<SignatureVerifyView> {
    signature_verify_view(attestation_json, payload, signature_hex, public_key)
        .map_err(|error| eyre!(error))
}

fn render_custody_release_body(
    data: &InvestigationData,
    ceiling: Marking,
    format: CustodyReleaseFormat,
) -> Result<String, String> {
    match format {
        CustodyReleaseFormat::Json => {
            let (redacted, manifest) = redact_investigation(data, ceiling);
            let audit_entry_count = redacted.audit.len() as u64;
            let audit_chain_head = redacted.audit.last().map(|entry| entry.hash.clone());
            let archive = crate::exchange::ArchiveManifest {
                format: "os-int-investigation".into(),
                format_version: crate::exchange::FORMAT_VERSION,
                exported_at: crate::model::now().to_rfc3339(),
                audit_chain_head: if audit_entry_count == 0 {
                    None
                } else {
                    audit_chain_head
                },
                audit_entry_count: Some(audit_entry_count),
                redaction: Some(manifest),
                data: redacted,
            };
            serde_json::to_string_pretty(&archive)
                .map_err(|error| format!("failed to serialize release JSON: {error}"))
        }
        CustodyReleaseFormat::Stix => Ok(crate::export::export_investigation(
            data,
            &crate::export::ExportOptions {
                max_marking: Some(ceiling),
                as_of: None,
            },
            crate::export::ExportFormat::Stix,
        )
        .0),
        CustodyReleaseFormat::Graphml => Ok(crate::export::export_investigation(
            data,
            &crate::export::ExportOptions {
                max_marking: Some(ceiling),
                as_of: None,
            },
            crate::export::ExportFormat::GraphMl,
        )
        .0),
        CustodyReleaseFormat::Csv => Ok(crate::export::export_investigation(
            data,
            &crate::export::ExportOptions {
                max_marking: Some(ceiling),
                as_of: None,
            },
            crate::export::ExportFormat::CsvNodes,
        )
        .0),
        CustodyReleaseFormat::Html => Ok(crate::export::export_investigation(
            data,
            &crate::export::ExportOptions {
                max_marking: Some(ceiling),
                as_of: None,
            },
            crate::export::ExportFormat::Html,
        )
        .0),
    }
}

/// Structured executive briefing preview (`POST …/dossier/preview`).
pub fn dossier_preview_view(
    data: &InvestigationData,
    request: DossierRequest,
) -> Result<DossierComposeResult, String> {
    build_intelligence_dossier(data, request)
}

/// Intermediate dossier export payload before the audit row id is attached.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltDossierExport {
    pub investigation_id: Uuid,
    pub format: String,
    pub filename: String,
    pub content_type: String,
    pub payload_sha256: String,
    pub byte_length: u64,
    pub payload: String,
    pub ceiling: Option<Marking>,
}

impl BuiltDossierExport {
    pub fn into_view(self, audit_entry_id: Uuid) -> DossierExportView {
        DossierExportView {
            investigation_id: self.investigation_id,
            format: self.format,
            filename: self.filename,
            content_type: self.content_type,
            payload_sha256: self.payload_sha256,
            byte_length: self.byte_length,
            payload: self.payload,
            audit_entry_id,
            ceiling: self.ceiling,
        }
    }
}

/// Builds a rendered briefing payload (no audit write).
///
/// Refuses when the case marking exceeds the ceiling. Callers must record
/// `dossier_export` before returning the view to a client.
pub fn build_dossier_export(
    data: &InvestigationData,
    request: DossierRequest,
    format: DossierFormat,
) -> Result<BuiltDossierExport, DossierExportError> {
    let ceiling = request.ceiling;
    let case_name = data.investigation.name.clone();
    let (_view, payload, digest) = build_dossier_export_payload(data, request, format)?;
    let filename = dossier_filename(&case_name, format, ceiling);
    Ok(BuiltDossierExport {
        investigation_id: data.investigation.id,
        format: format.as_str().to_string(),
        filename,
        content_type: format.content_type().to_string(),
        payload_sha256: digest,
        byte_length: payload.len() as u64,
        payload,
        ceiling,
    })
}

/// Live citation-resolved notebook preview (`POST …/notebook/preview`). Zero writeback.
pub fn notebook_preview_view(
    data: &InvestigationData,
    request: &NotebookRequest,
) -> Result<NotebookPreviewView, String> {
    build_notebook_preview(data, request)
}

/// Builds a rendered notebook export payload (no audit write).
pub fn build_notebook_export(
    data: &InvestigationData,
    request: &NotebookRequest,
) -> Result<BuiltNotebookExport, String> {
    compose_notebook_export(data, request)
}

/// Parses a notebook document for preview or export.
pub fn parse_notebook_document(input: NotebookDocumentInput) -> Result<NotebookRequest, String> {
    crate::model::parse_notebook_request(input)
}

fn object_summary(
    workspace: &Workspace,
    id: Uuid,
    kind: &str,
    value: &str,
    label: &str,
    provenance: &str,
) -> ObjectSummary {
    ObjectSummary {
        id,
        reference: workspace
            .ref_of(id)
            .map(|reference| reference.to_string())
            .unwrap_or_default(),
        kind: kind.to_string(),
        value: value.to_string(),
        label: label.to_string(),
        provenance: provenance.to_string(),
    }
}

/// Case Portfolio, Archive Interop & Diagnostics Studio snapshot.
///
/// Doctor totals cover the whole store. Portfolio rows and `doctor.chains` honor
/// `ceiling`: cases whose investigation marking exceeds the ceiling are omitted
/// (IDs and names never appear), and surviving cases are redacted before counts.
/// Audit-chain status is verified on the stored (unredacted) chain so TLP
/// filtering cannot hide tampering; `all_chains_valid` and `total_investigations`
/// still cover every investigation.
pub fn case_studio_view(store: &Store, ceiling: Option<Marking>) -> Result<CaseStudioView> {
    let summaries = store.list_investigations()?;
    let schema_version = store.schema_version()?;
    let fts5_available = store.fts5_available()?;
    let search_index_rows = store.search_index_count()?;
    let orphans = store.search_index_orphans()?;
    let fts5_index_health = if !fts5_available {
        "unavailable".to_string()
    } else if !orphans.is_empty() {
        format!("orphans: {}", orphans.join("; "))
    } else {
        "ok".to_string()
    };
    let mut chains = Vec::new();
    let mut all_chains_valid = true;
    let mut total_investigations = 0usize;
    for summary in &summaries {
        let raw = store.load_investigation(summary.investigation.id)?;
        let report = verify_audit_chain(&raw.audit);
        let status = AuditChainStatus::from_chain(raw.audit.len(), report.valid);
        if status == AuditChainStatus::Tampered {
            all_chains_valid = false;
        }
        total_investigations += 1;
        if let Some(ceiling) = ceiling
            && raw.investigation.marking.exceeds(ceiling)
        {
            continue;
        }
        chains.push(CaseAuditChainStatus {
            investigation_id: raw.investigation.id,
            name: raw.investigation.name.clone(),
            status,
            entry_count: raw.audit.len(),
        });
    }
    chains.sort_by_key(|row| {
        (
            row.name.to_ascii_lowercase(),
            row.name.clone(),
            row.investigation_id,
        )
    });
    let mut excluded_case_count = 0usize;
    let mut cases = Vec::new();
    let mut total_entities = 0usize;
    let mut pending_ai_reviews = 0usize;
    let mut valid_audit_chains = 0usize;
    let mut tampered_audit_chains = 0usize;
    let mut empty_audit_chains = 0usize;
    for summary in summaries {
        let raw = store.load_investigation(summary.investigation.id)?;
        if let Some(ceiling) = ceiling
            && raw.investigation.marking.exceeds(ceiling)
        {
            excluded_case_count += 1;
            continue;
        }
        let chain = verify_audit_chain(&raw.audit);
        let audit_chain_status = AuditChainStatus::from_chain(raw.audit.len(), chain.valid);
        match audit_chain_status {
            AuditChainStatus::Valid => valid_audit_chains += 1,
            AuditChainStatus::Tampered => tampered_audit_chains += 1,
            AuditChainStatus::Empty => empty_audit_chains += 1,
        }
        let data = match ceiling {
            Some(ceiling) => redact_investigation(&raw, ceiling).0,
            None => raw,
        };
        let pending_ai_proposal_count = data
            .proposals
            .iter()
            .filter(|proposal| proposal.status == ProposalStatus::Pending)
            .count();
        let active_watch_alert_count = data
            .alerts
            .iter()
            .filter(|alert| alert.status.blocks_duplicate())
            .count();
        let merge_ledger_count = store.list_entity_merges(data.investigation.id)?.len();
        total_entities += data.entities.len();
        pending_ai_reviews += pending_ai_proposal_count;
        cases.push(CasePortfolioRow {
            investigation_id: data.investigation.id,
            name: data.investigation.name.clone(),
            description: data.investigation.description.clone(),
            marking: data.investigation.marking,
            created_at: data.investigation.created_at,
            updated_at: data.investigation.updated_at,
            entity_count: data.entities.len(),
            relationship_count: data.relationships.len(),
            observation_count: data.sources.len(),
            assertion_count: data.property_assertions.len(),
            finding_count: data.findings.len(),
            pending_ai_proposal_count,
            active_watch_alert_count,
            merge_ledger_count,
            audit_chain_status,
        });
    }
    cases.sort_by_key(|row| {
        (
            row.name.to_ascii_lowercase(),
            row.name.clone(),
            row.investigation_id,
        )
    });
    let total_cases = cases.len();
    Ok(CaseStudioView {
        ceiling,
        doctor: CaseStudioDoctor {
            schema_version,
            archive_format_version: STUDIO_ARCHIVE_FORMAT_VERSION,
            total_investigations,
            fts5_available,
            fts5_index_health,
            search_index_rows,
            all_chains_valid,
            chains,
            safety: CaseStudioSafetyPosture::locked(),
        },
        kpis: CaseStudioKpis {
            total_cases,
            total_entities,
            pending_ai_reviews,
            valid_audit_chains,
            tampered_audit_chains,
            empty_audit_chains,
        },
        cases,
        excluded_case_count,
    })
}

/// Pure read-only Format 5 export preview with optional marking-ceiling redaction.
pub fn archive_export_preview_view(
    store: &Store,
    investigation_id: Uuid,
    max_marking: Option<Marking>,
) -> Result<ArchiveExportPreview> {
    let raw = store.load_investigation(investigation_id)?;
    let (data, redaction) = match max_marking {
        Some(ceiling) => {
            let (redacted, mut manifest) = redact_investigation(&raw, ceiling);
            manifest.redacted_at = raw.investigation.updated_at;
            (redacted, Some(manifest))
        }
        None => (raw, None),
    };
    let included = ArchiveObjectCounts::from_data(&data);
    let redacted_counts = redaction
        .as_ref()
        .map(|manifest| ArchiveObjectCounts::from_redaction(&manifest.counts))
        .unwrap_or_default();
    let provenance = provenance_breakdown(&data);
    let provenance_badges = provenance.badge_counts();
    let exported_at = data.investigation.updated_at.to_rfc3339();
    let manifest =
        crate::exchange::ArchiveManifest::from_data(data, redaction.clone(), exported_at);
    let canonical = crate::exchange::canonical_archive_json(&manifest)?;
    let archive_json = crate::exchange::serialize_archive_manifest(&manifest)?;
    Ok(ArchiveExportPreview {
        zero_writeback: true,
        format_version: crate::exchange::FORMAT_VERSION,
        tlp_compliant: true,
        max_marking,
        included,
        redacted: redacted_counts,
        provenance,
        provenance_badges,
        payload_sha256: archive_payload_sha256_hex(&canonical),
        byte_size: archive_json.len() as u64,
        archive_json,
        redaction,
    })
}

/// Read-only archive import dry-run. Never writes SQLite.
pub fn archive_import_preview_view(
    store: &Store,
    archive_json: &str,
    target_name: Option<&str>,
) -> Result<ArchiveImportPreview> {
    enforce_archive_payload_cap(archive_json).map_err(|error| eyre!(error.message))?;
    let manifest = crate::exchange::parse_archive_json(archive_json)?;
    let (proposed_name, remaps_ids) =
        crate::exchange::plan_archive_import_target(store, &manifest, target_name)?;
    let provenance = provenance_breakdown(&manifest.data);
    Ok(ArchiveImportPreview {
        zero_writeback: true,
        never_overwrites_existing: true,
        source_format_version: manifest.format_version,
        proposed_name,
        source_investigation_id: manifest.data.investigation.id,
        remaps_ids,
        counts: ArchiveObjectCounts::from_data(&manifest.data),
        provenance_badges: provenance.badge_counts(),
        provenance,
        tlp_distribution: tlp_distribution(&manifest.data),
        payload_sha256: archive_payload_sha256_hex(archive_json),
        byte_size: archive_json.len() as u64,
    })
}

/// Imports a validated archive into a brand-new investigation and appends a hash-chained audit row.
pub fn archive_import_commit_view(
    store: &mut Store,
    archive_json: &str,
    target_name: Option<&str>,
    confirm: bool,
) -> Result<ArchiveImportCommitReport> {
    if !confirm {
        bail!("archive import commit requires confirm: true after a dry-run preview");
    }
    enforce_archive_payload_cap(archive_json).map_err(|error| eyre!(error.message))?;
    let manifest = crate::exchange::parse_archive_json(archive_json)?;
    let digest = archive_payload_sha256_hex(archive_json);
    let imported = crate::exchange::import_archive_as_new_case(store, manifest, target_name)?;
    let counts = ArchiveObjectCounts::from_data(&imported.data);
    let provenance = provenance_breakdown(&imported.data);
    let mut details = Fields::new();
    details.push("payload_sha256", digest.as_str());
    details.push(
        "format_version",
        crate::exchange::FORMAT_VERSION.to_string(),
    );
    details.push("remapped_ids", imported.remapped_ids.to_string());
    details.push("never_overwrites_existing", "true");
    details.push("entity_count", counts.entities.to_string());
    let audit = store.append_audit(
        imported.data.investigation.id,
        AuditKind::ArchiveImportCommit,
        &format!(
            "Imported Format 5 archive into new investigation {}",
            imported.data.investigation.name
        ),
        details,
        vec![imported.data.investigation.id],
    )?;
    Ok(ArchiveImportCommitReport {
        investigation_id: imported.data.investigation.id,
        name: imported.data.investigation.name,
        imported: counts,
        provenance,
        payload_sha256: digest,
        remapped_ids: imported.remapped_ids,
        never_overwrites_existing: true,
        audit_entry_id: audit.id,
        audit_hash: audit.hash,
    })
}

/// Curated investigation blueprint catalog. Optional case inspection is TLP-filtered.
pub fn blueprint_studio_view(
    data: Option<&InvestigationData>,
    max_marking: Option<Marking>,
) -> Result<BlueprintStudioView> {
    build_blueprint_studio(data, max_marking).map_err(|error| eyre!(error))
}

/// Dry-run or idempotent apply of a curated blueprint onto an investigation.
pub fn apply_investigation_blueprint(
    store: &mut Store,
    investigation_id: Uuid,
    options: &BlueprintApplyOptions,
) -> Result<BlueprintApplyReport> {
    let data = store.load_investigation(investigation_id)?;
    let (blueprint, would_create, would_skip) =
        plan_blueprint_apply(&data, options).map_err(|error| eyre!(error))?;
    if options.dry_run {
        return Ok(blueprint_apply_report(
            options,
            would_create,
            would_skip,
            Vec::new(),
            Vec::new(),
        ));
    }
    let marking = options.marking.unwrap_or(data.investigation.marking);
    create_missing_blueprint_items(store, investigation_id, &blueprint, &would_create, marking)?;
    let mut details = Fields::new();
    details.push("blueprint_id", options.blueprint_id.as_str());
    details.push("created_count", would_create.len().to_string());
    details.push("skipped_count", would_skip.len().to_string());
    details.push("dry_run", "false");
    details.push("marking", marking.as_str());
    if let Some(actor) = options.actor.as_deref() {
        details.push("actor", actor);
    }
    if let Some(reason) = options.reason.as_deref() {
        details.push("reason", reason);
    }
    store.record_blueprint_apply(investigation_id, details)?;
    Ok(blueprint_apply_report(
        options,
        Vec::new(),
        Vec::new(),
        would_create,
        would_skip,
    ))
}

/// True when a blueprint error should map to HTTP 404.
pub fn blueprint_error_is_not_found(error: &BlueprintError) -> bool {
    error.is_not_found()
}

fn create_missing_blueprint_items(
    store: &mut Store,
    investigation_id: Uuid,
    blueprint: &crate::model::InvestigationBlueprint,
    missing: &[BlueprintPlanItem],
    marking: Marking,
) -> Result<()> {
    let missing_objects: BTreeSet<String> = missing
        .iter()
        .filter(|item| item.kind == BlueprintComponentKind::SchemaObject)
        .map(|item| canonical_blueprint_slug(&item.slug))
        .collect();
    let missing_links: BTreeSet<String> = missing
        .iter()
        .filter(|item| item.kind == BlueprintComponentKind::SchemaLink)
        .map(|item| canonical_blueprint_slug(&item.slug))
        .collect();
    if !missing_objects.is_empty() || !missing_links.is_empty() {
        let existing = store.get_ontology_schema(investigation_id)?;
        let merged = merge_blueprint_schema(
            existing.as_ref(),
            blueprint,
            &missing_objects,
            &missing_links,
        )
        .map_err(|error| eyre!(error))?;
        store.set_ontology_schema(investigation_id, &merged)?;
    }
    for item in missing {
        match item.kind {
            BlueprintComponentKind::Watchlist => {
                let watch = blueprint
                    .watchlists
                    .iter()
                    .find(|watch| watch.slug == item.slug)
                    .ok_or_else(|| eyre!("missing watchlist {}", item.slug))?;
                store.add_watch_rule(
                    investigation_id,
                    &watch.name,
                    watch.severity,
                    watch.condition.clone(),
                    Some(marking),
                    true,
                )?;
            }
            BlueprintComponentKind::SavedView => {
                let view = blueprint
                    .views
                    .iter()
                    .find(|view| view.slug == item.slug)
                    .ok_or_else(|| eyre!("missing saved view {}", item.slug))?;
                store.save_view(
                    investigation_id,
                    &view.name,
                    &view.description,
                    &view.query,
                    Some(marking),
                )?;
            }
            BlueprintComponentKind::Hypothesis => {
                let hypothesis = blueprint
                    .hypotheses
                    .iter()
                    .find(|hypothesis| hypothesis.slug == item.slug)
                    .ok_or_else(|| eyre!("missing hypothesis {}", item.slug))?;
                store.add_hypothesis(
                    investigation_id,
                    &hypothesis.title,
                    &hypothesis.statement,
                    marking,
                    Provenance::Analyst,
                )?;
            }
            BlueprintComponentKind::SchemaObject | BlueprintComponentKind::SchemaLink => {}
        }
    }
    Ok(())
}

/// Maps studio archive errors to a client-facing message.
pub fn archive_studio_error_is_bad_request(message: &str) -> bool {
    message.contains("not valid JSON")
        || message.contains("unsupported archive format")
        || message.contains("format version")
        || message.contains("format_version")
        || message.contains("unsafe")
        || message.contains("maximum")
        || message.contains("payload is empty")
        || message.contains("confirm: true")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Entity, EntityKind, Fields, Investigation, InvestigationData, Provenance, now,
    };

    fn workspace_with_domain(value: &str) -> (Workspace, Uuid) {
        let timestamp = now();
        let investigation_id = Uuid::new_v4();
        let entity_id = Uuid::new_v4();
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities.push(Entity {
            id: entity_id,
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        (Workspace::new(data), entity_id)
    }

    #[test]
    fn entity_seed_accepts_value_as_well_as_short_ref() {
        let (workspace, id) = workspace_with_domain("example.com");
        assert_eq!(
            parse_entity_seed(&workspace, "example.com").expect("value"),
            id
        );
        assert_eq!(
            parse_entity_seed(&workspace, "Example.COM").expect("case"),
            id
        );
        assert_eq!(
            parse_entity_seed(&workspace, &id.to_string()).expect("uuid"),
            id
        );
        let error = parse_entity_seed(&workspace, "missing.example")
            .expect_err("unknown value")
            .to_string();
        assert!(error.contains("no entity"), "{error}");
        assert!(!error.contains("S-12"), "{error}");
        assert!(!error.contains("not a valid reference"), "{error}");
    }

    #[test]
    fn parse_entity_kind_filter_rejects_typos() {
        assert_eq!(
            parse_entity_kind_filter("domain").expect("domain"),
            EntityKind::Domain
        );
        let error = parse_entity_kind_filter("domian")
            .expect_err("typo")
            .to_string();
        assert!(error.contains("unknown entity kind"), "{error}");
        assert!(error.contains("domian"), "{error}");
    }

    #[test]
    fn search_all_cases_view_isolates_tlp_and_orders_deterministically() {
        use crate::model::{EvidenceBatch, NewSource, SourceKind};
        use crate::storage::ApplyContext;

        let mut store = Store::open_in_memory().expect("store");
        let alpha = store.create_investigation("Alpha", "").expect("alpha");
        let bravo = store.create_investigation("Bravo", "").expect("bravo");
        store
            .set_marking(alpha.id, Marking::TlpGreen)
            .expect("alpha green");
        store
            .set_marking(bravo.id, Marking::TlpRed)
            .expect("bravo red");
        for case_id in [alpha.id, bravo.id] {
            let mut batch = EvidenceBatch::new();
            let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
            batch.entity(EntityKind::Domain, "cross-case.example", Some(source));
            store
                .apply_batch(
                    ApplyContext {
                        investigation_id: case_id,
                        page_id: None,
                        job_id: None,
                    },
                    &batch,
                )
                .expect("apply");
        }

        let empty = search_all_cases_view(&store, "   ", None, None, None).expect("empty");
        assert_eq!(empty.total, 0);
        assert!(empty.hits.is_empty());

        let all =
            search_all_cases_view(&store, "cross-case.example", None, None, Some(25)).expect("all");
        assert!(all.total >= 2, "{all:?}");
        let names: Vec<&str> = all
            .hits
            .iter()
            .map(|hit| hit.investigation_name.as_str())
            .collect();
        assert!(names.contains(&"Alpha"));
        assert!(names.contains(&"Bravo"));

        let green = search_all_cases_view(
            &store,
            "cross-case.example",
            None,
            Some(Marking::TlpGreen),
            None,
        )
        .expect("green");
        assert_eq!(green.hits.len(), 1);
        assert_eq!(green.hits[0].investigation_name, "Alpha");
        assert!(
            !green
                .hits
                .iter()
                .any(|hit| hit.investigation_name == "Bravo")
        );

        let clear = search_all_cases_view(
            &store,
            "cross-case.example",
            None,
            Some(Marking::TlpClear),
            None,
        )
        .expect("clear");
        assert_eq!(clear.total, 0);

        let err_kind =
            search_all_cases_view(&store, "cross-case.example", Some("page"), None, None)
                .expect_err("bad kind")
                .to_string();
        assert!(err_kind.contains("unknown search kind"), "{err_kind}");
        let err_limit = search_all_cases_view(&store, "cross-case.example", None, None, Some(0))
            .expect_err("0");
        assert!(err_limit.to_string().contains("limit"), "{err_limit}");
        let err_high = search_all_cases_view(&store, "cross-case.example", None, None, Some(101))
            .expect_err("101");
        assert!(err_high.to_string().contains("limit"), "{err_high}");

        let again = search_all_cases_view(&store, "cross-case.example", None, None, Some(25))
            .expect("again");
        assert_eq!(all.hits, again.hits);
    }

    #[test]
    fn case_studio_view_hides_above_ceiling_chain_identity_but_keeps_store_wide_health() {
        let mut store = Store::open_in_memory().expect("store");
        let visible = store
            .create_investigation("Visible Green Case", "")
            .expect("visible");
        let hidden = store
            .create_investigation("AboveCeilingRedCase", "")
            .expect("hidden");
        store
            .set_marking(visible.id, Marking::TlpGreen)
            .expect("visible green");
        store
            .set_marking(hidden.id, Marking::TlpRed)
            .expect("hidden red");
        store
            .connection()
            .execute_batch(
                "DROP TRIGGER IF EXISTS audit_log_no_update;
                 DROP TRIGGER IF EXISTS audit_log_no_delete;",
            )
            .expect("drop triggers");
        store
            .connection()
            .execute(
                "UPDATE audit_log SET summary = summary || 'x' WHERE investigation_id = ?1",
                rusqlite::params![hidden.id.to_string()],
            )
            .expect("tamper hidden chain");

        let filtered = case_studio_view(&store, Some(Marking::TlpClear)).expect("filtered");
        assert_eq!(filtered.doctor.total_investigations, 2);
        assert!(!filtered.doctor.all_chains_valid);
        assert_eq!(filtered.excluded_case_count, 2);
        assert!(filtered.cases.is_empty());
        assert!(filtered.doctor.chains.is_empty());
        let encoded = serde_json::to_string(&filtered).expect("json");
        assert!(
            !encoded.contains("AboveCeilingRedCase"),
            "above-ceiling name leaked: {encoded}"
        );
        assert!(
            !encoded.contains(&hidden.id.to_string()),
            "above-ceiling id leaked: {encoded}"
        );
        assert!(
            !encoded.contains("Visible Green Case"),
            "green case exceeds tlp:clear and must not leak: {encoded}"
        );
        assert!(!encoded.contains(&visible.id.to_string()));

        let green = case_studio_view(&store, Some(Marking::TlpGreen)).expect("green");
        assert_eq!(green.doctor.total_investigations, 2);
        assert!(!green.doctor.all_chains_valid);
        assert_eq!(green.excluded_case_count, 1);
        assert_eq!(green.cases.len(), 1);
        assert_eq!(green.cases[0].name, "Visible Green Case");
        assert_eq!(green.doctor.chains.len(), 1);
        assert_eq!(green.doctor.chains[0].investigation_id, visible.id);
        let green_json = serde_json::to_string(&green).expect("green json");
        assert!(!green_json.contains("AboveCeilingRedCase"), "{green_json}");
        assert!(!green_json.contains(&hidden.id.to_string()), "{green_json}");

        let unfiltered = case_studio_view(&store, None).expect("unfiltered");
        assert_eq!(unfiltered.doctor.total_investigations, 2);
        assert!(!unfiltered.doctor.all_chains_valid);
        assert_eq!(unfiltered.doctor.chains.len(), 2);
        assert!(unfiltered.doctor.chains.iter().any(
            |row| row.investigation_id == hidden.id && row.status == AuditChainStatus::Tampered
        ));
    }

    #[test]
    fn portfolio_matrix_view_redacts_cases_and_blocks_phantom_overlaps() {
        use crate::model::{EvidenceBatch, NewSource, SourceKind};
        use crate::storage::ApplyContext;

        let mut store = Store::open_in_memory().expect("store");
        let alpha = store
            .create_investigation("Alpha Green", "")
            .expect("alpha");
        let bravo = store
            .create_investigation("Bravo Green", "")
            .expect("bravo");
        let charlie = store
            .create_investigation("Charlie Red Secret", "")
            .expect("charlie");
        store
            .set_marking(alpha.id, Marking::TlpGreen)
            .expect("alpha green");
        store
            .set_marking(bravo.id, Marking::TlpGreen)
            .expect("bravo green");
        store
            .set_marking(charlie.id, Marking::TlpRed)
            .expect("charlie red");
        for case_id in [alpha.id, bravo.id, charlie.id] {
            let mut batch = EvidenceBatch::new();
            let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
            batch.entity(EntityKind::Domain, "shared-bridge.example", Some(source));
            store
                .apply_batch(
                    ApplyContext {
                        investigation_id: case_id,
                        page_id: None,
                        job_id: None,
                    },
                    &batch,
                )
                .expect("apply shared");
        }
        let mut phantom = EvidenceBatch::new();
        let phantom_source =
            phantom.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        phantom.entity(
            EntityKind::Domain,
            "phantom-overlap.example",
            Some(phantom_source),
        );
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: alpha.id,
                    page_id: None,
                    job_id: None,
                },
                &phantom,
            )
            .expect("apply phantom alpha");
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: bravo.id,
                    page_id: None,
                    job_id: None,
                },
                &phantom,
            )
            .expect("apply phantom bravo");
        let red_entity = store
            .load_investigation(alpha.id)
            .expect("load alpha")
            .entities
            .into_iter()
            .find(|entity| entity.value == "phantom-overlap.example")
            .expect("phantom entity");
        store
            .set_entity_marking(red_entity.id, Marking::TlpRed)
            .expect("mark phantom red");

        let open = portfolio_matrix_view(&store, None, None, Some("name")).expect("open");
        assert_eq!(open.totals.visible_cases, 3);
        assert_eq!(open.redacted_case_count, 0);
        assert!(
            open.shared_hotspots
                .iter()
                .any(|hotspot| hotspot.value == "phantom-overlap.example")
        );

        let green = portfolio_matrix_view(&store, Some(Marking::TlpGreen), None, Some("name"))
            .expect("green");
        assert_eq!(green.redacted_case_count, 1);
        assert_eq!(green.totals.visible_cases, 2);
        assert_eq!(green.cases.len(), 2);
        let encoded = serde_json::to_string(&green).expect("json");
        assert!(
            !encoded.contains("Charlie Red Secret"),
            "above-ceiling name leaked: {encoded}"
        );
        assert!(
            !encoded.contains(&charlie.id.to_string()),
            "above-ceiling id leaked: {encoded}"
        );
        assert!(
            !green
                .shared_hotspots
                .iter()
                .any(|hotspot| hotspot.value == "phantom-overlap.example"),
            "above-ceiling entity must not create a phantom overlap: {green:?}"
        );
        assert!(
            green
                .shared_hotspots
                .iter()
                .any(|hotspot| hotspot.value == "shared-bridge.example")
        );
        for cell in &green.overlap_matrix {
            assert_ne!(cell.case_a_id, charlie.id);
            assert_ne!(cell.case_b_id, charlie.id);
        }
        let first = portfolio_matrix_view(&store, Some(Marking::TlpGreen), None, Some("risk"))
            .expect("first");
        let second = portfolio_matrix_view(&store, Some(Marking::TlpGreen), None, Some("risk"))
            .expect("second");
        assert_eq!(first, second);
        let bad = portfolio_matrix_view(&store, None, None, Some("nope")).expect_err("bad sort");
        assert!(portfolio_matrix_error_is_bad_request(&bad));
    }
}
