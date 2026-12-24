//! Declarative passive watchlists and deterministic alerting.
//!
//! Evaluation is strictly local and analytical: it never runs collectors, never
//! spawns subprocesses, never auto-merges entities, and never silently mutates
//! collected facts. Alerts are always [`Provenance::Analytical`].

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::common::{Provenance, Timestamp, now};
use super::graph_intel::find_bridges_and_articulations;
use super::marking::Marking;
use super::motifs::{
    CyclesOptions, DEFAULT_CYCLE_STEP_BUDGET, DEFAULT_MAX_CYCLES, MAX_MAX_CYCLE_LEN,
    MIN_MAX_CYCLE_LEN, detect_cycles,
};
use super::oql::{OqlEvalContext, evaluate_oql, parse_oql};
use super::pivot::{DEFAULT_MIN_CASES, PivotOptions, case_overlaps};
use super::redaction::redact_investigation;
use super::schema::{SchemaValidationOptions, validate_investigation_schema};
use super::workspace::InvestigationData;

/// Maximum trimmed watch-rule name length.
pub const MAX_WATCH_RULE_NAME_LEN: usize = 120;

/// Severity of a watch rule / alert. Ordered from least to most severe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchSeverity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl WatchSeverity {
    pub const ALL: [WatchSeverity; 5] = [
        WatchSeverity::Info,
        WatchSeverity::Low,
        WatchSeverity::Medium,
        WatchSeverity::High,
        WatchSeverity::Critical,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WatchSeverity::Info => "info",
            WatchSeverity::Low => "low",
            WatchSeverity::Medium => "medium",
            WatchSeverity::High => "high",
            WatchSeverity::Critical => "critical",
        }
    }

    pub fn parse(value: &str) -> Result<WatchSeverity, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "info" | "informational" => Ok(WatchSeverity::Info),
            "low" => Ok(WatchSeverity::Low),
            "medium" | "med" | "moderate" => Ok(WatchSeverity::Medium),
            "high" => Ok(WatchSeverity::High),
            "critical" | "crit" => Ok(WatchSeverity::Critical),
            other => Err(format!(
                "unknown watch severity {other:?}; use info, low, medium, high, or critical"
            )),
        }
    }
}

impl std::fmt::Display for WatchSeverity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Declarative condition evaluated against a case snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WatchCondition {
    /// Fire when an OQL query returns at least `min_matches` entities under the ceiling.
    OqlMatchCount { query: String, min_matches: usize },
    /// Fire when schema conformance finds at least `min_violations` violations.
    SchemaViolation { min_violations: usize },
    /// Fire when bridge detection finds at least `min_bridges` cut-edges.
    BridgeDetected { min_bridges: usize },
    /// Fire when bounded cycle detection finds at least `min_cycles` cycles.
    CycleDetected {
        directed: bool,
        max_cycle_len: usize,
        min_cycles: usize,
    },
    /// Fire when cross-case pivot finds at least `min_overlaps` shared keys under the ceiling.
    CrossCasePivot { min_overlaps: usize },
}

