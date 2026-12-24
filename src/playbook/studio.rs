//! Passive playbook catalog and investigation-scoped dry-run planner for the HTTP studio.
//!
//! Catalog metadata is derived from bundled (and optional custom) playbooks plus the
//! collector / tool registries. The planner never makes network calls and never writes
//! SQLite — it only classifies entities against each step.

use uuid::Uuid;

use crate::collectors::CollectorRegistry;
use crate::model::{
    Entity, InvestigationData, PLAYBOOK_STEP_MODE_ACTIVE, PLAYBOOK_STEP_MODE_PASSIVE, Playbook,
    PlaybookCatalog, PlaybookCatalogEntry, PlaybookCatalogStep, PlaybookCollectionHistory,
    PlaybookOrigin, PlaybookPassiveSafety, PlaybookPlanEntity, PlaybookPlanOptions,
    PlaybookPlanReport, PlaybookPlanStep, PlaybookRun, PlaybookRunHistoryItem, PlaybookRunReport,
    PlaybookSkipReason, PlaybookStep, Provenance, Target, TargetKind, TemporalQuery,
    playbook_run_history_item, redact_investigation, snapshot_as_of,
};
use crate::tools::{Activity, ToolRegistry};

use super::PlaybookError;
use super::bundle::{BUNDLED, bundled};

/// Build the passive playbook catalog (bundled first, then any extra custom playbooks).
pub fn build_playbook_catalog(
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
    custom: &[Playbook],
) -> PlaybookCatalog {
    let mut playbooks = Vec::new();
    for (id, _) in BUNDLED {
        if let Some(playbook) = bundled(id) {
            playbooks.push(catalog_entry_for(&playbook, collectors, tools));
        }
    }
    for playbook in custom {
        if playbooks.iter().any(|entry| entry.id == playbook.id) {
            continue;
        }
        playbooks.push(catalog_entry_for(playbook, collectors, tools));
    }
    PlaybookCatalog {
        playbooks,
        passive_only: true,
    }
}

/// Resolve a catalogued playbook by id (bundled or custom list).
pub fn find_catalog_playbook(
    playbook_id: &str,
    custom: &[Playbook],
) -> Result<Playbook, PlaybookError> {
    let trimmed = playbook_id.trim();
    if trimmed.is_empty() {
        return Err(PlaybookError::new("playbook id is required"));
    }
    if let Some(playbook) = bundled(trimmed) {
        return Ok(playbook);
    }
    if let Some(playbook) = custom.iter().find(|item| item.id == trimmed) {
        return Ok(playbook.clone());
    }
    Err(PlaybookError::new(format!(
        "unknown playbook {trimmed:?}; bundled ids are {}",
        super::bundled_ids().join(", ")
    )))
}

/// Pure dry-run plan against an investigation snapshot.
pub fn plan_investigation_playbook(
    data: &InvestigationData,
    playbook: &Playbook,
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
    options: &PlaybookPlanOptions,
) -> Result<PlaybookPlanReport, PlaybookError> {
    let catalog = catalog_entry_for(playbook, collectors, tools);
    let passive_safety = safety_from_catalog(&catalog);
    let mut warnings = Vec::new();
    if !passive_safety.ok {
        let reason = passive_safety
            .blocked_reason
            .clone()
            .unwrap_or_else(|| "playbook contains an active step".into());
        return Err(PlaybookError::new(reason));
    }
    let projected = project_investigation(data, options)?;
    let seed_kind = playbook.seed.kind;
    let (candidates, mut skipped_entities) =
        select_seed_entities(&projected, seed_kind, &options.entity_ids)?;
    let mut steps = Vec::with_capacity(playbook.steps.len());
    for (index, step) in playbook.steps.iter().enumerate() {
        let planned = plan_step(
            index,
            step,
            &candidates,
            seed_kind,
            collectors,
            tools,
            &mut warnings,
        )?;
        steps.push(planned);
    }
    let matched_entity_count = candidates.len();
    if matched_entity_count == 0 {
        skipped_entities.push(PlaybookSkipReason {
            entity_id: None,
            short_ref: None,
            value: None,
            reason: format!(
                "no entities of kind {} match this playbook seed",
                seed_kind.as_str()
            ),
        });
    }
    Ok(PlaybookPlanReport {
        playbook_id: playbook.id.clone(),
        playbook_name: playbook.name.clone(),
        target_kinds: vec![seed_kind.as_str().to_string()],
        passive_only: true,
        zero_writeback: true,
        estimated_step_count: steps.len(),
        selected_entity_count: if options.entity_ids.is_empty() {
            matched_entity_count
        } else {
            options.entity_ids.len()
        },
        matched_entity_count,
        passive_safety,
        steps,
        skipped_entities,
        warnings,
        max_marking: options
            .max_marking
            .map(|marking| marking.as_str().to_string()),
        as_of: options.as_of.map(|ts| ts.to_rfc3339()),
        known_at: options.known_at.map(|ts| ts.to_rfc3339()),
    })
}

