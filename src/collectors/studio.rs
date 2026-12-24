//! Collector & sidecar registry assembly and manifest dry-run validation.
//!
//! Reads the built-in [`CollectorRegistry`] and configured `[[collectors.external]]` /
//! `[[tools.custom]]` entries. Never executes a program, never writes SQLite, and
//! never probes the network. Active tools, shell programs, and shell metacharacters
//! are refused.

use std::path::Path;

use serde::Deserialize;
use uuid::Uuid;

use super::external::ExternalCollector;
use super::{Collector, CollectorRegistry};
use crate::config::{ApiConnectorConfig, Config, ExternalCollectorConfig, ToolDefinitionConfig};
use crate::model::{
    COLLECTOR_MODE_ACTIVE_REFUSED, COLLECTOR_MODE_PASSIVE, COLLECTOR_PROVENANCE_BADGE,
    COLLECTOR_TIER_BUILT_IN, COLLECTOR_TIER_CUSTOM, CollectorRegistryRow, CollectorStudioOptions,
    CollectorStudioView, InvestigationData, MAX_SIDECAR_MANIFEST_BYTES, SidecarManifestSummary,
    SidecarManifestValidationReport, TargetKind, assemble_collector_studio,
    snapshot_coverage_for_case,
};
use crate::tools::Activity;
use crate::tools::registry::custom_tool;

const SHELL_PROGRAMS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "csh",
    "tcsh",
    "ksh",
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
];

/// Builds the read-only collector studio view.
pub fn build_collector_studio(
    config: &Config,
    data: Option<&InvestigationData>,
    options: &CollectorStudioOptions,
) -> CollectorStudioView {
    let rows = registry_rows(config);
    match data {
        Some(investigation) => {
            let (total, coverage) = snapshot_coverage_for_case(investigation, options.max_marking);
            assemble_collector_studio(
                rows,
                Some(investigation.investigation.id),
                options,
                Some(total),
                &coverage,
            )
        }
        None => assemble_collector_studio(rows, None, options, None, &[]),
    }
}

/// Dry-run validation of a custom tool or sidecar manifest. Zero execution.
pub fn validate_sidecar_manifest(
    format: &str,
    manifest_text: &str,
) -> SidecarManifestValidationReport {
    if manifest_text.len() > MAX_SIDECAR_MANIFEST_BYTES {
        return SidecarManifestValidationReport::refused(format!(
            "manifest exceeds the {MAX_SIDECAR_MANIFEST_BYTES} byte (64 KiB) cap"
        ));
    }
    let normalized = format.trim().to_ascii_lowercase();
    if normalized != "toml" && normalized != "json" {
        return SidecarManifestValidationReport::refused(format!(
            "unknown manifest format {format:?}; expected toml or json"
        ));
    }
    match parse_manifest_entries(&normalized, manifest_text) {
        Ok(entries) => validate_parsed_entries(entries),
        Err(reason) => SidecarManifestValidationReport::refused(reason),
    }
}

fn registry_rows(config: &Config) -> Vec<CollectorRegistryRow> {
    let mut rows = Vec::new();
    let registry = CollectorRegistry::builtin();
    for collector in registry.all() {
        rows.push(row_from_builtin(collector.as_ref()));
    }
    for entry in &config.collectors.external {
        rows.push(row_from_external(entry));
    }
    for connector in &config.collectors.api {
        if connector.enabled {
            rows.push(row_from_api_connector(connector));
        }
    }
    for tool in &config.tools.custom {
        rows.push(row_from_custom_tool(tool));
    }
    rows.sort_by_key(|row| row.id.to_ascii_lowercase());
    rows
}

