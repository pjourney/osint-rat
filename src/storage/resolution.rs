//! Merge and unresolve. Constituent rows stay; the bag records reversible writes.

use std::collections::HashSet;

use color_eyre::eyre::{Result, bail, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::evidence::{TimelineInsert, insert_timeline_event};
use super::graph::link_entity_source;
use super::rows::{RowExt, id, json, opt_ts, ts};
use super::{SeqTable, Store, next_seq, touch_investigation};
use crate::model::{
    AbsorbedEntitySnapshot, Entity, EntityKind, EntityMergeRecord, EntityPair, LABEL_WRITE_KEY,
    NOTES_WRITE_KEY, PropertyWrite, Provenance, RepointedMergeState, Resolution,
    ResolutionRejection, ResolutionStatus, TimelineKind, UnmergeResult, new_resolution, now,
    plan_property_writes, plan_source_writes,
};

pub(crate) fn list_resolution_rejections(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<ResolutionRejection>> {
    let mut statement = connection.prepare(
        "SELECT investigation_id, entity_a, entity_b, reason, created_at
         FROM resolution_rejections
         WHERE investigation_id = ?1
         ORDER BY entity_a, entity_b",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], rejection_from_row)?;
    rows.collect()
}

fn rejection_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ResolutionRejection> {
    Ok(ResolutionRejection {
        investigation_id: row.uuid(0)?,
        entity_a: row.uuid(1)?,
        entity_b: row.uuid(2)?,
        reason: row.get(3)?,
        created_at: row.timestamp(4)?,
    })
}

pub(crate) fn list_resolutions(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<Resolution>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, seq, canonical_id, constituent_ids, status, reason,
                created_by, created_at, unresolved_by, unresolved_at, property_writes, source_writes
         FROM resolutions WHERE investigation_id = ?1 ORDER BY seq",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], resolution_from_row)?;
    rows.collect()
}

pub(crate) fn insert_resolution_record(
    connection: &Connection,
    resolution: &Resolution,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO resolutions (
            id, investigation_id, seq, canonical_id, constituent_ids, status, reason,
            created_by, created_at, unresolved_by, unresolved_at, property_writes, source_writes
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            id(&resolution.id),
            id(&resolution.investigation_id),
            resolution.seq,
            id(&resolution.canonical_id),
            json(&resolution.constituent_ids),
            resolution.status.as_str(),
            resolution.reason,
            resolution.created_by,
            ts(&resolution.created_at),
            resolution.unresolved_by,
            opt_ts(&resolution.unresolved_at),
            json(&resolution.property_writes),
            json(&resolution.source_writes),
        ],
    )?;
    Ok(())
}

fn resolution_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Resolution> {
    Ok(Resolution {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        seq: row.get(2)?,
        canonical_id: row.uuid(3)?,
        constituent_ids: row.json(4)?,
        status: ResolutionStatus::parse(&row.get::<_, String>(5)?),
        reason: row.get(6)?,
        created_by: row.get(7)?,
        created_at: row.timestamp(8)?,
        unresolved_by: row.get(9)?,
        unresolved_at: row.opt_timestamp(10)?,
        property_writes: row.json(11)?,
        source_writes: row.json(12)?,
    })
}

fn load_entity(connection: &Connection, entity_id: Uuid) -> rusqlite::Result<Option<Entity>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at
         FROM entities WHERE id = ?1",
    )?;
    let entity = statement
        .query_row(params![id(&entity_id)], |row| {
            Ok(Entity {
                id: row.uuid(0)?,
                investigation_id: row.uuid(1)?,
                seq: row.get(2)?,
                kind: EntityKind::parse(&row.get::<_, String>(3)?),
                value: row.get(4)?,
                label: row.get(5)?,
                notes: row.get(6)?,
                provenance: row.provenance(7)?,
                fields: row.json(8)?,
                source_ids: Vec::new(),
                created_at: row.timestamp(9)?,
                updated_at: row.timestamp(10)?,
            })
        })
        .optional()?;
    let Some(mut entity) = entity else {
        return Ok(None);
    };
    let mut sources = connection
        .prepare("SELECT source_id FROM entity_sources WHERE entity_id = ?1 ORDER BY source_id")?;
    entity.source_ids = sources
        .query_map(params![id(&entity_id)], |row| row.uuid(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(entity))
}

fn entity_merge_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntityMergeRecord> {
    Ok(EntityMergeRecord {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        kept_entity_id: row.uuid(2)?,
        absorbed_entity_id: row.uuid(3)?,
        absorbed_entity: row.json(4)?,
        repointed_state: row.json(5)?,
        reason: row.get(6)?,
        merged_by: row.get(7)?,
        merged_at: row.timestamp(8)?,
        unmerged_at: row.opt_timestamp(9)?,
        unmerged_by: row.get(10)?,
        unmerge_reason: row.get(11)?,
    })
}

pub(crate) fn list_entity_merges(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<EntityMergeRecord>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, kept_entity_id, absorbed_entity_id, absorbed_entity_json,
                repointed_state_json, reason, merged_by, merged_at, unmerged_at, unmerged_by,
                unmerge_reason
         FROM entity_merges
         WHERE investigation_id = ?1
         ORDER BY merged_at DESC, id DESC",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], entity_merge_from_row)?;
    rows.collect()
}

fn load_entity_merge(
    connection: &Connection,
    merge_id: Uuid,
) -> rusqlite::Result<Option<EntityMergeRecord>> {
    connection
        .query_row(
            "SELECT id, investigation_id, kept_entity_id, absorbed_entity_id, absorbed_entity_json,
                    repointed_state_json, reason, merged_by, merged_at, unmerged_at, unmerged_by,
                    unmerge_reason
             FROM entity_merges WHERE id = ?1",
            params![id(&merge_id)],
            entity_merge_from_row,
        )
        .optional()
}

fn insert_entity_merge(
    connection: &Connection,
    record: &EntityMergeRecord,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO entity_merges (
            id, investigation_id, kept_entity_id, absorbed_entity_id, absorbed_entity_json,
            repointed_state_json, reason, merged_by, merged_at, unmerged_at, unmerged_by,
            unmerge_reason
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id(&record.id),
            id(&record.investigation_id),
            id(&record.kept_entity_id),
            id(&record.absorbed_entity_id),
            json(&record.absorbed_entity),
            json(&record.repointed_state),
            record.reason,
            record.merged_by,
            ts(&record.merged_at),
            opt_ts(&record.unmerged_at),
            record.unmerged_by,
            record.unmerge_reason,
        ],
    )?;
    Ok(())
}

