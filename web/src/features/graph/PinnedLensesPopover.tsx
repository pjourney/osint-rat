/** Pinned analytical lenses popover backed by SavedView envelopes. */

import { useCallback, useEffect, useState } from "react";
import { Pin } from "lucide-react";
import type { ApiClient } from "../../api/client";
import type { Marking } from "../../api/types";
import {
  formatLensCaption,
  listPinnedLenses,
  savedViewBodyFromLens,
  type GraphLensSnapshot,
  type PinnedLensRecord,
} from "./lensState";

type Props = {
  client: ApiClient;
  caseId: string;
  snapshot: GraphLensSnapshot;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onApply: (snapshot: GraphLensSnapshot, name: string) => void;
};

export function PinnedLensesPopover({
  client,
  caseId,
  snapshot,
  open,
  onOpenChange,
  onApply,
}: Props) {
  const [name, setName] = useState("");
  const [lenses, setLenses] = useState<PinnedLensRecord[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    setError(null);
    try {
      const page = await client.listViews(caseId);
      setLenses(listPinnedLenses(page.views));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to list pinned lenses");
    }
  }, [caseId, client]);

  useEffect(() => {
    if (!open) {
      return;
    }
    void refresh();
  }, [open, refresh]);

  const pinLens = async () => {
    const trimmed = name.trim();
    if (!trimmed) {
      setError("Lens name is required.");
      return;
    }
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const body = savedViewBodyFromLens(trimmed, snapshot, snapshot.tlpCeiling);
      await client.saveView(caseId, {
        name: body.name,
        query: body.query,
        description: body.description,
        default_max_marking: body.default_max_marking as Marking | undefined,
      });
      setName("");
      setStatus(`Pinned “${trimmed}”.`);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to pin lens");
    } finally {
      setBusy(false);
    }
  };

  const deleteLens = async (lensName: string) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      await client.deleteView(caseId, lensName);
      setStatus(`Deleted “${lensName}”.`);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to delete lens");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative" data-testid="pinned-lenses-popover-root">
      <button
        type="button"
        className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
        style={{
          borderColor: open ? "var(--accent)" : "var(--border)",
          background: open ? "var(--accent-soft)" : "var(--bg-2)",
          color: open ? "var(--text)" : "var(--text-muted)",
        }}
        onClick={() => onOpenChange(!open)}
        aria-expanded={open}
        data-testid="pinned-lenses-toggle"
      >
        <Pin size={13} />
        Lenses
      </button>
      {open && (
        <div
          className="absolute right-0 z-30 mt-1 w-[340px] rounded-[3px] border p-3 shadow-lg"
          style={{
            borderColor: "var(--border-strong)",
            background: "var(--bg-1)",
            color: "var(--text)",
          }}
          data-testid="pinned-lenses-popover"
          role="dialog"
          aria-label="Pinned analytical lenses"
        >
          <div className="text-[12px] font-semibold">Pinned Analytical Lenses</div>
          <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Persist layout, filters, TLP ceiling, and temporal stamps via Saved Views.
          </p>
          <div className="mt-2 rounded-[3px] border p-2 text-[10px] mono" style={{ borderColor: "var(--border)", color: "var(--text-muted)", background: "var(--bg-0)" }} data-testid="pinned-lenses-caption">
            {formatLensCaption(snapshot)}
          </div>
          <div className="mt-3 flex items-center gap-1.5">
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="Lens name"
              className="min-w-0 flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              data-testid="pinned-lenses-name"
            />
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
              disabled={busy}
              onClick={() => void pinLens()}
              data-testid="pinned-lenses-pin"
            >
              Pin Lens
            </button>
          </div>
          <ul className="mt-3 max-h-48 space-y-1.5 overflow-auto" data-testid="pinned-lenses-list">
            {lenses.length === 0 && (
              <li className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                No pinned lenses yet.
              </li>
            )}
            {lenses.map((lens) => (
              <li
                key={lens.view.id}
                className="flex items-start justify-between gap-2 rounded-[3px] border px-2 py-1.5"
                style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
                data-testid={`pinned-lens-row-${lens.name}`}
              >
                <div className="min-w-0">
                  <div className="truncate text-[11px] font-medium">{lens.name}</div>
                  <div className="truncate text-[10px] mono" style={{ color: "var(--text-faint)" }}>
                    {formatLensCaption(lens.snapshot)}
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                    style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                    disabled={busy}
                    onClick={() => {
                      onApply(lens.snapshot, lens.name);
                      setStatus(`Applied “${lens.name}”.`);
                    }}
                    data-testid={`pinned-lens-apply-${lens.name}`}
                  >
                    Apply
                  </button>
                  <button
                    type="button"
                    className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                    style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                    disabled={busy}
                    onClick={() => void deleteLens(lens.name)}
                    data-testid={`pinned-lens-delete-${lens.name}`}
                    aria-label={`Delete lens ${lens.name}`}
                  >
                    ×
                  </button>
                </div>
              </li>
            ))}
          </ul>
          {status && (
            <div className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="pinned-lenses-status">
              {status}
            </div>
          )}
          {error && (
            <div className="mt-2 text-[11px]" style={{ color: "var(--danger)" }} data-testid="pinned-lenses-error">
              {error}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