/// Build a run report. Live network execution is refused over HTTP; `dry_run` must be true.
pub fn build_playbook_run_report(
    data: &InvestigationData,
    playbook: &Playbook,
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
    options: &PlaybookPlanOptions,
    dry_run: bool,
) -> Result<PlaybookRunReport, PlaybookError> {
    let plan = plan_investigation_playbook(data, playbook, collectors, tools, options)?;
    if !dry_run {
        return Err(PlaybookError::new(
            "live playbook execution over HTTP is refused; pass dry_run=true for a zero-writeback plan, or use `os-int playbook run` / the TUI job runner for passive collection",
        ));
    }
    Ok(PlaybookRunReport {
        dry_run: true,
        executed: false,
        passive_safety: plan.passive_safety.clone(),
        message: Some(
            "dry-run only: no network calls, no SQLite writes, no shell execution".into(),
        ),
        plan,
    })
}

/// Collection history: playbook runs (newest-first) plus passive collector snapshots.
pub fn build_collection_history(
    data: &InvestigationData,
    runs: &[PlaybookRun],
    max_marking: Option<crate::model::Marking>,
) -> PlaybookCollectionHistory {
    let visible = match max_marking {
        Some(ceiling) => redact_investigation(data, ceiling).0,
        None => data.clone(),
    };
    let mut playbook_runs: Vec<PlaybookRunHistoryItem> = runs
        .iter()
        .filter(|run| run_visible_after_redaction(data, &visible, run, max_marking.is_some()))
        .map(|run| {
            let entity_ids = resolve_seed_entity_ids(&visible, &run.seed_kind, &run.seed_value);
            playbook_run_history_item(run, entity_ids)
        })
        .collect();
    playbook_runs.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    let collector_snapshots = crate::model::list_collector_snapshots(
        data,
        &crate::model::CollectorSnapshotFilter {
            collector: None,
            target: None,
            max_marking,
        },
    );
    PlaybookCollectionHistory {
        playbook_runs,
        collector_snapshots,
    }
}

fn project_investigation(
    data: &InvestigationData,
    options: &PlaybookPlanOptions,
) -> Result<InvestigationData, PlaybookError> {
    let mut projected = data.clone();
    if let Some(as_of) = options.as_of {
        let query = TemporalQuery::new(as_of, options.known_at);
        projected = snapshot_as_of(&projected, query);
    } else if options.known_at.is_some() {
        return Err(PlaybookError::new(
            "known_at requires as_of for bi-temporal playbook planning",
        ));
    }
    if let Some(ceiling) = options.max_marking {
        projected = redact_investigation(&projected, ceiling).0;
    }
    Ok(projected)
}

