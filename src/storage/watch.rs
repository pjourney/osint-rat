//! Passive watch rules and deterministic alerts (SQLite V16).

use color_eyre::eyre::{Result, bail, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use super::audit::append_audit_on;
use super::rows::{RowExt, id, json, opt_ts, ts};
use super::touch_investigation;
use crate::model::{
    Alert, AlertStatus, AuditKind, Fields, Marking, WatchCondition, WatchEvaluationReport,
    WatchRule, WatchSeverity, evaluate_watches, normalize_rule_name, now,
};

/// Partial update payload for [`Store::update_watch_rule`].
#[derive(Clone, Debug, Default)]
pub struct WatchRuleUpdate {
    pub name: Option<String>,
    pub severity: Option<WatchSeverity>,
    pub condition: Option<WatchCondition>,
    pub enabled: Option<bool>,
    /// `None` leaves the ceiling unchanged; `Some(None)` clears it; `Some(Some(_))` sets it.
    pub max_marking: Option<Option<Marking>>,
}

impl WatchRuleUpdate {
    pub fn has_changes(&self) -> bool {
        self.name.is_some()
            || self.severity.is_some()
            || self.condition.is_some()
            || self.enabled.is_some()
            || self.max_marking.is_some()
    }
}

pub(crate) fn insert_watch_rule_record(
    connection: &Connection,
    rule: &WatchRule,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO watch_rules (
            id, investigation_id, name, severity, condition_json, enabled, max_marking,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id(&rule.id),
            id(&rule.investigation_id),
            rule.name,
            rule.severity.as_str(),
            json(&rule.condition),
            if rule.enabled { 1 } else { 0 },
            rule.max_marking.map(|marking| marking.as_str()),
            ts(&rule.created_at),
            ts(&rule.updated_at),
        ],
    )
}

pub(crate) fn insert_alert_record(
    connection: &Connection,
    alert: &Alert,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO alerts (
            id, investigation_id, rule_id, rule_name, severity, status, provenance, fingerprint,
            title, summary, matched_entity_ids, created_at, updated_at, triaged_at, triage_note
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id(&alert.id),
            id(&alert.investigation_id),
            id(&alert.rule_id),
            alert.rule_name,
            alert.severity.as_str(),
            alert.status.as_str(),
            alert.provenance.as_str(),
            alert.fingerprint,
            alert.title,
            alert.summary,
            json(&alert.matched_entity_ids),
            ts(&alert.created_at),
            ts(&alert.updated_at),
            opt_ts(&alert.triaged_at),
            alert.triage_note,
        ],
    )
}

pub(crate) fn list_watch_rules(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<WatchRule>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, name, severity, condition_json, enabled, max_marking,
                created_at, updated_at
         FROM watch_rules WHERE investigation_id = ?1
         ORDER BY id",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_watch_rule)?;
    rows.collect()
}

pub(crate) fn list_alerts(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<Alert>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, rule_id, rule_name, severity, status, provenance, fingerprint,
                title, summary, matched_entity_ids, created_at, updated_at, triaged_at, triage_note
         FROM alerts WHERE investigation_id = ?1
         ORDER BY created_at DESC, id",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_alert)?;
    rows.collect()
}

fn map_watch_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatchRule> {
    let severity_raw: String = row.get(3)?;
    let severity = WatchSeverity::parse(&severity_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error)),
        )
    })?;
    let condition: WatchCondition = row.json(4)?;
    let enabled: i64 = row.get(5)?;
    let marking_raw: Option<String> = row.get(6)?;
    let max_marking = match marking_raw.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::other(error.to_string())),
            )
        })?),
    };
    Ok(WatchRule {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        name: row.get(2)?,
        severity,
        condition,
        enabled: enabled != 0,
        max_marking,
        created_at: row.timestamp(7)?,
        updated_at: row.timestamp(8)?,
    })
}

fn map_alert(row: &rusqlite::Row<'_>) -> rusqlite::Result<Alert> {
    let severity_raw: String = row.get(4)?;
    let severity = WatchSeverity::parse(&severity_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error)),
        )
    })?;
    let status_raw: String = row.get(5)?;
    let status = AlertStatus::parse(&status_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error)),
        )
    })?;
    Ok(Alert {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        rule_id: row.uuid(2)?,
        rule_name: row.get(3)?,
        severity,
        status,
        provenance: row.provenance(6)?,
        fingerprint: row.get(7)?,
        title: row.get(8)?,
        summary: row.get(9)?,
        matched_entity_ids: row.json(10)?,
        created_at: row.timestamp(11)?,
        updated_at: row.timestamp(12)?,
        triaged_at: row.opt_timestamp(13)?,
        triage_note: row.get(14)?,
    })
}

