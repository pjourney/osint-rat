//! Full-spectrum Gotham showcase investigation fixture.
//!
//! The archive under `examples/gotham-showcase/` is this snapshot serialized. It uses
//! documentation-range identifiers only (RFC 2606 domains, RFC 5737 / RFC 3849 addresses)
//! so every Gotham workbench lights up without live collection or real-world PII.

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use crate::exchange::{ArchiveManifest, FORMAT_VERSION};
use crate::model::{
    AgentAction, AgentRun, AuditEntry, AuditKind, Confidence, Entity, EntityKind, Event,
    EvidenceKind, EvidenceStance, EvidenceWeight, Fields, Finding, Hypothesis, HypothesisEvidence,
    HypothesisStatus, Identity, Investigation, InvestigationData, JobStatus, Marking,
    OBJECT_MARKING_FIELD, Page, PageEntityLink, PageKind, Proposal, ProposalStatus, Provenance,
    Relationship, Source, SourceKind, TimelineEvent, TimelineKind, Timestamp, WatchCondition,
    WatchRule, WatchSeverity, relation,
};

const INVESTIGATION: Uuid = uuid(1);
const PAGE: Uuid = uuid(2);
const SOURCE_DNS_A: Uuid = uuid(10);
const SOURCE_DNS_B: Uuid = uuid(11);
const SOURCE_HTTP: Uuid = uuid(12);
const SOURCE_EXT: Uuid = uuid(13);
const FINDING_DNS: Uuid = uuid(20);
const FINDING_GEO: Uuid = uuid(21);
const FINDING_AI: Uuid = uuid(22);
const ORG: Uuid = uuid(30);
const DOMAIN_A: Uuid = uuid(31);
const DOMAIN_B: Uuid = uuid(32);
const HOST_WWW: Uuid = uuid(33);
const IP_NYC: Uuid = uuid(34);
const IP_LON: Uuid = uuid(35);
const IP_SHARED: Uuid = uuid(36);
const ASN: Uuid = uuid(37);
const PERSON_A: Uuid = uuid(38);
const PERSON_B: Uuid = uuid(39);
const LOC_NYC: Uuid = uuid(40);
const LOC_LON: Uuid = uuid(41);
const CERT: Uuid = uuid(42);
const REL_BASE: u8 = 50;
const HYP_A: Uuid = uuid(100);
const HYP_B: Uuid = uuid(101);
const HYP_EV_1: Uuid = uuid(110);
const HYP_EV_2: Uuid = uuid(111);
const HYP_EV_3: Uuid = uuid(112);
const WATCH: Uuid = uuid(120);
const AGENT_RUN: Uuid = uuid(130);
const AGENT_THREAD: Uuid = uuid(131);
const PROPOSAL: Uuid = uuid(140);
const EVENT_REG: Uuid = uuid(150);
const EVENT_SIGHT: Uuid = uuid(151);
const EVENT_CERT: Uuid = uuid(152);
const TIMELINE_COLLECT: Uuid = uuid(160);
const TIMELINE_ANALYZE: Uuid = uuid(161);
const AUDIT_CASE: Uuid = uuid(170);
const AUDIT_HYP: Uuid = uuid(171);
const AUDIT_WATCH: Uuid = uuid(172);
const NOTE: Uuid = uuid(180);

const fn uuid(tag: u8) -> Uuid {
    Uuid::from_bytes([
        0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6, 0x4a, 0xbc, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        tag,
    ])
}

fn day(year: i32, month: u32, day: u32, hour: u32) -> Timestamp {
    Utc.with_ymd_and_hms(year, month, day, hour, 0, 0)
        .single()
        .expect("gotham showcase timestamp")
}

fn actor() -> Identity {
    Identity {
        user_id: "showcase".into(),
        machine_name: "fixture".into(),
    }
}

