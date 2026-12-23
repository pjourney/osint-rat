//! NATO Admiralty System grading (STANAG 2511 / ICD 203) and pure corroboration analysis.
//!
//! Ratings are compact two-character codes (`A1`‥`F6`). Grading never mutates
//! [`crate::model::Provenance`]. Corroboration analysis walks [`InvestigationData`] only —
//! no SQLite I/O — and collapses sources that share a normalized origin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::finding::Finding;
use super::source::Source;
use super::workspace::InvestigationData;

/// Reserved property-bag key for an explicit origin group on a [`Source`].
pub const ORIGIN_GROUP_FIELD: &str = "origin_group";

/// Reserved property-bag key for an upstream source UUID on a [`Source`].
pub const UPSTREAM_SOURCE_ID_FIELD: &str = "upstream_source_id";

/// Source reliability letter (A–F).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceReliability {
    /// Completely reliable.
    A,
    /// Usually reliable.
    B,
    /// Fairly reliable.
    C,
    /// Not usually reliable.
    D,
    /// Unreliable.
    E,
    /// Reliability cannot be judged.
    F,
}

impl SourceReliability {
    pub const ALL: [SourceReliability; 6] = [
        SourceReliability::A,
        SourceReliability::B,
        SourceReliability::C,
        SourceReliability::D,
        SourceReliability::E,
        SourceReliability::F,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SourceReliability::A => "A",
            SourceReliability::B => "B",
            SourceReliability::C => "C",
            SourceReliability::D => "D",
            SourceReliability::E => "E",
            SourceReliability::F => "F",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SourceReliability::A => "Completely reliable",
            SourceReliability::B => "Usually reliable",
            SourceReliability::C => "Fairly reliable",
            SourceReliability::D => "Not usually reliable",
            SourceReliability::E => "Unreliable",
            SourceReliability::F => "Reliability cannot be judged",
        }
    }

    /// Higher is stronger (A = 5 … F = 0).
    pub fn rank(self) -> u8 {
        match self {
            SourceReliability::A => 5,
            SourceReliability::B => 4,
            SourceReliability::C => 3,
            SourceReliability::D => 2,
            SourceReliability::E => 1,
            SourceReliability::F => 0,
        }
    }

    fn parse_letter(value: char) -> Option<Self> {
        match value.to_ascii_uppercase() {
            'A' => Some(SourceReliability::A),
            'B' => Some(SourceReliability::B),
            'C' => Some(SourceReliability::C),
            'D' => Some(SourceReliability::D),
            'E' => Some(SourceReliability::E),
            'F' => Some(SourceReliability::F),
            _ => None,
        }
    }
}

/// Information credibility digit (1–6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InfoCredibility {
    /// Confirmed by other sources.
    One,
    /// Probably true.
    Two,
    /// Possibly true.
    Three,
    /// Doubtful.
    Four,
    /// Improbable.
    Five,
    /// Truth cannot be judged.
    Six,
}

impl InfoCredibility {
    pub const ALL: [InfoCredibility; 6] = [
        InfoCredibility::One,
        InfoCredibility::Two,
        InfoCredibility::Three,
        InfoCredibility::Four,
        InfoCredibility::Five,
        InfoCredibility::Six,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            InfoCredibility::One => "1",
            InfoCredibility::Two => "2",
            InfoCredibility::Three => "3",
            InfoCredibility::Four => "4",
            InfoCredibility::Five => "5",
            InfoCredibility::Six => "6",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            InfoCredibility::One => "Confirmed by other sources",
            InfoCredibility::Two => "Probably true",
            InfoCredibility::Three => "Possibly true",
            InfoCredibility::Four => "Doubtful",
            InfoCredibility::Five => "Improbable",
            InfoCredibility::Six => "Truth cannot be judged",
        }
    }

    /// Higher is stronger (1 = 5 … 6 = 0).
    pub fn rank(self) -> u8 {
        match self {
            InfoCredibility::One => 5,
            InfoCredibility::Two => 4,
            InfoCredibility::Three => 3,
            InfoCredibility::Four => 2,
            InfoCredibility::Five => 1,
            InfoCredibility::Six => 0,
        }
    }

    fn parse_digit(value: char) -> Option<Self> {
        match value {
            '1' => Some(InfoCredibility::One),
            '2' => Some(InfoCredibility::Two),
            '3' => Some(InfoCredibility::Three),
            '4' => Some(InfoCredibility::Four),
            '5' => Some(InfoCredibility::Five),
            '6' => Some(InfoCredibility::Six),
            _ => None,
        }
    }
}

