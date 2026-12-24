//! AI Proposal & Analyst Review Queue Studio views.
//!
//! Pure: no SQLite. Callers apply marking-ceiling redaction before invoking
//! [`build_proposal_studio`] so TLP ceilings never leak hidden entity names,
//! properties, or evidence snippets. Building a studio view never mutates
//! canonical case entities, relationships, or assertions.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::agent::{AgentAction, Proposal, ProposalStatus};
use super::audit::AuditKind;
use super::common::{Confidence, Provenance, Timestamp};
use super::entity::Entity;
use super::ids::{RefKind, ShortRef};
use super::marking::Marking;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::workspace::InvestigationData;

/// Maximum proposal ids accepted by one batch decision.
pub const MAX_BATCH_DECIDE: usize = 100;

/// Studio kind taxonomy derived from [`AgentAction`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStudioKind {
    Finding,
    Relationship,
    Entity,
    Hypothesis,
    Note,
    Page,
    Job,
    PropertyAssertion,
}

impl ProposalStudioKind {
    pub const ALL: [ProposalStudioKind; 8] = [
        ProposalStudioKind::Finding,
        ProposalStudioKind::Relationship,
        ProposalStudioKind::Entity,
        ProposalStudioKind::Hypothesis,
        ProposalStudioKind::Note,
        ProposalStudioKind::Page,
        ProposalStudioKind::Job,
        ProposalStudioKind::PropertyAssertion,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProposalStudioKind::Finding => "finding",
            ProposalStudioKind::Relationship => "relationship",
            ProposalStudioKind::Entity => "entity",
            ProposalStudioKind::Hypothesis => "hypothesis",
            ProposalStudioKind::Note => "note",
            ProposalStudioKind::Page => "page",
            ProposalStudioKind::Job => "job",
            ProposalStudioKind::PropertyAssertion => "property_assertion",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "finding" | "findings" | "add_finding" | "assert_finding_template" => {
                Ok(ProposalStudioKind::Finding)
            }
            "relationship" | "relationships" | "link" | "links" | "link_entity" => {
                Ok(ProposalStudioKind::Relationship)
            }
            "entity" | "entities" | "merge" | "resolve" | "propose_resolve"
            | "propose_unresolve" => Ok(ProposalStudioKind::Entity),
            "hypothesis" | "hypotheses" | "propose_hypothesis" => {
                Ok(ProposalStudioKind::Hypothesis)
            }
            "note" | "notes" | "add_note" => Ok(ProposalStudioKind::Note),
            "page" | "pages" | "create_page" => Ok(ProposalStudioKind::Page),
            "job" | "jobs" | "run_collector" | "generate_report" | "run_playbook" => {
                Ok(ProposalStudioKind::Job)
            }
            "property_assertion" | "property_assertions" | "assertion" | "assertions" => {
                Ok(ProposalStudioKind::PropertyAssertion)
            }
            other => Err(format!("unknown proposal kind {other:?}")),
        }
    }

    pub fn from_action(action: &AgentAction) -> Self {
        match action {
            AgentAction::AddFinding { .. } | AgentAction::AssertFindingTemplate { .. } => {
                ProposalStudioKind::Finding
            }
            AgentAction::LinkEntity { .. } => ProposalStudioKind::Relationship,
            AgentAction::ProposeResolve { .. } | AgentAction::ProposeUnresolve { .. } => {
                ProposalStudioKind::Entity
            }
            AgentAction::ProposeHypothesis { .. } => ProposalStudioKind::Hypothesis,
            AgentAction::AddNote { .. } => ProposalStudioKind::Note,
            AgentAction::CreatePage { .. } => ProposalStudioKind::Page,
            AgentAction::RunCollector { .. }
            | AgentAction::GenerateReport { .. }
            | AgentAction::RunPlaybook { .. } => ProposalStudioKind::Job,
        }
    }
}

/// Status filter accepted by the studio endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStudioStatusFilter {
    Pending,
    Approved,
    Rejected,
    All,
}

impl ProposalStudioStatusFilter {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pending" => Ok(ProposalStudioStatusFilter::Pending),
            "approved" | "accepted" => Ok(ProposalStudioStatusFilter::Approved),
            "rejected" => Ok(ProposalStudioStatusFilter::Rejected),
            "all" => Ok(ProposalStudioStatusFilter::All),
            other => Err(format!(
                "unknown proposal status {other:?}; use pending, approved, rejected, or all"
            )),
        }
    }

    fn matches(self, status: ProposalStatus) -> bool {
        match self {
            ProposalStudioStatusFilter::All => true,
            ProposalStudioStatusFilter::Pending => status == ProposalStatus::Pending,
            ProposalStudioStatusFilter::Approved => status == ProposalStatus::Accepted,
            ProposalStudioStatusFilter::Rejected => status == ProposalStatus::Rejected,
        }
    }
}

