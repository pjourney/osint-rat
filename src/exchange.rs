//! Versioned investigation import/export. Archives are directories (or a `.osint.json` plus a
//! `files/` tree) whose paths are relative, so they can be shared without the originating
//! computer's absolute paths.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use color_eyre::eyre::{Result, WrapErr, bail};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::files::{InvestigationFiles, write_atomically};
use crate::model::{InvestigationData, Marking, RedactionManifest, now, redact_investigation};
use crate::paths::{is_safe_relative_path, sanitize_filename};
use crate::storage::Store;

/// On-disk investigation archive version (`os-int-investigation`).
///
/// Import rejects any archive whose `format_version` is greater than this value.
/// Version 5 adds `data.property_assertions` (per-property provenance and history).
/// Version 4 added `data.audit`, `data.members`, and `investigation.marking`.
/// Version 3 added `data.events`. Version 2 added `data.resolutions`.
/// Bump rules: `docs/ontology-exchange.md`.
pub const FORMAT_VERSION: u32 = 5;
pub const MANIFEST_NAME: &str = "investigation.osint.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveManifest {
    pub format: String,
    pub format_version: u32,
    pub exported_at: String,
    /// SHA-256 head of the investigation's audit hash chain. Absent on older archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_chain_head: Option<String>,
    /// Number of audit rows included in `data.audit`. Absent on older archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_entry_count: Option<u64>,
    /// Marking-ceiling release metadata. Absent when exporting without `--max-marking`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction: Option<RedactionManifest>,
    pub data: InvestigationData,
}

impl ArchiveManifest {
    fn wrap(data: InvestigationData, redaction: Option<RedactionManifest>) -> Self {
        Self::from_data(data, redaction, now().to_rfc3339())
    }

    /// Builds a Format 5 manifest. `exported_at` is caller-supplied so studio previews can
    /// hash a canonical payload without a wall-clock field changing the digest.
    pub fn from_data(
        data: InvestigationData,
        redaction: Option<RedactionManifest>,
        exported_at: String,
    ) -> Self {
        let audit_entry_count = data.audit.len() as u64;
        let audit_chain_head = data.audit.last().map(|entry| entry.hash.clone());
        Self {
            format: "os-int-investigation".into(),
            format_version: FORMAT_VERSION,
            exported_at,
            audit_chain_head: if audit_entry_count == 0 {
                None
            } else {
                audit_chain_head
            },
            audit_entry_count: Some(audit_entry_count),
            redaction,
            data,
        }
    }
}

/// Parses and validates a portable investigation archive from JSON text.
///
/// Rejects malformed JSON, unsupported `format_version`, a missing/unknown `format`
/// identifier, and unsafe artifact / snapshot paths. Does not touch SQLite.
pub fn parse_archive_json(text: &str) -> Result<ArchiveManifest> {
    let manifest: ArchiveManifest =
        serde_json::from_str(text).wrap_err("investigation archive is not valid JSON")?;
    if manifest.format != "os-int-investigation" {
        bail!(
            "unsupported archive format {:?}; expected os-int-investigation",
            manifest.format
        );
    }
    if manifest.format_version > FORMAT_VERSION {
        bail!(
            "this archive uses format version {}, but os-int understands up to {FORMAT_VERSION}",
            manifest.format_version
        );
    }
    if manifest.format_version == 0 {
        bail!("archive format_version must be at least 1");
    }
    validate_paths(&manifest.data)?;
    Ok(manifest)
}

/// Serializes a manifest as pretty Format 5 JSON.
pub fn serialize_archive_manifest(manifest: &ArchiveManifest) -> Result<String> {
    serde_json::to_string_pretty(manifest).wrap_err("could not serialize investigation")
}

/// Canonical compact JSON used for studio SHA-256 digests (stable field order).
pub fn canonical_archive_json(manifest: &ArchiveManifest) -> Result<String> {
    serde_json::to_string(manifest).wrap_err("could not canonicalize investigation archive")
}

/// Writes `path/investigation.osint.json` plus a copy of the investigation files directory.
pub fn export_investigation(
    store: &mut Store,
    investigation_id: Uuid,
    files_root: &Path,
    destination: &Path,
) -> Result<PathBuf> {
    export_investigation_with_ceiling(store, investigation_id, files_root, destination, None)
        .map(|(path, _)| path)
}

/// Like [`export_investigation`], optionally applying a marking ceiling before writing.
pub fn export_investigation_with_ceiling(
    store: &mut Store,
    investigation_id: Uuid,
    files_root: &Path,
    destination: &Path,
    max_marking: Option<Marking>,
) -> Result<(PathBuf, Option<RedactionManifest>)> {
    let data = store.load_investigation(investigation_id)?;
    let (path, redaction) = export_data_with_ceiling(&data, files_root, destination, max_marking)?;
    let mut details = crate::model::Fields::new();
    details.push("destination", destination.display().to_string());
    if let Some(manifest) = &redaction {
        details.push("max_marking", manifest.max_marking.as_str());
        details.push("total_redacted", manifest.total_redacted.to_string());
    }
    store.record_export_with_details(investigation_id, details)?;
    Ok((path, redaction))
}

pub fn export_data(
    data: &InvestigationData,
    files_root: &Path,
    destination: &Path,
) -> Result<PathBuf> {
    export_data_with_ceiling(data, files_root, destination, None).map(|(path, _)| path)
}

/// Serializes `data`, optionally redacting to `max_marking`, and copies only surviving files.
pub fn export_data_with_ceiling(
    data: &InvestigationData,
    files_root: &Path,
    destination: &Path,
    max_marking: Option<Marking>,
) -> Result<(PathBuf, Option<RedactionManifest>)> {
    let (payload, redaction) = match max_marking {
        Some(ceiling) => {
            let (redacted, manifest) = redact_investigation(data, ceiling);
            (redacted, Some(manifest))
        }
        None => (data.clone(), None),
    };
    fs::create_dir_all(destination)
        .wrap_err_with(|| format!("could not create {}", destination.display()))?;
    let manifest = ArchiveManifest::wrap(payload.clone(), redaction.clone());
    let json =
        serde_json::to_string_pretty(&manifest).wrap_err("could not serialize investigation")?;
    let manifest_path = destination.join(MANIFEST_NAME);
    write_atomically(&manifest_path, json.as_bytes())
        .wrap_err_with(|| format!("could not write {}", manifest_path.display()))?;
    if files_root.exists() {
        let files_destination = destination.join("files");
        if redaction.is_some() {
            copy_referenced_files(&payload, files_root, &files_destination)?;
        } else {
            copy_tree(files_root, &files_destination)?;
        }
    }
    Ok((manifest_path, redaction))
}

fn copy_referenced_files(
    data: &InvestigationData,
    files_root: &Path,
    destination: &Path,
) -> Result<()> {
    let mut relative_paths = HashMap::new();
    for source in &data.sources {
        if let Some(path) = &source.snapshot_path {
            relative_paths.insert(path.clone(), ());
        }
    }
    for artifact in &data.artifacts {
        relative_paths.insert(artifact.path.clone(), ());
    }
    if relative_paths.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(destination)
        .wrap_err_with(|| format!("could not create {}", destination.display()))?;
    for relative in relative_paths.keys() {
        if !is_safe_relative_path(relative) {
            bail!("archive contains an unsafe path: {relative}");
        }
        let source_path = files_root.join(relative);
        if !source_path.exists() {
            continue;
        }
        let target = destination.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .wrap_err_with(|| format!("could not create {}", parent.display()))?;
        }
        fs::copy(&source_path, &target).wrap_err_with(|| {
            format!(
                "could not copy {} to {}",
                source_path.display(),
                target.display()
            )
        })?;
    }
    Ok(())
}

/// Suggested directory name for an export.
pub fn suggested_export_name(data: &InvestigationData) -> String {
    format!(
        "{}-{}",
        sanitize_filename(&data.investigation.name),
        data.investigation.id.simple()
    )
}