/// Compact NATO Admiralty rating (`A1`‥`F6`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AdmiraltyRating {
    pub reliability: SourceReliability,
    pub credibility: InfoCredibility,
}

impl AdmiraltyRating {
    pub fn new(reliability: SourceReliability, credibility: InfoCredibility) -> Self {
        Self {
            reliability,
            credibility,
        }
    }

    pub fn as_str(self) -> &'static str {
        match (self.reliability, self.credibility) {
            (SourceReliability::A, InfoCredibility::One) => "A1",
            (SourceReliability::A, InfoCredibility::Two) => "A2",
            (SourceReliability::A, InfoCredibility::Three) => "A3",
            (SourceReliability::A, InfoCredibility::Four) => "A4",
            (SourceReliability::A, InfoCredibility::Five) => "A5",
            (SourceReliability::A, InfoCredibility::Six) => "A6",
            (SourceReliability::B, InfoCredibility::One) => "B1",
            (SourceReliability::B, InfoCredibility::Two) => "B2",
            (SourceReliability::B, InfoCredibility::Three) => "B3",
            (SourceReliability::B, InfoCredibility::Four) => "B4",
            (SourceReliability::B, InfoCredibility::Five) => "B5",
            (SourceReliability::B, InfoCredibility::Six) => "B6",
            (SourceReliability::C, InfoCredibility::One) => "C1",
            (SourceReliability::C, InfoCredibility::Two) => "C2",
            (SourceReliability::C, InfoCredibility::Three) => "C3",
            (SourceReliability::C, InfoCredibility::Four) => "C4",
            (SourceReliability::C, InfoCredibility::Five) => "C5",
            (SourceReliability::C, InfoCredibility::Six) => "C6",
            (SourceReliability::D, InfoCredibility::One) => "D1",
            (SourceReliability::D, InfoCredibility::Two) => "D2",
            (SourceReliability::D, InfoCredibility::Three) => "D3",
            (SourceReliability::D, InfoCredibility::Four) => "D4",
            (SourceReliability::D, InfoCredibility::Five) => "D5",
            (SourceReliability::D, InfoCredibility::Six) => "D6",
            (SourceReliability::E, InfoCredibility::One) => "E1",
            (SourceReliability::E, InfoCredibility::Two) => "E2",
            (SourceReliability::E, InfoCredibility::Three) => "E3",
            (SourceReliability::E, InfoCredibility::Four) => "E4",
            (SourceReliability::E, InfoCredibility::Five) => "E5",
            (SourceReliability::E, InfoCredibility::Six) => "E6",
            (SourceReliability::F, InfoCredibility::One) => "F1",
            (SourceReliability::F, InfoCredibility::Two) => "F2",
            (SourceReliability::F, InfoCredibility::Three) => "F3",
            (SourceReliability::F, InfoCredibility::Four) => "F4",
            (SourceReliability::F, InfoCredibility::Five) => "F5",
            (SourceReliability::F, InfoCredibility::Six) => "F6",
        }
    }

    pub fn label(self) -> String {
        format!(
            "{} — {}; {}",
            self.as_str(),
            self.reliability.label(),
            self.credibility.label()
        )
    }

    /// Strict parse: case-insensitive trim; exact two-character `A1`‥`F6` only.
    ///
    /// Never coerces unknown strings to a default grade.
    pub fn parse(value: &str) -> Result<Self, AdmiraltyError> {
        let trimmed = value.trim();
        if trimmed.len() != 2 {
            return Err(AdmiraltyError(trimmed.to_string()));
        }
        let mut chars = trimmed.chars();
        let Some(letter) = chars.next() else {
            return Err(AdmiraltyError(trimmed.to_string()));
        };
        let Some(digit) = chars.next() else {
            return Err(AdmiraltyError(trimmed.to_string()));
        };
        let reliability = SourceReliability::parse_letter(letter)
            .ok_or_else(|| AdmiraltyError(trimmed.to_string()))?;
        let credibility = InfoCredibility::parse_digit(digit)
            .ok_or_else(|| AdmiraltyError(trimmed.to_string()))?;
        Ok(Self {
            reliability,
            credibility,
        })
    }

    /// Higher is stronger: reliability first, then credibility.
    pub fn strength(self) -> (u8, u8) {
        (self.reliability.rank(), self.credibility.rank())
    }
}

