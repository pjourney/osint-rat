//! Competing hypotheses and ACH evidence links.

use color_eyre::eyre::{Result, bail, eyre};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use super::audit::append_audit_on;
use super::rows::{RowExt, id, ts};
use super::{SeqTable, next_seq, touch_investigation};
use crate::model::{
    AuditKind, EvidenceKind, EvidenceStance, EvidenceWeight, Fields, Hypothesis,
    HypothesisEvidence, HypothesisStatus, Marking, Provenance, now,
};

pub(crate) fn insert_hypothesis_record(
    connection: &Connection,
    hypothesis: &Hypothesis,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT OR IGNORE INTO hypotheses (
            id, investigation_id, seq, title, statement, status, marking, provenance,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id(&hypothesis.id),
            id(&hypothesis.investigation_id),
            hypothesis.seq,
            hypothesis.title,
            hypothesis.statement,
            hypothesis.status.as_str(),
            hypothesis.marking.as_str(),
            hypothesis.provenance.as_str(),
            ts(&hypothesis.created_at),
            ts(&hypothesis.updated_at),
        ],
    )
}

pub(crate) fn insert_hypothesis_evidence_record(
    connection: &Connection,
    link: &HypothesisEvidence,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT OR IGNORE INTO hypothesis_evidence (
            id, investigation_id, hypothesis_id, evidence_kind, evidence_id, stance, weight,
            rationale, provenance, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id(&link.id),
            id(&link.investigation_id),
            id(&link.hypothesis_id),
            link.evidence_kind.as_str(),
            id(&link.evidence_id),
            link.stance.as_str(),
            link.weight.as_str(),
            link.rationale,
            link.provenance.as_str(),
            ts(&link.created_at),
        ],
    )
}

pub(crate) fn list_hypotheses(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<Hypothesis>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, seq, title, statement, status, marking, provenance,
                created_at, updated_at
         FROM hypotheses WHERE investigation_id = ?1 ORDER BY seq",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_hypothesis)?;
    rows.collect()
}

pub(crate) fn list_hypothesis_evidence(
    connection: &Connection,
    investigation_id: Uuid,
) -> rusqlite::Result<Vec<HypothesisEvidence>> {
    let mut statement = connection.prepare(
        "SELECT id, investigation_id, hypothesis_id, evidence_kind, evidence_id, stance, weight,
                rationale, provenance, created_at
         FROM hypothesis_evidence WHERE investigation_id = ?1
         ORDER BY hypothesis_id, evidence_kind, evidence_id",
    )?;
    let rows = statement.query_map(params![id(&investigation_id)], map_hypothesis_evidence)?;
    rows.collect()
}

fn map_hypothesis(row: &rusqlite::Row<'_>) -> rusqlite::Result<Hypothesis> {
    let status_raw: String = row.get(5)?;
    let status = HypothesisStatus::require(&status_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error.to_string())),
        )
    })?;
    let marking_raw: String = row.get(6)?;
    let marking = Marking::parse(&marking_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error.to_string())),
        )
    })?;
    Ok(Hypothesis {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        seq: row.get(2)?,
        title: row.get(3)?,
        statement: row.get(4)?,
        status,
        marking,
        provenance: row.provenance(7)?,
        created_at: row.timestamp(8)?,
        updated_at: row.timestamp(9)?,
    })
}

fn map_hypothesis_evidence(row: &rusqlite::Row<'_>) -> rusqlite::Result<HypothesisEvidence> {
    let kind_raw: String = row.get(3)?;
    let kind = EvidenceKind::require(&kind_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error.to_string())),
        )
    })?;
    let stance_raw: String = row.get(5)?;
    let stance = EvidenceStance::require(&stance_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error.to_string())),
        )
    })?;
    let weight_raw: String = row.get(6)?;
    let weight = EvidenceWeight::require(&weight_raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(error.to_string())),
        )
    })?;
    Ok(HypothesisEvidence {
        id: row.uuid(0)?,
        investigation_id: row.uuid(1)?,
        hypothesis_id: row.uuid(2)?,
        evidence_kind: kind,
        evidence_id: row.uuid(4)?,
        stance,
        weight,
        rationale: row.get(7)?,
        provenance: row.provenance(8)?,
        created_at: row.timestamp(9)?,
    })
}