fn select_seed_entities(
    data: &InvestigationData,
    seed_kind: TargetKind,
    entity_ids: &[Uuid],
) -> Result<(Vec<Entity>, Vec<PlaybookSkipReason>), PlaybookError> {
    let mut skipped = Vec::new();
    if entity_ids.is_empty() {
        let matched: Vec<Entity> = data
            .entities
            .iter()
            .filter(|entity| entity_matches_seed_kind(entity, seed_kind))
            .cloned()
            .collect();
        return Ok((matched, skipped));
    }
    let mut matched = Vec::new();
    for id in entity_ids {
        let Some(entity) = data.entities.iter().find(|entity| entity.id == *id) else {
            skipped.push(PlaybookSkipReason {
                entity_id: Some(*id),
                short_ref: None,
                value: None,
                reason: "entity not found in investigation (or redacted by marking ceiling)".into(),
            });
            continue;
        };
        if !entity_matches_seed_kind(entity, seed_kind) {
            skipped.push(PlaybookSkipReason {
                entity_id: Some(entity.id),
                short_ref: Some(entity.short_ref().to_string()),
                value: Some(entity.value.clone()),
                reason: format!(
                    "entity kind {} does not match playbook seed {}",
                    entity.kind.as_str(),
                    seed_kind.as_str()
                ),
            });
            continue;
        }
        if Target::from_entity(&entity.kind, &entity.value).is_none() {
            skipped.push(PlaybookSkipReason {
                entity_id: Some(entity.id),
                short_ref: Some(entity.short_ref().to_string()),
                value: Some(entity.value.clone()),
                reason: "entity value is not a valid collector target".into(),
            });
            continue;
        }
        matched.push(entity.clone());
    }
    Ok((matched, skipped))
}

fn plan_step(
    index: usize,
    step: &PlaybookStep,
    candidates: &[Entity],
    seed_kind: TargetKind,
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
    warnings: &mut Vec<String>,
) -> Result<PlaybookPlanStep, PlaybookError> {
    let meta = step_metadata(step, seed_kind, collectors, tools);
    if let Some(reason) = &meta.blocked_reason {
        return Err(PlaybookError::new(reason.clone()));
    }
    let mut matched_entities = Vec::new();
    let mut skipped = Vec::new();
    match step {
        PlaybookStep::Collect { collector } => {
            let Some(entry) = collectors.find(collector) else {
                warnings.push(format!(
                    "unknown collector {collector}; step would be skipped"
                ));
                for entity in candidates {
                    skipped.push(skip_entity(
                        entity,
                        format!("unknown collector {collector}"),
                    ));
                }
                return Ok(plan_step_from_meta(index, &meta, matched_entities, skipped));
            };
            for entity in candidates {
                if entry.accepts(seed_kind) {
                    matched_entities.push(plan_entity(entity));
                } else {
                    skipped.push(skip_entity(
                        entity,
                        format!(
                            "collector {collector} does not accept {}",
                            seed_kind.as_str()
                        ),
                    ));
                }
            }
        }
        PlaybookStep::RunTool { tool } => match tools.find(tool) {
            None => {
                warnings.push(format!(
                    "tool {tool} is not registered; run_tool step would be skipped"
                ));
                for entity in candidates {
                    skipped.push(skip_entity(
                        entity,
                        format!("tool {tool} is not registered"),
                    ));
                }
            }
            Some(entry) if entry.definition.activity == Activity::Active => {
                return Err(PlaybookError::new(format!(
                    "{} is marked active; playbooks never execute active tools",
                    entry.definition.name
                )));
            }
            Some(entry) if !entry.is_available() => {
                warnings.push(format!(
                    "tool {tool} is not available ({}); run_tool step would be skipped",
                    entry.problem.as_deref().unwrap_or("not on PATH")
                ));
                for entity in candidates {
                    skipped.push(skip_entity(
                        entity,
                        format!("tool {tool} is not available on PATH"),
                    ));
                }
            }
            Some(_) => {
                for entity in candidates {
                    matched_entities.push(plan_entity(entity));
                }
            }
        },
        PlaybookStep::SearchAround { .. }
        | PlaybookStep::AssertFindingTemplate { .. }
        | PlaybookStep::ProposeResolve { .. } => {
            for entity in candidates {
                matched_entities.push(plan_entity(entity));
            }
        }
    }
    Ok(plan_step_from_meta(index, &meta, matched_entities, skipped))
}

