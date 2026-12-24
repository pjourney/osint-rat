import { describe, expect, it, vi } from "vitest";
import {
  ApiClient,
  downloadDossierExportFile,
  fieldMap,
  provenanceBadge,
  triggerBlobDownload,
} from "./client";
import type { DossierExportView } from "./types";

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

  it("loads custody audit, preview, export, and verify endpoints", async () => {
    const fetchImpl = vi.fn(async (url: string, init?: RequestInit) => {
      if (url.includes("/custody/audit")) {
        return new Response(
          JSON.stringify({
            investigation_id: "case-1",
            valid: true,
            entry_count: 1,
            genesis_hash: "GENESIS",
            head_hash: "head",
            entries: [],
            truncated: false,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/custody/release/preview")) {
        expect(init?.method).toBe("POST");
        return new Response(
          JSON.stringify({
            investigation_id: "case-1",
            ceiling: "tlp:clear",
            case_marking: "tlp:clear",
            format: "json",
            case_exceeds_ceiling: false,
            kept: {
              entities: 1,
              relationships: 0,
              evidence: 0,
              findings: 0,
              property_assertions: 0,
              audit_entries: 0,
            },
            redacted: {
              entities: 0,
              relationships: 0,
              evidence: 0,
              findings: 0,
              property_assertions: 0,
              audit_entries: 0,
            },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/custody/release/export")) {
        return new Response(
          JSON.stringify({
            investigation_id: "case-1",
            ceiling: "tlp:clear",
            format: "json",
            filename: "out.json",
            content_type: "application/json",
            payload_sha256: "abc",
            byte_length: 2,
            payload: "{}",
            redaction_summary: {
              max_marking: "tlp:clear",
              redacted_at: "2024-01-01T00:00:00Z",
              total_redacted: 0,
              counts: {
                entities: 0,
                relationships: 0,
                sources: 0,
                snapshots: 0,
                findings: 0,
                notes: 0,
                events: 0,
                property_assertions: 0,
                resolution_rejections: 0,
                audit_entries: 0,
              },
            },
            kept: {
              entities: 1,
              relationships: 0,
              evidence: 0,
              findings: 0,
              property_assertions: 0,
              audit_entries: 0,
            },
            redacted: {
              entities: 0,
              relationships: 0,
              evidence: 0,
              findings: 0,
              property_assertions: 0,
              audit_entries: 0,
            },
            audit_entry_id: "ae-1",
          }),
          { status: 201, headers: { "content-type": "application/json" } },
        );
      }
      if (url.endsWith("/v1/custody/verify")) {
        return new Response(
          JSON.stringify({
            valid: true,
            key_fingerprint: "fp",
            public_key: "pub",
            payload_sha256: "sha",
            reason: null,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response("{}", { status: 404 });
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const audit = await client.getCustodyAudit("case-1", { limit: 50 });
    expect(audit.valid).toBe(true);
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case-1/custody/audit?limit=50",
      expect.any(Object),
    );
    const preview = await client.previewCustodyRelease("case-1", {
      ceiling: "tlp:clear",
      format: "json",
    });
    expect(preview.kept.entities).toBe(1);
    const exported = await client.exportCustodyRelease("case-1", {
      ceiling: "tlp:clear",
      format: "json",
      reason: "share",
    });
    expect(exported.filename).toBe("out.json");
    const verified = await client.verifyCustodySignature({
      public_key: "pub",
      attestation: { signature: "x" },
    });
    expect(verified.valid).toBe(true);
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
      if (url.includes("/pivot/matrix")) {
        return new Response(JSON.stringify({ cases: [], pairs: [], bridges: [] }), {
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
    await client.getAchMatrix("case", { maxMarking: "tlp:green" });
    await client.listHypotheses("case", { maxMarking: "tlp:green" });
    await client.listHypothesisEvidence("case", { maxMarking: "tlp:amber" });
    await client.evaluateOql("case", { query: "kind = domain" });
    await client.patternOfLife("case", {
      entityId: "e1",
      tzOffsetMinutes: -300,
      bucketSecs: 3600,
      zThreshold: 2.5,
      maxMarking: "tlp:green",
    });
    await client.coOccurrence("case", {
      windowSecs: 900,
      minCount: 3,
      limit: 50,
      maxMarking: "tlp:amber",
    });
    await client.pivotOverlaps({ caseId: "case", maxMarking: "tlp:green" });
    await client.pivotMatrix({ ceiling: "tlp:green", kind: "domain", minCases: 3 });
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/hypotheses/matrix?max_marking=tlp%3Agreen",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/hypotheses?max_marking=tlp%3Agreen",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/hypotheses/evidence?max_marking=tlp%3Aamber",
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
      expect.stringContaining("/analytics/pattern-of-life?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/entity_id=e1/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/tz_offset_minutes=-300/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/bucket_secs=3600/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/z_threshold=2\.5/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/analytics/co-occurrence?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/window_secs=900/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringMatching(/min_count=3/),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/pivot/overlaps?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/pivot/matrix?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("ceiling=tlp%3Agreen"),
      expect.any(Object),
    );
  });

  it("calls operations overview with optional ceiling and recent_limit", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          ceiling: "tlp:green",
          kpis: {
            visible_case_count: 1,
            excluded_case_count: 2,
            total_entities: 4,
            total_relationships: 3,
            total_pending_proposals: 0,
            total_open_conflicts: 0,
            total_triggered_watches: 0,
            total_schema_violations: 0,
            verified_audit_chain_count: 1,
          },
          audit_chain_health: {
            verified_case_count: 1,
            broken_case_count: 0,
            total_audit_entries: 2,
          },
          cases: [],
          recent_activity: [],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    const actual = await client.operationsOverview({
      ceiling: "TLP:GREEN",
      recentLimit: 10,
    });
    expect(actual.kpis.visible_case_count).toBe(1);
    expect(actual.audit_chain_health.verified_case_count).toBe(1);
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/v1/operations/overview?"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("ceiling=TLP%3AGREEN"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("recent_limit=10"),
      expect.any(Object),
    );
  });

  it("calls governance watch, resolution, schema, and export contracts", async () => {
    const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url.includes("/watches/evaluate")) {
        return new Response(
          JSON.stringify({
            evaluated_rules: 1,
            triggered_rules: 0,
            created_alerts: 0,
            deduped_alerts: 0,
            auto_resolved_alerts: 0,
            alerts: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/resolutions/unmerge")) {
        return new Response(
          JSON.stringify({
            merge: {
              id: "m1",
              investigation_id: "case",
              kept_entity_id: "e1",
              absorbed_entity_id: "e2",
              absorbed_entity: {
                id: "e2",
                investigation_id: "case",
                seq: 2,
                kind: "domain",
                canonical_value: "b.example",
                label: "",
                notes: "",
                provenance: "collected",
                fields: [],
                source_ids: [],
                marking: "unmarked",
                created_at: "2024-01-01T00:00:00Z",
                updated_at: "2024-01-01T00:00:00Z",
              },
              repointed_state: {
                resolution_id: "r1",
                property_writes: [],
                source_writes: [],
                reparented_assertions: [],
                aliases_added: [],
                repointed_relationships: [],
              },
              reason: "same",
              merged_by: "api",
              merged_at: "2024-01-02T00:00:00Z",
              unmerged_at: "2024-01-03T00:00:00Z",
            },
            restored_entity: {
              id: "e2",
              investigation_id: "case",
              seq: 2,
              kind: "domain",
              canonical_value: "b.example",
              label: "",
              notes: "",
              provenance: "collected",
              fields: [],
              source_ids: [],
              marking: "unmarked",
              created_at: "2024-01-01T00:00:00Z",
              updated_at: "2024-01-01T00:00:00Z",
            },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/resolutions/merge")) {
        return new Response(
          JSON.stringify({
            resolution: {
              id: "r1",
              investigation_id: "case",
              seq: 1,
              canonical_id: "e1",
              constituent_ids: ["e1", "e2"],
              status: "active",
              reason: "same",
              created_by: "api",
              created_at: "2024-01-01T00:00:00Z",
              property_writes: [],
              source_writes: [],
            },
            conflicts: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/resolutions/merges")) {
        return new Response(JSON.stringify({ merges: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.endsWith("/merges") && method === "GET") {
        return new Response(JSON.stringify({ merges: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.endsWith("/merges") && method === "POST") {
        return new Response(
          JSON.stringify({
            merge: {
              id: "m2",
              investigation_id: "case",
              kept_entity_id: "e1",
              absorbed_entity_id: "e2",
              absorbed_entity: {
                id: "e2",
                investigation_id: "case",
                seq: 2,
                kind: "domain",
                canonical_value: "b.example",
                label: "",
                notes: "",
                provenance: "collected",
                fields: [],
                source_ids: [],
                marking: "unmarked",
                created_at: "2024-01-01T00:00:00Z",
                updated_at: "2024-01-01T00:00:00Z",
              },
              repointed_state: {
                resolution_id: "r1",
                property_writes: [],
                source_writes: [],
                reparented_assertions: [],
                aliases_added: [],
                repointed_relationships: [],
              },
              reason: "same",
              merged_by: "api",
              merged_at: "2024-01-02T00:00:00Z",
              status: "active",
              survivor: {
                id: "e1",
                reference: "E-1",
                kind: "domain",
                value: "a.example",
                label: "A",
                provenance: "collected",
              },
              actor: "api",
              created_at: "2024-01-02T00:00:00Z",
            },
            survivor: {
              id: "e1",
              reference: "E-1",
              kind: "domain",
              value: "a.example",
              label: "A",
              provenance: "collected",
            },
          }),
          { status: 201, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/merges/") && url.includes("/unmerge")) {
        return new Response(
          JSON.stringify({
            merge: {
              id: "m2",
              investigation_id: "case",
              kept_entity_id: "e1",
              absorbed_entity_id: "e2",
              absorbed_entity: {
                id: "e2",
                investigation_id: "case",
                seq: 2,
                kind: "domain",
                canonical_value: "b.example",
                label: "",
                notes: "",
                provenance: "collected",
                fields: [],
                source_ids: [],
                marking: "unmarked",
                created_at: "2024-01-01T00:00:00Z",
                updated_at: "2024-01-01T00:00:00Z",
              },
              repointed_state: {
                resolution_id: "r1",
                property_writes: [],
                source_writes: [],
                reparented_assertions: [],
                aliases_added: [],
                repointed_relationships: [],
              },
              reason: "same",
              merged_by: "api",
              merged_at: "2024-01-02T00:00:00Z",
              unmerged_at: "2024-01-03T00:00:00Z",
              status: "unmerged",
              survivor: {
                id: "e1",
                reference: "E-1",
                kind: "domain",
                value: "a.example",
                label: "A",
                provenance: "collected",
              },
              actor: "api",
              created_at: "2024-01-02T00:00:00Z",
            },
            restored_entity: {
              id: "e2",
              investigation_id: "case",
              seq: 2,
              kind: "domain",
              canonical_value: "b.example",
              label: "",
              notes: "",
              provenance: "collected",
              fields: [],
              source_ids: [],
              marking: "unmarked",
              created_at: "2024-01-01T00:00:00Z",
              updated_at: "2024-01-01T00:00:00Z",
            },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/export?")) {
        return new Response(JSON.stringify({ format: "os-int-investigation", data: {} }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.includes("/schema/conformance")) {
        return new Response(
          JSON.stringify({
            total_checked: 0,
            compliant_count: 0,
            violation_count: 0,
            conformance_pct: 100,
            by_kind: {},
            violations: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/schema/validate")) {
        return new Response(
          JSON.stringify({
            entities_checked: 0,
            assertions_checked: 0,
            relationships_checked: 0,
            violation_count: 0,
            by_kind: {},
            conformant: true,
            violations: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/schema") && !url.includes("/schema/")) {
        if (method === "PUT") {
          return new Response(
            JSON.stringify({
              schema: { mode: "advisory", object_types: [], link_types: [] },
              configured: true,
              updated_at: "2024-01-01T00:00:00Z",
              conformance: {
                total_checked: 0,
                compliant_count: 0,
                violation_count: 0,
                conformance_pct: 100,
                by_kind: {},
                violations: [],
              },
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (method === "DELETE") {
          return new Response(JSON.stringify({ cleared: true }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        return new Response(
          JSON.stringify({
            schema: { mode: "advisory", object_types: [], link_types: [] },
            configured: false,
            updated_at: null,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(JSON.stringify({ watches: [], alerts: [], suggestions: [] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });
    const client = new ApiClient({ token: "secret", fetchImpl: fetchImpl as unknown as typeof fetch });
    await client.listWatches("case");
    await client.updateWatch("case", "rule-1", { enabled: false });
    await client.evaluateWatches("case", { auto_resolve: true });
    await client.listAlerts("case", { status: "open" });
    await client.triageAlert("case", "alert-1", {
      status: "acknowledged",
      note: "looking",
    });
    await client.listResolutionSuggestions("case");
    await client.getResolutionStudio("case", {
      maxMarking: "tlp:amber",
      minScore: 0.5,
      entityKind: "person",
    });
    await client.mergeResolution("case", {
      entity_ids: ["e1", "e2"],
      canonical_id: "e1",
      reason: "same",
    });
    await client.rejectResolution("case", { entity_a: "e1", entity_b: "e3" });
    await client.listEntityMerges("case");
    await client.unmergeResolution("case", { merge_id: "m1", reason: "mistake" });
    await client.listMerges("case");
    await client.mergeEntities("case", {
      survivor_id: "e1",
      absorbed_id: "e2",
      reason: "same",
    });
    await client.unmergeEntities("case", "m2", { reason: "mistake" });
    await client.getSchema("case");
    await client.validateSchema("case", { maxMarking: "tlp:green" });
    await client.getSchemaConformance("case", { maxMarking: "tlp:green" });
    await client.saveSchema("case", {
      mode: "advisory",
      object_types: [],
      link_types: [],
    });
    await client.deleteSchema("case");
    await client.exportInvestigation("case", { format: "archive", maxMarking: "tlp:clear" });
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/watches",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/watches/rule-1",
      expect.objectContaining({
        method: "PATCH",
        body: JSON.stringify({ enabled: false }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/watches/evaluate",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ auto_resolve: true }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/alerts?status=open",
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/alerts/alert-1/triage",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ status: "acknowledged", note: "looking" }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/resolutions/merge",
      expect.objectContaining({ method: "POST" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/resolutions/merges",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/merges",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/merges",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({
          survivor_id: "e1",
          absorbed_id: "e2",
          reason: "same",
        }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/merges/m2/unmerge",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ reason: "mistake" }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/resolutions/unmerge",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ merge_id: "m1", reason: "mistake" }),
      }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/schema/validate?max_marking=tlp%3Agreen"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/schema/conformance?max_marking=tlp%3Agreen"),
      expect.any(Object),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/schema",
      expect.objectContaining({ method: "PUT" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/schema",
      expect.objectContaining({ method: "DELETE" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining("/export?format=archive&max_marking=tlp%3Aclear"),
      expect.objectContaining({ method: "GET" }),
    );
  });

  it("calls snapshots list and diff with query contracts", async () => {
    const fetchImpl = vi.fn(async (url: string) => {
      if (String(url).includes("/timeline")) {
        return new Response(
          JSON.stringify({
            events: [],
            total_matching: 0,
            truncated: false,
            limit: 100,
            axis: "valid",
            order: "asc",
            track_counts: {
              observation: 0,
              assertion: 0,
              relationship: 0,
              snapshot: 0,
              watch_trigger: 0,
              audit: 0,
            },
            buckets: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (String(url).includes("/snapshots/diff")) {
        return new Response(
          JSON.stringify({
            mode: "source_run",
            investigation_id: "case",
            base_source_id: "a",
            head_source_id: "b",
            counts: {
              appeared_entities: 1,
              disappeared_entities: 0,
              changed_entities: 0,
              appeared_relationships: 0,
              disappeared_relationships: 0,
              added_assertions: 0,
              removed_assertions: 0,
              changed_assertions: 0,
            },
            appeared_entities: [],
            disappeared_entities: [],
            changed_entities: [],
            appeared_relationships: [],
            disappeared_relationships: [],
            added_assertions: [],
            removed_assertions: [],
            changed_assertions: [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({
          snapshots: [
            {
              id: "a",
              investigation_id: "case",
              seq: 1,
              short_ref: "S-1",
              collector: "dns",
              target: "example.com",
              title: "DNS records for example.com",
              kind: "dns",
              collected_at: "2024-01-01T00:00:00Z",
              content_hash: "abc",
              provenance: "collected",
              status: "complete",
              summary: { entities: 1, relationships: 0, assertions: 0 },
            },
          ],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const listed = await client.listSnapshots("case", {
      collector: "dns",
      target: "example.com",
      maxMarking: "tlp:green",
    });
    expect(listed.snapshots).toHaveLength(1);
    expect(listed.snapshots[0]?.collector).toBe("dns");
    const timeline = await client.getCaseTimeline("case", {
      maxMarking: "tlp:green",
      axis: "valid",
      tracks: "observation,audit",
      provenance: "COL,EXT",
      entityId: "ent-1",
      from: "2024-01-01T00:00:00Z",
      to: "2024-12-01T00:00:00Z",
      limit: 100,
      order: "asc",
    });
    expect(timeline.axis).toBe("valid");
    expect(timeline.events).toEqual([]);
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/timeline?max_marking=tlp%3Agreen&axis=valid&tracks=observation%2Caudit&provenance=COL%2CEXT&entity_id=ent-1&from=2024-01-01T00%3A00%3A00Z&to=2024-12-01T00%3A00%3A00Z&limit=100&order=asc",
      expect.objectContaining({ method: "GET" }),
    );
    const delta = await client.diffSnapshots("case", {
      from: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
      to: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
      maxMarking: "tlp:green",
    });
    expect(delta.mode).toBe("source_run");
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/snapshots?collector=dns&target=example.com&max_marking=tlp%3Agreen",
      expect.objectContaining({ method: "GET" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining(
        "/v1/investigations/case/snapshots/diff?from=aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa&to=bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb&max_marking=tlp%3Agreen",
      ),
      expect.any(Object),
    );
  });

  it("calls getGeoStudio with TLP, as_of, and radius query contracts", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          radius_km: 50,
          points: [],
          clusters: [],
          arcs: [],
          countries: [],
          asns: [],
          cidrs: [],
          mapped_entities: 0,
          mapped_events: 0,
          unmapped_entities: 0,
          total_entities: 0,
          geojson: { type: "FeatureCollection", features: [] },
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const actual = await client.getGeoStudio("case-geo", {
      maxMarking: "tlp:green",
      asOf: "2024-09-15T14:00:00Z",
      radiusKm: 250,
    });
    expect(actual.mapped_entities).toBe(0);
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case-geo/geo/studio?max_marking=tlp%3Agreen&as_of=2024-09-15T14%3A00%3A00Z&radius_km=250",
      expect.objectContaining({
        method: "GET",
        headers: expect.objectContaining({
          Authorization: "Bearer secret",
        }),
      }),
    );
  });

  it("calls getGeo for the geospatial intelligence view", async () => {
    const fetchImpl = vi.fn(async () => {
      return new Response(
        JSON.stringify({
          points: [],
          arcs: [],
          geolocated_entities: 0,
          geolocated_events: 0,
          geolocated_arcs: 0,
          total_entities: 0,
          bounds: null,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const actual = await client.getGeo("case-geo");
    expect(actual.geolocated_entities).toBe(0);
    expect(actual.bounds).toBeNull();
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case-geo/geo",
      expect.objectContaining({
        method: "GET",
        headers: expect.objectContaining({
          Authorization: "Bearer secret",
        }),
      }),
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

  it("posts authoring and proposal decide routes", async () => {
    const fetchImpl = vi.fn(async (url: string) => {
      if (String(url).endsWith("/proposals")) {
        return new Response(JSON.stringify([]), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (String(url).includes("/approve") || String(url).includes("/reject")) {
        return new Response(
          JSON.stringify({
            id: "p1",
            investigation_id: "case",
            agent_run_id: "r1",
            seq: 1,
            action: { action: "ADD_NOTE", body: "x" },
            status: String(url).includes("/approve") ? "accepted" : "rejected",
            created_at: "2024-01-01T00:00:00Z",
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({
          id: "x",
          investigation_id: "case",
          seq: 1,
          kind: "domain",
          value: "a.example",
          label: "",
          notes: "",
          provenance: "analyst",
          fields: [],
          source_ids: [],
          created_at: "2024-01-01T00:00:00Z",
          updated_at: "2024-01-01T00:00:00Z",
          title: "finding",
          details: "",
          confidence: "medium",
          marking: "unmarked",
          from_id: "a",
          to_id: "b",
          investigation: {
            id: "case",
            name: "Case",
            description: "",
            tags: [],
            marking: "tlp:clear",
            created_at: "2024-01-01T00:00:00Z",
            updated_at: "2024-01-01T00:00:00Z",
          },
        }),
        { status: 201, headers: { "content-type": "application/json" } },
      );
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    await client.createInvestigation({ title: "Case", marking: "tlp:clear" });
    await client.createEntity("case", {
      kind: "domain",
      canonical_value: "a.example",
      provenance: "analyst",
    });
    await client.createRelationship("case", {
      from_id: "a",
      to_id: "b",
      predicate: "related_to",
    });
    await client.createFinding("case", { title: "finding", body: "note" });
    await client.listProposals("case");
    await client.approveProposal("case", "p1");
    await client.rejectProposal("case", "p1");
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations",
      expect.objectContaining({ method: "POST" }),
    );
    expect(fetchImpl).toHaveBeenCalledWith(
      "/v1/investigations/case/proposals/p1/approve",
      expect.objectContaining({ method: "POST" }),
    );
  });

  it("previews and exports intelligence dossiers", async () => {
    const previewBody = {
      investigation_id: "case-1",
      case_name: "Example Corp",
      title: "Executive Brief",
      effective_marking: "tlp:green",
      ceiling: "tlp:green",
      generated_at: "2024-06-01T12:00:00Z",
      redacted_entity_count: 1,
      redacted_evidence_count: 0,
      redacted_relationship_count: 0,
      sections: ["executive_summary", "key_entities"],
      executive_summary: {
        total_entities: 2,
        total_relationships: 1,
        total_evidence: 1,
        total_findings: 0,
        total_hypotheses: 1,
        top_central_entities: [],
        custody_chain_valid: true,
        custody_head_hash: "head",
      },
    };
    const exportBody: DossierExportView = {
      investigation_id: "case-1",
      format: "markdown",
      filename: "os-int-briefing-example.md",
      content_type: "text/markdown; charset=utf-8",
      payload_sha256: "abc123",
      byte_length: 12,
      payload: "# Brief\n",
      audit_entry_id: "ae-1",
      ceiling: "tlp:green",
    };
    const fetchImpl = vi.fn(async (url: string, init?: RequestInit) => {
      if (url.includes("/dossier/preview")) {
        expect(init?.method).toBe("POST");
        expect(init?.body).toBe(
          JSON.stringify({
            ceiling: "tlp:green",
            title: "Executive Brief",
            sections: ["executive_summary", "key_entities"],
            focus_entity_ids: ["ent-1"],
          }),
        );
        return new Response(JSON.stringify(previewBody), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (url.includes("/dossier/export")) {
        expect(init?.method).toBe("POST");
        expect(init?.body).toBe(
          JSON.stringify({
            ceiling: "tlp:green",
            title: "Executive Brief",
            sections: ["executive_summary"],
            focus_entity_ids: [],
            format: "markdown",
            reason: "board readout",
          }),
        );
        return new Response(JSON.stringify(exportBody), {
          status: 201,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response("{}", { status: 404 });
    });
    const client = new ApiClient({
      token: "secret",
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const preview = await client.previewDossier("case-1", {
      ceiling: "tlp:green",
      title: "Executive Brief",
      sections: ["executive_summary", "key_entities"],
      focus_entity_ids: ["ent-1"],
    });
    expect(preview.title).toBe("Executive Brief");
    expect(preview.redacted_entity_count).toBe(1);
    const exported = await client.exportDossier("case-1", {
      ceiling: "tlp:green",
      title: "Executive Brief",
      sections: ["executive_summary"],
      focus_entity_ids: [],
      format: "markdown",
      reason: "board readout",
    });
    expect(exported.payload_sha256).toBe("abc123");
    expect(exported.filename).toBe("os-int-briefing-example.md");
  });

  it("downloads a dossier export payload as an in-memory blob", () => {
    const createObjectURL = vi.fn(() => "blob:dossier");
    const revokeObjectURL = vi.fn();
    const originalCreate = URL.createObjectURL;
    const originalRevoke = URL.revokeObjectURL;
    URL.createObjectURL = createObjectURL;
    URL.revokeObjectURL = revokeObjectURL;
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    try {
      downloadDossierExportFile({
        investigation_id: "case-1",
        format: "html",
        filename: "brief.html",
        content_type: "text/html; charset=utf-8",
        payload_sha256: "deadbeef",
        byte_length: 6,
        payload: "<html>",
        audit_entry_id: "ae-2",
      });
      expect(createObjectURL).toHaveBeenCalled();
      expect(click).toHaveBeenCalled();
      expect(revokeObjectURL).toHaveBeenCalledWith("blob:dossier");
    } finally {
      click.mockRestore();
      URL.createObjectURL = originalCreate;
      URL.revokeObjectURL = originalRevoke;
    }
    expect(typeof triggerBlobDownload).toBe("function");
  });
});
