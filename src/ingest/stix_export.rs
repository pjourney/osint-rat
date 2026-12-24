//! STIX 2.1 bundle export (complement of [`super::stix`] import).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::model::{
    Entity, EntityKind, Finding, InvestigationData, Marking, Note, RedactionManifest, Relationship,
    relation,
};

/// OASIS STIX 2.1 TLP:WHITE (TLP 2.0 CLEAR).
pub(crate) const TLP_WHITE_ID: &str = "marking-definition--613f2e26-407d-48c7-9eca-b8e91df99dc9";
/// OASIS STIX 2.1 TLP:GREEN.
pub(crate) const TLP_GREEN_ID: &str = "marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da";
/// OASIS STIX 2.1 TLP:AMBER.
pub(crate) const TLP_AMBER_ID: &str = "marking-definition--f88d31f6-486f-44da-b317-01333bde0b82";
/// OASIS STIX 2.1 TLP:RED.
pub(crate) const TLP_RED_ID: &str = "marking-definition--5e57c739-391a-4eb3-b6be-7d15ca92d5ed";

/// Namespace used to mint stable STIX IDs when a typed UUID is unavailable.
const STIX_NAMESPACE: Uuid = Uuid::from_bytes([
    0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
]);

/// Builds a STIX 2.1 bundle from an investigation snapshot.
pub fn export_stix_bundle(data: &InvestigationData) -> Value {
    export_stix_bundle_with_redaction(data, None)
}

/// Builds a STIX 2.1 bundle, optionally attaching a counts-only redaction manifest.
pub fn export_stix_bundle_with_redaction(
    data: &InvestigationData,
    redaction: Option<&RedactionManifest>,
) -> Value {
    let case = data.investigation.marking;
    let mut used_markings = BTreeSet::new();
    let mut objects = Vec::new();
    let mut id_map: Vec<(Uuid, String)> = Vec::new();
    let mut entities: Vec<&Entity> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
        .collect();
    entities.sort_by_key(|entity| entity.id);
    for entity in entities {
        if let Some((stix_id, object)) = entity_to_stix(entity, data, case, &mut used_markings) {
            id_map.push((entity.id, stix_id));
            objects.push(object);
        }
    }
    let mut findings: Vec<&Finding> = data.findings.iter().collect();
    findings.sort_by_key(|finding| finding.id);
    for finding in findings {
        objects.push(finding_to_report(
            finding,
            data,
            &id_map,
            case,
            &mut used_markings,
        ));
    }
    let mut notes: Vec<&Note> = data.notes.iter().collect();
    notes.sort_by_key(|note| note.id);
    for note in notes {
        objects.push(note_to_stix(note, case, &mut used_markings));
    }
    let mut events: Vec<&crate::model::Event> = data.events.iter().collect();
    events.sort_by_key(|event| event.id);
    for event in events {
        if let Some(object) = event_to_observed_data(event, data, case, &mut used_markings) {
            objects.push(object);
        }
    }
    let mut relationships: Vec<&Relationship> = data.relationships.iter().collect();
    relationships.sort_by_key(|relationship| relationship.id);
    for relationship in relationships {
        if let Some(object) = relationship_to_stix(relationship, data, &id_map, &mut used_markings)
        {
            objects.push(object);
        }
    }
    let mut bundle_objects: Vec<Value> = used_markings
        .into_iter()
        .filter_map(tlp_marking_definition)
        .collect();
    bundle_objects.extend(objects);
    bundle_objects.sort_by(|left, right| {
        let left_id = left.get("id").and_then(Value::as_str).unwrap_or("");
        let right_id = right.get("id").and_then(Value::as_str).unwrap_or("");
        left_id.cmp(right_id)
    });
    let mut bundle = json!({
        "type": "bundle",
        "id": format!("bundle--{}", data.investigation.id),
        "spec_version": "2.1",
        "objects": bundle_objects,
    });
    if !data.investigation.tags.is_empty() {
        bundle["x_osint_tags"] = json!(data.investigation.tags);
    }
    if let Some(manifest) = redaction {
        bundle["x_osint_redaction_manifest"] = redaction_manifest_json(manifest);
    }
    bundle
}