struct StepMeta {
    kind: String,
    collector_or_tool: Option<String>,
    mode: String,
    expected_provenance: Option<String>,
    required_inputs: Vec<String>,
    requires_network: bool,
    safety: String,
    blocked_reason: Option<String>,
    detail: String,
}

fn step_metadata(
    step: &PlaybookStep,
    seed_kind: TargetKind,
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
) -> StepMeta {
    let seed_input = format!("seed:{}", seed_kind.as_str());
    match step {
        PlaybookStep::Collect { collector } => {
            let (requires_network, detail, blocked) = match collectors.find(collector) {
                Some(entry) if entry.activity() == Activity::Active => (
                    entry.needs_network(),
                    format!("collector {collector} (refused: active)"),
                    Some(format!(
                        "collector {collector} is marked active; built-in and custom collectors must stay passive"
                    )),
                ),
                Some(entry) => (
                    entry.needs_network(),
                    format!("collect {} — {}", entry.id(), entry.description()),
                    None,
                ),
                None => (
                    true,
                    format!("collect {collector} (unknown collector)"),
                    None,
                ),
            };
            StepMeta {
                kind: "collect".into(),
                collector_or_tool: Some(collector.clone()),
                mode: if blocked.is_some() {
                    PLAYBOOK_STEP_MODE_ACTIVE.into()
                } else {
                    PLAYBOOK_STEP_MODE_PASSIVE.into()
                },
                expected_provenance: Some(Provenance::Collected.badge().to_string()),
                required_inputs: vec![seed_input],
                requires_network,
                safety: if blocked.is_some() {
                    "refused".into()
                } else {
                    "ok".into()
                },
                blocked_reason: blocked,
                detail,
            }
        }
        PlaybookStep::RunTool { tool } => {
            let (requires_network, detail, blocked, provenance) = match tools.find(tool) {
                Some(entry) if entry.definition.activity == Activity::Active => (
                    true,
                    format!("run_tool {} (refused: active)", entry.definition.name),
                    Some(format!(
                        "{} is marked active; playbooks never execute active tools",
                        entry.definition.name
                    )),
                    Some(Provenance::Collected.badge().to_string()),
                ),
                Some(entry) => (
                    true,
                    format!(
                        "run_tool {} — {}",
                        entry.definition.name, entry.definition.description
                    ),
                    None,
                    Some(Provenance::Collected.badge().to_string()),
                ),
                None => (
                    true,
                    format!("run_tool {tool} (not registered)"),
                    None,
                    Some(Provenance::Collected.badge().to_string()),
                ),
            };
            StepMeta {
                kind: "run_tool".into(),
                collector_or_tool: Some(tool.clone()),
                mode: if blocked.is_some() {
                    PLAYBOOK_STEP_MODE_ACTIVE.into()
                } else {
                    PLAYBOOK_STEP_MODE_PASSIVE.into()
                },
                expected_provenance: provenance,
                required_inputs: vec![seed_input],
                requires_network,
                safety: if blocked.is_some() {
                    "refused".into()
                } else {
                    "ok".into()
                },
                blocked_reason: blocked,
                detail,
            }
        }
        PlaybookStep::SearchAround {
            hops,
            link_types,
            entity_kinds,
        } => {
            let mut inputs = vec![seed_input, format!("hops:{hops}")];
            if !link_types.is_empty() {
                inputs.push(format!("link_types:{}", link_types.join(",")));
            }
            if !entity_kinds.is_empty() {
                inputs.push(format!("entity_kinds:{}", entity_kinds.join(",")));
            }
            StepMeta {
                kind: "search_around".into(),
                collector_or_tool: None,
                mode: PLAYBOOK_STEP_MODE_PASSIVE.into(),
                expected_provenance: None,
                required_inputs: inputs,
                requires_network: false,
                safety: "ok".into(),
                blocked_reason: None,
                detail: format!("search_around hops={hops} (graph query only)"),
            }
        }
        PlaybookStep::AssertFindingTemplate { title, .. } => StepMeta {
            kind: "assert_finding_template".into(),
            collector_or_tool: None,
            mode: PLAYBOOK_STEP_MODE_PASSIVE.into(),
            expected_provenance: Some(Provenance::Analyst.badge().to_string()),
            required_inputs: vec!["analyst_accept".into()],
            requires_network: false,
            safety: "ok".into(),
            blocked_reason: None,
            detail: format!("propose finding template {title:?} (pending until accept)"),
        },
        PlaybookStep::ProposeResolve { reason } => StepMeta {
            kind: "propose_resolve".into(),
            collector_or_tool: None,
            mode: PLAYBOOK_STEP_MODE_PASSIVE.into(),
            expected_provenance: Some(Provenance::Analyst.badge().to_string()),
            required_inputs: vec!["analyst_accept".into()],
            requires_network: false,
            safety: "ok".into(),
            blocked_reason: None,
            detail: format!("propose_resolve ({reason}) — never auto-merges"),
        },
    }
}