impl fmt::Display for AdmiraltyRating {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for AdmiraltyRating {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AdmiraltyRating {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Unrecognised or malformed Admiralty string at a trust boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmiraltyError(pub String);

impl fmt::Display for AdmiraltyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid Admiralty rating {:?}; use exact A1..F6 (case-insensitive)",
            self.0
        )
    }
}

impl std::error::Error for AdmiraltyError {}

/// Ranking helpers so callers can sort without ad-hoc string compares.
pub fn reliability_rank(value: SourceReliability) -> u8 {
    value.rank()
}

pub fn credibility_rank(value: InfoCredibility) -> u8 {
    value.rank()
}

/// Corroboration outcome for one claim group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorroborationStatus {
    /// At least two distinct independent origins.
    Corroborated,
    /// Multiple source rows or claims collapse to a single origin (circular / echo).
    SingleOriginEcho,
    /// One claim or zero attributed sources.
    Uncorroborated,
}

impl CorroborationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            CorroborationStatus::Corroborated => "corroborated",
            CorroborationStatus::SingleOriginEcho => "single_origin_echo",
            CorroborationStatus::Uncorroborated => "uncorroborated",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CorroborationStatus::Corroborated => "Corroborated",
            CorroborationStatus::SingleOriginEcho => "Single-origin echo",
            CorroborationStatus::Uncorroborated => "Uncorroborated",
        }
    }
}

/// What kind of claim a corroboration group represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    Assertion,
    Finding,
}

impl ClaimKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ClaimKind::Assertion => "assertion",
            ClaimKind::Finding => "finding",
        }
    }
}

/// One analytically grouped claim and its origin analysis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorroborationClaim {
    pub kind: ClaimKind,
    /// Stable group key (entity/key/value or finding id).
    pub claim_key: String,
    pub entity_id: Option<Uuid>,
    pub assertion_ids: Vec<Uuid>,
    pub finding_ids: Vec<Uuid>,
    pub source_ids: Vec<Uuid>,
    pub origins: Vec<String>,
    pub distinct_sources: u64,
    pub distinct_origins: u64,
    pub status: CorroborationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strongest_admiralty: Option<AdmiraltyRating>,
    pub circular_warnings: Vec<String>,
}

/// Deterministic corroboration report for an investigation snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorroborationReport {
    pub claims: Vec<CorroborationClaim>,
    pub corroborated: u64,
    pub single_origin_echo: u64,
    pub uncorroborated: u64,
    pub circular_warning_count: u64,
}

/// Deterministic origin key for a source's provenance root.
///
/// Prefer an explicit `origin_group` field, then `upstream_source_id`, then a normalized
/// URL host, then collector, then kind+title, then the source id itself.
pub fn origin_signature(source: &Source) -> String {
    if let Some(group) = source.fields.get(ORIGIN_GROUP_FIELD) {
        let normalized = normalize_token(group);
        if !normalized.is_empty() {
            return format!("origin:group:{normalized}");
        }
    }
    if let Some(upstream) = source.fields.get(UPSTREAM_SOURCE_ID_FIELD) {
        let trimmed = upstream.trim();
        if Uuid::parse_str(trimmed).is_ok() {
            return format!("origin:upstream:{trimmed}");
        }
        let normalized = normalize_token(trimmed);
        if !normalized.is_empty() {
            return format!("origin:upstream:{normalized}");
        }
    }
    if let Some(url) = source.url.as_deref()
        && let Some(host) = normalize_url_host(url)
    {
        return format!("origin:host:{host}");
    }
    if let Some(collector) = source.collector.as_deref() {
        let normalized = normalize_token(collector);
        if !normalized.is_empty() {
            return format!("origin:collector:{normalized}");
        }
    }
    let title = normalize_token(&source.title);
    if !title.is_empty() {
        return format!("origin:kind:{}:{title}", source.kind.as_str());
    }
    format!("origin:source:{}", source.id)
}

