//! Split-pane multi-studio workbench layout presets and case-focus signals.
//!
//! Pure view assembly: no SQLite, no network I/O. Callers load [`InvestigationData`].
//! This module applies optional bi-temporal [`snapshot_as_of`] and marking-ceiling
//! [`redact_investigation`] **before** counting so above-ceiling titles, values, and
//! identifiers never appear in `case_signals` or preset `reason` strings.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::agent::ProposalStatus;
use super::common::Timestamp;
use super::geo::point_from_fields;
use super::marking::Marking;
use super::redaction::redact_investigation;
use super::resolution::suggest_resolutions;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::watch::AlertStatus;
use super::workspace::InvestigationData;

/// Placeholder used when the investigation marking itself exceeds the caller ceiling.
pub const REDACTED_CASE_NAME: &str = "[redacted]";

/// Default primary-pane share for analytical split presets.
pub const DEFAULT_PRESET_SPLIT_RATIO: u8 = 55;

/// Query options for [`build_workbench_layouts`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkbenchLayoutsOptions {
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
}

/// Aggregate TLP-redacted counts used to recommend split layouts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchCaseSignals {
    pub entities: u64,
    pub links: u64,
    pub geo_entities: u64,
    pub timeline_events: u64,
    pub hypotheses: u64,
    pub pending_proposals: u64,
    pub watchlist_alerts: u64,
    pub resolution_candidates: u64,
}

/// One deterministic analytical split preset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchLayoutPreset {
    pub id: String,
    pub label: String,
    pub description: String,
    pub primary_view: String,
    pub secondary_view: String,
    pub default_split_ratio: u8,
    pub recommended: bool,
    pub reason: String,
}

/// Read-only workbench layout payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchLayoutsView {
    pub case_id: Uuid,
    pub case_name: String,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub presets: Vec<WorkbenchLayoutPreset>,
    pub case_signals: WorkbenchCaseSignals,
    pub passive_only: bool,
    pub zero_writeback: bool,
    pub tlp_enforced: bool,
}

/// Builds the read-only layouts view. Applies `as_of` then TLP redaction before counting.
pub fn build_workbench_layouts(
    data: &InvestigationData,
    options: &WorkbenchLayoutsOptions,
) -> WorkbenchLayoutsView {
    let original_marking = data.investigation.marking;
    let case_exceeds_ceiling = options
        .max_marking
        .is_some_and(|ceiling| original_marking.exceeds(ceiling));
    let visible = prepare_visible_data(data, options);
    let signals = collect_case_signals(&visible);
    let presets = build_presets(&signals);
    let case_name = if case_exceeds_ceiling {
        REDACTED_CASE_NAME.to_string()
    } else {
        visible.investigation.name.clone()
    };
    let effective_marking = visible.investigation.marking;
    WorkbenchLayoutsView {
        case_id: data.investigation.id,
        case_name,
        effective_marking,
        max_marking: options.max_marking,
        as_of: options.as_of,
        known_at: options.known_at,
        presets,
        case_signals: signals,
        passive_only: true,
        zero_writeback: true,
        tlp_enforced: true,
    }
}

fn prepare_visible_data(
    data: &InvestigationData,
    options: &WorkbenchLayoutsOptions,
) -> InvestigationData {
    let mut snapshot = match options.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, options.known_at)),
        None => data.clone(),
    };
    if let Some(ceiling) = temporal_record_ceiling(options) {
        retain_records_known_at(&mut snapshot, ceiling);
    }
    match options.max_marking {
        Some(marking) => redact_investigation(&snapshot, marking).0,
        None => snapshot,
    }
}

fn temporal_record_ceiling(options: &WorkbenchLayoutsOptions) -> Option<Timestamp> {
    options.known_at.or(options.as_of)
}

fn retain_records_known_at(data: &mut InvestigationData, ceiling: Timestamp) {
    data.entities.retain(|entity| entity.created_at <= ceiling);
    let kept: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    data.relationships.retain(|relationship| {
        kept.contains(&relationship.from_id) && kept.contains(&relationship.to_id)
    });
    data.events.retain(|event| event.created_at <= ceiling);
    data.hypotheses
        .retain(|hypothesis| hypothesis.created_at <= ceiling);
    data.alerts.retain(|alert| alert.created_at <= ceiling);
    data.proposals
        .retain(|proposal| proposal.created_at <= ceiling);
    data.findings
        .retain(|finding| finding.created_at <= ceiling);
}

