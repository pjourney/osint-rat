//! Cryptographic Ed25519 release attestation for offline chain-of-custody.
//!
//! Pure types, deterministic SHA-256 manifests, and Ed25519 sign/verify live here.
//! File-tree hashing helpers are separated below the pure crypto surface. No SQLite.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use getrandom::{SysRng, rand_core::UnwrapErr};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::marking::Marking;
use crate::paths::is_safe_relative_path;

/// Attestation schema version.
pub const SCHEMA_VERSION: u32 = 1;
/// Signing algorithm identifier embedded in every attestation.
pub const ALGORITHM: &str = "ed25519-sha256";
/// Domain separation prefix hashed/signed with the canonical payload.
pub const DOMAIN_PREFIX: &[u8] = b"os-int-release-attestation-v1\n";
/// Default attestation filename when signing a directory.
pub const DEFAULT_ATTESTATION_NAME: &str = "release-attestation.json";
/// Prefix for [`key_fingerprint`].
pub const FINGERPRINT_PREFIX: &str = "sha256:";
const FINGERPRINT_HEX_CHARS: usize = 16;
const HASH_BUFFER_SIZE: usize = 64 * 1024;
const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ED25519_SECRET_KEY_BYTES: usize = 32;
const ED25519_SIGNATURE_BYTES: usize = 64;
const MAX_WALK_DEPTH: u32 = 64;

/// One content-addressed file listed in a release attestation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestFileEntry {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

/// Signed release attestation (schema version 1).
///
/// `manifest_sha256` is the lowercase hex SHA-256 of
/// `DOMAIN_PREFIX || canonical_json(unsigned_payload)`, where the unsigned payload is this
/// object with `manifest_sha256` and `signature_hex` omitted and object keys sorted. The
/// Ed25519 signature covers the same domain-separated bytes.
///
/// `key_fingerprint` is `sha256:` plus the first 16 lowercase hex characters of
/// `SHA-256(public_key_bytes)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAttestation {
    pub schema_version: u32,
    pub algorithm: String,
    pub signer_label: String,
    pub public_key_hex: String,
    pub key_fingerprint: String,
    pub signed_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub investigation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_chain_tip: Option<String>,
    pub files: Vec<ManifestFileEntry>,
    pub manifest_sha256: String,
    pub signature_hex: String,
}

/// Private signing key material written by `os-int release keygen`.
///
/// Never print `secret_key_hex` to stdout, stderr, audit details, or error messages.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateKeyFile {
    pub algorithm: String,
    pub label: String,
    pub secret_key_hex: String,
    pub public_key_hex: String,
    pub key_fingerprint: String,
}

impl std::fmt::Debug for PrivateKeyFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PrivateKeyFile")
            .field("algorithm", &self.algorithm)
            .field("label", &self.label)
            .field("secret_key_hex", &"[REDACTED]")
            .field("public_key_hex", &self.public_key_hex)
            .field("key_fingerprint", &self.key_fingerprint)
            .finish()
    }
}

/// Public verifying key companion written next to the private key as `<path>.pub`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicKeyFile {
    pub algorithm: String,
    pub label: String,
    pub public_key_hex: String,
    pub key_fingerprint: String,
}

/// Options for building and signing a release attestation.
#[derive(Clone, Debug, Default)]
pub struct SignOptions {
    pub signer_label: String,
    pub investigation_id: Option<Uuid>,
    pub max_marking: Option<Marking>,
    pub audit_chain_tip: Option<String>,
    pub signed_at: Option<DateTime<Utc>>,
}

/// Options controlling offline verification against a target path.
#[derive(Clone, Debug)]
pub struct VerifyOptions {
    /// When verifying a directory, treat unexpected extra files as failures.
    pub strict_files: bool,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self { strict_files: true }
    }
}

/// One issue found while verifying a release attestation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VerificationIssue {
    HashMismatch {
        relative_path: String,
        expected: String,
        actual: String,
    },
    MissingFile {
        relative_path: String,
    },
    UnexpectedFile {
        relative_path: String,
    },
    SignatureInvalid,
    ManifestDigestMismatch {
        expected: String,
        actual: String,
    },
    PublicKeyMismatch {
        expected_fingerprint: String,
        actual_fingerprint: String,
    },
    UnsafePath {
        relative_path: String,
    },
    InvalidAttestation {
        detail: String,
    },
}

impl VerificationIssue {
    pub fn as_code(&self) -> &'static str {
        match self {
            Self::HashMismatch { .. } => "hash_mismatch",
            Self::MissingFile { .. } => "missing_file",
            Self::UnexpectedFile { .. } => "unexpected_file",
            Self::SignatureInvalid => "signature_invalid",
            Self::ManifestDigestMismatch { .. } => "manifest_digest_mismatch",
            Self::PublicKeyMismatch { .. } => "public_key_mismatch",
            Self::UnsafePath { .. } => "unsafe_path",
            Self::InvalidAttestation { .. } => "invalid_attestation",
        }
    }
}

