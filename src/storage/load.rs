//! Loading a whole investigation and inserting a whole investigation (import).

use color_eyre::eyre::{Result, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use super::activity::{
    insert_agent_run_record, insert_job_record, insert_proposal_record, list_agent_runs, list_jobs,
    list_proposals,
};
use super::assertions::{
    apply_assertion_superseded_by, insert_assertion_record, list_investigation_assertions,
    synthesize_assertions_from_entity,
};
use super::audit::{insert_sealed_audit_record, list_audit};
use super::collaboration::{ensure_importer_owner, insert_member_record, list_members};
use super::events::{insert_event_record, list_events};
use super::evidence::{
    insert_artifact_record, insert_finding_record, insert_source_record, insert_timeline_record,
    list_artifacts, list_findings, list_sources, list_timeline,
};
use super::graph::{catalogue_link_type, list_entities, list_page_entities, list_relationships};
use super::hypotheses::{
    insert_hypothesis_evidence_record, insert_hypothesis_record, list_hypotheses,
    list_hypothesis_evidence,
};
use super::pages::{insert_note, insert_page, list_notes, list_pages};
use super::resolution::{insert_resolution_record, list_resolution_rejections, list_resolutions};
use super::rows::{id, json, ts};
use super::schema::{get_ontology_schema, upsert_ontology_schema_record};
use super::views::{insert_saved_view_record, list_saved_views};
use super::watch::{insert_alert_record, insert_watch_rule_record, list_alerts, list_watch_rules};
use crate::model::{InvestigationData, Provenance};

pub(crate) fn load_investigation_on(
    connection: &Connection,
    investigation_id: Uuid,
) -> Result<InvestigationData> {
    let investigation = connection
        .query_row(
            "SELECT id, name, description, tags, marking, created_at, updated_at FROM investigations WHERE id = ?1",
            params![id(&investigation_id)],
            super::investigation_from_row,
        )
        .optional()?
        .ok_or_else(|| eyre!("investigation {investigation_id} does not exist"))?;
    Ok(InvestigationData {
        investigation,
        pages: list_pages(connection, investigation_id)?,
        sources: list_sources(connection, investigation_id)?,
        findings: list_findings(connection, investigation_id)?,
        entities: list_entities(connection, investigation_id)?,
        relationships: list_relationships(connection, investigation_id)?,
        notes: list_notes(connection, investigation_id)?,
        artifacts: list_artifacts(connection, investigation_id)?,
        timeline: list_timeline(connection, investigation_id)?,
        jobs: list_jobs(connection, investigation_id)?,
        agent_runs: list_agent_runs(connection, investigation_id)?,
        proposals: list_proposals(connection, investigation_id)?,
        page_entities: list_page_entities(connection, investigation_id)?,
        resolutions: list_resolutions(connection, investigation_id)?,
        events: list_events(connection, investigation_id)?,
        audit: list_audit(connection, investigation_id)?,
        members: list_members(connection, investigation_id)?,
        property_assertions: list_investigation_assertions(connection, investigation_id)?,
        hypotheses: list_hypotheses(connection, investigation_id)?,
        hypothesis_evidence: list_hypothesis_evidence(connection, investigation_id)?,
        saved_views: list_saved_views(connection, investigation_id)?,
        ontology_schema: get_ontology_schema(connection, investigation_id)?,
        watch_rules: list_watch_rules(connection, investigation_id)?,
        alerts: list_alerts(connection, investigation_id)?,
        resolution_rejections: list_resolution_rejections(connection, investigation_id)?,
    })
}

impl Store {
    /// Loads every record of an investigation.
    pub fn load_investigation(&self, investigation_id: Uuid) -> Result<InvestigationData> {
        load_investigation_on(self.connection(), investigation_id)
    }

    /// Inserts a complete investigation with its existing IDs (used by import).
    pub fn insert_investigation_data(&mut self, data: &InvestigationData) -> Result<()> {
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let investigation = &data.investigation;
        transaction.execute(
            "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id(&investigation.id),
                investigation.name,
                investigation.description,
                json(&investigation.tags),
                investigation.marking.as_str(),
                ts(&investigation.created_at),
                ts(&investigation.updated_at),
            ],
        )?;
        for entity in &data.entities {
            transaction.execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id(&entity.id),
                    id(&entity.investigation_id),
                    entity.seq,
                    entity.kind.as_str(),
                    entity.value,
                    entity.label,
                    entity.notes,
                    entity.provenance.as_str(),
                    json(&entity.fields),
                    ts(&entity.created_at),
                    ts(&entity.updated_at),
                ],
            )?;
        }
        for page in &data.pages {
            insert_page(&transaction, page)?;
        }
        for source in &data.sources {
            insert_source_record(&transaction, source)?;
        }
        for entity in &data.entities {
            for source_id in &entity.source_ids {
                transaction.execute(
                    "INSERT OR IGNORE INTO entity_sources (entity_id, source_id) VALUES (?1, ?2)",
                    params![id(&entity.id), id(source_id)],
                )?;
            }
        }
        let assertions = if data.property_assertions.is_empty() {
            data.entities
                .iter()
                .flat_map(synthesize_assertions_from_entity)
                .collect::<Vec<_>>()
        } else {
            for assertion in &data.property_assertions {
                Provenance::require(assertion.provenance.as_str())
                    .map_err(|error| eyre!(error.to_string()))?;
            }
            data.property_assertions.clone()
        };
        // Insert every row first with superseded_by unset so array order cannot
        // trip the self-referential FK when a superseded assertion precedes its successor.
        for assertion in &assertions {
            let mut pending = assertion.clone();
            pending.superseded_by = None;
            insert_assertion_record(&transaction, &pending)?;
        }
        for assertion in &assertions {
            apply_assertion_superseded_by(&transaction, assertion)?;
        }
        for link in &data.page_entities {
            transaction.execute(
                "INSERT OR IGNORE INTO page_entities (page_id, entity_id) VALUES (?1, ?2)",
                params![id(&link.page_id), id(&link.entity_id)],
            )?;
        }
        for relationship in &data.relationships {
            crate::model::ValidityWindow::new(relationship.valid_from, relationship.valid_to)
                .map_err(|error| {
                    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(
                        error.message,
                    )))
                })?;
            transaction.execute(
                "INSERT INTO relationships (
                    id, investigation_id, seq, from_id, to_id, kind, provenance, confidence, notes, created_at,
                    valid_from, valid_to
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id(&relationship.id),
                    id(&relationship.investigation_id),
                    relationship.seq,
                    id(&relationship.from_id),
                    id(&relationship.to_id),
                    relationship.kind,
                    relationship.provenance.as_str(),
                    relationship.confidence.as_str(),
                    relationship.notes,
                    ts(&relationship.created_at),
                    super::rows::opt_ts(&relationship.valid_from),
                    super::rows::opt_ts(&relationship.valid_to),
                ],
            )?;
            for source_id in &relationship.source_ids {
                transaction.execute(
                    "INSERT OR IGNORE INTO relationship_sources (relationship_id, source_id) VALUES (?1, ?2)",
                    params![id(&relationship.id), id(source_id)],
                )?;
            }
            catalogue_link_type(
                &transaction,
                relationship.investigation_id,
                &relationship.kind,
            )?;
        }
        for finding in &data.findings {
            insert_finding_record(&transaction, finding)?;
        }
        for note in &data.notes {
            insert_note(&transaction, note)?;
        }
        for artifact in &data.artifacts {
            insert_artifact_record(&transaction, artifact)?;
        }
        for event in &data.timeline {
            insert_timeline_record(&transaction, event)?;
        }
        for job in &data.jobs {
            insert_job_record(&transaction, job)?;
        }
        for run in &data.agent_runs {
            insert_agent_run_record(&transaction, run)?;
        }
        for proposal in &data.proposals {
            insert_proposal_record(&transaction, proposal)?;
        }
        for resolution in &data.resolutions {
            insert_resolution_record(&transaction, resolution)?;
        }
        for event in &data.events {
            insert_event_record(&transaction, event)?;
        }
        for hypothesis in &data.hypotheses {
            Provenance::require(hypothesis.provenance.as_str())
                .map_err(|error| eyre!(error.to_string()))?;
            insert_hypothesis_record(&transaction, hypothesis)?;
        }
        for link in &data.hypothesis_evidence {
            Provenance::require(link.provenance.as_str())
                .map_err(|error| eyre!(error.to_string()))?;
            insert_hypothesis_evidence_record(&transaction, link)?;
        }
        for view in &data.saved_views {
            insert_saved_view_record(&transaction, view)?;
        }
        if let Some(schema) = &data.ontology_schema {
            let normalized = crate::model::validate_schema_definition(schema)
                .map_err(|error| eyre!(error.to_string()))?;
            upsert_ontology_schema_record(
                &transaction,
                investigation.id,
                &normalized,
                investigation.updated_at,
            )?;
        }
        for rule in &data.watch_rules {
            rule.condition.validate().map_err(|error| eyre!(error))?;
            insert_watch_rule_record(&transaction, rule)?;
        }
        for alert in &data.alerts {
            Provenance::require(alert.provenance.as_str())
                .map_err(|error| eyre!(error.to_string()))?;
            insert_alert_record(&transaction, alert)?;
        }
        for entry in &data.audit {
            insert_sealed_audit_record(&transaction, entry)?;
        }
        for member in &data.members {
            insert_member_record(&transaction, member)?;
        }
        for rejection in &data.resolution_rejections {
            transaction.execute(
                "INSERT INTO resolution_rejections (investigation_id, entity_a, entity_b, reason, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id(&rejection.investigation_id),
                    id(&rejection.entity_a),
                    id(&rejection.entity_b),
                    rejection.reason,
                    ts(&rejection.created_at),
                ],
            )?;
        }
        ensure_importer_owner(&transaction, investigation.id, &identity)?;
        transaction.commit()?;
        Ok(())
    }
}
