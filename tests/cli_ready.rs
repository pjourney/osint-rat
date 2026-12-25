//! CLI production-readiness: `--json` gaps, write gates, error paths, import/export.

use std::path::{Path, PathBuf};
use std::process::Command;

use os_int::paths::AppPaths;
use os_int::storage::Store;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bastion"))
}

fn sandbox() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().expect("tempdir");
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    let paths = AppPaths::new(config.clone(), data.clone());
    paths.ensure_dirs().expect("dirs");
    (directory, config, data)
}

fn run(config: &Path, data: &Path, args: &[&str]) -> std::process::Output {
    bin()
        .args([
            "--config",
            config.to_str().expect("utf-8"),
            "--data-dir",
            data.to_str().expect("utf-8"),
        ])
        .args(args)
        .output()
        .expect("bastion")
}

fn run_env(
    config: &Path,
    data: &Path,
    args: &[&str],
    key: &str,
    value: &str,
) -> std::process::Output {
    bin()
        .env(key, value)
        .args([
            "--config",
            config.to_str().expect("utf-8"),
            "--data-dir",
            data.to_str().expect("utf-8"),
        ])
        .args(args)
        .output()
        .expect("bastion")
}

fn seed_pending_review(config: &Path, data: &Path) {
    let paths = AppPaths::new(config.to_path_buf(), data.to_path_buf());
    paths.ensure_dirs().expect("dirs");
    let mut store = Store::open(&paths.database()).expect("store");
    let investigation = store.create_investigation("Case", "").expect("case");
    let mut run = os_int::model::AgentRun {
        id: "11111111-1111-4111-8111-111111111111"
            .parse()
            .expect("run id"),
        investigation_id: investigation.id,
        seq: 0,
        thread_id: "22222222-2222-4222-8222-222222222222"
            .parse()
            .expect("thread id"),
        page_id: None,
        agent_name: "codex".into(),
        program: "codex".into(),
        args: Vec::new(),
        question: "Propose a finding".into(),
        response: String::new(),
        status: os_int::model::JobStatus::Succeeded,
        error: None,
        focus: None,
        context_artifact_id: None,
        job_id: None,
        model: None,
        cost_usd: None,
        created_at: os_int::model::now(),
        finished_at: Some(os_int::model::now()),
    };
    store.insert_agent_run(&mut run).expect("run");
    store
        .insert_proposals(
            investigation.id,
            run.id,
            vec![(
                os_int::model::AgentAction::AddFinding {
                    title: "pending gate".into(),
                    details: "must stay pending until --yes".into(),
                    confidence: Some("medium".into()),
                    sources: Vec::new(),
                },
                os_int::model::ProposalStatus::Pending,
                None,
            )],
        )
        .expect("proposals");
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn seed_case(config: &Path, data: &Path) -> String {
    let paths = AppPaths::new(config.to_path_buf(), data.to_path_buf());
    paths.ensure_dirs().expect("dirs");
    let store = Store::open(&paths.database()).expect("store");
    store.create_investigation("Case", "").expect("case").name
}

fn import_demo(config: &Path, data: &Path) {
    let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo-case");
    let output = run(config, data, &["import", archive.to_str().expect("utf-8")]);
    assert!(
        output.status.success(),
        "import demo: {}\n{}",
        stdout(&output),
        stderr(&output)
    );
}

#[test]
fn os_int_alias_still_prints_help() {
    let output = Command::new(env!("CARGO_BIN_EXE_os-int"))
        .arg("--help")
        .output()
        .expect("os-int alias");
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Bastion"), "{text}");
}

#[test]
fn playbook_list_json_emits_bundled_ids() {
    let (_dir, config, data) = sandbox();
    let output = run(&config, &data, &["--json", "playbook", "list"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let value: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    let ids: Vec<&str> = value
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert!(ids.contains(&"domain-infra"), "{ids:?}");
    assert!(ids.contains(&"mail-policy"), "{ids:?}");
}

#[test]
fn doctor_json_is_an_array_of_checks() {
    let (_dir, config, data) = sandbox();
    let output = run(&config, &data, &["--json", "doctor"]);
    let value: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    let checks = value.as_array().expect("array");
    assert!(
        checks.iter().any(|check| check["name"] == "Database"),
        "{value}"
    );
    assert!(
        checks.iter().any(|check| check["status"].is_string()),
        "{value}"
    );
}

#[test]
fn team_list_and_marking_get_and_cooccur_json() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let team = run(&config, &data, &["--json", "team", "list", "Example Corp"]);
    assert!(team.status.success(), "{}", stderr(&team));
    let team_json: serde_json::Value = serde_json::from_str(&stdout(&team)).expect("team");
    assert_eq!(team_json["investigation"], "Example Corp");
    assert!(team_json["members"].is_array(), "{team_json}");
    let marking = run(
        &config,
        &data,
        &["--json", "marking", "get", "Example Corp"],
    );
    assert!(marking.status.success(), "{}", stderr(&marking));
    let marking_json: serde_json::Value = serde_json::from_str(&stdout(&marking)).expect("marking");
    assert_eq!(marking_json["investigation"], "Example Corp");
    assert!(marking_json["marking"].is_string(), "{marking_json}");
    let cooccur = run(&config, &data, &["--json", "cooccur", "Example Corp"]);
    assert!(cooccur.status.success(), "{}", stderr(&cooccur));
    let pairs: serde_json::Value = serde_json::from_str(&stdout(&cooccur)).expect("cooccur");
    assert!(pairs.is_array(), "{pairs}");
}

#[test]
fn plain_case_findings_glance_does_not_use_hollow_diamond() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let output = run(&config, &data, &["--plain", "case", "Example Corp"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("AT A GLANCE"), "{text}");
    assert!(text.contains("findings"), "{text}");
    assert!(!text.contains('◇'), "{text}");
}

#[test]
fn review_accept_without_yes_is_refused_on_a_pipe() {
    let (_dir, config, data) = sandbox();
    seed_pending_review(&config, &data);
    let listed = run(&config, &data, &["review", "list", "Case"]);
    assert!(listed.status.success(), "{}", stderr(&listed));
    assert!(stdout(&listed).contains("X-1"), "{}", stdout(&listed));
    let output = run(&config, &data, &["review", "accept", "Case", "X-1"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("--yes"), "{err}");
    assert!(!err.contains("no Review item"), "{err}");
}

#[test]
fn os_int_plain_env_is_presence_based() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    for value in ["1", "", "yes", "on"] {
        let output = run_env(&config, &data, &["list"], "OS_INT_PLAIN", value);
        assert!(
            output.status.success(),
            "OS_INT_PLAIN={value:?} must not clap-error: {}",
            stderr(&output)
        );
        let err = stderr(&output);
        assert!(
            !err.contains("invalid value") && !err.contains("possible values"),
            "OS_INT_PLAIN={value:?} clap bool parse leaked: {err}"
        );
    }
    let off = run_env(&config, &data, &["list"], "OS_INT_PLAIN", "false");
    assert!(off.status.success(), "{}", stderr(&off));
    let bastion_plain = run_env(&config, &data, &["list"], "BASTION_PLAIN", "1");
    assert!(
        bastion_plain.status.success(),
        "BASTION_PLAIN must not clap-error: {}",
        stderr(&bastion_plain)
    );
}

#[test]
fn cooccur_huge_window_is_a_user_error() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let output = run(
        &config,
        &data,
        &["cooccur", "Case", "--window", "2562047788016"],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(!err.contains("panic"), "{err}");
    assert!(err.contains("too large") || err.contains("window"), "{err}");
}

#[test]
fn graph_pattern_of_life_and_co_occurrence_json() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let pol = run(
        &config,
        &data,
        &["--json", "graph", "pattern-of-life", "Example Corp"],
    );
    assert!(pol.status.success(), "{}", stderr(&pol));
    let pol_json: serde_json::Value = serde_json::from_str(&stdout(&pol)).expect("pol");
    assert_eq!(pol_json["analytical_lead_only"], true);
    assert!(pol_json["hour_of_day"].as_array().is_some(), "{pol_json}");
    let bad_bucket = run(
        &config,
        &data,
        &[
            "graph",
            "pattern-of-life",
            "Example Corp",
            "--bucket-secs",
            "0",
        ],
    );
    assert!(!bad_bucket.status.success());
    let co = run(
        &config,
        &data,
        &[
            "--json",
            "graph",
            "co-occurrence",
            "Example Corp",
            "--min-count",
            "1",
        ],
    );
    assert!(co.status.success(), "{}", stderr(&co));
    let co_json: serde_json::Value = serde_json::from_str(&stdout(&co)).expect("co");
    assert_eq!(co_json["never_auto_link"], true);
    assert_eq!(co_json["never_writes_store"], true);
    let bad_window = run(
        &config,
        &data,
        &[
            "graph",
            "co-occurrence",
            "Example Corp",
            "--window-secs",
            "0",
        ],
    );
    assert!(!bad_window.status.success());
}

#[test]
fn graph_motifs_cycles_ego_diff_json_and_validation() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let motifs = run(
        &config,
        &data,
        &[
            "--json",
            "graph",
            "motifs",
            "Example Corp",
            "--min-star-degree",
            "2",
            "--limit",
            "25",
        ],
    );
    assert!(motifs.status.success(), "{}", stderr(&motifs));
    let motifs_json: serde_json::Value = serde_json::from_str(&stdout(&motifs)).expect("motifs");
    assert!(motifs_json["triangles"].is_array(), "{motifs_json}");
    assert!(motifs_json["stars"].is_array(), "{motifs_json}");
    assert!(motifs_json["shared_pivots"].is_array(), "{motifs_json}");
    let motifs_bad = run(
        &config,
        &data,
        &["graph", "motifs", "Example Corp", "--min-star-degree", "1"],
    );
    assert!(!motifs_bad.status.success());
    let cycles = run(
        &config,
        &data,
        &[
            "--json",
            "graph",
            "cycles",
            "Example Corp",
            "--undirected",
            "--max-len",
            "5",
            "--limit",
            "25",
        ],
    );
    assert!(cycles.status.success(), "{}", stderr(&cycles));
    let cycles_json: serde_json::Value = serde_json::from_str(&stdout(&cycles)).expect("cycles");
    assert_eq!(cycles_json["directed"], false);
    assert!(cycles_json["cycles"].is_array(), "{cycles_json}");
    let cycles_bad = run(
        &config,
        &data,
        &["graph", "cycles", "Example Corp", "--max-len", "99"],
    );
    assert!(!cycles_bad.status.success());
    let ego = run(
        &config,
        &data,
        &[
            "--json",
            "graph",
            "ego-diff",
            "Example Corp",
            "E-1",
            "--from",
            "2020-01-01T00:00:00Z",
            "--to",
            "2030-01-01T00:00:00Z",
            "--depth",
            "2",
        ],
    );
    assert!(ego.status.success(), "{}", stderr(&ego));
    let ego_json: serde_json::Value = serde_json::from_str(&stdout(&ego)).expect("ego");
    assert!(ego_json["counts"].is_object(), "{ego_json}");
    assert!(ego_json["seed"].is_object(), "{ego_json}");
    let ego_bad = run(
        &config,
        &data,
        &[
            "graph",
            "ego-diff",
            "Example Corp",
            "E-1",
            "--from",
            "2030-01-01T00:00:00Z",
            "--to",
            "2020-01-01T00:00:00Z",
        ],
    );
    assert!(!ego_bad.status.success());
    let doctor = run(&config, &data, &["--json", "doctor"]);
    assert!(doctor.status.success(), "{}", stderr(&doctor));
}

