import { describe, expect, it } from "vitest";
import type { Entity, Finding } from "../../api/types";
import { EMPTY_PINS, buildComposedDossier } from "./dossierBuilder";
import {
  escapeHtml,
  renderComposedHtml,
  renderComposedMarkdown,
} from "./dossierExport";

const CASE_ID = "22222222-2222-2222-2222-222222222222";
const XSS = `<script>alert(1)</script>`;
const CANARY = "CANARY_HTML_LEAK_77";

describe("escapeHtml", () => {
  it("escapes script, ampersand, and quotes", () => {
    expect(escapeHtml(`<script>alert(1)</script>`)).toBe(
      "&lt;script&gt;alert(1)&lt;/script&gt;",
    );
    expect(escapeHtml(`a & b`)).toBe("a &amp; b");
    expect(escapeHtml(`say "hi"`)).toBe("say &quot;hi&quot;");
    expect(escapeHtml(`it's`)).toBe("it&#39;s");
    expect(escapeHtml(`<img src=x onerror="alert('xss')">`)).toBe(
      "&lt;img src=x onerror=&quot;alert(&#39;xss&#39;)&quot;&gt;",
    );
  });
});

describe("composed exports", () => {
  const entities: Entity[] = [
    {
      id: "e1",
      investigation_id: CASE_ID,
      seq: 1,
      kind: "domain",
      value: XSS,
      label: `Host ${XSS}`,
      notes: "",
      provenance: "collected",
      fields: [["marking", "tlp:clear"]],
      source_ids: [],
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
    {
      id: "e-red",
      investigation_id: CASE_ID,
      seq: 2,
      kind: "domain",
      value: CANARY,
      label: CANARY,
      notes: "",
      provenance: "analyst",
      fields: [["marking", "tlp:red"]],
      source_ids: [],
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
  ];

  const findings: Finding[] = [
    {
      id: "f1",
      investigation_id: CASE_ID,
      seq: 1,
      title: `Finding ${XSS}`,
      details: `Details & "quotes" ${XSS}`,
      confidence: "high",
      provenance: "agent",
      source_ids: [],
      marking: "tlp:green",
      admiralty: "A1",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
  ];

  const dossier = buildComposedDossier({
    title: `Brief ${XSS}`,
    summary: `Summary & notes ${XSS}`,
    caseId: CASE_ID,
    caseName: "Example Corp",
    caseMarking: "tlp:clear",
    caseUpdatedAt: "2024-03-01T00:00:00Z",
    ceiling: "tlp:green",
    pins: {
      ...EMPTY_PINS,
      entities: ["e1", "e-red"],
      findings: ["f1"],
    },
    entities,
    findings,
    hypotheses: [],
    events: [],
    verify: {
      investigation_id: CASE_ID,
      name: "Example Corp",
      valid: false,
      entry_count: 2,
      head_hash: "deadbeef",
      first_broken_index: 1,
      error: "broken",
    },
  });

  it("markdown omits redacted bodies and preserves provenance badges", () => {
    const md = renderComposedMarkdown(dossier);
    expect(md).toContain("TLP:GREEN");
    expect(md).toContain("`AI`");
    expect(md).toContain("`COL`");
    expect(md).toContain("TAMPERED");
    expect(md).toContain("deadbeef");
    expect(md).toContain("Redaction Manifest");
    expect(md).toContain("E-2");
    expect(md).not.toContain(CANARY);
    expect(md).toContain(XSS);
  });

  it("html escapes untrusted fields and never leaks redacted canaries", () => {
    const html = renderComposedHtml(dossier);
    expect(html).not.toContain("<script>");
    expect(html).not.toContain(CANARY);
    expect(html).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(html).toContain("&amp;");
    expect(html).toContain("&quot;");
    expect(html).toContain("COL");
    expect(html).toContain("AI");
    expect(html).toContain("TAMPERED");
    expect(html).toContain("deadbeef");
    expect(html).not.toContain("cdn.");
    expect(html).not.toContain("<script src");
    expect(html).not.toContain("onclick=");
    expect(html).toContain("Bastion dossier");
    expect(html).not.toContain("os-int dossier");
  });

  it("repeated renders are byte-identical", () => {
    expect(renderComposedMarkdown(dossier)).toBe(renderComposedMarkdown(dossier));
    expect(renderComposedHtml(dossier)).toBe(renderComposedHtml(dossier));
  });
});
