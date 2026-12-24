/** Pure helpers for the Audit Chain Explorer Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type { AuditStudioEvent, AuditStudioView } from "../../api/types";

export type AuditStudioUiState = {
  eventKind: string;
  actor: string;
  query: string;
  from: string;
  to: string;
  selectedSeq: number | null;
};

export function createInitialAuditStudioState(): AuditStudioUiState {
  return {
    eventKind: "all",
    actor: "all",
    query: "",
    from: "",
    to: "",
    selectedSeq: null,
  };
}

export function patchAuditStudioState(
  current: AuditStudioUiState,
  partial: Partial<AuditStudioUiState>,
): AuditStudioUiState {
  return { ...current, ...partial };
}

export function toRfc3339Start(date: string): string | undefined {
  const trimmed = date.trim();
  if (!trimmed) {
    return undefined;
  }
  if (trimmed.includes("T")) {
    return trimmed;
  }
  return `${trimmed}T00:00:00Z`;
}

export function toRfc3339End(date: string): string | undefined {
  const trimmed = date.trim();
  if (!trimmed) {
    return undefined;
  }
  if (trimmed.includes("T")) {
    return trimmed;
  }
  return `${trimmed}T23:59:59Z`;
}

export function shortHash(value: string, size = 10): string {
  const trimmed = value.trim();
  if (trimmed.length <= size) {
    return trimmed;
  }
  return `${trimmed.slice(0, size)}…`;
}

export function selectedAuditEvent(
  view: AuditStudioView | null,
  selectedSeq: number | null,
): AuditStudioEvent | null {
  if (!view || view.events.length === 0) {
    return null;
  }
  if (selectedSeq !== null) {
    return view.events.find((event) => event.seq === selectedSeq) ?? view.events[0] ?? null;
  }
  return view.events[0] ?? null;
}

export function maxBucketCount(view: AuditStudioView | null): number {
  if (!view) {
    return 0;
  }
  return view.summary.activity_buckets.reduce(
    (current, bucket) => Math.max(current, bucket.count),
    0,
  );
}

export function sortedCountEntries(
  counts: Record<string, number>,
): Array<{ key: string; count: number }> {
  return Object.entries(counts)
    .map(([key, count]) => ({ key, count }))
    .sort((left, right) => {
      if (right.count !== left.count) {
        return right.count - left.count;
      }
      return left.key.localeCompare(right.key);
    });
}

export function prettyJson(value: unknown): string {
  return `${JSON.stringify(value, null, 2)}\n`;
}

export function formatAuditCertificateJson(view: AuditStudioView): string {
  return prettyJson({
    kind: "os-int-audit-verification-certificate",
    investigation_id: view.investigation_id,
    marking_ceiling: view.marking_ceiling ?? null,
    passive_only: view.passive_only,
    zero_writeback: view.zero_writeback,
    tlp_enforced: view.tlp_enforced,
    chain_verification: view.chain_verification,
    summary: view.summary,
  });
}

export function escapeCsvField(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function formatAuditLedgerCsv(view: AuditStudioView): string {
  const header = [
    "seq",
    "timestamp",
    "event_kind",
    "actor",
    "reason",
    "target_id",
    "prev_hash",
    "event_hash",
    "chain_ok",
    "redacted_target",
    "summary",
  ];
  const rows = view.events.map((event) =>
    [
      String(event.seq),
      event.timestamp,
      event.event_kind,
      event.actor,
      event.reason,
      event.target_id ?? "",
      event.prev_hash,
      event.event_hash,
      event.chain_ok ? "true" : "false",
      event.redacted_target ? "true" : "false",
      event.summary,
    ]
      .map(escapeCsvField)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}${rows.length > 0 ? "\n" : ""}`;
}

export function formatAuditMarkdownReport(view: AuditStudioView): string {
  const chain = view.chain_verification;
  const status = chain.verified
    ? "CHAIN VERIFIED · SHA-256"
    : "CHAIN BREAK DETECTED";
  const lines = [
    "# Audit Verification Report",
    "",
    `- Investigation: \`${view.investigation_id}\``,
    `- Status: **${status}**`,
    `- Genesis: \`${chain.genesis_hash}\``,
    `- Tip: \`${chain.tip_hash}\``,
    `- Events: ${chain.verified_events}/${chain.total_events} verified`,
    `- Filtered ledger rows: ${view.summary.filtered_count}`,
    `- Unique actors: ${view.summary.unique_actors}`,
    `- Sensitive events: ${view.summary.sensitive_event_count}`,
    "",
  ];
  if (!chain.verified) {
    lines.push(
      `- First broken sequence: ${chain.first_broken_seq ?? "unknown"}`,
      `- Failure: ${chain.failure_reason ?? "unspecified"}`,
      "",
    );
  }
  lines.push("## Ledger", "");
  for (const event of view.events) {
    const redaction = event.redacted_target ? " · TLP redacted" : "";
    lines.push(
      `- L-${event.seq} · ${event.timestamp} · ${event.event_kind} · ${event.actor}${redaction}`,
      `  - ${event.summary}`,
      `  - \`${event.prev_hash}\` → \`${event.event_hash}\``,
    );
  }
  lines.push("");
  return lines.join("\n");
}

export function downloadAuditExport(
  filename: string,
  contents: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([contents], { type: contentType }),
    filename,
    contentType,
  });
}

export function auditExportFilename(
  investigationId: string,
  kind: "certificate" | "ledger" | "report",
): string {
  const safe = investigationId.replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 48) || "case";
  if (kind === "certificate") {
    return `os-int-audit-certificate-${safe}.json`;
  }
  if (kind === "ledger") {
    return `os-int-audit-ledger-${safe}.csv`;
  }
  return `os-int-audit-report-${safe}.md`;
}