fn row_from_builtin(collector: &dyn Collector) -> CollectorRegistryRow {
    let kinds = supported_kinds(|kind| collector.accepts(kind));
    CollectorRegistryRow {
        id: collector.id().to_string(),
        name: collector.label().to_string(),
        source_tier: COLLECTOR_TIER_BUILT_IN.to_string(),
        mode: COLLECTOR_MODE_PASSIVE.to_string(),
        admitted: collector.activity() == Activity::Passive,
        refusal_reason: None,
        supported_entity_kinds: kinds,
        provenance: COLLECTOR_PROVENANCE_BADGE.to_string(),
        description: collector.description().to_string(),
        rate_limit_hint: Some(rate_limit_hint(collector.needs_network(), None)),
        requires_api_key: false,
        offline_safe: !collector.needs_network(),
        snapshot_count: None,
        latest_captured_at: None,
    }
}

fn row_from_external(config: &ExternalCollectorConfig) -> CollectorRegistryRow {
    let kinds = parsed_kinds(&config.accepts);
    let refusal = external_refusal_reason(config);
    let admitted = refusal.is_none();
    let active = Activity::parse(&config.activity) == Activity::Active;
    CollectorRegistryRow {
        id: fallback_id(&config.id, "unnamed-sidecar"),
        name: if config.label.trim().is_empty() {
            fallback_id(&config.id, "unnamed-sidecar")
        } else {
            config.label.trim().to_string()
        },
        source_tier: COLLECTOR_TIER_CUSTOM.to_string(),
        mode: if admitted {
            COLLECTOR_MODE_PASSIVE.to_string()
        } else {
            COLLECTOR_MODE_ACTIVE_REFUSED.to_string()
        },
        admitted,
        refusal_reason: refusal,
        supported_entity_kinds: kinds,
        provenance: COLLECTOR_PROVENANCE_BADGE.to_string(),
        description: if config.description.trim().is_empty() {
            format!(
                "External connector {}",
                fallback_id(&config.id, "unnamed-sidecar")
            )
        } else {
            config.description.trim().to_string()
        },
        rate_limit_hint: Some(format!(
            "sidecar timeout {}s; argv only, no shell",
            config.timeout_seconds.max(1)
        )),
        requires_api_key: false,
        offline_safe: true,
        snapshot_count: None,
        latest_captured_at: None,
    }
    .tap_active(active)
}

trait ActiveMode {
    fn tap_active(self, active: bool) -> Self;
}

impl ActiveMode for CollectorRegistryRow {
    fn tap_active(mut self, active: bool) -> Self {
        if active {
            self.mode = COLLECTOR_MODE_ACTIVE_REFUSED.to_string();
        }
        self
    }
}

fn row_from_api_connector(config: &ApiConnectorConfig) -> CollectorRegistryRow {
    let id = config.id.trim().to_ascii_lowercase();
    let (name, description, kinds, requires_key) = match id.as_str() {
        "urlscan" => (
            "URLScan".to_string(),
            "URLScan search (user-configured)".to_string(),
            vec!["domain".into(), "url".into(), "ip".into()],
            false,
        ),
        "otx" => (
            "OTX".to_string(),
            "OTX indicator lookup (user-configured API key)".to_string(),
            vec!["domain".into(), "ip".into(), "url".into()],
            true,
        ),
        other => (
            other.to_string(),
            format!("Unknown API connector {other}"),
            Vec::new(),
            true,
        ),
    };
    let admitted = id == "urlscan" || id == "otx";
    CollectorRegistryRow {
        id: if id.is_empty() {
            "unnamed-api".into()
        } else {
            id
        },
        name,
        source_tier: COLLECTOR_TIER_CUSTOM.to_string(),
        mode: if admitted {
            COLLECTOR_MODE_PASSIVE.to_string()
        } else {
            COLLECTOR_MODE_ACTIVE_REFUSED.to_string()
        },
        admitted,
        refusal_reason: if admitted {
            None
        } else {
            Some("unknown API connector; built-in ids are urlscan and otx".into())
        },
        supported_entity_kinds: kinds,
        provenance: COLLECTOR_PROVENANCE_BADGE.to_string(),
        description,
        rate_limit_hint: Some(format!(
            "{} requests/minute",
            if config.rate_limit_per_minute == 0 {
                30
            } else {
                config.rate_limit_per_minute
            }
        )),
        requires_api_key: requires_key,
        offline_safe: false,
        snapshot_count: None,
        latest_captured_at: None,
    }
}

