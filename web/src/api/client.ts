import type {
  AchMatrix,
  Alert,
  AlertStatus,
  ArchiveManifest,
  AssertionsResponse,
  AuditListResponse,
  AuditVerifyReport,
  BridgesReport,
  CaseTimelineReport,
  CentralityReport,
  CommunityReport,
  CoOccurrenceReport,
  CorroborationReport,
  CustodyAuditReportView,
  CustodyReleaseRequest,
  CustodyVerifyRequest,
  CyclesReport,
  EgoDiffReport,
  EntitiesResponse,
  Entity,
  EvidenceKind,
  EvidenceStance,
  EvidenceWeight,
  EventsResponse,
  ExportDownload,
  ExportFormat,
  FindingsResponse,
  HypothesesResponse,
  Hypothesis,
  HypothesisEvidence,
  HypothesisEvidenceResponse,
  HypothesisStatus,
  IngestCommitReport,
  IngestPreviewReport,
  StixImportCommitReport,
  StixImportPreviewReport,
  StixImportRequest,
  StixPreviewReport,
  Investigation,
  InvestigationsResponse,
  LinkPredictionReport,
  Marking,
  EntityMergeRecord,
  EntityMergeView,
  MergeEntitiesResult,
  MergeResolutionResponse,
  UnmergeEntitiesResult,
  UnmergeResult,
  MotifsReport,
  ObjectExplorerView,
  OntologySchema,
  OntologySchemaPage,
  OntologySchemaSaveResult,
  OqlResponse,
  SchemaConformanceReport,
  PatternOfLifeReport,
  CollectorStudioView,
  SidecarManifestValidationReport,
  PlaybookCatalog,
  PlaybookCollectionHistory,
  PlaybookPlanReport,
  PlaybookRunReport,
  PivotLookupReport,
  PivotMatrixReport,
  PivotReport,
  ArchiveExportPreview,
  ArchiveImportCommitReport,
  ArchiveImportPreview,
  CaseStudioView,
  Proposal,
  ProposalStudioView,
  BatchDecideReport,
  RelationshipsResponse,
  Relationship,
  ReleaseExportView,
  ReleasePreviewView,
  ResolutionRejection,
  ResolutionStudioView,
  ResolutionSuggestionView,
  RunViewResponse,
  SavedView,
  SavedViewsResponse,
  ViewsStudioPreview,
  ViewsStudioView,
  Dossier360View,
  PathfindingSpec,
  PathfindingView,
  CompareEntitiesSpec,
  CompareEntitiesView,
  TemporalReplayQuery,
  TemporalReplayView,
  EgoNetworkQuery,
  EgoNetworkView,
  TemporalAnomalyQuery,
  TemporalAnomalyView,
  IdentifierCorrelationQuery,
  IdentifierCorrelationView,
  BlindSpotStudioQuery,
  BlindSpotStudioView,
  HealthStudioQuery,
  OntologyHealthView,
  RelationshipStudioQuery,
  RelationshipStudioView,
  EvidenceVaultQuery,
  AssertionConflictResolveRequest,
  AssertionConflictResolveView,
  AssertionConflictStudioQuery,
  AssertionConflictStudioView,
  ReleaseReadinessQuery,
  ReleaseReadinessView,
  CaseCompareQuery,
  CaseCompareView,
  AchSensitivityQuery,
  AchSensitivityView,
  AchSimulateRequest,
  AchSimulateView,
  EvidenceVaultView,
  BulkTriageRequest,
  BulkTriageView,
  AuditStudioView,
  BlueprintApplyReport,
  BlueprintApplyRequest,
  BlueprintStudioView,
  LineageStudioView,
  VisualQueryResultView,
  VisualQuerySpec,
  WorkbenchLayoutsView,
  SchemaValidationReport,
  GlobalSearchPage,
  OperationsOverviewView,
  PortfolioMatrixView,
  SearchAroundView,
  SearchPage,
  ShortestPathsReport,
  SignatureVerifyView,
  SnapshotDelta,
  SnapshotsResponse,
  SourcesResponse,
  StructuredIngestRequest,
  TemporalAxis,
  TemporalAxisQuery,
  GraphAsOfView,
  GraphTemporalDiffView,
  GraphWorkbenchView,
  UiBootstrap,
  WatchCondition,
  WatchEvaluationReport,
  WatchRule,
  WatchSeverity,
  Finding,
  Confidence,
  Provenance,
  GeoView,
  GeoStudioView,
  DossierRequest,
  DossierExportRequest,
  IntelligenceDossierView,
  DossierExportView,
  NotebookDocumentInput,
  NotebookExportView,
  NotebookPreviewView,
} from "./types";

export class ApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export type ApiClientOptions = {
  baseUrl?: string;
  token: string;
  fetchImpl?: typeof fetch;
};

export class ApiClient {
  private readonly baseUrl: string;
  private readonly token: string;
  private readonly fetchImpl: typeof fetch;

  constructor(options: ApiClientOptions) {
    this.baseUrl = (options.baseUrl ?? "").replace(/\/$/, "");
    this.token = options.token;
    this.fetchImpl = options.fetchImpl ?? fetch.bind(globalThis);
  }

  async listInvestigations(): Promise<InvestigationsResponse> {
    return this.getJson<InvestigationsResponse>("/v1/investigations");
  }

  async createInvestigation(input: {
    title: string;
    summary?: string;
    marking?: Marking;
  }): Promise<{ investigation: Investigation }> {
    return this.sendJson<{ investigation: Investigation }>(
      "/v1/investigations",
      "POST",
      {
        title: input.title,
        summary: input.summary ?? "",
        marking: input.marking,
      },
    );
  }

  async getInvestigation(id: string): Promise<{ investigation: Investigation }> {
    return this.getJson<{ investigation: Investigation }>(
      `/v1/investigations/${encodeURIComponent(id)}`,
    );
  }

  async createEntity(
    id: string,
    input: {
      kind: string;
      canonical_value: string;
      label?: string;
      marking?: Marking;
      provenance?: Provenance;
    },
  ): Promise<Entity> {
    return this.sendJson<Entity>(
      `/v1/investigations/${encodeURIComponent(id)}/entities`,
      "POST",
      input,
    );
  }

  async createRelationship(
    id: string,
    input: {
      from_id: string;
      to_id: string;
      predicate: string;
      confidence?: Confidence;
      provenance?: Provenance;
    },
  ): Promise<Relationship> {
    return this.sendJson<Relationship>(
      `/v1/investigations/${encodeURIComponent(id)}/relationships`,
      "POST",
      input,
    );
  }

  async createFinding(
    id: string,
    input: {
      title: string;
      body?: string;
      provenance?: Provenance;
      marking?: Marking;
      confidence?: Confidence;
    },
  ): Promise<Finding> {
    return this.sendJson<Finding>(
      `/v1/investigations/${encodeURIComponent(id)}/findings`,
      "POST",
      input,
    );
  }

  async listProposals(id: string): Promise<Proposal[]> {
    return this.getJson<Proposal[]>(
      `/v1/investigations/${encodeURIComponent(id)}/proposals`,
    );
  }

  async approveProposal(id: string, proposalId: string): Promise<Proposal> {
    return this.sendJson<Proposal>(
      `/v1/investigations/${encodeURIComponent(id)}/proposals/${encodeURIComponent(proposalId)}/approve`,
      "POST",
    );
  }

  async rejectProposal(id: string, proposalId: string): Promise<Proposal> {
    return this.sendJson<Proposal>(
      `/v1/investigations/${encodeURIComponent(id)}/proposals/${encodeURIComponent(proposalId)}/reject`,
      "POST",
    );
  }