fn find_downstream_absorbing_merge(
    connection: &Connection,
    investigation_id: Uuid,
    kept_entity_id: Uuid,
) -> rusqlite::Result<Option<EntityMergeRecord>> {
    connection
        .query_row(
            "SELECT id, investigation_id, kept_entity_id, absorbed_entity_id, absorbed_entity_json,
                    repointed_state_json, reason, merged_by, merged_at, unmerged_at, unmerged_by,
                    unmerge_reason
             FROM entity_merges
             WHERE investigation_id = ?1
               AND absorbed_entity_id = ?2
               AND unmerged_at IS NULL
             ORDER BY merged_at DESC, id DESC
             LIMIT 1",
            params![id(&investigation_id), id(&kept_entity_id)],
            entity_merge_from_row,
        )
        .optional()
}

fn restore_entity_from_snapshot(
    connection: &Connection,
    snapshot: &AbsorbedEntitySnapshot,
) -> rusqlite::Result<()> {
    if load_entity(connection, snapshot.id)?.is_some() {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO entities (
            id, investigation_id, seq, kind, value, label, notes, provenance, fields,
            created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id(&snapshot.id),
            id(&snapshot.investigation_id),
            snapshot.seq,
            snapshot.kind.as_str(),
            snapshot.canonical_value,
            snapshot.label,
            snapshot.notes,
            snapshot.provenance.as_str(),
            json(&snapshot.fields),
            ts(&snapshot.created_at),
            ts(&snapshot.updated_at),
        ],
    )?;
    for source_id in &snapshot.source_ids {
        link_entity_source(connection, snapshot.id, *source_id)?;
    }
    Ok(())
}

fn aliases_for_absorb(kept: &Entity, absorbed: &Entity) -> Vec<String> {
    if absorbed.value == kept.value {
        Vec::new()
    } else {
        vec![absorbed.value.clone()]
    }
}

