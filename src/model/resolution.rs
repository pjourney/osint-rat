//! Entity resolution bags: a canonical object plus the constituents it absorbed.
//!
//! Merges are reversible. Constituent rows stay in SQLite; the bag records property and
//! source writes applied to the canonical so unresolve can restore them. Suggestions are
//! scored only — nothing auto-merges. Certificates stay linked to hostnames by graph edges;
//! they are never suggested as the same identity.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Fields, Provenance, Timestamp, now};
use super::entity::{Entity, EntityKind};
use super::ids::{RefKind, ShortRef};
use super::marking::Marking;
use super::target::normalize_url;
use super::workspace::InvestigationData;

/// Special property-write keys for entity columns that are not in `fields`.
pub const LABEL_WRITE_KEY: &str = "__label";
pub const NOTES_WRITE_KEY: &str = "__notes";

/// Canonical unordered pair of distinct entity ids (`entity_a < entity_b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityPair {
    pub entity_a: Uuid,
    pub entity_b: Uuid,
}

/// Why [`EntityPair::try_new`] rejected a pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityPairError {
    SameEntity,
}

impl fmt::Display for EntityPairError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntityPairError::SameEntity => {
                write!(formatter, "entity pair requires two distinct ids")
            }
        }
    }
}

impl std::error::Error for EntityPairError {}

impl EntityPair {
    /// Rejects `a == b` and normalizes so `entity_a < entity_b`.
    pub fn try_new(left: Uuid, right: Uuid) -> Result<Self, EntityPairError> {
        if left == right {
            return Err(EntityPairError::SameEntity);
        }
        if left < right {
            Ok(Self {
                entity_a: left,
                entity_b: right,
            })
        } else {
            Ok(Self {
                entity_a: right,
                entity_b: left,
            })
        }
    }

    pub fn contains(self, entity_id: Uuid) -> bool {
        self.entity_a == entity_id || self.entity_b == entity_id
    }
}

/// Persisted analyst decision that two entities are not the same identity.
///
/// Local to the workbench database (not part of the investigation archive). Loaded into
/// [`InvestigationData`] so suggestion scoring can suppress the pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionRejection {
    pub investigation_id: Uuid,
    pub entity_a: Uuid,
    pub entity_b: Uuid,
    #[serde(default)]
    pub reason: Option<String>,
    pub created_at: Timestamp,
}

impl ResolutionRejection {
    pub fn pair(&self) -> EntityPair {
        EntityPair {
            entity_a: self.entity_a,
            entity_b: self.entity_b,
        }
    }
}

/// Structured evidence that explains why a suggestion was scored.
///
/// [`ResolutionSuggestion::reason`] is derived from this list and must stay consistent with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MatchEvidence {
    /// Entities share a normalized canonical value for the same identity kind.
    CanonicalValueMatch {
        /// Grouping category (`domain_or_hostname`, `url_or_repository`, `ip`, `email`).
        kind: String,
        canonical: String,
        left_value: String,
        right_value: String,
    },
    /// A username entity matches the path handle of a known profile URL.
    UsernameProfileUrl {
        username: String,
        profile_url: String,
        handle: String,
    },
    /// Same-kind Person or Organization names agree after normalization.
    NormalizedName {
        entity_kind: String,
        normalized: String,
        left_value: String,
        right_value: String,
    },
    /// Same-kind entities share a high-selectivity identifier property.
    SharedIdentifier {
        key: String,
        canonical: String,
        left_value: String,
        right_value: String,
    },
    /// Same-kind entities share enough non-hub graph neighbors.
    SharedNeighbors {
        shared_count: u32,
        neighbor_ids: Vec<Uuid>,
        sample_neighbors: Vec<String>,
    },
}

impl MatchEvidence {
    /// Stable sort key so evidence arrays serialize deterministically.
    fn sort_key(&self) -> (u8, String, String, String, String) {
        match self {
            MatchEvidence::CanonicalValueMatch {
                kind,
                canonical,
                left_value,
                right_value,
            } => (
                0,
                kind.clone(),
                canonical.clone(),
                left_value.clone(),
                right_value.clone(),
            ),
            MatchEvidence::UsernameProfileUrl {
                username,
                profile_url,
                handle,
            } => (
                1,
                username.clone(),
                profile_url.clone(),
                handle.clone(),
                String::new(),
            ),
            MatchEvidence::NormalizedName {
                entity_kind,
                normalized,
                left_value,
                right_value,
            } => (
                2,
                entity_kind.clone(),
                normalized.clone(),
                left_value.clone(),
                right_value.clone(),
            ),
            MatchEvidence::SharedIdentifier {
                key,
                canonical,
                left_value,
                right_value,
            } => (
                3,
                key.clone(),
                canonical.clone(),
                left_value.clone(),
                right_value.clone(),
            ),
            MatchEvidence::SharedNeighbors {
                shared_count,
                neighbor_ids,
                sample_neighbors,
            } => (
                4,
                shared_count.to_string(),
                neighbor_ids
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                sample_neighbors.join(","),
                String::new(),
            ),
        }
    }

    pub fn display_line(&self) -> String {
        match self {
            MatchEvidence::CanonicalValueMatch {
                kind,
                canonical,
                left_value,
                right_value,
            } => {
                if left_value == right_value {
                    format!("canonical {kind}: {canonical}")
                } else {
                    format!("canonical {kind}: {left_value} ≈ {right_value} ({canonical})")
                }
            }
            MatchEvidence::UsernameProfileUrl {
                username,
                profile_url,
                handle,
            } => format!("username {username} ↔ profile {profile_url} (handle {handle})"),
            MatchEvidence::NormalizedName {
                entity_kind,
                normalized,
                left_value,
                right_value,
            } => {
                if left_value == right_value {
                    format!("normalized {entity_kind} name: {normalized}")
                } else {
                    format!(
                        "normalized {entity_kind} name: {left_value} ≈ {right_value} ({normalized})"
                    )
                }
            }
            MatchEvidence::SharedIdentifier {
                key,
                canonical,
                left_value,
                right_value,
            } => {
                if left_value == right_value {
                    format!("shared {key}: {canonical}")
                } else {
                    format!("shared {key}: {left_value} ≈ {right_value} ({canonical})")
                }
            }
            MatchEvidence::SharedNeighbors {
                shared_count,
                sample_neighbors,
                ..
            } => {
                if sample_neighbors.is_empty() {
                    format!("shared neighbors: {shared_count}")
                } else {
                    format!(
                        "shared neighbors: {shared_count} ({})",
                        sample_neighbors.join(", ")
                    )
                }
            }
        }
    }
}

/// A scored, human-reviewed merge candidate. Never applied automatically.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionSuggestion {
    pub entity_ids: Vec<Uuid>,
    pub score: u32,
    pub rule: SuggestionRule,
    pub reason: String,
    /// Ordered evidence items that justify `reason` / `rule`.
    #[serde(default)]
    pub evidence: Vec<MatchEvidence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionRule {
    SameCanonicalValue,
    SharedIdentifier,
    UsernameProfileUrl,
    NormalizedName,
    SharedNeighbors,
}

impl SuggestionRule {
    pub fn as_str(self) -> &'static str {
        match self {
            SuggestionRule::SameCanonicalValue => "same_canonical_value",
            SuggestionRule::SharedIdentifier => "shared_identifier",
            SuggestionRule::UsernameProfileUrl => "username_profile_url",
            SuggestionRule::NormalizedName => "normalized_name",
            SuggestionRule::SharedNeighbors => "shared_neighbors",
        }
    }

    fn score_rank(self) -> u32 {
        match self {
            SuggestionRule::SameCanonicalValue => 95,
            SuggestionRule::SharedIdentifier => 82,
            SuggestionRule::UsernameProfileUrl => 80,
            SuggestionRule::NormalizedName => 75,
            SuggestionRule::SharedNeighbors => 65,
        }
    }
}

/// Whether a resolution bag is still in effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionStatus {
    Active,
    Unresolved,
}