/// Offline verification report. Requires no database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub valid: bool,
    pub key_fingerprint: String,
    pub signer_label: String,
    pub files_verified: usize,
    pub issues: Vec<VerificationIssue>,
}

/// Errors from custody operations that are not verification failures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustodyError {
    EmptySignerLabel,
    InvalidHex(String),
    InvalidKeyLength,
    InvalidSignatureLength,
    Io(String),
    Path(String),
    Json(String),
    Exists(String),
    Crypto(String),
}

impl std::fmt::Display for CustodyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptySignerLabel => write!(formatter, "signer label must be a non-empty string"),
            Self::InvalidHex(detail) => write!(formatter, "invalid hex: {detail}"),
            Self::InvalidKeyLength => write!(formatter, "Ed25519 key must be 32 bytes"),
            Self::InvalidSignatureLength => write!(formatter, "Ed25519 signature must be 64 bytes"),
            Self::Io(detail)
            | Self::Path(detail)
            | Self::Json(detail)
            | Self::Exists(detail)
            | Self::Crypto(detail) => write!(formatter, "{detail}"),
        }
    }
}

impl std::error::Error for CustodyError {}

impl From<io::Error> for CustodyError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<serde_json::Error> for CustodyError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.to_string())
    }
}

/// Hex SHA-256 digest of arbitrary bytes (lowercase).
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// `sha256:` + first 16 hex chars of `SHA-256(public_key_bytes)`.
pub fn key_fingerprint(public_key_bytes: &[u8]) -> String {
    let digest = sha256_hex(public_key_bytes);
    format!(
        "{FINGERPRINT_PREFIX}{}",
        &digest[..FINGERPRINT_HEX_CHARS.min(digest.len())]
    )
}

/// Default attestation output path for a signed target.
pub fn default_attestation_path(target: &Path) -> PathBuf {
    if target.is_dir() {
        target.join(DEFAULT_ATTESTATION_NAME)
    } else {
        let mut name = target.as_os_str().to_os_string();
        name.push(".attestation.json");
        PathBuf::from(name)
    }
}

/// Generates an Ed25519 keypair and writes private + `.pub` companion files.
///
/// On Unix the private key file mode is set to `0o600`. Refuses to overwrite unless `force`.
/// Returns the public key path and material (never the secret).
pub fn generate_keypair(
    output: &Path,
    label: &str,
    force: bool,
) -> Result<(PathBuf, PublicKeyFile), CustodyError> {
    let label = normalize_label(label)?;
    let public_path = public_key_companion_path(output);
    if !force {
        if output.exists() {
            return Err(CustodyError::Exists(format!(
                "refusing to overwrite existing key file {}; pass --force",
                output.display()
            )));
        }
        if public_path.exists() {
            return Err(CustodyError::Exists(format!(
                "refusing to overwrite existing public key file {}; pass --force",
                public_path.display()
            )));
        }
    }
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let signing_key = SigningKey::generate(&mut UnwrapErr(SysRng));
    let verifying_key = signing_key.verifying_key();
    let public_bytes = verifying_key.to_bytes();
    let public_key_hex = hex::encode(public_bytes);
    let fingerprint = key_fingerprint(&public_bytes);
    let private = PrivateKeyFile {
        algorithm: ALGORITHM.to_string(),
        label: label.clone(),
        secret_key_hex: hex::encode(signing_key.to_bytes()),
        public_key_hex: public_key_hex.clone(),
        key_fingerprint: fingerprint.clone(),
    };
    let public = PublicKeyFile {
        algorithm: ALGORITHM.to_string(),
        label,
        public_key_hex,
        key_fingerprint: fingerprint,
    };
    write_private_key_file(output, &private)?;
    write_public_key_file(&public_path, &public)?;
    Ok((public_path, public))
}

/// Loads a private key file. Callers must not log or print `secret_key_hex`.
pub fn load_private_key(path: &Path) -> Result<PrivateKeyFile, CustodyError> {
    let raw = fs::read_to_string(path).map_err(|error| {
        CustodyError::Io(format!(
            "could not read private key {}: {error}",
            path.display()
        ))
    })?;
    let key: PrivateKeyFile = serde_json::from_str(&raw)?;
    if key.algorithm != ALGORITHM {
        return Err(CustodyError::Crypto(format!(
            "unsupported key algorithm {:?}; expected {ALGORITHM}",
            key.algorithm
        )));
    }
    let secret = decode_key_hex(&key.secret_key_hex)?;
    if secret.len() != ED25519_SECRET_KEY_BYTES {
        return Err(CustodyError::InvalidKeyLength);
    }
    let public = decode_key_hex(&key.public_key_hex)?;
    if public.len() != ED25519_PUBLIC_KEY_BYTES {
        return Err(CustodyError::InvalidKeyLength);
    }
    let expected = key_fingerprint(&public);
    if key.key_fingerprint != expected {
        return Err(CustodyError::Crypto(
            "private key fingerprint does not match public key bytes".into(),
        ));
    }
    Ok(key)
}

