//! Bi-temporal validity for relationships and property assertions.
//!
//! Valid time (`valid_from` / `valid_to`) is when a fact held in the world.
//! Transaction time (`created_at` / `asserted_at`, optionally filtered by `known_at`) is when
//! the workbench recorded it. Pure functions only — no SQLite I/O.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::common::Timestamp;
use super::relationship::Relationship;
use super::workspace::InvestigationData;

/// Inclusive valid-time interval. Open ends are unbounded (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidityWindow {
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
}

/// Rejects an inverted validity window (`valid_from` after `valid_to`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidityWindowError {
    pub message: String,
}

impl std::fmt::Display for ValidityWindowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ValidityWindowError {}

impl ValidityWindow {
    /// Builds a window, rejecting `valid_from > valid_to` when both are set.
    pub fn new(
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Result<Self, ValidityWindowError> {
        if let (Some(from), Some(to)) = (valid_from, valid_to)
            && from > to
        {
            return Err(ValidityWindowError {
                message: format!(
                    "valid_from ({}) must not be after valid_to ({})",
                    from.to_rfc3339(),
                    to.to_rfc3339()
                ),
            });
        }
        Ok(Self {
            valid_from,
            valid_to,
        })
    }

    /// True when `at` falls inside the inclusive window (open ends unbounded).
    pub fn is_active_at(&self, at: Timestamp) -> bool {
        self.valid_from.is_none_or(|from| at >= from) && self.valid_to.is_none_or(|to| at <= to)
    }
}

/// Bi-temporal query: valid time plus optional transaction-time ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalQuery {
    pub valid_at: Timestamp,
    pub known_at: Option<Timestamp>,
}

impl TemporalQuery {
    pub fn new(valid_at: Timestamp, known_at: Option<Timestamp>) -> Self {
        Self { valid_at, known_at }
    }
}

/// Deterministic graph/property delta between two bi-temporal snapshots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalGraphDiff {
    pub added_relationships: Vec<Uuid>,
    pub removed_relationships: Vec<Uuid>,
    pub added_assertions: Vec<Uuid>,
    pub removed_assertions: Vec<Uuid>,
    /// Entity + property key whose active value set changed between the snapshots.
    pub changed_properties: Vec<ChangedProperty>,
}

/// One property key on an entity whose active values differ across snapshots.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChangedProperty {
    pub entity_id: Uuid,
    pub key: String,
}

/// Filters relationships and property assertions to a bi-temporal snapshot.
///
/// Keeps rows whose [`ValidityWindow`] is active at `query.valid_at`. When `known_at` is set,
/// also requires `created_at` / `asserted_at` ≤ that instant (transaction-time as-of).
pub fn snapshot_as_of(data: &InvestigationData, query: TemporalQuery) -> InvestigationData {
    let mut snapshot = data.clone();
    snapshot.relationships = data
        .relationships
        .iter()
        .filter(|relationship| relationship_matches(relationship, query))
        .cloned()
        .collect();
    snapshot.property_assertions = data
        .property_assertions
        .iter()
        .filter(|assertion| assertion_matches(assertion, query))
        .cloned()
        .collect();
    snapshot
}

/// Diffs two bi-temporal snapshots of the same investigation data.
pub fn diff_graph_as_of(
    data: &InvestigationData,
    from: TemporalQuery,
    to: TemporalQuery,
) -> TemporalGraphDiff {
    let from_snap = snapshot_as_of(data, from);
    let to_snap = snapshot_as_of(data, to);
    let from_rels: BTreeSet<Uuid> = from_snap.relationships.iter().map(|item| item.id).collect();
    let to_rels: BTreeSet<Uuid> = to_snap.relationships.iter().map(|item| item.id).collect();
    let from_assertions: BTreeSet<Uuid> = from_snap
        .property_assertions
        .iter()
        .map(|item| item.id)
        .collect();
    let to_assertions: BTreeSet<Uuid> = to_snap
        .property_assertions
        .iter()
        .map(|item| item.id)
        .collect();
    let added_relationships: Vec<Uuid> = to_rels.difference(&from_rels).copied().collect();
    let removed_relationships: Vec<Uuid> = from_rels.difference(&to_rels).copied().collect();
    let added_assertions: Vec<Uuid> = to_assertions
        .difference(&from_assertions)
        .copied()
        .collect();
    let removed_assertions: Vec<Uuid> = from_assertions
        .difference(&to_assertions)
        .copied()
        .collect();
    let from_props = active_property_values(&from_snap.property_assertions, from.known_at);
    let to_props = active_property_values(&to_snap.property_assertions, to.known_at);
    let mut keys: BTreeSet<(Uuid, String)> = BTreeSet::new();
    keys.extend(from_props.keys().cloned());
    keys.extend(to_props.keys().cloned());
    let mut changed_properties = Vec::new();
    for key in keys {
        let left = from_props.get(&key);
        let right = to_props.get(&key);
        if left != right {
            changed_properties.push(ChangedProperty {
                entity_id: key.0,
                key: key.1,
            });
        }
    }
    TemporalGraphDiff {
        added_relationships,
        removed_relationships,
        added_assertions,
        removed_assertions,
        changed_properties,
    }
}