fn redaction_manifest_json(manifest: &RedactionManifest) -> Value {
    json!({
        "max_marking": manifest.max_marking.as_str(),
        "total_redacted": manifest.total_redacted,
        "counts": {
            "entities": manifest.counts.entities,
            "relationships": manifest.counts.relationships,
            "sources": manifest.counts.sources,
            "snapshots": manifest.counts.snapshots,
            "findings": manifest.counts.findings,
            "notes": manifest.counts.notes,
            "events": manifest.counts.events,
            "property_assertions": manifest.counts.property_assertions,
            "resolution_rejections": manifest.counts.resolution_rejections,
            "audit_entries": manifest.counts.audit_entries,
            "hypotheses": manifest.counts.hypotheses,
            "hypothesis_evidence": manifest.counts.hypothesis_evidence,
        }
    })
}

fn entity_to_stix(
    entity: &Entity,
    data: &InvestigationData,
    case: Marking,
    used: &mut BTreeSet<Marking>,
) -> Option<(String, Value)> {
    let created = entity.created_at.to_rfc3339();
    let object = match entity.kind {
        EntityKind::Domain | EntityKind::Hostname => {
            let stix_id = sco_id("domain-name", entity.id);
            let mut object = json!({
                "type": "domain-name",
                "spec_version": "2.1",
                "id": stix_id,
                "value": entity.value,
            });
            if entity.kind == EntityKind::Hostname {
                object["x_osint_kind"] = json!("hostname");
            }
            (stix_id, object)
        }
        EntityKind::Ip => {
            let type_name = if entity.value.contains(':') {
                "ipv6-addr"
            } else {
                "ipv4-addr"
            };
            let stix_id = sco_id(type_name, entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": type_name,
                    "spec_version": "2.1",
                    "id": stix_id,
                    "value": entity.value,
                }),
            )
        }
        EntityKind::Email => {
            let stix_id = sco_id("email-addr", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "email-addr",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "value": entity.value,
                }),
            )
        }
        EntityKind::Url | EntityKind::Repository => {
            let stix_id = sco_id("url", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "url",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "value": entity.value,
                }),
            )
        }
        EntityKind::Username => {
            let stix_id = sco_id("user-account", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "user-account",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "user_id": entity.value,
                }),
            )
        }
        EntityKind::Asn => {
            let number = entity
                .value
                .trim_start_matches(['A', 'S', 'a', 's'])
                .parse::<u64>()
                .unwrap_or(0);
            let stix_id = sco_id("autonomous-system", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "autonomous-system",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "number": number,
                    "name": entity.value,
                }),
            )
        }
        EntityKind::File => {
            let stix_id = sco_id("file", entity.id);
            let mut object = json!({
                "type": "file",
                "spec_version": "2.1",
                "id": stix_id,
                "name": entity.value,
            });
            if looks_like_hash(&entity.value) {
                object["hashes"] = hash_object(&entity.value);
                object["type"] = json!("artifact");
                object["id"] = json!(sco_id("artifact", entity.id));
                return Some(finalize_entity_object(
                    (sco_id("artifact", entity.id), object),
                    entity,
                    data,
                    case,
                    used,
                ));
            }
            (stix_id, object)
        }
        EntityKind::Certificate => {
            let stix_id = sco_id("x509-certificate", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "x509-certificate",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "hashes": { "SHA-256": entity.value },
                }),
            )
        }
        EntityKind::Person | EntityKind::Organization => {
            let stix_id = sdo_id("identity", entity.id);
            let class = if entity.kind == EntityKind::Person {
                "individual"
            } else {
                "organization"
            };
            (
                stix_id.clone(),
                json!({
                    "type": "identity",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "created": created,
                    "modified": entity.updated_at.to_rfc3339(),
                    "name": display_name(entity),
                    "identity_class": class,
                }),
            )
        }
        EntityKind::Location => {
            let stix_id = sdo_id("location", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "location",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "created": created,
                    "modified": entity.updated_at.to_rfc3339(),
                    "name": display_name(entity),
                }),
            )
        }
        EntityKind::Unknown if entity.fields.get("stix_type") == Some("malware") => {
            let stix_id = sdo_id("malware", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "malware",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "created": created,
                    "modified": entity.updated_at.to_rfc3339(),
                    "name": display_name(entity),
                    "is_family": false,
                }),
            )
        }
        EntityKind::Unknown | EntityKind::Phone | EntityKind::Other(_) => {
            let stix_id = sco_id("x-osint-entity", entity.id);
            (
                stix_id.clone(),
                json!({
                    "type": "x-osint-entity",
                    "spec_version": "2.1",
                    "id": stix_id,
                    "name": display_name(entity),
                    "value": entity.value,
                    "x_osint_kind": entity.kind.as_str(),
                }),
            )
        }
    };
    Some(finalize_entity_object(object, entity, data, case, used))
}