/// Loads a public key from a `.pub` JSON file or a 64-hex verifying key string.
pub fn load_trusted_public_key(path_or_hex: &str) -> Result<PublicKeyFile, CustodyError> {
    let trimmed = path_or_hex.trim();
    if looks_like_hex_key(trimmed) {
        let bytes = decode_key_hex(trimmed)?;
        if bytes.len() != ED25519_PUBLIC_KEY_BYTES {
            return Err(CustodyError::InvalidKeyLength);
        }
        let fingerprint = key_fingerprint(&bytes);
        return Ok(PublicKeyFile {
            algorithm: ALGORITHM.to_string(),
            label: String::new(),
            public_key_hex: hex::encode(bytes),
            key_fingerprint: fingerprint,
        });
    }
    let path = Path::new(trimmed);
    let raw = fs::read_to_string(path).map_err(|error| {
        CustodyError::Io(format!(
            "could not read public key {}: {error}",
            path.display()
        ))
    })?;
    let key: PublicKeyFile = serde_json::from_str(&raw)?;
    if key.algorithm != ALGORITHM {
        return Err(CustodyError::Crypto(format!(
            "unsupported key algorithm {:?}; expected {ALGORITHM}",
            key.algorithm
        )));
    }
    let bytes = decode_key_hex(&key.public_key_hex)?;
    if bytes.len() != ED25519_PUBLIC_KEY_BYTES {
        return Err(CustodyError::InvalidKeyLength);
    }
    let expected = key_fingerprint(&bytes);
    if key.key_fingerprint != expected {
        return Err(CustodyError::Crypto(
            "public key fingerprint does not match public key bytes".into(),
        ));
    }
    Ok(key)
}

/// Builds a signed attestation for a file or directory target.
pub fn sign_target(
    target: &Path,
    private_key: &PrivateKeyFile,
    options: SignOptions,
    attestation_path: &Path,
) -> Result<ReleaseAttestation, CustodyError> {
    let label = if options.signer_label.trim().is_empty() {
        normalize_label(&private_key.label)?
    } else {
        normalize_label(&options.signer_label)?
    };
    let skip = attestation_skip_relative(target, attestation_path)?;
    let files = collect_manifest_files(target, skip.as_deref())?;
    let signed_at = options
        .signed_at
        .unwrap_or_else(Utc::now)
        .with_timezone(&Utc);
    let unsigned = UnsignedAttestation {
        schema_version: SCHEMA_VERSION,
        algorithm: ALGORITHM.to_string(),
        signer_label: label,
        public_key_hex: private_key.public_key_hex.clone(),
        key_fingerprint: private_key.key_fingerprint.clone(),
        signed_at,
        investigation_id: options.investigation_id,
        max_marking: options.max_marking,
        audit_chain_tip: options.audit_chain_tip,
        files,
    };
    let canonical = canonical_payload_bytes(&unsigned)?;
    let digest = domain_separated_digest(&canonical);
    let signing_key = signing_key_from_private(private_key)?;
    let signature = signing_key.sign(&domain_separated_message(&canonical));
    let attestation = ReleaseAttestation {
        schema_version: unsigned.schema_version,
        algorithm: unsigned.algorithm,
        signer_label: unsigned.signer_label,
        public_key_hex: unsigned.public_key_hex,
        key_fingerprint: unsigned.key_fingerprint,
        signed_at: unsigned.signed_at,
        investigation_id: unsigned.investigation_id,
        max_marking: unsigned.max_marking,
        audit_chain_tip: unsigned.audit_chain_tip,
        files: unsigned.files,
        manifest_sha256: hex::encode(digest),
        signature_hex: hex::encode(signature.to_bytes()),
    };
    if let Some(parent) = attestation_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let pretty = serde_json::to_vec_pretty(&attestation)?;
    fs::write(attestation_path, pretty)?;
    Ok(attestation)
}

