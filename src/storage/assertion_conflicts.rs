//! Transactional assertion-conflict resolution. Never deletes or rewrites
//! original `COL` / `EXT` / `AI` assertion values or provenance.

use color_eyre::eyre::{Result, eyre};
use rusqlite::params;
use uuid::Uuid;

use super::assertions::project_field;
use super::audit::append_audit_on;
use super::rows::{id, opt_admiralty_text, ts};
use super::{Store, touch_investigation};
use crate::model::{
    AssertionConflictCandidate, AssertionConflictPlan, AuditEntry, AuditKind, Fields,
    PropertyAssertion, Provenance, now,
};

impl Store {
    /// Applies a planned conflict resolution in one transaction and appends one audit row.
    pub fn apply_assertion_conflict_plan(
        &mut self,
        investigation_id: Uuid,
        plan: &AssertionConflictPlan,
    ) -> Result<(AuditEntry, Option<PropertyAssertion>)> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let stamp = now();
        let transaction = self.connection_mut().transaction()?;
        let mut inserted = None;
        if let Some(planned) = plan.insert_analyst_assertion.as_ref() {
            let assertion_id = Uuid::new_v4();
            transaction.execute(
                "INSERT INTO property_assertions (
                    id, investigation_id, entity_id, key, value, provenance, confidence,
                    source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                    valid_from, valid_to, admiralty
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, NULL, NULL, ?10, NULL, ?11)",
                params![
                    id(&assertion_id),
                    id(&investigation_id),
                    id(&planned.entity_id),
                    planned.key,
                    planned.value,
                    Provenance::Analyst.as_str(),
                    planned.confidence.as_str(),
                    planned.rationale,
                    ts(&stamp),
                    ts(&stamp),
                    opt_admiralty_text(&planned.admiralty),
                ],
            )?;
            inserted = Some(PropertyAssertion {
                id: assertion_id,
                investigation_id,
                entity_id: planned.entity_id,
                key: planned.key.clone(),
                value: planned.value.clone(),
                provenance: Provenance::Analyst,
                confidence: planned.confidence,
                source_id: None,
                asserted_by: planned.rationale.clone(),
                asserted_at: stamp,
                superseded_at: None,
                superseded_by: None,
                valid_from: Some(stamp),
                valid_to: None,
                admiralty: planned.admiralty,
            });
        }
        for assertion_id in &plan.close_assertion_ids {
            close_assertion_valid_to(&transaction, investigation_id, *assertion_id, stamp)?;
        }
        if let (Some(key), Some(value)) =
            (plan.project_key.as_deref(), plan.project_value.as_deref())
        {
            project_field(&transaction, plan.entity_id, key, value, stamp)?;
        } else if let Some(key) = plan.project_key.as_deref()
            && plan.project_value.is_none()
        {
            clear_projected_field(&transaction, plan.entity_id, key, stamp)?;
        }
        let mut details = Fields::new();
        details.push("operation", plan.view.operation.as_str());
        details.push("rationale", plan.view.rationale.as_str());
        details.push("entity_id", plan.entity_id.to_string());
        if let Some(key) = plan.view.key.as_deref() {
            details.push("key", key);
        }
        if let Some(winner) = plan.view.winning_assertion_id {
            details.push("winning_assertion_id", winner.to_string());
        }
        if let Some(retired) = plan.view.retired_assertion_id {
            details.push("retired_assertion_id", retired.to_string());
        }
        details.push(
            "superseded_assertion_ids",
            plan.close_assertion_ids
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(","),
        );
        details.push("original_assertions_preserved", "true");
        details.push("ai_never_relabelled_collected", "true");
        let mut target_ids = vec![plan.entity_id];
        target_ids.extend(plan.close_assertion_ids.iter().copied());
        if let Some(assertion) = inserted.as_ref() {
            target_ids.push(assertion.id);
        }
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::AssertionConflictResolved,
            &format!(
                "Assertion conflict {} on entity {}",
                plan.view.operation, plan.entity_id
            ),
            details,
            target_ids,
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok((entry, inserted))
    }
}

fn close_assertion_valid_to(
    connection: &rusqlite::Connection,
    investigation_id: Uuid,
    assertion_id: Uuid,
    stamp: crate::model::Timestamp,
) -> Result<()> {
    let updated = connection.execute(
        "UPDATE property_assertions
         SET valid_to = ?3
         WHERE id = ?1 AND investigation_id = ?2",
        params![id(&assertion_id), id(&investigation_id), ts(&stamp)],
    )?;
    if updated == 0 {
        return Err(eyre!("assertion does not exist in this investigation"));
    }
    Ok(())
}

fn clear_projected_field(
    connection: &rusqlite::Connection,
    entity_id: Uuid,
    key: &str,
    updated_at: crate::model::Timestamp,
) -> Result<()> {
    let current: String = connection.query_row(
        "SELECT fields FROM entities WHERE id = ?1",
        params![id(&entity_id)],
        |row| row.get(0),
    )?;
    let mut fields: Fields = serde_json::from_str(&current).unwrap_or_default();
    fields.remove(key);
    connection.execute(
        "UPDATE entities SET fields = ?2, updated_at = ?3 WHERE id = ?1",
        params![id(&entity_id), super::rows::json(&fields), ts(&updated_at)],
    )?;
    Ok(())
}

/// Maps a stored assertion onto the studio candidate DTO after apply.
pub fn candidate_from_assertion(assertion: &PropertyAssertion) -> AssertionConflictCandidate {
    let provenance = match assertion.provenance {
        Provenance::Collected => ("collected", "COL"),
        Provenance::External => ("extracted", "EXT"),
        Provenance::Analyst | Provenance::Analytical => ("analyst", "ANL"),
        Provenance::Agent => ("ai", "AI"),
    };
    AssertionConflictCandidate {
        assertion_id: assertion.id,
        entity_id: assertion.entity_id,
        key: assertion.key.clone(),
        value: assertion.value.clone(),
        normalized_value: crate::model::normalize_assertion_value(&assertion.value),
        provenance: provenance.0.into(),
        provenance_badge: provenance.1.into(),
        confidence: assertion.confidence.as_str().into(),
        nato_grade: assertion
            .admiralty
            .map(|rating| rating.as_str().to_string()),
        evidence_count: usize::from(assertion.source_id.is_some()),
        source_id: assertion.source_id,
        asserted_by: assertion.asserted_by.clone(),
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
        recorded_at: assertion.asserted_at,
        active: assertion.is_active() && assertion.valid_to.is_none(),
    }
}
