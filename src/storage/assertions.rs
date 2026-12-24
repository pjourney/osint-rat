//! Per-property assertions: append/supersede history behind `entities.fields`.

use color_eyre::eyre::{Result, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::rows::{RowExt, id, opt_admiralty_text, opt_id, opt_ts, ts};
use super::{Store, touch_investigation};
use crate::model::{
    AdmiraltyRating, AuditKind, Confidence, Fields, NewPropertyAssertion, PropertyAssertion,
    PropertyConflict, Provenance, Timestamp, ValidityWindow, detect_property_conflicts,
};

/// Appends assertions for every field, keeping `entities.fields` in sync.
#[allow(clippy::too_many_arguments)]
pub(crate) fn assert_fields_on(
    connection: &Connection,
    investigation_id: Uuid,
    entity_id: Uuid,
    fields: &Fields,
    provenance: Provenance,
    confidence: Confidence,
    source_id: Option<Uuid>,
    asserted_by: &str,
) -> rusqlite::Result<Vec<PropertyAssertion>> {
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let mut collapsed = Fields::new();
    for (key, value) in fields.iter() {
        collapsed.set(key, value);
    }
    let inputs: Vec<NewPropertyAssertion> = collapsed
        .iter()
        .map(|(key, value)| {
            NewPropertyAssertion::new(entity_id, key, value, provenance)
                .with_confidence(confidence)
                .with_source(source_id)
                .with_asserted_by(asserted_by)
        })
        .collect();
    assert_properties_on(connection, investigation_id, &inputs)
}

pub(crate) fn assert_property_on(
    connection: &Connection,
    investigation_id: Uuid,
    input: &NewPropertyAssertion,
) -> rusqlite::Result<PropertyAssertion> {
    let mut written =
        assert_properties_on(connection, investigation_id, std::slice::from_ref(input))?;
    written
        .pop()
        .ok_or_else(|| rusqlite::Error::QueryReturnedNoRows)
}

pub(crate) fn assert_properties_on(
    connection: &Connection,
    investigation_id: Uuid,
    inputs: &[NewPropertyAssertion],
) -> rusqlite::Result<Vec<PropertyAssertion>> {
    let mut results = Vec::with_capacity(inputs.len());
    for input in inputs {
        results.push(assert_one(connection, investigation_id, input)?);
    }
    if !inputs.is_empty() {
        touch_investigation(connection, investigation_id)?;
    }
    Ok(results)
}

fn assert_one(
    connection: &Connection,
    investigation_id: Uuid,
    input: &NewPropertyAssertion,
) -> rusqlite::Result<PropertyAssertion> {
    let key = input.key.trim();
    if key.is_empty() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let entity_investigation = connection.query_row(
        "SELECT investigation_id FROM entities WHERE id = ?1",
        params![id(&input.entity_id)],
        |row| row.uuid(0),
    )?;
    if entity_investigation != investigation_id {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    ValidityWindow::new(input.valid_from, input.valid_to).map_err(|error| {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(error.message)))
    })?;
    if let Some(existing) = find_idempotent_active(connection, input)? {
        return Ok(existing);
    }
    let assertion_id = Uuid::new_v4();
    let asserted_at = input.asserted_at_or_now();
    let stamp = ts(&asserted_at);
    let prior_ids = list_active_ids_for_key(connection, input.entity_id, key)?;
    if let Some(rating) = input.admiralty {
        AdmiraltyRating::parse(rating.as_str())
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    }
    connection.execute(
        "INSERT INTO property_assertions (
            id, investigation_id, entity_id, key, value, provenance, confidence,
            source_id, asserted_by, asserted_at, superseded_at, superseded_by,
            valid_from, valid_to, admiralty
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, NULL, ?11, ?12, ?13)",
        params![
            id(&assertion_id),
            id(&investigation_id),
            id(&input.entity_id),
            key,
            input.value,
            input.provenance.as_str(),
            input.confidence.as_str(),
            opt_id(&input.source_id),
            input.asserted_by.trim(),
            stamp,
            opt_ts(&input.valid_from),
            opt_ts(&input.valid_to),
            opt_admiralty_text(&input.admiralty),
        ],
    )?;
    for prior_id in &prior_ids {
        connection.execute(
            "UPDATE property_assertions
             SET superseded_at = ?2, superseded_by = ?3
             WHERE id = ?1 AND superseded_at IS NULL",
            params![id(prior_id), stamp, id(&assertion_id)],
        )?;
    }
    project_field(connection, input.entity_id, key, &input.value, asserted_at)?;
    load_assertion(connection, assertion_id)?.ok_or_else(|| rusqlite::Error::QueryReturnedNoRows)
}

