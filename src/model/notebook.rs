//! Investigator Notebook & Live Evidence-Backed Dossier Composer.
//!
//! Pure citation resolution over [`InvestigationData`]. Callers apply bi-temporal
//! [`snapshot_as_of`] and marking-ceiling [`redact_investigation`] before rendering.
//! Above-ceiling citations never leak titles, values, kinds, or content. No SQLite.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, SubsecRound, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::common::{Provenance, Timestamp};
use super::custody_studio::sanitize_filename_slug;
use super::entity::Entity;
use super::finding::Finding;
use super::hypothesis::{Hypothesis, HypothesisEvidence};
use super::marking::Marking;
use super::redaction::{effective_marking, marking_from_fields, redact_investigation};
use super::relationship::Relationship;
use super::source::Source;
use super::temporal::{TemporalQuery, snapshot_as_of};
use super::workbench::REDACTED_CASE_NAME;
use super::workspace::InvestigationData;

/// Maximum notebook title length after trim.
pub const MAX_NOTEBOOK_TITLE_CHARS: usize = 200;
/// Maximum optional author length.
pub const MAX_NOTEBOOK_AUTHOR_CHARS: usize = 120;
/// Maximum executive summary size in bytes.
pub const MAX_NOTEBOOK_SUMMARY_BYTES: usize = 16 * 1024;
/// Maximum number of notebook sections.
pub const MAX_NOTEBOOK_SECTIONS: usize = 40;
/// Maximum serialized request payload.
pub const MAX_NOTEBOOK_PAYLOAD_BYTES: usize = 128 * 1024;

/// One authored notebook section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookSectionInput {
    pub id: String,
    pub heading: String,
    pub body: String,
}

/// Analyst-authored notebook document submitted for preview or export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookDocumentInput {
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub executive_summary: String,
    #[serde(default)]
    pub sections: Vec<NotebookSectionInput>,
    #[serde(default)]
    pub max_marking: Option<String>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub known_at: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
}

/// Validated notebook request with parsed ceiling, timestamps, and format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotebookRequest {
    pub title: String,
    pub author: Option<String>,
    pub executive_summary: String,
    pub sections: Vec<NotebookSectionInput>,
    pub max_marking: Option<Marking>,
    pub as_of: Option<Timestamp>,
    pub known_at: Option<Timestamp>,
    pub format: NotebookFormat,
}

/// Export / preview render format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotebookFormat {
    Markdown,
    Html,
    Json,
}

impl NotebookFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "markdown" | "md" => Ok(Self::Markdown),
            "html" | "htm" => Ok(Self::Html),
            "json" => Ok(Self::Json),
            other => Err(format!(
                "unknown notebook format {other:?}; use markdown, html, or json"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::Json => "json",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Markdown => "text/markdown; charset=utf-8",
            Self::Html => "text/html; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
        }
    }

    pub fn filename_extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

/// Citation token kind parsed from `[[kind:uuid]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotebookCitationKind {
    Entity,
    Evidence,
    Hypothesis,
    Link,
}

impl NotebookCitationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::Evidence => "evidence",
            Self::Hypothesis => "hypothesis",
            Self::Link => "link",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "entity" => Some(Self::Entity),
            "evidence" => Some(Self::Evidence),
            "hypothesis" => Some(Self::Hypothesis),
            "link" => Some(Self::Link),
            _ => None,
        }
    }
}

/// Resolution outcome for one unique citation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotebookCitationStatus {
    Resolved,
    Redacted,
    Unresolved,
}

impl NotebookCitationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::Redacted => "redacted",
            Self::Unresolved => "unresolved",
        }
    }
}

/// One unique citation after live resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCitation {
    pub index: u32,
    pub token: String,
    pub citation_kind: NotebookCitationKind,
    pub id: Uuid,
    pub status: NotebookCitationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_entity_id: Option<Uuid>,
}

/// Provenance mix across resolved citations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookProvenanceMix {
    pub collected: u32,
    pub extracted: u32,
    pub analyst: u32,
    pub ai: u32,
}

/// Aggregate citation counters for the integrity bar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookCitationSummary {
    pub resolved_count: u32,
    pub redacted_count: u32,
    pub unresolved_count: u32,
    pub provenance_mix: NotebookProvenanceMix,
    pub ai_citation_warning: bool,
}

/// One rendered notebook section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookRenderedSection {
    pub id: String,
    pub heading: String,
    pub rendered_body: String,
}

/// Read-only live preview payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookPreviewView {
    pub case_id: Uuid,
    pub case_name: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub effective_marking: Marking,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_marking: Option<Marking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_at: Option<Timestamp>,
    pub rendered_summary: String,
    pub rendered_sections: Vec<NotebookRenderedSection>,
    pub citations: Vec<ResolvedCitation>,
    pub citation_summary: NotebookCitationSummary,
    pub warnings: Vec<String>,
    pub sha256_preview: String,
}