/// Analyze active property assertions and findings for independent corroboration vs echo.
pub fn analyze_corroboration(data: &InvestigationData) -> CorroborationReport {
    let sources_by_id: BTreeMap<Uuid, &Source> = data
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let mut claims = Vec::new();
    claims.extend(analyze_assertion_claims(data, &sources_by_id));
    claims.extend(analyze_finding_claims(data, &sources_by_id));
    claims.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.claim_key.cmp(&right.claim_key))
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });
    let mut corroborated = 0_u64;
    let mut single_origin_echo = 0_u64;
    let mut uncorroborated = 0_u64;
    let mut circular_warning_count = 0_u64;
    for claim in &claims {
        match claim.status {
            CorroborationStatus::Corroborated => corroborated += 1,
            CorroborationStatus::SingleOriginEcho => single_origin_echo += 1,
            CorroborationStatus::Uncorroborated => uncorroborated += 1,
        }
        circular_warning_count += claim.circular_warnings.len() as u64;
    }
    CorroborationReport {
        claims,
        corroborated,
        single_origin_echo,
        uncorroborated,
        circular_warning_count,
    }
}

fn analyze_assertion_claims(
    data: &InvestigationData,
    sources_by_id: &BTreeMap<Uuid, &Source>,
) -> Vec<CorroborationClaim> {
    let mut groups: BTreeMap<(Uuid, String, String), Vec<&PropertyAssertion>> = BTreeMap::new();
    for assertion in &data.property_assertions {
        if !assertion.is_active() {
            continue;
        }
        let key = (
            assertion.entity_id,
            assertion.key.clone(),
            normalize_claim_value(&assertion.value),
        );
        groups.entry(key).or_default().push(assertion);
    }
    let mut claims = Vec::new();
    for ((entity_id, key, value), assertions) in groups {
        let mut assertion_ids: Vec<Uuid> = assertions.iter().map(|item| item.id).collect();
        assertion_ids.sort_unstable();
        let mut source_ids: BTreeSet<Uuid> = BTreeSet::new();
        let mut grades: Vec<AdmiraltyRating> = Vec::new();
        for assertion in &assertions {
            if let Some(source_id) = assertion.source_id {
                source_ids.insert(source_id);
            }
            if let Some(grade) = assertion.admiralty {
                grades.push(grade);
            }
        }
        for source_id in &source_ids {
            if let Some(source) = sources_by_id.get(source_id)
                && let Some(grade) = source.admiralty
            {
                grades.push(grade);
            }
        }
        let claim_key = format!("assertion:{entity_id}:{key}:{value}");
        claims.push(build_claim(
            ClaimKind::Assertion,
            claim_key,
            Some(entity_id),
            assertion_ids,
            Vec::new(),
            source_ids,
            sources_by_id,
            &grades,
            assertions.len(),
        ));
    }
    claims
}

fn analyze_finding_claims(
    data: &InvestigationData,
    sources_by_id: &BTreeMap<Uuid, &Source>,
) -> Vec<CorroborationClaim> {
    let mut groups: BTreeMap<String, Vec<&Finding>> = BTreeMap::new();
    for finding in &data.findings {
        let key = normalize_claim_value(&finding.title);
        groups.entry(key).or_default().push(finding);
    }
    let mut claims = Vec::new();
    for (title_key, findings) in groups {
        let mut finding_ids: Vec<Uuid> = findings.iter().map(|item| item.id).collect();
        finding_ids.sort_unstable();
        let mut source_ids: BTreeSet<Uuid> = BTreeSet::new();
        let mut grades: Vec<AdmiraltyRating> = Vec::new();
        for finding in &findings {
            for source_id in &finding.source_ids {
                source_ids.insert(*source_id);
            }
            if let Some(grade) = finding.admiralty {
                grades.push(grade);
            }
        }
        for source_id in &source_ids {
            if let Some(source) = sources_by_id.get(source_id)
                && let Some(grade) = source.admiralty
            {
                grades.push(grade);
            }
        }
        let claim_key = format!("finding:{title_key}");
        claims.push(build_claim(
            ClaimKind::Finding,
            claim_key,
            None,
            Vec::new(),
            finding_ids,
            source_ids,
            sources_by_id,
            &grades,
            findings.len(),
        ));
    }
    claims
}