fn finalize_entity_object(
    mut object: (String, Value),
    entity: &Entity,
    data: &InvestigationData,
    case: Marking,
    used: &mut BTreeSet<Marking>,
) -> (String, Value) {
    object.1["x_osint_ref"] = json!(entity.short_ref().to_string());
    object.1["x_osint_provenance"] = json!(entity.provenance.badge());
    object.1["x_osint_kind"] = object
        .1
        .get("x_osint_kind")
        .cloned()
        .unwrap_or_else(|| json!(entity.kind.as_str()));
    if let Some(admiralty) = entity_admiralty(data, entity) {
        object.1["x_osint_admiralty"] = json!(admiralty);
    }
    if !entity.label.trim().is_empty() {
        object.1["x_osint_label"] = json!(entity.label);
    }
    attach_marking(&mut object.1, case.restrict(entity.marking()), used);
    object
}

fn entity_admiralty(data: &InvestigationData, entity: &Entity) -> Option<String> {
    data.property_assertions
        .iter()
        .filter(|assertion| assertion.entity_id == entity.id)
        .filter_map(|assertion| assertion.admiralty)
        .max_by_key(|rating| (rating.reliability.rank(), rating.credibility.rank()))
        .map(|rating| rating.as_str().to_string())
}

fn finding_to_report(
    finding: &Finding,
    data: &InvestigationData,
    ids: &[(Uuid, String)],
    case: Marking,
    used: &mut BTreeSet<Marking>,
) -> Value {
    let stix_id = sdo_id("report", finding.id);
    let mut object_refs: Vec<String> = Vec::new();
    for source_id in &finding.source_ids {
        for entity in data
            .entities
            .iter()
            .filter(|entity| entity.source_ids.contains(source_id))
        {
            if let Some(stix_id) = lookup(ids, entity.id)
                && !object_refs.contains(&stix_id)
            {
                object_refs.push(stix_id);
            }
        }
    }
    object_refs.sort();
    let mut object = json!({
        "type": "report",
        "spec_version": "2.1",
        "id": stix_id,
        "created": finding.created_at.to_rfc3339(),
        "modified": finding.updated_at.to_rfc3339(),
        "name": finding.title,
        "description": finding.details,
        "published": finding.created_at.to_rfc3339(),
        "report_types": ["threat-report"],
        "object_refs": object_refs,
        "x_osint_ref": finding.short_ref().to_string(),
        "x_osint_provenance": finding.provenance.badge(),
        "x_osint_confidence": finding.confidence.as_str(),
        "x_osint_source_ids": finding
            .source_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
    });
    if let Some(admiralty) = finding.admiralty {
        object["x_osint_admiralty"] = json!(admiralty.as_str());
    }
    attach_marking(
        &mut object,
        finding_effective_marking(finding, data, case),
        used,
    );
    object
}

