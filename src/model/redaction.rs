//! Marking-ceiling redaction for investigation release.
//!
//! Pure domain logic: walks [`InvestigationData`], never touches SQLite, and returns a
//! zero-leakage snapshot plus a counts-only [`RedactionManifest`].

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Fields, Timestamp, now};
use super::marking::{Marking, OBJECT_MARKING_FIELD};
use super::workspace::InvestigationData;

/// Counts of records removed by a marking-ceiling redaction. Never includes values or IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionCounts {
    pub entities: u64,
    pub relationships: u64,
    pub sources: u64,
    pub snapshots: u64,
    pub findings: u64,
    pub notes: u64,
    pub events: u64,
    pub property_assertions: u64,
    pub resolution_rejections: u64,
    pub audit_entries: u64,
    /// Absent on older redaction manifests (`#[serde(default)]`).
    #[serde(default)]
    pub hypotheses: u64,
    /// Absent on older redaction manifests (`#[serde(default)]`).
    #[serde(default)]
    pub hypothesis_evidence: u64,
}

impl RedactionCounts {
    pub fn total(&self) -> u64 {
        self.entities
            + self.relationships
            + self.sources
            + self.snapshots
            + self.findings
            + self.notes
            + self.events
            + self.property_assertions
            + self.resolution_rejections
            + self.audit_entries
            + self.hypotheses
            + self.hypothesis_evidence
    }
}

/// Manifest describing a marking-ceiling release. Counts only — never leaked values or IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionManifest {
    pub max_marking: Marking,
    pub redacted_at: Timestamp,
    pub total_redacted: u64,
    pub counts: RedactionCounts,
}

/// Object-level marking from a property bag (`fields.marking`), or unmarked when absent.
pub fn marking_from_fields(fields: &Fields) -> Marking {
    fields
        .get(OBJECT_MARKING_FIELD)
        .and_then(|value| Marking::parse(value).ok())
        .unwrap_or(Marking::Unmarked)
}

/// Effective release marking: investigation marking restricted with the object marking.
///
/// `Unmarked` objects inherit the investigation marking via [`Marking::restrict`] (matching
/// STIX export and collaboration semantics).
pub fn effective_marking(case: Marking, object: Marking) -> Marking {
    case.restrict(object)
}