/// Portable archive for `examples/gotham-showcase/investigation.osint.json`.
pub fn gotham_showcase_manifest() -> ArchiveManifest {
    let data = gotham_showcase_data();
    let audit_entry_count = data.audit.len() as u64;
    let audit_chain_head = data.audit.last().map(|entry| entry.hash.clone());
    ArchiveManifest {
        format: "os-int-investigation".into(),
        format_version: FORMAT_VERSION,
        exported_at: "2024-09-20T18:00:00.000+00:00".into(),
        audit_chain_head,
        audit_entry_count: Some(audit_entry_count),
        redaction: None,
        data,
    }
}

/// In-memory snapshot that lights every Gotham workbench with interconnected synthetic data.
pub fn gotham_showcase_data() -> InvestigationData {
    let t0 = day(2024, 9, 10, 8);
    let t1 = day(2024, 9, 12, 10);
    let t2 = day(2024, 9, 15, 14);
    let t3 = day(2024, 9, 18, 16);
    let t4 = day(2024, 9, 20, 18);
    let mut data = InvestigationData::empty(Investigation {
        id: INVESTIGATION,
        name: "Gotham Showcase".into(),
        description: "Full-spectrum synthetic fixture for the embedded Gotham UI: geo arcs, multi-hop link prediction, ACH, snapshots, watches, and a pending HITL proposal. Documentation-range only.".into(),
        tags: vec!["showcase".into(), "gotham".into(), "fixture".into()],
        marking: Marking::TlpGreen,
        created_at: t0,
        updated_at: t4,
    });
    data.pages.push(Page {
        id: PAGE,
        investigation_id: INVESTIGATION,
        seq: 1,
        title: "northbridge.example".into(),
        kind: PageKind::Domain,
        target: Some("northbridge.example".into()),
        description: "RFC 2606 documentation domain for the Gotham showcase.".into(),
        notes: "Import then open bastion ui — every workbench should populate immediately.".into(),
        entity_id: Some(DOMAIN_A),
        created_at: t0,
        updated_at: t4,
    });
    data.sources.extend(sources(t1, t2, t3));
    data.entities.extend(entities(t1, t2, t3));
    data.relationships.extend(relationships(t1, t2, t3));
    data.findings.extend(findings(t2, t3, t4));
    data.events.extend(events(t0, t2, t3));
    data.timeline.extend(timeline(t1, t4));
    data.hypotheses.extend(hypotheses(t3, t4));
    data.hypothesis_evidence.extend(hypothesis_evidence(t4));
    data.watch_rules.push(watch_rule(t4));
    data.agent_runs.push(agent_run(t4));
    data.proposals.push(pending_proposal(t4));
    data.notes.push(crate::model::Note {
        id: NOTE,
        investigation_id: INVESTIGATION,
        seq: 1,
        page_id: Some(PAGE),
        body:
            "Keyboard chords: press g then o/t/g/m/l/e/a/q/i/p/s/d/v. Press ? for the cheatsheet."
                .into(),
        provenance: Provenance::Analyst,
        marking: Marking::TlpClear,
        created_at: t4,
        updated_at: t4,
    });
    data.page_entities = vec![
        PageEntityLink {
            page_id: PAGE,
            entity_id: DOMAIN_A,
        },
        PageEntityLink {
            page_id: PAGE,
            entity_id: IP_SHARED,
        },
        PageEntityLink {
            page_id: PAGE,
            entity_id: ORG,
        },
    ];
    data.audit = audit(t0, t3, t4);
    data
}

struct SourceSpec {
    id: Uuid,
    seq: i64,
    kind: SourceKind,
    collector: &'static str,
    title: &'static str,
    content: &'static str,
    hash: &'static str,
    timestamp: Timestamp,
    provenance: Provenance,
}

