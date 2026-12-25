/** Offline Markdown / HTML dossier export (pure; XSS-safe escaping). */

import type { ComposedDossier, ComposedItem, DossierSectionKind } from "./dossierBuilder";
import {
  includedBySection,
  markingLabel,
  sectionLabel,
} from "./dossierBuilder";

/** Escape untrusted strings for HTML element/attribute content. */
export function escapeHtml(input: string): string {
  let out = "";
  for (const ch of input) {
    switch (ch) {
      case "&":
        out += "&amp;";
        break;
      case "<":
        out += "&lt;";
        break;
      case ">":
        out += "&gt;";
        break;
      case '"':
        out += "&quot;";
        break;
      case "'":
        out += "&#39;";
        break;
      default:
        out += ch;
    }
  }
  return out;
}

function safeFilenamePart(value: string): string {
  const trimmed = value.trim().replace(/[^a-zA-Z0-9._-]+/g, "-");
  return trimmed.slice(0, 64) || "dossier";
}

export function composedMarkdownFilename(dossier: ComposedDossier): string {
  return `${safeFilenamePart(dossier.caseName || dossier.caseId)}-composed.md`;
}

export function composedHtmlFilename(dossier: ComposedDossier): string {
  return `${safeFilenamePart(dossier.caseName || dossier.caseId)}-composed.html`;
}

function markdownItem(item: ComposedItem): string {
  const lines: string[] = [];
  lines.push(`### ${item.shortRef} — ${item.title}`);
  lines.push(
    `- Provenance: \`${item.provenanceBadge}\` · Marking: \`${markingLabel(item.marking)}\`` +
      (item.admiralty ? ` · Admiralty: \`${item.admiralty}\`` : ""),
  );
  if (item.achSummary) {
    lines.push(`- ACH: ${item.achSummary}`);
  }
  if (item.body.trim()) {
    lines.push("");
    lines.push(item.body);
  }
  lines.push("");
  return lines.join("\n");
}

/** Deterministic Markdown intelligence brief (marking-ceiling filtered). */
export function renderComposedMarkdown(dossier: ComposedDossier): string {
  const sections = includedBySection(dossier);
  const lines: string[] = [];
  lines.push(`# ${dossier.title}`);
  lines.push("");
  lines.push(`- Case: ${dossier.caseName} (\`${dossier.caseId}\`)`);
  lines.push(`- Case marking: \`${markingLabel(dossier.caseMarking)}\``);
  lines.push(`- Release ceiling: \`${markingLabel(dossier.ceiling)}\``);
  lines.push(`- Generated: ${dossier.generatedAt}`);
  lines.push(
    `- Audit chain: **${dossier.auditStatus}** · entries ${dossier.auditEntryCount}` +
      (dossier.auditHeadHash ? ` · head \`${dossier.auditHeadHash}\`` : ""),
  );
  lines.push("");
  if (dossier.summary.trim()) {
    lines.push("## Executive Summary");
    lines.push("");
    lines.push(dossier.summary.trim());
    lines.push("");
  }
  if (dossier.redacted.length > 0) {
    lines.push("## Redaction Manifest");
    lines.push("");
    lines.push(
      `${dossier.redacted.length} pinned item(s) excluded because their effective marking exceeds the release ceiling. Bodies are omitted.`,
    );
    lines.push("");
    lines.push("| Kind | Ref | Reason |");
    lines.push("| --- | --- | --- |");
    for (const entry of dossier.redacted) {
      lines.push(
        `| ${entry.kind} | ${entry.shortRef} | ${entry.reason} |`,
      );
    }
    lines.push("");
  }
  const order: DossierSectionKind[] = ["entity", "finding", "hypothesis", "event"];
  for (const kind of order) {
    const items = sections[kind];
    if (items.length === 0) {
      continue;
    }
    lines.push(`## ${sectionLabel(kind)}`);
    lines.push("");
    for (const item of items) {
      lines.push(markdownItem(item));
    }
  }
  lines.push("## Custody");
  lines.push("");
  lines.push(
    `SHA-256 audit chain: **${dossier.auditStatus}**` +
      (dossier.auditHeadHash ? ` · head \`${dossier.auditHeadHash}\`` : ""),
  );
  lines.push("");
  return lines.join("\n");
}

