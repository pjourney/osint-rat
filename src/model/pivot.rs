//! Cross-case entity pivot index.
//!
//! Pure domain logic: walks loaded [`InvestigationData`] slices, never touches SQLite, and
//! never mutates provenance or ontology records. Output ordering is deterministic.
//!
//! When [`PivotOptions::max_marking`] (or the `max_marking` argument on [`pivot_lookup`]) is set,
//! every investigation is passed through [`redact_investigation`] before keys are extracted, and
//! investigations whose own marking exceeds the ceiling are skipped entirely. Above-ceiling
//! entities must never appear in occurrences, must never increment `case_count` / `shared_keys`,
//! and must never leak the existence of a redacted case or entity.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::workspace::InvestigationData;

/// Default minimum number of distinct cases for an overlap cluster.
pub const DEFAULT_MIN_CASES: usize = 2;

/// Canonical pivot key: entity kind plus already-normalized value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PivotKey {
    pub kind: EntityKind,
    pub normalized_value: String,
}

impl PivotKey {
    /// Builds a key from a visible entity using its stored canonical value.
    pub fn from_entity(entity: &Entity) -> Self {
        Self {
            kind: entity.kind.clone(),
            normalized_value: entity.value.clone(),
        }
    }
}

/// Filters and ceilings for overlap queries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotOptions {
    pub kind: Option<EntityKind>,
    /// Minimum distinct cases for a cluster (default [`DEFAULT_MIN_CASES`]). Must be ≥ 2.
    pub min_cases: usize,
    pub limit: Option<usize>,
    pub max_marking: Option<Marking>,
}

impl Default for PivotOptions {
    fn default() -> Self {
        Self {
            kind: None,
            min_cases: DEFAULT_MIN_CASES,
            limit: None,
            max_marking: None,
        }
    }
}

/// One visible entity occurrence inside a pivot cluster or lookup report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PivotOccurrence {
    pub investigation_id: Uuid,
    pub investigation_name: String,
    pub entity_id: Uuid,
    pub entity_seq: i64,
    pub entity_value: String,
    pub entity_label: String,
}

/// Entities sharing one [`PivotKey`] across two or more visible cases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PivotCluster {
    pub kind: EntityKind,
    pub normalized_value: String,
    pub case_count: usize,
    pub occurrences: Vec<PivotOccurrence>,
}

impl PivotCluster {
    pub fn key(&self) -> PivotKey {
        PivotKey {
            kind: self.kind.clone(),
            normalized_value: self.normalized_value.clone(),
        }
    }
}

/// Result of [`cross_case_overlaps`] / [`case_overlaps`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PivotReport {
    pub min_cases: usize,
    /// Number of overlapping keys before `limit` truncation.
    pub shared_keys: usize,
    pub clusters: Vec<PivotCluster>,
}

/// Result of [`pivot_lookup`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PivotLookupReport {
    pub value: String,
    pub kind: Option<EntityKind>,
    pub case_count: usize,
    pub occurrences: Vec<PivotOccurrence>,
}

/// Keys that appear in at least [`PivotOptions::min_cases`] distinct investigations.
pub fn cross_case_overlaps(
    cases: &[InvestigationData],
    options: &PivotOptions,
) -> Result<PivotReport, String> {
    validate_min_cases(options.min_cases)?;
    let prepared = prepare_cases(cases, options.max_marking);
    let mut clusters = build_clusters(&prepared, options.kind.as_ref());
    clusters.retain(|cluster| cluster.case_count >= options.min_cases);
    sort_clusters(&mut clusters);
    let shared_keys = clusters.len();
    if let Some(limit) = options.limit {
        clusters.truncate(limit);
    }
    Ok(PivotReport {
        min_cases: options.min_cases,
        shared_keys,
        clusters,
    })
}

/// Overlap clusters that include `target_case_id` and at least `min_cases - 1` other cases.
pub fn case_overlaps(
    cases: &[InvestigationData],
    target_case_id: Uuid,
    options: &PivotOptions,
) -> Result<PivotReport, String> {
    validate_min_cases(options.min_cases)?;
    if !cases
        .iter()
        .any(|data| data.investigation.id == target_case_id)
    {
        return Err(format!("unknown investigation {target_case_id}"));
    }
    let prepared = prepare_cases(cases, options.max_marking);
    if !prepared
        .iter()
        .any(|data| data.investigation.id == target_case_id)
    {
        // Target exists in the input slice but was skipped by the marking ceiling.
        return Ok(PivotReport {
            min_cases: options.min_cases,
            shared_keys: 0,
            clusters: Vec::new(),
        });
    }
    let mut clusters = build_clusters(&prepared, options.kind.as_ref());
    clusters.retain(|cluster| {
        cluster
            .occurrences
            .iter()
            .any(|occurrence| occurrence.investigation_id == target_case_id)
            && cluster.case_count >= options.min_cases
    });
    sort_clusters(&mut clusters);
    let shared_keys = clusters.len();
    if let Some(limit) = options.limit {
        clusters.truncate(limit);
    }
    Ok(PivotReport {
        min_cases: options.min_cases,
        shared_keys,
        clusters,
    })
}