/// Audited export payload returned to the client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookExportView {
    pub filename: String,
    pub mime_type: String,
    pub format: String,
    pub sha256: String,
    pub bytes: u64,
    pub effective_marking: Marking,
    pub citation_summary: NotebookCitationSummary,
    pub content: String,
}

/// Intermediate export before the audit row is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltNotebookExport {
    pub filename: String,
    pub mime_type: String,
    pub format: String,
    pub sha256: String,
    pub bytes: u64,
    pub effective_marking: Marking,
    pub citation_summary: NotebookCitationSummary,
    pub content: String,
    pub section_count: u32,
}

impl BuiltNotebookExport {
    pub fn into_view(self) -> NotebookExportView {
        NotebookExportView {
            filename: self.filename,
            mime_type: self.mime_type,
            format: self.format,
            sha256: self.sha256,
            bytes: self.bytes,
            effective_marking: self.effective_marking,
            citation_summary: self.citation_summary,
            content: self.content,
        }
    }
}

/// SHA-256 hex digest of UTF-8 payload bytes.
pub fn notebook_payload_sha256_hex(payload: &str) -> String {
    hex::encode(Sha256::digest(payload.as_bytes()))
}

/// Rejects a request whose serialized size exceeds [`MAX_NOTEBOOK_PAYLOAD_BYTES`].
pub fn enforce_notebook_payload_cap(byte_len: usize) -> Result<(), String> {
    if byte_len > MAX_NOTEBOOK_PAYLOAD_BYTES {
        return Err(format!(
            "notebook payload is {byte_len} bytes; maximum is {MAX_NOTEBOOK_PAYLOAD_BYTES} bytes"
        ));
    }
    Ok(())
}

/// Validates and normalizes a notebook document.
pub fn parse_notebook_request(input: NotebookDocumentInput) -> Result<NotebookRequest, String> {
    let encoded = serde_json::to_vec(&input).map_err(|error| error.to_string())?;
    enforce_notebook_payload_cap(encoded.len())?;
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err("notebook title is required".into());
    }
    if title.chars().count() > MAX_NOTEBOOK_TITLE_CHARS {
        return Err(format!(
            "notebook title exceeds {MAX_NOTEBOOK_TITLE_CHARS} characters"
        ));
    }
    let author = match input.author {
        Some(value) => {
            let trimmed = value.trim().to_string();
            if trimmed.chars().count() > MAX_NOTEBOOK_AUTHOR_CHARS {
                return Err(format!(
                    "notebook author exceeds {MAX_NOTEBOOK_AUTHOR_CHARS} characters"
                ));
            }
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
        None => None,
    };
    if input.executive_summary.len() > MAX_NOTEBOOK_SUMMARY_BYTES {
        return Err(format!(
            "executive summary exceeds {MAX_NOTEBOOK_SUMMARY_BYTES} bytes"
        ));
    }
    if input.sections.len() > MAX_NOTEBOOK_SECTIONS {
        return Err(format!("notebook exceeds {MAX_NOTEBOOK_SECTIONS} sections"));
    }
    let mut sections = Vec::with_capacity(input.sections.len());
    let mut seen_ids = HashSet::new();
    for section in input.sections {
        let id = section.id.trim().to_string();
        if id.is_empty() {
            return Err("notebook section id is required".into());
        }
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate notebook section id {id:?}"));
        }
        sections.push(NotebookSectionInput {
            id,
            heading: section.heading.trim().to_string(),
            body: section.body,
        });
    }
    let max_marking = match input.max_marking.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value) => {
            Some(Marking::parse(value).map_err(|error| format!("invalid max_marking: {error}"))?)
        }
    };
    let as_of = parse_optional_timestamp(input.as_of.as_deref(), "as_of")?;
    let known_at = parse_optional_timestamp(input.known_at.as_deref(), "known_at")?;
    if known_at.is_some() && as_of.is_none() {
        return Err("known_at requires as_of".into());
    }
    let format = NotebookFormat::parse(input.format.as_deref().unwrap_or("markdown"))?;
    Ok(NotebookRequest {
        title,
        author,
        executive_summary: input.executive_summary,
        sections,
        max_marking,
        as_of,
        known_at,
        format,
    })
}

fn parse_optional_timestamp(raw: Option<&str>, name: &str) -> Result<Option<Timestamp>, String> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => DateTime::parse_from_rfc3339(value)
            .map(|parsed| Some(parsed.with_timezone(&Utc).trunc_subsecs(3)))
            .map_err(|_| format!("invalid RFC3339 timestamp for {name}: {value:?}")),
    }
}

/// Builds a live TLP-redacted notebook preview. Zero writeback.
pub fn build_notebook_preview(
    data: &InvestigationData,
    request: &NotebookRequest,
) -> Result<NotebookPreviewView, String> {
    let composed = compose_notebook(data, request)?;
    let markdown = render_notebook_markdown(&composed);
    Ok(NotebookPreviewView {
        case_id: composed.case_id,
        case_name: composed.case_name,
        title: composed.title,
        author: composed.author,
        effective_marking: composed.effective_marking,
        max_marking: composed.max_marking,
        as_of: composed.as_of,
        known_at: composed.known_at,
        rendered_summary: composed.rendered_summary,
        rendered_sections: composed.rendered_sections,
        citations: composed.citations,
        citation_summary: composed.citation_summary,
        warnings: composed.warnings,
        sha256_preview: notebook_payload_sha256_hex(&markdown),
    })
}