fn sources(t1: Timestamp, t2: Timestamp, t3: Timestamp) -> Vec<Source> {
    [
        SourceSpec {
            id: SOURCE_DNS_A,
            seq: 1,
            kind: SourceKind::Dns,
            collector: "dns",
            title: "DNS snapshot A for northbridge.example",
            content: "northbridge.example. 300 IN A 192.0.2.40\nrelay.northbridge.example. 300 IN A 192.0.2.40\nwww.northbridge.example. 300 IN A 192.0.2.10",
            hash: "00000000000000000000000000000000000000000000000000000000000000a1",
            timestamp: t1,
            provenance: Provenance::Collected,
        },
        SourceSpec {
            id: SOURCE_DNS_B,
            seq: 2,
            kind: SourceKind::Dns,
            collector: "dns",
            title: "DNS snapshot B for northbridge.example",
            content: "northbridge.example. 300 IN A 192.0.2.40\nrelay.northbridge.example. 300 IN A 192.0.2.40\nwww.northbridge.example. 300 IN A 192.0.2.10\nmail.northbridge.example. 300 IN A 192.0.2.20",
            hash: "00000000000000000000000000000000000000000000000000000000000000b2",
            timestamp: t2,
            provenance: Provenance::Collected,
        },
        SourceSpec {
            id: SOURCE_HTTP,
            seq: 3,
            kind: SourceKind::Http,
            collector: "http",
            title: "HTTP GET https://northbridge.example/",
            content: "HTTP/1.1 200 OK\nserver: ShowcaseCDN",
            hash: "00000000000000000000000000000000000000000000000000000000000000c3",
            timestamp: t2,
            provenance: Provenance::Collected,
        },
        SourceSpec {
            id: SOURCE_EXT,
            seq: 4,
            kind: SourceKind::Manual,
            collector: "external",
            title: "External briefing note (synthetic)",
            content: "Analyst-supplied external note about Northbridge Holdings footprint.",
            hash: "00000000000000000000000000000000000000000000000000000000000000d4",
            timestamp: t3,
            provenance: Provenance::External,
        },
    ]
    .into_iter()
    .map(build_source)
    .collect()
}

fn build_source(spec: SourceSpec) -> Source {
    Source {
        id: spec.id,
        investigation_id: INVESTIGATION,
        seq: spec.seq,
        kind: spec.kind,
        title: spec.title.into(),
        url: None,
        retrieved_at: spec.timestamp,
        last_seen_at: Some(spec.timestamp),
        published_at: None,
        author: None,
        collector: Some(spec.collector.into()),
        content_hash: Some(spec.hash.into()),
        snapshot_path: None,
        content: spec.content.into(),
        fields: Fields::new(),
        notes: String::new(),
        provenance: spec.provenance,
        page_id: Some(PAGE),
        job_id: None,
        admiralty: None,
    }
}

