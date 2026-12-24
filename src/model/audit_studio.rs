//! Audit Trail, Tamper-Evidence & Forensic Custody Explorer Studio.
//!
//! Pure builders over the investigation SHA-256 audit hash chain. No SQLite.
//! Callers load [`InvestigationData`]. Chain verification always runs on the
//! original append-only sequence so TLP redaction cannot hide tampering.
//! Above-ceiling entity, evidence, link, and hypothesis labels are replaced
//! with `[REDACTED]` before search, telemetry, or event payloads are built.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::SecondsFormat;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::audit::{
    AUDIT_CHAIN_GENESIS, AuditEntry, AuditKind, AuditVerifyReport, hash_audit_entry,
    verify_audit_chain,
};
use super::common::{Fields, Timestamp};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::workspace::InvestigationData;

/// Default page size for the forensic event ledger.
pub const DEFAULT_AUDIT_STUDIO_LIMIT: usize = 200;
/// Hard cap on `limit`.
pub const MAX_AUDIT_STUDIO_LIMIT: usize = 1_000;
/// Replacement token for above-ceiling labels, values, and identifiers.
pub const AUDIT_STUDIO_REDACTED: &str = "[REDACTED]";
/// Minimum hidden-term length so short tokens cannot over-redact the ledger.
const MIN_HIDDEN_TERM_LEN: usize = 3;

/// Query options for [`build_audit_studio`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditStudioOptions {
    pub marking_ceiling: Option<Marking>,
    pub event_kind: Option<AuditKind>,
    pub actor: Option<String>,
    pub q: Option<String>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub limit: Option<usize>,
}

/// Studio assembly errors mapped by the HTTP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditStudioError {
    BadRequest(String),
    NotFound(String),
}

impl AuditStudioError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound(_))
    }
}

impl std::fmt::Display for AuditStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) | Self::NotFound(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AuditStudioError {}

/// Live SHA-256 hash-chain verification over the full original sequence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditStudioChainVerification {
    pub verified: bool,
    pub total_events: usize,
    pub verified_events: usize,
    pub genesis_hash: String,
    pub tip_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_broken_seq: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

/// One UTC day of audit activity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditStudioActivityBucket {
    pub date: String,
    pub count: usize,
}

/// Deterministic telemetry over the filtered, TLP-redacted ledger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditStudioSummary {
    pub filtered_count: usize,
    pub unique_actors: usize,
    pub event_kind_counts: BTreeMap<String, usize>,
    pub actor_counts: BTreeMap<String, usize>,
    pub sensitive_event_count: usize,
    pub activity_buckets: Vec<AuditStudioActivityBucket>,
}

/// One forensic ledger row. Hashes stay original; labels may be redacted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditStudioEvent {
    pub seq: i64,
    pub timestamp: Timestamp,
    pub event_kind: String,
    pub actor: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    pub prev_hash: String,
    pub event_hash: String,
    pub chain_ok: bool,
    pub redacted_target: bool,
    pub summary: String,
    pub details: BTreeMap<String, String>,
}

/// Read-only Audit Chain Explorer payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditStudioView {
    pub investigation_id: Uuid,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_ceiling: Option<Marking>,
    pub chain_verification: AuditStudioChainVerification,
    pub summary: AuditStudioSummary,
    pub events: Vec<AuditStudioEvent>,
    pub available_kinds: Vec<String>,
    pub available_actors: Vec<String>,
}

/// Parses `limit`. Missing → default 200. Valid range 1..=1000.
pub fn parse_audit_studio_limit(raw: Option<&str>) -> Result<usize, String> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(DEFAULT_AUDIT_STUDIO_LIMIT);
    };
    let parsed: usize = value
        .parse()
        .map_err(|_| format!("limit must be an integer between 1 and {MAX_AUDIT_STUDIO_LIMIT}"))?;
    if parsed == 0 || parsed > MAX_AUDIT_STUDIO_LIMIT {
        return Err(format!(
            "limit must be between 1 and {MAX_AUDIT_STUDIO_LIMIT}"
        ));
    }
    Ok(parsed)
}