/// Renders a deterministic export payload. Callers must append the audit row.
pub fn build_notebook_export(
    data: &InvestigationData,
    request: &NotebookRequest,
) -> Result<BuiltNotebookExport, String> {
    let composed = compose_notebook(data, request)?;
    let content = match request.format {
        NotebookFormat::Markdown => render_notebook_markdown(&composed),
        NotebookFormat::Html => render_notebook_html(&composed),
        NotebookFormat::Json => render_notebook_json(&composed)?,
    };
    let sha256 = notebook_payload_sha256_hex(&content);
    let filename = notebook_filename(&composed.case_name, request.format, composed.max_marking);
    Ok(BuiltNotebookExport {
        filename,
        mime_type: request.format.mime_type().to_string(),
        format: request.format.as_str().to_string(),
        sha256,
        bytes: content.len() as u64,
        effective_marking: composed.effective_marking,
        citation_summary: composed.citation_summary,
        content,
        section_count: composed.rendered_sections.len() as u32,
    })
}

fn notebook_filename(case_name: &str, format: NotebookFormat, ceiling: Option<Marking>) -> String {
    let slug = sanitize_filename_slug(case_name);
    match ceiling {
        Some(marking) => format!(
            "os-int-notebook-{slug}-{}.{}",
            marking.as_str().replace([':', '+'], "-"),
            format.filename_extension()
        ),
        None => format!("os-int-notebook-{slug}.{}", format.filename_extension()),
    }
}

#[derive(Clone, Debug)]
struct ComposedNotebook {
    case_id: Uuid,
    case_name: String,
    title: String,
    author: Option<String>,
    effective_marking: Marking,
    max_marking: Option<Marking>,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
    rendered_summary: String,
    rendered_sections: Vec<NotebookRenderedSection>,
    citations: Vec<ResolvedCitation>,
    citation_summary: NotebookCitationSummary,
    warnings: Vec<String>,
}

fn compose_notebook(
    data: &InvestigationData,
    request: &NotebookRequest,
) -> Result<ComposedNotebook, String> {
    let temporal = match request.as_of {
        Some(valid_at) => snapshot_as_of(data, TemporalQuery::new(valid_at, request.known_at)),
        None => data.clone(),
    };
    let as_of_filtered = filter_records_as_of(temporal, request.as_of, request.known_at);
    let redacted = match request.max_marking {
        Some(ceiling) => redact_investigation(&as_of_filtered, ceiling).0,
        None => as_of_filtered.clone(),
    };
    let case_exceeds = request
        .max_marking
        .is_some_and(|ceiling| data.investigation.marking.exceeds(ceiling));
    let case_name = if case_exceeds {
        REDACTED_CASE_NAME.to_string()
    } else {
        data.investigation.name.clone()
    };
    let effective = match request.max_marking {
        Some(ceiling) if data.investigation.marking.exceeds(ceiling) => ceiling,
        _ => data.investigation.marking,
    };

    let mut tokens = Vec::new();
    collect_tokens(&request.executive_summary, &mut tokens);
    for section in &request.sections {
        collect_tokens(&section.body, &mut tokens);
    }

    let mut citations = Vec::new();
    let mut index_by_key: HashMap<(NotebookCitationKind, Uuid), u32> = HashMap::new();
    for token in &tokens {
        let key = (token.kind, token.id);
        if index_by_key.contains_key(&key) {
            continue;
        }
        let index = (citations.len() as u32) + 1;
        index_by_key.insert(key, index);
        citations.push(resolve_citation(
            index,
            token,
            &as_of_filtered,
            &redacted,
            request.max_marking,
        ));
    }

    let rendered_summary =
        render_cited_text(&request.executive_summary, &citations, request.max_marking);
    let mut rendered_sections = Vec::with_capacity(request.sections.len());
    for section in &request.sections {
        rendered_sections.push(NotebookRenderedSection {
            id: section.id.clone(),
            heading: section.heading.clone(),
            rendered_body: render_cited_text(&section.body, &citations, request.max_marking),
        });
    }

    let citation_summary = summarize_citations(&citations);
    let mut warnings = Vec::new();
    if citation_summary.unresolved_count > 0 {
        warnings.push(format!(
            "{} citation(s) could not be resolved against the current case snapshot",
            citation_summary.unresolved_count
        ));
    }
    if citation_summary.redacted_count > 0 {
        warnings.push(format!(
            "{} citation(s) exceed the marking ceiling and were redacted",
            citation_summary.redacted_count
        ));
    }
    if citation_summary.ai_citation_warning {
        warnings.push("Contains AI-inferred citations — review before release".into());
    }
    if case_exceeds {
        warnings
            .push("Case marking exceeds the requested ceiling; the case name is withheld".into());
    }

    Ok(ComposedNotebook {
        case_id: data.investigation.id,
        case_name,
        title: request.title.clone(),
        author: request.author.clone(),
        effective_marking: effective,
        max_marking: request.max_marking,
        as_of: request.as_of,
        known_at: request.known_at,
        rendered_summary,
        rendered_sections,
        citations,
        citation_summary,
        warnings,
    })
}

