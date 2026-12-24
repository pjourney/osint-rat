import type {
  AssertionsResponse,
  AuditListResponse,
  AuditVerifyReport,
  EntitiesResponse,
  Entity,
  EventsResponse,
  FindingsResponse,
  HypothesesResponse,
  Investigation,
  InvestigationsResponse,
  RelationshipsResponse,
  SearchAroundView,
  SearchPage,
  SourcesResponse,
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
  ): Promise<SearchAroundView> {
    const params = new URLSearchParams();
    params.set("seed", seed);
    params.set("hops", String(hops));
    return this.getJson<SearchAroundView>(
      `/v1/investigations/${encodeURIComponent(id)}/search-around?${params}`,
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
    const response = await this.fetchImpl(`${this.baseUrl}${path}`, {
      headers: {
        Accept: "application/json",
        Authorization: `Bearer ${this.token}`,
      },
    });
    if (!response.ok) {
      let message = `request failed (${response.status})`;
      try {
        const body = (await response.json()) as { error?: string };
        if (body.error) {
          message = body.error;
        }
      } catch {
        // keep status message
      }
      throw new ApiError(response.status, message);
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