/// Query options for [`build_proposal_studio`].
#[derive(Clone, Debug, PartialEq)]
pub struct ProposalStudioOptions {
    pub max_marking: Option<Marking>,
    pub status: ProposalStudioStatusFilter,
    pub kind: Option<ProposalStudioKind>,
    pub min_confidence: Option<f64>,
}

impl Default for ProposalStudioOptions {
    fn default() -> Self {
        Self {
            max_marking: None,
            status: ProposalStudioStatusFilter::All,
            kind: None,
            min_confidence: None,
        }
    }
}

/// Parse `min_confidence` query values. Must be a finite number in `[0.0, 1.0]`.
pub fn parse_min_confidence(raw: Option<&str>) -> Result<Option<f64>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed
        .parse()
        .map_err(|_| format!("invalid min_confidence {trimmed:?}"))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err("min_confidence must be a finite number in [0.0, 1.0]".into());
    }
    Ok(Some(value))
}

/// KPI strip for the review queue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProposalStudioKpis {
    pub pending: u64,
    pub approved: u64,
    pub rejected: u64,
    pub invalid: u64,
    pub by_kind: BTreeMap<String, u64>,
    pub average_confidence: f64,
    pub redacted_count: u64,
    pub zero_silent_writeback: bool,
    pub ai_never_relabelled_col: bool,
}

/// One structured field in a before/after preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalDiffField {
    pub field: String,
    pub value: String,
    pub change: String,
}

/// Current case state versus what approving the proposal would write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalDiffPreview {
    pub summary: String,
    pub before: Vec<ProposalDiffField>,
    pub after: Vec<ProposalDiffField>,
    pub writes_on_approve: bool,
}

/// Supporting evidence citation visible under the TLP ceiling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalEvidenceRef {
    pub kind: String,
    pub id: Uuid,
    pub reference: String,
    pub label: String,
    pub marking: Marking,
}

/// Enriched proposal card. Never includes withheld records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProposalStudioCard {
    pub id: Uuid,
    pub short_ref: String,
    pub kind: ProposalStudioKind,
    pub action: String,
    pub status: ProposalStatus,
    pub studio_status: String,
    pub provenance_badge: String,
    pub provenance: Provenance,
    pub confidence: f64,
    pub confidence_label: String,
    pub marking: Marking,
    pub created_at: Timestamp,
    pub decided_at: Option<Timestamp>,
    pub decided_by: Option<String>,
    pub rationale: Option<String>,
    pub summary: String,
    pub diff: ProposalDiffPreview,
    pub evidence: Vec<ProposalEvidenceRef>,
    pub target_entity_ids: Vec<Uuid>,
    pub error: Option<String>,
}

/// Full studio payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProposalStudioView {
    pub investigation_id: Uuid,
    pub max_marking: Option<Marking>,
    pub kpis: ProposalStudioKpis,
    pub proposals: Vec<ProposalStudioCard>,
    pub audit: Vec<ProposalStudioAuditRow>,
}

/// Read-only decided-proposal audit row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProposalStudioAuditRow {
    pub proposal_id: Uuid,
    pub short_ref: String,
    pub status: ProposalStatus,
    pub studio_status: String,
    pub decided_at: Option<Timestamp>,
    pub decided_by: Option<String>,
    pub rationale: Option<String>,
    pub summary: String,
    pub before_status: String,
    pub after_status: String,
}

/// Per-proposal batch outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchDecideOutcomeStatus {
    Succeeded,
    Skipped,
    Failed,
}

/// One row in a batch-decide response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchDecideOutcome {
    pub proposal_id: String,
    pub status: BatchDecideOutcomeStatus,
    pub proposal_status: Option<ProposalStatus>,
    pub error: Option<String>,
}

/// Batch-decide response body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchDecideReport {
    pub decision: String,
    pub confirm: bool,
    pub succeeded: u64,
    pub skipped: u64,
    pub failed: u64,
    pub outcomes: Vec<BatchDecideOutcome>,
}

/// Validate a batch-decide request without touching the store.
pub fn validate_batch_decide(
    confirm: bool,
    decision: &str,
    proposal_ids: &[String],
) -> Result<ProposalStatus, String> {
    if !confirm {
        return Err("batch decide requires confirm: true".into());
    }
    if proposal_ids.is_empty() {
        return Err("proposal_ids must not be empty".into());
    }
    if proposal_ids.len() > MAX_BATCH_DECIDE {
        return Err(format!(
            "proposal_ids exceeds maximum of {MAX_BATCH_DECIDE}"
        ));
    }
    match decision.trim().to_ascii_lowercase().as_str() {
        "approve" | "accepted" | "accept" => Ok(ProposalStatus::Accepted),
        "reject" | "rejected" => Ok(ProposalStatus::Rejected),
        other => Err(format!("unknown decision {other:?}; use approve or reject")),
    }
}

