import { describe, expect, it, vi } from "vitest";
import { ApiClient, fieldMap, provenanceBadge } from "./client";

describe("provenanceBadge", () => {
  it("maps provenance strings to COL/EXT/ANL/AI", () => {
    expect(provenanceBadge("collected")).toBe("COL");
    expect(provenanceBadge("external")).toBe("EXT");
    expect(provenanceBadge("analyst")).toBe("ANL");
    expect(provenanceBadge("agent")).toBe("AI");
  });
});

describe("fieldMap", () => {
  it("parses serde Fields tuples", () => {
    expect(fieldMap([["registrar", "Example"], ["asn", "13335"]])).toEqual({
      registrar: "Example",
      asn: "13335",
    });
  });
});

describe("ApiClient", () => {
  it("parses investigation list responses", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          investigations: [
            {
              investigation: {
                id: "01234567-89ab-4cde-8000-000000000001",
                name: "Example Corp",
                description: "demo",
                tags: ["demo"],
                marking: "tlp:clear",
                created_at: "2024-01-01T00:00:00Z",
                updated_at: "2024-06-15T12:00:00Z",
              },
              page_count: 1,
              source_count: 4,
              finding_count: 2,
              entity_count: 8,
            },
          ],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    const actual = await client.listInvestigations();
    expect(actual.investigations).toHaveLength(1);
    expect(actual.investigations[0]?.investigation.name).toBe("Example Corp");
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations",
      expect.objectContaining({
        headers: expect.objectContaining({
          Authorization: "Bearer secret",
        }),
      }),
    );
  });

  it("parses bootstrap with a null token", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          token: null,
          bind: "0.0.0.0:8787",
          default_case: null,
          version: "0.2.1",
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const { loadBootstrap } = await import("./client");
    const actual = await loadBootstrap(fetchImpl as unknown as typeof fetch);
    expect(actual.token).toBeNull();
    expect(actual.bind).toBe("0.0.0.0:8787");
  });

  it("parses audit verify responses", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          investigation_id: "01234567-89ab-4cde-8000-000000000001",
          name: "Example Corp",
          valid: true,
          entry_count: 2,
          head_hash: "abc123",
          first_broken_index: null,
          error: null,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    const actual = await client.verifyAudit("Example Corp");
    expect(actual.valid).toBe(true);
    expect(actual.entry_count).toBe(2);
  });

  it("calls ACH, OQL, analytics, and pivot contracts", async () => {
    const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url.includes("/hypotheses/matrix")) {
        return new Response(JSON.stringify({ hypotheses: [], evidence: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.endsWith("/oql") && init?.method === "POST") {
        return new Response(JSON.stringify({ matches: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.includes("/analytics/pattern-of-life")) {
        return new Response(
          JSON.stringify({
            entity_id: null,
            tz_offset_minutes: 0,
            observation_count: 0,
            hour_of_day: Array(24).fill(0),
            day_of_week: Array(7).fill(0),
            hour_of_week: Array.from({ length: 7 }, () => Array(24).fill(0)),
            peak_hours: [],
            peak_days: [],
            active_span: null,
            cadence_entropy_bits: 0,
            quiet_gaps: [],
            bursts: [],
            analytical_lead_only: true,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/pivot/overlaps")) {
        return new Response(JSON.stringify({ min_cases: 2, shared_keys: 0, clusters: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response(JSON.stringify({}), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    await client.getAchMatrix("case");
    await client.evaluateOql("case", { query: "kind = domain" });
    await client.patternOfLife("case", { entityId: "e1" });
    await client.pivotOverlaps({ caseId: "case", maxMarking: "tlp:green" });
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/hypotheses/matrix",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/oql",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ query: "kind = domain" }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/analytics/pattern-of-life?entity_id=e1"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/pivot/overlaps?"),
      expect.any(Object),
    );
  });

  it("calls graph path and ego-diff with query contracts", async () => {
    const fetchImpl = vi.fn(async (url: string) => {
      if (String(url).includes("/graph/path")) {
        return new Response(
          JSON.stringify({
            from_id: "e1",
            to_id: "e2",
            direction: "undirected",
            max_hops: 8,
            paths: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({
          seed: { entity_id: "e1", reference: "E-1", kind: "domain", value: "x", label: "x" },
          depth: 2,
          axis: "valid_time",
          from: "2024-01-01T00:00:00Z",
          to: "2024-12-01T00:00:00Z",
          added_entities: [],
          removed_entities: [],
          retained_entity_count: 0,
          added_relationships: [],
          removed_relationships: [],
          retained_relationship_count: 0,
          changed_assertions: [],
          counts: {
            added_entities: 0,
            removed_entities: 0,
            retained_entities: 0,
            added_relationships: 0,
            removed_relationships: 0,
            retained_relationships: 0,
            changed_assertions: 0,
          },
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    await client.graphPath("case", "E-1", "E-2", { asOf: "2024-06-01T00:00:00Z" });
    await client.graphEgoDiff("case", "E-1", "2024-01-01T00:00:00Z", "2024-12-01T00:00:00Z", {
      depth: 2,
    });
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/investigations/case/graph/path?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/investigations/case/graph/ego-diff?"),
      expect.any(Object),
    );
  });
});