fn row_from_custom_tool(config: &ToolDefinitionConfig) -> CollectorRegistryRow {
    let (_definition, problem) = custom_tool(config);
    let shell = shell_refusal(&config.program, &config.args);
    let refusal = problem.or(shell);
    let admitted = refusal.is_none();
    CollectorRegistryRow {
        id: fallback_id(&config.name, "unnamed-tool"),
        name: fallback_id(&config.name, "unnamed-tool"),
        source_tier: COLLECTOR_TIER_CUSTOM.to_string(),
        mode: if admitted {
            COLLECTOR_MODE_PASSIVE.to_string()
        } else {
            COLLECTOR_MODE_ACTIVE_REFUSED.to_string()
        },
        admitted,
        refusal_reason: refusal,
        supported_entity_kinds: parsed_kinds(&config.accepts),
        provenance: COLLECTOR_PROVENANCE_BADGE.to_string(),
        description: if config.description.trim().is_empty() {
            format!("Custom tool {}", fallback_id(&config.name, "unnamed-tool"))
        } else {
            config.description.trim().to_string()
        },
        rate_limit_hint: Some(format!(
            "tool timeout {}s; argv only, no shell",
            config.timeout_seconds.max(1)
        )),
        requires_api_key: false,
        offline_safe: true,
        snapshot_count: None,
        latest_captured_at: None,
    }
}

fn external_refusal_reason(config: &ExternalCollectorConfig) -> Option<String> {
    if let Some(reason) = shell_refusal(&config.program, &config.args) {
        return Some(reason);
    }
    ExternalCollector::from_config(config).err()
}

fn shell_refusal(program: &str, args: &[String]) -> Option<String> {
    if program_invokes_shell(program) {
        return Some(format!(
            "program {:?} invokes a shell; os-int never executes a shell",
            program.trim()
        ));
    }
    if args.iter().any(|arg| looks_like_shell_argument(arg)) {
        return Some(
            "manifest arguments contain shell syntax; os-int passes an explicit argv and never uses a shell"
                .into(),
        );
    }
    None
}

fn program_invokes_shell(program: &str) -> bool {
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return false;
    }
    let name = Path::new(trimmed)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    SHELL_PROGRAMS.iter().any(|shell| *shell == name)
}

fn looks_like_shell_argument(arg: &str) -> bool {
    arg.contains('|')
        || arg.contains(';')
        || arg.contains("&&")
        || arg.contains("||")
        || arg.contains('`')
        || arg.contains("$(")
        || arg.contains('\n')
}

fn supported_kinds(accepts: impl Fn(TargetKind) -> bool) -> Vec<String> {
    let mut kinds: Vec<String> = TargetKind::ALL
        .iter()
        .copied()
        .filter(|kind| accepts(*kind))
        .map(|kind| kind.as_str().to_string())
        .collect();
    kinds.sort_by_key(|kind| kind.to_ascii_lowercase());
    kinds
}

fn parsed_kinds(raw: &[String]) -> Vec<String> {
    let mut kinds: Vec<String> = raw
        .iter()
        .filter_map(|kind| TargetKind::parse(kind))
        .map(|kind| kind.as_str().to_string())
        .collect();
    kinds.sort_by_key(|kind| kind.to_ascii_lowercase());
    kinds.dedup();
    kinds
}

