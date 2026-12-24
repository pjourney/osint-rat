//! Cryptographic Custody & Marking-Ceiling Release Studio views.
//!
//! Pure builders over existing audit-chain verification, marking-ceiling redaction,
//! interoperability exporters, and Ed25519 attestation crypto. No SQLite. Never
//! accepts, stores, or returns Ed25519 private key material.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::audit::{AUDIT_CHAIN_GENESIS, AuditEntry, AuditVerifyReport, verify_audit_chain};
use super::common::Timestamp;
use super::custody::{
    ALGORITHM, CustodyError, PublicKeyFile, ReleaseAttestation, VerificationIssue, key_fingerprint,
    load_trusted_public_key, verify_attestation_crypto, verify_signed_payload,
};
use super::marking::Marking;
use super::redaction::{RedactionManifest, redact_investigation};
use super::workspace::InvestigationData;

/// Maximum request body accepted by the custody verify endpoint (2 MiB).
pub const MAX_CUSTODY_VERIFY_BYTES: usize = 2 * 1024 * 1024;

/// Default / maximum entry caps for the custody audit inspector.
pub const DEFAULT_CUSTODY_AUDIT_LIMIT: usize = 200;
pub const MAX_CUSTODY_AUDIT_LIMIT: usize = 1_000;

/// Release formats exposed by the Custody & Release Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustodyReleaseFormat {
    Json,
    Stix,
    Graphml,
    Csv,
    Html,
}

impl CustodyReleaseFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "json" | "archive" | "osint" => Ok(Self::Json),
            "stix" | "stix2" | "stix2.1" => Ok(Self::Stix),
            "graphml" | "graph_ml" => Ok(Self::Graphml),
            "csv" | "csv_nodes" | "csvnodes" => Ok(Self::Csv),
            "html" | "dossier" => Ok(Self::Html),
            other => Err(format!(
                "unknown custody release format {other:?}; use json, stix, graphml, csv, or html"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Stix => "stix",
            Self::Graphml => "graphml",
            Self::Csv => "csv",
            Self::Html => "html",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Stix => "application/stix+json;version=2.1",
            Self::Graphml => "application/graphml+xml",
            Self::Csv => "text/csv; charset=utf-8",
            Self::Html => "text/html; charset=utf-8",
        }
    }

    pub fn filename_extension(self) -> &'static str {
        match self {
            Self::Json | Self::Stix => "json",
            Self::Graphml => "graphml",
            Self::Csv => "csv",
            Self::Html => "html",
        }
    }
}

/// One hash-chained custody audit row for the inspector timeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyAuditEntryView {
    pub sequence_index: usize,
    pub seq: i64,
    pub id: Uuid,
    pub action: String,
    pub actor: String,
    pub timestamp: Timestamp,
    pub summary: String,
    pub prev_hash: String,
    pub entry_hash: String,
}

/// Hash-chain custody audit report for one investigation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyAuditReportView {
    pub investigation_id: Uuid,
    pub valid: bool,
    pub entry_count: usize,
    pub genesis_hash: String,
    pub head_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_broken_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    pub entries: Vec<CustodyAuditEntryView>,
    /// True when `entries` was truncated by the caller-supplied limit.
    pub truncated: bool,
}

/// Kept vs redacted object-class counts for a marking-ceiling dry-run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseObjectCounts {
    pub entities: u64,
    pub relationships: u64,
    pub evidence: u64,
    pub findings: u64,
    pub property_assertions: u64,
    pub audit_entries: u64,
}

/// Dry-run TLP marking-ceiling impact report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasePreviewView {
    pub investigation_id: Uuid,
    pub ceiling: Marking,
    pub case_marking: Marking,
    pub format: String,
    pub case_exceeds_ceiling: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub kept: ReleaseObjectCounts,
    pub redacted: ReleaseObjectCounts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction_summary: Option<RedactionManifest>,
}

/// Deterministic TLP-redacted release payload with custody manifest fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseExportView {
    pub investigation_id: Uuid,
    pub ceiling: Marking,
    pub format: String,
    pub filename: String,
    pub content_type: String,
    pub payload_sha256: String,
    pub byte_length: u64,
    /// UTF-8 release body (never includes signing keys).
    pub payload: String,
    pub redaction_summary: RedactionManifest,
    pub kept: ReleaseObjectCounts,
    pub redacted: ReleaseObjectCounts,
    pub audit_entry_id: Uuid,
}

/// Stateless Ed25519 signed-release verification verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureVerifyView {
    pub valid: bool,
    pub key_fingerprint: String,
    pub public_key: String,
    pub payload_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Builds the custody audit inspector view over an investigation's audit log.
