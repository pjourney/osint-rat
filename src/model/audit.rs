//! Append-only governance log. Distinct from the investigative timeline.
//!
//! Rows are hash-chained per investigation with SHA-256. The first entry in each
//! chain uses [`AUDIT_CHAIN_GENESIS`] as `prev_hash`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::common::{Fields, Timestamp, now};
use super::identity::Identity;
use super::ids::{RefKind, ShortRef};

/// Sentinel `prev_hash` for the first audit row in an investigation chain.
pub const AUDIT_CHAIN_GENESIS: &str = "GENESIS";

/// Kind of a governance event. Stored as a snake_case key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditKind {
    EntitiesMerged,
    EntitiesUnresolved,
    ResolutionRejected,
    ActionAccepted,
    PlaybookRun,
    Export,
    MarkingChanged,
    MemberAdded,
    MemberRoleChanged,
    MemberRemoved,
    HypothesisCreated,
    HypothesisStatusChanged,
    HypothesisEvidenceLinked,
    RelationshipValidityChanged,
    AssertionValidityChanged,
    SourceAdmiraltyChanged,
    FindingAdmiraltyChanged,
    AssertionAdmiraltyChanged,
    SavedViewCreated,
    SavedViewUpdated,
    SavedViewDeleted,
    OntologySchemaSet,
    OntologySchemaCleared,
    ReleaseSigned,
    WatchRuleCreated,
    WatchRuleUpdated,
    WatchRuleDeleted,
    AlertTriggered,
    AlertTriaged,
    InvestigationCreated,
    EntityCreated,
    RelationshipCreated,
    FindingCreated,
    ActionRejected,
    EntityUnmerged,
    /// Structured evidence ingest commit (CSV / JSON / STIX Import Studio).
    IngestCommit,
    /// Marking-ceiling custody release export (Custody & Release Studio).
    CustodyReleaseExport,
    /// Executive intelligence briefing dossier export (Briefing Studio).
    DossierExport,
    /// Confirmed STIX 2.1 studio import (EXT provenance; never auto-merge).
    StixImportCommit,
    /// Confirmed Format 5 archive import into a brand-new investigation.
    ArchiveImportCommit,
    /// Investigator notebook / live citation dossier export.
    NotebookExport,
    /// Idempotent investigation blueprint apply (schemas, watchlists, views, hypotheses).
    BlueprintApply,
    /// Audited multi-entity bulk triage batch (marking, tags, confidence, notes, watchlists).
    BulkTriage,
    /// Human-reviewed property assertion conflict resolution.
    AssertionConflictResolved,
}