fn fallback_id(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn rate_limit_hint(needs_network: bool, per_minute: Option<u32>) -> String {
    if let Some(limit) = per_minute {
        return format!("{limit} requests/minute");
    }
    if needs_network {
        "public lookup; honor remote service limits".into()
    } else {
        "offline; no network".into()
    }
}

#[derive(Debug, Deserialize)]
struct ManifestEnvelope {
    #[serde(default)]
    collectors: Option<ManifestCollectors>,
    #[serde(default)]
    tools: Option<ManifestTools>,
    #[serde(default)]
    external: Option<Vec<ExternalCollectorConfig>>,
    #[serde(default)]
    custom: Option<Vec<ToolDefinitionConfig>>,
    #[serde(flatten)]
    sidecar: ExternalCollectorConfig,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    parser: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ManifestCollectors {
    #[serde(default)]
    external: Vec<ExternalCollectorConfig>,
}

#[derive(Debug, Deserialize)]
struct ManifestTools {
    #[serde(default)]
    custom: Vec<ToolDefinitionConfig>,
}

#[derive(Debug)]
enum ManifestEntry {
    External(ExternalCollectorConfig),
    Tool(ToolDefinitionConfig),
}

fn parse_manifest_entries(format: &str, text: &str) -> Result<Vec<ManifestEntry>, String> {
    if format == "json" {
        parse_json_entries(text)
    } else {
        parse_toml_entries(text)
    }
}

fn parse_json_entries(text: &str) -> Result<Vec<ManifestEntry>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid JSON manifest: {error}"))?;
    if let Ok(envelope) = serde_json::from_value::<ManifestEnvelope>(value.clone()) {
        let entries = entries_from_envelope(envelope);
        if !entries.is_empty() {
            return Ok(entries);
        }
    }
    if let Ok(list) = serde_json::from_value::<Vec<ExternalCollectorConfig>>(value.clone())
        && !list.is_empty()
    {
        return Ok(list.into_iter().map(ManifestEntry::External).collect());
    }
    if let Ok(tool) = serde_json::from_value::<ToolDefinitionConfig>(value.clone())
        && !tool.name.trim().is_empty()
    {
        return Ok(vec![ManifestEntry::Tool(tool)]);
    }
    if let Ok(sidecar) = serde_json::from_value::<ExternalCollectorConfig>(value)
        && (!sidecar.id.trim().is_empty() || !sidecar.program.trim().is_empty())
    {
        return Ok(vec![ManifestEntry::External(sidecar)]);
    }
    Err("JSON manifest did not contain a sidecar or custom tool object".into())
}

fn parse_toml_entries(text: &str) -> Result<Vec<ManifestEntry>, String> {
    if let Ok(envelope) = toml::from_str::<ManifestEnvelope>(text) {
        let entries = entries_from_envelope(envelope);
        if !entries.is_empty() {
            return Ok(entries);
        }
    }
    if let Ok(config) = toml::from_str::<Config>(text) {
        let mut entries = Vec::new();
        for sidecar in config.collectors.external {
            entries.push(ManifestEntry::External(sidecar));
        }
        for tool in config.tools.custom {
            entries.push(ManifestEntry::Tool(tool));
        }
        if !entries.is_empty() {
            return Ok(entries);
        }
    }
    if let Ok(sidecar) = toml::from_str::<ExternalCollectorConfig>(text)
        && (!sidecar.id.trim().is_empty() || !sidecar.program.trim().is_empty())
    {
        return Ok(vec![ManifestEntry::External(sidecar)]);
    }
    if let Ok(tool) = toml::from_str::<ToolDefinitionConfig>(text)
        && !tool.name.trim().is_empty()
    {
        return Ok(vec![ManifestEntry::Tool(tool)]);
    }
    Err("TOML manifest did not contain a sidecar or custom tool table".into())
}

fn entries_from_envelope(envelope: ManifestEnvelope) -> Vec<ManifestEntry> {
    let mut entries = Vec::new();
    if let Some(collectors) = envelope.collectors {
        for sidecar in collectors.external {
            entries.push(ManifestEntry::External(sidecar));
        }
    }
    if let Some(tools) = envelope.tools {
        for tool in tools.custom {
            entries.push(ManifestEntry::Tool(tool));
        }
    }
    if let Some(external) = envelope.external {
        for sidecar in external {
            entries.push(ManifestEntry::External(sidecar));
        }
    }
    if let Some(custom) = envelope.custom {
        for tool in custom {
            entries.push(ManifestEntry::Tool(tool));
        }
    }
    if entries.is_empty() {
        if let Some(name) = envelope
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            entries.push(ManifestEntry::Tool(ToolDefinitionConfig {
                name: name.to_string(),
                program: envelope.sidecar.program.clone(),
                args: envelope.sidecar.args.clone(),
                accepts: envelope.sidecar.accepts.clone(),
                description: envelope.sidecar.description.clone(),
                timeout_seconds: envelope.sidecar.timeout_seconds,
                parser: envelope.parser.unwrap_or_else(|| "text".into()),
                activity: envelope.sidecar.activity.clone(),
            }));
        } else if !envelope.sidecar.id.trim().is_empty()
            || !envelope.sidecar.program.trim().is_empty()
        {
            entries.push(ManifestEntry::External(envelope.sidecar));
        }
    }
    entries
}