fn find_idempotent_active(
    connection: &Connection,
    input: &NewPropertyAssertion,
) -> rusqlite::Result<Option<PropertyAssertion>> {
    let key = input.key.trim();
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, entity_id, key, value, provenance, confidence,
                source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                valid_from, valid_to, admiralty
         FROM property_assertions
         WHERE entity_id = ?1 AND key = ?2 AND superseded_at IS NULL
         ORDER BY asserted_at DESC, id ASC",
    )?;
    let rows = statement.query_map(params![id(&input.entity_id), key], map_assertion)?;
    let mut actives = Vec::new();
    for row in rows {
        actives.push(row?);
    }
    // Competing actives (for example after merge) must be resolved, not treated as a no-op.
    let [existing] = actives.as_slice() else {
        return Ok(None);
    };
    if existing.value == input.value
        && existing.provenance == input.provenance
        && existing.source_id == input.source_id
    {
        Ok(Some(existing.clone()))
    } else {
        Ok(None)
    }
}

fn list_active_ids_for_key(
    connection: &Connection,
    entity_id: Uuid,
    key: &str,
) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = connection.prepare(
        "SELECT id FROM property_assertions
         WHERE entity_id = ?1 AND key = ?2 AND superseded_at IS NULL
         ORDER BY asserted_at ASC, id ASC",
    )?;
    let rows = statement.query_map(params![id(&entity_id), key], |row| row.uuid(0))?;
    rows.collect()
}

pub(crate) fn project_field(
    connection: &Connection,
    entity_id: Uuid,
    key: &str,
    value: &str,
    updated_at: Timestamp,
) -> rusqlite::Result<()> {
    let current: String = connection.query_row(
        "SELECT fields FROM entities WHERE id = ?1",
        params![id(&entity_id)],
        |row| row.get(0),
    )?;
    let mut fields: Fields = serde_json::from_str(&current).unwrap_or_default();
    fields.set(key, value);
    connection.execute(
        "UPDATE entities SET fields = ?2, updated_at = ?3 WHERE id = ?1",
        params![id(&entity_id), super::rows::json(&fields), ts(&updated_at)],
    )?;
    Ok(())
}

pub(crate) fn list_property_assertions_on(
    connection: &Connection,
    entity_id: Uuid,
    include_history: bool,
) -> rusqlite::Result<Vec<PropertyAssertion>> {
    let sql = if include_history {
        "SELECT id, investigation_id, entity_id, key, value, provenance, confidence,
                source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                valid_from, valid_to, admiralty
         FROM property_assertions
         WHERE entity_id = ?1
         ORDER BY key ASC, asserted_at DESC, id ASC"
    } else {
        "SELECT id, investigation_id, entity_id, key, value, provenance, confidence,
                source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                valid_from, valid_to, admiralty
         FROM property_assertions
         WHERE entity_id = ?1 AND superseded_at IS NULL
         ORDER BY key ASC, asserted_at DESC, id ASC"
    };
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(params![id(&entity_id)], map_assertion)?;
    rows.collect()
}

pub(crate) fn list_investigation_assertions(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<PropertyAssertion>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, entity_id, key, value, provenance, confidence,
                source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                valid_from, valid_to, admiralty
         FROM property_assertions
         WHERE investigation_id = ?1
         ORDER BY entity_id ASC, key ASC, asserted_at DESC, id ASC",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_assertion)?;
    rows.collect()
}

