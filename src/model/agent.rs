//! Questions sent to a local agent CLI, and the structured changes the agent may propose.
//!
//! A [`Proposal`] stays pending until the analyst accepts or rejects it. Accepting an
//! [`AgentAction::AddFinding`] writes a finding with provenance `agent`.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Timestamp;
use super::ids::{RefKind, ShortRef};
use super::job::JobStatus;

/// One question sent to an agent and its response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentRun {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    /// Runs in the same thread are follow-ups; earlier turns are included as context.
    pub thread_id: Uuid,
    pub page_id: Option<Uuid>,
    pub agent_name: String,
    pub program: String,
    /// Arguments as executed, with secrets redacted and large prompt text elided.
    pub args: Vec<String>,
    pub question: String,
    pub response: String,
    pub status: JobStatus,
    pub error: Option<String>,
    /// Short reference of the item highlighted when the question was asked (`E-4`).
    pub focus: Option<String>,
    /// The exact context pack sent to the agent, stored as an artifact.
    pub context_artifact_id: Option<Uuid>,
    pub job_id: Option<Uuid>,
    pub model: Option<String>,
    pub cost_usd: Option<f64>,
    pub created_at: Timestamp,
    pub finished_at: Option<Timestamp>,
}

impl AgentRun {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::AgentRun, self.seq)
    }
}

/// A structured change an agent proposes. Nothing is applied until the analyst accepts it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AgentAction {
    AddFinding {
        title: String,
        #[serde(default)]
        details: String,
        #[serde(default)]
        confidence: Option<String>,
        #[serde(default)]
        sources: Vec<String>,
    },
    AddNote {
        body: String,
    },
    CreatePage {
        title: String,
        #[serde(default, alias = "type")]
        page_type: Option<String>,
        #[serde(default)]
        target: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    LinkEntity {
        from: String,
        to: String,
        #[serde(alias = "relationship", alias = "kind")]
        relation: String,
        #[serde(default)]
        sources: Vec<String>,
    },
    RunCollector {
        collector: String,
        target: String,
    },
    GenerateReport {
        #[serde(default)]
        format: Option<String>,
    },
    /// Merge entities that are the same real-world thing. Accept is required.
    ProposeResolve {
        entities: Vec<String>,
        #[serde(default)]
        reason: String,
    },
    /// Split a previously resolved bag. Accept is required.
    ProposeUnresolve {
        entity: String,
        #[serde(default)]
        reason: String,
    },
    /// Run a bundled playbook. Accept is required; nested playbooks are refused.
    RunPlaybook {
        playbook: String,
    },
    /// Propose a templated finding from a playbook. Accept writes the finding.
    AssertFindingTemplate {
        title: String,
        #[serde(default)]
        details: String,
    },
    /// Propose a competing hypothesis. Accept is required; AI never writes silently.
    ProposeHypothesis {
        title: String,
        #[serde(default)]
        statement: String,
    },
}