impl ResolutionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ResolutionStatus::Active => "active",
            ResolutionStatus::Unresolved => "unresolved",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "unresolved" => ResolutionStatus::Unresolved,
            _ => ResolutionStatus::Active,
        }
    }
}

/// One property (or label/notes) write applied to the canonical during merge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyWrite {
    pub key: String,
    #[serde(default)]
    pub previous: Option<String>,
    pub new_value: String,
}

/// Canonical object + constituents. Survives export/import as `data.resolutions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolution {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub canonical_id: Uuid,
    /// Every member, including the canonical. Order is canonical first, then others.
    pub constituent_ids: Vec<Uuid>,
    pub status: ResolutionStatus,
    pub reason: String,
    pub created_by: String,
    pub created_at: Timestamp,
    #[serde(default)]
    pub unresolved_by: Option<String>,
    #[serde(default)]
    pub unresolved_at: Option<Timestamp>,
    #[serde(default)]
    pub property_writes: Vec<PropertyWrite>,
    #[serde(default)]
    pub source_writes: Vec<Uuid>,
}

impl Resolution {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::Resolution, self.seq)
    }

    pub fn is_active(&self) -> bool {
        self.status == ResolutionStatus::Active
    }

    pub fn others(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.constituent_ids
            .iter()
            .copied()
            .filter(|id| *id != self.canonical_id)
    }

    pub fn contains(&self, entity_id: Uuid) -> bool {
        self.constituent_ids.contains(&entity_id)
    }
}

impl InvestigationData {
    pub fn active_resolutions(&self) -> impl Iterator<Item = &Resolution> {
        self.resolutions
            .iter()
            .filter(|resolution| resolution.is_active())
    }

    /// Walks active bags so stacked merges still resolve to one winner.
    pub fn canonical_id(&self, entity_id: Uuid) -> Uuid {
        let mut current = entity_id;
        let mut seen = HashSet::new();
        while seen.insert(current) {
            let Some(next) = self.active_resolutions().find_map(|resolution| {
                if resolution.contains(current) && resolution.canonical_id != current {
                    Some(resolution.canonical_id)
                } else {
                    None
                }
            }) else {
                break;
            };
            current = next;
        }
        current
    }

    pub fn is_absorbed(&self, entity_id: Uuid) -> bool {
        self.canonical_id(entity_id) != entity_id
    }

    /// Canonical plus every absorbed constituent. Used by Timeline filter and co-occurrence.
    pub fn member_ids_of(&self, entity_id: Uuid) -> Vec<Uuid> {
        let canonical = self.canonical_id(entity_id);
        let mut ids = vec![canonical];
        ids.extend(self.constituent_ids_of(canonical));
        ids
    }

    pub fn constituent_ids_of(&self, canonical_id: Uuid) -> Vec<Uuid> {
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        for resolution in self.active_resolutions() {
            if self.canonical_id(resolution.canonical_id) != canonical_id {
                continue;
            }
            for id in resolution.others() {
                if seen.insert(id) {
                    ids.push(id);
                }
            }
        }
        ids
    }
}

/// Advisory multi-signal matching: exact canonical values, username↔profile URL, normalized
/// names, shared high-selectivity identifiers, and shared non-hub neighbors.
///
/// Certificate↔host links stay on the graph (`covers` / `presents_certificate`). They are never
/// merge suggestions. Same-kind only for name / identifier / neighbor rules (never
/// Person↔Organization or Certificate↔Host). Persisted [`ResolutionRejection`] rows suppress
/// matching pairs for every rule. Nothing auto-merges.
pub fn suggest_resolutions(data: &InvestigationData) -> Vec<ResolutionSuggestion> {
    let mut suggestions = Vec::new();
    push_same_canonical_value(&mut suggestions, data);
    push_username_profile_urls(&mut suggestions, data);
    push_normalized_names(&mut suggestions, data);
    push_shared_identifiers(&mut suggestions, data);
    push_shared_neighbors(&mut suggestions, data);
    suggestions.retain(|suggestion| suggestion.entity_ids.len() >= 2);
    aggregate_suggestions(&mut suggestions);
    suggestions.retain(|suggestion| !already_resolved(data, &suggestion.entity_ids));
    suggestions
        .retain(|suggestion| !contains_rejected_pair(suggestion, &data.resolution_rejections));
    suggestions.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.rule.as_str().cmp(right.rule.as_str()))
            .then_with(|| left.entity_ids.cmp(&right.entity_ids))
    });
    suggestions
}

fn contains_rejected_pair(
    suggestion: &ResolutionSuggestion,
    rejections: &[ResolutionRejection],
) -> bool {
    if rejections.is_empty() {
        return false;
    }
    let ids = &suggestion.entity_ids;
    for left_index in 0..ids.len() {
        for right_index in (left_index + 1)..ids.len() {
            let Ok(pair) = EntityPair::try_new(ids[left_index], ids[right_index]) else {
                continue;
            };
            if rejections.iter().any(|rejection| rejection.pair() == pair) {
                return true;
            }
        }
    }
    false
}

fn already_resolved(data: &InvestigationData, entity_ids: &[Uuid]) -> bool {
    let mut canonicals = HashSet::new();
    for id in entity_ids {
        canonicals.insert(data.canonical_id(*id));
    }
    canonicals.len() <= 1
}

fn push_same_canonical_value(out: &mut Vec<ResolutionSuggestion>, data: &InvestigationData) {
    let mut host_groups: HashMap<String, Vec<Uuid>> = HashMap::new();
    let mut url_groups: HashMap<String, Vec<Uuid>> = HashMap::new();
    let mut ip_groups: HashMap<String, Vec<Uuid>> = HashMap::new();
    let mut email_groups: HashMap<String, Vec<Uuid>> = HashMap::new();
    for entity in &data.entities {
        match entity.kind {
            EntityKind::Domain | EntityKind::Hostname => {
                host_groups
                    .entry(entity.value.clone())
                    .or_default()
                    .push(entity.id);
            }
            EntityKind::Ip => {
                ip_groups
                    .entry(entity.value.clone())
                    .or_default()
                    .push(entity.id);
            }
            EntityKind::Email => {
                email_groups
                    .entry(entity.value.clone())
                    .or_default()
                    .push(entity.id);
            }
            EntityKind::Url | EntityKind::Repository => {
                url_groups
                    .entry(entity.value.clone())
                    .or_default()
                    .push(entity.id);
            }
            _ => {}
        }
    }
    emit_groups(
        out,
        data,
        host_groups,
        95,
        SuggestionRule::SameCanonicalValue,
        "domain_or_hostname",
        "same canonical domain or hostname",
    );
    emit_groups(
        out,
        data,
        url_groups,
        90,
        SuggestionRule::SameCanonicalValue,
        "url_or_repository",
        "same canonical URL or repository URL",
    );
    emit_groups(
        out,
        data,
        ip_groups,
        95,
        SuggestionRule::SameCanonicalValue,
        "ip",
        "same canonical IP",
    );
    emit_groups(
        out,
        data,
        email_groups,
        85,
        SuggestionRule::SameCanonicalValue,
        "email",
        "same canonical email",
    );
}

fn emit_groups(
    out: &mut Vec<ResolutionSuggestion>,
    data: &InvestigationData,
    groups: HashMap<String, Vec<Uuid>>,
    score: u32,
    rule: SuggestionRule,
    kind: &str,
    reason: &str,
) {
    for (value, ids) in groups {
        let ids = order_suggestion_ids(data, &ids);
        if ids.len() < 2 {
            continue;
        }
        let evidence = canonical_value_evidence(data, &ids, kind, &value);
        out.push(ResolutionSuggestion {
            entity_ids: ids,
            score,
            rule,
            reason: reason_from_evidence(&evidence, &format!("{reason} ({value})")),
            evidence,
        });
    }
}

