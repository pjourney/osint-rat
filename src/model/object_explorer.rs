//! Read-only Object Explorer 2.0 panel data for the Gotham Entity Inspector.
//!
//! Pure helpers over workspace snapshots: per-property assertion history with conflict
//! flags, entity-scoped Admiralty grades, and corroboration summaries. Cross-case pivot
//! counts are assembled in [`crate::query`] (needs the store). No SQLite schema or archive
//! format changes.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::{
    AdmiraltyRating, CorroborationClaim, CorroborationReport, CorroborationStatus,
    analyze_corroboration,
};
use super::assertion::{PropertyAssertion, PropertyConflict, detect_property_conflicts};
use super::common::Timestamp;
use super::event::Event;
use super::ontology::ObjectView;
use super::source::Source;
use super::workspace::{InvestigationData, Workspace};

/// One assertion row in the Object Explorer property timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyAssertionExplorerEntry {
    pub id: Uuid,
    pub key: String,
    pub value: String,
    /// Compact provenance badge (`COL` / `EXT` / `ANL` / `AI`).
    pub provenance: String,
    pub provenance_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    pub asserted_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_at: Option<Timestamp>,
    pub is_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<String>,
}

/// Assertions for one property key, with an explicit conflict flag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyAssertionGroup {
    pub key: String,
    pub has_conflict: bool,
    pub assertions: Vec<PropertyAssertionExplorerEntry>,
}

/// One source grade visible on the entity (Admiralty A1–F6 when present).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityAdmiraltySourceGrade {
    pub source_id: Uuid,
    pub reference: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
}

/// Entity-scoped Admiralty summary for the Object Explorer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityAdmiraltySummary {
    pub sources: Vec<EntityAdmiraltySourceGrade>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strongest: Option<String>,
}

/// Entity-filtered corroboration counters and claims.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityCorroborationSummary {
    pub corroborated: u64,
    pub single_origin_echo: u64,
    pub uncorroborated: u64,
    pub circular_warning_count: u64,
    pub claims: Vec<CorroborationClaim>,
}

/// Cross-case pivot match summary (read-only; TLP-isolated upstream).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectExplorerPivotSummary {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Distinct investigations containing this canonical value (including the current case).
    pub case_count: usize,
    /// Distinct investigations other than the current case.
    pub other_case_count: usize,
    /// Occurrence rows outside the current investigation.
    pub other_match_count: usize,
    pub has_cross_case_matches: bool,
}

/// Chronological event mentioning the entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectExplorerEvent {
    pub id: Uuid,
    pub reference: String,
    pub title: String,
    pub started_at: Timestamp,
    pub provenance: String,
}

/// Enriched Object Explorer panel: base [`ObjectView`] plus additive read-only fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectExplorerView {
    #[serde(flatten)]
    pub object: ObjectView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<Uuid>,
    #[serde(default)]
    pub property_assertions: Vec<PropertyAssertionGroup>,
    #[serde(default)]
    pub conflicts: Vec<PropertyConflict>,
    #[serde(default)]
    pub admiralty: EntityAdmiraltySummary,
    #[serde(default)]
    pub corroboration: EntityCorroborationSummary,
    #[serde(default)]
    pub pivot: ObjectExplorerPivotSummary,
    #[serde(default)]
    pub events: Vec<ObjectExplorerEvent>,
}

impl ObjectExplorerView {
    /// Empty enrichment around a page/object view with no entity focus.
    pub fn from_object(object: ObjectView) -> Self {
        Self {
            object,
            entity_id: None,
            property_assertions: Vec::new(),
            conflicts: Vec::new(),
            admiralty: EntityAdmiraltySummary::default(),
            corroboration: EntityCorroborationSummary::default(),
            pivot: ObjectExplorerPivotSummary::default(),
            events: Vec::new(),
        }
    }
}

