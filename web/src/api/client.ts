import type {
  AchMatrix,
  AssertionsResponse,
  AuditListResponse,
  AuditVerifyReport,
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CoOccurrenceReport,
  CorroborationReport,
  CyclesReport,
  EgoDiffReport,
  EntitiesResponse,
  Entity,
  EvidenceKind,
  EvidenceStance,
  EvidenceWeight,
  EventsResponse,
  FindingsResponse,
  HypothesesResponse,
  Hypothesis,
  HypothesisEvidence,
  HypothesisEvidenceResponse,
  HypothesisStatus,
  Investigation,
  InvestigationsResponse,
  Marking,
  MotifsReport,
  OqlResponse,
  PatternOfLifeReport,
  PivotLookupReport,
  PivotReport,
  RelationshipsResponse,
  RunViewResponse,
  SavedView,
  SavedViewsResponse,
  SearchAroundView,
  SearchPage,
  ShortestPathsReport,
  SourcesResponse,
  TemporalAxis,
  UiBootstrap,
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

  async getInvestigation(id: string): Promise<{ investigation: Investigation }> {
    return this.getJson<{ investigation: Investigation }>(
      `/v1/investigations/${encodeURIComponent(id)}`,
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

  async listHypotheses(id: string): Promise<HypothesesResponse> {
    return this.getJson<HypothesesResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses`,
    );
  }

  async getAchMatrix(id: string): Promise<AchMatrix> {
    return this.getJson<AchMatrix>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/matrix`,
    );
  }

  async listHypothesisEvidence(id: string): Promise<HypothesisEvidenceResponse> {
    return this.getJson<HypothesisEvidenceResponse>(
      `/v1/investigations/${encodeURIComponent(id)}/hypotheses/evidence`,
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
    return this.getJson<ShortestPathsReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/path?${params}`,
    );
  }

  async graphBridges(
    id: string,
    options: { asOf?: string; knownAt?: string } = {},
  ): Promise<BridgesReport> {
    const params = new URLSearchParams();
    if (options.asOf) {
      params.set("as_of", options.asOf);
    }
    if (options.knownAt) {
      params.set("known_at", options.knownAt);
    }
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<BridgesReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/bridges${suffix}`,
    );
  }

  async graphCentrality(
    id: string,
    options: { top?: number; directed?: boolean; asOf?: string; knownAt?: string } = {},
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
    const suffix = params.toString() ? `?${params}` : "";
    return this.getJson<CentralityReport>(
      `/v1/investigations/${encodeURIComponent(id)}/graph/centrality${suffix}`,
    );
  }

  async graphCommunities(
    id: string,
    options: { minSize?: number; asOf?: string; knownAt?: string } = {},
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

  private async getJson<T>(path: string): Promise<T> {
    return this.sendJson<T>(path, "GET");
  }

  private async sendJson<T>(
    path: string,
    method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE",
    body?: unknown,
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
    case "ANL":
      return "ANL";
    case "agent":
    case "AI":
      return "AI";
    default:
      return "COL";
  }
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