/// Builds the read-only audit studio. Never writes SQLite.
pub fn build_audit_studio(
    data: &InvestigationData,
    options: &AuditStudioOptions,
) -> Result<AuditStudioView, AuditStudioError> {
    if let Some(ceiling) = options.marking_ceiling
        && data.investigation.marking.exceeds(ceiling)
    {
        return Err(AuditStudioError::not_found("investigation not found"));
    }
    let limit = match options.limit {
        None => DEFAULT_AUDIT_STUDIO_LIMIT,
        Some(value) => parse_audit_studio_limit(Some(&value.to_string()))
            .map_err(AuditStudioError::bad_request)?,
    };
    if let (Some(from), Some(to)) = (options.from, options.to)
        && from > to
    {
        return Err(AuditStudioError::bad_request("from must be <= to"));
    }
    let chain_verification = verify_studio_chain(&data.audit);
    let chain_ok_by_seq = chain_ok_flags(&data.audit, &chain_verification);
    let hidden = hidden_catalog(data, options.marking_ceiling);
    let mut redacted_events: Vec<AuditStudioEvent> = data
        .audit
        .iter()
        .map(|entry| redact_event(entry, &hidden, chain_ok_by_seq.get(&entry.seq).copied()))
        .collect();
    let available_kinds =
        unique_sorted(redacted_events.iter().map(|event| event.event_kind.clone()));
    let available_actors = unique_sorted(redacted_events.iter().map(|event| event.actor.clone()));
    redacted_events.retain(|event| event_matches_filters(event, options));
    redacted_events.sort_by_key(|event| std::cmp::Reverse(event.seq));
    let summary = summarize_events(&redacted_events);
    if redacted_events.len() > limit {
        redacted_events.truncate(limit);
    }
    Ok(AuditStudioView {
        investigation_id: data.investigation.id,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
        marking_ceiling: options.marking_ceiling,
        chain_verification,
        summary,
        events: redacted_events,
        available_kinds,
        available_actors,
    })
}

fn verify_studio_chain(entries: &[AuditEntry]) -> AuditStudioChainVerification {
    let report: AuditVerifyReport = verify_audit_chain(entries);
    let verified_events = match report.first_broken_index {
        Some(index) => index,
        None => report.entry_count,
    };
    let first_broken_seq = report
        .first_broken_index
        .and_then(|index| entries.get(index).map(|entry| entry.seq));
    let tip_hash = if report.valid {
        report.head_hash
    } else {
        entries
            .get(verified_events.saturating_sub(1))
            .map(|entry| entry.hash.clone())
            .unwrap_or_default()
    };
    AuditStudioChainVerification {
        verified: report.valid,
        total_events: report.entry_count,
        verified_events,
        genesis_hash: AUDIT_CHAIN_GENESIS.to_string(),
        tip_hash,
        first_broken_seq,
        failure_reason: report.error,
    }
}

fn chain_ok_flags(
    entries: &[AuditEntry],
    verification: &AuditStudioChainVerification,
) -> BTreeMap<i64, bool> {
    let mut flags = BTreeMap::new();
    let mut prefix_ok = true;
    let mut expected_prev = AUDIT_CHAIN_GENESIS.to_string();
    for entry in entries {
        let recomputed = hash_audit_entry(&entry.prev_hash, entry);
        let link_ok = prefix_ok && entry.prev_hash == expected_prev && entry.hash == recomputed;
        flags.insert(entry.seq, link_ok);
        if !link_ok {
            prefix_ok = false;
        } else {
            expected_prev = entry.hash.clone();
        }
    }
    if !verification.verified
        && let Some(broken) = verification.first_broken_seq
    {
        for (seq, flag) in flags.iter_mut() {
            if *seq >= broken {
                *flag = false;
            }
        }
    }
    flags
}

struct HiddenCatalog {
    ids: HashSet<Uuid>,
    terms: Vec<String>,
}

fn hidden_catalog(data: &InvestigationData, ceiling: Option<Marking>) -> HiddenCatalog {
    let Some(ceiling) = ceiling else {
        return HiddenCatalog {
            ids: HashSet::new(),
            terms: Vec::new(),
        };
    };
    let (visible, _) = redact_investigation(data, ceiling);
    let visible_ids = visible_object_ids(&visible);
    let mut ids = HashSet::new();
    let mut terms = BTreeSet::new();
    collect_hidden_entities(data, &visible_ids, &mut ids, &mut terms);
    collect_hidden_sources(data, &visible_ids, &mut ids, &mut terms);
    collect_hidden_findings(data, &visible_ids, &mut ids, &mut terms);
    collect_hidden_hypotheses(data, &visible_ids, &mut ids, &mut terms);
    collect_hidden_relationships(data, &visible_ids, &mut ids, &mut terms);
    collect_hidden_events(data, &visible_ids, &mut ids, &mut terms);
    let mut terms: Vec<String> = terms.into_iter().collect();
    terms.sort_by_key(|term| std::cmp::Reverse(term.len()));
    HiddenCatalog { ids, terms }
}