pub(crate) fn insert_assertion_record(
    connection: &Connection,
    assertion: &PropertyAssertion,
) -> rusqlite::Result<()> {
    Provenance::require(assertion.provenance.as_str())
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    Confidence::require(assertion.confidence.as_str())
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    ValidityWindow::new(assertion.valid_from, assertion.valid_to).map_err(|error| {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(error.message)))
    })?;
    if let Some(rating) = assertion.admiralty {
        AdmiraltyRating::parse(rating.as_str())
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    }
    connection.execute(
        "INSERT INTO property_assertions (
            id, investigation_id, entity_id, key, value, provenance, confidence,
            source_id, asserted_by, asserted_at, superseded_at, superseded_by,
            valid_from, valid_to, admiralty
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id(&assertion.id),
            id(&assertion.investigation_id),
            id(&assertion.entity_id),
            assertion.key,
            assertion.value,
            assertion.provenance.as_str(),
            assertion.confidence.as_str(),
            opt_id(&assertion.source_id),
            assertion.asserted_by,
            ts(&assertion.asserted_at),
            opt_ts(&assertion.superseded_at),
            opt_id(&assertion.superseded_by),
            opt_ts(&assertion.valid_from),
            opt_ts(&assertion.valid_to),
            opt_admiralty_text(&assertion.admiralty),
        ],
    )?;
    Ok(())
}

/// Fills `superseded_by` after every assertion row exists (import two-pass write).
pub(crate) fn apply_assertion_superseded_by(
    connection: &Connection,
    assertion: &PropertyAssertion,
) -> rusqlite::Result<()> {
    let Some(superseded_by) = assertion.superseded_by else {
        return Ok(());
    };
    connection.execute(
        "UPDATE property_assertions SET superseded_by = ?2 WHERE id = ?1",
        params![id(&assertion.id), id(&superseded_by)],
    )?;
    Ok(())
}

/// Reparents every assertion from absorbed entities onto the surviving canonical id.
pub(crate) fn reparent_assertions(
    connection: &Connection,
    canonical_id: Uuid,
    constituent_ids: &[Uuid],
) -> rusqlite::Result<()> {
    for entity_id in constituent_ids {
        if *entity_id == canonical_id {
            continue;
        }
        connection.execute(
            "UPDATE property_assertions SET entity_id = ?2 WHERE entity_id = ?1",
            params![id(entity_id), id(&canonical_id)],
        )?;
    }
    Ok(())
}

/// Lists assertion ids currently owned by `entity_id` (including superseded history).
pub(crate) fn list_assertion_ids_for_entity(
    connection: &Connection,
    entity_id: Uuid,
) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = connection.prepare(
        "SELECT id FROM property_assertions WHERE entity_id = ?1 ORDER BY asserted_at ASC, id ASC",
    )?;
    let rows = statement.query_map(params![id(&entity_id)], |row| row.uuid(0))?;
    rows.collect()
}

/// Restores assertions onto `original_entity_id` when they still exist (skip deleted rows).
pub(crate) fn restore_assertions_to_entity(
    connection: &Connection,
    original_entity_id: Uuid,
    assertion_ids: &[Uuid],
) -> rusqlite::Result<usize> {
    let mut restored = 0usize;
    for assertion_id in assertion_ids {
        let updated = connection.execute(
            "UPDATE property_assertions SET entity_id = ?2 WHERE id = ?1",
            params![id(assertion_id), id(&original_entity_id)],
        )?;
        restored += updated;
    }
    Ok(restored)
}

/// Builds active assertions from an entity's projected fields (format-4 import / synthesis).
pub(crate) fn synthesize_assertions_from_entity(
    entity: &crate::model::Entity,
) -> Vec<PropertyAssertion> {
    let mut collapsed = Fields::new();
    for (key, value) in entity.fields.iter() {
        collapsed.set(key, value);
    }
    let source_id = entity.source_ids.first().copied();
    collapsed
        .iter()
        .map(|(key, value)| PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id: entity.investigation_id,
            entity_id: entity.id,
            key: key.to_string(),
            value: value.to_string(),
            provenance: entity.provenance,
            confidence: Confidence::Unknown,
            source_id,
            asserted_by: String::new(),
            asserted_at: entity.updated_at,
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        })
        .collect()
}