/// Build the studio view. Never mutates `data`.
///
/// When `options.max_marking` is set, proposals whose effective marking exceeds
/// the ceiling, or that reference objects stripped by redaction, are withheld.
pub fn build_proposal_studio(
    data: &InvestigationData,
    options: &ProposalStudioOptions,
) -> ProposalStudioView {
    let original = data;
    let redacted_owned;
    let visible = if let Some(ceiling) = options.max_marking {
        redacted_owned = redact_investigation(original, ceiling).0;
        &redacted_owned
    } else {
        original
    };

    let withheld_ids = withheld_proposal_ids(original, visible, options.max_marking);
    let mut cards = Vec::new();
    for proposal in &original.proposals {
        if withheld_ids.contains(&proposal.id) {
            continue;
        }
        if !options.status.matches(proposal.status) {
            continue;
        }
        let kind = ProposalStudioKind::from_action(&proposal.action);
        if options.kind.is_some_and(|wanted| wanted != kind) {
            continue;
        }
        let confidence = proposal_confidence(&proposal.action);
        if options
            .min_confidence
            .is_some_and(|minimum| confidence + f64::EPSILON < minimum)
        {
            continue;
        }
        cards.push(build_card(original, visible, proposal));
    }
    cards.sort_by(|left, right| {
        left.status
            .as_str()
            .cmp(right.status.as_str())
            .then(right.created_at.cmp(&left.created_at))
            .then(left.short_ref.cmp(&right.short_ref))
    });

    let kpis = build_kpis(original, &withheld_ids);
    let audit = cards
        .iter()
        .filter(|card| card.status != ProposalStatus::Pending)
        .map(|card| ProposalStudioAuditRow {
            proposal_id: card.id,
            short_ref: card.short_ref.clone(),
            status: card.status,
            studio_status: card.studio_status.clone(),
            decided_at: card.decided_at,
            decided_by: card.decided_by.clone(),
            rationale: card.rationale.clone(),
            summary: card.summary.clone(),
            before_status: "pending".into(),
            after_status: card.status.as_str().into(),
        })
        .collect();

    ProposalStudioView {
        investigation_id: original.investigation.id,
        max_marking: options.max_marking,
        kpis,
        proposals: cards,
        audit,
    }
}

fn build_kpis(original: &InvestigationData, withheld_ids: &HashSet<Uuid>) -> ProposalStudioKpis {
    let mut pending = 0;
    let mut approved = 0;
    let mut rejected = 0;
    let mut invalid = 0;
    let mut by_kind = BTreeMap::new();
    for kind in ProposalStudioKind::ALL {
        by_kind.insert(kind.as_str().to_string(), 0);
    }
    let mut confidence_sum = 0.0;
    let mut visible_total = 0_u64;
    for proposal in &original.proposals {
        if withheld_ids.contains(&proposal.id) {
            continue;
        }
        visible_total += 1;
        match proposal.status {
            ProposalStatus::Pending => pending += 1,
            ProposalStatus::Accepted => approved += 1,
            ProposalStatus::Rejected => rejected += 1,
            ProposalStatus::Invalid => invalid += 1,
        }
        let kind = ProposalStudioKind::from_action(&proposal.action);
        *by_kind.entry(kind.as_str().to_string()).or_insert(0) += 1;
        confidence_sum += proposal_confidence(&proposal.action);
    }
    let average_confidence = if visible_total == 0 {
        0.0
    } else {
        confidence_sum / visible_total as f64
    };
    ProposalStudioKpis {
        pending,
        approved,
        rejected,
        invalid,
        by_kind,
        average_confidence,
        redacted_count: withheld_ids.len() as u64,
        zero_silent_writeback: true,
        ai_never_relabelled_col: true,
    }
}

fn build_card(
    original: &InvestigationData,
    visible: &InvestigationData,
    proposal: &Proposal,
) -> ProposalStudioCard {
    let provenance = proposal_provenance(original, proposal);
    let confidence_label = proposal_confidence_label(&proposal.action);
    ProposalStudioCard {
        id: proposal.id,
        short_ref: proposal.short_ref().to_string(),
        kind: ProposalStudioKind::from_action(&proposal.action),
        action: proposal.action.name().to_string(),
        status: proposal.status,
        studio_status: studio_status_label(proposal.status).into(),
        provenance_badge: provenance_badge(provenance).into(),
        provenance,
        confidence: proposal_confidence(&proposal.action),
        confidence_label,
        marking: proposal_effective_marking(original, proposal),
        created_at: proposal.created_at,
        decided_at: proposal.decided_at,
        decided_by: proposal.decided_by.clone(),
        rationale: proposal_rationale(original, proposal.id),
        summary: proposal.action.summary_with(true),
        diff: build_diff_preview(visible, proposal),
        evidence: collect_evidence(visible, proposal),
        target_entity_ids: resolve_target_entities(visible, proposal),
        error: proposal.error.clone(),
    }
}