fn push_username_profile_urls(out: &mut Vec<ResolutionSuggestion>, data: &InvestigationData) {
    let usernames: Vec<&Entity> = data
        .entities
        .iter()
        .filter(|entity| entity.kind == EntityKind::Username)
        .collect();
    let urls: Vec<&Entity> = data
        .entities
        .iter()
        .filter(|entity| matches!(entity.kind, EntityKind::Url | EntityKind::Repository))
        .collect();
    for username in usernames {
        let handle = username.value.trim_start_matches('@').to_ascii_lowercase();
        if handle.is_empty() {
            continue;
        }
        for url in &urls {
            if let Some(extracted) = profile_username(&url.value)
                && extracted == handle
            {
                let mut evidence = vec![MatchEvidence::UsernameProfileUrl {
                    username: username.display_name().to_string(),
                    profile_url: url.display_name().to_string(),
                    handle: handle.clone(),
                }];
                sort_evidence(&mut evidence);
                let fallback = format!(
                    "username {} matches profile URL {}",
                    username.display_name(),
                    url.display_name()
                );
                out.push(ResolutionSuggestion {
                    entity_ids: order_suggestion_ids(data, &[username.id, url.id]),
                    score: 80,
                    rule: SuggestionRule::UsernameProfileUrl,
                    reason: reason_from_evidence(&evidence, &fallback),
                    evidence,
                });
            }
        }
    }
}

fn canonical_value_evidence(
    data: &InvestigationData,
    ids: &[Uuid],
    kind: &str,
    canonical: &str,
) -> Vec<MatchEvidence> {
    let left_value = entity_value(data, ids.first().copied()).unwrap_or_else(|| canonical.into());
    let right_value = entity_value(data, ids.get(1).copied()).unwrap_or_else(|| canonical.into());
    let mut evidence = vec![MatchEvidence::CanonicalValueMatch {
        kind: kind.into(),
        canonical: canonical.into(),
        left_value,
        right_value,
    }];
    sort_evidence(&mut evidence);
    evidence
}

fn entity_value(data: &InvestigationData, entity_id: Option<Uuid>) -> Option<String> {
    let entity_id = entity_id?;
    data.entities
        .iter()
        .find(|entity| entity.id == entity_id)
        .map(|entity| entity.value.clone())
}

fn sort_evidence(evidence: &mut [MatchEvidence]) {
    evidence.sort_by_key(MatchEvidence::sort_key);
}

fn reason_from_evidence(evidence: &[MatchEvidence], fallback: &str) -> String {
    if evidence.is_empty() {
        return fallback.to_string();
    }
    if evidence.len() == 1 {
        return match &evidence[0] {
            MatchEvidence::CanonicalValueMatch {
                kind, canonical, ..
            } => {
                let label = match kind.as_str() {
                    "domain_or_hostname" => "same canonical domain or hostname",
                    "url_or_repository" => "same canonical URL or repository URL",
                    "ip" => "same canonical IP",
                    "email" => "same canonical email",
                    other => other,
                };
                format!("{label} ({canonical})")
            }
            MatchEvidence::UsernameProfileUrl {
                username,
                profile_url,
                ..
            } => format!("username {username} matches profile URL {profile_url}"),
            MatchEvidence::NormalizedName {
                entity_kind,
                normalized,
                ..
            } => format!("normalized {entity_kind} name ({normalized})"),
            MatchEvidence::SharedIdentifier { key, canonical, .. } => {
                format!("shared identifier {key} ({canonical})")
            }
            MatchEvidence::SharedNeighbors { shared_count, .. } => {
                format!("shared neighbors ({shared_count})")
            }
        };
    }
    evidence
        .iter()
        .map(MatchEvidence::display_line)
        .collect::<Vec<_>>()
        .join("; ")
}

fn profile_username(value: &str) -> Option<String> {
    let url = normalize_url(value).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    if !is_profile_host(host) {
        return None;
    }
    let mut segments: Vec<&str> = url
        .path()
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.is_empty() {
        return None;
    }
    if host.ends_with("reddit.com")
        && matches!(segments.first().copied(), Some("user" | "u"))
        && segments.len() >= 2
    {
        segments.remove(0);
    }
    if host.ends_with("linkedin.com")
        && segments.first().copied() == Some("in")
        && segments.len() >= 2
    {
        segments.remove(0);
    }
    let handle = segments
        .first()?
        .trim_start_matches('@')
        .trim()
        .to_ascii_lowercase();
    if handle.is_empty() {
        None
    } else {
        Some(handle)
    }
}