///
/// Entries are returned newest-first. `limit` caps the timeline (1..=1000).
pub fn custody_audit_report_view(
    investigation_id: Uuid,
    entries: &[AuditEntry],
    limit: Option<usize>,
) -> Result<CustodyAuditReportView, String> {
    let cap = match limit {
        None => DEFAULT_CUSTODY_AUDIT_LIMIT,
        Some(0) => {
            return Err(format!(
                "limit must be between 1 and {MAX_CUSTODY_AUDIT_LIMIT}"
            ));
        }
        Some(value) if value > MAX_CUSTODY_AUDIT_LIMIT => {
            return Err(format!(
                "limit must be between 1 and {MAX_CUSTODY_AUDIT_LIMIT}"
            ));
        }
        Some(value) => value,
    };
    let report: AuditVerifyReport = verify_audit_chain(entries);
    let truncated = entries.len() > cap;
    let start = entries.len().saturating_sub(cap);
    let mut views: Vec<CustodyAuditEntryView> = entries
        .iter()
        .enumerate()
        .skip(start)
        .map(|(sequence_index, entry)| CustodyAuditEntryView {
            sequence_index,
            seq: entry.seq,
            id: entry.id,
            action: entry.kind.as_str().to_string(),
            actor: entry.actor.clone(),
            timestamp: entry.occurred_at,
            summary: entry.summary.clone(),
            prev_hash: entry.prev_hash.clone(),
            entry_hash: entry.hash.clone(),
        })
        .collect();
    views.reverse();
    Ok(CustodyAuditReportView {
        investigation_id,
        valid: report.valid,
        entry_count: report.entry_count,
        genesis_hash: AUDIT_CHAIN_GENESIS.to_string(),
        head_hash: report.head_hash,
        first_broken_index: report.first_broken_index,
        failure_reason: report.error,
        entries: views,
        truncated,
    })
}

/// Dry-run marking-ceiling impact for a chosen release format.
pub fn release_preview_view(
    data: &InvestigationData,
    ceiling: Marking,
    format: CustodyReleaseFormat,
) -> ReleasePreviewView {
    let case_marking = data.investigation.marking;
    if case_marking.exceeds(ceiling) {
        return ReleasePreviewView {
            investigation_id: data.investigation.id,
            ceiling,
            case_marking,
            format: format.as_str().to_string(),
            case_exceeds_ceiling: true,
            reason: Some(format!(
                "case marking {} exceeds release ceiling {}",
                case_marking.label(),
                ceiling.label()
            )),
            kept: ReleaseObjectCounts::default(),
            redacted: ReleaseObjectCounts::default(),
            redaction_summary: None,
        };
    }
    let before = object_counts_from_data(data);
    let (redacted_data, manifest) = redact_investigation(data, ceiling);
    let after = object_counts_from_data(&redacted_data);
    let redacted = subtract_counts(&before, &after);
    ReleasePreviewView {
        investigation_id: data.investigation.id,
        ceiling,
        case_marking,
        format: format.as_str().to_string(),
        case_exceeds_ceiling: false,
        reason: None,
        kept: after,
        redacted,
        redaction_summary: Some(manifest),
    }
}

/// True when the investigation marking itself exceeds the release ceiling.
pub fn case_exceeds_release_ceiling(data: &InvestigationData, ceiling: Marking) -> bool {
    data.investigation.marking.exceeds(ceiling)
}

/// Builds a release filename for the Custody & Release Studio download.
pub fn release_filename(case_name: &str, ceiling: Marking, format: CustodyReleaseFormat) -> String {
    let case_slug = sanitize_filename_slug(case_name);
    format!(
        "os-int-release-{case_slug}-{}.{ext}",
        ceiling.as_str().replace([':', '+'], "-"),
        ext = format.filename_extension()
    )
}

/// SHA-256 hex digest of UTF-8 payload bytes.
pub fn payload_sha256_hex(payload: &str) -> String {
    hex::encode(Sha256::digest(payload.as_bytes()))
}