fn attribute_property_writes(absorbed: &Entity, writes: &[PropertyWrite]) -> Vec<PropertyWrite> {
    writes
        .iter()
        .filter(|write| match write.key.as_str() {
            LABEL_WRITE_KEY => absorbed.label == write.new_value,
            NOTES_WRITE_KEY => absorbed.notes == write.new_value,
            key => absorbed.fields.get(key) == Some(write.new_value.as_str()),
        })
        .cloned()
        .collect()
}

fn attribute_source_writes(absorbed: &Entity, writes: &[Uuid]) -> Vec<Uuid> {
    writes
        .iter()
        .copied()
        .filter(|source_id| absorbed.source_ids.contains(source_id))
        .collect()
}

fn mark_entity_merges_unmerged_for_resolution(
    connection: &Connection,
    investigation_id: Uuid,
    resolution_id: Uuid,
    actor: &str,
    timestamp: crate::model::Timestamp,
    reason: &str,
) -> rusqlite::Result<Vec<Uuid>> {
    let merges = list_entity_merges(connection, investigation_id)?;
    let mut marked = Vec::new();
    for merge in merges {
        if !merge.is_active() || merge.repointed_state.resolution_id != resolution_id {
            continue;
        }
        connection.execute(
            "UPDATE entity_merges
             SET unmerged_at = ?2, unmerged_by = ?3, unmerge_reason = ?4
             WHERE id = ?1 AND unmerged_at IS NULL",
            params![id(&merge.id), ts(&timestamp), actor, reason],
        )?;
        marked.push(merge.id);
    }
    Ok(marked)
}

fn apply_property_writes(
    connection: &Connection,
    entity_id: Uuid,
    writes: &[PropertyWrite],
) -> rusqlite::Result<()> {
    if writes.is_empty() {
        return Ok(());
    }
    let mut entity =
        load_entity(connection, entity_id)?.ok_or_else(|| rusqlite::Error::QueryReturnedNoRows)?;
    for write in writes {
        match write.key.as_str() {
            LABEL_WRITE_KEY => entity.label = write.new_value.clone(),
            NOTES_WRITE_KEY => entity.notes = write.new_value.clone(),
            key => entity.fields.set(key, write.new_value.clone()),
        }
    }
    connection.execute(
        "UPDATE entities SET label = ?2, notes = ?3, fields = ?4, updated_at = ?5 WHERE id = ?1",
        params![
            id(&entity_id),
            entity.label,
            entity.notes,
            json(&entity.fields),
            ts(&now()),
        ],
    )?;
    Ok(())
}

fn revert_property_writes(
    connection: &Connection,
    entity_id: Uuid,
    writes: &[PropertyWrite],
    remaining: &[Entity],
) -> rusqlite::Result<()> {
    if writes.is_empty() {
        return Ok(());
    }
    let mut entity =
        load_entity(connection, entity_id)?.ok_or_else(|| rusqlite::Error::QueryReturnedNoRows)?;
    for write in writes.iter().rev() {
        if !cell_matches_write(&entity, write) {
            continue;
        }
        if remaining_holds_property(remaining, write) {
            continue;
        }
        match write.key.as_str() {
            LABEL_WRITE_KEY => {
                entity.label = write.previous.clone().unwrap_or_default();
            }
            NOTES_WRITE_KEY => {
                entity.notes = write.previous.clone().unwrap_or_default();
            }
            key => match &write.previous {
                Some(previous) => entity.fields.set(key, previous.clone()),
                None => {
                    entity.fields.remove(key);
                }
            },
        }
    }
    connection.execute(
        "UPDATE entities SET label = ?2, notes = ?3, fields = ?4, updated_at = ?5 WHERE id = ?1",
        params![
            id(&entity_id),
            entity.label,
            entity.notes,
            json(&entity.fields),
            ts(&now()),
        ],
    )?;
    Ok(())
}

fn cell_matches_write(entity: &Entity, write: &PropertyWrite) -> bool {
    match write.key.as_str() {
        LABEL_WRITE_KEY => entity.label == write.new_value,
        NOTES_WRITE_KEY => entity.notes == write.new_value,
        key => entity.fields.get(key) == Some(write.new_value.as_str()),
    }
}