impl AgentAction {
    pub fn name(&self) -> &'static str {
        match self {
            AgentAction::AddFinding { .. } => "ADD_FINDING",
            AgentAction::AddNote { .. } => "ADD_NOTE",
            AgentAction::CreatePage { .. } => "CREATE_PAGE",
            AgentAction::LinkEntity { .. } => "LINK_ENTITY",
            AgentAction::RunCollector { .. } => "RUN_COLLECTOR",
            AgentAction::GenerateReport { .. } => "GENERATE_REPORT",
            AgentAction::ProposeResolve { .. } => "PROPOSE_RESOLVE",
            AgentAction::ProposeUnresolve { .. } => "PROPOSE_UNRESOLVE",
            AgentAction::RunPlaybook { .. } => "RUN_PLAYBOOK",
            AgentAction::AssertFindingTemplate { .. } => "ASSERT_FINDING_TEMPLATE",
            AgentAction::ProposeHypothesis { .. } => "PROPOSE_HYPOTHESIS",
        }
    }

    /// Reserved Action kinds are catalogued and may be stored, but must not apply yet.
    /// Playbook Actions shipped in Phase 5 and are no longer reserved.
    pub fn is_reserved(&self) -> bool {
        false
    }

    /// A one-line human description used in proposal lists.
    pub fn summary(&self) -> String {
        self.summary_with(false)
    }

    /// Same as [`Self::summary`], with ASCII glyphs when `ascii` is set.
    pub fn summary_with(&self, ascii: bool) -> String {
        let run = if ascii { ">" } else { "▶" };
        let propose = if ascii { "*" } else { "◇" };
        match self {
            AgentAction::AddFinding { title, .. } => format!("+ Finding: {title}"),
            AgentAction::AddNote { body } => {
                let first_line = body.lines().next().unwrap_or_default();
                format!("+ Note: {first_line}")
            }
            AgentAction::CreatePage {
                title, page_type, ..
            } => format!(
                "+ Page: {title} ({})",
                page_type.as_deref().unwrap_or("generic")
            ),
            AgentAction::LinkEntity {
                from, to, relation, ..
            } => {
                format!("+ Link: {from} --{relation}--> {to}")
            }
            AgentAction::RunCollector { collector, target } => {
                format!("{run} Run collector {collector} on {target}")
            }
            AgentAction::GenerateReport { format } => {
                format!(
                    "{run} Generate {} report",
                    format.as_deref().unwrap_or("markdown")
                )
            }
            AgentAction::ProposeResolve { entities, reason } => {
                if entities.is_empty() {
                    if reason.is_empty() {
                        format!("{propose} Propose resolve (pending collect)")
                    } else {
                        format!("{propose} Propose resolve (pending collect): {reason}")
                    }
                } else {
                    format!("{propose} Propose resolve {}", entities.join(", "))
                }
            }
            AgentAction::ProposeUnresolve { entity, .. } => {
                format!("{propose} Propose unresolve {entity}")
            }
            AgentAction::RunPlaybook { playbook } => {
                format!("{propose} Run playbook {playbook}")
            }
            AgentAction::AssertFindingTemplate { title, .. } => {
                format!("{propose} Finding template: {title}")
            }
            AgentAction::ProposeHypothesis { title, .. } => {
                format!("{propose} Hypothesis: {title}")
            }
        }
    }

    /// Identity used to dedupe pending proposals: action name plus title/body.
    /// Watch `AddFinding` notices include a change digest in `details` so a later
    /// distinct change with the same observation count opens a new pending Action.
    pub fn identity_key(&self) -> (String, String) {
        let name = self.name().to_string();
        let body = match self {
            AgentAction::AddFinding { title, details, .. } => {
                format!("{title}\n{details}")
            }
            AgentAction::AssertFindingTemplate { title, details } => {
                format!("{title}\n{details}")
            }
            AgentAction::AddNote { body } => body.clone(),
            AgentAction::CreatePage { title, .. } => title.clone(),
            AgentAction::LinkEntity {
                from, to, relation, ..
            } => format!("{from}\n{relation}\n{to}"),
            AgentAction::RunCollector { collector, target } => format!("{collector}\n{target}"),
            AgentAction::GenerateReport { format } => format.as_deref().unwrap_or("").to_string(),
            AgentAction::ProposeResolve { entities, reason } => {
                format!("{}\n{reason}", entities.join(","))
            }
            AgentAction::ProposeUnresolve { entity, reason } => format!("{entity}\n{reason}"),
            AgentAction::RunPlaybook { playbook } => playbook.clone(),
            AgentAction::ProposeHypothesis { title, statement } => {
                format!("{title}\n{statement}")
            }
        };
        (name, body)
    }

    /// Source references cited by the proposal.
    pub fn cited_sources(&self) -> &[String] {
        match self {
            AgentAction::AddFinding { sources, .. } | AgentAction::LinkEntity { sources, .. } => {
                sources
            }
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    /// Could not be applied (unknown references, invalid target, ...).
    Invalid,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProposalStatus::Pending => "pending",
            ProposalStatus::Accepted => "accepted",
            ProposalStatus::Rejected => "rejected",
            ProposalStatus::Invalid => "invalid",
        }
    }

    pub fn parse(value: &str) -> ProposalStatus {
        match value {
            "accepted" => ProposalStatus::Accepted,
            "rejected" => ProposalStatus::Rejected,
            "invalid" => ProposalStatus::Invalid,
            _ => ProposalStatus::Pending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub agent_run_id: Uuid,
    pub seq: i64,
    pub action: AgentAction,
    pub status: ProposalStatus,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub decided_at: Option<Timestamp>,
    /// Who accepted or rejected the Action. Local user name for now; absent on pending rows
    /// and on archives exported before this field existed.
    #[serde(default)]
    pub decided_by: Option<String>,
}

impl Proposal {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::Proposal, self.seq)
    }
}

#[cfg(test)]
mod tests {
    use super::AgentAction;

    #[test]
    fn summary_glyphs_render_at_display_time() {
        let action = AgentAction::ProposeResolve {
            entities: vec!["E-1".into()],
            reason: String::new(),
        };
        assert!(action.summary().contains('◇'));
        assert!(action.summary_with(true).starts_with("* "));
        assert!(!action.summary_with(true).contains('◇'));
        let run = AgentAction::RunCollector {
            collector: "dns".into(),
            target: "example.com".into(),
        };
        assert!(run.summary().contains('▶'));
        assert!(run.summary_with(true).starts_with("> "));
        assert!(!run.summary_with(true).contains('▶'));
    }
}
