import { describe, expect, it } from "vitest";
import type { Dossier360View } from "../../api/types";
import {
  createInitialDossier360State,
  dossier360ExportFilename,
  dossierSelectorOptions,
  filterEvidenceItems,
  filterRelationshipGroups,
  formatDossier360Markdown,
  reliabilityWarning,
  resolveDossierEntityId,
  visiblePropertyRows,
} from "./dossier360State";

function viewFixture(): Dossier360View {
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:clear",
    identity: {
      id: "ent-1",
      kind: "domain",
      label: "clear.example",
      value: "clear.example",
      marking: "tlp:clear",
      provenance: "collected",
      provenance_badge: "COL",
      confidence: "high",
      aliases: [],
      tags: ["infra"],
      external_ids: [],
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
      in_degree: 0,
      out_degree: 1,
      total_degree: 1,
      reliability_posture: "single_source",
      nato_best_grade: "B2",
      nato_grade_breakdown: [{ grade: "B2", count: 1 }],
    },
    properties: [
      {
        key: "owner",
        has_conflict: true,
        canonical_value: "Example Corp",
        active: [
          {
            id: "a1",
            key: "owner",
            value: "Example Corp",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            asserted_at: "2024-01-01T00:00:00Z",
            is_active: true,
            evidence_refs: ["S-1"],
          },
        ],
        historical: [
          {
            id: "a0",
            key: "owner",
            value: "Legacy",
            provenance: "analyst",
            provenance_badge: "ANL",
            confidence: "low",
            asserted_at: "2023-01-01T00:00:00Z",
            is_active: false,
            evidence_refs: [],
          },
        ],
      },
    ],
    relationships: [
      {
        predicate: "resolves_to",
        direction: "outgoing",
        links: [
          {
            id: "rel-1",
            predicate: "resolves_to",
            direction: "outgoing",
            neighbor: {
              id: "ent-2",
              kind: "ip",
              label: "192.0.2.10",
              value: "192.0.2.10",
              marking: "tlp:clear",
              provenance: "collected",
              provenance_badge: "COL",
            },
            confidence: "high",
            provenance: "collected",
            provenance_badge: "COL",
            created_at: "2024-01-01T00:00:00Z",
          },
        ],
      },
    ],
    evidence: [
      {
        id: "src-1",
        kind: "source",
        reference: "S-1",
        title: "DNS lookup",
        source: "dns",
        collector: "dns",
        provenance: "collected",
        provenance_badge: "COL",
        nato_grade: "B2",
        collected_at: "2024-01-01T00:00:00Z",
        excerpt: "A 192.0.2.10",
      },
    ],
    cross_case: [],
    hypotheses: [],
    alerts: [],
    merges: [],
    citation: {
      token: "[[entity:ent-1]]",
      evidence_block: "[[entity:ent-1]]\nEvidence:\n- S-1 DNS lookup",
    },
    visible_entities: [],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("dossier360State", () => {
  it("resolves the focused entity from selection or the first visible id", () => {
    expect(resolveDossierEntityId("ent-2", null, ["ent-1", "ent-2"])).toBe("ent-2");
    expect(resolveDossierEntityId(null, "missing", ["ent-1"])).toBe("ent-1");
  });

  it("warns on AI-only and single-source postures", () => {
    expect(reliabilityWarning("ai_only")).toContain("AI-only");
    expect(reliabilityWarning("single_source")).toContain("Single-source");
    expect(reliabilityWarning("corroborated")).toBeNull();
  });

  it("filters relationships and evidence deterministically", () => {
    const view = viewFixture();
    expect(filterRelationshipGroups(view.relationships, "192.0.2.10", "outgoing")).toHaveLength(1);
    expect(filterRelationshipGroups(view.relationships, "nope", "all")).toHaveLength(0);
    expect(filterEvidenceItems(view.evidence, "dns", "dns", "B2")).toHaveLength(1);
    expect(filterEvidenceItems(view.evidence, "", "rdap", "")).toHaveLength(0);
  });

  it("toggles historical property rows and formats exports", () => {
    const view = viewFixture();
    const group = view.properties[0];
    expect(group).toBeDefined();
    if (!group) {
      return;
    }
    expect(visiblePropertyRows(group, false)).toHaveLength(1);
    expect(visiblePropertyRows(group, true)).toHaveLength(2);
    expect(formatDossier360Markdown(view)).toContain("[[entity:ent-1]]");
    expect(dossier360ExportFilename("case/1", "ent:1", "json")).toBe("dossier-360-case_1-ent_1.json");
    expect(createInitialDossier360State("ent-1").tab).toBe("properties");
  });

  it("prefers visible canonical selector rows and includes kind in the label", () => {
    const options = dossierSelectorOptions(
      [
        {
          id: "ent-absorbed",
          investigation_id: "case-1",
          seq: 2,
          kind: "hostname",
          value: "clear.example",
          label: "",
          notes: "",
          provenance: "collected",
          fields: [],
          source_ids: [],
          created_at: "2024-01-01T00:00:00Z",
          updated_at: "2024-01-01T00:00:00Z",
        },
      ],
      [
        {
          id: "ent-1",
          kind: "domain",
          label: "clear.example",
          value: "clear.example",
          marking: "tlp:clear",
          provenance: "collected",
          provenance_badge: "COL",
        },
      ],
    );
    expect(options).toEqual([{ id: "ent-1", label: "clear.example · domain" }]);
  });
});
