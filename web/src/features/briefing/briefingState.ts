import { downloadDossierExportFile } from "../../api/client";
import type {
  DossierExportRequest,
  DossierExportView,
  DossierFormat,
  DossierRequest,
  DossierSection,
  IntelligenceDossierView,
  Marking,
} from "../../api/types";

export const BRIEFING_PREVIEW_DEBOUNCE_MS = 250;

export const BRIEFING_SECTIONS: ReadonlyArray<{
  id: DossierSection;
  label: string;
}> = [
  { id: "executive_summary", label: "Executive Summary" },
  { id: "key_entities", label: "Key Entities" },
  { id: "competing_hypotheses", label: "Competing Hypotheses" },
  { id: "corroboration_and_conflicts", label: "Corroboration & Conflicts" },
  { id: "timeline", label: "Timeline" },
  { id: "custody_attestation", label: "Custody Attestation" },
];

export const BRIEFING_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export type BriefingStudioState = {
  title: string;
  ceiling: Marking | "";
  sections: DossierSection[];
  focusEntityIds: string[];
  maxTimelineEvents: number | null;
  reason: string;
};

export function createInitialBriefingState(
  caseMarking: Marking,
  caseName: string,
): BriefingStudioState {
  const ceiling = caseMarking === "unmarked" ? "" : caseMarking;
  return {
    title: `${caseName} — Executive Intelligence Briefing`,
    ceiling,
    sections: BRIEFING_SECTIONS.map((section) => section.id),
    focusEntityIds: [],
    maxTimelineEvents: null,
    reason: "",
  };
}

export function orderedSections(
  sections: readonly DossierSection[],
): DossierSection[] {
  return BRIEFING_SECTIONS.map((section) => section.id).filter((id) =>
    sections.includes(id),
  );
}

export function toggleSection(
  sections: readonly DossierSection[],
  section: DossierSection,
): DossierSection[] {
  if (sections.includes(section)) {
    return orderedSections(sections.filter((item) => item !== section));
  }
  return orderedSections([...sections, section]);
}

export function toggleFocusEntity(
  focusEntityIds: readonly string[],
  entityId: string,
): string[] {
  if (focusEntityIds.includes(entityId)) {
    return focusEntityIds.filter((id) => id !== entityId);
  }
  return [...focusEntityIds, entityId];
}

export function canPreviewBriefing(options: {
  sections: readonly DossierSection[];
  busy: boolean;
}): boolean {
  if (options.busy) {
    return false;
  }
  return options.sections.length > 0;
}

export function canExportBriefing(options: {
  sections: readonly DossierSection[];
  reason: string;
  busy: boolean;
  preview: IntelligenceDossierView | null;
}): boolean {
  if (!canPreviewBriefing({ sections: options.sections, busy: options.busy })) {
    return false;
  }
  if (!options.preview) {
    return false;
  }
  return options.reason.trim().length > 0;
}

export function buildDossierPreviewRequest(
  state: BriefingStudioState,
): DossierRequest {
  const request: DossierRequest = {
    sections: orderedSections(state.sections),
    focus_entity_ids: [...state.focusEntityIds],
  };
  const title = state.title.trim();
  if (title) {
    request.title = title;
  }
  if (state.ceiling) {
    request.ceiling = state.ceiling;
  }
  if (state.maxTimelineEvents !== null) {
    request.max_timeline_events = state.maxTimelineEvents;
  }
  return request;
}

export function buildDossierExportRequest(
  state: BriefingStudioState,
  format: DossierFormat,
): DossierExportRequest {
  return {
    ...buildDossierPreviewRequest(state),
    format,
    reason: state.reason.trim(),
  };
}

export function downloadBriefingExport(exportView: DossierExportView): void {
  downloadDossierExportFile(exportView);
}
