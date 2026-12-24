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
});
