//! Self-contained offline HTML dossier (zero external resources).

use super::escape::escape_html;
use super::{PreparedExport, entity_admiralty, marking_label, relationship_marking};
use crate::model::{Provenance, RedactionManifest, ach_matrix};

/// Renders a standalone HTML5 dossier with inline CSS only.
pub fn render_html_dossier(prepared: &PreparedExport) -> String {
    let data = &prepared.data;
    let analytics = &prepared.analytics;
    let investigation = &data.investigation;
    // Prefer investigation.updated_at so repeated exports stay byte-identical.
    let generated = investigation.updated_at.to_rfc3339();
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str(&format!(
        "<title>{} — Bastion dossier</title>\n",
        escape_html(&investigation.name)
    ));
    out.push_str("<style>\n");
    out.push_str(INLINE_CSS);
    out.push_str("\n</style>\n</head>\n<body>\n");
    out.push_str("<header class=\"case\">\n");
    out.push_str(&format!("<h1>{}</h1>\n", escape_html(&investigation.name)));
    out.push_str(&format!(
        "<p class=\"meta\"><span class=\"badge marking\">{}</span> <time>{}</time></p>\n",
        escape_html(marking_label(investigation.marking)),
        escape_html(&generated)
    ));
    if !investigation.description.trim().is_empty() {
        out.push_str(&format!(
            "<p class=\"summary\">{}</p>\n",
            escape_html(&investigation.description)
        ));
    }
    out.push_str("</header>\n");
    if let Some(manifest) = &prepared.redaction {
        write_redaction_banner(&mut out, manifest);
    }
    out.push_str("<section>\n<h2>Executive counts</h2>\n<ul class=\"counts\">\n");
    out.push_str(&format!(
        "<li>Entities: {}</li>\n<li>Relationships: {}</li>\n<li>Findings: {}</li>\n<li>Hypotheses: {}</li>\n<li>Sources: {}</li>\n",
        data.entities.len(),
        data.relationships.len(),
        data.findings.len(),
        data.hypotheses.len(),
        data.sources.len()
    ));
    out.push_str("</ul>\n</section>\n");

    out.push_str("<section>\n<h2>Entities</h2>\n");
    out.push_str("<table>\n<thead><tr><th>Kind</th><th>Value</th><th>Label</th><th>Provenance</th><th>Marking</th><th>Admiralty</th><th>PageRank</th><th>Betweenness</th><th>k-core</th><th>Community</th></tr></thead>\n<tbody>\n");
    for entity in &data.entities {
        let marking = investigation.marking.restrict(entity.marking());
        let admiralty = entity_admiralty(data, entity)
            .map(|rating| rating.as_str().to_string())
            .unwrap_or_else(|| "—".into());
        let pagerank = analytics.pagerank.get(&entity.id).copied().unwrap_or(0.0);
        let betweenness = analytics
            .betweenness
            .get(&entity.id)
            .copied()
            .unwrap_or(0.0);
        let k_core = analytics.k_core.get(&entity.id).copied().unwrap_or(0);
        let community = analytics.community.get(&entity.id).copied().unwrap_or(0);
        out.push_str("<tr>");
        out.push_str(&format!("<td>{}</td>", escape_html(entity.kind.label())));
        out.push_str(&format!("<td>{}</td>", escape_html(&entity.value)));
        out.push_str(&format!("<td>{}</td>", escape_html(entity.display_name())));
        out.push_str(&format!(
            "<td><span class=\"badge {}\">{}</span></td>",
            provenance_class(entity.provenance),
            escape_html(entity.provenance.badge())
        ));
        out.push_str(&format!("<td>{}</td>", escape_html(marking_label(marking))));
        out.push_str(&format!("<td>{}</td>", escape_html(&admiralty)));
        out.push_str(&format!("<td>{pagerank:.4}</td>"));
        out.push_str(&format!("<td>{betweenness:.4}</td>"));
        out.push_str(&format!("<td>{k_core}</td>"));
        out.push_str(&format!("<td>{community}</td>"));
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n</section>\n");

    out.push_str("<section>\n<h2>Relationships</h2>\n");
    out.push_str("<table>\n<thead><tr><th>From</th><th>Kind</th><th>To</th><th>Provenance</th><th>Marking</th><th>Confidence</th></tr></thead>\n<tbody>\n");
    for relationship in &data.relationships {
        let from = data
            .entities
            .iter()
            .find(|entity| entity.id == relationship.from_id)
            .map(|entity| entity.display_name())
            .unwrap_or("?");
        let to = data
            .entities
            .iter()
            .find(|entity| entity.id == relationship.to_id)
            .map(|entity| entity.display_name())
            .unwrap_or("?");
        let marking = relationship_marking(data, relationship);
        out.push_str("<tr>");
        out.push_str(&format!("<td>{}</td>", escape_html(from)));
        out.push_str(&format!("<td>{}</td>", escape_html(&relationship.kind)));
        out.push_str(&format!("<td>{}</td>", escape_html(to)));
        out.push_str(&format!(
            "<td>{}</td>",
            escape_html(relationship.provenance.badge())
        ));
        out.push_str(&format!("<td>{}</td>", escape_html(marking_label(marking))));
        out.push_str(&format!(
            "<td>{}</td>",
            escape_html(relationship.confidence.as_str())
        ));
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n</section>\n");

    out.push_str("<section>\n<h2>Findings</h2>\n");
    if data.findings.is_empty() {
        out.push_str("<p>None.</p>\n");
    } else {
        for finding in &data.findings {
            out.push_str("<article class=\"finding\">\n");
            out.push_str(&format!("<h3>{}</h3>\n", escape_html(&finding.title)));
            out.push_str(&format!(
                "<p class=\"meta\"><span class=\"badge {}\">{}</span> {} · {}</p>\n",
                provenance_class(finding.provenance),
                escape_html(finding.provenance.badge()),
                escape_html(marking_label(finding.marking)),
                finding
                    .admiralty
                    .map(|grade| escape_html(grade.as_str()))
                    .unwrap_or_else(|| "ungraded".into())
            ));
            if !finding.details.trim().is_empty() {
                out.push_str(&format!("<p>{}</p>\n", escape_html(&finding.details)));
            }
            out.push_str("</article>\n");
        }
    }
    out.push_str("</section>\n");

    if !data.hypotheses.is_empty() {
        out.push_str("<section>\n<h2>Hypotheses &amp; ACH</h2>\n");
        for hypothesis in &data.hypotheses {
            out.push_str(&format!(
                "<article class=\"hypothesis\"><h3>{}</h3><p>{}</p><p class=\"meta\">{} · {}</p></article>\n",
                escape_html(&hypothesis.title),
                escape_html(&hypothesis.statement),
                escape_html(hypothesis.status.as_str()),
                escape_html(marking_label(hypothesis.marking))
            ));
        }
        let matrix = ach_matrix(&data.hypotheses, &data.hypothesis_evidence);
        if !matrix.hypotheses.is_empty() {
            out.push_str("<h3>ACH ranking</h3>\n<ol>\n");
            for hypothesis in &matrix.hypotheses {
                out.push_str(&format!(
                    "<li>{} — inconsistency {}, support {} ({})</li>\n",
                    escape_html(&hypothesis.title),
                    hypothesis.inconsistency_score,
                    hypothesis.support_score,
                    escape_html(hypothesis.status.as_str())
                ));
            }
            out.push_str("</ol>\n");
        }
        let diagnostic: Vec<_> = matrix
            .evidence
            .iter()
            .filter(|row| row.diagnostic)
            .collect();
        if !diagnostic.is_empty() {
            out.push_str("<h3>Diagnostic evidence</h3>\n<ul>\n");
            for row in diagnostic {
                out.push_str(&format!(
                    "<li>{} {} — diagnosticity {}</li>\n",
                    escape_html(row.evidence_kind.as_str()),
                    escape_html(&row.evidence_id.to_string()),
                    row.diagnosticity_score
                ));
            }
            out.push_str("</ul>\n");
        }
        out.push_str("</section>\n");
    }

    if !data.notes.is_empty() {
        out.push_str("<section>\n<h2>Notes</h2>\n");
        for note in &data.notes {
            out.push_str(&format!(
                "<article class=\"note\"><p>{}</p><p class=\"meta\">{} · {}</p></article>\n",
                escape_html(&note.body),
                escape_html(note.provenance.badge()),
                escape_html(marking_label(note.marking))
            ));
        }
        out.push_str("</section>\n");
    }

    out.push_str("<section>\n<h2>Provenance &amp; sources</h2>\n");
    if data.sources.is_empty() {
        out.push_str("<p>No sources recorded.</p>\n");
    } else {
        out.push_str("<table>\n<thead><tr><th>Ref</th><th>Title</th><th>Provenance</th><th>Admiralty</th><th>URL</th></tr></thead>\n<tbody>\n");
        for source in &data.sources {
            out.push_str("<tr>");
            out.push_str(&format!(
                "<td>{}</td>",
                escape_html(&source.short_ref().to_string())
            ));
            out.push_str(&format!("<td>{}</td>", escape_html(&source.title)));
            out.push_str(&format!(
                "<td>{}</td>",
                escape_html(source.provenance.badge())
            ));
            out.push_str(&format!(
                "<td>{}</td>",
                source
                    .admiralty
                    .map(|grade| escape_html(grade.as_str()))
                    .unwrap_or_else(|| "—".into())
            ));
            out.push_str(&format!(
                "<td>{}</td>",
                source
                    .url
                    .as_deref()
                    .map(escape_html)
                    .unwrap_or_else(|| "—".into())
            ));
            out.push_str("</tr>\n");
        }
        out.push_str("</tbody></table>\n");
    }
    out.push_str("</section>\n");
    out.push_str(
        "<footer><p>Generated by Bastion. Offline dossier — no external resources.</p></footer>\n",
    );
    out.push_str("</body>\n</html>\n");
    out
}

fn write_redaction_banner(out: &mut String, manifest: &RedactionManifest) {
    out.push_str("<aside class=\"redaction\" role=\"status\">\n");
    out.push_str("<strong>Redaction notice</strong>\n");
    out.push_str(&format!(
        "<p>Released at marking ceiling <strong>{}</strong>. {} record(s) removed (counts only).</p>\n",
        escape_html(manifest.max_marking.label()),
        manifest.total_redacted
    ));
    out.push_str(&format!(
        "<p>entities={}, relationships={}, findings={}, notes={}, events={}, sources={}, hypotheses={}</p>\n",
        manifest.counts.entities,
        manifest.counts.relationships,
        manifest.counts.findings,
        manifest.counts.notes,
        manifest.counts.events,
        manifest.counts.sources,
        manifest.counts.hypotheses
    ));
    out.push_str("</aside>\n");
}

fn provenance_class(provenance: Provenance) -> &'static str {
    match provenance {
        Provenance::Collected => "col",
        Provenance::External => "ext",
        Provenance::Analyst => "anl",
        Provenance::Analytical => "anl",
        Provenance::Agent => "ai",
    }
}

const INLINE_CSS: &str = r#"
:root {
  --ink: #1a2332;
  --muted: #5a6a7a;
  --paper: #f7f4ef;
  --band: #e7eef5;
  --accent: #0b5fff;
  --warn: #8a5a00;
  --line: #c9d2dc;
  --badge: #dce7f5;
}
* { box-sizing: border-box; }
body {
  margin: 0 auto;
  max-width: 960px;
  padding: 2rem 1.25rem 3rem;
  font: 15px/1.5 "Segoe UI", "Helvetica Neue", sans-serif;
  color: var(--ink);
  background:
    linear-gradient(180deg, #eef3f8 0%, var(--paper) 28%, var(--paper) 100%);
}
h1 { font-size: 1.85rem; margin: 0 0 0.35rem; letter-spacing: -0.02em; }
h2 { font-size: 1.15rem; margin: 2rem 0 0.75rem; border-bottom: 1px solid var(--line); padding-bottom: 0.35rem; }
h3 { font-size: 1rem; margin: 0.85rem 0 0.35rem; }
.meta { color: var(--muted); margin: 0.25rem 0 0.75rem; }
.summary { max-width: 42rem; }
.badge {
  display: inline-block;
  padding: 0.1rem 0.45rem;
  background: var(--badge);
  border: 1px solid var(--line);
  font-size: 0.78rem;
  letter-spacing: 0.04em;
}
.badge.marking { background: #ffe8c7; color: var(--warn); }
.badge.ai { background: #f3e8ff; }
.counts { display: flex; flex-wrap: wrap; gap: 0.75rem 1.25rem; list-style: none; padding: 0; }
.counts li { background: var(--band); padding: 0.45rem 0.7rem; }
table { width: 100%; border-collapse: collapse; font-size: 0.92rem; }
th, td { text-align: left; padding: 0.4rem 0.45rem; border-bottom: 1px solid var(--line); vertical-align: top; }
th { color: var(--muted); font-weight: 600; }
.finding, .hypothesis, .note {
  margin: 0.75rem 0;
  padding: 0.65rem 0.75rem;
  background: #fff;
  border-left: 3px solid var(--accent);
}
.redaction {
  margin: 1rem 0;
  padding: 0.85rem 1rem;
  background: #fff4e5;
  border: 1px solid #e0b76a;
}
footer { margin-top: 2.5rem; color: var(--muted); font-size: 0.85rem; }
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{ExportOptions, prepare_export};
    use crate::model::{
        Entity, EntityKind, Fields, Finding, Investigation, InvestigationData, Marking, Note,
        OBJECT_MARKING_FIELD, Provenance, now,
    };
    use uuid::Uuid;

    #[test]
    fn html_is_offline_safe_and_escapes_xss() {
        let timestamp = now();
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::from_u128(1),
            name: "Case <script>".into(),
            description: "desc & co".into(),
            tags: Vec::new(),
            marking: Marking::TlpGreen,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities.push(Entity {
            id: Uuid::from_u128(2),
            investigation_id: data.investigation.id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "<img src=x onerror=alert(1)>".into(),
            label: "x\"y".into(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.notes.push(Note {
            id: Uuid::from_u128(3),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            body: "<svg onload=alert(1)>".into(),
            provenance: Provenance::Analyst,
            marking: Marking::TlpClear,
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.findings.push(Finding {
            id: Uuid::from_u128(4),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            title: "Finding <b>".into(),
            details: "details & \"quotes\"".into(),
            confidence: crate::model::Confidence::High,
            provenance: Provenance::Analyst,
            source_ids: Vec::new(),
            marking: Marking::TlpClear,
            admiralty: None,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let mut red_fields = Fields::new();
        red_fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities.push(Entity {
            id: Uuid::from_u128(5),
            investigation_id: data.investigation.id,
            seq: 2,
            kind: EntityKind::Domain,
            value: "secret-red.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: red_fields,
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        let prepared = prepare_export(
            &data,
            &ExportOptions {
                max_marking: Some(Marking::TlpGreen),
                as_of: None,
            },
        );
        let html = render_html_dossier(&prepared);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(!html.to_ascii_lowercase().contains("http://"));
        assert!(!html.to_ascii_lowercase().contains("https://"));
        assert!(!html.contains("cdn."));
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(html.contains("&lt;svg onload=alert(1)&gt;"));
        assert!(html.contains("Redaction notice"));
        assert!(!html.contains("secret-red.example"));
        assert!(html.contains("inline") || html.contains("<style>"));
    }
}
