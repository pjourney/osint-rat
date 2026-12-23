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

use super::common::{Timestamp, now};
use super::entity::{Entity, EntityKind};
use super::ids::{RefKind, ShortRef};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionRule {
    SameCanonicalValue,
    UsernameProfileUrl,
}

impl SuggestionRule {
    pub fn as_str(self) -> &'static str {
        match self {
            SuggestionRule::SameCanonicalValue => "same_canonical_value",
            SuggestionRule::UsernameProfileUrl => "username_profile_url",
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

/// Rules v1: same canonical email/domain/IP/repo URL; username↔profile URL.
///
/// Certificate↔host links stay on the graph (`covers` / `presents_certificate`). They are never
/// merge suggestions. Persisted [`ResolutionRejection`] rows suppress matching pairs.
pub fn suggest_resolutions(data: &InvestigationData) -> Vec<ResolutionSuggestion> {
    let mut suggestions = Vec::new();
    push_same_canonical_value(&mut suggestions, data);
    push_username_profile_urls(&mut suggestions, data);
    suggestions.retain(|suggestion| suggestion.entity_ids.len() >= 2);
    dedupe_suggestions(&mut suggestions);
    suggestions.retain(|suggestion| !already_resolved(data, &suggestion.entity_ids));
    suggestions
        .retain(|suggestion| !contains_rejected_pair(suggestion, &data.resolution_rejections));
    suggestions.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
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
    match evidence.first() {
        Some(MatchEvidence::CanonicalValueMatch {
            kind, canonical, ..
        }) => {
            let label = match kind.as_str() {
                "domain_or_hostname" => "same canonical domain or hostname",
                "url_or_repository" => "same canonical URL or repository URL",
                "ip" => "same canonical IP",
                "email" => "same canonical email",
                other => other,
            };
            format!("{label} ({canonical})")
        }
        Some(MatchEvidence::UsernameProfileUrl {
            username,
            profile_url,
            ..
        }) => format!("username {username} matches profile URL {profile_url}"),
        None => fallback.to_string(),
    }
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

fn dedupe_suggestions(suggestions: &mut Vec<ResolutionSuggestion>) {
    let mut seen: HashSet<Vec<Uuid>> = HashSet::new();
    suggestions.retain(|suggestion| seen.insert(suggestion.entity_ids.clone()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntityKind, Fields, Investigation, InvestigationData, Provenance};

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
}