impl AuditKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditKind::EntitiesMerged => "entities_merged",
            AuditKind::EntitiesUnresolved => "entities_unresolved",
            AuditKind::ResolutionRejected => "resolution_rejected",
            AuditKind::ActionAccepted => "action_accepted",
            AuditKind::PlaybookRun => "playbook_run",
            AuditKind::Export => "export",
            AuditKind::MarkingChanged => "marking_changed",
            AuditKind::MemberAdded => "member_added",
            AuditKind::MemberRoleChanged => "member_role_changed",
            AuditKind::MemberRemoved => "member_removed",
            AuditKind::HypothesisCreated => "hypothesis_created",
            AuditKind::HypothesisStatusChanged => "hypothesis_status_changed",
            AuditKind::HypothesisEvidenceLinked => "hypothesis_evidence_linked",
            AuditKind::RelationshipValidityChanged => "relationship_validity_changed",
            AuditKind::AssertionValidityChanged => "assertion_validity_changed",
            AuditKind::SourceAdmiraltyChanged => "source_admiralty_changed",
            AuditKind::FindingAdmiraltyChanged => "finding_admiralty_changed",
            AuditKind::AssertionAdmiraltyChanged => "assertion_admiralty_changed",
            AuditKind::SavedViewCreated => "saved_view_created",
            AuditKind::SavedViewUpdated => "saved_view_updated",
            AuditKind::SavedViewDeleted => "saved_view_deleted",
            AuditKind::OntologySchemaSet => "ontology_schema_set",
            AuditKind::OntologySchemaCleared => "ontology_schema_cleared",
            AuditKind::ReleaseSigned => "release_signed",
            AuditKind::WatchRuleCreated => "watch_rule_created",
            AuditKind::WatchRuleUpdated => "watch_rule_updated",
            AuditKind::WatchRuleDeleted => "watch_rule_deleted",
            AuditKind::AlertTriggered => "alert_triggered",
            AuditKind::AlertTriaged => "alert_triaged",
            AuditKind::InvestigationCreated => "investigation_created",
            AuditKind::EntityCreated => "entity_created",
            AuditKind::RelationshipCreated => "relationship_created",
            AuditKind::FindingCreated => "finding_created",
            AuditKind::ActionRejected => "action_rejected",
            AuditKind::EntityUnmerged => "entity_unmerged",
            AuditKind::IngestCommit => "ingest_commit",
            AuditKind::CustodyReleaseExport => "custody_release_export",
            AuditKind::DossierExport => "dossier_export",
            AuditKind::StixImportCommit => "stix_import_commit",
            AuditKind::ArchiveImportCommit => "archive_import_commit",
            AuditKind::NotebookExport => "notebook_export",
            AuditKind::BlueprintApply => "blueprint_apply",
            AuditKind::BulkTriage => "bulk_triage",
            AuditKind::AssertionConflictResolved => "assertion_conflict_resolved",
        }
    }

    pub fn parse(value: &str) -> Result<AuditKind, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "entities_merged" | "merged" | "merge" => Ok(AuditKind::EntitiesMerged),
            "entities_unresolved" | "unresolved" | "unresolve" => Ok(AuditKind::EntitiesUnresolved),
            "entity_unmerged" | "unmerged" | "unmerge" => Ok(AuditKind::EntityUnmerged),
            "resolution_rejected" | "rejected" | "reject" => Ok(AuditKind::ResolutionRejected),
            "action_accepted" | "accept" | "accepted" => Ok(AuditKind::ActionAccepted),
            "playbook_run" | "playbook" => Ok(AuditKind::PlaybookRun),
            "export" => Ok(AuditKind::Export),
            "marking_changed" | "marking" => Ok(AuditKind::MarkingChanged),
            "member_added" => Ok(AuditKind::MemberAdded),
            "member_role_changed" | "role_changed" => Ok(AuditKind::MemberRoleChanged),
            "member_removed" => Ok(AuditKind::MemberRemoved),
            "hypothesis_created" => Ok(AuditKind::HypothesisCreated),
            "hypothesis_status_changed" => Ok(AuditKind::HypothesisStatusChanged),
            "hypothesis_evidence_linked" => Ok(AuditKind::HypothesisEvidenceLinked),
            "relationship_validity_changed" => Ok(AuditKind::RelationshipValidityChanged),
            "assertion_validity_changed" => Ok(AuditKind::AssertionValidityChanged),
            "source_admiralty_changed" => Ok(AuditKind::SourceAdmiraltyChanged),
            "finding_admiralty_changed" => Ok(AuditKind::FindingAdmiraltyChanged),
            "assertion_admiralty_changed" => Ok(AuditKind::AssertionAdmiraltyChanged),
            "saved_view_created" => Ok(AuditKind::SavedViewCreated),
            "saved_view_updated" | "saved_view_update" => Ok(AuditKind::SavedViewUpdated),
            "saved_view_deleted" => Ok(AuditKind::SavedViewDeleted),
            "ontology_schema_set" | "schema_set" => Ok(AuditKind::OntologySchemaSet),
            "ontology_schema_cleared" | "schema_cleared" => Ok(AuditKind::OntologySchemaCleared),
            "release_signed" | "release" => Ok(AuditKind::ReleaseSigned),
            "watch_rule_created" | "watch_created" | "watch_rule_create" => {
                Ok(AuditKind::WatchRuleCreated)
            }
            "watch_rule_updated" | "watch_updated" | "watch_rule_update" => {
                Ok(AuditKind::WatchRuleUpdated)
            }
            "watch_rule_deleted" | "watch_deleted" | "watch_rule_delete" => {
                Ok(AuditKind::WatchRuleDeleted)
            }
            "alert_triggered" | "alert_trigger" | "alert" => Ok(AuditKind::AlertTriggered),
            "alert_triaged" | "alert_triage" => Ok(AuditKind::AlertTriaged),
            "investigation_created" | "case_created" => Ok(AuditKind::InvestigationCreated),
            "entity_created" => Ok(AuditKind::EntityCreated),
            "relationship_created" | "link_created" => Ok(AuditKind::RelationshipCreated),
            "finding_created" => Ok(AuditKind::FindingCreated),
            "action_rejected" | "proposal_rejected" => Ok(AuditKind::ActionRejected),
            "ingest_commit" | "ingest" | "structured_ingest" => Ok(AuditKind::IngestCommit),
            "custody_release_export" | "custody_release" | "release_export" => {
                Ok(AuditKind::CustodyReleaseExport)
            }
            "dossier_export" | "briefing_export" | "intelligence_dossier" => {
                Ok(AuditKind::DossierExport)
            }
            "stix_import_commit" | "stix_import" | "stix_commit" => Ok(AuditKind::StixImportCommit),
            "archive_import_commit" | "archive_import" | "archive_commit" => {
                Ok(AuditKind::ArchiveImportCommit)
            }
            "notebook_export" | "notebook" | "investigator_notebook" => {
                Ok(AuditKind::NotebookExport)
            }
            "blueprint_apply" | "blueprint" | "investigation_blueprint" => {
                Ok(AuditKind::BlueprintApply)
            }
            "bulk_triage" | "triage_batch" | "bulk_triage_batch" => Ok(AuditKind::BulkTriage),
            "assertion_conflict_resolved" | "assertion_conflict" | "conflict_resolved" => {
                Ok(AuditKind::AssertionConflictResolved)
            }
            other => Err(format!("unknown audit kind {other:?}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AuditKind::EntitiesMerged => "merged",
            AuditKind::EntitiesUnresolved => "unresolved",
            AuditKind::ResolutionRejected => "not-same",
            AuditKind::ActionAccepted => "accepted Action",
            AuditKind::PlaybookRun => "playbook",
            AuditKind::Export => "export",
            AuditKind::MarkingChanged => "marking",
            AuditKind::MemberAdded => "member added",
            AuditKind::MemberRoleChanged => "role changed",
            AuditKind::MemberRemoved => "member removed",
            AuditKind::HypothesisCreated => "hypothesis created",
            AuditKind::HypothesisStatusChanged => "hypothesis status",
            AuditKind::HypothesisEvidenceLinked => "hypothesis evidence",
            AuditKind::RelationshipValidityChanged => "relationship validity",
            AuditKind::AssertionValidityChanged => "assertion validity",
            AuditKind::SourceAdmiraltyChanged => "source admiralty",
            AuditKind::FindingAdmiraltyChanged => "finding admiralty",
            AuditKind::AssertionAdmiraltyChanged => "assertion admiralty",
            AuditKind::SavedViewCreated => "saved view created",
            AuditKind::SavedViewUpdated => "saved view updated",
            AuditKind::SavedViewDeleted => "saved view deleted",
            AuditKind::OntologySchemaSet => "ontology schema set",
            AuditKind::OntologySchemaCleared => "ontology schema cleared",
            AuditKind::ReleaseSigned => "release signed",
            AuditKind::WatchRuleCreated => "watch rule created",
            AuditKind::WatchRuleUpdated => "watch rule updated",
            AuditKind::WatchRuleDeleted => "watch rule deleted",
            AuditKind::AlertTriggered => "alert triggered",
            AuditKind::AlertTriaged => "alert triaged",
            AuditKind::InvestigationCreated => "investigation created",
            AuditKind::EntityCreated => "entity created",
            AuditKind::RelationshipCreated => "relationship created",
            AuditKind::FindingCreated => "finding created",
            AuditKind::ActionRejected => "rejected Action",
            AuditKind::EntityUnmerged => "unmerged",
            AuditKind::IngestCommit => "ingest commit",
            AuditKind::CustodyReleaseExport => "custody release export",
            AuditKind::DossierExport => "dossier export",
            AuditKind::StixImportCommit => "stix import commit",
            AuditKind::ArchiveImportCommit => "archive import commit",
            AuditKind::NotebookExport => "notebook export",
            AuditKind::BlueprintApply => "blueprint apply",
            AuditKind::BulkTriage => "bulk triage",
            AuditKind::AssertionConflictResolved => "assertion conflict resolved",
        }
    }
}