impl WatchCondition {
    pub fn kind_key(&self) -> &'static str {
        match self {
            WatchCondition::OqlMatchCount { .. } => "oql_match_count",
            WatchCondition::SchemaViolation { .. } => "schema_violation",
            WatchCondition::BridgeDetected { .. } => "bridge_detected",
            WatchCondition::CycleDetected { .. } => "cycle_detected",
            WatchCondition::CrossCasePivot { .. } => "cross_case_pivot",
        }
    }

    /// Validates bounds and, for OQL, parses the query text at creation time.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            WatchCondition::OqlMatchCount { query, min_matches } => {
                if *min_matches < 1 {
                    return Err("min_matches must be >= 1".into());
                }
                parse_oql(query).map_err(|error| error.to_string())?;
                Ok(())
            }
            WatchCondition::SchemaViolation { min_violations } => {
                if *min_violations < 1 {
                    return Err("min_violations must be >= 1".into());
                }
                Ok(())
            }
            WatchCondition::BridgeDetected { min_bridges } => {
                if *min_bridges < 1 {
                    return Err("min_bridges must be >= 1".into());
                }
                Ok(())
            }
            WatchCondition::CycleDetected {
                max_cycle_len,
                min_cycles,
                ..
            } => {
                if *min_cycles < 1 {
                    return Err("min_cycles must be >= 1".into());
                }
                if !(MIN_MAX_CYCLE_LEN..=MAX_MAX_CYCLE_LEN).contains(max_cycle_len) {
                    return Err(format!(
                        "max_cycle_len must be in {MIN_MAX_CYCLE_LEN}..={MAX_MAX_CYCLE_LEN}; got {max_cycle_len}"
                    ));
                }
                Ok(())
            }
            WatchCondition::CrossCasePivot { min_overlaps } => {
                if *min_overlaps < 1 {
                    return Err("min_overlaps must be >= 1".into());
                }
                Ok(())
            }
        }
    }
}

/// One declarative watch rule bound to an investigation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRule {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub name: String,
    pub severity: WatchSeverity,
    pub condition: WatchCondition,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl WatchRule {
    /// Validates name and condition. Trims the name.
    pub fn validate_new(
        investigation_id: Uuid,
        name: &str,
        severity: WatchSeverity,
        condition: WatchCondition,
        enabled: bool,
        max_marking: Option<Marking>,
    ) -> Result<WatchRule, String> {
        let name = normalize_rule_name(name)?;
        condition.validate()?;
        let stamp = now();
        Ok(WatchRule {
            id: Uuid::new_v4(),
            investigation_id,
            name,
            severity,
            condition,
            enabled,
            max_marking,
            created_at: stamp,
            updated_at: stamp,
        })
    }
}

/// Lifecycle status of an alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertStatus {
    Open,
    Acknowledged,
    Dismissed,
    Resolved,
}

impl AlertStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AlertStatus::Open => "open",
            AlertStatus::Acknowledged => "acknowledged",
            AlertStatus::Dismissed => "dismissed",
            AlertStatus::Resolved => "resolved",
        }
    }

    pub fn parse(value: &str) -> Result<AlertStatus, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "open" => Ok(AlertStatus::Open),
            "acknowledged" | "ack" => Ok(AlertStatus::Acknowledged),
            "dismissed" | "dismiss" => Ok(AlertStatus::Dismissed),
            "resolved" | "resolve" => Ok(AlertStatus::Resolved),
            other => Err(format!(
                "unknown alert status {other:?}; use open, acknowledged, dismissed, or resolved"
            )),
        }
    }

    /// Statuses that block duplicate alert creation for the same fingerprint.
    pub fn blocks_duplicate(self) -> bool {
        matches!(self, AlertStatus::Open | AlertStatus::Acknowledged)
    }
}

impl std::fmt::Display for AlertStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A deterministic analytical alert produced by evaluating a watch rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub rule_id: Uuid,
    pub rule_name: String,
    pub severity: WatchSeverity,
    pub status: AlertStatus,
    pub provenance: Provenance,
    pub fingerprint: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub matched_entity_ids: Vec<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triaged_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage_note: Option<String>,
}

/// Result of [`evaluate_watches`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchEvaluationReport {
    pub evaluated_rules: usize,
    pub triggered_rules: usize,
    pub created_alerts: usize,
    pub deduped_alerts: usize,
    pub auto_resolved_alerts: usize,
    pub alerts: Vec<Alert>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TriggerHit {
    fingerprint: String,
    title: String,
    summary: String,
    matched_entity_ids: Vec<Uuid>,
}