fn remaining_holds_property(remaining: &[Entity], write: &PropertyWrite) -> bool {
    remaining.iter().any(|entity| match write.key.as_str() {
        LABEL_WRITE_KEY => entity.label == write.new_value,
        NOTES_WRITE_KEY => entity.notes == write.new_value,
        key => entity.fields.get(key) == Some(write.new_value.as_str()),
    })
}

fn remaining_holds_source(remaining: &[Entity], source_id: Uuid) -> bool {
    remaining
        .iter()
        .any(|entity| entity.source_ids.contains(&source_id))
}

fn remaining_constituents(
    connection: &Connection,
    resolution: &Resolution,
    all: &[Resolution],
) -> rusqlite::Result<Vec<Entity>> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for item in all {
        if !item.is_active()
            || item.id == resolution.id
            || item.canonical_id != resolution.canonical_id
        {
            continue;
        }
        for entity_id in item.others() {
            if seen.insert(entity_id) {
                ids.push(entity_id);
            }
        }
    }
    let mut loaded = Vec::new();
    for entity_id in ids {
        if let Some(entity) = load_entity(connection, entity_id)? {
            loaded.push(entity);
        }
    }
    Ok(loaded)
}

fn inherited_sibling_writes(
    resolution: &Resolution,
    all: &[Resolution],
) -> (Vec<PropertyWrite>, Vec<Uuid>) {
    let mut properties = resolution.property_writes.clone();
    let mut sources = resolution.source_writes.clone();
    for item in all {
        if item.id == resolution.id
            || item.is_active()
            || item.canonical_id != resolution.canonical_id
        {
            continue;
        }
        properties.extend(item.property_writes.iter().cloned());
        for source_id in &item.source_writes {
            if !sources.contains(source_id) {
                sources.push(*source_id);
            }
        }
    }
    (properties, sources)
}