fn catalog_entry_for(
    playbook: &Playbook,
    collectors: &CollectorRegistry,
    tools: &ToolRegistry,
) -> PlaybookCatalogEntry {
    let steps: Vec<PlaybookCatalogStep> = playbook
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let meta = step_metadata(step, playbook.seed.kind, collectors, tools);
            PlaybookCatalogStep {
                index,
                kind: meta.kind,
                collector_or_tool: meta.collector_or_tool,
                mode: meta.mode,
                expected_provenance: meta.expected_provenance,
                required_inputs: meta.required_inputs,
                requires_network: meta.requires_network,
                safety: meta.safety,
                blocked_reason: meta.blocked_reason,
                detail: meta.detail,
            }
        })
        .collect();
    let refused: Vec<&PlaybookCatalogStep> = steps
        .iter()
        .filter(|step| step.blocked_reason.is_some())
        .collect();
    let blocked_reason = refused.first().and_then(|step| step.blocked_reason.clone());
    let origin = match &playbook.origin {
        PlaybookOrigin::Bundled => "bundled".to_string(),
        PlaybookOrigin::File(path) => format!("file:{path}"),
    };
    PlaybookCatalogEntry {
        id: playbook.id.clone(),
        name: playbook.name.clone(),
        description: playbook.description.trim().to_string(),
        target_kinds: vec![playbook.seed.kind.as_str().to_string()],
        step_count: steps.len(),
        steps,
        passive_only: true,
        origin,
        executable: blocked_reason.is_none(),
        blocked_reason,
    }
}

fn safety_from_catalog(entry: &PlaybookCatalogEntry) -> PlaybookPassiveSafety {
    let refused = entry
        .steps
        .iter()
        .filter(|step| step.blocked_reason.is_some())
        .count();
    if refused == 0 {
        PlaybookPassiveSafety::ok_status(entry.steps.len())
    } else {
        PlaybookPassiveSafety::refused(
            entry.steps.len(),
            refused,
            entry
                .blocked_reason
                .clone()
                .unwrap_or_else(|| "playbook contains an active step".into()),
        )
    }
}

fn plan_step_from_meta(
    index: usize,
    meta: &StepMeta,
    matched_entities: Vec<PlaybookPlanEntity>,
    skipped: Vec<PlaybookSkipReason>,
) -> PlaybookPlanStep {
    PlaybookPlanStep {
        index,
        kind: meta.kind.clone(),
        collector_or_tool: meta.collector_or_tool.clone(),
        mode: meta.mode.clone(),
        expected_provenance: meta.expected_provenance.clone(),
        requires_network: meta.requires_network,
        safety: meta.safety.clone(),
        blocked_reason: meta.blocked_reason.clone(),
        matched_entities,
        skipped,
        detail: meta.detail.clone(),
    }
}