fn relationship_matches(relationship: &Relationship, query: TemporalQuery) -> bool {
    let window = ValidityWindow {
        valid_from: relationship.valid_from,
        valid_to: relationship.valid_to,
    };
    if !window.is_active_at(query.valid_at) {
        return false;
    }
    match query.known_at {
        Some(known_at) => relationship.created_at <= known_at,
        None => true,
    }
}

fn assertion_matches(assertion: &PropertyAssertion, query: TemporalQuery) -> bool {
    let window = ValidityWindow {
        valid_from: assertion.valid_from,
        valid_to: assertion.valid_to,
    };
    if !window.is_active_at(query.valid_at) {
        return false;
    }
    match query.known_at {
        Some(known_at) => {
            if assertion.asserted_at > known_at {
                return false;
            }
            // Transaction-time as-of: treat as superseded only once the supersede is known.
            !matches!(
                assertion.superseded_at,
                Some(superseded_at) if superseded_at <= known_at
            )
        }
        None => true,
    }
}

fn active_property_values(
    assertions: &[PropertyAssertion],
    known_at: Option<Timestamp>,
) -> BTreeMap<(Uuid, String), BTreeSet<String>> {
    let mut map: BTreeMap<(Uuid, String), BTreeSet<String>> = BTreeMap::new();
    for assertion in assertions {
        let is_active = match known_at {
            Some(known_at) => !matches!(
                assertion.superseded_at,
                Some(superseded_at) if superseded_at <= known_at
            ),
            None => assertion.is_active(),
        };
        if !is_active {
            continue;
        }
        map.entry((assertion.entity_id, assertion.key.clone()))
            .or_default()
            .insert(assertion.value.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use crate::model::{
        Confidence, Entity, EntityKind, Investigation, Provenance, Relationship, now,
    };

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()
            .expect("timestamp")
    }

    fn empty_data() -> InvestigationData {
        let stamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::nil(),
            name: "t".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        })
    }

    fn edge(
        id: Uuid,
        from: Uuid,
        to: Uuid,
        created_at: Timestamp,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> Relationship {
        Relationship {
            id,
            investigation_id: Uuid::nil(),
            seq: 1,
            from_id: from,
            to_id: to,
            kind: "resolves_to".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at,
            valid_from,
            valid_to,
        }
    }

    fn assertion(
        id: Uuid,
        entity_id: Uuid,
        key: &str,
        value: &str,
        asserted_at: Timestamp,
        valid_from: Option<Timestamp>,
        valid_to: Option<Timestamp>,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id,
            investigation_id: Uuid::nil(),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: String::new(),
            asserted_at,
            superseded_at: None,
            superseded_by: None,
            valid_from,
            valid_to,
            admiralty: None,
        }
    }

    #[test]
    fn validity_window_rejects_inverted_range() {
        let from = stamp(2024, 6, 2);
        let to = stamp(2024, 6, 1);
        let error = ValidityWindow::new(Some(from), Some(to)).expect_err("inverted");
        assert!(error.message.contains("valid_from"));
    }

    #[test]
    fn validity_window_is_active_at_inclusive_bounds() {
        let window = ValidityWindow::new(Some(stamp(2024, 1, 1)), Some(stamp(2024, 12, 31)))
            .expect("window");
        assert!(window.is_active_at(stamp(2024, 1, 1)));
        assert!(window.is_active_at(stamp(2024, 6, 15)));
        assert!(window.is_active_at(stamp(2024, 12, 31)));
        assert!(!window.is_active_at(stamp(2023, 12, 31)));
        assert!(!window.is_active_at(stamp(2025, 1, 1)));
        let open = ValidityWindow::new(None, None).expect("open");
        assert!(open.is_active_at(stamp(1999, 1, 1)));
    }

    #[test]
    fn snapshot_as_of_filters_valid_time_and_known_at() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let early = Uuid::from_u128(10);
        let late = Uuid::from_u128(11);
        let bounded = Uuid::from_u128(12);
        let mut data = empty_data();
        data.entities = vec![Entity {
            id: a,
            investigation_id: Uuid::nil(),
            seq: 1,
            kind: EntityKind::Domain,
            value: "a.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Default::default(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 1, 1),
            updated_at: stamp(2024, 1, 1),
        }];
        data.relationships = vec![
            edge(early, a, b, stamp(2024, 1, 1), None, None),
            edge(late, a, b, stamp(2024, 6, 1), None, None),
            edge(
                bounded,
                a,
                b,
                stamp(2024, 3, 10),
                Some(stamp(2024, 3, 1)),
                Some(stamp(2024, 3, 31)),
            ),
        ];
        data.property_assertions = vec![
            assertion(
                Uuid::from_u128(20),
                a,
                "asn",
                "64500",
                stamp(2024, 1, 1),
                Some(stamp(2024, 1, 1)),
                Some(stamp(2024, 3, 31)),
            ),
            assertion(
                Uuid::from_u128(21),
                a,
                "asn",
                "64501",
                stamp(2024, 4, 1),
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        // valid_at in March window; known_at before the March-recorded edge and April assertion.
        let mid = TemporalQuery::new(stamp(2024, 3, 15), Some(stamp(2024, 2, 1)));
        let snap = snapshot_as_of(&data, mid);
        let ids: BTreeSet<Uuid> = snap.relationships.iter().map(|item| item.id).collect();
        assert_eq!(ids, BTreeSet::from([early]));
        assert_eq!(snap.property_assertions.len(), 1);
        assert_eq!(snap.property_assertions[0].value, "64500");
    }

    #[test]
    fn diff_graph_as_of_lists_adds_removes_and_changed_properties() {
        let entity = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let mut data = empty_data();
        let first = Uuid::from_u128(30);
        let second = Uuid::from_u128(31);
        data.relationships = vec![
            edge(
                first,
                entity,
                other,
                stamp(2024, 1, 1),
                None,
                Some(stamp(2024, 3, 31)),
            ),
            edge(
                second,
                entity,
                other,
                stamp(2024, 4, 1),
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        // Same UNIQUE (from,kind,to) can't hold two edges in storage; diff still works in memory.
        data.relationships[1].kind = "alias_of".into();
        data.property_assertions = vec![
            assertion(
                Uuid::from_u128(40),
                entity,
                "registrar",
                "old",
                stamp(2024, 1, 1),
                None,
                Some(stamp(2024, 3, 31)),
            ),
            assertion(
                Uuid::from_u128(41),
                entity,
                "registrar",
                "new",
                stamp(2024, 4, 1),
                Some(stamp(2024, 4, 1)),
                None,
            ),
        ];
        let from = TemporalQuery::new(stamp(2024, 2, 1), None);
        let to = TemporalQuery::new(stamp(2024, 5, 1), None);
        let diff = diff_graph_as_of(&data, from, to);
        assert_eq!(diff.added_relationships, vec![second]);
        assert_eq!(diff.removed_relationships, vec![first]);
        assert_eq!(diff.added_assertions, vec![Uuid::from_u128(41)]);
        assert_eq!(diff.removed_assertions, vec![Uuid::from_u128(40)]);
        assert_eq!(
            diff.changed_properties,
            vec![ChangedProperty {
                entity_id: entity,
                key: "registrar".into(),
            }]
        );
    }

    #[test]
    fn diff_graph_as_of_detects_changed_properties_across_known_at_supersession() {
        let entity = Uuid::from_u128(1);
        let t1 = stamp(2024, 1, 1);
        let t2 = stamp(2024, 2, 1);
        let t3 = stamp(2024, 3, 1);
        let valid_at = stamp(2024, 1, 15);
        let mut data = empty_data();
        let mut old = assertion(Uuid::from_u128(50), entity, "asn", "64500", t1, None, None);
        old.superseded_at = Some(t2);
        old.superseded_by = Some(Uuid::from_u128(51));
        let new = assertion(Uuid::from_u128(51), entity, "asn", "64501", t2, None, None);
        data.property_assertions = vec![old, new];
        let from = TemporalQuery::new(valid_at, Some(t1));
        let to = TemporalQuery::new(valid_at, Some(t3));
        let diff = diff_graph_as_of(&data, from, to);
        assert_eq!(diff.added_assertions, vec![Uuid::from_u128(51)]);
        assert_eq!(diff.removed_assertions, vec![Uuid::from_u128(50)]);
        assert_eq!(
            diff.changed_properties,
            vec![ChangedProperty {
                entity_id: entity,
                key: "asn".into(),
            }]
        );
        // Supersession with no successor: without known_at-aware active filtering,
        // from_snap still contains the superseded row but active_property_values
        // would drop it via is_active(), yielding empty==empty and missing the change.
        let mut superseded_only = empty_data();
        let mut lone = assertion(
            Uuid::from_u128(60),
            entity,
            "registrar",
            "acme",
            t1,
            None,
            None,
        );
        lone.superseded_at = Some(t2);
        superseded_only.property_assertions = vec![lone];
        let lone_diff = diff_graph_as_of(
            &superseded_only,
            TemporalQuery::new(valid_at, Some(t1)),
            TemporalQuery::new(valid_at, Some(t3)),
        );
        assert_eq!(lone_diff.removed_assertions, vec![Uuid::from_u128(60)]);
        assert_eq!(
            lone_diff.changed_properties,
            vec![ChangedProperty {
                entity_id: entity,
                key: "registrar".into(),
            }]
        );
    }
}