fn validate_parsed_entries(entries: Vec<ManifestEntry>) -> SidecarManifestValidationReport {
    let mut refusal_reasons = Vec::new();
    let warnings = Vec::new();
    let mut parsed = None;
    let mut all_admitted = true;
    let mut all_passive = true;
    for entry in &entries {
        match entry {
            ManifestEntry::External(config) => {
                if parsed.is_none() {
                    parsed = Some(SidecarManifestSummary {
                        tool_name: fallback_id(&config.id, "unnamed-sidecar"),
                        mode: if Activity::parse(&config.activity) == Activity::Active {
                            "active".into()
                        } else {
                            "passive".into()
                        },
                        supported_entity_kinds: parsed_kinds(&config.accepts),
                    });
                }
                if let Some(reason) = external_refusal_reason(config) {
                    all_admitted = false;
                    refusal_reasons.push(reason);
                }
                if Activity::parse(&config.activity) == Activity::Active {
                    all_passive = false;
                }
            }
            ManifestEntry::Tool(config) => {
                if parsed.is_none() {
                    parsed = Some(SidecarManifestSummary {
                        tool_name: fallback_id(&config.name, "unnamed-tool"),
                        mode: if Activity::parse(&config.activity) == Activity::Active {
                            "active".into()
                        } else {
                            "passive".into()
                        },
                        supported_entity_kinds: parsed_kinds(&config.accepts),
                    });
                }
                let (_definition, problem) = custom_tool(config);
                if let Some(reason) =
                    problem.or_else(|| shell_refusal(&config.program, &config.args))
                {
                    all_admitted = false;
                    refusal_reasons.push(reason);
                }
                if Activity::parse(&config.activity) == Activity::Active {
                    all_passive = false;
                }
            }
        }
    }
    if entries.is_empty() {
        return SidecarManifestValidationReport::refused(
            "manifest did not contain a sidecar or custom tool",
        );
    }
    let valid = refusal_reasons.is_empty();
    SidecarManifestValidationReport {
        valid,
        admitted: all_admitted && valid,
        passive_compliant: all_passive && all_admitted,
        zero_execution: true,
        zero_writeback: true,
        refusal_reasons,
        warnings,
        parsed,
    }
}