fn studio_status_label(status: ProposalStatus) -> &'static str {
    match status {
        ProposalStatus::Pending => "pending",
        ProposalStatus::Accepted => "approved",
        ProposalStatus::Rejected => "rejected",
        ProposalStatus::Invalid => "invalid",
    }
}

fn provenance_badge(provenance: Provenance) -> &'static str {
    match provenance {
        Provenance::Collected => "COL",
        Provenance::External => "EXT",
        Provenance::Analyst | Provenance::Analytical => "ANL",
        Provenance::Agent => "AI",
    }
}

fn proposal_provenance(data: &InvestigationData, proposal: &Proposal) -> Provenance {
    if matches!(proposal.action, AgentAction::AssertFindingTemplate { .. })
        && data
            .agent_runs
            .iter()
            .any(|run| run.id == proposal.agent_run_id && run.agent_name == "playbook")
    {
        return Provenance::Analyst;
    }
    Provenance::Agent
}

fn proposal_confidence(action: &AgentAction) -> f64 {
    confidence_score(proposal_confidence_enum(action))
}

fn proposal_confidence_label(action: &AgentAction) -> String {
    proposal_confidence_enum(action).as_str().to_string()
}

fn proposal_confidence_enum(action: &AgentAction) -> Confidence {
    match action {
        AgentAction::AddFinding { confidence, .. } => confidence
            .as_deref()
            .and_then(Confidence::parse)
            .unwrap_or(Confidence::Medium),
        _ => Confidence::Medium,
    }
}

fn confidence_score(confidence: Confidence) -> f64 {
    match confidence {
        Confidence::Unknown => 0.0,
        Confidence::Low => 0.25,
        Confidence::Medium => 0.5,
        Confidence::High => 0.75,
        Confidence::Confirmed => 1.0,
    }
}

fn proposal_rationale(data: &InvestigationData, proposal_id: Uuid) -> Option<String> {
    data.audit.iter().rev().find_map(|entry| {
        if !entry.target_ids.contains(&proposal_id) {
            return None;
        }
        if !matches!(
            entry.kind,
            AuditKind::ActionAccepted | AuditKind::ActionRejected
        ) {
            return None;
        }
        entry
            .details
            .get("rationale")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    })
}

fn withheld_proposal_ids(
    original: &InvestigationData,
    visible: &InvestigationData,
    ceiling: Option<Marking>,
) -> HashSet<Uuid> {
    let Some(ceiling) = ceiling else {
        return HashSet::new();
    };
    let visible_entities: HashSet<Uuid> = visible.entities.iter().map(|entity| entity.id).collect();
    let visible_sources: HashSet<Uuid> = visible.sources.iter().map(|source| source.id).collect();
    let mut withheld = HashSet::new();
    if original.investigation.marking.exceeds(ceiling) {
        for proposal in &original.proposals {
            withheld.insert(proposal.id);
        }
        return withheld;
    }
    for proposal in &original.proposals {
        if proposal_effective_marking(original, proposal).exceeds(ceiling) {
            withheld.insert(proposal.id);
            continue;
        }
        if proposal_references_hidden(original, proposal, &visible_entities, &visible_sources) {
            withheld.insert(proposal.id);
            continue;
        }
        if proposal_mentions_hidden_entity(original, visible, proposal) {
            withheld.insert(proposal.id);
        }
    }
    withheld
}

fn proposal_effective_marking(data: &InvestigationData, proposal: &Proposal) -> Marking {
    let mut marking = data.investigation.marking;
    for entity_id in resolve_target_entities(data, proposal) {
        if let Some(entity) = data.entities.iter().find(|entity| entity.id == entity_id) {
            marking = marking.restrict(effective_marking(
                data.investigation.marking,
                entity.marking(),
            ));
        }
    }
    for source_id in resolve_cited_sources(data, proposal.action.cited_sources()) {
        if let Some(source) = data.sources.iter().find(|source| source.id == source_id) {
            marking = marking.restrict(effective_marking(
                data.investigation.marking,
                marking_from_fields(&source.fields),
            ));
        }
    }
    marking
}

fn proposal_references_hidden(
    original: &InvestigationData,
    proposal: &Proposal,
    visible_entities: &HashSet<Uuid>,
    visible_sources: &HashSet<Uuid>,
) -> bool {
    for entity_id in resolve_target_entities(original, proposal) {
        if !visible_entities.contains(&entity_id) {
            return true;
        }
    }
    for source_id in resolve_cited_sources(original, proposal.action.cited_sources()) {
        if !visible_sources.contains(&source_id) {
            return true;
        }
    }
    false
}

