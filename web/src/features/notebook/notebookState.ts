/** Pure Investigator Notebook composer state. No network, storage, or randomness. */

export type NotebookCitationKind = "entity" | "evidence" | "hypothesis" | "link";

export type NotebookSection = {
  id: string;
  heading: string;
  body: string;
};

export type NotebookComposerState = {
  title: string;
  author: string;
  executiveSummary: string;
  sections: NotebookSection[];
  citeFilter: string;
  citeKind: NotebookCitationKind | "all";
  activeSectionId: string | null;
};

export type NotebookTemplateId =
  | "executive_intelligence_brief"
  | "entity_attribution_assessment"
  | "ach_findings_memorandum";

export const NOTEBOOK_TEMPLATES: ReadonlyArray<{
  id: NotebookTemplateId;
  label: string;
}> = [
  { id: "executive_intelligence_brief", label: "Executive Intelligence Brief" },
  { id: "entity_attribution_assessment", label: "Entity Attribution Assessment" },
  { id: "ach_findings_memorandum", label: "ACH Findings Memorandum" },
];

export const NOTEBOOK_PREVIEW_DEBOUNCE_MS = 280;

let sectionSeq = 0;

export function nextSectionId(existing: readonly NotebookSection[]): string {
  sectionSeq += 1;
  let candidate = `section-${existing.length + 1}`;
  const used = new Set(existing.map((section) => section.id));
  while (used.has(candidate)) {
    candidate = `section-${existing.length + 1}-${sectionSeq}`;
  }
  return candidate;
}

export function createInitialNotebookState(caseName: string): NotebookComposerState {
  return {
    title: `${caseName} — Investigator Notebook`,
    author: "",
    executiveSummary: "",
    sections: [
      {
        id: "section-1",
        heading: "Assessment",
        body: "",
      },
    ],
    citeFilter: "",
    citeKind: "all",
    activeSectionId: "section-1",
  };
}

export function applyNotebookTemplate(
  state: NotebookComposerState,
  templateId: NotebookTemplateId,
  caseName: string,
): NotebookComposerState {
  if (templateId === "executive_intelligence_brief") {
    return {
      ...state,
      title: `${caseName} — Executive Intelligence Brief`,
      executiveSummary:
        "Judgment: summarize the principal finding and confidence. Cite live ontology objects rather than pasting identifiers.",
      sections: [
        {
          id: "section-1",
          heading: "Key Judgments",
          body: "State the lead judgment and the evidence that supports it.",
        },
        {
          id: "section-2",
          heading: "Outlook",
          body: "Describe remaining gaps and recommended collection.",
        },
      ],
      activeSectionId: "section-1",
    };
  }
  if (templateId === "entity_attribution_assessment") {
    return {
      ...state,
      title: `${caseName} — Entity Attribution Assessment`,
      executiveSummary:
        "Attribution question: which actor or infrastructure is responsible, and how strongly is that supported?",
      sections: [
        {
          id: "section-1",
          heading: "Subject Entities",
          body: "Identify the entities under assessment and cite them from the case.",
        },
        {
          id: "section-2",
          heading: "Link Analysis",
          body: "Describe relationships that support or weaken attribution.",
        },
        {
          id: "section-3",
          heading: "Confidence",
          body: "Separate collected facts from analytical inference.",
        },
      ],
      activeSectionId: "section-1",
    };
  }
  return {
    ...state,
    title: `${caseName} — ACH Findings Memorandum`,
    executiveSummary:
      "Record which competing hypothesis is least inconsistent with the cited evidence.",
    sections: [
      {
        id: "section-1",
        heading: "Hypotheses",
        body: "List the competing hypotheses under consideration.",
      },
      {
        id: "section-2",
        heading: "Diagnostic Evidence",
        body: "Cite evidence that discriminates among the hypotheses.",
      },
      {
        id: "section-3",
        heading: "Findings",
        body: "State the ACH ranking and residual uncertainty.",
      },
    ],
    activeSectionId: "section-1",
  };
}

export function addNotebookSection(state: NotebookComposerState): NotebookComposerState {
  const id = nextSectionId(state.sections);
  return {
    ...state,
    sections: [
      ...state.sections,
      { id, heading: `Section ${state.sections.length + 1}`, body: "" },
    ],
    activeSectionId: id,
  };
}