#[allow(clippy::too_many_arguments)]
fn build_claim(
    kind: ClaimKind,
    claim_key: String,
    entity_id: Option<Uuid>,
    assertion_ids: Vec<Uuid>,
    finding_ids: Vec<Uuid>,
    source_ids: BTreeSet<Uuid>,
    sources_by_id: &BTreeMap<Uuid, &Source>,
    grades: &[AdmiraltyRating],
    claim_row_count: usize,
) -> CorroborationClaim {
    let mut origins: BTreeSet<String> = BTreeSet::new();
    let mut ordered_source_ids: Vec<Uuid> = source_ids.iter().copied().collect();
    ordered_source_ids.sort_unstable();
    for source_id in &ordered_source_ids {
        if let Some(source) = sources_by_id.get(source_id) {
            origins.insert(origin_signature(source));
        } else {
            origins.insert(format!("origin:missing:{source_id}"));
        }
    }
    let ordered_origins: Vec<String> = origins.iter().cloned().collect();
    let distinct_sources = ordered_source_ids.len() as u64;
    let distinct_origins = ordered_origins.len() as u64;
    let status = classify_status(claim_row_count, distinct_sources, distinct_origins);
    let strongest_admiralty = strongest_grade(grades);
    let mut circular_warnings = Vec::new();
    if status == CorroborationStatus::SingleOriginEcho {
        circular_warnings.push(format!(
            "{}: {} source row(s) collapse to one origin ({})",
            claim_key,
            distinct_sources,
            ordered_origins.first().map(String::as_str).unwrap_or("?")
        ));
    }
    if grades
        .iter()
        .any(|grade| grade.credibility == InfoCredibility::One)
        && distinct_origins < 2
    {
        circular_warnings.push(format!(
            "{claim_key}: Admiralty credibility 1 (Confirmed by other sources) with fewer than two distinct origins"
        ));
    }
    circular_warnings.sort();
    circular_warnings.dedup();
    CorroborationClaim {
        kind,
        claim_key,
        entity_id,
        assertion_ids,
        finding_ids,
        source_ids: ordered_source_ids,
        origins: ordered_origins,
        distinct_sources,
        distinct_origins,
        status,
        strongest_admiralty,
        circular_warnings,
    }
}

fn classify_status(
    claim_row_count: usize,
    distinct_sources: u64,
    distinct_origins: u64,
) -> CorroborationStatus {
    if distinct_origins >= 2 {
        return CorroborationStatus::Corroborated;
    }
    if distinct_sources >= 2 && distinct_origins == 1 {
        return CorroborationStatus::SingleOriginEcho;
    }
    if claim_row_count >= 2 && distinct_origins == 1 && distinct_sources >= 1 {
        return CorroborationStatus::SingleOriginEcho;
    }
    CorroborationStatus::Uncorroborated
}

fn strongest_grade(grades: &[AdmiraltyRating]) -> Option<AdmiraltyRating> {
    grades.iter().copied().max_by_key(|grade| grade.strength())
}

