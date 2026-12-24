//! Named OQL saved views.

use color_eyre::eyre::{Result, bail, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use super::audit::append_audit_on;
use super::rows::{RowExt, id, ts};
use super::touch_investigation;
use crate::model::{AuditKind, Fields, Marking, SavedView, now, parse_oql};

pub(crate) fn insert_saved_view_record(
    connection: &Connection,
    view: &SavedView,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO saved_views (
            id, investigation_id, name, description, query, default_max_marking,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id(&view.id),
            id(&view.investigation_id),
            view.name,
            view.description,
            view.query,
            view.default_max_marking.map(|marking| marking.as_str()),
            ts(&view.created_at),
            ts(&view.updated_at),
        ],
    )
}

pub(crate) fn list_saved_views(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<SavedView>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, name, description, query, default_max_marking,
                created_at, updated_at
         FROM saved_views WHERE investigation_id = ?1
         ORDER BY name COLLATE NOCASE, id",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_saved_view)?;
    rows.collect()
}

fn map_saved_view(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedView> {
    let marking_raw: Option<String> = row.get(5)?;
    let default_max_marking = match marking_raw.as_deref() {
        None => None,
        Some(raw) => Some(Marking::parse(raw).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::other(error.to_string())),
            )
        })?),
    };
    Ok(SavedView {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        query: row.get(4)?,
        default_max_marking,
        created_at: row.timestamp(6)?,
        updated_at: row.timestamp(7)?,
    })
}

fn saved_view_by_name(
    connection: &Connection,
    investigation_id: Uuid,
    name: &str,
) -> rusqlite::Result<Option<SavedView>> {
    connection
        .query_row(
            "SELECT id, investigation_id, name, description, query, default_max_marking,
                    created_at, updated_at
             FROM saved_views
             WHERE investigation_id = ?1 AND name = ?2 COLLATE NOCASE",
            params![id(&investigation_id), name],
            map_saved_view,
        )
        .optional()
}

fn saved_view_by_id(
    connection: &Connection,
    investigation_id: Uuid,
    view_id: Uuid,
) -> rusqlite::Result<Option<SavedView>> {
    connection
        .query_row(
            "SELECT id, investigation_id, name, description, query, default_max_marking,
                    created_at, updated_at
             FROM saved_views
             WHERE investigation_id = ?1 AND id = ?2",
            params![id(&investigation_id), id(&view_id)],
            map_saved_view,
        )
        .optional()
}

fn resolve_saved_view(
    connection: &Connection,
    investigation_id: Uuid,
    id_or_name: &str,
) -> rusqlite::Result<Option<SavedView>> {
    let trimmed = id_or_name.trim();
    if let Ok(view_id) = Uuid::parse_str(trimmed)
        && let Some(view) = saved_view_by_id(connection, investigation_id, view_id)?
    {
        return Ok(Some(view));
    }
    saved_view_by_name(connection, investigation_id, trimmed)
}

impl Store {
    pub fn list_saved_views(&self, investigation_id: Uuid) -> Result<Vec<SavedView>> {
        Ok(list_saved_views(self.connection(), investigation_id)?)
    }

    pub fn get_saved_view(&self, investigation_id: Uuid, name: &str) -> Result<Option<SavedView>> {
        Ok(saved_view_by_name(
            self.connection(),
            investigation_id,
            name.trim(),
        )?)
    }

    /// Looks up a saved view by UUID or case-insensitive name.
    pub fn resolve_saved_view(
        &self,
        investigation_id: Uuid,
        id_or_name: &str,
    ) -> Result<Option<SavedView>> {
        Ok(resolve_saved_view(
            self.connection(),
            investigation_id,
            id_or_name,
        )?)
    }