fn proposal_mentions_hidden_entity(
    original: &InvestigationData,
    visible: &InvestigationData,
    proposal: &Proposal,
) -> bool {
    let visible_ids: HashSet<Uuid> = visible.entities.iter().map(|entity| entity.id).collect();
    let haystack = proposal_text(proposal).to_ascii_lowercase();
    original.entities.iter().any(|entity| {
        if visible_ids.contains(&entity.id) {
            return false;
        }
        mentions_token(&haystack, &entity.value) || mentions_token(&haystack, entity.display_name())
    })
}

fn mentions_token(haystack: &str, token: &str) -> bool {
    let needle = token.trim().to_ascii_lowercase();
    needle.len() >= 3 && haystack.contains(&needle)
}

fn proposal_text(proposal: &Proposal) -> String {
    let mut parts = vec![proposal.action.summary_with(true)];
    match &proposal.action {
        AgentAction::AddFinding {
            title,
            details,
            sources,
            ..
        } => {
            parts.push(title.clone());
            parts.push(details.clone());
            parts.extend(sources.iter().cloned());
        }
        AgentAction::AddNote { body } => parts.push(body.clone()),
        AgentAction::CreatePage {
            title,
            target,
            description,
            ..
        } => {
            parts.push(title.clone());
            if let Some(target) = target {
                parts.push(target.clone());
            }
            if let Some(description) = description {
                parts.push(description.clone());
            }
        }
        AgentAction::LinkEntity {
            from,
            to,
            relation,
            sources,
        } => {
            parts.push(from.clone());
            parts.push(to.clone());
            parts.push(relation.clone());
            parts.extend(sources.iter().cloned());
        }
        AgentAction::RunCollector { collector, target } => {
            parts.push(collector.clone());
            parts.push(target.clone());
        }
        AgentAction::GenerateReport { format } => {
            if let Some(format) = format {
                parts.push(format.clone());
            }
        }
        AgentAction::ProposeResolve { entities, reason } => {
            parts.extend(entities.iter().cloned());
            parts.push(reason.clone());
        }
        AgentAction::ProposeUnresolve { entity, reason } => {
            parts.push(entity.clone());
            parts.push(reason.clone());
        }
        AgentAction::RunPlaybook { playbook } => parts.push(playbook.clone()),
        AgentAction::AssertFindingTemplate { title, details } => {
            parts.push(title.clone());
            parts.push(details.clone());
        }
        AgentAction::ProposeHypothesis { title, statement } => {
            parts.push(title.clone());
            parts.push(statement.clone());
        }
    }
    parts.join("\n")
}

fn resolve_target_entities(data: &InvestigationData, proposal: &Proposal) -> Vec<Uuid> {
    let mut ids = Vec::new();
    match &proposal.action {
        AgentAction::LinkEntity { from, to, .. } => {
            push_resolved_entity(data, from, &mut ids);
            push_resolved_entity(data, to, &mut ids);
        }
        AgentAction::ProposeResolve { entities, .. } => {
            for entity in entities {
                push_resolved_entity(data, entity, &mut ids);
            }
        }
        AgentAction::ProposeUnresolve { entity, .. } => {
            push_resolved_entity(data, entity, &mut ids);
        }
        AgentAction::RunCollector { target, .. } => {
            push_resolved_entity(data, target, &mut ids);
        }
        _ => {}
    }
    ids
}

fn push_resolved_entity(data: &InvestigationData, raw: &str, ids: &mut Vec<Uuid>) {
    if let Some(id) = resolve_entity_seed(data, raw)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
}

fn resolve_entity_seed(data: &InvestigationData, raw: &str) -> Option<Uuid> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(uuid) = Uuid::parse_str(raw) {
        return data
            .entities
            .iter()
            .find(|entity| entity.id == uuid)
            .map(|entity| entity.id);
    }
    if let Ok(reference) = raw.parse::<ShortRef>()
        && reference.kind == RefKind::Entity
    {
        return data
            .entities
            .iter()
            .find(|entity| entity.seq == reference.seq)
            .map(|entity| entity.id);
    }
    let matches: Vec<&Entity> = data
        .entities
        .iter()
        .filter(|entity| {
            entity.value.eq_ignore_ascii_case(raw)
                || entity.display_name().eq_ignore_ascii_case(raw)
        })
        .collect();
    match matches.as_slice() {
        [entity] => Some(entity.id),
        _ => None,
    }
}

fn resolve_cited_sources(data: &InvestigationData, citations: &[String]) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for citation in citations {
        if let Some(id) = resolve_source_citation(data, citation)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids
}

fn resolve_source_citation(data: &InvestigationData, raw: &str) -> Option<Uuid> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(uuid) = Uuid::parse_str(raw) {
        return data
            .sources
            .iter()
            .find(|source| source.id == uuid)
            .map(|source| source.id);
    }
    if let Ok(reference) = raw.parse::<ShortRef>()
        && reference.kind == RefKind::Source
    {
        return data
            .sources
            .iter()
            .find(|source| source.seq == reference.seq)
            .map(|source| source.id);
    }
    let matches: Vec<_> = data
        .sources
        .iter()
        .filter(|source| source.title.eq_ignore_ascii_case(raw))
        .collect();
    match matches.as_slice() {
        [source] => Some(source.id),
        _ => None,
    }
}