fn filter_records_as_of(
    mut data: InvestigationData,
    as_of: Option<Timestamp>,
    known_at: Option<Timestamp>,
) -> InvestigationData {
    let cutoff = known_at.or(as_of);
    let Some(cutoff) = cutoff else {
        return data;
    };
    data.entities.retain(|item| item.created_at <= cutoff);
    data.sources.retain(|item| item.retrieved_at <= cutoff);
    data.findings.retain(|item| item.created_at <= cutoff);
    data.hypotheses.retain(|item| item.created_at <= cutoff);
    data.hypothesis_evidence
        .retain(|item| item.created_at <= cutoff);
    data.relationships.retain(|item| item.created_at <= cutoff);
    let entity_ids: HashSet<Uuid> = data.entities.iter().map(|item| item.id).collect();
    data.relationships
        .retain(|item| entity_ids.contains(&item.from_id) && entity_ids.contains(&item.to_id));
    data
}

#[derive(Clone, Debug)]
struct ParsedToken {
    kind: NotebookCitationKind,
    id: Uuid,
    raw: String,
}

fn collect_tokens(text: &str, out: &mut Vec<ParsedToken>) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 4 < bytes.len() {
        if bytes[i] == b'['
            && bytes[i + 1] == b'['
            && let Some((token, consumed)) = parse_token_at(&text[i..])
        {
            out.push(token);
            i += consumed;
            continue;
        }
        i += 1;
    }
}

fn parse_token_at(text: &str) -> Option<(ParsedToken, usize)> {
    let rest = text.strip_prefix("[[")?;
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (kind_raw, id_raw) = inner.split_once(':')?;
    let kind = NotebookCitationKind::parse(kind_raw.trim())?;
    let id = Uuid::parse_str(id_raw.trim()).ok()?;
    let consumed = 2 + end + 2;
    Some((
        ParsedToken {
            kind,
            id,
            raw: format!("[[{}:{}]]", kind.as_str(), id),
        },
        consumed,
    ))
}

#[derive(Clone, Debug)]
struct CitationHit {
    label: String,
    object_kind: String,
    provenance: Provenance,
    marking: Marking,
    admiralty: Option<AdmiraltyRating>,
    focus_entity_id: Option<Uuid>,
}

fn resolve_citation(
    index: u32,
    token: &ParsedToken,
    as_of_view: &InvestigationData,
    redacted_view: &InvestigationData,
    ceiling: Option<Marking>,
) -> ResolvedCitation {
    if let Some(hit) = lookup_citation(redacted_view, token.kind, token.id) {
        return ResolvedCitation {
            index,
            token: token.raw.clone(),
            citation_kind: token.kind,
            id: token.id,
            status: NotebookCitationStatus::Resolved,
            label: Some(hit.label),
            object_kind: Some(hit.object_kind),
            provenance: Some(hit.provenance.badge().to_string()),
            marking: Some(hit.marking),
            admiralty: hit.admiralty.map(|rating| rating.as_str().to_string()),
            focus_entity_id: hit.focus_entity_id,
        };
    }
    if lookup_citation(as_of_view, token.kind, token.id).is_some() {
        return ResolvedCitation {
            index,
            token: token.raw.clone(),
            citation_kind: token.kind,
            id: token.id,
            status: NotebookCitationStatus::Redacted,
            label: None,
            object_kind: None,
            provenance: None,
            marking: ceiling,
            admiralty: None,
            focus_entity_id: None,
        };
    }
    ResolvedCitation {
        index,
        token: token.raw.clone(),
        citation_kind: token.kind,
        id: token.id,
        status: NotebookCitationStatus::Unresolved,
        label: None,
        object_kind: None,
        provenance: None,
        marking: None,
        admiralty: None,
        focus_entity_id: None,
    }
}

fn lookup_citation(
    data: &InvestigationData,
    kind: NotebookCitationKind,
    id: Uuid,
) -> Option<CitationHit> {
    match kind {
        NotebookCitationKind::Entity => data
            .entities
            .iter()
            .find(|entity| entity.id == id)
            .map(|entity| entity_hit(data, entity)),
        NotebookCitationKind::Evidence => lookup_evidence(data, id),
        NotebookCitationKind::Hypothesis => data
            .hypotheses
            .iter()
            .find(|hypothesis| hypothesis.id == id)
            .map(|hypothesis| hypothesis_hit(data, hypothesis)),
        NotebookCitationKind::Link => data
            .relationships
            .iter()
            .find(|relationship| relationship.id == id)
            .map(|relationship| link_hit(data, relationship)),
    }
}

