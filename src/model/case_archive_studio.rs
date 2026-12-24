//! Case Portfolio, Archive Interop & Diagnostics Studio.
//!
//! Pure view types and counting helpers. Archive parse / serialize lives in
//! [`crate::exchange`]. Store aggregation lives in [`crate::query`]. No SQLite,
//! no network I/O, and no panics on malformed input.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::common::{Provenance, Timestamp};
use super::marking::Marking;
use super::redaction::{RedactionCounts, RedactionManifest};
use super::workspace::InvestigationData;

/// Hard cap on a studio archive-import payload. Matches the localhost API body limit.
pub const MAX_ARCHIVE_IMPORT_BYTES: usize = 2 * 1024 * 1024;

/// Portable investigation archive format understood by this studio.
pub const STUDIO_ARCHIVE_FORMAT_VERSION: u32 = 5;

/// SQLite schema version this studio reports in doctor diagnostics.
pub const STUDIO_SCHEMA_VERSION: i64 = 17;

/// Fatal studio error (invalid JSON, oversized payload, unsupported format).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseArchiveStudioError {
    pub message: String,
}

impl CaseArchiveStudioError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CaseArchiveStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CaseArchiveStudioError {}

/// SHA-256 audit-chain status for one investigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditChainStatus {
    Valid,
    Tampered,
    Empty,
}

impl AuditChainStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Tampered => "tampered",
            Self::Empty => "empty",
        }
    }

    pub fn from_chain(entry_count: usize, valid: bool) -> Self {
        if entry_count == 0 {
            Self::Empty
        } else if valid {
            Self::Valid
        } else {
            Self::Tampered
        }
    }
}

/// COL / EXT / ANL / AI provenance counts. Analytical rows stay under `analytical`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceBreakdown {
    pub collected: u64,
    pub external: u64,
    pub analyst: u64,
    pub analytical: u64,
    pub agent: u64,
}

impl ProvenanceBreakdown {
    pub fn record(&mut self, provenance: Provenance) {
        match provenance {
            Provenance::Collected => self.collected += 1,
            Provenance::External => self.external += 1,
            Provenance::Analyst => self.analyst += 1,
            Provenance::Analytical => self.analytical += 1,
            Provenance::Agent => self.agent += 1,
        }
    }

    pub fn badge_counts(&self) -> BTreeMap<String, u64> {
        let mut badges = BTreeMap::new();
        badges.insert("COL".into(), self.collected);
        badges.insert("EXT".into(), self.external);
        badges.insert("ANL".into(), self.analyst + self.analytical);
        badges.insert("AI".into(), self.agent);
        badges
    }
}

/// Included or redacted object counts for archive preview.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveObjectCounts {
    pub entities: u64,
    pub relationships: u64,
    pub observations: u64,
    pub assertions: u64,
    pub findings: u64,
}

impl ArchiveObjectCounts {
    pub fn from_data(data: &InvestigationData) -> Self {
        Self {
            entities: data.entities.len() as u64,
            relationships: data.relationships.len() as u64,
            observations: data.sources.len() as u64,
            assertions: data.property_assertions.len() as u64,
            findings: data.findings.len() as u64,
        }
    }

    pub fn from_redaction(counts: &RedactionCounts) -> Self {
        Self {
            entities: counts.entities,
            relationships: counts.relationships,
            observations: counts.sources,
            assertions: counts.property_assertions,
            findings: counts.findings,
        }
    }
}

/// Hard safety posture reported by the studio doctor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseStudioSafetyPosture {
    pub passive_only: bool,
    pub offline_local_first: bool,
    pub no_silent_ai_writeback: bool,
    pub never_auto_merge: bool,
}

impl CaseStudioSafetyPosture {
    pub fn locked() -> Self {
        Self {
            passive_only: true,
            offline_local_first: true,
            no_silent_ai_writeback: true,
            never_auto_merge: true,
        }
    }
}

/// Per-case audit-chain row for the doctor summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseAuditChainStatus {
    pub investigation_id: Uuid,
    pub name: String,
    pub status: AuditChainStatus,
    pub entry_count: usize,
}

/// System diagnostics for `GET /v1/cases/studio`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseStudioDoctor {
    pub schema_version: i64,
    pub archive_format_version: u32,
    pub total_investigations: usize,
    pub fts5_available: bool,
    pub fts5_index_health: String,
    pub search_index_rows: i64,
    pub all_chains_valid: bool,
    pub chains: Vec<CaseAuditChainStatus>,
    pub safety: CaseStudioSafetyPosture,
}