fn visible_object_ids(data: &InvestigationData) -> HashSet<Uuid> {
    let mut ids = HashSet::new();
    ids.extend(data.entities.iter().map(|entity| entity.id));
    ids.extend(data.sources.iter().map(|source| source.id));
    ids.extend(data.findings.iter().map(|finding| finding.id));
    ids.extend(data.hypotheses.iter().map(|hypothesis| hypothesis.id));
    ids.extend(data.relationships.iter().map(|link| link.id));
    ids.extend(data.events.iter().map(|event| event.id));
    ids
}

fn collect_hidden_entities(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for entity in &data.entities {
        if visible_ids.contains(&entity.id) {
            continue;
        }
        ids.insert(entity.id);
        push_hidden_term(terms, &entity.id.to_string());
        push_hidden_term(terms, &entity.value);
        push_hidden_term(terms, &entity.label);
        push_hidden_term(terms, entity.display_name());
        push_hidden_term(terms, &entity.short_ref().to_string());
    }
}

fn collect_hidden_sources(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for source in &data.sources {
        if visible_ids.contains(&source.id) {
            continue;
        }
        ids.insert(source.id);
        push_hidden_term(terms, &source.id.to_string());
        push_hidden_term(terms, &source.title);
        push_hidden_term(terms, &source.short_ref().to_string());
        if let Some(url) = &source.url {
            push_hidden_term(terms, url);
        }
    }
}

fn collect_hidden_findings(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for finding in &data.findings {
        if visible_ids.contains(&finding.id) {
            continue;
        }
        ids.insert(finding.id);
        push_hidden_term(terms, &finding.id.to_string());
        push_hidden_term(terms, &finding.title);
        push_hidden_term(terms, &finding.short_ref().to_string());
    }
}

fn collect_hidden_hypotheses(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for hypothesis in &data.hypotheses {
        if visible_ids.contains(&hypothesis.id) {
            continue;
        }
        ids.insert(hypothesis.id);
        push_hidden_term(terms, &hypothesis.id.to_string());
        push_hidden_term(terms, &hypothesis.title);
        push_hidden_term(terms, &hypothesis.statement);
        push_hidden_term(terms, &hypothesis.short_ref().to_string());
    }
}

fn collect_hidden_relationships(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for link in &data.relationships {
        if visible_ids.contains(&link.id) {
            continue;
        }
        ids.insert(link.id);
        push_hidden_term(terms, &link.id.to_string());
        push_hidden_term(terms, &link.short_ref().to_string());
        push_hidden_term(terms, &link.notes);
    }
}

fn collect_hidden_events(
    data: &InvestigationData,
    visible_ids: &HashSet<Uuid>,
    ids: &mut HashSet<Uuid>,
    terms: &mut BTreeSet<String>,
) {
    for event in &data.events {
        if visible_ids.contains(&event.id) {
            continue;
        }
        ids.insert(event.id);
        push_hidden_term(terms, &event.id.to_string());
        push_hidden_term(terms, &event.title);
        push_hidden_term(terms, &event.short_ref().to_string());
    }
}

fn push_hidden_term(terms: &mut BTreeSet<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.len() >= MIN_HIDDEN_TERM_LEN {
        terms.insert(trimmed.to_string());
    }
}

