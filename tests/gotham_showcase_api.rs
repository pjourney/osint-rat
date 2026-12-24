//! End-to-end UI API smoke against the Gotham showcase fixture.

use std::net::SocketAddr;
use std::path::Path;

use axum::Router;
use os_int::api::router_with_ui;
use os_int::exchange;
use os_int::gotham_showcase::{gotham_showcase_data, gotham_showcase_manifest};
use os_int::paths::AppPaths;
use os_int::storage::Store;
use tokio::net::TcpListener;

fn showcase_archive_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/gotham-showcase/investigation.osint.json")
}

async fn spawn_router(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr: SocketAddr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    format!("http://{addr}")
}

fn import_showcase_store(data_dir: &Path) -> (Store, String) {
    let mut store = Store::open_in_memory().expect("store");
    let paths = AppPaths::new(data_dir.join("cfg"), data_dir.join("data"));
    paths.ensure_dirs().expect("dirs");
    let imported =
        exchange::import_investigation(&mut store, &showcase_archive_path(), &paths, false)
            .expect("import gotham showcase");
    assert_eq!(imported.investigation.name, "Gotham Showcase");
    assert_eq!(imported, gotham_showcase_data());
    (store, imported.investigation.id.to_string())
}

async fn get_json(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    path: &str,
) -> (reqwest::StatusCode, serde_json::Value) {
    let response = client
        .get(format!("{base}{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("request");
    let status = response.status();
    let bytes = response.bytes().await.expect("bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, body)
}

#[test]
fn checked_in_gotham_showcase_archive_matches_builder() {
    let text = std::fs::read_to_string(showcase_archive_path()).expect("showcase archive");
    let file: exchange::ArchiveManifest = serde_json::from_str(&text).expect("parse archive");
    let built = gotham_showcase_manifest();
    assert_eq!(file.format, "os-int-investigation");
    assert_eq!(file.format_version, exchange::FORMAT_VERSION);
    assert_eq!(file.data, built.data);
}

#[tokio::test]
async fn gotham_showcase_ui_api_smoke_suite() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-showcase-token";
    let (store, case_id) = import_showcase_store(directory.path());
    let router = router_with_ui(
        store,
        token,
        "127.0.0.1".into(),
        Some(case_id.clone()),
        true,
    );
    let base = spawn_router(router).await;
    let client = reqwest::Client::new();
    let case = case_id.as_str();

    let (status, investigations) = get_json(&client, &base, token, "/v1/investigations").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    let listed = investigations["investigations"]
        .as_array()
        .expect("investigations array");
    assert!(!listed.is_empty());

    for (path, non_empty_key) in [
        (format!("/v1/investigations/{case}/entities"), "entities"),
        (
            format!("/v1/investigations/{case}/relationships"),
            "relationships",
        ),
        (format!("/v1/investigations/{case}/events"), "events"),
        (format!("/v1/investigations/{case}/findings"), "findings"),
        (format!("/v1/investigations/{case}/sources"), "sources"),
        (
            format!("/v1/investigations/{case}/hypotheses"),
            "hypotheses",
        ),
        (format!("/v1/investigations/{case}/snapshots"), "snapshots"),
        (format!("/v1/investigations/{case}/watches"), "watches"),
    ] {
        let (status, body) = get_json(&client, &base, token, &path).await;
        assert_eq!(status, reqwest::StatusCode::OK, "{path}");
        let values = body[non_empty_key]
            .as_array()
            .unwrap_or_else(|| panic!("{path} missing {non_empty_key}"));
        assert!(
            !values.is_empty(),
            "{path} expected non-empty {non_empty_key}"
        );
    }

    // Merge ledger is always present (may be empty); verify the studio path responds.
    let (status, merges) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/merges"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        merges["merges"].as_array().is_some(),
        "GET …/merges must return a merges array: {merges}"
    );

    let (status, proposals) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        proposals
            .as_array()
            .expect("proposals array")
            .iter()
            .any(|item| item["status"] == "pending"),
        "expected a pending HITL proposal"
    );

    let (status, geo) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/geo"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        !geo["points"].as_array().expect("points").is_empty(),
        "geo points"
    );
    assert!(
        !geo["arcs"].as_array().expect("arcs").is_empty(),
        "geo arcs"
    );

    let (status, predict) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/predict"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        !predict["predictions"]
            .as_array()
            .expect("predictions")
            .is_empty(),
        "link predictions"
    );

    let (status, as_of) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/as-of?valid_at=2024-09-15T14:00:00Z"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        !as_of["entities"]
            .as_array()
            .expect("as-of entities")
            .is_empty(),
        "as-of entities"
    );
    assert!(
        !as_of["relationships"]
            .as_array()
            .expect("as-of relationships")
            .is_empty(),
        "as-of relationships"
    );

    let (status, graph_diff) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/graph/diff?from=2024-09-12T10:00:00Z&to=2024-09-20T18:00:00Z&axis=valid"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(graph_diff["added_entities"].is_array(), "{graph_diff}");
    assert!(graph_diff["removed_entities"].is_array(), "{graph_diff}");
    assert!(graph_diff["added_relationships"].is_array(), "{graph_diff}");
    assert!(
        graph_diff["from_snapshot"]["entities"].is_array(),
        "{graph_diff}"
    );
    assert!(
        graph_diff["to_snapshot"]["relationships"].is_array(),
        "{graph_diff}"
    );

    let (status, matrix) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/hypotheses/matrix"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        !matrix["hypotheses"]
            .as_array()
            .expect("ach hypotheses")
            .is_empty(),
        "ACH matrix"
    );

    let (status, pivot_matrix) =
        get_json(&client, &base, token, "/v1/pivot/matrix?min_cases=2").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{pivot_matrix}");
    assert!(
        !pivot_matrix["cases"]
            .as_array()
            .expect("pivot cases")
            .is_empty(),
        "pivot matrix cases"
    );
    assert!(pivot_matrix["pairs"].is_array(), "{pivot_matrix}");
    assert!(pivot_matrix["bridges"].is_array(), "{pivot_matrix}");
    let (status, pivot_matrix_again) =
        get_json(&client, &base, token, "/v1/pivot/matrix?min_cases=2").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(
        pivot_matrix, pivot_matrix_again,
        "pivot matrix must be deterministic"
    );
    let (status, bad_ceiling) =
        get_json(&client, &base, token, "/v1/pivot/matrix?ceiling=secret").await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{bad_ceiling}");

    let (status, verify) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/audit/verify"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(verify["valid"], true, "audit hash chain must verify");

    let (status, schema_page) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/schema"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(schema_page["schema"].is_object(), "{schema_page}");
    assert!(schema_page["configured"].is_boolean(), "{schema_page}");

    let (status, conformance) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/schema/conformance"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(conformance["total_checked"].is_number(), "{conformance}");
    assert!(conformance["compliant_count"].is_number(), "{conformance}");
    assert!(conformance["violation_count"].is_number(), "{conformance}");
    assert!(conformance["conformance_pct"].is_number(), "{conformance}");
    assert!(conformance["by_kind"].is_object(), "{conformance}");
    assert!(conformance["violations"].is_array(), "{conformance}");

    let (status, global_search) =
        get_json(&client, &base, token, "/v1/search?q=gotham&limit=15").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{global_search}");
    assert!(global_search["hits"].is_array(), "{global_search}");
    assert!(global_search["total"].is_number(), "{global_search}");

    let (status, operations) = get_json(&client, &base, token, "/v1/operations/overview").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{operations}");
    assert!(
        operations["kpis"]["visible_case_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(
        operations["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .any(|row| {
                row["investigation_id"].as_str() == Some(case) && row["audit_chain_valid"] == true
            })
    );
    assert!(
        operations["audit_chain_health"]["verified_case_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(operations["recent_activity"].is_array());
    let (status, ops_bad_ceiling) = get_json(
        &client,
        &base,
        token,
        "/v1/operations/overview?ceiling=secret",
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "{ops_bad_ceiling}"
    );
    let (status, ops_green) = get_json(
        &client,
        &base,
        token,
        "/v1/operations/overview?ceiling=TLP:GREEN",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{ops_green}");
    assert!(ops_green["cases"].is_array());

    let ingest_payload = r#"{"entities":[{"kind":"domain","value":"dry-run.example"},{"kind":"ip","value":"203.0.113.50"}],"relationships":[{"from_kind":"domain","from_value":"dry-run.example","relation":"resolves_to","to_kind":"ip","to_value":"203.0.113.50"}]}"#;
    let ingest_preview = client
        .post(format!("{base}/v1/investigations/{case}/ingest/preview"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "format": "json",
                "source_label": "gotham-showcase-dry-run",
                "provenance": "external",
                "payload": ingest_payload
            })
            .to_string(),
        )
        .send()
        .await
        .expect("ingest preview");
    assert_eq!(
        ingest_preview.status(),
        reqwest::StatusCode::OK,
        "ingest preview"
    );
    let ingest_body: serde_json::Value =
        serde_json::from_slice(&ingest_preview.bytes().await.expect("ingest bytes"))
            .expect("ingest json");
    assert!(
        ingest_body["new_entities"]
            .as_array()
            .expect("new_entities")
            .len()
            >= 2,
        "{ingest_body}"
    );
    assert!(
        !ingest_body["new_relationships"]
            .as_array()
            .expect("new_relationships")
            .is_empty(),
        "{ingest_body}"
    );
    assert!(
        ingest_body["row_errors"]
            .as_array()
            .expect("row_errors")
            .is_empty(),
        "{ingest_body}"
    );

    let (status, custody_audit) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/custody/audit?limit=25"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{custody_audit}");
    assert_eq!(custody_audit["valid"], true, "{custody_audit}");
    assert!(custody_audit["entry_count"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(custody_audit["genesis_hash"], "GENESIS");
    assert!(custody_audit["entries"].is_array());

    let custody_preview = client
        .post(format!(
            "{base}/v1/investigations/{case}/custody/release/preview"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "ceiling": "tlp:red",
                "format": "json"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("custody preview");
    assert_eq!(custody_preview.status(), reqwest::StatusCode::OK);
    let preview_body: serde_json::Value =
        serde_json::from_slice(&custody_preview.bytes().await.expect("bytes")).expect("json");
    assert_eq!(
        preview_body["case_exceeds_ceiling"], false,
        "{preview_body}"
    );
    assert!(preview_body["kept"].is_object());
    assert!(preview_body["redacted"].is_object());

    let custody_export = client
        .post(format!(
            "{base}/v1/investigations/{case}/custody/release/export"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "ceiling": "tlp:red",
                "format": "html",
                "reason": "gotham showcase custody smoke"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("custody export");
    assert_eq!(custody_export.status(), reqwest::StatusCode::CREATED);
    let export_body: serde_json::Value =
        serde_json::from_slice(&custody_export.bytes().await.expect("bytes")).expect("json");
    assert_eq!(export_body["format"], "html");
    assert!(
        export_body["payload_sha256"]
            .as_str()
            .unwrap_or_default()
            .len()
            == 64
    );
    assert!(
        !export_body["payload"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );

    let dossier_preview = client
        .post(format!("{base}/v1/investigations/{case}/dossier/preview"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "ceiling": "tlp:red",
                "title": "Gotham Showcase Brief"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("dossier preview");
    assert_eq!(dossier_preview.status(), reqwest::StatusCode::OK);
    let dossier_preview_body: serde_json::Value =
        serde_json::from_slice(&dossier_preview.bytes().await.expect("bytes")).expect("json");
    assert_eq!(dossier_preview_body["title"], "Gotham Showcase Brief");
    assert!(dossier_preview_body["executive_summary"].is_object());
    assert!(dossier_preview_body["key_entities"].is_array());
    assert!(dossier_preview_body["custody_attestation"].is_object());

    let dossier_export = client
        .post(format!("{base}/v1/investigations/{case}/dossier/export"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "ceiling": "tlp:red",
                "format": "html",
                "title": "Gotham Showcase Brief",
                "reason": "gotham showcase dossier smoke"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("dossier export");
    assert_eq!(dossier_export.status(), reqwest::StatusCode::CREATED);
    let dossier_export_body: serde_json::Value =
        serde_json::from_slice(&dossier_export.bytes().await.expect("bytes")).expect("json");
    assert_eq!(dossier_export_body["format"], "html");
    assert_eq!(
        dossier_export_body["payload_sha256"]
            .as_str()
            .unwrap_or_default()
            .len(),
        64
    );
    let dossier_html = dossier_export_body["payload"].as_str().unwrap_or_default();
    assert!(dossier_html.contains("Gotham Showcase Brief"));
    assert!(
        !dossier_html.contains("<script")
            && !dossier_html.contains("<link")
            && !dossier_html.contains("src=\"http")
            && !dossier_html.contains("href=\"http")
            && !dossier_html.contains("url(http"),
        "export HTML must not load external resources: {}",
        &dossier_html[..dossier_html.len().min(400)]
    );

    let spa = client.get(format!("{base}/")).send().await.expect("spa");
    assert_eq!(spa.status(), reqwest::StatusCode::OK);
    let content_type = spa
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(
        content_type.contains("text/html"),
        "embedded SPA should return HTML, got {content_type}"
    );
    let html = spa.text().await.expect("html");
    assert!(!html.trim().is_empty());
}
