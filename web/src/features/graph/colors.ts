/** Entity-kind and overlay color tokens for the Gotham graph canvas. */

const KIND_COLORS: Record<string, string> = {
  domain: "#5b91e0",
  ip: "#3d9b6a",
  email: "#d4923c",
  person: "#c9a0dc",
  organization: "#8f79e3",
  url: "#5bc0de",
  phone: "#e07a5f",
  username: "#81b29a",
  certificate: "#f2cc8f",
  asn: "#e9c46a",
  hash: "#adb5bd",
  file: "#90a4ae",
  host: "#4db6ac",
  network: "#64b5f6",
};

const COMMUNITY_PALETTE: string[] = [
  "#5b91e0",
  "#3d9b6a",
  "#d4923c",
  "#8f79e3",
  "#e07a5f",
  "#4db6ac",
  "#c9a0dc",
  "#e9c46a",
  "#81b29a",
  "#f2cc8f",
  "#64b5f6",
  "#ef9a9a",
];

export const GRAPH_COLORS = {
  bridge: "#ff8a65",
  articulation: "#ff7043",
  path: "#42a5f5",
  pathEdge: "#64b5f6",
  added: "#34d399",
  removed: "#fb7185",
  retained: "#64748b",
  hover: "#e2e8f0",
  selected: "#93c5fd",
  edge: "#314053",
  edgeLabel: "#5f6b7a",
  arrow: "#8b98a8",
  suggested: "#7a8fa6",
  suggestedActive: "#a8c0d8",
} as const;

export function kindColor(kind: string): string {
  const key = kind.trim().toLowerCase();
  return KIND_COLORS[key] ?? "#8b98a8";
}

export function communityColor(communityId: number): string {
  const index = ((communityId % COMMUNITY_PALETTE.length) + COMMUNITY_PALETTE.length) % COMMUNITY_PALETTE.length;
  return COMMUNITY_PALETTE[index] ?? "#8b98a8";
}