/// Verifies a signed release envelope or raw payload+signature+public_key triple.
///
/// Rejects any request that includes private key fields. Caps total UTF-8 size at
/// [`MAX_CUSTODY_VERIFY_BYTES`].
pub fn signature_verify_view(
    attestation_json: Option<&str>,
    payload: Option<&str>,
    signature_hex: Option<&str>,
    public_key: &str,
) -> Result<SignatureVerifyView, String> {
    let public_trimmed = public_key.trim();
    if public_trimmed.is_empty() {
        return Err("public_key is required".into());
    }
    if looks_like_private_key(public_trimmed) {
        return Err("private key material is refused; supply only a public key".into());
    }
    let trusted = load_trusted_public_key(public_trimmed).map_err(|error| error.to_string())?;
    if let Some(raw) = attestation_json {
        if raw.len() > MAX_CUSTODY_VERIFY_BYTES {
            return Err(format!(
                "attestation is {} bytes; maximum is {MAX_CUSTODY_VERIFY_BYTES} bytes",
                raw.len()
            ));
        }
        if looks_like_private_key(raw) {
            return Err("private key material is refused in attestation payloads".into());
        }
        return verify_attestation_json(raw, &trusted);
    }
    let Some(payload) = payload else {
        return Err("provide attestation JSON, or payload + signature_hex + public_key".into());
    };
    let Some(signature_hex) = signature_hex else {
        return Err("signature_hex is required when verifying a raw payload".into());
    };
    if payload.len() + signature_hex.len() + public_trimmed.len() > MAX_CUSTODY_VERIFY_BYTES {
        return Err(format!(
            "verify request exceeds {MAX_CUSTODY_VERIFY_BYTES} bytes"
        ));
    }
    if looks_like_private_key(payload) || looks_like_private_key(signature_hex) {
        return Err("private key material is refused".into());
    }
    let payload_bytes = payload.as_bytes();
    let payload_sha256 = hex::encode(Sha256::digest(payload_bytes));
    match verify_signed_payload(payload_bytes, signature_hex, &trusted.public_key_hex) {
        Ok(()) => Ok(SignatureVerifyView {
            valid: true,
            key_fingerprint: trusted.key_fingerprint.clone(),
            public_key: trusted.public_key_hex.clone(),
            payload_sha256,
            reason: None,
        }),
        Err(CustodyError::Crypto(message)) => Ok(SignatureVerifyView {
            valid: false,
            key_fingerprint: trusted.key_fingerprint.clone(),
            public_key: trusted.public_key_hex.clone(),
            payload_sha256,
            reason: Some(message),
        }),
        Err(error) => Ok(SignatureVerifyView {
            valid: false,
            key_fingerprint: trusted.key_fingerprint.clone(),
            public_key: trusted.public_key_hex.clone(),
            payload_sha256,
            reason: Some(error.to_string()),
        }),
    }
}

fn verify_attestation_json(
    raw: &str,
    trusted: &PublicKeyFile,
) -> Result<SignatureVerifyView, String> {
    let attestation: ReleaseAttestation = serde_json::from_str(raw)
        .map_err(|error| format!("invalid release attestation JSON: {error}"))?;
    if attestation.algorithm != ALGORITHM {
        return Ok(SignatureVerifyView {
            valid: false,
            key_fingerprint: trusted.key_fingerprint.clone(),
            public_key: trusted.public_key_hex.clone(),
            payload_sha256: attestation.manifest_sha256.clone(),
            reason: Some(format!(
                "unsupported algorithm {:?}; expected {ALGORITHM}",
                attestation.algorithm
            )),
        });
    }
    let report = verify_attestation_crypto(&attestation, trusted);
    let reason = if report.valid {
        None
    } else {
        Some(format_verification_issues(&report.issues))
    };
    Ok(SignatureVerifyView {
        valid: report.valid,
        key_fingerprint: report.key_fingerprint,
        public_key: trusted.public_key_hex.clone(),
        payload_sha256: attestation.manifest_sha256,
        reason,
    })
}

