//! Append-only audit log. Rows are never updated; hashes chain per investigation.

use color_eyre::eyre::Result;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::rows::{RowExt, id, json, ts};
use super::{SeqTable, Store, next_seq, touch_investigation};
use crate::model::{
    AuditEntry, AuditKind, AuditVerifyReport, Fields, Identity, verify_audit_chain,
};

const COLUMNS: &str = "id, investigation_id, seq, kind, actor, machine, occurred_at, summary, details, target_ids, prev_hash, hash";

pub(crate) fn insert_audit_record(
    connection: &Connection,
    entry: &AuditEntry,
) -> rusqlite::Result<()> {
    connection.execute(
        &format!(
            "INSERT INTO audit_log ({COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ),
        params![
            id(&entry.id),
            id(&entry.investigation_id),
            entry.seq,
            entry.kind.as_str(),
            entry.actor,
            entry.machine,
            ts(&entry.occurred_at),
            entry.summary,
            json(&entry.details),
            json(&entry.target_ids),
            entry.prev_hash,
            entry.hash,
        ],
    )?;
    Ok(())
}

fn chain_head_hash(connection: &Connection, investigation_id: Uuid) -> rusqlite::Result<String> {
    let head: Option<String> = connection
        .query_row(
            "SELECT hash FROM audit_log
             WHERE investigation_id = ?1
             ORDER BY seq DESC, rowid DESC
             LIMIT 1",
            params![id(&investigation_id)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(head.unwrap_or_default())
}

pub(crate) fn append_audit_on(
    connection: &Connection,
    investigation_id: Uuid,
    identity: &Identity,
    kind: AuditKind,
    summary: &str,
    details: Fields,
    target_ids: Vec<Uuid>,
) -> rusqlite::Result<AuditEntry> {
    let seq = next_seq(connection, SeqTable::Audit, investigation_id)?;
    let mut entry = AuditEntry::new(
        investigation_id,
        seq,
        identity,
        kind,
        summary,
        details,
        target_ids,
    );
    let prev = chain_head_hash(connection, investigation_id)?;
    entry.seal_with_prev(&prev);
    insert_audit_record(connection, &entry)?;
    touch_investigation(connection, investigation_id)?;
    Ok(entry)
}

/// Seals an existing entry (import path) against the current chain head, then inserts it.
pub(crate) fn insert_sealed_audit_record(
    connection: &Connection,
    entry: &AuditEntry,
) -> rusqlite::Result<()> {
    let mut sealed = entry.clone();
    let prev = chain_head_hash(connection, sealed.investigation_id)?;
    sealed.seal_with_prev(&prev);
    insert_audit_record(connection, &sealed)
}

pub(crate) fn list_audit(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<AuditEntry>> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM audit_log WHERE investigation_id = ?1 ORDER BY seq, rowid"
    ))?;
    let rows = statement.query_map(params![id(&investigation_id)], audit_from_row)?;
    rows.collect()
}

fn audit_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditEntry> {
    let kind_key: String = row.get(3)?;
    let kind = AuditKind::parse(&kind_key).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error)),
        )
    })?;
    Ok(AuditEntry {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        seq: row.get(2)?,
        kind,
        actor: row.get(4)?,
        machine: row.get(5)?,
        occurred_at: row.timestamp(6)?,
        summary: row.get(7)?,
        details: row.json(8)?,
        target_ids: row.json(9)?,
        prev_hash: row.get(10)?,
        hash: row.get(11)?,
    })
}