fn revert_source_writes(
    connection: &Connection,
    resolution: &Resolution,
    source_writes: &[Uuid],
    remaining: &[Entity],
) -> rusqlite::Result<()> {
    for source_id in source_writes {
        if remaining_holds_source(remaining, *source_id) {
            continue;
        }
        let attached = connection
            .query_row(
                "SELECT 1 FROM entity_sources WHERE entity_id = ?1 AND source_id = ?2",
                params![id(&resolution.canonical_id), id(source_id)],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !attached {
            continue;
        }
        connection.execute(
            "DELETE FROM entity_sources WHERE entity_id = ?1 AND source_id = ?2",
            params![id(&resolution.canonical_id), id(source_id)],
        )?;
    }
    Ok(())
}

impl Store {
    /// Merges `entity_ids` into `canonical_id`. Constituents stay; writes are audited.
    ///
    /// Each absorbed constituent also gets an immutable [`EntityMergeRecord`] ledger row in the
    /// same transaction so a later pairwise unmerge can restore assertions and writes exactly.
    pub fn resolve_entities(
        &mut self,
        investigation_id: Uuid,
        entity_ids: &[Uuid],
        canonical_id: Uuid,
        reason: &str,
        actor: &str,
    ) -> Result<Resolution> {
        let mut unique = Vec::new();
        for id in entity_ids {
            if !unique.contains(id) {
                unique.push(*id);
            }
        }
        if !unique.contains(&canonical_id) {
            unique.insert(0, canonical_id);
        }
        if unique.len() < 2 {
            bail!("merge needs at least two distinct entities");
        }
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let mut loaded = Vec::new();
        for entity_id in &unique {
            let entity = load_entity(&transaction, *entity_id)?
                .ok_or_else(|| eyre!("unknown entity {entity_id}"))?;
            if entity.investigation_id != investigation_id {
                bail!("entity {} is not in this investigation", entity.short_ref());
            }
            loaded.push(entity);
        }
        let active = list_resolutions(&transaction, investigation_id)?;
        for entity in &loaded {
            if entity.id == canonical_id {
                continue;
            }
            let Some(existing) = active
                .iter()
                .find(|resolution| resolution.is_active() && resolution.contains(entity.id))
            else {
                continue;
            };
            if existing.canonical_id == entity.id || existing.canonical_id == canonical_id {
                continue;
            }
            bail!(
                "{} is already absorbed into {}; unresolve that bag first",
                entity.short_ref(),
                existing.short_ref()
            );
        }
        let canonical = loaded
            .iter()
            .find(|entity| entity.id == canonical_id)
            .cloned()
            .ok_or_else(|| eyre!("canonical entity is missing"))?;
        let others: Vec<&Entity> = loaded
            .iter()
            .filter(|entity| entity.id != canonical_id)
            .collect();
        let property_writes = plan_property_writes(&canonical, &others);
        let source_writes = plan_source_writes(&canonical, &others);
        let mut pairwise_ledger = Vec::new();
        for absorbed in &others {
            let assertion_ids =
                super::assertions::list_assertion_ids_for_entity(&transaction, absorbed.id)?;
            pairwise_ledger.push((
                AbsorbedEntitySnapshot::from_entity(absorbed),
                attribute_property_writes(absorbed, &property_writes),
                attribute_source_writes(absorbed, &source_writes),
                assertion_ids,
                aliases_for_absorb(&canonical, absorbed),
            ));
        }
        apply_property_writes(&transaction, canonical_id, &property_writes)?;
        for source_id in &source_writes {
            link_entity_source(&transaction, canonical_id, *source_id)?;
        }
        let constituent_ids: Vec<Uuid> = others.iter().map(|entity| entity.id).collect();
        super::assertions::reparent_assertions(&transaction, canonical_id, &constituent_ids)?;
        let seq = next_seq(&transaction, SeqTable::Resolutions, investigation_id)?;
        let resolution = new_resolution(
            investigation_id,
            seq,
            canonical_id,
            unique.clone(),
            reason,
            actor,
            property_writes,
            source_writes,
        );
        insert_resolution_record(&transaction, &resolution)?;
        let merged_at = resolution.created_at;
        for (snapshot, attributed_writes, attributed_sources, assertion_ids, aliases) in
            pairwise_ledger
        {
            let record = EntityMergeRecord {
                id: Uuid::new_v4(),
                investigation_id,
                kept_entity_id: canonical_id,
                absorbed_entity_id: snapshot.id,
                absorbed_entity: snapshot,
                repointed_state: RepointedMergeState {
                    resolution_id: resolution.id,
                    property_writes: attributed_writes,
                    source_writes: attributed_sources,
                    reparented_assertions: assertion_ids,
                    aliases_added: aliases,
                    repointed_relationships: Vec::new(),
                },
                reason: reason.trim().to_string(),
                merged_by: actor.trim().to_string(),
                merged_at,
                unmerged_at: None,
                unmerged_by: None,
                unmerge_reason: None,
            };
            insert_entity_merge(&transaction, &record)?;
        }
        let title = format!(
            "Resolved {} into {}",
            others
                .iter()
                .map(|entity| entity.short_ref().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            canonical.short_ref()
        );
        let description = format!(
            "actor={} constituents={} reason={}",
            actor,
            resolution
                .constituent_ids
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            reason.trim()
        );
        insert_timeline_event(
            &transaction,
            TimelineInsert {
                investigation_id,
                occurred_at: now(),
                kind: &TimelineKind::EntitiesResolved,
                title: &format!("{} ({})", title, resolution.short_ref()),
                description: &description,
                provenance: Provenance::Analyst,
                source_id: None,
                entity_id: Some(canonical_id),
                page_id: None,
            },
        )?;
        let mut details = crate::model::Fields::new();
        details.push("reason", reason);
        super::audit::append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            crate::model::AuditKind::EntitiesMerged,
            &title,
            details,
            unique.clone(),
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(resolution)
    }

    /// Restores constituent visibility and undoes property/source writes for one bag.
    pub fn unresolve_entities(&mut self, resolution_id: Uuid, actor: &str) -> Result<Resolution> {
        let investigation_id: Uuid = self
            .connection()
            .query_row(
                "SELECT investigation_id FROM resolutions WHERE id = ?1",
                params![id(&resolution_id)],
                |row| row.uuid(0),
            )
            .optional()?
            .ok_or_else(|| eyre!("resolution {resolution_id} does not exist"))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let mut resolution = transaction
            .query_row(
                "SELECT id, investigation_id, seq, canonical_id, constituent_ids, status, reason,
                        created_by, created_at, unresolved_by, unresolved_at, property_writes, source_writes
                 FROM resolutions WHERE id = ?1",
                params![id(&resolution_id)],
                resolution_from_row,
            )
            .optional()?
            .ok_or_else(|| eyre!("resolution {resolution_id} does not exist"))?;
        if !resolution.is_active() {
            bail!(
                "resolution {} is already unresolved",
                resolution.short_ref()
            );
        }
        let ledger = list_entity_merges(&transaction, resolution.investigation_id)?;
        for merge in ledger.iter().filter(|merge| {
            merge.is_active() && merge.repointed_state.resolution_id == resolution_id
        }) {
            super::assertions::restore_assertions_to_entity(
                &transaction,
                merge.absorbed_entity_id,
                &merge.repointed_state.reparented_assertions,
            )?;
        }
        let all = list_resolutions(&transaction, resolution.investigation_id)?;
        let remaining = remaining_constituents(&transaction, &resolution, &all)?;
        let (property_writes, source_writes) = inherited_sibling_writes(&resolution, &all);
        revert_property_writes(
            &transaction,
            resolution.canonical_id,
            &property_writes,
            &remaining,
        )?;
        revert_source_writes(&transaction, &resolution, &source_writes, &remaining)?;
        let timestamp = now();
        mark_entity_merges_unmerged_for_resolution(
            &transaction,
            resolution.investigation_id,
            resolution_id,
            actor,
            timestamp,
            "unresolve bag",
        )?;
        transaction.execute(
            "UPDATE resolutions SET status = ?2, unresolved_by = ?3, unresolved_at = ?4 WHERE id = ?1",
            params![
                id(&resolution_id),
                ResolutionStatus::Unresolved.as_str(),
                actor,
                ts(&timestamp),
            ],
        )?;
        resolution.status = ResolutionStatus::Unresolved;
        resolution.unresolved_by = Some(actor.to_string());
        resolution.unresolved_at = Some(timestamp);
        let title = format!(
            "Unresolved {} from {}",
            resolution.short_ref(),
            resolution
                .others()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let description = format!(
            "actor={} constituents={}",
            actor,
            resolution
                .constituent_ids
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        insert_timeline_event(
            &transaction,
            TimelineInsert {
                investigation_id: resolution.investigation_id,
                occurred_at: timestamp,
                kind: &TimelineKind::EntitiesUnresolved,
                title: &format!("{title} ({})", resolution.id.simple()),
                description: &description,
                provenance: Provenance::Analyst,
                source_id: None,
                entity_id: Some(resolution.canonical_id),
                page_id: None,
            },
        )?;
        super::audit::append_audit_on(
            &transaction,
            resolution.investigation_id,
            &identity,
            crate::model::AuditKind::EntitiesUnresolved,
            &title,
            crate::model::Fields::new(),
            resolution.constituent_ids.clone(),
        )?;
        touch_investigation(&transaction, resolution.investigation_id)?;
        transaction.commit()?;
        Ok(resolution)
    }

    /// Lists immutable merge ledger rows newest-first for an investigation.
    pub fn list_entity_merges(&self, investigation_id: Uuid) -> Result<Vec<EntityMergeRecord>> {
        Ok(list_entity_merges(self.connection(), investigation_id)?)
    }

    /// Transactionally reverses one pairwise merge ledger row without deleting history.
    pub fn unmerge_entity_merge(
        &mut self,
        investigation_id: Uuid,
        merge_id: Uuid,
        actor: &str,
        reason: Option<&str>,
    ) -> Result<UnmergeResult> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let mut merge = load_entity_merge(&transaction, merge_id)?
            .ok_or_else(|| eyre!("merge {merge_id} does not exist"))?;
        if merge.investigation_id != investigation_id {
            bail!("merge {merge_id} belongs to a different investigation");
        }
        if !merge.is_active() {
            bail!("merge {merge_id} is already unmerged");
        }
        if load_entity(&transaction, merge.kept_entity_id)?.is_none() {
            bail!(
                "kept entity {} no longer exists; cannot unmerge {}",
                merge.kept_entity_id,
                merge.id
            );
        }
        if let Some(downstream) =
            find_downstream_absorbing_merge(&transaction, investigation_id, merge.kept_entity_id)?
        {
            bail!(
                "kept entity {} was subsequently absorbed by merge {}; unmerge that merge first (LIFO)",
                merge.kept_entity_id,
                downstream.id
            );
        }
        restore_entity_from_snapshot(&transaction, &merge.absorbed_entity)?;
        super::assertions::restore_assertions_to_entity(
            &transaction,
            merge.absorbed_entity_id,
            &merge.repointed_state.reparented_assertions,
        )?;
        let all_merges = list_entity_merges(&transaction, investigation_id)?;
        let remaining_entities: Vec<Entity> = all_merges
            .iter()
            .filter(|item| {
                item.is_active()
                    && item.id != merge.id
                    && item.kept_entity_id == merge.kept_entity_id
            })
            .filter_map(|item| {
                load_entity(&transaction, item.absorbed_entity_id)
                    .ok()
                    .flatten()
            })
            .collect();
        revert_property_writes(
            &transaction,
            merge.kept_entity_id,
            &merge.repointed_state.property_writes,
            &remaining_entities,
        )?;
        let mut resolution = transaction
            .query_row(
                "SELECT id, investigation_id, seq, canonical_id, constituent_ids, status, reason,
                        created_by, created_at, unresolved_by, unresolved_at, property_writes, source_writes
                 FROM resolutions WHERE id = ?1",
                params![id(&merge.repointed_state.resolution_id)],
                resolution_from_row,
            )
            .optional()?;
        if let Some(ref mut bag) = resolution {
            revert_source_writes(
                &transaction,
                bag,
                &merge.repointed_state.source_writes,
                &remaining_entities,
            )?;
            let mut members: Vec<Uuid> = bag
                .constituent_ids
                .iter()
                .copied()
                .filter(|entity_id| *entity_id != merge.absorbed_entity_id)
                .collect();
            if !members.contains(&bag.canonical_id) {
                members.insert(0, bag.canonical_id);
            }
            bag.constituent_ids = members;
            let timestamp = now();
            let unmerge_reason = reason
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("safe unmerge");
            if bag.others().next().is_none() {
                transaction.execute(
                    "UPDATE resolutions SET status = ?2, unresolved_by = ?3, unresolved_at = ?4,
                            constituent_ids = ?5
                     WHERE id = ?1",
                    params![
                        id(&bag.id),
                        ResolutionStatus::Unresolved.as_str(),
                        actor,
                        ts(&timestamp),
                        json(&bag.constituent_ids),
                    ],
                )?;
                bag.status = ResolutionStatus::Unresolved;
                bag.unresolved_by = Some(actor.to_string());
                bag.unresolved_at = Some(timestamp);
            } else {
                transaction.execute(
                    "UPDATE resolutions SET constituent_ids = ?2 WHERE id = ?1",
                    params![id(&bag.id), json(&bag.constituent_ids)],
                )?;
            }
            let _ = unmerge_reason;
        } else {
            let placeholder = Resolution {
                id: merge.repointed_state.resolution_id,
                investigation_id,
                seq: 0,
                canonical_id: merge.kept_entity_id,
                constituent_ids: vec![merge.kept_entity_id],
                status: ResolutionStatus::Unresolved,
                reason: String::new(),
                created_by: String::new(),
                created_at: merge.merged_at,
                unresolved_by: None,
                unresolved_at: None,
                property_writes: Vec::new(),
                source_writes: Vec::new(),
            };
            revert_source_writes(
                &transaction,
                &placeholder,
                &merge.repointed_state.source_writes,
                &remaining_entities,
            )?;
        }
        let timestamp = now();
        let unmerge_reason = reason
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        transaction.execute(
            "UPDATE entity_merges
             SET unmerged_at = ?2, unmerged_by = ?3, unmerge_reason = ?4
             WHERE id = ?1",
            params![
                id(&merge.id),
                ts(&timestamp),
                actor,
                unmerge_reason.as_deref(),
            ],
        )?;
        merge.unmerged_at = Some(timestamp);
        merge.unmerged_by = Some(actor.to_string());
        merge.unmerge_reason = unmerge_reason;
        let title = format!(
            "Unmerged {} from {}",
            merge.absorbed_entity_id, merge.kept_entity_id
        );
        let mut details = crate::model::Fields::new();
        details.push("merge_id", merge.id.to_string());
        if let Some(text) = &merge.unmerge_reason {
            details.push("reason", text);
        }
        super::audit::append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            crate::model::AuditKind::EntityUnmerged,
            &title,
            details,
            vec![merge.id, merge.kept_entity_id, merge.absorbed_entity_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        let restored_entity = merge.absorbed_entity.clone();
        transaction.commit()?;
        Ok(UnmergeResult {
            merge,
            restored_entity,
        })
    }

    pub fn list_resolutions(&self, investigation_id: Uuid) -> Result<Vec<Resolution>> {
        Ok(list_resolutions(self.connection(), investigation_id)?)
    }

    /// Records that two entities are not the same identity. Idempotent for either argument order.
    pub fn reject_resolution_pair(
        &mut self,
        investigation_id: Uuid,
        entity_left: Uuid,
        entity_right: Uuid,
        reason: Option<&str>,
    ) -> Result<ResolutionRejection> {
        let pair =
            EntityPair::try_new(entity_left, entity_right).map_err(|error| eyre!("{error}"))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity().clone();
        let transaction = self.connection_mut().transaction()?;
        let left = load_entity(&transaction, pair.entity_a)?
            .ok_or_else(|| eyre!("unknown entity {}", pair.entity_a))?;
        let right = load_entity(&transaction, pair.entity_b)?
            .ok_or_else(|| eyre!("unknown entity {}", pair.entity_b))?;
        if left.investigation_id != investigation_id || right.investigation_id != investigation_id {
            bail!("both entities must belong to this investigation");
        }
        let reason_text = reason.map(str::trim).filter(|value| !value.is_empty());
        let existing = transaction
            .query_row(
                "SELECT investigation_id, entity_a, entity_b, reason, created_at
                 FROM resolution_rejections
                 WHERE investigation_id = ?1 AND entity_a = ?2 AND entity_b = ?3",
                params![
                    id(&investigation_id),
                    id(&pair.entity_a),
                    id(&pair.entity_b)
                ],
                rejection_from_row,
            )
            .optional()?;
        if let Some(mut existing) = existing {
            if reason_text.is_some() && existing.reason.as_deref() != reason_text {
                transaction.execute(
                    "UPDATE resolution_rejections SET reason = ?4
                     WHERE investigation_id = ?1 AND entity_a = ?2 AND entity_b = ?3",
                    params![
                        id(&investigation_id),
                        id(&pair.entity_a),
                        id(&pair.entity_b),
                        reason_text,
                    ],
                )?;
                existing.reason = reason_text.map(str::to_string);
            }
            transaction.commit()?;
            return Ok(existing);
        }
        let timestamp = now();
        let rejection = ResolutionRejection {
            investigation_id,
            entity_a: pair.entity_a,
            entity_b: pair.entity_b,
            reason: reason_text.map(str::to_string),
            created_at: timestamp,
        };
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
        let title = format!(
            "Rejected merge of {} and {}",
            left.short_ref(),
            right.short_ref()
        );
        let mut details = crate::model::Fields::new();
        if let Some(reason) = &rejection.reason {
            details.push("reason", reason);
        }
        super::audit::append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            crate::model::AuditKind::ResolutionRejected,
            &title,
            details,
            vec![pair.entity_a, pair.entity_b],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(rejection)
    }

    pub fn list_resolution_rejections(
        &self,
        investigation_id: Uuid,
    ) -> Result<Vec<ResolutionRejection>> {
        Ok(list_resolution_rejections(
            self.connection(),
            investigation_id,
        )?)
    }

    /// SQLite foreign-key violations. Empty means no orphaned FKs.
    pub fn foreign_key_violations(&self) -> Result<Vec<String>> {
        let mut statement = self.connection().prepare("PRAGMA foreign_key_check")?;
        let rows = statement.query_map([], |row| {
            let table: String = row.get(0)?;
            let rowid: i64 = row.get(1)?;
            let parent: String = row.get(2)?;
            Ok(format!("{table} row {rowid} -> {parent}"))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