/// One append-only audit row. Never updated after insert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub kind: AuditKind,
    pub actor: String,
    pub machine: String,
    pub occurred_at: Timestamp,
    pub summary: String,
    #[serde(default)]
    pub details: Fields,
    #[serde(default)]
    pub target_ids: Vec<Uuid>,
    /// Hex SHA-256 of the previous entry in this investigation's chain, or [`AUDIT_CHAIN_GENESIS`].
    #[serde(default)]
    pub prev_hash: String,
    /// Hex SHA-256 of the canonical encoding of this entry (includes `prev_hash`).
    #[serde(default)]
    pub hash: String,
}

impl AuditEntry {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::Audit, self.seq)
    }

    pub fn new(
        investigation_id: Uuid,
        seq: i64,
        identity: &Identity,
        kind: AuditKind,
        summary: impl Into<String>,
        details: Fields,
        target_ids: Vec<Uuid>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            kind,
            actor: identity.user_id.clone(),
            machine: identity.machine_name.clone(),
            occurred_at: now(),
            summary: summary.into(),
            details,
            target_ids,
            prev_hash: String::new(),
            hash: String::new(),
        }
    }

    /// Fills `prev_hash` and `hash` from the current chain head (empty head → genesis).
    pub fn seal_with_prev(&mut self, prev_hash: &str) {
        let prev = if prev_hash.is_empty() {
            AUDIT_CHAIN_GENESIS
        } else {
            prev_hash
        };
        self.prev_hash = prev.to_string();
        self.hash = hash_audit_entry(prev, self);
    }
}