fn entities(t1: Timestamp, t2: Timestamp, t3: Timestamp) -> Vec<Entity> {
    vec![
        entity(
            ORG,
            1,
            EntityKind::Organization,
            "Northbridge Holdings",
            "Northbridge Holdings",
            &[SOURCE_EXT],
            &[
                ("lat", "40.7128"),
                ("lon", "-74.0060"),
                ("country", "US"),
                (OBJECT_MARKING_FIELD, "tlp:green"),
            ],
            Provenance::External,
            t3,
        ),
        entity(
            DOMAIN_A,
            2,
            EntityKind::Domain,
            "northbridge.example",
            "",
            &[SOURCE_DNS_A, SOURCE_DNS_B, SOURCE_HTTP],
            &[(OBJECT_MARKING_FIELD, "tlp:clear")],
            Provenance::Collected,
            t1,
        ),
        entity(
            DOMAIN_B,
            3,
            EntityKind::Domain,
            "relay.northbridge.example",
            "",
            &[SOURCE_DNS_A, SOURCE_DNS_B],
            &[(OBJECT_MARKING_FIELD, "tlp:clear")],
            Provenance::Collected,
            t1,
        ),
        entity(
            HOST_WWW,
            4,
            EntityKind::Hostname,
            "www.northbridge.example",
            "",
            &[SOURCE_DNS_A, SOURCE_DNS_B],
            &[],
            Provenance::Collected,
            t1,
        ),
        entity(
            IP_NYC,
            5,
            EntityKind::Ip,
            "192.0.2.10",
            "NYC edge",
            &[SOURCE_DNS_A],
            &[
                ("lat", "40.7580"),
                ("lon", "-73.9855"),
                ("prefix", "192.0.2.0/24"),
                ("country", "US"),
                (OBJECT_MARKING_FIELD, "tlp:green"),
            ],
            Provenance::Collected,
            t1,
        ),
        entity(
            IP_LON,
            6,
            EntityKind::Ip,
            "192.0.2.20",
            "London edge",
            &[SOURCE_DNS_B],
            &[
                ("lat", "51.5074"),
                ("lon", "-0.1278"),
                ("prefix", "192.0.2.0/24"),
                ("country", "GB"),
                (OBJECT_MARKING_FIELD, "tlp:amber"),
            ],
            Provenance::Collected,
            t2,
        ),
        entity(
            IP_SHARED,
            7,
            EntityKind::Ip,
            "192.0.2.40",
            "Shared anycast",
            &[SOURCE_DNS_A, SOURCE_DNS_B],
            &[
                ("lat", "48.8566"),
                ("lon", "2.3522"),
                ("prefix", "192.0.2.0/24"),
                ("country", "FR"),
            ],
            Provenance::Collected,
            t1,
        ),
        entity(
            ASN,
            8,
            EntityKind::Asn,
            "AS64500",
            "Showcase ASN",
            &[SOURCE_DNS_A],
            &[],
            Provenance::Collected,
            t1,
        ),
        entity(
            PERSON_A,
            9,
            EntityKind::Person,
            "Alex Rivera",
            "Alex Rivera",
            &[SOURCE_EXT],
            &[(OBJECT_MARKING_FIELD, "tlp:amber")],
            Provenance::Analyst,
            t3,
        ),
        entity(
            PERSON_B,
            10,
            EntityKind::Person,
            "Blair Chen",
            "Blair Chen",
            &[SOURCE_EXT],
            &[(OBJECT_MARKING_FIELD, "tlp:green")],
            Provenance::Agent,
            t3,
        ),
        entity(
            LOC_NYC,
            11,
            EntityKind::Location,
            "New York Showcase PoP",
            "NYC PoP",
            &[SOURCE_EXT],
            &[("lat", "40.7128"), ("lon", "-74.0060"), ("country", "US")],
            Provenance::Analyst,
            t3,
        ),
        entity(
            LOC_LON,
            12,
            EntityKind::Location,
            "London Showcase PoP",
            "London PoP",
            &[SOURCE_EXT],
            &[("lat", "51.5074"), ("lon", "-0.1278"), ("country", "GB")],
            Provenance::Analyst,
            t3,
        ),
        entity(
            CERT,
            13,
            EntityKind::Certificate,
            "aabbccddeeff00112233445566778899aabbccdd",
            "Showcase leaf cert",
            &[SOURCE_HTTP],
            &[],
            Provenance::Collected,
            t2,
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn entity(
    id: Uuid,
    seq: i64,
    kind: EntityKind,
    value: &str,
    label: &str,
    sources: &[Uuid],
    fields: &[(&str, &str)],
    provenance: Provenance,
    timestamp: Timestamp,
) -> Entity {
    let mut bag = Fields::new();
    for (key, field_value) in fields {
        bag.set(*key, *field_value);
    }
    Entity {
        id,
        investigation_id: INVESTIGATION,
        seq,
        kind,
        value: value.into(),
        label: label.into(),
        notes: String::new(),
        provenance,
        fields: bag,
        source_ids: sources.to_vec(),
        created_at: timestamp,
        updated_at: timestamp,
    }
}

type EdgeSpec = (
    u8,
    &'static str,
    Uuid,
    Uuid,
    Timestamp,
    Provenance,
    Option<Timestamp>,
);

fn relationships(t1: Timestamp, t2: Timestamp, t3: Timestamp) -> Vec<Relationship> {
    // Shared neighbor IP_SHARED between DOMAIN_A and DOMAIN_B (no direct A↔B edge) → link predict.
    // Shared ASN between IP_NYC and IP_LON → additional predict lead.
    // Shared ORG between PERSON_A and PERSON_B → third predict lead.
    let edges: &[EdgeSpec] = &[
        // DOMAIN_A ↔ DOMAIN_B share IP_SHARED with no direct edge → link prediction lead.
        (
            REL_BASE,
            relation::RESOLVES_TO,
            DOMAIN_A,
            IP_SHARED,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 1,
            relation::RESOLVES_TO,
            DOMAIN_B,
            IP_SHARED,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 2,
            relation::RESOLVES_TO,
            HOST_WWW,
            IP_NYC,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 3,
            relation::SUBDOMAIN_OF,
            HOST_WWW,
            DOMAIN_A,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 4,
            relation::ANNOUNCED_BY,
            IP_NYC,
            ASN,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 5,
            relation::ANNOUNCED_BY,
            IP_LON,
            ASN,
            t2,
            Provenance::Collected,
            Some(t2),
        ),
        (
            REL_BASE + 6,
            relation::ANNOUNCED_BY,
            IP_SHARED,
            ASN,
            t1,
            Provenance::Collected,
            Some(t1),
        ),
        (
            REL_BASE + 7,
            relation::OPERATED_BY,
            IP_NYC,
            ORG,
            t3,
            Provenance::External,
            Some(t3),
        ),
        (
            REL_BASE + 8,
            relation::OPERATED_BY,
            IP_LON,
            ORG,
            t3,
            Provenance::External,
            Some(t3),
        ),
        (
            REL_BASE + 9,
            relation::REGISTERED_TO,
            DOMAIN_A,
            ORG,
            t3,
            Provenance::External,
            Some(t3),
        ),
        // PERSON_A ↔ PERSON_B share ORG with no direct edge → second predict lead.
        (
            REL_BASE + 10,
            relation::MENTIONS,
            PERSON_A,
            ORG,
            t3,
            Provenance::Analyst,
            Some(t3),
        ),
        (
            REL_BASE + 11,
            relation::MENTIONS,
            PERSON_B,
            ORG,
            t3,
            Provenance::Agent,
            Some(t3),
        ),
        (
            REL_BASE + 12,
            relation::REFERENCES,
            ORG,
            LOC_NYC,
            t3,
            Provenance::Analyst,
            Some(t3),
        ),
        (
            REL_BASE + 13,
            relation::REFERENCES,
            ORG,
            LOC_LON,
            t3,
            Provenance::Analyst,
            Some(t3),
        ),
        (
            REL_BASE + 14,
            relation::PRESENTS_CERTIFICATE,
            DOMAIN_A,
            CERT,
            t2,
            Provenance::Collected,
            Some(t2),
        ),
        (
            REL_BASE + 15,
            relation::COVERS,
            CERT,
            DOMAIN_A,
            t2,
            Provenance::Collected,
            Some(t2),
        ),
        (
            REL_BASE + 16,
            relation::COVERS,
            CERT,
            HOST_WWW,
            t2,
            Provenance::Collected,
            Some(t2),
        ),
        // Geo arcs: both endpoints geolocated (Haversine great-circle).
        (
            REL_BASE + 17,
            relation::ASSOCIATED_WITH,
            IP_NYC,
            LOC_NYC,
            t3,
            Provenance::Analyst,
            Some(t3),
        ),
        (
            REL_BASE + 18,
            relation::ASSOCIATED_WITH,
            IP_LON,
            LOC_LON,
            t3,
            Provenance::Analyst,
            Some(t3),
        ),
        (
            REL_BASE + 19,
            relation::ASSOCIATED_WITH,
            LOC_NYC,
            LOC_LON,
            t3,
            Provenance::Analytical,
            Some(t3),
        ),
    ];
    edges
        .iter()
        .enumerate()
        .map(
            |(index, (tag, kind, from, to, created, provenance, valid_from))| Relationship {
                id: uuid(*tag),
                investigation_id: INVESTIGATION,
                seq: (index as i64) + 1,
                from_id: *from,
                to_id: *to,
                kind: (*kind).into(),
                provenance: *provenance,
                confidence: Confidence::Medium,
                notes: String::new(),
                source_ids: vec![SOURCE_DNS_A],
                created_at: *created,
                valid_from: *valid_from,
                valid_to: None,
            },
        )
        .collect()
}

fn findings(t2: Timestamp, t3: Timestamp, t4: Timestamp) -> Vec<Finding> {
    vec![
        Finding {
            id: FINDING_DNS,
            investigation_id: INVESTIGATION,
            seq: 1,
            page_id: Some(PAGE),
            title: "northbridge.example and relay share 192.0.2.40".into(),
            details: "Two-hop shared neighbor for link prediction. Cited by S-1 / S-2.".into(),
            confidence: Confidence::High,
            provenance: Provenance::Collected,
            source_ids: vec![SOURCE_DNS_A, SOURCE_DNS_B],
            marking: Marking::TlpClear,
            admiralty: None,
            created_at: t2,
            updated_at: t2,
        },
        Finding {
            id: FINDING_GEO,
            investigation_id: INVESTIGATION,
            seq: 2,
            page_id: Some(PAGE),
            title: "NYC and London PoPs are geolocated".into(),
            details: "Offline map arcs use Haversine between TEST-NET endpoints.".into(),
            confidence: Confidence::Medium,
            provenance: Provenance::Analyst,
            source_ids: vec![SOURCE_EXT],
            marking: Marking::TlpGreen,
            admiralty: None,
            created_at: t3,
            updated_at: t3,
        },
        Finding {
            id: FINDING_AI,
            investigation_id: INVESTIGATION,
            seq: 3,
            page_id: Some(PAGE),
            title: "Possible shared operator across PoPs".into(),
            details: "AI-proposed analytical lead; remains pending until HITL accept.".into(),
            confidence: Confidence::Low,
            provenance: Provenance::Agent,
            source_ids: vec![],
            marking: Marking::TlpAmber,
            admiralty: None,
            created_at: t4,
            updated_at: t4,
        },
    ]
}

fn events(t0: Timestamp, t2: Timestamp, t3: Timestamp) -> Vec<Event> {
    let mut sight_fields = Fields::new();
    sight_fields.set("lat", "40.7128");
    sight_fields.set("lon", "-74.0060");
    vec![
        Event {
            id: EVENT_REG,
            investigation_id: INVESTIGATION,
            seq: 1,
            kind: TimelineKind::Registration,
            title: "northbridge.example registered (fixture)".into(),
            description: "Synthetic registration instant.".into(),
            started_at: t0,
            ended_at: None,
            provenance: Provenance::Collected,
            source_id: Some(SOURCE_DNS_A),
            page_id: Some(PAGE),
            fields: Fields::new(),
            entity_ids: vec![DOMAIN_A, ORG],
            created_at: t2,
        },
        Event {
            id: EVENT_SIGHT,
            investigation_id: INVESTIGATION,
            seq: 2,
            kind: TimelineKind::Observed,
            title: "NYC PoP sighting".into(),
            description: "Geolocated observation for Pattern-of-Life / Triad brushing.".into(),
            started_at: t2,
            ended_at: None,
            provenance: Provenance::Analyst,
            source_id: Some(SOURCE_EXT),
            page_id: Some(PAGE),
            fields: sight_fields,
            entity_ids: vec![IP_NYC, LOC_NYC],
            created_at: t2,
        },
        Event {
            id: EVENT_CERT,
            investigation_id: INVESTIGATION,
            seq: 3,
            kind: TimelineKind::CertificateIssued,
            title: "Certificate issued for northbridge.example".into(),
            description: "Covers apex and www.".into(),
            started_at: t3,
            ended_at: None,
            provenance: Provenance::Collected,
            source_id: Some(SOURCE_HTTP),
            page_id: Some(PAGE),
            fields: Fields::new(),
            entity_ids: vec![CERT, DOMAIN_A, HOST_WWW],
            created_at: t3,
        },
    ]
}

fn timeline(t1: Timestamp, t4: Timestamp) -> Vec<TimelineEvent> {
    vec![
        TimelineEvent {
            id: TIMELINE_COLLECT,
            investigation_id: INVESTIGATION,
            seq: 1,
            occurred_at: t1,
            kind: TimelineKind::Observed,
            title: "Collected DNS / HTTP for northbridge.example".into(),
            description: "Fixture observations across two DNS snapshots.".into(),
            provenance: Provenance::Collected,
            source_id: Some(SOURCE_DNS_A),
            entity_id: Some(DOMAIN_A),
            page_id: Some(PAGE),
            created_at: t1,
        },
        TimelineEvent {
            id: TIMELINE_ANALYZE,
            investigation_id: INVESTIGATION,
            seq: 2,
            occurred_at: t4,
            kind: TimelineKind::UserEvent,
            title: "Analyst seeded ACH + watch + pending proposal".into(),
            description: "Showcase governance surface.".into(),
            provenance: Provenance::Analyst,
            source_id: None,
            entity_id: Some(ORG),
            page_id: Some(PAGE),
            created_at: t4,
        },
    ]
}

fn hypotheses(t3: Timestamp, t4: Timestamp) -> Vec<Hypothesis> {
    vec![
        Hypothesis {
            id: HYP_A,
            investigation_id: INVESTIGATION,
            seq: 1,
            title: "Shared CDN anycast front".into(),
            statement: "northbridge.example and relay share infrastructure intentionally.".into(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpGreen,
            provenance: Provenance::Analyst,
            created_at: t3,
            updated_at: t4,
        },
        Hypothesis {
            id: HYP_B,
            investigation_id: INVESTIGATION,
            seq: 2,
            title: "Opportunistic DNS coincidence".into(),
            statement: "Shared A record is incidental, not common operator control.".into(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpClear,
            provenance: Provenance::Analyst,
            created_at: t3,
            updated_at: t4,
        },
    ]
}

fn hypothesis_evidence(t4: Timestamp) -> Vec<HypothesisEvidence> {
    vec![
        HypothesisEvidence {
            id: HYP_EV_1,
            investigation_id: INVESTIGATION,
            hypothesis_id: HYP_A,
            evidence_kind: EvidenceKind::Finding,
            evidence_id: FINDING_DNS,
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::High,
            rationale: "Shared TEST-NET address across apex and relay.".into(),
            provenance: Provenance::Analyst,
            created_at: t4,
        },
        HypothesisEvidence {
            id: HYP_EV_2,
            investigation_id: INVESTIGATION,
            hypothesis_id: HYP_A,
            evidence_kind: EvidenceKind::Entity,
            evidence_id: IP_SHARED,
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::Medium,
            rationale: "Shared anycast endpoint.".into(),
            provenance: Provenance::Analyst,
            created_at: t4,
        },
        HypothesisEvidence {
            id: HYP_EV_3,
            investigation_id: INVESTIGATION,
            hypothesis_id: HYP_B,
            evidence_kind: EvidenceKind::Finding,
            evidence_id: FINDING_DNS,
            stance: EvidenceStance::Refutes,
            weight: EvidenceWeight::Low,
            rationale: "Coincidence remains plausible for documentation ranges.".into(),
            provenance: Provenance::Analyst,
            created_at: t4,
        },
    ]
}

fn watch_rule(timestamp: Timestamp) -> WatchRule {
    WatchRule {
        id: WATCH,
        investigation_id: INVESTIGATION,
        name: "Domains in case".into(),
        severity: WatchSeverity::Medium,
        condition: WatchCondition::OqlMatchCount {
            query: "kind = domain".into(),
            min_matches: 1,
        },
        enabled: true,
        max_marking: Some(Marking::TlpAmber),
        created_at: timestamp,
        updated_at: timestamp,
    }
}

fn agent_run(timestamp: Timestamp) -> AgentRun {
    AgentRun {
        id: AGENT_RUN,
        investigation_id: INVESTIGATION,
        seq: 1,
        thread_id: AGENT_THREAD,
        page_id: Some(PAGE),
        agent_name: "showcase-agent".into(),
        program: "fixture".into(),
        args: vec!["--json".into()],
        question: "Propose a finding about shared PoP operators.".into(),
        response: "Suggested ADD_FINDING for shared operator lead.".into(),
        status: JobStatus::Succeeded,
        error: None,
        focus: Some("E-1".into()),
        context_artifact_id: None,
        job_id: None,
        model: Some("fixture".into()),
        cost_usd: None,
        created_at: timestamp,
        finished_at: Some(timestamp),
    }
}

fn pending_proposal(timestamp: Timestamp) -> Proposal {
    Proposal {
        id: PROPOSAL,
        investigation_id: INVESTIGATION,
        agent_run_id: AGENT_RUN,
        seq: 1,
        action: AgentAction::AddFinding {
            title: "Confirm shared operator across NYC and London PoPs".into(),
            details: "Pending HITL proposal for the Proposals queue.".into(),
            confidence: Some("low".into()),
            sources: vec![],
        },
        status: ProposalStatus::Pending,
        error: None,
        created_at: timestamp,
        decided_at: None,
        decided_by: None,
    }
}

fn audit(t0: Timestamp, t3: Timestamp, t4: Timestamp) -> Vec<AuditEntry> {
    let identity = actor();
    let mut first = AuditEntry {
        id: AUDIT_CASE,
        investigation_id: INVESTIGATION,
        seq: 1,
        kind: AuditKind::InvestigationCreated,
        actor: identity.user_id.clone(),
        machine: identity.machine_name.clone(),
        occurred_at: t0,
        summary: "Created Gotham Showcase".into(),
        details: Fields::new(),
        target_ids: Vec::new(),
        prev_hash: String::new(),
        hash: String::new(),
    };
    first.seal_with_prev("");
    let mut second = AuditEntry {
        id: AUDIT_HYP,
        investigation_id: INVESTIGATION,
        seq: 2,
        kind: AuditKind::HypothesisCreated,
        actor: identity.user_id.clone(),
        machine: identity.machine_name.clone(),
        occurred_at: t3,
        summary: "Seeded competing hypotheses".into(),
        details: Fields::new(),
        target_ids: vec![HYP_A, HYP_B],
        prev_hash: String::new(),
        hash: String::new(),
    };
    second.seal_with_prev(&first.hash);
    let mut third = AuditEntry {
        id: AUDIT_WATCH,
        investigation_id: INVESTIGATION,
        seq: 3,
        kind: AuditKind::WatchRuleCreated,
        actor: identity.user_id,
        machine: identity.machine_name,
        occurred_at: t4,
        summary: "Added passive domain watch".into(),
        details: Fields::new(),
        target_ids: vec![WATCH],
        prev_hash: String::new(),
        hash: String::new(),
    };
    third.seal_with_prev(&second.hash);
    vec![first, second, third]
}

/// Canonical apex domain id in the showcase snapshot.
pub fn gotham_domain_id() -> Uuid {
    DOMAIN_A
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        CollectorSnapshotFilter, LinkPredictOptions, build_geo_view, list_collector_snapshots,
        predict_missing_links, verify_audit_chain,
    };

    #[test]
    fn showcase_lights_geo_predict_ach_snapshots_watch_and_proposal() {
        let data = gotham_showcase_data();
        assert_eq!(data.investigation.name, "Gotham Showcase");
        assert!(data.entities.len() >= 10);
        assert!(data.hypotheses.len() >= 2);
        assert!(!data.hypothesis_evidence.is_empty());
        assert!(!data.watch_rules.is_empty());
        assert!(
            data.proposals
                .iter()
                .any(|proposal| proposal.status == ProposalStatus::Pending)
        );
        let geo = build_geo_view(&data);
        assert!(!geo.points.is_empty(), "geo points");
        assert!(!geo.arcs.is_empty(), "geo arcs");
        let snapshots = list_collector_snapshots(&data, &CollectorSnapshotFilter::default());
        assert!(snapshots.len() >= 2, "collector snapshots");
        let predict = predict_missing_links(&data, LinkPredictOptions::default()).expect("predict");
        assert!(
            !predict.predictions.is_empty(),
            "link prediction should surface shared-neighbor leads"
        );
        assert!(verify_audit_chain(&data.audit).valid);
    }

    #[test]
    #[ignore = "rewrite examples/gotham-showcase/investigation.osint.json from the builder"]
    fn write_checked_in_gotham_showcase_archive() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/gotham-showcase/investigation.osint.json");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        let json = serde_json::to_string_pretty(&gotham_showcase_manifest()).expect("json");
        std::fs::write(&path, format!("{json}\n")).expect("write");
    }
}