  async getProposalStudio(
    id: string,
    options: {
      maxMarking?: Marking;
      status?: string;
      kind?: string;
      minConfidence?: number;
    } = {},
  ): Promise<ProposalStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.status) {
      params.set("status", options.status);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.minConfidence !== undefined) {
      params.set("min_confidence", String(options.minConfidence));
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<ProposalStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/proposals/studio${suffix}`,
    );
  }

  async batchDecideProposals(
    id: string,
    input: {
      confirm: boolean;
      decision: "approve" | "reject";
      proposal_ids: string[];
      rationale?: string;
    },
  ): Promise<BatchDecideReport> {
    return this.sendJson<BatchDecideReport>(
      `/v1/investigations/${encodeURIComponent(id)}/proposals/batch-decide`,
      "POST",
      input,
    );
  }

  async listEntities(id: string): Promise<EntitiesResponse> {
    return this.getJson<EntitiesResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/entities`,
    );
  }

  async listRelationships(id: string): Promise<RelationshipsResponse> {
    return this.getJson<RelationshipsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/relationships`,
    );
  }

  async listSources(id: string): Promise<SourcesResponse> {
    return this.getJson<SourcesResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/sources`,
    );
  }

  async listSnapshots(
    id: string,
    options: { collector?: string; target?: string; maxMarking?: Marking } = {},
  ): Promise<SnapshotsResponse> {
    const params = new URLSearchParams();
    if (options.collector && options.collector.trim() !== "") {
      params.set("collector", options.collector.trim());
    }
    if (options.target && options.target.trim() !== "") {
      params.set("target", options.target.trim());
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<SnapshotsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/snapshots${suffix}`,
    );
  }

  async diffSnapshots(
    id: string,
    input: { from: string; to: string; maxMarking?: Marking },
  ): Promise<SnapshotDelta> {
    const params = new URLSearchParams();
    params.set("from", input.from);
    params.set("to", input.to);
    if (input.maxMarking) {
      params.set("max_marking", input.maxMarking);
    }
    return this.getJson<SnapshotDelta>(
      `/v1/investigations/${encodeURIComponent(id)}/snapshots/diff?${params}`,
    );
  }

  async listPlaybooks(): Promise<PlaybookCatalog> {
    return this.getJson<PlaybookCatalog>("/v1/playbooks");
  }

  async getBlueprintStudio(options: {
    investigationId?: string;
    maxMarking?: Marking;
  } = {}): Promise<BlueprintStudioView> {
    const params = new URLSearchParams();
    if (options.investigationId) {
      params.set("investigation_id", options.investigationId);
    }
    if (options.maxMarking) {
      params.set("marking_ceiling", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<BlueprintStudioView>(`/v1/blueprints/studio${suffix}`);
  }

  async applyBlueprint(
    investigationId: string,
    body: BlueprintApplyRequest,
  ): Promise<BlueprintApplyReport> {
    return this.sendJson<BlueprintApplyReport>(
      `/v1/investigations/${encodeURIComponent(investigationId)}/blueprints/apply`,
      "POST",
      body,
    );
  }

  async getCollectorStudio(options: {
    investigationId?: string;
    maxMarking?: Marking;
    kind?: string;
    q?: string;
  } = {}): Promise<CollectorStudioView> {
    const params = new URLSearchParams();
    if (options.investigationId) {
      params.set("investigation_id", options.investigationId);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.q) {
      params.set("q", options.q);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CollectorStudioView>(`/v1/collectors/studio${suffix}`);
  }

  async validateCollectorManifest(input: {
    format: "toml" | "json";
    manifestText: string;
  }): Promise<SidecarManifestValidationReport> {
    return this.sendJson<SidecarManifestValidationReport>(
      "/v1/collectors/validate-manifest",
      "POST",
      {
        format: input.format,
        manifest_text: input.manifestText,
      },
    );
  }

  async listInvestigationPlaybooks(id: string): Promise<PlaybookCatalog> {
    return this.getJson<PlaybookCatalog>(
      `/v1/investigations/${encodeURIComponent(id)}/playbooks`,
    );
  }

  async planPlaybook(
    id: string,
    playbookId: string,
    body: {
      entityIds?: string[];
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
    } = {},
  ): Promise<PlaybookPlanReport> {
    const payload: Record<string, unknown> = {};
    if (body.entityIds && body.entityIds.length > 0) {
      payload.entity_ids = body.entityIds;
    }
    if (body.maxMarking) {
      payload.max_marking = body.maxMarking;
    }
    if (body.asOf) {
      payload.as_of = body.asOf;
    }
    if (body.knownAt) {
      payload.known_at = body.knownAt;
    }
    return this.sendJson<PlaybookPlanReport>(
      `/v1/investigations/${encodeURIComponent(id)}/playbooks/${encodeURIComponent(playbookId)}/plan`,
      "POST",
      payload,
    );
  }

  async runPlaybook(
    id: string,
    playbookId: string,
    body: {
      entityIds?: string[];
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
      dryRun?: boolean;
    } = {},
  ): Promise<PlaybookRunReport> {
    const payload: Record<string, unknown> = {
      dry_run: body.dryRun ?? true,
    };
    if (body.entityIds && body.entityIds.length > 0) {
      payload.entity_ids = body.entityIds;
    }
    if (body.maxMarking) {
      payload.max_marking = body.maxMarking;
    }
    if (body.asOf) {
      payload.as_of = body.asOf;
    }
    if (body.knownAt) {
      payload.known_at = body.knownAt;
    }
    return this.sendJson<PlaybookRunReport>(
      `/v1/investigations/${encodeURIComponent(id)}/playbooks/${encodeURIComponent(playbookId)}/run`,
      "POST",
      payload,
    );
  }

  async listPlaybookRuns(
    id: string,
    options: { maxMarking?: Marking } = {},
  ): Promise<PlaybookCollectionHistory> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<PlaybookCollectionHistory>(
      `/v1/investigations/${encodeURIComponent(id)}/playbooks/runs${suffix}`,
    );
  }

  async listFindings(id: string): Promise<FindingsResponse> {
    return this.getJson<FindingsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/findings`,
    );
  }

  async listEvents(id: string): Promise<EventsResponse> {
    return this.getJson<EventsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/events`,
    );
  }

  async getCaseTimeline(
    id: string,
    options: {
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
      axis?: "recorded" | "valid";
      tracks?: string;
      provenance?: string;
      entityId?: string;
      from?: string;
      to?: string;
      limit?: number;
      order?: "desc" | "asc";
    } = {},
  ): Promise<CaseTimelineReport> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.axis) {
      params.set("axis", options.axis);
    }
    if (options.tracks) {
      params.set("tracks", options.tracks);
    }
    if (options.provenance) {
      params.set("provenance", options.provenance);
    }
    if (options.entityId) {
      params.set("entity_id", options.entityId);
    }
    if (options.from) {
      params.set("from", options.from);
    }
    if (options.to) {
      params.set("to", options.to);
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.order) {
      params.set("order", options.order);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CaseTimelineReport>(
      `/v1/investigations/${encodeURIComponent(id)}/timeline${suffix}`,
    );
  }

  async getGeo(id: string): Promise<GeoView> {
    return this.getJson<GeoView>(`/v1/investigations/${encodeURIComponent(id)}/geo`);
  }

  async getGeoStudio(
    id: string,
    options: { maxMarking?: Marking; asOf?: string; radiusKm?: number } = {},
  ): Promise<GeoStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.radiusKm !== undefined) {
      params.set("radius_km", String(options.radiusKm));
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<GeoStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/geo/studio${suffix}`,
    );
  }

  async listAudit(id: string): Promise<AuditListResponse> {
    return this.getJson<AuditListResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/audit`,
    );
  }

  async verifyAudit(id: string): Promise<AuditVerifyReport> {
    return this.getJson<AuditVerifyReport>(
      `/v1/investigations/${encodeURIComponent(id)}/audit/verify`,
    );
  }

  async getAuditStudio(
    id: string,
    options: {
      markingCeiling?: Marking;
      eventKind?: string;
      actor?: string;
      q?: string;
      from?: string;
      to?: string;
      limit?: number;
    } = {},
    signal?: AbortSignal,
  ): Promise<AuditStudioView> {
    const params = new URLSearchParams();
    if (options.markingCeiling) {
      params.set("marking_ceiling", options.markingCeiling);
    }
    if (options.eventKind) {
      params.set("event_kind", options.eventKind);
    }
    if (options.actor) {
      params.set("actor", options.actor);
    }
    if (options.q) {
      params.set("q", options.q);
    }
    if (options.from) {
      params.set("from", options.from);
    }
    if (options.to) {
      params.set("to", options.to);
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<AuditStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/audit/studio${suffix}`,
      signal,
    );
  }

  async getCustodyAudit(
    id: string,
    options: { limit?: number } = {},
  ): Promise<CustodyAuditReportView> {
    const params = new URLSearchParams();
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CustodyAuditReportView>(
      `/v1/investigations/${encodeURIComponent(id)}/custody/audit${suffix}`,
    );
  }

  async previewCustodyRelease(
    id: string,
    input: Pick<CustodyReleaseRequest, "ceiling" | "format">,
  ): Promise<ReleasePreviewView> {
    return this.sendJson<ReleasePreviewView>(
      `/v1/investigations/${encodeURIComponent(id)}/custody/release/preview`,
      "POST",
      { ceiling: input.ceiling, format: input.format },
    );
  }

  async exportCustodyRelease(
    id: string,
    input: CustodyReleaseRequest,
  ): Promise<ReleaseExportView> {
    return this.sendJson<ReleaseExportView>(
      `/v1/investigations/${encodeURIComponent(id)}/custody/release/export`,
      "POST",
      {
        ceiling: input.ceiling,
        format: input.format,
        reason: input.reason,
      },
    );
  }

  async verifyCustodySignature(
    input: CustodyVerifyRequest,
  ): Promise<SignatureVerifyView> {
    return this.sendJson<SignatureVerifyView>("/v1/custody/verify", "POST", input);
  }

  async previewDossier(
    id: string,
    body: DossierRequest,
    signal?: AbortSignal,
  ): Promise<IntelligenceDossierView> {
    return this.sendJson<IntelligenceDossierView>(
      `/v1/investigations/${encodeURIComponent(id)}/dossier/preview`,
      "POST",
      body,
      signal,
    );
  }

  async exportDossier(
    id: string,
    body: DossierExportRequest,
  ): Promise<DossierExportView> {
    return this.sendJson<DossierExportView>(
      `/v1/investigations/${encodeURIComponent(id)}/dossier/export`,
      "POST",
      body,
    );
  }

  async previewNotebook(
    id: string,
    body: NotebookDocumentInput,
    signal?: AbortSignal,
  ): Promise<NotebookPreviewView> {
    return this.sendJson<NotebookPreviewView>(
      `/v1/investigations/${encodeURIComponent(id)}/notebook/preview`,
      "POST",
      body,
      signal,
    );
  }

  async exportNotebook(
    id: string,
    body: NotebookDocumentInput,
  ): Promise<NotebookExportView> {
    return this.sendJson<NotebookExportView>(
      `/v1/investigations/${encodeURIComponent(id)}/notebook/export`,
      "POST",
      body,
    );
  }

  downloadNotebookExportFile(exportView: NotebookExportView): void {
    downloadNotebookExportFile(exportView);
  }

  async previewIngest(
    id: string,
    input: StructuredIngestRequest,
  ): Promise<IngestPreviewReport> {
    return this.sendJson<IngestPreviewReport>(
      `/v1/investigations/${encodeURIComponent(id)}/ingest/preview`,
      "POST",
      input,
    );
  }

  async commitIngest(
    id: string,
    input: StructuredIngestRequest,
  ): Promise<IngestCommitReport> {
    return this.sendJson<IngestCommitReport>(
      `/v1/investigations/${encodeURIComponent(id)}/ingest/commit`,
      "POST",
      input,
    );
  }

  async previewStix(
    id: string,
    query: { max_marking?: Marking; as_of?: string; known_at?: string } = {},
  ): Promise<StixPreviewReport> {
    const params = new URLSearchParams();
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    const suffix = params.toString() ? `?${params.toString()}` : "";
    return this.getJson<StixPreviewReport>(
      `/v1/investigations/${encodeURIComponent(id)}/stix/preview${suffix}`,
    );
  }

  async previewStixImport(
    id: string,
    input: StixImportRequest,
  ): Promise<StixImportPreviewReport> {
    return this.sendJson<StixImportPreviewReport>(
      `/v1/investigations/${encodeURIComponent(id)}/stix/import/preview`,
      "POST",
      input,
    );
  }

  async commitStixImport(
    id: string,
    input: StixImportRequest,
  ): Promise<StixImportCommitReport> {
    return this.sendJson<StixImportCommitReport>(
      `/v1/investigations/${encodeURIComponent(id)}/stix/import/commit`,
      "POST",
      input,
    );
  }

  async listWatches(id: string): Promise<{ watches: WatchRule[] }> {
    return this.getJson<{ watches: WatchRule[] }>(
      `/v1/investigations/${encodeURIComponent(id)}/watches`,
    );
  }

  async addWatch(
    id: string,
    body: {
      name: string;
      severity: WatchSeverity;
      condition: WatchCondition;
      enabled?: boolean;
      max_marking?: Marking;
    },
  ): Promise<WatchRule> {
    return this.sendJson<WatchRule>(
      `/v1/investigations/${encodeURIComponent(id)}/watches`,
      "POST",
      body,
    );
  }

  async updateWatch(
    id: string,
    ruleId: string,
    body: {
      name?: string;
      severity?: WatchSeverity;
      condition?: WatchCondition;
      enabled?: boolean;
      max_marking?: Marking | "";
    },
  ): Promise<WatchRule> {
    return this.sendJson<WatchRule>(
      `/v1/investigations/${encodeURIComponent(id)}/watches/${encodeURIComponent(ruleId)}`,
      "PATCH",
      body,
    );
  }

  async deleteWatch(id: string, ruleId: string): Promise<WatchRule> {
    return this.sendJson<WatchRule>(
      `/v1/investigations/${encodeURIComponent(id)}/watches/${encodeURIComponent(ruleId)}`,
      "DELETE",
    );
  }

  async evaluateWatches(
    id: string,
    body: { rule_id?: string; auto_resolve?: boolean } = {},
  ): Promise<WatchEvaluationReport> {
    return this.sendJson<WatchEvaluationReport>(
      `/v1/investigations/${encodeURIComponent(id)}/watches/evaluate`,
      "POST",
      body,
    );
  }

  async listAlerts(
    id: string,
    options: { status?: AlertStatus } = {},
  ): Promise<{ alerts: Alert[] }> {
    const params = new URLSearchParams();
    if (options.status) {
      params.set("status", options.status);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<{ alerts: Alert[] }>(
      `/v1/investigations/${encodeURIComponent(id)}/alerts${suffix}`,
    );
  }

  async triageAlert(
    id: string,
    alertId: string,
    body: { status: Exclude<AlertStatus, "open">; note?: string },
  ): Promise<Alert> {
    return this.sendJson<Alert>(
      `/v1/investigations/${encodeURIComponent(id)}/alerts/${encodeURIComponent(alertId)}/triage`,
      "POST",
      body,
    );
  }

  async listResolutionSuggestions(
    id: string,
  ): Promise<{ suggestions: ResolutionSuggestionView[] }> {
    return this.getJson<{ suggestions: ResolutionSuggestionView[] }>(
      `/v1/investigations/${encodeURIComponent(id)}/resolutions/suggestions`,
    );
  }

  async getResolutionStudio(
    id: string,
    options: { maxMarking?: Marking; minScore?: number; entityKind?: string } = {},
  ): Promise<ResolutionStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.minScore !== undefined) {
      params.set("min_score", String(options.minScore));
    }
    if (options.entityKind) {
      params.set("entity_kind", options.entityKind);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<ResolutionStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/resolution/studio${suffix}`,
    );
  }

  async mergeResolution(
    id: string,
    body: { entity_ids: string[]; canonical_id: string; reason?: string },
  ): Promise<MergeResolutionResponse> {
    return this.sendJson<MergeResolutionResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/resolutions/merge`,
      "POST",
      body,
    );
  }

  async rejectResolution(
    id: string,
    body: { entity_a: string; entity_b: string; reason?: string },
  ): Promise<ResolutionRejection> {
    return this.sendJson<ResolutionRejection>(
      `/v1/investigations/${encodeURIComponent(id)}/resolutions/reject`,
      "POST",
      body,
    );
  }

  async listEntityMerges(
    id: string,
  ): Promise<{ merges: EntityMergeRecord[] }> {
    return this.getJson<{ merges: EntityMergeRecord[] }>(
      `/v1/investigations/${encodeURIComponent(id)}/resolutions/merges`,
    );
  }

  async unmergeResolution(
    id: string,
    body: { merge_id: string; reason?: string },
  ): Promise<UnmergeResult> {
    return this.sendJson<UnmergeResult>(
      `/v1/investigations/${encodeURIComponent(id)}/resolutions/unmerge`,
      "POST",
      body,
    );
  }

  /** Merge Ledger Studio: list enriched V17 ledger rows. */
  async listMerges(id: string): Promise<{ merges: EntityMergeView[] }> {
    return this.getJson<{ merges: EntityMergeView[] }>(
      `/v1/investigations/${encodeURIComponent(id)}/merges`,
    );
  }

  /** Pairwise human-confirmed reversible merge (requires rationale). */
  async mergeEntities(
    id: string,
    body: { survivor_id: string; absorbed_id: string; reason: string },
  ): Promise<MergeEntitiesResult> {
    return this.sendJson<MergeEntitiesResult>(
      `/v1/investigations/${encodeURIComponent(id)}/merges`,
      "POST",
      body,
    );
  }

  /** Safe unmerge by ledger id (requires rationale). */
  async unmergeEntities(
    id: string,
    mergeId: string,
    body: { reason: string },
  ): Promise<UnmergeEntitiesResult> {
    return this.sendJson<UnmergeEntitiesResult>(
      `/v1/investigations/${encodeURIComponent(id)}/merges/${encodeURIComponent(mergeId)}/unmerge`,
      "POST",
      body,
    );
  }

  async getSchema(id: string): Promise<OntologySchemaPage> {
    return this.getJson<OntologySchemaPage>(
      `/v1/investigations/${encodeURIComponent(id)}/schema`,
    );
  }

  async saveSchema(
    id: string,
    schema: OntologySchema,
  ): Promise<OntologySchemaSaveResult> {
    return this.sendJson<OntologySchemaSaveResult>(
      `/v1/investigations/${encodeURIComponent(id)}/schema`,
      "PUT",
      schema,
    );
  }

  async deleteSchema(id: string): Promise<{ cleared: boolean }> {
    return this.sendJson<{ cleared: boolean }>(
      `/v1/investigations/${encodeURIComponent(id)}/schema`,
      "DELETE",
    );
  }

  async validateSchema(
    id: string,
    options: { maxMarking?: Marking; asOf?: string; knownAt?: string } = {},
  ): Promise<SchemaValidationReport> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<SchemaValidationReport>(
      `/v1/investigations/${encodeURIComponent(id)}/schema/validate${suffix}`,
    );
  }

  async getSchemaConformance(
    id: string,
    options: { maxMarking?: Marking; asOf?: string; knownAt?: string } = {},
  ): Promise<SchemaConformanceReport> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<SchemaConformanceReport>(
      `/v1/investigations/${encodeURIComponent(id)}/schema/conformance${suffix}`,
    );
  }

  async exportInvestigation(
    id: string,
    options: {
      format?: ExportFormat;
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
    } = {},
  ): Promise<ExportDownload> {
    const format: ExportFormat = options.format ?? "archive";
    const params = new URLSearchParams();
    params.set("format", format);
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const path = `/v1/investigations/${encodeURIComponent(id)}/export?${params}`;
    const response = await this.fetchImpl(`${this.baseUrl}${path}`, {
      method: "GET",
      headers: {
        Accept: "*/*",
        Authorization: `Bearer ${this.token}`,
      },
    });
    if (!response.ok) {
      let message = `request failed (${response.status})`;
      try {
        const payload = (await response.json()) as { error?: string };
        if (payload.error) {
          message = payload.error;
        }
      } catch {
        // keep status message
      }
      throw new ApiError(response.status, message);
    }
    const contentType =
      response.headers.get("content-type") ?? "application/octet-stream";
    const blob = await response.blob();
    let redaction: ArchiveManifest["redaction"] = null;
    if (format === "archive") {
      try {
        const text = await blob.text();
        const parsed = JSON.parse(text) as ArchiveManifest;
        redaction = parsed.redaction ?? null;
        return {
          blob: new Blob([text], { type: contentType }),
          filename: exportFilename(id, format),
          contentType,
          redaction,
        };
      } catch {
        // fall through with raw blob
      }
    }
    return {
      blob,
      filename: exportFilename(id, format),
      contentType,
      redaction,
    };
  }

  async downloadReport(
    id: string,
    options: { maxMarking?: Marking } = {},
  ): Promise<ExportDownload> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    const path = `/v1/investigations/${encodeURIComponent(id)}/report${suffix}`;
    const response = await this.fetchImpl(`${this.baseUrl}${path}`, {
      method: "GET",
      headers: {
        Accept: "text/markdown",
        Authorization: `Bearer ${this.token}`,
      },
    });
    if (!response.ok) {
      let message = `request failed (${response.status})`;
      try {
        const payload = (await response.json()) as { error?: string };
        if (payload.error) {
          message = payload.error;
        }
      } catch {
        // keep status message
      }
      throw new ApiError(response.status, message);
    }
    const contentType =
      response.headers.get("content-type") ?? "text/markdown; charset=utf-8";
    const blob = await response.blob();
    return {
      blob,
      filename: `${safeFilename(id)}-report.md`,
      contentType,
      redaction: null,
    };
  }

  async listHypotheses(
    id: string,
    options: { maxMarking?: Marking } = {},
  ): Promise<HypothesesResponse> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<HypothesesResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses${suffix}`,
    );
  }

  async getAchMatrix(
    id: string,
    options: { maxMarking?: Marking } = {},
  ): Promise<AchMatrix> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<AchMatrix>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/matrix${suffix}`,
    );
  }

  async listHypothesisEvidence(
    id: string,
    options: { maxMarking?: Marking } = {},
  ): Promise<HypothesisEvidenceResponse> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<HypothesisEvidenceResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/evidence${suffix}`,
    );
  }

  async createHypothesis(
    id: string,
    body: { title: string; statement?: string; marking?: Marking },
  ): Promise<Hypothesis> {
    return this.sendJson<Hypothesis>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses`,
      "POST",
      body,
    );
  }

  async updateHypothesisStatus(
    id: string,
    hypothesisId: string,
    status: HypothesisStatus,
  ): Promise<Hypothesis> {
    return this.sendJson<Hypothesis>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/${encodeURIComponent(hypothesisId)}`,
      "PATCH",
      { status },
    );
  }

  async scoreHypothesisEvidence(
    id: string,
    hypothesisId: string,
    body: {
      evidence_kind: EvidenceKind;
      evidence_id: string;
      stance: EvidenceStance;
      weight?: EvidenceWeight;
      rationale?: string;
    },
  ): Promise<HypothesisEvidence> {
    return this.sendJson<HypothesisEvidence>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/${encodeURIComponent(hypothesisId)}/evidence`,
      "PUT",
      body,
    );
  }

  async unlinkHypothesisEvidence(
    id: string,
    hypothesisId: string,
    evidenceKind: EvidenceKind,
    evidenceId: string,
  ): Promise<HypothesisEvidence> {
    const params = new URLSearchParams();
    params.set("evidence_kind", evidenceKind);
    params.set("evidence_id", evidenceId);
    return this.sendJson<HypothesisEvidence>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/${encodeURIComponent(hypothesisId)}/evidence?${params}`,
      "DELETE",
    );
  }

  async getCorroboration(
    id: string,
    options: { maxMarking?: Marking; asOf?: string; knownAt?: string } = {},
  ): Promise<CorroborationReport> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CorroborationReport>(
      `/v1/investigations/${encodeURIComponent(id)}/corroboration${suffix}`,
    );
  }

  async runVisualQuery(
    id: string,
    spec: VisualQuerySpec,
    signal?: AbortSignal,
  ): Promise<VisualQueryResultView> {
    return this.sendJson<VisualQueryResultView>(
      `/v1/investigations/${encodeURIComponent(id)}/query-builder/run`,
      "POST",
      spec,
      signal,
    );
  }

  async evaluateOql(
    id: string,
    body: { query: string; as_of?: string; known_at?: string; max_marking?: Marking },
  ): Promise<OqlResponse> {
    return this.sendJson<OqlResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/oql`,
      "POST",
      body,
    );
  }

  async listViews(id: string): Promise<SavedViewsResponse> {
    return this.getJson<SavedViewsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/views`,
    );
  }

  async saveView(
    id: string,
    body: {
      name: string;
      query: string;
      description?: string;
      default_max_marking?: Marking;
    },
  ): Promise<SavedView> {
    return this.sendJson<SavedView>(
      `/v1/investigations/${encodeURIComponent(id)}/views`,
      "POST",
      body,
    );
  }

  async runView(
    id: string,
    name: string,
    options: { asOf?: string; knownAt?: string; maxMarking?: Marking } = {},
  ): Promise<RunViewResponse> {
    const params = new URLSearchParams();
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<RunViewResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/views/${encodeURIComponent(name)}/run${suffix}`,
    );
  }

  async deleteView(id: string, name: string): Promise<SavedView> {
    return this.sendJson<SavedView>(
      `/v1/investigations/${encodeURIComponent(id)}/views/${encodeURIComponent(name)}`,
      "DELETE",
    );
  }

  async getWorkbenchLayouts(
    id: string,
    options: { maxMarking?: Marking; asOf?: string; knownAt?: string } = {},
  ): Promise<WorkbenchLayoutsView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<WorkbenchLayoutsView>(
      `/v1/investigations/${encodeURIComponent(id)}/workbench/layouts${suffix}`,
    );
  }

  async getDossier360(
    id: string,
    entityId: string,
    options: {
      markingCeiling?: Marking;
      asOf?: string;
      knownAt?: string;
    } = {},
    signal?: AbortSignal,
  ): Promise<Dossier360View> {
    const params = new URLSearchParams();
    if (options.markingCeiling) {
      params.set("marking_ceiling", options.markingCeiling);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<Dossier360View>(
      `/v1/investigations/${encodeURIComponent(id)}/entities/${encodeURIComponent(entityId)}/dossier-360${suffix}`,
      signal,
    );
  }

  async analyzePathfinding(
    id: string,
    spec: PathfindingSpec,
    signal?: AbortSignal,
  ): Promise<PathfindingView> {
    return this.sendJson<PathfindingView>(
      `/v1/investigations/${encodeURIComponent(id)}/pathfinding/analyze`,
      "POST",
      spec,
      signal,
    );
  }

  async compareEntities(
    id: string,
    spec: CompareEntitiesSpec,
    signal?: AbortSignal,
  ): Promise<CompareEntitiesView> {
    return this.sendJson<CompareEntitiesView>(
      `/v1/investigations/${encodeURIComponent(id)}/compare/entities`,
      "POST",
      spec,
      signal,
    );
  }

  async getTemporalReplay(
    id: string,
    query: TemporalReplayQuery = {},
    signal?: AbortSignal,
  ): Promise<TemporalReplayView> {
    const params = new URLSearchParams();
    if (query.max_frames !== undefined) {
      params.set("max_frames", String(query.max_frames));
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.from) {
      params.set("from", query.from);
    }
    if (query.to) {
      params.set("to", query.to);
    }
    if (query.kind) {
      params.set("kind", query.kind);
    }
    if (query.min_confidence) {
      params.set("min_confidence", query.min_confidence);
    }
    if (query.focus_entity_id) {
      params.set("focus_entity_id", query.focus_entity_id);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<TemporalReplayView>(
      `/v1/investigations/${encodeURIComponent(id)}/temporal/replay${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getEgoNetworkStudio(
    id: string,
    entityId: string,
    query: EgoNetworkQuery = {},
    signal?: AbortSignal,
  ): Promise<EgoNetworkView> {
    const params = new URLSearchParams();
    if (query.hops !== undefined) {
      params.set("hops", String(query.hops));
    }
    if (query.direction) {
      params.set("direction", query.direction);
    }
    if (query.entity_kinds) {
      params.set("entity_kinds", query.entity_kinds);
    }
    if (query.relation_kinds) {
      params.set("relation_kinds", query.relation_kinds);
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.max_nodes !== undefined) {
      params.set("max_nodes", String(query.max_nodes));
    }
    const suffix = params.toString();
    return this.getJson<EgoNetworkView>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/ego/${encodeURIComponent(entityId)}/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getTemporalAnomaliesStudio(
    id: string,
    query: TemporalAnomalyQuery = {},
    signal?: AbortSignal,
  ): Promise<TemporalAnomalyView> {
    const params = new URLSearchParams();
    if (query.bucket) {
      params.set("bucket", query.bucket);
    }
    if (query.window !== undefined) {
      params.set("window", String(query.window));
    }
    if (query.z_threshold !== undefined) {
      params.set("z_threshold", String(query.z_threshold));
    }
    if (query.min_events !== undefined) {
      params.set("min_events", String(query.min_events));
    }
    if (query.entity_id) {
      params.set("entity_id", query.entity_id);
    }
    if (query.entity_kinds) {
      params.set("entity_kinds", query.entity_kinds);
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.max_anomalies !== undefined) {
      params.set("max_anomalies", String(query.max_anomalies));
    }
    const suffix = params.toString();
    return this.getJson<TemporalAnomalyView>(
      `/v1/investigations/${encodeURIComponent(id)}/anomalies/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getIdentifierCorrelationStudio(
    id: string,
    query: IdentifierCorrelationQuery = {},
    signal?: AbortSignal,
  ): Promise<IdentifierCorrelationView> {
    const params = new URLSearchParams();
    if (query.kinds) {
      params.set("kinds", query.kinds);
    }
    if (query.entity_kinds) {
      params.set("entity_kinds", query.entity_kinds);
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.shared_only !== undefined) {
      params.set("shared_only", String(query.shared_only));
    }
    if (query.min_entities !== undefined) {
      params.set("min_entities", String(query.min_entities));
    }
    if (query.q) {
      params.set("q", query.q);
    }
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    const suffix = params.toString();
    return this.getJson<IdentifierCorrelationView>(
      `/v1/investigations/${encodeURIComponent(id)}/identifiers/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getBlindSpotStudio(
    id: string,
    query: BlindSpotStudioQuery = {},
    signal?: AbortSignal,
  ): Promise<BlindSpotStudioView> {
    const params = new URLSearchParams();
    if (query.categories) {
      params.set("categories", query.categories);
    }
    if (query.severities) {
      params.set("severities", query.severities);
    }
    if (query.stale_days !== undefined) {
      params.set("stale_days", String(query.stale_days));
    }
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    const suffix = params.toString();
    return this.getJson<BlindSpotStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/blindspots/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getHealthStudio(
    id: string,
    query: HealthStudioQuery = {},
    signal?: AbortSignal,
  ): Promise<OntologyHealthView> {
    const params = new URLSearchParams();
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.stale_days !== undefined) {
      params.set("stale_days", String(query.stale_days));
    }
    if (query.severity) {
      params.set("severity", query.severity);
    }
    if (query.category) {
      params.set("category", query.category);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<OntologyHealthView>(
      `/v1/investigations/${encodeURIComponent(id)}/health/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getRelationshipStudio(
    id: string,
    query: RelationshipStudioQuery = {},
    signal?: AbortSignal,
  ): Promise<RelationshipStudioView> {
    const params = new URLSearchParams();
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.kind) {
      params.set("kind", query.kind);
    }
    if (query.source_kind) {
      params.set("source_kind", query.source_kind);
    }
    if (query.target_kind) {
      params.set("target_kind", query.target_kind);
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.min_confidence) {
      params.set("min_confidence", query.min_confidence);
    }
    if (query.uncorroborated_only) {
      params.set("uncorroborated_only", "true");
    }
    if (query.risk) {
      params.set("risk", query.risk);
    }
    if (query.q) {
      params.set("q", query.q);
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<RelationshipStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/relationships/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getEvidenceVault(
    id: string,
    query: EvidenceVaultQuery = {},
    signal?: AbortSignal,
  ): Promise<EvidenceVaultView> {
    const params = new URLSearchParams();
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.stale_days !== undefined) {
      params.set("stale_days", String(query.stale_days));
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.source) {
      params.set("source", query.source);
    }
    if (query.nato_reliability) {
      params.set("nato_reliability", query.nato_reliability);
    }
    if (query.flag) {
      params.set("flag", query.flag);
    }
    if (query.q) {
      params.set("q", query.q);
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<EvidenceVaultView>(
      `/v1/investigations/${encodeURIComponent(id)}/evidence/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getAssertionConflictStudio(
    id: string,
    query: AssertionConflictStudioQuery = {},
    signal?: AbortSignal,
  ): Promise<AssertionConflictStudioView> {
    const params = new URLSearchParams();
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.severity) {
      params.set("severity", query.severity);
    }
    if (query.conflict_kind) {
      params.set("conflict_kind", query.conflict_kind);
    }
    if (query.entity_kind) {
      params.set("entity_kind", query.entity_kind);
    }
    if (query.key) {
      params.set("key", query.key);
    }
    if (query.provenance) {
      params.set("provenance", query.provenance);
    }
    if (query.q) {
      params.set("q", query.q);
    }
    if (query.include_resolved !== undefined) {
      params.set("include_resolved", String(query.include_resolved));
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<AssertionConflictStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/assertions/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getReleaseReadinessStudio(
    id: string,
    query: ReleaseReadinessQuery = {},
    signal?: AbortSignal,
  ): Promise<ReleaseReadinessView> {
    const params = new URLSearchParams();
    if (query.as_of) {
      params.set("as_of", query.as_of);
    }
    if (query.known_at) {
      params.set("known_at", query.known_at);
    }
    if (query.strict !== undefined) {
      params.set("strict", String(query.strict));
    }
    if (query.release_ceiling) {
      params.set("release_ceiling", query.release_ceiling);
    }
    if (query.target_marking) {
      params.set("target_marking", query.target_marking);
    }
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    const suffix = params.toString();
    return this.getJson<ReleaseReadinessView>(
      `/v1/investigations/${encodeURIComponent(id)}/readiness/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async getAchSensitivity(
    id: string,
    query: AchSensitivityQuery = {},
    signal?: AbortSignal,
  ): Promise<AchSensitivityView> {
    const params = new URLSearchParams();
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.nato_weighted !== undefined) {
      params.set("nato_weighted", String(query.nato_weighted));
    }
    if (query.q) {
      params.set("q", query.q);
    }
    const suffix = params.toString();
    return this.getJson<AchSensitivityView>(
      `/v1/investigations/${encodeURIComponent(id)}/ach/sensitivity${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async simulateAchScenario(
    id: string,
    body: AchSimulateRequest,
    signal?: AbortSignal,
  ): Promise<AchSimulateView> {
    return this.sendJson<AchSimulateView>(
      `/v1/investigations/${encodeURIComponent(id)}/ach/simulate`,
      "POST",
      body,
      signal,
    );
  }

  async getCaseCompareStudio(
    id: string,
    otherId: string,
    query: CaseCompareQuery = {},
    signal?: AbortSignal,
  ): Promise<CaseCompareView> {
    const params = new URLSearchParams();
    if (query.marking_ceiling) {
      params.set("marking_ceiling", query.marking_ceiling);
    }
    if (query.max_marking) {
      params.set("max_marking", query.max_marking);
    }
    if (query.match_mode) {
      params.set("match_mode", query.match_mode);
    }
    if (query.entity_kind) {
      params.set("entity_kind", query.entity_kind);
    }
    if (query.q) {
      params.set("q", query.q);
    }
    if (query.limit !== undefined) {
      params.set("limit", String(query.limit));
    }
    const suffix = params.toString();
    return this.getJson<CaseCompareView>(
      `/v1/investigations/${encodeURIComponent(id)}/compare-case/${encodeURIComponent(otherId)}/studio${suffix ? `?${suffix}` : ""}`,
      signal,
    );
  }

  async resolveAssertionConflict(
    id: string,
    body: AssertionConflictResolveRequest,
    signal?: AbortSignal,
  ): Promise<AssertionConflictResolveView> {
    return this.sendJson<AssertionConflictResolveView>(
      `/v1/investigations/${encodeURIComponent(id)}/assertions/resolve`,
      "POST",
      body,
      signal,
    );
  }

  async bulkTriageBatch(
    id: string,
    body: BulkTriageRequest,
    signal?: AbortSignal,
  ): Promise<BulkTriageView> {
    return this.sendJson<BulkTriageView>(
      `/v1/investigations/${encodeURIComponent(id)}/triage/batch`,
      "POST",
      body,
      signal,
    );
  }

  async getLineageStudio(
    id: string,
    options: {
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
      entityId?: string;
    } = {},
    signal?: AbortSignal,
  ): Promise<LineageStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.entityId) {
      params.set("entity_id", options.entityId);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<LineageStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/lineage/studio${suffix}`,
      signal,
    );
  }

  async getViewsStudio(
    id: string,
    options: { maxMarking?: Marking; kind?: string; q?: string } = {},
  ): Promise<ViewsStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.q) {
      params.set("q", options.q);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<ViewsStudioView>(
      `/v1/investigations/${encodeURIComponent(id)}/views/studio${suffix}`,
    );
  }

  async previewView(
    id: string,
    viewId: string,
    options: { asOf?: string; maxMarking?: Marking } = {},
  ): Promise<ViewsStudioPreview> {
    const params = new URLSearchParams();
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.sendJson<ViewsStudioPreview>(
      `/v1/investigations/${encodeURIComponent(id)}/views/${encodeURIComponent(viewId)}/preview${suffix}`,
      "POST",
    );
  }

  async updateView(
    id: string,
    viewId: string,
    body: {
      name?: string;
      description?: string;
      query?: string;
      default_max_marking?: Marking | "clear";
    },
  ): Promise<SavedView> {
    return this.sendJson<SavedView>(
      `/v1/investigations/${encodeURIComponent(id)}/views/${encodeURIComponent(viewId)}`,
      "PATCH",
      body,
    );
  }

  async patternOfLife(
    id: string,
    options: {
      entityId?: string;
      tzOffsetMinutes?: number;
      bucketSecs?: number;
      zThreshold?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<PatternOfLifeReport> {
    const params = new URLSearchParams();
    if (options.entityId) {
      params.set("entity_id", options.entityId);
    }
    if (options.tzOffsetMinutes !== undefined) {
      params.set("tz_offset_minutes", String(options.tzOffsetMinutes));
    }
    if (options.bucketSecs !== undefined) {
      params.set("bucket_secs", String(options.bucketSecs));
    }
    if (options.zThreshold !== undefined) {
      params.set("z_threshold", String(options.zThreshold));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<PatternOfLifeReport>(
      `/v1/investigations/${encodeURIComponent(id)}/analytics/pattern-of-life${suffix}`,
    );
  }

  async coOccurrence(
    id: string,
    options: {
      windowSecs?: number;
      minCount?: number;
      limit?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<CoOccurrenceReport> {
    const params = new URLSearchParams();
    if (options.windowSecs !== undefined) {
      params.set("window_secs", String(options.windowSecs));
    }
    if (options.minCount !== undefined) {
      params.set("min_count", String(options.minCount));
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CoOccurrenceReport>(
      `/v1/investigations/${encodeURIComponent(id)}/analytics/co-occurrence${suffix}`,
    );
  }

  async pivotLookup(
    value: string,
    options: { kind?: string; maxMarking?: Marking } = {},
  ): Promise<PivotLookupReport> {
    const params = new URLSearchParams();
    params.set("value", value);
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    return this.getJson<PivotLookupReport>(`/v1/pivot/lookup?${params}`);
  }

  async pivotOverlaps(
    options: {
      caseId?: string;
      kind?: string;
      minCases?: number;
      limit?: number;
      maxMarking?: Marking;
    } = {},
  ): Promise<PivotReport> {
    const params = new URLSearchParams();
    if (options.caseId) {
      params.set("case_id", options.caseId);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.minCases !== undefined) {
      params.set("min_cases", String(options.minCases));
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<PivotReport>(`/v1/pivot/overlaps${suffix}`);
  }

  async pivotMatrix(
    options: {
      ceiling?: Marking | null;
      kind?: string;
      minCases?: number;
    } = {},
  ): Promise<PivotMatrixReport> {
    const params = new URLSearchParams();
    if (options.ceiling) {
      params.set("ceiling", options.ceiling);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.minCases !== undefined) {
      params.set("min_cases", String(options.minCases));
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<PivotMatrixReport>(`/v1/pivot/matrix${suffix}`);
  }

  async search(
    id: string,
    query: string,
    options: { kind?: string; limit?: number; cursor?: string } = {},
  ): Promise<SearchPage> {
    const params = new URLSearchParams();
    params.set("q", query);
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.cursor) {
      params.set("cursor", options.cursor);
    }
    return this.getJson<SearchPage>(
      `/v1/investigations/${encodeURIComponent(id)}/search?${params}`,
    );
  }

  async searchAll(
    query: string,
    options: { kind?: string; ceiling?: string; limit?: number; signal?: AbortSignal } = {},
  ): Promise<GlobalSearchPage> {
    const params = new URLSearchParams();
    params.set("q", query);
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.ceiling) {
      params.set("ceiling", options.ceiling);
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    return this.getJson<GlobalSearchPage>(`/v1/search?${params}`, options.signal);
  }

  async operationsOverview(
    options: { ceiling?: string; recentLimit?: number; signal?: AbortSignal } = {},
  ): Promise<OperationsOverviewView> {
    const params = new URLSearchParams();
    if (options.ceiling) {
      params.set("ceiling", options.ceiling);
    }
    if (options.recentLimit !== undefined) {
      params.set("recent_limit", String(options.recentLimit));
    }
    const query = params.toString();
    const path = query ? `/v1/operations/overview?${query}` : "/v1/operations/overview";
    return this.getJson<OperationsOverviewView>(path, options.signal);
  }

  async portfolioMatrix(
    options: {
      maxMarking?: Marking | "";
      q?: string;
      sort?: string;
      signal?: AbortSignal;
    } = {},
  ): Promise<PortfolioMatrixView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.q) {
      params.set("q", options.q);
    }
    if (options.sort) {
      params.set("sort", options.sort);
    }
    const query = params.toString();
    const path = query ? `/v1/portfolio/matrix?${query}` : "/v1/portfolio/matrix";
    return this.getJson<PortfolioMatrixView>(path, options.signal);
  }

  async caseStudio(
    options: { maxMarking?: Marking | ""; signal?: AbortSignal } = {},
  ): Promise<CaseStudioView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const query = params.toString();
    const path = query ? `/v1/cases/studio?${query}` : "/v1/cases/studio";
    return this.getJson<CaseStudioView>(path, options.signal);
  }

  async previewArchiveExport(
    id: string,
    input: { max_marking?: Marking } = {},
  ): Promise<ArchiveExportPreview> {
    return this.sendJson<ArchiveExportPreview>(
      `/v1/investigations/${encodeURIComponent(id)}/archive/preview`,
      "POST",
      input,
    );
  }

  async previewArchiveImport(input: {
    archive_json: string;
    target_name?: string;
  }): Promise<ArchiveImportPreview> {
    return this.sendJson<ArchiveImportPreview>(
      "/v1/cases/archive/import/preview",
      "POST",
      input,
    );
  }

  async commitArchiveImport(input: {
    archive_json: string;
    target_name?: string;
    confirm: boolean;
  }): Promise<ArchiveImportCommitReport> {
    return this.sendJson<ArchiveImportCommitReport>(
      "/v1/cases/archive/import/commit",
      "POST",
      input,
    );
  }

  async searchAround(
    id: string,
    seed: string,
    hops = 1,
    options: { asOf?: string; knownAt?: string; kind?: string; link?: string } = {},
  ): Promise<SearchAroundView> {
    const params = new URLSearchParams();
    params.set("seed", seed);
    params.set("hops", String(hops));
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.kind) {
      params.set("kind", options.kind);
    }
    if (options.link) {
      params.set("link", options.link);
    }
    return this.getJson<SearchAroundView>(
      `/v1/investigations/${encodeURIComponent(id)}/search-around?${params}`,
    );
  }

  async graphPath(
    id: string,
    from: string,
    to: string,
    options: {
      directed?: boolean;
      maxHops?: number;
      maxPaths?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<ShortestPathsReport> {
    const params = new URLSearchParams();
    params.set("from", from);
    params.set("to", to);
    if (options.directed !== undefined) {
      params.set("directed", String(options.directed));
    }
    if (options.maxHops !== undefined) {
      params.set("max_hops", String(options.maxHops));
    }
    if (options.maxPaths !== undefined) {
      params.set("max_paths", String(options.maxPaths));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    return this.getJson<ShortestPathsReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/path?${params}`,
    );
  }

  async graphBridges(
    id: string,
    options: { asOf?: string; knownAt?: string; maxMarking?: Marking } = {},
  ): Promise<BridgesReport> {
    const params = new URLSearchParams();
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<BridgesReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/bridges${suffix}`,
    );
  }

  async graphPredict(
    id: string,
    options: {
      entityId?: string;
      minCommon?: number;
      limit?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
      signal?: AbortSignal;
    } = {},
  ): Promise<LinkPredictionReport> {
    const params = new URLSearchParams();
    if (options.entityId) {
      params.set("entity_id", options.entityId);
    }
    if (options.minCommon !== undefined) {
      params.set("min_common", String(options.minCommon));
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<LinkPredictionReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/predict${suffix}`,
      options.signal,
    );
  }

  async getObjectExplorer(
    id: string,
    reference: string,
    signal?: AbortSignal,
  ): Promise<ObjectExplorerView> {
    return this.getJson<ObjectExplorerView>(
      `/v1/investigations/${encodeURIComponent(id)}/objects/${encodeURIComponent(reference)}`,
      signal,
    );
  }

  async graphCentrality(
    id: string,
    options: {
      top?: number;
      directed?: boolean;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<CentralityReport> {
    const params = new URLSearchParams();
    if (options.top !== undefined) {
      params.set("top", String(options.top));
    }
    if (options.directed !== undefined) {
      params.set("directed", String(options.directed));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CentralityReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/centrality${suffix}`,
    );
  }

  async graphCommunities(
    id: string,
    options: {
      minSize?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<CommunityReport> {
    const params = new URLSearchParams();
    if (options.minSize !== undefined) {
      params.set("min_size", String(options.minSize));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CommunityReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/communities${suffix}`,
    );
  }

  async graphMotifs(
    id: string,
    options: {
      minStarDegree?: number;
      minSharedPivots?: number;
      limit?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<MotifsReport> {
    const params = new URLSearchParams();
    if (options.minStarDegree !== undefined) {
      params.set("min_star_degree", String(options.minStarDegree));
    }
    if (options.minSharedPivots !== undefined) {
      params.set("min_shared_pivots", String(options.minSharedPivots));
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<MotifsReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/motifs${suffix}`,
    );
  }

  async graphCycles(
    id: string,
    options: {
      directed?: boolean;
      maxLen?: number;
      limit?: number;
      asOf?: string;
      knownAt?: string;
      maxMarking?: Marking;
    } = {},
  ): Promise<CyclesReport> {
    const params = new URLSearchParams();
    if (options.directed !== undefined) {
      params.set("directed", String(options.directed));
    }
    if (options.maxLen !== undefined) {
      params.set("max_len", String(options.maxLen));
    }
    if (options.limit !== undefined) {
      params.set("limit", String(options.limit));
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CyclesReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/cycles${suffix}`,
    );
  }

  async graphEgoDiff(
    id: string,
    entity: string,
    from: string,
    to: string,
    options: {
      depth?: number;
      axis?: TemporalAxis;
      knownAt?: string;
    } = {},
  ): Promise<EgoDiffReport> {
    const params = new URLSearchParams();
    params.set("entity", entity);
    params.set("from", from);
    params.set("to", to);
    if (options.depth !== undefined) {
      params.set("depth", String(options.depth));
    }
    if (options.axis) {
      params.set("axis", options.axis);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    return this.getJson<EgoDiffReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/ego-diff?${params}`,
    );
  }

  async graphAsOf(
    id: string,
    options: {
      validAt: string;
      knownAt?: string;
      signal?: AbortSignal;
    },
  ): Promise<GraphAsOfView> {
    const params = new URLSearchParams();
    params.set("valid_at", options.validAt);
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    return this.getJson<GraphAsOfView>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/as-of?${params}`,
      options.signal,
    );
  }

  async graphWorkbench(
    id: string,
    options: {
      maxMarking?: Marking;
      asOf?: string;
      knownAt?: string;
      axis?: "valid" | "recorded";
      seed?: string;
      hops?: number;
      entityKinds?: string[];
      predicates?: string[];
      provenance?: string[];
      pathFrom?: string;
      pathTo?: string;
      signal?: AbortSignal;
    } = {},
  ): Promise<GraphWorkbenchView> {
    const params = new URLSearchParams();
    if (options.maxMarking) {
      params.set("max_marking", options.maxMarking);
    }
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    if (options.axis) {
      params.set("axis", options.axis);
    }
    if (options.seed) {
      params.set("seed", options.seed);
    }
    if (options.hops !== undefined) {
      params.set("hops", String(options.hops));
    }
    if (options.entityKinds && options.entityKinds.length > 0) {
      params.set("entity_kinds", options.entityKinds.join(","));
    }
    if (options.predicates && options.predicates.length > 0) {
      params.set("predicates", options.predicates.join(","));
    }
    if (options.provenance && options.provenance.length > 0) {
      params.set("provenance", options.provenance.join(","));
    }
    if (options.pathFrom) {
      params.set("path_from", options.pathFrom);
    }
    if (options.pathTo) {
      params.set("path_to", options.pathTo);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<GraphWorkbenchView>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/workbench${suffix}`,
      options.signal,
    );
  }

  async graphDiff(
    id: string,
    from: string,
    to: string,
    options: {
      axis?: TemporalAxisQuery;
      knownAt?: string;
      signal?: AbortSignal;
    } = {},
  ): Promise<GraphTemporalDiffView> {
    const params = new URLSearchParams();
    params.set("from", from);
    params.set("to", to);
    if (options.axis) {
      params.set("axis", options.axis);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    return this.getJson<GraphTemporalDiffView>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/diff?${params}`,
      options.signal,
    );
  }

  async listAssertions(
    id: string,
    entityId: string,
    includeHistory = false,
  ): Promise<AssertionsResponse> {
    const params = new URLSearchParams();
    if (includeHistory) {
      params.set("include_history", "true");
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<AssertionsResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/entities/${encodeURIComponent(entityId)}/assertions${suffix}`,
    );
  }

  async health(): Promise<{ status: string }> {
    const response = await this.fetchImpl(`${this.baseUrl}/health`);
    if (!response.ok) {
      throw new ApiError(response.status, `health check failed (${response.status})`);
    }
    return (await response.json()) as { status: string };
  }

  private async getJson<T>(path: string, signal?: AbortSignal): Promise<T> {
    return this.sendJson<T>(path, "GET", undefined, signal);
  }

  private async sendJson<T>(
    path: string,
    method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE",
    body?: unknown,
    signal?: AbortSignal,
  ): Promise<T> {
    const headers: Record<string, string> = {
      Accept: "application/json",
      Authorization: `Bearer ${this.token}`,
    };
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
    }
    const response = await this.fetchImpl(`${this.baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
    if (!response.ok) {
      let message = `request failed (${response.status})`;
      try {
        const payload = (await response.json()) as { error?: string };
        if (payload.error) {
          message = payload.error;
        }
      } catch {
        // keep status message
      }
      throw new ApiError(response.status, message);
    }
    if (response.status === 204) {
      return undefined as T;
    }
    return (await response.json()) as T;
  }
}

export async function loadBootstrap(
  fetchImpl: typeof fetch = fetch.bind(globalThis),
): Promise<UiBootstrap> {
  const response = await fetchImpl("/ui/bootstrap");
  if (!response.ok) {
    throw new ApiError(response.status, "failed to load UI bootstrap");
  }
  return (await response.json()) as UiBootstrap;
}

/** Parse entity kind whether serde emits a string or `{ other: "…" }`. */
export function entityKindLabel(kind: Entity["kind"] | string): string {
  if (typeof kind === "string") {
    return kind;
  }
  if (kind && typeof kind === "object" && "other" in kind) {
    return kind.other;
  }
  return "unknown";
}

export function provenanceBadge(
  provenance: string,
): "COL" | "EXT" | "ANL" | "AI" {
  switch (provenance) {
    case "collected":
    case "COL":
      return "COL";
    case "external":
    case "EXT":
      return "EXT";
    case "analyst":
    case "analytical":
    case "ANL":
      return "ANL";
    case "agent":
    case "AI":
      return "AI";
    default:
      return "COL";
  }
}

function exportFilename(id: string, format: ExportFormat): string {
  const base = safeFilename(id);
  switch (format) {
    case "archive":
      return `${base}-archive.json`;
    case "stix":
      return `${base}-stix.json`;
    case "graphml":
      return `${base}.graphml`;
    case "csv_nodes":
      return `${base}-nodes.csv`;
    case "csv_edges":
      return `${base}-edges.csv`;
    case "html":
      return `${base}-dossier.html`;
  }
}

function safeFilename(id: string): string {
  const trimmed = id.trim().replace(/[^a-zA-Z0-9._-]+/g, "-");
  return trimmed.slice(0, 64) || "case";
}

/** Build an in-memory download from a server dossier export payload. */
export function buildDossierExportDownload(
  exportView: DossierExportView,
): ExportDownload {
  return {
    blob: new Blob([exportView.payload], { type: exportView.content_type }),
    filename: exportView.filename,
    contentType: exportView.content_type,
  };
}

/** Download a server-rendered briefing via an in-memory Blob. */
export function downloadDossierExportFile(exportView: DossierExportView): void {
  triggerBlobDownload(buildDossierExportDownload(exportView));
}

/** Build an in-memory download from a server notebook export payload. */
export function buildNotebookExportDownload(
  exportView: NotebookExportView,
): ExportDownload {
  return {
    blob: new Blob([exportView.content], { type: exportView.mime_type }),
    filename: exportView.filename,
    contentType: exportView.mime_type,
  };
}

/** Download a server-rendered notebook via an in-memory Blob. */
export function downloadNotebookExportFile(exportView: NotebookExportView): void {
  triggerBlobDownload(buildNotebookExportDownload(exportView));
}

/** Trigger a browser download from an in-memory blob (no navigation). */
export function triggerBlobDownload(download: ExportDownload): void {
  const url = URL.createObjectURL(download.blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = download.filename;
  anchor.rel = "noopener";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

export function fieldMap(
  fields: Entity["fields"] | undefined,
): Record<string, string> {
  if (!fields) {
    return {};
  }
  if (Array.isArray(fields)) {
    const out: Record<string, string> = {};
    for (const entry of fields) {
      if (Array.isArray(entry) && entry.length >= 2) {
        out[String(entry[0])] = String(entry[1]);
      }
    }
    return out;
  }
  return fields;
}
