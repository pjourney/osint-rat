import type {
  IngestCommitReport,
  IngestPreviewReport,
  Marking,
  StructuredIngestFormat,
  StructuredIngestRequest,
} from "../../api/types";

export type IngestProvenanceChoice = "external" | "analyst";

export type IngestStudioState = {
  format: StructuredIngestFormat;
  sourceLabel: string;
  provenance: IngestProvenanceChoice;
  defaultMarking: Marking;
  payload: string;
  preview: IngestPreviewReport | null;
  commit: IngestCommitReport | null;
  error: string | null;
  busy: boolean;
};

export const INGEST_MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const INGEST_FORMAT_OPTIONS: Array<{
  id: StructuredIngestFormat;
  label: string;
}> = [
  { id: "csv", label: "CSV" },
  { id: "json", label: "JSON" },
  { id: "stix", label: "STIX 2.1" },
];

const CSV_SAMPLE = `kind,value,label,marking,notes
domain,evil.example,Evil Domain,TLP:AMBER,Structured feed
ip,203.0.113.10,,TLP:GREEN,
email,ops@evil.example,,,
`;

const JSON_SAMPLE = `{
  "entities": [
    { "kind": "domain", "value": "evil.example", "label": "Evil Domain", "marking": "tlp:amber" },
    { "kind": "ip", "value": "203.0.113.10", "marking": "tlp:green" }
  ],
  "relationships": [
    {
      "from_kind": "domain",
      "from_value": "evil.example",
      "relation": "resolves_to",
      "to_kind": "ip",
      "to_value": "203.0.113.10"
    }
  ]
}
`;

const STIX_SAMPLE = `{
  "type": "bundle",
  "id": "bundle--sample-ingest",
  "objects": [
    { "type": "domain-name", "id": "domain-name--1", "value": "evil.example" },
    { "type": "ipv4-addr", "id": "ipv4-addr--1", "value": "203.0.113.10" },
    {
      "type": "relationship",
      "id": "relationship--1",
      "relationship_type": "resolves-to",
      "source_ref": "domain-name--1",
      "target_ref": "ipv4-addr--1"
    },
    { "type": "campaign", "id": "campaign--1", "name": "Unsupported (skipped)" }
  ]
}
`;

export function samplePayload(format: StructuredIngestFormat): string {
  switch (format) {
    case "csv":
      return CSV_SAMPLE;
    case "json":
      return JSON_SAMPLE;
    case "stix":
      return STIX_SAMPLE;
  }
}

export function createInitialIngestState(): IngestStudioState {
  return {
    format: "csv",
    sourceLabel: "",
    provenance: "external",
    defaultMarking: "tlp:clear",
    payload: samplePayload("csv"),
    preview: null,
    commit: null,
    error: null,
    busy: false,
  };
}

export function buildIngestRequest(state: IngestStudioState): StructuredIngestRequest {
  return {
    format: state.format,
    payload: state.payload,
    source_label: state.sourceLabel.trim(),
    provenance: state.provenance,
    default_marking: state.defaultMarking,
  };
}

export function canCommitPreview(preview: IngestPreviewReport | null): boolean {
  if (!preview) {
    return false;
  }
  if (preview.row_errors.length > 0) {
    return false;
  }
  const newLinks = preview.new_relationships.filter((item) => !item.already_present);
  return preview.new_entities.length > 0 || newLinks.length > 0;
}

export function previewSummary(preview: IngestPreviewReport): {
  newEntities: number;
  matchedExisting: number;
  newLinks: number;
  rowErrors: number;
  schemaWarnings: number;
} {
  return {
    newEntities: preview.new_entities.length,
    matchedExisting: preview.existing_entities.length,
    newLinks: preview.new_relationships.filter((item) => !item.already_present)
      .length,
    rowErrors: preview.row_errors.length,
    schemaWarnings: preview.schema_warnings.length,
  };
}

export function acceptLocalFileName(name: string): boolean {
  const lowered = name.trim().toLowerCase();
  return lowered.endsWith(".csv") || lowered.endsWith(".json");
}