/// Groups assertions by key with conflict flags. History (superseded) rows stay visible.
///
/// Ordering: key ASC; within a key, `asserted_at DESC`, then `id ASC`.
pub fn group_property_assertion_history(
    assertions: &[PropertyAssertion],
) -> Vec<PropertyAssertionGroup> {
    let entity_ids: Vec<Uuid> = assertions
        .iter()
        .map(|assertion| assertion.entity_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let conflict_keys: HashSet<String> = detect_property_conflicts(assertions, &entity_ids)
        .into_iter()
        .map(|conflict| conflict.key)
        .collect();
    let mut by_key: BTreeMap<String, Vec<&PropertyAssertion>> = BTreeMap::new();
    for assertion in assertions {
        by_key
            .entry(assertion.key.clone())
            .or_default()
            .push(assertion);
    }
    by_key
        .into_iter()
        .map(|(key, mut group)| {
            group.sort_by(|left, right| {
                right
                    .asserted_at
                    .cmp(&left.asserted_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            let has_conflict = conflict_keys.contains(&key);
            let assertions = group
                .into_iter()
                .map(|assertion| PropertyAssertionExplorerEntry {
                    id: assertion.id,
                    key: assertion.key.clone(),
                    value: assertion.value.clone(),
                    provenance: assertion.provenance.badge().to_string(),
                    provenance_key: assertion.provenance.as_str().to_string(),
                    source_id: assertion.source_id,
                    asserted_at: assertion.asserted_at,
                    observed_at: Some(assertion.asserted_at),
                    valid_from: assertion.valid_from,
                    valid_to: assertion.valid_to,
                    superseded_at: assertion.superseded_at,
                    is_active: assertion.is_active(),
                    admiralty: assertion.admiralty.map(|grade| grade.as_str().to_string()),
                })
                .collect();
            PropertyAssertionGroup {
                key,
                has_conflict,
                assertions,
            }
        })
        .collect()
}

/// Admiralty grades from entity-linked sources (and assertion-linked sources).
pub fn entity_admiralty_summary(
    data: &InvestigationData,
    entity_id: Uuid,
    assertions: &[PropertyAssertion],
) -> EntityAdmiraltySummary {
    let Some(entity) = data.entities.iter().find(|item| item.id == entity_id) else {
        return EntityAdmiraltySummary::default();
    };
    let mut source_ids: BTreeSet<Uuid> = entity.source_ids.iter().copied().collect();
    for assertion in assertions {
        if let Some(source_id) = assertion.source_id {
            source_ids.insert(source_id);
        }
    }
    let sources_by_id: BTreeMap<Uuid, &Source> = data
        .sources
        .iter()
        .map(|source| (source.id, source))
        .collect();
    let mut sources = Vec::new();
    let mut strongest: Option<AdmiraltyRating> = None;
    for source_id in source_ids {
        let Some(source) = sources_by_id.get(&source_id) else {
            continue;
        };
        if let Some(grade) = source.admiralty {
            strongest = match strongest {
                Some(current) if reliability_prefer(current, grade) => Some(current),
                _ => Some(grade),
            };
        }
        sources.push(EntityAdmiraltySourceGrade {
            source_id: source.id,
            reference: source.short_ref().to_string(),
            title: source.title.clone(),
            grade: source.admiralty.map(|grade| grade.as_str().to_string()),
        });
    }
    sources.sort_by(|left, right| left.reference.cmp(&right.reference));
    EntityAdmiraltySummary {
        sources,
        strongest: strongest.map(|grade| grade.as_str().to_string()),
    }
}

fn reliability_prefer(left: AdmiraltyRating, right: AdmiraltyRating) -> bool {
    left.strength() >= right.strength()
}

/// Filter a full-case corroboration report down to claims for one entity.
pub fn entity_corroboration_summary(
    report: &CorroborationReport,
    entity_id: Uuid,
) -> EntityCorroborationSummary {
    let claims: Vec<CorroborationClaim> = report
        .claims
        .iter()
        .filter(|claim| claim.entity_id == Some(entity_id))
        .cloned()
        .collect();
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
    EntityCorroborationSummary {
        corroborated,
        single_origin_echo,
        uncorroborated,
        circular_warning_count,
        claims,
    }
}

/// Events that mention `entity_id`, chronological by `started_at` then `seq`.
pub fn entity_explorer_events(
    data: &InvestigationData,
    entity_id: Uuid,
) -> Vec<ObjectExplorerEvent> {
    let mut events: Vec<&Event> = data
        .events
        .iter()
        .filter(|event| event.entity_ids.contains(&entity_id))
        .collect();
    events.sort_by(|left, right| {
        left.started_at
            .cmp(&right.started_at)
            .then_with(|| left.seq.cmp(&right.seq))
    });
    events
        .into_iter()
        .map(|event| ObjectExplorerEvent {
            id: event.id,
            reference: event.short_ref().to_string(),
            title: event.title.clone(),
            started_at: event.started_at,
            provenance: event.provenance.as_str().to_string(),
        })
        .collect()
}

/// Build the additive Object Explorer panel for an entity in a loaded workspace.
pub fn build_object_explorer_for_entity(
    workspace: &Workspace,
    entity_id: Uuid,
    assertions: &[PropertyAssertion],
    pivot: ObjectExplorerPivotSummary,
) -> ObjectExplorerView {
    let Some(entity) = workspace.entity(entity_id) else {
        return ObjectExplorerView::from_object(ObjectView {
            object_type: String::new(),
            object_label: String::new(),
            title: String::new(),
            short_ref: String::new(),
            groups: Vec::new(),
            links: Vec::new(),
            sources: Vec::new(),
            findings: Vec::new(),
            constituents: Vec::new(),
            resolution_ref: None,
        });
    };
    let object = ObjectView::for_entity(workspace, entity);
    let conflicts = detect_property_conflicts(assertions, &[entity_id]);
    let corroboration_full = analyze_corroboration(&workspace.data);
    ObjectExplorerView {
        object,
        entity_id: Some(entity_id),
        property_assertions: group_property_assertion_history(assertions),
        conflicts,
        admiralty: entity_admiralty_summary(&workspace.data, entity_id, assertions),
        corroboration: entity_corroboration_summary(&corroboration_full, entity_id),
        pivot,
        events: entity_explorer_events(&workspace.data, entity_id),
    }
}

/// Summarize pivot lookup hits relative to the current investigation.
pub fn summarize_pivot_for_case(
    value: &str,
    kind: Option<&str>,
    current_investigation_id: Uuid,
    case_count: usize,
    occurrences: &[(Uuid, Uuid)],
) -> ObjectExplorerPivotSummary {
    let mut other_cases: BTreeSet<Uuid> = BTreeSet::new();
    let mut other_match_count = 0_usize;
    for (investigation_id, _) in occurrences {
        if *investigation_id == current_investigation_id {
            continue;
        }
        other_cases.insert(*investigation_id);
        other_match_count += 1;
    }
    let other_case_count = other_cases.len();
    ObjectExplorerPivotSummary {
        value: value.to_string(),
        kind: kind.map(str::to_string),
        case_count,
        other_case_count,
        other_match_count,
        has_cross_case_matches: other_case_count > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, Provenance, Source, SourceKind,
        Timestamp, now,
    };

    fn sample_investigation() -> Investigation {
        Investigation {
            id: Uuid::from_u128(1),
            name: "Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::TlpClear,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn assertion(
        id: u128,
        entity_id: Uuid,
        key: &str,
        value: &str,
        provenance: Provenance,
        superseded: bool,
        asserted_at: Timestamp,
    ) -> PropertyAssertion {
        PropertyAssertion {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: "test".into(),
            asserted_at,
            superseded_at: if superseded { Some(now()) } else { None },
            superseded_by: None,
            valid_from: Some(asserted_at),
            valid_to: None,
            admiralty: None,
        }
    }

    #[test]
    fn groups_history_and_flags_conflicts_without_panic() {
        let entity_id = Uuid::from_u128(10);
        let t1 = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 1, 0, 0, 0)
            .single()
            .expect("t1");
        let t2 = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 2, 1, 0, 0, 0)
            .single()
            .expect("t2");
        let t3 = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 3, 1, 0, 0, 0)
            .single()
            .expect("t3");
        let assertions = vec![
            assertion(
                1,
                entity_id,
                "registrar",
                "OldCo",
                Provenance::Collected,
                true,
                t1,
            ),
            assertion(
                2,
                entity_id,
                "registrar",
                "NewCo",
                Provenance::External,
                false,
                t2,
            ),
            assertion(
                3,
                entity_id,
                "registrar",
                "AltCo",
                Provenance::Analyst,
                false,
                t3,
            ),
            assertion(
                4,
                entity_id,
                "country",
                "US",
                Provenance::Collected,
                false,
                t1,
            ),
        ];
        let groups = group_property_assertion_history(&assertions);
        assert_eq!(groups.len(), 2);
        let registrar = groups
            .iter()
            .find(|group| group.key == "registrar")
            .expect("registrar");
        assert!(registrar.has_conflict);
        assert_eq!(registrar.assertions.len(), 3);
        assert_eq!(registrar.assertions[0].provenance, "ANL");
        assert_eq!(registrar.assertions[1].provenance, "EXT");
        assert_eq!(registrar.assertions[2].provenance, "COL");
        assert!(!registrar.assertions[2].is_active);
        assert_eq!(registrar.assertions[0].valid_from, Some(t3));
        let country = groups
            .iter()
            .find(|group| group.key == "country")
            .expect("country");
        assert!(!country.has_conflict);
        assert_eq!(country.assertions[0].provenance, "COL");
    }

    #[test]
    fn admiralty_summary_preserves_grades() {
        let entity_id = Uuid::from_u128(10);
        let source_id = Uuid::from_u128(20);
        let mut data = InvestigationData::empty(sample_investigation());
        data.sources.push(Source {
            id: source_id,
            investigation_id: data.investigation.id,
            seq: 1,
            kind: SourceKind::Http,
            title: "Wire".into(),
            url: None,
            retrieved_at: now(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("http".into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: Some(AdmiraltyRating::parse("B2").expect("B2")),
        });
        data.entities.push(Entity {
            id: entity_id,
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "example.com".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: vec![source_id],
            created_at: now(),
            updated_at: now(),
        });
        let summary = entity_admiralty_summary(&data, entity_id, &[]);
        assert_eq!(summary.strongest.as_deref(), Some("B2"));
        assert_eq!(summary.sources.len(), 1);
        assert_eq!(summary.sources[0].grade.as_deref(), Some("B2"));
    }

    #[test]
    fn pivot_summary_counts_other_cases_only() {
        let current = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let summary = summarize_pivot_for_case(
            "example.com",
            Some("domain"),
            current,
            2,
            &[(current, Uuid::from_u128(10)), (other, Uuid::from_u128(11))],
        );
        assert_eq!(summary.case_count, 2);
        assert_eq!(summary.other_case_count, 1);
        assert_eq!(summary.other_match_count, 1);
        assert!(summary.has_cross_case_matches);
    }
}