fn is_profile_host(host: &str) -> bool {
    const HOSTS: &[&str] = &[
        "github.com",
        "gitlab.com",
        "bitbucket.org",
        "twitter.com",
        "x.com",
        "reddit.com",
        "linkedin.com",
        "instagram.com",
        "facebook.com",
        "medium.com",
        "hackerone.com",
        "keybase.io",
    ];
    HOSTS.iter().any(|known| {
        host == *known
            || host
                .strip_suffix(known)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

fn order_suggestion_ids(data: &InvestigationData, ids: &[Uuid]) -> Vec<Uuid> {
    let mut unique = Vec::new();
    for id in ids {
        if !unique.contains(id) {
            unique.push(*id);
        }
    }
    unique.sort_by(|left, right| {
        let left_entity = data.entities.iter().find(|entity| entity.id == *left);
        let right_entity = data.entities.iter().find(|entity| entity.id == *right);
        match (left_entity, right_entity) {
            (Some(left_entity), Some(right_entity)) => {
                compare_suggestion_winners(left_entity, right_entity)
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => left.cmp(right),
        }
    });
    unique
}

fn compare_suggestion_winners(left: &Entity, right: &Entity) -> std::cmp::Ordering {
    right
        .source_ids
        .len()
        .cmp(&left.source_ids.len())
        .then_with(|| right.fields.0.len().cmp(&left.fields.0.len()))
        .then_with(|| kind_specificity(&right.kind).cmp(&kind_specificity(&left.kind)))
        .then_with(|| left.id.cmp(&right.id))
}

fn kind_specificity(kind: &EntityKind) -> u8 {
    match kind {
        EntityKind::Certificate => 6,
        EntityKind::Hostname | EntityKind::Email => 5,
        EntityKind::Ip => 4,
        EntityKind::Domain | EntityKind::Username => 3,
        EntityKind::Repository => 2,
        EntityKind::Url => 1,
        _ => 0,
    }
}

/// Keeps one row per `entity_ids` set: highest-scoring rule wins, all evidence is merged, and a
/// modest multi-signal boost is applied (capped at 99).
fn aggregate_suggestions(suggestions: &mut Vec<ResolutionSuggestion>) {
    if suggestions.is_empty() {
        return;
    }
    suggestions.sort_by(|left, right| {
        left.entity_ids
            .cmp(&right.entity_ids)
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| left.rule.as_str().cmp(right.rule.as_str()))
    });
    let mut aggregated = Vec::new();
    let mut index = 0;
    while index < suggestions.len() {
        let entity_ids = suggestions[index].entity_ids.clone();
        let mut end = index + 1;
        while end < suggestions.len() && suggestions[end].entity_ids == entity_ids {
            end += 1;
        }
        let group = &suggestions[index..end];
        let primary = &group[0];
        let mut evidence = Vec::new();
        let mut seen_evidence = HashSet::new();
        for suggestion in group {
            for item in &suggestion.evidence {
                if seen_evidence.insert(item.sort_key()) {
                    evidence.push(item.clone());
                }
            }
        }
        sort_evidence(&mut evidence);
        let signal_count = group.len() as u32;
        let boosted = primary
            .score
            .saturating_add(signal_count.saturating_sub(1).saturating_mul(3))
            .min(99);
        aggregated.push(ResolutionSuggestion {
            entity_ids,
            score: boosted,
            rule: primary.rule,
            reason: reason_from_evidence(&evidence, &primary.reason),
            evidence,
        });
        index = end;
    }
    *suggestions = aggregated;
}

const HIGH_SELECTIVITY_KEYS: &[&str] = &[
    "email",
    "phone",
    "registration_number",
    "company_number",
    "tax_id",
    "ein",
    "lei",
    "duns",
    "cik",
    "vat",
    "orcid",
    "pgp_fingerprint",
    "ssh_fingerprint",
    "account_id",
    "handle",
    "username",
];
const PLACEHOLDER_IDENTIFIER_VALUES: &[&str] = &["unknown", "n/a", "na", "none", "-", "null"];
const HUB_DEGREE_THRESHOLD: usize = 25;
const SHARED_NEIGHBOR_MIN: usize = 2;
const SHARED_NEIGHBOR_JACCARD_MIN: f64 = 0.25;
const SAMPLE_NEIGHBOR_CAP: usize = 5;

fn push_normalized_names(out: &mut Vec<ResolutionSuggestion>, data: &InvestigationData) {
    let mut person_groups: HashMap<String, Vec<(Uuid, String)>> = HashMap::new();
    let mut org_groups: HashMap<String, Vec<(Uuid, String)>> = HashMap::new();
    for entity in &data.entities {
        match entity.kind {
            EntityKind::Person => {
                let Some(normalized) = normalize_person_name(&entity.value) else {
                    continue;
                };
                person_groups
                    .entry(normalized)
                    .or_default()
                    .push((entity.id, entity.value.clone()));
            }
            EntityKind::Organization => {
                let Some(normalized) = normalize_organization_name(&entity.value) else {
                    continue;
                };
                org_groups
                    .entry(normalized)
                    .or_default()
                    .push((entity.id, entity.value.clone()));
            }
            _ => {}
        }
    }
    emit_normalized_name_groups(out, data, person_groups, "person");
    emit_normalized_name_groups(out, data, org_groups, "organization");
}

fn emit_normalized_name_groups(
    out: &mut Vec<ResolutionSuggestion>,
    data: &InvestigationData,
    groups: HashMap<String, Vec<(Uuid, String)>>,
    entity_kind: &str,
) {
    for (normalized, members) in groups {
        if members.len() < 2 {
            continue;
        }
        let ids: Vec<Uuid> = members.iter().map(|(id, _)| *id).collect();
        let ordered = order_suggestion_ids(data, &ids);
        if ordered.len() < 2 {
            continue;
        }
        let left_value = members
            .iter()
            .find(|(id, _)| Some(*id) == ordered.first().copied())
            .map(|(_, value)| value.clone())
            .or_else(|| members.first().map(|(_, value)| value.clone()))
            .unwrap_or_else(|| normalized.clone());
        let right_value = members
            .iter()
            .find(|(id, _)| Some(*id) == ordered.get(1).copied())
            .map(|(_, value)| value.clone())
            .or_else(|| members.get(1).map(|(_, value)| value.clone()))
            .unwrap_or_else(|| normalized.clone());
        let mut evidence = vec![MatchEvidence::NormalizedName {
            entity_kind: entity_kind.into(),
            normalized: normalized.clone(),
            left_value,
            right_value,
        }];
        sort_evidence(&mut evidence);
        out.push(ResolutionSuggestion {
            entity_ids: ordered,
            score: SuggestionRule::NormalizedName.score_rank(),
            rule: SuggestionRule::NormalizedName,
            reason: reason_from_evidence(&evidence, &format!("normalized {entity_kind} name")),
            evidence,
        });
    }
}

fn push_shared_identifiers(out: &mut Vec<ResolutionSuggestion>, data: &InvestigationData) {
    let mut groups: HashMap<(String, String, String), Vec<(Uuid, String)>> = HashMap::new();
    for entity in &data.entities {
        for (key, original, canonical) in entity_identifier_values(data, entity) {
            groups
                .entry((entity.kind.as_str().to_string(), key, canonical))
                .or_default()
                .push((entity.id, original));
        }
    }
    let mut pair_evidence: HashMap<Vec<Uuid>, Vec<MatchEvidence>> = HashMap::new();
    for ((_, key, canonical), members) in groups {
        if members.len() < 2 {
            continue;
        }
        for left_index in 0..members.len() {
            for right_index in (left_index + 1)..members.len() {
                let left = &members[left_index];
                let right = &members[right_index];
                let ordered = order_suggestion_ids(data, &[left.0, right.0]);
                if ordered.len() < 2 {
                    continue;
                }
                let (left_value, right_value) = if ordered[0] == left.0 {
                    (left.1.clone(), right.1.clone())
                } else {
                    (right.1.clone(), left.1.clone())
                };
                pair_evidence
                    .entry(ordered)
                    .or_default()
                    .push(MatchEvidence::SharedIdentifier {
                        key: key.clone(),
                        canonical: canonical.clone(),
                        left_value,
                        right_value,
                    });
            }
        }
    }
    for (entity_ids, mut evidence) in pair_evidence {
        sort_evidence(&mut evidence);
        out.push(ResolutionSuggestion {
            entity_ids,
            score: SuggestionRule::SharedIdentifier.score_rank(),
            rule: SuggestionRule::SharedIdentifier,
            reason: reason_from_evidence(&evidence, "shared identifier"),
            evidence,
        });
    }
}

fn push_shared_neighbors(out: &mut Vec<ResolutionSuggestion>, data: &InvestigationData) {
    let mut adjacency: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for relationship in &data.relationships {
        adjacency
            .entry(relationship.from_id)
            .or_default()
            .insert(relationship.to_id);
        adjacency
            .entry(relationship.to_id)
            .or_default()
            .insert(relationship.from_id);
    }
    let degree: HashMap<Uuid, usize> = adjacency
        .iter()
        .map(|(id, neighbors)| (*id, neighbors.len()))
        .collect();
    let entities_by_id: HashMap<Uuid, &Entity> = data
        .entities
        .iter()
        .map(|entity| (entity.id, entity))
        .collect();
    let mut by_kind: HashMap<String, Vec<Uuid>> = HashMap::new();
    for entity in &data.entities {
        by_kind
            .entry(entity.kind.as_str().to_string())
            .or_default()
            .push(entity.id);
    }
    for ids in by_kind.values() {
        if ids.len() < 2 {
            continue;
        }
        for left_index in 0..ids.len() {
            for right_index in (left_index + 1)..ids.len() {
                let left_id = ids[left_index];
                let right_id = ids[right_index];
                let left_neighbors = non_hub_neighbors(&adjacency, &degree, left_id);
                let right_neighbors = non_hub_neighbors(&adjacency, &degree, right_id);
                if left_neighbors.is_empty() || right_neighbors.is_empty() {
                    continue;
                }
                let shared: Vec<Uuid> = left_neighbors
                    .intersection(&right_neighbors)
                    .copied()
                    .collect();
                if shared.len() < SHARED_NEIGHBOR_MIN {
                    continue;
                }
                let union_len = left_neighbors.union(&right_neighbors).count();
                if union_len == 0 {
                    continue;
                }
                let jaccard = shared.len() as f64 / union_len as f64;
                // Precision: require both ≥2 shared non-hub neighbors and Jaccard ≥ 0.25.
                if jaccard < SHARED_NEIGHBOR_JACCARD_MIN {
                    continue;
                }
                let mut neighbor_ids = shared;
                neighbor_ids.sort();
                let sample_neighbors: Vec<String> = neighbor_ids
                    .iter()
                    .take(SAMPLE_NEIGHBOR_CAP)
                    .map(|id| {
                        entities_by_id
                            .get(id)
                            .map(|entity| entity.display_name().to_string())
                            .unwrap_or_else(|| id.to_string())
                    })
                    .collect();
                let mut evidence = vec![MatchEvidence::SharedNeighbors {
                    shared_count: neighbor_ids.len() as u32,
                    neighbor_ids: neighbor_ids.clone(),
                    sample_neighbors,
                }];
                sort_evidence(&mut evidence);
                out.push(ResolutionSuggestion {
                    entity_ids: order_suggestion_ids(data, &[left_id, right_id]),
                    score: SuggestionRule::SharedNeighbors.score_rank(),
                    rule: SuggestionRule::SharedNeighbors,
                    reason: reason_from_evidence(&evidence, "shared neighbors"),
                    evidence,
                });
            }
        }
    }
}

fn non_hub_neighbors(
    adjacency: &HashMap<Uuid, HashSet<Uuid>>,
    degree: &HashMap<Uuid, usize>,
    entity_id: Uuid,
) -> HashSet<Uuid> {
    adjacency
        .get(&entity_id)
        .into_iter()
        .flatten()
        .copied()
        .filter(|neighbor| degree.get(neighbor).copied().unwrap_or(0) <= HUB_DEGREE_THRESHOLD)
        .collect()
}

fn entity_identifier_values(
    data: &InvestigationData,
    entity: &Entity,
) -> Vec<(String, String, String)> {
    let mut values = Vec::new();
    let mut seen_keys = HashSet::new();
    for assertion in &data.property_assertions {
        if assertion.entity_id != entity.id || !assertion.is_active() {
            continue;
        }
        let Some(key) = canonicalize_identifier_key(&assertion.key) else {
            continue;
        };
        if !seen_keys.insert(key.to_string()) {
            continue;
        }
        let Some(canonical) = normalize_identifier_value(key, &assertion.value) else {
            continue;
        };
        values.push((key.to_string(), assertion.value.clone(), canonical));
    }
    for (field_key, field_value) in entity.fields.iter() {
        let Some(key) = canonicalize_identifier_key(field_key) else {
            continue;
        };
        if !seen_keys.insert(key.to_string()) {
            continue;
        }
        let Some(canonical) = normalize_identifier_value(key, field_value) else {
            continue;
        };
        values.push((key.to_string(), field_value.to_string(), canonical));
    }
    values
}

fn canonicalize_identifier_key(raw: &str) -> Option<&'static str> {
    let needle = raw.trim().to_ascii_lowercase();
    HIGH_SELECTIVITY_KEYS
        .iter()
        .copied()
        .find(|key| *key == needle)
}

fn normalize_identifier_value(key: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    if PLACEHOLDER_IDENTIFIER_VALUES
        .iter()
        .any(|placeholder| *placeholder == lowered)
    {
        return None;
    }
    let canonical = match key {
        "phone" => lowered
            .chars()
            .filter(|ch| !matches!(ch, ' ' | '-' | '(' | ')' | '.'))
            .collect::<String>(),
        _ => lowered,
    };
    if canonical.chars().count() < 3 {
        None
    } else {
        Some(canonical)
    }
}

fn normalize_person_name(raw: &str) -> Option<String> {
    let lowered = raw.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return None;
    }
    let swapped = if let Some((last, first)) = lowered.split_once(',') {
        format!("{} {}", first.trim(), last.trim())
    } else {
        lowered
    };
    let tokens = name_tokens(&swapped);
    if tokens.len() < 2 {
        return None;
    }
    let mut sorted = tokens;
    sorted.sort();
    Some(sorted.join(" "))
}

fn normalize_organization_name(raw: &str) -> Option<String> {
    let lowered = raw.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return None;
    }
    let stripped: String = lowered
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { ' ' })
        .collect();
    let mut tokens: Vec<String> = stripped.split_whitespace().map(str::to_string).collect();
    const SUFFIXES: &[&str] = &[
        "inc",
        "incorporated",
        "llc",
        "ltd",
        "limited",
        "corp",
        "corporation",
        "co",
        "company",
        "gmbh",
        "ag",
        "sa",
        "sarl",
        "plc",
        "bv",
        "nv",
        "pty",
        "lp",
        "llp",
    ];
    while tokens
        .last()
        .is_some_and(|token| SUFFIXES.iter().any(|suffix| suffix == token))
    {
        tokens.pop();
    }
    let normalized = tokens.join(" ");
    if normalized.chars().count() < 3 {
        None
    } else {
        Some(normalized)
    }
}

