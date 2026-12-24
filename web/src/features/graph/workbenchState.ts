/** Adapters from the composed Graph Workbench payload onto existing overlay reports. */

import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  GraphWorkbenchView,
} from "../../api/types";

export function workbenchCentrality(view: GraphWorkbenchView): CentralityReport {
  return {
    entities: view.nodes.map((node) => ({
      entity_id: node.id,
      reference: node.reference,
      kind: node.kind,
      value: node.value,
      label: node.label,
      degree: node.degree,
      pagerank: node.pagerank,
      betweenness: 0,
      core_number: 0,
    })),
    entity_count: view.node_count,
    edge_count: view.edge_count,
    max_core: 0,
    iterations: 0,
    converged: true,
  };
}

export function workbenchCommunities(view: GraphWorkbenchView): CommunityReport {
  return {
    communities: view.communities.map((community) => ({
      id: community.id,
      members: community.member_ids.map((entityId) => {
        const node = view.nodes.find((item) => item.id === entityId);
        return {
          entity_id: entityId,
          reference: node?.reference ?? entityId,
          kind: node?.kind ?? "unknown",
          value: node?.value ?? "",
          label: node?.label ?? "",
        };
      }),
      internal_edges: 0,
      external_edges: 0,
      conductance: 0,
    })),
    modularity: 0,
    entity_count: view.node_count,
    edge_count: view.edge_count,
    converged: true,
  };
}

export function workbenchBridges(view: GraphWorkbenchView): BridgesReport {
  return {
    bridges: view.edges
      .filter((edge) => edge.is_bridge)
      .map((edge) => ({
        relationship_id: edge.id,
        from_id: edge.from_id,
        to_id: edge.to_id,
        relationship_kind: edge.kind,
        split_sizes: [1, 1] as [number, number],
      })),
    articulation_points: view.nodes
      .filter((node) => node.is_articulation_point)
      .map((node) => ({
        entity_id: node.id,
        kind: node.kind,
        value: node.value,
        degree: node.degree,
        components_created: 2,
      })),
  };
}

export function downloadText(filename: string, contents: string, mime: string): void {
  const blob = new Blob([contents], { type: mime });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  URL.revokeObjectURL(url);
}