const INLINE_CSS = `body{margin:0;background:#0b0f14;color:#d7dee8;font:13px/1.45 "IBM Plex Sans",Segoe UI,Helvetica Neue,sans-serif}
@media print{body{background:#fff;color:#111}}
.wrap{max-width:920px;margin:0 auto;padding:28px 20px 48px}
header.case{border-bottom:1px solid #242f3d;padding-bottom:16px;margin-bottom:20px}
h1{font-size:22px;margin:0 0 8px;letter-spacing:-0.02em}
h2{font-size:14px;text-transform:uppercase;letter-spacing:0.12em;color:#8b98a8;margin:28px 0 10px}
h3{font-size:14px;margin:0 0 6px}
.meta{color:#8b98a8;font-size:12px}
.badge{display:inline-block;padding:1px 6px;border:1px solid #314053;border-radius:2px;font:11px/1.4 ui-monospace,Menlo,Consolas,monospace}
.banner{border:1px solid #a66321;background:rgba(166,99,33,0.12);padding:10px 12px;border-radius:3px;margin:12px 0}
.banner table{width:100%;border-collapse:collapse;margin-top:8px;font-size:12px}
.banner th,.banner td{text-align:left;padding:4px 6px;border-top:1px solid #314053}
article{border:1px solid #242f3d;border-radius:3px;padding:12px;margin:8px 0;background:#11161d}
.custody{margin-top:28px;padding-top:12px;border-top:1px solid #242f3d;font:12px/1.4 ui-monospace,Menlo,Consolas,monospace;color:#8b98a8}
.summary{white-space:pre-wrap}`;

function htmlItem(item: ComposedItem): string {
  const parts: string[] = [];
  parts.push("<article>");
  parts.push(
    `<h3>${escapeHtml(item.shortRef)} — ${escapeHtml(item.title)}</h3>`,
  );
  parts.push(
    `<p class="meta"><span class="badge">${escapeHtml(item.provenanceBadge)}</span> · ${escapeHtml(markingLabel(item.marking))}` +
      (item.admiralty
        ? ` · Admiralty ${escapeHtml(item.admiralty)}`
        : "") +
      "</p>",
  );
  if (item.achSummary) {
    parts.push(`<p class="meta">ACH: ${escapeHtml(item.achSummary)}</p>`);
  }
  if (item.body.trim()) {
    parts.push(`<p class="summary">${escapeHtml(item.body)}</p>`);
  }
  parts.push("</article>");
  return parts.join("\n");
}

/** Self-contained offline HTML dossier (no external assets, no inline JS). */
export function renderComposedHtml(dossier: ComposedDossier): string {
  const sections = includedBySection(dossier);
  const parts: string[] = [];
  parts.push("<!DOCTYPE html>");
  parts.push('<html lang="en">');
  parts.push("<head>");
  parts.push('<meta charset="utf-8">');
  parts.push(
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
  );
  parts.push(`<title>${escapeHtml(dossier.title)} — Bastion dossier</title>`);
  parts.push(`<style>\n${INLINE_CSS}\n</style>`);
  parts.push("</head>");
  parts.push("<body>");
  parts.push('<div class="wrap">');
  parts.push('<header class="case">');
  parts.push(`<h1>${escapeHtml(dossier.title)}</h1>`);
  parts.push(
    `<p class="meta"><span class="badge">${escapeHtml(markingLabel(dossier.ceiling))}</span> ceiling · case ${escapeHtml(markingLabel(dossier.caseMarking))} · <time>${escapeHtml(dossier.generatedAt)}</time></p>`,
  );
  parts.push(
    `<p class="meta">${escapeHtml(dossier.caseName)} · ${escapeHtml(dossier.caseId)}</p>`,
  );
  parts.push("</header>");
  if (dossier.summary.trim()) {
    parts.push("<section>");
    parts.push("<h2>Executive Summary</h2>");
    parts.push(`<p class="summary">${escapeHtml(dossier.summary.trim())}</p>`);
    parts.push("</section>");
  }
  if (dossier.redacted.length > 0) {
    parts.push('<section class="banner">');
    parts.push(
      `<strong>Redaction manifest:</strong> ${dossier.redacted.length} pinned item(s) excluded (bodies omitted).`,
    );
    parts.push("<table><thead><tr><th>Kind</th><th>Ref</th><th>Reason</th></tr></thead><tbody>");
    for (const entry of dossier.redacted) {
      parts.push(
        `<tr><td>${escapeHtml(entry.kind)}</td><td>${escapeHtml(entry.shortRef)}</td><td>${escapeHtml(entry.reason)}</td></tr>`,
      );
    }
    parts.push("</tbody></table>");
    parts.push("</section>");
  }
  const order: DossierSectionKind[] = ["entity", "finding", "hypothesis", "event"];
  for (const kind of order) {
    const items = sections[kind];
    if (items.length === 0) {
      continue;
    }
    parts.push("<section>");
    parts.push(`<h2>${escapeHtml(sectionLabel(kind))}</h2>`);
    for (const item of items) {
      parts.push(htmlItem(item));
    }
    parts.push("</section>");
  }
  parts.push('<footer class="custody">');
  parts.push(
    `SHA-256 audit chain: ${escapeHtml(dossier.auditStatus)} · entries ${dossier.auditEntryCount}` +
      (dossier.auditHeadHash
        ? ` · head ${escapeHtml(dossier.auditHeadHash)}`
        : ""),
  );
  parts.push("</footer>");
  parts.push("</div>");
  parts.push("</body>");
  parts.push("</html>");
  return parts.join("\n");
}

/** Trigger a browser download from an in-memory text blob. */
export function downloadTextFile(
  filename: string,
  content: string,
  mime: string,
): void {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.rel = "noopener";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}