fn note_to_stix(note: &Note, case: Marking, used: &mut BTreeSet<Marking>) -> Value {
    let stix_id = sdo_id("note", note.id);
    let mut object = json!({
        "type": "note",
        "spec_version": "2.1",
        "id": stix_id,
        "created": note.created_at.to_rfc3339(),
        "modified": note.updated_at.to_rfc3339(),
        "content": note.body,
        "x_osint_ref": note.short_ref().to_string(),
        "x_osint_provenance": note.provenance.badge(),
    });
    attach_marking(&mut object, case.restrict(note.marking), used);
    object
}

fn finding_effective_marking(
    finding: &Finding,
    data: &InvestigationData,
    case: Marking,
) -> Marking {
    let mut marking = case.restrict(finding.marking);
    for source_id in &finding.source_ids {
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

fn event_to_observed_data(
    event: &crate::model::Event,
    data: &InvestigationData,
    case: Marking,
    used: &mut BTreeSet<Marking>,
) -> Option<Value> {
    if event.entity_ids.is_empty() {
        return None;
    }
    let mut objects = Map::new();
    let mut nested_marking = case;
    for (index, entity_id) in event.entity_ids.iter().enumerate() {
        let Some(entity) = data.entities.iter().find(|entity| entity.id == *entity_id) else {
            continue;
        };
        nested_marking = nested_marking.restrict(entity.marking());
        if let Some((_, object)) = entity_to_stix(entity, data, case, used) {
            objects.insert(index.to_string(), object);
        }
    }
    if objects.is_empty() {
        return None;
    }
    let mut value = json!({
        "type": "observed-data",
        "spec_version": "2.1",
        "id": sdo_id("observed-data", event.id),
        "created": event.created_at.to_rfc3339(),
        "modified": event.created_at.to_rfc3339(),
        "first_observed": event.started_at.to_rfc3339(),
        "number_observed": 1,
        "objects": objects,
        "x_osint_ref": event.short_ref().to_string(),
    });
    if let Some(ended) = event.ended_at {
        value["last_observed"] = json!(ended.to_rfc3339());
    }
    attach_marking(&mut value, nested_marking, used);
    Some(value)
}

fn relationship_to_stix(
    relationship: &Relationship,
    data: &InvestigationData,
    ids: &[(Uuid, String)],
    used: &mut BTreeSet<Marking>,
) -> Option<Value> {
    let source_ref = lookup(ids, relationship.from_id)?;
    let target_ref = lookup(ids, relationship.to_id)?;
    let stix_type = export_relationship_type(&relationship.kind);
    let mut marking = data.investigation.marking;
    if let Some(from) = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.from_id)
    {
        marking = marking.restrict(from.marking());
    }
    if let Some(to) = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.to_id)
    {
        marking = marking.restrict(to.marking());
    }
    let mut object = json!({
        "type": "relationship",
        "spec_version": "2.1",
        "id": format!("relationship--{}", relationship.id),
        "created": relationship.created_at.to_rfc3339(),
        "modified": relationship.created_at.to_rfc3339(),
        "relationship_type": stix_type,
        "source_ref": source_ref,
        "target_ref": target_ref,
        "x_osint_relationship": relationship.kind,
        "x_osint_provenance": relationship.provenance.badge(),
        "x_osint_confidence": relationship.confidence.as_str(),
    });
    attach_marking(&mut object, marking, used);
    Some(object)
}

fn export_relationship_type(kind: &str) -> &'static str {
    match kind {
        relation::RESOLVES_TO => "resolves-to",
        relation::OPERATED_BY => "attributed-to",
        relation::ALIAS_OF => "variant-of",
        relation::REFERENCES => "based-on",
        _ => "related-to",
    }
}

fn attach_marking(object: &mut Value, marking: Marking, used: &mut BTreeSet<Marking>) {
    if marking == Marking::Unmarked {
        return;
    }
    used.insert(marking);
    object["object_marking_refs"] = json!([marking_definition_id(marking)]);
    object["x_osint_marking"] = json!(marking.as_str());
}