fn name_tokens(raw: &str) -> Vec<String> {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch.is_whitespace() {
                ch
            } else {
                ' '
            }
        })
        .collect();
    cleaned
        .split_whitespace()
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// Builds the writes that would be applied if `others` were merged into `canonical`.
pub fn plan_property_writes(canonical: &Entity, others: &[&Entity]) -> Vec<PropertyWrite> {
    let mut writes = Vec::new();
    let mut seen_keys = HashSet::new();
    for other in others {
        if canonical.label.trim().is_empty()
            && !other.label.trim().is_empty()
            && seen_keys.insert(LABEL_WRITE_KEY)
        {
            writes.push(PropertyWrite {
                key: LABEL_WRITE_KEY.into(),
                previous: previous_text(&canonical.label),
                new_value: other.label.clone(),
            });
        }
        if canonical.notes.trim().is_empty()
            && !other.notes.trim().is_empty()
            && seen_keys.insert(NOTES_WRITE_KEY)
        {
            writes.push(PropertyWrite {
                key: NOTES_WRITE_KEY.into(),
                previous: previous_text(&canonical.notes),
                new_value: other.notes.clone(),
            });
        }
        for (key, value) in other.fields.iter() {
            if canonical.fields.get(key).is_some() || !seen_keys.insert(key) {
                continue;
            }
            writes.push(PropertyWrite {
                key: key.to_string(),
                previous: canonical.fields.get(key).map(ToString::to_string),
                new_value: value.to_string(),
            });
        }
    }
    writes
}

pub fn plan_source_writes(canonical: &Entity, others: &[&Entity]) -> Vec<Uuid> {
    let mut existing: HashSet<Uuid> = canonical.source_ids.iter().copied().collect();
    let mut added = Vec::new();
    for other in others {
        for source_id in &other.source_ids {
            if existing.insert(*source_id) {
                added.push(*source_id);
            }
        }
    }
    added
}

fn previous_text(value: &str) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn new_resolution(
    investigation_id: Uuid,
    seq: i64,
    canonical_id: Uuid,
    constituent_ids: Vec<Uuid>,
    reason: &str,
    created_by: &str,
    property_writes: Vec<PropertyWrite>,
    source_writes: Vec<Uuid>,
) -> Resolution {
    let mut members = constituent_ids;
    if !members.contains(&canonical_id) {
        members.insert(0, canonical_id);
    }
    members.sort_by_key(|id| if *id == canonical_id { 0 } else { 1 });
    members.dedup();
    Resolution {
        id: Uuid::new_v4(),
        investigation_id,
        seq,
        canonical_id,
        constituent_ids: members,
        status: ResolutionStatus::Active,
        reason: reason.trim().to_string(),
        created_by: created_by.trim().to_string(),
        created_at: now(),
        unresolved_by: None,
        unresolved_at: None,
        property_writes,
        source_writes,
    }
}

/// Exact pre-merge snapshot of an absorbed entity for transactional unmerge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AbsorbedEntitySnapshot {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub kind: EntityKind,
    /// Canonical value (`entities.value`).
    pub canonical_value: String,
    pub label: String,
    #[serde(default)]
    pub notes: String,
    pub provenance: Provenance,
    #[serde(default)]
    pub fields: Fields,
    #[serde(default)]
    pub source_ids: Vec<Uuid>,
    pub marking: Marking,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl AbsorbedEntitySnapshot {
    pub fn from_entity(entity: &Entity) -> Self {
        Self {
            id: entity.id,
            investigation_id: entity.investigation_id,
            seq: entity.seq,
            kind: entity.kind.clone(),
            canonical_value: entity.value.clone(),
            label: entity.label.clone(),
            notes: entity.notes.clone(),
            provenance: entity.provenance,
            fields: entity.fields.clone(),
            source_ids: entity.source_ids.clone(),
            marking: entity.marking(),
            created_at: entity.created_at,
            updated_at: entity.updated_at,
        }
    }

    pub fn into_entity(self) -> Entity {
        Entity {
            id: self.id,
            investigation_id: self.investigation_id,
            seq: self.seq,
            kind: self.kind,
            value: self.canonical_value,
            label: self.label,
            notes: self.notes,
            provenance: self.provenance,
            fields: self.fields,
            source_ids: self.source_ids,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// One relationship endpoint capture (merge today does not rewrite edges; reserved for ledger).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepointedRelationship {
    pub relationship_id: Uuid,
    pub original_from_id: Uuid,
    pub original_to_id: Uuid,
    pub kind: String,
    pub new_from_id: Uuid,
    pub new_to_id: Uuid,
}

/// Exact mutation set recorded for one pairwise absorb so unmerge can reverse it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepointedMergeState {
    pub resolution_id: Uuid,
    #[serde(default)]
    pub property_writes: Vec<PropertyWrite>,
    #[serde(default)]
    pub source_writes: Vec<Uuid>,
    /// Assertion ids reparented from absorbed → kept.
    #[serde(default)]
    pub reparented_assertions: Vec<Uuid>,
    /// Logical aliases introduced by this absorb (absorbed canonical value when distinct).
    #[serde(default)]
    pub aliases_added: Vec<String>,
    #[serde(default)]
    pub repointed_relationships: Vec<RepointedRelationship>,
}

/// Active vs already-unmerged ledger status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityMergeStatus {
    Active,
    Unmerged,
}