/// Returns a redacted clone of `data` that contains nothing above `max_marking`.
///
/// Invariants:
/// - No record whose effective marking exceeds `max_marking` survives.
/// - Relationships that touch a stripped entity are removed.
/// - Foreign keys on survivors that pointed at stripped records are cleared.
/// - Surviving audit rows are resealed so `verify_audit_chain` accepts them.
/// - `investigation.marking` is clamped to at most `max_marking`.
pub fn redact_investigation(
    data: &InvestigationData,
    max_marking: Marking,
) -> (InvestigationData, RedactionManifest) {
    let case = data.investigation.marking;
    let mut counts = RedactionCounts::default();
    let mut out = data.clone();

    let stripped_entities: HashSet<Uuid> = data
        .entities
        .iter()
        .filter(|entity| effective_marking(case, entity.marking()).exceeds(max_marking))
        .map(|entity| entity.id)
        .collect();

    let stripped_sources: HashSet<Uuid> = data
        .sources
        .iter()
        .filter(|source| {
            effective_marking(case, marking_from_fields(&source.fields)).exceeds(max_marking)
        })
        .map(|source| source.id)
        .collect();

    let stripped_findings: HashSet<Uuid> = data
        .findings
        .iter()
        .filter(|finding| {
            finding_effective_marking(case, finding, data).exceeds(max_marking)
                || finding
                    .source_ids
                    .iter()
                    .any(|id| stripped_sources.contains(id))
        })
        .map(|finding| finding.id)
        .collect();

    let stripped_notes: HashSet<Uuid> = data
        .notes
        .iter()
        .filter(|note| effective_marking(case, note.marking).exceeds(max_marking))
        .map(|note| note.id)
        .collect();

    let stripped_events: HashSet<Uuid> = data
        .events
        .iter()
        .filter(|event| {
            effective_marking(case, marking_from_fields(&event.fields)).exceeds(max_marking)
                || event
                    .entity_ids
                    .iter()
                    .any(|id| stripped_entities.contains(id))
                || event
                    .source_id
                    .is_some_and(|id| stripped_sources.contains(&id))
        })
        .map(|event| event.id)
        .collect();

    let stripped_hypotheses: HashSet<Uuid> = data
        .hypotheses
        .iter()
        .filter(|hypothesis| effective_marking(case, hypothesis.marking).exceeds(max_marking))
        .map(|hypothesis| hypothesis.id)
        .collect();

    let before_entities = out.entities.len();
    out.entities
        .retain(|entity| !stripped_entities.contains(&entity.id));
    counts.entities = (before_entities - out.entities.len()) as u64;

    let before_sources = out.sources.len();
    let mut snapshots = 0u64;
    out.sources.retain(|source| {
        if stripped_sources.contains(&source.id) {
            if source.snapshot_path.is_some() {
                snapshots += 1;
            }
            false
        } else {
            true
        }
    });
    counts.sources = (before_sources - out.sources.len()) as u64;
    counts.snapshots = snapshots;

    let before_relationships = out.relationships.len();
    out.relationships.retain(|relationship| {
        let from_marking = data
            .entities
            .iter()
            .find(|entity| entity.id == relationship.from_id)
            .map(|entity| entity.marking())
            .unwrap_or(Marking::Unmarked);
        let to_marking = data
            .entities
            .iter()
            .find(|entity| entity.id == relationship.to_id)
            .map(|entity| entity.marking())
            .unwrap_or(Marking::Unmarked);
        let edge = effective_marking(case, from_marking).restrict(to_marking);
        if edge.exceeds(max_marking) {
            return false;
        }
        !stripped_entities.contains(&relationship.from_id)
            && !stripped_entities.contains(&relationship.to_id)
    });
    counts.relationships = (before_relationships - out.relationships.len()) as u64;

    let before_findings = out.findings.len();
    out.findings
        .retain(|finding| !stripped_findings.contains(&finding.id));
    counts.findings = (before_findings - out.findings.len()) as u64;

    let before_notes = out.notes.len();
    out.notes.retain(|note| !stripped_notes.contains(&note.id));
    counts.notes = (before_notes - out.notes.len()) as u64;

    let before_events = out.events.len();
    out.events
        .retain(|event| !stripped_events.contains(&event.id));
    counts.events = (before_events - out.events.len()) as u64;

    let before_assertions = out.property_assertions.len();
    out.property_assertions.retain(|assertion| {
        if stripped_entities.contains(&assertion.entity_id) {
            return false;
        }
        let object = if assertion.key == OBJECT_MARKING_FIELD {
            Marking::parse(&assertion.value).unwrap_or(Marking::Unmarked)
        } else {
            Marking::Unmarked
        };
        !effective_marking(case, object).exceeds(max_marking)
    });
    counts.property_assertions = (before_assertions - out.property_assertions.len()) as u64;

    let before_rejections = out.resolution_rejections.len();
    out.resolution_rejections.retain(|rejection| {
        !stripped_entities.contains(&rejection.entity_a)
            && !stripped_entities.contains(&rejection.entity_b)
    });
    counts.resolution_rejections = (before_rejections - out.resolution_rejections.len()) as u64;

    let before_hypotheses = out.hypotheses.len();
    out.hypotheses
        .retain(|hypothesis| !stripped_hypotheses.contains(&hypothesis.id));
    counts.hypotheses = (before_hypotheses - out.hypotheses.len()) as u64;

    let before_hypothesis_evidence = out.hypothesis_evidence.len();
    out.hypothesis_evidence.retain(|link| {
        if stripped_hypotheses.contains(&link.hypothesis_id) {
            return false;
        }
        match link.evidence_kind {
            crate::model::EvidenceKind::Source => !stripped_sources.contains(&link.evidence_id),
            crate::model::EvidenceKind::Finding => !stripped_findings.contains(&link.evidence_id),
            crate::model::EvidenceKind::Entity => !stripped_entities.contains(&link.evidence_id),
            crate::model::EvidenceKind::Event => !stripped_events.contains(&link.evidence_id),
            crate::model::EvidenceKind::Note => !stripped_notes.contains(&link.evidence_id),
        }
    });
    counts.hypothesis_evidence =
        (before_hypothesis_evidence - out.hypothesis_evidence.len()) as u64;

    let stripped_audit_targets: HashSet<Uuid> = stripped_entities
        .iter()
        .chain(stripped_sources.iter())
        .chain(stripped_findings.iter())
        .chain(stripped_notes.iter())
        .chain(stripped_events.iter())
        .chain(stripped_hypotheses.iter())
        .copied()
        .collect();
    let before_audit = out.audit.len();
    out.audit.retain(|entry| {
        !entry
            .target_ids
            .iter()
            .any(|id| stripped_audit_targets.contains(id))
    });
    counts.audit_entries = (before_audit - out.audit.len()) as u64;

    scrub_foreign_keys(
        &mut out,
        &stripped_entities,
        &stripped_sources,
        &stripped_audit_targets,
    );
    scrub_resolutions(&mut out, &stripped_entities);
    scrub_page_entities(&mut out, &stripped_entities);
    scrub_artifacts(&mut out, &stripped_sources);
    scrub_timeline(&mut out, &stripped_entities, &stripped_sources);
    reseal_audit_entries(&mut out.audit);

    if out.investigation.marking.exceeds(max_marking) {
        out.investigation.marking = max_marking;
    }

    let total_redacted = counts.total();
    let manifest = RedactionManifest {
        max_marking,
        redacted_at: now(),
        total_redacted,
        counts,
    };
    (out, manifest)
}

fn finding_effective_marking(
    case: Marking,
    finding: &super::finding::Finding,
    data: &InvestigationData,
) -> Marking {
    let mut marking = effective_marking(case, finding.marking);
    for source_id in &finding.source_ids {
        if let Some(source) = data.sources.iter().find(|source| source.id == *source_id) {
            marking = marking.restrict(marking_from_fields(&source.fields));
        }
        for entity in data
            .entities
            .iter()
            .filter(|entity| entity.source_ids.contains(source_id))
        {
            marking = marking.restrict(entity.marking());
        }
    }
    marking
}