pub(crate) fn marking_definition_id(marking: Marking) -> String {
    match marking {
        Marking::Unmarked => String::new(),
        Marking::TlpClear => TLP_WHITE_ID.to_string(),
        Marking::TlpGreen => TLP_GREEN_ID.to_string(),
        Marking::TlpAmber => TLP_AMBER_ID.to_string(),
        Marking::TlpRed => TLP_RED_ID.to_string(),
        Marking::TlpAmberStrict => amber_strict_marking_id(),
    }
}

pub(crate) fn amber_strict_marking_id() -> String {
    format!(
        "marking-definition--{}",
        Uuid::new_v5(&STIX_NAMESPACE, b"tlp:amber+strict")
    )
}

pub(crate) fn marking_from_stix_id(id: &str) -> Option<Marking> {
    if id == TLP_WHITE_ID {
        Some(Marking::TlpClear)
    } else if id == TLP_GREEN_ID {
        Some(Marking::TlpGreen)
    } else if id == TLP_AMBER_ID {
        Some(Marking::TlpAmber)
    } else if id == TLP_RED_ID {
        Some(Marking::TlpRed)
    } else if id == amber_strict_marking_id() {
        Some(Marking::TlpAmberStrict)
    } else {
        None
    }
}

fn tlp_marking_definition(marking: Marking) -> Option<Value> {
    let created = "2017-01-20T00:00:00.000Z";
    Some(match marking {
        Marking::Unmarked => return None,
        Marking::TlpClear => json!({
            "type": "marking-definition",
            "spec_version": "2.1",
            "id": TLP_WHITE_ID,
            "created": created,
            "definition_type": "tlp",
            "name": "TLP:WHITE",
            "definition": { "tlp": "white" },
            "x_osint_marking": "tlp:clear",
        }),
        Marking::TlpGreen => json!({
            "type": "marking-definition",
            "spec_version": "2.1",
            "id": TLP_GREEN_ID,
            "created": created,
            "definition_type": "tlp",
            "name": "TLP:GREEN",
            "definition": { "tlp": "green" },
        }),
        Marking::TlpAmber => json!({
            "type": "marking-definition",
            "spec_version": "2.1",
            "id": TLP_AMBER_ID,
            "created": created,
            "definition_type": "tlp",
            "name": "TLP:AMBER",
            "definition": { "tlp": "amber" },
        }),
        Marking::TlpAmberStrict => json!({
            "type": "marking-definition",
            "spec_version": "2.1",
            "id": amber_strict_marking_id(),
            "created": "2020-11-04T00:00:00.000Z",
            "definition_type": "statement",
            "name": "TLP:AMBER+STRICT",
            "definition": { "statement": "TLP:AMBER+STRICT" },
            "x_osint_marking": "tlp:amber+strict",
        }),
        Marking::TlpRed => json!({
            "type": "marking-definition",
            "spec_version": "2.1",
            "id": TLP_RED_ID,
            "created": created,
            "definition_type": "tlp",
            "name": "TLP:RED",
            "definition": { "tlp": "red" },
        }),
    })
}

fn lookup(ids: &[(Uuid, String)], id: Uuid) -> Option<String> {
    ids.iter()
        .find(|(entity_id, _)| *entity_id == id)
        .map(|(_, stix_id)| stix_id.clone())
}

fn display_name(entity: &Entity) -> &str {
    if entity.label.trim().is_empty() {
        &entity.value
    } else {
        &entity.label
    }
}

fn sco_id(type_name: &str, entity_id: Uuid) -> String {
    format!("{type_name}--{entity_id}")
}

fn sdo_id(type_name: &str, record_id: Uuid) -> String {
    format!("{type_name}--{record_id}")
}

fn looks_like_hash(value: &str) -> bool {
    let trimmed = value.trim();
    let hex = trimmed.bytes().all(|byte| byte.is_ascii_hexdigit());
    hex && matches!(trimmed.len(), 32 | 40 | 64)
}

