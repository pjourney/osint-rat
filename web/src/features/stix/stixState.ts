import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  StixImportCandidate,
  StixImportPreviewReport,
  StixIndicatorRow,
  StixPreviewReport,
} from "../../api/types";

export type StixStudioTab = "export" | "import";

export type StixStudioState = {
  tab: StixStudioTab;
  maxMarking: Marking;
  query: string;
  typeFilter: string;
  tlpFilter: string;
  preview: StixPreviewReport | null;
  importPayload: string;
  importPreview: StixImportPreviewReport | null;
  error: string | null;
  busy: boolean;
};

export const STIX_MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const STIX_SAMPLE_BUNDLE = `{
  "type": "bundle",
  "id": "bundle--stix-studio-sample",
  "spec_version": "2.1",
  "objects": [
    {
      "type": "marking-definition",
      "spec_version": "2.1",
      "id": "marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da",
      "created": "2017-01-20T00:00:00.000Z",
      "definition_type": "tlp",
      "name": "TLP:GREEN",
      "definition": { "tlp": "green" }
    },
    {
      "type": "domain-name",
      "spec_version": "2.1",
      "id": "domain-name--sample-1",
      "value": "fresh-stix.example",
      "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
    },
    {
      "type": "ipv4-addr",
      "spec_version": "2.1",
      "id": "ipv4-addr--sample-1",
      "value": "198.51.100.44",
      "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
    },
    {
      "type": "relationship",
      "spec_version": "2.1",
      "id": "relationship--sample-1",
      "relationship_type": "resolves-to",
      "source_ref": "domain-name--sample-1",
      "target_ref": "ipv4-addr--sample-1"
    },
    {
      "type": "campaign",
      "spec_version": "2.1",
      "id": "campaign--unsupported",
      "name": "Unsupported campaign (skipped)"
    }
  ]
}
`;

export function createInitialStixState(caseMarking: Marking = "tlp:clear"): StixStudioState {
  return {
    tab: "export",
    maxMarking: caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
    query: "",
    typeFilter: "all",
    tlpFilter: "all",
    preview: null,
    importPayload: STIX_SAMPLE_BUNDLE,
    importPreview: null,
    error: null,
    busy: false,
  };
}

export function checkJsonSyntax(text: string): { ok: true } | { ok: false; message: string } {
  const trimmed = text.trim();
  if (!trimmed) {
    return { ok: false, message: "STIX bundle JSON is empty" };
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return { ok: false, message: "STIX document must be a JSON object" };
    }
    return { ok: true };
  } catch (error) {
    const message = error instanceof Error ? error.message : "invalid JSON";
    return { ok: false, message: `STIX JSON is invalid: ${message}` };
  }
}

export function formatBundleJson(bundle: unknown): string {
  return `${JSON.stringify(bundle, null, 2)}\n`;
}

export function filterIndicatorRows(
  rows: readonly StixIndicatorRow[],
  query: string,
  typeFilter: string,
  tlpFilter: string,
): StixIndicatorRow[] {
  const needle = query.trim().toLowerCase();
  return rows.filter((row) => {
    if (typeFilter !== "all" && row.stix_type !== typeFilter) {
      return false;
    }
    if (tlpFilter !== "all" && row.marking !== tlpFilter) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = [
      row.stix_id,
      row.stix_type,
      row.name,
      row.pattern ?? "",
      row.value ?? "",
      row.marking,
      row.provenance,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function uniqueStixTypes(rows: readonly StixIndicatorRow[]): string[] {
  return [...new Set(rows.map((row) => row.stix_type))].sort((left, right) =>
    left.localeCompare(right),
  );
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatIndicatorsCsv(rows: readonly StixIndicatorRow[]): string {
  const headers = [
    "stix_id",
    "stix_type",
    "name",
    "pattern",
    "value",
    "marking",
    "entity_id",
    "provenance",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.stix_id,
        row.stix_type,
        row.name,
        row.pattern ?? "",
        row.value ?? "",
        row.marking,
        row.entity_id ?? "",
        row.provenance,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function downloadTextFile(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function downloadStixBundle(bundle: unknown, caseId: string): void {
  const slug = caseId.trim().replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 64) || "case";
  downloadTextFile(
    formatBundleJson(bundle),
    `${slug}-stix-2.1.json`,
    "application/stix+json;version=2.1",
  );
}

export function downloadIndicatorsCsv(
  rows: readonly StixIndicatorRow[],
  caseId: string,
): void {
  const slug = caseId.trim().replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 64) || "case";
  downloadTextFile(formatIndicatorsCsv(rows), `${slug}-stix-indicators.csv`, "text/csv; charset=utf-8");
}

export function importPreviewSummary(preview: StixImportPreviewReport): {
  candidates: number;
  newEntities: number;
  duplicates: number;
  relationships: number;
  skipped: number;
} {
  return {
    candidates: preview.candidates.length,
    newEntities: preview.candidates.filter((item) => item.status === "new").length,
    duplicates: preview.potential_duplicates.length,
    relationships: preview.relationships.filter((item) => !item.already_present).length,
    skipped: preview.skipped.length,
  };
}

export function groupImportConflicts(
  preview: StixImportPreviewReport,
): {
  duplicates: StixImportCandidate[];
  fresh: StixImportCandidate[];
} {
  return {
    duplicates: preview.candidates.filter((item) => item.potential_duplicate),
    fresh: preview.candidates.filter((item) => !item.potential_duplicate),
  };
}

export function canCommitStixPreview(preview: StixImportPreviewReport | null): boolean {
  if (!preview || !preview.zero_writeback) {
    return false;
  }
  if (preview.row_errors.length > 0) {
    return false;
  }
  const summary = importPreviewSummary(preview);
  return summary.newEntities > 0 || summary.relationships > 0;
}

export function acceptStixFileName(name: string): boolean {
  return name.trim().toLowerCase().endsWith(".json");
}

export function typeCountEntries(
  counts: Record<string, number> | undefined,
): Array<{ type: string; count: number }> {
  if (!counts) {
    return [];
  }
  return Object.entries(counts)
    .map(([type, count]) => ({ type, count }))
    .sort((left, right) => left.type.localeCompare(right.type));
}