fn collect_case_signals(data: &InvestigationData) -> WorkbenchCaseSignals {
    let visible_entities: HashSet<Uuid> = data.entities.iter().map(|entity| entity.id).collect();
    let geo_entities = data
        .entities
        .iter()
        .filter(|entity| point_from_fields(&entity.fields).is_some())
        .count() as u64;
    let pending_proposals = data
        .proposals
        .iter()
        .filter(|proposal| proposal.status == ProposalStatus::Pending)
        .count() as u64;
    let watchlist_alerts = data
        .alerts
        .iter()
        .filter(|alert| alert_is_open_and_visible(alert, &visible_entities))
        .count() as u64;
    WorkbenchCaseSignals {
        entities: data.entities.len() as u64,
        links: data.relationships.len() as u64,
        geo_entities,
        timeline_events: data.events.len() as u64,
        hypotheses: data.hypotheses.len() as u64,
        pending_proposals,
        watchlist_alerts,
        resolution_candidates: suggest_resolutions(data).len() as u64,
    }
}

fn alert_is_open_and_visible(
    alert: &super::watch::Alert,
    visible_entities: &HashSet<Uuid>,
) -> bool {
    if !matches!(alert.status, AlertStatus::Open | AlertStatus::Acknowledged) {
        return false;
    }
    if alert.matched_entity_ids.is_empty() {
        return true;
    }
    alert
        .matched_entity_ids
        .iter()
        .any(|entity_id| visible_entities.contains(entity_id))
}

fn build_presets(signals: &WorkbenchCaseSignals) -> Vec<WorkbenchLayoutPreset> {
    vec![
        preset(
            "graph-explorer",
            "Graph + Object Explorer",
            "Link analysis beside the selected object's properties, history, and evidence.",
            "graph",
            "ontology",
            signals.entities > 0,
            format!(
                "{} visible entities and {} visible links",
                signals.entities, signals.links
            ),
        ),
        preset(
            "graph-timeline",
            "Graph + Unified Timeline",
            "Graph canvas synchronized with the multi-track case timeline.",
            "graph",
            "timeline",
            signals.timeline_events > 0,
            format!("{} visible timeline events", signals.timeline_events),
        ),
        preset(
            "geo-pol",
            "Geo Map + Pattern of Life",
            "Mapped entities beside cadence, quiet-gap, and co-occurrence analysis.",
            "map",
            "intel",
            signals.geo_entities > 0,
            format!("{} visible geo-located entities", signals.geo_entities),
        ),
        preset(
            "oql-graph",
            "OQL Studio + Graph Canvas",
            "Typed ontology queries with live graph highlighting.",
            "oql",
            "graph",
            signals.entities > 0,
            format!("{} visible entities available to query", signals.entities),
        ),
        preset(
            "ach-evidence",
            "ACH Matrix + Evidence Ingestion",
            "Competing hypotheses beside structured evidence ingest.",
            "ach",
            "governance",
            signals.hypotheses > 0,
            format!("{} visible hypotheses", signals.hypotheses),
        ),
        preset(
            "triage-proposals",
            "Watchlist Alerts + AI Review Queue",
            "Open watchlist alerts beside the pending AI proposal queue.",
            "governance",
            "proposals",
            signals.watchlist_alerts > 0 || signals.pending_proposals > 0,
            format!(
                "{} open watchlist alerts and {} pending proposals",
                signals.watchlist_alerts, signals.pending_proposals
            ),
        ),
        preset(
            "resolution-merges",
            "Entity Resolution + Merge Ledger",
            "Duplicate candidates beside the reversible merge ledger.",
            "resolution",
            "governance",
            signals.resolution_candidates > 0,
            format!(
                "{} visible resolution candidates",
                signals.resolution_candidates
            ),
        ),
    ]
}

fn preset(
    id: &str,
    label: &str,
    description: &str,
    primary_view: &str,
    secondary_view: &str,
    recommended: bool,
    reason: String,
) -> WorkbenchLayoutPreset {
    WorkbenchLayoutPreset {
        id: id.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        primary_view: primary_view.to_string(),
        secondary_view: secondary_view.to_string(),
        default_split_ratio: DEFAULT_PRESET_SPLIT_RATIO,
        recommended,
        reason,
    }
}