/// Verifies attestation schema, key binding, manifest digest, and Ed25519 signature.
///
/// Pure crypto check — does **not** walk a file tree. Use [`verify_target`] when the
/// signed files must also match on disk. Never accepts or inspects private key material.
pub fn verify_attestation_crypto(
    attestation: &ReleaseAttestation,
    trusted: &PublicKeyFile,
) -> VerificationReport {
    let mut issues = Vec::new();
    if attestation.schema_version != SCHEMA_VERSION {
        issues.push(VerificationIssue::InvalidAttestation {
            detail: format!(
                "unsupported schema_version {}; expected {SCHEMA_VERSION}",
                attestation.schema_version
            ),
        });
    }
    if attestation.algorithm != ALGORITHM {
        issues.push(VerificationIssue::InvalidAttestation {
            detail: format!(
                "unsupported algorithm {:?}; expected {ALGORITHM}",
                attestation.algorithm
            ),
        });
    }
    let trusted_hex = trusted.public_key_hex.to_ascii_lowercase();
    let reported_hex = attestation.public_key_hex.to_ascii_lowercase();
    if trusted_hex != reported_hex {
        issues.push(VerificationIssue::PublicKeyMismatch {
            expected_fingerprint: trusted.key_fingerprint.clone(),
            actual_fingerprint: attestation.key_fingerprint.clone(),
        });
    }
    let expected_fp = match decode_key_hex(&trusted.public_key_hex) {
        Ok(bytes) => key_fingerprint(&bytes),
        Err(error) => {
            issues.push(VerificationIssue::InvalidAttestation {
                detail: error.to_string(),
            });
            trusted.key_fingerprint.clone()
        }
    };
    if attestation.key_fingerprint != expected_fp && trusted_hex == reported_hex {
        issues.push(VerificationIssue::InvalidAttestation {
            detail: "attestation key_fingerprint does not match public key bytes".into(),
        });
    }
    let unsigned = UnsignedAttestation::from_attestation(attestation);
    let canonical = match canonical_payload_bytes(&unsigned) {
        Ok(bytes) => bytes,
        Err(error) => {
            issues.push(VerificationIssue::InvalidAttestation {
                detail: error.to_string(),
            });
            return VerificationReport {
                valid: false,
                key_fingerprint: attestation.key_fingerprint.clone(),
                signer_label: attestation.signer_label.clone(),
                files_verified: 0,
                issues,
            };
        }
    };
    let recomputed = hex::encode(domain_separated_digest(&canonical));
    if recomputed != attestation.manifest_sha256.to_ascii_lowercase() {
        issues.push(VerificationIssue::ManifestDigestMismatch {
            expected: attestation.manifest_sha256.clone(),
            actual: recomputed,
        });
    }
    match (
        decode_signature_hex(&attestation.signature_hex),
        verifying_key_from_hex(&trusted.public_key_hex),
    ) {
        (Ok(signature), Ok(verifying_key)) => {
            if verifying_key
                .verify(&domain_separated_message(&canonical), &signature)
                .is_err()
            {
                issues.push(VerificationIssue::SignatureInvalid);
            }
        }
        (Err(error), _) | (_, Err(error)) => {
            issues.push(VerificationIssue::InvalidAttestation {
                detail: error.to_string(),
            });
            issues.push(VerificationIssue::SignatureInvalid);
        }
    }
    VerificationReport {
        valid: issues.is_empty(),
        key_fingerprint: if trusted.key_fingerprint.is_empty() {
            expected_fp
        } else {
            trusted.key_fingerprint.clone()
        },
        signer_label: attestation.signer_label.clone(),
        files_verified: 0,
        issues,
    }
}

/// Verifies an Ed25519 signature over `DOMAIN_PREFIX || payload` (release domain separation).
///
/// Stateless. Never accepts private key material.
pub fn verify_signed_payload(
    payload: &[u8],
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<(), CustodyError> {
    let signature = decode_signature_hex(signature_hex)?;
    let verifying_key = verifying_key_from_hex(public_key_hex)?;
    verifying_key
        .verify(&domain_separated_message(payload), &signature)
        .map_err(|_| CustodyError::Crypto("ed25519 signature verification failed".into()))
}

/// Verifies an attestation against a target path using a trusted public key.
///
/// Offline: no database access. Does not trust `attestation.public_key_hex` unless it matches
/// the trusted key supplied by the caller. When `attestation_path` sits inside a directory
/// target, that file is ignored by strict extra-file checks.
pub fn verify_target(
    target: &Path,
    attestation: &ReleaseAttestation,
    trusted: &PublicKeyFile,
    options: VerifyOptions,
    attestation_path: Option<&Path>,
) -> VerificationReport {
    let crypto = verify_attestation_crypto(attestation, trusted);
    let mut issues = crypto.issues;
    let mut files_verified = 0usize;
    let mut listed = std::collections::BTreeSet::new();
    for entry in &attestation.files {
        if !is_safe_manifest_path(&entry.relative_path) {
            issues.push(VerificationIssue::UnsafePath {
                relative_path: entry.relative_path.clone(),
            });
            continue;
        }
        listed.insert(entry.relative_path.clone());
        let absolute = target_join(target, &entry.relative_path);
        let Ok(absolute) = absolute else {
            issues.push(VerificationIssue::MissingFile {
                relative_path: entry.relative_path.clone(),
            });
            continue;
        };
        if !absolute.exists() {
            issues.push(VerificationIssue::MissingFile {
                relative_path: entry.relative_path.clone(),
            });
            continue;
        }
        if absolute
            .symlink_metadata()
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false)
        {
            issues.push(VerificationIssue::MissingFile {
                relative_path: entry.relative_path.clone(),
            });
            continue;
        }
        match hash_file(&absolute) {
            Ok((digest, size)) => {
                if size != entry.size_bytes || digest != entry.sha256.to_ascii_lowercase() {
                    issues.push(VerificationIssue::HashMismatch {
                        relative_path: entry.relative_path.clone(),
                        expected: entry.sha256.clone(),
                        actual: digest,
                    });
                } else {
                    files_verified += 1;
                }
            }
            Err(_) => {
                issues.push(VerificationIssue::MissingFile {
                    relative_path: entry.relative_path.clone(),
                });
            }
        }
    }
    if options.strict_files && target.is_dir() {
        let skip_name = attestation_path
            .and_then(|path| attestation_skip_relative(target, path).ok().flatten())
            .or_else(|| Some(DEFAULT_ATTESTATION_NAME.to_string()));
        match collect_relative_paths(target, skip_name.as_deref()) {
            Ok(present) => {
                for path in present {
                    if !listed.contains(&path) {
                        issues.push(VerificationIssue::UnexpectedFile {
                            relative_path: path,
                        });
                    }
                }
            }
            Err(error) => {
                issues.push(VerificationIssue::InvalidAttestation {
                    detail: error.to_string(),
                });
            }
        }
    }
    VerificationReport {
        valid: issues.is_empty(),
        key_fingerprint: crypto.key_fingerprint,
        signer_label: crypto.signer_label,
        files_verified,
        issues,
    }
}