/// Evaluates enabled watch rules deterministically (sorted by rule id).
///
/// Never runs collectors or merges entities. Applies each rule's marking ceiling
/// (defaulting to the investigation marking) before matching so above-ceiling
/// records never leak into alerts.
pub fn evaluate_watches(
    data: &InvestigationData,
    rules: &[WatchRule],
    existing_alerts: &[Alert],
    all_cases: &[InvestigationData],
    rule_id: Option<Uuid>,
    auto_resolve: bool,
) -> Result<WatchEvaluationReport, String> {
    let mut selected: Vec<&WatchRule> = rules
        .iter()
        .filter(|rule| rule.investigation_id == data.investigation.id)
        .filter(|rule| rule.enabled)
        .filter(|rule| rule_id.is_none_or(|wanted| rule.id == wanted))
        .collect();
    selected.sort_by_key(|rule| rule.id);
    let evaluated_rules = selected.len();
    let mut triggered_rules = 0usize;
    let mut created_alerts = 0usize;
    let mut deduped_alerts = 0usize;
    let mut created: Vec<Alert> = Vec::new();
    let mut active_fingerprints: HashMap<Uuid, HashSet<String>> = HashMap::new();
    let stamp = now();
    for rule in selected {
        let ceiling = rule.max_marking.unwrap_or(data.investigation.marking);
        let hits = evaluate_condition(data, rule, ceiling, all_cases)?;
        if hits.is_empty() {
            continue;
        }
        triggered_rules += 1;
        let fingerprints = active_fingerprints.entry(rule.id).or_default();
        for hit in hits {
            fingerprints.insert(hit.fingerprint.clone());
            let already_open = existing_alerts.iter().any(|alert| {
                alert.rule_id == rule.id
                    && alert.fingerprint == hit.fingerprint
                    && alert.status.blocks_duplicate()
            }) || created
                .iter()
                .any(|alert| alert.rule_id == rule.id && alert.fingerprint == hit.fingerprint);
            if already_open {
                deduped_alerts += 1;
                continue;
            }
            created.push(Alert {
                id: Uuid::new_v4(),
                investigation_id: data.investigation.id,
                rule_id: rule.id,
                rule_name: rule.name.clone(),
                severity: rule.severity,
                status: AlertStatus::Open,
                provenance: Provenance::Analytical,
                fingerprint: hit.fingerprint,
                title: hit.title,
                summary: hit.summary,
                matched_entity_ids: hit.matched_entity_ids,
                created_at: stamp,
                updated_at: stamp,
                triaged_at: None,
                triage_note: None,
            });
            created_alerts += 1;
        }
    }
    let mut auto_resolved_alerts = 0usize;
    let mut resolved: Vec<Alert> = Vec::new();
    if auto_resolve {
        for alert in existing_alerts {
            if alert.status != AlertStatus::Open {
                continue;
            }
            if rule_id.is_some_and(|wanted| alert.rule_id != wanted) {
                continue;
            }
            let still_active = active_fingerprints
                .get(&alert.rule_id)
                .is_some_and(|set| set.contains(&alert.fingerprint));
            if still_active {
                continue;
            }
            let mut updated = alert.clone();
            updated.status = AlertStatus::Resolved;
            updated.updated_at = stamp;
            updated.triaged_at = Some(stamp);
            updated.triage_note = Some("auto-resolved: condition no longer matches".into());
            resolved.push(updated);
            auto_resolved_alerts += 1;
        }
    }
    let mut alerts = created;
    alerts.extend(resolved);
    Ok(WatchEvaluationReport {
        evaluated_rules,
        triggered_rules,
        created_alerts,
        deduped_alerts,
        auto_resolved_alerts,
        alerts,
    })
}

