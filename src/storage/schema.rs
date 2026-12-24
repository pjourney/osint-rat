//! Per-investigation ontology schema persistence.

use color_eyre::eyre::{Result, bail, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use super::audit::append_audit_on;
use super::rows::{RowExt, id, ts};
use super::touch_investigation;
use crate::model::{
    AuditKind, Fields, OntologySchema, OntologySchemaPage, Timestamp, now,
    validate_schema_definition,
};

pub(crate) fn get_ontology_schema(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Option<OntologySchema>> {
    Ok(get_ontology_schema_page(connection, investigation_id)?
        .filter(|page| page.configured)
        .map(|page| page.schema))
}

pub(crate) fn get_ontology_schema_page(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Option<OntologySchemaPage>> {
    let row: Option<(String, Timestamp)> = connection
        .query_row(
            "SELECT schema_json, updated_at FROM ontology_schemas WHERE investigation_id = ?1",
            params![id(&investigation_id)],
            |row| Ok((row.get(0)?, row.timestamp(1)?)),
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some((json, updated_at)) => {
            let schema: OntologySchema = serde_json::from_str(&json).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?;
            Ok(Some(OntologySchemaPage::configured(schema, updated_at)))
        }
    }
}

pub(crate) fn upsert_ontology_schema_record(
    connection: &Connection,
    investigation_id: Uuid,
    schema: &OntologySchema,
    updated_at: crate::model::Timestamp,
) -> rusqlite::Result<()> {
    let json = serde_json::to_string(schema).map_err(|error| {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(error.to_string())))
    })?;
    connection.execute(
        "INSERT INTO ontology_schemas (investigation_id, schema_json, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(investigation_id) DO UPDATE SET
            schema_json = excluded.schema_json,
            updated_at = excluded.updated_at",
        params![id(&investigation_id), json, ts(&updated_at)],
    )?;
    Ok(())
}

impl Store {
    pub fn get_ontology_schema(&self, investigation_id: Uuid) -> Result<Option<OntologySchema>> {
        Ok(get_ontology_schema(self.connection(), investigation_id)?)
    }

    pub fn get_ontology_schema_page(&self, investigation_id: Uuid) -> Result<OntologySchemaPage> {
        Ok(
            get_ontology_schema_page(self.connection(), investigation_id)?
                .unwrap_or_else(OntologySchemaPage::empty_default),
        )
    }

    pub fn set_ontology_schema(
        &mut self,
        investigation_id: Uuid,
        schema: &OntologySchema,
    ) -> Result<OntologySchema> {
        Ok(self
            .set_ontology_schema_page(investigation_id, schema)?
            .schema)
    }

    pub fn set_ontology_schema_page(
        &mut self,
        investigation_id: Uuid,
        schema: &OntologySchema,
    ) -> Result<OntologySchemaPage> {
        let normalized = validate_schema_definition(schema).map_err(|error| eyre!(error))?;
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
        let stamp = now();
        upsert_ontology_schema_record(&transaction, investigation_id, &normalized, stamp)?;
        let mut details = Fields::new();
        details.push("mode", normalized.mode.as_str());
        details.push("object_types", normalized.object_types.len().to_string());
        details.push("link_types", normalized.link_types.len().to_string());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::OntologySchemaSet,
            "Set ontology schema",
            details,
            Vec::new(),
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(OntologySchemaPage::configured(normalized, stamp))
    }

    pub fn clear_ontology_schema(&mut self, investigation_id: Uuid) -> Result<bool> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let existed = get_ontology_schema(&transaction, investigation_id)?.is_some();
        let deleted = transaction.execute(
            "DELETE FROM ontology_schemas WHERE investigation_id = ?1",
            params![id(&investigation_id)],
        )?;
        if deleted > 0 {
            append_audit_on(
                &transaction,
                investigation_id,
                &identity,
                AuditKind::OntologySchemaCleared,
                "Cleared ontology schema",
                Fields::new(),
                Vec::new(),
            )?;
            touch_investigation(&transaction, investigation_id)?;
        }
        transaction.commit()?;
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        LinkTypeSchema, ObjectTypeSchema, PropertySchema, PropertyValueType, SchemaMode,
    };

    fn sample_schema() -> OntologySchema {
        OntologySchema {
            mode: SchemaMode::StrictLinks,
            object_types: vec![ObjectTypeSchema {
                name: "domain".into(),
                description: String::new(),
                properties: vec![PropertySchema {
                    key: "registrar".into(),
                    value_type: PropertyValueType::String,
                    required: true,
                    allow_multiple: false,
                    description: String::new(),
                }],
            }],
            link_types: vec![LinkTypeSchema {
                kind: "resolves_to".into(),
                description: String::new(),
                allowed_sources: vec!["domain".into()],
                allowed_targets: vec!["ip".into()],
                allow_self_loop: false,
                max_per_source: Some(3),
            }],
        }
    }

    #[test]
    fn ontology_schema_round_trip_audits_set_and_clear() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("SchemaStore", "")
            .expect("investigation");
        assert!(
            store
                .get_ontology_schema(investigation.id)
                .expect("get")
                .is_none()
        );
        let empty_page = store
            .get_ontology_schema_page(investigation.id)
            .expect("page");
        assert!(!empty_page.configured);
        assert!(empty_page.schema.object_types.is_empty());
        let saved_page = store
            .set_ontology_schema_page(investigation.id, &sample_schema())
            .expect("set");
        assert!(saved_page.configured);
        assert!(saved_page.updated_at.is_some());
        let saved = saved_page.schema;
        assert_eq!(saved.mode, SchemaMode::StrictLinks);
        assert_eq!(saved.object_types.len(), 1);
        let loaded = store
            .get_ontology_schema(investigation.id)
            .expect("get")
            .expect("present");
        assert_eq!(loaded, saved);
        let loaded_page = store
            .get_ontology_schema_page(investigation.id)
            .expect("page");
        assert!(loaded_page.configured);
        assert_eq!(loaded_page.schema, saved);
        let data = store.load_investigation(investigation.id).expect("load");
        assert_eq!(data.ontology_schema.as_ref(), Some(&saved));
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::OntologySchemaSet)
        );
        assert!(
            store
                .clear_ontology_schema(investigation.id)
                .expect("clear")
        );
        assert!(
            store
                .get_ontology_schema(investigation.id)
                .expect("get")
                .is_none()
        );
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(data.ontology_schema.is_none());
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::OntologySchemaCleared)
        );
    }

    #[test]
    fn set_ontology_schema_rejects_invalid_definition() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("BadSchema", "")
            .expect("investigation");
        let mut schema = sample_schema();
        schema.object_types[0].name.clear();
        let error = store
            .set_ontology_schema(investigation.id, &schema)
            .expect_err("rejects");
        assert!(error.to_string().contains("must not be empty"));
    }
}