fn watch_rule_by_id(
    connection: &Connection,
    investigation_id: Uuid,
    rule_id: Uuid,
) -> rusqlite::Result<Option<WatchRule>> {
    connection
        .query_row(
            "SELECT id, investigation_id, name, severity, condition_json, enabled, max_marking,
                    created_at, updated_at
             FROM watch_rules WHERE investigation_id = ?1 AND id = ?2",
            params![id(&investigation_id), id(&rule_id)],
            map_watch_rule,
        )
        .optional()
}

fn alert_by_id(
    connection: &Connection,
    investigation_id: Uuid,
    alert_id: Uuid,
) -> rusqlite::Result<Option<Alert>> {
    connection
        .query_row(
            "SELECT id, investigation_id, rule_id, rule_name, severity, status, provenance, fingerprint,
                    title, summary, matched_entity_ids, created_at, updated_at, triaged_at, triage_note
             FROM alerts WHERE investigation_id = ?1 AND id = ?2",
            params![id(&investigation_id), id(&alert_id)],
            map_alert,
        )
        .optional()
}

impl Store {
    pub fn list_watch_rules(&self, investigation_id: Uuid) -> Result<Vec<WatchRule>> {
        Ok(list_watch_rules(self.connection(), investigation_id)?)
    }

    pub fn list_alerts(
        &self,
        investigation_id: Uuid,
        status: Option<AlertStatus>,
    ) -> Result<Vec<Alert>> {
        let mut alerts = list_alerts(self.connection(), investigation_id)?;
        if let Some(wanted) = status {
            alerts.retain(|alert| alert.status == wanted);
        }
        Ok(alerts)
    }

    pub fn get_watch_rule(
        &self,
        investigation_id: Uuid,
        rule_id: Uuid,
    ) -> Result<Option<WatchRule>> {
        Ok(watch_rule_by_id(
            self.connection(),
            investigation_id,
            rule_id,
        )?)
    }

    pub fn get_alert(&self, investigation_id: Uuid, alert_id: Uuid) -> Result<Option<Alert>> {
        Ok(alert_by_id(self.connection(), investigation_id, alert_id)?)
    }

    pub fn add_watch_rule(
        &mut self,
        investigation_id: Uuid,
        name: &str,
        severity: WatchSeverity,
        condition: WatchCondition,
        max_marking: Option<Marking>,
        enabled: bool,
    ) -> Result<WatchRule> {
        let rule = WatchRule::validate_new(
            investigation_id,
            name,
            severity,
            condition,
            enabled,
            max_marking,
        )
        .map_err(|error| eyre!(error))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let exists: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM investigations WHERE id = ?1",
            params![id(&investigation_id)],
            |row| row.get(0),
        )?;
        if exists == 0 {
            bail!("investigation {investigation_id} does not exist");
        }
        insert_watch_rule_record(&transaction, &rule)?;
        let mut details = Fields::new();
        details.push("name", rule.name.as_str());
        details.push("severity", rule.severity.as_str());
        details.push("condition", rule.condition.kind_key());
        if let Some(marking) = rule.max_marking {
            details.push("max_marking", marking.as_str());
        }
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::WatchRuleCreated,
            &format!("Created watch rule {}", rule.name),
            details,
            vec![rule.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(rule)
    }

