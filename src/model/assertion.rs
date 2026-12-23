//! Per-property assertions with provenance and supersede history.
//!
//! [`Entity::fields`] remains the deterministic current projection. Each key/value written
//! through storage is also recorded as a [`PropertyAssertion`] so competing provenances survive
//! merge and can power later conflict detection. [`detect_property_conflicts`] surfaces keys with
//! two or more distinct active values (pre-merge preview or post-merge inspection).

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::common::{Confidence, Provenance, Timestamp, now};

/// One asserted value for an entity property, optionally superseded by a later assertion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyAssertion {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub entity_id: Uuid,
    pub key: String,
    /// Exact string fidelity with [`crate::model::Fields`] values.
    pub value: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    #[serde(default)]
    pub source_id: Option<Uuid>,
    #[serde(default)]
    pub asserted_by: String,
    pub asserted_at: Timestamp,
    #[serde(default)]
    pub superseded_at: Option<Timestamp>,
    #[serde(default)]
    pub superseded_by: Option<Uuid>,
    /// Inclusive start of valid time (when the property held in the world). Open when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    /// Inclusive end of valid time. Open when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Timestamp>,
    /// Optional NATO Admiralty grade (`A1`‥`F6`). Absent on older archives and ungraded rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<AdmiraltyRating>,
}

impl PropertyAssertion {
    pub fn is_active(&self) -> bool {
        self.superseded_at.is_none()
    }
}

/// One side of a property conflict: an active assertion whose value disagrees with another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictingAssertion {
    pub assertion_id: Uuid,
    pub entity_id: Uuid,
    pub value: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    #[serde(default)]
    pub source_id: Option<Uuid>,
    pub asserted_at: Timestamp,
}

/// Active assertions for one property key that disagree on value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyConflict {
    pub key: String,
    pub assertions: Vec<ConflictingAssertion>,
}

impl From<&PropertyAssertion> for ConflictingAssertion {
    fn from(assertion: &PropertyAssertion) -> Self {
        Self {
            assertion_id: assertion.id,
            entity_id: assertion.entity_id,
            value: assertion.value.clone(),
            provenance: assertion.provenance,
            confidence: assertion.confidence,
            source_id: assertion.source_id,
            asserted_at: assertion.asserted_at,
        }
    }
}

/// Groups active assertions on `entity_ids` by key and emits conflicts when a key has two or
/// more distinct values. Same value from multiple entities is agreement, not a conflict.
///
/// Ordering is deterministic: conflicts by `key ASC`; assertions within a conflict by
/// `value ASC`, `asserted_at DESC`, `assertion_id ASC`. Superseded assertions are ignored.
pub fn detect_property_conflicts(
    assertions: &[PropertyAssertion],
    entity_ids: &[Uuid],
) -> Vec<PropertyConflict> {
    if entity_ids.is_empty() {
        return Vec::new();
    }
    let wanted: HashSet<Uuid> = entity_ids.iter().copied().collect();
    let mut by_key: BTreeMap<String, Vec<&PropertyAssertion>> = BTreeMap::new();
    for assertion in assertions {
        if !assertion.is_active() || !wanted.contains(&assertion.entity_id) {
            continue;
        }
        by_key
            .entry(assertion.key.clone())
            .or_default()
            .push(assertion);
    }
    let mut conflicts = Vec::new();
    for (key, group) in by_key {
        let distinct: HashSet<&str> = group.iter().map(|item| item.value.as_str()).collect();
        if distinct.len() < 2 {
            continue;
        }
        let mut conflicting: Vec<ConflictingAssertion> =
            group.into_iter().map(ConflictingAssertion::from).collect();
        conflicting.sort_by(|left, right| {
            left.value
                .cmp(&right.value)
                .then_with(|| right.asserted_at.cmp(&left.asserted_at))
                .then_with(|| left.assertion_id.cmp(&right.assertion_id))
        });
        conflicts.push(PropertyConflict {
            key,
            assertions: conflicting,
        });
    }
    conflicts
}

/// Input for appending (or idempotently reusing) a property assertion.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPropertyAssertion {
    pub entity_id: Uuid,
    pub key: String,
    pub value: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub source_id: Option<Uuid>,
    pub asserted_by: String,
    pub asserted_at: Option<Timestamp>,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
    pub admiralty: Option<AdmiraltyRating>,
}