#[test]
fn config_json_returns_paths() {
    let (_dir, config, data) = sandbox();
    let output = run(&config, &data, &["--json", "config"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let value: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    assert!(value["config"].as_str().is_some(), "{value}");
    assert!(value["data"].as_str().is_some(), "{value}");
    assert!(value["database"].as_str().is_some(), "{value}");
    assert!(value["logs"].as_str().is_some(), "{value}");
}

#[test]
fn review_list_json_includes_ids_needed_to_accept() {
    let (_dir, config, data) = sandbox();
    seed_pending_review(&config, &data);
    let output = run(&config, &data, &["--json", "review", "list", "Case"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let items: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    let item = items.as_array().expect("array")[0]
        .as_object()
        .expect("row");
    assert_eq!(item["short_ref"], "X-1", "{items}");
    assert_eq!(item["kind"], "agent", "{items}");
    let proposal_id = item["proposal_id"].as_str().expect("proposal_id");
    assert!(
        proposal_id.len() >= 32 && proposal_id.contains('-'),
        "proposal_id={proposal_id}"
    );
}

#[test]
fn marking_set_entity_uuid_stays_in_named_investigation() {
    let (_dir, config, data) = sandbox();
    let paths = AppPaths::new(config.clone(), data.clone());
    paths.ensure_dirs().expect("dirs");
    let mut store = Store::open(&paths.database()).expect("store");
    let alpha = store.create_investigation("Alpha", "").expect("alpha");
    let _beta = store.create_investigation("Beta", "").expect("beta");
    let entity_id = store
        .add_entity(
            alpha.id,
            os_int::model::EntityKind::Domain,
            "example.com",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("entity");
    drop(store);
    let output = run(
        &config,
        &data,
        &[
            "marking",
            "set",
            "Beta",
            "red",
            "--entity",
            &entity_id.to_string(),
        ],
    );
    assert!(!output.status.success(), "{}", stdout(&output));
    let err = stderr(&output);
    assert!(err.contains("unknown entity"), "{err}");
    let store = Store::open(&paths.database()).expect("reopen");
    let loaded = store.load_investigation(alpha.id).expect("load");
    let entity = loaded
        .entities
        .iter()
        .find(|entity| entity.id == entity_id)
        .expect("entity");
    assert_eq!(entity.marking(), os_int::model::Marking::Unmarked);
}

#[test]
fn objects_kind_typo_is_a_user_error() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let output = run(&config, &data, &["objects", "Case", "--kind", "domian"]);
    assert!(!output.status.success(), "{}", stdout(&output));
    let err = stderr(&output);
    assert!(err.contains("unknown entity kind"), "{err}");
    assert!(!err.contains("Location"), "{err}");
}

#[test]
fn ingest_kind_typo_is_a_user_error() {
    let (dir, config, data) = sandbox();
    seed_case(&config, &data);
    let csv = dir.path().join("hosts.csv");
    std::fs::write(&csv, "host.example.com\n").expect("csv");
    let output = run(
        &config,
        &data,
        &[
            "ingest",
            csv.to_str().expect("utf-8"),
            "--format",
            "csv",
            "--kind",
            "domian",
            "--investigation",
            "Case",
        ],
    );
    assert!(!output.status.success(), "{}", stdout(&output));
    let err = stderr(&output);
    assert!(err.contains("unknown entity kind"), "{err}");
}

#[test]
fn plain_review_list_uses_ascii_glyphs() {
    let (_dir, config, data) = sandbox();
    seed_pending_review(&config, &data);
    let output = run(&config, &data, &["--plain", "review", "list", "Case"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(!text.contains('◇'), "{text}");
    assert!(!text.contains('·'), "{text}");
    assert!(!text.contains('▶'), "{text}");
}

#[test]
fn plain_case_and_graph_chrome_are_ascii() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let case = run(&config, &data, &["--plain", "case", "Example Corp"]);
    assert!(case.status.success(), "{}", stderr(&case));
    let case_text = stdout(&case);
    assert!(!case_text.contains('·'), "{case_text}");
    assert!(!case_text.contains('—'), "{case_text}");
    let graph = run(
        &config,
        &data,
        &["--plain", "search-around", "Example Corp", "example.com"],
    );
    assert!(graph.status.success(), "{}", stderr(&graph));
    let graph_text = stdout(&graph);
    assert!(!graph_text.contains('·'), "{graph_text}");
    assert!(!graph_text.contains('—'), "{graph_text}");
    assert!(graph_text.contains("hop(s)"), "{graph_text}");
}

#[test]
fn watch_huge_interval_is_a_user_error() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let output = run(
        &config,
        &data,
        &[
            "watch",
            "playbook",
            "--playbook",
            "domain-infra",
            "--investigation",
            "Case",
            "--interval",
            "18446744073709551615",
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(!err.contains("panic"), "{err}");
    assert!(
        err.contains("too large") || err.contains("interval"),
        "{err}"
    );
}

#[test]
fn watch_rules_evaluate_and_alerts_triage_round_trip() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let paths = AppPaths::new(config.clone(), data.clone());
    let mut store = Store::open(&paths.database()).expect("store");
    let investigation = store
        .find_investigation("Case")
        .expect("lookup")
        .expect("case");
    let mut batch = os_int::model::EvidenceBatch::new();
    let source = batch.add_source(os_int::model::NewSource::collected(
        os_int::model::SourceKind::Dns,
        "dns",
        "DNS",
    ));
    batch.entity(
        os_int::model::EntityKind::Domain,
        "example.com",
        Some(source),
    );
    store
        .apply_batch(
            os_int::storage::ApplyContext {
                investigation_id: investigation.id,
                page_id: None,
                job_id: None,
            },
            &batch,
        )
        .expect("apply");
    drop(store);

    let added = run(
        &config,
        &data,
        &[
            "--json",
            "watch",
            "add",
            "--name",
            "domains",
            "--severity",
            "medium",
            "--oql",
            "kind = domain",
            "--min",
            "1",
            "--case",
            "Case",
        ],
    );
    assert!(added.status.success(), "{}", stderr(&added));
    let rule: serde_json::Value = serde_json::from_str(&stdout(&added)).expect("rule json");
    assert_eq!(rule["name"], "domains");

    let listed = run(
        &config,
        &data,
        &["--json", "watch", "list", "--case", "Case"],
    );
    assert!(listed.status.success(), "{}", stderr(&listed));
    let rules: serde_json::Value = serde_json::from_str(&stdout(&listed)).expect("list json");
    assert_eq!(rules.as_array().expect("rules").len(), 1);

    let evaluated = run(
        &config,
        &data,
        &["--json", "watch", "evaluate", "--case", "Case"],
    );
    assert!(evaluated.status.success(), "{}", stderr(&evaluated));
    let report: serde_json::Value =
        serde_json::from_str(&stdout(&evaluated)).expect("evaluate json");
    assert_eq!(report["created_alerts"], 1);

    let alerts = run(
        &config,
        &data,
        &[
            "--json", "alerts", "list", "--status", "open", "--case", "Case",
        ],
    );
    assert!(alerts.status.success(), "{}", stderr(&alerts));
    let alert_rows: serde_json::Value =
        serde_json::from_str(&stdout(&alerts)).expect("alerts json");
    let alert_id = alert_rows[0]["id"].as_str().expect("alert id").to_string();

    let triaged = run(
        &config,
        &data,
        &[
            "alerts",
            "triage",
            &alert_id,
            "--status",
            "acknowledged",
            "--note",
            "looking",
            "--case",
            "Case",
        ],
    );
    assert!(triaged.status.success(), "{}", stderr(&triaged));

    let verify = run(&config, &data, &["audit", "verify", "Case"]);
    assert!(verify.status.success(), "{}", stderr(&verify));
}

#[test]
fn parallel_cli_processes_share_a_data_dir() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let workers = 8usize;
    let mut handles = Vec::with_capacity(workers);
    for index in 0..workers {
        let config = config.clone();
        let data = data.clone();
        handles.push(std::thread::spawn(move || {
            let args: &[&str] = if index % 2 == 0 {
                &["list"]
            } else {
                &["--json", "list"]
            };
            run(&config, &data, args)
        }));
    }
    for handle in handles {
        let output = handle.join().expect("thread");
        let err = stderr(&output);
        assert!(
            output.status.success(),
            "parallel CLI failed: {err}\n{}",
            stdout(&output)
        );
        assert!(
            !err.to_ascii_lowercase().contains("database is locked"),
            "{err}"
        );
        assert!(!err.to_ascii_lowercase().contains("sqlite_busy"), "{err}");
    }
}

#[test]
fn unknown_investigation_and_unknown_kind_are_clean_errors() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let missing = run(&config, &data, &["case", "No Such Case"]);
    assert!(!missing.status.success());
    let err = stderr(&missing);
    assert!(!err.contains("Location"), "{err}");
    assert!(
        err.contains("No Such Case") || err.contains("no investigation"),
        "{err}"
    );
    let kind = run(
        &config,
        &data,
        &[
            "collect",
            "not-a-kind",
            "example.com",
            "--investigation",
            "Case",
        ],
    );
    assert!(!kind.status.success());
    let kind_err = stderr(&kind);
    assert!(
        kind_err.contains("unknown target kind") || kind_err.contains("not-a-kind"),
        "{kind_err}"
    );
}

#[test]
fn malformed_config_is_a_user_error() {
    let directory = tempfile::tempdir().expect("tempdir");
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::write(&config, "ui.theme = [unterminated\n").expect("write");
    let output = run(&config, &data, &["list"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(
        err.contains("invalid config") || err.contains("TOML") || err.contains("parse"),
        "{err}"
    );
}

#[test]
fn export_import_round_trip_via_cli() {
    let (_dir, config, data) = sandbox();
    import_demo(&config, &data);
    let export_dir = data.join("round-trip");
    let export = run(
        &config,
        &data,
        &[
            "export",
            "Example Corp",
            "-o",
            export_dir.to_str().expect("utf-8"),
        ],
    );
    assert!(export.status.success(), "{}", stderr(&export));
    let (_dir2, config2, data2) = sandbox();
    let imported = run(
        &config2,
        &data2,
        &["import", export_dir.to_str().expect("utf-8")],
    );
    assert!(imported.status.success(), "{}", stderr(&imported));
    let list = run(&config2, &data2, &["--json", "list"]);
    assert!(list.status.success(), "{}", stderr(&list));
    let value: serde_json::Value = serde_json::from_str(&stdout(&list)).expect("list");
    let names: Vec<&str> = value
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|row| row["investigation"]["name"].as_str())
        .collect();
    assert!(
        names.iter().any(|name| name.contains("Example Corp")),
        "{value}"
    );
}

#[test]
fn ingest_malformed_file_is_refused() {
    let (_dir, config, data) = sandbox();
    seed_case(&config, &data);
    let junk = data.join("junk.json");
    std::fs::write(&junk, "{not json").expect("write");
    let output = run(
        &config,
        &data,
        &[
            "ingest",
            junk.to_str().expect("utf-8"),
            "--format",
            "json",
            "--investigation",
            "Case",
        ],
    );
    assert!(!output.status.success());
    assert!(!stderr(&output).contains("Location"));
}

#[test]
fn list_json_empty_workspace_is_an_array() {
    let (_dir, config, data) = sandbox();
    let output = run(&config, &data, &["--json", "list"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let value: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    assert_eq!(value, serde_json::json!([]));
}

fn seed_queued_job(config: &Path, data: &Path) {
    let paths = AppPaths::new(config.to_path_buf(), data.to_path_buf());
    paths.ensure_dirs().expect("dirs");
    let store = Store::open(&paths.database()).expect("store");
    let investigation = store.create_investigation("Case", "").expect("case");
    let timestamp = os_int::model::now();
    let mut job = os_int::model::JobRecord {
        id: uuid::Uuid::new_v4(),
        investigation_id: Some(investigation.id),
        seq: 0,
        kind: "collector:dns".into(),
        label: "DNS".into(),
        description: "queued".into(),
        status: os_int::model::JobStatus::Queued,
        program: None,
        args: Vec::new(),
        created_at: timestamp,
        started_at: None,
        finished_at: None,
        progress: None,
        log: String::new(),
        stderr: String::new(),
        result: None,
        error: None,
        page_id: None,
    };
    store.insert_job(&mut job).expect("job");
}

#[test]
fn plain_jobs_list_does_not_leak_unicode_status_marks() {
    let (_dir, config, data) = sandbox();
    seed_queued_job(&config, &data);
    let output = run(&config, &data, &["--plain", "jobs", "Case"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(!text.contains('…'), "{text}");
    assert!(!text.contains('●'), "{text}");
    assert!(!text.contains('✓'), "{text}");
    assert!(text.contains("...") || text.contains("DNS"), "{text}");
}

#[test]
fn schema_set_validate_max_marking_and_doctor() {
    let (dir, config, data) = sandbox();
    let paths = AppPaths::new(config.clone(), data.clone());
    paths.ensure_dirs().expect("dirs");
    let mut store = Store::open(&paths.database()).expect("store");
    let investigation = store
        .create_investigation("Schema Case", "")
        .expect("investigation");
    let mut batch = os_int::model::EvidenceBatch::new();
    let source = batch.add_source(os_int::model::NewSource::collected(
        os_int::model::SourceKind::Dns,
        "dns",
        "DNS",
    ));
    let domain = batch.entity(
        os_int::model::EntityKind::Domain,
        "example.com",
        Some(source),
    );
    let ip = batch.entity(os_int::model::EntityKind::Ip, "192.0.2.1", Some(source));
    batch.relate(
        &domain,
        os_int::model::relation::RESOLVES_TO,
        &ip,
        Some(source),
    );
    store
        .apply_batch(
            os_int::storage::ApplyContext {
                investigation_id: investigation.id,
                page_id: None,
                job_id: None,
            },
            &batch,
        )
        .expect("apply");
    let entity = store
        .load_investigation(investigation.id)
        .expect("load")
        .entities
        .into_iter()
        .find(|item| item.value == "example.com")
        .expect("domain");
    store
        .assert_property(
            investigation.id,
            os_int::model::NewPropertyAssertion {
                entity_id: entity.id,
                key: "score".into(),
                value: "not-an-int".into(),
                provenance: os_int::model::Provenance::Analyst,
                confidence: os_int::model::Confidence::High,
                source_id: None,
                asserted_by: "tester".into(),
                asserted_at: None,
                valid_from: None,
                valid_to: None,
                admiralty: None,
            },
        )
        .expect("assert");
    store
        .set_entity_marking(entity.id, os_int::model::Marking::TlpRed)
        .expect("mark");
    drop(store);
    let schema_path = dir.path().join("schema.json");
    std::fs::write(
        &schema_path,
        r#"{
          "mode": "strict_links",
          "object_types": [{
            "name": "domain",
            "properties": [
              {"key": "registrar", "value_type": "string", "required": true, "allow_multiple": false},
              {"key": "score", "value_type": "integer", "required": false, "allow_multiple": false}
            ]
          }],
          "link_types": [{
            "kind": "resolves_to",
            "allowed_sources": ["domain"],
            "allowed_targets": ["ip"],
            "allow_self_loop": false,
            "max_per_source": 2
          }]
        }"#,
    )
    .expect("write schema");
    let set = run(
        &config,
        &data,
        &[
            "schema",
            "set",
            "Schema Case",
            "--file",
            schema_path.to_str().expect("utf-8"),
        ],
    );
    assert!(set.status.success(), "{}", stderr(&set));
    let validate = run(
        &config,
        &data,
        &[
            "--json",
            "schema",
            "validate",
            "Schema Case",
            "--strict-exit",
        ],
    );
    assert_eq!(validate.status.code(), Some(1), "{}", stderr(&validate));
    let report: serde_json::Value =
        serde_json::from_str(&stdout(&validate)).expect("validate json");
    assert_eq!(report["conformant"], false);
    assert!(report["violation_count"].as_u64().unwrap_or(0) >= 1);
    let isolated = run(
        &config,
        &data,
        &[
            "--json",
            "schema",
            "validate",
            "Schema Case",
            "--max-marking",
            "tlp:green",
        ],
    );
    assert!(isolated.status.success(), "{}", stderr(&isolated));
    let isolated_report: serde_json::Value =
        serde_json::from_str(&stdout(&isolated)).expect("isolated json");
    let blob = isolated_report.to_string();
    assert!(
        !blob.contains(&entity.id.to_string()),
        "redacted entity id must not appear in violations: {blob}"
    );
    assert!(
        !blob.contains("not-an-int"),
        "above-ceiling property value must not leak: {blob}"
    );
    assert!(
        isolated_report["redaction_manifest"]["total_redacted"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "{isolated_report}"
    );
    let doctor = run(&config, &data, &["--json", "doctor"]);
    assert!(doctor.status.success(), "{}", stderr(&doctor));
    let checks: serde_json::Value = serde_json::from_str(&stdout(&doctor)).expect("doctor");
    assert!(
        checks
            .as_array()
            .expect("array")
            .iter()
            .any(|check| check["name"] == "Database" && check["status"] == "ok"),
        "{checks}"
    );
}
