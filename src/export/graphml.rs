//! GraphML 1.0 exporter (Gephi / Maltego / yEd).

use super::escape::escape_xml;
use super::{
    PreparedExport, confidence_weight, entity_admiralty, marking_label, relationship_marking,
};
use crate::model::Marking;

/// Renders a GraphML 1.0 document for the prepared investigation graph.
pub fn render_graphml(prepared: &PreparedExport) -> String {
    let data = &prepared.data;
    let analytics = &prepared.analytics;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">\n");
    out.push_str("  <key id=\"n_kind\" for=\"node\" attr.name=\"kind\" attr.type=\"string\"/>\n");
    out.push_str("  <key id=\"n_value\" for=\"node\" attr.name=\"value\" attr.type=\"string\"/>\n");
    out.push_str("  <key id=\"n_label\" for=\"node\" attr.name=\"label\" attr.type=\"string\"/>\n");
    out.push_str(
        "  <key id=\"n_provenance\" for=\"node\" attr.name=\"provenance\" attr.type=\"string\"/>\n",
    );
    out.push_str(
        "  <key id=\"n_marking\" for=\"node\" attr.name=\"marking\" attr.type=\"string\"/>\n",
    );
    out.push_str(
        "  <key id=\"n_admiralty\" for=\"node\" attr.name=\"admiralty\" attr.type=\"string\"/>\n",
    );
    out.push_str(
        "  <key id=\"n_pagerank\" for=\"node\" attr.name=\"pagerank\" attr.type=\"double\"/>\n",
    );
    out.push_str(
        "  <key id=\"n_betweenness\" for=\"node\" attr.name=\"betweenness\" attr.type=\"double\"/>\n",
    );
    out.push_str("  <key id=\"n_k_core\" for=\"node\" attr.name=\"k_core\" attr.type=\"int\"/>\n");
    out.push_str(
        "  <key id=\"n_community\" for=\"node\" attr.name=\"community\" attr.type=\"int\"/>\n",
    );
    out.push_str("  <key id=\"e_kind\" for=\"edge\" attr.name=\"kind\" attr.type=\"string\"/>\n");
    out.push_str(
        "  <key id=\"e_provenance\" for=\"edge\" attr.name=\"provenance\" attr.type=\"string\"/>\n",
    );
    out.push_str(
        "  <key id=\"e_marking\" for=\"edge\" attr.name=\"marking\" attr.type=\"string\"/>\n",
    );
    out.push_str(
        "  <key id=\"e_weight\" for=\"edge\" attr.name=\"weight\" attr.type=\"double\"/>\n",
    );
    out.push_str("  <graph id=\"G\" edgedefault=\"directed\">\n");
    for entity in &data.entities {
        let node_id = escape_xml(&entity.id.to_string());
        let case_marking = data.investigation.marking.restrict(entity.marking());
        let admiralty = entity_admiralty(data, entity)
            .map(|rating| rating.as_str().to_string())
            .unwrap_or_default();
        let pagerank = analytics.pagerank.get(&entity.id).copied().unwrap_or(0.0);
        let betweenness = analytics
            .betweenness
            .get(&entity.id)
            .copied()
            .unwrap_or(0.0);
        let k_core = analytics.k_core.get(&entity.id).copied().unwrap_or(0);
        let community = analytics.community.get(&entity.id).copied().unwrap_or(0);
        out.push_str(&format!("    <node id=\"{node_id}\">\n"));
        push_data(&mut out, "n_kind", entity.kind.as_str());
        push_data(&mut out, "n_value", &entity.value);
        push_data(&mut out, "n_label", entity.display_name());
        push_data(&mut out, "n_provenance", entity.provenance.badge());
        push_data(&mut out, "n_marking", marking_label(case_marking));
        push_data(&mut out, "n_admiralty", &admiralty);
        push_data(&mut out, "n_pagerank", &format!("{pagerank:.8}"));
        push_data(&mut out, "n_betweenness", &format!("{betweenness:.8}"));
        push_data(&mut out, "n_k_core", &k_core.to_string());
        push_data(&mut out, "n_community", &community.to_string());
        out.push_str("    </node>\n");
    }
    for relationship in &data.relationships {
        let edge_id = escape_xml(&relationship.id.to_string());
        let source = escape_xml(&relationship.from_id.to_string());
        let target = escape_xml(&relationship.to_id.to_string());
        let marking = relationship_marking(data, relationship);
        let weight = confidence_weight(relationship.confidence);
        out.push_str(&format!(
            "    <edge id=\"{edge_id}\" source=\"{source}\" target=\"{target}\">\n"
        ));
        push_data(&mut out, "e_kind", &relationship.kind);
        push_data(&mut out, "e_provenance", relationship.provenance.badge());
        push_data(&mut out, "e_marking", marking_label(marking));
        push_data(&mut out, "e_weight", &format!("{weight:.4}"));
        out.push_str("    </edge>\n");
    }
    out.push_str("  </graph>\n");
    out.push_str("</graphml>\n");
    let _ = Marking::Unmarked;
    out
}

fn push_data(out: &mut String, key: &str, value: &str) {
    out.push_str(&format!(
        "      <data key=\"{}\">{}</data>\n",
        escape_xml(key),
        escape_xml(value)
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{ExportOptions, prepare_export};
    use crate::model::{
        Entity, EntityKind, Fields, Investigation, InvestigationData, Provenance, Relationship, now,
    };
    use uuid::Uuid;

    #[test]
    fn graphml_escapes_hostile_entity_values() {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "g".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities.push(Entity {
            id: Uuid::from_u128(2),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "<script>&\"'\x01evil.example".into(),
            label: "a<b".into(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.relationships.push(Relationship {
            id: Uuid::from_u128(3),
            investigation_id: data.investigation.id,
            seq: 1,
            from_id: Uuid::from_u128(2),
            to_id: Uuid::from_u128(2),
            kind: "mentions".into(),
            provenance: Provenance::Analyst,
            confidence: crate::model::Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            valid_from: None,
            valid_to: None,
        });
        let prepared = prepare_export(&data, &ExportOptions::default());
        let xml = render_graphml(&prepared);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("xmlns=\"http://graphml.graphdrawing.org/xmlns\""));
        assert!(xml.contains("&lt;script&gt;&amp;&quot;&apos;evil.example"));
        assert!(!xml.contains("<script>"));
        assert!(!xml.contains('\u{1}'));
        assert!(xml.contains("<key id=\"n_pagerank\""));
        assert!(xml.contains("<key id=\"e_weight\""));
    }
}