/// One deterministically sorted portfolio row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CasePortfolioRow {
    pub investigation_id: Uuid,
    pub name: String,
    pub description: String,
    pub marking: Marking,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub entity_count: usize,
    pub relationship_count: usize,
    pub observation_count: usize,
    pub assertion_count: usize,
    pub finding_count: usize,
    pub pending_ai_proposal_count: usize,
    pub active_watch_alert_count: usize,
    pub merge_ledger_count: usize,
    pub audit_chain_status: AuditChainStatus,
}

/// KPI strip for the portfolio tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseStudioKpis {
    pub total_cases: usize,
    pub total_entities: usize,
    pub pending_ai_reviews: usize,
    pub valid_audit_chains: usize,
    pub tampered_audit_chains: usize,
    pub empty_audit_chains: usize,
}

/// Full `GET /v1/cases/studio` payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseStudioView {
    pub ceiling: Option<Marking>,
    pub doctor: CaseStudioDoctor,
    pub kpis: CaseStudioKpis,
    pub cases: Vec<CasePortfolioRow>,
    pub excluded_case_count: usize,
}

/// Read-only Format 5 export preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveExportPreview {
    pub zero_writeback: bool,
    pub format_version: u32,
    pub tlp_compliant: bool,
    pub max_marking: Option<Marking>,
    pub included: ArchiveObjectCounts,
    pub redacted: ArchiveObjectCounts,
    pub provenance: ProvenanceBreakdown,
    pub provenance_badges: BTreeMap<String, u64>,
    pub payload_sha256: String,
    pub byte_size: u64,
    pub archive_json: String,
    pub redaction: Option<RedactionManifest>,
}

/// Read-only archive import dry-run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveImportPreview {
    pub zero_writeback: bool,
    pub never_overwrites_existing: bool,
    pub source_format_version: u32,
    pub proposed_name: String,
    pub source_investigation_id: Uuid,
    pub remaps_ids: bool,
    pub counts: ArchiveObjectCounts,
    pub provenance: ProvenanceBreakdown,
    pub provenance_badges: BTreeMap<String, u64>,
    pub tlp_distribution: BTreeMap<String, u64>,
    pub payload_sha256: String,
    pub byte_size: u64,
}

/// Confirmed import into a brand-new investigation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveImportCommitReport {
    pub investigation_id: Uuid,
    pub name: String,
    pub imported: ArchiveObjectCounts,
    pub provenance: ProvenanceBreakdown,
    pub payload_sha256: String,
    pub remapped_ids: bool,
    pub never_overwrites_existing: bool,
    pub audit_entry_id: Uuid,
    pub audit_hash: String,
}

/// SHA-256 hex digest of a UTF-8 payload.
pub fn payload_sha256_hex(payload: &str) -> String {
    hex::encode(Sha256::digest(payload.as_bytes()))
}

/// Counts provenance across entities, relationships, observations, assertions, and findings.
pub fn provenance_breakdown(data: &InvestigationData) -> ProvenanceBreakdown {
    let mut breakdown = ProvenanceBreakdown::default();
    for entity in &data.entities {
        breakdown.record(entity.provenance);
    }
    for relationship in &data.relationships {
        breakdown.record(relationship.provenance);
    }
    for source in &data.sources {
        breakdown.record(source.provenance);
    }
    for assertion in &data.property_assertions {
        breakdown.record(assertion.provenance);
    }
    for finding in &data.findings {
        breakdown.record(finding.provenance);
    }
    breakdown
}

/// TLP marking histogram for an investigation snapshot (case + object markings).
pub fn tlp_distribution(data: &InvestigationData) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    bump_marking(&mut counts, data.investigation.marking);
    for entity in &data.entities {
        bump_marking(&mut counts, entity.marking());
    }
    for finding in &data.findings {
        bump_marking(&mut counts, finding.marking);
    }
    for source in &data.sources {
        bump_marking(
            &mut counts,
            super::redaction::marking_from_fields(&source.fields),
        );
    }
    counts
}

fn bump_marking(counts: &mut BTreeMap<String, u64>, marking: Marking) {
    *counts.entry(marking.as_str().to_string()).or_insert(0) += 1;
}