export function removeNotebookSection(
  state: NotebookComposerState,
  sectionId: string,
): NotebookComposerState {
  const sections = state.sections.filter((section) => section.id !== sectionId);
  const activeSectionId =
    state.activeSectionId === sectionId ? (sections[0]?.id ?? null) : state.activeSectionId;
  return { ...state, sections, activeSectionId };
}

export function moveNotebookSection(
  state: NotebookComposerState,
  sectionId: string,
  direction: "up" | "down",
): NotebookComposerState {
  const index = state.sections.findIndex((section) => section.id === sectionId);
  if (index < 0) {
    return state;
  }
  const target = direction === "up" ? index - 1 : index + 1;
  if (target < 0 || target >= state.sections.length) {
    return state;
  }
  const sections = state.sections.slice();
  const current = sections[index];
  const swap = sections[target];
  if (!current || !swap) {
    return state;
  }
  sections[index] = swap;
  sections[target] = current;
  return { ...state, sections };
}

export function updateNotebookSection(
  state: NotebookComposerState,
  sectionId: string,
  patch: Partial<Pick<NotebookSection, "heading" | "body">>,
): NotebookComposerState {
  return {
    ...state,
    sections: state.sections.map((section) =>
      section.id === sectionId ? { ...section, ...patch } : section,
    ),
  };
}

export function citationToken(kind: NotebookCitationKind, id: string): string {
  return `[[${kind}:${id}]]`;
}

export function insertCitationToken(
  text: string,
  kind: NotebookCitationKind,
  id: string,
  caret: number = text.length,
): { text: string; caret: number } {
  const token = citationToken(kind, id);
  const index = Math.max(0, Math.min(caret, text.length));
  const prefix = text.slice(0, index);
  const suffix = text.slice(index);
  const needsSpaceBefore = prefix.length > 0 && !/\s$/.test(prefix);
  const needsSpaceAfter = suffix.length > 0 && !/^\s/.test(suffix);
  const inserted = `${needsSpaceBefore ? " " : ""}${token}${needsSpaceAfter ? " " : ""}`;
  return {
    text: `${prefix}${inserted}${suffix}`,
    caret: prefix.length + inserted.length,
  };
}

export function insertCitationIntoActiveTarget(
  state: NotebookComposerState,
  kind: NotebookCitationKind,
  id: string,
): NotebookComposerState {
  if (!state.activeSectionId) {
    const inserted = insertCitationToken(state.executiveSummary, kind, id);
    return { ...state, executiveSummary: inserted.text };
  }
  return {
    ...state,
    sections: state.sections.map((section) => {
      if (section.id !== state.activeSectionId) {
        return section;
      }
      return { ...section, body: insertCitationToken(section.body, kind, id).text };
    }),
  };
}

export function canPreviewNotebook(state: NotebookComposerState): boolean {
  return state.title.trim().length > 0;
}

export type NotebookPreviewRequest = {
  title: string;
  author?: string;
  executive_summary: string;
  sections: Array<{ id: string; heading: string; body: string }>;
  max_marking?: string;
  as_of?: string;
  known_at?: string;
  format?: "markdown" | "html" | "json";
};

export function buildNotebookPreviewRequest(
  state: NotebookComposerState,
  options: {
    maxMarking?: string;
    asOf?: string;
    knownAt?: string;
  } = {},
): NotebookPreviewRequest {
  const request: NotebookPreviewRequest = {
    title: state.title.trim(),
    executive_summary: state.executiveSummary,
    sections: state.sections.map((section) => ({
      id: section.id,
      heading: section.heading,
      body: section.body,
    })),
  };
  const author = state.author.trim();
  if (author) {
    request.author = author;
  }
  if (options.maxMarking) {
    request.max_marking = options.maxMarking;
  }
  const asOf = options.asOf?.trim();
  if (asOf) {
    request.as_of = asOf;
  }
  const knownAt = options.knownAt?.trim();
  if (knownAt && asOf) {
    request.known_at = knownAt;
  }
  return request;
}

export function buildNotebookExportRequest(
  state: NotebookComposerState,
  format: "markdown" | "html" | "json",
  options: {
    maxMarking?: string;
    asOf?: string;
    knownAt?: string;
  } = {},
): NotebookPreviewRequest {
  return {
    ...buildNotebookPreviewRequest(state, options),
    format,
  };
}