impl NewPropertyAssertion {
    pub fn new(
        entity_id: Uuid,
        key: impl Into<String>,
        value: impl Into<String>,
        provenance: Provenance,
    ) -> Self {
        Self {
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::Unknown,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    pub fn with_confidence(mut self, confidence: Confidence) -> Self {
        self.confidence = confidence;
        self
    }

    pub fn with_source(mut self, source_id: Option<Uuid>) -> Self {
        self.source_id = source_id;
        self
    }

    pub fn with_asserted_by(mut self, asserted_by: impl Into<String>) -> Self {
        self.asserted_by = asserted_by.into();
        self
    }

    pub fn with_asserted_at(mut self, asserted_at: Timestamp) -> Self {
        self.asserted_at = Some(asserted_at);
        self
    }

    pub fn with_validity(
        mut self,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Self {
        self.valid_from = valid_from;
        self.valid_to = valid_to;
        self
    }

    pub fn with_admiralty(mut self, admiralty: Option<AdmiraltyRating>) -> Self {
        self.admiralty = admiralty;
        self
    }

    pub fn asserted_at_or_now(&self) -> Timestamp {
        self.asserted_at.unwrap_or_else(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};

    fn assertion(
        id: Uuid,
        entity_id: Uuid,
        key: &str,
        value: &str,
        asserted_at: Timestamp,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id,
            investigation_id: Uuid::nil(),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: String::new(),
            asserted_at,
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }

    #[test]
    fn new_assertion_defaults_are_stable() {
        let entity_id = Uuid::nil();
        let actual =
            NewPropertyAssertion::new(entity_id, "registrar", "Example", Provenance::Collected);
        assert_eq!(actual.entity_id, entity_id);
        assert_eq!(actual.key, "registrar");
        assert_eq!(actual.value, "Example");
        assert_eq!(actual.provenance, Provenance::Collected);
        assert_eq!(actual.confidence, Confidence::Unknown);
        assert!(actual.source_id.is_none());
        assert!(actual.asserted_by.is_empty());
        assert!(actual.asserted_at.is_none());
    }

    #[test]
    fn active_means_not_superseded() {
        let stamp = now();
        let mut item = assertion(Uuid::new_v4(), Uuid::new_v4(), "asn", "AS64500", stamp);
        item.confidence = Confidence::High;
        assert!(item.is_active());
        item.superseded_at = Some(stamp);
        item.superseded_by = Some(Uuid::new_v4());
        assert!(!item.is_active());
    }

    #[test]
    fn detect_conflicts_ignores_agreement_and_superseded() {
        let left = Uuid::from_u128(1);
        let right = Uuid::from_u128(2);
        let early = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let late = early + Duration::hours(1);
        let id_agree_a = Uuid::from_u128(10);
        let id_agree_b = Uuid::from_u128(11);
        let id_old = Uuid::from_u128(12);
        let id_new = Uuid::from_u128(13);
        let mut superseded = assertion(id_old, left, "asn", "AS1", early);
        superseded.superseded_at = Some(late);
        superseded.superseded_by = Some(id_new);
        let assertions = vec![
            assertion(id_agree_a, left, "registrar", "Same", early),
            assertion(id_agree_b, right, "registrar", "Same", late),
            superseded,
            assertion(id_new, left, "asn", "AS2", late),
        ];
        let actual = detect_property_conflicts(&assertions, &[left, right]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn detect_conflicts_pre_merge_and_post_merge_are_same_logic() {
        let left = Uuid::from_u128(1);
        let right = Uuid::from_u128(2);
        let survivor = Uuid::from_u128(3);
        let early = Utc.with_ymd_and_hms(2024, 6, 1, 12, 0, 0).unwrap();
        let mid = early + Duration::minutes(5);
        let late = early + Duration::minutes(10);
        let id_b = Uuid::from_u128(20);
        let id_a = Uuid::from_u128(21);
        let id_c = Uuid::from_u128(22);
        let pre = vec![
            assertion(id_b, left, "country", "US", mid),
            assertion(id_a, right, "country", "CA", late),
            assertion(id_c, left, "asn", "AS9", early),
        ];
        let pre_conflicts = detect_property_conflicts(&pre, &[left, right]);
        assert_eq!(pre_conflicts.len(), 1);
        assert_eq!(pre_conflicts[0].key, "country");
        assert_eq!(
            pre_conflicts[0]
                .assertions
                .iter()
                .map(|item| item.value.as_str())
                .collect::<Vec<_>>(),
            vec!["CA", "US"]
        );
        assert_eq!(
            pre_conflicts[0].assertions[0].assertion_id, id_a,
            "value ASC then asserted_at DESC"
        );
        let post = vec![
            assertion(id_b, survivor, "country", "US", mid),
            assertion(id_a, survivor, "country", "CA", late),
            assertion(id_c, survivor, "asn", "AS9", early),
        ];
        let post_conflicts = detect_property_conflicts(&post, &[survivor]);
        assert_eq!(post_conflicts.len(), 1);
        assert_eq!(post_conflicts[0].key, "country");
        assert_eq!(post_conflicts[0].assertions.len(), 2);
        assert_eq!(post_conflicts[0].assertions[0].value, "CA");
        assert_eq!(post_conflicts[0].assertions[1].value, "US");
    }

    #[test]
    fn detect_conflicts_orders_keys_and_assertions_deterministically() {
        let entity = Uuid::from_u128(1);
        let t0 = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let t1 = t0 + Duration::seconds(1);
        let t2 = t0 + Duration::seconds(2);
        let assertions = vec![
            assertion(Uuid::from_u128(3), entity, "z_key", "b", t0),
            assertion(Uuid::from_u128(2), entity, "z_key", "a", t1),
            assertion(Uuid::from_u128(1), entity, "a_key", "y", t2),
            assertion(Uuid::from_u128(4), entity, "a_key", "x", t0),
            assertion(Uuid::from_u128(5), entity, "a_key", "x", t1),
        ];
        let actual = detect_property_conflicts(&assertions, &[entity]);
        assert_eq!(
            actual
                .iter()
                .map(|item| item.key.as_str())
                .collect::<Vec<_>>(),
            vec!["a_key", "z_key"]
        );
        let a_values: Vec<&str> = actual[0]
            .assertions
            .iter()
            .map(|item| item.value.as_str())
            .collect();
        assert_eq!(a_values, vec!["x", "x", "y"]);
        assert_eq!(actual[0].assertions[0].assertion_id, Uuid::from_u128(5));
        assert_eq!(actual[0].assertions[1].assertion_id, Uuid::from_u128(4));
        assert_eq!(actual[1].assertions[0].value, "a");
        assert_eq!(actual[1].assertions[1].value, "b");
    }
}
