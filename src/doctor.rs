//! Environment checks used by `os-int doctor` and the welcome screen.

use serde::Serialize;

use crate::config::Config;
use crate::paths::AppPaths;
use crate::storage::Store;
use crate::tools::ToolRegistry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    Missing,
    Warn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
}

pub fn run(
    config: &Config,
    paths: &AppPaths,
    store: Option<&Store>,
    tools: &ToolRegistry,
) -> Vec<Check> {
    let mut checks = Vec::new();
    match store {
        Some(store) => match database_health(store) {
            Ok(detail) => checks.push(ok(
                "Database",
                format!(
                    "{} (schema {}) {detail}",
                    paths.database().display(),
                    store.schema_version().unwrap_or(0)
                ),
            )),
            Err(error) => checks.push(warn("Database", error)),
        },
        None => checks.push(Check {
            name: "Database".into(),
            status: CheckStatus::Warn,
            detail: "not opened".into(),
        }),
    }
    checks.push(ok("Config", paths.config_file.display().to_string()));
    for program in [
        "claude",
        "codex",
        "dig",
        "whois",
        "git",
        "gh",
        "exiftool",
        "curl",
        "openssl",
        "subfinder",
        "amass",
    ] {
        let installed = tools.is_installed(program);
        let label = match program {
            "claude" => "Claude Code",
            "codex" => "Codex",
            other => other,
        };
        checks.push(Check {
            name: label.into(),
            status: if installed {
                CheckStatus::Ok
            } else {
                CheckStatus::Missing
            },
            detail: if installed {
                tools
                    .path_of(program)
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "installed".into())
            } else {
                "not found on PATH".into()
            },
        });
    }
    let network = if config
        .network
        .proxy
        .as_deref()
        .filter(|value| !value.is_empty())
        .is_some()
    {
        format!(
            "proxy {}",
            config.network.proxy.as_deref().unwrap_or_default()
        )
    } else {
        "direct (timeout {}s)".replace("{}", &config.network.request_timeout_seconds.to_string())
    };
    checks.push(ok("Network", network));
    checks.push(ok("Logs", paths.log_dir().display().to_string()));
    match &config.collectors.geo_db_path {
        Some(path) if path.exists() => checks.push(ok("Geo DB", path.display().to_string())),
        Some(path) => checks.push(Check {
            name: "Geo DB".into(),
            status: CheckStatus::Missing,
            detail: format!("{} not found; lookups skipped", path.display()),
        }),
        None => checks.push(ok("Geo DB", "not configured (optional local JSON or MMDB)")),
    }
    checks
}

fn database_health(store: &Store) -> Result<String, String> {
    let integrity = store.integrity_check().map_err(|error| error.to_string())?;
    if integrity != "ok" {
        return Err(integrity);
    }
    let foreign_keys = store
        .foreign_key_violations()
        .map_err(|error| error.to_string())?;
    if !foreign_keys.is_empty() {
        return Err(format!(
            "foreign key violations: {}",
            foreign_keys.join("; ")
        ));
    }
    if !store.fts5_available().map_err(|error| error.to_string())? {
        return Err("FTS5 is not available in this SQLite build".into());
    }
    let orphans = store
        .search_index_orphans()
        .map_err(|error| error.to_string())?;
    if !orphans.is_empty() {
        return Err(format!("search_index orphans: {}", orphans.join("; ")));
    }
    let indexed = store
        .search_index_count()
        .map_err(|error| error.to_string())?;
    let audit_reports = store
        .verify_all_audit_chains()
        .map_err(|error| error.to_string())?;
    let broken: Vec<String> = audit_reports
        .iter()
        .filter(|(_, _, report)| !report.valid)
        .map(|(id, name, report)| {
            format!(
                "{name} ({id}): broken at index {}",
                report
                    .first_broken_index
                    .map(|index| index.to_string())
                    .unwrap_or_else(|| "?".into())
            )
        })
        .collect();
    if !broken.is_empty() {
        return Err(format!(
            "audit chain verification failed: {}",
            broken.join("; ")
        ));
    }
    let audit_entries: usize = audit_reports
        .iter()
        .map(|(_, _, report)| report.entry_count)
        .sum();
    Ok(format!(
        "integrity ok, foreign keys ok, search_index {indexed} rows, audit chains ok ({audit_entries} entries)"
    ))
}

fn ok(name: &str, detail: impl Into<String>) -> Check {
    Check {
        name: name.into(),
        status: CheckStatus::Ok,
        detail: detail.into(),
    }
}

fn warn(name: &str, detail: impl Into<String>) -> Check {
    Check {
        name: name.into(),
        status: CheckStatus::Warn,
        detail: detail.into(),
    }
}

impl CheckStatus {
    pub fn symbol(self) -> &'static str {
        match self {
            CheckStatus::Ok => "OK",
            CheckStatus::Missing => "missing",
            CheckStatus::Warn => "warn",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_serialize_for_doctor_json() {
        let check = Check {
            name: "Database".into(),
            status: CheckStatus::Ok,
            detail: "ok".into(),
        };
        let json = serde_json::to_value(&check).expect("json");
        assert_eq!(json["name"], "Database");
        assert_eq!(json["status"], "ok");
        assert_eq!(json["detail"], "ok");
    }
}