/// Loads a release attestation JSON file.
pub fn load_attestation(path: &Path) -> Result<ReleaseAttestation, CustodyError> {
    let raw = fs::read_to_string(path).map_err(|error| {
        CustodyError::Io(format!(
            "could not read attestation {}: {error}",
            path.display()
        ))
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// True when a relative path is safe for a manifest entry (no traversal, absolute, NUL, `\`).
pub fn is_safe_manifest_path(path: &str) -> bool {
    if path.contains('\0') {
        return false;
    }
    is_safe_relative_path(path)
}

#[derive(Clone, Debug, Serialize)]
struct UnsignedAttestation {
    algorithm: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    audit_chain_tip: Option<String>,
    files: Vec<ManifestFileEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    investigation_id: Option<Uuid>,
    key_fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_marking: Option<Marking>,
    public_key_hex: String,
    schema_version: u32,
    signed_at: DateTime<Utc>,
    signer_label: String,
}

impl UnsignedAttestation {
    fn from_attestation(attestation: &ReleaseAttestation) -> Self {
        Self {
            algorithm: attestation.algorithm.clone(),
            audit_chain_tip: attestation.audit_chain_tip.clone(),
            files: attestation.files.clone(),
            investigation_id: attestation.investigation_id,
            key_fingerprint: attestation.key_fingerprint.clone(),
            max_marking: attestation.max_marking,
            public_key_hex: attestation.public_key_hex.clone(),
            schema_version: attestation.schema_version,
            signed_at: attestation.signed_at,
            signer_label: attestation.signer_label.clone(),
        }
    }
}

fn canonical_payload_bytes(unsigned: &UnsignedAttestation) -> Result<Vec<u8>, CustodyError> {
    let value = serde_json::to_value(unsigned)?;
    let sorted = sort_json_value(value);
    Ok(serde_json::to_vec(&sorted)?)
}

fn sort_json_value(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<(String, serde_json::Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            let mut sorted = serde_json::Map::new();
            for (key, child) in entries {
                sorted.insert(key, sort_json_value(child));
            }
            serde_json::Value::Object(sorted)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(sort_json_value).collect())
        }
        other => other,
    }
}

fn domain_separated_message(canonical: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(DOMAIN_PREFIX.len() + canonical.len());
    message.extend_from_slice(DOMAIN_PREFIX);
    message.extend_from_slice(canonical);
    message
}

fn domain_separated_digest(canonical: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN_PREFIX);
    hasher.update(canonical);
    hasher.finalize().into()
}

fn normalize_label(label: &str) -> Result<String, CustodyError> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return Err(CustodyError::EmptySignerLabel);
    }
    Ok(trimmed.to_string())
}

fn public_key_companion_path(private_path: &Path) -> PathBuf {
    let mut path = private_path.as_os_str().to_os_string();
    path.push(".pub");
    PathBuf::from(path)
}

fn write_private_key_file(path: &Path, key: &PrivateKeyFile) -> Result<(), CustodyError> {
    let bytes = serde_json::to_vec_pretty(key)?;
    let mut file = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(path)?;
            // Harden before any secret bytes are written (covers --force on a loose mode file).
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            file
        }
        #[cfg(not(unix))]
        {
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(path)?
        }
    };
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}

fn write_public_key_file(path: &Path, key: &PublicKeyFile) -> Result<(), CustodyError> {
    let bytes = serde_json::to_vec_pretty(key)?;
    fs::write(path, bytes)?;
    Ok(())
}

