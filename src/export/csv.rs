//! RFC 4180 CSV node/edge graph views.

use super::escape::escape_csv_field;
use super::{
    PreparedExport, confidence_weight, entity_admiralty, marking_label, relationship_marking,
};

const NODES_HEADER: &str =
    "id,kind,value,label,provenance,marking,admiralty,pagerank,betweenness,k_core,community";
const EDGES_HEADER: &str = "id,from_id,to_id,kind,provenance,marking,weight,confidence";

/// Renders the nodes CSV view.
pub fn render_csv_nodes(prepared: &PreparedExport) -> String {
    let data = &prepared.data;
    let analytics = &prepared.analytics;
    let mut out = String::from(NODES_HEADER);
    out.push('\n');
    for entity in &data.entities {
        let marking = data.investigation.marking.restrict(entity.marking());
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
        let row = [
            escape_csv_field(&entity.id.to_string()),
            escape_csv_field(entity.kind.as_str()),
            escape_csv_field(&entity.value),
            escape_csv_field(entity.display_name()),
            escape_csv_field(entity.provenance.badge()),
            escape_csv_field(marking_label(marking)),
            escape_csv_field(&admiralty),
            escape_csv_field(&format!("{pagerank:.8}")),
            escape_csv_field(&format!("{betweenness:.8}")),
            escape_csv_field(&k_core.to_string()),
            escape_csv_field(&community.to_string()),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Renders the edges CSV view.
pub fn render_csv_edges(prepared: &PreparedExport) -> String {
    let data = &prepared.data;
    let mut out = String::from(EDGES_HEADER);
    out.push('\n');
    for relationship in &data.relationships {
        let marking = relationship_marking(data, relationship);
        let weight = confidence_weight(relationship.confidence);
        let row = [
            escape_csv_field(&relationship.id.to_string()),
            escape_csv_field(&relationship.from_id.to_string()),
            escape_csv_field(&relationship.to_id.to_string()),
            escape_csv_field(&relationship.kind),
            escape_csv_field(relationship.provenance.badge()),
            escape_csv_field(marking_label(marking)),
            escape_csv_field(&format!("{weight:.4}")),
            escape_csv_field(relationship.confidence.as_str()),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{ExportOptions, prepare_export};
    use crate::model::{
        Confidence, Entity, EntityKind, Fields, Investigation, InvestigationData, Marking,
        Provenance, Relationship, now,
    };
    use uuid::Uuid;

    #[test]
    fn csv_escapes_commas_quotes_and_newlines() {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "c".into(),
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
            value: "a,b\"c\nd".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::External,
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
            kind: "mentions,x".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::High,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            valid_from: None,
            valid_to: None,
        });
        let prepared = prepare_export(&data, &ExportOptions::default());
        let nodes = render_csv_nodes(&prepared);
        assert!(nodes.contains("\"a,b\"\"c\nd\""));
        let edges = render_csv_edges(&prepared);
        assert!(edges.contains("\"mentions,x\""));
        assert!(edges.lines().next().unwrap().contains("weight"));
    }
}