fn normalize_claim_value(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn normalize_token(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_whitespace() { '_' } else { ch })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

fn normalize_url_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Finding, Investigation, Marking, Provenance,
        Source, SourceKind, now,
    };

    fn sample_investigation() -> Investigation {
        Investigation {
            id: Uuid::from_u128(1),
            name: "case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn source(id: u128, url: Option<&str>, title: &str) -> Source {
        Source {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: SourceKind::Web,
            title: title.into(),
            url: url.map(str::to_string),
            retrieved_at: now(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    fn finding(id: u128, title: &str, source_ids: Vec<Uuid>) -> Finding {
        Finding {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            page_id: None,
            title: title.into(),
            details: String::new(),
            confidence: Confidence::Medium,
            provenance: Provenance::Analyst,
            source_ids,
            marking: Marking::Unmarked,
            admiralty: None,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn assertion(
        id: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        source_id: Option<Uuid>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            source_id,
            asserted_by: String::new(),
            asserted_at: now(),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    #[test]
    fn parses_exact_a1_through_f6_case_insensitively() {
        assert_eq!(
            AdmiraltyRating::parse("b2").expect("b2"),
            AdmiraltyRating::new(SourceReliability::B, InfoCredibility::Two)
        );
        assert_eq!(AdmiraltyRating::parse("A1").expect("A1").as_str(), "A1");
        assert_eq!(AdmiraltyRating::parse(" f6 ").expect("f6").as_str(), "F6");
        assert!(AdmiraltyRating::parse("A").is_err());
        assert!(AdmiraltyRating::parse("A7").is_err());
        assert!(AdmiraltyRating::parse("G1").is_err());
        assert!(AdmiraltyRating::parse("B2x").is_err());
        assert!(AdmiraltyRating::parse("").is_err());
        assert!(AdmiraltyRating::parse("probably true").is_err());
    }

    #[test]
    fn serde_round_trips_as_compact_string() {
        let rating = AdmiraltyRating::parse("C3").expect("C3");
        let json = serde_json::to_string(&rating).expect("json");
        assert_eq!(json, "\"C3\"");
        let decoded: AdmiraltyRating = serde_json::from_str(&json).expect("decode");
        assert_eq!(decoded, rating);
        assert!(serde_json::from_str::<AdmiraltyRating>("\"Z9\"").is_err());
    }

    #[test]
    fn ranks_prefer_stronger_grades() {
        assert!(reliability_rank(SourceReliability::A) > reliability_rank(SourceReliability::F));
        assert!(credibility_rank(InfoCredibility::One) > credibility_rank(InfoCredibility::Six));
        let weak = AdmiraltyRating::parse("F6").expect("F6");
        let strong = AdmiraltyRating::parse("A1").expect("A1");
        assert!(strong.strength() > weak.strength());
    }

    #[test]
    fn origin_signature_collapses_same_host() {
        let left = source(10, Some("https://WWW.Example.com/a"), "Mirror A");
        let right = source(11, Some("http://example.com/b"), "Mirror B");
        assert_eq!(origin_signature(&left), origin_signature(&right));
        assert_eq!(origin_signature(&left), "origin:host:example.com");
        let other = source(12, Some("https://other.news/story"), "Other");
        assert_ne!(origin_signature(&left), origin_signature(&other));
    }

    #[test]
    fn origin_group_field_overrides_url() {
        let mut item = source(20, Some("https://example.com/x"), "Grouped");
        item.fields.push(ORIGIN_GROUP_FIELD, "wire-service-alpha");
        assert_eq!(origin_signature(&item), "origin:group:wire-service-alpha");
    }

    #[test]
    fn independent_origins_are_corroborated() {
        let entity = Uuid::from_u128(100);
        let left = source(1, Some("https://alpha.example/a"), "A");
        let right = source(2, Some("https://beta.example/b"), "B");
        let mut data = InvestigationData::empty(sample_investigation());
        data.entities.push(Entity {
            id: entity,
            investigation_id: Uuid::from_u128(1),
            seq: 1,
            kind: EntityKind::Domain,
            value: "example.com".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: vec![left.id, right.id],
            created_at: now(),
            updated_at: now(),
        });
        data.sources = vec![left.clone(), right.clone()];
        data.property_assertions = vec![
            assertion(30, entity, "registrar", "Example", Some(left.id)),
            assertion(31, entity, "registrar", "Example", Some(right.id)),
        ];
        let report = analyze_corroboration(&data);
        let claim = report
            .claims
            .iter()
            .find(|item| item.kind == ClaimKind::Assertion)
            .expect("assertion claim");
        assert_eq!(claim.status, CorroborationStatus::Corroborated);
        assert_eq!(claim.distinct_origins, 2);
        assert_eq!(report.corroborated, 1);
    }

    #[test]
    fn single_origin_echo_chamber_is_detected() {
        let left = source(1, Some("https://echo.example/a"), "A");
        let right = source(2, Some("https://echo.example/b"), "B");
        let mut data = InvestigationData::empty(sample_investigation());
        data.sources = vec![left.clone(), right.clone()];
        data.findings = vec![finding(40, "Shared claim", vec![left.id, right.id])];
        let report = analyze_corroboration(&data);
        assert_eq!(report.single_origin_echo, 1);
        let claim = &report.claims[0];
        assert_eq!(claim.status, CorroborationStatus::SingleOriginEcho);
        assert!(!claim.circular_warnings.is_empty());
    }

    #[test]
    fn credibility_one_without_corroboration_warns() {
        let alone = source(1, Some("https://solo.example/a"), "Solo");
        let mut graded = finding(50, "Alone", vec![alone.id]);
        graded.admiralty = Some(AdmiraltyRating::parse("B1").expect("B1"));
        let mut data = InvestigationData::empty(sample_investigation());
        data.sources = vec![alone];
        data.findings = vec![graded];
        let report = analyze_corroboration(&data);
        let claim = &report.claims[0];
        assert_eq!(claim.status, CorroborationStatus::Uncorroborated);
        assert!(
            claim
                .circular_warnings
                .iter()
                .any(|warning| warning.contains("credibility 1")),
            "{:?}",
            claim.circular_warnings
        );
    }

    #[test]
    fn grading_does_not_touch_provenance() {
        let mut item = source(1, Some("https://example.com"), "x");
        item.provenance = Provenance::Agent;
        item.admiralty = Some(AdmiraltyRating::parse("A1").expect("A1"));
        assert_eq!(item.provenance, Provenance::Agent);
        assert_eq!(item.provenance.badge(), "AI");
    }
}