fn looks_like_hex_key(value: &str) -> bool {
    value.len() == ED25519_PUBLIC_KEY_BYTES * 2
        && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn decode_key_hex(value: &str) -> Result<Vec<u8>, CustodyError> {
    hex::decode(value.trim()).map_err(|error| CustodyError::InvalidHex(error.to_string()))
}

fn decode_signature_hex(value: &str) -> Result<Signature, CustodyError> {
    let bytes = decode_key_hex(value)?;
    if bytes.len() != ED25519_SIGNATURE_BYTES {
        return Err(CustodyError::InvalidSignatureLength);
    }
    let mut array = [0u8; ED25519_SIGNATURE_BYTES];
    array.copy_from_slice(&bytes);
    Ok(Signature::from_bytes(&array))
}

fn signing_key_from_private(key: &PrivateKeyFile) -> Result<SigningKey, CustodyError> {
    let bytes = decode_key_hex(&key.secret_key_hex)?;
    if bytes.len() != ED25519_SECRET_KEY_BYTES {
        return Err(CustodyError::InvalidKeyLength);
    }
    let mut array = [0u8; ED25519_SECRET_KEY_BYTES];
    array.copy_from_slice(&bytes);
    Ok(SigningKey::from_bytes(&array))
}

fn verifying_key_from_hex(hex_key: &str) -> Result<VerifyingKey, CustodyError> {
    let bytes = decode_key_hex(hex_key)?;
    if bytes.len() != ED25519_PUBLIC_KEY_BYTES {
        return Err(CustodyError::InvalidKeyLength);
    }
    let mut array = [0u8; ED25519_PUBLIC_KEY_BYTES];
    array.copy_from_slice(&bytes);
    VerifyingKey::from_bytes(&array).map_err(|error| CustodyError::Crypto(error.to_string()))
}

fn collect_manifest_files(
    target: &Path,
    skip_relative: Option<&str>,
) -> Result<Vec<ManifestFileEntry>, CustodyError> {
    if !target.exists() {
        return Err(CustodyError::Path(format!(
            "target path does not exist: {}",
            target.display()
        )));
    }
    if target
        .symlink_metadata()
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(CustodyError::Path(format!(
            "refusing to sign symlink target {}",
            target.display()
        )));
    }
    if target.is_file() {
        let (digest, size) = hash_file(target)?;
        let name = target
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| {
                CustodyError::Path(format!(
                    "target file name is not valid UTF-8: {}",
                    target.display()
                ))
            })?;
        if !is_safe_manifest_path(name) {
            return Err(CustodyError::Path(format!(
                "unsafe target file name {name:?}"
            )));
        }
        return Ok(vec![ManifestFileEntry {
            relative_path: name.to_string(),
            size_bytes: size,
            sha256: digest,
        }]);
    }
    if !target.is_dir() {
        return Err(CustodyError::Path(format!(
            "target is neither a file nor a directory: {}",
            target.display()
        )));
    }
    let mut files = Vec::new();
    walk_dir(target, Path::new(""), skip_relative, 0, &mut files)?;
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

fn walk_dir(
    root: &Path,
    relative: &Path,
    skip_relative: Option<&str>,
    depth: u32,
    files: &mut Vec<ManifestFileEntry>,
) -> Result<(), CustodyError> {
    if depth > MAX_WALK_DEPTH {
        return Err(CustodyError::Path(
            "directory tree is too deep to sign".into(),
        ));
    }
    let absolute = if relative.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative)
    };
    for entry in fs::read_dir(&absolute).map_err(|error| {
        CustodyError::Io(format!("could not read {}: {error}", absolute.display()))
    })? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "." || name_str == ".." {
            continue;
        }
        if name_str.contains('\0') {
            return Err(CustodyError::Path(format!(
                "refusing path with NUL byte under {}",
                absolute.display()
            )));
        }
        let child_relative = if relative.as_os_str().is_empty() {
            PathBuf::from(&*name_str)
        } else {
            relative.join(&*name_str)
        };
        let relative_key = child_relative
            .components()
            .map(|component| match component {
                Component::Normal(part) => part.to_string_lossy().into_owned(),
                _ => String::new(),
            })
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        if !is_safe_manifest_path(&relative_key) {
            return Err(CustodyError::Path(format!(
                "unsafe relative path {relative_key:?}"
            )));
        }
        if skip_relative.is_some_and(|skip| skip == relative_key) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk_dir(root, &child_relative, skip_relative, depth + 1, files)?;
            continue;
        }
        if file_type.is_file() {
            let (digest, size) = hash_file(&entry.path())?;
            files.push(ManifestFileEntry {
                relative_path: relative_key,
                size_bytes: size,
                sha256: digest,
            });
        }
    }
    Ok(())
}

fn collect_relative_paths(
    root: &Path,
    skip_relative: Option<&str>,
) -> Result<Vec<String>, CustodyError> {
    let mut files = Vec::new();
    walk_dir(root, Path::new(""), skip_relative, 0, &mut files)?;
    Ok(files.into_iter().map(|entry| entry.relative_path).collect())
}

fn hash_file(path: &Path) -> Result<(String, u64), CustodyError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; HASH_BUFFER_SIZE];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((hex::encode(hasher.finalize()), total))
}

fn attestation_skip_relative(
    target: &Path,
    attestation_path: &Path,
) -> Result<Option<String>, CustodyError> {
    if !target.is_dir() {
        return Ok(None);
    }
    if attestation_path.as_os_str().is_empty() {
        return Ok(Some(DEFAULT_ATTESTATION_NAME.to_string()));
    }
    let target_canon = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let attestation_canon = if attestation_path.exists() {
        fs::canonicalize(attestation_path).unwrap_or_else(|_| attestation_path.to_path_buf())
    } else if let Some(parent) = attestation_path.parent() {
        let parent_canon = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        parent_canon.join(attestation_path.file_name().unwrap_or_default())
    } else {
        attestation_path.to_path_buf()
    };
    if let Ok(relative) = attestation_canon.strip_prefix(&target_canon) {
        let key = relative
            .components()
            .map(|component| match component {
                Component::Normal(part) => part.to_string_lossy().into_owned(),
                _ => String::new(),
            })
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        if !key.is_empty() && is_safe_manifest_path(&key) {
            return Ok(Some(key));
        }
    }
    Ok(Some(DEFAULT_ATTESTATION_NAME.to_string()))
}