fn evaluate_condition(
    data: &InvestigationData,
    rule: &WatchRule,
    ceiling: Marking,
    all_cases: &[InvestigationData],
) -> Result<Vec<TriggerHit>, String> {
    match &rule.condition {
        WatchCondition::OqlMatchCount { query, min_matches } => {
            evaluate_oql_condition(data, rule.id, query, *min_matches, ceiling)
        }
        WatchCondition::SchemaViolation { min_violations } => {
            evaluate_schema_condition(data, rule.id, *min_violations, ceiling)
        }
        WatchCondition::BridgeDetected { min_bridges } => {
            evaluate_bridge_condition(data, rule.id, *min_bridges, ceiling)
        }
        WatchCondition::CycleDetected {
            directed,
            max_cycle_len,
            min_cycles,
        } => evaluate_cycle_condition(
            data,
            rule.id,
            *directed,
            *max_cycle_len,
            *min_cycles,
            ceiling,
        ),
        WatchCondition::CrossCasePivot { min_overlaps } => {
            evaluate_pivot_condition(data, rule.id, all_cases, *min_overlaps, ceiling)
        }
    }
}

fn evaluate_oql_condition(
    data: &InvestigationData,
    rule_id: Uuid,
    query: &str,
    min_matches: usize,
    ceiling: Marking,
) -> Result<Vec<TriggerHit>, String> {
    let parsed = parse_oql(query).map_err(|error| error.to_string())?;
    let (visible, _) = redact_investigation(data, ceiling);
    let matches = evaluate_oql(&visible, &parsed, OqlEvalContext { known_at: None })
        .map_err(|error| error.to_string())?;
    if matches.len() < min_matches {
        return Ok(Vec::new());
    }
    let mut entity_ids: Vec<Uuid> = matches.iter().map(|item| item.entity_id).collect();
    entity_ids.sort();
    entity_ids.dedup();
    let summary_key = format!("count:{}", matches.len());
    Ok(vec![TriggerHit {
        fingerprint: alert_fingerprint(rule_id, "oql_match_count", &entity_ids, Some(&summary_key)),
        title: format!(
            "OQL matched {} entit{}",
            matches.len(),
            if matches.len() == 1 { "y" } else { "ies" }
        ),
        summary: format!(
            "Query returned {} match(es) (threshold {min_matches}) under ceiling {}.",
            matches.len(),
            ceiling.as_str()
        ),
        matched_entity_ids: entity_ids,
    }])
}

fn evaluate_schema_condition(
    data: &InvestigationData,
    rule_id: Uuid,
    min_violations: usize,
    ceiling: Marking,
) -> Result<Vec<TriggerHit>, String> {
    let Some(schema) = data.ontology_schema.as_ref() else {
        return Ok(Vec::new());
    };
    let report = validate_investigation_schema(
        data,
        schema,
        &SchemaValidationOptions {
            max_marking: Some(ceiling),
            as_of: None,
            known_at: None,
        },
    );
    if (report.violation_count as usize) < min_violations {
        return Ok(Vec::new());
    }
    let mut entity_ids: Vec<Uuid> = report
        .violations
        .iter()
        .map(|item| item.subject_id)
        .collect();
    entity_ids.sort();
    entity_ids.dedup();
    let summary_key = format!("violations:{}", report.violation_count);
    Ok(vec![TriggerHit {
        fingerprint: alert_fingerprint(
            rule_id,
            "schema_violation",
            &entity_ids,
            Some(&summary_key),
        ),
        title: format!(
            "Schema reported {} violation{}",
            report.violation_count,
            plural_s(report.violation_count as usize)
        ),
        summary: format!(
            "{} violation(s) under ceiling {} (threshold {min_violations}).",
            report.violation_count,
            ceiling.as_str()
        ),
        matched_entity_ids: entity_ids,
    }])
}