fn plan_entity(entity: &Entity) -> PlaybookPlanEntity {
    PlaybookPlanEntity {
        id: entity.id,
        short_ref: entity.short_ref().to_string(),
        kind: entity.kind.as_str().to_string(),
        value: entity.value.clone(),
        label: entity.label.clone(),
    }
}

fn skip_entity(entity: &Entity, reason: impl Into<String>) -> PlaybookSkipReason {
    PlaybookSkipReason {
        entity_id: Some(entity.id),
        short_ref: Some(entity.short_ref().to_string()),
        value: Some(entity.value.clone()),
        reason: reason.into(),
    }
}

fn entity_matches_seed_kind(entity: &Entity, seed_kind: TargetKind) -> bool {
    Target::from_entity(&entity.kind, &entity.value)
        .map(|target| target.kind() == seed_kind)
        .unwrap_or(false)
}

fn resolve_seed_entity_ids(
    data: &InvestigationData,
    seed_kind: &str,
    seed_value: &str,
) -> Vec<uuid::Uuid> {
    let Some(kind) = TargetKind::parse(seed_kind) else {
        return Vec::new();
    };
    data.entities
        .iter()
        .filter(|entity| entity_matches_seed_kind(entity, kind))
        .filter(|entity| entity.value.eq_ignore_ascii_case(seed_value.trim()))
        .map(|entity| entity.id)
        .collect()
}