fn target_join(target: &Path, relative: &str) -> Result<PathBuf, CustodyError> {
    if target.is_file() {
        let name = target
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if relative == name {
            return Ok(target.to_path_buf());
        }
        return Err(CustodyError::Path(format!(
            "manifest path {relative:?} does not match file target"
        )));
    }
    Ok(target.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, bytes).expect("write");
    }

    #[test]
    fn keygen_sign_verify_round_trip_single_file() {
        let directory = temp_dir();
        let key_path = directory.path().join("operator.key");
        let (_, public) = generate_keypair(&key_path, "operator", false).expect("keygen");
        let target = directory.path().join("dossier.html");
        write_file(&target, b"<html>evidence</html>");
        let private = load_private_key(&key_path).expect("load private");
        let attestation_path = default_attestation_path(&target);
        let attestation = sign_target(
            &target,
            &private,
            SignOptions {
                signer_label: "operator".into(),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        let report = verify_target(
            &target,
            &attestation,
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(report.valid, "{:?}", report.issues);
        assert_eq!(report.files_verified, 1);
        assert!(public.public_key_hex.len() == 64);
        assert!(
            !serde_json::to_string(&public)
                .expect("json")
                .contains(&private.secret_key_hex)
        );
    }

    #[test]
    fn keygen_sign_verify_round_trip_directory() {
        let directory = temp_dir();
        let key_path = directory.path().join("keys/analyst.key");
        let (_, public) = generate_keypair(&key_path, "analyst", false).expect("keygen");
        let bundle = directory.path().join("export");
        write_file(&bundle.join("nodes.csv"), b"id,label\n1,a\n");
        write_file(&bundle.join("edges.csv"), b"from,to\n1,2\n");
        write_file(&bundle.join("nested/note.txt"), b"note");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&bundle);
        let attestation = sign_target(
            &bundle,
            &private,
            SignOptions {
                signer_label: "analyst".into(),
                max_marking: Some(Marking::TlpGreen),
                audit_chain_tip: Some("ab".repeat(32)),
                investigation_id: Some(Uuid::nil()),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        assert!(attestation_path.exists());
        assert!(
            !attestation
                .files
                .iter()
                .any(|entry| entry.relative_path == DEFAULT_ATTESTATION_NAME)
        );
        let report = verify_target(
            &bundle,
            &load_attestation(&attestation_path).expect("load"),
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(report.valid, "{:?}", report.issues);
        assert_eq!(report.files_verified, 3);
    }

    #[test]
    fn detects_modified_file_bytes() {
        let directory = temp_dir();
        let key_path = directory.path().join("k.key");
        let (_, public) = generate_keypair(&key_path, "lab", false).expect("keygen");
        let target = directory.path().join("payload.bin");
        write_file(&target, b"clean");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&target);
        let attestation = sign_target(
            &target,
            &private,
            SignOptions {
                signer_label: "lab".into(),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        write_file(&target, b"dirty");
        let report = verify_target(
            &target,
            &attestation,
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!report.valid);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::HashMismatch { .. }))
        );
    }

    #[test]
    fn detects_missing_and_unexpected_files() {
        let directory = temp_dir();
        let key_path = directory.path().join("k.key");
        let (_, public) = generate_keypair(&key_path, "lab", false).expect("keygen");
        let bundle = directory.path().join("dir");
        write_file(&bundle.join("a.txt"), b"a");
        write_file(&bundle.join("b.txt"), b"b");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&bundle);
        let attestation = sign_target(
            &bundle,
            &private,
            SignOptions {
                signer_label: "lab".into(),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        fs::remove_file(bundle.join("b.txt")).expect("remove");
        write_file(&bundle.join("c.txt"), b"c");
        let report = verify_target(
            &bundle,
            &attestation,
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!report.valid);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::MissingFile { .. }))
        );
        assert!(
            report
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::UnexpectedFile { .. }))
        );
        let relaxed = verify_target(
            &bundle,
            &attestation,
            &public,
            VerifyOptions {
                strict_files: false,
            },
            Some(&attestation_path),
        );
        assert!(
            relaxed
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::MissingFile { .. }))
        );
        assert!(
            !relaxed
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::UnexpectedFile { .. }))
        );
    }

    #[test]
    fn detects_tampered_metadata_and_wrong_key() {
        let directory = temp_dir();
        let key_path = directory.path().join("a.key");
        let other_path = directory.path().join("b.key");
        let (_, public_a) = generate_keypair(&key_path, "a", false).expect("a");
        let (_, public_b) = generate_keypair(&other_path, "b", false).expect("b");
        let target = directory.path().join("file.txt");
        write_file(&target, b"body");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&target);
        let mut attestation = sign_target(
            &target,
            &private,
            SignOptions {
                signer_label: "a".into(),
                max_marking: Some(Marking::TlpAmber),
                audit_chain_tip: Some("tip".into()),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        attestation.signer_label = "evil".into();
        let report = verify_target(
            &target,
            &attestation,
            &public_a,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!report.valid);
        assert!(report.issues.iter().any(|issue| matches!(
            issue,
            VerificationIssue::SignatureInvalid | VerificationIssue::ManifestDigestMismatch { .. }
        )));
        let mut restored = load_attestation(&attestation_path).expect("reload");
        restored.max_marking = Some(Marking::TlpRed);
        let marking_report = verify_target(
            &target,
            &restored,
            &public_a,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!marking_report.valid);
        let wrong_key = verify_target(
            &target,
            &load_attestation(&attestation_path).expect("reload"),
            &public_b,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!wrong_key.valid);
        assert!(
            wrong_key
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::PublicKeyMismatch { .. }))
        );
    }

    #[test]
    fn detects_path_traversal_in_manifest() {
        let directory = temp_dir();
        let key_path = directory.path().join("k.key");
        let (_, public) = generate_keypair(&key_path, "lab", false).expect("keygen");
        let target = directory.path().join("safe.txt");
        write_file(&target, b"ok");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&target);
        let mut attestation = sign_target(
            &target,
            &private,
            SignOptions {
                signer_label: "lab".into(),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        attestation.files[0].relative_path = "../escape".into();
        let report = verify_target(
            &target,
            &attestation,
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(!report.valid);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| matches!(issue, VerificationIssue::UnsafePath { .. }))
        );
    }

    #[test]
    fn public_key_file_has_no_secret_and_fingerprint_format() {
        let directory = temp_dir();
        let key_path = directory.path().join("secret.key");
        let (pub_path, public) = generate_keypair(&key_path, "ops", false).expect("keygen");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&key_path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let pub_raw = fs::read_to_string(&pub_path).expect("pub");
        let private = load_private_key(&key_path).expect("private");
        assert!(!pub_raw.contains(&private.secret_key_hex));
        assert!(!pub_raw.contains("secret_key"));
        assert!(!format!("{private:?}").contains(&private.secret_key_hex));
        assert!(format!("{private:?}").contains("[REDACTED]"));
        assert_eq!(public.key_fingerprint, private.key_fingerprint);
        assert!(public.key_fingerprint.starts_with("sha256:"));
        assert_eq!(public.key_fingerprint.len(), "sha256:".len() + 16);
    }

    #[cfg(unix)]
    #[test]
    fn force_overwrite_sets_0600_before_writing_secret() {
        use std::os::unix::fs::PermissionsExt;
        let directory = temp_dir();
        let key_path = directory.path().join("loose.key");
        fs::write(&key_path, b"placeholder").expect("seed");
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o644)).expect("chmod");
        let _ = generate_keypair(&key_path, "ops", true).expect("force keygen");
        let mode = fs::metadata(&key_path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let private = load_private_key(&key_path).expect("load");
        assert!(!format!("{private:?}").contains(&private.secret_key_hex));
    }

    #[test]
    fn signed_at_serializes_rfc3339_and_fingerprint_format() {
        use chrono::SecondsFormat;
        let bytes = [0u8; 32];
        let fingerprint = key_fingerprint(&bytes);
        assert!(fingerprint.starts_with(FINGERPRINT_PREFIX));
        assert_eq!(fingerprint.len(), FINGERPRINT_PREFIX.len() + 16);
        let signed_at = DateTime::parse_from_rfc3339("2024-01-02T03:04:05.678Z")
            .expect("ts")
            .with_timezone(&Utc);
        let rendered = signed_at.to_rfc3339_opts(SecondsFormat::Millis, true);
        assert_eq!(rendered, "2024-01-02T03:04:05.678Z");
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks_when_collecting_directory() {
        let directory = temp_dir();
        let key_path = directory.path().join("k.key");
        let (_, public) = generate_keypair(&key_path, "lab", false).expect("keygen");
        let bundle = directory.path().join("dir");
        write_file(&bundle.join("real.txt"), b"real");
        let outside = directory.path().join("outside.txt");
        write_file(&outside, b"outside");
        std::os::unix::fs::symlink(&outside, bundle.join("link.txt")).expect("symlink");
        let private = load_private_key(&key_path).expect("load");
        let attestation_path = default_attestation_path(&bundle);
        let attestation = sign_target(
            &bundle,
            &private,
            SignOptions {
                signer_label: "lab".into(),
                ..SignOptions::default()
            },
            &attestation_path,
        )
        .expect("sign");
        assert_eq!(attestation.files.len(), 1);
        assert_eq!(attestation.files[0].relative_path, "real.txt");
        let report = verify_target(
            &bundle,
            &attestation,
            &public,
            VerifyOptions::default(),
            Some(&attestation_path),
        );
        assert!(report.valid, "{:?}", report.issues);
    }
}
