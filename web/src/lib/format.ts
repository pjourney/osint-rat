import { entityKindLabel, fieldMap } from "../api/client";
import type { Entity } from "../api/types";

export function shortId(id: string, length = 8): string {
  return id.replace(/-/g, "").slice(0, length);
}

export function formatTimestamp(value: string | null | undefined): string {
  if (!value) {
    return "—";
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  return date.toISOString().replace("T", " ").replace(/\.\d{3}Z$/, "Z");
}

export function formatHash(hash: string | null | undefined, length = 12): string {
  if (!hash) {
    return "—";
  }
  if (hash === "GENESIS") {
    return "GENESIS";
  }
  return hash.length <= length ? hash : `${hash.slice(0, length)}…`;
}

export function entityDisplay(entity: Entity): string {
  const label = entity.label?.trim();
  return label || entity.value;
}

export function entityTags(entity: Entity): string[] {
  const fields = fieldMap(entity.fields);
  const raw = fields.tags ?? fields.tag ?? "";
  if (!raw.trim()) {
    return [];
  }
  return raw
    .split(/[,;]/)
    .map((part) => part.trim())
    .filter(Boolean);
}

export function kindOf(entity: Entity): string {
  return entityKindLabel(entity.kind);
}

export function debounce<T extends (...args: never[]) => void>(
  fn: T,
  waitMs: number,
): (...args: Parameters<T>) => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (...args: Parameters<T>) => {
    if (timer) {
      clearTimeout(timer);
    }
    timer = setTimeout(() => {
      fn(...args);
    }, waitMs);
  };
}

export function countByProvenance(
  items: Array<{ provenance: string }>,
): Record<"COL" | "EXT" | "ANL" | "AI", number> {
  const counts = { COL: 0, EXT: 0, ANL: 0, AI: 0 };
  for (const item of items) {
    switch (item.provenance) {
      case "collected":
        counts.COL += 1;
        break;
      case "external":
        counts.EXT += 1;
        break;
      case "analyst":
      case "analytical":
        counts.ANL += 1;
        break;
      case "agent":
        counts.AI += 1;
        break;
      default:
        break;
    }
  }
  return counts;
}