fn collect_evidence(visible: &InvestigationData, proposal: &Proposal) -> Vec<ProposalEvidenceRef> {
    let mut evidence = Vec::new();
    let mut seen = BTreeSet::new();
    for source_id in resolve_cited_sources(visible, proposal.action.cited_sources()) {
        if let Some(source) = visible.sources.iter().find(|source| source.id == source_id)
            && seen.insert(("source", source.id))
        {
            evidence.push(ProposalEvidenceRef {
                kind: "source".into(),
                id: source.id,
                reference: source.short_ref().to_string(),
                label: source.title.clone(),
                marking: effective_marking(
                    visible.investigation.marking,
                    marking_from_fields(&source.fields),
                ),
            });
        }
    }
    for entity_id in resolve_target_entities(visible, proposal) {
        if let Some(entity) = visible
            .entities
            .iter()
            .find(|entity| entity.id == entity_id)
            && seen.insert(("entity", entity.id))
        {
            evidence.push(ProposalEvidenceRef {
                kind: "entity".into(),
                id: entity.id,
                reference: entity.short_ref().to_string(),
                label: entity.display_name().to_string(),
                marking: effective_marking(visible.investigation.marking, entity.marking()),
            });
        }
    }
    evidence
}

fn build_diff_preview(visible: &InvestigationData, proposal: &Proposal) -> ProposalDiffPreview {
    match &proposal.action {
        AgentAction::AddFinding {
            title,
            details,
            confidence,
            sources,
        } => finding_diff(visible, title, details, confidence.as_deref(), sources),
        AgentAction::AssertFindingTemplate { title, details } => {
            finding_diff(visible, title, details, Some("medium"), &[])
        }
        AgentAction::AddNote { body } => note_diff(visible, body),
        AgentAction::CreatePage {
            title,
            page_type,
            target,
            description,
        } => page_diff(
            visible,
            title,
            page_type.as_deref(),
            target.as_deref(),
            description.as_deref(),
        ),
        AgentAction::LinkEntity {
            from,
            to,
            relation,
            sources,
        } => link_diff(visible, from, to, relation, sources),
        AgentAction::ProposeResolve { entities, reason } => resolve_diff(visible, entities, reason),
        AgentAction::ProposeUnresolve { entity, reason } => unresolve_diff(visible, entity, reason),
        AgentAction::ProposeHypothesis { title, statement } => {
            hypothesis_diff(visible, title, statement)
        }
        AgentAction::RunCollector { collector, target } => job_diff(
            "RUN_COLLECTOR",
            &format!("Queue collector {collector} on {target}"),
        ),
        AgentAction::GenerateReport { format } => job_diff(
            "GENERATE_REPORT",
            &format!(
                "Generate {} report",
                format.as_deref().unwrap_or("markdown")
            ),
        ),
        AgentAction::RunPlaybook { playbook } => {
            job_diff("RUN_PLAYBOOK", &format!("Run playbook {playbook}"))
        }
    }
}

fn field(name: &str, value: impl Into<String>, change: &str) -> ProposalDiffField {
    ProposalDiffField {
        field: name.into(),
        value: value.into(),
        change: change.into(),
    }
}

fn finding_diff(
    visible: &InvestigationData,
    title: &str,
    details: &str,
    confidence: Option<&str>,
    sources: &[String],
) -> ProposalDiffPreview {
    let existing = visible
        .findings
        .iter()
        .find(|finding| finding.title.eq_ignore_ascii_case(title));
    let before = if let Some(finding) = existing {
        vec![
            field("finding", finding.title.clone(), "unchanged"),
            field("provenance", finding.provenance.as_str(), "unchanged"),
            field("details", finding.details.clone(), "unchanged"),
        ]
    } else {
        vec![field("finding", "(none)", "unchanged")]
    };
    let after = vec![
        field("finding", title, "added"),
        field("details", details, "added"),
        field("confidence", confidence.unwrap_or("medium"), "added"),
        field("provenance", Provenance::Agent.as_str(), "added"),
        field("sources", sources.join(", "), "added"),
    ];
    ProposalDiffPreview {
        summary: format!("Approve writes finding {title:?} with agent provenance"),
        before,
        after,
        writes_on_approve: true,
    }
}

fn note_diff(visible: &InvestigationData, body: &str) -> ProposalDiffPreview {
    ProposalDiffPreview {
        summary: "Approve writes a note with agent provenance".into(),
        before: vec![field("notes", visible.notes.len().to_string(), "unchanged")],
        after: vec![
            field("note", body, "added"),
            field("provenance", Provenance::Agent.as_str(), "added"),
        ],
        writes_on_approve: true,
    }
}

