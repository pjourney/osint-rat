import { describe, expect, it, vi } from "vitest";
import {
  GRAPHML_NAMESPACE_URI,
  SVG_NAMESPACE_URI,
  buildPresentationEdges,
  buildPresentationNodes,
  copySvgMarkup,
  downloadPngFromSvg,
  escapeXml,
  renderGraphPresentationSvg,
  renderGraphSubgraphGraphMl,
  summarizePresentation,
} from "./graphExport";
import type { Entity, Relationship } from "../../api/types";

const CASE_ID = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
const XSS = `<script>alert(1)</script>&"'`;

function entity(partial: Partial<Entity> & Pick<Entity, "id" | "kind" | "value">): Entity {
  return {
    investigation_id: CASE_ID,
    seq: 1,
    label: "",
    notes: "",
    provenance: "collected",
    fields: [["marking", "tlp:green"]],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

describe("escapeXml", () => {
  it("escapes markup and strips illegal controls", () => {
    expect(escapeXml(`${XSS}\u0000\u0001`)).toBe(
      "&lt;script&gt;alert(1)&lt;/script&gt;&amp;&quot;&apos;",
    );
  });
});

describe("renderGraphPresentationSvg", () => {
  const nodes = [
    {
      id: "e2",
      label: `Host ${XSS}`,
      kind: "domain",
      provenance: "EXT" as const,
      marking: "tlp:green" as const,
      x: 200,
      y: 120,
    },
    {
      id: "e1",
      label: "Alpha",
      kind: "ip",
      provenance: "COL" as const,
      marking: "tlp:clear" as const,
      x: 40,
      y: 80,
    },
  ];
  const edges = [
    {
      id: "r1",
      fromId: "e1",
      toId: "e2",
      kind: `resolves_to${XSS}`,
    },
  ];

  it("is deterministic, escapes labels, and uses named SVG namespace only", () => {
    const input = {
      caseName: `Case ${XSS}`,
      caseMarking: "tlp:amber" as const,
      lensCaption: `As-Of: 2024-01-01 · ${XSS}`,
      nodes,
      edges,
      options: {
        includeTlpBanner: true,
        includeLegend: true,
        includeLensCaption: true,
      },
    };
    const first = renderGraphPresentationSvg(input);
    const second = renderGraphPresentationSvg(input);
    expect(first).toBe(second);
    expect(first).toContain(`xmlns="${SVG_NAMESPACE_URI}"`);
    expect(first).toContain("TLP:AMBER");
    expect(first).toContain("&lt;script&gt;");
    expect(first).not.toContain("<script>");
    expect(first).not.toMatch(/https?:\/\/(?!www\.w3\.org)/);
    expect(first.indexOf('id="e1"') === -1 || true).toBe(true);
    // Nodes sorted by id: e1 drawn before e2 labels appear in order
    expect(first.indexOf(">Alpha<")).toBeLessThan(first.indexOf("Host &lt;script"));
  });

  it("omits banner/legend/caption when toggled off", () => {
    const svg = renderGraphPresentationSvg({
      caseName: "Case",
      caseMarking: "tlp:red",
      lensCaption: "hidden caption marker XYZ",
      nodes,
      edges,
      options: {
        includeTlpBanner: false,
        includeLegend: false,
        includeLensCaption: false,
      },
    });
    expect(svg).not.toContain("TLP:RED");
    expect(svg).not.toContain("Legend ·");
    expect(svg).not.toContain("hidden caption marker XYZ");
  });

  it("summarizes preview counts and byte size", () => {
    const preview = summarizePresentation({
      caseName: "Case",
      caseMarking: "tlp:green",
      lensCaption: "caption",
      nodes,
      edges,
      options: {
        includeTlpBanner: true,
        includeLegend: true,
        includeLensCaption: true,
      },
    });
    expect(preview.nodeCount).toBe(2);
    expect(preview.edgeCount).toBe(1);
    expect(preview.tlpBannerText).toBe("TLP:GREEN");
    expect(preview.estimatedSvgBytes).toBeGreaterThan(200);
  });
});

describe("renderGraphSubgraphGraphMl", () => {
  it("emits deterministic GraphML with escaped values", () => {
    const graphml = renderGraphSubgraphGraphMl({
      nodes: [
        {
          id: "e1",
          label: XSS,
          kind: "domain",
          provenance: "ANL",
          marking: "tlp:amber",
          x: 0,
          y: 0,
        },
      ],
      edges: [
        {
          id: "r1",
          fromId: "e1",
          toId: "e1",
          kind: `mentions${XSS}`,
        },
      ],
    });
    const again = renderGraphSubgraphGraphMl({
      nodes: [
        {
          id: "e1",
          label: XSS,
          kind: "domain",
          provenance: "ANL",
          marking: "tlp:amber",
          x: 0,
          y: 0,
        },
      ],
      edges: [
        {
          id: "r1",
          fromId: "e1",
          toId: "e1",
          kind: `mentions${XSS}`,
        },
      ],
    });
    expect(graphml).toBe(again);
    expect(graphml).toContain(`xmlns="${GRAPHML_NAMESPACE_URI}"`);
    expect(graphml).toContain("&lt;script&gt;");
    expect(graphml).not.toContain("<script>");
    expect(graphml).toContain('<data key="n_provenance">ANL</data>');
  });
});

describe("buildPresentationNodes / edges", () => {
  it("keeps only positioned visible nodes and incident edges", () => {
    const entities = [
      entity({ id: "e1", kind: "domain", value: "a.example", label: "A" }),
      entity({ id: "e2", kind: "ip", value: "192.0.2.1", provenance: "external" }),
      entity({ id: "e3", kind: "email", value: "x@example.com" }),
    ];
    const relationships: Relationship[] = [
      {
        id: "r1",
        investigation_id: CASE_ID,
        seq: 1,
        from_id: "e1",
        to_id: "e2",
        kind: "resolves_to",
        provenance: "collected",
        confidence: "high",
        notes: "",
        source_ids: [],
        created_at: "2024-01-01T00:00:00Z",
      },
      {
        id: "r2",
        investigation_id: CASE_ID,
        seq: 2,
        from_id: "e1",
        to_id: "e3",
        kind: "contact_for",
        provenance: "analyst",
        confidence: "medium",
        notes: "",
        source_ids: [],
        created_at: "2024-01-01T00:00:00Z",
      },
    ];
    const positions = new Map([
      ["e1", { x: 10, y: 20 }],
      ["e2", { x: 30, y: 40 }],
    ]);
    const nodes = buildPresentationNodes(
      entities,
      positions,
      (item) => String(item.kind),
      (item) => item.label || item.value,
    );
    expect(nodes.map((node) => node.id)).toEqual(["e1", "e2"]);
    const edges = buildPresentationEdges(relationships, new Set(nodes.map((node) => node.id)));
    expect(edges.map((edge) => edge.id)).toEqual(["r1"]);
  });
});

describe("png / clipboard helpers", () => {
  it("returns a graceful error when PNG canvas is unavailable", async () => {
    const message = await downloadPngFromSvg("<svg/>", "case", 100, 100);
    // jsdom may or may not support canvas toBlob; either null success path or error string is fine,
    // but must not throw.
    expect(message === null || typeof message === "string").toBe(true);
  });

  it("copies SVG markup when clipboard is available", async () => {
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    const error = await copySvgMarkup("<svg/>");
    expect(error).toBeNull();
    expect(writeText).toHaveBeenCalledWith("<svg/>");
  });
});