/// Finds every visible occurrence of `value` across cases (optional kind + marking ceiling).
pub fn pivot_lookup(
    cases: &[InvestigationData],
    value: &str,
    kind: Option<EntityKind>,
    max_marking: Option<Marking>,
) -> Result<PivotLookupReport, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("pivot lookup value must not be empty".into());
    }
    let prepared = prepare_cases(cases, max_marking);
    let mut occurrences = Vec::new();
    let mut case_ids: HashSet<Uuid> = HashSet::new();
    for data in &prepared {
        for entity in visible_entities(data, kind.as_ref()) {
            let normalized = entity.kind.normalize_value(trimmed);
            if entity.value != normalized {
                continue;
            }
            case_ids.insert(data.investigation.id);
            occurrences.push(occurrence_from(data, entity));
        }
    }
    sort_occurrences(&mut occurrences);
    Ok(PivotLookupReport {
        value: trimmed.to_string(),
        kind,
        case_count: case_ids.len(),
        occurrences,
    })
}

fn validate_min_cases(min_cases: usize) -> Result<(), String> {
    if min_cases < 2 {
        return Err(format!("min_cases must be at least 2 (got {min_cases})"));
    }
    Ok(())
}

fn prepare_cases(
    cases: &[InvestigationData],
    max_marking: Option<Marking>,
) -> Vec<InvestigationData> {
    let Some(ceiling) = max_marking else {
        return cases.to_vec();
    };
    cases
        .iter()
        .filter(|data| !data.investigation.marking.exceeds(ceiling))
        .map(|data| redact_investigation(data, ceiling).0)
        .collect()
}

fn visible_entities<'a>(
    data: &'a InvestigationData,
    kind: Option<&EntityKind>,
) -> impl Iterator<Item = &'a Entity> {
    data.entities.iter().filter(move |entity| {
        !data.is_absorbed(entity.id) && kind.is_none_or(|wanted| entity.kind == *wanted)
    })
}

fn build_clusters(cases: &[InvestigationData], kind: Option<&EntityKind>) -> Vec<PivotCluster> {
    let mut by_key: BTreeMap<PivotKey, Vec<PivotOccurrence>> = BTreeMap::new();
    for data in cases {
        for entity in visible_entities(data, kind) {
            let key = PivotKey::from_entity(entity);
            by_key
                .entry(key)
                .or_default()
                .push(occurrence_from(data, entity));
        }
    }
    by_key
        .into_iter()
        .map(|(key, mut occurrences)| {
            sort_occurrences(&mut occurrences);
            let case_count = occurrences
                .iter()
                .map(|occurrence| occurrence.investigation_id)
                .collect::<HashSet<_>>()
                .len();
            PivotCluster {
                kind: key.kind,
                normalized_value: key.normalized_value,
                case_count,
                occurrences,
            }
        })
        .collect()
}

fn occurrence_from(data: &InvestigationData, entity: &Entity) -> PivotOccurrence {
    PivotOccurrence {
        investigation_id: data.investigation.id,
        investigation_name: data.investigation.name.clone(),
        entity_id: entity.id,
        entity_seq: entity.seq,
        entity_value: entity.value.clone(),
        entity_label: entity.label.clone(),
    }
}

fn sort_clusters(clusters: &mut [PivotCluster]) {
    clusters.sort_by(|left, right| {
        right
            .case_count
            .cmp(&left.case_count)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.normalized_value.cmp(&right.normalized_value))
    });
}

fn sort_occurrences(occurrences: &mut [PivotOccurrence]) {
    occurrences.sort_by(|left, right| {
        cmp_investigation_name(&left.investigation_name, &right.investigation_name)
            .then_with(|| left.investigation_id.cmp(&right.investigation_id))
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });
}