    pub fn save_view(
        &mut self,
        investigation_id: Uuid,
        name: &str,
        description: &str,
        query: &str,
        default_max_marking: Option<Marking>,
    ) -> Result<SavedView> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a saved view needs a name");
        }
        parse_oql(query).map_err(|error| eyre!(error.to_string()))?;
        if let Some(marking) = default_max_marking {
            Marking::parse(marking.as_str()).map_err(|error| eyre!(error.to_string()))?;
        }
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let stamp = now();
        let existing = saved_view_by_name(&transaction, investigation_id, name)?;
        let view = if let Some(existing) = existing {
            transaction.execute(
                "UPDATE saved_views
                 SET description = ?1, query = ?2, default_max_marking = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![
                    description,
                    query,
                    default_max_marking.map(|marking| marking.as_str()),
                    ts(&stamp),
                    id(&existing.id),
                ],
            )?;
            SavedView {
                id: existing.id,
                investigation_id,
                name: existing.name,
                description: description.to_string(),
                query: query.to_string(),
                default_max_marking,
                created_at: existing.created_at,
                updated_at: stamp,
            }
        } else {
            let view = SavedView {
                id: Uuid::new_v4(),
                investigation_id,
                name: name.to_string(),
                description: description.to_string(),
                query: query.to_string(),
                default_max_marking,
                created_at: stamp,
                updated_at: stamp,
            };
            insert_saved_view_record(&transaction, &view)?;
            view
        };
        let mut details = Fields::new();
        details.push("name", view.name.as_str());
        details.push("query", view.query.as_str());
        if let Some(marking) = view.default_max_marking {
            details.push("default_max_marking", marking.as_str());
        }
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::SavedViewCreated,
            &format!("Saved view {}", view.name),
            details,
            vec![view.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(view)
    }

    /// Updates name / description / query / default marking for an existing view.
    ///
    /// Lookup accepts a UUID or case-insensitive name. Graph-lens envelopes stay
    /// valid because the placeholder OQL `degree >= 0` still parses.
    pub fn update_saved_view(
        &mut self,
        investigation_id: Uuid,
        id_or_name: &str,
        name: Option<&str>,
        description: Option<&str>,
        query: Option<&str>,
        default_max_marking: Option<Option<Marking>>,
    ) -> Result<SavedView> {
        if name.is_none()
            && description.is_none()
            && query.is_none()
            && default_max_marking.is_none()
        {
            bail!("a saved view update needs at least one field");
        }
        if let Some(query) = query {
            parse_oql(query).map_err(|error| eyre!(error.to_string()))?;
        }
        if let Some(Some(marking)) = default_max_marking {
            Marking::parse(marking.as_str()).map_err(|error| eyre!(error.to_string()))?;
        }
        let next_name = match name {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    bail!("a saved view needs a name");
                }
                Some(trimmed.to_string())
            }
            None => None,
        };
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let existing = resolve_saved_view(&transaction, investigation_id, id_or_name)?
            .ok_or_else(|| eyre!("saved view {id_or_name:?} does not exist"))?;
        if let Some(next_name) = next_name.as_deref()
            && let Some(conflict) = saved_view_by_name(&transaction, investigation_id, next_name)?
            && conflict.id != existing.id
        {
            bail!("saved view {next_name:?} already exists");
        }
        let stamp = now();
        let view = SavedView {
            id: existing.id,
            investigation_id,
            name: next_name.unwrap_or_else(|| existing.name.clone()),
            description: description
                .map(ToString::to_string)
                .unwrap_or_else(|| existing.description.clone()),
            query: query
                .map(ToString::to_string)
                .unwrap_or_else(|| existing.query.clone()),
            default_max_marking: default_max_marking.unwrap_or(existing.default_max_marking),
            created_at: existing.created_at,
            updated_at: stamp,
        };
        transaction.execute(
            "UPDATE saved_views
             SET name = ?1, description = ?2, query = ?3, default_max_marking = ?4, updated_at = ?5
             WHERE id = ?6",
            params![
                view.name,
                view.description,
                view.query,
                view.default_max_marking.map(|marking| marking.as_str()),
                ts(&view.updated_at),
                id(&view.id),
            ],
        )?;
        let mut details = Fields::new();
        details.push("name", view.name.as_str());
        details.push("query", view.query.as_str());
        if let Some(marking) = view.default_max_marking {
            details.push("default_max_marking", marking.as_str());
        }
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::SavedViewUpdated,
            &format!("Updated view {}", view.name),
            details,
            vec![view.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(view)
    }

    pub fn delete_saved_view(&mut self, investigation_id: Uuid, name: &str) -> Result<SavedView> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a saved view needs a name");
        }
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let existing = resolve_saved_view(&transaction, investigation_id, name)?
            .ok_or_else(|| eyre!("saved view {name:?} does not exist"))?;
        transaction.execute(
            "DELETE FROM saved_views WHERE id = ?1",
            params![id(&existing.id)],
        )?;
        let mut details = Fields::new();
        details.push("name", existing.name.as_str());
        details.push("query", existing.query.as_str());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::SavedViewDeleted,
            &format!("Deleted view {}", existing.name),
            details,
            vec![existing.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(existing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuditKind, Marking, stricter_marking};

    #[test]
    fn saved_view_round_trip_audits_and_enforces_stricter_ceiling() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Views", "")
            .expect("investigation");
        let err = store
            .save_view(investigation.id, "bad", "", "kind = domian", None)
            .expect_err("rejects bad OQL");
        assert!(err.to_string().contains("unknown entity kind"));
        let view = store
            .save_view(
                investigation.id,
                "domains",
                "all domains",
                "kind = domain",
                Some(Marking::TlpGreen),
            )
            .expect("save");
        assert_eq!(view.name, "domains");
        let listed = store.list_saved_views(investigation.id).expect("list");
        assert_eq!(listed.len(), 1);
        let loaded = store
            .get_saved_view(investigation.id, "DOMAINS")
            .expect("get")
            .expect("present");
        assert_eq!(loaded.id, view.id);
        assert_eq!(
            stricter_marking(loaded.default_max_marking, Some(Marking::TlpAmber)),
            Some(Marking::TlpGreen)
        );
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::SavedViewCreated)
        );
        store
            .delete_saved_view(investigation.id, "domains")
            .expect("delete");
        assert!(
            store
                .get_saved_view(investigation.id, "domains")
                .expect("get")
                .is_none()
        );
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::SavedViewDeleted)
        );
    }

    #[test]
    fn saved_view_names_are_unique_case_insensitively() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("ViewsCase", "")
            .expect("investigation");
        store
            .save_view(investigation.id, "domains", "", "kind = domain", None)
            .expect("save");
        // Direct insert of a case variant must hit the NOCASE unique constraint.
        let view = SavedView {
            id: Uuid::new_v4(),
            investigation_id: investigation.id,
            name: "DOMAINS".into(),
            description: String::new(),
            query: "kind = ip".into(),
            default_max_marking: None,
            created_at: now(),
            updated_at: now(),
        };
        let error = insert_saved_view_record(store.connection(), &view).expect_err("nocase unique");
        assert!(
            error.to_string().to_ascii_lowercase().contains("unique"),
            "expected UNIQUE failure, got {error}"
        );
    }

    #[test]
    fn update_saved_view_by_id_audits_and_rejects_empty_patch() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("ViewsPatch", "")
            .expect("investigation");
        let view = store
            .save_view(
                investigation.id,
                "domains",
                "all domains",
                "kind = domain",
                None,
            )
            .expect("save");
        let err = store
            .update_saved_view(
                investigation.id,
                &view.id.to_string(),
                None,
                None,
                None,
                None,
            )
            .expect_err("empty patch");
        assert!(err.to_string().contains("at least one field"));
        let updated = store
            .update_saved_view(
                investigation.id,
                &view.id.to_string(),
                Some("hosts"),
                Some("renamed"),
                Some("kind = hostname"),
                Some(Some(Marking::TlpGreen)),
            )
            .expect("update");
        assert_eq!(updated.id, view.id);
        assert_eq!(updated.name, "hosts");
        assert_eq!(updated.query, "kind = hostname");
        let loaded = store
            .resolve_saved_view(investigation.id, "HOSTS")
            .expect("resolve")
            .expect("present");
        assert_eq!(loaded.id, view.id);
        let data = store.load_investigation(investigation.id).expect("load");
        assert!(
            data.audit
                .iter()
                .any(|entry| entry.kind == AuditKind::SavedViewUpdated)
        );
        store
            .delete_saved_view(investigation.id, &view.id.to_string())
            .expect("delete by id");
        assert!(
            store
                .resolve_saved_view(investigation.id, "hosts")
                .expect("resolve")
                .is_none()
        );
    }
}