fn run_visible_after_redaction(
    original: &InvestigationData,
    visible: &InvestigationData,
    run: &PlaybookRun,
    ceiling_applied: bool,
) -> bool {
    if !ceiling_applied {
        return true;
    }
    let original_ids = resolve_seed_entity_ids(original, &run.seed_kind, &run.seed_value);
    if original_ids.is_empty() {
        // Free-form CLI seed that was never an entity row — keep the local run record.
        return true;
    }
    !resolve_seed_entity_ids(visible, &run.seed_kind, &run.seed_value).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ToolDefinitionConfig, ToolsConfig};
    use crate::model::{
        EntityKind, Fields, Investigation, Marking, OBJECT_MARKING_FIELD, PlaybookOrigin,
        PlaybookSeed, PlaybookStep, Provenance, now,
    };
    use crate::tools::ToolRegistry;
    use uuid::Uuid;

    fn domain_entity(id: u128, value: &str, marking: Marking) -> Entity {
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        let timestamp = now();
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: EntityKind::Domain,
            value: EntityKind::Domain.normalize_value(value),
            label: value.to_string(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn sample_data(entities: Vec<Entity>) -> InvestigationData {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Plan Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpClear,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities = entities;
        data
    }

    fn active_tool_registry() -> ToolRegistry {
        let mut config = ToolsConfig::default();
        config.custom.push(ToolDefinitionConfig {
            name: "active-probe".into(),
            program: "active-probe".into(),
            args: vec!["{value}".into()],
            accepts: vec!["domain".into()],
            description: "active probe".into(),
            timeout_seconds: 5,
            parser: "text".into(),
            activity: "active".into(),
        });
        ToolRegistry::detect(&config)
    }

    #[test]
    fn catalog_lists_bundled_passive_playbooks() {
        let collectors = CollectorRegistry::builtin();
        let tools = ToolRegistry::detect(&ToolsConfig::default());
        let catalog = build_playbook_catalog(&collectors, &tools, &[]);
        assert!(catalog.passive_only);
        assert!(catalog.playbooks.len() >= 4);
        let domain = catalog
            .playbooks
            .iter()
            .find(|item| item.id == "domain-infra")
            .expect("domain-infra");
        assert!(domain.passive_only);
        assert!(domain.executable);
        assert!(domain.steps.iter().all(|step| step.mode == "passive"));
        assert!(
            domain
                .steps
                .iter()
                .filter(|step| step.kind == "collect")
                .all(|step| step.expected_provenance.as_deref() == Some("COL"))
        );
    }

    #[test]
    fn plan_matches_domain_entities_without_writes() {
        let collectors = CollectorRegistry::builtin();
        let tools = ToolRegistry::detect(&ToolsConfig::default());
        let playbook = bundled("domain-infra").expect("playbook");
        let data = sample_data(vec![
            domain_entity(1, "example.com", Marking::TlpClear),
            domain_entity(2, "other.test", Marking::TlpClear),
        ]);
        let report = plan_investigation_playbook(
            &data,
            &playbook,
            &collectors,
            &tools,
            &PlaybookPlanOptions::default(),
        )
        .expect("plan");
        assert!(report.zero_writeback);
        assert!(report.passive_safety.ok);
        assert_eq!(report.matched_entity_count, 2);
        assert!(!report.steps.is_empty());
        let dns = report
            .steps
            .iter()
            .find(|step| step.collector_or_tool.as_deref() == Some("dns"))
            .expect("dns step");
        assert_eq!(dns.matched_entities.len(), 2);
        assert_eq!(dns.expected_provenance.as_deref(), Some("COL"));
    }

    #[test]
    fn plan_respects_marking_ceiling() {
        let collectors = CollectorRegistry::builtin();
        let tools = ToolRegistry::detect(&ToolsConfig::default());
        let playbook = bundled("domain-infra").expect("playbook");
        let data = sample_data(vec![
            domain_entity(1, "clear.example", Marking::TlpClear),
            domain_entity(2, "red.example", Marking::TlpRed),
        ]);
        let report = plan_investigation_playbook(
            &data,
            &playbook,
            &collectors,
            &tools,
            &PlaybookPlanOptions {
                entity_ids: Vec::new(),
                max_marking: Some(Marking::TlpGreen),
                as_of: None,
                known_at: None,
            },
        )
        .expect("plan");
        assert_eq!(report.matched_entity_count, 1);
        assert_eq!(report.steps[0].matched_entities[0].value, "clear.example");
    }

    #[test]
    fn active_tool_step_is_refused() {
        let collectors = CollectorRegistry::builtin();
        let tools = active_tool_registry();
        let playbook = Playbook {
            id: "active-bad".into(),
            name: "Active bad".into(),
            description: "should refuse".into(),
            seed: PlaybookSeed {
                kind: TargetKind::Domain,
            },
            steps: vec![PlaybookStep::RunTool {
                tool: "active-probe".into(),
            }],
            origin: PlaybookOrigin::File("test.yaml".into()),
        };
        let catalog = catalog_entry_for(&playbook, &collectors, &tools);
        assert!(!catalog.executable);
        assert!(catalog.blocked_reason.is_some());
        let data = sample_data(vec![domain_entity(1, "example.com", Marking::TlpClear)]);
        let error = plan_investigation_playbook(
            &data,
            &playbook,
            &collectors,
            &tools,
            &PlaybookPlanOptions::default(),
        )
        .expect_err("active refused");
        assert!(error.message.contains("active"));
        let run_error = build_playbook_run_report(
            &data,
            &playbook,
            &collectors,
            &tools,
            &PlaybookPlanOptions::default(),
            true,
        )
        .expect_err("active refused on run");
        assert!(run_error.message.contains("active"));
    }

    #[test]
    fn live_http_run_is_refused_even_when_passive() {
        let collectors = CollectorRegistry::builtin();
        let tools = ToolRegistry::detect(&ToolsConfig::default());
        let playbook = bundled("mail-policy").expect("playbook");
        let data = sample_data(vec![domain_entity(1, "example.com", Marking::TlpClear)]);
        let error = build_playbook_run_report(
            &data,
            &playbook,
            &collectors,
            &tools,
            &PlaybookPlanOptions::default(),
            false,
        )
        .expect_err("live refused");
        assert!(error.message.contains("dry_run=true"));
    }

    #[test]
    fn unknown_playbook_is_not_found() {
        let error = find_catalog_playbook("nope", &[]).expect_err("missing");
        assert!(error.message.contains("unknown playbook"));
    }
}