fn cmp_investigation_name(left: &str, right: &str) -> Ordering {
    left.to_ascii_lowercase()
        .cmp(&right.to_ascii_lowercase())
        .then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Fields, Investigation, OBJECT_MARKING_FIELD, Provenance, Resolution, ResolutionStatus, now,
    };

    fn investigation(id: u128, name: &str, marking: Marking) -> Investigation {
        let timestamp = now();
        Investigation {
            id: Uuid::from_u128(id),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn entity(
        investigation_id: Uuid,
        id: u128,
        seq: i64,
        kind: EntityKind,
        value: &str,
        marking: Marking,
    ) -> Entity {
        let timestamp = now();
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Entity {
            id: Uuid::from_u128(id),
            investigation_id,
            seq,
            kind: kind.clone(),
            value: kind.normalize_value(value),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn case_with(
        id: u128,
        name: &str,
        marking: Marking,
        entities: Vec<Entity>,
    ) -> InvestigationData {
        let mut data = InvestigationData::empty(investigation(id, name, marking));
        data.entities = entities;
        data
    }

    fn active_resolution(
        investigation_id: Uuid,
        seq: i64,
        canonical_id: Uuid,
        absorbed_id: Uuid,
    ) -> Resolution {
        Resolution {
            id: Uuid::from_u128(9000 + seq as u128),
            investigation_id,
            seq,
            canonical_id,
            constituent_ids: vec![canonical_id, absorbed_id],
            status: ResolutionStatus::Active,
            reason: "same host".into(),
            created_by: "analyst".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        }
    }

    #[test]
    fn cross_case_overlaps_three_cases_deterministic() {
        let case_a = case_with(
            1,
            "Alpha",
            Marking::TlpClear,
            vec![
                entity(
                    Uuid::from_u128(1),
                    10,
                    1,
                    EntityKind::Domain,
                    "shared.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(1),
                    11,
                    2,
                    EntityKind::Ip,
                    "192.0.2.1",
                    Marking::Unmarked,
                ),
            ],
        );
        let case_b = case_with(
            2,
            "bravo",
            Marking::TlpClear,
            vec![
                entity(
                    Uuid::from_u128(2),
                    20,
                    1,
                    EntityKind::Domain,
                    "shared.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(2),
                    21,
                    2,
                    EntityKind::Email,
                    "ops@shared.example",
                    Marking::Unmarked,
                ),
            ],
        );
        let case_c = case_with(
            3,
            "Charlie",
            Marking::TlpClear,
            vec![
                entity(
                    Uuid::from_u128(3),
                    30,
                    1,
                    EntityKind::Domain,
                    "shared.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(3),
                    31,
                    2,
                    EntityKind::Ip,
                    "192.0.2.1",
                    Marking::Unmarked,
                ),
            ],
        );
        let cases = [case_a, case_b, case_c];
        let report = cross_case_overlaps(&cases, &PivotOptions::default()).expect("overlaps");
        assert_eq!(report.shared_keys, 2);
        assert_eq!(report.clusters.len(), 2);
        assert_eq!(report.clusters[0].normalized_value, "shared.example");
        assert_eq!(report.clusters[0].case_count, 3);
        assert_eq!(report.clusters[0].kind, EntityKind::Domain);
        assert_eq!(
            report.clusters[0]
                .occurrences
                .iter()
                .map(|occurrence| occurrence.investigation_name.as_str())
                .collect::<Vec<_>>(),
            vec!["Alpha", "bravo", "Charlie"]
        );
        assert_eq!(report.clusters[1].normalized_value, "192.0.2.1");
        assert_eq!(report.clusters[1].case_count, 2);
        assert_eq!(report.clusters[1].kind, EntityKind::Ip);
    }

    #[test]
    fn min_cases_kind_filter_and_limit() {
        let case_a = case_with(
            1,
            "A",
            Marking::Unmarked,
            vec![
                entity(
                    Uuid::from_u128(1),
                    10,
                    1,
                    EntityKind::Domain,
                    "one.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(1),
                    11,
                    2,
                    EntityKind::Ip,
                    "198.51.100.1",
                    Marking::Unmarked,
                ),
            ],
        );
        let case_b = case_with(
            2,
            "B",
            Marking::Unmarked,
            vec![
                entity(
                    Uuid::from_u128(2),
                    20,
                    1,
                    EntityKind::Domain,
                    "one.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(2),
                    21,
                    2,
                    EntityKind::Ip,
                    "198.51.100.1",
                    Marking::Unmarked,
                ),
            ],
        );
        let case_c = case_with(
            3,
            "C",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(3),
                30,
                1,
                EntityKind::Domain,
                "one.example",
                Marking::Unmarked,
            )],
        );
        let cases = [case_a, case_b, case_c];
        let domains = cross_case_overlaps(
            &cases,
            &PivotOptions {
                kind: Some(EntityKind::Domain),
                min_cases: 3,
                limit: None,
                max_marking: None,
            },
        )
        .expect("domains");
        assert_eq!(domains.shared_keys, 1);
        assert_eq!(domains.clusters[0].kind, EntityKind::Domain);
        assert_eq!(domains.clusters[0].case_count, 3);

        let limited = cross_case_overlaps(
            &cases,
            &PivotOptions {
                kind: None,
                min_cases: 2,
                limit: Some(1),
                max_marking: None,
            },
        )
        .expect("limited");
        assert_eq!(limited.shared_keys, 2);
        assert_eq!(limited.clusters.len(), 1);
        assert_eq!(limited.clusters[0].case_count, 3);

        let error = cross_case_overlaps(
            &cases,
            &PivotOptions {
                kind: None,
                min_cases: 1,
                limit: None,
                max_marking: None,
            },
        )
        .expect_err("min_cases");
        assert!(error.contains("min_cases"));
    }

    #[test]
    fn case_overlaps_scopes_to_target() {
        let case_a = case_with(
            1,
            "A",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(1),
                10,
                1,
                EntityKind::Domain,
                "a-only.example",
                Marking::Unmarked,
            )],
        );
        let case_b = case_with(
            2,
            "B",
            Marking::Unmarked,
            vec![
                entity(
                    Uuid::from_u128(2),
                    20,
                    1,
                    EntityKind::Domain,
                    "shared.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(2),
                    21,
                    2,
                    EntityKind::Domain,
                    "b-c.example",
                    Marking::Unmarked,
                ),
            ],
        );
        let case_c = case_with(
            3,
            "C",
            Marking::Unmarked,
            vec![
                entity(
                    Uuid::from_u128(3),
                    30,
                    1,
                    EntityKind::Domain,
                    "shared.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(3),
                    31,
                    2,
                    EntityKind::Domain,
                    "b-c.example",
                    Marking::Unmarked,
                ),
            ],
        );
        let cases = [case_a, case_b.clone(), case_c];
        let report = case_overlaps(&cases, Uuid::from_u128(2), &PivotOptions::default())
            .expect("case overlaps");
        assert_eq!(report.shared_keys, 2);
        assert!(report.clusters.iter().all(|cluster| {
            cluster
                .occurrences
                .iter()
                .any(|occurrence| occurrence.investigation_id == Uuid::from_u128(2))
        }));
        let missing = case_overlaps(&cases, Uuid::from_u128(99), &PivotOptions::default())
            .expect_err("missing");
        assert!(missing.contains("unknown investigation"));
    }

    #[test]
    fn absorbed_entities_do_not_create_phantom_overlaps() {
        let mut case_a = case_with(
            1,
            "A",
            Marking::Unmarked,
            vec![
                entity(
                    Uuid::from_u128(1),
                    10,
                    1,
                    EntityKind::Domain,
                    "canonical.example",
                    Marking::Unmarked,
                ),
                entity(
                    Uuid::from_u128(1),
                    11,
                    2,
                    EntityKind::Hostname,
                    "www.canonical.example",
                    Marking::Unmarked,
                ),
            ],
        );
        case_a.resolutions = vec![active_resolution(
            Uuid::from_u128(1),
            1,
            Uuid::from_u128(10),
            Uuid::from_u128(11),
        )];
        let case_b = case_with(
            2,
            "B",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(2),
                20,
                1,
                EntityKind::Hostname,
                "www.canonical.example",
                Marking::Unmarked,
            )],
        );
        let cases = [case_a, case_b];
        let report = cross_case_overlaps(&cases, &PivotOptions::default()).expect("overlaps");
        assert_eq!(
            report.shared_keys, 0,
            "absorbed hostname must not create a cross-case overlap"
        );
        let lookup = pivot_lookup(
            &cases,
            "www.canonical.example",
            Some(EntityKind::Hostname),
            None,
        )
        .expect("lookup");
        assert_eq!(lookup.case_count, 1);
        assert_eq!(lookup.occurrences.len(), 1);
        assert_eq!(lookup.occurrences[0].investigation_id, Uuid::from_u128(2));
    }

    #[test]
    fn marking_ceiling_zero_leakage() {
        let case_clear = case_with(
            1,
            "Clear Case",
            Marking::TlpClear,
            vec![entity(
                Uuid::from_u128(1),
                10,
                1,
                EntityKind::Domain,
                "shared-ioc.example",
                Marking::TlpClear,
            )],
        );
        let case_red = case_with(
            2,
            "Red Secret Case",
            Marking::TlpClear,
            vec![entity(
                Uuid::from_u128(2),
                20,
                1,
                EntityKind::Domain,
                "shared-ioc.example",
                Marking::TlpRed,
            )],
        );
        let cases = [case_clear, case_red];
        let options = PivotOptions {
            kind: None,
            min_cases: 2,
            limit: None,
            max_marking: Some(Marking::TlpGreen),
        };
        let overlaps = cross_case_overlaps(&cases, &options).expect("overlaps");
        assert_eq!(overlaps.shared_keys, 0);
        assert!(overlaps.clusters.is_empty());
        let lookup = pivot_lookup(
            &cases,
            "shared-ioc.example",
            Some(EntityKind::Domain),
            Some(Marking::TlpGreen),
        )
        .expect("lookup");
        assert_eq!(lookup.case_count, 1);
        assert_eq!(lookup.occurrences.len(), 1);
        assert_eq!(lookup.occurrences[0].investigation_name, "Clear Case");
        let serialized = serde_json::to_string(&lookup).expect("json");
        assert!(
            !serialized.contains("Red Secret Case"),
            "redacted case name leaked"
        );
        assert!(
            !serialized.contains(&Uuid::from_u128(2).to_string()),
            "redacted case id leaked"
        );
        assert!(
            !serialized.contains(&Uuid::from_u128(20).to_string()),
            "redacted entity id leaked"
        );
    }

    #[test]
    fn marking_ceiling_skips_above_ceiling_case() {
        let case_clear = case_with(
            1,
            "Clear",
            Marking::TlpClear,
            vec![entity(
                Uuid::from_u128(1),
                10,
                1,
                EntityKind::Domain,
                "x.example",
                Marking::Unmarked,
            )],
        );
        let case_red = case_with(
            2,
            "Whole Red Case",
            Marking::TlpRed,
            vec![entity(
                Uuid::from_u128(2),
                20,
                1,
                EntityKind::Domain,
                "x.example",
                Marking::Unmarked,
            )],
        );
        let cases = [case_clear, case_red];
        let lookup =
            pivot_lookup(&cases, "x.example", None, Some(Marking::TlpGreen)).expect("lookup");
        assert_eq!(lookup.case_count, 1);
        let json = serde_json::to_string(&lookup).expect("json");
        assert!(!json.contains("Whole Red Case"));
    }

    #[test]
    fn normalization_parity_across_cases() {
        let case_a = case_with(
            1,
            "A",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(1),
                10,
                1,
                EntityKind::Domain,
                "EXAMPLE.COM.",
                Marking::Unmarked,
            )],
        );
        let case_b = case_with(
            2,
            "B",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(2),
                20,
                1,
                EntityKind::Domain,
                "example.com",
                Marking::Unmarked,
            )],
        );
        let cases = [case_a, case_b];
        let report = cross_case_overlaps(&cases, &PivotOptions::default()).expect("overlaps");
        assert_eq!(report.shared_keys, 1);
        assert_eq!(report.clusters[0].normalized_value, "example.com");
        let lookup =
            pivot_lookup(&cases, "EXAMPLE.COM.", Some(EntityKind::Domain), None).expect("lookup");
        assert_eq!(lookup.case_count, 2);
        assert_eq!(lookup.occurrences.len(), 2);
    }

    #[test]
    fn pivot_lookup_rejects_empty_value() {
        let error = pivot_lookup(&[], "   ", None, None).expect_err("empty");
        assert!(error.contains("empty"));
    }

    #[test]
    fn occurrence_sort_is_case_insensitive_then_exact() {
        let case_a = case_with(
            2,
            "alpha",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(2),
                20,
                1,
                EntityKind::Domain,
                "same.example",
                Marking::Unmarked,
            )],
        );
        let case_b = case_with(
            1,
            "Alpha",
            Marking::Unmarked,
            vec![entity(
                Uuid::from_u128(1),
                10,
                1,
                EntityKind::Domain,
                "same.example",
                Marking::Unmarked,
            )],
        );
        let report =
            cross_case_overlaps(&[case_a, case_b], &PivotOptions::default()).expect("overlaps");
        let names: Vec<&str> = report.clusters[0]
            .occurrences
            .iter()
            .map(|occurrence| occurrence.investigation_name.as_str())
            .collect();
        assert_eq!(names, vec!["Alpha", "alpha"]);
    }
}
