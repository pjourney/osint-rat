//! Transactional bulk triage apply. Never rewrites entity provenance.

use color_eyre::eyre::{Result, eyre};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::assertions::{assert_property_on, list_property_assertions_on};
use super::audit::append_audit_on;
use super::rows::{id, json, ts};
use super::watch::insert_watch_rule_record;
use super::{Store, touch_investigation};
use crate::model::{
    AuditEntry, AuditKind, BulkTriageMutation, BulkTriagePlan, BulkTriageWatchlistDraft,
    Confidence, Fields, Marking, NewPropertyAssertion, OBJECT_MARKING_FIELD, Provenance, WatchRule,
    analyst_note_field, bulk_triage_assertion_provenance, confidence_enum_for_score,
    confidence_field, default_watchlist_condition, default_watchlist_severity, now, tags_csv,
    tags_field,
};

impl Store {
    /// Applies planned bulk-triage mutations in one transaction and appends one audit row.
    pub fn apply_bulk_triage_plan(
        &mut self,
        investigation_id: Uuid,
        plan: &BulkTriagePlan,
        reason: &str,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        if let Some(draft) = plan.watchlist.as_ref()
            && !plan.watchlist_exists
        {
            insert_missing_watchlist(&transaction, investigation_id, draft)?;
        }
        for mutation in &plan.mutations {
            apply_mutation(&transaction, investigation_id, mutation, &identity.user_id)?;
        }
        let mut details = Fields::new();
        details.push("operation", plan.view.operation_summary.as_str());
        details.push("reason", reason);
        details.push("targeted_count", plan.view.counts.targeted.to_string());
        details.push("changed_count", plan.view.counts.changed.to_string());
        details.push(
            "entity_ids",
            plan.view
                .items
                .iter()
                .map(|item| item.entity_id.to_string())
                .collect::<Vec<_>>()
                .join(","),
        );
        let target_ids: Vec<Uuid> = plan.view.items.iter().map(|item| item.entity_id).collect();
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::BulkTriage,
            &format!(
                "Bulk triage {} (targeted {}, changed {})",
                plan.view.operation_summary, plan.view.counts.targeted, plan.view.counts.changed
            ),
            details,
            target_ids,
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(entry)
    }
}

fn insert_missing_watchlist(
    connection: &rusqlite::Connection,
    investigation_id: Uuid,
    draft: &BulkTriageWatchlistDraft,
) -> Result<()> {
    let rule = WatchRule::validate_new(
        investigation_id,
        &draft.name,
        default_watchlist_severity(),
        default_watchlist_condition(&draft.membership_tag),
        true,
        draft.max_marking,
    )
    .map_err(|error| eyre!(error))?;
    insert_watch_rule_record(connection, &rule)?;
    Ok(())
}

fn apply_mutation(
    connection: &rusqlite::Connection,
    investigation_id: Uuid,
    mutation: &BulkTriageMutation,
    asserted_by: &str,
) -> Result<()> {
    let exists: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM entities WHERE id = ?1 AND investigation_id = ?2",
            params![id(&mutation.entity_id), id(&investigation_id)],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(eyre!("entity does not exist in this investigation"));
    }
    if let Some(marking) = mutation.set_marking {
        apply_marking(
            connection,
            investigation_id,
            mutation.entity_id,
            marking,
            asserted_by,
        )?;
    }
    if let Some(tags) = mutation.set_tags.as_ref() {
        let csv = tags_csv(tags);
        assert_analyst_property(
            connection,
            investigation_id,
            mutation.entity_id,
            tags_field(),
            &csv,
            Confidence::High,
            asserted_by,
        )?;
        if let Some(first) = tags.first() {
            assert_analyst_property(
                connection,
                investigation_id,
                mutation.entity_id,
                "tag",
                first,
                Confidence::High,
                asserted_by,
            )?;
        } else {
            clear_field(connection, mutation.entity_id, "tag")?;
            clear_field(connection, mutation.entity_id, tags_field())?;
        }
    }
    if let Some(confidence) = mutation.set_confidence.as_ref() {
        let score = confidence
            .parse::<f64>()
            .map_err(|error| eyre!("invalid planned confidence {confidence}: {error}"))?;
        assert_analyst_property(
            connection,
            investigation_id,
            mutation.entity_id,
            confidence_field(),
            confidence,
            confidence_enum_for_score(score),
            asserted_by,
        )?;
    }
    if let Some(notes) = mutation.append_note.as_ref() {
        connection.execute(
            "UPDATE entities SET notes = ?2, updated_at = ?3 WHERE id = ?1",
            params![id(&mutation.entity_id), notes, ts(&now())],
        )?;
        if let Some(note) = mutation.analyst_note_value.as_ref() {
            assert_analyst_property(
                connection,
                investigation_id,
                mutation.entity_id,
                analyst_note_field(),
                note,
                Confidence::High,
                asserted_by,
            )?;
        }
    }
    Ok(())
}

fn apply_marking(
    connection: &rusqlite::Connection,
    investigation_id: Uuid,
    entity_id: Uuid,
    marking: Marking,
    asserted_by: &str,
) -> Result<()> {
    if marking == Marking::Unmarked {
        clear_field(connection, entity_id, OBJECT_MARKING_FIELD)?;
        let stamp = ts(&now());
        for assertion in list_property_assertions_on(connection, entity_id, false)?
            .into_iter()
            .filter(|assertion| assertion.key == OBJECT_MARKING_FIELD)
        {
            connection.execute(
                "UPDATE property_assertions
                 SET superseded_at = ?2, superseded_by = NULL
                 WHERE id = ?1 AND superseded_at IS NULL",
                params![id(&assertion.id), stamp],
            )?;
        }
        return Ok(());
    }
    assert_property_on(
        connection,
        investigation_id,
        &NewPropertyAssertion::new(
            entity_id,
            OBJECT_MARKING_FIELD,
            marking.as_str(),
            Provenance::Analyst,
        )
        .with_asserted_by(asserted_by),
    )?;
    Ok(())
}

fn assert_analyst_property(
    connection: &rusqlite::Connection,
    investigation_id: Uuid,
    entity_id: Uuid,
    key: &str,
    value: &str,
    confidence: Confidence,
    asserted_by: &str,
) -> Result<()> {
    assert_property_on(
        connection,
        investigation_id,
        &NewPropertyAssertion::new(entity_id, key, value, bulk_triage_assertion_provenance())
            .with_confidence(confidence)
            .with_asserted_by(asserted_by),
    )?;
    Ok(())
}

fn clear_field(connection: &rusqlite::Connection, entity_id: Uuid, key: &str) -> Result<()> {
    let current: String = connection.query_row(
        "SELECT fields FROM entities WHERE id = ?1",
        params![id(&entity_id)],
        |row| row.get(0),
    )?;
    let mut fields: Fields = serde_json::from_str(&current)
        .map_err(|error| eyre!("entity fields JSON is invalid: {error}"))?;
    fields.remove(key);
    connection.execute(
        "UPDATE entities SET fields = ?2, updated_at = ?3 WHERE id = ?1",
        params![id(&entity_id), json(&fields), ts(&now())],
    )?;
    Ok(())
}