fn hash_object(value: &str) -> Value {
    match value.trim().len() {
        32 => json!({ "MD5": value.trim().to_ascii_lowercase() }),
        40 => json!({ "SHA-1": value.trim().to_ascii_lowercase() }),
        _ => json!({ "SHA-256": value.trim().to_ascii_lowercase() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::parse_stix;
    use crate::model::{
        AdmiraltyRating, Confidence, Entity, EntityKind, Finding, Investigation, InvestigationData,
        Marking, OBJECT_MARKING_FIELD, Provenance, now,
    };

    fn empty_data() -> InvestigationData {
        let timestamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::from_u128(42),
            name: "empty".into(),
            description: String::new(),
            tags: vec!["ops".into()],
            marking: Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        })
    }

    #[test]
    fn empty_investigation_exports_a_bundle() {
        let data = empty_data();
        let bundle = export_stix_bundle(&data);
        assert_eq!(bundle["type"], "bundle");
        assert_eq!(bundle["spec_version"], "2.1");
        assert_eq!(bundle["id"], format!("bundle--{}", data.investigation.id));
        assert_eq!(bundle["x_osint_tags"], json!(["ops"]));
        assert!(bundle["objects"].as_array().expect("objects").is_empty());
    }

    #[test]
    fn exported_report_preserves_provenance_and_admiralty() {
        let timestamp = now();
        let mut data = empty_data();
        let entity_id = Uuid::from_u128(7);
        data.entities.push(Entity {
            id: entity_id,
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "evil.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: crate::model::Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.findings.push(Finding {
            id: Uuid::from_u128(8),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "evil.example is cited".into(),
            details: "details".into(),
            confidence: Confidence::High,
            provenance: Provenance::Analyst,
            source_ids: Vec::new(),
            marking: Marking::TlpGreen,
            admiralty: Some(AdmiraltyRating::parse("B2").expect("B2")),
            created_at: timestamp,
            updated_at: timestamp,
        });
        let bundle = export_stix_bundle(&data);
        let objects = bundle["objects"].as_array().expect("objects");
        let domain = objects
            .iter()
            .find(|object| object["type"] == "domain-name")
            .expect("domain");
        assert_eq!(domain["id"], format!("domain-name--{entity_id}"));
        assert_eq!(domain["x_osint_provenance"], "COL");
        let report = objects
            .iter()
            .find(|object| object["type"] == "report")
            .expect("report");
        assert_eq!(report["x_osint_provenance"], "ANL");
        assert_eq!(report["x_osint_admiralty"], "B2");
        assert_eq!(report["spec_version"], "2.1");
        assert!(
            objects.iter().any(
                |object| object["id"] == TLP_GREEN_ID && object["type"] == "marking-definition"
            )
        );
    }

    #[test]
    fn exported_indicator_pattern_is_stix_importable() {
        let input = r#"{
          "type": "bundle",
          "spec_version": "2.1",
          "objects": [
            {"type": "indicator", "id": "indicator--1", "name": "bad domain",
             "pattern": "[domain-name:value = 'evil.example']",
             "pattern_type": "stix", "valid_from": "2024-01-01T00:00:00Z"}
          ]
        }"#;
        let actual = parse_stix(input, "round.json").expect("parse");
        assert!(
            actual
                .batch
                .entities
                .iter()
                .any(|entity| entity.key.value == "evil.example")
        );
    }

    #[test]
    fn tlp_red_entity_round_trips_with_oasis_marking_id() {
        let timestamp = now();
        let mut data = empty_data();
        let mut fields = crate::model::Fields::new();
        fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "secret.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        let bundle = export_stix_bundle(&data);
        let objects = bundle["objects"].as_array().expect("objects");
        let definition = objects
            .iter()
            .find(|object| object["id"] == TLP_RED_ID)
            .expect("oasis red marking-definition");
        assert_eq!(definition["definition"]["tlp"], "red");
        let domain = objects
            .iter()
            .find(|object| object["type"] == "domain-name")
            .expect("domain");
        assert_eq!(domain["object_marking_refs"][0], TLP_RED_ID);
        assert_eq!(domain["x_osint_marking"], "tlp:red");
        let json = serde_json::to_string(&bundle).expect("json");
        let report = parse_stix(&json, "red.json").expect("parse");
        let entity = report
            .batch
            .entities
            .iter()
            .find(|entity| entity.key.value == "secret.example")
            .expect("imported");
        assert_eq!(
            entity.fields.get(OBJECT_MARKING_FIELD),
            Some(Marking::TlpRed.as_str())
        );
    }

    #[test]
    fn amber_strict_is_not_collapsed_to_amber() {
        let timestamp = now();
        let mut data = empty_data();
        let mut fields = crate::model::Fields::new();
        fields.set(OBJECT_MARKING_FIELD, Marking::TlpAmberStrict.as_str());
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "strict.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        let bundle = export_stix_bundle(&data);
        let objects = bundle["objects"].as_array().expect("objects");
        let strict_id = amber_strict_marking_id();
        assert!(
            objects.iter().any(|object| object["id"] == strict_id
                && object["x_osint_marking"] == "tlp:amber+strict")
        );
        assert!(objects.iter().all(|object| object["id"] != TLP_AMBER_ID));
        let domain = objects
            .iter()
            .find(|object| object["type"] == "domain-name")
            .expect("domain");
        assert_eq!(domain["object_marking_refs"][0], strict_id);
        let json = serde_json::to_string(&bundle).expect("json");
        let report = parse_stix(&json, "strict.json").expect("parse");
        let entity = report
            .batch
            .entities
            .iter()
            .find(|entity| entity.key.value == "strict.example")
            .expect("imported");
        assert_eq!(
            entity.fields.get(OBJECT_MARKING_FIELD),
            Some(Marking::TlpAmberStrict.as_str())
        );
    }

    #[test]
    fn report_tlp_restricts_case_with_cited_entity_markings() {
        let timestamp = now();
        let mut data = empty_data();
        data.investigation.marking = Marking::TlpGreen;
        let source_id = Uuid::new_v4();
        let mut fields = crate::model::Fields::new();
        fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "secret.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields,
            source_ids: vec![source_id],
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.findings.push(Finding {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "secret.example is cited".into(),
            details: String::new(),
            confidence: Confidence::High,
            provenance: Provenance::Collected,
            source_ids: vec![source_id],
            marking: Marking::Unmarked,
            admiralty: None,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let bundle = export_stix_bundle(&data);
        let objects = bundle["objects"].as_array().expect("objects");
        let report = objects
            .iter()
            .find(|object| object["type"] == "report")
            .expect("report");
        assert_eq!(report["object_marking_refs"][0], TLP_RED_ID);
        assert_eq!(report["x_osint_marking"], "tlp:red");
        assert!(objects.iter().any(|object| object["id"] == TLP_RED_ID));
        assert!(objects.iter().all(|object| object["id"] != TLP_GREEN_ID));
    }

    #[test]
    fn relationship_refs_use_exported_entity_ids() {
        let timestamp = now();
        let mut data = empty_data();
        let from = Uuid::from_u128(1);
        let to = Uuid::from_u128(2);
        let rel = Uuid::from_u128(3);
        data.entities.push(Entity {
            id: from,
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "a.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: crate::model::Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities.push(Entity {
            id: to,
            investigation_id: data.investigation.id,
            seq: 2,
            kind: EntityKind::Ip,
            value: "203.0.113.9".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: crate::model::Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.relationships.push(Relationship {
            id: rel,
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: from,
            to_id: to,
            kind: relation::RESOLVES_TO.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            valid_from: None,
            valid_to: None,
        });
        let bundle = export_stix_bundle(&data);
        let objects = bundle["objects"].as_array().expect("objects");
        let edge = objects
            .iter()
            .find(|object| object["type"] == "relationship")
            .expect("relationship");
        assert_eq!(edge["id"], format!("relationship--{rel}"));
        assert_eq!(edge["source_ref"], format!("domain-name--{from}"));
        assert_eq!(edge["target_ref"], format!("ipv4-addr--{to}"));
        assert_eq!(edge["x_osint_provenance"], "COL");
    }
}