fn format_verification_issues(issues: &[VerificationIssue]) -> String {
    if issues.is_empty() {
        return "signature verification failed".into();
    }
    issues
        .iter()
        .map(|issue| match issue {
            VerificationIssue::SignatureInvalid => "ed25519 signature invalid".to_string(),
            VerificationIssue::ManifestDigestMismatch { expected, actual } => {
                format!("manifest digest mismatch: expected {expected}, recomputed {actual}")
            }
            VerificationIssue::PublicKeyMismatch {
                expected_fingerprint,
                actual_fingerprint,
            } => {
                format!(
                    "public key mismatch: trusted {expected_fingerprint}, attestation {actual_fingerprint}"
                )
            }
            VerificationIssue::InvalidAttestation { detail } => detail.clone(),
            other => format!("{} ({})", other.as_code(), format_issue_detail(other)),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn format_issue_detail(issue: &VerificationIssue) -> String {
    match issue {
        VerificationIssue::HashMismatch {
            relative_path,
            expected,
            actual,
        } => format!("{relative_path}: expected {expected}, actual {actual}"),
        VerificationIssue::MissingFile { relative_path } => relative_path.clone(),
        VerificationIssue::UnexpectedFile { relative_path } => relative_path.clone(),
        VerificationIssue::UnsafePath { relative_path } => relative_path.clone(),
        _ => issue.as_code().to_string(),
    }
}

fn object_counts_from_data(data: &InvestigationData) -> ReleaseObjectCounts {
    ReleaseObjectCounts {
        entities: data.entities.len() as u64,
        relationships: data.relationships.len() as u64,
        evidence: data.sources.len() as u64,
        findings: data.findings.len() as u64,
        property_assertions: data.property_assertions.len() as u64,
        audit_entries: data.audit.len() as u64,
    }
}

fn subtract_counts(
    before: &ReleaseObjectCounts,
    after: &ReleaseObjectCounts,
) -> ReleaseObjectCounts {
    ReleaseObjectCounts {
        entities: before.entities.saturating_sub(after.entities),
        relationships: before.relationships.saturating_sub(after.relationships),
        evidence: before.evidence.saturating_sub(after.evidence),
        findings: before.findings.saturating_sub(after.findings),
        property_assertions: before
            .property_assertions
            .saturating_sub(after.property_assertions),
        audit_entries: before.audit_entries.saturating_sub(after.audit_entries),
    }
}

pub(crate) fn sanitize_filename_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if matches!(ch, '-' | '_' | ' ') && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "case".into()
    } else {
        trimmed.to_string()
    }
}

fn looks_like_private_key(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    lowered.contains("secret_key")
        || lowered.contains("private_key")
        || lowered.contains("-----begin private key-----")
        || lowered.contains("-----begin ed25519 private key-----")
}

/// Convenience fingerprint helper re-export for API responses.
pub fn fingerprint_public_key_hex(public_key_hex: &str) -> Result<String, CustodyError> {
    let bytes = hex::decode(public_key_hex.trim())
        .map_err(|error| CustodyError::InvalidHex(error.to_string()))?;
    Ok(key_fingerprint(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AuditKind, Entity, EntityKind, Fields, Identity, Investigation, Provenance, now,
    };

    fn sample_case(marking: Marking) -> InvestigationData {
        let timestamp = now();
        let investigation_id = Uuid::from_u128(1);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Custody Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let mut clear = Entity {
            id: Uuid::from_u128(10),
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "clear.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        };
        clear.fields.push("marking", "tlp:clear");
        let mut red = Entity {
            id: Uuid::from_u128(11),
            investigation_id,
            seq: 2,
            kind: EntityKind::Domain,
            value: "red.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        };
        red.fields.push("marking", "tlp:red");
        data.entities.push(clear);
        data.entities.push(red);
        let identity = Identity {
            user_id: "analyst".into(),
            machine_name: "lab".into(),
        };
        let mut entry = AuditEntry::new(
            investigation_id,
            1,
            &identity,
            AuditKind::InvestigationCreated,
            "created",
            Fields::new(),
            Vec::new(),
        );
        entry.id = Uuid::from_u128(20);
        entry.occurred_at = Timestamp::from_timestamp(1_700_000_000, 0).expect("ts");
        entry.seal_with_prev("");
        data.audit.push(entry);
        data
    }

    #[test]
    fn custody_audit_report_verifies_chain_and_orders_newest_first() {
        let data = sample_case(Marking::TlpGreen);
        let report =
            custody_audit_report_view(data.investigation.id, &data.audit, Some(10)).expect("ok");
        assert!(report.valid);
        assert_eq!(report.entry_count, 1);
        assert_eq!(report.genesis_hash, AUDIT_CHAIN_GENESIS);
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].prev_hash, AUDIT_CHAIN_GENESIS);
        assert_eq!(report.entries[0].entry_hash, data.audit[0].hash);
    }

    #[test]
    fn release_preview_refuses_when_case_exceeds_ceiling() {
        let data = sample_case(Marking::TlpRed);
        let preview = release_preview_view(&data, Marking::TlpClear, CustodyReleaseFormat::Json);
        assert!(preview.case_exceeds_ceiling);
        assert!(preview.reason.is_some());
        assert_eq!(preview.kept.entities, 0);
    }

    #[test]
    fn release_preview_reports_kept_and_redacted_parity() {
        let data = sample_case(Marking::TlpGreen);
        let preview = release_preview_view(&data, Marking::TlpGreen, CustodyReleaseFormat::Json);
        assert!(!preview.case_exceeds_ceiling);
        assert_eq!(preview.kept.entities, 1);
        assert_eq!(preview.redacted.entities, 1);
        assert_eq!(preview.kept.entities + preview.redacted.entities, 2);
    }

    #[test]
    fn release_filename_is_safe_and_format_tagged() {
        let name = release_filename(
            "Custody Case!",
            Marking::TlpGreen,
            CustodyReleaseFormat::Html,
        );
        assert!(name.starts_with("os-int-release-custody-case-"));
        assert!(name.ends_with(".html"));
        assert!(!name.contains('!'));
    }

    #[test]
    fn signature_verify_rejects_private_key_material() {
        let error = signature_verify_view(
            None,
            Some("hello"),
            Some("aa"),
            r#"{"secret_key_hex":"deadbeef","public_key_hex":"ab"}"#,
        )
        .expect_err("private");
        assert!(error.contains("private key"), "{error}");
    }
}
