/** Pure helpers for Entity Dossier 360 Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import { entityKindLabel } from "../../api/client";
import type {
  Dossier360EvidenceItem,
  Dossier360Neighbor,
  Dossier360PropertyGroup,
  Dossier360RelationshipGroup,
  Dossier360View,
  Entity,
} from "../../api/types";

export type Dossier360StudioTab =
  | "properties"
  | "relationships"
  | "evidence"
  | "context";

export type Dossier360UiState = {
  tab: Dossier360StudioTab;
  selectedEntityId: string | null;
  showHistorical: boolean;
  relationshipQuery: string;
  directionFilter: "all" | "outgoing" | "incoming";
  evidenceQuery: string;
  collectorFilter: string;
  natoFilter: string;
};

export const DOSSIER360_TABS: ReadonlyArray<{ id: Dossier360StudioTab; label: string }> = [
  { id: "properties", label: "Property Assertions & Conflicts" },
  { id: "relationships", label: "Typed Relationships" },
  { id: "evidence", label: "Evidence & Sources" },
  { id: "context", label: "Cross-Case, ACH, Alerts & Merges" },
];

export function createInitialDossier360State(selectedEntityId: string | null): Dossier360UiState {
  return {
    tab: "properties",
    selectedEntityId,
    showHistorical: false,
    relationshipQuery: "",
    directionFilter: "all",
    evidenceQuery: "",
    collectorFilter: "",
    natoFilter: "",
  };
}

export function patchDossier360State(
  current: Dossier360UiState,
  partial: Partial<Dossier360UiState>,
): Dossier360UiState {
  return { ...current, ...partial };
}

export function resolveDossierEntityId(
  selectedEntityId: string | null,
  uiEntityId: string | null,
  visibleIds: readonly string[],
): string | null {
  if (uiEntityId && visibleIds.includes(uiEntityId)) {
    return uiEntityId;
  }
  if (selectedEntityId && visibleIds.includes(selectedEntityId)) {
    return selectedEntityId;
  }
  return visibleIds[0] ?? selectedEntityId ?? uiEntityId;
}

export type Dossier360SelectorOption = {
  id: string;
  label: string;
};

export function dossierSelectorLabel(label: string, value: string, kind: string): string {
  const name = label.trim() || value.trim() || "unnamed";
  return `${name} · ${kind}`;
}

export function dossierSelectorOptions(
  entities: readonly Entity[],
  visibleEntities: readonly Dossier360Neighbor[] | null,
): Dossier360SelectorOption[] {
  if (visibleEntities && visibleEntities.length > 0) {
    return visibleEntities.map((entity) => ({
      id: entity.id,
      label: dossierSelectorLabel(entity.label, entity.value, entity.kind),
    }));
  }
  return entities.map((entity) => ({
    id: entity.id,
    label: dossierSelectorLabel(entity.label, entity.value, entityKindLabel(entity.kind)),
  }));
}

export function reliabilityWarning(posture: string): string | null {
  if (posture === "ai_only") {
    return "AI-only inference — verify against collected evidence before release.";
  }
  if (posture === "single_source") {
    return "Single-source claim — corroborate with an independent passive collector.";
  }
  return null;
}

export function filterRelationshipGroups(
  groups: readonly Dossier360RelationshipGroup[],
  query: string,
  direction: Dossier360UiState["directionFilter"],
): Dossier360RelationshipGroup[] {
  const needle = query.trim().toLowerCase();
  return groups
    .filter((group) => direction === "all" || group.direction === direction)
    .map((group) => ({
      ...group,
      links: group.links.filter((link) => {
        if (!needle) {
          return true;
        }
        const haystack = `${group.predicate} ${link.neighbor.label} ${link.neighbor.value}`.toLowerCase();
        return haystack.includes(needle);
      }),
    }))
    .filter((group) => group.links.length > 0);
}

export function filterEvidenceItems(
  items: readonly Dossier360EvidenceItem[],
  query: string,
  collector: string,
  nato: string,
): Dossier360EvidenceItem[] {
  const needle = query.trim().toLowerCase();
  return items.filter((item) => {
    if (collector && (item.collector ?? item.source) !== collector) {
      return false;
    }
    if (nato && (item.nato_grade ?? "") !== nato) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = `${item.reference} ${item.title} ${item.excerpt} ${item.source}`.toLowerCase();
    return haystack.includes(needle);
  });
}

export function visiblePropertyRows(
  group: Dossier360PropertyGroup,
  showHistorical: boolean,
): Dossier360PropertyGroup["active"] {
  return showHistorical ? [...group.active, ...group.historical] : group.active;
}

export function uniqueCollectors(items: readonly Dossier360EvidenceItem[]): string[] {
  return [...new Set(items.map((item) => item.collector ?? item.source))].sort();
}

export function uniqueNatoGrades(items: readonly Dossier360EvidenceItem[]): string[] {
  return [...new Set(items.map((item) => item.nato_grade).filter((grade): grade is string => Boolean(grade)))].sort();
}

export function formatDossier360Json(view: Dossier360View): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatDossier360Markdown(view: Dossier360View): string {
  const lines = [
    `# Entity Dossier 360 — ${view.identity.label}`,
    "",
    `- Case: ${view.case_name}`,
    `- Entity: ${view.citation.token}`,
    `- Kind: ${view.identity.kind}`,
    `- Marking: ${view.identity.marking}`,
    `- Provenance: ${view.identity.provenance_badge}`,
    `- Reliability: ${view.identity.reliability_posture}`,
    `- NATO best grade: ${view.identity.nato_best_grade ?? "ungraded"}`,
    `- Degree: in ${view.identity.in_degree} / out ${view.identity.out_degree} / total ${view.identity.total_degree}`,
    "",
    "## Citation",
    "",
    "```",
    view.citation.evidence_block,
    "```",
    "",
    "## Properties",
    "",
  ];
  for (const group of view.properties) {
    const conflict = group.has_conflict ? " **CONFLICT**" : "";
    lines.push(`- ${group.key}: ${group.canonical_value ?? "—"}${conflict}`);
  }
  lines.push("", "## Relationships", "");
  for (const group of view.relationships) {
    lines.push(`- ${group.direction} ${group.predicate}: ${group.links.length}`);
  }
  return `${lines.join("\n")}\n`;
}

export function dossier360ExportFilename(caseId: string, entityId: string, format: "json" | "md"): string {
  const safeCase = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  const safeEntity = entityId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `dossier-360-${safeCase}-${safeEntity}.${format}`;
}

export function downloadDossier360Export(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}