fn evidence_belongs_to_investigation(
    connection: &Connection,
    investigation_id: Uuid,
    kind: EvidenceKind,
    evidence_id: Uuid,
) -> rusqlite::Result<bool> {
    let sql = match kind {
        EvidenceKind::Source => {
            "SELECT 1 FROM sources WHERE id = ?1 AND investigation_id = ?2 LIMIT 1"
        }
        EvidenceKind::Finding => {
            "SELECT 1 FROM findings WHERE id = ?1 AND investigation_id = ?2 LIMIT 1"
        }
        EvidenceKind::Entity => {
            "SELECT 1 FROM entities WHERE id = ?1 AND investigation_id = ?2 LIMIT 1"
        }
        EvidenceKind::Event => {
            "SELECT 1 FROM events WHERE id = ?1 AND investigation_id = ?2 LIMIT 1"
        }
        EvidenceKind::Note => "SELECT 1 FROM notes WHERE id = ?1 AND investigation_id = ?2 LIMIT 1",
    };
    let found: Option<i64> = connection
        .query_row(
            sql,
            params![id(&evidence_id), id(&investigation_id)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn hypothesis_by_id(
    connection: &Connection,
    hypothesis_id: Uuid,
) -> rusqlite::Result<Option<Hypothesis>> {
    connection
        .query_row(
            "SELECT id, investigation_id, seq, title, statement, status, marking, provenance,
                    created_at, updated_at
             FROM hypotheses WHERE id = ?1",
            params![id(&hypothesis_id)],
            map_hypothesis,
        )
        .optional()
}

impl Store {
    pub fn list_hypotheses(&self, investigation_id: Uuid) -> Result<Vec<Hypothesis>> {
        Ok(list_hypotheses(self.connection(), investigation_id)?)
    }

    pub fn list_hypothesis_evidence(
        &self,
        investigation_id: Uuid,
    ) -> Result<Vec<HypothesisEvidence>> {
        Ok(list_hypothesis_evidence(
            self.connection(),
            investigation_id,
        )?)
    }

    pub fn add_hypothesis(
        &mut self,
        investigation_id: Uuid,
        title: &str,
        statement: &str,
        marking: Marking,
        provenance: Provenance,
    ) -> Result<Hypothesis> {
        let title = title.trim();
        if title.is_empty() {
            bail!("a hypothesis needs a title");
        }
        Provenance::require(provenance.as_str()).map_err(|error| eyre!(error.to_string()))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let stamp = now();
        let hypothesis = Hypothesis {
            id: Uuid::new_v4(),
            investigation_id,
            seq: next_seq(&transaction, SeqTable::Hypotheses, investigation_id)?,
            title: title.to_string(),
            statement: statement.to_string(),
            status: HypothesisStatus::Open,
            marking,
            provenance,
            created_at: stamp,
            updated_at: stamp,
        };
        insert_hypothesis_record(&transaction, &hypothesis)?;
        let mut details = Fields::new();
        details.push("status", hypothesis.status.as_str());
        details.push("provenance", hypothesis.provenance.as_str());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::HypothesisCreated,
            &format!("Created hypothesis {}", hypothesis.short_ref()),
            details,
            vec![hypothesis.id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(hypothesis)
    }

    pub fn set_hypothesis_status(
        &mut self,
        investigation_id: Uuid,
        hypothesis_id: Uuid,
        status: HypothesisStatus,
    ) -> Result<Hypothesis> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let existing = hypothesis_by_id(&transaction, hypothesis_id)?
            .ok_or_else(|| eyre!("hypothesis {hypothesis_id} does not exist"))?;
        if existing.investigation_id != investigation_id {
            bail!("hypothesis does not belong to this investigation");
        }
        let stamp = now();
        transaction.execute(
            "UPDATE hypotheses SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), ts(&stamp), id(&hypothesis_id)],
        )?;
        let mut details = Fields::new();
        details.push("from", existing.status.as_str());
        details.push("to", status.as_str());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::HypothesisStatusChanged,
            &format!(
                "Hypothesis {} status {} → {}",
                existing.short_ref(),
                existing.status.as_str(),
                status.as_str()
            ),
            details,
            vec![hypothesis_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        let mut updated = existing;
        updated.status = status;
        updated.updated_at = stamp;
        Ok(updated)
    }

    pub fn link_hypothesis_evidence(
        &mut self,
        investigation_id: Uuid,
        input: LinkHypothesisEvidence,
    ) -> Result<HypothesisEvidence> {
        Provenance::require(input.provenance.as_str()).map_err(|error| eyre!(error.to_string()))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let hypothesis = hypothesis_by_id(&transaction, input.hypothesis_id)?
            .ok_or_else(|| eyre!("hypothesis {} does not exist", input.hypothesis_id))?;
        if hypothesis.investigation_id != investigation_id {
            bail!("hypothesis does not belong to this investigation");
        }
        if !evidence_belongs_to_investigation(
            &transaction,
            investigation_id,
            input.evidence_kind,
            input.evidence_id,
        )? {
            bail!(
                "evidence {} {} does not belong to this investigation",
                input.evidence_kind.as_str(),
                input.evidence_id
            );
        }
        let link = HypothesisEvidence {
            id: Uuid::new_v4(),
            investigation_id,
            hypothesis_id: input.hypothesis_id,
            evidence_kind: input.evidence_kind,
            evidence_id: input.evidence_id,
            stance: input.stance,
            weight: input.weight,
            rationale: input.rationale,
            provenance: input.provenance,
            created_at: now(),
        };
        let inserted = insert_hypothesis_evidence_record(&transaction, &link)?;
        if inserted == 0 {
            bail!(
                "evidence already linked to hypothesis {}",
                hypothesis.short_ref()
            );
        }
        let mut details = Fields::new();
        details.push("evidence_kind", input.evidence_kind.as_str());
        details.push("stance", input.stance.as_str());
        details.push("weight", input.weight.as_str());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::HypothesisEvidenceLinked,
            &format!(
                "Linked {} {} to hypothesis {} ({})",
                input.evidence_kind.as_str(),
                input.evidence_id,
                hypothesis.short_ref(),
                input.stance.as_str()
            ),
            details,
            vec![input.hypothesis_id, input.evidence_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(link)
    }

    /// Insert or update an ACH cell (stance/weight/rationale) for interactive scoring.
    ///
    /// Does not change schema; updates the existing unique
    /// `(hypothesis_id, evidence_kind, evidence_id)` row when present.
    pub fn score_hypothesis_evidence(
        &mut self,
        investigation_id: Uuid,
        input: LinkHypothesisEvidence,
    ) -> Result<HypothesisEvidence> {
        Provenance::require(input.provenance.as_str()).map_err(|error| eyre!(error.to_string()))?;
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let hypothesis = hypothesis_by_id(&transaction, input.hypothesis_id)?
            .ok_or_else(|| eyre!("hypothesis {} does not exist", input.hypothesis_id))?;
        if hypothesis.investigation_id != investigation_id {
            bail!("hypothesis does not belong to this investigation");
        }
        if !evidence_belongs_to_investigation(
            &transaction,
            investigation_id,
            input.evidence_kind,
            input.evidence_id,
        )? {
            bail!(
                "evidence {} {} does not belong to this investigation",
                input.evidence_kind.as_str(),
                input.evidence_id
            );
        }
        let existing = transaction
            .query_row(
                "SELECT id, investigation_id, hypothesis_id, evidence_kind, evidence_id, stance,
                        weight, rationale, provenance, created_at
                 FROM hypothesis_evidence
                 WHERE hypothesis_id = ?1 AND evidence_kind = ?2 AND evidence_id = ?3",
                params![
                    id(&input.hypothesis_id),
                    input.evidence_kind.as_str(),
                    id(&input.evidence_id)
                ],
                map_hypothesis_evidence,
            )
            .optional()?;
        let link = if let Some(previous) = existing.as_ref() {
            transaction.execute(
                "UPDATE hypothesis_evidence
                 SET stance = ?1, weight = ?2, rationale = ?3, provenance = ?4
                 WHERE id = ?5",
                params![
                    input.stance.as_str(),
                    input.weight.as_str(),
                    input.rationale,
                    input.provenance.as_str(),
                    id(&previous.id),
                ],
            )?;
            HypothesisEvidence {
                id: previous.id,
                investigation_id,
                hypothesis_id: input.hypothesis_id,
                evidence_kind: input.evidence_kind,
                evidence_id: input.evidence_id,
                stance: input.stance,
                weight: input.weight,
                rationale: input.rationale,
                provenance: input.provenance,
                created_at: previous.created_at,
            }
        } else {
            let link = HypothesisEvidence {
                id: Uuid::new_v4(),
                investigation_id,
                hypothesis_id: input.hypothesis_id,
                evidence_kind: input.evidence_kind,
                evidence_id: input.evidence_id,
                stance: input.stance,
                weight: input.weight,
                rationale: input.rationale,
                provenance: input.provenance,
                created_at: now(),
            };
            insert_hypothesis_evidence_record(&transaction, &link)?;
            link
        };
        let mut details = Fields::new();
        details.push("evidence_kind", input.evidence_kind.as_str());
        details.push("stance", input.stance.as_str());
        details.push("weight", input.weight.as_str());
        details.push(
            "mode",
            if existing.is_some() {
                "updated"
            } else {
                "created"
            },
        );
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::HypothesisEvidenceLinked,
            &format!(
                "Scored {} {} on hypothesis {} ({})",
                input.evidence_kind.as_str(),
                input.evidence_id,
                hypothesis.short_ref(),
                input.stance.as_str()
            ),
            details,
            vec![input.hypothesis_id, input.evidence_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(link)
    }

    /// Remove an ACH cell so the matrix shows an unscored (`—`) stance.
    pub fn unlink_hypothesis_evidence(
        &mut self,
        investigation_id: Uuid,
        hypothesis_id: Uuid,
        evidence_kind: EvidenceKind,
        evidence_id: Uuid,
    ) -> Result<HypothesisEvidence> {
        self.assert_can_mutate(investigation_id)?;
        let identity = self.identity.clone();
        let transaction = self.connection_mut().transaction()?;
        let hypothesis = hypothesis_by_id(&transaction, hypothesis_id)?
            .ok_or_else(|| eyre!("hypothesis {hypothesis_id} does not exist"))?;
        if hypothesis.investigation_id != investigation_id {
            bail!("hypothesis does not belong to this investigation");
        }
        let existing = transaction
            .query_row(
                "SELECT id, investigation_id, hypothesis_id, evidence_kind, evidence_id, stance,
                        weight, rationale, provenance, created_at
                 FROM hypothesis_evidence
                 WHERE hypothesis_id = ?1 AND evidence_kind = ?2 AND evidence_id = ?3",
                params![id(&hypothesis_id), evidence_kind.as_str(), id(&evidence_id)],
                map_hypothesis_evidence,
            )
            .optional()?
            .ok_or_else(|| {
                eyre!(
                    "evidence {} {} is not linked to hypothesis {}",
                    evidence_kind.as_str(),
                    evidence_id,
                    hypothesis.short_ref()
                )
            })?;
        if existing.investigation_id != investigation_id {
            bail!("evidence link does not belong to this investigation");
        }
        transaction.execute(
            "DELETE FROM hypothesis_evidence WHERE id = ?1",
            params![id(&existing.id)],
        )?;
        let mut details = Fields::new();
        details.push("evidence_kind", evidence_kind.as_str());
        details.push("stance", existing.stance.as_str());
        append_audit_on(
            &transaction,
            investigation_id,
            &identity,
            AuditKind::HypothesisEvidenceLinked,
            &format!(
                "Unlinked {} {} from hypothesis {}",
                evidence_kind.as_str(),
                evidence_id,
                hypothesis.short_ref()
            ),
            details,
            vec![hypothesis_id, evidence_id],
        )?;
        touch_investigation(&transaction, investigation_id)?;
        transaction.commit()?;
        Ok(existing)
    }
}

/// Input for linking evidence into a hypothesis ACH cell.
#[derive(Clone, Debug)]
pub struct LinkHypothesisEvidence {
    pub hypothesis_id: Uuid,
    pub evidence_kind: EvidenceKind,
    pub evidence_id: Uuid,
    pub stance: EvidenceStance,
    pub weight: EvidenceWeight,
    pub rationale: String,
    pub provenance: Provenance,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{NewSource, SourceKind};
    use crate::storage::{NewSourceRecord, Store};

    #[test]
    fn link_rejects_evidence_from_another_investigation() {
        let mut store = Store::open_in_memory().expect("store");
        let case_a = store.create_investigation("Case A", "").expect("case a");
        let case_b = store.create_investigation("Case B", "").expect("case b");
        let source = store
            .add_source(NewSourceRecord {
                investigation_id: case_b.id,
                page_id: None,
                job_id: None,
                source: NewSource::collected(SourceKind::Http, "http", "foreign"),
            })
            .expect("source");
        let hypothesis = store
            .add_hypothesis(case_a.id, "H1", "", Marking::Unmarked, Provenance::Analyst)
            .expect("hypothesis");
        let error = store
            .link_hypothesis_evidence(
                case_a.id,
                LinkHypothesisEvidence {
                    hypothesis_id: hypothesis.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source.id,
                    stance: EvidenceStance::Supports,
                    weight: EvidenceWeight::Medium,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect_err("must reject foreign evidence");
        assert!(
            error.to_string().contains("does not belong"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn score_updates_existing_ach_cell_without_duplicate() {
        let mut store = Store::open_in_memory().expect("store");
        let case = store.create_investigation("Case", "").expect("case");
        let source = store
            .add_source(NewSourceRecord {
                investigation_id: case.id,
                page_id: None,
                job_id: None,
                source: NewSource::collected(SourceKind::Http, "http", "page"),
            })
            .expect("source");
        let hypothesis = store
            .add_hypothesis(case.id, "H1", "", Marking::Unmarked, Provenance::Analyst)
            .expect("hypothesis");
        let first = store
            .score_hypothesis_evidence(
                case.id,
                LinkHypothesisEvidence {
                    hypothesis_id: hypothesis.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source.id,
                    stance: EvidenceStance::Supports,
                    weight: EvidenceWeight::Medium,
                    rationale: String::new(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("score create");
        let second = store
            .score_hypothesis_evidence(
                case.id,
                LinkHypothesisEvidence {
                    hypothesis_id: hypothesis.id,
                    evidence_kind: EvidenceKind::Source,
                    evidence_id: source.id,
                    stance: EvidenceStance::Refutes,
                    weight: EvidenceWeight::High,
                    rationale: "updated".into(),
                    provenance: Provenance::Analyst,
                },
            )
            .expect("score update");
        assert_eq!(first.id, second.id);
        assert_eq!(second.stance, EvidenceStance::Refutes);
        assert_eq!(second.weight, EvidenceWeight::High);
        assert_eq!(second.rationale, "updated");
        let links = store
            .list_hypothesis_evidence(case.id)
            .expect("list evidence");
        assert_eq!(links.len(), 1);
        store
            .unlink_hypothesis_evidence(case.id, hypothesis.id, EvidenceKind::Source, source.id)
            .expect("unlink");
        let cleared = store
            .list_hypothesis_evidence(case.id)
            .expect("list after unlink");
        assert!(cleared.is_empty());
    }
}