fn evaluate_bridge_condition(
    data: &InvestigationData,
    rule_id: Uuid,
    min_bridges: usize,
    ceiling: Marking,
) -> Result<Vec<TriggerHit>, String> {
    let (visible, _) = redact_investigation(data, ceiling);
    let report = find_bridges_and_articulations(&visible);
    if report.bridges.len() < min_bridges {
        return Ok(Vec::new());
    }
    let mut entity_ids: BTreeSet<Uuid> = BTreeSet::new();
    for bridge in &report.bridges {
        entity_ids.insert(bridge.from_id);
        entity_ids.insert(bridge.to_id);
    }
    let entity_ids: Vec<Uuid> = entity_ids.into_iter().collect();
    let summary_key = format!("bridges:{}", report.bridges.len());
    Ok(vec![TriggerHit {
        fingerprint: alert_fingerprint(rule_id, "bridge_detected", &entity_ids, Some(&summary_key)),
        title: format!(
            "Detected {} bridge{}",
            report.bridges.len(),
            plural_s(report.bridges.len())
        ),
        summary: format!(
            "{} cut-edge(s) under ceiling {} (threshold {min_bridges}).",
            report.bridges.len(),
            ceiling.as_str()
        ),
        matched_entity_ids: entity_ids,
    }])
}

fn evaluate_cycle_condition(
    data: &InvestigationData,
    rule_id: Uuid,
    directed: bool,
    max_cycle_len: usize,
    min_cycles: usize,
    ceiling: Marking,
) -> Result<Vec<TriggerHit>, String> {
    let report = detect_cycles(
        data,
        CyclesOptions {
            directed,
            max_cycle_len,
            max_cycles: DEFAULT_MAX_CYCLES,
            step_budget: DEFAULT_CYCLE_STEP_BUDGET,
            max_marking: Some(ceiling),
        },
    )
    .map_err(|error| error.to_string())?;
    if report.cycles.len() < min_cycles {
        return Ok(Vec::new());
    }
    let mut entity_ids: BTreeSet<Uuid> = BTreeSet::new();
    for cycle in &report.cycles {
        for id in &cycle.entity_ids {
            entity_ids.insert(*id);
        }
    }
    let entity_ids: Vec<Uuid> = entity_ids.into_iter().collect();
    let summary_key = format!(
        "cycles:{}:directed:{}:maxlen:{}",
        report.cycles.len(),
        directed,
        max_cycle_len
    );
    Ok(vec![TriggerHit {
        fingerprint: alert_fingerprint(rule_id, "cycle_detected", &entity_ids, Some(&summary_key)),
        title: format!(
            "Detected {} cycle{}",
            report.cycles.len(),
            plural_s(report.cycles.len())
        ),
        summary: format!(
            "{} cycle(s) (directed={directed}, max_len={max_cycle_len}) under ceiling {} (threshold {min_cycles}).",
            report.cycles.len(),
            ceiling.as_str()
        ),
        matched_entity_ids: entity_ids,
    }])
}

fn evaluate_pivot_condition(
    data: &InvestigationData,
    rule_id: Uuid,
    all_cases: &[InvestigationData],
    min_overlaps: usize,
    ceiling: Marking,
) -> Result<Vec<TriggerHit>, String> {
    let report = case_overlaps(
        all_cases,
        data.investigation.id,
        &PivotOptions {
            kind: None,
            min_cases: DEFAULT_MIN_CASES,
            limit: None,
            max_marking: Some(ceiling),
        },
    )?;
    if report.shared_keys < min_overlaps {
        return Ok(Vec::new());
    }
    let mut entity_ids: BTreeSet<Uuid> = BTreeSet::new();
    for cluster in &report.clusters {
        for occurrence in &cluster.occurrences {
            if occurrence.investigation_id == data.investigation.id {
                entity_ids.insert(occurrence.entity_id);
            }
        }
    }
    let entity_ids: Vec<Uuid> = entity_ids.into_iter().collect();
    let summary_key = format!("overlaps:{}", report.shared_keys);
    Ok(vec![TriggerHit {
        fingerprint: alert_fingerprint(
            rule_id,
            "cross_case_pivot",
            &entity_ids,
            Some(&summary_key),
        ),
        title: format!(
            "Cross-case pivot found {} overlap{}",
            report.shared_keys,
            plural_s(report.shared_keys)
        ),
        summary: format!(
            "{} shared key(s) under ceiling {} (threshold {min_overlaps}).",
            report.shared_keys,
            ceiling.as_str()
        ),
        matched_entity_ids: entity_ids,
    }])
}

