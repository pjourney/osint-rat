//! Investigation Blueprints & Guided Onboarding Studio.
//!
//! Curated, deterministic, strictly passive OSINT starter templates. Domain
//! logic is pure: no SQLite, no network I/O, no collector execution, and no AI
//! writeback. Callers persist missing artifacts through existing V11/V14/V15/V16
//! storage types. Schema V17 and archive Format 5 stay unchanged.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::Provenance;
use super::hypothesis::Hypothesis;
use super::marking::Marking;
use super::oql::{SavedView, parse_oql};
use super::redaction::redact_investigation;
use super::schema::{
    LinkTypeSchema, ObjectTypeSchema, OntologySchema, PropertySchema, PropertyValueType,
    SchemaMode, normalize_schema_identifier, validate_schema_definition,
};
use super::watch::{WatchCondition, WatchRule, WatchSeverity};
use super::workspace::InvestigationData;

/// Maximum JSON payload accepted by blueprint apply (32 KiB).
pub const MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES: usize = 32 * 1024;

/// Built-in collectors that blueprints may recommend. All are passive.
pub const PASSIVE_BUILTIN_COLLECTORS: [&str; 11] = [
    "ct",
    "dns",
    "email",
    "file",
    "http",
    "ip",
    "rdap",
    "repository",
    "subdomain",
    "tls",
    "username",
];

/// Presence of a blueprint component against an inspected investigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintItemPresence {
    New,
    AlreadyPresent,
}

impl BlueprintItemPresence {
    pub fn as_str(self) -> &'static str {
        match self {
            BlueprintItemPresence::New => "new",
            BlueprintItemPresence::AlreadyPresent => "already_present",
        }
    }
}

/// Component family inside a blueprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintComponentKind {
    SchemaObject,
    SchemaLink,
    Watchlist,
    SavedView,
    Hypothesis,
}

impl BlueprintComponentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BlueprintComponentKind::SchemaObject => "schema_object",
            BlueprintComponentKind::SchemaLink => "schema_link",
            BlueprintComponentKind::Watchlist => "watchlist",
            BlueprintComponentKind::SavedView => "saved_view",
            BlueprintComponentKind::Hypothesis => "hypothesis",
        }
    }
}

/// One curated schema object type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintSchemaObject {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub properties: Vec<PropertySchema>,
}

/// One curated schema link type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintSchemaLink {
    pub slug: String,
    pub kind: String,
    pub description: String,
    pub allowed_sources: Vec<String>,
    pub allowed_targets: Vec<String>,
}

/// One curated starter watchlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintWatchlist {
    pub slug: String,
    pub name: String,
    pub severity: WatchSeverity,
    pub condition: WatchCondition,
}

/// One curated starter saved OQL view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintSavedView {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub query: String,
}

/// One analyst-seeded starter ACH hypothesis. Never `collected` or `agent`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintHypothesis {
    pub slug: String,
    pub title: String,
    pub statement: String,
    pub provenance: Provenance,
}

/// One curated investigation blueprint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigationBlueprint {
    pub id: String,
    pub title: String,
    pub category: String,
    pub summary: String,
    pub schema_mode: SchemaMode,
    pub schema_objects: Vec<BlueprintSchemaObject>,
    pub schema_links: Vec<BlueprintSchemaLink>,
    pub watchlists: Vec<BlueprintWatchlist>,
    pub views: Vec<BlueprintSavedView>,
    pub hypotheses: Vec<BlueprintHypothesis>,
    pub recommended_collectors: Vec<String>,
}

/// One catalog/diff row for a blueprint component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintComponentItem {
    pub kind: BlueprintComponentKind,
    pub slug: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<BlueprintItemPresence>,
}

/// One blueprint card in the studio catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintStudioCard {
    pub id: String,
    pub title: String,
    pub category: String,
    pub summary: String,
    pub recommended_collectors: Vec<String>,
    pub schema_objects: Vec<BlueprintComponentItem>,
    pub schema_links: Vec<BlueprintComponentItem>,
    pub watchlists: Vec<BlueprintComponentItem>,
    pub views: Vec<BlueprintComponentItem>,
    pub hypotheses: Vec<BlueprintComponentItem>,
    pub component_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub already_present_count: Option<usize>,
}

/// `GET /v1/blueprints/studio` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintStudioView {
    pub passive_only: bool,
    pub no_active_collectors: bool,
    pub no_ai_writeback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub investigation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    pub blueprints: Vec<BlueprintStudioCard>,
}

/// Component toggles and identity for apply / dry-run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintApplyRequest {
    pub blueprint_id: String,
    /// Defaults to `true` so callers never mutate accidentally.
    #[serde(default = "default_true")]
    pub dry_run: bool,
    #[serde(default = "default_true")]
    pub include_schemas: bool,
    #[serde(default = "default_true")]
    pub include_watchlists: bool,
    #[serde(default = "default_true")]
    pub include_views: bool,
    #[serde(default = "default_true")]
    pub include_hypotheses: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Validated apply options after marking parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlueprintApplyOptions {
    pub blueprint_id: String,
    pub dry_run: bool,
    pub include_schemas: bool,
    pub include_watchlists: bool,
    pub include_views: bool,
    pub include_hypotheses: bool,
    pub marking: Option<Marking>,
    pub actor: Option<String>,
    pub reason: Option<String>,
}

/// Planned create/skip row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintPlanItem {
    pub kind: BlueprintComponentKind,
    pub slug: String,
    pub title: String,
}

/// Dry-run or commit report for blueprint apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintApplyReport {
    pub blueprint_id: String,
    pub dry_run: bool,
    pub passive_only: bool,
    pub no_active_collectors: bool,
    pub no_ai_writeback: bool,
    pub include_schemas: bool,
    pub include_watchlists: bool,
    pub include_views: bool,
    pub include_hypotheses: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<Marking>,
    pub would_create: Vec<BlueprintPlanItem>,
    pub would_skip: Vec<BlueprintPlanItem>,
    pub created: Vec<BlueprintPlanItem>,
    pub skipped: Vec<BlueprintPlanItem>,
    pub created_count: usize,
    pub skipped_count: usize,
    pub would_create_count: usize,
    pub would_skip_count: usize,
}

/// Apply / catalog error with HTTP mapping hints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlueprintError {
    pub message: String,
    pub not_found: bool,
}