/// Imports an archive. If an investigation with the same ID exists it is rejected unless
/// `rename` is set, in which case every record UUID is remapped and files are copied under
/// the new investigation id.
pub fn import_investigation(
    store: &mut Store,
    archive: &Path,
    data_files: &crate::paths::AppPaths,
    rename: bool,
) -> Result<InvestigationData> {
    let (manifest_path, files_dir) = locate_archive(archive)?;
    let text = fs::read_to_string(&manifest_path)
        .wrap_err_with(|| format!("could not read {}", manifest_path.display()))?;
    let mut manifest: ArchiveManifest =
        serde_json::from_str(&text).wrap_err("investigation archive is not valid JSON")?;
    if manifest.format_version > FORMAT_VERSION {
        bail!(
            "this archive uses format version {}, but os-int understands up to {FORMAT_VERSION}",
            manifest.format_version
        );
    }
    validate_paths(&manifest.data)?;
    if store
        .get_investigation(manifest.data.investigation.id)?
        .is_some()
    {
        if !rename {
            bail!(
                "investigation {} already exists; pass --rename to import a copy",
                manifest.data.investigation.name
            );
        }
        reassign_ids(&mut manifest.data);
    }
    if store
        .find_investigation(&manifest.data.investigation.name)?
        .is_some()
    {
        manifest.data.investigation.name = unique_name(store, &manifest.data.investigation.name)?;
    }
    store.insert_investigation_data(&manifest.data)?;
    let destination = InvestigationFiles::new(data_files, manifest.data.investigation.id);
    destination
        .ensure()
        .wrap_err("could not create investigation directory")?;
    if files_dir.exists() {
        copy_tree(&files_dir, destination.root())?;
    }
    Ok(manifest.data)
}

/// Result of importing a parsed archive into a brand-new investigation.
#[derive(Clone, Debug)]
pub struct NewCaseArchiveImport {
    pub data: InvestigationData,
    pub remapped_ids: bool,
}

/// Imports a validated archive into a **new** investigation.
///
/// Never overwrites an existing case: if the source investigation id is already
/// present, every record UUID is remapped. Name collisions (including an optional
/// `target_name` override) are uniquified. Does not copy snapshot files — HTTP
/// studio import is JSON-only.
pub fn import_archive_as_new_case(
    store: &mut Store,
    mut manifest: ArchiveManifest,
    target_name: Option<&str>,
) -> Result<NewCaseArchiveImport> {
    validate_paths(&manifest.data)?;
    let source_name = manifest.data.investigation.name.clone();
    let remapped_ids = store
        .get_investigation(manifest.data.investigation.id)?
        .is_some();
    if remapped_ids {
        reassign_ids(&mut manifest.data);
    }
    let desired = target_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(source_name.as_str());
    if store.find_investigation(desired)?.is_some() {
        manifest.data.investigation.name = unique_name(store, desired)?;
    } else {
        manifest.data.investigation.name = desired.to_string();
    }
    store.insert_investigation_data(&manifest.data)?;
    Ok(NewCaseArchiveImport {
        data: manifest.data,
        remapped_ids,
    })
}

/// Proposed import name and whether commit would remap ids. Read-only.
pub fn plan_archive_import_target(
    store: &Store,
    manifest: &ArchiveManifest,
    target_name: Option<&str>,
) -> Result<(String, bool)> {
    let remaps_ids = store
        .get_investigation(manifest.data.investigation.id)?
        .is_some();
    let desired = target_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(manifest.data.investigation.name.as_str());
    let proposed = if store.find_investigation(desired)?.is_some() {
        unique_name(store, desired)?
    } else {
        desired.to_string()
    };
    Ok((proposed, remaps_ids))
}

fn locate_archive(path: &Path) -> Result<(PathBuf, PathBuf)> {
    if path.is_file() {
        let files = path.parent().unwrap_or(Path::new(".")).join("files");
        return Ok((path.to_path_buf(), files));
    }
    let manifest = path.join(MANIFEST_NAME);
    if manifest.exists() {
        return Ok((manifest, path.join("files")));
    }
    bail!("{} is not an os-int investigation archive", path.display())
}

fn validate_paths(data: &InvestigationData) -> Result<()> {
    for artifact in &data.artifacts {
        if !is_safe_relative_path(&artifact.path) {
            bail!(
                "archive contains an unsafe artifact path: {}",
                artifact.path
            );
        }
    }
    for source in &data.sources {
        if let Some(path) = &source.snapshot_path
            && !is_safe_relative_path(path)
        {
            bail!("archive contains an unsafe snapshot path: {path}");
        }
    }
    Ok(())
}