fn reseal_audit_entries(entries: &mut [super::audit::AuditEntry]) {
    let mut prev = String::new();
    for entry in entries.iter_mut() {
        entry.seal_with_prev(&prev);
        prev = entry.hash.clone();
    }
}

fn scrub_foreign_keys(
    data: &mut InvestigationData,
    stripped_entities: &HashSet<Uuid>,
    stripped_sources: &HashSet<Uuid>,
    stripped_audit_targets: &HashSet<Uuid>,
) {
    for entity in &mut data.entities {
        entity
            .source_ids
            .retain(|id| !stripped_sources.contains(id));
    }
    for relationship in &mut data.relationships {
        relationship
            .source_ids
            .retain(|id| !stripped_sources.contains(id));
    }
    for finding in &mut data.findings {
        finding
            .source_ids
            .retain(|id| !stripped_sources.contains(id));
    }
    for event in &mut data.events {
        event
            .entity_ids
            .retain(|id| !stripped_entities.contains(id));
        if event
            .source_id
            .is_some_and(|id| stripped_sources.contains(&id))
        {
            event.source_id = None;
        }
    }
    let kept_assertion_ids: HashSet<Uuid> = data
        .property_assertions
        .iter()
        .map(|assertion| assertion.id)
        .collect();
    for assertion in &mut data.property_assertions {
        if assertion
            .source_id
            .is_some_and(|id| stripped_sources.contains(&id))
        {
            assertion.source_id = None;
        }
        if assertion
            .superseded_by
            .is_some_and(|id| !kept_assertion_ids.contains(&id))
        {
            assertion.superseded_by = None;
        }
    }
    for entry in &mut data.audit {
        entry
            .target_ids
            .retain(|id| !stripped_audit_targets.contains(id));
    }
}

fn scrub_resolutions(data: &mut InvestigationData, stripped_entities: &HashSet<Uuid>) {
    data.resolutions
        .retain(|resolution| !stripped_entities.contains(&resolution.canonical_id));
    for resolution in &mut data.resolutions {
        resolution
            .constituent_ids
            .retain(|id| !stripped_entities.contains(id));
        resolution
            .source_writes
            .retain(|id| data.sources.iter().any(|source| source.id == *id));
    }
}

fn scrub_page_entities(data: &mut InvestigationData, stripped_entities: &HashSet<Uuid>) {
    // Pages scoped to a stripped entity carry titles/notes about that entity — drop them.
    let stripped_pages: HashSet<Uuid> = data
        .pages
        .iter()
        .filter(|page| {
            page.entity_id
                .is_some_and(|id| stripped_entities.contains(&id))
        })
        .map(|page| page.id)
        .collect();
    data.pages.retain(|page| !stripped_pages.contains(&page.id));
    data.page_entities.retain(|link| {
        !stripped_entities.contains(&link.entity_id) && !stripped_pages.contains(&link.page_id)
    });
    scrub_page_refs(data, &stripped_pages);
}

fn scrub_page_refs(data: &mut InvestigationData, stripped_pages: &HashSet<Uuid>) {
    if stripped_pages.is_empty() {
        return;
    }
    for source in &mut data.sources {
        if source
            .page_id
            .is_some_and(|id| stripped_pages.contains(&id))
        {
            source.page_id = None;
        }
    }
    for finding in &mut data.findings {
        if finding
            .page_id
            .is_some_and(|id| stripped_pages.contains(&id))
        {
            finding.page_id = None;
        }
    }
    for note in &mut data.notes {
        if note.page_id.is_some_and(|id| stripped_pages.contains(&id)) {
            note.page_id = None;
        }
    }
    for event in &mut data.events {
        if event.page_id.is_some_and(|id| stripped_pages.contains(&id)) {
            event.page_id = None;
        }
    }
    for artifact in &mut data.artifacts {
        if artifact
            .page_id
            .is_some_and(|id| stripped_pages.contains(&id))
        {
            artifact.page_id = None;
        }
    }
    for event in &mut data.timeline {
        if event.page_id.is_some_and(|id| stripped_pages.contains(&id)) {
            event.page_id = None;
        }
    }
    for job in &mut data.jobs {
        if job.page_id.is_some_and(|id| stripped_pages.contains(&id)) {
            job.page_id = None;
        }
    }
    for run in &mut data.agent_runs {
        if run.page_id.is_some_and(|id| stripped_pages.contains(&id)) {
            run.page_id = None;
        }
    }
}

fn scrub_artifacts(data: &mut InvestigationData, stripped_sources: &HashSet<Uuid>) {
    // Artifacts belonging to stripped sources still point at on-disk files that
    // `copy_referenced_files` would otherwise ship — drop the whole record.
    let stripped_artifacts: HashSet<Uuid> = data
        .artifacts
        .iter()
        .filter(|artifact| {
            artifact
                .source_id
                .is_some_and(|id| stripped_sources.contains(&id))
        })
        .map(|artifact| artifact.id)
        .collect();
    data.artifacts
        .retain(|artifact| !stripped_artifacts.contains(&artifact.id));
    for run in &mut data.agent_runs {
        if run
            .context_artifact_id
            .is_some_and(|id| stripped_artifacts.contains(&id))
        {
            run.context_artifact_id = None;
        }
    }
}