fn entity_hit(data: &InvestigationData, entity: &Entity) -> CitationHit {
    CitationHit {
        label: entity.display_name().to_string(),
        object_kind: entity.kind.as_str().to_string(),
        provenance: entity.provenance,
        marking: effective_marking(data.investigation.marking, entity.marking()),
        admiralty: None,
        focus_entity_id: Some(entity.id),
    }
}

fn lookup_evidence(data: &InvestigationData, id: Uuid) -> Option<CitationHit> {
    if let Some(finding) = data.findings.iter().find(|finding| finding.id == id) {
        return Some(finding_hit(data, finding));
    }
    if let Some(source) = data.sources.iter().find(|source| source.id == id) {
        return Some(source_hit(data, source));
    }
    data.hypothesis_evidence
        .iter()
        .find(|link| link.id == id)
        .map(|link| hypothesis_evidence_hit(data, link))
}

fn finding_hit(data: &InvestigationData, finding: &Finding) -> CitationHit {
    CitationHit {
        label: finding.title.clone(),
        object_kind: "finding".into(),
        provenance: finding.provenance,
        marking: effective_marking(data.investigation.marking, finding.marking),
        admiralty: finding.admiralty,
        focus_entity_id: None,
    }
}

fn source_hit(data: &InvestigationData, source: &Source) -> CitationHit {
    CitationHit {
        label: source.title.clone(),
        object_kind: source.kind.as_str().to_string(),
        provenance: source.provenance,
        marking: effective_marking(
            data.investigation.marking,
            marking_from_fields(&source.fields),
        ),
        admiralty: source.admiralty,
        focus_entity_id: None,
    }
}

fn hypothesis_hit(data: &InvestigationData, hypothesis: &Hypothesis) -> CitationHit {
    CitationHit {
        label: hypothesis.title.clone(),
        object_kind: "hypothesis".into(),
        provenance: hypothesis.provenance,
        marking: effective_marking(data.investigation.marking, hypothesis.marking),
        admiralty: None,
        focus_entity_id: None,
    }
}

fn hypothesis_evidence_hit(data: &InvestigationData, link: &HypothesisEvidence) -> CitationHit {
    let label = if link.rationale.trim().is_empty() {
        format!(
            "ACH {} {}",
            link.evidence_kind.as_str(),
            link.stance.as_str()
        )
    } else {
        link.rationale.clone()
    };
    CitationHit {
        label,
        object_kind: "hypothesis_evidence".into(),
        provenance: link.provenance,
        marking: data.investigation.marking,
        admiralty: None,
        focus_entity_id: match link.evidence_kind {
            super::hypothesis::EvidenceKind::Entity => Some(link.evidence_id),
            _ => None,
        },
    }
}

fn link_hit(data: &InvestigationData, relationship: &Relationship) -> CitationHit {
    let from = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.from_id)
        .map(Entity::display_name)
        .unwrap_or("entity");
    let to = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.to_id)
        .map(Entity::display_name)
        .unwrap_or("entity");
    CitationHit {
        label: format!("{from} {} {to}", relationship.kind),
        object_kind: relationship.kind.clone(),
        provenance: relationship.provenance,
        marking: data.investigation.marking,
        admiralty: None,
        focus_entity_id: Some(relationship.from_id),
    }
}