/// Result of verifying one investigation's audit hash chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerifyReport {
    pub valid: bool,
    pub entry_count: usize,
    pub head_hash: String,
    pub first_broken_index: Option<usize>,
    pub error: Option<String>,
}

impl AuditVerifyReport {
    fn ok(entry_count: usize, head_hash: String) -> Self {
        Self {
            valid: true,
            entry_count,
            head_hash,
            first_broken_index: None,
            error: None,
        }
    }

    fn broken(
        entry_count: usize,
        head_hash: String,
        first_broken_index: usize,
        error: impl Into<String>,
    ) -> Self {
        Self {
            valid: false,
            entry_count,
            head_hash,
            first_broken_index: Some(first_broken_index),
            error: Some(error.into()),
        }
    }
}

/// Canonical SHA-256 hex digest for one audit row given its chain predecessor.
///
/// Encoding is length-prefixed UTF-8 fields in a fixed order so field-boundary
/// collisions are impossible. `prev_hash` is hashed as supplied (callers pass
/// [`AUDIT_CHAIN_GENESIS`] for the first entry).
pub fn hash_audit_entry(prev_hash: &str, entry: &AuditEntry) -> String {
    let mut hasher = Sha256::new();
    write_str(&mut hasher, prev_hash);
    write_str(&mut hasher, &entry.id.to_string());
    write_str(&mut hasher, &entry.investigation_id.to_string());
    write_str(&mut hasher, &entry.seq.to_string());
    write_str(&mut hasher, entry.kind.as_str());
    write_str(&mut hasher, &entry.actor);
    write_str(&mut hasher, &entry.machine);
    write_str(
        &mut hasher,
        &entry
            .occurred_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    );
    write_str(&mut hasher, &entry.summary);
    write_u64(&mut hasher, entry.details.0.len() as u64);
    for (key, value) in &entry.details.0 {
        write_str(&mut hasher, key);
        write_str(&mut hasher, value);
    }
    write_u64(&mut hasher, entry.target_ids.len() as u64);
    for target in &entry.target_ids {
        write_str(&mut hasher, &target.to_string());
    }
    hex::encode(hasher.finalize())
}