/// Investigation id helper kept for query callers that already resolved a case.
pub fn studio_investigation_id(data: &InvestigationData) -> Uuid {
    data.investigation.id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, ExternalCollectorConfig, ToolDefinitionConfig};
    use crate::model::{
        CollectorSnapshotFilter, Fields, Investigation, InvestigationData, Marking, Provenance,
        Source, SourceKind, list_collector_snapshots, now,
    };

    fn empty_config() -> Config {
        Config::default()
    }

    fn passive_sidecar() -> ExternalCollectorConfig {
        ExternalCollectorConfig {
            id: "hello-batch".into(),
            label: "Hello batch".into(),
            description: "Example sidecar that emits an Evidence Batch".into(),
            program: "python3".into(),
            args: vec![
                "hello_batch.py".into(),
                "--target".into(),
                "{target}".into(),
                "--kind".into(),
                "{kind}".into(),
            ],
            accepts: vec!["domain".into(), "email".into()],
            activity: "passive".into(),
            runs_by_default: false,
            ..ExternalCollectorConfig::default()
        }
    }

    fn active_sidecar() -> ExternalCollectorConfig {
        ExternalCollectorConfig {
            id: "probe".into(),
            program: "probe".into(),
            args: vec!["{target}".into()],
            accepts: vec!["domain".into()],
            activity: "active".into(),
            ..ExternalCollectorConfig::default()
        }
    }

    fn shell_sidecar() -> ExternalCollectorConfig {
        ExternalCollectorConfig {
            id: "shell-wrap".into(),
            program: "bash".into(),
            args: vec!["-c".into(), "echo {target}".into()],
            accepts: vec!["domain".into()],
            activity: "passive".into(),
            ..ExternalCollectorConfig::default()
        }
    }

    fn sample_investigation() -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::nil(),
            name: "Studio Case".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        })
    }

    fn dns_source(seq: i64, title: &str, marking: &str) -> Source {
        let mut fields = Fields::default();
        fields.push("marking", marking);
        Source {
            id: Uuid::from_u128(seq as u128),
            investigation_id: Uuid::nil(),
            seq,
            kind: SourceKind::Dns,
            title: title.into(),
            url: None,
            retrieved_at: now(),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: Some("dns".into()),
            content_hash: Some("abc".into()),
            snapshot_path: None,
            content: title.into(),
            fields,
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        }
    }

    #[test]
    fn builtin_catalog_is_passive_collected_and_sorted() {
        let input = CollectorStudioOptions::default();
        let actual = build_collector_studio(&empty_config(), None, &input);
        assert!(actual.safety.passive_only);
        assert!(actual.safety.active_tools_refused);
        assert!(actual.safety.no_shell_execution);
        assert!(actual.safety.zero_writeback);
        assert_eq!(actual.safety.provenance_enforced, "collected");
        assert_eq!(actual.kpis.builtin_passive_collector_count, 11);
        assert!(actual.kpis.supported_entity_kinds_count >= 8);
        assert_eq!(actual.kpis.custom_sidecar_count, 0);
        assert_eq!(actual.kpis.custom_sidecar_admitted, 0);
        assert_eq!(actual.kpis.custom_sidecar_refused, 0);
        assert!(actual.kpis.case_snapshot_count.is_none());
        let ids: Vec<&str> = actual
            .collectors
            .iter()
            .map(|row| row.id.as_str())
            .collect();
        let mut expected = ids.clone();
        expected.sort_by_key(|id| *id);
        assert_eq!(ids, expected);
        assert!(actual.collectors.iter().all(|row| {
            row.source_tier == "built_in"
                && row.mode == "passive"
                && row.admitted
                && row.refusal_reason.is_none()
                && row.provenance == COLLECTOR_PROVENANCE_BADGE
        }));
        assert!(actual.collectors.iter().any(|row| row.id == "dns"));
        assert!(
            actual
                .collectors
                .iter()
                .any(|row| row.id == "file" && row.offline_safe)
        );
        let dns = actual
            .collectors
            .iter()
            .find(|row| row.id == "dns")
            .expect("dns");
        assert!(
            dns.supported_entity_kinds
                .iter()
                .any(|kind| kind == "domain")
        );
        assert!(
            dns.supported_entity_kinds
                .iter()
                .any(|kind| kind == "email")
        );
        let domain_row = actual
            .compatibility
            .iter()
            .find(|row| row.entity_kind == "domain")
            .expect("domain");
        assert!(domain_row.collector_ids.iter().any(|id| id == "dns"));
        let matrix_kinds: Vec<&str> = actual
            .compatibility
            .iter()
            .map(|row| row.entity_kind.as_str())
            .collect();
        let mut sorted_kinds = matrix_kinds.clone();
        sorted_kinds.sort_by_key(|kind| *kind);
        assert_eq!(matrix_kinds, sorted_kinds);
    }

    #[test]
    fn configured_sidecars_are_listed_admitted_or_refused() {
        let mut config = empty_config();
        config.collectors.external = vec![passive_sidecar(), active_sidecar(), shell_sidecar()];
        config.tools.custom = vec![ToolDefinitionConfig {
            name: "nmap".into(),
            program: "nmap".into(),
            args: vec!["{target}".into()],
            accepts: vec!["domain".into()],
            activity: "active".into(),
            ..ToolDefinitionConfig::default()
        }];
        let actual = build_collector_studio(&config, None, &CollectorStudioOptions::default());
        assert_eq!(actual.kpis.custom_sidecar_count, 4);
        assert_eq!(actual.kpis.custom_sidecar_admitted, 1);
        assert_eq!(actual.kpis.custom_sidecar_refused, 3);
        let hello = actual
            .collectors
            .iter()
            .find(|row| row.id == "hello-batch")
            .expect("hello-batch");
        assert_eq!(hello.source_tier, "custom_sidecar");
        assert_eq!(hello.mode, "passive");
        assert!(hello.admitted);
        let probe = actual
            .collectors
            .iter()
            .find(|row| row.id == "probe")
            .expect("probe");
        assert_eq!(probe.mode, "active_refused");
        assert!(!probe.admitted);
        assert!(
            probe
                .refusal_reason
                .as_deref()
                .is_some_and(|reason| reason.to_ascii_lowercase().contains("active"))
        );
        let shell = actual
            .collectors
            .iter()
            .find(|row| row.id == "shell-wrap")
            .expect("shell");
        assert!(!shell.admitted);
        assert!(
            shell
                .refusal_reason
                .as_deref()
                .is_some_and(|reason| reason.to_ascii_lowercase().contains("shell"))
        );
        let nmap = actual
            .collectors
            .iter()
            .find(|row| row.id == "nmap")
            .expect("nmap");
        assert!(!nmap.admitted);
        assert_eq!(nmap.mode, "active_refused");
    }

    #[test]
    fn kind_and_query_filters_keep_deterministic_order() {
        let input = CollectorStudioOptions {
            kind: Some("file".into()),
            q: Some("hash".into()),
            ..CollectorStudioOptions::default()
        };
        let actual = build_collector_studio(&empty_config(), None, &input);
        assert!(!actual.collectors.is_empty());
        assert!(
            actual
                .collectors
                .iter()
                .all(|row| row.supported_entity_kinds.iter().any(|kind| kind == "file"))
        );
        assert!(actual.collectors.iter().all(|row| {
            row.id.contains("file")
                || row.name.to_ascii_lowercase().contains("file")
                || row.description.to_ascii_lowercase().contains("hash")
        }));
        let ids: Vec<&str> = actual
            .collectors
            .iter()
            .map(|row| row.id.as_str())
            .collect();
        let mut expected = ids.clone();
        expected.sort_by_key(|id| *id);
        assert_eq!(ids, expected);
    }

    #[test]
    fn case_snapshot_stats_honor_max_marking_redaction() {
        let mut data = sample_investigation();
        data.sources = vec![
            dns_source(10, "DNS clear", "tlp:clear"),
            dns_source(11, "DNS amber secret-target", "tlp:amber"),
        ];
        data.sources[1].content = "secret-amber.example".into();
        let options = CollectorStudioOptions {
            max_marking: Some(Marking::TlpGreen),
            ..CollectorStudioOptions::default()
        };
        let actual = build_collector_studio(&empty_config(), Some(&data), &options);
        assert_eq!(actual.kpis.case_snapshot_count, Some(1));
        let dns = actual
            .collectors
            .iter()
            .find(|row| row.id == "dns")
            .expect("dns");
        assert_eq!(dns.snapshot_count, Some(1));
        let encoded = serde_json::to_string(&actual).expect("json");
        assert!(!encoded.contains("secret-amber.example"));
        assert!(!encoded.contains("secret-target"));
        let listed = list_collector_snapshots(
            &data,
            &CollectorSnapshotFilter {
                collector: None,
                target: None,
                max_marking: Some(Marking::TlpGreen),
            },
        );
        assert_eq!(listed.len(), 1);
    }

    #[test]
    fn passive_toml_sidecar_manifest_is_admitted() {
        let manifest = r#"
[[collectors.external]]
id = "hello-batch"
label = "Hello batch"
program = "python3"
args = ["hello_batch.py", "--target", "{target}", "--kind", "{kind}"]
accepts = ["domain"]
activity = "passive"
"#;
        let actual = validate_sidecar_manifest("toml", manifest);
        assert!(actual.valid, "{actual:?}");
        assert!(actual.admitted);
        assert!(actual.passive_compliant);
        assert!(actual.zero_execution);
        assert!(actual.zero_writeback);
        assert!(actual.refusal_reasons.is_empty());
        assert!(actual.warnings.is_empty(), "{actual:?}");
        let summary = actual.parsed.expect("parsed");
        assert_eq!(summary.tool_name, "hello-batch");
        assert_eq!(summary.mode, "passive");
        assert_eq!(summary.supported_entity_kinds, vec!["domain".to_string()]);
    }

    #[test]
    fn active_json_sidecar_manifest_is_refused() {
        let manifest = r#"{
  "id": "probe",
  "program": "probe",
  "args": ["{target}"],
  "accepts": ["domain"],
  "activity": "active"
}"#;
        let actual = validate_sidecar_manifest("json", manifest);
        assert!(!actual.admitted);
        assert!(!actual.passive_compliant);
        assert!(actual.zero_execution);
        assert!(actual.zero_writeback);
        assert!(
            actual
                .refusal_reasons
                .iter()
                .any(|reason| reason.to_ascii_lowercase().contains("active"))
        );
    }

    #[test]
    fn shell_manifest_is_refused_without_execution() {
        let manifest = r#"
id = "shell-wrap"
program = "bash"
args = ["-c", "id"]
accepts = ["domain"]
activity = "passive"
"#;
        let actual = validate_sidecar_manifest("toml", manifest);
        assert!(!actual.admitted);
        assert!(actual.zero_execution);
        assert!(
            actual
                .refusal_reasons
                .iter()
                .any(|reason| reason.to_ascii_lowercase().contains("shell"))
        );
    }

    #[test]
    fn oversized_manifest_is_refused_before_parse() {
        let manifest = "x".repeat(MAX_SIDECAR_MANIFEST_BYTES + 1);
        let actual = validate_sidecar_manifest("toml", &manifest);
        assert!(!actual.valid);
        assert!(!actual.admitted);
        assert!(actual.zero_execution);
        assert!(
            actual
                .refusal_reasons
                .iter()
                .any(|reason| reason.contains("64"))
        );
    }

    #[test]
    fn unknown_format_is_refused() {
        let actual = validate_sidecar_manifest("yaml", "id: nope");
        assert!(!actual.valid);
        assert!(!actual.admitted);
        assert!(
            actual
                .refusal_reasons
                .iter()
                .any(|reason| reason.to_ascii_lowercase().contains("format"))
        );
    }
}