impl BlueprintError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: false,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: true,
        }
    }

    pub fn is_not_found(&self) -> bool {
        self.not_found
    }
}

impl std::fmt::Display for BlueprintError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BlueprintError {}

/// Snapshot of existing case artifacts used for idempotent planning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlueprintCaseSnapshot {
    pub schema_objects: BTreeSet<String>,
    pub schema_links: BTreeSet<String>,
    pub watch_names: BTreeSet<String>,
    pub view_names: BTreeSet<String>,
    pub hypothesis_titles: BTreeSet<String>,
}

/// Rejects payloads larger than [`MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES`].
pub fn enforce_blueprint_payload_cap(byte_len: usize) -> Result<(), BlueprintError> {
    if byte_len > MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES {
        return Err(BlueprintError::bad_request(format!(
            "blueprint payload is {byte_len} bytes; maximum is {MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Canonical slug used for idempotent matching.
pub fn canonical_blueprint_slug(raw: &str) -> String {
    normalize_schema_identifier(raw)
}

/// Canonical name/title key (trim + lowercase).
pub fn canonical_blueprint_name(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

/// True when `id` is a built-in passive collector.
pub fn is_passive_builtin_collector(id: &str) -> bool {
    PASSIVE_BUILTIN_COLLECTORS
        .iter()
        .any(|known| *known == id.trim())
}

/// Returns the four curated blueprints in stable id order.
pub fn curated_blueprints() -> Vec<InvestigationBlueprint> {
    let mut blueprints = vec![
        infrastructure_attribution_blueprint(),
        corporate_beneficial_ownership_blueprint(),
        disinformation_network_blueprint(),
        threat_actor_tracking_blueprint(),
    ];
    blueprints.sort_by_key(|blueprint| blueprint.id.clone());
    blueprints
}

/// Looks up one curated blueprint by id.
pub fn blueprint_by_id(id: &str) -> Option<InvestigationBlueprint> {
    let wanted = id.trim();
    curated_blueprints()
        .into_iter()
        .find(|blueprint| blueprint.id == wanted)
}

/// Validates every curated blueprint (schema, OQL, watches, collectors, provenance).
pub fn validate_curated_blueprints() -> Result<(), BlueprintError> {
    let blueprints = curated_blueprints();
    if blueprints.len() != 4 {
        return Err(BlueprintError::bad_request(
            "blueprint catalog must contain exactly four templates",
        ));
    }
    let mut seen_ids = BTreeSet::new();
    for blueprint in &blueprints {
        if !seen_ids.insert(blueprint.id.clone()) {
            return Err(BlueprintError::bad_request(format!(
                "duplicate blueprint id {}",
                blueprint.id
            )));
        }
        validate_blueprint(blueprint)?;
    }
    Ok(())
}

/// Builds the studio catalog, optionally annotating presence against a case.
pub fn build_blueprint_studio(
    data: Option<&InvestigationData>,
    max_marking: Option<Marking>,
) -> Result<BlueprintStudioView, BlueprintError> {
    validate_curated_blueprints()?;
    let snapshot = data.map(|loaded| snapshot_for_inspection(loaded, max_marking));
    let mut cards: Vec<BlueprintStudioCard> = curated_blueprints()
        .iter()
        .map(|blueprint| studio_card(blueprint, snapshot.as_ref()))
        .collect();
    cards.sort_by_key(|card| card.id.clone());
    Ok(BlueprintStudioView {
        passive_only: true,
        no_active_collectors: true,
        no_ai_writeback: true,
        investigation_id: data.map(|loaded| loaded.investigation.id),
        max_marking,
        blueprints: cards,
    })
}

/// Parses and validates an apply request. Unknown blueprints are not-found.
pub fn validate_blueprint_apply_request(
    request: &BlueprintApplyRequest,
) -> Result<BlueprintApplyOptions, BlueprintError> {
    let blueprint_id = request.blueprint_id.trim();
    if blueprint_id.is_empty() {
        return Err(BlueprintError::bad_request("blueprint_id is required"));
    }
    if blueprint_by_id(blueprint_id).is_none() {
        return Err(BlueprintError::not_found(format!(
            "unknown blueprint {blueprint_id:?}"
        )));
    }
    let marking = match request
        .marking
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(raw) => Some(
            Marking::parse(raw).map_err(|error| BlueprintError::bad_request(error.to_string()))?,
        ),
    };
    Ok(BlueprintApplyOptions {
        blueprint_id: blueprint_id.to_string(),
        dry_run: request.dry_run,
        include_schemas: request.include_schemas,
        include_watchlists: request.include_watchlists,
        include_views: request.include_views,
        include_hypotheses: request.include_hypotheses,
        marking,
        actor: trimmed_optional(request.actor.as_deref()),
        reason: trimmed_optional(request.reason.as_deref()),
    })
}

/// Plans idempotent creates/skips against an unredacted store snapshot.
pub fn plan_blueprint_apply(
    data: &InvestigationData,
    options: &BlueprintApplyOptions,
) -> Result<
    (
        InvestigationBlueprint,
        Vec<BlueprintPlanItem>,
        Vec<BlueprintPlanItem>,
    ),
    BlueprintError,
> {
    let blueprint = blueprint_by_id(&options.blueprint_id).ok_or_else(|| {
        BlueprintError::not_found(format!("unknown blueprint {:?}", options.blueprint_id))
    })?;
    validate_blueprint(&blueprint)?;
    let snapshot = snapshot_from_data(data);
    let mut would_create = Vec::new();
    let mut would_skip = Vec::new();
    if options.include_schemas {
        plan_schema_items(&blueprint, &snapshot, &mut would_create, &mut would_skip);
    }
    if options.include_watchlists {
        plan_named_items(
            BlueprintComponentKind::Watchlist,
            blueprint
                .watchlists
                .iter()
                .map(|item| (item.slug.as_str(), item.name.as_str())),
            &snapshot.watch_names,
            &mut would_create,
            &mut would_skip,
        );
    }
    if options.include_views {
        plan_named_items(
            BlueprintComponentKind::SavedView,
            blueprint
                .views
                .iter()
                .map(|item| (item.slug.as_str(), item.name.as_str())),
            &snapshot.view_names,
            &mut would_create,
            &mut would_skip,
        );
    }
    if options.include_hypotheses {
        plan_named_items(
            BlueprintComponentKind::Hypothesis,
            blueprint
                .hypotheses
                .iter()
                .map(|item| (item.slug.as_str(), item.title.as_str())),
            &snapshot.hypothesis_titles,
            &mut would_create,
            &mut would_skip,
        );
    }
    would_create.sort_by_key(plan_sort_key);
    would_skip.sort_by_key(plan_sort_key);
    Ok((blueprint, would_create, would_skip))
}

/// Builds a dry-run or commit report from planned lists.
pub fn blueprint_apply_report(
    options: &BlueprintApplyOptions,
    would_create: Vec<BlueprintPlanItem>,
    would_skip: Vec<BlueprintPlanItem>,
    created: Vec<BlueprintPlanItem>,
    skipped: Vec<BlueprintPlanItem>,
) -> BlueprintApplyReport {
    BlueprintApplyReport {
        blueprint_id: options.blueprint_id.clone(),
        dry_run: options.dry_run,
        passive_only: true,
        no_active_collectors: true,
        no_ai_writeback: true,
        include_schemas: options.include_schemas,
        include_watchlists: options.include_watchlists,
        include_views: options.include_views,
        include_hypotheses: options.include_hypotheses,
        marking: options.marking,
        would_create_count: would_create.len(),
        would_skip_count: would_skip.len(),
        created_count: created.len(),
        skipped_count: skipped.len(),
        would_create,
        would_skip,
        created,
        skipped,
    }
}

/// Merges missing blueprint schema types into an existing case schema.
pub fn merge_blueprint_schema(
    existing: Option<&OntologySchema>,
    blueprint: &InvestigationBlueprint,
    missing_objects: &BTreeSet<String>,
    missing_links: &BTreeSet<String>,
) -> Result<OntologySchema, BlueprintError> {
    let mut schema = existing.cloned().unwrap_or(OntologySchema {
        mode: blueprint.schema_mode,
        object_types: Vec::new(),
        link_types: Vec::new(),
    });
    if existing.is_none() {
        schema.mode = blueprint.schema_mode;
    }
    for object in &blueprint.schema_objects {
        if missing_objects.contains(&canonical_blueprint_slug(&object.slug)) {
            schema.object_types.push(ObjectTypeSchema {
                name: object.name.clone(),
                description: object.description.clone(),
                properties: object.properties.clone(),
            });
        }
    }
    for link in &blueprint.schema_links {
        if missing_links.contains(&canonical_blueprint_slug(&link.slug)) {
            schema.link_types.push(LinkTypeSchema {
                kind: link.kind.clone(),
                description: link.description.clone(),
                allowed_sources: link.allowed_sources.clone(),
                allowed_targets: link.allowed_targets.clone(),
                allow_self_loop: false,
                max_per_source: None,
            });
        }
    }
    schema
        .object_types
        .sort_by_key(|object| canonical_blueprint_slug(&object.name));
    schema
        .link_types
        .sort_by_key(|link| canonical_blueprint_slug(&link.kind));
    validate_schema_definition(&schema).map_err(|error| BlueprintError::bad_request(error.message))
}

/// Snapshot used by apply (full store; never TLP-filtered so skips stay idempotent).
pub fn snapshot_from_data(data: &InvestigationData) -> BlueprintCaseSnapshot {
    let mut snapshot = BlueprintCaseSnapshot::default();
    if let Some(schema) = data.ontology_schema.as_ref() {
        for object in &schema.object_types {
            snapshot
                .schema_objects
                .insert(canonical_blueprint_slug(&object.name));
        }
        for link in &schema.link_types {
            snapshot
                .schema_links
                .insert(canonical_blueprint_slug(&link.kind));
        }
    }
    for rule in &data.watch_rules {
        snapshot
            .watch_names
            .insert(canonical_blueprint_name(&rule.name));
    }
    for view in &data.saved_views {
        snapshot
            .view_names
            .insert(canonical_blueprint_name(&view.name));
    }
    for hypothesis in &data.hypotheses {
        snapshot
            .hypothesis_titles
            .insert(canonical_blueprint_name(&hypothesis.title));
    }
    snapshot
}

fn snapshot_for_inspection(
    data: &InvestigationData,
    max_marking: Option<Marking>,
) -> BlueprintCaseSnapshot {
    match max_marking {
        Some(ceiling) => {
            let (redacted, _) = redact_investigation(data, ceiling);
            snapshot_from_data(&redacted)
        }
        None => snapshot_from_data(data),
    }
}

fn studio_card(
    blueprint: &InvestigationBlueprint,
    snapshot: Option<&BlueprintCaseSnapshot>,
) -> BlueprintStudioCard {
    let schema_objects = component_items(
        BlueprintComponentKind::SchemaObject,
        blueprint
            .schema_objects
            .iter()
            .map(|item| (item.slug.as_str(), item.name.as_str())),
        snapshot.map(|snap| &snap.schema_objects),
        true,
    );
    let schema_links = component_items(
        BlueprintComponentKind::SchemaLink,
        blueprint
            .schema_links
            .iter()
            .map(|item| (item.slug.as_str(), item.kind.as_str())),
        snapshot.map(|snap| &snap.schema_links),
        true,
    );
    let watchlists = component_items(
        BlueprintComponentKind::Watchlist,
        blueprint
            .watchlists
            .iter()
            .map(|item| (item.slug.as_str(), item.name.as_str())),
        snapshot.map(|snap| &snap.watch_names),
        false,
    );
    let views = component_items(
        BlueprintComponentKind::SavedView,
        blueprint
            .views
            .iter()
            .map(|item| (item.slug.as_str(), item.name.as_str())),
        snapshot.map(|snap| &snap.view_names),
        false,
    );
    let hypotheses = component_items(
        BlueprintComponentKind::Hypothesis,
        blueprint
            .hypotheses
            .iter()
            .map(|item| (item.slug.as_str(), item.title.as_str())),
        snapshot.map(|snap| &snap.hypothesis_titles),
        false,
    );
    let component_count = schema_objects.len()
        + schema_links.len()
        + watchlists.len()
        + views.len()
        + hypotheses.len();
    let (new_count, already_present_count) = if snapshot.is_some() {
        let present = count_presence(&schema_objects, BlueprintItemPresence::AlreadyPresent)
            + count_presence(&schema_links, BlueprintItemPresence::AlreadyPresent)
            + count_presence(&watchlists, BlueprintItemPresence::AlreadyPresent)
            + count_presence(&views, BlueprintItemPresence::AlreadyPresent)
            + count_presence(&hypotheses, BlueprintItemPresence::AlreadyPresent);
        (Some(component_count.saturating_sub(present)), Some(present))
    } else {
        (None, None)
    };
    BlueprintStudioCard {
        id: blueprint.id.clone(),
        title: blueprint.title.clone(),
        category: blueprint.category.clone(),
        summary: blueprint.summary.clone(),
        recommended_collectors: blueprint.recommended_collectors.clone(),
        schema_objects,
        schema_links,
        watchlists,
        views,
        hypotheses,
        component_count,
        new_count,
        already_present_count,
    }
}

fn component_items<'a>(
    kind: BlueprintComponentKind,
    rows: impl Iterator<Item = (&'a str, &'a str)>,
    existing: Option<&BTreeSet<String>>,
    slug_match: bool,
) -> Vec<BlueprintComponentItem> {
    let mut items: Vec<BlueprintComponentItem> = rows
        .map(|(slug, title)| {
            let presence = existing.map(|set| {
                let key = if slug_match {
                    canonical_blueprint_slug(slug)
                } else {
                    canonical_blueprint_name(title)
                };
                if set.contains(&key) {
                    BlueprintItemPresence::AlreadyPresent
                } else {
                    BlueprintItemPresence::New
                }
            });
            BlueprintComponentItem {
                kind,
                slug: slug.to_string(),
                title: title.to_string(),
                presence,
            }
        })
        .collect();
    items.sort_by_key(|item| item.slug.clone());
    items
}

fn count_presence(items: &[BlueprintComponentItem], wanted: BlueprintItemPresence) -> usize {
    items
        .iter()
        .filter(|item| item.presence == Some(wanted))
        .count()
}

fn plan_schema_items(
    blueprint: &InvestigationBlueprint,
    snapshot: &BlueprintCaseSnapshot,
    would_create: &mut Vec<BlueprintPlanItem>,
    would_skip: &mut Vec<BlueprintPlanItem>,
) {
    for object in &blueprint.schema_objects {
        push_plan_item(
            BlueprintComponentKind::SchemaObject,
            &object.slug,
            &object.name,
            snapshot
                .schema_objects
                .contains(&canonical_blueprint_slug(&object.slug)),
            would_create,
            would_skip,
        );
    }
    for link in &blueprint.schema_links {
        push_plan_item(
            BlueprintComponentKind::SchemaLink,
            &link.slug,
            &link.kind,
            snapshot
                .schema_links
                .contains(&canonical_blueprint_slug(&link.slug)),
            would_create,
            would_skip,
        );
    }
}

fn plan_named_items<'a>(
    kind: BlueprintComponentKind,
    rows: impl Iterator<Item = (&'a str, &'a str)>,
    existing: &BTreeSet<String>,
    would_create: &mut Vec<BlueprintPlanItem>,
    would_skip: &mut Vec<BlueprintPlanItem>,
) {
    for (slug, title) in rows {
        push_plan_item(
            kind,
            slug,
            title,
            existing.contains(&canonical_blueprint_name(title)),
            would_create,
            would_skip,
        );
    }
}

fn push_plan_item(
    kind: BlueprintComponentKind,
    slug: &str,
    title: &str,
    already_present: bool,
    would_create: &mut Vec<BlueprintPlanItem>,
    would_skip: &mut Vec<BlueprintPlanItem>,
) {
    let item = BlueprintPlanItem {
        kind,
        slug: slug.to_string(),
        title: title.to_string(),
    };
    if already_present {
        would_skip.push(item);
    } else {
        would_create.push(item);
    }
}

fn plan_sort_key(item: &BlueprintPlanItem) -> (BlueprintComponentKind, String) {
    (item.kind, item.slug.clone())
}

fn validate_blueprint(blueprint: &InvestigationBlueprint) -> Result<(), BlueprintError> {
    if blueprint.id.trim().is_empty() || blueprint.title.trim().is_empty() {
        return Err(BlueprintError::bad_request(
            "blueprint id and title are required",
        ));
    }
    let schema = merge_blueprint_schema(
        None,
        blueprint,
        &blueprint
            .schema_objects
            .iter()
            .map(|item| canonical_blueprint_slug(&item.slug))
            .collect(),
        &blueprint
            .schema_links
            .iter()
            .map(|item| canonical_blueprint_slug(&item.slug))
            .collect(),
    )?;
    validate_schema_definition(&schema)
        .map_err(|error| BlueprintError::bad_request(error.message))?;
    for collector in &blueprint.recommended_collectors {
        if !is_passive_builtin_collector(collector) {
            return Err(BlueprintError::bad_request(format!(
                "blueprint {} recommends non-passive collector {collector:?}",
                blueprint.id
            )));
        }
    }
    for watch in &blueprint.watchlists {
        watch.condition.validate().map_err(|error| {
            BlueprintError::bad_request(format!(
                "blueprint {} watchlist {}: {error}",
                blueprint.id, watch.slug
            ))
        })?;
    }
    for view in &blueprint.views {
        parse_oql(&view.query).map_err(|error| {
            BlueprintError::bad_request(format!(
                "blueprint {} view {}: {error}",
                blueprint.id, view.slug
            ))
        })?;
    }
    for hypothesis in &blueprint.hypotheses {
        if hypothesis.provenance != Provenance::Analyst {
            return Err(BlueprintError::bad_request(format!(
                "blueprint {} hypothesis {} must be analyst-seeded",
                blueprint.id, hypothesis.slug
            )));
        }
        if hypothesis.title.trim().is_empty() || hypothesis.statement.trim().is_empty() {
            return Err(BlueprintError::bad_request(format!(
                "blueprint {} hypothesis {} needs a title and statement",
                blueprint.id, hypothesis.slug
            )));
        }
    }
    Ok(())
}

fn trimmed_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
}

fn property(key: &str, value_type: PropertyValueType, description: &str) -> PropertySchema {
    PropertySchema {
        key: key.to_string(),
        value_type,
        required: false,
        allow_multiple: true,
        description: description.to_string(),
    }
}

fn schema_object(
    slug: &str,
    description: &str,
    properties: Vec<PropertySchema>,
) -> BlueprintSchemaObject {
    BlueprintSchemaObject {
        slug: slug.to_string(),
        name: slug.to_string(),
        description: description.to_string(),
        properties,
    }
}

fn schema_link(
    kind: &str,
    description: &str,
    sources: &[&str],
    targets: &[&str],
) -> BlueprintSchemaLink {
    BlueprintSchemaLink {
        slug: kind.to_string(),
        kind: kind.to_string(),
        description: description.to_string(),
        allowed_sources: sources.iter().map(|value| (*value).to_string()).collect(),
        allowed_targets: targets.iter().map(|value| (*value).to_string()).collect(),
    }
}

fn watchlist(
    slug: &str,
    name: &str,
    severity: WatchSeverity,
    condition: WatchCondition,
) -> BlueprintWatchlist {
    BlueprintWatchlist {
        slug: slug.to_string(),
        name: name.to_string(),
        severity,
        condition,
    }
}

fn saved_view(slug: &str, name: &str, description: &str, query: &str) -> BlueprintSavedView {
    BlueprintSavedView {
        slug: slug.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        query: query.to_string(),
    }
}

fn hypothesis(slug: &str, title: &str, statement: &str) -> BlueprintHypothesis {
    BlueprintHypothesis {
        slug: slug.to_string(),
        title: title.to_string(),
        statement: statement.to_string(),
        provenance: Provenance::Analyst,
    }
}

fn infrastructure_attribution_blueprint() -> InvestigationBlueprint {
    InvestigationBlueprint {
        id: "infrastructure-attribution".into(),
        title: "Infrastructure Attribution & Hosting Pivot".into(),
        category: "infrastructure".into(),
        summary: "Passive hosting, DNS, certificate, and ASN pivots for attributing public infrastructure without active probing.".into(),
        schema_mode: SchemaMode::Advisory,
        schema_objects: vec![
            schema_object(
                "domain",
                "Registered domain observed through passive DNS or RDAP.",
                vec![
                    property("registrar", PropertyValueType::String, "RDAP registrar name"),
                    property("created", PropertyValueType::Timestamp, "Registration timestamp"),
                ],
            ),
            schema_object(
                "hostname",
                "Hostname or nameserver published in DNS.",
                vec![property("role", PropertyValueType::String, "NS, MX, or web host")],
            ),
            schema_object(
                "ip",
                "Address observed through passive DNS or TLS.",
                vec![property("asn", PropertyValueType::String, "Announcing ASN")],
            ),
            schema_object(
                "asn",
                "Autonomous system announced for observed addresses.",
                vec![property("org", PropertyValueType::String, "ASN organization")],
            ),
            schema_object(
                "certificate",
                "Certificate observed in CT logs or a TLS handshake.",
                vec![property("issuer", PropertyValueType::String, "Certificate issuer")],
            ),
            schema_object(
                "organization",
                "Hosting or registrant organization named in public records.",
                vec![property("country", PropertyValueType::String, "Published country")],
            ),
        ],
        schema_links: vec![
            schema_link("resolves_to", "Domain or host resolves to an address.", &["domain", "hostname"], &["ip"]),
            schema_link("announced_by", "Address is announced by an ASN.", &["ip"], &["asn"]),
            schema_link("registered_with", "Domain is registered with a registrar organization.", &["domain"], &["organization"]),
            schema_link("presents_certificate", "Host presents a certificate.", &["hostname", "domain"], &["certificate"]),
            schema_link("hosted_on", "Service is hosted on observed infrastructure.", &["domain", "hostname"], &["ip", "asn"]),
            schema_link("uses_nameserver", "Domain publishes a nameserver.", &["domain"], &["hostname"]),
        ],
        watchlists: vec![
            watchlist(
                "infra-domains",
                "infra domains present",
                WatchSeverity::Medium,
                WatchCondition::OqlMatchCount {
                    query: "kind = domain".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "infra-schema-gaps",
                "infra schema gaps",
                WatchSeverity::Low,
                WatchCondition::SchemaViolation { min_violations: 1 },
            ),
            watchlist(
                "infra-bridges",
                "infra hosting bridges",
                WatchSeverity::High,
                WatchCondition::BridgeDetected { min_bridges: 1 },
            ),
        ],
        views: vec![
            saved_view(
                "infra-domains",
                "infra-domains",
                "Domains collected for hosting attribution.",
                "kind = domain",
            ),
            saved_view(
                "infra-addresses",
                "infra-addresses",
                "Addresses linked from DNS or TLS observations.",
                "kind = ip AND degree >= 1",
            ),
            saved_view(
                "infra-certificates",
                "infra-certificates",
                "Certificates observed in CT or TLS.",
                "kind = certificate",
            ),
        ],
        hypotheses: vec![
            hypothesis(
                "infra-shared-hosting",
                "Observed domains share a hosting operator",
                "Analyst-seeded template: public DNS, RDAP, and certificate records may show that the seed domains share hosting infrastructure. This is a starter claim, not a collected fact.",
            ),
            hypothesis(
                "infra-asn-cluster",
                "Addresses cluster in one announcing ASN",
                "Analyst-seeded template: passive IP intelligence may show the observed addresses announced by the same ASN. Confirm with collected records before treating this as supported.",
            ),
            hypothesis(
                "infra-unrelated-providers",
                "Infrastructure belongs to unrelated providers",
                "Analyst-seeded competing claim: the observed hosts may be ordinary multi-tenant infrastructure with no shared operator.",
            ),
        ],
        recommended_collectors: vec![
            "dns".into(),
            "rdap".into(),
            "tls".into(),
            "ct".into(),
            "ip".into(),
            "http".into(),
            "subdomain".into(),
        ],
    }
}

fn corporate_beneficial_ownership_blueprint() -> InvestigationBlueprint {
    InvestigationBlueprint {
        id: "corporate-beneficial-ownership".into(),
        title: "Corporate Registry & Beneficial Ownership".into(),
        category: "corporate".into(),
        summary: "Passive registry, domain, and public-record pivots for mapping organizations, officers, and beneficial-ownership leads.".into(),
        schema_mode: SchemaMode::Advisory,
        schema_objects: vec![
            schema_object(
                "organization",
                "Legal entity named in a public registry or filing.",
                vec![
                    property("jurisdiction", PropertyValueType::String, "Registry jurisdiction"),
                    property("status", PropertyValueType::String, "Published company status"),
                ],
            ),
            schema_object(
                "person",
                "Officer, director, or beneficial owner named in public records.",
                vec![property("role", PropertyValueType::String, "Published role")],
            ),
            schema_object(
                "domain",
                "Domain registered to or operated by the organization.",
                vec![property("registrar", PropertyValueType::String, "RDAP registrar")],
            ),
            schema_object(
                "email",
                "Public contact address associated with the organization.",
                vec![property("source", PropertyValueType::String, "Where the address was published")],
            ),
            schema_object(
                "location",
                "Registered office or published place of business.",
                vec![property("country", PropertyValueType::String, "Country of the address")],
            ),
        ],
        schema_links: vec![
            schema_link("registered_to", "Domain is registered to an organization or person.", &["domain"], &["organization", "person"]),
            schema_link("operated_by", "Asset is operated by an organization.", &["domain", "email"], &["organization"]),
            schema_link("mentions", "Record mentions a person, organization, or place.", &["organization", "domain"], &["person", "location", "email"]),
            schema_link("registered_with", "Organization or domain is filed with a registry.", &["organization", "domain"], &["organization"]),
        ],
        watchlists: vec![
            watchlist(
                "corp-organizations",
                "corp organizations present",
                WatchSeverity::Medium,
                WatchCondition::OqlMatchCount {
                    query: "kind = organization".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "corp-schema-gaps",
                "corp schema gaps",
                WatchSeverity::Low,
                WatchCondition::SchemaViolation { min_violations: 1 },
            ),
            watchlist(
                "corp-cross-case",
                "corp cross-case overlaps",
                WatchSeverity::High,
                WatchCondition::CrossCasePivot { min_overlaps: 1 },
            ),
        ],
        views: vec![
            saved_view(
                "corp-organizations",
                "corp-organizations",
                "Organizations named in registry or RDAP records.",
                "kind = organization",
            ),
            saved_view(
                "corp-officers",
                "corp-officers",
                "People named as officers or owners.",
                "kind = person",
            ),
            saved_view(
                "corp-domains",
                "corp-domains",
                "Domains tied to the corporate graph.",
                "kind = domain AND has rel registered_to",
            ),
        ],
        hypotheses: vec![
            hypothesis(
                "corp-common-owner",
                "Named organizations share a beneficial owner",
                "Analyst-seeded template: public registry and RDAP records may show overlapping officers or owners. This starter claim is not a collected fact.",
            ),
            hypothesis(
                "corp-nominee-layer",
                "A nominee layer conceals the controlling party",
                "Analyst-seeded template: published officers may be nominees. Confirm with collected filings before scoring this hypothesis.",
            ),
            hypothesis(
                "corp-unrelated-entities",
                "The organizations are unrelated counterparties",
                "Analyst-seeded competing claim: shared names or addresses may be coincidental and the entities independently controlled.",
            ),
        ],
        recommended_collectors: vec![
            "rdap".into(),
            "dns".into(),
            "http".into(),
            "email".into(),
            "file".into(),
        ],
    }
}

fn disinformation_network_blueprint() -> InvestigationBlueprint {
    InvestigationBlueprint {
        id: "disinformation-network".into(),
        title: "Coordinated Information & Domain Network".into(),
        category: "information".into(),
        summary: "Passive domain, URL, and public-profile pivots for mapping coordinated information networks without active collection.".into(),
        schema_mode: SchemaMode::Advisory,
        schema_objects: vec![
            schema_object(
                "domain",
                "Domain publishing coordinated content.",
                vec![property("registrar", PropertyValueType::String, "RDAP registrar")],
            ),
            schema_object(
                "url",
                "Public URL observed in collected pages or referrals.",
                vec![property("title", PropertyValueType::String, "Published page title")],
            ),
            schema_object(
                "hostname",
                "Host serving coordinated pages.",
                vec![property("role", PropertyValueType::String, "Web or redirect host")],
            ),
            schema_object(
                "username",
                "Public handle that amplifies the network.",
                vec![property("platform", PropertyValueType::String, "Public platform name")],
            ),
            schema_object(
                "organization",
                "Publisher or operator named on the sites.",
                vec![property("role", PropertyValueType::String, "Publisher or operator")],
            ),
        ],
        schema_links: vec![
            schema_link("links_to", "Page or host links to another public URL or host.", &["url", "hostname", "domain"], &["url", "hostname", "domain"]),
            schema_link("redirects_to", "URL redirects to another public URL.", &["url"], &["url"]),
            schema_link("registered_with", "Domain is registered with a registrar.", &["domain"], &["organization"]),
            schema_link("subdomain_of", "Hostname is a subdomain of a seed domain.", &["hostname"], &["domain"]),
            schema_link("mentions", "Page or profile mentions a handle or organization.", &["url", "username"], &["username", "organization", "domain"]),
        ],
        watchlists: vec![
            watchlist(
                "info-domains",
                "info domains present",
                WatchSeverity::Medium,
                WatchCondition::OqlMatchCount {
                    query: "kind = domain".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "info-urls",
                "info urls present",
                WatchSeverity::Low,
                WatchCondition::OqlMatchCount {
                    query: "kind = url".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "info-cycles",
                "info referral cycles",
                WatchSeverity::High,
                WatchCondition::CycleDetected {
                    directed: true,
                    max_cycle_len: 5,
                    min_cycles: 1,
                },
            ),
        ],
        views: vec![
            saved_view(
                "info-domains",
                "info-domains",
                "Domains in the information network.",
                "kind = domain",
            ),
            saved_view(
                "info-urls",
                "info-urls",
                "Public URLs collected from the network.",
                "kind = url",
            ),
            saved_view(
                "info-handles",
                "info-handles",
                "Public usernames amplifying the network.",
                "kind = username",
            ),
        ],
        hypotheses: vec![
            hypothesis(
                "info-coordinated-publishers",
                "The sites are a coordinated publishing network",
                "Analyst-seeded template: shared hosting, registration, and outbound links may indicate coordination. This is a starter claim, not a collected fact.",
            ),
            hypothesis(
                "info-shared-operator",
                "A single operator controls the seed domains",
                "Analyst-seeded template: RDAP, DNS, and certificate overlap may point to one operator. Confirm with collected records.",
            ),
            hypothesis(
                "info-independent-sites",
                "The sites are independent publishers",
                "Analyst-seeded competing claim: topical similarity may not imply coordination or shared control.",
            ),
        ],
        recommended_collectors: vec![
            "dns".into(),
            "rdap".into(),
            "http".into(),
            "tls".into(),
            "ct".into(),
            "username".into(),
            "subdomain".into(),
        ],
    }
}

fn threat_actor_tracking_blueprint() -> InvestigationBlueprint {
    InvestigationBlueprint {
        id: "threat-actor-tracking".into(),
        title: "Threat Actor & Passive Indicator Tracking".into(),
        category: "threat".into(),
        summary: "Passive indicator tracking across domains, addresses, handles, repositories, and files. No active scanning or exploitation.".into(),
        schema_mode: SchemaMode::Advisory,
        schema_objects: vec![
            schema_object(
                "username",
                "Public handle associated with a tracked actor.",
                vec![property("platform", PropertyValueType::String, "Public platform")],
            ),
            schema_object(
                "email",
                "Public email indicator.",
                vec![property("source", PropertyValueType::String, "Where the address was published")],
            ),
            schema_object(
                "domain",
                "Domain indicator from public reporting or collection.",
                vec![property("registrar", PropertyValueType::String, "RDAP registrar")],
            ),
            schema_object(
                "ip",
                "Address indicator from passive DNS or public reporting.",
                vec![property("asn", PropertyValueType::String, "Announcing ASN")],
            ),
            schema_object(
                "repository",
                "Public repository associated with the actor or tooling.",
                vec![property("owner", PropertyValueType::String, "Public repository owner")],
            ),
            schema_object(
                "file",
                "Public file or sample hash recorded as an indicator.",
                vec![property("sha256", PropertyValueType::String, "Content hash")],
            ),
        ],
        schema_links: vec![
            schema_link("resolves_to", "Domain resolves to an address.", &["domain"], &["ip"]),
            schema_link("mentions", "Repository, file, or page mentions an indicator.", &["repository", "file", "domain"], &["username", "email", "domain", "ip"]),
            schema_link("contributed_to", "Email contributed to a public repository.", &["email"], &["repository"]),
            schema_link("registered_to", "Domain is registered to a handle or mailbox.", &["domain"], &["username", "email", "organization"]),
        ],
        watchlists: vec![
            watchlist(
                "actor-domains",
                "actor domains present",
                WatchSeverity::Medium,
                WatchCondition::OqlMatchCount {
                    query: "kind = domain".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "actor-handles",
                "actor handles present",
                WatchSeverity::Low,
                WatchCondition::OqlMatchCount {
                    query: "kind = username".into(),
                    min_matches: 1,
                },
            ),
            watchlist(
                "actor-bridges",
                "actor indicator bridges",
                WatchSeverity::High,
                WatchCondition::BridgeDetected { min_bridges: 1 },
            ),
        ],
        views: vec![
            saved_view(
                "actor-indicators",
                "actor-indicators",
                "Domain and address indicators.",
                "kind = domain OR kind = ip",
            ),
            saved_view(
                "actor-handles",
                "actor-handles",
                "Public handles and mailboxes.",
                "kind = username OR kind = email",
            ),
            saved_view(
                "actor-repos",
                "actor-repos",
                "Public repositories tied to the actor graph.",
                "kind = repository",
            ),
        ],
        hypotheses: vec![
            hypothesis(
                "actor-same-operator",
                "The indicators belong to one operator",
                "Analyst-seeded template: overlapping handles, mailboxes, and infrastructure may identify one operator. This starter claim is not a collected fact.",
            ),
            hypothesis(
                "actor-shared-tooling",
                "The actor reuses publicly observed tooling",
                "Analyst-seeded template: public repositories and file hashes may show reused tooling. Confirm with collected sources.",
            ),
            hypothesis(
                "actor-unrelated-indicators",
                "The indicators are unrelated or commodity",
                "Analyst-seeded competing claim: shared infrastructure or tools may be commodity and not actor-specific.",
            ),
        ],
        recommended_collectors: vec![
            "dns".into(),
            "rdap".into(),
            "ip".into(),
            "http".into(),
            "tls".into(),
            "ct".into(),
            "username".into(),
            "email".into(),
            "repository".into(),
            "file".into(),
        ],
    }
}

/// True when a stored hypothesis title matches a blueprint starter title.
pub fn hypothesis_title_present(hypotheses: &[Hypothesis], title: &str) -> bool {
    let wanted = canonical_blueprint_name(title);
    hypotheses
        .iter()
        .any(|hypothesis| canonical_blueprint_name(&hypothesis.title) == wanted)
}

/// True when a stored watchlist name matches a blueprint starter name.
pub fn watch_name_present(rules: &[WatchRule], name: &str) -> bool {
    let wanted = canonical_blueprint_name(name);
    rules
        .iter()
        .any(|rule| canonical_blueprint_name(&rule.name) == wanted)
}

/// True when a stored saved-view name matches a blueprint starter name.
pub fn view_name_present(views: &[SavedView], name: &str) -> bool {
    let wanted = canonical_blueprint_name(name);
    views
        .iter()
        .any(|view| canonical_blueprint_name(&view.name) == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Investigation, now};

    fn empty_case() -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(7),
            name: "Blueprint Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpGreen,
            created_at: now(),
            updated_at: now(),
        })
    }

    #[test]
    fn catalog_has_four_passive_blueprints() {
        validate_curated_blueprints().expect("catalog");
        let view = build_blueprint_studio(None, None).expect("studio");
        assert!(view.passive_only);
        assert!(view.no_active_collectors);
        assert!(view.no_ai_writeback);
        assert_eq!(view.blueprints.len(), 4);
        let ids: Vec<&str> = view
            .blueprints
            .iter()
            .map(|card| card.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "corporate-beneficial-ownership",
                "disinformation-network",
                "infrastructure-attribution",
                "threat-actor-tracking",
            ]
        );
        for card in &view.blueprints {
            assert!(card.new_count.is_none());
            for collector in &card.recommended_collectors {
                assert!(is_passive_builtin_collector(collector), "{collector}");
            }
            for hypothesis in blueprint_by_id(&card.id).expect("bp").hypotheses {
                assert_eq!(hypothesis.provenance, Provenance::Analyst);
            }
        }
    }

    #[test]
    fn inspection_marks_existing_items_already_present() {
        let mut data = empty_case();
        let blueprint = blueprint_by_id("infrastructure-attribution").expect("bp");
        data.ontology_schema = Some(
            merge_blueprint_schema(
                None,
                &blueprint,
                &blueprint
                    .schema_objects
                    .iter()
                    .map(|item| canonical_blueprint_slug(&item.slug))
                    .collect(),
                &BTreeSet::new(),
            )
            .expect("schema"),
        );
        data.watch_rules.push(WatchRule {
            id: Uuid::from_u128(11),
            investigation_id: data.investigation.id,
            name: "infra domains present".into(),
            severity: WatchSeverity::Medium,
            condition: WatchCondition::OqlMatchCount {
                query: "kind = domain".into(),
                min_matches: 1,
            },
            enabled: true,
            max_marking: None,
            created_at: now(),
            updated_at: now(),
        });
        let view = build_blueprint_studio(Some(&data), Some(Marking::TlpGreen)).expect("studio");
        let card = view
            .blueprints
            .iter()
            .find(|card| card.id == "infrastructure-attribution")
            .expect("card");
        assert!(card.already_present_count.expect("present") >= 7);
        assert!(card.new_count.expect("new") > 0);
        assert_eq!(
            card.schema_objects[0].presence,
            Some(BlueprintItemPresence::AlreadyPresent)
        );
    }

    #[test]
    fn omitted_dry_run_defaults_to_true() {
        let request: BlueprintApplyRequest =
            serde_json::from_str(r#"{"blueprint_id":"infrastructure-attribution"}"#)
                .expect("parse");
        assert!(request.dry_run);
        assert!(request.include_schemas);
        let options = validate_blueprint_apply_request(&request).expect("valid");
        assert!(options.dry_run);
    }

    #[test]
    fn unknown_blueprint_is_not_found() {
        let request = BlueprintApplyRequest {
            blueprint_id: "missing-template".into(),
            dry_run: true,
            include_schemas: true,
            include_watchlists: true,
            include_views: true,
            include_hypotheses: true,
            marking: None,
            actor: None,
            reason: None,
        };
        let error = validate_blueprint_apply_request(&request).expect_err("missing");
        assert!(error.is_not_found());
    }

    #[test]
    fn invalid_marking_is_bad_request() {
        let request = BlueprintApplyRequest {
            blueprint_id: "infrastructure-attribution".into(),
            dry_run: true,
            include_schemas: true,
            include_watchlists: true,
            include_views: true,
            include_hypotheses: true,
            marking: Some("tlp:purple".into()),
            actor: None,
            reason: None,
        };
        let error = validate_blueprint_apply_request(&request).expect_err("marking");
        assert!(!error.is_not_found());
    }

    #[test]
    fn plan_is_idempotent_after_snapshot_fill() {
        let data = empty_case();
        let options = BlueprintApplyOptions {
            blueprint_id: "threat-actor-tracking".into(),
            dry_run: true,
            include_schemas: true,
            include_watchlists: true,
            include_views: true,
            include_hypotheses: true,
            marking: None,
            actor: None,
            reason: None,
        };
        let (_, create, skip) = plan_blueprint_apply(&data, &options).expect("plan");
        assert!(!create.is_empty());
        assert!(skip.is_empty());
        let mut filled = data;
        let blueprint = blueprint_by_id("threat-actor-tracking").expect("bp");
        filled.ontology_schema = Some(
            merge_blueprint_schema(
                None,
                &blueprint,
                &blueprint
                    .schema_objects
                    .iter()
                    .map(|item| canonical_blueprint_slug(&item.slug))
                    .collect(),
                &blueprint
                    .schema_links
                    .iter()
                    .map(|item| canonical_blueprint_slug(&item.slug))
                    .collect(),
            )
            .expect("schema"),
        );
        for watch in &blueprint.watchlists {
            filled.watch_rules.push(WatchRule {
                id: Uuid::new_v4(),
                investigation_id: filled.investigation.id,
                name: watch.name.clone(),
                severity: watch.severity,
                condition: watch.condition.clone(),
                enabled: true,
                max_marking: None,
                created_at: now(),
                updated_at: now(),
            });
        }
        for view in &blueprint.views {
            filled.saved_views.push(SavedView {
                id: Uuid::new_v4(),
                investigation_id: filled.investigation.id,
                name: view.name.clone(),
                description: view.description.clone(),
                query: view.query.clone(),
                default_max_marking: None,
                created_at: now(),
                updated_at: now(),
            });
        }
        for hypothesis in &blueprint.hypotheses {
            filled.hypotheses.push(Hypothesis {
                id: Uuid::new_v4(),
                investigation_id: filled.investigation.id,
                seq: 1,
                title: hypothesis.title.clone(),
                statement: hypothesis.statement.clone(),
                status: crate::model::HypothesisStatus::Open,
                marking: Marking::TlpGreen,
                provenance: Provenance::Analyst,
                created_at: now(),
                updated_at: now(),
            });
        }
        let (_, create_again, skip_again) = plan_blueprint_apply(&filled, &options).expect("again");
        assert!(create_again.is_empty());
        assert_eq!(skip_again.len(), create.len());
    }

    #[test]
    fn payload_cap_rejects_oversize() {
        let error =
            enforce_blueprint_payload_cap(MAX_BLUEPRINT_APPLY_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(!error.is_not_found());
    }

    #[test]
    fn component_toggles_limit_the_plan() {
        let data = empty_case();
        let options = BlueprintApplyOptions {
            blueprint_id: "disinformation-network".into(),
            dry_run: true,
            include_schemas: false,
            include_watchlists: false,
            include_views: true,
            include_hypotheses: false,
            marking: None,
            actor: None,
            reason: None,
        };
        let (_, create, skip) = plan_blueprint_apply(&data, &options).expect("plan");
        assert!(skip.is_empty());
        assert!(
            create
                .iter()
                .all(|item| item.kind == BlueprintComponentKind::SavedView)
        );
        assert_eq!(create.len(), 3);
    }
}