fn page_diff(
    visible: &InvestigationData,
    title: &str,
    page_type: Option<&str>,
    target: Option<&str>,
    description: Option<&str>,
) -> ProposalDiffPreview {
    let exists = visible
        .pages
        .iter()
        .any(|page| page.title.eq_ignore_ascii_case(title));
    ProposalDiffPreview {
        summary: format!("Approve creates page {title:?}"),
        before: vec![field(
            "page",
            if exists { title } else { "(none)" },
            "unchanged",
        )],
        after: vec![
            field("page", title, "added"),
            field("type", page_type.unwrap_or("generic"), "added"),
            field("target", target.unwrap_or(""), "added"),
            field("description", description.unwrap_or(""), "added"),
        ],
        writes_on_approve: true,
    }
}

fn link_diff(
    visible: &InvestigationData,
    from: &str,
    to: &str,
    relation: &str,
    sources: &[String],
) -> ProposalDiffPreview {
    let from_id = resolve_entity_seed(visible, from);
    let to_id = resolve_entity_seed(visible, to);
    let existing = visible.relationships.iter().find(|relationship| {
        Some(relationship.from_id) == from_id
            && Some(relationship.to_id) == to_id
            && relationship.kind.eq_ignore_ascii_case(relation)
    });
    let before = if let Some(relationship) = existing {
        vec![
            field("relationship", relationship.kind.clone(), "unchanged"),
            field("provenance", relationship.provenance.as_str(), "unchanged"),
        ]
    } else {
        vec![field("relationship", "(none)", "unchanged")]
    };
    ProposalDiffPreview {
        summary: format!("Approve writes link {from} --{relation}--> {to}"),
        before,
        after: vec![
            field("from", from, "added"),
            field("relation", relation, "added"),
            field("to", to, "added"),
            field("provenance", Provenance::Agent.as_str(), "added"),
            field("sources", sources.join(", "), "added"),
        ],
        writes_on_approve: true,
    }
}

fn resolve_diff(
    visible: &InvestigationData,
    entities: &[String],
    reason: &str,
) -> ProposalDiffPreview {
    let labels: Vec<String> = entities
        .iter()
        .map(|raw| {
            resolve_entity_seed(visible, raw)
                .and_then(|id| visible.entities.iter().find(|entity| entity.id == id))
                .map(|entity| entity.display_name().to_string())
                .unwrap_or_else(|| raw.clone())
        })
        .collect();
    ProposalDiffPreview {
        summary: "Approve merges entities after explicit analyst review".into(),
        before: vec![field("entities", labels.join(", "), "unchanged")],
        after: vec![
            field("merge", labels.join(" + "), "added"),
            field("reason", reason, "added"),
            field("requires_review", "true", "unchanged"),
        ],
        writes_on_approve: true,
    }
}

fn unresolve_diff(visible: &InvestigationData, entity: &str, reason: &str) -> ProposalDiffPreview {
    let label = resolve_entity_seed(visible, entity)
        .and_then(|id| visible.entities.iter().find(|item| item.id == id))
        .map(|item| item.display_name().to_string())
        .unwrap_or_else(|| entity.to_string());
    ProposalDiffPreview {
        summary: format!("Approve unresolves {label}"),
        before: vec![field("entity", label.clone(), "unchanged")],
        after: vec![
            field("unresolve", label, "added"),
            field("reason", reason, "added"),
        ],
        writes_on_approve: true,
    }
}

fn hypothesis_diff(
    visible: &InvestigationData,
    title: &str,
    statement: &str,
) -> ProposalDiffPreview {
    let exists = visible
        .hypotheses
        .iter()
        .any(|hypothesis| hypothesis.title.eq_ignore_ascii_case(title));
    ProposalDiffPreview {
        summary: format!("Approve writes hypothesis {title:?} with agent provenance"),
        before: vec![field(
            "hypothesis",
            if exists { title } else { "(none)" },
            "unchanged",
        )],
        after: vec![
            field("hypothesis", title, "added"),
            field("statement", statement, "added"),
            field("provenance", Provenance::Agent.as_str(), "added"),
        ],
        writes_on_approve: true,
    }
}

