//! Localhost ontology HTTP API. Reads, Action proposals, and explicit analyst writes
//! (watches/alerts, schema, human-confirmed merge / not-same, case/entity/relationship/
//! finding authoring, proposal approve/reject). Never silent auto-merges.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use color_eyre::eyre::{Result, WrapErr, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::config::{ApiConfig, Config, DEFAULT_API_BIND};
use chrono::{DateTime, SubsecRound, Utc};

use crate::model::{
    AchMatrix, AchSensitivityRequest, AchSensitivityView, AchSimulateRequest, AchSimulateView,
    AgentAction, Alert, AlertStatus, ArchiveExportPreview, ArchiveImportCommitReport,
    ArchiveImportPreview, AssertionConflictResolveRequest, AssertionConflictResolveView,
    AssertionConflictStudioRequest, AssertionConflictStudioView, AuditKind, AuditStudioOptions,
    AuditStudioView, BlindSpotStudioRequest, BlindSpotStudioView, BlueprintApplyReport,
    BlueprintApplyRequest, BlueprintStudioView, BulkTriageRequest, BulkTriageView,
    CaseCompareRequest, CaseCompareView, CaseStudioView, CaseTimelineAxis, CaseTimelineOptions,
    CoOccurrenceOptions, CollectorSnapshotFilter, CollectorStudioOptions, CollectorStudioView,
    CompareEntitiesRequest, CompareEntitiesView, Confidence, CorroborationReport,
    CustodyAuditReportView, CustodyReleaseFormat, CyclesOptions, DEFAULT_BUCKET_SECS,
    DEFAULT_CO_OCCURRENCE_LIMIT, DEFAULT_CYCLE_STEP_BUDGET, DEFAULT_EGO_DEPTH,
    DEFAULT_MAX_CYCLE_LEN, DEFAULT_MAX_CYCLES, DEFAULT_MAX_MOTIFS, DEFAULT_MIN_CO_OCCURRENCES,
    DEFAULT_MIN_COMMON_NEIGHBORS, DEFAULT_MIN_SHARED_PIVOTS, DEFAULT_MIN_STAR_DEGREE,
    DEFAULT_PREDICT_LIMIT, DEFAULT_WINDOW_SECS, DEFAULT_Z_THRESHOLD, Dossier360Options,
    Dossier360View, DossierComposeResult, DossierExportError, DossierExportView, DossierFormat,
    DossierRequest, DossierSection, EgoDiffOptions, EgoNetworkRequest, EgoNetworkView, Entity,
    EntityKind, EvidenceKind, EvidenceStance, EvidenceVaultRequest, EvidenceVaultView,
    EvidenceWeight, Fields, Finding, GeoStudioView, GeoView, GraphWorkbenchQuery,
    GraphWorkbenchStamp, GraphWorkbenchView, HealthStudioRequest, Hypothesis, HypothesisEvidence,
    HypothesisStatus, IdentifierCorrelationRequest, IdentifierCorrelationView, IngestCommitReport,
    IngestEntityRef, IngestEntityStatus, IngestPreviewReport, IntelligenceDossierView,
    InvestigationData, LineageStudioOptions, LineageStudioView, LinkPredictOptions,
    LinkPredictRankBy, MAX_BUCKET_SECS, MAX_CUSTODY_VERIFY_BYTES, MAX_INGEST_PAYLOAD_BYTES,
    MAX_MIN_COMMON_NEIGHBORS, MAX_NOTEBOOK_PAYLOAD_BYTES, MAX_PREDICT_LIMIT, MAX_STIX_BUNDLE_BYTES,
    MAX_TZ_OFFSET_MINUTES, MAX_VISUAL_QUERY_PAYLOAD_BYTES, MAX_WINDOW_SECS, MIN_PREDICT_LIMIT,
    MIN_TZ_OFFSET_MINUTES, Marking, MotifsOptions, NotebookDocumentInput, NotebookExportView,
    NotebookPreviewView, ObjectExplorerView, OntologyHealthView, OntologySchema,
    OntologySchemaPage, OntologySchemaSaveResult, PathfindingRequest, PathfindingView,
    PatternOfLifeOptions, PlaybookCatalog, PlaybookCollectionHistory, PlaybookPlanOptions,
    PlaybookPlanReport, PlaybookRunReport, Proposal, ProposalStatus, ProposalStudioKind,
    ProposalStudioOptions, ProposalStudioStatusFilter, Provenance, Relationship,
    RelationshipStudioRequest, RelationshipStudioView, ReleaseExportView, ReleasePreviewView,
    ReleaseReadinessRequest, ReleaseReadinessView, ResolutionRejection, ResolutionStudioOptions,
    ResolutionStudioView, SavedView, SchemaConformanceReport, SchemaValidationOptions,
    SidecarManifestValidationReport, SignatureVerifyView, SnapshotDelta, SnapshotDeltaOptions,
    StixImportCommitReport, StixImportPreviewReport, StixPreviewOptions, StixPreviewReport,
    StructuredIngestFormat, StructuredIngestOptions, TemporalAnomalyRequest, TemporalAnomalyView,
    TemporalAxis, TemporalQuery, TemporalReplayRequest, TemporalReplayView, TimelineOrder,
    Timestamp, ViewsStudioOptions, ViewsStudioPreview, ViewsStudioView, VisualQueryRequest,
    VisualQueryResultView, WatchCondition, WatchEvaluationReport, WatchRule, WatchSeverity,
    WorkbenchAxis, WorkbenchLayoutsOptions, WorkbenchLayoutsView, WorkbenchRedactionSummary,
    Workspace, ach_matrix, analyze_corroboration_as_of, build_ingest_batch,
    build_stix_import_batch, build_stix_preview, bundle_payload_text,
    enforce_ach_simulate_payload_cap, enforce_assertion_conflict_payload_cap,
    enforce_blueprint_payload_cap, enforce_bulk_triage_payload_cap, enforce_compare_payload_cap,
    enforce_notebook_payload_cap, enforce_pathfinding_payload_cap, lock_stix_import_provenance,
    materialize_geo_studio_as_of, parse_audit_studio_limit, parse_collector_studio_kind,
    parse_geo_studio_radius_km, parse_ingest_provenance, parse_min_confidence,
    parse_provenance_csv, parse_resolution_studio_entity_kind, parse_resolution_studio_min_score,
    parse_timeline_limit, parse_tracks_csv, parse_views_studio_kind, parse_workbench_hops,
    parse_workbench_kinds, parse_workbench_path_pair, parse_workbench_predicates,
    parse_workbench_provenances, plan_stix_import, plan_structured_ingest, redact_investigation,
    snapshot_as_of, validate_ach_sensitivity_spec, validate_ach_simulate_request,
    validate_assertion_conflict_resolve_request, validate_assertion_conflict_studio_spec,
    validate_blindspot_studio_spec, validate_blueprint_apply_request, validate_bulk_triage_request,
    validate_case_compare_spec, validate_compare_spec, validate_ego_network_spec,
    validate_evidence_vault_spec, validate_health_studio_spec,
    validate_identifier_correlation_spec, validate_investigation_schema, validate_pathfinding_spec,
    validate_relationship_studio_spec, validate_release_readiness_spec, validate_schema_definition,
    validate_stix21_bundle, validate_temporal_anomaly_spec, validate_temporal_replay_spec,
    validate_visual_query_spec,
};
use crate::query::{
    GraphAsOfView, GraphTemporalDiffView, SearchAroundView, ach_sensitivity_error_is_not_found,
    ach_sensitivity_view, ach_simulate_view, apply_assertion_conflict_resolve, apply_bulk_triage,
    apply_investigation_blueprint, archive_export_preview_view, archive_import_commit_view,
    archive_import_preview_view, archive_studio_error_is_bad_request,
    assertion_conflict_error_is_not_found, assertion_conflict_studio_view,
    audit_studio_error_is_not_found, audit_studio_view, batch_decide_proposals,
    blindspot_studio_error_is_not_found, blindspot_studio_view, blueprint_studio_view,
    bridges_view, build_custody_release_payload, build_dossier_export, build_notebook_export,
    case_compare_error_is_not_found, case_compare_view, case_studio_view, case_timeline_view,
    centrality_view, co_occurrence_view, collector_studio_view, common_neighbors_view,
    communities_view, compare_entities_view, compare_error_is_not_found, components_view,
    custody_audit_view, custody_release_preview_view, custody_signature_verify_view, cycles_view,
    decide_proposal, delta_error_is_not_found, dossier_360_error_is_not_found, dossier_360_view,
    dossier_preview_view, effective_view_marking, ego_diff_view, ego_network_error_is_not_found,
    ego_network_studio_view, entity_merge_view, entity_merge_views, evaluate_watches_view,
    evidence_vault_error_is_not_found, evidence_vault_view, geo_studio_view, geo_view,
    graph_as_of_view, graph_temporal_diff_view, graph_workbench_view,
    health_studio_error_is_not_found, health_studio_view,
    identifier_correlation_error_is_not_found, identifier_correlation_studio_view,
    lineage_studio_error_is_not_found, lineage_studio_view, link_predict_error_is_not_found,
    list_collector_snapshots_view, list_objects, motif_error_is_not_found, motifs_view,
    notebook_preview_view, object_explorer_view_for_ref, operations_overview_view,
    parse_entity_seed, parse_notebook_document, pathfinding_error_is_not_found, pathfinding_view,
    pattern_of_life_view, pivot_lookup_view, pivot_matrix_view, pivot_overlaps_view,
    portfolio_matrix_error_is_bad_request, portfolio_matrix_view, proposal_studio_view,
    propose_actions, relationship_studio_error_is_not_found, relationship_studio_view,
    release_readiness_error_is_not_found, release_readiness_view, resolution_studio_view,
    resolution_suggestion_views, run_oql_view, run_visual_query_view, schema_conformance_view,
    search_all_cases_view, search_around_view, search_case_view, shortest_paths_view,
    snapshot_delta_view, temporal_anomalies_error_is_not_found, temporal_anomalies_studio_view,
    temporal_replay_error_is_not_found, temporal_replay_view, unmerge_entities_result,
    validate_sidecar_manifest_view, views_studio_error_is_not_found, views_studio_preview,
    views_studio_view, workbench_layouts_view,
};
use crate::storage::{ApplyContext, LinkHypothesisEvidence, NewFinding, SearchPage, Store};

const OPENAPI_JSON: &str = include_str!("openapi.json");
/// Global JSON body cap (2 MiB) — custody verify accepts up to this size.
const API_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
struct ApiState {
    store: Arc<Mutex<Store>>,
    token: Arc<String>,
    config: Arc<Config>,
}

#[derive(Clone, Debug)]
pub struct ServeOptions {
    pub bind: SocketAddr,
    pub token: String,
    pub ephemeral_token: bool,
    pub allow_non_loopback: bool,
    /// Optional case id/name opened by the embedded UI (`os-int ui --case`).
    pub default_case: Option<String>,
    /// When true, print the browser URL for the embedded UI (and optionally open it).
    pub ui_mode: bool,
    /// Loaded `config.toml` used by the collector studio catalog. Defaults when omitted.
    pub config: Config,
}

impl ServeOptions {
    pub fn from_config(
        api: &ApiConfig,
        bind_override: Option<&str>,
        token_override: Option<&str>,
    ) -> Result<Self> {
        let bind_raw = bind_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(api.bind.trim())
            .trim();
        let bind_raw = if bind_raw.is_empty() {
            DEFAULT_API_BIND
        } else {
            bind_raw
        };
        let bind: SocketAddr = bind_raw
            .parse()
            .wrap_err_with(|| format!("invalid API bind address {bind_raw:?}"))?;
        let configured = token_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(api.token.trim());
        let (token, ephemeral_token) = if configured.is_empty() {
            (Uuid::new_v4().simple().to_string(), true)
        } else {
            (configured.to_string(), false)
        };
        Ok(Self {
            bind,
            token,
            ephemeral_token,
            allow_non_loopback: false,
            default_case: None,
            ui_mode: false,
            config: Config::default(),
        })
    }
}

/// Serves the ontology HTTP API (and embedded UI) until cancelled.
pub async fn serve(store: Store, options: ServeOptions) -> Result<()> {
    if !options.allow_non_loopback {
        require_loopback(options.bind)?;
    } else if !options.bind.ip().is_loopback() {
        tracing::warn!(
            bind = %options.bind,
            "API bind is not loopback; ontology data will be reachable beyond this host"
        );
    }
    let listener = TcpListener::bind(options.bind)
        .await
        .wrap_err_with(|| format!("could not bind {}", options.bind))?;
    let bound = listener
        .local_addr()
        .wrap_err("could not read bound address")?;
    let url = format!("http://{bound}");
    if options.ui_mode {
        eprintln!("Bastion UI listening on {url}");
        if let Some(case) = options.default_case.as_deref() {
            eprintln!("Active case: {case}");
        }
    } else {
        eprintln!("Bastion API listening on {url}");
    }
    if options.ephemeral_token {
        eprintln!("Authorization: Bearer {}", options.token);
        eprintln!("(ephemeral token for this process; set [api].token to pin it)");
    }
    // Disclose the Bearer token via `/ui/bootstrap` only on strict loopback binds.
    let allow_bootstrap_token = bound.ip().is_loopback() && !options.allow_non_loopback;
    let router = router_with_ui_and_config(
        store,
        options.token.clone(),
        bound.to_string(),
        options.default_case.clone(),
        allow_bootstrap_token,
        options.config.clone(),
    );
    axum::serve(listener, router)
        .await
        .wrap_err("API server failed")?;
    Ok(())
}

/// Builds the API + embedded UI router (default empty UI case).
///
/// Test and default loopback routers disclose the bootstrap token (`allow_bootstrap_token = true`).
pub fn router(store: Store, token: impl Into<String>) -> Router {
    router_with_ui(store, token, "127.0.0.1".into(), None, true)
}

pub fn router_with_ui(
    store: Store,
    token: impl Into<String>,
    bind: String,
    default_case: Option<String>,
    allow_bootstrap_token: bool,
) -> Router {
    router_with_ui_and_config(
        store,
        token,
        bind,
        default_case,
        allow_bootstrap_token,
        Config::default(),
    )
}

/// Same as [`router_with_ui`], with the loaded config for collector-studio catalog rows.
pub fn router_with_ui_and_config(
    store: Store,
    token: impl Into<String>,
    bind: String,
    default_case: Option<String>,
    allow_bootstrap_token: bool,
    config: Config,
) -> Router {
    let token = token.into();
    let state = ApiState {
        store: Arc::new(Mutex::new(store)),
        token: Arc::new(token.clone()),
        config: Arc::new(config),
    };
    let api = Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(openapi))
        .route(
            "/v1/investigations",
            get(list_investigations).post(create_investigation_handler),
        )
        .route("/v1/investigations/{id}", get(get_investigation))
        .route("/v1/pivot/lookup", get(pivot_lookup_handler))
        .route("/v1/pivot/overlaps", get(pivot_overlaps_handler))
        .route("/v1/pivot/matrix", get(pivot_matrix_handler))
        .route("/v1/search", get(global_search_handler))
        .route("/v1/operations/overview", get(operations_overview_handler))
        .route("/v1/portfolio/matrix", get(portfolio_matrix_handler))
        .route("/v1/cases/studio", get(cases_studio_handler))
        .route(
            "/v1/cases/archive/import/preview",
            post(cases_archive_import_preview_handler),
        )
        .route(
            "/v1/cases/archive/import/commit",
            post(cases_archive_import_commit_handler),
        )
        .route(
            "/v1/investigations/{id}/archive/preview",
            post(archive_export_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/objects",
            get(list_investigation_objects),
        )
        .route(
            "/v1/investigations/{id}/objects/{reference}",
            get(get_object),
        )
        .route(
            "/v1/investigations/{id}/entities",
            get(list_entities_handler).post(create_entity_handler),
        )
        .route(
            "/v1/investigations/{id}/relationships",
            get(list_relationships_handler).post(create_relationship_handler),
        )
        .route("/v1/investigations/{id}/sources", get(list_sources_handler))
        .route(
            "/v1/investigations/{id}/findings",
            get(list_findings_handler).post(create_finding_handler),
        )
        .route("/v1/investigations/{id}/events", get(list_events_handler))
        .route(
            "/v1/investigations/{id}/timeline",
            get(case_timeline_handler),
        )
        .route("/v1/investigations/{id}/audit", get(list_audit_handler))
        .route(
            "/v1/investigations/{id}/audit/studio",
            get(audit_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/entities/{entity_id}/assertions",
            get(list_entity_assertions),
        )
        .route(
            "/v1/investigations/{id}/entities/{entity_id}/conflicts",
            get(list_entity_conflicts),
        )
        .route(
            "/v1/investigations/{id}/search-around",
            get(search_around_handler),
        )
        .route("/v1/investigations/{id}/search", get(search_handler))
        .route(
            "/v1/investigations/{id}/graph/path",
            get(graph_path_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/common",
            get(graph_common_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/predict",
            get(graph_predict_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/components",
            get(graph_components_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/bridges",
            get(graph_bridges_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/centrality",
            get(graph_centrality_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/communities",
            get(graph_communities_handler),
        )
        .route(
            "/v1/investigations/{id}/analytics/pattern-of-life",
            get(pattern_of_life_handler),
        )
        .route(
            "/v1/investigations/{id}/analytics/co-occurrence",
            get(co_occurrence_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/diff",
            get(graph_diff_handler),
        )
        .route(
            "/v1/investigations/{id}/temporal/replay",
            get(temporal_replay_handler),
        )
        .route(
            "/v1/investigations/{id}/anomalies/studio",
            get(temporal_anomalies_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/identifiers/studio",
            get(identifier_correlation_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/blindspots/studio",
            get(blindspot_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/health/studio",
            get(health_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/relationships/studio",
            get(relationship_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/evidence/studio",
            get(evidence_vault_handler),
        )
        .route(
            "/v1/investigations/{id}/assertions/studio",
            get(assertion_conflict_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/readiness/studio",
            get(release_readiness_handler),
        )
        .route(
            "/v1/investigations/{id}/compare-case/{other_id}/studio",
            get(case_compare_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/as-of",
            get(graph_as_of_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/workbench",
            get(graph_workbench_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/motifs",
            get(graph_motifs_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/cycles",
            get(graph_cycles_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/ego-diff",
            get(graph_ego_diff_handler),
        )
        .route(
            "/v1/investigations/{id}/graph/ego/{entity_id}/studio",
            get(ego_network_studio_handler),
        )
        .route("/v1/investigations/{id}/diff", get(snapshot_diff_handler))
        .route("/v1/investigations/{id}/geo", get(geo_handler))
        .route(
            "/v1/investigations/{id}/geo/studio",
            get(geo_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/snapshots",
            get(list_snapshots_handler),
        )
        .route(
            "/v1/investigations/{id}/snapshots/diff",
            get(snapshots_diff_handler),
        )
        .route(
            "/v1/investigations/{id}/snapshots/delta",
            get(snapshots_diff_handler),
        )
        .route(
            "/v1/investigations/{id}/ach/sensitivity",
            get(ach_sensitivity_handler),
        )
        .route(
            "/v1/investigations/{id}/ach/simulate",
            post(ach_simulate_handler),
        )
        .route(
            "/v1/investigations/{id}/hypotheses",
            get(list_hypotheses_handler).post(create_hypothesis_handler),
        )
        .route(
            "/v1/investigations/{id}/hypotheses/matrix",
            get(hypotheses_matrix_handler),
        )
        .route(
            "/v1/investigations/{id}/hypotheses/evidence",
            get(list_hypothesis_evidence_handler),
        )
        .route(
            "/v1/investigations/{id}/hypotheses/{hid}",
            patch(update_hypothesis_handler),
        )
        .route(
            "/v1/investigations/{id}/hypotheses/{hid}/evidence",
            put(score_hypothesis_evidence_handler).delete(unlink_hypothesis_evidence_handler),
        )
        .route(
            "/v1/investigations/{id}/corroboration",
            get(corroboration_handler),
        )
        .route(
            "/v1/investigations/{id}/lineage/studio",
            get(lineage_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/entities/{entity_id}/dossier-360",
            get(dossier_360_handler),
        )
        .route("/v1/investigations/{id}/oql", post(oql_handler))
        .route(
            "/v1/investigations/{id}/query-builder/run",
            post(query_builder_run_handler),
        )
        .route(
            "/v1/investigations/{id}/pathfinding/analyze",
            post(pathfinding_analyze_handler),
        )
        .route(
            "/v1/investigations/{id}/compare/entities",
            post(compare_entities_handler),
        )
        .route(
            "/v1/investigations/{id}/views",
            get(list_views_handler).post(save_view_handler),
        )
        .route(
            "/v1/investigations/{id}/views/studio",
            get(views_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/workbench/layouts",
            get(workbench_layouts_handler),
        )
        .route(
            "/v1/investigations/{id}/views/{name}/run",
            get(run_view_handler),
        )
        .route(
            "/v1/investigations/{id}/views/{name}/preview",
            post(preview_view_handler),
        )
        .route(
            "/v1/investigations/{id}/views/{name}",
            delete(delete_view_handler).patch(update_view_handler),
        )
        .route(
            "/v1/investigations/{id}/schema",
            get(get_schema_handler)
                .put(put_schema_handler)
                .delete(delete_schema_handler),
        )
        .route(
            "/v1/investigations/{id}/watches",
            get(list_watches_handler).post(add_watch_handler),
        )
        .route(
            "/v1/investigations/{id}/watches/evaluate",
            post(evaluate_watches_handler),
        )
        .route(
            "/v1/investigations/{id}/watches/{rule_id}",
            patch(update_watch_handler).delete(delete_watch_handler),
        )
        .route("/v1/investigations/{id}/alerts", get(list_alerts_handler))
        .route(
            "/v1/investigations/{id}/alerts/{alert_id}/triage",
            post(triage_alert_handler),
        )
        .route(
            "/v1/investigations/{id}/schema/validate",
            get(validate_schema_handler),
        )
        .route(
            "/v1/investigations/{id}/schema/conformance",
            get(schema_conformance_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/suggest",
            get(suggest_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/suggestions",
            get(suggest_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/merge",
            post(merge_resolution_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/merges",
            get(list_entity_merges_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/unmerge",
            post(unmerge_resolution_handler),
        )
        .route(
            "/v1/investigations/{id}/merges",
            get(list_entity_merges_handler).post(create_pairwise_merge_handler),
        )
        .route(
            "/v1/investigations/{id}/merges/{merge_id}/unmerge",
            post(unmerge_by_path_handler),
        )
        .route(
            "/v1/investigations/{id}/resolutions/reject",
            post(reject_resolution_handler),
        )
        .route(
            "/v1/investigations/{id}/resolution/studio",
            get(resolution_studio_handler),
        )
        .route("/v1/investigations/{id}/actions", post(propose_handler))
        .route("/v1/investigations/{id}/proposals", get(list_proposals))
        .route(
            "/v1/investigations/{id}/proposals/studio",
            get(proposal_studio_handler),
        )
        .route(
            "/v1/investigations/{id}/proposals/batch-decide",
            post(batch_decide_proposals_handler),
        )
        .route(
            "/v1/investigations/{id}/proposals/{pid}/approve",
            post(approve_proposal_handler),
        )
        .route(
            "/v1/investigations/{id}/proposals/{pid}/reject",
            post(reject_proposal_handler),
        )
        .route(
            "/v1/investigations/{id}/audit/verify",
            get(audit_verify_handler),
        )
        .route(
            "/v1/investigations/{id}/export",
            get(export_investigation_handler),
        )
        .route(
            "/v1/investigations/{id}/report",
            get(report_investigation_handler),
        )
        .route(
            "/v1/investigations/{id}/ingest/preview",
            post(ingest_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/ingest/commit",
            post(ingest_commit_handler),
        )
        .route(
            "/v1/investigations/{id}/stix/preview",
            get(stix_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/stix/bundle",
            get(stix_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/stix/import/preview",
            post(stix_import_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/stix/import/commit",
            post(stix_import_commit_handler),
        )
        .route(
            "/v1/investigations/{id}/custody/audit",
            get(custody_audit_handler),
        )
        .route(
            "/v1/investigations/{id}/custody/release/preview",
            post(custody_release_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/custody/release/export",
            post(custody_release_export_handler),
        )
        .route("/v1/custody/verify", post(custody_verify_handler))
        .route(
            "/v1/investigations/{id}/dossier/preview",
            post(dossier_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/dossier/export",
            post(dossier_export_handler),
        )
        .route(
            "/v1/investigations/{id}/notebook/preview",
            post(notebook_preview_handler),
        )
        .route(
            "/v1/investigations/{id}/notebook/export",
            post(notebook_export_handler),
        )
        .route("/v1/blueprints/studio", get(blueprint_studio_handler))
        .route(
            "/v1/investigations/{id}/blueprints/apply",
            post(blueprint_apply_handler),
        )
        .route(
            "/v1/investigations/{id}/triage/batch",
            post(bulk_triage_handler),
        )
        .route(
            "/v1/investigations/{id}/assertions/resolve",
            post(assertion_conflict_resolve_handler),
        )
        .route("/v1/collectors/studio", get(collector_studio_handler))
        .route(
            "/v1/collectors/validate-manifest",
            post(validate_collector_manifest_handler),
        )
        .route("/v1/playbooks", get(list_playbooks_handler))
        .route(
            "/v1/investigations/{id}/playbooks",
            get(list_investigation_playbooks_handler),
        )
        .route(
            "/v1/investigations/{id}/playbooks/runs",
            get(list_playbook_runs_handler),
        )
        .route(
            "/v1/investigations/{id}/playbooks/{playbook_id}/plan",
            post(plan_playbook_handler),
        )
        .route(
            "/v1/investigations/{id}/playbooks/{playbook_id}/run",
            post(run_playbook_handler),
        )
        .layer(DefaultBodyLimit::max(API_MAX_BODY_BYTES))
        .with_state(state);
    let ui = crate::ui::ui_router(crate::ui::UiState {
        token,
        bind,
        default_case,
        allow_bootstrap_token,
    });
    api.merge(ui)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn openapi() -> Response {
    (
        StatusCode::OK,
        [("content-type", "application/json")],
        OPENAPI_JSON,
    )
        .into_response()
}

async fn list_investigations(
    headers: HeaderMap,
    State(state): State<ApiState>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigations = store.list_investigations().map_err(ApiError::internal)?;
    Ok(Json(
        serde_json::json!({ "investigations": investigations }),
    ))
}

#[derive(Debug, Deserialize)]
struct PivotLookupQuery {
    value: Option<String>,
    kind: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PivotOverlapsQuery {
    case_id: Option<String>,
    kind: Option<String>,
    min_cases: Option<usize>,
    limit: Option<usize>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PivotMatrixQuery {
    kind: Option<String>,
    min_cases: Option<usize>,
    /// Preferred TLP ceiling (`clear`, `green`, `tlp:amber`, …).
    ceiling: Option<String>,
    /// Alias accepted for clients that already speak `max_marking`.
    max_marking: Option<String>,
}

async fn pivot_lookup_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<PivotLookupQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let value = query
        .value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "value query parameter is required and must not be empty"
            ))
        })?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let report =
        pivot_lookup_view(&store, value, query.kind.as_deref(), ceiling).map_err(|error| {
            let message = error.to_string();
            if message.contains("unknown entity kind") || message.contains("empty") {
                ApiError::bad_request(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!(report)))
}

async fn pivot_overlaps_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<PivotOverlapsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let case_id = match query.case_id.as_deref() {
        None => None,
        Some(raw) => {
            let investigation = store
                .require_investigation(raw)
                .map_err(ApiError::not_found)?;
            Some(investigation.id)
        }
    };
    let report = pivot_overlaps_view(
        &store,
        case_id,
        query.kind.as_deref(),
        query.min_cases,
        query.limit,
        ceiling,
    )
    .map_err(|error| {
        let message = error.to_string();
        if message.contains("unknown entity kind")
            || message.contains("min_cases")
            || message.contains("unknown investigation")
        {
            ApiError::bad_request(error)
        } else {
            ApiError::internal(error)
        }
    })?;
    Ok(Json(serde_json::json!(report)))
}

async fn pivot_matrix_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<PivotMatrixQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling_raw = query.ceiling.as_deref().or(query.max_marking.as_deref());
    let ceiling = match ceiling_raw {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let report = pivot_matrix_view(&store, query.kind.as_deref(), query.min_cases, ceiling)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("unknown entity kind") || message.contains("min_cases") {
                ApiError::bad_request(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!(report)))
}

async fn get_investigation(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    Ok(Json(serde_json::json!({ "investigation": investigation })))
}

async fn audit_verify_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let report = store
        .verify_audit(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({
        "investigation_id": investigation.id,
        "name": investigation.name,
        "valid": report.valid,
        "entry_count": report.entry_count,
        "head_hash": report.head_hash,
        "first_broken_index": report.first_broken_index,
        "error": report.error,
    })))
}

async fn load_case_data(
    state: &ApiState,
    headers: &HeaderMap,
    id: &str,
) -> ApiResult<crate::model::InvestigationData> {
    authorize(headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(id)
        .map_err(ApiError::not_found)?;
    store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)
}

async fn list_entities_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let data = load_case_data(&state, &headers, &id).await?;
    Ok(Json(serde_json::json!({ "entities": data.entities })))
}

async fn list_relationships_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let data = load_case_data(&state, &headers, &id).await?;
    Ok(Json(
        serde_json::json!({ "relationships": data.relationships }),
    ))
}

async fn list_sources_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let data = load_case_data(&state, &headers, &id).await?;
    Ok(Json(serde_json::json!({ "sources": data.sources })))
}

async fn list_findings_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let data = load_case_data(&state, &headers, &id).await?;
    Ok(Json(serde_json::json!({ "findings": data.findings })))
}

async fn list_events_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let data = load_case_data(&state, &headers, &id).await?;
    Ok(Json(serde_json::json!({ "events": data.events })))
}

#[derive(Debug, Deserialize)]
struct CaseTimelineQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    /// `recorded` (default) or `valid`.
    axis: Option<String>,
    /// Comma-separated tracks: observation,assertion,relationship,snapshot,watch_trigger,audit.
    tracks: Option<String>,
    /// Comma-separated provenance badges: COL,EXT,ANL,AI.
    provenance: Option<String>,
    entity_id: Option<String>,
    from: Option<String>,
    to: Option<String>,
    limit: Option<u32>,
    /// `desc` (default) or `asc`.
    order: Option<String>,
}

async fn case_timeline_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<CaseTimelineQuery>,
) -> ApiResult<Json<crate::model::CaseTimelineReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let axis = match query.axis.as_deref() {
        None => CaseTimelineAxis::Recorded,
        Some(raw) => CaseTimelineAxis::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
    };
    let order = match query.order.as_deref() {
        None => TimelineOrder::Desc,
        Some(raw) => TimelineOrder::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
    };
    let tracks = parse_tracks_csv(query.tracks.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let provenance = parse_provenance_csv(query.provenance.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let entity_id = match query.entity_id.as_deref() {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(parse_entity_seed(&workspace, trimmed).map_err(ApiError::not_found)?)
            }
        }
    };
    let from = match query.from.as_deref() {
        Some(raw) => Some(parse_rfc3339_query(raw, "from")?),
        None => None,
    };
    let to = match query.to.as_deref() {
        Some(raw) => Some(parse_rfc3339_query(raw, "to")?),
        None => None,
    };
    if let (Some(from), Some(to)) = (from, to)
        && from > to
    {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "from must be <= to"
        )));
    }
    let limit = parse_timeline_limit(query.limit)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let options = CaseTimelineOptions {
        axis,
        order,
        tracks,
        provenance,
        entity_id,
        from,
        to,
        limit,
    };
    Ok(Json(case_timeline_view(&workspace.data, &options)))
}

async fn list_audit_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let audit = store
        .list_audit(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({ "audit": audit })))
}

#[derive(Debug, Deserialize)]
struct AuditStudioQuery {
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    event_kind: Option<String>,
    actor: Option<String>,
    q: Option<String>,
    from: Option<String>,
    to: Option<String>,
    limit: Option<String>,
}

async fn audit_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<AuditStudioQuery>,
) -> ApiResult<Json<AuditStudioView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let ceiling_raw = query
        .marking_ceiling
        .as_deref()
        .or(query.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling_marking(ceiling_raw)?;
    let event_kind = match query
        .event_kind
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(raw) => Some(
            AuditKind::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let from = query
        .from
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| parse_rfc3339_query(value, "from"))
        .transpose()?;
    let to = query
        .to
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| parse_rfc3339_query(value, "to"))
        .transpose()?;
    let limit = parse_audit_studio_limit(query.limit.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let options = AuditStudioOptions {
        marking_ceiling,
        event_kind,
        actor: query.actor,
        q: query.q,
        from,
        to,
        limit: Some(limit),
    };
    match audit_studio_view(&data, &options) {
        Ok(view) => Ok(Json(view)),
        Err(error) if audit_studio_error_is_not_found(&error) => Err(ApiError::not_found(
            color_eyre::eyre::eyre!("investigation not found"),
        )),
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct MaxMarkingQuery {
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExportQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    /// `archive` (default), `stix`, `graphml`, `csv_nodes`, `csv_edges`, or `html`.
    format: Option<String>,
}

fn parse_max_marking_query(query: &MaxMarkingQuery) -> ApiResult<Option<Marking>> {
    match query.max_marking.as_deref() {
        None => Ok(None),
        Some(raw) => Marking::parse(raw)
            .map(Some)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

fn parse_export_ceiling(max_marking: Option<&str>) -> ApiResult<Option<Marking>> {
    match max_marking {
        None => Ok(None),
        Some(raw) => Marking::parse(raw)
            .map(Some)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

fn parse_export_as_of_query(
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> ApiResult<Option<TemporalQuery>> {
    let Some(as_of) = as_of else {
        if known_at.is_some() {
            return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
                "known_at requires as_of"
            )));
        }
        return Ok(None);
    };
    let valid_at = parse_rfc3339_query(as_of, "as_of")?;
    let known_at = match known_at {
        None => None,
        Some(raw) => Some(parse_rfc3339_query(raw, "known_at")?),
    };
    Ok(Some(TemporalQuery::new(valid_at, known_at)))
}

async fn export_investigation_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> ApiResult<Response> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_export_ceiling(query.max_marking.as_deref())?;
    let as_of = parse_export_as_of_query(query.as_of.as_deref(), query.known_at.as_deref())?;
    let format_raw = query
        .format
        .as_deref()
        .unwrap_or("archive")
        .trim()
        .to_ascii_lowercase();
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match format_raw.as_str() {
        "archive" | "osint" | "" => {
            if as_of.is_some() {
                return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
                    "as_of is not supported for archive export"
                )));
            }
            let (data, redaction) = match ceiling {
                Some(marking) => {
                    let (redacted, manifest) = redact_investigation(&data, marking);
                    (redacted, Some(manifest))
                }
                None => (data, None),
            };
            let audit_entry_count = data.audit.len() as u64;
            let audit_chain_head = data.audit.last().map(|entry| entry.hash.clone());
            let manifest = crate::exchange::ArchiveManifest {
                format: "os-int-investigation".into(),
                format_version: crate::exchange::FORMAT_VERSION,
                exported_at: crate::model::now().to_rfc3339(),
                audit_chain_head: if audit_entry_count == 0 {
                    None
                } else {
                    audit_chain_head
                },
                audit_entry_count: Some(audit_entry_count),
                redaction,
                data,
            };
            let body =
                serde_json::to_value(manifest).map_err(|error| ApiError::internal(error.into()))?;
            Ok((
                StatusCode::OK,
                [("content-type", "application/json")],
                Json(body),
            )
                .into_response())
        }
        other => {
            let Some(format) = crate::export::ExportFormat::parse(other) else {
                return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
                    "unknown export format {other:?}; use archive, stix, graphml, csv_nodes, csv_edges, or html"
                )));
            };
            let options = crate::export::ExportOptions {
                max_marking: ceiling,
                as_of,
            };
            let (body, _) = crate::export::export_investigation(&data, &options, format);
            Ok((
                StatusCode::OK,
                [("content-type", format.content_type())],
                body,
            )
                .into_response())
        }
    }
}

async fn report_investigation_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<MaxMarkingQuery>,
) -> ApiResult<Response> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_max_marking_query(&query)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let (workspace, redaction) = match ceiling {
        Some(marking) => {
            let (redacted, manifest) = redact_investigation(&data, marking);
            (Workspace::new(redacted), Some(manifest))
        }
        None => (Workspace::new(data), None),
    };
    let body = crate::report::render_markdown_with_redaction(&workspace, redaction.as_ref());
    Ok((
        StatusCode::OK,
        [("content-type", "text/markdown; charset=utf-8")],
        body,
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct ObjectListQuery {
    kind: Option<String>,
}

async fn list_investigation_objects(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ObjectListQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let kind = query
        .kind
        .as_deref()
        .map(crate::query::parse_entity_kind_filter)
        .transpose()
        .map_err(ApiError::bad_request)?;
    let objects = list_objects(&workspace, kind.as_ref());
    Ok(Json(serde_json::json!({ "objects": objects })))
}

async fn get_object(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, reference)): Path<(String, String)>,
) -> ApiResult<Json<ObjectExplorerView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let view = object_explorer_view_for_ref(&store, investigation.id, &reference)
        .map_err(ApiError::not_found)?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize)]
struct AssertionsQuery {
    #[serde(default)]
    include_history: bool,
}

async fn list_entity_assertions(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, entity_id)): Path<(String, String)>,
    Query(query): Query<AssertionsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let resolved =
        crate::query::parse_entity_seed(&workspace, &entity_id).map_err(ApiError::not_found)?;
    let assertions = store
        .list_property_assertions(resolved, query.include_history)
        .map_err(ApiError::not_found)?;
    Ok(Json(serde_json::json!({ "assertions": assertions })))
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    seed: String,
    hops: Option<u32>,
    kind: Option<String>,
    link: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CaseSearchQuery {
    q: String,
    kind: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlobalSearchQuery {
    q: Option<String>,
    kind: Option<String>,
    ceiling: Option<String>,
    limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct OperationsOverviewQuery {
    ceiling: Option<String>,
    recent_limit: Option<usize>,
}

async fn operations_overview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<OperationsOverviewQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.ceiling.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid ceiling: {error}"))
        })?),
    };
    let store = state.store.lock().await;
    let overview =
        operations_overview_view(&store, ceiling, query.recent_limit).map_err(|error| {
            let message = error.to_string();
            if message.contains("recent_limit must be") {
                ApiError::bad_request(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!(overview)))
}

#[derive(Debug, Deserialize)]
struct PortfolioMatrixQuery {
    max_marking: Option<String>,
    q: Option<String>,
    sort: Option<String>,
}

async fn portfolio_matrix_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<PortfolioMatrixQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_export_ceiling(query.max_marking.as_deref())?;
    let store = state.store.lock().await;
    let view = portfolio_matrix_view(&store, ceiling, query.q.as_deref(), query.sort.as_deref())
        .map_err(|error| {
            if portfolio_matrix_error_is_bad_request(&error) {
                ApiError::bad_request(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!(view)))
}

#[derive(Debug, Deserialize)]
struct CasesStudioQuery {
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArchiveExportPreviewBody {
    #[serde(default)]
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArchiveImportBody {
    archive_json: String,
    #[serde(default)]
    target_name: Option<String>,
    #[serde(default)]
    confirm: Option<bool>,
}

fn map_archive_studio_error(error: color_eyre::eyre::Report) -> ApiError {
    let message = error.to_string();
    if archive_studio_error_is_bad_request(&message) {
        ApiError::bad_request(error)
    } else if message.contains("no investigation") {
        ApiError::not_found(error)
    } else if message.contains("cannot modify") || message.contains("reader") {
        ApiError::forbidden(error)
    } else {
        ApiError::internal(error)
    }
}

async fn cases_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<CasesStudioQuery>,
) -> ApiResult<Json<CaseStudioView>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_export_ceiling(query.max_marking.as_deref())?;
    let store = state.store.lock().await;
    let view = case_studio_view(&store, ceiling).map_err(ApiError::internal)?;
    Ok(Json(view))
}

async fn archive_export_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<ArchiveExportPreviewBody>, JsonRejection>,
) -> ApiResult<Json<ArchiveExportPreview>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let ceiling = parse_export_ceiling(body.max_marking.as_deref())?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let preview = archive_export_preview_view(&store, investigation.id, ceiling)
        .map_err(ApiError::internal)?;
    Ok(Json(preview))
}

async fn cases_archive_import_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    body: Result<Json<ArchiveImportBody>, JsonRejection>,
) -> ApiResult<Json<ArchiveImportPreview>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let store = state.store.lock().await;
    let preview =
        archive_import_preview_view(&store, &body.archive_json, body.target_name.as_deref())
            .map_err(map_archive_studio_error)?;
    Ok(Json(preview))
}

async fn cases_archive_import_commit_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    body: Result<Json<ArchiveImportBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<ArchiveImportCommitReport>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    if body.confirm != Some(true) {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "archive import commit requires confirm: true after a dry-run preview"
        )));
    }
    let mut store = state.store.lock().await;
    let report = archive_import_commit_view(
        &mut store,
        &body.archive_json,
        body.target_name.as_deref(),
        true,
    )
    .map_err(map_archive_studio_error)?;
    Ok((StatusCode::CREATED, Json(report)))
}

async fn global_search_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<GlobalSearchQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.ceiling.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid ceiling: {error}"))
        })?),
    };
    if let Some(limit) = query.limit
        && (limit == 0 || limit > crate::storage::MAX_GLOBAL_SEARCH_LIMIT)
    {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "limit must be between 1 and {}",
            crate::storage::MAX_GLOBAL_SEARCH_LIMIT
        )));
    }
    let store = state.store.lock().await;
    let q = query.q.as_deref().unwrap_or("");
    let page = search_all_cases_view(&store, q, query.kind.as_deref(), ceiling, query.limit)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("unknown search kind") || message.contains("limit must be") {
                ApiError::bad_request(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!(page)))
}

async fn search_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<CaseSearchQuery>,
) -> ApiResult<Json<SearchPage>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let page = search_case_view(
        &store,
        investigation.id,
        &query.q,
        query.kind.as_deref(),
        query.limit,
        query.cursor.as_deref(),
    )
    .map_err(ApiError::bad_request)?;
    Ok(Json(page))
}

async fn search_around_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<SearchQuery>,
) -> ApiResult<Json<SearchAroundView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of(data, query.as_of.as_deref(), query.known_at.as_deref())?;
    let kinds = query
        .kind
        .as_deref()
        .map(|value| {
            crate::query::parse_entity_kind_filter(value)
                .map(|kind| vec![kind])
                .map_err(ApiError::bad_request)
        })
        .transpose()?
        .unwrap_or_default();
    let links = query
        .link
        .as_deref()
        .map(|value| vec![value.to_string()])
        .unwrap_or_default();
    let view = search_around_view(
        &workspace,
        &query.seed,
        query.hops.unwrap_or(crate::model::DEFAULT_SEARCH_HOPS),
        &kinds,
        &links,
    )
    .map_err(ApiError::not_found)?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize)]
struct GraphPathQuery {
    from: String,
    to: String,
    directed: Option<bool>,
    max_hops: Option<usize>,
    max_paths: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphCommonQuery {
    left: String,
    right: String,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphPredictQuery {
    entity_id: Option<String>,
    min_common: Option<usize>,
    limit: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphComponentsQuery {
    min_size: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphBridgesQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphCentralityQuery {
    top: Option<usize>,
    directed: Option<bool>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphCommunitiesQuery {
    min_size: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphWorkbenchHttpQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    axis: Option<String>,
    seed: Option<String>,
    hops: Option<u32>,
    entity_kinds: Option<String>,
    predicates: Option<String>,
    provenance: Option<String>,
    path_from: Option<String>,
    path_to: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PatternOfLifeQuery {
    entity_id: Option<String>,
    tz_offset_minutes: Option<i32>,
    bucket_secs: Option<u64>,
    z_threshold: Option<f64>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CoOccurrenceAnalyticsQuery {
    window_secs: Option<u64>,
    min_count: Option<usize>,
    limit: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphDiffQuery {
    from: String,
    to: String,
    known_at: Option<String>,
    /// `valid` / `valid_time` (default) or `known` / `transaction_time`.
    axis: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphAsOfQuery {
    /// Valid-time as-of (RFC3339). Alias of `as_of` for Workbench clients.
    valid_at: Option<String>,
    /// Accepted alias for [`Self::valid_at`].
    as_of: Option<String>,
    known_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphMotifsQuery {
    min_star_degree: Option<usize>,
    min_shared_pivots: Option<usize>,
    limit: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphCyclesQuery {
    directed: Option<bool>,
    undirected: Option<bool>,
    max_len: Option<usize>,
    limit: Option<usize>,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphEgoDiffQuery {
    entity: String,
    from: String,
    to: String,
    depth: Option<usize>,
    axis: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

fn parse_rfc3339_query(raw: &str, name: &str) -> ApiResult<Timestamp> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|parsed| parsed.with_timezone(&Utc).trunc_subsecs(3))
        .map_err(|_| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "invalid RFC3339 timestamp for {name}: {raw:?}"
            ))
        })
}

fn workspace_as_of(
    data: InvestigationData,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> ApiResult<Workspace> {
    workspace_as_of_redacted(data, as_of, known_at, None)
}

fn workspace_as_of_redacted(
    data: InvestigationData,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> ApiResult<Workspace> {
    let data = match as_of {
        None => {
            if known_at.is_some() {
                return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
                    "known_at requires as_of"
                )));
            }
            data
        }
        Some(as_of) => {
            let valid_at = parse_rfc3339_query(as_of, "as_of")?;
            let known_at = known_at
                .map(|value| parse_rfc3339_query(value, "known_at"))
                .transpose()?;
            snapshot_as_of(&data, TemporalQuery::new(valid_at, known_at))
        }
    };
    let ceiling = match max_marking {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let data = match ceiling {
        Some(marking) => redact_investigation(&data, marking).0,
        None => data,
    };
    Ok(Workspace::new(data))
}

async fn graph_path_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphPathQuery>,
) -> ApiResult<Json<crate::model::ShortestPathsReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let report = shortest_paths_view(
        &workspace,
        &query.from,
        &query.to,
        query.directed.unwrap_or(false),
        query.max_hops,
        query.max_paths,
    )
    .map_err(ApiError::not_found)?;
    Ok(Json(report))
}

async fn graph_common_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphCommonQuery>,
) -> ApiResult<Json<crate::model::CommonNeighborsReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let report = common_neighbors_view(&workspace, &query.left, &query.right)
        .map_err(ApiError::not_found)?;
    Ok(Json(report))
}

fn parse_link_predict_options(query: &GraphPredictQuery) -> ApiResult<LinkPredictOptions> {
    let limit = query.limit.unwrap_or(DEFAULT_PREDICT_LIMIT);
    if !(MIN_PREDICT_LIMIT..=MAX_PREDICT_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "limit must be in {MIN_PREDICT_LIMIT}..={MAX_PREDICT_LIMIT}"
        )));
    }
    let min_common = query.min_common.unwrap_or(DEFAULT_MIN_COMMON_NEIGHBORS);
    if min_common == 0 || min_common > MAX_MIN_COMMON_NEIGHBORS {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "min_common must be in 1..={MAX_MIN_COMMON_NEIGHBORS}"
        )));
    }
    Ok(LinkPredictOptions {
        entity_id: None,
        min_common_neighbors: min_common,
        limit,
        rank_by: LinkPredictRankBy::AdamicAdar,
    })
}

async fn graph_predict_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphPredictQuery>,
) -> ApiResult<Json<crate::model::LinkPredictionReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let mut options = parse_link_predict_options(&query)?;
    if let Some(raw) = query.entity_id.as_deref() {
        options.entity_id = Some(parse_entity_seed(&workspace, raw).map_err(ApiError::not_found)?);
    }
    let report =
        crate::model::predict_missing_links(&workspace.data, options).map_err(|error| {
            if link_predict_error_is_not_found(&error) {
                ApiError::not_found(color_eyre::eyre::eyre!("{error}"))
            } else {
                ApiError::bad_request(color_eyre::eyre::eyre!("{error}"))
            }
        })?;
    Ok(Json(report))
}

async fn graph_components_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphComponentsQuery>,
) -> ApiResult<Json<crate::model::ComponentsReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    Ok(Json(components_view(&workspace, query.min_size)))
}

async fn graph_bridges_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphBridgesQuery>,
) -> ApiResult<Json<crate::model::BridgesReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    Ok(Json(bridges_view(&workspace)))
}

async fn graph_centrality_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphCentralityQuery>,
) -> ApiResult<Json<crate::query::CentralityReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let report = centrality_view(&workspace, query.directed.unwrap_or(false), query.top)
        .map_err(ApiError::bad_request)?;
    Ok(Json(report))
}

async fn graph_communities_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphCommunitiesQuery>,
) -> ApiResult<Json<crate::query::CommunityReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    Ok(Json(communities_view(&workspace, query.min_size)))
}

fn parse_workbench_axis(raw: Option<&str>) -> ApiResult<WorkbenchAxis> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(WorkbenchAxis::Valid),
        Some(value) => WorkbenchAxis::parse(value)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}"))),
    }
}

fn workbench_temporal_snapshot(
    data: InvestigationData,
    as_of: Option<&str>,
    known_at: Option<&str>,
    axis: WorkbenchAxis,
) -> ApiResult<(InvestigationData, Option<Timestamp>, Option<Timestamp>)> {
    let Some(as_of) = as_of.map(str::trim).filter(|value| !value.is_empty()) else {
        if known_at.is_some() {
            return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
                "known_at requires as_of"
            )));
        }
        return Ok((data, None, None));
    };
    let stamp = parse_rfc3339_query(as_of, "as_of")?;
    let known_at = known_at
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let (valid_at, known_ceiling) = match axis {
        WorkbenchAxis::Valid => (stamp, known_at),
        WorkbenchAxis::Recorded => (stamp, Some(known_at.unwrap_or(stamp))),
    };
    let mut snapshot = snapshot_as_of(&data, TemporalQuery::new(valid_at, known_ceiling));
    if let Some(ceiling) = known_ceiling {
        snapshot
            .entities
            .retain(|entity| entity.created_at <= ceiling);
        let kept: std::collections::BTreeSet<_> =
            snapshot.entities.iter().map(|entity| entity.id).collect();
        snapshot.relationships.retain(|relationship| {
            kept.contains(&relationship.from_id) && kept.contains(&relationship.to_id)
        });
    }
    Ok((snapshot, Some(stamp), known_ceiling))
}

fn optional_trimmed(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|value| !value.is_empty())
}

async fn graph_workbench_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphWorkbenchHttpQuery>,
) -> ApiResult<Json<GraphWorkbenchView>> {
    authorize(&headers, &state.token)?;
    let axis = parse_workbench_axis(query.axis.as_deref())?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let (snapshot, as_of, known_at) = workbench_temporal_snapshot(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        axis,
    )?;
    let ceiling = match optional_trimmed(query.max_marking.as_deref()) {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let (redacted, redaction) = match ceiling {
        Some(marking) => {
            let (data, manifest) = redact_investigation(&snapshot, marking);
            (
                data,
                WorkbenchRedactionSummary::from_counts(Some(marking), &manifest.counts),
            )
        }
        None => (
            snapshot,
            WorkbenchRedactionSummary::from_counts(None, &crate::model::RedactionCounts::default()),
        ),
    };
    let workspace = Workspace::new(redacted);
    let seed_raw = optional_trimmed(query.seed.as_deref());
    let hops = parse_workbench_hops(query.hops, seed_raw.is_some())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}")))?;
    let seed_id = match seed_raw {
        None => None,
        Some(raw) => Some(parse_entity_seed(&workspace, raw).map_err(ApiError::not_found)?),
    };
    let path_from = match optional_trimmed(query.path_from.as_deref()) {
        None => None,
        Some(raw) => Some(parse_entity_seed(&workspace, raw).map_err(ApiError::not_found)?),
    };
    let path_to = match optional_trimmed(query.path_to.as_deref()) {
        None => None,
        Some(raw) => Some(parse_entity_seed(&workspace, raw).map_err(ApiError::not_found)?),
    };
    let (path_from, path_to) = parse_workbench_path_pair(path_from, path_to)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}")))?;
    let entity_kinds = parse_workbench_kinds(query.entity_kinds.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}")))?;
    let predicates = parse_workbench_predicates(query.predicates.as_deref());
    let provenances = parse_workbench_provenances(query.provenance.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}")))?;
    let view = graph_workbench_view(
        &workspace.data,
        &GraphWorkbenchQuery {
            seed_id,
            hops,
            entity_kinds,
            predicates,
            provenances,
            path_from,
            path_to,
        },
        GraphWorkbenchStamp {
            max_marking: ceiling,
            as_of,
            known_at,
            axis: as_of.map(|_| axis),
            redaction,
        },
    );
    Ok(Json(view))
}

fn parse_pattern_of_life_options(
    workspace: &Workspace,
    query: &PatternOfLifeQuery,
) -> ApiResult<PatternOfLifeOptions> {
    let tz_offset_minutes = query.tz_offset_minutes.unwrap_or(0);
    if !(MIN_TZ_OFFSET_MINUTES..=MAX_TZ_OFFSET_MINUTES).contains(&tz_offset_minutes) {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "tz_offset_minutes must be in [{MIN_TZ_OFFSET_MINUTES}, {MAX_TZ_OFFSET_MINUTES}]"
        )));
    }
    let bucket_secs = query.bucket_secs.unwrap_or(DEFAULT_BUCKET_SECS);
    if bucket_secs == 0 || bucket_secs > MAX_BUCKET_SECS {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "bucket_secs must be in 1..={MAX_BUCKET_SECS}"
        )));
    }
    let z_threshold = query.z_threshold.unwrap_or(DEFAULT_Z_THRESHOLD);
    if !z_threshold.is_finite() || z_threshold <= 0.0 {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "z_threshold must be finite and greater than 0"
        )));
    }
    let entity_id = match query.entity_id.as_deref() {
        None => None,
        Some(raw) => Some(parse_entity_seed(workspace, raw).map_err(ApiError::bad_request)?),
    };
    Ok(PatternOfLifeOptions {
        entity_id,
        tz_offset_minutes,
        bucket_secs,
        z_threshold,
        gap_threshold_secs: None,
    })
}

fn parse_co_occurrence_options(
    query: &CoOccurrenceAnalyticsQuery,
) -> ApiResult<CoOccurrenceOptions> {
    let window_secs = query.window_secs.unwrap_or(DEFAULT_WINDOW_SECS);
    if window_secs == 0 || window_secs > MAX_WINDOW_SECS {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "window_secs must be in 1..={MAX_WINDOW_SECS}"
        )));
    }
    Ok(CoOccurrenceOptions {
        window_secs,
        min_co_occurrences: query.min_count.unwrap_or(DEFAULT_MIN_CO_OCCURRENCES),
        limit: query.limit.unwrap_or(DEFAULT_CO_OCCURRENCE_LIMIT),
    })
}

async fn pattern_of_life_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<PatternOfLifeQuery>,
) -> ApiResult<Json<crate::model::PatternOfLifeReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let options = parse_pattern_of_life_options(&workspace, &query)?;
    let report = pattern_of_life_view(&workspace, options).map_err(ApiError::bad_request)?;
    Ok(Json(report))
}

async fn co_occurrence_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<CoOccurrenceAnalyticsQuery>,
) -> ApiResult<Json<crate::model::CoOccurrenceReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    let options = parse_co_occurrence_options(&query)?;
    let report = co_occurrence_view(&workspace, options).map_err(ApiError::bad_request)?;
    Ok(Json(report))
}

async fn graph_diff_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphDiffQuery>,
) -> ApiResult<Json<GraphTemporalDiffView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let axis = match query.axis.as_deref() {
        Some(raw) => TemporalAxis::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.to_string())))?,
        None => TemporalAxis::ValidTime,
    };
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let from = parse_rfc3339_query(&query.from, "from")?;
    let to = parse_rfc3339_query(&query.to, "to")?;
    Ok(Json(graph_temporal_diff_view(
        &data, from, to, axis, known_at,
    )))
}

#[derive(Debug, Deserialize)]
struct TemporalReplayQuery {
    max_frames: Option<String>,
    known_at: Option<String>,
    from: Option<String>,
    to: Option<String>,
    kind: Option<String>,
    min_confidence: Option<String>,
    focus_entity_id: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EgoNetworkStudioQuery {
    hops: Option<String>,
    direction: Option<String>,
    entity_kinds: Option<String>,
    relation_kinds: Option<String>,
    provenance: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    max_nodes: Option<String>,
}

async fn ego_network_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, entity_id)): Path<(String, String)>,
    Query(query): Query<EgoNetworkStudioQuery>,
) -> ApiResult<Json<EgoNetworkView>> {
    authorize(&headers, &state.token)?;
    let entity_uuid = Uuid::parse_str(entity_id.trim()).map_err(|_| {
        ApiError::not_found(color_eyre::eyre::eyre!(
            "entity does not exist in this investigation"
        ))
    })?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = EgoNetworkRequest {
        hops: query.hops,
        direction: query.direction,
        entity_kinds: query.entity_kinds,
        relation_kinds: query.relation_kinds,
        provenance: query.provenance,
        as_of: query.as_of,
        known_at: query.known_at,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        max_nodes: query.max_nodes,
    };
    let spec =
        validate_ego_network_spec(&request, entity_uuid, as_of, known_at).map_err(|error| {
            if error.is_not_found() {
                ApiError::not_found(color_eyre::eyre::eyre!(error))
            } else {
                ApiError::bad_request(color_eyre::eyre::eyre!(error))
            }
        })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match ego_network_studio_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if ego_network_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn temporal_replay_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<TemporalReplayQuery>,
) -> ApiResult<Json<TemporalReplayView>> {
    authorize(&headers, &state.token)?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let from = query
        .from
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "from"))
        .transpose()?;
    let to = query
        .to
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "to"))
        .transpose()?;
    let request = TemporalReplayRequest {
        max_frames: query.max_frames,
        known_at: query.known_at,
        from: query.from,
        to: query.to,
        kind: query.kind,
        min_confidence: query.min_confidence,
        focus_entity_id: query.focus_entity_id,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec = validate_temporal_replay_spec(&request, known_at, from, to).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match temporal_replay_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if temporal_replay_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct TemporalAnomalyStudioQuery {
    bucket: Option<String>,
    window: Option<String>,
    z_threshold: Option<String>,
    min_events: Option<String>,
    entity_id: Option<String>,
    entity_kinds: Option<String>,
    provenance: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    max_anomalies: Option<String>,
}

async fn temporal_anomalies_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<TemporalAnomalyStudioQuery>,
) -> ApiResult<Json<TemporalAnomalyView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = TemporalAnomalyRequest {
        bucket: query.bucket,
        window: query.window,
        z_threshold: query.z_threshold,
        min_events: query.min_events,
        entity_id: query.entity_id,
        entity_kinds: query.entity_kinds,
        provenance: query.provenance,
        as_of: query.as_of,
        known_at: query.known_at,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        max_anomalies: query.max_anomalies,
    };
    let spec = validate_temporal_anomaly_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match temporal_anomalies_studio_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if temporal_anomalies_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct IdentifierCorrelationStudioQuery {
    kinds: Option<String>,
    entity_kinds: Option<String>,
    provenance: Option<String>,
    shared_only: Option<String>,
    min_entities: Option<String>,
    q: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    limit: Option<String>,
}

async fn identifier_correlation_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<IdentifierCorrelationStudioQuery>,
) -> ApiResult<Json<IdentifierCorrelationView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = IdentifierCorrelationRequest {
        kinds: query.kinds,
        entity_kinds: query.entity_kinds,
        provenance: query.provenance,
        shared_only: query.shared_only,
        min_entities: query.min_entities,
        q: query.q,
        as_of: query.as_of,
        known_at: query.known_at,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        limit: query.limit,
    };
    let spec =
        validate_identifier_correlation_spec(&request, as_of, known_at).map_err(|error| {
            if error.is_not_found() {
                ApiError::not_found(color_eyre::eyre::eyre!(error))
            } else {
                ApiError::bad_request(color_eyre::eyre::eyre!(error))
            }
        })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match identifier_correlation_studio_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if identifier_correlation_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct BlindSpotStudioQuery {
    categories: Option<String>,
    severities: Option<String>,
    stale_days: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    limit: Option<String>,
}

async fn blindspot_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<BlindSpotStudioQuery>,
) -> ApiResult<Json<BlindSpotStudioView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = BlindSpotStudioRequest {
        categories: query.categories,
        severities: query.severities,
        stale_days: query.stale_days,
        as_of: query.as_of,
        known_at: query.known_at,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        limit: query.limit,
    };
    let spec = validate_blindspot_studio_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match blindspot_studio_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if blindspot_studio_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct HealthStudioQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    stale_days: Option<String>,
    severity: Option<String>,
    category: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

async fn health_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<HealthStudioQuery>,
) -> ApiResult<Json<OntologyHealthView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = HealthStudioRequest {
        as_of: query.as_of,
        known_at: query.known_at,
        stale_days: query.stale_days,
        severity: query.severity,
        category: query.category,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec = validate_health_studio_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let reference_time = as_of.unwrap_or_else(Utc::now);
    match health_studio_view(&data, &spec, reference_time) {
        Ok(view) => Ok(Json(view)),
        Err(error) if health_studio_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct RelationshipStudioQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    kind: Option<String>,
    source_kind: Option<String>,
    target_kind: Option<String>,
    provenance: Option<String>,
    min_confidence: Option<String>,
    uncorroborated_only: Option<String>,
    risk: Option<String>,
    q: Option<String>,
    limit: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

async fn relationship_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<RelationshipStudioQuery>,
) -> ApiResult<Json<RelationshipStudioView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = RelationshipStudioRequest {
        as_of: query.as_of,
        known_at: query.known_at,
        kind: query.kind,
        source_kind: query.source_kind,
        target_kind: query.target_kind,
        provenance: query.provenance,
        min_confidence: query.min_confidence,
        uncorroborated_only: query.uncorroborated_only,
        risk: query.risk,
        q: query.q,
        limit: query.limit,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec = validate_relationship_studio_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let reference_time = as_of.unwrap_or_else(Utc::now);
    match relationship_studio_view(&data, &spec, reference_time) {
        Ok(view) => Ok(Json(view)),
        Err(error) if relationship_studio_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct EvidenceVaultQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    stale_days: Option<String>,
    provenance: Option<String>,
    source: Option<String>,
    nato_reliability: Option<String>,
    flag: Option<String>,
    q: Option<String>,
    limit: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

async fn evidence_vault_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<EvidenceVaultQuery>,
) -> ApiResult<Json<EvidenceVaultView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = EvidenceVaultRequest {
        as_of: query.as_of,
        known_at: query.known_at,
        stale_days: query.stale_days,
        provenance: query.provenance,
        source: query.source,
        nato_reliability: query.nato_reliability,
        flag: query.flag,
        q: query.q,
        limit: query.limit,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec = validate_evidence_vault_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let reference_time = as_of.unwrap_or_else(Utc::now);
    match evidence_vault_view(&data, &spec, reference_time) {
        Ok(view) => Ok(Json(view)),
        Err(error) if evidence_vault_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct AssertionConflictStudioQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    severity: Option<String>,
    conflict_kind: Option<String>,
    entity_kind: Option<String>,
    key: Option<String>,
    provenance: Option<String>,
    q: Option<String>,
    include_resolved: Option<String>,
    limit: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

async fn assertion_conflict_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<AssertionConflictStudioQuery>,
) -> ApiResult<Json<AssertionConflictStudioView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = AssertionConflictStudioRequest {
        as_of: query.as_of,
        known_at: query.known_at,
        severity: query.severity,
        conflict_kind: query.conflict_kind,
        entity_kind: query.entity_kind,
        key: query.key,
        provenance: query.provenance,
        q: query.q,
        include_resolved: query.include_resolved,
        limit: query.limit,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec =
        validate_assertion_conflict_studio_spec(&request, as_of, known_at).map_err(|error| {
            if error.is_not_found() {
                ApiError::not_found(color_eyre::eyre::eyre!(error))
            } else {
                ApiError::bad_request(color_eyre::eyre::eyre!(error))
            }
        })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let reference_time = as_of.unwrap_or_else(Utc::now);
    match assertion_conflict_studio_view(&data, &spec, reference_time) {
        Ok(view) => Ok(Json(view)),
        Err(error) if assertion_conflict_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct ReleaseReadinessQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    strict: Option<String>,
    release_ceiling: Option<String>,
    target_marking: Option<String>,
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
}

async fn release_readiness_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ReleaseReadinessQuery>,
) -> ApiResult<Json<ReleaseReadinessView>> {
    authorize(&headers, &state.token)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let request = ReleaseReadinessRequest {
        as_of: query.as_of,
        known_at: query.known_at,
        strict: query.strict,
        release_ceiling: query.release_ceiling,
        target_marking: query.target_marking,
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
    };
    let spec = validate_release_readiness_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let reference_time = as_of.unwrap_or_else(Utc::now);
    match release_readiness_view(&data, &spec, reference_time) {
        Ok(view) => Ok(Json(view)),
        Err(error) if release_readiness_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct CaseCompareQuery {
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    match_mode: Option<String>,
    entity_kind: Option<String>,
    q: Option<String>,
    limit: Option<String>,
}

async fn case_compare_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, other_id)): Path<(String, String)>,
    Query(query): Query<CaseCompareQuery>,
) -> ApiResult<Json<CaseCompareView>> {
    authorize(&headers, &state.token)?;
    let request = CaseCompareRequest {
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        match_mode: query.match_mode,
        entity_kind: query.entity_kind,
        q: query.q,
        limit: query.limit,
    };
    let spec = validate_case_compare_spec(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let left = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let right = store
        .require_investigation(&other_id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    if spec
        .marking_ceiling
        .is_some_and(|ceiling| left.marking.exceeds(ceiling) || right.marking.exceeds(ceiling))
    {
        return Err(ApiError::not_found(color_eyre::eyre::eyre!(
            "investigation not found"
        )));
    }
    if left.id == right.id {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "cannot compare an investigation with itself"
        )));
    }
    let left_data = store
        .load_investigation(left.id)
        .map_err(ApiError::internal)?;
    let right_data = store
        .load_investigation(right.id)
        .map_err(ApiError::internal)?;
    match case_compare_view(&left_data, &right_data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if case_compare_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn assertion_conflict_resolve_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<AssertionConflictResolveView>> {
    authorize(&headers, &state.token)?;
    enforce_assertion_conflict_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: AssertionConflictResolveRequest =
        serde_json::from_slice(&body).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "malformed assertion conflict JSON: {error}"
            ))
        })?;
    let spec = validate_assertion_conflict_resolve_request(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    match apply_assertion_conflict_resolve(&mut store, investigation.id, &spec, Utc::now()) {
        Ok(view) => Ok(Json(view)),
        Err(crate::query::AssertionConflictApplyError::Plan(error)) if error.is_not_found() => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(crate::query::AssertionConflictApplyError::Plan(error)) => {
            Err(ApiError::bad_request(color_eyre::eyre::eyre!(error)))
        }
        Err(crate::query::AssertionConflictApplyError::Store(error)) => {
            Err(ApiError::internal(error))
        }
    }
}

async fn graph_as_of_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphAsOfQuery>,
) -> ApiResult<Json<GraphAsOfView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let valid_raw = query
        .valid_at
        .as_deref()
        .or(query.as_of.as_deref())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "valid_at (or as_of) query parameter is required"
            ))
        })?;
    let valid_at = parse_rfc3339_query(valid_raw, "valid_at")?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    Ok(Json(graph_as_of_view(
        &data,
        TemporalQuery::new(valid_at, known_at),
    )))
}

async fn graph_motifs_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphMotifsQuery>,
) -> ApiResult<Json<crate::query::MotifsReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of(data, query.as_of.as_deref(), query.known_at.as_deref())?;
    let max_marking = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let options = MotifsOptions {
        min_star_degree: query.min_star_degree.unwrap_or(DEFAULT_MIN_STAR_DEGREE),
        min_shared_pivots: query.min_shared_pivots.unwrap_or(DEFAULT_MIN_SHARED_PIVOTS),
        max_motifs: query.limit.unwrap_or(DEFAULT_MAX_MOTIFS),
        max_marking,
    };
    let report = motifs_view(&workspace, options).map_err(|error| {
        if motif_error_is_not_found(&error) {
            ApiError::not_found(color_eyre::eyre::eyre!("{error}"))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!("{error}"))
        }
    })?;
    Ok(Json(report))
}

async fn graph_cycles_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphCyclesQuery>,
) -> ApiResult<Json<crate::query::CyclesReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = workspace_as_of(data, query.as_of.as_deref(), query.known_at.as_deref())?;
    let max_marking = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let directed = if query.undirected == Some(true) {
        false
    } else {
        query.directed.unwrap_or(true)
    };
    let options = CyclesOptions {
        directed,
        max_cycle_len: query.max_len.unwrap_or(DEFAULT_MAX_CYCLE_LEN),
        max_cycles: query.limit.unwrap_or(DEFAULT_MAX_CYCLES),
        step_budget: DEFAULT_CYCLE_STEP_BUDGET,
        max_marking,
    };
    let report = cycles_view(&workspace, options).map_err(|error| {
        if motif_error_is_not_found(&error) {
            ApiError::not_found(color_eyre::eyre::eyre!("{error}"))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!("{error}"))
        }
    })?;
    Ok(Json(report))
}

async fn graph_ego_diff_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GraphEgoDiffQuery>,
) -> ApiResult<Json<crate::query::EgoDiffReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let max_marking = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let axis = match query.axis.as_deref() {
        Some(raw) => TemporalAxis::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!("{error}")))?,
        None => TemporalAxis::ValidTime,
    };
    let options = EgoDiffOptions {
        entity_id: Uuid::nil(),
        from: parse_rfc3339_query(&query.from, "from")?,
        to: parse_rfc3339_query(&query.to, "to")?,
        depth: query.depth.unwrap_or(DEFAULT_EGO_DEPTH),
        axis,
        known_at: query
            .known_at
            .as_deref()
            .map(|value| parse_rfc3339_query(value, "known_at"))
            .transpose()?,
        max_marking,
    };
    let report = ego_diff_view(&workspace, &query.entity, options).map_err(|error| {
        let text = error.to_string();
        if text.contains("unknown entity") || text.contains("no entity") {
            ApiError::not_found(error)
        } else {
            ApiError::bad_request(error)
        }
    })?;
    Ok(Json(report))
}

#[derive(Debug, Deserialize)]
struct SnapshotDiffQuery {
    from: Option<String>,
    to: Option<String>,
    base_source: Option<String>,
    head_source: Option<String>,
    collector: Option<String>,
    latest: Option<bool>,
    max_marking: Option<String>,
}

fn parse_optional_source_id(raw: Option<&str>, name: &str) -> ApiResult<Option<Uuid>> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Uuid::parse_str(value.trim()).map(Some).map_err(|_| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "invalid UUID for {name}: {value:?}"
            ))
        }),
    }
}

async fn geo_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<GeoView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(geo_view(&data)))
}

#[derive(Debug, Deserialize)]
struct GeoStudioQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    radius_km: Option<String>,
}

async fn geo_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<GeoStudioQuery>,
) -> ApiResult<Json<GeoStudioView>> {
    authorize(&headers, &state.token)?;
    let radius_km = parse_geo_studio_radius_km(query.radius_km.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let original = data.clone();
    let mut workspace = workspace_as_of_redacted(
        data,
        query.as_of.as_deref(),
        query.known_at.as_deref(),
        query.max_marking.as_deref(),
    )?;
    if let Some(as_of) = query.as_of.as_deref() {
        let valid_at = parse_rfc3339_query(as_of, "as_of")?;
        let known_at = query
            .known_at
            .as_deref()
            .map(|value| parse_rfc3339_query(value, "known_at"))
            .transpose()?;
        materialize_geo_studio_as_of(
            &original,
            &mut workspace.data,
            TemporalQuery::new(valid_at, known_at),
        );
    }
    Ok(Json(geo_studio_view(&workspace.data, radius_km)))
}

async fn snapshot_diff_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<SnapshotDiffQuery>,
) -> ApiResult<Json<SnapshotDelta>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let from = match query.from.as_deref() {
        Some(raw) => Some(TemporalQuery::new(parse_rfc3339_query(raw, "from")?, None)),
        None => None,
    };
    let to = match query.to.as_deref() {
        Some(raw) => Some(TemporalQuery::new(parse_rfc3339_query(raw, "to")?, None)),
        None => None,
    };
    let base_source = parse_optional_source_id(query.base_source.as_deref(), "base_source")?;
    let head_source = parse_optional_source_id(query.head_source.as_deref(), "head_source")?;
    let options = SnapshotDeltaOptions {
        from,
        to,
        base_source,
        head_source,
        collector: query.collector.clone(),
        latest: query.latest.unwrap_or(false),
        max_marking: ceiling,
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let delta = snapshot_delta_view(&data, options).map_err(|error| {
        if delta_error_is_not_found(&error) {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    Ok(Json(delta))
}

#[derive(Debug, Deserialize)]
struct ListSnapshotsQuery {
    collector: Option<String>,
    target: Option<String>,
    max_marking: Option<String>,
}

async fn list_snapshots_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ListSnapshotsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let filter = CollectorSnapshotFilter {
        collector: query.collector,
        target: query.target,
        max_marking: ceiling,
    };
    let snapshots = list_collector_snapshots_view(&data, filter);
    Ok(Json(serde_json::json!({ "snapshots": snapshots })))
}

#[derive(Debug, Deserialize)]
struct SnapshotsDiffQuery {
    /// Baseline snapshot Source UUID (`from` alias).
    from: Option<String>,
    /// Compare snapshot Source UUID (`to` alias).
    to: Option<String>,
    /// Alias for [`Self::from`].
    base_id: Option<String>,
    /// Alias for [`Self::to`].
    head_id: Option<String>,
    max_marking: Option<String>,
}

fn parse_required_source_id(raw: &str, name: &str) -> ApiResult<Uuid> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "{name} is required"
        )));
    }
    Uuid::parse_str(trimmed).map_err(|_| {
        ApiError::bad_request(color_eyre::eyre::eyre!(
            "invalid UUID for {name}: {trimmed:?}"
        ))
    })
}

fn resolve_snapshots_diff_pair(query: &SnapshotsDiffQuery) -> ApiResult<(Uuid, Uuid)> {
    let from_raw = query
        .from
        .as_deref()
        .or(query.base_id.as_deref())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!("from (or base_id) is required"))
        })?;
    let to_raw = query
        .to
        .as_deref()
        .or(query.head_id.as_deref())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!("to (or head_id) is required"))
        })?;
    let base_source = parse_required_source_id(from_raw, "from")?;
    let head_source = parse_required_source_id(to_raw, "to")?;
    Ok((base_source, head_source))
}

/// Diff two snapshot (source) UUIDs via the pure PR #86 engine.
///
/// Accepts `from`/`to` or `base_id`/`head_id`. Served at both `/snapshots/diff`
/// and `/snapshots/delta`. Cross-investigation IDs resolve as unknown sources → **404**.
async fn snapshots_diff_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<SnapshotsDiffQuery>,
) -> ApiResult<Json<SnapshotDelta>> {
    authorize(&headers, &state.token)?;
    let (base_source, head_source) = resolve_snapshots_diff_pair(&query)?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let options = SnapshotDeltaOptions {
        from: None,
        to: None,
        base_source: Some(base_source),
        head_source: Some(head_source),
        collector: None,
        latest: false,
        max_marking: ceiling,
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let delta = snapshot_delta_view(&data, options).map_err(|error| {
        if delta_error_is_not_found(&error) {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    Ok(Json(delta))
}

async fn list_hypotheses_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<MaxMarkingQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_max_marking_query(&query)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let data = match ceiling {
        Some(marking) => redact_investigation(&data, marking).0,
        None => data,
    };
    Ok(Json(serde_json::json!({ "hypotheses": data.hypotheses })))
}

#[derive(Debug, Deserialize)]
struct CreateHypothesisBody {
    title: String,
    #[serde(default)]
    statement: String,
    marking: Option<String>,
}

async fn create_hypothesis_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CreateHypothesisBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Hypothesis>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let marking = match body.marking.as_deref() {
        None => Marking::Unmarked,
        Some(raw) => Marking::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
    };
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let hypothesis = store
        .add_hypothesis(
            investigation.id,
            &body.title,
            &body.statement,
            marking,
            Provenance::Analyst,
        )
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok((StatusCode::CREATED, Json(hypothesis)))
}

#[derive(Debug, Deserialize)]
struct UpdateHypothesisBody {
    status: String,
}

async fn update_hypothesis_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, hid)): Path<(String, String)>,
    body: Result<Json<UpdateHypothesisBody>, JsonRejection>,
) -> ApiResult<Json<Hypothesis>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let status = HypothesisStatus::require(&body.status)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let hypothesis_id = Uuid::parse_str(hid.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid hypothesis id")))?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let hypothesis = store
        .set_hypothesis_status(investigation.id, hypothesis_id, status)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist") || message.contains("does not belong") {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(hypothesis))
}

async fn list_hypothesis_evidence_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<MaxMarkingQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_max_marking_query(&query)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let data = match ceiling {
        Some(marking) => redact_investigation(&data, marking).0,
        None => data,
    };
    Ok(Json(serde_json::json!({
        "evidence": data.hypothesis_evidence
    })))
}

async fn hypotheses_matrix_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<MaxMarkingQuery>,
) -> ApiResult<Json<AchMatrix>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_max_marking_query(&query)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let data = match ceiling {
        Some(marking) => redact_investigation(&data, marking).0,
        None => data,
    };
    Ok(Json(ach_matrix(
        &data.hypotheses,
        &data.hypothesis_evidence,
    )))
}

#[derive(Debug, Deserialize)]
struct AchSensitivityQuery {
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    nato_weighted: Option<String>,
    q: Option<String>,
}

async fn ach_sensitivity_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<AchSensitivityQuery>,
) -> ApiResult<Json<AchSensitivityView>> {
    authorize(&headers, &state.token)?;
    let request = AchSensitivityRequest {
        marking_ceiling: query.marking_ceiling,
        max_marking: query.max_marking,
        nato_weighted: query.nato_weighted,
        q: query.q,
    };
    let spec = validate_ach_sensitivity_spec(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match ach_sensitivity_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if ach_sensitivity_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn ach_simulate_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<AchSimulateView>> {
    authorize(&headers, &state.token)?;
    enforce_ach_simulate_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: AchSimulateRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!(
            "malformed ach simulate JSON: {error}"
        ))
    })?;
    let spec = validate_ach_simulate_request(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match ach_simulate_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if ach_sensitivity_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct ScoreHypothesisEvidenceBody {
    evidence_kind: String,
    evidence_id: String,
    stance: String,
    weight: Option<String>,
    #[serde(default)]
    rationale: String,
}

async fn score_hypothesis_evidence_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, hid)): Path<(String, String)>,
    body: Result<Json<ScoreHypothesisEvidenceBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<HypothesisEvidence>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let hypothesis_id = Uuid::parse_str(hid.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid hypothesis id")))?;
    let evidence_kind = EvidenceKind::require(&body.evidence_kind)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let evidence_id = Uuid::parse_str(body.evidence_id.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid evidence_id")))?;
    let stance = EvidenceStance::require(&body.stance)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let weight = match body.weight.as_deref() {
        None => EvidenceWeight::Medium,
        Some(raw) => EvidenceWeight::require(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
    };
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let link = store
        .score_hypothesis_evidence(
            investigation.id,
            LinkHypothesisEvidence {
                hypothesis_id,
                evidence_kind,
                evidence_id,
                stance,
                weight,
                rationale: body.rationale,
                provenance: Provenance::Analyst,
            },
        )
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist") || message.contains("does not belong") {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok((StatusCode::OK, Json(link)))
}

#[derive(Debug, Deserialize)]
struct UnlinkHypothesisEvidenceQuery {
    evidence_kind: String,
    evidence_id: String,
}

async fn unlink_hypothesis_evidence_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, hid)): Path<(String, String)>,
    Query(query): Query<UnlinkHypothesisEvidenceQuery>,
) -> ApiResult<Json<HypothesisEvidence>> {
    authorize(&headers, &state.token)?;
    let hypothesis_id = Uuid::parse_str(hid.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid hypothesis id")))?;
    let evidence_kind = EvidenceKind::require(&query.evidence_kind)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let evidence_id = Uuid::parse_str(query.evidence_id.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid evidence_id")))?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let link = store
        .unlink_hypothesis_evidence(investigation.id, hypothesis_id, evidence_kind, evidence_id)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist")
                || message.contains("does not belong")
                || message.contains("is not linked")
            {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(link))
}

#[derive(Debug, Deserialize)]
struct CorroborationQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

async fn corroboration_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<CorroborationQuery>,
) -> ApiResult<Json<CorroborationReport>> {
    authorize(&headers, &state.token)?;
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let workspace = workspace_as_of(data, query.as_of.as_deref(), query.known_at.as_deref())?;
    let data = match ceiling {
        Some(marking) => redact_investigation(&workspace.data, marking).0,
        None => workspace.data,
    };
    Ok(Json(analyze_corroboration_as_of(&data, known_at)))
}

#[derive(Debug, Deserialize)]
struct OqlBody {
    query: String,
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

async fn oql_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<OqlBody>, JsonRejection>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let as_of = body
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = body
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let ceiling = match body.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let matches = run_oql_view(&workspace, &body.query, as_of, known_at, ceiling)
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({ "matches": matches })))
}

async fn query_builder_run_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<VisualQueryResultView>> {
    authorize(&headers, &state.token)?;
    if body.len() > MAX_VISUAL_QUERY_PAYLOAD_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "query-builder payload is {} bytes; maximum is {MAX_VISUAL_QUERY_PAYLOAD_BYTES} bytes",
            body.len()
        )));
    }
    let request: VisualQueryRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!(
            "malformed query-builder JSON: {error}"
        ))
    })?;
    let as_of = request
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = request
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let spec = validate_visual_query_spec(&request, as_of, known_at)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let view = run_visual_query_view(&data, &spec)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    Ok(Json(view))
}

async fn pathfinding_analyze_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<PathfindingView>> {
    authorize(&headers, &state.token)?;
    enforce_pathfinding_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: PathfindingRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!(
            "malformed pathfinding JSON: {error}"
        ))
    })?;
    let as_of = request
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = request
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let spec = validate_pathfinding_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match pathfinding_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if pathfinding_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn compare_entities_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<CompareEntitiesView>> {
    authorize(&headers, &state.token)?;
    enforce_compare_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: CompareEntitiesRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!("malformed compare JSON: {error}"))
    })?;
    let as_of = request
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = request
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    let spec = validate_compare_spec(&request, as_of, known_at).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match compare_entities_view(&data, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(error) if compare_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct SaveViewBody {
    name: String,
    query: String,
    #[serde(default)]
    description: String,
    default_max_marking: Option<String>,
}

async fn list_views_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let views = store
        .list_saved_views(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({ "views": views })))
}

async fn save_view_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<SaveViewBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<SavedView>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let ceiling = match body.default_max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let view = store
        .save_view(
            investigation.id,
            &body.name,
            &body.description,
            &body.query,
            ceiling,
        )
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok((StatusCode::OK, Json(view)))
}

#[derive(Debug, Deserialize)]
struct RunViewQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

async fn run_view_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, name)): Path<(String, String)>,
    Query(query): Query<RunViewQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let view = store
        .get_saved_view(investigation.id, &name)
        .map_err(ApiError::internal)?
        .ok_or_else(|| {
            ApiError::not_found(color_eyre::eyre::eyre!(
                "saved view {name:?} does not exist"
            ))
        })?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let caller = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let ceiling = effective_view_marking(view.default_max_marking, caller);
    let matches = run_oql_view(&workspace, &view.query, as_of, known_at, ceiling)
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({
        "view": view,
        "matches": matches,
    })))
}

async fn delete_view_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, name)): Path<(String, String)>,
) -> ApiResult<Json<SavedView>> {
    authorize(&headers, &state.token)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let view = store
        .delete_saved_view(investigation.id, &name)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist") {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize)]
struct ViewsStudioQuery {
    max_marking: Option<String>,
    kind: Option<String>,
    q: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LineageStudioQuery {
    entity_id: Option<String>,
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

async fn lineage_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<LineageStudioQuery>,
) -> ApiResult<Json<LineageStudioView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let max_marking = parse_optional_ceiling_marking(query.max_marking.as_deref())?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let entity_id = match query.entity_id.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(
            Uuid::parse_str(raw.trim())
                .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid entity_id")))?,
        ),
    };
    let options = LineageStudioOptions {
        max_marking,
        as_of,
        known_at,
        entity_id,
    };
    match lineage_studio_view(&data, &options) {
        Ok(view) => Ok(Json(view)),
        Err(error) if lineage_studio_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

#[derive(Debug, Deserialize)]
struct Dossier360Query {
    marking_ceiling: Option<String>,
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

async fn dossier_360_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, entity_id)): Path<(String, String)>,
    Query(query): Query<Dossier360Query>,
) -> ApiResult<Json<Dossier360View>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let entity_uuid = Uuid::parse_str(entity_id.trim()).map_err(|_| {
        ApiError::not_found(color_eyre::eyre::eyre!(
            "entity does not exist in this investigation"
        ))
    })?;
    let ceiling_raw = query
        .marking_ceiling
        .as_deref()
        .or(query.max_marking.as_deref());
    let marking_ceiling = parse_optional_ceiling_marking(ceiling_raw)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let options = Dossier360Options {
        entity_id: entity_uuid,
        marking_ceiling,
        as_of,
        known_at,
    };
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let merges = store
        .list_entity_merges(investigation.id)
        .map_err(ApiError::internal)?;
    let other_cases = crate::query::load_all_investigations(&store).map_err(ApiError::internal)?;
    match dossier_360_view(&data, &other_cases, &merges, &options) {
        Ok(view) => Ok(Json(view)),
        Err(error) if dossier_360_error_is_not_found(&error) => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(error) => Err(ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn views_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ViewsStudioQuery>,
) -> ApiResult<Json<ViewsStudioView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let max_marking = parse_optional_ceiling_marking(query.max_marking.as_deref())?;
    let kind = parse_views_studio_kind(query.kind.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let options = ViewsStudioOptions {
        max_marking,
        kind,
        q: query.q,
        as_of,
        known_at,
    };
    Ok(Json(views_studio_view(&data, &options)))
}

#[derive(Debug, Deserialize)]
struct WorkbenchLayoutsQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

async fn workbench_layouts_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<WorkbenchLayoutsQuery>,
) -> ApiResult<Json<WorkbenchLayoutsView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let max_marking = parse_optional_ceiling_marking(query.max_marking.as_deref())?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let options = WorkbenchLayoutsOptions {
        max_marking,
        as_of,
        known_at,
    };
    Ok(Json(workbench_layouts_view(&data, &options)))
}

#[derive(Debug, Deserialize)]
struct PreviewViewQuery {
    as_of: Option<String>,
    known_at: Option<String>,
    max_marking: Option<String>,
}

async fn preview_view_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, name)): Path<(String, String)>,
    Query(query): Query<PreviewViewQuery>,
) -> ApiResult<Json<ViewsStudioPreview>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let view = store
        .resolve_saved_view(investigation.id, &name)
        .map_err(ApiError::internal)?
        .ok_or_else(|| {
            ApiError::not_found(color_eyre::eyre::eyre!(
                "saved view {name:?} does not exist"
            ))
        })?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let max_marking = parse_optional_ceiling_marking(query.max_marking.as_deref())?;
    let preview =
        views_studio_preview(&data, &view, max_marking, as_of, known_at).map_err(|error| {
            if views_studio_error_is_not_found(&error) {
                ApiError::not_found(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(preview))
}

#[derive(Debug, Deserialize)]
struct UpdateViewBody {
    name: Option<String>,
    description: Option<String>,
    query: Option<String>,
    default_max_marking: Option<String>,
}

async fn update_view_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, name)): Path<(String, String)>,
    body: Result<Json<UpdateViewBody>, JsonRejection>,
) -> ApiResult<Json<SavedView>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let default_max_marking = match body.default_max_marking.as_deref() {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("null")
                || trimmed.eq_ignore_ascii_case("none")
                || trimmed.eq_ignore_ascii_case("clear")
            {
                Some(None)
            } else {
                Some(Some(Marking::parse(trimmed).map_err(|error| {
                    ApiError::bad_request(color_eyre::eyre::eyre!(error))
                })?))
            }
        }
    };
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let view = store
        .update_saved_view(
            investigation.id,
            &name,
            body.name.as_deref(),
            body.description.as_deref(),
            body.query.as_deref(),
            default_max_marking,
        )
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist") {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(view))
}

fn parse_optional_ceiling_marking(raw: Option<&str>) -> ApiResult<Option<Marking>> {
    match raw {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Marking::parse(value)
            .map(Some)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

async fn get_schema_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<OntologySchemaPage>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let page = store
        .get_ontology_schema_page(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(page))
}

async fn put_schema_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<OntologySchema>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<OntologySchemaSaveResult>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let normalized = validate_schema_definition(&body)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.to_string())))?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let page = store
        .set_ontology_schema_page(investigation.id, &normalized)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let conformance = schema_conformance_view(
        &data,
        Some(&page.schema),
        &SchemaValidationOptions::default(),
    );
    let updated_at = page.updated_at.ok_or_else(|| {
        ApiError::internal(color_eyre::eyre::eyre!(
            "ontology schema page missing updated_at after save"
        ))
    })?;
    Ok((
        StatusCode::OK,
        Json(OntologySchemaSaveResult {
            schema: page.schema,
            configured: page.configured,
            updated_at,
            conformance,
        }),
    ))
}

async fn delete_schema_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let cleared = store
        .clear_ontology_schema(investigation.id)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::internal(error)
            }
        })?;
    Ok(Json(serde_json::json!({ "cleared": cleared })))
}

#[derive(Debug, Deserialize)]
struct SchemaValidateQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

fn parse_schema_validation_options(
    query: &SchemaValidateQuery,
) -> ApiResult<SchemaValidationOptions> {
    let as_of = query
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = query
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    let ceiling = match query.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    Ok(SchemaValidationOptions {
        max_marking: ceiling,
        as_of,
        known_at,
    })
}

async fn validate_schema_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<SchemaValidateQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let schema = store
        .get_ontology_schema(investigation.id)
        .map_err(ApiError::internal)?
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "investigation has no ontology schema configured"
            ))
        })?;
    let opts = parse_schema_validation_options(&query)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let report = validate_investigation_schema(&data, &schema, &opts);
    Ok(Json(serde_json::json!(report)))
}

async fn schema_conformance_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<SchemaValidateQuery>,
) -> ApiResult<Json<SchemaConformanceReport>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let schema = store
        .get_ontology_schema(investigation.id)
        .map_err(ApiError::internal)?;
    let opts = parse_schema_validation_options(&query)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let report = schema_conformance_view(&data, schema.as_ref(), &opts);
    Ok(Json(report))
}

fn map_watch_store_error(error: color_eyre::eyre::Report) -> ApiError {
    let message = error.to_string();
    if message.contains("does not exist") {
        ApiError::not_found(error)
    } else if message.contains("cannot modify") || message.contains("reader") {
        ApiError::forbidden(error)
    } else {
        ApiError::bad_request(error)
    }
}

fn parse_uuid_path(raw: &str, label: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid {label} {raw:?}")))
}

#[derive(Debug, Deserialize)]
struct AddWatchBody {
    name: String,
    severity: String,
    condition: WatchCondition,
    #[serde(default = "default_watch_enabled")]
    enabled: bool,
    max_marking: Option<String>,
}

fn default_watch_enabled() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct UpdateWatchBody {
    name: Option<String>,
    severity: Option<String>,
    condition: Option<WatchCondition>,
    enabled: Option<bool>,
    /// When present: empty / `null` / `none` / `clear` clears the ceiling; otherwise sets it.
    max_marking: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EvaluateWatchesBody {
    rule_id: Option<Uuid>,
    #[serde(default)]
    auto_resolve: bool,
}

#[derive(Debug, Deserialize)]
struct AlertsQuery {
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TriageAlertBody {
    status: String,
    note: Option<String>,
}

async fn list_watches_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let rules = store
        .list_watch_rules(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({ "watches": rules })))
}

async fn add_watch_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<AddWatchBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<WatchRule>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let severity = WatchSeverity::parse(&body.severity)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    body.condition
        .validate()
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let ceiling = match body.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let rule = store
        .add_watch_rule(
            investigation.id,
            &body.name,
            severity,
            body.condition,
            ceiling,
            body.enabled,
        )
        .map_err(map_watch_store_error)?;
    Ok((StatusCode::OK, Json(rule)))
}

async fn update_watch_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, rule_id)): Path<(String, String)>,
    body: Result<Json<UpdateWatchBody>, JsonRejection>,
) -> ApiResult<Json<WatchRule>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let rule_id = parse_uuid_path(&rule_id, "rule id")?;
    let severity = match body.severity.as_deref() {
        None => None,
        Some(raw) => Some(
            WatchSeverity::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    if let Some(condition) = &body.condition {
        condition
            .validate()
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    }
    let max_marking = match body.max_marking.as_deref() {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("null")
                || trimmed.eq_ignore_ascii_case("none")
                || trimmed.eq_ignore_ascii_case("clear")
            {
                Some(None)
            } else {
                Some(Some(Marking::parse(trimmed).map_err(|error| {
                    ApiError::bad_request(color_eyre::eyre::eyre!(error))
                })?))
            }
        }
    };
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let rule = store
        .update_watch_rule(
            investigation.id,
            rule_id,
            crate::storage::WatchRuleUpdate {
                name: body.name,
                severity,
                condition: body.condition,
                enabled: body.enabled,
                max_marking,
            },
        )
        .map_err(map_watch_store_error)?;
    Ok(Json(rule))
}

async fn delete_watch_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, rule_id)): Path<(String, String)>,
) -> ApiResult<Json<WatchRule>> {
    authorize(&headers, &state.token)?;
    let rule_id = parse_uuid_path(&rule_id, "rule id")?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let rule = store
        .remove_watch_rule(investigation.id, rule_id)
        .map_err(map_watch_store_error)?;
    Ok(Json(rule))
}

async fn evaluate_watches_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<EvaluateWatchesBody>, JsonRejection>,
) -> ApiResult<Json<WatchEvaluationReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let report = evaluate_watches_view(
        &mut store,
        investigation.id,
        body.rule_id,
        body.auto_resolve,
    )
    .map_err(map_watch_store_error)?;
    Ok(Json(report))
}

async fn list_alerts_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<AlertsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let status = match query.status.as_deref() {
        None => None,
        Some(raw) => Some(
            AlertStatus::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let alerts = store
        .list_alerts(investigation.id, status)
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({ "alerts": alerts })))
}

async fn triage_alert_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, alert_id)): Path<(String, String)>,
    body: Result<Json<TriageAlertBody>, JsonRejection>,
) -> ApiResult<Json<Alert>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let alert_id = parse_uuid_path(&alert_id, "alert id")?;
    let status = AlertStatus::parse(&body.status)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let alert = store
        .triage_alert(investigation.id, alert_id, status, body.note.as_deref())
        .map_err(map_watch_store_error)?;
    Ok(Json(alert))
}

async fn list_entity_conflicts(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, entity_id)): Path<(String, String)>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let resolved =
        crate::query::parse_entity_seed(&workspace, &entity_id).map_err(ApiError::not_found)?;
    let conflicts = store
        .entity_conflicts(resolved)
        .map_err(ApiError::not_found)?;
    Ok(Json(serde_json::json!({ "conflicts": conflicts })))
}

#[derive(Debug, Deserialize)]
struct ResolutionStudioQuery {
    max_marking: Option<String>,
    min_score: Option<String>,
    entity_kind: Option<String>,
}

async fn resolution_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ResolutionStudioQuery>,
) -> ApiResult<Json<ResolutionStudioView>> {
    authorize(&headers, &state.token)?;
    let min_score = parse_resolution_studio_min_score(query.min_score.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let entity_kind = parse_resolution_studio_entity_kind(query.entity_kind.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let max_marking = match query.max_marking.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let merges = store
        .list_entity_merges(investigation.id)
        .map_err(ApiError::internal)?;
    let options = ResolutionStudioOptions {
        max_marking,
        min_score,
        entity_kind,
    };
    Ok(Json(resolution_studio_view(&data, &merges, &options)))
}

async fn suggest_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    Ok(Json(serde_json::json!({
        "suggestions": resolution_suggestion_views(&workspace)
    })))
}

#[derive(Debug, Deserialize)]
struct MergeResolutionBody {
    entity_ids: Vec<String>,
    canonical_id: String,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RejectResolutionBody {
    entity_a: String,
    entity_b: String,
    #[serde(default)]
    reason: Option<String>,
}

fn map_resolution_store_error(error: color_eyre::eyre::Report) -> ApiError {
    let message = error.to_string();
    if message.contains("does not exist")
        || message.contains("unknown entity")
        || message.contains("no entity")
    {
        ApiError::not_found(error)
    } else if message.contains("cannot modify") || message.contains("reader") {
        ApiError::forbidden(error)
    } else if message.contains("already unmerged")
        || message.contains("subsequently absorbed")
        || message.contains("no longer exists")
    {
        ApiError::conflict(error)
    } else {
        ApiError::bad_request(error)
    }
}

#[derive(Debug, Deserialize)]
struct UnmergeResolutionBody {
    merge_id: String,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PairwiseMergeBody {
    survivor_id: String,
    absorbed_id: String,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct UnmergeReasonBody {
    #[serde(default)]
    reason: Option<String>,
}

fn require_analyst_reason(raw: &str, label: &str) -> ApiResult<String> {
    let reason = raw.trim();
    if reason.is_empty() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "{label} requires a non-empty analyst rationale"
        )));
    }
    Ok(reason.to_string())
}

async fn list_entity_merges_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let merges = store
        .list_entity_merges(investigation.id)
        .map_err(ApiError::internal)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let views = entity_merge_views(&workspace, &merges);
    Ok(Json(serde_json::json!({ "merges": views })))
}

async fn unmerge_resolution_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<UnmergeResolutionBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let merge_id = Uuid::parse_str(body.merge_id.trim()).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!("invalid merge_id: {error}"))
    })?;
    execute_unmerge(&state, &id, merge_id, body.reason.as_deref()).await
}

async fn unmerge_by_path_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, merge_id)): Path<(String, String)>,
    body: Result<Json<UnmergeReasonBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let reason = require_analyst_reason(body.reason.as_deref().unwrap_or(""), "unmerge")?;
    let merge_id = Uuid::parse_str(merge_id.trim()).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!("invalid merge_id: {error}"))
    })?;
    execute_unmerge(&state, &id, merge_id, Some(reason.as_str())).await
}

async fn execute_unmerge(
    state: &ApiState,
    investigation_key: &str,
    merge_id: Uuid,
    reason: Option<&str>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(investigation_key)
        .map_err(ApiError::not_found)?;
    let actor = store.identity().user_id.clone();
    let result = store
        .unmerge_entity_merge(investigation.id, merge_id, &actor, reason)
        .map_err(map_resolution_store_error)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let enriched = unmerge_entities_result(&workspace, result);
    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "merge": enriched.merge,
            "restored_entity": enriched.restored_entity,
        })),
    ))
}

/// Explicit pairwise analyst merge (`POST /v1/investigations/{id}/merges`).
///
/// Requires a non-empty rationale. Never auto-invoked. Returns **201** with the
/// created V17 ledger row and updated survivor summary.
async fn create_pairwise_merge_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<PairwiseMergeBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let reason = require_analyst_reason(&body.reason, "merge")?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let survivor_id = parse_entity_seed(&workspace, body.survivor_id.trim())
        .map_err(map_resolution_store_error)?;
    let absorbed_id = parse_entity_seed(&workspace, body.absorbed_id.trim())
        .map_err(map_resolution_store_error)?;
    if survivor_id == absorbed_id {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "merge needs two distinct entities"
        )));
    }
    let actor = store.identity().user_id.clone();
    let entity_ids = [survivor_id, absorbed_id];
    let _resolution = store
        .resolve_entities(investigation.id, &entity_ids, survivor_id, &reason, &actor)
        .map_err(map_resolution_store_error)?;
    let merges = store
        .list_entity_merges(investigation.id)
        .map_err(ApiError::internal)?;
    let created = merges
        .into_iter()
        .find(|record| {
            record.kept_entity_id == survivor_id
                && record.absorbed_entity_id == absorbed_id
                && record.is_active()
        })
        .ok_or_else(|| {
            ApiError::internal(color_eyre::eyre::eyre!(
                "merge succeeded but ledger row was not recorded"
            ))
        })?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let merge = entity_merge_view(&workspace, &created);
    let survivor = merge.survivor.clone();
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "merge": merge,
            "survivor": survivor,
        })),
    ))
}

/// Explicit analyst merge. Never auto-invoked; requires a confirmed request body.
async fn merge_resolution_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<MergeResolutionBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    if body.entity_ids.len() < 2 {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "merge needs at least two entity ids"
        )));
    }
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let mut entity_ids = Vec::new();
    for raw in &body.entity_ids {
        let resolved = parse_entity_seed(&workspace, raw.trim()).map_err(ApiError::bad_request)?;
        if !entity_ids.contains(&resolved) {
            entity_ids.push(resolved);
        }
    }
    if entity_ids.len() < 2 {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "merge needs at least two distinct entities"
        )));
    }
    let canonical_id =
        parse_entity_seed(&workspace, body.canonical_id.trim()).map_err(ApiError::bad_request)?;
    if !entity_ids.contains(&canonical_id) {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "canonical_id must be one of entity_ids"
        )));
    }
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("api merge");
    let actor = store.identity().user_id.clone();
    let preview = store
        .preview_merge_conflicts(&entity_ids)
        .map_err(ApiError::internal)?;
    let resolution = store
        .resolve_entities(investigation.id, &entity_ids, canonical_id, reason, &actor)
        .map_err(map_resolution_store_error)?;
    let conflicts = store
        .entity_conflicts(resolution.canonical_id)
        .unwrap_or(preview);
    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "resolution": resolution,
            "conflicts": conflicts,
        })),
    ))
}

/// Persist a human not-same decision so the pair never resurfaces in suggestions.
async fn reject_resolution_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<RejectResolutionBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<ResolutionRejection>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let left =
        parse_entity_seed(&workspace, body.entity_a.trim()).map_err(ApiError::bad_request)?;
    let right =
        parse_entity_seed(&workspace, body.entity_b.trim()).map_err(ApiError::bad_request)?;
    let rejection = store
        .reject_resolution_pair(investigation.id, left, right, body.reason.as_deref())
        .map_err(map_resolution_store_error)?;
    Ok((StatusCode::OK, Json(rejection)))
}

fn map_authoring_store_error(error: color_eyre::eyre::Report) -> ApiError {
    let message = error.to_string();
    if message.contains("does not exist") || message.contains("unknown entity") {
        ApiError::not_found(error)
    } else if message.contains("cannot modify") || message.contains("reader") {
        ApiError::forbidden(error)
    } else {
        ApiError::bad_request(error)
    }
}

fn parse_optional_marking(raw: Option<&str>) -> ApiResult<Marking> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(Marking::Unmarked),
        Some(value) => Marking::parse(value)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error))),
    }
}

/// Analyst authoring may use ANL/EXT (and analytical). Never COL masquerade; never AI writeback.
fn parse_authoring_provenance(raw: Option<&str>) -> ApiResult<Provenance> {
    let value = raw
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .unwrap_or("analyst");
    let provenance = Provenance::require(value)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    match provenance {
        Provenance::Collected => Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "authoring cannot claim collected provenance; use analyst or external"
        ))),
        Provenance::Agent => Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "authoring cannot write agent provenance; AI Actions stay pending until approve"
        ))),
        Provenance::Analyst | Provenance::Analytical | Provenance::External => Ok(provenance),
    }
}

fn parse_optional_confidence(raw: Option<&str>) -> ApiResult<Confidence> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(Confidence::Medium),
        Some(value) => Confidence::parse(value).ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!("unknown confidence {value:?}"))
        }),
    }
}

#[derive(Debug, Deserialize)]
struct CreateInvestigationBody {
    #[serde(alias = "name")]
    title: String,
    #[serde(default, alias = "description")]
    summary: String,
    #[serde(default)]
    marking: Option<String>,
}

async fn create_investigation_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    body: Result<Json<CreateInvestigationBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let marking = parse_optional_marking(body.marking.as_deref())?;
    let mut store = state.store.lock().await;
    let mut investigation = store
        .create_investigation(&body.title, &body.summary)
        .map_err(map_authoring_store_error)?;
    if marking != Marking::Unmarked {
        store
            .set_marking(investigation.id, marking)
            .map_err(map_authoring_store_error)?;
        investigation.marking = marking;
    }
    let mut details = Fields::new();
    details.push("name", investigation.name.as_str());
    details.push("marking", investigation.marking.as_str());
    store
        .append_audit(
            investigation.id,
            AuditKind::InvestigationCreated,
            &format!("Created investigation {}", investigation.name),
            details,
            vec![investigation.id],
        )
        .map_err(map_authoring_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "investigation": investigation })),
    ))
}

#[derive(Debug, Deserialize)]
struct CreateEntityBody {
    kind: String,
    #[serde(alias = "value")]
    canonical_value: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    marking: Option<String>,
    #[serde(default)]
    provenance: Option<String>,
}

async fn create_entity_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CreateEntityBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Entity>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let kind = EntityKind::parse(body.kind.trim());
    let provenance = parse_authoring_provenance(body.provenance.as_deref())?;
    let marking = parse_optional_marking(body.marking.as_deref())?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let entity_id = store
        .add_entity(
            investigation.id,
            kind,
            &body.canonical_value,
            provenance,
            None,
        )
        .map_err(map_authoring_store_error)?;
    if let Some(label) = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        store
            .update_entity(entity_id, label, "")
            .map_err(map_authoring_store_error)?;
    }
    if marking != Marking::Unmarked {
        store
            .set_entity_marking(entity_id, marking)
            .map_err(map_authoring_store_error)?;
    }
    let entity = store
        .load_entity(entity_id)
        .map_err(ApiError::internal)?
        .ok_or_else(|| {
            ApiError::internal(color_eyre::eyre::eyre!("entity missing after create"))
        })?;
    let mut details = Fields::new();
    details.push("kind", entity.kind.as_str());
    details.push("value", entity.value.as_str());
    details.push("provenance", entity.provenance.as_str());
    store
        .append_audit(
            investigation.id,
            AuditKind::EntityCreated,
            &format!("Created entity {}", entity.display_name()),
            details,
            vec![entity.id],
        )
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(entity)))
}

#[derive(Debug, Deserialize)]
struct CreateRelationshipBody {
    from_id: String,
    to_id: String,
    #[serde(alias = "kind", alias = "relation")]
    predicate: String,
    #[serde(default)]
    confidence: Option<String>,
    #[serde(default)]
    provenance: Option<String>,
}

async fn create_relationship_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CreateRelationshipBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Relationship>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let provenance = parse_authoring_provenance(body.provenance.as_deref())?;
    let confidence = parse_optional_confidence(body.confidence.as_deref())?;
    let predicate = body.predicate.trim();
    if predicate.is_empty() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "a relationship needs a predicate"
        )));
    }
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let workspace = Workspace::new(data);
    let from_id =
        parse_entity_seed(&workspace, body.from_id.trim()).map_err(ApiError::bad_request)?;
    let to_id = parse_entity_seed(&workspace, body.to_id.trim()).map_err(ApiError::bad_request)?;
    let relationship_id = store
        .link_entities(
            investigation.id,
            from_id,
            predicate,
            to_id,
            provenance,
            confidence,
            &[],
        )
        .map_err(map_authoring_store_error)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let relationship = data
        .relationships
        .into_iter()
        .find(|item| item.id == relationship_id)
        .ok_or_else(|| {
            ApiError::internal(color_eyre::eyre::eyre!("relationship missing after create"))
        })?;
    let mut details = Fields::new();
    details.push("predicate", relationship.kind.as_str());
    details.push("provenance", relationship.provenance.as_str());
    store
        .append_audit(
            investigation.id,
            AuditKind::RelationshipCreated,
            &format!("Linked entities via {}", relationship.kind),
            details,
            vec![relationship.id, from_id, to_id],
        )
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(relationship)))
}

#[derive(Debug, Deserialize)]
struct CreateFindingBody {
    title: String,
    #[serde(default, alias = "details", alias = "body")]
    body: String,
    #[serde(default)]
    provenance: Option<String>,
    #[serde(default)]
    marking: Option<String>,
    #[serde(default)]
    confidence: Option<String>,
}

async fn create_finding_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CreateFindingBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Finding>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let provenance = parse_authoring_provenance(body.provenance.as_deref())?;
    let _marking = parse_optional_marking(body.marking.as_deref())?;
    let confidence = parse_optional_confidence(body.confidence.as_deref())?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let finding = store
        .create_finding(NewFinding {
            investigation_id: investigation.id,
            page_id: None,
            title: body.title,
            details: body.body,
            confidence,
            provenance,
            source_ids: Vec::new(),
        })
        .map_err(map_authoring_store_error)?;
    let mut details = Fields::new();
    details.push("title", finding.title.as_str());
    details.push("provenance", finding.provenance.as_str());
    store
        .append_audit(
            investigation.id,
            AuditKind::FindingCreated,
            &format!("Recorded finding {}", finding.title),
            details,
            vec![finding.id],
        )
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(finding)))
}

#[derive(Debug, Deserialize)]
struct StructuredIngestBody {
    format: String,
    payload: String,
    source_label: String,
    #[serde(default)]
    provenance: Option<String>,
    #[serde(default)]
    default_marking: Option<String>,
}

fn parse_structured_ingest_body(body: StructuredIngestBody) -> ApiResult<StructuredIngestOptions> {
    if body.payload.len() > MAX_INGEST_PAYLOAD_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "ingest payload is {} bytes; maximum is {MAX_INGEST_PAYLOAD_BYTES} bytes",
            body.payload.len()
        )));
    }
    let format = StructuredIngestFormat::parse(&body.format)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let provenance = parse_ingest_provenance(body.provenance.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let default_marking = parse_optional_marking(body.default_marking.as_deref())?;
    Ok(StructuredIngestOptions {
        format,
        payload: body.payload,
        source_label: body.source_label,
        provenance,
        default_marking,
    })
}

async fn ingest_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<StructuredIngestBody>, JsonRejection>,
) -> ApiResult<Json<IngestPreviewReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let options = parse_structured_ingest_body(body)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let report = plan_structured_ingest(&data, &options)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    Ok(Json(report))
}

async fn ingest_commit_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<StructuredIngestBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<IngestCommitReport>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let options = parse_structured_ingest_body(body)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let preview = plan_structured_ingest(&data, &options)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    if preview.has_row_errors() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "structured ingest has {} row error(s); fix them or dry-run via /ingest/preview",
            preview.row_errors.len()
        )));
    }
    if !preview.has_new_work() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "structured ingest has nothing new to commit"
        )));
    }
    let content_hash = Some(hex::encode(Sha256::digest(options.payload.as_bytes())));
    let batch = build_ingest_batch(&preview, &options, content_hash)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let summary = store
        .apply_batch(
            ApplyContext {
                investigation_id: investigation.id,
                page_id: None,
                job_id: None,
            },
            &batch,
        )
        .map_err(map_authoring_store_error)?;
    let source_id = summary.source_ids.first().copied().ok_or_else(|| {
        ApiError::internal(color_eyre::eyre::eyre!(
            "structured ingest apply produced no source"
        ))
    })?;
    let after = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let mut entity_refs = Vec::new();
    for planned in preview
        .new_entities
        .iter()
        .chain(preview.existing_entities.iter())
    {
        let Some(entity) = after
            .entities
            .iter()
            .find(|entity| entity.kind.as_str() == planned.kind && entity.value == planned.value)
        else {
            continue;
        };
        entity_refs.push(IngestEntityRef {
            id: entity.id,
            short_ref: entity.short_ref().to_string(),
            kind: planned.kind.clone(),
            value: planned.value.clone(),
            status: planned.status,
        });
    }
    let created_relationships = summary.new_relationships;
    let mut details = Fields::new();
    details.push("format", options.format.as_str());
    details.push("source_label", options.source_label.trim());
    details.push("provenance", options.provenance.as_str());
    details.push("entity_count", preview.new_entities.len().to_string());
    details.push(
        "relationship_count",
        preview
            .new_relationships
            .iter()
            .filter(|item| !item.already_present)
            .count()
            .to_string(),
    );
    details.push(
        "matched_existing",
        preview.existing_entities.len().to_string(),
    );
    let mut targets = vec![source_id];
    targets.extend(entity_refs.iter().map(|item| item.id));
    store
        .append_audit(
            investigation.id,
            AuditKind::IngestCommit,
            &format!(
                "Structured ingest ({}) from {}: {} new entit(y/ies), {} relationship(s)",
                options.format.as_str(),
                options.source_label.trim(),
                preview.new_entities.len(),
                created_relationships
            ),
            details,
            targets,
        )
        .map_err(map_authoring_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(IngestCommitReport {
            created_entities: summary.new_entities,
            matched_existing_entities: preview.existing_entities.len(),
            created_relationships,
            source_id,
            entity_refs,
            format: options.format.as_str().to_string(),
            source_label: options.source_label.trim().to_string(),
            provenance: options.provenance.as_str().to_string(),
            skipped_warnings: preview.skipped_warnings,
            schema_warnings: preview.schema_warnings,
        }),
    ))
}

#[derive(Debug, Deserialize)]
struct StixPreviewQuery {
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StixImportBody {
    #[serde(default)]
    bundle: Option<serde_json::Value>,
    #[serde(default)]
    payload: Option<serde_json::Value>,
    #[serde(default)]
    source_label: Option<String>,
    #[serde(default)]
    provenance: Option<String>,
    #[serde(default)]
    default_marking: Option<String>,
    #[serde(default)]
    confirm: Option<bool>,
}

fn parse_stix_import_payload(body: &StixImportBody) -> ApiResult<String> {
    let raw = body
        .bundle
        .as_ref()
        .or(body.payload.as_ref())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "STIX import requires a `bundle` or `payload` field"
            ))
        })?;
    let text = bundle_payload_text(raw)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    if text.len() > MAX_STIX_BUNDLE_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "STIX payload is {} bytes; maximum is {MAX_STIX_BUNDLE_BYTES} bytes",
            text.len()
        )));
    }
    validate_stix21_bundle(&text)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    Ok(text)
}

async fn stix_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<StixPreviewQuery>,
) -> ApiResult<Json<StixPreviewReport>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_export_ceiling(query.max_marking.as_deref())?;
    let as_of = parse_export_as_of_query(query.as_of.as_deref(), query.known_at.as_deref())?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let mut data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    if let Some(temporal) = as_of {
        data = snapshot_as_of(&data, temporal);
    }
    Ok(Json(build_stix_preview(
        &data,
        &StixPreviewOptions {
            max_marking: ceiling,
        },
    )))
}

async fn stix_import_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<StixImportBody>, JsonRejection>,
) -> ApiResult<Json<StixImportPreviewReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    lock_stix_import_provenance(body.provenance.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let payload = parse_stix_import_payload(&body)?;
    let default_marking = parse_optional_marking(body.default_marking.as_deref())?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let report = plan_stix_import(
        &data,
        &payload,
        body.source_label.as_deref().unwrap_or(""),
        default_marking,
    )
    .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    Ok(Json(report))
}

async fn stix_import_commit_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<StixImportBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<StixImportCommitReport>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    if body.confirm != Some(true) {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "STIX import commit requires confirm: true after a dry-run preview"
        )));
    }
    lock_stix_import_provenance(body.provenance.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let payload = parse_stix_import_payload(&body)?;
    let default_marking = parse_optional_marking(body.default_marking.as_deref())?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let preview = plan_stix_import(
        &data,
        &payload,
        body.source_label.as_deref().unwrap_or(""),
        default_marking,
    )
    .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    if preview.has_row_errors() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "STIX import has {} row error(s); fix them or dry-run via /stix/import/preview",
            preview.row_errors.len()
        )));
    }
    if !preview.has_new_work() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "STIX import has nothing new to commit"
        )));
    }
    let payload_sha256 = hex::encode(Sha256::digest(payload.as_bytes()));
    let batch = build_stix_import_batch(&preview, &payload, Some(payload_sha256.clone()))
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error.message)))?;
    let summary = store
        .apply_batch(
            ApplyContext {
                investigation_id: investigation.id,
                page_id: None,
                job_id: None,
            },
            &batch,
        )
        .map_err(map_authoring_store_error)?;
    let source_id = summary.source_ids.first().copied().ok_or_else(|| {
        ApiError::internal(color_eyre::eyre::eyre!(
            "STIX import apply produced no source"
        ))
    })?;
    let after = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let mut entity_refs = Vec::new();
    for candidate in &preview.candidates {
        if candidate.status != IngestEntityStatus::New {
            continue;
        }
        let Some(entity) = after.entities.iter().find(|entity| {
            entity.kind.as_str() == candidate.kind && entity.value == candidate.value
        }) else {
            continue;
        };
        entity_refs.push(IngestEntityRef {
            id: entity.id,
            short_ref: entity.short_ref().to_string(),
            kind: candidate.kind.clone(),
            value: candidate.value.clone(),
            status: candidate.status,
        });
    }
    let created_entities = preview
        .candidates
        .iter()
        .filter(|candidate| candidate.status == IngestEntityStatus::New)
        .count();
    let mut details = Fields::new();
    details.push("source_label", preview.source_label.as_str());
    details.push("provenance", Provenance::External.as_str());
    details.push("payload_sha256", payload_sha256.as_str());
    details.push("entity_count", created_entities.to_string());
    details.push(
        "relationship_count",
        preview
            .relationships
            .iter()
            .filter(|item| !item.already_present)
            .count()
            .to_string(),
    );
    details.push(
        "potential_duplicates",
        preview.potential_duplicates.len().to_string(),
    );
    details.push("never_auto_merge", "true");
    let mut targets = vec![source_id];
    targets.extend(entity_refs.iter().map(|item| item.id));
    let audit = store
        .append_audit(
            investigation.id,
            AuditKind::StixImportCommit,
            &format!(
                "STIX 2.1 import (EXT) from {}: {} new entit(y/ies), {} duplicate(s) left unmerged",
                preview.source_label,
                created_entities,
                preview.potential_duplicates.len()
            ),
            details,
            targets,
        )
        .map_err(map_authoring_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(StixImportCommitReport {
            created_entities: summary.new_entities,
            matched_existing_entities: preview.potential_duplicates.len(),
            created_relationships: summary.new_relationships,
            skipped_duplicates: preview.potential_duplicates.len(),
            source_id,
            provenance: Provenance::External.as_str().to_string(),
            never_auto_merge: true,
            source_label: preview.source_label,
            payload_sha256,
            audit_entry_id: audit.id,
            audit_hash: audit.hash,
            entity_refs,
        }),
    ))
}

#[derive(Debug, Deserialize)]
struct CustodyAuditQuery {
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct CustodyReleaseBody {
    ceiling: String,
    format: String,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CustodyVerifyBody {
    #[serde(default)]
    attestation: Option<serde_json::Value>,
    #[serde(default)]
    payload: Option<String>,
    #[serde(default)]
    signature_hex: Option<String>,
    public_key: String,
    /// Rejected when present — private keys are never accepted over HTTP.
    #[serde(default)]
    private_key: Option<serde_json::Value>,
    #[serde(default)]
    secret_key_hex: Option<String>,
}

async fn custody_audit_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<CustodyAuditQuery>,
) -> ApiResult<Json<CustodyAuditReportView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let entries = store
        .list_audit(investigation.id)
        .map_err(ApiError::internal)?;
    let report = custody_audit_view(investigation.id, &entries, query.limit)
        .map_err(ApiError::bad_request)?;
    Ok(Json(report))
}

async fn custody_release_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CustodyReleaseBody>, JsonRejection>,
) -> ApiResult<Json<ReleasePreviewView>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let ceiling = Marking::parse(&body.ceiling)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let format = CustodyReleaseFormat::parse(&body.format)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(custody_release_preview_view(&data, ceiling, format)))
}

async fn custody_release_export_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<CustodyReleaseBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<ReleaseExportView>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let ceiling = Marking::parse(&body.ceiling)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let format = CustodyReleaseFormat::parse(&body.format)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "analyst reason is required for custody release export"
            ))
        })?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let built = match build_custody_release_payload(&data, ceiling, format) {
        Ok(payload) => payload,
        Err(message) if message.contains("exceeds release ceiling") => {
            return Err(ApiError {
                status: StatusCode::FORBIDDEN,
                message,
            });
        }
        Err(message) => {
            return Err(ApiError::bad_request(color_eyre::eyre::eyre!(message)));
        }
    };
    let mut details = Fields::new();
    details.push("ceiling", ceiling.as_str());
    details.push("format", format.as_str());
    details.push("payload_sha256", &built.payload_sha256);
    details.push("byte_length", built.byte_length.to_string());
    details.push("filename", &built.filename);
    details.push("reason", reason);
    let entry = store
        .record_custody_release_export(investigation.id, details)
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(built.into_view(entry.id))))
}

#[derive(Debug, Deserialize)]
struct DossierBody {
    #[serde(default)]
    ceiling: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    sections: Vec<String>,
    #[serde(default)]
    focus_entity_ids: Vec<String>,
    #[serde(default)]
    max_timeline_events: Option<usize>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn parse_dossier_request(body: &DossierBody) -> Result<DossierRequest, ApiError> {
    let ceiling = match body.ceiling.as_deref() {
        None => None,
        Some(value) if value.trim().is_empty() => None,
        Some(value) => Some(
            Marking::parse(value)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let mut sections = Vec::new();
    for section in &body.sections {
        sections.push(
            DossierSection::parse(section)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        );
    }
    let mut focus_entity_ids = Vec::new();
    for raw in &body.focus_entity_ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = Uuid::parse_str(trimmed).map_err(|_| {
            ApiError::bad_request(color_eyre::eyre::eyre!(format!(
                "invalid focus entity UUID {trimmed:?}"
            )))
        })?;
        focus_entity_ids.push(id);
    }
    Ok(DossierRequest {
        ceiling,
        title: body.title.clone(),
        sections,
        focus_entity_ids,
        max_timeline_events: body.max_timeline_events,
    })
}

async fn dossier_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<DossierBody>, JsonRejection>,
) -> ApiResult<Json<IntelligenceDossierView>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let request = parse_dossier_request(&body)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    match dossier_preview_view(&data, request)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?
    {
        DossierComposeResult::Ok(view) => Ok(Json(*view)),
        DossierComposeResult::CaseExceedsCeiling { reason, .. } => Err(ApiError {
            status: StatusCode::FORBIDDEN,
            message: reason,
        }),
    }
}

async fn dossier_export_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<DossierBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<DossierExportView>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let format = DossierFormat::parse(body.format.as_deref().unwrap_or(""))
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "analyst reason is required for dossier export"
            ))
        })?;
    let request = parse_dossier_request(&body)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let built = match build_dossier_export(&data, request, format) {
        Ok(payload) => payload,
        Err(DossierExportError::CaseExceedsCeiling { reason, .. }) => {
            return Err(ApiError {
                status: StatusCode::FORBIDDEN,
                message: reason,
            });
        }
        Err(DossierExportError::Invalid(message)) => {
            return Err(ApiError::bad_request(color_eyre::eyre::eyre!(message)));
        }
    };
    let mut details = Fields::new();
    details.push("format", format.as_str());
    details.push("payload_sha256", &built.payload_sha256);
    details.push("byte_length", built.byte_length.to_string());
    details.push("filename", &built.filename);
    details.push("reason", reason);
    if let Some(ceiling) = built.ceiling {
        details.push("ceiling", ceiling.as_str());
    }
    if let Some(title) = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        details.push("title", title);
    }
    let entry = store
        .record_dossier_export(investigation.id, details)
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(built.into_view(entry.id))))
}

fn parse_notebook_body(body: &Bytes) -> ApiResult<crate::model::NotebookRequest> {
    enforce_notebook_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let input: NotebookDocumentInput = serde_json::from_slice(body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!("malformed notebook JSON: {error}"))
    })?;
    parse_notebook_document(input)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))
}

async fn notebook_preview_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<NotebookPreviewView>> {
    authorize(&headers, &state.token)?;
    if body.len() > MAX_NOTEBOOK_PAYLOAD_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "notebook payload is {} bytes; maximum is {MAX_NOTEBOOK_PAYLOAD_BYTES} bytes",
            body.len()
        )));
    }
    let request = parse_notebook_body(&body)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let view = notebook_preview_view(&data, &request)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    Ok(Json(view))
}

async fn notebook_export_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<NotebookExportView>)> {
    authorize(&headers, &state.token)?;
    if body.len() > MAX_NOTEBOOK_PAYLOAD_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "notebook payload is {} bytes; maximum is {MAX_NOTEBOOK_PAYLOAD_BYTES} bytes",
            body.len()
        )));
    }
    let request = parse_notebook_body(&body)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let built = build_notebook_export(&data, &request)
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let mut details = Fields::new();
    details.push("format", &built.format);
    details.push("effective_marking", built.effective_marking.as_str());
    details.push("section_count", built.section_count.to_string());
    details.push(
        "resolved_count",
        built.citation_summary.resolved_count.to_string(),
    );
    details.push(
        "redacted_count",
        built.citation_summary.redacted_count.to_string(),
    );
    details.push(
        "unresolved_count",
        built.citation_summary.unresolved_count.to_string(),
    );
    details.push("payload_sha256", &built.sha256);
    details.push("filename", &built.filename);
    details.push("byte_length", built.bytes.to_string());
    store
        .record_notebook_export(investigation.id, details)
        .map_err(map_authoring_store_error)?;
    Ok((StatusCode::CREATED, Json(built.into_view())))
}

fn playbook_studio_registries() -> (
    crate::collectors::CollectorRegistry,
    crate::tools::ToolRegistry,
) {
    (
        crate::collectors::CollectorRegistry::builtin(),
        crate::tools::ToolRegistry::detect(&crate::config::ToolsConfig::default()),
    )
}

fn map_playbook_error(error: crate::playbook::PlaybookError) -> ApiError {
    let message = error.message;
    if message.contains("unknown playbook") {
        ApiError::not_found(color_eyre::eyre::eyre!(message))
    } else {
        ApiError::bad_request(color_eyre::eyre::eyre!(message))
    }
}

fn parse_playbook_plan_body(body: PlaybookPlanBody) -> ApiResult<PlaybookPlanOptions> {
    let mut entity_ids = Vec::new();
    for raw in body.entity_ids.unwrap_or_default() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = Uuid::parse_str(trimmed).map_err(|_| {
            ApiError::bad_request(color_eyre::eyre::eyre!(
                "invalid entity_ids entry {trimmed:?}; expected UUID"
            ))
        })?;
        entity_ids.push(id);
    }
    let max_marking = match body.max_marking.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let as_of = body
        .as_of
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "as_of"))
        .transpose()?;
    let known_at = body
        .known_at
        .as_deref()
        .map(|value| parse_rfc3339_query(value, "known_at"))
        .transpose()?;
    if known_at.is_some() && as_of.is_none() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "known_at requires as_of"
        )));
    }
    Ok(PlaybookPlanOptions {
        entity_ids,
        max_marking,
        as_of,
        known_at,
    })
}

#[derive(Debug, Deserialize)]
struct PlaybookPlanBody {
    #[serde(default)]
    entity_ids: Option<Vec<String>>,
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaybookRunBody {
    #[serde(default)]
    entity_ids: Option<Vec<String>>,
    max_marking: Option<String>,
    as_of: Option<String>,
    known_at: Option<String>,
    /// Defaults to true. Live HTTP execution is refused; pass true for a zero-writeback plan.
    dry_run: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CollectorStudioQuery {
    investigation_id: Option<String>,
    max_marking: Option<String>,
    kind: Option<String>,
    q: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ValidateManifestBody {
    format: String,
    manifest_text: String,
}

#[derive(Debug, Deserialize)]
struct BlueprintStudioQuery {
    investigation_id: Option<String>,
    max_marking: Option<String>,
    marking_ceiling: Option<String>,
}

async fn blueprint_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<BlueprintStudioQuery>,
) -> ApiResult<Json<BlueprintStudioView>> {
    authorize(&headers, &state.token)?;
    let ceiling_raw = query
        .marking_ceiling
        .as_deref()
        .or(query.max_marking.as_deref());
    let max_marking = parse_optional_ceiling_marking(ceiling_raw)?;
    let investigation_id = query
        .investigation_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let data = if let Some(id) = investigation_id {
        let store = state.store.lock().await;
        let investigation = store
            .require_investigation(id)
            .map_err(ApiError::not_found)?;
        if let Some(ceiling) = max_marking
            && investigation.marking.exceeds(ceiling)
        {
            return Err(ApiError::not_found(color_eyre::eyre::eyre!(
                "investigation {id} does not exist"
            )));
        }
        Some(
            store
                .load_investigation(investigation.id)
                .map_err(ApiError::internal)?,
        )
    } else {
        None
    };
    let view = blueprint_studio_view(data.as_ref(), max_marking).map_err(ApiError::internal)?;
    Ok(Json(view))
}

async fn blueprint_apply_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<BlueprintApplyReport>> {
    authorize(&headers, &state.token)?;
    enforce_blueprint_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: BlueprintApplyRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!("malformed blueprint JSON: {error}"))
    })?;
    let options = validate_blueprint_apply_request(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let report = apply_investigation_blueprint(&mut store, investigation.id, &options)
        .map_err(ApiError::internal)?;
    Ok(Json(report))
}

async fn bulk_triage_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<BulkTriageView>> {
    authorize(&headers, &state.token)?;
    enforce_bulk_triage_payload_cap(body.len())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let request: BulkTriageRequest = serde_json::from_slice(&body).map_err(|error| {
        ApiError::bad_request(color_eyre::eyre::eyre!(
            "malformed bulk triage JSON: {error}"
        ))
    })?;
    let spec = validate_bulk_triage_request(&request).map_err(|error| {
        if error.is_not_found() {
            ApiError::not_found(color_eyre::eyre::eyre!(error))
        } else {
            ApiError::bad_request(color_eyre::eyre::eyre!(error))
        }
    })?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(|_| ApiError::not_found(color_eyre::eyre::eyre!("investigation not found")))?;
    match apply_bulk_triage(&mut store, investigation.id, &spec) {
        Ok(view) => Ok(Json(view)),
        Err(crate::query::BulkTriageApplyError::Plan(error)) if error.is_not_found() => {
            Err(ApiError::not_found(color_eyre::eyre::eyre!(error)))
        }
        Err(crate::query::BulkTriageApplyError::Plan(error)) => {
            Err(ApiError::bad_request(color_eyre::eyre::eyre!(error)))
        }
        Err(crate::query::BulkTriageApplyError::Store(error)) => Err(ApiError::internal(error)),
    }
}

async fn collector_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Query(query): Query<CollectorStudioQuery>,
) -> ApiResult<Json<CollectorStudioView>> {
    authorize(&headers, &state.token)?;
    let max_marking = parse_optional_ceiling_marking(query.max_marking.as_deref())?;
    let kind = parse_collector_studio_kind(query.kind.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let options = CollectorStudioOptions {
        kind,
        q: query.q,
        max_marking,
    };
    let investigation_id = query
        .investigation_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let data = if let Some(id) = investigation_id {
        let store = state.store.lock().await;
        let investigation = store
            .require_investigation(id)
            .map_err(ApiError::not_found)?;
        Some(
            store
                .load_investigation(investigation.id)
                .map_err(ApiError::internal)?,
        )
    } else {
        None
    };
    Ok(Json(collector_studio_view(
        &state.config,
        data.as_ref(),
        &options,
    )))
}

async fn validate_collector_manifest_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    body: Result<Json<ValidateManifestBody>, JsonRejection>,
) -> ApiResult<Json<SidecarManifestValidationReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    if body.manifest_text.len() > crate::model::MAX_SIDECAR_MANIFEST_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "manifest exceeds the {} byte (64 KiB) cap",
            crate::model::MAX_SIDECAR_MANIFEST_BYTES
        )));
    }
    Ok(Json(validate_sidecar_manifest_view(
        &body.format,
        &body.manifest_text,
    )))
}

async fn list_playbooks_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
) -> ApiResult<Json<PlaybookCatalog>> {
    authorize(&headers, &state.token)?;
    let _store = state.store.lock().await;
    let (collectors, tools) = playbook_studio_registries();
    Ok(Json(crate::playbook::build_playbook_catalog(
        &collectors,
        &tools,
        &[],
    )))
}

async fn list_investigation_playbooks_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<PlaybookCatalog>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let (collectors, tools) = playbook_studio_registries();
    Ok(Json(crate::playbook::build_playbook_catalog(
        &collectors,
        &tools,
        &[],
    )))
}

async fn list_playbook_runs_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<MaxMarkingQuery>,
) -> ApiResult<Json<PlaybookCollectionHistory>> {
    authorize(&headers, &state.token)?;
    let ceiling = parse_max_marking_query(&query)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let runs = store
        .list_playbook_runs(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(crate::playbook::build_collection_history(
        &data, &runs, ceiling,
    )))
}

async fn plan_playbook_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, playbook_id)): Path<(String, String)>,
    body: Result<Json<PlaybookPlanBody>, JsonRejection>,
) -> ApiResult<Json<PlaybookPlanReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let options = parse_playbook_plan_body(body)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let playbook =
        crate::playbook::find_catalog_playbook(&playbook_id, &[]).map_err(map_playbook_error)?;
    let (collectors, tools) = playbook_studio_registries();
    let report = crate::playbook::plan_investigation_playbook(
        &data,
        &playbook,
        &collectors,
        &tools,
        &options,
    )
    .map_err(map_playbook_error)?;
    Ok(Json(report))
}

async fn run_playbook_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, playbook_id)): Path<(String, String)>,
    body: Result<Json<PlaybookRunBody>, JsonRejection>,
) -> ApiResult<Json<PlaybookRunReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let dry_run = body.dry_run.unwrap_or(true);
    let options = parse_playbook_plan_body(PlaybookPlanBody {
        entity_ids: body.entity_ids,
        max_marking: body.max_marking,
        as_of: body.as_of,
        known_at: body.known_at,
    })?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let playbook =
        crate::playbook::find_catalog_playbook(&playbook_id, &[]).map_err(map_playbook_error)?;
    let (collectors, tools) = playbook_studio_registries();
    let report = crate::playbook::build_playbook_run_report(
        &data,
        &playbook,
        &collectors,
        &tools,
        &options,
        dry_run,
    )
    .map_err(map_playbook_error)?;
    Ok(Json(report))
}

async fn custody_verify_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    body: Result<Json<CustodyVerifyBody>, JsonRejection>,
) -> ApiResult<Json<SignatureVerifyView>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    if body.private_key.is_some() || body.secret_key_hex.is_some() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "private key material is refused; supply only a public key"
        )));
    }
    let attestation_owned = match body.attestation.as_ref() {
        Some(value) => Some(
            serde_json::to_string(value)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
        None => None,
    };
    let total_len = attestation_owned
        .as_ref()
        .map(|value| value.len())
        .unwrap_or(0)
        + body.payload.as_ref().map(|value| value.len()).unwrap_or(0)
        + body
            .signature_hex
            .as_ref()
            .map(|value| value.len())
            .unwrap_or(0)
        + body.public_key.len();
    if total_len > MAX_CUSTODY_VERIFY_BYTES {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "verify request is {total_len} bytes; maximum is {MAX_CUSTODY_VERIFY_BYTES} bytes"
        )));
    }
    let report = custody_signature_verify_view(
        attestation_owned.as_deref(),
        body.payload.as_deref(),
        body.signature_hex.as_deref(),
        &body.public_key,
    )
    .map_err(ApiError::bad_request)?;
    Ok(Json(report))
}

async fn approve_proposal_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, pid)): Path<(String, String)>,
) -> ApiResult<Json<Proposal>> {
    decide_proposal_handler(headers, state, id, pid, ProposalStatus::Accepted).await
}

async fn reject_proposal_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path((id, pid)): Path<(String, String)>,
) -> ApiResult<Json<Proposal>> {
    decide_proposal_handler(headers, state, id, pid, ProposalStatus::Rejected).await
}

async fn decide_proposal_handler(
    headers: HeaderMap,
    state: ApiState,
    id: String,
    pid: String,
    status: ProposalStatus,
) -> ApiResult<Json<Proposal>> {
    authorize(&headers, &state.token)?;
    let proposal_id = Uuid::parse_str(pid.trim())
        .map_err(|_| ApiError::bad_request(color_eyre::eyre::eyre!("invalid proposal id")))?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let proposal =
        decide_proposal(&mut store, investigation.id, proposal_id, status).map_err(|error| {
            let message = error.to_string();
            if message.contains("does not exist") {
                ApiError::not_found(error)
            } else if message.contains("cannot modify") || message.contains("reader") {
                ApiError::forbidden(error)
            } else {
                ApiError::bad_request(error)
            }
        })?;
    Ok(Json(proposal))
}

#[derive(Debug, Deserialize)]
struct ProposeBody {
    actions: Vec<AgentAction>,
}

async fn propose_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<ProposeBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let proposals = propose_actions(&mut store, investigation.id, "api", body.actions)
        .map_err(ApiError::forbidden)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "status": "pending",
            "proposals": proposals,
        })),
    ))
}

async fn list_proposals(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Proposal>>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    Ok(Json(data.proposals))
}

#[derive(Debug, Deserialize)]
struct ProposalStudioQuery {
    max_marking: Option<String>,
    status: Option<String>,
    kind: Option<String>,
    min_confidence: Option<String>,
}

async fn proposal_studio_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(query): Query<ProposalStudioQuery>,
) -> ApiResult<Json<crate::model::ProposalStudioView>> {
    authorize(&headers, &state.token)?;
    let store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let data = store
        .load_investigation(investigation.id)
        .map_err(ApiError::internal)?;
    let max_marking = match query.max_marking.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            ApiError::bad_request(color_eyre::eyre::eyre!("invalid max_marking: {error}"))
        })?),
    };
    let status = match query.status.as_deref() {
        None => ProposalStudioStatusFilter::All,
        Some(raw) if raw.trim().is_empty() => ProposalStudioStatusFilter::All,
        Some(raw) => ProposalStudioStatusFilter::parse(raw)
            .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
    };
    let kind = match query.kind.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(
            ProposalStudioKind::parse(raw)
                .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?,
        ),
    };
    let min_confidence = parse_min_confidence(query.min_confidence.as_deref())
        .map_err(|error| ApiError::bad_request(color_eyre::eyre::eyre!(error)))?;
    let options = ProposalStudioOptions {
        max_marking,
        status,
        kind,
        min_confidence,
    };
    Ok(Json(proposal_studio_view(&data, &options)))
}

#[derive(Debug, Deserialize)]
struct BatchDecideBody {
    confirm: Option<bool>,
    decision: Option<String>,
    proposal_ids: Option<Vec<String>>,
    rationale: Option<String>,
}

async fn batch_decide_proposals_handler(
    headers: HeaderMap,
    State(state): State<ApiState>,
    Path(id): Path<String>,
    body: Result<Json<BatchDecideBody>, JsonRejection>,
) -> ApiResult<Json<crate::model::BatchDecideReport>> {
    authorize(&headers, &state.token)?;
    let Json(body) = body.map_err(ApiError::malformed_json)?;
    let confirm = body.confirm.unwrap_or(false);
    let decision = body.decision.unwrap_or_default();
    let proposal_ids = body.proposal_ids.unwrap_or_default();
    if !confirm || decision.trim().is_empty() || proposal_ids.is_empty() {
        return Err(ApiError::bad_request(color_eyre::eyre::eyre!(
            "batch decide requires confirm: true, decision approve|reject, and non-empty proposal_ids"
        )));
    }
    let mut store = state.store.lock().await;
    let investigation = store
        .require_investigation(&id)
        .map_err(ApiError::not_found)?;
    let report = batch_decide_proposals(
        &mut store,
        investigation.id,
        confirm,
        &decision,
        &proposal_ids,
        body.rationale.as_deref(),
    )
    .map_err(|error| {
        let message = error.to_string();
        if message.contains("cannot modify") || message.contains("reader") {
            ApiError::forbidden(error)
        } else {
            ApiError::bad_request(error)
        }
    })?;
    Ok(Json(report))
}

fn authorize(headers: &HeaderMap, expected: &str) -> ApiResult<()> {
    let provided = bearer_token(headers).ok_or_else(ApiError::unauthorized)?;
    if !tokens_match(expected, provided) {
        return Err(ApiError::unauthorized());
    }
    Ok(())
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    if let Some(value) = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
    {
        return value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "));
    }
    headers
        .get("x-osint-token")
        .and_then(|value| value.to_str().ok())
}

fn tokens_match(expected: &str, provided: &str) -> bool {
    let left = Sha256::digest(expected.as_bytes());
    let right = Sha256::digest(provided.as_bytes());
    left.iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

type ApiResult<T> = std::result::Result<T, ApiError>;

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "unauthorized".into(),
        }
    }

    fn not_found(error: color_eyre::eyre::Report) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: error.to_string(),
        }
    }

    fn forbidden(error: color_eyre::eyre::Report) -> Self {
        let message = error.to_string();
        let status = if message.contains("cannot modify") || message.contains("reader") {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::BAD_REQUEST
        };
        Self { status, message }
    }

    fn internal(error: color_eyre::eyre::Report) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: error.to_string(),
        }
    }

    fn bad_request(error: color_eyre::eyre::Report) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: error.to_string(),
        }
    }

    fn conflict(error: color_eyre::eyre::Report) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: error.to_string(),
        }
    }

    fn malformed_json(rejection: JsonRejection) -> Self {
        let status = rejection.status();
        let status = if status == StatusCode::PAYLOAD_TOO_LARGE {
            status
        } else {
            StatusCode::BAD_REQUEST
        };
        Self {
            status,
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

/// Refuses a non-loopback bind unless `--allow-non-loopback` was passed.
pub fn require_loopback(bind: SocketAddr) -> Result<()> {
    if !bind.ip().is_loopback() {
        bail!(
            "API bind {bind} is not loopback; pass --allow-non-loopback if you intend to expose the ontology API beyond this host"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AuditKind, Confidence, EntityKind, EvidenceBatch, Identity, Marking, NewSource, Provenance,
        Role, SourceKind, relation, verify_audit_chain,
    };
    use crate::storage::{ApplyContext, Store};
    use chrono::TimeZone;

    async fn spawn_api(store: Store, token: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let router = router(store, token);
        tokio::spawn(async move {
            axum::serve(listener, router).await.expect("serve");
        });
        format!("http://{addr}")
    }

    fn seeded_store() -> Store {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("API Case", "").expect("case");
        let mut batch = EvidenceBatch::new();
        let mut source = NewSource::collected(SourceKind::Dns, "dns", "DNS");
        source.provenance = Provenance::Collected;
        let key = batch.add_source(source);
        let domain = batch.entity(EntityKind::Domain, "example.com", Some(key));
        let ip = batch.entity(EntityKind::Ip, "192.0.2.10", Some(key));
        batch.relate(&domain, relation::RESOLVES_TO, &ip, Some(key));
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: investigation.id,
                    page_id: None,
                    job_id: None,
                },
                &batch,
            )
            .expect("apply");
        store
    }

    #[tokio::test]
    async fn unauthorized_object_view_fails() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/v1/investigations"))
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
        let health = client
            .get(format!("{base}/health"))
            .send()
            .await
            .expect("health");
        assert_eq!(health.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn object_view_and_propose_round_trip() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let view = client
            .get(format!(
                "{base}/v1/investigations/{}/objects/E-1",
                investigation.investigation.id
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("object");
        assert_eq!(view.status(), reqwest::StatusCode::OK);
        let body: ObjectExplorerView =
            serde_json::from_slice(&view.bytes().await.expect("bytes")).expect("object view json");
        assert_eq!(body.object.short_ref, "E-1");
        assert_eq!(body.object.object_type, "domain");
        assert!(body.entity_id.is_some());
        assert!(body.property_assertions.iter().all(|group| {
            group
                .assertions
                .iter()
                .all(|row| matches!(row.provenance.as_str(), "COL" | "EXT" | "ANL" | "AI"))
        }));
        let payload = serde_json::json!({
            "actions": [{
                "action": "ADD_FINDING",
                "title": "API proposal",
                "details": "must stay pending"
            }]
        });
        let propose = client
            .post(format!(
                "{base}/v1/investigations/{}/actions",
                investigation.investigation.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .expect("propose");
        assert_eq!(propose.status(), reqwest::StatusCode::ACCEPTED);
        let proposed: serde_json::Value =
            serde_json::from_slice(&propose.bytes().await.expect("bytes")).expect("propose json");
        assert_eq!(proposed["status"], "pending");
        assert_eq!(proposed["proposals"][0]["status"], "pending");
    }

    #[tokio::test]
    async fn object_explorer_flags_conflicts_and_preserves_provenance() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let data = store.load_investigation(id).expect("load");
        let left = data.entities[0].id;
        let right = store
            .add_entity(
                id,
                crate::model::EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    left,
                    "owner",
                    "Alice",
                    Provenance::Collected,
                ),
            )
            .expect("left");
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    right,
                    "owner",
                    "Bob",
                    Provenance::External,
                ),
            )
            .expect("right");
        store
            .resolve_entities(id, &[left, right], left, "same host", "tester")
            .expect("merge");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/v1/investigations/{id}/objects/E-1"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("object");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["short_ref"], "E-1");
        assert_eq!(body["entity_id"], left.to_string());
        let groups = body["property_assertions"].as_array().expect("groups");
        let owner = groups
            .iter()
            .find(|group| group["key"] == "owner")
            .expect("owner group");
        assert_eq!(owner["has_conflict"], true);
        let rows = owner["assertions"].as_array().expect("rows");
        assert!(rows.len() >= 2);
        for row in rows {
            let badge = row["provenance"].as_str().expect("badge");
            assert!(
                matches!(badge, "COL" | "EXT" | "ANL" | "AI"),
                "unexpected provenance badge {badge}"
            );
        }
        assert!(!body["conflicts"].as_array().expect("conflicts").is_empty());
        assert!(body["admiralty"].is_object());
        assert!(body["corroboration"].is_object());
        assert!(body["pivot"].is_object());
        assert!(body["events"].is_array());
    }

    #[test]
    fn empty_token_mints_ephemeral() {
        let options = ServeOptions::from_config(&ApiConfig::default(), None, None).expect("opts");
        assert!(options.ephemeral_token);
        assert!(!options.token.is_empty());
        assert!(options.bind.ip().is_loopback());
        assert!(!options.allow_non_loopback);
    }

    #[test]
    fn non_loopback_bind_is_refused_without_flag() {
        let bind: SocketAddr = "0.0.0.0:8743".parse().expect("addr");
        let error = require_loopback(bind).expect_err("must refuse");
        assert!(error.to_string().contains("loopback"));
        assert!(error.to_string().contains("allow-non-loopback"));
    }

    #[tokio::test]
    async fn non_loopback_serve_fails_without_flag() {
        let store = Store::open_in_memory().expect("store");
        let options = ServeOptions {
            bind: "0.0.0.0:0".parse().expect("addr"),
            token: "secret".into(),
            ephemeral_token: false,
            allow_non_loopback: false,
            default_case: None,
            ui_mode: false,
            config: Config::default(),
        };
        let error = serve(store, options).await.expect_err("must refuse");
        assert!(error.to_string().contains("loopback"));
    }

    #[tokio::test]
    async fn wrong_token_is_unauthorized() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/v1/investigations"))
            .header("Authorization", "Bearer wrong-token")
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn x_osint_token_header_authenticates() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/v1/investigations"))
            .header("X-Osint-Token", "secret-token")
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn reader_post_is_forbidden() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        store
            .add_member(investigation.investigation.id, "carol", Role::Reader)
            .expect("member");
        store.set_identity(Identity {
            user_id: "carol".into(),
            machine_name: "desk-c".into(),
        });
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let payload = serde_json::json!({
            "actions": [{
                "action": "ADD_FINDING",
                "title": "reader must not write",
                "details": ""
            }]
        });
        let response = reqwest::Client::new()
            .post(format!("{base}/v1/investigations/{id}/actions"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn oversized_body_is_payload_too_large() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let base = spawn_api(store, "secret-token").await;
        let body = "x".repeat(API_MAX_BODY_BYTES + 1);
        let response = reqwest::Client::new()
            .post(format!(
                "{base}/v1/investigations/{}/actions",
                investigation.investigation.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn malformed_json_body_returns_json_400() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let base = spawn_api(store, "secret-token").await;
        let response = reqwest::Client::new()
            .post(format!(
                "{base}/v1/investigations/{}/actions",
                investigation.investigation.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body("{not json")
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert!(
            body["error"].as_str().is_some_and(|text| !text.is_empty()),
            "{body}"
        );
    }

    #[tokio::test]
    async fn concurrent_reads_and_propose_stay_consistent() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let list = format!("{base}/v1/investigations");
        let objects = format!("{base}/v1/investigations/{id}/objects");
        let around = format!("{base}/v1/investigations/{id}/search-around?seed=E-1&hops=1");
        let actions = format!("{base}/v1/investigations/{id}/actions");
        let payload = serde_json::json!({
            "actions": [{
                "action": "ADD_FINDING",
                "title": "concurrent propose",
                "details": "pending only"
            }]
        });
        let (a, b, c, d) = tokio::join!(
            client
                .get(&list)
                .header("Authorization", "Bearer secret-token")
                .send(),
            client
                .get(&objects)
                .header("Authorization", "Bearer secret-token")
                .send(),
            client
                .get(&around)
                .header("Authorization", "Bearer secret-token")
                .send(),
            client
                .post(&actions)
                .header("Authorization", "Bearer secret-token")
                .header("content-type", "application/json")
                .body(payload.to_string())
                .send(),
        );
        assert_eq!(a.expect("list").status(), reqwest::StatusCode::OK);
        assert_eq!(b.expect("objects").status(), reqwest::StatusCode::OK);
        assert_eq!(c.expect("search-around").status(), reqwest::StatusCode::OK);
        let propose = d.expect("propose");
        assert_eq!(propose.status(), reqwest::StatusCode::ACCEPTED);
        let body: serde_json::Value =
            serde_json::from_slice(&propose.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["status"], "pending");
    }

    #[tokio::test]
    async fn unknown_kind_filter_is_bad_request() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let objects = client
            .get(format!("{base}/v1/investigations/{id}/objects?kind=domian"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("objects");
        assert_eq!(objects.status(), reqwest::StatusCode::BAD_REQUEST);
        let body: serde_json::Value =
            serde_json::from_slice(&objects.bytes().await.expect("bytes")).expect("json");
        assert!(
            body["error"]
                .as_str()
                .is_some_and(|text| text.contains("unknown entity kind")),
            "{body}"
        );
        let around = client
            .get(format!(
                "{base}/v1/investigations/{id}/search-around?seed=E-1&kind=domian"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("search-around");
        assert_eq!(around.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn case_search_endpoint_returns_ranked_hits() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!(
                "{base}/v1/investigations/{id}/search?q=example.com&limit=10"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("search");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert!(
            body["hits"].as_array().is_some_and(|hits| !hits.is_empty()),
            "{body}"
        );
        assert!(
            body["match_query"]
                .as_str()
                .is_some_and(|value| !value.is_empty())
        );
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/search?q=example.com"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let bad_kind = client
            .get(format!(
                "{base}/v1/investigations/{id}/search?q=example.com&kind=page"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    fn global_search_seeded_store() -> Store {
        let mut store = Store::open_in_memory().expect("store");
        let green = store
            .create_investigation("Alpha Green", "")
            .expect("green case");
        let amber = store
            .create_investigation("Bravo Amber", "")
            .expect("amber case");
        let red = store
            .create_investigation("Charlie Red", "")
            .expect("red case");
        store
            .set_marking(green.id, Marking::TlpGreen)
            .expect("mark green");
        store
            .set_marking(amber.id, Marking::TlpAmber)
            .expect("mark amber");
        store
            .set_marking(red.id, Marking::TlpRed)
            .expect("mark red");
        for (case_id, host) in [
            (green.id, "shared-pivot.example"),
            (amber.id, "shared-pivot.example"),
            (red.id, "shared-pivot.example"),
        ] {
            let mut batch = EvidenceBatch::new();
            let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
            batch.entity(EntityKind::Domain, host, Some(source));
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
        let green_entity = store
            .load_investigation(green.id)
            .expect("load green")
            .entities
            .into_iter()
            .find(|entity| entity.value == "shared-pivot.example")
            .expect("green entity");
        store
            .update_entity(
                green_entity.id,
                "shared-pivot.example",
                "green-case token unique-green-fts",
            )
            .expect("annotate green");
        let mut sensitive = EvidenceBatch::new();
        let sensitive_source =
            sensitive.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        sensitive.entity(
            EntityKind::Domain,
            "redacted-host.example",
            Some(sensitive_source),
        );
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: green.id,
                    page_id: None,
                    job_id: None,
                },
                &sensitive,
            )
            .expect("apply sensitive");
        let red_entity = store
            .load_investigation(green.id)
            .expect("reload green")
            .entities
            .into_iter()
            .find(|entity| entity.value == "redacted-host.example")
            .expect("red entity in green case");
        store
            .set_entity_marking(red_entity.id, Marking::TlpRed)
            .expect("entity red");
        store
    }

    #[tokio::test]
    async fn global_search_cross_case_tlp_isolation_and_validation() {
        let store = global_search_seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/search?q=shared-pivot.example"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let empty = client
            .get(format!("{base}/v1/search?q=%20%20"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("empty");
        assert_eq!(empty.status(), reqwest::StatusCode::OK);
        let empty_body: serde_json::Value =
            serde_json::from_slice(&empty.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_body["total"], 0);
        assert_eq!(empty_body["hits"].as_array().expect("hits").len(), 0);

        let all = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&limit=15"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("all");
        assert_eq!(all.status(), reqwest::StatusCode::OK);
        let all_body: serde_json::Value =
            serde_json::from_slice(&all.bytes().await.expect("bytes")).expect("json");
        let all_hits = all_body["hits"].as_array().expect("hits");
        assert!(
            all_hits.len() >= 2,
            "expected cross-case hits, got {all_body}"
        );
        let case_names: Vec<&str> = all_hits
            .iter()
            .filter_map(|hit| hit["investigation_name"].as_str())
            .collect();
        assert!(case_names.contains(&"Alpha Green"));
        assert!(case_names.contains(&"Charlie Red") || case_names.contains(&"Bravo Amber"));

        let green_ceiling = client
            .get(format!(
                "{base}/v1/search?q=shared-pivot.example&ceiling=TLP:GREEN"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("green ceiling");
        assert_eq!(green_ceiling.status(), reqwest::StatusCode::OK);
        let green_body: serde_json::Value =
            serde_json::from_slice(&green_ceiling.bytes().await.expect("bytes")).expect("json");
        let green_hits = green_body["hits"].as_array().expect("hits");
        assert!(
            !green_hits.is_empty(),
            "green case should remain visible: {green_body}"
        );
        for hit in green_hits {
            let name = hit["investigation_name"].as_str().unwrap_or_default();
            assert_ne!(
                name, "Charlie Red",
                "TLP:RED case must not leak under GREEN"
            );
            assert_ne!(
                name, "Bravo Amber",
                "TLP:AMBER case must not leak under GREEN"
            );
            assert_eq!(name, "Alpha Green");
        }

        let record_redacted = client
            .get(format!(
                "{base}/v1/search?q=redacted-host.example&ceiling=TLP:GREEN"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("record redacted");
        assert_eq!(record_redacted.status(), reqwest::StatusCode::OK);
        let record_body: serde_json::Value =
            serde_json::from_slice(&record_redacted.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            record_body["hits"].as_array().expect("hits").len(),
            0,
            "TLP:RED record inside GREEN case must not leak under GREEN ceiling: {record_body}"
        );

        let clear_ceiling = client
            .get(format!(
                "{base}/v1/search?q=shared-pivot.example&ceiling=TLP:CLEAR"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("clear ceiling");
        assert_eq!(clear_ceiling.status(), reqwest::StatusCode::OK);
        let clear_body: serde_json::Value =
            serde_json::from_slice(&clear_ceiling.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            clear_body["hits"].as_array().expect("hits").len(),
            0,
            "GREEN case exceeds CLEAR ceiling: {clear_body}"
        );

        let bad_kind = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&kind=page"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_ceiling = client
            .get(format!(
                "{base}/v1/search?q=shared-pivot.example&ceiling=secret"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad ceiling");
        assert_eq!(bad_ceiling.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit_zero = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&limit=0"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("limit 0");
        assert_eq!(bad_limit_zero.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit_high = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&limit=101"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("limit 101");
        assert_eq!(bad_limit_high.status(), reqwest::StatusCode::BAD_REQUEST);

        let first = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&limit=50"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("first");
        let second = client
            .get(format!("{base}/v1/search?q=shared-pivot.example&limit=50"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("second");
        assert_eq!(first.status(), reqwest::StatusCode::OK);
        assert_eq!(second.status(), reqwest::StatusCode::OK);
        let first_body: serde_json::Value =
            serde_json::from_slice(&first.bytes().await.expect("bytes")).expect("json");
        let second_body: serde_json::Value =
            serde_json::from_slice(&second.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            first_body["hits"], second_body["hits"],
            "global search ordering must be deterministic"
        );
    }

    #[tokio::test]
    async fn operations_overview_multi_case_tlp_isolation_and_audit_health() {
        let store = global_search_seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/operations/overview"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let bad_ceiling = client
            .get(format!("{base}/v1/operations/overview?ceiling=secret"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad ceiling");
        assert_eq!(bad_ceiling.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!("{base}/v1/operations/overview?recent_limit=0"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let all = client
            .get(format!("{base}/v1/operations/overview"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("all");
        assert_eq!(all.status(), reqwest::StatusCode::OK);
        let all_body: serde_json::Value =
            serde_json::from_slice(&all.bytes().await.expect("bytes")).expect("json");
        let all_cases = all_body["cases"].as_array().expect("cases");
        assert!(
            all_cases.len() >= 3,
            "expected multi-case portfolio, got {all_body}"
        );
        assert!(all_body["kpis"]["visible_case_count"].as_u64().unwrap_or(0) >= 3);
        assert_eq!(all_body["kpis"]["excluded_case_count"], 0);
        assert!(all_body["kpis"]["total_entities"].as_u64().unwrap_or(0) >= 1);
        assert!(
            all_body["audit_chain_health"]["verified_case_count"]
                .as_u64()
                .unwrap_or(0)
                >= 1
        );
        assert!(all_body["recent_activity"].is_array());
        for case in all_cases {
            assert!(case["audit_chain_valid"].as_bool().unwrap_or(false));
            assert!(case["investigation_id"].is_string());
            assert!(case["entity_count"].is_number());
        }

        let green = client
            .get(format!("{base}/v1/operations/overview?ceiling=TLP:GREEN"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("green");
        assert_eq!(green.status(), reqwest::StatusCode::OK);
        let green_body: serde_json::Value =
            serde_json::from_slice(&green.bytes().await.expect("bytes")).expect("json");
        let green_cases = green_body["cases"].as_array().expect("cases");
        assert!(!green_cases.is_empty(), "{green_body}");
        assert!(
            green_body["kpis"]["excluded_case_count"]
                .as_u64()
                .unwrap_or(0)
                >= 1,
            "amber/red cases must be excluded under GREEN: {green_body}"
        );
        for case in green_cases {
            let name = case["name"].as_str().unwrap_or_default();
            assert_ne!(
                name, "Charlie Red",
                "TLP:RED case must not leak under GREEN"
            );
            assert_ne!(
                name, "Bravo Amber",
                "TLP:AMBER case must not leak under GREEN"
            );
            assert_eq!(name, "Alpha Green");
        }
        let green_entity_total = green_body["kpis"]["total_entities"].as_u64().unwrap_or(0);
        let all_entity_total = all_body["kpis"]["total_entities"].as_u64().unwrap_or(0);
        assert!(
            green_entity_total < all_entity_total,
            "record redaction + case exclusion must shrink entity totals: green={green_entity_total} all={all_entity_total}"
        );

        let clear = client
            .get(format!("{base}/v1/operations/overview?ceiling=TLP:CLEAR"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("clear");
        assert_eq!(clear.status(), reqwest::StatusCode::OK);
        let clear_body: serde_json::Value =
            serde_json::from_slice(&clear.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            clear_body["cases"].as_array().expect("cases").len(),
            0,
            "GREEN case exceeds CLEAR ceiling: {clear_body}"
        );
        assert!(
            clear_body["kpis"]["excluded_case_count"]
                .as_u64()
                .unwrap_or(0)
                >= 3
        );

        let first = client
            .get(format!("{base}/v1/operations/overview?recent_limit=10"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("first");
        let second = client
            .get(format!("{base}/v1/operations/overview?recent_limit=10"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("second");
        assert_eq!(first.status(), reqwest::StatusCode::OK);
        assert_eq!(second.status(), reqwest::StatusCode::OK);
        let first_body: serde_json::Value =
            serde_json::from_slice(&first.bytes().await.expect("bytes")).expect("json");
        let second_body: serde_json::Value =
            serde_json::from_slice(&second.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            first_body, second_body,
            "operations overview must be deterministic"
        );
    }

    #[tokio::test]
    async fn portfolio_matrix_tlp_isolation_overlap_and_sort() {
        let store = global_search_seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/portfolio/matrix"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let bad_marking = client
            .get(format!("{base}/v1/portfolio/matrix?max_marking=secret"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_sort = client
            .get(format!("{base}/v1/portfolio/matrix?sort=nope"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad sort");
        assert_eq!(bad_sort.status(), reqwest::StatusCode::BAD_REQUEST);

        let all = client
            .get(format!("{base}/v1/portfolio/matrix?sort=name"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("all");
        assert_eq!(all.status(), reqwest::StatusCode::OK);
        let all_body: serde_json::Value =
            serde_json::from_slice(&all.bytes().await.expect("bytes")).expect("json");
        assert!(all_body["cases"].as_array().expect("cases").len() >= 3);
        assert_eq!(all_body["redacted_case_count"], 0);
        assert!(
            all_body["overlap_matrix"]
                .as_array()
                .expect("overlap")
                .len()
                >= 9
        );
        assert!(
            all_body["shared_hotspots"]
                .as_array()
                .expect("hotspots")
                .iter()
                .any(|hotspot| hotspot["value"] == "shared-pivot.example")
        );

        let green = client
            .get(format!(
                "{base}/v1/portfolio/matrix?max_marking=tlp:green&sort=name"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("green");
        assert_eq!(green.status(), reqwest::StatusCode::OK);
        let green_body: serde_json::Value =
            serde_json::from_slice(&green.bytes().await.expect("bytes")).expect("json");
        let green_cases = green_body["cases"].as_array().expect("cases");
        assert_eq!(green_cases.len(), 1, "{green_body}");
        assert_eq!(green_cases[0]["case_name"], "Alpha Green");
        assert!(
            green_body["redacted_case_count"].as_u64().unwrap_or(0) >= 2,
            "{green_body}"
        );
        let encoded = green_body.to_string();
        assert!(!encoded.contains("Charlie Red"), "{encoded}");
        assert!(!encoded.contains("Bravo Amber"), "{encoded}");
        assert!(
            !green_body["shared_hotspots"]
                .as_array()
                .expect("hotspots")
                .iter()
                .any(|hotspot| hotspot["value"] == "shared-pivot.example"),
            "shared-pivot only remains in the visible green case after TLP isolation: {green_body}"
        );
        assert!(
            !green_body["shared_hotspots"]
                .as_array()
                .expect("hotspots")
                .iter()
                .any(|hotspot| hotspot["value"] == "redacted-host.example"),
            "above-ceiling entity must not appear as a hotspot: {green_body}"
        );
        let green_entities = green_cases[0]["entities"].as_u64().unwrap_or(0);
        let all_green_entities = all_body["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .find(|row| row["case_name"] == "Alpha Green")
            .and_then(|row| row["entities"].as_u64())
            .unwrap_or(0);
        assert!(
            green_entities < all_green_entities,
            "redacted-host.example must drop from the green case under tlp:green"
        );

        let first = client
            .get(format!("{base}/v1/portfolio/matrix?sort=risk"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("first");
        let second = client
            .get(format!("{base}/v1/portfolio/matrix?sort=risk"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("second");
        let first_body: serde_json::Value =
            serde_json::from_slice(&first.bytes().await.expect("bytes")).expect("json");
        let second_body: serde_json::Value =
            serde_json::from_slice(&second.bytes().await.expect("bytes")).expect("json");
        assert_eq!(first_body, second_body);
    }

    #[tokio::test]
    async fn graph_diff_and_as_of_auth_and_validation() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let data = store.load_investigation(id).expect("load");
        let left = data.entities[0].id;
        let right = data.entities[1].id;
        let relationship_id = data.relationships[0].id;
        store
            .set_relationship_validity(
                relationship_id,
                Some(
                    chrono::Utc
                        .with_ymd_and_hms(2024, 1, 1, 0, 0, 0)
                        .single()
                        .expect("from"),
                ),
                Some(
                    chrono::Utc
                        .with_ymd_and_hms(2024, 6, 1, 0, 0, 0)
                        .single()
                        .expect("to"),
                ),
            )
            .expect("validity");
        let _ = (left, right);
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/diff?from=2024-01-01T00:00:00Z&to=2024-12-01T00:00:00Z"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/diff?from=not-a-date&to=2024-12-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad");
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let missing = client
            .get(format!("{base}/v1/investigations/{id}/graph/diff"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::BAD_REQUEST);
        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/diff?from=2024-01-01T00:00:00Z&to=2024-12-01T00:00:00Z&axis=valid"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let diff_body: serde_json::Value =
            serde_json::from_slice(&ok.bytes().await.expect("bytes")).expect("json");
        assert!(diff_body["added_relationships"].is_array(), "{diff_body}");
        assert!(diff_body["removed_relationships"].is_array(), "{diff_body}");
        assert!(diff_body["added_entities"].is_array(), "{diff_body}");
        assert!(diff_body["removed_entities"].is_array(), "{diff_body}");
        assert!(diff_body["unchanged_entities"].is_number(), "{diff_body}");
        assert!(
            diff_body["unchanged_relationships"].is_number(),
            "{diff_body}"
        );
        assert_eq!(diff_body["axis"], "valid_time");
        let removed = diff_body["removed_relationships"]
            .as_array()
            .expect("removed relationships");
        assert!(
            removed
                .iter()
                .any(|value| value.as_str() == Some(&relationship_id.to_string())),
            "bounded relationship should drop after valid_to: {diff_body}"
        );
        let from_rels = diff_body["from_snapshot"]["relationships"]
            .as_array()
            .expect("from snapshot relationships");
        let to_rels = diff_body["to_snapshot"]["relationships"]
            .as_array()
            .expect("to snapshot relationships");
        assert!(
            from_rels
                .iter()
                .any(|row| row["id"] == relationship_id.to_string())
        );
        assert!(
            !to_rels
                .iter()
                .any(|row| row["id"] == relationship_id.to_string())
        );
        let unknown_diff = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000000/graph/diff?from=2024-01-01T00:00:00Z&to=2024-12-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("unknown diff");
        assert_eq!(unknown_diff.status(), reqwest::StatusCode::NOT_FOUND);
        let as_of_missing = client
            .get(format!("{base}/v1/investigations/{id}/graph/as-of"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as-of missing");
        assert_eq!(as_of_missing.status(), reqwest::StatusCode::BAD_REQUEST);
        let as_of_bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/as-of?valid_at=yesterday"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as-of bad");
        assert_eq!(as_of_bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let as_of_ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/as-of?valid_at=2024-03-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as-of ok");
        assert_eq!(as_of_ok.status(), reqwest::StatusCode::OK);
        let as_of_body: serde_json::Value =
            serde_json::from_slice(&as_of_ok.bytes().await.expect("bytes")).expect("json");
        assert!(as_of_body["entities"].is_array(), "{as_of_body}");
        assert!(as_of_body["relationships"].is_array(), "{as_of_body}");
        assert!(
            as_of_body["relationships"]
                .as_array()
                .expect("relationships")
                .iter()
                .any(|row| row["id"] == relationship_id.to_string()),
            "as-of mid window should keep bounded relationship: {as_of_body}"
        );
        let as_of_unknown = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000000/graph/as-of?valid_at=2024-03-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as-of unknown");
        assert_eq!(as_of_unknown.status(), reqwest::StatusCode::NOT_FOUND);
        let bridges_as_of_bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/bridges?as_of=yesterday"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bridges as_of bad");
        assert_eq!(bridges_as_of_bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let bridges_as_of_ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/bridges?as_of=2024-03-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bridges as_of ok");
        assert_eq!(bridges_as_of_ok.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn graph_motifs_cycles_ego_diff_endpoints() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let motifs = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/motifs?limit=10&min_star_degree=2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("motifs");
        assert_eq!(motifs.status(), reqwest::StatusCode::OK);
        let motifs_body: serde_json::Value =
            serde_json::from_slice(&motifs.bytes().await.expect("bytes")).expect("json");
        assert!(motifs_body["triangles"].is_array(), "{motifs_body}");
        assert!(motifs_body["stars"].is_array(), "{motifs_body}");
        let motifs_bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/motifs?min_star_degree=1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("motifs bad");
        assert_eq!(motifs_bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let cycles = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/cycles?directed=true&max_len=5&limit=10"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("cycles");
        assert_eq!(cycles.status(), reqwest::StatusCode::OK);
        let cycles_bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/cycles?max_len=99"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("cycles bad");
        assert_eq!(cycles_bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let ego = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego-diff?entity=E-1&from=2024-01-01T00:00:00Z&to=2024-12-01T00:00:00Z&depth=2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ego");
        assert_eq!(ego.status(), reqwest::StatusCode::OK);
        let ego_body: serde_json::Value =
            serde_json::from_slice(&ego.bytes().await.expect("bytes")).expect("json");
        assert!(ego_body["counts"].is_object(), "{ego_body}");
        let ego_bad_range = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego-diff?entity=E-1&from=2024-12-01T00:00:00Z&to=2024-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ego bad range");
        assert_eq!(ego_bad_range.status(), reqwest::StatusCode::BAD_REQUEST);
        let ego_bad_ts = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego-diff?entity=E-1&from=yesterday&to=2024-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ego bad ts");
        assert_eq!(ego_bad_ts.status(), reqwest::StatusCode::BAD_REQUEST);
        let ego_missing = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego-diff?entity=missing&from=2024-01-01T00:00:00Z&to=2024-12-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ego missing");
        assert_eq!(ego_missing.status(), reqwest::StatusCode::NOT_FOUND);
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/graph/motifs"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn graph_intel_endpoints_return_reports() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let components = client
            .get(format!("{base}/v1/investigations/{id}/graph/components"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("components");
        assert_eq!(components.status(), reqwest::StatusCode::OK);
        let components_body: serde_json::Value =
            serde_json::from_slice(&components.bytes().await.expect("bytes")).expect("json");
        assert!(
            components_body["total_components"]
                .as_u64()
                .is_some_and(|count| count >= 1),
            "{components_body}"
        );
        let bridges = client
            .get(format!("{base}/v1/investigations/{id}/graph/bridges"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bridges");
        assert_eq!(bridges.status(), reqwest::StatusCode::OK);
        let path = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/path?from=E-1&to=E-1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("path");
        assert_eq!(path.status(), reqwest::StatusCode::OK);
        let path_body: serde_json::Value =
            serde_json::from_slice(&path.bytes().await.expect("bytes")).expect("json");
        assert_eq!(path_body["paths"][0]["hops"], 0);
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/graph/bridges"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let missing = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/common?left=E-1&right=missing"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
        let predict = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/predict?limit=10&min_common=1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict");
        assert_eq!(predict.status(), reqwest::StatusCode::OK);
        let predict_body: serde_json::Value =
            serde_json::from_slice(&predict.bytes().await.expect("bytes")).expect("json");
        assert!(predict_body["predictions"].is_array(), "{predict_body}");
        assert_eq!(predict_body["analytical_lead_only"], true);
        assert_eq!(predict_body["never_auto_link"], true);
        assert_eq!(predict_body["never_writes_store"], true);
        let predict_bad_marking = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/predict?max_marking=not-a-marking"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict bad marking");
        assert_eq!(
            predict_bad_marking.status(),
            reqwest::StatusCode::BAD_REQUEST
        );
        let predict_ok_marking = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/predict?max_marking=tlp:clear&limit=10"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict ok marking");
        assert_eq!(predict_ok_marking.status(), reqwest::StatusCode::OK);
        let predict_bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/predict?limit=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict bad");
        assert_eq!(predict_bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let predict_missing_entity = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/predict?entity_id=missing"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict missing entity");
        assert_eq!(
            predict_missing_entity.status(),
            reqwest::StatusCode::NOT_FOUND
        );
        let predict_unknown_case = client
            .get(format!(
                "{base}/v1/investigations/does-not-exist/graph/predict"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("predict unknown case");
        assert_eq!(
            predict_unknown_case.status(),
            reqwest::StatusCode::NOT_FOUND
        );
        let centrality = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/centrality?top=5"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("centrality");
        assert_eq!(centrality.status(), reqwest::StatusCode::OK);
        let centrality_body: serde_json::Value =
            serde_json::from_slice(&centrality.bytes().await.expect("bytes")).expect("json");
        assert!(
            centrality_body["entity_count"]
                .as_u64()
                .is_some_and(|count| count >= 1),
            "{centrality_body}"
        );
        let communities = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/communities?min_size=1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("communities");
        assert_eq!(communities.status(), reqwest::StatusCode::OK);
        let centrality_unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/graph/centrality"))
            .send()
            .await
            .expect("centrality unauthorized");
        assert_eq!(
            centrality_unauthorized.status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        let communities_unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/graph/communities"))
            .send()
            .await
            .expect("communities unauthorized");
        assert_eq!(
            communities_unauthorized.status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        let bad_marking = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/centrality?max_marking=secret"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);
        let bad_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/communities?as_of=yesterday"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad as_of");
        assert_eq!(bad_as_of.status(), reqwest::StatusCode::BAD_REQUEST);
        let pattern = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("pattern-of-life");
        assert_eq!(pattern.status(), reqwest::StatusCode::OK);
        let pattern_body: serde_json::Value =
            serde_json::from_slice(&pattern.bytes().await.expect("bytes")).expect("json");
        assert_eq!(pattern_body["analytical_lead_only"], true);
        let bad_bucket = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life?bucket_secs=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad bucket");
        assert_eq!(bad_bucket.status(), reqwest::StatusCode::BAD_REQUEST);
        let huge_bucket = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life?bucket_secs={}",
                u64::MAX
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("huge bucket");
        assert_eq!(huge_bucket.status(), reqwest::StatusCode::BAD_REQUEST);
        let bad_tz = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life?tz_offset_minutes=900"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad tz");
        assert_eq!(bad_tz.status(), reqwest::StatusCode::BAD_REQUEST);
        let bad_z = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life?z_threshold=-1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad z");
        assert_eq!(bad_z.status(), reqwest::StatusCode::BAD_REQUEST);
        let co_occurrence = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/co-occurrence?min_count=1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("co-occurrence");
        assert_eq!(co_occurrence.status(), reqwest::StatusCode::OK);
        let co_body: serde_json::Value =
            serde_json::from_slice(&co_occurrence.bytes().await.expect("bytes")).expect("json");
        assert_eq!(co_body["never_auto_link"], true);
        assert_eq!(co_body["never_writes_store"], true);
        let bad_window = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/co-occurrence?window_secs=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad window");
        assert_eq!(bad_window.status(), reqwest::StatusCode::BAD_REQUEST);
        let huge_window = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/co-occurrence?window_secs={}",
                u64::MAX
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("huge window");
        assert_eq!(huge_window.status(), reqwest::StatusCode::BAD_REQUEST);
        let pattern_unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/analytics/pattern-of-life"
            ))
            .send()
            .await
            .expect("pattern unauthorized");
        assert_eq!(
            pattern_unauthorized.status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn resolution_suggestions_include_evidence_and_auth() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        store
            .add_entity(
                id,
                EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("hostname");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/resolutions/suggestions"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let response = client
            .get(format!(
                "{base}/v1/investigations/{id}/resolutions/suggestions"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("suggestions");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        let suggestions = body["suggestions"].as_array().expect("suggestions");
        assert!(!suggestions.is_empty(), "{body}");
        assert!(
            suggestions.iter().all(|item| {
                item["evidence"]
                    .as_array()
                    .is_some_and(|evidence| !evidence.is_empty())
                    && item.get("conflicts").is_some()
            }),
            "{body}"
        );
        let alias = client
            .get(format!("{base}/v1/investigations/{id}/resolutions/suggest"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("alias");
        assert_eq!(alias.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn resolution_merge_and_reject_are_explicit_analyst_writes() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let left = store
            .add_entity(
                id,
                EntityKind::Domain,
                "merge-left.example",
                Provenance::External,
                None,
            )
            .expect("left");
        let right = store
            .add_entity(
                id,
                EntityKind::Hostname,
                "merge-left.example",
                Provenance::Collected,
                None,
            )
            .expect("right");
        let reject_a = store
            .add_entity(
                id,
                EntityKind::Person,
                "Alice Reject",
                Provenance::Analyst,
                None,
            )
            .expect("reject a");
        let reject_b = store
            .add_entity(
                id,
                EntityKind::Person,
                "Alice Other",
                Provenance::External,
                None,
            )
            .expect("reject b");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/merge"))
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "entity_ids": [left, right],
                    "canonical_id": left,
                    "reason": "same host"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let bad = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/merge"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "entity_ids": [left],
                    "canonical_id": left
                })
                .to_string(),
            )
            .send()
            .await
            .expect("bad");
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let merged = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/merge"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "entity_ids": [left, right],
                    "canonical_id": left,
                    "reason": "same host"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("merge");
        assert_eq!(merged.status(), reqwest::StatusCode::OK);
        let merge_body: serde_json::Value =
            serde_json::from_slice(&merged.bytes().await.expect("bytes")).expect("json");
        assert_eq!(merge_body["resolution"]["canonical_id"], left.to_string());
        assert!(
            merge_body["resolution"]["constituent_ids"]
                .as_array()
                .expect("constituents")
                .iter()
                .any(|value| value == &serde_json::json!(right.to_string()))
        );
        let rejected = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/reject"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "entity_a": reject_a,
                    "entity_b": reject_b,
                    "reason": "distinct people"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("reject");
        assert_eq!(rejected.status(), reqwest::StatusCode::OK);
        let reject_body: serde_json::Value =
            serde_json::from_slice(&rejected.bytes().await.expect("bytes")).expect("json");
        assert_eq!(reject_body["reason"], "distinct people");
        let suggestions = client
            .get(format!(
                "{base}/v1/investigations/{id}/resolutions/suggestions"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("suggestions");
        assert_eq!(suggestions.status(), reqwest::StatusCode::OK);
        let suggestion_body: serde_json::Value =
            serde_json::from_slice(&suggestions.bytes().await.expect("bytes")).expect("json");
        let pairs = suggestion_body["suggestions"]
            .as_array()
            .expect("suggestions");
        let reject_left = reject_a.to_string();
        let reject_right = reject_b.to_string();
        assert!(
            pairs.iter().all(|item| {
                let entities = item["entities"].as_array().expect("entities");
                let ids: Vec<&str> = entities
                    .iter()
                    .filter_map(|entity| entity["id"].as_str())
                    .collect();
                !(ids.contains(&reject_left.as_str()) && ids.contains(&reject_right.as_str()))
            }),
            "rejected pair must not resurface: {suggestion_body}"
        );
    }

    #[tokio::test]
    async fn resolutions_merges_and_unmerge_endpoints() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let kept = store
            .add_entity(
                id,
                EntityKind::Domain,
                "ledger.example",
                Provenance::Collected,
                None,
            )
            .expect("kept");
        let absorbed = store
            .add_entity(
                id,
                EntityKind::Hostname,
                "www.ledger.example",
                Provenance::External,
                None,
            )
            .expect("absorbed");
        store
            .resolve_entities(id, &[kept, absorbed], kept, "api ledger", "tester")
            .expect("merge");
        let merge_id = store
            .list_entity_merges(id)
            .expect("merges")
            .into_iter()
            .next()
            .expect("one merge")
            .id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/resolutions/merges"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let listed = client
            .get(format!("{base}/v1/investigations/{id}/resolutions/merges"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(listed.status(), reqwest::StatusCode::OK);
        let list_body: serde_json::Value =
            serde_json::from_slice(&listed.bytes().await.expect("bytes")).expect("json");
        let merges = list_body["merges"].as_array().expect("merges");
        assert_eq!(merges.len(), 1);
        assert_eq!(merges[0]["id"], merge_id.to_string());
        assert!(merges[0]["unmerged_at"].is_null());
        assert_eq!(merges[0]["status"], "active");
        assert_eq!(merges[0]["survivor"]["id"], kept.to_string());
        assert_eq!(merges[0]["actor"], "tester");
        let bad_uuid = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/unmerge"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "merge_id": "not-a-uuid" }).to_string())
            .send()
            .await
            .expect("bad uuid");
        assert_eq!(bad_uuid.status(), reqwest::StatusCode::BAD_REQUEST);
        let unmerged = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/unmerge"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "merge_id": merge_id,
                    "reason": "api undo"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("unmerge");
        assert_eq!(unmerged.status(), reqwest::StatusCode::OK);
        let unmerge_body: serde_json::Value =
            serde_json::from_slice(&unmerged.bytes().await.expect("bytes")).expect("json");
        assert_eq!(unmerge_body["merge"]["id"], merge_id.to_string());
        assert!(!unmerge_body["merge"]["unmerged_at"].is_null());
        assert_eq!(unmerge_body["merge"]["status"], "unmerged");
        assert_eq!(unmerge_body["restored_entity"]["id"], absorbed.to_string());
        assert_eq!(unmerge_body["restored_entity"]["provenance"], "external");
        let double = client
            .post(format!("{base}/v1/investigations/{id}/resolutions/unmerge"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "merge_id": merge_id }).to_string())
            .send()
            .await
            .expect("double");
        assert_eq!(double.status(), reqwest::StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn pairwise_merges_studio_endpoints() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let survivor = store
            .add_entity(
                id,
                EntityKind::Domain,
                "studio-survivor.example",
                Provenance::Collected,
                None,
            )
            .expect("survivor");
        let absorbed = store
            .add_entity(
                id,
                EntityKind::Hostname,
                "www.studio-survivor.example",
                Provenance::External,
                None,
            )
            .expect("absorbed");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let empty = client
            .get(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("empty list");
        assert_eq!(empty.status(), reqwest::StatusCode::OK);
        let empty_body: serde_json::Value =
            serde_json::from_slice(&empty.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_body["merges"].as_array().expect("merges").len(), 0);
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/merges"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let missing_reason = client
            .post(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "survivor_id": survivor,
                    "absorbed_id": absorbed,
                    "reason": "   "
                })
                .to_string(),
            )
            .send()
            .await
            .expect("blank reason");
        assert_eq!(missing_reason.status(), reqwest::StatusCode::BAD_REQUEST);
        let same_entity = client
            .post(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "survivor_id": survivor,
                    "absorbed_id": survivor,
                    "reason": "same"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("same");
        assert_eq!(same_entity.status(), reqwest::StatusCode::BAD_REQUEST);
        let unknown = client
            .post(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "survivor_id": survivor,
                    "absorbed_id": Uuid::new_v4(),
                    "reason": "ghost"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("unknown");
        assert_eq!(unknown.status(), reqwest::StatusCode::NOT_FOUND);
        let created = client
            .post(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "survivor_id": survivor,
                    "absorbed_id": absorbed,
                    "reason": "analyst confirmed same host"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("create");
        assert_eq!(created.status(), reqwest::StatusCode::CREATED);
        let created_body: serde_json::Value =
            serde_json::from_slice(&created.bytes().await.expect("bytes")).expect("json");
        assert_eq!(created_body["merge"]["status"], "active");
        assert_eq!(
            created_body["merge"]["kept_entity_id"],
            survivor.to_string()
        );
        assert_eq!(
            created_body["merge"]["absorbed_entity_id"],
            absorbed.to_string()
        );
        assert_eq!(
            created_body["merge"]["reason"],
            "analyst confirmed same host"
        );
        assert_eq!(created_body["survivor"]["id"], survivor.to_string());
        let merge_id = created_body["merge"]["id"].as_str().expect("merge id");
        let listed = client
            .get(format!("{base}/v1/investigations/{id}/merges"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(listed.status(), reqwest::StatusCode::OK);
        let list_body: serde_json::Value =
            serde_json::from_slice(&listed.bytes().await.expect("bytes")).expect("json");
        let merges = list_body["merges"].as_array().expect("merges");
        assert_eq!(merges.len(), 1);
        assert_eq!(merges[0]["id"], merge_id);
        assert_eq!(merges[0]["status"], "active");
        assert_eq!(merges[0]["survivor"]["id"], survivor.to_string());
        let audit = client
            .get(format!("{base}/v1/investigations/{id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let entries = audit_body["audit"].as_array().expect("audit entries");
        assert!(
            entries
                .iter()
                .any(|entry| entry["kind"] == "entities_merged"),
            "expected merge audit entry: {audit_body}"
        );
        let blank_unmerge = client
            .post(format!(
                "{base}/v1/investigations/{id}/merges/{merge_id}/unmerge"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "reason": "" }).to_string())
            .send()
            .await
            .expect("blank unmerge");
        assert_eq!(blank_unmerge.status(), reqwest::StatusCode::BAD_REQUEST);
        let unknown_merge = client
            .post(format!(
                "{base}/v1/investigations/{id}/merges/{}/unmerge",
                Uuid::new_v4()
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "reason": "missing" }).to_string())
            .send()
            .await
            .expect("unknown merge");
        assert_eq!(unknown_merge.status(), reqwest::StatusCode::NOT_FOUND);
        let unmerged = client
            .post(format!(
                "{base}/v1/investigations/{id}/merges/{merge_id}/unmerge"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "reason": "false positive" }).to_string())
            .send()
            .await
            .expect("unmerge");
        assert_eq!(unmerged.status(), reqwest::StatusCode::OK);
        let unmerge_body: serde_json::Value =
            serde_json::from_slice(&unmerged.bytes().await.expect("bytes")).expect("json");
        assert_eq!(unmerge_body["merge"]["status"], "unmerged");
        assert_eq!(unmerge_body["merge"]["unmerge_reason"], "false positive");
        assert_eq!(unmerge_body["restored_entity"]["id"], absorbed.to_string());
        let double = client
            .post(format!(
                "{base}/v1/investigations/{id}/merges/{merge_id}/unmerge"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(serde_json::json!({ "reason": "again" }).to_string())
            .send()
            .await
            .expect("double");
        assert_eq!(double.status(), reqwest::StatusCode::CONFLICT);
        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/{}/merges",
                Uuid::new_v4()
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn entity_conflicts_endpoint_auth_and_payload() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let data = store.load_investigation(id).expect("load");
        let left = data.entities[0].id;
        let right = store
            .add_entity(
                id,
                crate::model::EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    left,
                    "owner",
                    "Alice",
                    Provenance::Collected,
                ),
            )
            .expect("left");
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    right,
                    "owner",
                    "Bob",
                    Provenance::External,
                ),
            )
            .expect("right");
        store
            .resolve_entities(id, &[left, right], left, "same host", "tester")
            .expect("merge");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{left}/conflicts"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let response = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{left}/conflicts"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("conflicts");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        let conflicts = body["conflicts"].as_array().expect("conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["key"], "owner");
        assert_eq!(
            conflicts[0]["assertions"]
                .as_array()
                .expect("assertions")
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn entity_assertions_endpoint_auth_and_history() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let data = store.load_investigation(id).expect("load");
        let entity_id = data.entities[0].id;
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "Old",
                    Provenance::Collected,
                ),
            )
            .expect("first");
        store
            .assert_property(
                id,
                crate::model::NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "New",
                    Provenance::Analyst,
                ),
            )
            .expect("second");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{entity_id}/assertions"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let active = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{entity_id}/assertions"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("active");
        assert_eq!(active.status(), reqwest::StatusCode::OK);
        let active_body: serde_json::Value =
            serde_json::from_slice(&active.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            active_body["assertions"].as_array().expect("array").len(),
            1
        );
        assert_eq!(active_body["assertions"][0]["value"], "New");
        let history = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{entity_id}/assertions?include_history=true"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("history");
        assert_eq!(history.status(), reqwest::StatusCode::OK);
        let history_body: serde_json::Value =
            serde_json::from_slice(&history.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            history_body["assertions"].as_array().expect("array").len(),
            2
        );
    }

    #[tokio::test]
    async fn audit_verify_endpoint_requires_token_and_reports_chain() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        store
            .set_marking(id, crate::model::Marking::TlpGreen)
            .expect("mark");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/audit/verify"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let response = client
            .get(format!("{base}/v1/investigations/{id}/audit/verify"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("verify");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["valid"], true);
        assert!(body["entry_count"].as_u64().expect("count") >= 1);
        assert!(!body["head_hash"].as_str().expect("head").is_empty());
    }

    #[tokio::test]
    async fn embedded_ui_serves_html_with_strict_security_headers() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client.get(format!("{base}/")).send().await.expect("ui");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(
            content_type.starts_with("text/html"),
            "content-type={content_type}"
        );
        let csp = response
            .headers()
            .get(reqwest::header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(csp.contains("default-src 'self'"), "csp={csp}");
        assert!(csp.contains("frame-ancestors 'none'"), "csp={csp}");
        let nosniff = response
            .headers()
            .get(reqwest::header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(nosniff, "nosniff");
        let frame = response
            .headers()
            .get(reqwest::header::X_FRAME_OPTIONS)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(frame, "DENY");
        let body = response.text().await.expect("body");
        assert!(
            body.contains("<html")
                || body.contains("<!doctype html")
                || body.contains("Bastion")
                || body.contains("os-int")
        );
    }

    #[tokio::test]
    async fn ui_bootstrap_and_case_list_endpoints_coexist() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let bootstrap = client
            .get(format!("{base}/ui/bootstrap"))
            .header("Host", "127.0.0.1:8787")
            .send()
            .await
            .expect("bootstrap");
        assert_eq!(bootstrap.status(), reqwest::StatusCode::OK);
        let cache = bootstrap
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(cache, "no-store");
        let nosniff = bootstrap
            .headers()
            .get(reqwest::header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(nosniff, "nosniff");
        let boot: serde_json::Value =
            serde_json::from_slice(&bootstrap.bytes().await.expect("bytes")).expect("json");
        assert_eq!(boot["token"], "secret-token");
        let list = client
            .get(format!("{base}/v1/investigations"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(list.status(), reqwest::StatusCode::OK);
        let content_type = list
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(content_type.contains("application/json"));
        let entities = client
            .get(format!("{base}/v1/investigations/API%20Case/entities"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("entities");
        assert_eq!(entities.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&entities.bytes().await.expect("bytes")).expect("json");
        assert!(!body["entities"].as_array().expect("entities").is_empty());
        let audit = client
            .get(format!("{base}/v1/investigations/API%20Case/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
    }

    async fn spawn_ui_router(store: Store, token: &str, allow_bootstrap_token: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let router = router_with_ui(store, token, addr.to_string(), None, allow_bootstrap_token);
        tokio::spawn(async move {
            axum::serve(listener, router).await.expect("serve");
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn ui_bootstrap_rejects_dns_rebinding_host() {
        let store = seeded_store();
        let base = spawn_ui_router(store, "secret-token", true).await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/ui/bootstrap"))
            .header("Host", "attacker.example:8787")
            .send()
            .await
            .expect("bootstrap");
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn ui_bootstrap_rejects_cross_site_fetch() {
        let store = seeded_store();
        let base = spawn_ui_router(store, "secret-token", true).await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/ui/bootstrap"))
            .header("Host", "127.0.0.1:8787")
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .expect("bootstrap");
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn ui_bootstrap_omits_token_when_disallowed() {
        let store = seeded_store();
        let base = spawn_ui_router(store, "secret-token", false).await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!("{base}/ui/bootstrap"))
            .header("Host", "127.0.0.1:8787")
            .header("Sec-Fetch-Site", "same-origin")
            .send()
            .await
            .expect("bootstrap");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let cache = response
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(cache, "no-store");
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert!(body["token"].is_null(), "token={:?}", body["token"]);
    }

    #[tokio::test]
    async fn export_and_report_respect_max_marking_and_auth() {
        use crate::model::Marking;

        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let data = store.load_investigation(id).expect("load");
        let domain_id = data
            .entities
            .iter()
            .find(|entity| entity.value == "example.com")
            .expect("domain")
            .id;
        store
            .set_entity_marking(domain_id, Marking::TlpRed)
            .expect("entity marking");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/export?max_marking=tlp-green"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/export?max_marking=secret"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad");
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let export = client
            .get(format!(
                "{base}/v1/investigations/{id}/export?max_marking=tlp-green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("export");
        assert_eq!(export.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&export.bytes().await.expect("bytes")).expect("json");
        assert!(body["redaction"].is_object());
        assert_eq!(body["redaction"]["max_marking"], "tlp:green");
        let entities = body["data"]["entities"].as_array().expect("entities");
        assert!(
            !entities
                .iter()
                .any(|entity| entity["value"] == "example.com")
        );
        assert!(
            entities
                .iter()
                .any(|entity| entity["value"] == "192.0.2.10")
        );
        let report = client
            .get(format!(
                "{base}/v1/investigations/{id}/report?max_marking=tlp-green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("report");
        assert_eq!(report.status(), reqwest::StatusCode::OK);
        let markdown = report.text().await.expect("text");
        assert!(markdown.contains("## Redaction Notice"));
        assert!(markdown.contains("TLP:GREEN"));
        assert!(!markdown.contains("example.com"));
        let stix = client
            .get(format!(
                "{base}/v1/investigations/{id}/export?format=stix&max_marking=tlp-green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("stix");
        assert_eq!(stix.status(), reqwest::StatusCode::OK);
        assert!(
            stix.headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains("stix+json"))
        );
        let stix_body = stix.text().await.expect("stix text");
        assert!(stix_body.contains("\"type\": \"bundle\""));
        assert!(!stix_body.contains("example.com"));
        let html = client
            .get(format!(
                "{base}/v1/investigations/{id}/export?format=html&max_marking=tlp-green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("html");
        assert_eq!(html.status(), reqwest::StatusCode::OK);
        let html_body = html.text().await.expect("html text");
        assert!(html_body.contains("Redaction notice"));
        assert!(!html_body.contains("example.com"));
        let bad_format = client
            .get(format!("{base}/v1/investigations/{id}/export?format=pdf"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad format");
        assert_eq!(bad_format.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn hypotheses_matrix_requires_auth_and_returns_ranked_rows() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let source_id = store
            .load_investigation(id)
            .expect("load")
            .sources
            .first()
            .expect("source")
            .id;
        let left = store
            .add_hypothesis(
                id,
                "Compromised registrar",
                "",
                Marking::Unmarked,
                Provenance::Analyst,
            )
            .expect("h1");
        let right = store
            .add_hypothesis(id, "Benign CDN", "", Marking::Unmarked, Provenance::Analyst)
            .expect("h2");
        store
            .link_hypothesis_evidence(
                id,
                crate::storage::LinkHypothesisEvidence {
                    hypothesis_id: left.id,
                    evidence_kind: crate::model::EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: crate::model::EvidenceStance::Refutes,
                    weight: crate::model::EvidenceWeight::High,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("link left");
        store
            .link_hypothesis_evidence(
                id,
                crate::storage::LinkHypothesisEvidence {
                    hypothesis_id: right.id,
                    evidence_kind: crate::model::EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: crate::model::EvidenceStance::Supports,
                    weight: crate::model::EvidenceWeight::Medium,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("link right");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses/matrix"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let response = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses/matrix"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: AchMatrix =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body.hypotheses.len(), 2);
        assert_eq!(body.hypotheses[0].hypothesis_id, right.id);
        assert_eq!(body.hypotheses[0].rank, 1);
        assert!(body.evidence.iter().any(|row| row.diagnostic));
        let list = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(list.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn hypotheses_reads_honor_max_marking_and_reject_invalid_ceiling() {
        let mut store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let source_id = store
            .load_investigation(id)
            .expect("load")
            .sources
            .first()
            .expect("source")
            .id;
        let clear = store
            .add_hypothesis(
                id,
                "Clear theory",
                "",
                Marking::TlpClear,
                Provenance::Analyst,
            )
            .expect("clear hypo");
        let red = store
            .add_hypothesis(id, "Red theory", "", Marking::TlpRed, Provenance::Analyst)
            .expect("red hypo");
        store
            .link_hypothesis_evidence(
                id,
                crate::storage::LinkHypothesisEvidence {
                    hypothesis_id: clear.id,
                    evidence_kind: crate::model::EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: crate::model::EvidenceStance::Supports,
                    weight: crate::model::EvidenceWeight::Medium,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("link clear");
        store
            .link_hypothesis_evidence(
                id,
                crate::storage::LinkHypothesisEvidence {
                    hypothesis_id: red.id,
                    evidence_kind: crate::model::EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: crate::model::EvidenceStance::Refutes,
                    weight: crate::model::EvidenceWeight::High,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("link red");
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let bad = client
            .get(format!(
                "{base}/v1/investigations/{id}/hypotheses/matrix?max_marking=tlp:purple"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let matrix = client
            .get(format!(
                "{base}/v1/investigations/{id}/hypotheses/matrix?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix");
        assert_eq!(matrix.status(), reqwest::StatusCode::OK);
        let body: AchMatrix =
            serde_json::from_slice(&matrix.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body.hypotheses.len(), 1);
        assert_eq!(body.hypotheses[0].hypothesis_id, clear.id);
        assert_eq!(body.hypotheses[0].rank, 1);
        let list = client
            .get(format!(
                "{base}/v1/investigations/{id}/hypotheses?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(list.status(), reqwest::StatusCode::OK);
        let listed: serde_json::Value =
            serde_json::from_slice(&list.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            listed["hypotheses"].as_array().expect("array").len(),
            1,
            "red hypothesis must be redacted under tlp:clear"
        );
        let evidence = client
            .get(format!(
                "{base}/v1/investigations/{id}/hypotheses/evidence?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("evidence");
        assert_eq!(evidence.status(), reqwest::StatusCode::OK);
        let evidence_body: serde_json::Value =
            serde_json::from_slice(&evidence.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            evidence_body["evidence"].as_array().expect("array").len(),
            1
        );
        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000000/hypotheses/matrix"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn hypothesis_write_routes_create_score_and_unlink() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let source_id = store
            .load_investigation(id)
            .expect("load")
            .sources
            .first()
            .expect("source")
            .id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let created = client
            .post(format!("{base}/v1/investigations/{id}/hypotheses"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Compromised registrar",
                    "statement": "Registrar account takeover"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("create");
        assert_eq!(created.status(), reqwest::StatusCode::CREATED);
        let hypothesis: Hypothesis =
            serde_json::from_slice(&created.bytes().await.expect("bytes")).expect("json");
        assert_eq!(hypothesis.title, "Compromised registrar");
        assert_eq!(hypothesis.status, HypothesisStatus::Open);
        let scored = client
            .put(format!(
                "{base}/v1/investigations/{id}/hypotheses/{}/evidence",
                hypothesis.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "evidence_kind": "source",
                    "evidence_id": source_id,
                    "stance": "supports",
                    "weight": "high"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("score");
        assert_eq!(scored.status(), reqwest::StatusCode::OK);
        let updated = client
            .put(format!(
                "{base}/v1/investigations/{id}/hypotheses/{}/evidence",
                hypothesis.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "evidence_kind": "source",
                    "evidence_id": source_id,
                    "stance": "refutes",
                    "weight": "medium"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("rescore");
        assert_eq!(updated.status(), reqwest::StatusCode::OK);
        let status = client
            .patch(format!(
                "{base}/v1/investigations/{id}/hypotheses/{}",
                hypothesis.id
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"status":"supported"}"#)
            .send()
            .await
            .expect("status");
        assert_eq!(status.status(), reqwest::StatusCode::OK);
        let evidence = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses/evidence"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("evidence");
        assert_eq!(evidence.status(), reqwest::StatusCode::OK);
        let evidence_body: serde_json::Value =
            serde_json::from_slice(&evidence.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            evidence_body["evidence"][0]["stance"],
            serde_json::json!("refutes")
        );
        let unlinked = client
            .delete(format!(
                "{base}/v1/investigations/{id}/hypotheses/{}/evidence?evidence_kind=source&evidence_id={source_id}",
                hypothesis.id
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("unlink");
        assert_eq!(unlinked.status(), reqwest::StatusCode::OK);
        let matrix = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses/matrix"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix");
        assert_eq!(matrix.status(), reqwest::StatusCode::OK);
        let body: AchMatrix =
            serde_json::from_slice(&matrix.bytes().await.expect("bytes")).expect("json");
        assert!(body.evidence.is_empty());
    }

    #[tokio::test]
    async fn propose_hypothesis_stays_pending_without_writeback() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "actions": [{
                "action": "PROPOSE_HYPOTHESIS",
                "title": "AI theory",
                "statement": "inferred only"
            }]
        });
        let response = client
            .post(format!("{base}/v1/investigations/{id}/actions"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .expect("propose");
        assert_eq!(response.status(), reqwest::StatusCode::ACCEPTED);
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["status"], "pending");
        assert_eq!(
            body["proposals"][0]["action"]["action"],
            "PROPOSE_HYPOTHESIS"
        );
        let proposals = client
            .get(format!("{base}/v1/investigations/{id}/proposals"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("proposals");
        assert_eq!(proposals.status(), reqwest::StatusCode::OK);
        let listed: Vec<Proposal> =
            serde_json::from_slice(&proposals.bytes().await.expect("bytes")).expect("json");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].action.name(), "PROPOSE_HYPOTHESIS");
        assert_eq!(listed[0].status, crate::model::ProposalStatus::Pending);
        let hypotheses = client
            .get(format!("{base}/v1/investigations/{id}/hypotheses"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hypotheses");
        let body: serde_json::Value =
            serde_json::from_slice(&hypotheses.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            body["hypotheses"].as_array().expect("array").len(),
            0,
            "AI proposal must not write hypotheses until accept"
        );
    }

    #[tokio::test]
    async fn corroboration_requires_auth_and_returns_report() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/corroboration"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let response = client
            .get(format!("{base}/v1/investigations/{id}/corroboration"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("corroboration");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: CorroborationReport =
            serde_json::from_slice(&response.bytes().await.expect("bytes")).expect("json");
        assert!(body.claims.len() >= body.corroborated as usize);
    }

    #[tokio::test]
    async fn oql_and_views_auth_validation_and_crud() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let missing = Uuid::new_v4();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/oql"))
            .header("content-type", "application/json")
            .body(r#"{"query":"kind = domain"}"#)
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let bad = client
            .post(format!("{base}/v1/investigations/{id}/oql"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"query":"kind = domian"}"#)
            .send()
            .await
            .expect("bad");
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
        let ok = client
            .post(format!("{base}/v1/investigations/{id}/oql"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"query":"kind = domain LIMIT 5"}"#)
            .send()
            .await
            .expect("oql");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let missing_case = client
            .post(format!("{base}/v1/investigations/{missing}/oql"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"query":"kind = domain"}"#)
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
        let save = client
            .post(format!("{base}/v1/investigations/{id}/views"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"name":"domains","query":"kind = domain","default_max_marking":"tlp:green"}"#)
            .send()
            .await
            .expect("save");
        assert_eq!(save.status(), reqwest::StatusCode::OK);
        let list = client
            .get(format!("{base}/v1/investigations/{id}/views"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(list.status(), reqwest::StatusCode::OK);
        let run = client
            .get(format!(
                "{base}/v1/investigations/{id}/views/domains/run?max_marking=tlp:amber"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("run");
        assert_eq!(run.status(), reqwest::StatusCode::OK);
        let missing_view = client
            .get(format!("{base}/v1/investigations/{id}/views/missing/run"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing view");
        assert_eq!(missing_view.status(), reqwest::StatusCode::NOT_FOUND);
        let delete = client
            .delete(format!("{base}/v1/investigations/{id}/views/domains"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("delete");
        assert_eq!(delete.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn views_studio_preview_patch_tlp_and_audit_chain() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Views Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::Unmarked)
            .expect("mark unmarked");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let clear = batch.entity(EntityKind::Domain, "clear.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "red.example", Some(key));
        batch.annotate(&clear, "marking", "tlp:clear");
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        store
            .save_view(
                investigation.id,
                "domains",
                "all domains",
                "kind = domain",
                None,
            )
            .expect("save");
        store
            .save_view(
                investigation.id,
                "secret-red",
                "withheld",
                "kind = domain",
                Some(Marking::TlpRed),
            )
            .expect("save red view");
        store
            .connection()
            .execute(
                "INSERT INTO saved_views (
                    id, investigation_id, name, description, query, default_max_marking,
                    created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6)",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    investigation.id.to_string(),
                    "broken",
                    "",
                    "kind = domian",
                    chrono::Utc::now().to_rfc3339(),
                ],
            )
            .expect("insert malformed");

        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/views/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let studio = client
            .get(format!(
                "{base}/v1/investigations/{id}/views/studio?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(studio.status(), reqwest::StatusCode::OK);
        let studio_bytes = studio.bytes().await.expect("bytes");
        let studio_text = String::from_utf8_lossy(&studio_bytes);
        assert!(!studio_text.contains("red.example"));
        assert!(!studio_text.contains("secret-red"));
        let studio_body: serde_json::Value = serde_json::from_slice(&studio_bytes).expect("json");
        assert_eq!(studio_body["passive_only"], true);
        assert_eq!(studio_body["zero_writeback"], true);
        assert_eq!(studio_body["tlp_enforced"], true);
        assert_eq!(studio_body["kpis"]["tlp_redacted_views"], 1);
        let names: Vec<String> = studio_body["views"]
            .as_array()
            .expect("views")
            .iter()
            .map(|row| row["name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert!(names.contains(&"broken".to_string()));
        assert!(names.contains(&"domains".to_string()));
        let broken = studio_body["views"]
            .as_array()
            .expect("views")
            .iter()
            .find(|row| row["name"] == "broken")
            .expect("broken");
        assert_eq!(broken["validation_status"], "error");
        let domains = studio_body["views"]
            .as_array()
            .expect("views")
            .iter()
            .find(|row| row["name"] == "domains")
            .expect("domains");
        assert_eq!(domains["match_count"], 1);

        let preview = client
            .post(format!(
                "{base}/v1/investigations/{id}/views/domains/preview?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_bytes = preview.bytes().await.expect("bytes");
        let preview_text = String::from_utf8_lossy(&preview_bytes);
        assert!(!preview_text.contains("red.example"));
        let preview_body: serde_json::Value = serde_json::from_slice(&preview_bytes).expect("json");
        assert_eq!(preview_body["match_count"], 1);
        assert_eq!(preview_body["zero_writeback"], true);

        let withheld = client
            .post(format!(
                "{base}/v1/investigations/{id}/views/secret-red/preview?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("withheld");
        assert_eq!(withheld.status(), reqwest::StatusCode::NOT_FOUND);

        let patch = client
            .patch(format!("{base}/v1/investigations/{id}/views/domains"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"description":"patched domains","query":"kind = domain LIMIT 10"}"#)
            .send()
            .await
            .expect("patch");
        assert_eq!(patch.status(), reqwest::StatusCode::OK);

        let listed = client
            .get(format!("{base}/v1/investigations/{id}/views"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(listed.status(), reqwest::StatusCode::OK);

        let delete = client
            .delete(format!("{base}/v1/investigations/{id}/views/domains"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("delete");
        assert_eq!(delete.status(), reqwest::StatusCode::OK);

        let audit = client
            .get(format!("{base}/v1/investigations/{id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let kinds: Vec<String> = audit_body["audit"]
            .as_array()
            .expect("audit")
            .iter()
            .filter_map(|entry| entry["kind"].as_str().map(ToString::to_string))
            .collect();
        assert!(kinds.iter().any(|kind| kind == "saved_view_created"));
        assert!(kinds.iter().any(|kind| kind == "saved_view_updated"));
        assert!(kinds.iter().any(|kind| kind == "saved_view_deleted"));
        let verify = client
            .get(format!("{base}/v1/investigations/{id}/audit/verify"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("verify");
        assert_eq!(verify.status(), reqwest::StatusCode::OK);
        let verify_body: serde_json::Value =
            serde_json::from_slice(&verify.bytes().await.expect("bytes")).expect("json");
        assert_eq!(verify_body["valid"], true);
        let _ = AuditKind::SavedViewUpdated;
        let _ = verify_audit_chain;
    }

    #[tokio::test]
    async fn schema_routes_auth_put_get_validate_conformance_and_delete() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/schema"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let empty = client
            .get(format!("{base}/v1/investigations/{id}/schema"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("get empty");
        assert_eq!(empty.status(), reqwest::StatusCode::OK);
        let empty_body: serde_json::Value =
            serde_json::from_slice(&empty.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_body["configured"], false);
        assert_eq!(empty_body["schema"]["mode"], "advisory");
        assert!(
            empty_body["schema"]["object_types"]
                .as_array()
                .expect("object_types")
                .is_empty()
        );
        let empty_conformance = client
            .get(format!("{base}/v1/investigations/{id}/schema/conformance"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("conformance empty");
        assert_eq!(empty_conformance.status(), reqwest::StatusCode::OK);
        let empty_report: serde_json::Value =
            serde_json::from_slice(&empty_conformance.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_report["conformance_pct"], 100.0);
        assert_eq!(empty_report["violation_count"], 0);
        let missing_validate = client
            .get(format!("{base}/v1/investigations/{id}/schema/validate"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("validate missing");
        assert_eq!(missing_validate.status(), reqwest::StatusCode::BAD_REQUEST);
        let bad_put = client
            .put(format!("{base}/v1/investigations/{id}/schema"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"object_types":[{"name":"","properties":[]}]}"#)
            .send()
            .await
            .expect("bad put");
        assert_eq!(bad_put.status(), reqwest::StatusCode::BAD_REQUEST);
        let put = client
            .put(format!("{base}/v1/investigations/{id}/schema"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{
                    "mode": "strict_links",
                    "object_types": [{
                        "name": "domain",
                        "properties": [{
                            "key": "registrar",
                            "value_type": "string",
                            "required": true,
                            "allow_multiple": false
                        }]
                    }],
                    "link_types": []
                }"#,
            )
            .send()
            .await
            .expect("put");
        assert_eq!(put.status(), reqwest::StatusCode::OK);
        let put_body: serde_json::Value =
            serde_json::from_slice(&put.bytes().await.expect("bytes")).expect("json");
        assert_eq!(put_body["configured"], true);
        assert_eq!(put_body["schema"]["mode"], "strict_links");
        assert!(
            put_body["conformance"]["violation_count"]
                .as_u64()
                .expect("violation_count")
                > 0
        );
        assert!(put_body["updated_at"].as_str().is_some());
        let get = client
            .get(format!("{base}/v1/investigations/{id}/schema"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("get");
        assert_eq!(get.status(), reqwest::StatusCode::OK);
        let get_body: serde_json::Value =
            serde_json::from_slice(&get.bytes().await.expect("bytes")).expect("json");
        assert_eq!(get_body["configured"], true);
        assert_eq!(get_body["schema"]["mode"], "strict_links");
        let validate = client
            .get(format!("{base}/v1/investigations/{id}/schema/validate"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("validate");
        assert_eq!(validate.status(), reqwest::StatusCode::OK);
        let report: serde_json::Value =
            serde_json::from_slice(&validate.bytes().await.expect("bytes")).expect("json");
        assert_eq!(report["conformant"], false);
        let conformance = client
            .get(format!("{base}/v1/investigations/{id}/schema/conformance"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("conformance");
        assert_eq!(conformance.status(), reqwest::StatusCode::OK);
        let studio: serde_json::Value =
            serde_json::from_slice(&conformance.bytes().await.expect("bytes")).expect("json");
        assert!(studio["violation_count"].as_u64().expect("violation_count") > 0);
        assert!(studio["total_checked"].as_u64().expect("total_checked") > 0);
        assert!(studio["conformance_pct"].as_f64().expect("pct") < 100.0);
        let violations = studio["violations"].as_array().expect("violations");
        assert!(!violations.is_empty());
        assert!(violations[0]["rule"].is_string());
        assert!(violations[0]["message"].is_string());
        assert!(violations[0]["short_ref"].is_string());
        let audit = client
            .get(format!("{base}/v1/investigations/{id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let entries = audit_body["audit"].as_array().expect("audit entries");
        assert!(
            entries
                .iter()
                .any(|entry| entry["kind"] == "ontology_schema_set"),
            "expected ontology_schema_set audit entry: {entries:?}"
        );
        let unknown = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-4000-8000-000000000000/schema"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("404");
        assert_eq!(unknown.status(), reqwest::StatusCode::NOT_FOUND);
        let delete = client
            .delete(format!("{base}/v1/investigations/{id}/schema"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("delete");
        assert_eq!(delete.status(), reqwest::StatusCode::OK);
        let delete_body: serde_json::Value =
            serde_json::from_slice(&delete.bytes().await.expect("bytes")).expect("json");
        assert_eq!(delete_body["cleared"], true);
    }

    #[tokio::test]
    async fn watch_routes_happy_path_invalid_oql_and_missing_ids() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let id = investigation.investigation.id;
        let missing_rule = uuid::Uuid::new_v4();
        let missing_alert = uuid::Uuid::new_v4();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/watches"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
        let invalid = client
            .post(format!("{base}/v1/investigations/{id}/watches"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{"name":"bad","severity":"medium","condition":{"type":"oql_match_count","query":"kind = domian","min_matches":1}}"#,
            )
            .send()
            .await
            .expect("invalid oql");
        assert_eq!(invalid.status(), reqwest::StatusCode::BAD_REQUEST);
        let created = client
            .post(format!("{base}/v1/investigations/{id}/watches"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{"name":"domains","severity":"medium","condition":{"type":"oql_match_count","query":"kind = domain","min_matches":1}}"#,
            )
            .send()
            .await
            .expect("create");
        assert_eq!(created.status(), reqwest::StatusCode::OK);
        let created_body: serde_json::Value =
            serde_json::from_slice(&created.bytes().await.expect("bytes")).expect("json");
        let rule_id = created_body["id"].as_str().expect("rule id").to_string();
        let listed = client
            .get(format!("{base}/v1/investigations/{id}/watches"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("list");
        assert_eq!(listed.status(), reqwest::StatusCode::OK);
        let listed_body: serde_json::Value =
            serde_json::from_slice(&listed.bytes().await.expect("bytes")).expect("json");
        assert_eq!(listed_body["watches"].as_array().expect("watches").len(), 1);
        let toggled = client
            .patch(format!("{base}/v1/investigations/{id}/watches/{rule_id}"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"enabled":false}"#)
            .send()
            .await
            .expect("toggle");
        assert_eq!(toggled.status(), reqwest::StatusCode::OK);
        let toggled_body: serde_json::Value =
            serde_json::from_slice(&toggled.bytes().await.expect("bytes")).expect("json");
        assert_eq!(toggled_body["enabled"], false);
        let retoggled = client
            .patch(format!("{base}/v1/investigations/{id}/watches/{rule_id}"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"enabled":true}"#)
            .send()
            .await
            .expect("retoggle");
        assert_eq!(retoggled.status(), reqwest::StatusCode::OK);
        let empty_patch = client
            .patch(format!("{base}/v1/investigations/{id}/watches/{rule_id}"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .expect("empty patch");
        assert_eq!(empty_patch.status(), reqwest::StatusCode::BAD_REQUEST);
        let evaluated = client
            .post(format!("{base}/v1/investigations/{id}/watches/evaluate"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .expect("evaluate");
        assert_eq!(evaluated.status(), reqwest::StatusCode::OK);
        let evaluated_body: serde_json::Value =
            serde_json::from_slice(&evaluated.bytes().await.expect("bytes")).expect("json");
        assert_eq!(evaluated_body["created_alerts"], 1);
        let reevaluated = client
            .post(format!("{base}/v1/investigations/{id}/watches/evaluate"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .expect("reevaluate");
        assert_eq!(reevaluated.status(), reqwest::StatusCode::OK);
        let reevaluated_body: serde_json::Value =
            serde_json::from_slice(&reevaluated.bytes().await.expect("bytes")).expect("json");
        assert_eq!(reevaluated_body["created_alerts"], 0);
        assert_eq!(reevaluated_body["deduped_alerts"], 1);
        let alerts = client
            .get(format!("{base}/v1/investigations/{id}/alerts?status=open"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("alerts");
        assert_eq!(alerts.status(), reqwest::StatusCode::OK);
        let alerts_body: serde_json::Value =
            serde_json::from_slice(&alerts.bytes().await.expect("bytes")).expect("json");
        let alert_id = alerts_body["alerts"][0]["id"]
            .as_str()
            .expect("alert id")
            .to_string();
        let triaged = client
            .post(format!(
                "{base}/v1/investigations/{id}/alerts/{alert_id}/triage"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"status":"acknowledged","note":"looking"}"#)
            .send()
            .await
            .expect("triage");
        assert_eq!(triaged.status(), reqwest::StatusCode::OK);
        let triaged_body: serde_json::Value =
            serde_json::from_slice(&triaged.bytes().await.expect("bytes")).expect("json");
        assert_eq!(triaged_body["status"], "acknowledged");
        assert_eq!(triaged_body["triage_note"], "looking");
        let resolved = client
            .post(format!(
                "{base}/v1/investigations/{id}/alerts/{alert_id}/triage"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"status":"resolved","note":"closed"}"#)
            .send()
            .await
            .expect("resolve");
        assert_eq!(resolved.status(), reqwest::StatusCode::OK);
        let audit = client
            .get(format!("{base}/v1/investigations/{id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let kinds: Vec<&str> = audit_body["audit"]
            .as_array()
            .expect("audit")
            .iter()
            .filter_map(|entry| entry["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"watch_rule_created"));
        assert!(kinds.contains(&"watch_rule_updated"));
        assert!(kinds.contains(&"alert_triggered"));
        assert!(kinds.contains(&"alert_triaged"));
        let missing_rule_resp = client
            .delete(format!(
                "{base}/v1/investigations/{id}/watches/{missing_rule}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing rule");
        assert_eq!(missing_rule_resp.status(), reqwest::StatusCode::NOT_FOUND);
        let missing_alert_resp = client
            .post(format!(
                "{base}/v1/investigations/{id}/alerts/{missing_alert}/triage"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"status":"dismissed"}"#)
            .send()
            .await
            .expect("missing alert");
        assert_eq!(missing_alert_resp.status(), reqwest::StatusCode::NOT_FOUND);
        let deleted = client
            .delete(format!("{base}/v1/investigations/{id}/watches/{rule_id}"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("delete");
        assert_eq!(deleted.status(), reqwest::StatusCode::OK);
    }

    fn pivot_seeded_store() -> Store {
        let mut store = Store::open_in_memory().expect("store");
        let case_a = store.create_investigation("Pivot A", "").expect("case a");
        let case_b = store.create_investigation("Pivot B", "").expect("case b");
        let mut batch_a = EvidenceBatch::new();
        let source_a = batch_a.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        batch_a.entity(EntityKind::Domain, "shared.example", Some(source_a));
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: case_a.id,
                    page_id: None,
                    job_id: None,
                },
                &batch_a,
            )
            .expect("apply a");
        let mut batch_b = EvidenceBatch::new();
        let source_b = batch_b.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        batch_b.entity(EntityKind::Domain, "shared.example", Some(source_b));
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: case_b.id,
                    page_id: None,
                    job_id: None,
                },
                &batch_b,
            )
            .expect("apply b");
        let entity_b = store
            .load_investigation(case_b.id)
            .expect("load b")
            .entities
            .into_iter()
            .find(|entity| entity.value == "shared.example")
            .expect("domain b");
        store
            .set_entity_marking(entity_b.id, Marking::TlpRed)
            .expect("mark red");
        store
    }

    #[tokio::test]
    async fn pivot_routes_auth_validation_and_redaction() {
        let store = pivot_seeded_store();
        let case_a = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .find(|summary| summary.investigation.name == "Pivot A")
            .expect("case a");
        let case_a_id = case_a.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/pivot/lookup?value=shared.example"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let empty_value = client
            .get(format!("{base}/v1/pivot/lookup?value="))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("empty");
        assert_eq!(empty_value.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_kind = client
            .get(format!(
                "{base}/v1/pivot/lookup?value=shared.example&kind=domian"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_marking = client
            .get(format!(
                "{base}/v1/pivot/lookup?value=shared.example&max_marking=secret"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_min_cases = client
            .get(format!("{base}/v1/pivot/overlaps?min_cases=1"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad min_cases");
        assert_eq!(bad_min_cases.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/pivot/overlaps?case_id=00000000-0000-0000-0000-000000000099"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);

        let lookup = client
            .get(format!(
                "{base}/v1/pivot/lookup?value=EXAMPLE.COM.&kind=domain&max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("lookup");
        // shared.example ≠ example.com — expect zero under green ceiling for shared-ioc path
        assert_eq!(lookup.status(), reqwest::StatusCode::OK);

        let redacted = client
            .get(format!(
                "{base}/v1/pivot/lookup?value=shared.example&kind=domain&max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted lookup");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&redacted.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["case_count"], 1);
        let json = body.to_string();
        assert!(!json.contains("Pivot B"));

        let overlaps = client
            .get(format!(
                "{base}/v1/pivot/overlaps?kind=domain&max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("overlaps");
        assert_eq!(overlaps.status(), reqwest::StatusCode::OK);
        let overlaps_body: serde_json::Value =
            serde_json::from_slice(&overlaps.bytes().await.expect("bytes")).expect("json");
        assert_eq!(overlaps_body["shared_keys"], 0);

        let scoped = client
            .get(format!(
                "{base}/v1/pivot/overlaps?case_id={case_a_id}&kind=domain"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("scoped");
        assert_eq!(scoped.status(), reqwest::StatusCode::OK);
        let scoped_body: serde_json::Value =
            serde_json::from_slice(&scoped.bytes().await.expect("bytes")).expect("json");
        // Without max_marking, shared.example appears in both cases.
        assert_eq!(scoped_body["shared_keys"], 1);

        let bad_matrix_min = client
            .get(format!("{base}/v1/pivot/matrix?min_cases=1"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad matrix min_cases");
        assert_eq!(bad_matrix_min.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_matrix_kind = client
            .get(format!("{base}/v1/pivot/matrix?kind=domian"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad matrix kind");
        assert_eq!(bad_matrix_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_matrix_ceiling = client
            .get(format!("{base}/v1/pivot/matrix?ceiling=secret"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad matrix ceiling");
        assert_eq!(
            bad_matrix_ceiling.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let matrix_green = client
            .get(format!(
                "{base}/v1/pivot/matrix?kind=domain&ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix green");
        assert_eq!(matrix_green.status(), reqwest::StatusCode::OK);
        let matrix_body: serde_json::Value =
            serde_json::from_slice(&matrix_green.bytes().await.expect("bytes")).expect("json");
        // Pivot B remains visible (case marking is clear); its RED entity is redacted, so
        // shared.example no longer bridges and pairs stay empty.
        assert_eq!(matrix_body["cases"].as_array().expect("cases").len(), 2);
        assert_eq!(matrix_body["bridges"].as_array().expect("bridges").len(), 0);
        assert_eq!(matrix_body["pairs"].as_array().expect("pairs").len(), 0);
        let matrix_json = matrix_body.to_string();
        assert!(matrix_json.contains("Pivot B"));
        assert!(!matrix_json.contains("shared.example"));

        let mut store_red_case = pivot_seeded_store();
        let red_case = store_red_case
            .list_investigations()
            .expect("list")
            .into_iter()
            .find(|summary| summary.investigation.name == "Pivot B")
            .expect("case b");
        store_red_case
            .set_marking(red_case.investigation.id, Marking::TlpRed)
            .expect("mark case red");
        let red_base = spawn_api(store_red_case, "secret-token").await;
        let matrix_case_redacted = client
            .get(format!(
                "{red_base}/v1/pivot/matrix?kind=domain&ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix case redacted");
        assert_eq!(matrix_case_redacted.status(), reqwest::StatusCode::OK);
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&matrix_case_redacted.bytes().await.expect("bytes"))
                .expect("json");
        assert_eq!(redacted_body["cases"].as_array().expect("cases").len(), 1);
        let redacted_json = redacted_body.to_string();
        assert!(!redacted_json.contains("Pivot B"));
        assert!(!redacted_json.contains(&red_case.investigation.id.to_string()));

        let matrix_open = client
            .get(format!("{base}/v1/pivot/matrix?kind=domain"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix open");
        assert_eq!(matrix_open.status(), reqwest::StatusCode::OK);
        let open_body: serde_json::Value =
            serde_json::from_slice(&matrix_open.bytes().await.expect("bytes")).expect("json");
        assert_eq!(open_body["bridges"].as_array().expect("bridges").len(), 1);
        assert_eq!(open_body["pairs"].as_array().expect("pairs").len(), 1);
        let again = client
            .get(format!("{base}/v1/pivot/matrix?kind=domain"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("matrix again");
        let again_body: serde_json::Value =
            serde_json::from_slice(&again.bytes().await.expect("bytes")).expect("json");
        assert_eq!(open_body, again_body);
    }

    fn snapshot_diff_seeded_store() -> (Store, Uuid, Uuid, Uuid) {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Diff Case", "").expect("case");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut first = EvidenceBatch::new();
        let mut source = NewSource::collected(SourceKind::Dns, "dns", "DNS run 1");
        source.content_hash = Some("hash-base".into());
        let base_key = first.add_source(source);
        let domain = first.entity(EntityKind::Domain, "example.com", Some(base_key));
        let old_host = first.entity(EntityKind::Hostname, "old.example.com", Some(base_key));
        first.relate(&domain, relation::ALIAS_OF, &old_host, Some(base_key));
        store.apply_batch(context, &first).expect("base apply");
        let mut second = EvidenceBatch::new();
        let mut source = NewSource::collected(SourceKind::Dns, "dns", "DNS run 2");
        source.content_hash = Some("hash-head".into());
        let head_key = second.add_source(source);
        let domain = second.entity(EntityKind::Domain, "example.com", Some(head_key));
        let new_host = second.entity(EntityKind::Hostname, "new.example.com", Some(head_key));
        second.relate(&domain, relation::ALIAS_OF, &new_host, Some(head_key));
        store.apply_batch(context, &second).expect("head apply");
        let data = store.load_investigation(investigation.id).expect("load");
        let mut dns_sources: Vec<_> = data
            .sources
            .iter()
            .filter(|source| source.collector.as_deref() == Some("dns"))
            .collect();
        dns_sources.sort_by_key(|source| source.retrieved_at);
        assert!(dns_sources.len() >= 2);
        let base_id = dns_sources[0].id;
        let head_id = dns_sources[dns_sources.len() - 1].id;
        (store, investigation.id, base_id, head_id)
    }

    #[tokio::test]
    async fn snapshot_diff_auth_validation_and_source_run() {
        let (store, id, base_id, head_id) = snapshot_diff_seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?base_source={base_id}&head_source={head_id}"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let mixed = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?from=2024-01-01T00:00:00Z&to=2024-06-01T00:00:00Z&base_source={base_id}&head_source={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("mixed");
        assert_eq!(mixed.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/diff?collector=dns&latest=true"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);

        let unknown_source = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?base_source=00000000-0000-0000-0000-000000000099&head_source={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("unknown source");
        assert_eq!(unknown_source.status(), reqwest::StatusCode::NOT_FOUND);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?base_source={base_id}&head_source={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&ok.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["mode"], "source_run");
        assert!(body["counts"]["appeared_entities"].as_u64().expect("count") >= 1);
        assert!(
            body["appeared_entities"]
                .as_array()
                .expect("array")
                .iter()
                .any(|item| item["normalized_value"] == "new.example.com")
        );

        let latest = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?collector=dns&latest=true"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("latest");
        assert_eq!(latest.status(), reqwest::StatusCode::OK);

        let window = client
            .get(format!(
                "{base}/v1/investigations/{id}/diff?from=2020-01-01T00:00:00Z&to=2099-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("window");
        assert_eq!(window.status(), reqwest::StatusCode::OK);
        let window_body: serde_json::Value =
            serde_json::from_slice(&window.bytes().await.expect("bytes")).expect("json");
        assert_eq!(window_body["mode"], "time_window");
    }

    #[tokio::test]
    async fn geo_endpoint_auth_empty_populated_and_not_found() {
        let empty_store = Store::open_in_memory().expect("store");
        let empty_case = empty_store
            .create_investigation("Empty Geo", "")
            .expect("case");
        let empty_id = empty_case.id;
        let empty_base = spawn_api(empty_store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{empty_base}/v1/investigations/{empty_id}/geo"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let empty = client
            .get(format!("{empty_base}/v1/investigations/{empty_id}/geo"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("empty");
        assert_eq!(empty.status(), reqwest::StatusCode::OK);
        let empty_body: serde_json::Value =
            serde_json::from_slice(&empty.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_body["points"].as_array().expect("points").len(), 0);
        assert_eq!(empty_body["arcs"].as_array().expect("arcs").len(), 0);
        assert_eq!(empty_body["geolocated_entities"], 0);
        assert!(empty_body["bounds"].is_null());

        let missing = client
            .get(format!(
                "{empty_base}/v1/investigations/00000000-0000-0000-0000-000000000099/geo"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Geo Case", "").expect("case");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let nyc = batch.entity(EntityKind::Ip, "192.0.2.10", Some(source));
        let london = batch.entity(EntityKind::Ip, "198.51.100.10", Some(source));
        batch.annotate(&nyc, "lat", "40.7128");
        batch.annotate(&nyc, "lon", "-74.0060");
        batch.annotate(&london, "coordinates", "51.5074, -0.1278");
        batch.relate(&nyc, relation::RESOLVES_TO, &london, Some(source));
        store.apply_batch(context, &batch).expect("apply");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let populated = client
            .get(format!("{base}/v1/investigations/{id}/geo"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("populated");
        assert_eq!(populated.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&populated.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["geolocated_entities"], 2);
        assert_eq!(body["geolocated_arcs"], 1);
        assert_eq!(body["points"].as_array().expect("points").len(), 2);
        assert_eq!(body["arcs"].as_array().expect("arcs").len(), 1);
        assert!(body["bounds"].is_object());
        let distance = body["arcs"][0]["distance_km"].as_f64().expect("distance");
        assert!(
            (distance - 5570.0).abs() < 30.0,
            "expected ~5570 km, got {distance}"
        );
    }

    #[tokio::test]
    async fn geo_studio_endpoint_redacts_clusters_and_rejects_bad_radius() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Geo Studio", "").expect("case");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let nyc = batch.entity(EntityKind::Ip, "192.0.2.10", Some(source));
        let nearby = batch.entity(EntityKind::Location, "NYC PoP", Some(source));
        let london = batch.entity(EntityKind::Ip, "192.0.2.20", Some(source));
        batch.annotate(&nyc, "lat", "40.7128");
        batch.annotate(&nyc, "lon", "-74.0060");
        batch.annotate(&nyc, "country", "US");
        batch.annotate(&nyc, "prefix", "192.0.2.0/24");
        batch.annotate(&nyc, "marking", "tlp:green");
        batch.annotate(&nearby, "lat", "40.7580");
        batch.annotate(&nearby, "lon", "-73.9855");
        batch.annotate(&nearby, "country", "US");
        batch.annotate(&london, "lat", "51.5074");
        batch.annotate(&london, "lon", "-0.1278");
        batch.annotate(&london, "country", "GB");
        batch.annotate(&london, "marking", "tlp:amber");
        batch.relate(&nyc, relation::RESOLVES_TO, &london, Some(source));
        store.apply_batch(context, &batch).expect("apply");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let populated = client
            .get(format!("{base}/v1/investigations/{id}/geo/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(populated.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&populated.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["radius_km"], 50.0);
        assert_eq!(body["mapped_entities"], 3);
        assert_eq!(body["clusters"].as_array().expect("clusters").len(), 1);
        assert_eq!(body["arcs"].as_array().expect("arcs").len(), 1);
        assert!(
            body["countries"]
                .as_array()
                .expect("countries")
                .iter()
                .any(|row| row["key"] == "US")
        );

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/geo/studio?max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted.bytes().await.expect("bytes")).expect("json");
        let labels: Vec<&str> = redacted_body["points"]
            .as_array()
            .expect("points")
            .iter()
            .filter_map(|point| point["label"].as_str())
            .collect();
        assert!(
            !labels.iter().any(|label| label.contains("192.0.2.20")),
            "amber IP leaked under tlp:green: {labels:?}"
        );
        assert_eq!(redacted_body["arcs"].as_array().expect("arcs").len(), 0);

        let bad_radius = client
            .get(format!(
                "{base}/v1/investigations/{id}/geo/studio?radius_km=0.5"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad radius");
        assert_eq!(bad_radius.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/geo/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn graph_workbench_redacts_overlays_and_honors_hops_and_as_of() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Graph Workbench", "")
            .expect("case");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let domain = batch.entity(EntityKind::Domain, "example.com", Some(source));
        let ip = batch.entity(EntityKind::Ip, "192.0.2.10", Some(source));
        let asn = batch.entity(EntityKind::Asn, "AS64500", Some(source));
        let secret = batch.entity(EntityKind::Email, "secret@example.com", Some(source));
        batch.annotate(&domain, "marking", "tlp:green");
        batch.annotate(&ip, "marking", "tlp:green");
        batch.annotate(&asn, "marking", "tlp:green");
        batch.annotate(&secret, "marking", "tlp:amber");
        batch.relate(&domain, relation::RESOLVES_TO, &ip, Some(source));
        batch.relate(&ip, relation::ANNOUNCED_BY, &asn, Some(source));
        batch.relate(&domain, "contact_for", &secret, Some(source));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let domain_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "example.com")
            .expect("domain")
            .id;
        let ip_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "192.0.2.10")
            .expect("ip")
            .id;
        let future = chrono::Utc
            .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
            .single()
            .expect("future");
        store
            .link_entities_with_validity(
                investigation.id,
                domain_id,
                "related_to",
                ip_id,
                Provenance::Analyst,
                Confidence::High,
                &[],
                Some(future),
                None,
            )
            .expect("future link");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/graph/workbench"))
            .send()
            .await
            .expect("unauth");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let populated = client
            .get(format!("{base}/v1/investigations/{id}/graph/workbench"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("workbench");
        assert_eq!(populated.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&populated.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["passive_only"], true);
        assert_eq!(body["zero_writeback"], true);
        assert!(body["nodes"].as_array().expect("nodes").len() >= 4);
        assert!(
            body["nodes"]
                .as_array()
                .expect("nodes")
                .iter()
                .all(
                    |node| node["community_id"].is_number() && node["centrality_score"].is_number()
                )
        );

        let clear_ceiling = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("clear ceiling");
        assert_eq!(clear_ceiling.status(), reqwest::StatusCode::OK);
        let clear_body: serde_json::Value =
            serde_json::from_slice(&clear_ceiling.bytes().await.expect("bytes")).expect("json");
        let clear_dump = serde_json::to_string(&clear_body).expect("serialize clear");
        assert!(
            !clear_dump.contains("secret@example.com"),
            "amber email leaked under tlp:clear"
        );
        assert!(
            !clear_dump.contains("example.com"),
            "green domain leaked under tlp:clear"
        );
        assert_eq!(
            clear_body["nodes"].as_array().expect("clear nodes").len(),
            0
        );

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?max_marking=tlp:green&path_from=E-1&path_to=E-2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted.bytes().await.expect("bytes")).expect("json");
        let leaked = serde_json::to_string(&redacted_body)
            .expect("serialize")
            .contains("secret@example.com");
        assert!(!leaked, "amber email leaked under tlp:green");
        assert!(
            redacted_body["redaction"]["entities"]
                .as_u64()
                .expect("redacted entities")
                >= 1
        );
        let node_values: Vec<&str> = redacted_body["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter_map(|node| node["value"].as_str())
            .collect();
        assert!(!node_values.iter().any(|value| value.contains("secret@")));
        for community in redacted_body["communities"]
            .as_array()
            .expect("communities")
        {
            for member in community["member_ids"].as_array().expect("members") {
                let member_id = member.as_str().expect("member id");
                assert!(
                    redacted_body["nodes"]
                        .as_array()
                        .expect("nodes")
                        .iter()
                        .any(|node| node["id"] == member_id)
                );
            }
        }

        let hops_one = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?seed=E-1&hops=1&max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hops1");
        assert_eq!(hops_one.status(), reqwest::StatusCode::OK);
        let hops_one_body: serde_json::Value =
            serde_json::from_slice(&hops_one.bytes().await.expect("bytes")).expect("json");
        let hops_two = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?seed=E-1&hops=2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hops2");
        let hops_two_body: serde_json::Value =
            serde_json::from_slice(&hops_two.bytes().await.expect("bytes")).expect("json");
        assert!(
            hops_one_body["node_count"].as_u64().expect("one")
                < hops_two_body["node_count"].as_u64().expect("two")
        );

        let bad_hops = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?seed=E-1&hops=4"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad hops");
        assert_eq!(bad_hops.status(), reqwest::StatusCode::BAD_REQUEST);

        let hops_without_seed = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?hops=2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hops without seed");
        assert_eq!(hops_without_seed.status(), reqwest::StatusCode::BAD_REQUEST);

        let as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/workbench?as_of=2024-06-01T00:00:00Z&axis=valid"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as_of");
        assert_eq!(as_of.status(), reqwest::StatusCode::OK);
        let as_of_body: serde_json::Value =
            serde_json::from_slice(&as_of.bytes().await.expect("bytes")).expect("json");
        let future_edge = as_of_body["edges"]
            .as_array()
            .expect("edges")
            .iter()
            .any(|edge| edge["kind"] == "related_to");
        assert!(
            !future_edge,
            "future valid_from edge leaked into as_of view"
        );

        let first = client
            .get(format!("{base}/v1/investigations/{id}/graph/workbench"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("first");
        let second = client
            .get(format!("{base}/v1/investigations/{id}/graph/workbench"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("second");
        let first_body: serde_json::Value =
            serde_json::from_slice(&first.bytes().await.expect("bytes")).expect("json");
        let second_body: serde_json::Value =
            serde_json::from_slice(&second.bytes().await.expect("bytes")).expect("json");
        assert_eq!(first_body["nodes"], second_body["nodes"]);
        assert_eq!(first_body["edges"], second_body["edges"]);

        let bridges = client
            .get(format!("{base}/v1/investigations/{id}/graph/bridges"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bridges");
        assert_eq!(bridges.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn list_snapshots_auth_empty_populated_and_filters() {
        let empty_store = Store::open_in_memory().expect("store");
        let empty_case = empty_store
            .create_investigation("Empty Snapshots", "")
            .expect("case");
        let empty_id = empty_case.id;
        let empty_base = spawn_api(empty_store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{empty_base}/v1/investigations/{empty_id}/snapshots"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let empty = client
            .get(format!(
                "{empty_base}/v1/investigations/{empty_id}/snapshots"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("empty");
        assert_eq!(empty.status(), reqwest::StatusCode::OK);
        let empty_body: serde_json::Value =
            serde_json::from_slice(&empty.bytes().await.expect("bytes")).expect("json");
        assert_eq!(empty_body["snapshots"].as_array().expect("array").len(), 0);

        let (store, id, base_id, head_id) = snapshot_diff_seeded_store();
        let base = spawn_api(store, "secret-token").await;

        let listed = client
            .get(format!("{base}/v1/investigations/{id}/snapshots"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("listed");
        assert_eq!(listed.status(), reqwest::StatusCode::OK);
        let listed_body: serde_json::Value =
            serde_json::from_slice(&listed.bytes().await.expect("bytes")).expect("json");
        let snapshots = listed_body["snapshots"].as_array().expect("array");
        assert!(snapshots.len() >= 2);
        assert!(
            snapshots
                .iter()
                .any(|item| item["id"] == base_id.to_string()
                    && item["collector"] == "dns"
                    && item["provenance"] == "collected"
                    && item["content_hash"].is_string())
        );
        assert!(
            snapshots
                .iter()
                .any(|item| item["id"] == head_id.to_string())
        );

        let filtered = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots?collector=dns"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("filtered");
        assert_eq!(filtered.status(), reqwest::StatusCode::OK);
        let filtered_body: serde_json::Value =
            serde_json::from_slice(&filtered.bytes().await.expect("bytes")).expect("json");
        let dns_only = filtered_body["snapshots"].as_array().expect("array");
        assert!(!dns_only.is_empty());
        assert!(dns_only.iter().all(|item| item["collector"] == "dns"));

        let none = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots?collector=http&target=no-such-target"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("none");
        assert_eq!(none.status(), reqwest::StatusCode::OK);
        let none_body: serde_json::Value =
            serde_json::from_slice(&none.bytes().await.expect("bytes")).expect("json");
        assert!(none_body["snapshots"].as_array().expect("array").is_empty());
    }

    #[tokio::test]
    async fn snapshots_diff_valid_cross_case_and_invalid_uuid() {
        let (store, id, base_id, head_id) = snapshot_diff_seeded_store();
        let other = store.create_investigation("Other Case", "").expect("other");
        let other_id = other.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from={base_id}&to={head_id}"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from={base_id}&to={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&ok.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["mode"], "source_run");
        assert_eq!(body["base_source_id"], base_id.to_string());
        assert_eq!(body["head_source_id"], head_id.to_string());
        assert!(body["counts"]["appeared_entities"].as_u64().expect("count") >= 1);
        assert!(
            body["appeared_entities"]
                .as_array()
                .expect("array")
                .iter()
                .any(|item| item["normalized_value"] == "new.example.com")
        );

        let cross = client
            .get(format!(
                "{base}/v1/investigations/{other_id}/snapshots/diff?from={base_id}&to={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("cross");
        assert_eq!(cross.status(), reqwest::StatusCode::NOT_FOUND);

        let bad_uuid = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from=not-a-uuid&to={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad uuid");
        assert_eq!(bad_uuid.status(), reqwest::StatusCode::BAD_REQUEST);

        let alias = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/delta?base_id={base_id}&head_id={head_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("delta alias");
        assert_eq!(alias.status(), reqwest::StatusCode::OK);
        let alias_body: serde_json::Value =
            serde_json::from_slice(&alias.bytes().await.expect("bytes")).expect("json");
        assert_eq!(alias_body["mode"], "source_run");
        assert_eq!(alias_body["base_source_id"], base_id.to_string());
        assert_eq!(alias_body["head_source_id"], head_id.to_string());
    }

    #[tokio::test]
    async fn snapshots_diff_applies_max_marking_ceiling() {
        let (store, id, base_id, head_id) = snapshot_diff_seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from={base_id}&to={head_id}&max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&redacted.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["max_marking"], "tlp:clear");
        let debug = format!("{body}");
        assert!(
            !debug.contains("tlp:red"),
            "above-ceiling markings must not leak: {debug}"
        );

        let again = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from={base_id}&to={head_id}&max_marking=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("again");
        assert_eq!(again.status(), reqwest::StatusCode::OK);
        let again_body: serde_json::Value =
            serde_json::from_slice(&again.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body, again_body, "snapshot delta must be deterministic");

        let bad_ceiling = client
            .get(format!(
                "{base}/v1/investigations/{id}/snapshots/diff?from={base_id}&to={head_id}&max_marking=not-a-marking"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad ceiling");
        assert_eq!(bad_ceiling.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn authoring_and_proposal_decide_are_explicit_audited_writes() {
        let store = seeded_store();
        let existing = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let existing_id = existing.investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations"))
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Authored Case",
                    "summary": "from API",
                    "marking": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let created = client
            .post(format!("{base}/v1/investigations"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Authored Case",
                    "summary": "from API",
                    "marking": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("create case");
        assert_eq!(created.status(), reqwest::StatusCode::CREATED);
        let created_body: serde_json::Value =
            serde_json::from_slice(&created.bytes().await.expect("bytes")).expect("json");
        let case_id = created_body["investigation"]["id"]
            .as_str()
            .expect("id")
            .to_string();
        assert_eq!(created_body["investigation"]["marking"], "tlp:green");

        let reject_col = client
            .post(format!("{base}/v1/investigations/{case_id}/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "kind": "domain",
                    "canonical_value": "evil.example",
                    "provenance": "collected"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("reject collected");
        assert_eq!(reject_col.status(), reqwest::StatusCode::BAD_REQUEST);

        let reject_ai = client
            .post(format!("{base}/v1/investigations/{case_id}/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "kind": "domain",
                    "canonical_value": "evil.example",
                    "provenance": "agent"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("reject agent");
        assert_eq!(reject_ai.status(), reqwest::StatusCode::BAD_REQUEST);

        let entity = client
            .post(format!("{base}/v1/investigations/{case_id}/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "kind": "domain",
                    "canonical_value": "authored.example",
                    "label": "Authored Domain",
                    "marking": "tlp:amber",
                    "provenance": "analyst"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("entity");
        assert_eq!(entity.status(), reqwest::StatusCode::CREATED);
        let entity_body: serde_json::Value =
            serde_json::from_slice(&entity.bytes().await.expect("bytes")).expect("json");
        let entity_id = entity_body["id"].as_str().expect("entity id").to_string();
        assert_eq!(entity_body["provenance"], "analyst");
        assert_eq!(entity_body["label"], "Authored Domain");

        let other = client
            .post(format!("{base}/v1/investigations/{case_id}/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "kind": "ip",
                    "canonical_value": "203.0.113.9",
                    "provenance": "external"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("other entity");
        assert_eq!(other.status(), reqwest::StatusCode::CREATED);
        let other_body: serde_json::Value =
            serde_json::from_slice(&other.bytes().await.expect("bytes")).expect("json");
        let other_id = other_body["id"].as_str().expect("other id").to_string();

        let relationship = client
            .post(format!("{base}/v1/investigations/{case_id}/relationships"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "from_id": entity_id,
                    "to_id": other_id,
                    "predicate": "resolves_to",
                    "confidence": "high",
                    "provenance": "analyst"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("relationship");
        assert_eq!(relationship.status(), reqwest::StatusCode::CREATED);
        let relationship_body: serde_json::Value =
            serde_json::from_slice(&relationship.bytes().await.expect("bytes")).expect("json");
        assert_eq!(relationship_body["kind"], "resolves_to");
        assert_eq!(relationship_body["provenance"], "analyst");

        let finding = client
            .post(format!("{base}/v1/investigations/{case_id}/findings"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Authored finding",
                    "body": "Analyst note body",
                    "provenance": "analyst",
                    "marking": "tlp:clear"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("finding");
        assert_eq!(finding.status(), reqwest::StatusCode::CREATED);
        let finding_body: serde_json::Value =
            serde_json::from_slice(&finding.bytes().await.expect("bytes")).expect("json");
        assert_eq!(finding_body["title"], "Authored finding");
        assert_eq!(finding_body["provenance"], "analyst");

        let proposed = client
            .post(format!("{base}/v1/investigations/{existing_id}/actions"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "actions": [{
                        "action": "ADD_FINDING",
                        "title": "AI draft",
                        "details": "should stay pending",
                        "confidence": "medium"
                    }]
                })
                .to_string(),
            )
            .send()
            .await
            .expect("propose");
        assert_eq!(proposed.status(), reqwest::StatusCode::ACCEPTED);
        let proposed_body: serde_json::Value =
            serde_json::from_slice(&proposed.bytes().await.expect("bytes")).expect("json");
        let proposal_id = proposed_body["proposals"][0]["id"]
            .as_str()
            .expect("proposal id")
            .to_string();
        assert_eq!(proposed_body["proposals"][0]["status"], "pending");

        let approve = client
            .post(format!(
                "{base}/v1/investigations/{existing_id}/proposals/{proposal_id}/approve"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("approve");
        assert_eq!(approve.status(), reqwest::StatusCode::OK);
        let approve_body: serde_json::Value =
            serde_json::from_slice(&approve.bytes().await.expect("bytes")).expect("json");
        assert_eq!(approve_body["status"], "accepted");

        let findings = client
            .get(format!("{base}/v1/investigations/{existing_id}/findings"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("findings");
        assert_eq!(findings.status(), reqwest::StatusCode::OK);
        let findings_body: serde_json::Value =
            serde_json::from_slice(&findings.bytes().await.expect("bytes")).expect("json");
        assert!(
            findings_body["findings"]
                .as_array()
                .expect("findings")
                .iter()
                .any(|item| item["title"] == "AI draft" && item["provenance"] == "agent"),
            "approved AI finding must apply with agent provenance: {findings_body}"
        );

        let reject_propose = client
            .post(format!("{base}/v1/investigations/{existing_id}/actions"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "actions": [{
                        "action": "ADD_NOTE",
                        "body": "reject me"
                    }]
                })
                .to_string(),
            )
            .send()
            .await
            .expect("propose reject");
        assert_eq!(reject_propose.status(), reqwest::StatusCode::ACCEPTED);
        let reject_propose_body: serde_json::Value =
            serde_json::from_slice(&reject_propose.bytes().await.expect("bytes")).expect("json");
        let reject_id = reject_propose_body["proposals"][0]["id"]
            .as_str()
            .expect("reject id")
            .to_string();
        let rejected = client
            .post(format!(
                "{base}/v1/investigations/{existing_id}/proposals/{reject_id}/reject"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("reject");
        assert_eq!(rejected.status(), reqwest::StatusCode::OK);
        let rejected_body: serde_json::Value =
            serde_json::from_slice(&rejected.bytes().await.expect("bytes")).expect("json");
        assert_eq!(rejected_body["status"], "rejected");

        let audit = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let kinds: Vec<&str> = audit_body["audit"]
            .as_array()
            .expect("audit")
            .iter()
            .filter_map(|entry| entry["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"investigation_created"));
        assert!(kinds.contains(&"entity_created"));
        assert!(kinds.contains(&"relationship_created"));
        assert!(kinds.contains(&"finding_created"));
    }

    #[tokio::test]
    async fn structured_ingest_preview_and_commit_are_audited() {
        let store = seeded_store();
        let investigation = store
            .list_investigations()
            .expect("list")
            .into_iter()
            .next()
            .expect("one");
        let case_id = investigation.investigation.id.to_string();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/preview"))
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "csv",
                    "source_label": "feed",
                    "payload": "kind,value\ndomain,new.example\n"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let missing = client
            .post(format!(
                "{base}/v1/investigations/missing-case/ingest/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "csv",
                    "source_label": "feed",
                    "payload": "kind,value\ndomain,new.example\n"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        let col_rejected = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/preview"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "json",
                    "source_label": "bad-col",
                    "provenance": "collected",
                    "payload": "{\"entities\":[{\"kind\":\"domain\",\"value\":\"x.example\"}]}"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("col");
        assert_eq!(col_rejected.status(), reqwest::StatusCode::BAD_REQUEST);
        let col_body: serde_json::Value =
            serde_json::from_slice(&col_rejected.bytes().await.expect("bytes")).expect("json");
        assert!(
            col_body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("collected"),
            "{col_body}"
        );

        let ai_rejected = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/commit"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "json",
                    "source_label": "bad-ai",
                    "provenance": "agent",
                    "payload": "{\"entities\":[{\"kind\":\"domain\",\"value\":\"y.example\"}]}"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("ai");
        assert_eq!(ai_rejected.status(), reqwest::StatusCode::BAD_REQUEST);

        let preview = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/preview"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "csv",
                    "source_label": "csv-feed",
                    "provenance": "external",
                    "default_marking": "tlp:green",
                    "payload": "kind,value,label\ndomain,Example.COM,Existing\ndomain,fresh.example,Fresh\nbogus,x,\n"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_body: serde_json::Value =
            serde_json::from_slice(&preview.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            preview_body["existing_entities"].as_array().unwrap().len(),
            1
        );
        assert_eq!(preview_body["new_entities"].as_array().unwrap().len(), 1);
        assert!(!preview_body["row_errors"].as_array().unwrap().is_empty());

        let refuse = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/commit"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "csv",
                    "source_label": "csv-feed",
                    "payload": "kind,value\ndomain,fresh.example\nbogus,x\n"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("refuse");
        assert_eq!(refuse.status(), reqwest::StatusCode::BAD_REQUEST);

        let stix_payload = r#"{
          "type":"bundle","id":"bundle--ingest","objects":[
            {"type":"domain-name","id":"domain-name--a","value":"stix.example"},
            {"type":"ipv4-addr","id":"ipv4-addr--a","value":"198.51.100.7"},
            {"type":"relationship","id":"relationship--a","relationship_type":"resolves-to",
             "source_ref":"domain-name--a","target_ref":"ipv4-addr--a"},
            {"type":"campaign","id":"campaign--a","name":"skip-me"}
          ]
        }"#;
        let commit = client
            .post(format!("{base}/v1/investigations/{case_id}/ingest/commit"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "stix",
                    "source_label": "stix-bundle",
                    "provenance": "ext",
                    "payload": stix_payload
                })
                .to_string(),
            )
            .send()
            .await
            .expect("commit");
        assert_eq!(commit.status(), reqwest::StatusCode::CREATED);
        let commit_body: serde_json::Value =
            serde_json::from_slice(&commit.bytes().await.expect("bytes")).expect("json");
        assert!(commit_body["created_entities"].as_u64().unwrap() >= 2);
        assert!(commit_body["created_relationships"].as_u64().unwrap() >= 1);
        assert!(commit_body["source_id"].as_str().is_some());
        assert!(!commit_body["entity_refs"].as_array().unwrap().is_empty());
        assert!(
            commit_body["skipped_warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item.as_str().unwrap_or_default().contains("campaign"))
        );

        let entities = client
            .get(format!("{base}/v1/investigations/{case_id}/entities"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("entities");
        let entities_body: serde_json::Value =
            serde_json::from_slice(&entities.bytes().await.expect("bytes")).expect("json");
        assert!(
            entities_body["entities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["value"] == "stix.example" && item["provenance"] == "external")
        );

        let audit = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        assert!(
            audit_body["audit"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["kind"] == "ingest_commit"),
            "expected ingest_commit audit: {audit_body}"
        );
    }

    #[tokio::test]
    async fn custody_release_studio_audit_preview_export_and_verify() {
        use crate::model::{
            SignOptions, generate_keypair, load_private_key, sign_target, verify_attestation_crypto,
        };
        use std::io::Write;

        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Custody Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let domain = batch.entity(EntityKind::Domain, "clear.example", Some(key));
        let ip = batch.entity(EntityKind::Ip, "203.0.113.9", Some(key));
        batch.relate(&domain, relation::RESOLVES_TO, &ip, Some(key));
        store.apply_batch(context, &batch).expect("apply");

        let case_id = investigation.id.to_string();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{case_id}/custody/audit"))
            .send()
            .await
            .expect("unauth");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let audit = client
            .get(format!(
                "{base}/v1/investigations/{case_id}/custody/audit?limit=50"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        assert_eq!(audit_body["valid"], true);
        assert!(audit_body["entry_count"].as_u64().unwrap() >= 1);
        assert_eq!(audit_body["genesis_hash"], "GENESIS");
        assert!(!audit_body["entries"].as_array().unwrap().is_empty());
        assert!(audit_body["head_hash"].as_str().unwrap().len() == 64);

        let preview = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/custody/release/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:green",
                    "format": "json"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_body: serde_json::Value =
            serde_json::from_slice(&preview.bytes().await.expect("bytes")).expect("json");
        assert_eq!(preview_body["case_exceeds_ceiling"], false);
        assert_eq!(preview_body["format"], "json");

        let clear_refuse = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/custody/release/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:clear",
                    "format": "json",
                    "reason": "should refuse green case"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("refuse");
        assert_eq!(clear_refuse.status(), reqwest::StatusCode::FORBIDDEN);

        let missing_reason = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/custody/release/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:green",
                    "format": "stix"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("missing reason");
        assert_eq!(missing_reason.status(), reqwest::StatusCode::BAD_REQUEST);

        let export = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/custody/release/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:green",
                    "format": "json",
                    "reason": "partner handoff"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export");
        assert_eq!(export.status(), reqwest::StatusCode::CREATED);
        let export_body: serde_json::Value =
            serde_json::from_slice(&export.bytes().await.expect("bytes")).expect("json");
        assert_eq!(export_body["format"], "json");
        assert!(export_body["payload_sha256"].as_str().unwrap().len() == 64);
        assert!(export_body["byte_length"].as_u64().unwrap() > 0);
        assert!(!export_body["payload"].as_str().unwrap().is_empty());
        assert!(!export_body["filename"].as_str().unwrap().is_empty());
        let expected_digest = hex::encode(Sha256::digest(
            export_body["payload"].as_str().unwrap().as_bytes(),
        ));
        assert_eq!(export_body["payload_sha256"], expected_digest);
        assert_eq!(
            export_body["kept"]["entities"].as_u64().unwrap()
                + export_body["redacted"]["entities"].as_u64().unwrap(),
            preview_body["kept"]["entities"].as_u64().unwrap()
                + preview_body["redacted"]["entities"].as_u64().unwrap()
        );

        let audit_after = client
            .get(format!("{base}/v1/investigations/{case_id}/custody/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit after");
        let audit_after_body: serde_json::Value =
            serde_json::from_slice(&audit_after.bytes().await.expect("bytes")).expect("json");
        assert!(
            audit_after_body["entries"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["action"] == "custody_release_export"),
            "expected custody_release_export: {audit_after_body}"
        );

        let directory = tempfile::tempdir().expect("tempdir");
        let key_path = directory.path().join("analyst.key");
        let (_, public) = generate_keypair(&key_path, "analyst", false).expect("keygen");
        let private = load_private_key(&key_path).expect("load private");
        let payload_path = directory.path().join("release.json");
        {
            let mut file = std::fs::File::create(&payload_path).expect("create");
            file.write_all(export_body["payload"].as_str().unwrap().as_bytes())
                .expect("write");
        }
        let attestation_path = directory.path().join("release-attestation.json");
        let attestation = sign_target(
            &payload_path,
            &private,
            SignOptions {
                signer_label: "analyst".into(),
                investigation_id: Some(investigation.id),
                max_marking: Some(Marking::TlpGreen),
                audit_chain_tip: audit_after_body["head_hash"].as_str().map(str::to_string),
                signed_at: None,
            },
            &attestation_path,
        )
        .expect("sign");
        let crypto = verify_attestation_crypto(&attestation, &public);
        assert!(crypto.valid, "{:?}", crypto.issues);

        let verify_ok = client
            .post(format!("{base}/v1/custody/verify"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "attestation": attestation,
                    "public_key": public.public_key_hex
                })
                .to_string(),
            )
            .send()
            .await
            .expect("verify ok");
        assert_eq!(verify_ok.status(), reqwest::StatusCode::OK);
        let verify_body: serde_json::Value =
            serde_json::from_slice(&verify_ok.bytes().await.expect("bytes")).expect("json");
        assert_eq!(verify_body["valid"], true);
        assert_eq!(verify_body["key_fingerprint"], public.key_fingerprint);

        let mut tampered = attestation.clone();
        tampered.signature_hex = "00".repeat(64);
        let verify_bad = client
            .post(format!("{base}/v1/custody/verify"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "attestation": tampered,
                    "public_key": public.public_key_hex
                })
                .to_string(),
            )
            .send()
            .await
            .expect("verify bad");
        assert_eq!(verify_bad.status(), reqwest::StatusCode::OK);
        let verify_bad_body: serde_json::Value =
            serde_json::from_slice(&verify_bad.bytes().await.expect("bytes")).expect("json");
        assert_eq!(verify_bad_body["valid"], false);
        assert!(!verify_bad_body["reason"].as_str().unwrap().is_empty());

        let private_refused = client
            .post(format!("{base}/v1/custody/verify"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "payload": "hello",
                    "signature_hex": "aa",
                    "public_key": public.public_key_hex,
                    "secret_key_hex": private.secret_key_hex
                })
                .to_string(),
            )
            .send()
            .await
            .expect("private refused");
        assert_eq!(private_refused.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn dossier_briefing_studio_preview_export_ceiling_and_xss() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Briefing Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let domain = batch.entity(EntityKind::Domain, "clear.example", Some(key));
        let ip = batch.entity(EntityKind::Ip, "203.0.113.44", Some(key));
        batch.relate(&domain, relation::RESOLVES_TO, &ip, Some(key));
        // Plant a red-marked entity so ceiling redaction is observable.
        let red = batch.entity(EntityKind::Domain, "red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");

        let case_id = investigation.id.to_string();
        let app = router(store, "secret-token");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/dossier/preview"
            ))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let bad_section = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/dossier/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "sections": ["not_a_section"]
                })
                .to_string(),
            )
            .send()
            .await
            .expect("bad section");
        assert_eq!(bad_section.status(), reqwest::StatusCode::BAD_REQUEST);

        let preview = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/dossier/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:green",
                    "title": "Green Brief",
                    "sections": [
                        "executive_summary",
                        "key_entities",
                        "custody_attestation"
                    ]
                })
                .to_string(),
            )
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_body: serde_json::Value =
            serde_json::from_slice(&preview.bytes().await.expect("bytes")).expect("json");
        assert_eq!(preview_body["title"], "Green Brief");
        assert_eq!(preview_body["ceiling"], "tlp:green");
        assert!(
            preview_body["redacted_entity_count"].as_u64().unwrap_or(0) >= 1,
            "{preview_body}"
        );
        assert!(preview_body["executive_summary"].is_object());
        assert!(preview_body["key_entities"].is_array());
        assert!(
            preview_body["custody_attestation"]["chain_valid"]
                .as_bool()
                .unwrap_or(false)
        );

        let mut red_store = Store::open_in_memory().expect("red store");
        let red_case = red_store
            .create_investigation("Red Briefing", "")
            .expect("red case");
        red_store
            .set_marking(red_case.id, Marking::TlpRed)
            .expect("mark red");
        let red_id = red_case.id.to_string();
        let red_app = router(red_store, "secret-token");
        let red_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind red");
        let red_addr = red_listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(red_listener, red_app).await.expect("serve");
        });
        let red_base = format!("http://{red_addr}");
        let forbidden = client
            .post(format!(
                "{red_base}/v1/investigations/{red_id}/dossier/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "ceiling": "tlp:clear"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("forbidden preview");
        assert_eq!(forbidden.status(), reqwest::StatusCode::FORBIDDEN);

        let missing_reason = client
            .post(format!("{base}/v1/investigations/{case_id}/dossier/export"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "markdown",
                    "ceiling": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("missing reason");
        assert_eq!(missing_reason.status(), reqwest::StatusCode::BAD_REQUEST);

        let export_md = client
            .post(format!("{base}/v1/investigations/{case_id}/dossier/export"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "markdown",
                    "ceiling": "tlp:green",
                    "title": "Green Brief",
                    "reason": "executive handoff"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export md");
        assert_eq!(export_md.status(), reqwest::StatusCode::CREATED);
        let export_md_body: serde_json::Value =
            serde_json::from_slice(&export_md.bytes().await.expect("bytes")).expect("json");
        assert_eq!(export_md_body["format"], "markdown");
        assert_eq!(
            export_md_body["payload_sha256"]
                .as_str()
                .unwrap_or_default()
                .len(),
            64
        );
        assert!(
            export_md_body["payload"]
                .as_str()
                .unwrap_or_default()
                .contains("Green Brief"),
            "{export_md_body}"
        );

        let export_html = client
            .post(format!("{base}/v1/investigations/{case_id}/dossier/export"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "html",
                    "ceiling": "tlp:green",
                    "title": "<img src=x onerror=alert(1)>",
                    "reason": "xss escape check"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export html");
        assert_eq!(export_html.status(), reqwest::StatusCode::CREATED);
        let export_html_body: serde_json::Value =
            serde_json::from_slice(&export_html.bytes().await.expect("bytes")).expect("json");
        let html = export_html_body["payload"].as_str().unwrap_or_default();
        assert!(
            html.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{html}"
        );
        assert!(!html.contains("<img src=x"), "{html}");
        assert!(
            !html.contains("<script")
                && !html.contains("<link")
                && !html.contains("src=\"http")
                && !html.contains("href=\"http")
                && !html.contains("url(http"),
            "{html}"
        );

        let audit = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        assert_eq!(audit.status(), reqwest::StatusCode::OK);
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        assert!(
            audit_body["audit"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["kind"] == "dossier_export"),
            "expected dossier_export audit: {audit_body}"
        );
    }

    #[tokio::test]
    async fn notebook_preview_export_redacts_citations_and_audits_digest() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Notebook Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let _domain = batch.entity(EntityKind::Domain, "clear.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let clear_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "clear.example")
            .expect("clear")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        store
            .create_finding(NewFinding {
                investigation_id: investigation.id,
                page_id: None,
                title: "Collected DNS observation".into(),
                details: "seen".into(),
                confidence: Confidence::High,
                provenance: Provenance::Collected,
                source_ids: Vec::new(),
            })
            .expect("finding");
        let audit_before = store
            .load_investigation(investigation.id)
            .expect("audit before")
            .audit
            .len();

        let case_id = investigation.id.to_string();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let known_without_as_of = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Notes",
                    "known_at": "2024-01-01T00:00:00Z"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let oversized = "x".repeat(crate::model::MAX_NOTEBOOK_PAYLOAD_BYTES + 8);
        let too_big = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Notes",
                    "executive_summary": oversized
                })
                .to_string(),
            )
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);

        let preview = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/preview"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Working notes",
                    "author": "Analyst",
                    "executive_summary": format!(
                        "Visible [[entity:{clear_id}]] hidden [[entity:{red_id}]] missing [[entity:{}]]",
                        uuid::Uuid::from_u128(99)
                    ),
                    "sections": [{
                        "id": "s1",
                        "heading": "<script>heading</script>",
                        "body": format!("Cite [[entity:{clear_id}]]")
                    }],
                    "max_marking": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_bytes = preview.bytes().await.expect("preview bytes");
        let preview_text = String::from_utf8_lossy(&preview_bytes);
        assert!(
            !preview_text.contains("secret-red.example"),
            "{preview_text}"
        );
        let preview_body: serde_json::Value =
            serde_json::from_slice(&preview_bytes).expect("preview json");
        assert_eq!(preview_body["citation_summary"]["resolved_count"], 1);
        assert_eq!(preview_body["citation_summary"]["redacted_count"], 1);
        assert_eq!(preview_body["citation_summary"]["unresolved_count"], 1);
        assert!(
            preview_body["rendered_summary"]
                .as_str()
                .unwrap_or_default()
                .contains("[REDACTED: exceeds tlp:green ceiling]")
        );
        assert_eq!(
            preview_body["sha256_preview"]
                .as_str()
                .unwrap_or_default()
                .len(),
            64
        );

        let audit_after_preview = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit preview");
        let audit_preview_body: serde_json::Value =
            serde_json::from_slice(&audit_after_preview.bytes().await.expect("bytes"))
                .expect("json");
        assert_eq!(
            audit_preview_body["audit"]
                .as_array()
                .map(|rows| rows.len()),
            Some(audit_before)
        );

        let export_html = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "<img src=x onerror=alert(1)>",
                    "executive_summary": format!("Visible [[entity:{clear_id}]]"),
                    "sections": [{
                        "id": "s1",
                        "heading": "<script>heading</script>",
                        "body": "Body with <script>alert(2)</script>"
                    }],
                    "max_marking": "tlp:green",
                    "format": "html"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export html");
        assert_eq!(export_html.status(), reqwest::StatusCode::CREATED);
        let export_html_body: serde_json::Value =
            serde_json::from_slice(&export_html.bytes().await.expect("bytes")).expect("json");
        let html = export_html_body["content"].as_str().unwrap_or_default();
        assert!(
            html.contains("&lt;script&gt;heading&lt;/script&gt;"),
            "{html}"
        );
        assert!(
            html.contains("&lt;script&gt;alert(2)&lt;/script&gt;"),
            "{html}"
        );
        assert!(!html.contains("<script>"), "{html}");
        assert_eq!(
            export_html_body["sha256"]
                .as_str()
                .unwrap_or_default()
                .len(),
            64
        );

        let export_md = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Working notes",
                    "executive_summary": format!("Visible [[entity:{clear_id}]]"),
                    "sections": [],
                    "max_marking": "tlp:green",
                    "format": "markdown"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export md");
        assert_eq!(export_md.status(), reqwest::StatusCode::CREATED);
        let first_md: serde_json::Value =
            serde_json::from_slice(&export_md.bytes().await.expect("bytes")).expect("json");
        let export_md_again = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/notebook/export"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "title": "Working notes",
                    "executive_summary": format!("Visible [[entity:{clear_id}]]"),
                    "sections": [],
                    "max_marking": "tlp:green",
                    "format": "markdown"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("export md again");
        let second_md: serde_json::Value =
            serde_json::from_slice(&export_md_again.bytes().await.expect("bytes")).expect("json");
        assert_eq!(first_md["sha256"], second_md["sha256"]);
        assert_eq!(first_md["content"], second_md["content"]);

        let audit = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        let notebook_rows: Vec<_> = audit_body["audit"]
            .as_array()
            .expect("audit rows")
            .iter()
            .filter(|entry| entry["kind"] == "notebook_export")
            .collect();
        assert!(
            notebook_rows.len() >= 3,
            "expected notebook_export audit: {audit_body}"
        );
        for row in notebook_rows {
            let details = row["details"].to_string();
            assert!(!details.contains("Working notes"), "{details}");
            assert!(!details.contains("<script>"), "{details}");
        }

        let verify = client
            .get(format!("{base}/v1/investigations/{case_id}/audit/verify"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("verify");
        let verify_body: serde_json::Value =
            serde_json::from_slice(&verify.bytes().await.expect("bytes")).expect("json");
        assert_eq!(verify_body["valid"], true);
    }

    #[tokio::test]
    async fn collector_studio_lists_passive_builtins_and_refuses_active_manifests() {
        let store = seeded_store();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let studio = client
            .get(format!("{base}/v1/collectors/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(studio.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&studio.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["safety"]["passive_only"], true);
        assert_eq!(body["safety"]["active_tools_refused"], true);
        assert_eq!(body["safety"]["no_shell_execution"], true);
        assert_eq!(body["safety"]["zero_writeback"], true);
        assert_eq!(body["safety"]["provenance_enforced"], "collected");
        assert_eq!(body["kpis"]["builtin_passive_collector_count"], 11);
        let collectors = body["collectors"].as_array().expect("collectors");
        assert!(
            collectors
                .iter()
                .all(|row| row["mode"] == "passive" && row["admitted"] == true)
        );
        let ids: Vec<&str> = collectors
            .iter()
            .map(|row| row["id"].as_str().expect("id"))
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_by_key(|id| *id);
        assert_eq!(ids, sorted);

        let passive = client
            .post(format!("{base}/v1/collectors/validate-manifest"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "toml",
                    "manifest_text": "id = \"hello-batch\"\nprogram = \"python3\"\nargs = [\"--target\", \"{target}\", \"--kind\", \"{kind}\"]\naccepts = [\"domain\"]\nactivity = \"passive\"\n"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("validate passive");
        assert_eq!(passive.status(), reqwest::StatusCode::OK);
        let passive_body: serde_json::Value =
            serde_json::from_slice(&passive.bytes().await.expect("bytes")).expect("json");
        assert_eq!(passive_body["admitted"], true);
        assert_eq!(passive_body["zero_execution"], true);
        assert_eq!(passive_body["zero_writeback"], true);
        assert_eq!(passive_body["warnings"].as_array().map(Vec::len), Some(0));

        let active = client
            .post(format!("{base}/v1/collectors/validate-manifest"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "json",
                    "manifest_text": "{\"id\":\"probe\",\"program\":\"probe\",\"args\":[\"{target}\"],\"accepts\":[\"domain\"],\"activity\":\"active\"}"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("validate active");
        assert_eq!(active.status(), reqwest::StatusCode::OK);
        let active_body: serde_json::Value =
            serde_json::from_slice(&active.bytes().await.expect("bytes")).expect("json");
        assert_eq!(active_body["admitted"], false);
        assert_eq!(active_body["passive_compliant"], false);
        assert!(
            active_body["refusal_reasons"]
                .as_array()
                .expect("reasons")
                .iter()
                .any(|reason| reason
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains("active"))
        );

        let oversized = "x".repeat(crate::model::MAX_SIDECAR_MANIFEST_BYTES + 1);
        let capped = client
            .post(format!("{base}/v1/collectors/validate-manifest"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "format": "toml",
                    "manifest_text": oversized
                })
                .to_string(),
            )
            .send()
            .await
            .expect("cap");
        assert_eq!(capped.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn collector_studio_redacts_above_ceiling_snapshot_details() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Collector Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::Unmarked)
            .expect("mark");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut clear_batch = EvidenceBatch::new();
        let mut clear = NewSource::collected(SourceKind::Dns, "dns", "DNS clear");
        clear.fields.push("marking", "tlp:clear");
        clear_batch.add_source(clear);
        store.apply_batch(context, &clear_batch).expect("clear");
        let mut amber_batch = EvidenceBatch::new();
        let mut amber = NewSource::collected(SourceKind::Dns, "dns", "DNS amber secret-target");
        amber.fields.push("marking", "tlp:amber");
        amber.content = "secret-amber.example".into();
        amber_batch.add_source(amber);
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: investigation.id,
                    page_id: None,
                    job_id: None,
                },
                &amber_batch,
            )
            .expect("amber");

        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let response = client
            .get(format!(
                "{base}/v1/collectors/studio?investigation_id={}&max_marking=tlp:green",
                investigation.id
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let bytes = response.bytes().await.expect("bytes");
        let text = String::from_utf8(bytes.to_vec()).expect("utf8");
        assert!(!text.contains("secret-amber.example"), "{text}");
        assert!(!text.contains("secret-target"), "{text}");
        let body: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(body["kpis"]["case_snapshot_count"], 1);
        let dns = body["collectors"]
            .as_array()
            .expect("collectors")
            .iter()
            .find(|row| row["id"] == "dns")
            .expect("dns");
        assert_eq!(dns["snapshot_count"], 1);
    }

    #[tokio::test]
    async fn workbench_layouts_are_deterministic_and_tlp_redacted() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Workbench Layouts", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::Unmarked)
            .expect("mark unmarked");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let clear = batch.entity(EntityKind::Domain, "clear.example", Some(source));
        let secret = batch.entity(EntityKind::Domain, "secret-red.example", Some(source));
        batch.annotate(&clear, "marking", "tlp:clear");
        batch.annotate(&clear, "lat", "40.7");
        batch.annotate(&clear, "lon", "-74.0");
        batch.annotate(&secret, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        store
            .add_hypothesis(
                investigation.id,
                "clear hypothesis",
                "",
                Marking::TlpClear,
                Provenance::Analyst,
            )
            .expect("clear hypothesis");
        store
            .add_hypothesis(
                investigation.id,
                "classified-red-hypothesis",
                "",
                Marking::TlpRed,
                Provenance::Analyst,
            )
            .expect("red hypothesis");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let open = client
            .get(format!("{base}/v1/investigations/{id}/workbench/layouts"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("layouts");
        assert_eq!(open.status(), reqwest::StatusCode::OK);
        let open_body: serde_json::Value =
            serde_json::from_slice(&open.bytes().await.expect("bytes")).expect("json");
        let preset_ids: Vec<&str> = open_body["presets"]
            .as_array()
            .expect("presets")
            .iter()
            .map(|preset| preset["id"].as_str().expect("id"))
            .collect();
        assert_eq!(
            preset_ids,
            vec![
                "graph-explorer",
                "graph-timeline",
                "geo-pol",
                "oql-graph",
                "ach-evidence",
                "triage-proposals",
                "resolution-merges",
            ]
        );
        assert_eq!(open_body["case_signals"]["entities"], 2);
        assert_eq!(open_body["passive_only"], true);

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/workbench/layouts?max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted layouts");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_bytes = redacted.bytes().await.expect("bytes");
        let encoded = String::from_utf8_lossy(&redacted_bytes);
        assert!(!encoded.contains("secret-red.example"));
        assert!(!encoded.contains("classified-red-hypothesis"));
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted_bytes).expect("json");
        assert_eq!(redacted_body["case_signals"]["entities"], 1);
        assert_eq!(redacted_body["case_signals"]["geo_entities"], 1);
        assert_eq!(redacted_body["case_signals"]["hypotheses"], 1);
        for preset in redacted_body["presets"].as_array().expect("presets") {
            let reason = preset["reason"].as_str().expect("reason");
            assert!(!reason.contains("secret"));
            assert!(!reason.contains("classified"));
        }

        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/workbench/layouts"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        let bad_marking = client
            .get(format!(
                "{base}/v1/investigations/{id}/workbench/layouts?max_marking=not-a-marking"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);

        let known_without_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/workbench/layouts?known_at=2024-06-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let as_of_past = client
            .get(format!(
                "{base}/v1/investigations/{id}/workbench/layouts?as_of=2000-01-01T00:00:00Z&known_at=2000-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("as_of layouts");
        assert_eq!(as_of_past.status(), reqwest::StatusCode::OK);
        let as_of_body: serde_json::Value =
            serde_json::from_slice(&as_of_past.bytes().await.expect("bytes")).expect("json");
        assert_eq!(as_of_body["case_signals"]["entities"], 0);
        assert_eq!(as_of_body["case_signals"]["hypotheses"], 0);
    }

    #[tokio::test]
    async fn lineage_studio_redacts_hidden_records_and_404s_hidden_focus() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Lineage Studio", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpAmber)
            .expect("mark amber");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let dns = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let rdap = batch.add_source(NewSource::collected(SourceKind::Rdap, "rdap", "RDAP"));
        let clear = batch.entity(EntityKind::Domain, "clear.example", Some(dns));
        batch.entity(EntityKind::Domain, "pair.example", Some(dns));
        let pair = batch.entity(EntityKind::Ip, "192.0.2.10", Some(rdap));
        batch.relate(&clear, relation::RESOLVES_TO, &pair, Some(dns));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(dns));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let clear_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "clear.example")
            .expect("clear")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/lineage/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let known_without_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/lineage/studio?known_at=2024-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let open = client
            .get(format!("{base}/v1/investigations/{id}/lineage/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(open.status(), reqwest::StatusCode::OK);
        let open_body: serde_json::Value =
            serde_json::from_slice(&open.bytes().await.expect("bytes")).expect("json");
        assert_eq!(open_body["passive_only"], true);
        assert_eq!(open_body["zero_writeback"], true);
        assert_eq!(open_body["tlp_enforced"], true);
        assert_eq!(
            open_body["admiralty_matrix"]
                .as_array()
                .expect("matrix")
                .len(),
            36
        );
        assert!(
            open_body["dag"]["nodes"]
                .as_array()
                .expect("nodes")
                .iter()
                .any(|node| node["id"].as_str().unwrap_or_default().starts_with("src:"))
        );

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/lineage/studio?max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_bytes = redacted.bytes().await.expect("bytes");
        let redacted_text = String::from_utf8_lossy(&redacted_bytes);
        assert!(!redacted_text.contains("secret-red.example"));
        assert!(!redacted_text.contains(&red_id.to_string()));
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted_bytes).expect("json");
        assert_eq!(redacted_body["case_name"], "[redacted]");

        let hidden_focus = client
            .get(format!(
                "{base}/v1/investigations/{id}/lineage/studio?entity_id={red_id}&max_marking=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden focus");
        assert_eq!(hidden_focus.status(), reqwest::StatusCode::NOT_FOUND);

        let focused = client
            .get(format!(
                "{base}/v1/investigations/{id}/lineage/studio?entity_id={clear_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("focus");
        assert_eq!(focused.status(), reqwest::StatusCode::OK);
        let focused_body: serde_json::Value =
            serde_json::from_slice(&focused.bytes().await.expect("bytes")).expect("json");
        assert_eq!(focused_body["focus_entity_id"], clear_id.to_string());

        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/lineage/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn query_builder_run_redacts_parses_oql_and_caps_payload() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Query Builder", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpAmber)
            .expect("mark amber");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let clear = batch.entity(EntityKind::Domain, "clear.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret.example", Some(key));
        batch.annotate(&clear, "marking", "tlp:clear");
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");

        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("content-type", "application/json")
            .body(r#"{"target":"entities"}"#)
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"target":"entities","kinds":["domain"],"value_contains":"ex\"ample"}"#)
            .send()
            .await
            .expect("run");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_body: serde_json::Value =
            serde_json::from_slice(&ok.bytes().await.expect("bytes")).expect("json");
        let compiled = ok_body["compiled_oql"].as_str().expect("compiled");
        crate::oql::parse(compiled).expect("compiled oql parses");
        assert!(compiled.contains("\\\""));

        let redacted = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"target":"entities","max_marking":"tlp:green"}"#)
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_bytes = redacted.bytes().await.expect("bytes");
        let redacted_text = String::from_utf8_lossy(&redacted_bytes);
        assert!(!redacted_text.contains("secret.example"));
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted_bytes).expect("json");
        assert_eq!(redacted_body["case_name"], "[redacted]");
        let kind_sum: u64 = redacted_body["facets"]["by_kind"]
            .as_array()
            .expect("by_kind")
            .iter()
            .map(|bucket| bucket["count"].as_u64().unwrap_or(0))
            .sum();
        assert_eq!(
            kind_sum,
            redacted_body["matched_count"].as_u64().expect("matched")
        );

        let bad_target = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"target":"widgets"}"#)
            .send()
            .await
            .expect("bad target");
        assert_eq!(bad_target.status(), reqwest::StatusCode::BAD_REQUEST);

        let known_without_as_of = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"known_at":"2024-01-01T00:00:00Z"}"#)
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let oversized = format!(
            "{{\"value_contains\":\"{}\"}}",
            "x".repeat(crate::model::MAX_VISUAL_QUERY_PAYLOAD_BYTES)
        );
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/query-builder/run"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing = client
            .post(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/query-builder/run"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{}"#)
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn dossier_360_redacts_and_404s_hidden_entity() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Dossier 360", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let dns = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let rdap = batch.add_source(NewSource::collected(SourceKind::Rdap, "rdap", "RDAP"));
        let clear = batch.entity(EntityKind::Domain, "clear.example", Some(dns));
        let pair = batch.entity(EntityKind::Ip, "192.0.2.10", Some(rdap));
        batch.relate(&clear, relation::RESOLVES_TO, &pair, Some(dns));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(dns));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&clear, relation::ALIAS_OF, &red, Some(dns));
        store.apply_batch(context, &batch).expect("apply");
        let other = store
            .create_investigation("Other Clear", "")
            .expect("other");
        store
            .set_marking(other.id, Marking::TlpGreen)
            .expect("other green");
        let other_ctx = ApplyContext {
            investigation_id: other.id,
            page_id: None,
            job_id: None,
        };
        let mut other_batch = EvidenceBatch::new();
        let other_src = other_batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        other_batch.entity(EntityKind::Domain, "clear.example", Some(other_src));
        store
            .apply_batch(other_ctx, &other_batch)
            .expect("other apply");
        let secret = store
            .create_investigation("Secret Case", "")
            .expect("secret");
        store
            .set_marking(secret.id, Marking::TlpRed)
            .expect("secret red");
        let secret_ctx = ApplyContext {
            investigation_id: secret.id,
            page_id: None,
            job_id: None,
        };
        let mut secret_batch = EvidenceBatch::new();
        let secret_src =
            secret_batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        secret_batch.entity(EntityKind::Domain, "clear.example", Some(secret_src));
        store
            .apply_batch(secret_ctx, &secret_batch)
            .expect("secret apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let clear_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "clear.example")
            .expect("clear")
            .id;
        let id = investigation.id;
        let secret_id = secret.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{clear_id}/dossier-360"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let known_without_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{clear_id}/dossier-360?known_at=2024-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let open = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{clear_id}/dossier-360"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("open");
        assert_eq!(open.status(), reqwest::StatusCode::OK);
        let open_body: serde_json::Value =
            serde_json::from_slice(&open.bytes().await.expect("bytes")).expect("json");
        assert_eq!(open_body["passive_only"], true);
        assert_eq!(open_body["identity"]["id"], clear_id.to_string());
        assert_eq!(
            open_body["citation"]["token"],
            format!("[[entity:{clear_id}]]")
        );

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{clear_id}/dossier-360?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_bytes = redacted.bytes().await.expect("bytes");
        let redacted_text = String::from_utf8_lossy(&redacted_bytes);
        assert!(!redacted_text.contains("secret-red.example"));
        assert!(!redacted_text.contains(&red_id.to_string()));
        assert!(!redacted_text.contains("Secret Case"));
        assert!(!redacted_text.contains(&secret_id.to_string()));
        let redacted_body: serde_json::Value =
            serde_json::from_slice(&redacted_bytes).expect("json");
        assert_eq!(redacted_body["case_name"], "Dossier 360");
        assert!(
            redacted_body["cross_case"]
                .as_array()
                .expect("cross")
                .iter()
                .all(|hit| hit["investigation_name"] != "Secret Case")
        );

        let hidden = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/{red_id}/dossier-360?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden");
        assert_eq!(hidden.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_bytes = hidden.bytes().await.expect("bytes");
        let hidden_text = String::from_utf8_lossy(&hidden_bytes);
        assert!(!hidden_text.contains("secret-red.example"));

        let missing_entity = client
            .get(format!(
                "{base}/v1/investigations/{id}/entities/00000000-0000-0000-0000-000000000099/dossier-360"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing entity");
        assert_eq!(missing_entity.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn pathfinding_analyze_redacts_caps_payload_and_404s_hidden_endpoints() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Pathfinding", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let source = batch.entity(EntityKind::Domain, "source.example", Some(key));
        let bridge = batch.entity(EntityKind::Domain, "bridge.example", Some(key));
        let target = batch.entity(EntityKind::Domain, "target.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&source, relation::RESOLVES_TO, &bridge, Some(key));
        batch.relate(&bridge, relation::RESOLVES_TO, &target, Some(key));
        batch.relate(&source, relation::ALIAS_OF, &red, Some(key));
        batch.relate(&red, relation::ALIAS_OF, &target, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let source_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "source.example")
            .expect("source")
            .id;
        let target_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "target.example")
            .expect("target")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("content-type", "application/json")
            .body(format!(
                "{{\"source_entity_id\":\"{source_id}\",\"target_entity_id\":\"{target_id}\"}}"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"source_entity_id\":\"{source_id}\",\"target_entity_id\":\"{target_id}\",\"marking_ceiling\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["min_vertex_cut"], 1);
        assert_eq!(ok_body["min_edge_cut"], 1);

        let hidden = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"source_entity_id\":\"{red_id}\",\"target_entity_id\":\"{target_id}\",\"max_marking\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("hidden");
        assert_eq!(hidden.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_bytes = hidden.bytes().await.expect("bytes");
        let hidden_text = String::from_utf8_lossy(&hidden_bytes);
        assert!(!hidden_text.contains("secret-red.example"));

        let invalid_uuid = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"source_entity_id":"not-a-uuid","target_entity_id":"also-bad"}"#)
            .send()
            .await
            .expect("invalid uuid");
        assert_eq!(invalid_uuid.status(), reqwest::StatusCode::NOT_FOUND);

        let known_without_as_of = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"source_entity_id\":\"{source_id}\",\"target_entity_id\":\"{target_id}\",\"known_at\":\"2024-01-01T00:00:00Z\"}}"
            ))
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let oversized = format!(
            "{{\"source_entity_id\":\"{source_id}\",\"target_entity_id\":\"{target_id}\",\"allowed_predicates\":[\"{}\"]}}",
            "x".repeat(crate::model::MAX_PATHFINDING_PAYLOAD_BYTES)
        );
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/pathfinding/analyze"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn compare_entities_redacts_caps_payload_and_404s_hidden_ids() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Compare", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Domain, "right.example", Some(key));
        let bridge = batch.entity(EntityKind::Domain, "bridge.example", Some(key));
        let _isolated = batch.entity(EntityKind::Domain, "isolated.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::ALIAS_OF, &right, Some(key));
        batch.relate(&left, relation::RESOLVES_TO, &bridge, Some(key));
        batch.relate(&right, relation::RESOLVES_TO, &bridge, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        batch.relate(&right, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let left_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "left.example")
            .expect("left")
            .id;
        let right_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "right.example")
            .expect("right")
            .id;
        let isolated_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "isolated.example")
            .expect("isolated")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("content-type", "application/json")
            .body(format!("{{\"entity_ids\":[\"{left_id}\",\"{right_id}\"]}}"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{left_id}\",\"{right_id}\"],\"marking_ceiling\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["entities"].as_array().expect("entities").len(), 2);
        assert_eq!(ok_body["pairwise"][0]["direct_link_count"], 1);
        assert_eq!(ok_body["pairwise"][0]["shortest_hop_distance"], 1);
        assert_eq!(ok_body["pairwise"][0]["shared_neighbor_count"], 1);

        let four = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{left_id}\",\"{right_id}\",\"{isolated_id}\",\"{bridge_id}\"]}}",
                bridge_id = loaded
                    .entities
                    .iter()
                    .find(|entity| entity.value == "bridge.example")
                    .expect("bridge")
                    .id
            ))
            .send()
            .await
            .expect("four");
        assert_eq!(four.status(), reqwest::StatusCode::OK);
        let four_bytes = four.bytes().await.expect("bytes");
        let four_body: serde_json::Value = serde_json::from_slice(&four_bytes).expect("json");
        assert_eq!(four_body["pairwise"].as_array().expect("pairs").len(), 6);

        let too_few = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!("{{\"entity_ids\":[\"{left_id}\"]}}"))
            .send()
            .await
            .expect("too few");
        assert_eq!(too_few.status(), reqwest::StatusCode::BAD_REQUEST);

        let too_many = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{left_id}\",\"{right_id}\",\"{isolated_id}\",\"{bridge_id}\",\"{left_id}\"]}}",
                bridge_id = loaded
                    .entities
                    .iter()
                    .find(|entity| entity.value == "bridge.example")
                    .expect("bridge")
                    .id
            ))
            .send()
            .await
            .expect("too many");
        assert_eq!(too_many.status(), reqwest::StatusCode::BAD_REQUEST);

        let duplicate = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!("{{\"entity_ids\":[\"{left_id}\",\"{left_id}\"]}}"))
            .send()
            .await
            .expect("duplicate");
        assert_eq!(duplicate.status(), reqwest::StatusCode::BAD_REQUEST);

        let hidden = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{left_id}\",\"{red_id}\"],\"max_marking\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("hidden");
        assert_eq!(hidden.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_bytes = hidden.bytes().await.expect("bytes");
        let hidden_text = String::from_utf8_lossy(&hidden_bytes);
        assert!(!hidden_text.contains("secret-red.example"));

        let invalid_uuid = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"entity_ids":["not-a-uuid","also-bad"]}"#)
            .send()
            .await
            .expect("invalid uuid");
        assert_eq!(invalid_uuid.status(), reqwest::StatusCode::NOT_FOUND);

        let known_without_as_of = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{left_id}\",\"{right_id}\"],\"known_at\":\"2024-01-01T00:00:00Z\"}}"
            ))
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let oversized = format!(
            "{{\"entity_ids\":[\"{left_id}\",\"{right_id}\"],\"padding\":\"{}\"}}",
            "x".repeat(crate::model::MAX_COMPARE_PAYLOAD_BYTES)
        );
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/compare/entities"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .post(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/compare/entities"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!("{{\"entity_ids\":[\"{left_id}\",\"{right_id}\"]}}"))
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn blueprint_studio_lists_catalog_and_404s_unknown_case() {
        let store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Blueprint Case", "")
            .expect("case");
        let case_id = investigation.id.to_string();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let catalog = client
            .get(format!("{base}/v1/blueprints/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("catalog");
        assert_eq!(catalog.status(), reqwest::StatusCode::OK);
        let catalog_body: serde_json::Value =
            serde_json::from_slice(&catalog.bytes().await.expect("bytes")).expect("json");
        assert_eq!(catalog_body["passive_only"], true);
        assert_eq!(catalog_body["no_active_collectors"], true);
        assert_eq!(catalog_body["no_ai_writeback"], true);
        assert_eq!(catalog_body["blueprints"].as_array().expect("bps").len(), 4);

        let missing = client
            .get(format!(
                "{base}/v1/blueprints/studio?investigation_id=00000000-0000-0000-0000-000000000099"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        let inspected = client
            .get(format!(
                "{base}/v1/blueprints/studio?investigation_id={case_id}&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("inspect");
        assert_eq!(inspected.status(), reqwest::StatusCode::OK);
        let inspected_body: serde_json::Value =
            serde_json::from_slice(&inspected.bytes().await.expect("bytes")).expect("json");
        let first = &inspected_body["blueprints"][0];
        assert!(first["new_count"].as_u64().expect("new") > 0);
        assert_eq!(first["already_present_count"], 0);
    }

    #[tokio::test]
    async fn blueprint_apply_dry_run_commit_idempotent_and_guards() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Blueprint Apply", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark");
        let case_id = investigation.id.to_string();
        let audit_before = store
            .load_investigation(investigation.id)
            .expect("load")
            .audit
            .len();
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let oversized = format!(
            "{{\"blueprint_id\":\"infrastructure-attribution\",\"reason\":\"{}\"}}",
            "x".repeat(crate::model::MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES)
        );
        let too_big = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);

        let unknown = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"blueprint_id":"no-such-blueprint","dry_run":true}"#)
            .send()
            .await
            .expect("unknown");
        assert_eq!(unknown.status(), reqwest::StatusCode::NOT_FOUND);

        let bad_marking = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{"blueprint_id":"infrastructure-attribution","dry_run":true,"marking":"tlp:purple"}"#,
            )
            .send()
            .await
            .expect("bad marking");
        assert_eq!(bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);

        let dry = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"blueprint_id":"infrastructure-attribution"}"#)
            .send()
            .await
            .expect("dry");
        assert_eq!(dry.status(), reqwest::StatusCode::OK);
        let dry_body: serde_json::Value =
            serde_json::from_slice(&dry.bytes().await.expect("bytes")).expect("json");
        assert_eq!(dry_body["dry_run"], true);
        assert!(dry_body["would_create_count"].as_u64().expect("create") > 0);
        assert_eq!(dry_body["created_count"], 0);

        let watches = client
            .get(format!("{base}/v1/investigations/{case_id}/watches"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("watches");
        let watches_body: serde_json::Value =
            serde_json::from_slice(&watches.bytes().await.expect("bytes")).expect("json");
        let watch_count = watches_body["watches"]
            .as_array()
            .or_else(|| watches_body.as_array())
            .map(|rows| rows.len())
            .unwrap_or(0);
        assert_eq!(watch_count, 0, "{watches_body}");

        let audit = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit");
        let audit_body: serde_json::Value =
            serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
        assert_eq!(
            audit_body["audit"].as_array().expect("audit").len(),
            audit_before
        );

        let views_only = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{"blueprint_id":"infrastructure-attribution","dry_run":false,"include_schemas":false,"include_watchlists":false,"include_views":true,"include_hypotheses":false,"marking":"tlp:green","actor":"analyst","reason":"seed views"}"#,
            )
            .send()
            .await
            .expect("views only");
        assert_eq!(views_only.status(), reqwest::StatusCode::OK);
        let views_body: serde_json::Value =
            serde_json::from_slice(&views_only.bytes().await.expect("bytes")).expect("json");
        assert_eq!(views_body["created_count"], 3);
        assert!(
            views_body["created"]
                .as_array()
                .expect("created")
                .iter()
                .all(|item| item["kind"] == "saved_view")
        );

        let commit = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                r#"{"blueprint_id":"infrastructure-attribution","dry_run":false,"marking":"tlp:green","actor":"analyst","reason":"onboard"}"#,
            )
            .send()
            .await
            .expect("commit");
        assert_eq!(commit.status(), reqwest::StatusCode::OK);
        let commit_body: serde_json::Value =
            serde_json::from_slice(&commit.bytes().await.expect("bytes")).expect("json");
        assert_eq!(commit_body["dry_run"], false);
        assert!(commit_body["created_count"].as_u64().expect("created") > 0);
        assert_eq!(commit_body["skipped_count"], 3);

        let hypotheses = client
            .get(format!("{base}/v1/investigations/{case_id}/hypotheses"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hypotheses");
        let hypotheses_body: serde_json::Value =
            serde_json::from_slice(&hypotheses.bytes().await.expect("bytes")).expect("json");
        let rows = hypotheses_body["hypotheses"]
            .as_array()
            .or_else(|| hypotheses_body.as_array())
            .expect("hyp rows");
        assert!(!rows.is_empty());
        for row in rows {
            assert_eq!(row["provenance"], "analyst");
        }

        let again = client
            .post(format!(
                "{base}/v1/investigations/{case_id}/blueprints/apply"
            ))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(r#"{"blueprint_id":"infrastructure-attribution","dry_run":false}"#)
            .send()
            .await
            .expect("again");
        assert_eq!(again.status(), reqwest::StatusCode::OK);
        let again_body: serde_json::Value =
            serde_json::from_slice(&again.bytes().await.expect("bytes")).expect("json");
        assert_eq!(again_body["created_count"], 0);
        assert!(again_body["skipped_count"].as_u64().expect("skipped") > 0);

        let audit_after = client
            .get(format!("{base}/v1/investigations/{case_id}/audit"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("audit after");
        let audit_after_body: serde_json::Value =
            serde_json::from_slice(&audit_after.bytes().await.expect("bytes")).expect("json");
        assert!(
            audit_after_body["audit"]
                .as_array()
                .expect("audit")
                .iter()
                .any(|entry| entry["kind"] == "blueprint_apply"),
            "{audit_after_body}"
        );
    }

    #[tokio::test]
    async fn audit_studio_verifies_filters_redacts_and_hides_above_ceiling_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Audit Studio Case", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let dns = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        batch.entity(EntityKind::Domain, "clear.example", Some(dns));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(dns));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let mut details = crate::model::Fields::new();
        details.push("value", "secret-red.example");
        details.push("reason", "seed red host");
        store
            .append_audit(
                investigation.id,
                AuditKind::EntityCreated,
                "created entity secret-red.example",
                details,
                vec![red_id],
            )
            .expect("red audit");
        store
            .append_audit(
                investigation.id,
                AuditKind::Export,
                "Exported investigation",
                crate::model::Fields::new(),
                Vec::new(),
            )
            .expect("export audit");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/audit/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let open = client
            .get(format!("{base}/v1/investigations/{id}/audit/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("studio");
        assert_eq!(open.status(), reqwest::StatusCode::OK);
        let open_body: serde_json::Value =
            serde_json::from_slice(&open.bytes().await.expect("bytes")).expect("json");
        assert_eq!(open_body["passive_only"], true);
        assert_eq!(open_body["zero_writeback"], true);
        assert_eq!(open_body["tlp_enforced"], true);
        assert_eq!(open_body["chain_verification"]["verified"], true);
        assert_eq!(open_body["chain_verification"]["genesis_hash"], "GENESIS");
        let events = open_body["events"].as_array().expect("events");
        assert!(events.len() >= 2);
        let first_seq = events[0]["seq"].as_i64().expect("seq");
        let second_seq = events[1]["seq"].as_i64().expect("seq");
        assert!(first_seq > second_seq);

        let filtered = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?event_kind=export"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("kind");
        assert_eq!(filtered.status(), reqwest::StatusCode::OK);
        let filtered_body: serde_json::Value =
            serde_json::from_slice(&filtered.bytes().await.expect("bytes")).expect("json");
        assert!(
            filtered_body["events"]
                .as_array()
                .expect("events")
                .iter()
                .all(|event| event["event_kind"] == "export")
        );
        assert_eq!(filtered_body["events"].as_array().expect("events").len(), 1);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?limit=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_time = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?from=not-a-timestamp"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("from");
        assert_eq!(bad_time.status(), reqwest::StatusCode::BAD_REQUEST);

        let redacted = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("redacted");
        assert_eq!(redacted.status(), reqwest::StatusCode::OK);
        let redacted_bytes = redacted.bytes().await.expect("bytes");
        let redacted_text = String::from_utf8_lossy(&redacted_bytes);
        assert!(
            !redacted_text.contains("secret-red.example"),
            "{redacted_text}"
        );
        assert!(
            !redacted_text.contains(&red_id.to_string()),
            "{redacted_text}"
        );

        let oracle = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?marking_ceiling=tlp:green&q=secret-red.example"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("oracle");
        assert_eq!(oracle.status(), reqwest::StatusCode::OK);
        let oracle_body: serde_json::Value =
            serde_json::from_slice(&oracle.bytes().await.expect("bytes")).expect("json");
        assert_eq!(oracle_body["summary"]["filtered_count"], 0);

        let hidden_case = client
            .get(format!(
                "{base}/v1/investigations/{id}/audit/studio?marking_ceiling=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden case");
        assert_eq!(hidden_case.status(), reqwest::StatusCode::NOT_FOUND);

        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/audit/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn audit_studio_detects_tampered_hash_and_prev_hash() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Tamper Case", "").expect("case");
        store
            .append_audit(
                investigation.id,
                AuditKind::Export,
                "Exported investigation A",
                crate::model::Fields::new(),
                Vec::new(),
            )
            .expect("audit a");
        store
            .append_audit(
                investigation.id,
                AuditKind::Export,
                "Exported investigation B",
                crate::model::Fields::new(),
                Vec::new(),
            )
            .expect("audit b");
        let entries = store.list_audit(investigation.id).expect("list");
        assert!(entries.len() >= 2);
        let target = entries[1].id;
        let broken_seq = entries[1].seq;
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
                "UPDATE audit_log SET summary = summary || 'x' WHERE id = ?1",
                rusqlite::params![target.to_string()],
            )
            .expect("tamper hash");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let broken = client
            .get(format!("{base}/v1/investigations/{id}/audit/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("broken");
        assert_eq!(broken.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&broken.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["chain_verification"]["verified"], false);
        assert_eq!(body["chain_verification"]["first_broken_seq"], broken_seq);
    }

    #[tokio::test]
    async fn audit_studio_detects_tampered_prev_hash() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Prev Hash Case", "")
            .expect("case");
        store
            .append_audit(
                investigation.id,
                AuditKind::Export,
                "Exported investigation A",
                crate::model::Fields::new(),
                Vec::new(),
            )
            .expect("audit a");
        store
            .append_audit(
                investigation.id,
                AuditKind::Export,
                "Exported investigation B",
                crate::model::Fields::new(),
                Vec::new(),
            )
            .expect("audit b");
        let entries = store.list_audit(investigation.id).expect("list");
        assert!(entries.len() >= 2);
        let target = entries[1].id;
        let broken_seq = entries[1].seq;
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
                "UPDATE audit_log SET prev_hash = 'deadbeef' WHERE id = ?1",
                rusqlite::params![target.to_string()],
            )
            .expect("tamper prev_hash");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();
        let broken = client
            .get(format!("{base}/v1/investigations/{id}/audit/studio"))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("broken");
        assert_eq!(broken.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&broken.bytes().await.expect("bytes")).expect("json");
        assert_eq!(body["chain_verification"]["verified"], false);
        assert_eq!(body["chain_verification"]["first_broken_seq"], broken_seq);
    }

    #[tokio::test]
    async fn temporal_replay_redacts_validates_and_404s_hidden_focus() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Replay", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Domain, "right.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::RESOLVES_TO, &right, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let left_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "left.example")
            .expect("left")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/temporal/replay"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?max_frames=8&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert!(!ok_body["frames"].as_array().expect("frames").is_empty());
        assert!(ok_body["summary"]["total_frames"].as_u64().unwrap_or(0) >= 1);

        let bad_frames = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?max_frames=1"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad frames");
        assert_eq!(bad_frames.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_window = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?from=2024-02-01T00:00:00Z&to=2024-01-01T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad window");
        assert_eq!(bad_window.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_confidence = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?min_confidence=1.5"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad confidence");
        assert_eq!(bad_confidence.status(), reqwest::StatusCode::BAD_REQUEST);

        let hidden_focus = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?marking_ceiling=tlp:green&focus_entity_id={red_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden focus");
        assert_eq!(hidden_focus.status(), reqwest::StatusCode::NOT_FOUND);

        let invalid_focus = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?focus_entity_id=not-a-uuid"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("invalid focus");
        assert_eq!(invalid_focus.status(), reqwest::StatusCode::NOT_FOUND);

        let visible_focus = client
            .get(format!(
                "{base}/v1/investigations/{id}/temporal/replay?focus_entity_id={left_id}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("visible focus");
        assert_eq!(visible_focus.status(), reqwest::StatusCode::OK);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/temporal/replay"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn ego_network_studio_redacts_validates_and_404s_hidden_seed() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Ego", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let seed = batch.entity(EntityKind::Domain, "seed.example", Some(key));
        let hop1 = batch.entity(EntityKind::Domain, "hop1.example", Some(key));
        let hop2 = batch.entity(EntityKind::Domain, "hop2.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&seed, relation::RESOLVES_TO, &hop1, Some(key));
        batch.relate(&hop1, relation::RESOLVES_TO, &hop2, Some(key));
        batch.relate(&seed, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let seed_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "seed.example")
            .expect("seed")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/{seed_id}/studio"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/{seed_id}/studio?hops=2&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["kpis"]["total_nodes"], 3);
        assert!(!ok_body["nodes"].as_array().expect("nodes").is_empty());

        let bad_hops = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/{seed_id}/studio?hops=5"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad hops");
        assert_eq!(bad_hops.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_direction = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/{seed_id}/studio?direction=sideways"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad direction");
        assert_eq!(bad_direction.status(), reqwest::StatusCode::BAD_REQUEST);

        let hidden_seed = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/{red_id}/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden seed");
        assert_eq!(hidden_seed.status(), reqwest::StatusCode::NOT_FOUND);

        let invalid_seed = client
            .get(format!(
                "{base}/v1/investigations/{id}/graph/ego/not-a-uuid/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("invalid seed");
        assert_eq!(invalid_seed.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/graph/ego/{seed_id}/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn temporal_anomalies_studio_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Anomalies", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Domain, "right.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::RESOLVES_TO, &right, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/anomalies/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/anomalies/studio?bucket=day&window=7&z_threshold=2.0&min_events=2&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert!(!ok_body["buckets"].as_array().expect("buckets").is_empty());

        let bad_bucket = client
            .get(format!(
                "{base}/v1/investigations/{id}/anomalies/studio?bucket=month"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad bucket");
        assert_eq!(bad_bucket.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_window = client
            .get(format!(
                "{base}/v1/investigations/{id}/anomalies/studio?window=2"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad window");
        assert_eq!(bad_window.status(), reqwest::StatusCode::BAD_REQUEST);

        let hidden_entity = client
            .get(format!(
                "{base}/v1/investigations/{id}/anomalies/studio?entity_id={red_id}&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden entity");
        assert_eq!(hidden_entity.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/anomalies/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn identifier_correlation_studio_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Identifiers", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let alice = batch.entity(EntityKind::Person, "Alice Example", Some(key));
        let bob = batch.entity(EntityKind::Person, "Bob Example", Some(key));
        let red = batch.entity(EntityKind::Person, "secret-red-person", Some(key));
        batch.annotate(&alice, "email", "alice@examplecorp.com");
        batch.annotate(&bob, "email", "Alice@ExampleCorp.com");
        batch.annotate(&red, "email", "secret-red@examplecorp.com");
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red-person")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/identifiers/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red-person"));
        assert!(!ok_text.contains("secret-red@examplecorp.com"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["never_auto_merge"], true);
        assert!(
            ok_body["summary"]["shared_identifier_count"]
                .as_u64()
                .expect("shared")
                >= 1
        );

        let repeat = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("repeat");
        assert_eq!(repeat.status(), reqwest::StatusCode::OK);
        let repeat_bytes = repeat.bytes().await.expect("repeat bytes");
        assert_eq!(ok_bytes, repeat_bytes);

        let shared = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?shared_only=true&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("shared");
        assert_eq!(shared.status(), reqwest::StatusCode::OK);
        let shared_body: serde_json::Value =
            serde_json::from_slice(&shared.bytes().await.expect("shared bytes"))
                .expect("shared json");
        for cluster in shared_body["clusters"].as_array().expect("clusters") {
            assert!(cluster["entity_count"].as_u64().expect("count") >= 2);
        }

        let bad_kind = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?kinds=wallet"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?limit=501"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let known_without_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?known_at=2024-01-02T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let hidden_case = client
            .get(format!(
                "{base}/v1/investigations/{id}/identifiers/studio?marking_ceiling=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden case");
        assert_eq!(hidden_case.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/identifiers/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn blindspot_studio_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Blindspots", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let domain = batch.entity(EntityKind::Domain, "examplecorp.com", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/blindspots/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert!(ok_body["resilience_score"].as_u64().expect("score") <= 100);
        assert!(
            !ok_body["collector_matrix"]
                .as_array()
                .expect("matrix")
                .is_empty()
        );
        let _ = domain;

        let repeat = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("repeat");
        assert_eq!(repeat.status(), reqwest::StatusCode::OK);
        let repeat_bytes = repeat.bytes().await.expect("repeat bytes");
        assert_eq!(ok_bytes, repeat_bytes);

        let filtered = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?categories=collector_gap&severities=high,medium&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("filtered");
        assert_eq!(filtered.status(), reqwest::StatusCode::OK);
        let filtered_body: serde_json::Value =
            serde_json::from_slice(&filtered.bytes().await.expect("filtered bytes"))
                .expect("filtered json");
        for finding in filtered_body["blind_spots"].as_array().expect("spots") {
            assert_eq!(finding["category"], "collector_gap");
            let severity = finding["severity"].as_str().expect("severity");
            assert!(severity == "high" || severity == "medium");
        }

        let bad_category = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?categories=wallet"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad category");
        assert_eq!(bad_category.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?limit=201"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_stale = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?stale_days=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad stale");
        assert_eq!(bad_stale.status(), reqwest::StatusCode::BAD_REQUEST);

        let known_without_as_of = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?known_at=2024-01-02T00:00:00Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("known_at");
        assert_eq!(
            known_without_as_of.status(),
            reqwest::StatusCode::BAD_REQUEST
        );

        let hidden_case = client
            .get(format!(
                "{base}/v1/investigations/{id}/blindspots/studio?marking_ceiling=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden case");
        assert_eq!(hidden_case.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/blindspots/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn health_studio_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Health", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Domain, "right.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::RESOLVES_TO, &right, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/health/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/health/studio?stale_days=90&marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert!(ok_body["scorecard"]["overall_score"].as_u64().is_some());
        assert!(ok_body["dimensions"].as_array().expect("dimensions").len() == 7);

        let bad_stale = client
            .get(format!(
                "{base}/v1/investigations/{id}/health/studio?stale_days=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad stale");
        assert_eq!(bad_stale.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_severity = client
            .get(format!(
                "{base}/v1/investigations/{id}/health/studio?severity=urgent"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad severity");
        assert_eq!(bad_severity.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_category = client
            .get(format!(
                "{base}/v1/investigations/{id}/health/studio?category=weather"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad category");
        assert_eq!(bad_category.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/health/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn relationship_studio_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Links", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Ip, "192.0.2.10", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::RESOLVES_TO, &right, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["total_visible_relationships"], 1);
        assert!(ok_body["adjacency_matrix"]["cells"].as_array().is_some());

        let hidden_search = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?marking_ceiling=tlp:green&q=secret-red"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden search");
        assert_eq!(hidden_search.status(), reqwest::StatusCode::OK);
        let hidden_bytes = hidden_search.bytes().await.expect("hidden bytes");
        let hidden_body: serde_json::Value = serde_json::from_slice(&hidden_bytes).expect("json");
        assert_eq!(hidden_body["filtered_count"], 0);

        let bad_provenance = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?provenance=rumour"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad provenance");
        assert_eq!(bad_provenance.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_risk = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?risk=spicy"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad risk");
        assert_eq!(bad_risk.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_confidence = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?min_confidence=1.5"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad confidence");
        assert_eq!(bad_confidence.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?limit=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let long_q = "x".repeat(201);
        let bad_q = client
            .get(format!(
                "{base}/v1/investigations/{id}/relationships/studio?q={long_q}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad q");
        assert_eq!(bad_q.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/relationships/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn evidence_vault_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Vault", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let visible = batch.entity(EntityKind::Domain, "hub.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        let _ = visible;
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/evidence/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert!(ok_body["summary"]["nato_matrix"].as_array().is_some());
        assert!(ok_body["items"].as_array().is_some());

        let hidden_search = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?marking_ceiling=tlp:green&q=secret-red"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden search");
        assert_eq!(hidden_search.status(), reqwest::StatusCode::OK);
        let hidden_bytes = hidden_search.bytes().await.expect("hidden bytes");
        let hidden_body: serde_json::Value = serde_json::from_slice(&hidden_bytes).expect("json");
        assert_eq!(hidden_body["filtered_count"], 0);

        let bad_provenance = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?provenance=rumour"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad provenance");
        assert_eq!(bad_provenance.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_flag = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?flag=spicy"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad flag");
        assert_eq!(bad_flag.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_nato = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?nato_reliability=Z"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad nato");
        assert_eq!(bad_nato.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_stale = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?stale_days=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad stale");
        assert_eq!(bad_stale.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?limit=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let long_q = "x".repeat(201);
        let bad_q = client
            .get(format!(
                "{base}/v1/investigations/{id}/evidence/studio?q={long_q}"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad q");
        assert_eq!(bad_q.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/evidence/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn bulk_triage_dry_run_apply_audit_and_404s_hidden_ids() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Triage", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let _visible = batch.entity(EntityKind::Domain, "visible.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let visible_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "visible.example")
            .expect("visible")
            .id;
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{visible_id}\"],\"operation\":{{\"type\":\"add_tags\",\"tags\":[\"vip\"]}}}}"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let dry = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{visible_id}\"],\"operation\":{{\"type\":\"add_tags\",\"tags\":[\"vip\"]}},\"marking_ceiling\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("dry");
        assert_eq!(dry.status(), reqwest::StatusCode::OK);
        let dry_bytes = dry.bytes().await.expect("dry bytes");
        let dry_body: serde_json::Value = serde_json::from_slice(&dry_bytes).expect("dry json");
        assert_eq!(dry_body["dry_run"], true);
        assert_eq!(dry_body["applied"], false);
        assert_eq!(dry_body["counts"]["changed"], 1);
        assert!(dry_body["audit_event_id"].is_null());

        let hidden = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{red_id}\"],\"operation\":{{\"type\":\"add_tags\",\"tags\":[\"vip\"]}},\"marking_ceiling\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("hidden");
        assert_eq!(hidden.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_text = hidden.text().await.expect("hidden text");
        assert!(hidden_text.contains("entity does not exist in this investigation"));
        assert!(!hidden_text.contains("secret-red.example"));

        let missing_reason = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{visible_id}\"],\"operation\":{{\"type\":\"add_tags\",\"tags\":[\"vip\"]}},\"dry_run\":false}}"
            ))
            .send()
            .await
            .expect("reason");
        assert_eq!(missing_reason.status(), reqwest::StatusCode::BAD_REQUEST);

        let apply = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"entity_ids\":[\"{visible_id}\"],\"operation\":{{\"type\":\"add_tags\",\"tags\":[\"vip\"]}},\"dry_run\":false,\"reason\":\"batch tag review\",\"marking_ceiling\":\"tlp:green\"}}"
            ))
            .send()
            .await
            .expect("apply");
        assert_eq!(apply.status(), reqwest::StatusCode::OK);
        let apply_bytes = apply.bytes().await.expect("apply bytes");
        let apply_body: serde_json::Value =
            serde_json::from_slice(&apply_bytes).expect("apply json");
        assert_eq!(apply_body["applied"], true);
        assert!(apply_body["audit_event_id"].as_str().is_some());

        let oversized = "x".repeat(crate::model::MAX_BULK_TRIAGE_PAYLOAD_BYTES + 8);
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/triage/batch"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("oversize");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn assertion_conflict_studio_redacts_resolves_and_404s_hidden() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Conflicts", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let visible = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "hub.example",
                Provenance::Collected,
                None,
            )
            .expect("visible");
        let absorbed = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "alias.example",
                Provenance::Collected,
                None,
            )
            .expect("absorbed");
        let hidden = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "secret-red.example",
                Provenance::Collected,
                None,
            )
            .expect("hidden");
        store
            .set_entity_marking(hidden, Marking::TlpRed)
            .expect("hide red");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    visible,
                    "registrar",
                    "Alpha Registrar",
                    Provenance::Collected,
                ),
            )
            .expect("visible assertion");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    absorbed,
                    "registrar",
                    "Beta Registrar",
                    Provenance::Agent,
                ),
            )
            .expect("ai assertion");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    hidden,
                    "registrar",
                    "Hidden Registrar",
                    Provenance::Collected,
                ),
            )
            .expect("hidden collected");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    hidden,
                    "org",
                    "Secret Org",
                    Provenance::Agent,
                ),
            )
            .expect("hidden ai");
        store
            .resolve_entities(
                investigation.id,
                &[visible, absorbed],
                visible,
                "merge competing registrars",
                "tester",
            )
            .expect("merge");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let winner = loaded
            .property_assertions
            .iter()
            .find(|assertion| assertion.value == "Alpha Registrar")
            .expect("winner")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/assertions/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/assertions/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains("Hidden Registrar"));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["recommended_winner_advisory_only"], true);
        assert_eq!(ok_body["never_auto_applied"], true);
        assert!(ok_body["summary"]["active_conflicts"].as_u64().unwrap_or(0) >= 1);

        let hidden_search = client
            .get(format!(
                "{base}/v1/investigations/{id}/assertions/studio?marking_ceiling=tlp:green&q=secret-red"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden search");
        assert_eq!(hidden_search.status(), reqwest::StatusCode::OK);
        let hidden_body: serde_json::Value =
            serde_json::from_slice(&hidden_search.bytes().await.expect("hidden bytes"))
                .expect("json");
        assert_eq!(hidden_body["filtered_count"], 0);

        let bad_kind = client
            .get(format!(
                "{base}/v1/investigations/{id}/assertions/studio?conflict_kind=rumour"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/assertions/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        let preview = client
            .post(format!("{base}/v1/investigations/{id}/assertions/resolve"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "dry_run": true,
                    "operation": {
                        "type": "confirm_winner",
                        "entity_id": visible,
                        "key": "registrar",
                        "winning_assertion_id": winner,
                        "supersede_competing": true,
                        "rationale": "analyst confirmed collected registrar"
                    },
                    "marking_ceiling": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("preview");
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let preview_body: serde_json::Value =
            serde_json::from_slice(&preview.bytes().await.expect("preview bytes")).expect("json");
        assert_eq!(preview_body["dry_run"], true);
        assert_eq!(preview_body["applied"], false);
        assert_eq!(preview_body["original_assertions_preserved"], true);
        assert_eq!(preview_body["ai_never_relabelled_collected"], true);

        let apply = client
            .post(format!("{base}/v1/investigations/{id}/assertions/resolve"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "dry_run": false,
                    "operation": {
                        "type": "confirm_winner",
                        "entity_id": visible,
                        "key": "registrar",
                        "winning_assertion_id": winner,
                        "supersede_competing": true,
                        "rationale": "analyst confirmed collected registrar"
                    },
                    "marking_ceiling": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("apply");
        assert_eq!(apply.status(), reqwest::StatusCode::OK);
        let apply_body: serde_json::Value =
            serde_json::from_slice(&apply.bytes().await.expect("apply bytes")).expect("json");
        assert_eq!(apply_body["applied"], true);
        assert!(apply_body["audit_event_id"].as_str().is_some());
        assert_eq!(
            apply_body["inserted_analyst_assertion"]["provenance_badge"],
            "ANL"
        );

        let hidden_resolve = client
            .post(format!("{base}/v1/investigations/{id}/assertions/resolve"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "dry_run": true,
                    "operation": {
                        "type": "retire_assertion",
                        "entity_id": hidden,
                        "assertion_id": winner,
                        "rationale": "should 404"
                    },
                    "marking_ceiling": "tlp:green"
                })
                .to_string(),
            )
            .send()
            .await
            .expect("hidden resolve");
        assert_eq!(hidden_resolve.status(), reqwest::StatusCode::NOT_FOUND);

        let oversized = "x".repeat(crate::model::MAX_ASSERTION_CONFLICT_PAYLOAD_BYTES + 8);
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/assertions/resolve"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("oversize");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn release_readiness_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Readiness", "").expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        let key = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let left = batch.entity(EntityKind::Domain, "left.example", Some(key));
        let right = batch.entity(EntityKind::Domain, "right.example", Some(key));
        let red = batch.entity(EntityKind::Domain, "secret-red.example", Some(key));
        batch.annotate(&red, "marking", "tlp:red");
        batch.relate(&left, relation::RESOLVES_TO, &right, Some(key));
        batch.relate(&left, relation::ALIAS_OF, &red, Some(key));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let red_id = loaded
            .entities
            .iter()
            .find(|entity| entity.value == "secret-red.example")
            .expect("red")
            .id;
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/readiness/studio"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/readiness/studio?marking_ceiling=tlp:green&release_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        assert!(!ok_text.contains(&red_id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["gates"].as_array().expect("gates").len(), 8);
        assert!(ok_body["readiness_score"].as_u64().is_some());
        assert!(
            ok_body["redaction_preview"]["entities"]["included"]
                .as_u64()
                .is_some()
        );

        let bad_tlp = client
            .get(format!(
                "{base}/v1/investigations/{id}/readiness/studio?release_ceiling=tlp:purple"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad tlp");
        assert_eq!(bad_tlp.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_time = client
            .get(format!(
                "{base}/v1/investigations/{id}/readiness/studio?as_of=not-a-timestamp"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad time");
        assert_eq!(bad_time.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_strict = client
            .get(format!(
                "{base}/v1/investigations/{id}/readiness/studio?strict=maybe"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad strict");
        assert_eq!(bad_strict.status(), reqwest::StatusCode::BAD_REQUEST);

        let above = client
            .get(format!(
                "{base}/v1/investigations/{id}/readiness/studio?marking_ceiling=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("above");
        assert_eq!(above.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/readiness/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn case_compare_redacts_validates_and_404s_hidden_cases() {
        let mut store = Store::open_in_memory().expect("store");
        let left = store.create_investigation("Left Case", "").expect("left");
        let right = store.create_investigation("Right Case", "").expect("right");
        let hidden = store
            .create_investigation("Hidden Red", "")
            .expect("hidden");
        store
            .set_marking(left.id, Marking::TlpGreen)
            .expect("left green");
        store
            .set_marking(right.id, Marking::TlpGreen)
            .expect("right green");
        store
            .set_marking(hidden.id, Marking::TlpRed)
            .expect("hidden red");
        let left_context = ApplyContext {
            investigation_id: left.id,
            page_id: None,
            job_id: None,
        };
        let mut left_batch = EvidenceBatch::new();
        let left_key = left_batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        left_batch.entity(EntityKind::Domain, "shared.example", Some(left_key));
        left_batch.entity(EntityKind::Domain, "left-only.example", Some(left_key));
        let red = left_batch.entity(EntityKind::Domain, "secret-red.example", Some(left_key));
        left_batch.annotate(&red, "marking", "tlp:red");
        store
            .apply_batch(left_context, &left_batch)
            .expect("left apply");
        let right_context = ApplyContext {
            investigation_id: right.id,
            page_id: None,
            job_id: None,
        };
        let mut right_batch = EvidenceBatch::new();
        let right_key = right_batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        right_batch.entity(EntityKind::Domain, "shared.example", Some(right_key));
        right_batch.entity(EntityKind::Domain, "right-only.example", Some(right_key));
        store
            .apply_batch(right_context, &right_batch)
            .expect("right apply");
        let hidden_context = ApplyContext {
            investigation_id: hidden.id,
            page_id: None,
            job_id: None,
        };
        let mut hidden_batch = EvidenceBatch::new();
        let hidden_key =
            hidden_batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        hidden_batch.entity(EntityKind::Domain, "hidden.example", Some(hidden_key));
        store
            .apply_batch(hidden_context, &hidden_batch)
            .expect("hidden apply");
        let left_id = left.id;
        let right_id = right.id;
        let hidden_id = hidden.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio"
            ))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("secret-red.example"));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["kpis"]["shared_entity_count"], 1);
        assert_eq!(ok_body["match_mode"], "normalized");

        let hidden_search = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio?marking_ceiling=tlp:green&q=secret-red"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden search");
        assert_eq!(hidden_search.status(), reqwest::StatusCode::OK);
        let hidden_bytes = hidden_search.bytes().await.expect("hidden bytes");
        let hidden_body: serde_json::Value =
            serde_json::from_slice(&hidden_bytes).expect("hidden json");
        assert_eq!(hidden_body["kpis"]["shared_entity_count"], 0);
        assert_eq!(hidden_body["left_only"].as_array().map(Vec::len), Some(0));

        let self_compare = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{left_id}/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("self");
        assert_eq!(self_compare.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_mode = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio?match_mode=fuzzy"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad mode");
        assert_eq!(bad_mode.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_kind = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio?entity_kind=not-a-kind"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad kind");
        assert_eq!(bad_kind.status(), reqwest::StatusCode::BAD_REQUEST);

        let bad_limit = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{right_id}/studio?limit=0"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad limit");
        assert_eq!(bad_limit.status(), reqwest::StatusCode::BAD_REQUEST);

        let hidden_right = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/{hidden_id}/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden right");
        assert_eq!(hidden_right.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_text = hidden_right.text().await.expect("hidden text");
        assert!(!hidden_text.contains("Hidden Red"));
        assert!(!hidden_text.contains("hidden.example"));

        let hidden_left = client
            .get(format!(
                "{base}/v1/investigations/{hidden_id}/compare-case/{right_id}/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden left");
        assert_eq!(hidden_left.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_left_text = hidden_left.text().await.expect("hidden left text");
        assert!(!hidden_left_text.contains("Hidden Red"));
        assert!(!hidden_left_text.contains("hidden.example"));

        let hidden_self = client
            .get(format!(
                "{base}/v1/investigations/{hidden_id}/compare-case/{hidden_id}/studio?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("hidden self");
        assert_eq!(hidden_self.status(), reqwest::StatusCode::NOT_FOUND);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/{left_id}/compare-case/00000000-0000-0000-0000-000000000099/studio"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn ach_sensitivity_and_simulate_redact_validate_and_stay_read_only() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("ACH Sensitivity", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpGreen)
            .expect("mark green");
        let visible = store
            .add_hypothesis(
                investigation.id,
                "Visible hypothesis",
                "",
                Marking::TlpGreen,
                Provenance::Analyst,
            )
            .expect("visible hypothesis");
        let rival = store
            .add_hypothesis(
                investigation.id,
                "Rival hypothesis",
                "",
                Marking::TlpGreen,
                Provenance::Analyst,
            )
            .expect("rival hypothesis");
        let hidden = store
            .add_hypothesis(
                investigation.id,
                "Secret hypothesis",
                "",
                Marking::TlpRed,
                Provenance::Analyst,
            )
            .expect("hidden hypothesis");
        let context = ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        };
        let mut batch = EvidenceBatch::new();
        batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "Visible DNS"));
        store.apply_batch(context, &batch).expect("apply");
        let loaded = store.load_investigation(investigation.id).expect("load");
        let source_id = loaded.sources[0].id;
        store
            .score_hypothesis_evidence(
                investigation.id,
                LinkHypothesisEvidence {
                    hypothesis_id: visible.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: EvidenceStance::Supports,
                    weight: EvidenceWeight::High,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("score visible");
        store
            .score_hypothesis_evidence(
                investigation.id,
                LinkHypothesisEvidence {
                    hypothesis_id: rival.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: EvidenceStance::Refutes,
                    weight: EvidenceWeight::High,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("score rival");
        store
            .score_hypothesis_evidence(
                investigation.id,
                LinkHypothesisEvidence {
                    hypothesis_id: hidden.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source_id,
                    stance: EvidenceStance::Supports,
                    weight: EvidenceWeight::High,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("score hidden");
        let id = investigation.id;
        let base = spawn_api(store, "secret-token").await;
        let client = reqwest::Client::new();

        let unauthorized = client
            .get(format!("{base}/v1/investigations/{id}/ach/sensitivity"))
            .send()
            .await
            .expect("unauthorized");
        assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!(
                "{base}/v1/investigations/{id}/ach/sensitivity?marking_ceiling=tlp:green"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("ok");
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let ok_bytes = ok.bytes().await.expect("bytes");
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(!ok_text.contains("Secret hypothesis"));
        assert!(!ok_text.contains(&hidden.id.to_string()));
        let ok_body: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("json");
        assert_eq!(ok_body["passive_only"], true);
        assert_eq!(ok_body["zero_writeback"], true);
        assert_eq!(ok_body["tlp_enforced"], true);
        assert_eq!(ok_body["stress_tests"].as_array().expect("stress").len(), 5);
        assert!(ok_body["robustness_score"].as_u64().is_some());

        let bad_bool = client
            .get(format!(
                "{base}/v1/investigations/{id}/ach/sensitivity?nato_weighted=maybe"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("bad bool");
        assert_eq!(bad_bool.status(), reqwest::StatusCode::BAD_REQUEST);

        let above = client
            .get(format!(
                "{base}/v1/investigations/{id}/ach/sensitivity?marking_ceiling=tlp:clear"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("above");
        assert_eq!(above.status(), reqwest::StatusCode::NOT_FOUND);

        let simulate = client
            .post(format!("{base}/v1/investigations/{id}/ach/simulate"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"marking_ceiling\":\"tlp:green\",\"excluded_evidence_ids\":[\"{source_id}\"],\"nato_weighted\":false}}"
            ))
            .send()
            .await
            .expect("simulate");
        assert_eq!(simulate.status(), reqwest::StatusCode::OK);
        let simulate_bytes = simulate.bytes().await.expect("simulate bytes");
        let simulate_body: serde_json::Value =
            serde_json::from_slice(&simulate_bytes).expect("simulate json");
        assert_eq!(simulate_body["zero_writeback"], true);
        assert_eq!(simulate_body["excluded_evidence_count"], 1);

        let hidden_ref = client
            .post(format!("{base}/v1/investigations/{id}/ach/simulate"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(format!(
                "{{\"marking_ceiling\":\"tlp:green\",\"rating_overrides\":[{{\"evidence_id\":\"{source_id}\",\"hypothesis_id\":\"{}\",\"rating\":\"consistent\"}}]}}",
                hidden.id
            ))
            .send()
            .await
            .expect("hidden ref");
        assert_eq!(hidden_ref.status(), reqwest::StatusCode::NOT_FOUND);
        let hidden_text = hidden_ref.text().await.expect("hidden text");
        assert!(!hidden_text.contains("Secret hypothesis"));

        let oversized = "x".repeat(crate::model::MAX_ACH_SIMULATE_PAYLOAD_BYTES + 8);
        let too_big = client
            .post(format!("{base}/v1/investigations/{id}/ach/simulate"))
            .header("Authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .body(oversized)
            .send()
            .await
            .expect("too big");
        assert_eq!(too_big.status(), reqwest::StatusCode::BAD_REQUEST);

        let missing_case = client
            .get(format!(
                "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/ach/sensitivity"
            ))
            .header("Authorization", "Bearer secret-token")
            .send()
            .await
            .expect("missing case");
        assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);
    }
}