/// Serializes a layouts payload to JSON for leak tests. Never panics.
pub fn layouts_json_for_leak_check(view: &WorkbenchLayoutsView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AgentAction, Confidence, Entity, EntityKind, Event, Fields, Hypothesis, HypothesisStatus,
        Investigation, InvestigationData, OBJECT_MARKING_FIELD, Proposal, Provenance, Relationship,
        WatchSeverity, now,
    };
    use chrono::{TimeZone, Utc};

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()
            .unwrap_or_else(now)
    }

    fn empty_case(marking: Marking) -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Gotham Workbench".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: stamp(2024, 1, 1),
            updated_at: stamp(2024, 1, 1),
        })
    }

    fn entity(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        marking: &str,
        created_at: Timestamp,
        lat_lon: Option<(&str, &str)>,
    ) -> Entity {
        let mut fields = Fields::new();
        if !marking.is_empty() {
            fields.push(OBJECT_MARKING_FIELD, marking);
        }
        if let Some((lat, lon)) = lat_lon {
            fields.push("lat", lat);
            fields.push("lon", lon);
        }
        Entity {
            id: Uuid::from_u128(100 + seq as u128),
            investigation_id: data.investigation.id,
            seq,
            kind: EntityKind::Domain,
            value: value.into(),
            label: value.into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at,
            updated_at: created_at,
        }
    }

    fn person(
        data: &InvestigationData,
        seq: i64,
        value: &str,
        marking: &str,
        created_at: Timestamp,
    ) -> Entity {
        let mut row = entity(data, seq, value, marking, created_at, None);
        row.kind = EntityKind::Person;
        row
    }

    #[test]
    fn presets_are_deterministically_ordered() {
        let data = empty_case(Marking::Unmarked);
        let view = build_workbench_layouts(&data, &WorkbenchLayoutsOptions::default());
        let ids: Vec<&str> = view
            .presets
            .iter()
            .map(|preset| preset.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "graph-explorer",
                "graph-timeline",
                "geo-pol",
                "oql-graph",
                "ach-evidence",
                "triage-proposals",
                "resolution-merges",
            ]
        );
        let again = build_workbench_layouts(&data, &WorkbenchLayoutsOptions::default());
        assert_eq!(view.presets, again.presets);
        assert!(view.passive_only && view.zero_writeback && view.tlp_enforced);
    }

    #[test]
    fn signals_and_reasons_ignore_above_ceiling_records() {
        let mut data = empty_case(Marking::Unmarked);
        data.entities.push(entity(
            &data,
            1,
            "clear.example",
            "tlp:clear",
            stamp(2024, 1, 2),
            Some(("40.7", "-74.0")),
        ));
        data.entities.push(entity(
            &data,
            2,
            "secret-red.example",
            "tlp:red",
            stamp(2024, 1, 2),
            Some(("51.5", "-0.1")),
        ));
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(201),
            investigation_id: data.investigation.id,
            seq: 1,
            title: "clear hypothesis".into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpClear,
            provenance: Provenance::Analyst,
            created_at: stamp(2024, 1, 2),
            updated_at: stamp(2024, 1, 2),
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(202),
            investigation_id: data.investigation.id,
            seq: 2,
            title: "classified-red-hypothesis".into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpRed,
            provenance: Provenance::Analyst,
            created_at: stamp(2024, 1, 2),
            updated_at: stamp(2024, 1, 2),
        });
        data.alerts.push(crate::model::Alert {
            id: Uuid::from_u128(301),
            investigation_id: data.investigation.id,
            rule_id: Uuid::from_u128(300),
            rule_name: "secret-watch".into(),
            severity: WatchSeverity::High,
            status: AlertStatus::Open,
            provenance: Provenance::Analytical,
            fingerprint: "fp-red".into(),
            title: "classified-red-alert".into(),
            summary: "hidden".into(),
            matched_entity_ids: vec![Uuid::from_u128(102)],
            created_at: stamp(2024, 1, 2),
            updated_at: stamp(2024, 1, 2),
            triaged_at: None,
            triage_note: None,
        });
        let view = build_workbench_layouts(
            &data,
            &WorkbenchLayoutsOptions {
                max_marking: Some(Marking::TlpGreen),
                ..WorkbenchLayoutsOptions::default()
            },
        );
        assert_eq!(view.case_signals.entities, 1);
        assert_eq!(view.case_signals.geo_entities, 1);
        assert_eq!(view.case_signals.hypotheses, 1);
        assert_eq!(view.case_signals.watchlist_alerts, 0);
        let encoded = layouts_json_for_leak_check(&view);
        assert!(!encoded.contains("secret-red.example"));
        assert!(!encoded.contains("classified-red-hypothesis"));
        assert!(!encoded.contains("classified-red-alert"));
        assert!(!encoded.contains("secret-watch"));
        for preset in &view.presets {
            assert!(!preset.reason.contains("secret"));
            assert!(!preset.reason.contains("classified"));
        }
    }

    #[test]
    fn as_of_filters_later_entities_before_counting() {
        let mut data = empty_case(Marking::Unmarked);
        data.entities.push(entity(
            &data,
            1,
            "early.example",
            "",
            stamp(2024, 1, 1),
            None,
        ));
        data.entities.push(entity(
            &data,
            2,
            "late.example",
            "",
            stamp(2024, 6, 1),
            None,
        ));
        data.events.push(Event {
            id: Uuid::from_u128(401),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: crate::model::TimelineKind::Observed,
            title: "late event".into(),
            description: String::new(),
            started_at: stamp(2024, 6, 1),
            ended_at: None,
            provenance: Provenance::Collected,
            source_id: None,
            page_id: None,
            fields: Fields::new(),
            entity_ids: vec![Uuid::from_u128(102)],
            created_at: stamp(2024, 6, 1),
        });
        let view = build_workbench_layouts(
            &data,
            &WorkbenchLayoutsOptions {
                as_of: Some(stamp(2024, 3, 1)),
                known_at: Some(stamp(2024, 3, 1)),
                ..WorkbenchLayoutsOptions::default()
            },
        );
        assert_eq!(view.case_signals.entities, 1);
        assert_eq!(view.case_signals.timeline_events, 0);
        let encoded = layouts_json_for_leak_check(&view);
        assert!(!encoded.contains("late.example"));
        assert!(!encoded.contains("late event"));
    }

    #[test]
    fn case_above_ceiling_redacts_name_and_zeros_signals() {
        let mut data = empty_case(Marking::TlpRed);
        data.investigation.name = "classified-red-case".into();
        data.entities.push(entity(
            &data,
            1,
            "secret-red.example",
            "tlp:red",
            stamp(2024, 1, 2),
            None,
        ));
        let view = build_workbench_layouts(
            &data,
            &WorkbenchLayoutsOptions {
                max_marking: Some(Marking::TlpGreen),
                ..WorkbenchLayoutsOptions::default()
            },
        );
        assert_eq!(view.case_name, REDACTED_CASE_NAME);
        assert_eq!(view.effective_marking, Marking::TlpGreen);
        assert_eq!(view.case_signals.entities, 0);
        let encoded = layouts_json_for_leak_check(&view);
        assert!(!encoded.contains("classified-red-case"));
        assert!(!encoded.contains("secret-red.example"));
    }

    #[test]
    fn resolution_candidates_and_pending_proposals_drive_recommendations() {
        let mut data = empty_case(Marking::Unmarked);
        data.entities
            .push(person(&data, 1, "Jane Doe", "", stamp(2024, 1, 2)));
        data.entities
            .push(person(&data, 2, "jane doe", "", stamp(2024, 1, 2)));
        data.proposals.push(Proposal {
            id: Uuid::from_u128(501),
            investigation_id: data.investigation.id,
            agent_run_id: Uuid::from_u128(500),
            seq: 1,
            action: AgentAction::AddNote {
                body: "review this".into(),
            },
            status: ProposalStatus::Pending,
            error: None,
            created_at: stamp(2024, 1, 2),
            decided_at: None,
            decided_by: None,
        });
        data.relationships.push(Relationship {
            id: Uuid::from_u128(601),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: Uuid::from_u128(101),
            to_id: Uuid::from_u128(102),
            kind: "related_to".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 1, 2),
            valid_from: None,
            valid_to: None,
        });
        let view = build_workbench_layouts(&data, &WorkbenchLayoutsOptions::default());
        assert!(view.case_signals.resolution_candidates >= 1);
        assert_eq!(view.case_signals.pending_proposals, 1);
        let resolution = view
            .presets
            .iter()
            .find(|preset| preset.id == "resolution-merges")
            .expect("resolution preset");
        assert!(resolution.recommended);
        let triage = view
            .presets
            .iter()
            .find(|preset| preset.id == "triage-proposals")
            .expect("triage preset");
        assert!(triage.recommended);
        assert!(triage.reason.contains('1'));
    }
}