    pub fn update_watch_rule(
        &mut self,
        investigation_id: Uuid,
        rule_id: Uuid,
        update: WatchRuleUpdate,
    ) -> Result<WatchRule> {
        if !update.has_changes() {
            bail!("watch rule update requires at least one field");
        }
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let mut rule = watch_rule_by_id(&transaction, investigation_id, rule_id)?
            .ok_or_else(|| eyre!("watch rule {rule_id} does not exist"))?;
        if let Some(raw_name) = update.name.as_deref() {
            rule.name = normalize_rule_name(raw_name).map_err(|error| eyre!(error))?;
        }
        if let Some(next_severity) = update.severity {
            rule.severity = next_severity;
        }
        if let Some(next_condition) = update.condition {
            next_condition.validate().map_err(|error| eyre!(error))?;
            rule.condition = next_condition;
        }
        if let Some(next_enabled) = update.enabled {
            rule.enabled = next_enabled;
        }
        if let Some(next_ceiling) = update.max_marking {
            rule.max_marking = next_ceiling;
        }
        rule.updated_at = now();
        transaction.execute(
            "UPDATE watch_rules
             SET name = ?1, severity = ?2, condition_json = ?3, enabled = ?4, max_marking = ?5,
                 updated_at = ?6
             WHERE id = ?7",
            params![
                rule.name,
                rule.severity.as_str(),
                json(&rule.condition),
                if rule.enabled { 1 } else { 0 },
                rule.max_marking.map(|marking| marking.as_str()),
                ts(&rule.updated_at),
                id(&rule.id),
            ],
        )?;
        let mut details = Fields::new();
        details.push("name", rule.name.as_str());
        details.push("severity", rule.severity.as_str());
        details.push("condition", rule.condition.kind_key());
        details.push("enabled", if rule.enabled { "true" } else { "false" });
        if let Some(marking) = rule.max_marking {
            details.push("max_marking", marking.as_str());
        }
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::WatchRuleUpdated,
            &format!("Updated watch rule {}", rule.name),
            details,
            vec![rule.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(rule)
    }

    pub fn remove_watch_rule(
        &mut self,
        investigation_id: Uuid,
        rule_id: Uuid,
    ) -> Result<WatchRule> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let existing = watch_rule_by_id(&transaction, investigation_id, rule_id)?
            .ok_or_else(|| eyre!("watch rule {rule_id} does not exist"))?;
        transaction.execute(
            "DELETE FROM watch_rules WHERE id = ?1",
            params![id(&existing.id)],
        )?;
        let mut details = Fields::new();
        details.push("name", existing.name.as_str());
        details.push("condition", existing.condition.kind_key());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::WatchRuleDeleted,
            &format!("Deleted watch rule {}", existing.name),
            details,
            vec![existing.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(existing)
    }

    pub fn triage_alert(
        &mut self,
        investigation_id: Uuid,
        alert_id: Uuid,
        status: AlertStatus,
        note: Option<&str>,
    ) -> Result<Alert> {
        if matches!(status, AlertStatus::Open) {
            bail!("triage status must be acknowledged, dismissed, or resolved");
        }
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let mut alert = alert_by_id(&transaction, investigation_id, alert_id)?
            .ok_or_else(|| eyre!("alert {alert_id} does not exist"))?;
        let stamp = now();
        let note = note.map(str::trim).filter(|value| !value.is_empty());
        alert.status = status;
        alert.updated_at = stamp;
        alert.triaged_at = Some(stamp);
        alert.triage_note = note.map(str::to_string);
        transaction.execute(
            "UPDATE alerts
             SET status = ?1, updated_at = ?2, triaged_at = ?3, triage_note = ?4
             WHERE id = ?5",
            params![
                alert.status.as_str(),
                ts(&alert.updated_at),
                opt_ts(&alert.triaged_at),
                alert.triage_note,
                id(&alert.id),
            ],
        )?;
        let mut details = Fields::new();
        details.push("status", alert.status.as_str());
        details.push("rule_name", alert.rule_name.as_str());
        if let Some(note) = &alert.triage_note {
            details.push("note", note.as_str());
        }
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::AlertTriaged,
            &format!("Triaged alert to {}", alert.status.as_str()),
            details,
            vec![alert.id, alert.rule_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(alert)
    }

    /// Evaluates enabled watch rules and persists new / auto-resolved alerts.
    pub fn evaluate_watch_rules(
        &mut self,
        investigation_id: Uuid,
        rule_id: Option<Uuid>,
        auto_resolve: bool,
        all_cases: &[crate::model::InvestigationData],
    ) -> Result<WatchEvaluationReport> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let data = self.load_investigation(investigation_id)?;
        let rules = list_watch_rules(self.connection(), investigation_id)?;
        if let Some(wanted) = rule_id
            && !rules.iter().any(|rule| rule.id == wanted)
        {
            bail!("watch rule {wanted} does not exist");
        }
        let existing = list_alerts(self.connection(), investigation_id)?;
        let report = evaluate_watches(&data, &rules, &existing, all_cases, rule_id, auto_resolve)
            .map_err(|error| eyre!(error))?;
        let transaction = self.connection_mut().transaction()?;
        for alert in &report.alerts {
            match alert.status {
                AlertStatus::Open => {
                    insert_alert_record(&transaction, alert)?;
                    let mut details = Fields::new();
                    details.push("rule_name", alert.rule_name.as_str());
                    details.push("severity", alert.severity.as_str());
                    details.push("fingerprint", alert.fingerprint.as_str());
                    append_audit_on(
                        &transaction,
                        investigation_id,
                        &identity,
                        AuditKind::AlertTriggered,
                        &format!("Alert triggered: {}", alert.title),
                        details,
                        vec![alert.id, alert.rule_id],
                    )?;
                }
                AlertStatus::Resolved if auto_resolve => {
                    transaction.execute(
                        "UPDATE alerts
                         SET status = ?1, updated_at = ?2, triaged_at = ?3, triage_note = ?4
                         WHERE id = ?5",
                        params![
                            alert.status.as_str(),
                            ts(&alert.updated_at),
                            opt_ts(&alert.triaged_at),
                            alert.triage_note,
                            id(&alert.id),
                        ],
                    )?;
                    let mut details = Fields::new();
                    details.push("status", "resolved");
                    details.push("auto_resolve", "true");
                    append_audit_on(
                        &transaction,
                        investigation_id,
                        &identity,
                        AuditKind::AlertTriaged,
                        &format!("Auto-resolved alert {}", alert.id),
                        details,
                        vec![alert.id, alert.rule_id],
                    )?;
                }
                _ => {}
            }
        }
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AlertStatus, AuditKind, EntityKind, EvidenceBatch, NewSource, Provenance, SourceKind,
        WatchCondition, WatchSeverity,
    };
    use crate::storage::ApplyContext;

    #[test]
    fn watch_rule_round_trip_evaluates_dedupes_triages_and_audits() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Watch Store", "")
            .expect("investigation");
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        batch.entity(EntityKind::Domain, "example.com", Some(source));
        store
            .apply_batch(
                ApplyContext {
                    investigation_id: investigation.id,
                    page_id: None,
                    job_id: None,
                },
                &batch,
            )
            .expect("apply");
        let rule = store
            .add_watch_rule(
                investigation.id,
                "domains",
                WatchSeverity::Medium,
                WatchCondition::OqlMatchCount {
                    query: "kind = domain".into(),
                    min_matches: 1,
                },
                None,
                true,
            )
            .expect("add");
        let listed = store.list_watch_rules(investigation.id).expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, rule.id);
        let first = store
            .evaluate_watch_rules(investigation.id, None, false, &[])
            .expect("evaluate");
        assert_eq!(first.created_alerts, 1);
        assert_eq!(first.alerts[0].provenance, Provenance::Analytical);
        let second = store
            .evaluate_watch_rules(investigation.id, None, false, &[])
            .expect("reevaluate");
        assert_eq!(second.created_alerts, 0);
        assert_eq!(second.deduped_alerts, 1);
        let alerts = store
            .list_alerts(investigation.id, Some(AlertStatus::Open))
            .expect("alerts");
        assert_eq!(alerts.len(), 1);
        let triaged = store
            .triage_alert(
                investigation.id,
                alerts[0].id,
                AlertStatus::Acknowledged,
                Some("looking"),
            )
            .expect("triage");
        assert_eq!(triaged.status, AlertStatus::Acknowledged);
        assert_eq!(triaged.triage_note.as_deref(), Some("looking"));
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::WatchRuleCreated)
        );
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::AlertTriggered)
        );
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::AlertTriaged)
        );
        let verify = store.verify_audit(investigation.id).expect("verify");
        assert!(verify.valid, "{verify:?}");
        let toggled = store
            .update_watch_rule(
                investigation.id,
                rule.id,
                WatchRuleUpdate {
                    enabled: Some(false),
                    ..WatchRuleUpdate::default()
                },
            )
            .expect("toggle");
        assert!(!toggled.enabled);
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::WatchRuleUpdated)
        );
        store
            .remove_watch_rule(investigation.id, rule.id)
            .expect("remove");
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::WatchRuleDeleted)
        );
        let verify = store
            .verify_audit(investigation.id)
            .expect("verify after delete");
        assert!(verify.valid, "{verify:?}");
    }
}
