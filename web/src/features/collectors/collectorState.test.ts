import { describe, expect, it } from "vitest";
import type { CollectorRegistryRow, CollectorStudioView } from "../../api/types";
import {
  createInitialCollectorUiState,
  filterCollectorRows,
  filterCompatibilityRows,
  formatCollectorCatalogCsv,
  formatCollectorCatalogJson,
  safetyInvariantRows,
  sampleManifestFor,
  uniqueCollectorKinds,
  validationTone,
} from "./collectorState";

const rows: CollectorRegistryRow[] = [
  {
    id: "http",
    name: "HTTP",
    source_tier: "built_in",
    mode: "passive",
    admitted: true,
    supported_entity_kinds: ["domain", "url"],
    provenance: "COL",
    description: "Status and headers",
    requires_api_key: false,
    offline_safe: false,
  },
  {
    id: "dns",
    name: "DNS",
    source_tier: "built_in",
    mode: "passive",
    admitted: true,
    supported_entity_kinds: ["domain", "email"],
    provenance: "COL",
    description: "DNS records",
    requires_api_key: false,
    offline_safe: false,
    snapshot_count: 2,
  },
  {
    id: "probe",
    name: "probe",
    source_tier: "custom_sidecar",
    mode: "active_refused",
    admitted: false,
    refusal_reason: "marked active",
    supported_entity_kinds: ["domain"],
    provenance: "COL",
    description: "refused probe",
    requires_api_key: false,
    offline_safe: true,
  },
];

describe("collectorState", () => {
  it("starts on the catalog tab with a passive sample manifest", () => {
    const state = createInitialCollectorUiState("tlp:green");
    expect(state.tab).toBe("catalog");
    expect(state.maxMarking).toBe("tlp:green");
    expect(state.manifestText).toContain("hello-batch");
  });

  it("filters and sorts collector rows deterministically", () => {
    const actual = filterCollectorRows(rows, {
      search: "dns",
      kindFilter: "domain",
      tierFilter: "built_in",
    });
    expect(actual.map((row) => row.id)).toEqual(["dns"]);
  });

  it("lists unique kinds and filters the compatibility matrix", () => {
    expect(uniqueCollectorKinds(rows)).toEqual(["domain", "email", "url"]);
    const matrix = filterCompatibilityRows(
      [
        { entity_kind: "url", collector_ids: ["http"] },
        { entity_kind: "domain", collector_ids: ["dns", "http"] },
      ],
      "domain",
    );
    expect(matrix).toEqual([{ entity_kind: "domain", collector_ids: ["dns", "http"] }]);
  });

  it("exports visible catalog rows as JSON and CSV", () => {
    expect(formatCollectorCatalogJson(rows.slice(0, 1))).toContain('"id": "http"');
    const csv = formatCollectorCatalogCsv(rows.slice(1, 2));
    expect(csv).toContain("id,name,source_tier");
    expect(csv).toContain("dns,DNS,built_in");
  });

  it("reports locked safety invariants and validation tone", () => {
    const view = {
      safety: {
        passive_only: true,
        active_tools_refused: true,
        no_shell_execution: true,
        zero_writeback: true,
        provenance_enforced: "collected",
      },
    } as CollectorStudioView;
    expect(safetyInvariantRows(view).every((row) => row.ok)).toBe(true);
    expect(validationTone(null)).toBe("idle");
    expect(
      validationTone({
        valid: true,
        admitted: true,
        passive_compliant: true,
        zero_execution: true,
        zero_writeback: true,
        refusal_reasons: [],
        warnings: [],
      }),
    ).toBe("admitted");
    expect(sampleManifestFor("json", "active")).toContain('"activity": "active"');
  });
});