/// SHA-256 hex of `(rule_id, condition_kind, sorted entity ids / summary key)`.
pub fn alert_fingerprint(
    rule_id: Uuid,
    condition_kind: &str,
    matched_entity_ids: &[Uuid],
    summary_key: Option<&str>,
) -> String {
    let mut sorted = matched_entity_ids.to_vec();
    sorted.sort();
    sorted.dedup();
    let mut hasher = Sha256::new();
    hasher.update(rule_id.as_bytes());
    hasher.update(b"|");
    hasher.update(condition_kind.as_bytes());
    hasher.update(b"|");
    for id in &sorted {
        hasher.update(id.as_bytes());
        hasher.update(b",");
    }
    if let Some(key) = summary_key {
        hasher.update(b"|");
        hasher.update(key.as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub fn normalize_rule_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("watch rule name must not be empty".into());
    }
    if trimmed.chars().count() > MAX_WATCH_RULE_NAME_LEN {
        return Err(format!(
            "watch rule name must be at most {MAX_WATCH_RULE_NAME_LEN} characters"
        ));
    }
    Ok(trimmed.to_string())
}

fn plural_s(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, DEFAULT_MAX_CYCLE_LEN, Entity, EntityKind, Fields, Investigation, Marking,
        Provenance, Relationship, now,
    };

    fn sample_investigation(marking: Marking) -> Investigation {
        Investigation {
            id: Uuid::new_v4(),
            name: "Watch Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn sample_entity(kind: EntityKind, value: &str, investigation_id: Uuid, seq: i64) -> Entity {
        Entity {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            kind,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    fn sample_edge(from: &Entity, to: &Entity, kind: &str, seq: i64) -> Relationship {
        Relationship {
            id: Uuid::new_v4(),
            investigation_id: from.investigation_id,
            seq,
            from_id: from.id,
            to_id: to.id,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        }
    }

    #[test]
    fn rejects_invalid_conditions_and_empty_names() {
        let err = WatchCondition::OqlMatchCount {
            query: "kind = domian".into(),
            min_matches: 1,
        }
        .validate()
        .expect_err("bad oql");
        assert!(
            err.contains("unknown entity kind") || err.contains("domian"),
            "{err}"
        );
        assert!(
            WatchCondition::BridgeDetected { min_bridges: 0 }
                .validate()
                .is_err()
        );
        assert!(
            WatchCondition::CycleDetected {
                directed: true,
                max_cycle_len: 1,
                min_cycles: 1,
            }
            .validate()
            .is_err()
        );
        assert!(normalize_rule_name("   ").is_err());
        assert!(normalize_rule_name(&"x".repeat(121)).is_err());
    }

    #[test]
    fn oql_watch_dedupes_on_rerun() {
        let inv = sample_investigation(Marking::TlpGreen);
        let domain = sample_entity(EntityKind::Domain, "example.com", inv.id, 1);
        let mut data = InvestigationData::empty(inv.clone());
        data.entities.push(domain);
        let rule = WatchRule::validate_new(
            inv.id,
            "domains",
            WatchSeverity::Medium,
            WatchCondition::OqlMatchCount {
                query: "kind = domain".into(),
                min_matches: 1,
            },
            true,
            None,
        )
        .expect("rule");
        let first = evaluate_watches(&data, std::slice::from_ref(&rule), &[], &[], None, false)
            .expect("eval");
        assert_eq!(first.created_alerts, 1);
        assert_eq!(first.alerts.len(), 1);
        assert_eq!(first.alerts[0].provenance, Provenance::Analytical);
        let second = evaluate_watches(
            &data,
            std::slice::from_ref(&rule),
            &first.alerts,
            &[],
            None,
            false,
        )
        .expect("reeval");
        assert_eq!(second.created_alerts, 0);
        assert_eq!(second.deduped_alerts, 1);
        assert!(second.alerts.is_empty());
    }

    #[test]
    fn bridge_and_cycle_conditions_fire() {
        let inv = sample_investigation(Marking::Unmarked);
        let a = sample_entity(EntityKind::Domain, "a.example", inv.id, 1);
        let b = sample_entity(EntityKind::Ip, "192.0.2.1", inv.id, 2);
        let c = sample_entity(EntityKind::Domain, "c.example", inv.id, 3);
        let mut data = InvestigationData::empty(inv.clone());
        data.entities = vec![a.clone(), b.clone(), c.clone()];
        data.relationships = vec![
            sample_edge(&a, &b, "resolves_to", 1),
            sample_edge(&b, &c, "reverse_dns", 2),
        ];
        let bridge_rule = WatchRule::validate_new(
            inv.id,
            "bridges",
            WatchSeverity::High,
            WatchCondition::BridgeDetected { min_bridges: 1 },
            true,
            None,
        )
        .expect("bridge rule");
        let bridge_report =
            evaluate_watches(&data, &[bridge_rule], &[], &[], None, false).expect("bridges");
        assert_eq!(bridge_report.triggered_rules, 1);
        assert_eq!(bridge_report.created_alerts, 1);

        data.relationships.push(sample_edge(&c, &a, "mentions", 3));
        let cycle_rule = WatchRule::validate_new(
            inv.id,
            "cycles",
            WatchSeverity::Low,
            WatchCondition::CycleDetected {
                directed: true,
                max_cycle_len: DEFAULT_MAX_CYCLE_LEN,
                min_cycles: 1,
            },
            true,
            None,
        )
        .expect("cycle rule");
        let cycle_report =
            evaluate_watches(&data, &[cycle_rule], &[], &[], None, false).expect("cycles");
        assert_eq!(cycle_report.created_alerts, 1);
    }

    #[test]
    fn auto_resolve_closes_stale_open_alerts() {
        let inv = sample_investigation(Marking::Unmarked);
        let data = InvestigationData::empty(inv.clone());
        let rule = WatchRule::validate_new(
            inv.id,
            "domains",
            WatchSeverity::Info,
            WatchCondition::OqlMatchCount {
                query: "kind = domain".into(),
                min_matches: 1,
            },
            true,
            None,
        )
        .expect("rule");
        let stale = Alert {
            id: Uuid::new_v4(),
            investigation_id: inv.id,
            rule_id: rule.id,
            rule_name: rule.name.clone(),
            severity: rule.severity,
            status: AlertStatus::Open,
            provenance: Provenance::Analytical,
            fingerprint: "stale".into(),
            title: "stale".into(),
            summary: "stale".into(),
            matched_entity_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
            triaged_at: None,
            triage_note: None,
        };
        let report = evaluate_watches(&data, &[rule], &[stale], &[], None, true).expect("eval");
        assert_eq!(report.auto_resolved_alerts, 1);
        assert_eq!(report.alerts[0].status, AlertStatus::Resolved);
    }

    #[test]
    fn marking_ceiling_hides_above_ceiling_entities_from_oql_watch() {
        let inv = sample_investigation(Marking::TlpAmber);
        let mut green = sample_entity(EntityKind::Domain, "green.example", inv.id, 1);
        green.fields.push("marking", Marking::TlpGreen.as_str());
        let mut red = sample_entity(EntityKind::Domain, "red.example", inv.id, 2);
        red.fields.push("marking", Marking::TlpRed.as_str());
        let mut data = InvestigationData::empty(inv.clone());
        data.entities = vec![green, red];
        let rule = WatchRule::validate_new(
            inv.id,
            "green-only",
            WatchSeverity::Medium,
            WatchCondition::OqlMatchCount {
                query: "kind = domain".into(),
                min_matches: 2,
            },
            true,
            Some(Marking::TlpGreen),
        )
        .expect("rule");
        let report = evaluate_watches(&data, &[rule], &[], &[], None, false).expect("eval");
        assert_eq!(report.triggered_rules, 0);
        assert_eq!(report.created_alerts, 0);
    }
}