fn map_assertion(row: &rusqlite::Row<'_>) -> rusqlite::Result<PropertyAssertion> {
    let confidence_text: String = row.get(6)?;
    let confidence = Confidence::require(&confidence_text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(PropertyAssertion {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        entity_id: row.uuid(2)?,
        key: row.get(3)?,
        value: row.get(4)?,
        provenance: row.provenance(5)?,
        confidence,
        source_id: row.opt_uuid(7)?,
        asserted_by: row.get(8)?,
        asserted_at: row.timestamp(9)?,
        superseded_at: row.opt_timestamp(10)?,
        superseded_by: row.opt_uuid(11)?,
        valid_from: row.opt_timestamp(12)?,
        valid_to: row.opt_timestamp(13)?,
        admiralty: row.opt_admiralty(14)?,
    })
}

fn load_assertion(
    connection: &Connection,
    assertion_id: Uuid,
) -> rusqlite::Result<Option<PropertyAssertion>> {
    connection
        .query_row(
            "SELECT id, investigation_id, entity_id, key, value, provenance, confidence,
                    source_id, asserted_by, asserted_at, superseded_at, superseded_by,
                    valid_from, valid_to, admiralty
             FROM property_assertions WHERE id = ?1",
            params![id(&assertion_id)],
            map_assertion,
        )
        .optional()
}

impl Store {
    /// Sets or clears the NATO Admiralty grade on a property assertion. Provenance is never changed.
    pub fn set_assertion_admiralty(
        &mut self,
        assertion_id: Uuid,
        admiralty: Option<AdmiraltyRating>,
    ) -> Result<PropertyAssertion> {
        if let Some(rating) = admiralty {
            AdmiraltyRating::parse(rating.as_str()).map_err(|error| eyre!("{error}"))?;
        }
        self.assert_can_mutate_record("property_assertions", assertion_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let investigation_id: Uuid = transaction.query_row(
            "SELECT investigation_id FROM property_assertions WHERE id = ?1",
            params![id(&assertion_id)],
            |row| row.uuid(0),
        )?;
        let previous: Option<String> = transaction.query_row(
            "SELECT admiralty FROM property_assertions WHERE id = ?1",
            params![id(&assertion_id)],
            |row| row.get(0),
        )?;
        transaction.execute(
            "UPDATE property_assertions SET admiralty = ?2 WHERE id = ?1",
            params![id(&assertion_id), opt_admiralty_text(&admiralty)],
        )?;
        let mut details = Fields::new();
        if let Some(value) = &previous {
            details.push("from", value);
        }
        if let Some(value) = admiralty {
            details.push("to", value.as_str());
        } else {
            details.push("to", "cleared");
        }
        super::audit::append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::AssertionAdmiraltyChanged,
            "Property assertion Admiralty grade updated",
            details,
            vec![assertion_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        let assertion = load_assertion(&transaction, assertion_id)?
            .ok_or_else(|| eyre!("assertion disappeared during admiralty update"))?;
        transaction.commit()?;
        Ok(assertion)
    }

    /// Sets the valid-time window on an existing property assertion and appends an audit entry.
    pub fn set_assertion_validity(
        &mut self,
        assertion_id: Uuid,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Result<PropertyAssertion> {
        ValidityWindow::new(valid_from, valid_to).map_err(|error| eyre!("{error}"))?;
        self.assert_can_mutate_record("property_assertions", assertion_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let investigation_id: Uuid = transaction.query_row(
            "SELECT investigation_id FROM property_assertions WHERE id = ?1",
            params![id(&assertion_id)],
            |row| row.uuid(0),
        )?;
        let previous: (Option<String>, Option<String>) = transaction.query_row(
            "SELECT valid_from, valid_to FROM property_assertions WHERE id = ?1",
            params![id(&assertion_id)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        transaction.execute(
            "UPDATE property_assertions SET valid_from = ?2, valid_to = ?3 WHERE id = ?1",
            params![id(&assertion_id), opt_ts(&valid_from), opt_ts(&valid_to)],
        )?;
        let mut details = Fields::new();
        if let Some(value) = &previous.0 {
            details.push("from_valid_from", value);
        }
        if let Some(value) = &previous.1 {
            details.push("from_valid_to", value);
        }
        if let Some(value) = valid_from {
            details.push("to_valid_from", value.to_rfc3339());
        }
        if let Some(value) = valid_to {
            details.push("to_valid_to", value.to_rfc3339());
        }
        super::audit::append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::AssertionValidityChanged,
            "Property assertion validity window updated",
            details,
            vec![assertion_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        let assertion = load_assertion(&transaction, assertion_id)?
            .ok_or_else(|| eyre!("assertion disappeared during validity update"))?;
        transaction.commit()?;
        Ok(assertion)
    }

    /// Idempotent assert: identical active value+provenance+source is a no-op.
    pub fn assert_property(
        &mut self,
        investigation_id: Uuid,
        input: NewPropertyAssertion,
    ) -> Result<PropertyAssertion> {
        self.assert_can_mutate(investigation_id)?;
        let transaction = self.connection_mut().transaction()?;
        let assertion = assert_property_on(&transaction, investigation_id, &input)?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(assertion)
    }

    pub fn assert_properties(
        &mut self,
        investigation_id: Uuid,
        inputs: &[NewPropertyAssertion],
    ) -> Result<Vec<PropertyAssertion>> {
        self.assert_can_mutate(investigation_id)?;
        let transaction = self.connection_mut().transaction()?;
        let assertions = assert_properties_on(&transaction, investigation_id, inputs)?;
        transaction.commit()?;
        Ok(assertions)
    }

    pub fn list_property_assertions(
        &self,
        entity_id: Uuid,
        include_history: bool,
    ) -> Result<Vec<PropertyAssertion>> {
        let exists: Option<i64> = self
            .connection()
            .query_row(
                "SELECT 1 FROM entities WHERE id = ?1",
                params![id(&entity_id)],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(eyre!("unknown entity {entity_id}"));
        }
        Ok(list_property_assertions_on(
            self.connection(),
            entity_id,
            include_history,
        )?)
    }

    /// Unresolved competing active assertions on one entity (post-merge inspection).
    pub fn entity_conflicts(&self, entity_id: Uuid) -> Result<Vec<PropertyConflict>> {
        let assertions = self.list_property_assertions(entity_id, false)?;
        Ok(detect_property_conflicts(&assertions, &[entity_id]))
    }

    /// Competing active assertions across candidate entities (pre-merge preview).
    pub fn preview_merge_conflicts(&self, entity_ids: &[Uuid]) -> Result<Vec<PropertyConflict>> {
        if entity_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut assertions = Vec::new();
        for entity_id in entity_ids {
            assertions.extend(self.list_property_assertions(*entity_id, false)?);
        }
        Ok(detect_property_conflicts(&assertions, entity_ids))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntityKind, EvidenceBatch, NewSource, SourceKind};
    use crate::storage::{ApplyContext, Store};

    fn seed_entity(store: &mut Store) -> (Uuid, Uuid) {
        let investigation = store
            .create_investigation("Assertions", "")
            .expect("investigation");
        let entity_id = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "example.com",
                Provenance::Collected,
                None,
            )
            .expect("entity");
        (investigation.id, entity_id)
    }

    #[test]
    fn assert_property_appends_supersedes_and_is_idempotent() {
        let mut store = Store::open_in_memory().expect("store");
        let (investigation_id, entity_id) = seed_entity(&mut store);
        let first = store
            .assert_property(
                investigation_id,
                NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "Example Registrar",
                    Provenance::Collected,
                )
                .with_confidence(Confidence::High),
            )
            .expect("first");
        assert!(first.is_active());
        assert_eq!(first.value, "Example Registrar");
        let data = store.load_investigation(investigation_id).expect("load");
        let entity = data
            .entities
            .iter()
            .find(|entity| entity.id == entity_id)
            .expect("entity");
        assert_eq!(entity.fields.get("registrar"), Some("Example Registrar"));
        let same = store
            .assert_property(
                investigation_id,
                NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "Example Registrar",
                    Provenance::Collected,
                ),
            )
            .expect("idempotent");
        assert_eq!(same.id, first.id);
        let second = store
            .assert_property(
                investigation_id,
                NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "Other Registrar",
                    Provenance::Analyst,
                ),
            )
            .expect("supersede");
        assert_ne!(second.id, first.id);
        assert!(second.is_active());
        let history = store
            .list_property_assertions(entity_id, true)
            .expect("history");
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].id, second.id);
        assert!(history[0].is_active());
        assert_eq!(history[1].id, first.id);
        assert!(!history[1].is_active());
        assert_eq!(history[1].superseded_by, Some(second.id));
        let data = store.load_investigation(investigation_id).expect("reload");
        let entity = data
            .entities
            .iter()
            .find(|entity| entity.id == entity_id)
            .expect("entity");
        assert_eq!(entity.fields.get("registrar"), Some("Other Registrar"));
    }

    #[test]
    fn apply_batch_writes_assertions_for_entity_fields() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Batch assertions", "")
            .expect("investigation");
        let mut batch = EvidenceBatch::new();
        let source = batch.add_source(NewSource::collected(SourceKind::Dns, "dns", "DNS"));
        let key = batch.entity(EntityKind::Domain, "example.com", Some(source));
        batch.set_field(&key, "a", "1");
        batch.set_field(&key, "b", "2");
        if let Some(entity) = batch.entities.iter_mut().find(|entity| entity.key == key) {
            entity.link_to_page = false;
        }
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
        let data = store.load_investigation(investigation.id).expect("load");
        let entity = data.entities.first().expect("entity");
        let active = store
            .list_property_assertions(entity.id, false)
            .expect("active");
        assert_eq!(active.len(), 2);
        assert!(
            active
                .iter()
                .all(|assertion| assertion.provenance == Provenance::Collected)
        );
        assert_eq!(entity.fields.get("a"), Some("1"));
        assert_eq!(entity.fields.get("b"), Some("2"));
    }

    #[test]
    fn merge_reparents_competing_assertions() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Merge assertions", "")
            .expect("investigation");
        let left = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "example.com",
                Provenance::Collected,
                None,
            )
            .expect("left");
        let right = store
            .add_entity(
                investigation.id,
                EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(left, "owner", "Alice", Provenance::Collected),
            )
            .expect("left assert");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(right, "owner", "Bob", Provenance::External),
            )
            .expect("right assert");
        store
            .resolve_entities(
                investigation.id,
                &[left, right],
                left,
                "same host",
                "tester",
            )
            .expect("merge");
        let active = store
            .list_property_assertions(left, false)
            .expect("active on canonical");
        assert_eq!(active.len(), 2);
        let values: Vec<&str> = active
            .iter()
            .map(|assertion| assertion.value.as_str())
            .collect();
        assert!(values.contains(&"Alice"));
        assert!(values.contains(&"Bob"));
        let moved = store
            .list_property_assertions(right, false)
            .expect("constituent");
        assert!(moved.is_empty());
        let data = store.load_investigation(investigation.id).expect("load");
        let canonical = data
            .entities
            .iter()
            .find(|entity| entity.id == left)
            .expect("canonical");
        assert_eq!(canonical.fields.get("owner"), Some("Alice"));
    }

    #[test]
    fn post_merge_conflict_resolves_via_assert_property() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Resolve merge conflict", "")
            .expect("investigation");
        let left = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "example.com",
                Provenance::Collected,
                None,
            )
            .expect("left");
        let right = store
            .add_entity(
                investigation.id,
                EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(left, "owner", "Alice", Provenance::Collected),
            )
            .expect("left assert");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(right, "owner", "Bob", Provenance::External),
            )
            .expect("right assert");
        store
            .resolve_entities(
                investigation.id,
                &[left, right],
                left,
                "same host",
                "tester",
            )
            .expect("merge");
        let competing = store
            .list_property_assertions(left, false)
            .expect("competing");
        assert_eq!(competing.len(), 2);
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(left, "owner", "Bob", Provenance::External),
            )
            .expect("resolve conflict");
        let active = store
            .list_property_assertions(left, false)
            .expect("active after resolve");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].value, "Bob");
        assert_eq!(active[0].provenance, Provenance::External);
        let history = store.list_property_assertions(left, true).expect("history");
        assert!(history.len() >= 3);
        assert!(
            history
                .iter()
                .any(|assertion| assertion.value == "Alice" && !assertion.is_active())
        );
        let data = store.load_investigation(investigation.id).expect("load");
        let canonical = data
            .entities
            .iter()
            .find(|entity| entity.id == left)
            .expect("canonical");
        assert_eq!(canonical.fields.get("owner"), Some("Bob"));
    }

    #[test]
    fn preview_and_entity_conflicts_surface_competing_values() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Conflict preview", "")
            .expect("investigation");
        let left = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "example.com",
                Provenance::Collected,
                None,
            )
            .expect("left");
        let right = store
            .add_entity(
                investigation.id,
                EntityKind::Hostname,
                "example.com",
                Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(left, "owner", "Alice", Provenance::Collected),
            )
            .expect("left assert");
        store
            .assert_property(
                investigation.id,
                NewPropertyAssertion::new(right, "owner", "Bob", Provenance::External),
            )
            .expect("right assert");
        let preview = store
            .preview_merge_conflicts(&[left, right])
            .expect("preview");
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].key, "owner");
        assert_eq!(preview[0].assertions.len(), 2);
        store
            .resolve_entities(
                investigation.id,
                &[left, right],
                left,
                "same host",
                "tester",
            )
            .expect("merge");
        let post = store.entity_conflicts(left).expect("post-merge");
        assert_eq!(post.len(), 1);
        assert_eq!(post[0].key, "owner");
        assert_eq!(post[0].assertions.len(), 2);
        assert!(
            store
                .entity_conflicts(right)
                .expect("constituent")
                .is_empty()
        );
    }

    #[test]
    fn inverted_validity_window_is_rejected_on_write() {
        use chrono::{TimeZone, Utc};

        let mut store = Store::open_in_memory().expect("store");
        let (investigation_id, entity_id) = seed_entity(&mut store);
        let from = Utc.with_ymd_and_hms(2024, 6, 2, 0, 0, 0).single().unwrap();
        let to = Utc.with_ymd_and_hms(2024, 6, 1, 0, 0, 0).single().unwrap();
        let error = store
            .assert_property(
                investigation_id,
                NewPropertyAssertion::new(entity_id, "asn", "64500", Provenance::Analyst)
                    .with_validity(Some(from), Some(to)),
            )
            .expect_err("inverted");
        assert!(error.to_string().contains("valid_from"), "{error}");
        let left = store
            .add_entity(
                investigation_id,
                EntityKind::Ip,
                "192.0.2.1",
                Provenance::Analyst,
                None,
            )
            .expect("ip");
        let link_error = store
            .link_entities_with_validity(
                investigation_id,
                entity_id,
                "resolves_to",
                left,
                Provenance::Analyst,
                Confidence::Medium,
                &[],
                Some(from),
                Some(to),
            )
            .expect_err("inverted link");
        assert!(
            link_error.to_string().contains("valid_from"),
            "{link_error}"
        );
    }

    #[test]
    fn corrupt_assertion_provenance_fails_list() {
        let mut store = Store::open_in_memory().expect("store");
        let (investigation_id, entity_id) = seed_entity(&mut store);
        store
            .assert_property(
                investigation_id,
                NewPropertyAssertion::new(entity_id, "k", "v", Provenance::Analyst),
            )
            .expect("assert");
        store
            .connection()
            .execute(
                "UPDATE property_assertions SET provenance = 'bogus' WHERE entity_id = ?1",
                params![id(&entity_id)],
            )
            .expect("corrupt");
        let error = store
            .list_property_assertions(entity_id, false)
            .expect_err("must fail");
        assert!(
            error.to_string().contains("unknown provenance")
                || error
                    .downcast_ref::<rusqlite::Error>()
                    .is_some_and(|err| err.to_string().contains("unknown provenance")),
            "{error}"
        );
    }
}