pub(crate) fn unique_name(store: &Store, base: &str) -> Result<String> {
    for suffix in 2..1000 {
        let candidate = format!("{base} ({suffix})");
        if store.find_investigation(&candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Ok(format!("{base} ({})", Uuid::new_v4().simple()))
}

pub(crate) fn reassign_ids(data: &mut InvestigationData) {
    let new_investigation = Uuid::new_v4();
    data.investigation.id = new_investigation;
    data.investigation.name = format!("{} (imported)", data.investigation.name);
    let mut pages = HashMap::new();
    let mut sources = HashMap::new();
    let mut findings = HashMap::new();
    let mut entities = HashMap::new();
    let mut relationships = HashMap::new();
    let mut notes = HashMap::new();
    let mut artifacts = HashMap::new();
    let mut timeline = HashMap::new();
    let mut jobs = HashMap::new();
    let mut runs = HashMap::new();
    let mut proposals = HashMap::new();
    let mut resolutions = HashMap::new();
    let mut events = HashMap::new();
    let mut audit = HashMap::new();
    let mut assertions = HashMap::new();
    let mut hypotheses = HashMap::new();
    let mut hypothesis_evidence = HashMap::new();
    let mut saved_views = HashMap::new();
    let mut watch_rules = HashMap::new();
    let mut alerts = HashMap::new();
    let mut threads = HashMap::new();
    for page in &mut data.pages {
        page.id = next_id(&mut pages, page.id);
        page.investigation_id = new_investigation;
    }
    for source in &mut data.sources {
        source.id = next_id(&mut sources, source.id);
        source.investigation_id = new_investigation;
    }
    for finding in &mut data.findings {
        finding.id = next_id(&mut findings, finding.id);
        finding.investigation_id = new_investigation;
    }
    for entity in &mut data.entities {
        entity.id = next_id(&mut entities, entity.id);
        entity.investigation_id = new_investigation;
    }
    for relationship in &mut data.relationships {
        relationship.id = next_id(&mut relationships, relationship.id);
        relationship.investigation_id = new_investigation;
    }
    for note in &mut data.notes {
        note.id = next_id(&mut notes, note.id);
        note.investigation_id = new_investigation;
    }
    for artifact in &mut data.artifacts {
        artifact.id = next_id(&mut artifacts, artifact.id);
        artifact.investigation_id = new_investigation;
    }
    for event in &mut data.timeline {
        event.id = next_id(&mut timeline, event.id);
        event.investigation_id = new_investigation;
    }
    for job in &mut data.jobs {
        job.id = next_id(&mut jobs, job.id);
        job.investigation_id = job.investigation_id.map(|_| new_investigation);
    }
    for run in &mut data.agent_runs {
        run.id = next_id(&mut runs, run.id);
        run.investigation_id = new_investigation;
        run.thread_id = next_id(&mut threads, run.thread_id);
    }
    for proposal in &mut data.proposals {
        proposal.id = next_id(&mut proposals, proposal.id);
        proposal.investigation_id = new_investigation;
    }
    for resolution in &mut data.resolutions {
        resolution.id = next_id(&mut resolutions, resolution.id);
        resolution.investigation_id = new_investigation;
    }
    for event in &mut data.events {
        event.id = next_id(&mut events, event.id);
        event.investigation_id = new_investigation;
    }
    for entry in &mut data.audit {
        entry.id = next_id(&mut audit, entry.id);
        entry.investigation_id = new_investigation;
    }
    for assertion in &mut data.property_assertions {
        assertion.id = next_id(&mut assertions, assertion.id);
        assertion.investigation_id = new_investigation;
    }
    for hypothesis in &mut data.hypotheses {
        hypothesis.id = next_id(&mut hypotheses, hypothesis.id);
        hypothesis.investigation_id = new_investigation;
    }
    for link in &mut data.hypothesis_evidence {
        link.id = next_id(&mut hypothesis_evidence, link.id);
        link.investigation_id = new_investigation;
    }
    for view in &mut data.saved_views {
        view.id = next_id(&mut saved_views, view.id);
        view.investigation_id = new_investigation;
    }
    for rule in &mut data.watch_rules {
        rule.id = next_id(&mut watch_rules, rule.id);
        rule.investigation_id = new_investigation;
    }
    for alert in &mut data.alerts {
        alert.id = next_id(&mut alerts, alert.id);
        alert.investigation_id = new_investigation;
        alert.rule_id = mapped(&watch_rules, alert.rule_id);
        remap_uuid_list(&entities, &mut alert.matched_entity_ids);
    }
    for member in &mut data.members {
        member.investigation_id = new_investigation;
    }
    for page in &mut data.pages {
        page.entity_id = mapped_opt(&entities, page.entity_id);
    }
    for source in &mut data.sources {
        source.page_id = mapped_opt(&pages, source.page_id);
        source.job_id = mapped_opt(&jobs, source.job_id);
    }
    for finding in &mut data.findings {
        finding.page_id = mapped_opt(&pages, finding.page_id);
        remap_uuid_list(&sources, &mut finding.source_ids);
    }
    for entity in &mut data.entities {
        remap_uuid_list(&sources, &mut entity.source_ids);
    }
    for relationship in &mut data.relationships {
        relationship.from_id = mapped(&entities, relationship.from_id);
        relationship.to_id = mapped(&entities, relationship.to_id);
        remap_uuid_list(&sources, &mut relationship.source_ids);
    }
    for note in &mut data.notes {
        note.page_id = mapped_opt(&pages, note.page_id);
    }
    for artifact in &mut data.artifacts {
        artifact.page_id = mapped_opt(&pages, artifact.page_id);
        artifact.source_id = mapped_opt(&sources, artifact.source_id);
    }
    for event in &mut data.timeline {
        event.source_id = mapped_opt(&sources, event.source_id);
        event.entity_id = mapped_opt(&entities, event.entity_id);
        event.page_id = mapped_opt(&pages, event.page_id);
    }
    for job in &mut data.jobs {
        job.page_id = mapped_opt(&pages, job.page_id);
    }
    for run in &mut data.agent_runs {
        run.page_id = mapped_opt(&pages, run.page_id);
        run.context_artifact_id = mapped_opt(&artifacts, run.context_artifact_id);
        run.job_id = mapped_opt(&jobs, run.job_id);
    }
    for proposal in &mut data.proposals {
        proposal.agent_run_id = mapped(&runs, proposal.agent_run_id);
    }
    for link in &mut data.page_entities {
        link.page_id = mapped(&pages, link.page_id);
        link.entity_id = mapped(&entities, link.entity_id);
    }
    for resolution in &mut data.resolutions {
        resolution.canonical_id = mapped(&entities, resolution.canonical_id);
        remap_uuid_list(&entities, &mut resolution.constituent_ids);
        remap_uuid_list(&sources, &mut resolution.source_writes);
    }
    for event in &mut data.events {
        event.source_id = mapped_opt(&sources, event.source_id);
        event.page_id = mapped_opt(&pages, event.page_id);
        remap_uuid_list(&entities, &mut event.entity_ids);
    }
    for assertion in &mut data.property_assertions {
        assertion.entity_id = mapped(&entities, assertion.entity_id);
        assertion.source_id = mapped_opt(&sources, assertion.source_id);
        assertion.superseded_by = mapped_opt(&assertions, assertion.superseded_by);
    }
    for link in &mut data.hypothesis_evidence {
        link.hypothesis_id = mapped(&hypotheses, link.hypothesis_id);
        match link.evidence_kind {
            crate::model::EvidenceKind::Source => {
                link.evidence_id = mapped(&sources, link.evidence_id);
            }
            crate::model::EvidenceKind::Finding => {
                link.evidence_id = mapped(&findings, link.evidence_id);
            }
            crate::model::EvidenceKind::Entity => {
                link.evidence_id = mapped(&entities, link.evidence_id);
            }
            crate::model::EvidenceKind::Event => {
                link.evidence_id = mapped(&events, link.evidence_id);
            }
            crate::model::EvidenceKind::Note => {
                link.evidence_id = mapped(&notes, link.evidence_id);
            }
        }
    }
    for entry in &mut data.audit {
        remap_uuid_list(&entities, &mut entry.target_ids);
        remap_uuid_list(&resolutions, &mut entry.target_ids);
        remap_uuid_list(&proposals, &mut entry.target_ids);
        remap_uuid_list(&audit, &mut entry.target_ids);
        remap_uuid_list(&assertions, &mut entry.target_ids);
        remap_uuid_list(&hypotheses, &mut entry.target_ids);
        remap_uuid_list(&saved_views, &mut entry.target_ids);
    }
}

fn next_id(map: &mut HashMap<Uuid, Uuid>, old: Uuid) -> Uuid {
    *map.entry(old).or_insert_with(Uuid::new_v4)
}

fn mapped(map: &HashMap<Uuid, Uuid>, old: Uuid) -> Uuid {
    map.get(&old).copied().unwrap_or(old)
}

fn mapped_opt(map: &HashMap<Uuid, Uuid>, old: Option<Uuid>) -> Option<Uuid> {
    old.map(|id| mapped(map, id))
}

fn remap_uuid_list(map: &HashMap<Uuid, Uuid>, ids: &mut [Uuid]) {
    for id in ids.iter_mut() {
        *id = mapped(map, *id);
    }
}

const MAX_COPY_DEPTH: u32 = 32;

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    copy_tree_limited(from, to, 0)
}

fn copy_tree_limited(from: &Path, to: &Path, depth: u32) -> Result<()> {
    if depth > MAX_COPY_DEPTH {
        bail!("investigation file tree is too deep to copy");
    }
    fs::create_dir_all(to).wrap_err_with(|| format!("could not create {}", to.display()))?;
    let to_canon = to.canonicalize().ok();
    for entry in
        fs::read_dir(from).wrap_err_with(|| format!("could not read {}", from.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "." || name_str == ".." || name_str.starts_with("tmp-") {
            continue;
        }
        let source = entry.path();
        let destination = to.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if let (Some(to_canon), Ok(source_canon)) = (&to_canon, source.canonicalize())
                && (to_canon.starts_with(&source_canon) || source_canon.starts_with(to_canon))
            {
                continue;
            }
            copy_tree_limited(&source, &destination, depth + 1)?;
        } else if file_type.is_file() {
            fs::copy(&source, &destination).wrap_err_with(|| {
                format!(
                    "could not copy {} to {}",
                    source.display(),
                    destination.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageKind;
    use crate::model::{Investigation, now};
    use crate::storage::{NewPage, Store};

    #[test]
    fn export_then_import_round_trips() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Export Me", "desc")
            .expect("created");
        store
            .create_page(NewPage::new(
                investigation.id,
                "",
                PageKind::Domain,
                Some("example.com"),
            ))
            .expect("page");
        let data = store.load_investigation(investigation.id).expect("load");
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("orig-files");
        fs::create_dir_all(files_root.join("reports")).expect("dirs");
        fs::write(files_root.join("reports/note.md"), b"hello").expect("write");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        assert!(export_dir.join(MANIFEST_NAME).exists());
        assert!(export_dir.join("files/reports/note.md").exists());
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.investigation.name, "Export Me");
        assert_eq!(imported.pages.len(), 1);
        assert!(
            paths
                .investigation_dir(imported.investigation.id)
                .join("reports/note.md")
                .exists()
        );
    }

    #[test]
    fn format5_archive_round_trips_hypotheses_without_version_bump() {
        use crate::model::{
            EvidenceKind, EvidenceStance, EvidenceWeight, Hypothesis, HypothesisEvidence,
            HypothesisStatus, Marking, Provenance, Source, SourceKind,
        };
        let stamp = now();
        let investigation_id = uuid::Uuid::from_u128(42);
        let source_id = uuid::Uuid::from_u128(43);
        let hypothesis_id = uuid::Uuid::from_u128(44);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Hypotheses Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        });
        data.sources.push(Source {
            id: source_id,
            investigation_id,
            seq: 1,
            kind: SourceKind::Http,
            title: "evidence".into(),
            url: None,
            retrieved_at: stamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: crate::model::Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        data.hypotheses.push(Hypothesis {
            id: hypothesis_id,
            investigation_id,
            seq: 1,
            title: "CDN fronting".into(),
            statement: "Traffic is proxied".into(),
            status: HypothesisStatus::Open,
            marking: Marking::TlpGreen,
            provenance: Provenance::Analyst,
            created_at: stamp,
            updated_at: stamp,
        });
        data.hypothesis_evidence.push(HypothesisEvidence {
            id: uuid::Uuid::from_u128(45),
            investigation_id,
            hypothesis_id,
            evidence_kind: EvidenceKind::Source,
            evidence_id: source_id,
            stance: EvidenceStance::Supports,
            weight: EvidenceWeight::High,
            rationale: "header fingerprint".into(),
            provenance: Provenance::Analyst,
            created_at: stamp,
        });
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("files-root");
        fs::create_dir_all(&files_root).expect("dirs");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        let manifest: ArchiveManifest = serde_json::from_str(
            &fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest"),
        )
        .expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(FORMAT_VERSION, 5);
        assert_eq!(manifest.data.hypotheses.len(), 1);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.hypotheses.len(), 1);
        assert_eq!(imported.hypotheses[0].title, "CDN fronting");
        assert_eq!(imported.hypothesis_evidence.len(), 1);
        assert_eq!(
            imported.hypothesis_evidence[0].evidence_id,
            imported.sources[0].id
        );
        let older = serde_json::json!({
            "format": "os-int-investigation",
            "format_version": 5,
            "exported_at": stamp.to_rfc3339(),
            "data": {
                "investigation": imported.investigation,
                "pages": [],
                "sources": [],
                "findings": [],
                "entities": [],
                "relationships": [],
                "notes": [],
                "artifacts": [],
                "timeline": [],
                "jobs": [],
                "agent_runs": [],
                "proposals": [],
                "page_entities": []
            }
        });
        let without_hypotheses: ArchiveManifest =
            serde_json::from_value(older).expect("older format-5 still imports");
        assert!(without_hypotheses.data.hypotheses.is_empty());
        assert!(without_hypotheses.data.hypothesis_evidence.is_empty());
    }

    #[test]
    fn format5_archive_round_trips_saved_views_without_version_bump() {
        use crate::model::{Marking, SavedView};
        let stamp = now();
        let investigation_id = uuid::Uuid::from_u128(52);
        let view_id = uuid::Uuid::from_u128(53);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Views Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        });
        data.saved_views.push(SavedView {
            id: view_id,
            investigation_id,
            name: "domains".into(),
            description: "all domains".into(),
            query: "kind = domain".into(),
            default_max_marking: Some(Marking::TlpGreen),
            created_at: stamp,
            updated_at: stamp,
        });
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("files-root");
        fs::create_dir_all(&files_root).expect("dirs");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        let manifest: ArchiveManifest = serde_json::from_str(
            &fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest"),
        )
        .expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(FORMAT_VERSION, 5);
        assert_eq!(manifest.data.saved_views.len(), 1);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.saved_views.len(), 1);
        assert_eq!(imported.saved_views[0].name, "domains");
        assert_eq!(imported.saved_views[0].query, "kind = domain");
        assert_eq!(
            imported.saved_views[0].default_max_marking,
            Some(Marking::TlpGreen)
        );
        let older = serde_json::json!({
            "format": "os-int-investigation",
            "format_version": 5,
            "exported_at": stamp.to_rfc3339(),
            "data": {
                "investigation": imported.investigation,
                "pages": [],
                "sources": [],
                "findings": [],
                "entities": [],
                "relationships": [],
                "notes": [],
                "artifacts": [],
                "timeline": [],
                "jobs": [],
                "agent_runs": [],
                "proposals": [],
                "page_entities": []
            }
        });
        let without_views: ArchiveManifest =
            serde_json::from_value(older).expect("older format-5 still imports");
        assert!(without_views.data.saved_views.is_empty());
    }

    #[test]
    fn format5_archive_round_trips_ontology_schema_without_version_bump() {
        use crate::model::{
            LinkTypeSchema, ObjectTypeSchema, OntologySchema, PropertySchema, PropertyValueType,
            SchemaMode,
        };
        let stamp = now();
        let investigation_id = uuid::Uuid::from_u128(62);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Schema Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        });
        data.ontology_schema = Some(OntologySchema {
            mode: SchemaMode::StrictLinks,
            object_types: vec![ObjectTypeSchema {
                name: "domain".into(),
                description: String::new(),
                properties: vec![PropertySchema {
                    key: "registrar".into(),
                    value_type: PropertyValueType::String,
                    required: true,
                    allow_multiple: false,
                    description: String::new(),
                }],
            }],
            link_types: vec![LinkTypeSchema {
                kind: "resolves_to".into(),
                description: String::new(),
                allowed_sources: vec!["domain".into()],
                allowed_targets: vec!["ip".into()],
                allow_self_loop: false,
                max_per_source: Some(2),
            }],
        });
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("files-root");
        fs::create_dir_all(&files_root).expect("dirs");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        let manifest: ArchiveManifest = serde_json::from_str(
            &fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest"),
        )
        .expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(FORMAT_VERSION, 5);
        assert!(manifest.data.ontology_schema.is_some());
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        let schema = imported.ontology_schema.expect("schema");
        assert_eq!(schema.mode, SchemaMode::StrictLinks);
        assert_eq!(schema.object_types[0].name, "domain");
        let older = serde_json::json!({
            "format": "os-int-investigation",
            "format_version": 5,
            "exported_at": stamp.to_rfc3339(),
            "data": {
                "investigation": imported.investigation,
                "pages": [],
                "sources": [],
                "findings": [],
                "entities": [],
                "relationships": [],
                "notes": [],
                "artifacts": [],
                "timeline": [],
                "jobs": [],
                "agent_runs": [],
                "proposals": [],
                "page_entities": []
            }
        });
        let without_schema: ArchiveManifest =
            serde_json::from_value(older).expect("older format-5 still imports");
        assert!(without_schema.data.ontology_schema.is_none());
    }

    #[test]
    fn format5_archive_round_trips_watch_rules_and_alerts_without_version_bump() {
        use crate::model::{
            Alert, AlertStatus, Entity, EntityKind, Fields, Provenance, WatchCondition, WatchRule,
            WatchSeverity,
        };
        let stamp = now();
        let investigation_id = uuid::Uuid::from_u128(63);
        let mut data = InvestigationData::empty(Investigation {
            id: investigation_id,
            name: "Watch Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        });
        let entity = Entity {
            id: uuid::Uuid::from_u128(64),
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: "example.com".into(),
            label: "example.com".into(),
            notes: String::new(),
            provenance: Provenance::Collected,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: stamp,
            updated_at: stamp,
        };
        let rule = WatchRule::validate_new(
            investigation_id,
            "domains",
            WatchSeverity::High,
            WatchCondition::OqlMatchCount {
                query: "kind = domain".into(),
                min_matches: 1,
            },
            true,
            None,
        )
        .expect("rule");
        let alert = Alert {
            id: uuid::Uuid::from_u128(65),
            investigation_id,
            rule_id: rule.id,
            rule_name: rule.name.clone(),
            severity: rule.severity,
            status: AlertStatus::Open,
            provenance: Provenance::Analytical,
            fingerprint: "abc".into(),
            title: "OQL matched 1 entity".into(),
            summary: "Query returned 1 match(es).".into(),
            matched_entity_ids: vec![entity.id],
            created_at: stamp,
            updated_at: stamp,
            triaged_at: None,
            triage_note: None,
        };
        data.entities.push(entity);
        data.watch_rules.push(rule.clone());
        data.alerts.push(alert.clone());
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("files-root");
        fs::create_dir_all(&files_root).expect("dirs");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        let manifest: ArchiveManifest = serde_json::from_str(
            &fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest"),
        )
        .expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(FORMAT_VERSION, 5);
        assert_eq!(manifest.data.watch_rules.len(), 1);
        assert_eq!(manifest.data.alerts.len(), 1);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.watch_rules.len(), 1);
        assert_eq!(imported.watch_rules[0].name, "domains");
        assert_eq!(imported.alerts.len(), 1);
        assert_eq!(imported.alerts[0].provenance, Provenance::Analytical);
        assert_eq!(imported.alerts[0].rule_id, imported.watch_rules[0].id);
        let older = serde_json::json!({
            "format": "os-int-investigation",
            "format_version": 5,
            "exported_at": stamp.to_rfc3339(),
            "data": {
                "investigation": imported.investigation,
                "pages": [],
                "sources": [],
                "findings": [],
                "entities": [],
                "relationships": [],
                "notes": [],
                "artifacts": [],
                "timeline": [],
                "jobs": [],
                "agent_runs": [],
                "proposals": [],
                "page_entities": []
            }
        });
        let without_watches: ArchiveManifest =
            serde_json::from_value(older).expect("older format-5 still imports");
        assert!(without_watches.data.watch_rules.is_empty());
        assert!(without_watches.data.alerts.is_empty());
    }

    #[test]
    fn copy_tree_skips_symlinks_instead_of_following_them() {
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("orig-files");
        fs::create_dir_all(files_root.join("reports")).expect("dirs");
        fs::write(files_root.join("reports/note.md"), b"hello").expect("write");
        let secret = directory.path().join("outside-secret.txt");
        fs::write(&secret, b"do-not-copy-me").expect("secret");
        std::os::unix::fs::symlink(&secret, files_root.join("leak.txt")).expect("symlink");
        let store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Symlink Case", "")
            .expect("created");
        let data = store.load_investigation(investigation.id).expect("load");
        let export_dir = directory.path().join("archive");
        export_data(&data, &files_root, &export_dir).expect("export");
        let copied_secret = export_dir.join("files/leak.txt");
        assert!(
            !copied_secret.exists(),
            "import/export must not follow symlinks: {}",
            copied_secret.display()
        );
        let files_listing = fs::read_dir(export_dir.join("files"))
            .expect("files")
            .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
            .collect::<Vec<_>>();
        assert!(
            !files_listing.iter().any(|name| name == "leak.txt"),
            "symlink target was copied as {files_listing:?}"
        );
        assert!(export_dir.join("files/reports/note.md").exists());
    }

    #[test]
    fn imports_checked_in_v1_archive_without_format_bump_fields() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/archives/v1-minimal/investigation.osint.json");
        let mut store = Store::open_in_memory().expect("store");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut store, &fixture, &paths, false).expect("import v1");
        assert_eq!(imported.investigation.name, "v1 fixture");
        assert_eq!(imported.pages.len(), 1);
        assert_eq!(imported.entities.len(), 2);
        assert_eq!(imported.relationships[0].kind, "resolves_to");
        assert!(imported.proposals.is_empty());
        let catalogued = store
            .list_link_types(imported.investigation.id)
            .expect("catalogued");
        assert!(catalogued.iter().any(|item| item.kind == "resolves_to"));
        let view = crate::model::ObjectView::for_entity(
            &crate::model::Workspace::new(imported.clone()),
            &imported.entities[0],
        );
        assert!(view.groups.iter().any(|group| group.id == "identity"));
        assert!(view.links.iter().any(|group| group.catalogued));
        assert!(imported.resolutions.is_empty());
        let export_dir = directory.path().join("re-export");
        export_data(&imported, directory.path(), &export_dir).expect("re-export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(FORMAT_VERSION, 5);
        assert!(manifest.data.resolutions.is_empty());
        assert!(manifest.data.events.is_empty());
        assert!(manifest.data.audit.is_empty());
        assert_eq!(
            imported.investigation.marking,
            crate::model::Marking::Unmarked
        );
    }

    #[test]
    fn export_import_preserves_resolution_bags() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Resolve Me", "")
            .expect("created");
        let domain = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Analyst,
                None,
            )
            .expect("domain");
        let host = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Hostname,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("host");
        store
            .resolve_entities(
                investigation.id,
                &[domain, host],
                domain,
                "same host",
                "tester",
            )
            .expect("merge");
        let data = store.load_investigation(investigation.id).expect("load");
        assert_eq!(data.resolutions.len(), 1);
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_data(&data, directory.path(), &export_dir).expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(manifest.data.resolutions.len(), 1);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.resolutions.len(), 1);
        assert_eq!(imported.resolutions[0].canonical_id, domain);
        assert!(imported.resolutions[0].constituent_ids.contains(&host));
        assert!(imported.is_absorbed(host));
    }

    #[test]
    fn export_import_preserves_events_and_rename_remaps_them() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store.create_investigation("Events", "").expect("created");
        let ip = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Ip,
                "192.0.2.1",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("ip");
        let started = now();
        store
            .add_event(
                investigation.id,
                crate::model::NewEvent {
                    started_at: started,
                    ended_at: Some(started),
                    kind: crate::model::TimelineKind::Observed,
                    title: "window".into(),
                    description: "imported interval".into(),
                    source: None,
                    entities: Vec::new(),
                    fields: crate::model::Fields::new(),
                },
                crate::model::Provenance::External,
                vec![ip],
            )
            .expect("event");
        let data = store.load_investigation(investigation.id).expect("load");
        assert_eq!(data.events.len(), 1);
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_data(&data, directory.path(), &export_dir).expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(manifest.data.events.len(), 1);
        assert_eq!(manifest.data.events[0].entity_ids, vec![ip]);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.events.len(), 1);
        assert_eq!(imported.events[0].title, "window");
        assert_eq!(imported.events[0].entity_ids, vec![ip]);
        let renamed = import_investigation(&mut store, &export_dir, &paths, true).expect("rename");
        assert_ne!(renamed.investigation.id, investigation.id);
        assert_ne!(renamed.events[0].id, data.events[0].id);
        assert_ne!(renamed.events[0].entity_ids[0], ip);
        assert!(
            renamed
                .entities
                .iter()
                .any(|entity| entity.id == renamed.events[0].entity_ids[0])
        );
    }

    #[test]
    fn rename_into_same_store_remaps_all_record_uuids() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Rename Me", "")
            .expect("created");
        store
            .create_page(NewPage::new(
                investigation.id,
                "",
                PageKind::Domain,
                Some("example.com"),
            ))
            .expect("page");
        let domain = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Analyst,
                None,
            )
            .expect("domain");
        let host = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Hostname,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("host");
        store
            .resolve_entities(
                investigation.id,
                &[domain, host],
                domain,
                "same host",
                "tester",
            )
            .expect("merge");
        let data = store.load_investigation(investigation.id).expect("load");
        let original_resolution = data.resolutions[0].clone();
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_data(&data, directory.path(), &export_dir).expect("export");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut store, &export_dir, &paths, true).expect("rename import");
        assert_ne!(imported.investigation.id, investigation.id);
        assert!(
            imported
                .entities
                .iter()
                .all(|entity| entity.id != domain && entity.id != host)
        );
        assert_eq!(imported.resolutions.len(), 1);
        let bag = &imported.resolutions[0];
        assert_ne!(bag.id, original_resolution.id);
        assert_ne!(bag.canonical_id, original_resolution.canonical_id);
        assert!(
            imported
                .entities
                .iter()
                .any(|entity| entity.id == bag.canonical_id)
        );
        for id in &bag.constituent_ids {
            assert!(
                imported.entities.iter().any(|entity| entity.id == *id),
                "constituent {id} must remap to an imported entity"
            );
        }
        assert!(
            imported.is_absorbed(
                *bag.constituent_ids
                    .iter()
                    .find(|id| **id != bag.canonical_id)
                    .expect("constituent")
            )
        );
        let original = store
            .load_investigation(investigation.id)
            .expect("original remains");
        assert_eq!(original.resolutions[0].canonical_id, domain);
        assert!(original.is_absorbed(host));
        assert!(store.foreign_key_violations().expect("fk").is_empty());
    }

    #[test]
    fn import_rejects_path_escape() {
        let directory = tempfile::tempdir().expect("tempdir");
        let mut data = InvestigationData::empty(Investigation {
            id: Uuid::new_v4(),
            name: "Bad".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        });
        data.artifacts.push(crate::model::Artifact {
            id: Uuid::new_v4(),
            investigation_id: data.investigation.id,
            seq: 1,
            page_id: None,
            kind: crate::model::ArtifactKind::File,
            name: "x".into(),
            path: "../outside".into(),
            mime: None,
            size_bytes: 0,
            sha256: None,
            fields: crate::model::Fields::new(),
            source_id: None,
            created_at: now(),
        });
        let export_dir = directory.path().join("bad");
        let files_root = directory.path().join("files-src");
        fs::create_dir_all(&files_root).expect("files");
        export_data(&data, &files_root, &export_dir).expect("export");
        let mut store = Store::open_in_memory().expect("store");
        let paths =
            crate::paths::AppPaths::new(directory.path().join("c"), directory.path().join("d"));
        paths.ensure_dirs().expect("dirs");
        assert!(import_investigation(&mut store, &export_dir, &paths, false).is_err());
    }

    #[test]
    fn export_import_preserves_marking_and_audit_and_rename_remaps_them() {
        let mut store = Store::open_in_memory().expect("store");
        store.set_identity(crate::model::Identity {
            user_id: "owner".into(),
            machine_name: "lab".into(),
        });
        let investigation = store.create_investigation("Marked", "").expect("created");
        store
            .set_marking(investigation.id, crate::model::Marking::TlpAmber)
            .expect("mark");
        let domain = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Analyst,
                None,
            )
            .expect("domain");
        let host = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Hostname,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("host");
        store
            .resolve_entities(
                investigation.id,
                &[domain, host],
                domain,
                "same host",
                "owner",
            )
            .expect("merge");
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        crate::exchange::export_investigation(
            &mut store,
            investigation.id,
            directory.path(),
            &export_dir,
        )
        .expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, 5);
        assert_eq!(
            manifest.data.investigation.marking,
            crate::model::Marking::TlpAmber
        );
        assert!(
            manifest
                .data
                .audit
                .iter()
                .any(|entry| entry.kind == crate::model::AuditKind::EntitiesMerged)
        );
        let export_rows = store
            .list_audit(investigation.id)
            .expect("audit")
            .into_iter()
            .filter(|entry| entry.kind == crate::model::AuditKind::Export)
            .count();
        assert_eq!(export_rows, 1);
        let original_merge_targets = store
            .list_audit(investigation.id)
            .expect("audit")
            .into_iter()
            .find(|entry| entry.kind == crate::model::AuditKind::EntitiesMerged)
            .expect("merge")
            .target_ids;
        let second_dir = directory.path().join("archive-2");
        crate::exchange::export_investigation(
            &mut store,
            investigation.id,
            directory.path(),
            &second_dir,
        )
        .expect("second export");
        let second_text = fs::read_to_string(second_dir.join(MANIFEST_NAME)).expect("manifest");
        let second: ArchiveManifest = serde_json::from_str(&second_text).expect("parse");
        assert!(
            second
                .data
                .audit
                .iter()
                .any(|entry| entry.kind == crate::model::AuditKind::Export),
            "a later export includes the prior export audit row"
        );
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(
            imported.investigation.marking,
            crate::model::Marking::TlpAmber
        );
        assert!(!imported.audit.is_empty());
        let renamed = import_investigation(&mut store, &export_dir, &paths, true).expect("rename");
        assert_ne!(renamed.investigation.id, investigation.id);
        assert_eq!(
            renamed.investigation.marking,
            crate::model::Marking::TlpAmber
        );
        assert!(
            renamed
                .audit
                .iter()
                .all(|entry| entry.investigation_id == renamed.investigation.id)
        );
        let renamed_merge = renamed
            .audit
            .iter()
            .find(|entry| entry.kind == crate::model::AuditKind::EntitiesMerged)
            .expect("renamed merge");
        assert_ne!(renamed_merge.target_ids, original_merge_targets);
        for target in &renamed_merge.target_ids {
            assert!(
                renamed.entities.iter().any(|entity| entity.id == *target),
                "remapped target {target} must be an imported entity"
            );
        }
    }

    #[test]
    fn format5_export_import_round_trips_assertion_history() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Assertions Archive", "")
            .expect("created");
        let entity_id = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("entity");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "Old Co",
                    crate::model::Provenance::Collected,
                ),
            )
            .expect("first");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    entity_id,
                    "registrar",
                    "New Co",
                    crate::model::Provenance::Analyst,
                ),
            )
            .expect("second");
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_investigation(&mut store, investigation.id, directory.path(), &export_dir)
            .expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, 5);
        assert_eq!(manifest.data.property_assertions.len(), 2);
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert_eq!(imported.property_assertions.len(), 2);
        let loaded = target
            .load_investigation(imported.investigation.id)
            .expect("load");
        assert_eq!(loaded.property_assertions.len(), 2);
        let active: Vec<_> = loaded
            .property_assertions
            .iter()
            .filter(|assertion| assertion.is_active())
            .collect();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].value, "New Co");
        assert_eq!(active[0].provenance, crate::model::Provenance::Analyst);
        let renamed = import_investigation(&mut store, &export_dir, &paths, true).expect("rename");
        assert_ne!(renamed.investigation.id, investigation.id);
        for assertion in &renamed.property_assertions {
            assert_eq!(assertion.investigation_id, renamed.investigation.id);
            assert!(
                renamed
                    .entities
                    .iter()
                    .any(|entity| entity.id == assertion.entity_id)
            );
        }
    }

    #[test]
    fn format5_round_trip_preserves_validity_windows() {
        use chrono::{TimeZone, Utc};

        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Validity Archive", "")
            .expect("created");
        let domain = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("domain");
        let ip = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Ip,
                "192.0.2.10",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("ip");
        let from = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).single().unwrap();
        let to = Utc.with_ymd_and_hms(2024, 6, 30, 0, 0, 0).single().unwrap();
        let relationship_id = store
            .link_entities_with_validity(
                investigation.id,
                domain,
                crate::model::relation::RESOLVES_TO,
                ip,
                crate::model::Provenance::Analyst,
                crate::model::Confidence::High,
                &[],
                Some(from),
                Some(to),
            )
            .expect("link");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    domain,
                    "registrar",
                    "Example Registrar",
                    crate::model::Provenance::Analyst,
                )
                .with_validity(Some(from), Some(to)),
            )
            .expect("assert");
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_investigation(&mut store, investigation.id, directory.path(), &export_dir)
            .expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, 5);
        let exported_rel = manifest
            .data
            .relationships
            .iter()
            .find(|item| item.id == relationship_id)
            .expect("rel");
        assert_eq!(exported_rel.valid_from, Some(from));
        assert_eq!(exported_rel.valid_to, Some(to));
        assert_eq!(manifest.data.property_assertions[0].valid_from, Some(from));
        assert_eq!(manifest.data.property_assertions[0].valid_to, Some(to));
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        let loaded = target
            .load_investigation(imported.investigation.id)
            .expect("load");
        assert_eq!(loaded.relationships[0].valid_from, Some(from));
        assert_eq!(loaded.relationships[0].valid_to, Some(to));
        assert_eq!(loaded.property_assertions[0].valid_from, Some(from));
        assert_eq!(loaded.property_assertions[0].valid_to, Some(to));
    }

    #[test]
    fn format5_round_trip_preserves_admiralty_ratings() {
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Admiralty Archive", "")
            .expect("created");
        let source = store
            .add_source(crate::storage::NewSourceRecord {
                investigation_id: investigation.id,
                page_id: None,
                job_id: None,
                source: crate::model::NewSource {
                    kind: crate::model::SourceKind::Web,
                    title: "Wire".into(),
                    url: Some("https://news.example/a".into()),
                    retrieved_at: crate::model::now(),
                    published_at: None,
                    author: None,
                    collector: None,
                    content_hash: None,
                    snapshot_path: None,
                    content: String::new(),
                    fields: crate::model::Fields::new(),
                    provenance: crate::model::Provenance::External,
                },
            })
            .expect("source");
        store
            .set_source_admiralty(
                source.id,
                Some(crate::model::AdmiraltyRating::parse("B2").expect("B2")),
            )
            .expect("grade source");
        let finding = store
            .create_finding(crate::storage::NewFinding {
                investigation_id: investigation.id,
                page_id: None,
                title: "Claim".into(),
                details: String::new(),
                confidence: crate::model::Confidence::Medium,
                provenance: crate::model::Provenance::Analyst,
                source_ids: vec![source.id],
            })
            .expect("finding");
        store
            .set_finding_admiralty(
                finding.id,
                Some(crate::model::AdmiraltyRating::parse("C3").expect("C3")),
            )
            .expect("grade finding");
        let entity = store
            .add_entity(
                investigation.id,
                crate::model::EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("entity");
        let assertion = store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    entity,
                    "registrar",
                    "Example",
                    crate::model::Provenance::Analyst,
                )
                .with_admiralty(Some(
                    crate::model::AdmiraltyRating::parse("A1").expect("A1"),
                )),
            )
            .expect("assert");
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        export_investigation(&mut store, investigation.id, directory.path(), &export_dir)
            .expect("export");
        let text = fs::read_to_string(export_dir.join(MANIFEST_NAME)).expect("manifest");
        let manifest: ArchiveManifest = serde_json::from_str(&text).expect("parse");
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(
            manifest.data.sources[0].admiralty.map(|g| g.as_str()),
            Some("B2")
        );
        assert_eq!(
            manifest.data.findings[0].admiralty.map(|g| g.as_str()),
            Some("C3")
        );
        assert_eq!(
            manifest
                .data
                .property_assertions
                .iter()
                .find(|item| item.id == assertion.id)
                .expect("assertion")
                .admiralty
                .map(|g| g.as_str()),
            Some("A1")
        );
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        let loaded = target
            .load_investigation(imported.investigation.id)
            .expect("load");
        assert_eq!(loaded.sources[0].admiralty.map(|g| g.as_str()), Some("B2"));
        assert_eq!(loaded.findings[0].admiralty.map(|g| g.as_str()), Some("C3"));
        assert_eq!(
            loaded
                .property_assertions
                .iter()
                .find(|item| item.id == assertion.id)
                .expect("assertion")
                .admiralty
                .map(|g| g.as_str()),
            Some("A1")
        );
    }

    #[test]
    fn format4_import_synthesizes_active_assertions_from_fields() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture_dir = directory.path().join("v4");
        fs::create_dir_all(&fixture_dir).expect("dirs");
        let stamp = crate::model::now();
        let investigation_id = uuid::Uuid::new_v4();
        let entity_id = uuid::Uuid::new_v4();
        let mut fields = crate::model::Fields::new();
        fields.push("registrar", "Example");
        fields.push("asn", "AS64500");
        let data = crate::model::InvestigationData {
            investigation: crate::model::Investigation {
                id: investigation_id,
                name: "v4 fields".into(),
                description: String::new(),
                tags: Vec::new(),
                marking: crate::model::Marking::Unmarked,
                created_at: stamp,
                updated_at: stamp,
            },
            pages: Vec::new(),
            sources: Vec::new(),
            findings: Vec::new(),
            entities: vec![crate::model::Entity {
                id: entity_id,
                investigation_id,
                seq: 1,
                kind: crate::model::EntityKind::Domain,
                value: "example.com".into(),
                label: String::new(),
                notes: String::new(),
                provenance: crate::model::Provenance::Collected,
                fields,
                source_ids: Vec::new(),
                created_at: stamp,
                updated_at: stamp,
            }],
            relationships: Vec::new(),
            notes: Vec::new(),
            artifacts: Vec::new(),
            timeline: Vec::new(),
            jobs: Vec::new(),
            agent_runs: Vec::new(),
            proposals: Vec::new(),
            page_entities: Vec::new(),
            resolutions: Vec::new(),
            events: Vec::new(),
            audit: Vec::new(),
            members: Vec::new(),
            property_assertions: Vec::new(),
            hypotheses: Vec::new(),
            hypothesis_evidence: Vec::new(),
            saved_views: Vec::new(),
            ontology_schema: None,
            watch_rules: Vec::new(),
            alerts: Vec::new(),
            resolution_rejections: Vec::new(),
        };
        let manifest = ArchiveManifest {
            format: "os-int-investigation".into(),
            format_version: 4,
            exported_at: stamp.to_rfc3339(),
            audit_chain_head: None,
            audit_entry_count: None,
            redaction: None,
            data,
        };
        fs::write(
            fixture_dir.join(MANIFEST_NAME),
            serde_json::to_string_pretty(&manifest).expect("json"),
        )
        .expect("write");
        let mut store = Store::open_in_memory().expect("store");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut store, &fixture_dir, &paths, false).expect("import v4");
        assert!(imported.property_assertions.is_empty());
        let loaded = store
            .load_investigation(imported.investigation.id)
            .expect("load");
        assert_eq!(loaded.property_assertions.len(), 2);
        assert!(
            loaded
                .property_assertions
                .iter()
                .all(|assertion| assertion.is_active()
                    && assertion.provenance == crate::model::Provenance::Collected)
        );
    }

    #[test]
    fn format5_import_allows_superseded_assertion_before_successor() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture_dir = directory.path().join("order");
        fs::create_dir_all(&fixture_dir).expect("dirs");
        let stamp = crate::model::now();
        let later = stamp + chrono::Duration::seconds(1);
        let investigation_id = uuid::Uuid::new_v4();
        let entity_id = uuid::Uuid::new_v4();
        let old_id = uuid::Uuid::from_u128(1);
        let new_id = uuid::Uuid::from_u128(2);
        let mut fields = crate::model::Fields::new();
        fields.push("registrar", "New Co");
        let mut data = crate::model::InvestigationData::empty(crate::model::Investigation {
            id: investigation_id,
            name: "order fk".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: stamp,
            updated_at: later,
        });
        data.entities.push(crate::model::Entity {
            id: entity_id,
            investigation_id,
            seq: 1,
            kind: crate::model::EntityKind::Domain,
            value: "example.com".into(),
            label: String::new(),
            notes: String::new(),
            provenance: crate::model::Provenance::Collected,
            fields,
            source_ids: Vec::new(),
            created_at: stamp,
            updated_at: later,
        });
        data.property_assertions = vec![
            crate::model::PropertyAssertion {
                id: old_id,
                investigation_id,
                entity_id,
                key: "registrar".into(),
                value: "Old Co".into(),
                provenance: crate::model::Provenance::Collected,
                confidence: crate::model::Confidence::Unknown,
                source_id: None,
                asserted_by: String::new(),
                asserted_at: stamp,
                superseded_at: Some(later),
                superseded_by: Some(new_id),
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
            crate::model::PropertyAssertion {
                id: new_id,
                investigation_id,
                entity_id,
                key: "registrar".into(),
                value: "New Co".into(),
                provenance: crate::model::Provenance::Analyst,
                confidence: crate::model::Confidence::Unknown,
                source_id: None,
                asserted_by: String::new(),
                asserted_at: later,
                superseded_at: None,
                superseded_by: None,
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
        ];
        let manifest = ArchiveManifest {
            format: "os-int-investigation".into(),
            format_version: 5,
            exported_at: later.to_rfc3339(),
            audit_chain_head: None,
            audit_entry_count: None,
            redaction: None,
            data,
        };
        fs::write(
            fixture_dir.join(MANIFEST_NAME),
            serde_json::to_string_pretty(&manifest).expect("json"),
        )
        .expect("write");
        let mut store = Store::open_in_memory().expect("store");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut store, &fixture_dir, &paths, false).expect("import ordered");
        let loaded = store
            .load_investigation(imported.investigation.id)
            .expect("load");
        assert_eq!(loaded.property_assertions.len(), 2);
        let old = loaded
            .property_assertions
            .iter()
            .find(|assertion| assertion.value == "Old Co")
            .expect("old");
        let new = loaded
            .property_assertions
            .iter()
            .find(|assertion| assertion.value == "New Co")
            .expect("new");
        assert_eq!(old.superseded_by, Some(new.id));
        assert!(old.superseded_at.is_some());
        assert!(new.is_active());
    }

    #[test]
    fn format5_import_rejects_invalid_assertion_provenance() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture_dir = directory.path().join("bad");
        fs::create_dir_all(&fixture_dir).expect("dirs");
        let stamp = crate::model::now();
        let investigation_id = uuid::Uuid::new_v4();
        let entity_id = uuid::Uuid::new_v4();
        let assertion_id = uuid::Uuid::new_v4();
        let mut data = crate::model::InvestigationData::empty(crate::model::Investigation {
            id: investigation_id,
            name: "bad provenance".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: crate::model::Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        });
        data.entities.push(crate::model::Entity {
            id: entity_id,
            investigation_id,
            seq: 1,
            kind: crate::model::EntityKind::Domain,
            value: "example.com".into(),
            label: String::new(),
            notes: String::new(),
            provenance: crate::model::Provenance::Collected,
            fields: crate::model::Fields::new(),
            source_ids: Vec::new(),
            created_at: stamp,
            updated_at: stamp,
        });
        // Build JSON with an invalid provenance string that serde cannot map onto the enum.
        let mut value = serde_json::to_value(ArchiveManifest {
            format: "os-int-investigation".into(),
            format_version: 5,
            exported_at: stamp.to_rfc3339(),
            audit_chain_head: None,
            audit_entry_count: None,
            redaction: None,
            data,
        })
        .expect("value");
        value["data"]["property_assertions"] = serde_json::json!([{
            "id": assertion_id,
            "investigation_id": investigation_id,
            "entity_id": entity_id,
            "key": "registrar",
            "value": "X",
            "provenance": "bogus",
            "confidence": "unknown",
            "asserted_by": "",
            "asserted_at": stamp.to_rfc3339(),
        }]);
        fs::write(
            fixture_dir.join(MANIFEST_NAME),
            serde_json::to_string_pretty(&value).expect("json"),
        )
        .expect("write");
        let mut store = Store::open_in_memory().expect("store");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let error = import_investigation(&mut store, &fixture_dir, &paths, false)
            .expect_err("bogus provenance");
        let message = format!("{error:#}");
        assert!(
            message.contains("provenance")
                || message.contains("unknown")
                || message.contains("JSON"),
            "{message}"
        );
    }

    #[test]
    fn redacted_archive_round_trips_with_clean_audit_and_doctor() {
        use crate::model::{
            Entity, EntityKind, Fields, Marking, OBJECT_MARKING_FIELD, Provenance, Source,
            SourceKind, now, redact_investigation, verify_audit_chain,
        };

        const CANARY: &str = "CANARY_RED_99";
        let timestamp = now();
        let mut store = Store::open_in_memory().expect("store");
        let investigation = store
            .create_investigation("Redaction Round Trip", "")
            .expect("case");
        store
            .set_marking(investigation.id, Marking::TlpClear)
            .expect("case marking");
        let mut data = store.load_investigation(investigation.id).expect("load");
        let mut red_fields = Fields::new();
        red_fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: investigation.id,
            seq: 99,
            kind: EntityKind::Domain,
            value: CANARY.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: red_fields.clone(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.entities.push(Entity {
            id: Uuid::new_v4(),
            investigation_id: investigation.id,
            seq: 100,
            kind: EntityKind::Domain,
            value: "keep.example".into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.sources.push(Source {
            id: Uuid::new_v4(),
            investigation_id: investigation.id,
            seq: 99,
            kind: SourceKind::Manual,
            title: "red source".into(),
            url: Some(format!("https://evil.example/{CANARY}")),
            retrieved_at: timestamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: CANARY.into(),
            fields: red_fields,
            notes: String::new(),
            provenance: Provenance::External,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        let (redacted, manifest) = redact_investigation(&data, Marking::TlpGreen);
        assert_eq!(manifest.counts.entities, 1);
        assert_eq!(manifest.counts.sources, 1);
        let json = serde_json::to_string(&redacted).expect("json");
        assert!(!json.contains(CANARY));
        let directory = tempfile::tempdir().expect("tempdir");
        let export_dir = directory.path().join("archive");
        let (path, embedded) = export_data_with_ceiling(
            &data,
            directory.path(),
            &export_dir,
            Some(Marking::TlpGreen),
        )
        .expect("export");
        assert!(embedded.expect("manifest").total_redacted >= 2);
        let text = fs::read_to_string(&path).expect("read");
        assert!(!text.contains(CANARY));
        let mut target = Store::open_in_memory().expect("target");
        let paths = crate::paths::AppPaths::new(
            directory.path().join("cfg"),
            directory.path().join("data"),
        );
        paths.ensure_dirs().expect("dirs");
        let imported =
            import_investigation(&mut target, &export_dir, &paths, false).expect("import");
        assert!(
            !serde_json::to_string(&imported)
                .expect("ser")
                .contains(CANARY)
        );
        assert!(
            imported
                .entities
                .iter()
                .any(|entity| entity.value == "keep.example")
        );
        assert!(verify_audit_chain(&imported.audit).valid);
        let report = target
            .verify_audit(imported.investigation.id)
            .expect("verify");
        assert!(report.valid);
        assert_eq!(target.integrity_check().expect("integrity"), "ok");
    }

    #[test]
    fn redacted_export_does_not_copy_stripped_source_artifact_files() {
        use crate::model::{
            Artifact, ArtifactKind, Entity, EntityKind, Fields, Marking, OBJECT_MARKING_FIELD,
            Provenance, Source, SourceKind, now,
        };

        const CANARY: &str = "CANARY_RED_99";
        let timestamp = now();
        let directory = tempfile::tempdir().expect("tempdir");
        let files_root = directory.path().join("case-files");
        fs::create_dir_all(files_root.join("files")).expect("files dir");
        let red_relative = format!("files/red-{CANARY}.bin");
        let clear_relative = "files/clear.bin".to_string();
        fs::write(files_root.join(&red_relative), CANARY.as_bytes()).expect("red file");
        fs::write(files_root.join(&clear_relative), b"ok").expect("clear file");

        let investigation_id = Uuid::new_v4();
        let mut data = InvestigationData::empty(crate::model::Investigation {
            id: investigation_id,
            name: "Artifact leak fixture".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::TlpClear,
            created_at: timestamp,
            updated_at: timestamp,
        });
        let mut red_fields = Fields::new();
        red_fields.set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        let red_entity = Uuid::new_v4();
        let red_source = Uuid::new_v4();
        let clear_source = Uuid::new_v4();
        data.entities.push(Entity {
            id: red_entity,
            investigation_id,
            seq: 1,
            kind: EntityKind::Domain,
            value: CANARY.into(),
            label: String::new(),
            notes: String::new(),
            provenance: Provenance::Analyst,
            fields: red_fields.clone(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        });
        data.sources.push(Source {
            id: red_source,
            investigation_id,
            seq: 1,
            kind: SourceKind::Manual,
            title: "red".into(),
            url: Some(format!("https://evil.example/{CANARY}")),
            retrieved_at: timestamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: Some(format!("snapshots/{CANARY}.bin")),
            content: CANARY.into(),
            fields: red_fields,
            notes: String::new(),
            provenance: Provenance::External,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        data.sources.push(Source {
            id: clear_source,
            investigation_id,
            seq: 2,
            kind: SourceKind::Manual,
            title: "clear".into(),
            url: Some("https://clear.example/".into()),
            retrieved_at: timestamp,
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: "ok".into(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::External,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        fs::create_dir_all(files_root.join("snapshots")).expect("snap dir");
        fs::write(
            files_root.join(format!("snapshots/{CANARY}.bin")),
            CANARY.as_bytes(),
        )
        .expect("snap");
        data.artifacts.push(Artifact {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            page_id: None,
            kind: ArtifactKind::Snapshot,
            name: format!("red-{CANARY}.bin"),
            path: red_relative.clone(),
            mime: None,
            size_bytes: CANARY.len() as i64,
            sha256: None,
            fields: Fields::new(),
            source_id: Some(red_source),
            created_at: timestamp,
        });
        data.artifacts.push(Artifact {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 2,
            page_id: None,
            kind: ArtifactKind::File,
            name: "clear.bin".into(),
            path: clear_relative.clone(),
            mime: None,
            size_bytes: 2,
            sha256: None,
            fields: Fields::new(),
            source_id: Some(clear_source),
            created_at: timestamp,
        });

        let export_dir = directory.path().join("archive");
        let (manifest_path, redaction) =
            export_data_with_ceiling(&data, &files_root, &export_dir, Some(Marking::TlpGreen))
                .expect("export");
        let text = fs::read_to_string(&manifest_path).expect("manifest");
        assert!(!text.contains(CANARY), "canary leaked in archive JSON");
        assert!(redaction.expect("redaction").total_redacted >= 2);
        assert!(
            !export_dir.join("files").join(&red_relative).exists(),
            "stripped red artifact file was copied into the export"
        );
        assert!(
            !export_dir
                .join("files")
                .join(format!("snapshots/{CANARY}.bin"))
                .exists(),
            "stripped source snapshot was copied into the export"
        );
        assert!(
            export_dir.join("files").join(&clear_relative).exists(),
            "clear artifact should still be copied"
        );
    }
}