fn render_cited_text(
    text: &str,
    citations: &[ResolvedCitation],
    ceiling: Option<Marking>,
) -> String {
    let mut by_key: BTreeMap<(NotebookCitationKind, Uuid), &ResolvedCitation> = BTreeMap::new();
    for citation in citations {
        by_key.insert((citation.citation_kind, citation.id), citation);
    }
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 4 < bytes.len()
            && bytes[i] == b'['
            && bytes[i + 1] == b'['
            && let Some((token, consumed)) = parse_token_at(&text[i..])
            && let Some(citation) = by_key.get(&(token.kind, token.id))
        {
            out.push_str(&citation_marker(citation, ceiling));
            i += consumed;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn citation_marker(citation: &ResolvedCitation, ceiling: Option<Marking>) -> String {
    match citation.status {
        NotebookCitationStatus::Resolved => {
            let label = citation.label.as_deref().unwrap_or("cited object");
            let provenance = citation.provenance.as_deref().unwrap_or("ANL");
            format!("[#{}: {label} ({provenance})]", citation.index)
        }
        NotebookCitationStatus::Redacted => {
            let marking = ceiling
                .or(citation.marking)
                .map(Marking::as_str)
                .unwrap_or("requested");
            format!("[REDACTED: exceeds {marking} ceiling]")
        }
        NotebookCitationStatus::Unresolved => {
            format!("[UNRESOLVED: {}]", citation.token)
        }
    }
}

fn summarize_citations(citations: &[ResolvedCitation]) -> NotebookCitationSummary {
    let mut summary = NotebookCitationSummary::default();
    for citation in citations {
        match citation.status {
            NotebookCitationStatus::Resolved => {
                summary.resolved_count += 1;
                match citation.provenance.as_deref() {
                    Some("COL") => summary.provenance_mix.collected += 1,
                    Some("EXT") => summary.provenance_mix.extracted += 1,
                    Some("AI") => {
                        summary.provenance_mix.ai += 1;
                        summary.ai_citation_warning = true;
                    }
                    _ => summary.provenance_mix.analyst += 1,
                }
            }
            NotebookCitationStatus::Redacted => summary.redacted_count += 1,
            NotebookCitationStatus::Unresolved => summary.unresolved_count += 1,
        }
    }
    summary
}

fn render_notebook_markdown(view: &ComposedNotebook) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", view.title));
    out.push_str(&format!(
        "Classification: {}\n",
        view.effective_marking.as_str()
    ));
    out.push_str(&format!("Case: {}\n", view.case_name));
    if let Some(author) = &view.author {
        out.push_str(&format!("Author: {author}\n"));
    }
    if let Some(as_of) = view.as_of {
        out.push_str(&format!("As of: {}\n", as_of.to_rfc3339()));
    }
    if let Some(known_at) = view.known_at {
        out.push_str(&format!("Known at: {}\n", known_at.to_rfc3339()));
    }
    out.push('\n');
    out.push_str("## Executive Summary\n\n");
    out.push_str(&view.rendered_summary);
    if !view.rendered_summary.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    for section in &view.rendered_sections {
        let heading = if section.heading.is_empty() {
            "Section"
        } else {
            section.heading.as_str()
        };
        out.push_str(&format!("## {heading}\n\n"));
        out.push_str(&section.rendered_body);
        if !section.rendered_body.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str("## Evidence & Citation Footnotes\n\n");
    if view.citations.is_empty() {
        out.push_str("No citations.\n");
    } else {
        for citation in &view.citations {
            out.push_str(&format!(
                "{}. {}\n",
                citation.index,
                footnote_line(citation)
            ));
        }
    }
    if !view.warnings.is_empty() {
        out.push_str("\n## Warnings\n\n");
        for warning in &view.warnings {
            out.push_str(&format!("- {warning}\n"));
        }
    }
    out
}

fn footnote_line(citation: &ResolvedCitation) -> String {
    match citation.status {
        NotebookCitationStatus::Resolved => {
            let mut parts = vec![
                citation
                    .label
                    .clone()
                    .unwrap_or_else(|| "cited object".into()),
                citation.provenance.clone().unwrap_or_else(|| "ANL".into()),
            ];
            if let Some(kind) = &citation.object_kind {
                parts.push(kind.clone());
            }
            if let Some(marking) = citation.marking {
                parts.push(marking.as_str().to_string());
            }
            if let Some(admiralty) = &citation.admiralty {
                parts.push(admiralty.clone());
            }
            parts.join(" · ")
        }
        NotebookCitationStatus::Redacted => citation_marker(citation, citation.marking),
        NotebookCitationStatus::Unresolved => citation_marker(citation, None),
    }
}

fn render_notebook_html(view: &ComposedNotebook) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str(&format!("<title>{}</title>\n", escape_html(&view.title)));
    out.push_str("<style>\n");
    out.push_str("body{font-family:Georgia,serif;margin:2rem;color:#122;background:#fff;}\n");
    out.push_str(".banner{border:1px solid #345;padding:.5rem 1rem;text-transform:uppercase;letter-spacing:.12em;font-size:.75rem;}\n");
    out.push_str(".chip{display:inline-block;border:1px solid #89a;border-radius:2px;padding:0 .35rem;margin:0 .15rem;font-family:ui-monospace,monospace;font-size:.8rem;}\n");
    out.push_str(
        ".redacted{color:#8a1c1c;font-weight:700;}\n.unresolved{color:#8a5a00;font-weight:700;}\n",
    );
    out.push_str("table{border-collapse:collapse;width:100%;}td,th{border:1px solid #ccd;padding:.35rem .5rem;text-align:left;}\n");
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str(&format!(
        "<div class=\"banner\">Classification: {}</div>\n",
        escape_html(view.effective_marking.as_str())
    ));
    out.push_str(&format!("<h1>{}</h1>\n", escape_html(&view.title)));
    out.push_str(&format!("<p>Case: {}</p>\n", escape_html(&view.case_name)));
    if let Some(author) = &view.author {
        out.push_str(&format!("<p>Author: {}</p>\n", escape_html(author)));
    }
    out.push_str("<h2>Executive Summary</h2>\n");
    out.push_str(&html_paragraphs(&view.rendered_summary));
    for section in &view.rendered_sections {
        let heading = if section.heading.is_empty() {
            "Section"
        } else {
            section.heading.as_str()
        };
        out.push_str(&format!("<h2>{}</h2>\n", escape_html(heading)));
        out.push_str(&html_paragraphs(&section.rendered_body));
    }
    out.push_str("<h2>Evidence &amp; Citation Footnotes</h2>\n<table>\n<thead><tr><th>#</th><th>Citation</th><th>Status</th></tr></thead>\n<tbody>\n");
    for citation in &view.citations {
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            citation.index,
            escape_html(&footnote_line(citation)),
            escape_html(citation.status.as_str())
        ));
    }
    out.push_str("</tbody>\n</table>\n");
    if !view.warnings.is_empty() {
        out.push_str("<h2>Warnings</h2>\n<ul>\n");
        for warning in &view.warnings {
            out.push_str(&format!("<li>{}</li>\n", escape_html(warning)));
        }
        out.push_str("</ul>\n");
    }
    out.push_str(
        "<footer><p>Generated by Bastion. Offline notebook — no external resources.</p></footer>\n",
    );
    out.push_str("</body>\n</html>\n");
    out
}