/// Verifies genesis, every `prev_hash` link, and every stored SHA-256 hash.
///
/// `entries` must already be in chain order (monotonic `seq` / insert order).
pub fn verify_audit_chain(entries: &[AuditEntry]) -> AuditVerifyReport {
    if entries.is_empty() {
        return AuditVerifyReport::ok(0, String::new());
    }
    let mut expected_prev = AUDIT_CHAIN_GENESIS.to_string();
    let mut head_hash = String::new();
    for (index, entry) in entries.iter().enumerate() {
        if entry.prev_hash != expected_prev {
            return AuditVerifyReport::broken(
                entries.len(),
                head_hash,
                index,
                format!(
                    "entry {index} prev_hash mismatch: stored {:?}, expected {expected_prev:?}",
                    entry.prev_hash
                ),
            );
        }
        let recomputed = hash_audit_entry(&entry.prev_hash, entry);
        if entry.hash != recomputed {
            return AuditVerifyReport::broken(
                entries.len(),
                head_hash,
                index,
                format!(
                    "entry {index} hash mismatch: stored {:?}, recomputed {recomputed:?}",
                    entry.hash
                ),
            );
        }
        expected_prev = entry.hash.clone();
        head_hash = entry.hash.clone();
    }
    AuditVerifyReport::ok(entries.len(), head_hash)
}

fn write_u64(hasher: &mut Sha256, value: u64) {
    hasher.update(value.to_be_bytes());
}

fn write_str(hasher: &mut Sha256, value: &str) {
    write_u64(hasher, value.len() as u64);
    hasher.update(value.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(seq: i64, prev: &str) -> AuditEntry {
        let identity = Identity {
            user_id: "analyst".into(),
            machine_name: "lab".into(),
        };
        let mut entry = AuditEntry::new(
            Uuid::nil(),
            seq,
            &identity,
            AuditKind::Export,
            "Exported",
            Fields::new(),
            Vec::new(),
        );
        entry.id = Uuid::from_u128(seq as u128);
        entry.occurred_at = Timestamp::from_timestamp(1_700_000_000, 0).expect("ts");
        entry.seal_with_prev(prev);
        entry
    }

    #[test]
    fn kind_round_trips() {
        for kind in [
            AuditKind::EntitiesMerged,
            AuditKind::ResolutionRejected,
            AuditKind::ActionAccepted,
            AuditKind::Export,
            AuditKind::MarkingChanged,
            AuditKind::WatchRuleCreated,
            AuditKind::WatchRuleUpdated,
            AuditKind::WatchRuleDeleted,
            AuditKind::AlertTriggered,
            AuditKind::AlertTriaged,
        ] {
            assert_eq!(AuditKind::parse(kind.as_str()).expect("parse"), kind);
        }
    }

    #[test]
    fn hash_is_deterministic_and_length_prefix_avoids_boundary_collision() {
        let first = sample_entry(1, "");
        let again = hash_audit_entry(AUDIT_CHAIN_GENESIS, &first);
        assert_eq!(first.hash, again);
        assert_eq!(first.prev_hash, AUDIT_CHAIN_GENESIS);
        let mut a = sample_entry(2, &first.hash);
        a.summary = "ab".into();
        a.actor = "c".into();
        let mut b = sample_entry(2, &first.hash);
        b.summary = "a".into();
        b.actor = "bc".into();
        assert_ne!(
            hash_audit_entry(&first.hash, &a),
            hash_audit_entry(&first.hash, &b)
        );
    }

    #[test]
    fn verify_accepts_valid_chain_and_rejects_tampered_hash() {
        let first = sample_entry(1, "");
        let second = sample_entry(2, &first.hash);
        let report = verify_audit_chain(&[first.clone(), second.clone()]);
        assert!(report.valid);
        assert_eq!(report.entry_count, 2);
        assert_eq!(report.head_hash, second.hash);
        let mut broken = second;
        broken.summary = "tampered".into();
        let report = verify_audit_chain(&[first, broken]);
        assert!(!report.valid);
        assert_eq!(report.first_broken_index, Some(1));
    }

    #[test]
    fn verify_rejects_broken_prev_link() {
        let first = sample_entry(1, "");
        let mut second = sample_entry(2, &first.hash);
        second.prev_hash = "deadbeef".into();
        let report = verify_audit_chain(&[first, second]);
        assert!(!report.valid);
        assert_eq!(report.first_broken_index, Some(1));
    }
}
