/** Pure helpers for the Passive Collector & Sidecar Registry Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  CollectorCompatibilityRow,
  CollectorRegistryRow,
  CollectorStudioView,
  Marking,
  SidecarManifestValidationReport,
} from "../../api/types";

export type CollectorStudioTab = "catalog" | "policy" | "validator";

export type CollectorStudioUiState = {
  tab: CollectorStudioTab;
  search: string;
  kindFilter: string;
  tierFilter: "" | "built_in" | "custom_sidecar";
  maxMarking: Marking | "";
  manifestFormat: "toml" | "json";
  manifestText: string;
};

export const COLLECTOR_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const COLLECTOR_KIND_OPTIONS = [
  "domain",
  "ip",
  "url",
  "email",
  "repository",
  "file",
  "username",
  "asn",
] as const;

export const SAMPLE_PASSIVE_TOML = `[[collectors.external]]
id = "hello-batch"
label = "Hello batch"
description = "Example sidecar that emits an Evidence Batch"
program = "python3"
args = ["hello_batch.py", "--target", "{target}", "--kind", "{kind}"]
accepts = ["domain", "email"]
activity = "passive"
`;

export const SAMPLE_PASSIVE_JSON = `{
  "id": "hello-batch",
  "label": "Hello batch",
  "program": "python3",
  "args": ["hello_batch.py", "--target", "{target}", "--kind", "{kind}"],
  "accepts": ["domain", "email"],
  "activity": "passive"
}
`;

export const SAMPLE_ACTIVE_TOML = `[[collectors.external]]
id = "probe"
program = "probe"
args = ["{target}"]
accepts = ["domain"]
activity = "active"
`;

export const SAMPLE_ACTIVE_JSON = `{
  "id": "probe",
  "program": "probe",
  "args": ["{target}"],
  "accepts": ["domain"],
  "activity": "active"
}
`;

export function createInitialCollectorUiState(
  caseMarking: Marking = "unmarked",
): CollectorStudioUiState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    tab: "catalog",
    search: "",
    kindFilter: "",
    tierFilter: "",
    maxMarking,
    manifestFormat: "toml",
    manifestText: SAMPLE_PASSIVE_TOML,
  };
}

export function patchCollectorUiState(
  current: CollectorStudioUiState,
  partial: Partial<CollectorStudioUiState>,
): CollectorStudioUiState {
  return { ...current, ...partial };
}

export function filterCollectorRows(
  rows: readonly CollectorRegistryRow[],
  state: Pick<CollectorStudioUiState, "search" | "kindFilter" | "tierFilter">,
): CollectorRegistryRow[] {
  const query = state.search.trim().toLowerCase();
  const kind = state.kindFilter.trim().toLowerCase();
  return rows
    .filter((row) => (state.tierFilter ? row.source_tier === state.tierFilter : true))
    .filter((row) =>
      kind ? row.supported_entity_kinds.some((item) => item.toLowerCase() === kind) : true,
    )
    .filter((row) => {
      if (!query) {
        return true;
      }
      return (
        row.id.toLowerCase().includes(query) ||
        row.name.toLowerCase().includes(query) ||
        row.description.toLowerCase().includes(query) ||
        row.supported_entity_kinds.some((item) => item.toLowerCase().includes(query))
      );
    })
    .slice()
    .sort((left, right) => left.id.localeCompare(right.id));
}

export function filterCompatibilityRows(
  rows: readonly CollectorCompatibilityRow[],
  kindFilter: string,
): CollectorCompatibilityRow[] {
  const kind = kindFilter.trim().toLowerCase();
  return rows
    .filter((row) => (kind ? row.entity_kind.toLowerCase() === kind : true))
    .slice()
    .sort((left, right) => left.entity_kind.localeCompare(right.entity_kind));
}

export function uniqueCollectorKinds(rows: readonly CollectorRegistryRow[]): string[] {
  const kinds = new Set<string>();
  for (const row of rows) {
    for (const kind of row.supported_entity_kinds) {
      kinds.add(kind);
    }
  }
  return [...kinds].sort((left, right) => left.localeCompare(right));
}

export function safetyInvariantRows(view: CollectorStudioView | null): Array<{
  id: string;
  label: string;
  ok: boolean;
  detail: string;
}> {
  const safety = view?.safety;
  return [
    {
      id: "passive_only",
      label: "Passive-only built-ins",
      ok: safety?.passive_only === true,
      detail: "Every built-in collector is observation-only.",
    },
    {
      id: "active_tools_refused",
      label: "Active sidecars refused",
      ok: safety?.active_tools_refused === true,
      detail: "Manifests marked active are listed as refused and never run.",
    },
    {
      id: "no_shell_execution",
      label: "No shell execution",
      ok: safety?.no_shell_execution === true,
      detail: "Programs are argv-only. Shell wrappers are refused.",
    },
    {
      id: "provenance",
      label: "Provenance lock COL",
      ok: safety?.provenance_enforced === "collected",
      detail: "Collected observations stay provenance collected / badge COL.",
    },
    {
      id: "zero_writeback",
      label: "Zero writeback",
      ok: safety?.zero_writeback === true,
      detail: "Studio reads and dry-run validation never write SQLite.",
    },
    {
      id: "untrusted",
      label: "Untrusted collected data fencing",
      ok: true,
      detail: "Collected text is treated as data and fenced before agent display.",
    },
  ];
}

export function validationTone(
  report: SidecarManifestValidationReport | null,
): "idle" | "admitted" | "refused" {
  if (!report) {
    return "idle";
  }
  return report.admitted ? "admitted" : "refused";
}

function escapeCsvField(value: string | number | boolean | null | undefined): string {
  const text = value === null || value === undefined ? "" : String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatCollectorCatalogJson(rows: readonly CollectorRegistryRow[]): string {
  return `${JSON.stringify(rows, null, 2)}\n`;
}

export function formatCollectorCatalogCsv(rows: readonly CollectorRegistryRow[]): string {
  const headers = [
    "id",
    "name",
    "source_tier",
    "mode",
    "admitted",
    "provenance",
    "supported_entity_kinds",
    "offline_safe",
    "requires_api_key",
    "snapshot_count",
    "description",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.id,
        row.name,
        row.source_tier,
        row.mode,
        row.admitted,
        row.provenance,
        row.supported_entity_kinds.join("|"),
        row.offline_safe,
        row.requires_api_key,
        row.snapshot_count ?? "",
        row.description,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function collectorCatalogExportFilename(format: "csv" | "json"): string {
  return `collector-registry.${format}`;
}

export function downloadCollectorCatalogExport(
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

export function sampleManifestFor(
  format: "toml" | "json",
  kind: "passive" | "active",
): string {
  if (format === "json") {
    return kind === "passive" ? SAMPLE_PASSIVE_JSON : SAMPLE_ACTIVE_JSON;
  }
  return kind === "passive" ? SAMPLE_PASSIVE_TOML : SAMPLE_ACTIVE_TOML;
}