fn redact_event(
    entry: &AuditEntry,
    hidden: &HiddenCatalog,
    chain_ok: Option<bool>,
) -> AuditStudioEvent {
    let mut redacted_target = entry.target_ids.iter().any(|id| hidden.ids.contains(id));
    let (summary, summary_hit) = redact_text(&entry.summary, &hidden.terms);
    redacted_target |= summary_hit;
    let reason_raw = entry.details.get("reason").unwrap_or("").to_string();
    let (reason, reason_hit) = redact_text(&reason_raw, &hidden.terms);
    redacted_target |= reason_hit;
    let mut details = BTreeMap::new();
    for (key, value) in &entry.details.0 {
        let (redacted_value, value_hit) = redact_text(value, &hidden.terms);
        redacted_target |= value_hit;
        details.insert(key.clone(), redacted_value);
    }
    let target_id = match entry.target_ids.first() {
        None => None,
        Some(id) if hidden.ids.contains(id) => Some(AUDIT_STUDIO_REDACTED.to_string()),
        Some(id) => {
            let raw = id.to_string();
            let (redacted, hit) = redact_text(&raw, &hidden.terms);
            if hit {
                redacted_target = true;
                Some(AUDIT_STUDIO_REDACTED.to_string())
            } else {
                Some(redacted)
            }
        }
    };
    if entry.target_ids.iter().any(|id| hidden.ids.contains(id)) {
        redacted_target = true;
    }
    AuditStudioEvent {
        seq: entry.seq,
        timestamp: entry.occurred_at,
        event_kind: entry.kind.as_str().to_string(),
        actor: entry.actor.clone(),
        reason,
        target_id,
        prev_hash: entry.prev_hash.clone(),
        event_hash: entry.hash.clone(),
        chain_ok: chain_ok.unwrap_or(false),
        redacted_target,
        summary,
        details,
    }
}

fn redact_text(input: &str, terms: &[String]) -> (String, bool) {
    if input.is_empty() || terms.is_empty() {
        return (input.to_string(), false);
    }
    let mut output = input.to_string();
    let mut hit = false;
    for term in terms {
        if term.is_empty() {
            continue;
        }
        if let Some(replaced) = replace_ignore_ascii_case(&output, term) {
            output = replaced;
            hit = true;
        }
    }
    (output, hit)
}

fn replace_ignore_ascii_case(haystack: &str, needle: &str) -> Option<String> {
    let hay_lower = haystack.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    if needle_lower.is_empty() || !hay_lower.contains(&needle_lower) {
        return None;
    }
    let mut output = String::new();
    let mut cursor = 0;
    while cursor < haystack.len() {
        let remaining_lower = &hay_lower[cursor..];
        let Some(relative) = remaining_lower.find(&needle_lower) else {
            output.push_str(&haystack[cursor..]);
            break;
        };
        let start = cursor + relative;
        output.push_str(&haystack[cursor..start]);
        output.push_str(AUDIT_STUDIO_REDACTED);
        cursor = start + needle.len();
    }
    Some(output)
}

fn event_matches_filters(event: &AuditStudioEvent, options: &AuditStudioOptions) -> bool {
    if let Some(kind) = options.event_kind
        && event.event_kind != kind.as_str()
    {
        return false;
    }
    if let Some(actor) = options
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        && !event.actor.eq_ignore_ascii_case(actor)
    {
        return false;
    }
    if let Some(from) = options.from
        && event.timestamp < from
    {
        return false;
    }
    if let Some(to) = options.to
        && event.timestamp > to
    {
        return false;
    }
    if let Some(query) = options
        .q
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return event_matches_query(event, query);
    }
    true
}

fn event_matches_query(event: &AuditStudioEvent, query: &str) -> bool {
    let needle = query.to_ascii_lowercase();
    if event.summary.to_ascii_lowercase().contains(&needle) {
        return true;
    }
    if event.reason.to_ascii_lowercase().contains(&needle) {
        return true;
    }
    if event.actor.to_ascii_lowercase().contains(&needle) {
        return true;
    }
    event.details.iter().any(|(key, value)| {
        key.to_ascii_lowercase().contains(&needle) || value.to_ascii_lowercase().contains(&needle)
    })
}

fn summarize_events(events: &[AuditStudioEvent]) -> AuditStudioSummary {
    let mut event_kind_counts = BTreeMap::new();
    let mut actor_counts = BTreeMap::new();
    let mut buckets: BTreeMap<String, usize> = BTreeMap::new();
    let mut sensitive_event_count = 0usize;
    for event in events {
        *event_kind_counts
            .entry(event.event_kind.clone())
            .or_insert(0) += 1;
        *actor_counts.entry(event.actor.clone()).or_insert(0) += 1;
        let date = event
            .timestamp
            .to_rfc3339_opts(SecondsFormat::Secs, true)
            .chars()
            .take(10)
            .collect::<String>();
        *buckets.entry(date).or_insert(0) += 1;
        if is_sensitive_kind(&event.event_kind) {
            sensitive_event_count += 1;
        }
    }
    let unique_actors = actor_counts.len();
    let activity_buckets = buckets
        .into_iter()
        .map(|(date, count)| AuditStudioActivityBucket { date, count })
        .collect();
    AuditStudioSummary {
        filtered_count: events.len(),
        unique_actors,
        event_kind_counts,
        actor_counts,
        sensitive_event_count,
        activity_buckets,
    }
}