/// Rejects oversized archive JSON before parse.
pub fn enforce_archive_payload_cap(payload: &str) -> Result<(), CaseArchiveStudioError> {
    if payload.len() > MAX_ARCHIVE_IMPORT_BYTES {
        return Err(CaseArchiveStudioError::new(format!(
            "archive payload is {} bytes; maximum is {MAX_ARCHIVE_IMPORT_BYTES} bytes",
            payload.len()
        )));
    }
    if payload.trim().is_empty() {
        return Err(CaseArchiveStudioError::new("archive payload is empty"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Finding, Investigation, Relationship, Source,
        SourceKind, now, redact_investigation,
    };

    fn sample_investigation(marking: Marking) -> Investigation {
        let timestamp = now();
        Investigation {
            id: Uuid::from_u128(7),
            name: "Portfolio Case".into(),
            description: "studio fixture".into(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn sample_entity(
        investigation_id: Uuid,
        seq: i64,
        value: &str,
        provenance: Provenance,
        marking: Marking,
    ) -> Entity {
        let timestamp = now();
        let mut fields = Fields::new();
        fields.set(
            super::super::marking::OBJECT_MARKING_FIELD,
            marking.as_str(),
        );
        Entity {
            id: Uuid::from_u128(seq as u128 + 20),
            investigation_id,
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn sample_data() -> InvestigationData {
        let investigation = sample_investigation(Marking::TlpGreen);
        let mut data = InvestigationData::empty(investigation);
        data.entities.push(sample_entity(
            data.investigation.id,
            1,
            "visible.example",
            Provenance::Collected,
            Marking::TlpGreen,
        ));
        data.entities.push(sample_entity(
            data.investigation.id,
            2,
            "secret.example",
            Provenance::Agent,
            Marking::TlpRed,
        ));
        let timestamp = now();
        data.sources.push(Source {
            id: Uuid::from_u128(90),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: SourceKind::Dns,
            title: "dns lookup".into(),
            url: None,
            retrieved_at: timestamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: "A 192.0.2.1".into(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        data.findings.push(Finding {
            id: Uuid::from_u128(91),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "collected finding".into(),
            details: String::new(),
            confidence: Confidence::Medium,
            provenance: Provenance::Analyst,
            source_ids: Vec::new(),
            marking: Marking::TlpGreen,
            admiralty: None,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.relationships.push(Relationship {
            id: Uuid::from_u128(92),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: data.entities[0].id,
            to_id: data.entities[1].id,
            kind: "related_to".into(),
            provenance: Provenance::External,
            confidence: Confidence::Low,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            valid_from: None,
            valid_to: None,
        });
        data
    }

    #[test]
    fn provenance_breakdown_preserves_col_ext_anl_ai() {
        let data = sample_data();
        let actual = provenance_breakdown(&data);
        assert_eq!(actual.collected, 2);
        assert_eq!(actual.external, 1);
        assert_eq!(actual.analyst, 1);
        assert_eq!(actual.agent, 1);
        let badges = actual.badge_counts();
        assert_eq!(badges.get("COL").copied(), Some(2));
        assert_eq!(badges.get("AI").copied(), Some(1));
    }

    #[test]
    fn redaction_counts_map_observations_and_findings() {
        let data = sample_data();
        let (redacted, manifest) = redact_investigation(&data, Marking::TlpGreen);
        let included = ArchiveObjectCounts::from_data(&redacted);
        let omitted = ArchiveObjectCounts::from_redaction(&manifest.counts);
        assert_eq!(included.entities, 1);
        assert!(omitted.entities >= 1);
        assert!(
            !redacted
                .entities
                .iter()
                .any(|entity| entity.value == "secret.example")
        );
        let encoded = serde_json::to_string(&redacted).expect("json");
        assert!(!encoded.contains("secret.example"));
    }

    #[test]
    fn audit_chain_status_distinguishes_empty_valid_and_tampered() {
        assert_eq!(
            AuditChainStatus::from_chain(0, true),
            AuditChainStatus::Empty
        );
        assert_eq!(
            AuditChainStatus::from_chain(3, true),
            AuditChainStatus::Valid
        );
        assert_eq!(
            AuditChainStatus::from_chain(3, false),
            AuditChainStatus::Tampered
        );
    }

    #[test]
    fn payload_cap_rejects_empty_and_oversized() {
        assert!(enforce_archive_payload_cap("").is_err());
        let oversized = "x".repeat(MAX_ARCHIVE_IMPORT_BYTES + 1);
        let error = enforce_archive_payload_cap(&oversized).expect_err("cap");
        assert!(error.message.contains("maximum"));
        assert!(enforce_archive_payload_cap("{\"format_version\":5}").is_ok());
    }

    #[test]
    fn safety_posture_is_locked() {
        let posture = CaseStudioSafetyPosture::locked();
        assert!(posture.passive_only);
        assert!(posture.offline_local_first);
        assert!(posture.no_silent_ai_writeback);
        assert!(posture.never_auto_merge);
    }

    #[test]
    fn digest_is_deterministic() {
        let first = payload_sha256_hex("{\"format_version\":5}");
        let second = payload_sha256_hex("{\"format_version\":5}");
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
    }
}