impl Store {
    /// Appends one audit row. There is no update API.
    pub fn append_audit(
        &mut self,
        investigation_id: Uuid,
        kind: AuditKind,
        summary: &str,
        details: Fields,
        target_ids: Vec<Uuid>,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            kind,
            summary,
            details,
            target_ids,
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    pub fn list_audit(&self, investigation_id: Uuid) -> Result<Vec<AuditEntry>> {
        Ok(list_audit(self.connection(), investigation_id)?)
    }

    /// Verifies the SHA-256 hash chain for one investigation.
    pub fn verify_audit(&self, investigation_id: Uuid) -> Result<AuditVerifyReport> {
        let entries = list_audit(self.connection(), investigation_id)?;
        Ok(verify_audit_chain(&entries))
    }

    /// Verifies every investigation's audit chain. Empty stores report valid.
    pub fn verify_all_audit_chains(&self) -> Result<Vec<(Uuid, String, AuditVerifyReport)>> {
        let investigations = self.list_investigations()?;
        let mut reports = Vec::with_capacity(investigations.len());
        for summary in investigations {
            let report = self.verify_audit(summary.investigation.id)?;
            reports.push((summary.investigation.id, summary.investigation.name, report));
        }
        Ok(reports)
    }

    /// Chain head hash and entry count for export / report metadata.
    pub fn audit_chain_meta(&self, investigation_id: Uuid) -> Result<(String, usize)> {
        let entries = list_audit(self.connection(), investigation_id)?;
        let head = entries
            .last()
            .map(|entry| entry.hash.clone())
            .unwrap_or_default();
        Ok((head, entries.len()))
    }

    /// Records an export. Readers may export without writing an audit row.
    pub fn record_export(&mut self, investigation_id: Uuid, destination: &str) -> Result<()> {
        let mut details = Fields::new();
        details.push("destination", destination);
        self.record_export_with_details(investigation_id, details)
    }

    /// Records an export with caller-supplied detail fields (e.g. marking ceiling).
    pub fn record_export_with_details(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<()> {
        if !self.role_for(investigation_id)?.can_write() {
            return Ok(());
        }
        let identity = self.identity.clone();
        let destination = details
            .get("destination")
            .unwrap_or("unknown destination")
            .to_string();
        let transaction = self.connection_mut().transaction()?;
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::Export,
            &format!("Exported investigation to {destination}"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Records a cryptographic release attestation anchored to the case audit chain.
    ///
    /// Details must not include private key material. Typical keys: `manifest_sha256`,
    /// `key_fingerprint`, `signer_label`, `file_count`, and optional `max_marking`.
    pub fn record_release_signed(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let fingerprint = details
            .get("key_fingerprint")
            .unwrap_or("unknown key")
            .to_string();
        let file_count = details.get("file_count").unwrap_or("0").to_string();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::ReleaseSigned,
            &format!("Signed release attestation ({file_count} files, {fingerprint})"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    /// Records a Custody & Release Studio marking-ceiling export.
    ///
    /// Details must not include private key material. Typical keys: `ceiling`, `format`,
    /// `payload_sha256`, `byte_length`, `filename`, and optional `reason`.
    pub fn record_custody_release_export(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let format = details.get("format").unwrap_or("unknown").to_string();
        let ceiling = details.get("ceiling").unwrap_or("unmarked").to_string();
        let digest = details
            .get("payload_sha256")
            .unwrap_or("unknown digest")
            .to_string();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::CustodyReleaseExport,
            &format!("Custody release export ({format} @ {ceiling}, sha256={digest})"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    /// Records an Executive Intelligence Briefing dossier export.
    ///
    /// Typical keys: `format`, `payload_sha256`, `byte_length`, `filename`, `reason`,
    /// and optional `ceiling` / `title`.
    pub fn record_dossier_export(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let format = details.get("format").unwrap_or("unknown").to_string();
        let digest = details
            .get("payload_sha256")
            .unwrap_or("unknown digest")
            .to_string();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::DossierExport,
            &format!("Dossier export ({format}, sha256={digest})"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    /// Records an Investigator Notebook export.
    ///
    /// Typical keys: `format`, `effective_marking`, `section_count`, `resolved_count`,
    /// `redacted_count`, `unresolved_count`, `payload_sha256`, `filename`. Never store
    /// raw notebook body text.
    pub fn record_notebook_export(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let format = details.get("format").unwrap_or("unknown").to_string();
        let digest = details
            .get("payload_sha256")
            .unwrap_or("unknown digest")
            .to_string();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::NotebookExport,
            &format!("Notebook export ({format}, sha256={digest})"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    /// Records an investigation blueprint apply. Details carry actor, reason, and counts.
    pub fn record_blueprint_apply(
        &mut self,
        investigation_id: Uuid,
        details: Fields,
    ) -> Result<AuditEntry> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let blueprint_id = details.get("blueprint_id").unwrap_or("unknown").to_string();
        let created = details.get("created_count").unwrap_or("0").to_string();
        let skipped = details.get("skipped_count").unwrap_or("0").to_string();
        let transaction = self.connection_mut().transaction()?;
        let entry = append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::BlueprintApply,
            &format!("Applied blueprint {blueprint_id} (created {created}, skipped {skipped})"),
            details,
            Vec::new(),
        )?;
        transaction.commit()?;
        Ok(entry)
    }
}