fn is_sensitive_kind(kind: &str) -> bool {
    matches!(
        kind,
        "marking_changed"
            | "export"
            | "custody_release_export"
            | "dossier_export"
            | "notebook_export"
            | "release_signed"
            | "member_added"
            | "member_role_changed"
            | "member_removed"
            | "entities_merged"
            | "entity_unmerged"
            | "ingest_commit"
            | "stix_import_commit"
            | "archive_import_commit"
            | "blueprint_apply"
    )
}

fn unique_sorted(values: impl Iterator<Item = String>) -> Vec<String> {
    let set: BTreeSet<String> = values.filter(|value| !value.trim().is_empty()).collect();
    set.into_iter().collect()
}

/// Convenience: details map from a [`Fields`] bag after redaction is applied by the builder.
pub fn details_map(fields: &Fields) -> BTreeMap<String, String> {
    let mut details = BTreeMap::new();
    for (key, value) in &fields.0 {
        details.insert(key.clone(), value.clone());
    }
    details
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::now;
    use crate::model::entity::{Entity, EntityKind};
    use crate::model::identity::Identity;
    use crate::model::investigation::Investigation;
    use crate::model::{Provenance, hash_audit_entry};

    fn sample_investigation(marking: Marking) -> InvestigationData {
        let timestamp = Timestamp::from_timestamp(1_700_000_000, 0).expect("ts");
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Audit Studio Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        })
    }

    struct SealedEntrySpec<'a> {
        investigation_id: Uuid,
        seq: i64,
        kind: AuditKind,
        actor: &'a str,
        summary: &'a str,
        details: Fields,
        target_ids: Vec<Uuid>,
        prev: &'a str,
        occurred_at: Timestamp,
    }

    fn sealed_entry(spec: SealedEntrySpec<'_>) -> AuditEntry {
        let identity = Identity {
            user_id: spec.actor.into(),
            machine_name: "lab".into(),
        };
        let mut entry = AuditEntry::new(
            spec.investigation_id,
            spec.seq,
            &identity,
            spec.kind,
            spec.summary,
            spec.details,
            spec.target_ids,
        );
        entry.id = Uuid::from_u128(100 + spec.seq as u128);
        entry.occurred_at = spec.occurred_at;
        entry.seal_with_prev(spec.prev);
        entry
    }

    fn chain_of_three(data: &mut InvestigationData) {
        let t0 = Timestamp::from_timestamp(1_700_000_000, 0).expect("t0");
        let t1 = Timestamp::from_timestamp(1_700_086_400, 0).expect("t1");
        let t2 = Timestamp::from_timestamp(1_700_172_800, 0).expect("t2");
        let first = sealed_entry(SealedEntrySpec {
            investigation_id: data.investigation.id,
            seq: 1,
            kind: AuditKind::InvestigationCreated,
            actor: "alice",
            summary: "created case",
            details: Fields::new(),
            target_ids: Vec::new(),
            prev: "",
            occurred_at: t0,
        });
        let mut details = Fields::new();
        details.push("reason", "analyst export");
        let second = sealed_entry(SealedEntrySpec {
            investigation_id: data.investigation.id,
            seq: 2,
            kind: AuditKind::Export,
            actor: "bob",
            summary: "Exported investigation",
            details,
            target_ids: Vec::new(),
            prev: &first.hash,
            occurred_at: t1,
        });
        let third = sealed_entry(SealedEntrySpec {
            investigation_id: data.investigation.id,
            seq: 3,
            kind: AuditKind::EntityCreated,
            actor: "alice",
            summary: "created entity clear.example",
            details: Fields::new(),
            target_ids: Vec::new(),
            prev: &second.hash,
            occurred_at: t2,
        });
        data.audit = vec![first, second, third];
    }

    fn red_entity(investigation_id: Uuid) -> Entity {
        let timestamp = now();
        let mut entity = Entity {
            id: Uuid::from_u128(11),
            investigation_id,
            seq: 2,
            kind: EntityKind::Domain,
            value: "secret-red.example".into(),
            label: "Secret Red Host".into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        };
        entity.fields.push("marking", "tlp:red");
        entity
    }

    #[test]
    fn intact_chain_verifies_and_orders_newest_first() {
        let mut data = sample_investigation(Marking::TlpGreen);
        chain_of_three(&mut data);
        let view = build_audit_studio(&data, &AuditStudioOptions::default()).expect("ok");
        assert!(view.passive_only);
        assert!(view.zero_writeback);
        assert!(view.tlp_enforced);
        assert!(view.chain_verification.verified);
        assert_eq!(view.chain_verification.total_events, 3);
        assert_eq!(view.chain_verification.verified_events, 3);
        assert_eq!(view.chain_verification.genesis_hash, AUDIT_CHAIN_GENESIS);
        assert_eq!(view.chain_verification.tip_hash, data.audit[2].hash);
        assert!(view.chain_verification.first_broken_seq.is_none());
        assert_eq!(view.events[0].seq, 3);
        assert_eq!(view.events[1].seq, 2);
        assert_eq!(view.events[2].seq, 1);
        assert!(view.events.iter().all(|event| event.chain_ok));
        assert_eq!(view.summary.filtered_count, 3);
        assert_eq!(view.summary.unique_actors, 2);
        assert_eq!(view.summary.sensitive_event_count, 1);
        assert_eq!(
            view.available_actors,
            vec!["alice".to_string(), "bob".to_string()]
        );
    }

    #[test]
    fn tampered_hash_reports_exact_first_broken_seq() {
        let mut data = sample_investigation(Marking::TlpGreen);
        chain_of_three(&mut data);
        data.audit[1].summary = "tampered payload".into();
        let view = build_audit_studio(&data, &AuditStudioOptions::default()).expect("ok");
        assert!(!view.chain_verification.verified);
        assert_eq!(view.chain_verification.first_broken_seq, Some(2));
        assert_eq!(view.chain_verification.verified_events, 1);
        assert!(view.chain_verification.failure_reason.is_some());
        let broken = view
            .events
            .iter()
            .find(|event| event.seq == 2)
            .expect("seq 2");
        assert!(!broken.chain_ok);
        let later = view
            .events
            .iter()
            .find(|event| event.seq == 3)
            .expect("seq 3");
        assert!(!later.chain_ok);
        let first = view
            .events
            .iter()
            .find(|event| event.seq == 1)
            .expect("seq 1");
        assert!(first.chain_ok);
    }

    #[test]
    fn tampered_prev_hash_is_detected() {
        let mut data = sample_investigation(Marking::TlpGreen);
        chain_of_three(&mut data);
        data.audit[2].prev_hash = "deadbeef".into();
        data.audit[2].hash = hash_audit_entry(&data.audit[2].prev_hash, &data.audit[2]);
        let view = build_audit_studio(&data, &AuditStudioOptions::default()).expect("ok");
        assert!(!view.chain_verification.verified);
        assert_eq!(view.chain_verification.first_broken_seq, Some(3));
    }

    #[test]
    fn filters_by_kind_actor_window_and_query() {
        let mut data = sample_investigation(Marking::TlpGreen);
        chain_of_three(&mut data);
        let by_kind = build_audit_studio(
            &data,
            &AuditStudioOptions {
                event_kind: Some(AuditKind::Export),
                ..AuditStudioOptions::default()
            },
        )
        .expect("kind");
        assert_eq!(by_kind.events.len(), 1);
        assert_eq!(by_kind.events[0].event_kind, "export");
        let by_actor = build_audit_studio(
            &data,
            &AuditStudioOptions {
                actor: Some("BOB".into()),
                ..AuditStudioOptions::default()
            },
        )
        .expect("actor");
        assert_eq!(by_actor.events.len(), 1);
        assert_eq!(by_actor.events[0].actor, "bob");
        let from = Timestamp::from_timestamp(1_700_086_400, 0).expect("from");
        let to = Timestamp::from_timestamp(1_700_086_400, 0).expect("to");
        let window = build_audit_studio(
            &data,
            &AuditStudioOptions {
                from: Some(from),
                to: Some(to),
                ..AuditStudioOptions::default()
            },
        )
        .expect("window");
        assert_eq!(window.events.len(), 1);
        assert_eq!(window.events[0].seq, 2);
        let query = build_audit_studio(
            &data,
            &AuditStudioOptions {
                q: Some("analyst export".into()),
                ..AuditStudioOptions::default()
            },
        )
        .expect("q");
        assert_eq!(query.events.len(), 1);
        assert_eq!(query.events[0].reason, "analyst export");
    }

    #[test]
    fn above_ceiling_investigation_is_not_found() {
        let data = sample_investigation(Marking::TlpRed);
        let error = build_audit_studio(
            &data,
            &AuditStudioOptions {
                marking_ceiling: Some(Marking::TlpGreen),
                ..AuditStudioOptions::default()
            },
        )
        .expect_err("hidden");
        assert!(error.is_not_found());
    }

    #[test]
    fn redacts_above_ceiling_labels_and_blocks_query_oracle() {
        let mut data = sample_investigation(Marking::TlpGreen);
        let entity = red_entity(data.investigation.id);
        let entity_id = entity.id;
        data.entities.push(entity);
        let t0 = Timestamp::from_timestamp(1_700_000_000, 0).expect("t0");
        let mut details = Fields::new();
        details.push("label", "Secret Red Host");
        details.push("value", "secret-red.example");
        let entry = sealed_entry(SealedEntrySpec {
            investigation_id: data.investigation.id,
            seq: 1,
            kind: AuditKind::EntityCreated,
            actor: "alice",
            summary: "created entity secret-red.example",
            details,
            target_ids: vec![entity_id],
            prev: "",
            occurred_at: t0,
        });
        data.audit = vec![entry];
        let view = build_audit_studio(
            &data,
            &AuditStudioOptions {
                marking_ceiling: Some(Marking::TlpGreen),
                ..AuditStudioOptions::default()
            },
        )
        .expect("ok");
        assert_eq!(view.events.len(), 1);
        assert!(view.events[0].redacted_target);
        assert_eq!(
            view.events[0].target_id.as_deref(),
            Some(AUDIT_STUDIO_REDACTED)
        );
        assert!(!view.events[0].summary.contains("secret-red.example"));
        assert!(!view.events[0].summary.contains("Secret Red Host"));
        let encoded = serde_json::to_string(&view).expect("json");
        assert!(!encoded.contains("secret-red.example"), "{encoded}");
        assert!(!encoded.contains("Secret Red Host"), "{encoded}");
        assert!(!encoded.contains(&entity_id.to_string()), "{encoded}");
        let oracle = build_audit_studio(
            &data,
            &AuditStudioOptions {
                marking_ceiling: Some(Marking::TlpGreen),
                q: Some("secret-red.example".into()),
                ..AuditStudioOptions::default()
            },
        )
        .expect("oracle");
        assert!(oracle.events.is_empty());
        assert_eq!(oracle.summary.filtered_count, 0);
    }

    #[test]
    fn invalid_limit_is_rejected() {
        assert!(parse_audit_studio_limit(Some("0")).is_err());
        assert!(parse_audit_studio_limit(Some("1001")).is_err());
        assert!(parse_audit_studio_limit(Some("abc")).is_err());
        assert_eq!(
            parse_audit_studio_limit(None).expect("default"),
            DEFAULT_AUDIT_STUDIO_LIMIT
        );
        let mut data = sample_investigation(Marking::TlpClear);
        chain_of_three(&mut data);
        let error = build_audit_studio(
            &data,
            &AuditStudioOptions {
                limit: Some(0),
                ..AuditStudioOptions::default()
            },
        )
        .expect_err("limit");
        assert!(!error.is_not_found());
    }

    #[test]
    fn limit_truncates_after_newest_first_sort() {
        let mut data = sample_investigation(Marking::TlpGreen);
        chain_of_three(&mut data);
        let view = build_audit_studio(
            &data,
            &AuditStudioOptions {
                limit: Some(2),
                ..AuditStudioOptions::default()
            },
        )
        .expect("ok");
        assert_eq!(view.summary.filtered_count, 3);
        assert_eq!(view.events.len(), 2);
        assert_eq!(view.events[0].seq, 3);
        assert_eq!(view.events[1].seq, 2);
    }
}