fn html_paragraphs(text: &str) -> String {
    let escaped = escape_html(text);
    let mut out = String::new();
    for paragraph in escaped.split("\n\n") {
        let trimmed = paragraph.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push_str("<p>");
        out.push_str(&trimmed.replace('\n', "<br>\n"));
        out.push_str("</p>\n");
    }
    if out.is_empty() {
        out.push_str("<p></p>\n");
    }
    out
}

fn render_notebook_json(view: &ComposedNotebook) -> Result<String, String> {
    let payload = NotebookPreviewView {
        case_id: view.case_id,
        case_name: view.case_name.clone(),
        title: view.title.clone(),
        author: view.author.clone(),
        effective_marking: view.effective_marking,
        max_marking: view.max_marking,
        as_of: view.as_of,
        known_at: view.known_at,
        rendered_summary: view.rendered_summary.clone(),
        rendered_sections: view.rendered_sections.clone(),
        citations: view.citations.clone(),
        citation_summary: view.citation_summary.clone(),
        warnings: view.warnings.clone(),
        sha256_preview: notebook_payload_sha256_hex(&render_notebook_markdown(view)),
    };
    serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Confidence, EntityKind, Fields, Investigation, Relationship, SourceKind};

    fn ts(secs: i64) -> Timestamp {
        Timestamp::from_timestamp(secs, 0).expect("timestamp")
    }

    fn sample_case() -> InvestigationData {
        let investigation_id = Uuid::from_u128(7);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Notebook Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpGreen,
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        });
        let mut clear = Entity {
            id: Uuid::from_u128(11),
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "clear.example".into(),
            label: "Clear host".into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        };
        clear.fields.push("marking", "tlp:clear");
        let mut red = Entity {
            id: Uuid::from_u128(12),
            investigation_id,
            seq: 2,
            kind: EntityKind::Domain,
            value: "secret-red.example".into(),
            label: "Secret Red Host".into(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        };
        red.fields.push("marking", "tlp:red");
        let ai = Entity {
            id: Uuid::from_u128(13),
            investigation_id,
            seq: 3,
            kind: EntityKind::Username,
            value: "inferred-actor".into(),
            label: "Inferred actor".into(),
            notes: String::new(),
            provenance: Provenance::Agent,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        };
        data.entities.extend([clear, red, ai]);
        data.findings.push(Finding {
            id: Uuid::from_u128(21),
            investigation_id,
            seq: 1,
            page_id: None,
            title: "Collected DNS observation".into(),
            details: "A record present".into(),
            confidence: Confidence::High,
            provenance: Provenance::Collected,
            source_ids: Vec::new(),
            marking: Marking::TlpClear,
            admiralty: AdmiraltyRating::parse("A1").ok(),
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        });
        data.sources.push(Source {
            id: Uuid::from_u128(22),
            investigation_id,
            seq: 1,
            kind: SourceKind::Dns,
            title: "DNS lookup".into(),
            url: None,
            retrieved_at: ts(1_700_000_000),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: AdmiraltyRating::parse("B2").ok(),
        });
        data.hypotheses.push(Hypothesis {
            id: Uuid::from_u128(31),
            investigation_id,
            seq: 1,
            title: "Actor controls clear.example".into(),
            statement: String::new(),
            status: crate::model::HypothesisStatus::Open,
            marking: Marking::TlpGreen,
            provenance: Provenance::Analyst,
            created_at: ts(1_700_000_000),
            updated_at: ts(1_700_000_000),
        });
        data.relationships.push(Relationship {
            id: Uuid::from_u128(41),
            investigation_id,
            seq: 1,
            from_id: Uuid::from_u128(11),
            to_id: Uuid::from_u128(13),
            kind: "associated_with".into(),
            provenance: Provenance::Analytical,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: ts(1_700_000_100),
            valid_from: Some(ts(1_700_000_100)),
            valid_to: None,
        });
        data
    }

    fn request_with_body(body: &str) -> NotebookRequest {
        parse_notebook_request(NotebookDocumentInput {
            title: "Working notes".into(),
            author: Some("Analyst".into()),
            executive_summary: body.into(),
            sections: vec![NotebookSectionInput {
                id: "s1".into(),
                heading: "Assessment".into(),
                body: body.into(),
            }],
            max_marking: Some("tlp:green".into()),
            as_of: None,
            known_at: None,
            format: Some("markdown".into()),
        })
        .expect("request")
    }

    #[test]
    fn parse_rejects_blank_title_and_known_at_without_as_of() {
        let blank = parse_notebook_request(NotebookDocumentInput {
            title: "   ".into(),
            author: None,
            executive_summary: String::new(),
            sections: Vec::new(),
            max_marking: None,
            as_of: None,
            known_at: None,
            format: None,
        })
        .expect_err("blank title");
        assert!(blank.contains("title"), "{blank}");
        let known = parse_notebook_request(NotebookDocumentInput {
            title: "Notes".into(),
            author: None,
            executive_summary: String::new(),
            sections: Vec::new(),
            max_marking: None,
            as_of: None,
            known_at: Some("2024-01-01T00:00:00Z".into()),
            format: None,
        })
        .expect_err("known_at");
        assert!(known.contains("known_at requires as_of"), "{known}");
    }

    #[test]
    fn resolves_visible_citations_and_warns_on_ai() {
        let data = sample_case();
        let body = format!(
            "See [[entity:{}]] and [[entity:{}]] plus [[evidence:{}]].",
            Uuid::from_u128(11),
            Uuid::from_u128(13),
            Uuid::from_u128(21)
        );
        let preview = build_notebook_preview(&data, &request_with_body(&body)).expect("preview");
        assert_eq!(preview.citation_summary.resolved_count, 3);
        assert!(preview.citation_summary.ai_citation_warning);
        assert!(preview.rendered_summary.contains("[#1: Clear host (COL)]"));
        assert!(
            preview
                .rendered_summary
                .contains("[#2: Inferred actor (AI)]")
        );
        assert!(
            preview
                .rendered_summary
                .contains("[#3: Collected DNS observation (COL)]")
        );
        let finding = preview
            .citations
            .iter()
            .find(|item| item.id == Uuid::from_u128(21))
            .expect("finding");
        assert_eq!(finding.admiralty.as_deref(), Some("A1"));
    }

    #[test]
    fn redacts_above_ceiling_citations_without_leaking_labels() {
        let data = sample_case();
        let body = format!("Hidden [[entity:{}]]", Uuid::from_u128(12));
        let preview = build_notebook_preview(&data, &request_with_body(&body)).expect("preview");
        assert_eq!(preview.citation_summary.redacted_count, 1);
        assert!(
            preview
                .rendered_summary
                .contains("[REDACTED: exceeds tlp:green ceiling]")
        );
        let encoded = serde_json::to_string(&preview).expect("json");
        assert!(!encoded.contains("Secret Red Host"), "{encoded}");
        assert!(!encoded.contains("secret-red.example"), "{encoded}");
        let citation = &preview.citations[0];
        assert_eq!(citation.status, NotebookCitationStatus::Redacted);
        assert!(citation.label.is_none());
        assert!(citation.object_kind.is_none());
        assert!(citation.provenance.is_none());
    }

    #[test]
    fn unresolved_when_missing_or_outside_as_of() {
        let data = sample_case();
        let missing = Uuid::from_u128(99);
        let preview = build_notebook_preview(
            &data,
            &request_with_body(&format!("Missing [[entity:{missing}]]")),
        )
        .expect("preview");
        assert_eq!(preview.citation_summary.unresolved_count, 1);
        assert!(
            preview
                .rendered_summary
                .contains(&format!("[UNRESOLVED: [[entity:{missing}]]]"))
        );

        let mut request = request_with_body(&format!("Link [[link:{}]]", Uuid::from_u128(41)));
        request.as_of = Some(ts(1_700_000_050));
        let timed = build_notebook_preview(&data, &request).expect("as_of");
        assert_eq!(timed.citation_summary.unresolved_count, 1);
    }

    #[test]
    fn html_export_escapes_script_payloads() {
        let mut data = sample_case();
        data.entities[0].label = "<script>alert(1)</script>".into();
        let mut request = request_with_body(&format!("Hostile [[entity:{}]]", Uuid::from_u128(11)));
        request.title = "<img src=x onerror=alert(1)>".into();
        request.sections[0].heading = "<script>heading</script>".into();
        request.format = NotebookFormat::Html;
        let export = build_notebook_export(&data, &request).expect("export");
        assert!(!export.content.contains("<script>"), "{}", export.content);
        assert!(
            export
                .content
                .contains("&lt;script&gt;alert(1)&lt;/script&gt;")
        );
        assert!(
            export
                .content
                .contains("&lt;img src=x onerror=alert(1)&gt;")
        );
        assert!(!export.content.contains("src=\"http"));
        assert!(!export.content.contains("href=\"http"));
    }

    #[test]
    fn markdown_digest_is_deterministic() {
        let data = sample_case();
        let request = request_with_body("No citations.");
        let first = build_notebook_export(&data, &request).expect("first");
        let second = build_notebook_export(&data, &request).expect("second");
        assert_eq!(first.content, second.content);
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.sha256.len(), 64);
        let preview = build_notebook_preview(&data, &request).expect("preview");
        assert_eq!(preview.sha256_preview, first.sha256);
    }

    #[test]
    fn payload_cap_is_enforced() {
        let err = enforce_notebook_payload_cap(MAX_NOTEBOOK_PAYLOAD_BYTES + 1).expect_err("cap");
        assert!(err.contains("maximum"), "{err}");
    }
}