fn job_diff(action: &str, summary: &str) -> ProposalDiffPreview {
    ProposalDiffPreview {
        summary: format!("{summary} (job runner; HTTP approve refuses this Action)"),
        before: vec![field("job", "(not started)", "unchanged")],
        after: vec![
            field("action", action, "added"),
            field("writes_ontology", "false", "unchanged"),
        ],
        writes_on_approve: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        EntityKind, Fields, Investigation, InvestigationData, OBJECT_MARKING_FIELD, Provenance, now,
    };

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: now(),
            updated_at: now(),
        })
    }

    fn entity(data: &InvestigationData, seq: i64, value: &str, marking: &str) -> Entity {
        let mut fields = Fields::new();
        if !marking.is_empty() {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        Entity {
            id: Uuid::from_u128(100 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn pending(data: &InvestigationData, seq: i64, action: AgentAction) -> Proposal {
        Proposal {
            id: Uuid::from_u128(200 + seq as u128),
            investigation_id: data.investigation.id,
            agent_run_id: Uuid::from_u128(9),
            seq,
            action,
            status: ProposalStatus::Pending,
            error: None,
            created_at: now(),
            decided_at: None,
            decided_by: None,
        }
    }

    #[test]
    fn studio_view_does_not_mutate_investigation() {
        let mut data = empty_case(Marking::TlpGreen);
        data.proposals.push(pending(
            &data,
            1,
            AgentAction::AddFinding {
                title: "AI draft".into(),
                details: "pending".into(),
                confidence: Some("low".into()),
                sources: Vec::new(),
            },
        ));
        let before = data.clone();
        let view = build_proposal_studio(&data, &ProposalStudioOptions::default());
        assert_eq!(data, before);
        assert_eq!(view.kpis.pending, 1);
        assert!(view.kpis.zero_silent_writeback);
        assert!(view.kpis.ai_never_relabelled_col);
        assert_eq!(view.proposals[0].provenance_badge, "AI");
        assert_eq!(view.proposals[0].diff.after[0].value, "AI draft");
        assert_eq!(view.proposals[0].confidence, 0.25);
    }

    #[test]
    fn tlp_ceiling_withholds_proposal_citing_hidden_entity() {
        let mut data = empty_case(Marking::TlpGreen);
        data.entities
            .push(entity(&data, 1, "visible.example", "tlp:green"));
        data.entities
            .push(entity(&data, 2, "secret-host.example", "tlp:amber"));
        data.proposals.push(pending(
            &data,
            1,
            AgentAction::LinkEntity {
                from: "visible.example".into(),
                to: "secret-host.example".into(),
                relation: "related_to".into(),
                sources: Vec::new(),
            },
        ));
        data.proposals.push(pending(
            &data,
            2,
            AgentAction::AddFinding {
                title: "Public lead".into(),
                details: "ok".into(),
                confidence: Some("medium".into()),
                sources: Vec::new(),
            },
        ));
        let view = build_proposal_studio(
            &data,
            &ProposalStudioOptions {
                max_marking: Some(Marking::TlpGreen),
                ..ProposalStudioOptions::default()
            },
        );
        assert_eq!(view.kpis.redacted_count, 1);
        assert_eq!(view.proposals.len(), 1);
        assert!(view.proposals[0].summary.contains("Public lead"));
        let encoded = serde_json::to_string(&view).expect("json");
        assert!(
            !encoded.contains("secret-host.example"),
            "hidden entity leaked: {encoded}"
        );
    }

    #[test]
    fn parse_filters_reject_invalid_values() {
        assert!(ProposalStudioStatusFilter::parse("nope").is_err());
        assert!(ProposalStudioKind::parse("spaceship").is_err());
        assert!(parse_min_confidence(Some("1.5")).is_err());
        assert!(parse_min_confidence(Some("-0.1")).is_err());
        assert_eq!(
            ProposalStudioStatusFilter::parse("approved").expect("approved"),
            ProposalStudioStatusFilter::Approved
        );
        assert_eq!(parse_min_confidence(Some("0.25")).expect("ok"), Some(0.25));
    }

    #[test]
    fn batch_decide_requires_confirm_and_bounds() {
        assert!(validate_batch_decide(false, "approve", &["a".into()]).is_err());
        assert!(validate_batch_decide(true, "approve", &[]).is_err());
        assert!(validate_batch_decide(true, "maybe", &["a".into()]).is_err());
        let too_many: Vec<String> = (0..101).map(|index| index.to_string()).collect();
        assert!(validate_batch_decide(true, "reject", &too_many).is_err());
        assert_eq!(
            validate_batch_decide(true, "approve", &["a".into()]).expect("ok"),
            ProposalStatus::Accepted
        );
    }

    #[test]
    fn min_confidence_and_kind_filters_apply() {
        let mut data = empty_case(Marking::Unmarked);
        data.proposals.push(pending(
            &data,
            1,
            AgentAction::AddFinding {
                title: "low".into(),
                details: String::new(),
                confidence: Some("low".into()),
                sources: Vec::new(),
            },
        ));
        data.proposals.push(pending(
            &data,
            2,
            AgentAction::LinkEntity {
                from: "a".into(),
                to: "b".into(),
                relation: "related_to".into(),
                sources: Vec::new(),
            },
        ));
        let view = build_proposal_studio(
            &data,
            &ProposalStudioOptions {
                kind: Some(ProposalStudioKind::Finding),
                min_confidence: Some(0.2),
                ..ProposalStudioOptions::default()
            },
        );
        assert_eq!(view.proposals.len(), 1);
        assert_eq!(view.proposals[0].kind, ProposalStudioKind::Finding);
    }
}