fn scrub_timeline(
    data: &mut InvestigationData,
    stripped_entities: &HashSet<Uuid>,
    stripped_sources: &HashSet<Uuid>,
) {
    // Timeline titles/descriptions often name the stripped object — drop the row.
    data.timeline.retain(|event| {
        !event
            .entity_id
            .is_some_and(|id| stripped_entities.contains(&id))
            && !event
                .source_id
                .is_some_and(|id| stripped_sources.contains(&id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Artifact, ArtifactKind, AuditEntry, AuditKind, Confidence, Entity, EntityKind, Event,
        Finding, Identity, Investigation, Note, Page, PageEntityLink, PageKind, PropertyAssertion,
        Provenance, Relationship, ResolutionRejection, Source, SourceKind, TimelineEvent,
        TimelineKind, verify_audit_chain,
    };

    const CANARY_AMBER: &str = "CANARY_AMBER_99";
    const CANARY_RED: &str = "CANARY_RED_99";

    fn case_marking(marking: Marking) -> Investigation {
        let timestamp = now();
        Investigation {
            id: Uuid::from_u128(1),
            name: "Ceiling fixture".into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn entity(id: u128, value: &str, marking: Marking) -> Entity {
        let timestamp = now();
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Entity {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: EntityKind::Domain,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn source(id: u128, url: &str, content: &str, marking: Marking) -> Source {
        let timestamp = now();
        let mut fields = Fields::new();
        if marking != Marking::Unmarked {
            fields.set(OBJECT_MARKING_FIELD, marking.as_str());
        }
        Source {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq: id as i64,
            kind: SourceKind::Manual,
            title: format!("source-{id}"),
            url: Some(url.into()),
            retrieved_at: timestamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: Some(format!("snapshots/{id}.bin")),
            content: content.into(),
            fields,
            notes: String::new(),
            provenance: Provenance::External,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    fn canary_fixture() -> InvestigationData {
        let timestamp = now();
        let investigation = case_marking(Marking::TlpClear);
        let mut data = InvestigationData::empty(investigation);
        let clear = entity(10, "clear.example", Marking::TlpClear);
        let green = entity(11, "green.example", Marking::TlpGreen);
        let amber = entity(12, CANARY_AMBER, Marking::TlpAmber);
        let red = entity(13, CANARY_RED, Marking::TlpRed);
        let source_clear = source(
            20,
            "https://clear.example/",
            "clear body",
            Marking::TlpClear,
        );
        let source_green = source(
            21,
            "https://green.example/",
            "green body",
            Marking::TlpGreen,
        );
        let source_amber = source(
            22,
            &format!("https://amber.example/{CANARY_AMBER}"),
            &format!("body {CANARY_AMBER}"),
            Marking::TlpAmber,
        );
        let source_red = source(
            23,
            &format!("https://red.example/{CANARY_RED}"),
            &format!("body {CANARY_RED}"),
            Marking::TlpRed,
        );
        data.entities = vec![clear.clone(), green.clone(), amber.clone(), red.clone()];
        data.sources = vec![
            source_clear.clone(),
            source_green.clone(),
            source_amber.clone(),
            source_red.clone(),
        ];
        data.relationships = vec![
            Relationship {
                id: Uuid::from_u128(30),
                investigation_id: data.investigation.id,
                seq: 1,
                from_id: clear.id,
                to_id: green.id,
                kind: "resolves_to".into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::High,
                notes: String::new(),
                source_ids: vec![source_clear.id],
                created_at: timestamp,
                valid_from: None,
                valid_to: None,
            },
            Relationship {
                id: Uuid::from_u128(31),
                investigation_id: data.investigation.id,
                seq: 2,
                from_id: green.id,
                to_id: amber.id,
                kind: "mentions".into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::Medium,
                notes: String::new(),
                source_ids: vec![source_amber.id],
                created_at: timestamp,
                valid_from: None,
                valid_to: None,
            },
            Relationship {
                id: Uuid::from_u128(32),
                investigation_id: data.investigation.id,
                seq: 3,
                from_id: amber.id,
                to_id: red.id,
                kind: "alias_of".into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::Low,
                notes: String::new(),
                source_ids: vec![source_red.id],
                created_at: timestamp,
                valid_from: None,
                valid_to: None,
            },
        ];
        data.findings = vec![
            Finding {
                id: Uuid::from_u128(40),
                investigation_id: data.investigation.id,
                seq: 1,
                page_id: None,
                title: "clear finding".into(),
                details: "ok".into(),
                confidence: Confidence::High,
                provenance: Provenance::Analyst,
                source_ids: vec![source_clear.id],
                marking: Marking::TlpClear,
                admiralty: None,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Finding {
                id: Uuid::from_u128(41),
                investigation_id: data.investigation.id,
                seq: 2,
                page_id: None,
                title: "green finding".into(),
                details: "ok".into(),
                confidence: Confidence::High,
                provenance: Provenance::Analyst,
                source_ids: vec![source_green.id],
                marking: Marking::TlpGreen,
                admiralty: None,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Finding {
                id: Uuid::from_u128(42),
                investigation_id: data.investigation.id,
                seq: 3,
                page_id: None,
                title: format!("amber finding {CANARY_AMBER}"),
                details: CANARY_AMBER.into(),
                confidence: Confidence::Medium,
                provenance: Provenance::Analyst,
                source_ids: vec![source_amber.id],
                marking: Marking::TlpAmber,
                admiralty: None,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Finding {
                id: Uuid::from_u128(43),
                investigation_id: data.investigation.id,
                seq: 4,
                page_id: None,
                title: format!("red finding {CANARY_RED}"),
                details: CANARY_RED.into(),
                confidence: Confidence::High,
                provenance: Provenance::Analyst,
                source_ids: vec![source_red.id],
                marking: Marking::TlpRed,
                admiralty: None,
                created_at: timestamp,
                updated_at: timestamp,
            },
        ];
        data.notes = vec![
            Note {
                id: Uuid::from_u128(50),
                investigation_id: data.investigation.id,
                seq: 1,
                page_id: None,
                body: "clear note".into(),
                provenance: Provenance::Analyst,
                marking: Marking::TlpClear,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Note {
                id: Uuid::from_u128(51),
                investigation_id: data.investigation.id,
                seq: 2,
                page_id: None,
                body: "green note".into(),
                provenance: Provenance::Analyst,
                marking: Marking::TlpGreen,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Note {
                id: Uuid::from_u128(52),
                investigation_id: data.investigation.id,
                seq: 3,
                page_id: None,
                body: format!("amber note {CANARY_AMBER}"),
                provenance: Provenance::Analyst,
                marking: Marking::TlpAmber,
                created_at: timestamp,
                updated_at: timestamp,
            },
            Note {
                id: Uuid::from_u128(53),
                investigation_id: data.investigation.id,
                seq: 4,
                page_id: None,
                body: format!("red note {CANARY_RED}"),
                provenance: Provenance::Analyst,
                marking: Marking::TlpRed,
                created_at: timestamp,
                updated_at: timestamp,
            },
        ];
        let mut event_amber_fields = Fields::new();
        event_amber_fields.set(OBJECT_MARKING_FIELD, Marking::TlpAmber.as_str());
        let mut event_red_fields = Fields::new();
        event_red_fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.events = vec![
            Event {
                id: Uuid::from_u128(60),
                investigation_id: data.investigation.id,
                seq: 1,
                kind: TimelineKind::Observed,
                title: "clear event".into(),
                description: String::new(),
                started_at: timestamp,
                ended_at: None,
                provenance: Provenance::Analyst,
                source_id: Some(source_clear.id),
                page_id: None,
                fields: Fields::new(),
                entity_ids: vec![clear.id],
                created_at: timestamp,
            },
            Event {
                id: Uuid::from_u128(61),
                investigation_id: data.investigation.id,
                seq: 2,
                kind: TimelineKind::Observed,
                title: "green event".into(),
                description: String::new(),
                started_at: timestamp,
                ended_at: None,
                provenance: Provenance::Analyst,
                source_id: Some(source_green.id),
                page_id: None,
                fields: {
                    let mut fields = Fields::new();
                    fields.set(OBJECT_MARKING_FIELD, Marking::TlpGreen.as_str());
                    fields
                },
                entity_ids: vec![green.id],
                created_at: timestamp,
            },
            Event {
                id: Uuid::from_u128(62),
                investigation_id: data.investigation.id,
                seq: 3,
                kind: TimelineKind::Observed,
                title: format!("amber event {CANARY_AMBER}"),
                description: CANARY_AMBER.into(),
                started_at: timestamp,
                ended_at: None,
                provenance: Provenance::Analyst,
                source_id: Some(source_amber.id),
                page_id: None,
                fields: event_amber_fields,
                entity_ids: vec![amber.id],
                created_at: timestamp,
            },
            Event {
                id: Uuid::from_u128(63),
                investigation_id: data.investigation.id,
                seq: 4,
                kind: TimelineKind::Observed,
                title: format!("red event {CANARY_RED}"),
                description: CANARY_RED.into(),
                started_at: timestamp,
                ended_at: None,
                provenance: Provenance::Analyst,
                source_id: Some(source_red.id),
                page_id: None,
                fields: event_red_fields,
                entity_ids: vec![red.id],
                created_at: timestamp,
            },
        ];
        data.property_assertions = vec![
            PropertyAssertion {
                id: Uuid::from_u128(70),
                investigation_id: data.investigation.id,
                entity_id: clear.id,
                key: "registrar".into(),
                value: "clear-reg".into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::High,
                source_id: Some(source_clear.id),
                asserted_by: "analyst".into(),
                asserted_at: timestamp,
                superseded_at: None,
                superseded_by: None,
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
            PropertyAssertion {
                id: Uuid::from_u128(71),
                investigation_id: data.investigation.id,
                entity_id: amber.id,
                key: "secret".into(),
                value: CANARY_AMBER.into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::High,
                source_id: Some(source_amber.id),
                asserted_by: "analyst".into(),
                asserted_at: timestamp,
                superseded_at: None,
                superseded_by: None,
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
            PropertyAssertion {
                id: Uuid::from_u128(72),
                investigation_id: data.investigation.id,
                entity_id: red.id,
                key: "secret".into(),
                value: CANARY_RED.into(),
                provenance: Provenance::Analyst,
                confidence: Confidence::High,
                source_id: Some(source_red.id),
                asserted_by: "analyst".into(),
                asserted_at: timestamp,
                superseded_at: None,
                superseded_by: None,
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
        ];
        data.resolution_rejections = vec![
            ResolutionRejection {
                investigation_id: data.investigation.id,
                entity_a: clear.id,
                entity_b: green.id,
                reason: Some("ok".into()),
                created_at: timestamp,
            },
            ResolutionRejection {
                investigation_id: data.investigation.id,
                entity_a: amber.id,
                entity_b: red.id,
                reason: Some(CANARY_RED.into()),
                created_at: timestamp,
            },
        ];
        let identity = Identity {
            user_id: "analyst".into(),
            machine_name: "lab".into(),
        };
        let mut audit_clear = AuditEntry::new(
            data.investigation.id,
            1,
            &identity,
            AuditKind::MarkingChanged,
            "clear audit",
            Fields::new(),
            vec![clear.id],
        );
        audit_clear.id = Uuid::from_u128(80);
        audit_clear.occurred_at = timestamp;
        let mut audit_amber = AuditEntry::new(
            data.investigation.id,
            2,
            &identity,
            AuditKind::MarkingChanged,
            format!("amber audit {CANARY_AMBER}"),
            Fields::new(),
            vec![amber.id],
        );
        audit_amber.id = Uuid::from_u128(81);
        audit_amber.occurred_at = timestamp;
        let mut audit_red = AuditEntry::new(
            data.investigation.id,
            3,
            &identity,
            AuditKind::Export,
            format!("red audit {CANARY_RED}"),
            Fields::new(),
            vec![red.id],
        );
        audit_red.id = Uuid::from_u128(82);
        audit_red.occurred_at = timestamp;
        data.audit = vec![audit_clear, audit_amber, audit_red];
        reseal_audit_entries(&mut data.audit);
        let red_page = Page {
            id: Uuid::from_u128(90),
            investigation_id: data.investigation.id,
            seq: 1,
            title: format!("Page about {CANARY_RED}"),
            kind: PageKind::Domain,
            target: Some(CANARY_RED.into()),
            description: format!("Scoped to {CANARY_RED}"),
            notes: format!("analyst notes on {CANARY_RED}"),
            entity_id: Some(red.id),
            created_at: timestamp,
            updated_at: timestamp,
        };
        let clear_page = Page {
            id: Uuid::from_u128(91),
            investigation_id: data.investigation.id,
            seq: 2,
            title: "clear page".into(),
            kind: PageKind::Domain,
            target: Some("clear.example".into()),
            description: String::new(),
            notes: String::new(),
            entity_id: Some(clear.id),
            created_at: timestamp,
            updated_at: timestamp,
        };
        data.pages = vec![red_page.clone(), clear_page.clone()];
        data.page_entities = vec![
            PageEntityLink {
                page_id: red_page.id,
                entity_id: red.id,
            },
            PageEntityLink {
                page_id: clear_page.id,
                entity_id: clear.id,
            },
        ];
        data.artifacts = vec![
            Artifact {
                id: Uuid::from_u128(92),
                investigation_id: data.investigation.id,
                seq: 1,
                page_id: Some(red_page.id),
                kind: ArtifactKind::Snapshot,
                name: format!("red-snapshot-{CANARY_RED}.bin"),
                path: format!("files/red-{CANARY_RED}.bin"),
                mime: Some("application/octet-stream".into()),
                size_bytes: 12,
                sha256: None,
                fields: Fields::new(),
                source_id: Some(source_red.id),
                created_at: timestamp,
            },
            Artifact {
                id: Uuid::from_u128(93),
                investigation_id: data.investigation.id,
                seq: 2,
                page_id: Some(clear_page.id),
                kind: ArtifactKind::File,
                name: "clear-file.bin".into(),
                path: "files/clear.bin".into(),
                mime: None,
                size_bytes: 4,
                sha256: None,
                fields: Fields::new(),
                source_id: Some(source_clear.id),
                created_at: timestamp,
            },
        ];
        data.timeline = vec![
            TimelineEvent {
                id: Uuid::from_u128(94),
                investigation_id: data.investigation.id,
                seq: 1,
                occurred_at: timestamp,
                kind: TimelineKind::EntitiesResolved,
                title: format!("Added domain {CANARY_RED}"),
                description: format!("Observed {CANARY_RED}"),
                provenance: Provenance::Analyst,
                source_id: Some(source_red.id),
                entity_id: Some(red.id),
                page_id: Some(red_page.id),
                created_at: timestamp,
            },
            TimelineEvent {
                id: Uuid::from_u128(95),
                investigation_id: data.investigation.id,
                seq: 2,
                occurred_at: timestamp,
                kind: TimelineKind::Observed,
                title: "clear timeline".into(),
                description: String::new(),
                provenance: Provenance::Analyst,
                source_id: Some(source_clear.id),
                entity_id: Some(clear.id),
                page_id: Some(clear_page.id),
                created_at: timestamp,
            },
        ];
        data
    }

    #[test]
    fn canary_zero_leakage_at_tlp_green() {
        let input = canary_fixture();
        let (redacted, manifest) = redact_investigation(&input, Marking::TlpGreen);
        let json = serde_json::to_string(&redacted).expect("serialize");
        assert!(
            !json.contains(CANARY_AMBER),
            "amber canary leaked in redacted JSON"
        );
        assert!(
            !json.contains(CANARY_RED),
            "red canary leaked in redacted JSON"
        );
        assert_eq!(redacted.entities.len(), 2);
        assert!(
            redacted
                .entities
                .iter()
                .any(|entity| entity.value == "clear.example")
        );
        assert!(
            redacted
                .entities
                .iter()
                .any(|entity| entity.value == "green.example")
        );
        assert_eq!(redacted.sources.len(), 2);
        assert_eq!(redacted.findings.len(), 2);
        assert_eq!(redacted.notes.len(), 2);
        assert_eq!(redacted.events.len(), 2);
        assert_eq!(redacted.relationships.len(), 1);
        assert_eq!(redacted.property_assertions.len(), 1);
        assert_eq!(redacted.resolution_rejections.len(), 1);
        assert_eq!(redacted.audit.len(), 1);
        assert_eq!(redacted.pages.len(), 1);
        assert_eq!(redacted.pages[0].title, "clear page");
        assert_eq!(redacted.page_entities.len(), 1);
        assert_eq!(redacted.artifacts.len(), 1);
        assert_eq!(redacted.artifacts[0].path, "files/clear.bin");
        assert_eq!(redacted.timeline.len(), 1);
        assert_eq!(redacted.timeline[0].title, "clear timeline");
        assert!(verify_audit_chain(&redacted.audit).valid);
        assert_eq!(manifest.max_marking, Marking::TlpGreen);
        assert_eq!(
            manifest.counts,
            RedactionCounts {
                entities: 2,
                relationships: 2,
                sources: 2,
                snapshots: 2,
                findings: 2,
                notes: 2,
                events: 2,
                property_assertions: 2,
                resolution_rejections: 1,
                audit_entries: 2,
                hypotheses: 0,
                hypothesis_evidence: 0,
            }
        );
        assert_eq!(manifest.total_redacted, manifest.counts.total());
        assert!(!redacted.investigation.marking.exceeds(Marking::TlpGreen));
    }

    #[test]
    fn unmarked_inherits_case_marking() {
        let mut data = InvestigationData::empty(case_marking(Marking::TlpAmber));
        data.entities
            .push(entity(1, "inherits.example", Marking::Unmarked));
        let (redacted, manifest) = redact_investigation(&data, Marking::TlpGreen);
        assert!(redacted.entities.is_empty());
        assert_eq!(manifest.counts.entities, 1);
        assert_eq!(redacted.investigation.marking, Marking::TlpGreen);
    }

    #[test]
    fn canary_zero_leakage_strips_tlp_red_hypothesis_and_evidence() {
        use crate::model::{
            EvidenceKind, EvidenceStance, EvidenceWeight, Hypothesis, HypothesisEvidence,
            HypothesisStatus,
        };
        let mut data = canary_fixture();
        let stamp = now();
        let red_hypothesis = Hypothesis {
            id: Uuid::from_u128(200),
            investigation_id: data.investigation.id,
            seq: 1,
            title: format!("secret {CANARY_RED}"),
            statement: format!("statement mentioning {CANARY_RED}"),
            status: HypothesisStatus::Open,
            marking: Marking::TlpRed,
            provenance: Provenance::Analyst,
            created_at: stamp,
            updated_at: stamp,
        };
        let clear_hypothesis = Hypothesis {
            id: Uuid::from_u128(201),
            investigation_id: data.investigation.id,
            seq: 2,
            title: "clear hypothesis".into(),
            statement: "public theory".into(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpClear,
            provenance: Provenance::Analyst,
            created_at: stamp,
            updated_at: stamp,
        };
        let red_source = Uuid::from_u128(23);
        let clear_source = Uuid::from_u128(20);
        let red_finding = Uuid::from_u128(43);
        data.hypotheses = vec![red_hypothesis.clone(), clear_hypothesis.clone()];
        data.hypothesis_evidence = vec![
            HypothesisEvidence {
                id: Uuid::from_u128(210),
                investigation_id: data.investigation.id,
                hypothesis_id: red_hypothesis.id,
                evidence_kind: EvidenceKind::Source,
                evidence_id: red_source,
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::High,
                rationale: format!("because {CANARY_RED}"),
                provenance: Provenance::Analyst,
                created_at: stamp,
            },
            HypothesisEvidence {
                id: Uuid::from_u128(211),
                investigation_id: data.investigation.id,
                hypothesis_id: clear_hypothesis.id,
                evidence_kind: EvidenceKind::Source,
                evidence_id: clear_source,
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::Medium,
                rationale: "clear link".into(),
                provenance: Provenance::Analyst,
                created_at: stamp,
            },
            HypothesisEvidence {
                id: Uuid::from_u128(212),
                investigation_id: data.investigation.id,
                hypothesis_id: clear_hypothesis.id,
                evidence_kind: EvidenceKind::Source,
                evidence_id: red_source,
                stance: EvidenceStance::Refutes,
                weight: EvidenceWeight::Low,
                rationale: "should drop with red source".into(),
                provenance: Provenance::Analyst,
                created_at: stamp,
            },
            HypothesisEvidence {
                id: Uuid::from_u128(213),
                investigation_id: data.investigation.id,
                hypothesis_id: clear_hypothesis.id,
                evidence_kind: EvidenceKind::Finding,
                evidence_id: red_finding,
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::Medium,
                rationale: "should drop with red finding".into(),
                provenance: Provenance::Analyst,
                created_at: stamp,
            },
        ];
        let identity = Identity {
            user_id: "analyst".into(),
            machine_name: "lab".into(),
        };
        let next_seq = data.audit.iter().map(|entry| entry.seq).max().unwrap_or(0) + 1;
        let mut linked_red_finding = AuditEntry::new(
            data.investigation.id,
            next_seq,
            &identity,
            AuditKind::HypothesisEvidenceLinked,
            format!(
                "linked finding {red_finding} to hypothesis {}",
                clear_hypothesis.id
            ),
            Fields::new(),
            vec![clear_hypothesis.id, red_finding],
        );
        linked_red_finding.id = Uuid::from_u128(214);
        linked_red_finding.occurred_at = stamp;
        data.audit.push(linked_red_finding);
        reseal_audit_entries(&mut data.audit);
        let audit_before = data.audit.len();
        let (redacted, manifest) = redact_investigation(&data, Marking::TlpGreen);
        let json = serde_json::to_string(&redacted).expect("serialize");
        assert!(
            !json.contains(CANARY_RED),
            "red canary leaked via hypothesis"
        );
        assert!(!json.contains(&red_finding.to_string()));
        assert_eq!(redacted.hypotheses.len(), 1);
        assert_eq!(redacted.hypotheses[0].title, "clear hypothesis");
        assert_eq!(redacted.hypothesis_evidence.len(), 1);
        assert_eq!(redacted.hypothesis_evidence[0].evidence_id, clear_source);
        assert_eq!(manifest.counts.hypotheses, 1);
        assert_eq!(manifest.counts.hypothesis_evidence, 3);
        assert!(
            redacted
                .audit
                .iter()
                .all(|entry| !entry.target_ids.contains(&red_finding)),
            "audit retained a target pointing at the stripped red finding"
        );
        assert!(
            !redacted
                .audit
                .iter()
                .any(|entry| entry.kind == AuditKind::HypothesisEvidenceLinked),
            "HypothesisEvidenceLinked audit for red finding survived redaction"
        );
        assert!(manifest.counts.audit_entries >= 1);
        assert!(redacted.audit.len() < audit_before);
        assert!(verify_audit_chain(&redacted.audit).valid);
    }

    #[test]
    fn canary_report_has_no_leaks_and_includes_notice() {
        let input = canary_fixture();
        let (redacted, manifest) = redact_investigation(&input, Marking::TlpGreen);
        let workspace = crate::model::Workspace::new(redacted);
        let markdown = crate::report::render_markdown_with_redaction(&workspace, Some(&manifest));
        assert!(markdown.contains("## Redaction Notice"));
        assert!(markdown.contains("TLP:GREEN"));
        assert!(!markdown.contains(CANARY_AMBER));
        assert!(!markdown.contains(CANARY_RED));
        assert!(markdown.contains("clear.example"));
        assert!(markdown.contains("green.example"));
    }

    #[test]
    fn corroboration_on_redacted_data_never_leaks_stripped_ids() {
        let input = canary_fixture();
        let amber_source = input
            .sources
            .iter()
            .find(|source| source.content.contains(CANARY_AMBER) || source.title.contains("amber"))
            .map(|source| source.id)
            .or_else(|| {
                input
                    .sources
                    .iter()
                    .find(|source| {
                        crate::model::marking_from_fields(&source.fields) == Marking::TlpAmber
                    })
                    .map(|source| source.id)
            });
        let red_source = input
            .sources
            .iter()
            .find(|source| crate::model::marking_from_fields(&source.fields) == Marking::TlpRed)
            .map(|source| source.id);
        let (redacted, _) = redact_investigation(&input, Marking::TlpGreen);
        let report = crate::model::analyze_corroboration(&redacted);
        let serialized = serde_json::to_string(&report).expect("json");
        assert!(!serialized.contains(CANARY_AMBER));
        assert!(!serialized.contains(CANARY_RED));
        for id in [amber_source, red_source].into_iter().flatten() {
            assert!(
                !serialized.contains(&id.to_string()),
                "stripped source {id} leaked into corroboration"
            );
        }
        for claim in &report.claims {
            for source_id in &claim.source_ids {
                assert!(
                    redacted
                        .sources
                        .iter()
                        .any(|source| source.id == *source_id),
                    "corroboration cited stripped source {source_id}"
                );
            }
        }
    }
}