impl EntityMergeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            EntityMergeStatus::Active => "active",
            EntityMergeStatus::Unmerged => "unmerged",
        }
    }
}

/// Immutable pairwise merge ledger row (`entity_merges`). Never deleted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityMergeRecord {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub kept_entity_id: Uuid,
    pub absorbed_entity_id: Uuid,
    pub absorbed_entity: AbsorbedEntitySnapshot,
    pub repointed_state: RepointedMergeState,
    pub reason: String,
    pub merged_by: String,
    pub merged_at: Timestamp,
    #[serde(default)]
    pub unmerged_at: Option<Timestamp>,
    #[serde(default)]
    pub unmerged_by: Option<String>,
    #[serde(default)]
    pub unmerge_reason: Option<String>,
}

impl EntityMergeRecord {
    pub fn status(&self) -> EntityMergeStatus {
        if self.unmerged_at.is_some() {
            EntityMergeStatus::Unmerged
        } else {
            EntityMergeStatus::Active
        }
    }

    pub fn is_active(&self) -> bool {
        self.status() == EntityMergeStatus::Active
    }
}

/// Result of a successful safe unmerge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnmergeResult {
    pub merge: EntityMergeRecord,
    pub restored_entity: AbsorbedEntitySnapshot,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, EntityKind, Fields, Investigation, InvestigationData, PropertyAssertion,
        Provenance, Relationship,
    };

    fn entity(kind: EntityKind, value: &str) -> Entity {
        let timestamp = now();
        Entity {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq: 1,
            kind: kind.clone(),
            value: kind.normalize_value(value),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn data_with(entities: Vec<Entity>) -> InvestigationData {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::nil(),
            name: "case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities = entities;
        data
    }

    fn relationship(from: &Entity, to: &Entity, seq: i64) -> Relationship {
        Relationship {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq,
            from_id: from.id,
            to_id: to.id,
            kind: "associated_with".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        }
    }

    fn active_assertion(entity_id: Uuid, key: &str, value: &str) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: None,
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
    fn suggests_same_host_domain_and_hostname() {
        let domain = entity(EntityKind::Domain, "Example.com");
        let host = entity(EntityKind::Hostname, "example.com");
        let data = data_with(vec![domain.clone(), host.clone()]);
        let actual = suggest_resolutions(&data);
        let pair = actual
            .iter()
            .find(|item| {
                item.rule == SuggestionRule::SameCanonicalValue
                    && item.entity_ids.contains(&domain.id)
                    && item.entity_ids.contains(&host.id)
                    && item.score >= 90
            })
            .expect("same-host suggestion");
        assert!(
            matches!(
                pair.evidence.as_slice(),
                [MatchEvidence::CanonicalValueMatch {
                    kind,
                    canonical,
                    ..
                }] if kind == "domain_or_hostname" && canonical == "example.com"
            ),
            "{:?}",
            pair.evidence
        );
        assert_eq!(
            pair.reason,
            "same canonical domain or hostname (example.com)"
        );
    }

    #[test]
    fn suggests_username_and_github_profile() {
        let user = entity(EntityKind::Username, "@octocat");
        let url = entity(EntityKind::Url, "https://github.com/octocat");
        let data = data_with(vec![user.clone(), url.clone()]);
        let actual = suggest_resolutions(&data);
        let pair = actual
            .iter()
            .find(|item| {
                item.rule == SuggestionRule::UsernameProfileUrl
                    && item.entity_ids.contains(&user.id)
                    && item.entity_ids.contains(&url.id)
            })
            .expect("username profile suggestion");
        assert!(
            matches!(
                pair.evidence.as_slice(),
                [MatchEvidence::UsernameProfileUrl {
                    handle,
                    ..
                }] if handle == "octocat"
            ),
            "{:?}",
            pair.evidence
        );
        assert!(
            pair.reason.contains("octocat") && pair.reason.contains("github.com"),
            "{}",
            pair.reason
        );
    }

    #[test]
    fn every_active_suggestion_rule_emits_typed_evidence() {
        let domain = entity(EntityKind::Domain, "example.com");
        let host = entity(EntityKind::Hostname, "example.com");
        let user = entity(EntityKind::Username, "octocat");
        let url = entity(EntityKind::Url, "https://github.com/octocat");
        let data = data_with(vec![domain, host, user, url]);
        let actual = suggest_resolutions(&data);
        assert!(actual.iter().any(|item| {
            item.rule == SuggestionRule::SameCanonicalValue
                && item
                    .evidence
                    .iter()
                    .any(|evidence| matches!(evidence, MatchEvidence::CanonicalValueMatch { .. }))
        }));
        assert!(actual.iter().any(|item| {
            item.rule == SuggestionRule::UsernameProfileUrl
                && item
                    .evidence
                    .iter()
                    .any(|evidence| matches!(evidence, MatchEvidence::UsernameProfileUrl { .. }))
        }));
        assert!(
            actual
                .iter()
                .all(|item| !item.evidence.is_empty() && !item.reason.is_empty()),
            "{actual:?}"
        );
    }

    #[test]
    fn does_not_suggest_certificate_and_san_host_as_same_identity() {
        let mut cert = entity(EntityKind::Certificate, "abcd");
        cert.fields.push("san", "www.example.com, example.com");
        let domain = entity(EntityKind::Domain, "example.com");
        let data = data_with(vec![cert.clone(), domain.clone()]);
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&cert.id) && item.entity_ids.contains(&domain.id))
            }),
            "certificate and hostname stay distinct: {actual:?}"
        );
    }

    #[test]
    fn entity_pair_rejects_self_and_canonicalizes_order() {
        let low = Uuid::from_u128(1);
        let high = Uuid::from_u128(2);
        assert_eq!(
            EntityPair::try_new(low, low),
            Err(EntityPairError::SameEntity)
        );
        let forward = EntityPair::try_new(low, high).expect("pair");
        let reverse = EntityPair::try_new(high, low).expect("pair");
        assert_eq!(forward, reverse);
        assert_eq!(forward.entity_a, low);
        assert_eq!(forward.entity_b, high);
    }

    #[test]
    fn rejected_pairs_are_excluded_from_suggestions() {
        let domain = entity(EntityKind::Domain, "example.com");
        let host = entity(EntityKind::Hostname, "example.com");
        let mut data = data_with(vec![domain.clone(), host.clone()]);
        let pair = EntityPair::try_new(domain.id, host.id).expect("pair");
        data.resolution_rejections.push(ResolutionRejection {
            investigation_id: Uuid::nil(),
            entity_a: pair.entity_a,
            entity_b: pair.entity_b,
            reason: Some("not the same host".into()),
            created_at: now(),
        });
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&domain.id) && item.entity_ids.contains(&host.id))
            }),
            "{actual:?}"
        );
    }

    #[test]
    fn suggestions_skip_already_resolved_pairs() {
        let domain = entity(EntityKind::Domain, "example.com");
        let host = entity(EntityKind::Hostname, "example.com");
        let mut data = data_with(vec![domain.clone(), host.clone()]);
        data.resolutions.push(Resolution {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq: 1,
            canonical_id: domain.id,
            constituent_ids: vec![domain.id, host.id],
            status: ResolutionStatus::Active,
            reason: "test".into(),
            created_by: "local".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        let actual = suggest_resolutions(&data);
        assert!(
            actual
                .iter()
                .all(|item| !item.entity_ids.contains(&domain.id)
                    || !item.entity_ids.contains(&host.id)),
            "{actual:?}"
        );
    }

    #[test]
    fn canonical_id_walks_stacked_bags() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let mut data = data_with(Vec::new());
        data.resolutions.push(Resolution {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq: 1,
            canonical_id: a,
            constituent_ids: vec![a, b],
            status: ResolutionStatus::Active,
            reason: String::new(),
            created_by: "local".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        data.resolutions.push(Resolution {
            id: Uuid::new_v4(),
            investigation_id: Uuid::nil(),
            seq: 2,
            canonical_id: a,
            constituent_ids: vec![a, c],
            status: ResolutionStatus::Active,
            reason: String::new(),
            created_by: "local".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        assert_eq!(data.canonical_id(b), a);
        assert_eq!(data.canonical_id(c), a);
        assert!(!data.is_absorbed(a));
        assert!(data.is_absorbed(b));
    }

    #[test]
    fn plan_writes_copies_missing_fields_only() {
        let mut canonical = entity(EntityKind::Domain, "example.com");
        canonical.fields.push("registrar", "Keep Me");
        let mut other = entity(EntityKind::Hostname, "example.com");
        other.fields.push("registrar", "Ignore");
        other.fields.push("asn", "AS1");
        other.label = "Example".into();
        let writes = plan_property_writes(&canonical, &[&other]);
        assert!(writes.iter().any(|write| write.key == "asn"));
        assert!(writes.iter().all(|write| write.key != "registrar"));
        assert!(writes.iter().any(|write| write.key == LABEL_WRITE_KEY));
        let label = writes
            .iter()
            .find(|write| write.key == LABEL_WRITE_KEY)
            .expect("label write");
        assert_eq!(label.previous, None);
        assert_eq!(label.new_value, "Example");
        let asn = writes
            .iter()
            .find(|write| write.key == "asn")
            .expect("asn write");
        assert_eq!(asn.previous, None);
    }

    #[test]
    fn does_not_suggest_url_host_versus_domain_or_non_email_email_fields() {
        let domain = entity(EntityKind::Domain, "example.com");
        let url = entity(EntityKind::Url, "https://example.com/path");
        let mut person = entity(EntityKind::Person, "Ada");
        person.fields.push("email", "ada@example.com");
        let mailbox = entity(EntityKind::Email, "ada@example.com");
        let data = data_with(vec![
            domain.clone(),
            url.clone(),
            person.clone(),
            mailbox.clone(),
        ]);
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&domain.id) && item.entity_ids.contains(&url.id))
            }),
            "URL host must not pair with a domain: {actual:?}"
        );
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&person.id) && item.entity_ids.contains(&mailbox.id))
            }),
            "email field on a non-Email entity must not group: {actual:?}"
        );
    }

    #[test]
    fn suggestion_winner_prefers_sources_then_fields_then_specific_kind() {
        let mut sparse = entity(EntityKind::Domain, "example.com");
        let mut cited = entity(EntityKind::Hostname, "example.com");
        cited.source_ids.push(Uuid::new_v4());
        cited.fields.push("asn", "AS1");
        sparse.id = Uuid::from_u128(1);
        cited.id = Uuid::from_u128(2);
        let data = data_with(vec![sparse.clone(), cited.clone()]);
        let actual = suggest_resolutions(&data);
        let pair = actual
            .iter()
            .find(|item| {
                item.entity_ids.contains(&sparse.id) && item.entity_ids.contains(&cited.id)
            })
            .expect("same-host pair");
        assert_eq!(pair.entity_ids[0], cited.id);
    }

    #[test]
    fn normalized_name_matches_org_legal_suffix_variants() {
        let left = entity(EntityKind::Organization, "Acme Corp.");
        let right = entity(EntityKind::Organization, "ACME Corporation, Inc.");
        let data = data_with(vec![left.clone(), right.clone()]);
        let actual = suggest_resolutions(&data);
        let pair = actual
            .iter()
            .find(|item| {
                item.rule == SuggestionRule::NormalizedName
                    && item.entity_ids.contains(&left.id)
                    && item.entity_ids.contains(&right.id)
            })
            .expect("org name suggestion");
        assert_eq!(pair.score, 75);
        assert!(
            matches!(
                pair.evidence.as_slice(),
                [MatchEvidence::NormalizedName {
                    entity_kind,
                    normalized,
                    ..
                }] if entity_kind == "organization" && normalized == "acme"
            ),
            "{:?}",
            pair.evidence
        );
    }

    #[test]
    fn normalized_name_matches_person_comma_swap_and_rejects_single_token() {
        let jane_comma = entity(EntityKind::Person, "Doe, Jane");
        let jane_plain = entity(EntityKind::Person, "Jane Doe");
        let lone = entity(EntityKind::Person, "Jane");
        let other_lone = entity(EntityKind::Person, "jane");
        let data = data_with(vec![
            jane_comma.clone(),
            jane_plain.clone(),
            lone.clone(),
            other_lone.clone(),
        ]);
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().any(|item| {
                item.rule == SuggestionRule::NormalizedName
                    && item.entity_ids.contains(&jane_comma.id)
                    && item.entity_ids.contains(&jane_plain.id)
            }),
            "{actual:?}"
        );
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&lone.id) && item.entity_ids.contains(&other_lone.id))
            }),
            "single-token names must not match: {actual:?}"
        );
    }

    #[test]
    fn normalized_name_never_crosses_person_and_organization() {
        let person = entity(EntityKind::Person, "Acme Corp");
        let org = entity(EntityKind::Organization, "Acme Corp");
        let data = data_with(vec![person.clone(), org.clone()]);
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&person.id) && item.entity_ids.contains(&org.id))
            }),
            "{actual:?}"
        );
    }

    #[test]
    fn shared_identifier_matches_lei_email_phone_and_ignores_placeholders() {
        let mut left = entity(EntityKind::Organization, "Left Co");
        let mut right = entity(EntityKind::Organization, "Right Co");
        left.fields.push("lei", "5493001KJTIIGC8Y1R12");
        right.fields.push("LEI", "5493001KJTIIGC8Y1R12");
        let mut mail_a = entity(EntityKind::Person, "Ada Lovelace");
        let mut mail_b = entity(EntityKind::Person, "A. Lovelace");
        mail_a.fields.push("email", "Ada@Example.COM");
        mail_b.fields.push("email", "ada@example.com");
        let mut phone_a = entity(EntityKind::Person, "Bob One");
        let mut phone_b = entity(EntityKind::Person, "Bob Two");
        phone_a.fields.push("phone", "(555) 010-2000");
        phone_b.fields.push("phone", "555-010-2000");
        let mut junk_a = entity(EntityKind::Organization, "Junk A");
        let mut junk_b = entity(EntityKind::Organization, "Junk B");
        junk_a.fields.push("lei", "unknown");
        junk_b.fields.push("lei", "n/a");
        let data = data_with(vec![
            left.clone(),
            right.clone(),
            mail_a.clone(),
            mail_b.clone(),
            phone_a.clone(),
            phone_b.clone(),
            junk_a.clone(),
            junk_b.clone(),
        ]);
        let actual = suggest_resolutions(&data);
        assert!(actual.iter().any(|item| {
            item.rule == SuggestionRule::SharedIdentifier
                && item.entity_ids.contains(&left.id)
                && item.entity_ids.contains(&right.id)
                && item.evidence.iter().any(|evidence| {
                    matches!(
                        evidence,
                        MatchEvidence::SharedIdentifier { key, .. } if key == "lei"
                    )
                })
        }));
        assert!(actual.iter().any(|item| {
            item.rule == SuggestionRule::SharedIdentifier
                && item.entity_ids.contains(&mail_a.id)
                && item.entity_ids.contains(&mail_b.id)
        }));
        assert!(actual.iter().any(|item| {
            item.rule == SuggestionRule::SharedIdentifier
                && item.entity_ids.contains(&phone_a.id)
                && item.entity_ids.contains(&phone_b.id)
        }));
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&junk_a.id) && item.entity_ids.contains(&junk_b.id))
            }),
            "placeholders must not match: {actual:?}"
        );
    }

    #[test]
    fn shared_identifier_ignores_superseded_assertions_and_cross_kind() {
        let left = entity(EntityKind::Organization, "Left Org");
        let right = entity(EntityKind::Organization, "Right Org");
        let person = entity(EntityKind::Person, "Same Lei Person");
        let mut superseded = active_assertion(left.id, "lei", "5493001KJTIIGC8Y1R12");
        superseded.superseded_at = Some(now());
        superseded.superseded_by = Some(Uuid::new_v4());
        let mut data = data_with(vec![left.clone(), right.clone(), person.clone()]);
        data.property_assertions.push(superseded);
        data.property_assertions
            .push(active_assertion(right.id, "lei", "5493001KJTIIGC8Y1R12"));
        data.property_assertions
            .push(active_assertion(person.id, "lei", "5493001KJTIIGC8Y1R12"));
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&left.id)
                    && item.entity_ids.contains(&right.id)
                    && item.rule == SuggestionRule::SharedIdentifier)
            }),
            "superseded assertion must not match: {actual:?}"
        );
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&right.id) && item.entity_ids.contains(&person.id))
            }),
            "cross-kind shared lei must not match: {actual:?}"
        );
    }

    #[test]
    fn shared_neighbors_requires_two_non_hub_and_same_kind() {
        let left = entity(EntityKind::Person, "Alice Shared");
        let right = entity(EntityKind::Person, "Alicia Shared");
        let alone = entity(EntityKind::Person, "Solo Neighbor");
        let peer = entity(EntityKind::Person, "Peer One");
        let n1 = entity(EntityKind::Organization, "Neighbor One");
        let n2 = entity(EntityKind::Organization, "Neighbor Two");
        let n3 = entity(EntityKind::Organization, "Neighbor Three");
        let org = entity(EntityKind::Organization, "Cross Kind Org");
        let mut data = data_with(vec![
            left.clone(),
            right.clone(),
            alone.clone(),
            peer.clone(),
            n1.clone(),
            n2.clone(),
            n3.clone(),
            org.clone(),
        ]);
        data.relationships = vec![
            relationship(&left, &n1, 1),
            relationship(&left, &n2, 2),
            relationship(&right, &n1, 3),
            relationship(&right, &n2, 4),
            relationship(&alone, &n1, 5),
            relationship(&peer, &n3, 6),
            relationship(&org, &n1, 7),
            relationship(&org, &n2, 8),
        ];
        let actual = suggest_resolutions(&data);
        let pair = actual
            .iter()
            .find(|item| {
                item.rule == SuggestionRule::SharedNeighbors
                    && item.entity_ids.contains(&left.id)
                    && item.entity_ids.contains(&right.id)
            })
            .expect("shared neighbors");
        assert_eq!(pair.score, 65);
        assert!(
            matches!(
                pair.evidence.as_slice(),
                [MatchEvidence::SharedNeighbors {
                    shared_count,
                    neighbor_ids,
                    ..
                }] if *shared_count == 2 && neighbor_ids.len() == 2
            ),
            "{:?}",
            pair.evidence
        );
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&alone.id)
                    && item.entity_ids.contains(&left.id)
                    && item.rule == SuggestionRule::SharedNeighbors)
            }),
            "single shared neighbor must not match: {actual:?}"
        );
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&org.id) && item.entity_ids.contains(&left.id))
            }),
            "cross-kind shared neighbors must not match: {actual:?}"
        );
    }

    #[test]
    fn shared_neighbors_excludes_hub_neighbors() {
        let left = entity(EntityKind::Person, "Hub Left");
        let right = entity(EntityKind::Person, "Hub Right");
        let shared_a = entity(EntityKind::Organization, "Keep A");
        let shared_b = entity(EntityKind::Organization, "Keep B");
        let hub = entity(EntityKind::Location, "United States");
        let mut spokes = Vec::new();
        for index in 0..26 {
            spokes.push(entity(EntityKind::Person, &format!("Spoke {index}")));
        }
        let mut entities = vec![
            left.clone(),
            right.clone(),
            shared_a.clone(),
            shared_b.clone(),
            hub.clone(),
        ];
        entities.extend(spokes.iter().cloned());
        let mut data = data_with(entities);
        let mut relationships = vec![
            relationship(&left, &shared_a, 1),
            relationship(&left, &hub, 2),
            relationship(&right, &shared_b, 3),
            relationship(&right, &hub, 4),
        ];
        for (index, spoke) in spokes.iter().enumerate() {
            relationships.push(relationship(&hub, spoke, (index + 10) as i64));
        }
        data.relationships = relationships;
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.rule == SuggestionRule::SharedNeighbors
                    && item.entity_ids.contains(&left.id)
                    && item.entity_ids.contains(&right.id))
            }),
            "hub-only overlap must not match: {actual:?}"
        );
    }

    #[test]
    fn multi_signal_dedup_keeps_one_suggestion_with_combined_evidence() {
        let mut left = entity(EntityKind::Organization, "Acme Corp.");
        let mut right = entity(EntityKind::Organization, "ACME Corporation, Inc.");
        left.fields.push("lei", "5493001KJTIIGC8Y1R12");
        right.fields.push("lei", "5493001KJTIIGC8Y1R12");
        let data = data_with(vec![left.clone(), right.clone()]);
        let actual = suggest_resolutions(&data);
        let matches: Vec<_> = actual
            .iter()
            .filter(|item| {
                item.entity_ids.contains(&left.id) && item.entity_ids.contains(&right.id)
            })
            .collect();
        assert_eq!(matches.len(), 1, "{matches:?}");
        let pair = matches[0];
        assert_eq!(pair.rule, SuggestionRule::SharedIdentifier);
        assert!(pair.score >= 82);
        assert!(
            pair.evidence
                .iter()
                .any(|evidence| { matches!(evidence, MatchEvidence::SharedIdentifier { .. }) }),
            "{:?}",
            pair.evidence
        );
        assert!(
            pair.evidence
                .iter()
                .any(|evidence| matches!(evidence, MatchEvidence::NormalizedName { .. })),
            "{:?}",
            pair.evidence
        );
    }

    #[test]
    fn resolution_rejections_suppress_new_matching_rules() {
        let mut left = entity(EntityKind::Organization, "Acme Corp.");
        let mut right = entity(EntityKind::Organization, "ACME Corporation, Inc.");
        left.fields.push("lei", "5493001KJTIIGC8Y1R12");
        right.fields.push("lei", "5493001KJTIIGC8Y1R12");
        let n1 = entity(EntityKind::Domain, "one.example");
        let n2 = entity(EntityKind::Domain, "two.example");
        let mut data = data_with(vec![left.clone(), right.clone(), n1.clone(), n2.clone()]);
        data.relationships = vec![
            relationship(&left, &n1, 1),
            relationship(&left, &n2, 2),
            relationship(&right, &n1, 3),
            relationship(&right, &n2, 4),
        ];
        let pair = EntityPair::try_new(left.id, right.id).expect("pair");
        data.resolution_rejections.push(ResolutionRejection {
            investigation_id: Uuid::nil(),
            entity_a: pair.entity_a,
            entity_b: pair.entity_b,
            reason: Some("analyst said no".into()),
            created_at: now(),
        });
        let actual = suggest_resolutions(&data);
        assert!(
            actual.iter().all(|item| {
                !(item.entity_ids.contains(&left.id) && item.entity_ids.contains(&right.id))
            }),
            "rejection must suppress normalized/shared-id/shared-neighbor: {actual:?}"
        );
    }
}
