import { triggerBlobDownload } from "../../api/client";
import type {
  CustodyAuditEntryView,
  CustodyAuditReportView,
  CustodyReleaseFormat,
  CustodyReleaseRequest,
  CustodyVerifyRequest,
  ExportDownload,
  Marking,
  ReleaseExportView,
  ReleaseObjectCounts,
  ReleasePreviewView,
  SignatureVerifyView,
} from "../../api/types";

export type CustodyChainStatus = "VERIFIED" | "BROKEN" | "UNKNOWN";

export type SignatureVerifyStatus = "VERIFIED" | "INVALID" | "UNKNOWN";

export type CustodyStudioState = {
  ceiling: Marking;
  format: CustodyReleaseFormat;
  reason: string;
  filter: string;
  verifyPayload: string;
  verifyPublicKey: string;
};

export const CUSTODY_MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const CUSTODY_FORMAT_OPTIONS: Array<{
  id: CustodyReleaseFormat;
  label: string;
}> = [
  { id: "json", label: "JSON archive" },
  { id: "stix", label: "STIX 2.1" },
  { id: "graphml", label: "GraphML" },
  { id: "csv", label: "CSV bundle" },
  { id: "html", label: "Offline HTML dossier" },
];

const COUNT_KEYS: Array<keyof ReleaseObjectCounts> = [
  "entities",
  "relationships",
  "evidence",
  "findings",
  "property_assertions",
  "audit_entries",
];

export function createInitialCustodyState(caseMarking: Marking): CustodyStudioState {
  const ceiling = caseMarking === "unmarked" ? "tlp:clear" : caseMarking;
  return {
    ceiling,
    format: "json",
    reason: "",
    filter: "",
    verifyPayload: "",
    verifyPublicKey: "",
  };
}

export function chainStatusBadge(
  report: CustodyAuditReportView | null,
): CustodyChainStatus {
  if (!report) {
    return "UNKNOWN";
  }
  return report.valid ? "VERIFIED" : "BROKEN";
}

export function signatureVerifyStatus(
  result: SignatureVerifyView | null,
): SignatureVerifyStatus {
  if (!result) {
    return "UNKNOWN";
  }
  return result.valid ? "VERIFIED" : "INVALID";
}

export function filterAuditEntries(
  entries: CustodyAuditEntryView[],
  filter: string,
): CustodyAuditEntryView[] {
  const needle = filter.trim().toLowerCase();
  if (!needle) {
    return entries;
  }
  return entries.filter((entry) => {
    const haystack = [
      entry.action,
      entry.actor,
      entry.summary,
      entry.prev_hash,
      entry.entry_hash,
      String(entry.seq),
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function buildCustodyReleaseRequest(
  state: CustodyStudioState,
): Pick<CustodyReleaseRequest, "ceiling" | "format"> {
  return {
    ceiling: state.ceiling,
    format: state.format,
  };
}

export function buildCustodyExportRequest(
  state: CustodyStudioState,
): CustodyReleaseRequest {
  return {
    ceiling: state.ceiling,
    format: state.format,
    reason: state.reason.trim(),
  };
}

export function canExportCustodyRelease(options: {
  audit: CustodyAuditReportView | null;
  preview: ReleasePreviewView | null;
  reason: string;
  busy: boolean;
}): boolean {
  if (options.busy) {
    return false;
  }
  if (!options.audit?.valid) {
    return false;
  }
  if (!options.preview || options.preview.case_exceeds_ceiling) {
    return false;
  }
  return options.reason.trim().length > 0;
}

export function canPreviewCustodyRelease(options: {
  audit: CustodyAuditReportView | null;
  busy: boolean;
}): boolean {
  if (options.busy) {
    return false;
  }
  return options.audit?.valid === true;
}

export function releaseCountsTotal(counts: ReleaseObjectCounts): number {
  let total = 0;
  for (const key of COUNT_KEYS) {
    total += counts[key];
  }
  return total;
}

export function buildExportDownloadFromRelease(
  exportView: ReleaseExportView,
): ExportDownload {
  return {
    blob: new Blob([exportView.payload], { type: exportView.content_type }),
    filename: exportView.filename,
    contentType: exportView.content_type,
    redaction: exportView.redaction_summary,
  };
}

/** In-memory Blob download only — revokes object URL after click. */
export function downloadCustodyReleaseBundle(exportView: ReleaseExportView): void {
  const download: ExportDownload = buildExportDownloadFromRelease(exportView);
  triggerBlobDownload(download);
}

export function buildCustodyVerifyRequest(
  state: CustodyStudioState,
): CustodyVerifyRequest | { error: string } {
  const public_key = state.verifyPublicKey.trim();
  if (!public_key) {
    return { error: "Public key is required" };
  }
  const payloadText = state.verifyPayload.trim();
  if (!payloadText) {
    return { error: "Paste signed JSON or upload a local attestation file" };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(payloadText) as unknown;
  } catch {
    return { error: "Verifier input must be valid JSON" };
  }
  if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) {
    const record = parsed as Record<string, unknown>;
    if ("signature" in record || "signed_payload" in record || "algorithm" in record) {
      return { attestation: parsed, public_key };
    }
    if ("payload" in record && typeof record.payload === "string") {
      const signature_hex =
        typeof record.signature_hex === "string" ? record.signature_hex : undefined;
      return {
        payload: record.payload,
        signature_hex,
        public_key,
      };
    }
  }
  return { attestation: parsed, public_key };
}

export function acceptVerifyLocalFileName(name: string): boolean {
  const lowered = name.trim().toLowerCase();
  return lowered.endsWith(".json");
}