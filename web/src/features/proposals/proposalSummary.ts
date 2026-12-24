import type { AgentAction, Proposal } from "../../api/types";

export function actionKind(action: AgentAction): string {
  return action.action;
}

export function actionSummary(action: AgentAction): string {
  switch (action.action) {
    case "ADD_FINDING":
      return `+ Finding: ${action.title}`;
    case "ADD_NOTE":
      return `+ Note: ${action.body.split("\n")[0] ?? ""}`;
    case "CREATE_PAGE":
      return `+ Page: ${action.title}`;
    case "LINK_ENTITY":
      return `+ Link: ${action.from} --${action.relation}--> ${action.to}`;
    case "RUN_COLLECTOR":
      return `Run collector ${action.collector} on ${action.target}`;
    case "GENERATE_REPORT":
      return `Generate ${action.format ?? "markdown"} report`;
    case "PROPOSE_RESOLVE":
      return `Propose resolve ${action.entities.join(", ")}`;
    case "PROPOSE_UNRESOLVE":
      return `Propose unresolve ${action.entity}`;
    case "RUN_PLAYBOOK":
      return `Run playbook ${action.playbook}`;
    case "ASSERT_FINDING_TEMPLATE":
      return `Finding template: ${action.title}`;
    case "PROPOSE_HYPOTHESIS":
      return `Hypothesis: ${action.title}`;
  }
}

export function actionPayloadLines(action: AgentAction): string[] {
  return JSON.stringify(action, null, 2).split("\n");
}

export function pendingCount(proposals: Proposal[]): number {
  return proposals.filter((item) => item.status === "pending").length;
}

export function proposalActor(proposal: Proposal): string {
  if (proposal.decided_by) {
    return proposal.decided_by;
  }
  return proposal.status === "pending" ? "pending" : "—";
}

/** AI proposals come from agent runs; API/playbook origins still need human approval. */
export function proposalProvenanceLabel(proposal: Proposal): "AI" | "ANL" {
  const kind = actionKind(proposal.action);
  if (kind === "ASSERT_FINDING_TEMPLATE") {
    return "ANL";
  }
  return "AI";
}
